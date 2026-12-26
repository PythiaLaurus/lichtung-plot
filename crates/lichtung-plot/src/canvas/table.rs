//! Operation-local native table content, shared by Plot roots and Canvas panels.
//! An aligned table consumes a sibling projection without registering its own axes.

mod alignment;

mod borders;
mod ink;
mod numbers;

use std::sync::Arc;

use crate::builder::PlotDescription;
use crate::decorations::title_block::plan::{
    RootAlignments, RootTitleBlockIntrinsics, RootTitleBlockPlan,
};
use crate::elements::{CellHit, CellRole};
use crate::input::PlotInput;
use crate::layout::fit::{self, FitScope, PlanError};
use crate::layout::kernel::{
    allocate_grid_axis, grid_hard_minima, nearest_spatial_quanta, FeedbackRound, GridRequirement,
    PreparedStage, TrackSpec,
};
use crate::layout::text::placement;
use crate::layout::{
    AddressRole, ComponentAddress, PaintRole, PanelPath, PixelRect, PreparedTextRequirement,
    PreparedTextRole, ResolvedInsets, ResolvedTextPlan, RootFramePlan,
};
use crate::plots::{
    table::{Styles, TableData},
    Cell, CellStyle, CellValue,
};
use crate::render::backend::{with_paint, Backend, PlacedText};
use crate::text::{TextAlignment, TextRequestContext, TextService};
use crate::theme::{LocalMetric, ResolvedTheme, TextTheme};
use crate::{Error, Result, Text};

use super::tracks::{pixels, table_tracks};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellAt {
    Body(usize, usize),
    RowHeader(usize),
    ColumnHeader(usize),
    Explanation(usize),
}

impl CellAt {
    fn observe(self, round: &mut FeedbackRound) -> Result<()> {
        let (row, column) = self.axes();
        round.observe_count(match self {
            Self::Body(..) => 0,
            Self::RowHeader(_) => 1,
            Self::ColumnHeader(_) => 2,
            Self::Explanation(_) => 3,
        })?;
        if let Some(row) = row {
            round.observe_count(row)?;
        }
        if let Some(column) = column {
            round.observe_count(column)?;
        }
        Ok(())
    }

    fn header(self) -> bool {
        !matches!(self, Self::Body(..))
    }
    fn axes(self) -> (Option<usize>, Option<usize>) {
        match self {
            Self::Body(r, c) => (Some(r), Some(c)),
            Self::RowHeader(r) => (Some(r), None),
            Self::ColumnHeader(c) | Self::Explanation(c) => (None, Some(c)),
        }
    }
}

// All passes for the same anchor share one semantic owner. Numeric
// explanations participate in layout but have no underlying Cell.
#[derive(Clone, Copy)]
struct CellOwner {
    at: CellAt,
    span: [usize; 2],
    pick: Option<u32>,
}

impl CellOwner {
    fn capture(
        at: CellAt,
        cell: Option<&Cell>,
        panel: &PanelPath,
        data: &TableData,
        rows: Option<&crate::data::SourceRows>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let (Some(collector), Some(cell)) = (&operation.pick_collector, cell) else {
            return Ok(Self {
                at,
                span: cell.map_or([1, 1], |cell| cell.span),
                pick: None,
            });
        };
        let role = match at {
            CellAt::Body(..) => CellRole::Body,
            CellAt::RowHeader(_) => CellRole::RowHeader,
            CellAt::ColumnHeader(_) => CellRole::ColumnHeader,
            CellAt::Explanation(_) => unreachable!("numeric explanation has no cell"),
        };
        let (row_slot, column_slot) = at.axes();
        let hit = CellHit {
            role,
            row_slot,
            column_slot,
            row_id: row_slot.and_then(|r| rows?.get(r)),
            column_key: column_slot.map(|c| data.column_key(c)),
            cell: cell.clone(),
        };
        let id = collector
            .lock()
            .map_err(|_| Error::Render("pick collector lock poisoned".into()))?
            .register_cell_owner(panel, hit)?;
        Ok(Self {
            at,
            span: cell.span,
            pick: Some(id),
        })
    }

    fn paint(
        self,
        backend: &mut dyn Backend,
        draw: impl FnOnce(&mut dyn Backend) -> Result<()>,
    ) -> Result<()> {
        use crate::output::{accessibility::capture::Owner, AccessibilityRole as Role};
        let (row, column) = self.at.axes();
        let role = match self.at {
            CellAt::Body(..) => Role::Cell,
            CellAt::ColumnHeader(_) => Role::ColumnHeader,
            CellAt::RowHeader(_) => Role::RowHeader,
            CellAt::Explanation(_) => Role::Explanation,
        };
        backend.semantic_owner(Some(Owner::Cell {
            role,
            row,
            column,
            span: self.span,
        }))?;
        if let Some(id) = self.pick {
            backend.begin_pick_owner(id);
        }
        let result = draw(backend);
        if self.pick.is_some() {
            backend.end_pick_owner();
        }
        backend.semantic_owner(None)?;
        result
    }
}

struct Entry {
    fill: Option<Arc<crate::style::Paint>>,
    claims: borders::Claims,
    styled: bool,
    text: Option<Text>,
    owner: CellOwner,
    alignment: TextAlignment,
    padding: ResolvedInsets,
    row: usize,
    column: usize,
    span: [usize; 2],
    scope: FitScope,
}

impl Entry {
    fn capture(
        owner: CellOwner,
        cell: Option<&Cell>,
        mut text: Text,
        (row, column, aligned): (usize, usize, bool),
        styles: &Styles,
        theme: &ResolvedTheme,
        scope: &FitScope,
    ) -> Result<Self> {
        let at = owner.at;
        let (r, c) = at.axes();
        let layers = styles.cascade(cell, r, c);
        let fill = layers
            .iter()
            .flatten()
            .map(|style| style.get_fill())
            .find(|fill| !matches!(fill, crate::style::StyleOverride::Inherited));
        let fill = match fill {
            Some(crate::style::StyleOverride::Set(p)) if !p.is_fully_transparent() => {
                Some(Arc::new(p.clone()))
            }
            _ => None,
        };
        let claims = borders::Claims::new(layers, styles.orders(cell, r, c));
        if text.get_style().is_none() {
            if let Some(style) = layers.iter().flatten().find_map(|s| s.get_text_style()) {
                text = text.style(style.clone());
            }
        }
        let text = (text.needs_prose() || !text.as_str().is_empty()).then_some(text);
        if let Some(text) = &text {
            text.validate_content("table cell")?;
        }
        let roles = theme.typography.get_composition();
        let style = if at.header() {
            roles.get_composition_header()
        } else {
            roles.get_body()
        };
        let size = text
            .as_ref()
            .and_then(Text::get_style)
            .unwrap_or(style)
            .get_font_size();
        let padding = match layers.iter().flatten().find_map(|s| s.get_padding()) {
            Some(insets) => insets.resolve(LocalMetric::css_pixels(size)?, None)?,
            None => theme.annotations.get_cells().value_lengths(size)?,
        };
        let numeric = matches!(at, CellAt::Explanation(_))
            || (!at.header()
                && cell.is_some_and(|cell| {
                    matches!(
                        cell.value(),
                        CellValue::Integer(_) | CellValue::Float(_) | CellValue::Decimal { .. }
                    )
                }));
        let default = layers
            .into_iter()
            .flatten()
            .find_map(CellStyle::get_alignment)
            .unwrap_or(if aligned && c.is_some() {
                TextAlignment::Center
            } else if numeric {
                TextAlignment::End
            } else {
                TextAlignment::Start
            });
        let alignment = text
            .as_ref()
            .map_or(default, |t| t.resolved_alignment(default));
        Ok(Self {
            fill,
            claims,
            styled: layers.iter().any(Option::is_some),
            text,
            owner,
            alignment,
            padding,
            row,
            column,
            span: cell.map_or([1, 1], |cell| cell.span),
            scope: scope.clone(),
        })
    }

    fn style<'a>(&self, theme: &'a ResolvedTheme) -> &'a TextTheme {
        let roles = theme.typography.get_composition();
        if self.owner.at.header() {
            roles.get_composition_header()
        } else {
            roles.get_body()
        }
    }

    fn horizontal(&self, (hard, preferred): (i64, i64)) -> GridRequirement<'_> {
        GridRequirement {
            start: self.column,
            span: self.span[1],
            hard,
            preferred,
            fill: false,
            address: &self.scope.address,
        }
    }

    fn vertical(&self, height: i64) -> GridRequirement<'_> {
        GridRequirement {
            start: self.row,
            span: self.span[0],
            hard: height,
            preferred: height,
            fill: false,
            address: &self.scope.address,
        }
    }
}

/// Materialize display strings once, before font discovery. Keep the
/// presentation separate from the author's immutable typed inputs.
pub(crate) struct TableSource {
    alt: Option<Text>,
    panel: PanelPath,
    pub(crate) theme: ResolvedTheme,
    scope: FitScope,
    binding: Option<alignment::Binding>,
    entries: Vec<Entry>,
    borders: Vec<borders::Segment>,
    numeric: numbers::Columns,
    columns: Vec<TrackSpec>,
    rows: Vec<TrackSpec>,
    prose: [Option<Text>; 3],
    alignments: RootAlignments,
}

#[derive(Clone, Copy)]
pub(crate) enum Mount<'a, 'src> {
    Root,
    Grid {
        placements: &'a super::placement::Placements,
        index: usize,
        level: usize,
        alignments: [Option<TextAlignment>; 2],
    },
    Rail {
        host: &'a crate::orchestrator::registration::PlotRegistration<'src>,
        index: usize,
    },
}

impl TableSource {
    pub(crate) fn prepare(
        plot: &PlotDescription,
        mut theme: ResolvedTheme,
        owner: &ComponentAddress,
        panel: PanelPath,
        mount: Mount<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        plot.validate_display_text()?;
        if !plot.coordinates_spec().is_cartesian()
            || plot.aspect_spec() != crate::coordinates::Aspect::Auto
        {
            return Err(Error::Data(
                "Table has no scientific axes or projection".into(),
            ));
        }
        let PlotInput::Table(data) = plot.input_ref() else {
            unreachable!("table input")
        };
        let parent = match mount {
            Mount::Root => None,
            Mount::Grid { alignments, .. } => Some(alignments),
            Mount::Rail { .. } => Some([None; 2]),
        };
        if data.standalone_cell {
            theme.surfaces.canvas_root = crate::Color::TRANSPARENT;
        }
        if parent.is_some() || data.standalone_cell {
            // Only an independent table owns outer paper and padding.
            theme.composition = theme
                .composition
                .clone()
                .root_padding(crate::layout::Insets::zero())?;
        }
        let top = !data.column_headers.anchors.is_empty();
        let left = !data.row_headers.anchors.is_empty();
        let columns = table_tracks(&data.columns, data.shape.1, usize::from(left))?;
        let binding = data
            .alignment
            .as_ref()
            .map(|request| alignment::Binding::resolve(request, mount))
            .transpose()?;
        let numeric = numbers::prepare(plot, data, operation, mount)?;
        let explained = numeric.values().any(|p| p.set.explanation.is_some());
        let body_start = usize::from(top) + usize::from(explained);
        let rows = table_tracks(&data.rows, data.shape.0, body_start)?;
        let scope = FitScope::new(owner, 0);
        let mut entries = Self::entries(
            data,
            &numeric,
            &scope,
            &theme,
            binding.as_ref(),
            body_start,
            |at, cell| CellOwner::capture(at, cell, &panel, data, plot.source_row_map(), operation),
        )?;
        let borders = borders::resolve(&mut entries)?;
        let alignments =
            RootAlignments::resolve(&theme, plot.prose_alignments(), parent.unwrap_or_default());
        Ok(Arc::new(Self {
            alt: plot.alt_text.provided().cloned(),
            panel,
            theme,
            scope,
            entries,
            binding,
            borders,
            numeric,
            columns,
            rows,
            prose: plot.prose().map(Option::<&Text>::cloned),
            alignments,
        }))
    }

    fn entries(
        data: &crate::plots::table::TableData,
        numeric: &numbers::Columns,
        scope: &FitScope,
        theme: &ResolvedTheme,
        binding: Option<&alignment::Binding>,
        body_start: usize,
        owner: impl Fn(CellAt, Option<&Cell>) -> Result<CellOwner>,
    ) -> Result<Vec<Entry>> {
        let mut labels = numeric
            .iter()
            .map(|(&col, p)| (col, numbers::Labels::new(p)))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut entries = Vec::new();
        let dc = usize::from(!data.row_headers.anchors.is_empty());
        fit::reserve(&mut entries, data.anchor_count()?, "table anchors")?;
        let capture = |at, cell, text, (row, column)| {
            Entry::capture(
                owner(at, cell)?,
                cell,
                text,
                (row, column, binding.is_some()),
                &data.styles,
                theme,
                scope,
            )
        };
        for (&(_, c), cell) in &data.column_headers.anchors {
            crate::operation::check()?;
            entries.push(capture(
                CellAt::ColumnHeader(c),
                Some(cell),
                cell.display_text(),
                (0, c + dc),
            )?);
        }
        for (&(r, _), cell) in &data.row_headers.anchors {
            crate::operation::check()?;
            entries.push(capture(
                CellAt::RowHeader(r),
                Some(cell),
                cell.display_text(),
                (r + body_start, 0),
            )?);
        }
        for ((r, c), cell) in data.body_cells() {
            crate::operation::check()?;
            let label = labels.get_mut(&c).and_then(|column| column.at(r));
            let text = match (cell.get_display(), label) {
                (None, Some(label)) => Text::new(label),
                _ => cell.display_text(),
            };
            entries.push(capture(
                CellAt::Body(r, c),
                Some(cell),
                text,
                (r + body_start, c + dc),
            )?);
        }
        for (&c, presentation) in numeric {
            if let Some(text) = &presentation.set.explanation {
                fit::reserve_growth(&mut entries, 1, "numeric column explanation")?;
                entries.push(capture(
                    CellAt::Explanation(c),
                    None,
                    text.clone(),
                    (body_start - 1, c + dc),
                )?);
            }
        }
        entries.sort_unstable_by_key(|cell| (cell.row, cell.column));
        for (index, cell) in entries.iter_mut().enumerate() {
            cell.scope = scope.child(AddressRole::TableCell, index)?;
        }
        if let Some(binding) = binding {
            binding.order(&mut entries, data.shape.1 + dc);
        }
        Ok(entries)
    }

    pub(super) fn supplier(&self) -> Option<usize> {
        self.binding.as_ref().map(|b| b.supplier)
    }

    fn prose(&self) -> [Option<&Text>; 3] {
        self.prose.each_ref().map(Option::as_ref)
    }

    pub(crate) fn census(
        &self,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> Result<()> {
        let root = &self.theme.typography.root;
        for (source, (address, role, style)) in self.prose().into_iter().zip([
            (AddressRole::RootTitle, PreparedTextRole::Title, &root.title),
            (
                AddressRole::RootSubtitle,
                PreparedTextRole::Subtitle,
                &root.subtitle,
            ),
            (
                AddressRole::RootCaption,
                PreparedTextRole::Caption,
                &root.caption,
            ),
        ]) {
            PreparedTextRequirement::push_authored(
                requirements,
                self.scope.address.child(address, 0)?,
                role,
                source,
                style,
                true,
                Some(stage),
            )?;
        }
        for cell in &self.entries {
            let role = if cell.owner.at.header() {
                PreparedTextRole::Header
            } else {
                PreparedTextRole::Body
            };
            PreparedTextRequirement::push_authored(
                requirements,
                cell.scope.address.clone(),
                role,
                cell.text.as_ref(),
                cell.style(&self.theme),
                true,
                Some(stage),
            )?;
        }
        Ok(())
    }
}

pub(crate) struct TableLayout {
    pub(super) alignment: Option<alignment::Columns>,
    source: Arc<TableSource>,
    widths: Vec<(i64, i64)>,
    pub(crate) titles: RootTitleBlockIntrinsics,
    pub(crate) minimum: (f64, f64),
    pub(crate) preferred_width: f64,
}

fn hard_size(
    tracks: &[TrackSpec],
    children: &[GridRequirement<'_>],
    scope: &FitScope,
) -> Result<f64> {
    let hard = fit::measured(grid_hard_minima(tracks, children, 0, None, &[], scope))
        .map_err(PlanError::into_error)?;
    let sum = hard
        .iter()
        .try_fold(0_i64, |sum, t| sum.checked_add(t.min))
        .ok_or_else(|| Error::Render("table minimum overflows layout quanta".into()))?;
    Ok(pixels(sum))
}

fn edges(
    tracks: &[TrackSpec],
    children: &[GridRequirement<'_>],
    total: Option<i64>,
    scope: &FitScope,
) -> std::result::Result<Vec<f64>, PlanError> {
    let allocation = fit::measured(allocate_grid_axis(
        tracks,
        children,
        total,
        [0, 0],
        0,
        None,
        &[],
        false,
        scope,
    ))?;
    let mut edges = Vec::new();
    fit::reserve(&mut edges, tracks.len() + 1, "table track edges")?;
    let mut offset = 0;
    edges.push(0.);
    for size in allocation.sizes {
        offset += size;
        edges.push(pixels(offset));
    }
    Ok(edges)
}

impl TableLayout {
    pub(crate) fn prepare(
        source: &Arc<TableSource>,
        text: &TextService,
        supplier: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    ) -> Result<Self> {
        let request = TextRequestContext::new(&source.theme, text);
        let titles = RootTitleBlockPlan::intrinsic_widths(&request, source.prose(), None)?;
        let mut widths = Vec::new();
        let mut horizontal = Vec::new();
        let mut vertical = Vec::new();
        fit::reserve(&mut widths, source.entries.len(), "table widths")?;
        fit::reserve(&mut horizontal, source.entries.len(), "table columns")?;
        fit::reserve(&mut vertical, source.entries.len(), "table rows")?;
        for cell in &source.entries {
            let (hard, preferred, height) = if let Some(value) = &cell.text {
                fit::authored_intrinsics(
                    &request,
                    value,
                    value.appearance(cell.style(&source.theme)),
                    "table cell",
                )?
            } else {
                (0., 0., 0.)
            };
            let width = |w| {
                if source.binding.is_some() && cell.owner.at.axes().1.is_some() {
                    // Position-bound columns charge each side of the anchor separately.
                    crate::layout::kernel::ceil_spatial_quanta(w)
                } else {
                    nearest_spatial_quanta(cell.padding.width_with_content(w)?)
                }
            };
            let pair = (width(hard)?, width(preferred.max(hard))?);
            widths.push(pair);
            horizontal.push(cell.horizontal(pair));
            vertical.push(cell.vertical(nearest_spatial_quanta(
                cell.padding.height_with_content(height)?,
            )?));
        }
        let hard_height = hard_size(&source.rows, &vertical, &source.scope)?;
        let (heading_min, heading_pref) = titles.widths();
        let alignment = source
            .binding
            .as_ref()
            .map(|binding| {
                let plot = supplier.ok_or_else(|| {
                    Error::Data(
                        "table alignment requires a single horizontal scientific projection".into(),
                    )
                })?;
                alignment::Columns::prepare(binding, plot, source, &widths)
            })
            .transpose()?;
        let (hard_width, preferred_width) = if let Some(aligned) = &alignment {
            let outside = aligned.overhang.iter().sum::<f64>();
            (
                (heading_min - outside).max(aligned.minimum).max(pixels(1)),
                aligned.preferred.max(heading_pref - outside),
            )
        } else {
            let hard = hard_size(&source.columns, &horizontal, &source.scope)?;
            let columns = edges(&source.columns, &horizontal, None, &source.scope)
                .map_err(PlanError::into_error)?;
            (
                hard.max(heading_min),
                columns[source.columns.len()].max(heading_pref),
            )
        };
        let minimum = (
            hard_width,
            RootTitleBlockPlan::minimum_height(&request, source.prose(), hard_height)?,
        );
        Ok(Self {
            source: source.clone(),
            alignment,
            widths,
            titles,
            minimum,
            preferred_width,
        })
    }

    pub(super) fn grid_minimum(&self, round: Option<&FeedbackRound>) -> (f64, f64) {
        let mut minimum = self.minimum;
        if let (Some(_), Some(round)) = (&self.alignment, round) {
            minimum.1 = minimum.1.max(
                round.insets(
                    &self.source.scope.address,
                    crate::layout::kernel::FeedbackKind::ContentHeight,
                )[2],
            );
        }
        minimum
    }

    fn wrap(
        &self,
        width: f64,
        text: &TextService,
        aligned: Option<alignment::Partition>,
    ) -> std::result::Result<Wrapped, PlanError> {
        let source = &self.source;
        let request = TextRequestContext::new(&source.theme, text);
        let partition = if let Some(partition) = aligned {
            partition
        } else {
            let children = crate::data::source::collect_source(
                source
                    .entries
                    .iter()
                    .zip(&self.widths)
                    .map(|(cell, &pair)| Ok(cell.horizontal(pair))),
            )?;
            let x = edges(
                &source.columns,
                &children,
                Some(nearest_spatial_quanta(width)?),
                &source.scope,
            )?;
            alignment::Partition {
                edges: x,
                anchors: Vec::new(),
            }
        };
        let x = &partition.edges;
        let plans = fit::collect(
            "table cell text",
            source.entries.iter().map(|cell| {
                let width = if partition.anchors.is_empty() {
                    let available = x[cell.column + cell.span[1]] - x[cell.column];
                    crate::theme::composition::capacity(available, &cell.padding.horizontal())?
                } else {
                    partition
                        .region(
                            cell,
                            PixelRect::new(x[cell.column], x[cell.column + cell.span[1]], 0., 0.),
                            0.,
                        )?
                        .width()
                };
                let Some(value) = &cell.text else {
                    return Ok(None);
                };
                let plan = fit::measured(fit::single_authored(
                    &request,
                    value,
                    value.appearance(cell.style(&source.theme)),
                    width,
                    cell.alignment.into(),
                    "table cell",
                    &cell.scope,
                ))?;
                Ok(Some(placement::reserve_rotation(plan)?))
            }),
        )?;
        let heights = crate::data::source::collect_source(source.entries.iter().zip(&plans).map(
            |(cell, plan)| {
                let height = plan.as_ref().map_or(0., |p| p.occupied_size().1);
                nearest_spatial_quanta(cell.padding.height_with_content(height)?)
            },
        ))?;
        Ok(Wrapped {
            partition,
            plans,
            heights,
        })
    }

    pub(crate) fn height(&self, width: f64, text: &TextService) -> Result<f64> {
        if self.alignment.is_some() {
            // The measured supplier contributes the wrapped height via feedback.
            return Ok(self.minimum.1);
        }
        self.height_at_width(width, text)
            .map_err(PlanError::into_error)
    }

    pub(super) fn height_at_width(
        &self,
        width: f64,
        text: &TextService,
    ) -> std::result::Result<f64, PlanError> {
        let source = &self.source;
        let request = TextRequestContext::new(&source.theme, text);
        let inner = request.root_inner_width(width)?;
        let wrapped = self.wrap(inner, text, None)?;
        let y = wrapped.rows(source, None)?;
        self.height_with_rows(&request, inner, y[source.rows.len()])
    }

    fn height_with_rows(
        &self,
        request: &TextRequestContext<'_, '_>,
        inner: f64,
        rows: f64,
    ) -> std::result::Result<f64, PlanError> {
        let source = &self.source;
        let prose = RootTitleBlockPlan::content_reserves(
            request,
            source.prose(),
            inner,
            source.alignments,
            &source.scope,
        )?;
        Ok(request.root_outer_height(&prose.height_with_body(rows)?)?)
    }

    pub(crate) fn measure(
        &self,
        outer: PixelRect,
        root_height: f64,
        text: &TextService,
        round: &mut FeedbackRound,
        projection: Option<&crate::layout::Projection>,
    ) -> std::result::Result<Option<TablePlan>, PlanError> {
        let source = &self.source;
        let request = TextRequestContext::new(&source.theme, text);
        let inner = request.root_inner_width(outer.width())?;
        self.titles.check_width(inner, &source.scope)?;
        let partition = self
            .alignment
            .as_ref()
            .map(|a| {
                a.project(
                    projection.expect("resolved table projection"),
                    outer,
                    source,
                )
            })
            .transpose()?;
        let wrapped = self.wrap(inner, text, partition)?;
        let natural = wrapped.rows(source, None)?;
        if self.alignment.is_some() {
            let height = self.height_with_rows(&request, inner, natural[source.rows.len()])?;
            let owner = &source.scope.address;
            if let Some(id) = round.request_insets(
                owner,
                owner,
                crate::layout::kernel::FeedbackKind::ContentHeight,
                [inner, 0., height, 0.],
            )? {
                if height > outer.height() {
                    round.miss(
                        owner,
                        fit::FitKind::TrackOrResidual,
                        &[Some(id)],
                        "projected table columns require their wrapped row heights",
                    )?;
                    return Ok(None);
                }
            }
        }
        let frame = RootFramePlan::measure_in(
            outer,
            &request,
            source.prose(),
            source.alignments,
            (self.minimum.0, natural[source.rows.len()]),
            &source.scope,
        )?
        .into_shared();
        let body = frame.panel_box;
        let y = wrapped.rows(source, Some(nearest_spatial_quanta(body.height())?))?;
        for presentation in source.numeric.values() {
            presentation.observe_feedback(round)?;
        }
        frame.root_text.observe(round)?;
        round.observe_box(body)?;
        let grid = ink::Grid {
            body,
            x: &wrapped.partition.edges,
            y: &y,
            height: root_height,
        };
        let mut labels = Vec::new();
        let mut ink = Vec::new();
        fit::reserve(&mut labels, source.entries.len(), "table selection")?;
        for (cell, plan) in source.entries.iter().zip(wrapped.plans) {
            let rect = grid.rect(cell);
            if let Some(fill) = grid.fill(source, cell, rect)? {
                fit::reserve_growth(&mut ink, 1, "table fills")?;
                ink.push(fill);
            }
            let Some(plan) = plan else { continue };
            let region = wrapped.partition.region(cell, rect, body.x0)?;
            let (placement, _) = placement::place_block(&plan, region, cell.alignment, None)?;
            let plan = placement::contain(plan, placement, region, &cell.scope)?;
            round.observe_box(region)?;
            labels.push(CellLabel {
                owner: cell.owner,
                clip: cell.styled.then_some(region),
                text: PlacedText { plan, placement },
            });
        }
        fit::reserve(&mut ink, source.borders.len(), "table borders")?;
        for border in &source.borders {
            if let Some(segment) = grid.border(source, border)? {
                ink.push(segment);
            }
        }
        round.observe_count(ink.len())?;
        for part in &ink {
            part.observe(round)?;
        }
        for label in &labels {
            label.observe(round)?;
        }
        Ok(Some(TablePlan {
            alt: source.alt.clone(),
            panel: source.panel.clone(),
            frame,
            labels,
            ink,
        }))
    }
}

struct Wrapped {
    partition: alignment::Partition,
    plans: Vec<Option<ResolvedTextPlan>>,
    heights: Vec<i64>,
}

impl Wrapped {
    fn rows(
        &self,
        source: &TableSource,
        height: Option<i64>,
    ) -> std::result::Result<Vec<f64>, PlanError> {
        let children = crate::data::source::collect_source(
            source
                .entries
                .iter()
                .zip(&self.heights)
                .map(|(cell, &height)| Ok(cell.vertical(height))),
        )?;
        edges(&source.rows, &children, height, &source.scope)
    }
}

struct CellLabel {
    owner: CellOwner,
    clip: Option<PixelRect>,
    text: PlacedText,
}

impl CellLabel {
    fn observe(&self, round: &mut FeedbackRound) -> Result<()> {
        self.owner.at.observe(round)?;
        round.observe_placement(self.text.placement)?;
        round.observe_text(&self.text.plan)
    }
}

pub(crate) struct TablePlan {
    alt: Option<Text>,
    panel: PanelPath,
    pub(crate) frame: Arc<RootFramePlan>,
    labels: Vec<CellLabel>,
    ink: Vec<ink::Ink>,
}

impl TablePlan {
    pub(crate) fn paint(&self, backend: &mut dyn Backend) -> Result<()> {
        let owner = &self.panel;
        with_paint(backend, owner, PaintRole::Body, None, |backend| {
            use crate::output::accessibility::capture::{description, Owner};
            backend.semantic_owner(Some(Owner::Table {
                alt: description(self.alt.as_ref())?,
            }))?;
            for part in &self.ink {
                part.paint(backend)?;
            }
            for CellLabel {
                owner,
                clip,
                text: label,
            } in &self.labels
            {
                let draw = |backend: &mut dyn Backend| {
                    owner.paint(backend, |backend| {
                        backend.draw_planned_text(label.placement, &label.plan)
                    })
                };
                if let Some(rect) = clip {
                    crate::render::backend::with_clip(backend, *rect, draw)?;
                } else {
                    draw(backend)?;
                }
            }
            backend.semantic_owner(None)
        })?;
        with_paint(backend, owner, PaintRole::RootProse, None, |backend| {
            self.frame.root_text.draw_retained(backend)
        })
    }

    pub(super) fn geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<()> {
        self.frame.root_text.geometry(geometry)?;
        for part in &self.ink {
            part.geometry(geometry)?;
        }
        for CellLabel {
            clip, text: label, ..
        } in &self.labels
        {
            geometry.text(label.placement, &label.plan, *clip)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        elements::ElementQuery,
        layout::{Insets, Length, TrackSize},
        output::Format,
        plots::Cell,
        Canvas, Plot, Result,
    };

    #[test]
    fn span_edges_choose_one_pen_per_neighbor_before_publishing() -> Result<()> {
        use crate::{
            plots::{CellSide, CellStyle},
            style::{Stroke, StyleOverride},
            Color,
        };
        let pen = |color, width| Stroke::new(Color::hex(color)?, width);
        let left = |stroke| Cell::missing().style(CellStyle::new().edge(CellSide::Left, stroke));
        // The later left anchor beats the wider column rule and the equal
        // right-hand declaration, but loses to the wider individual pen.
        let table = Plot::table_empty(4, 2)?
            .column_style(
                1,
                CellStyle::new().edge(CellSide::Left, pen("#555555", 10.)?),
            )?
            .set_cell(0, 1, Cell::missing())?
            .set_cell(1, 1, left(pen("#222222", 4.)?))?
            .set_cell(2, 1, left(pen("#333333", 6.)?))?
            .set_cell(
                3,
                1,
                Cell::missing()
                    .style(CellStyle::new().edge(CellSide::Left, StyleOverride::Disabled)),
            )?
            .set_cell(
                0,
                0,
                Cell::missing()
                    .span(4, 1)?
                    .style(CellStyle::new().edge(CellSide::Right, pen("#111111", 4.)?)),
            )?
            .set_cell_value(1, 1, "new")?;
        let svg = table.render()?.encode(Format::svg().preserve_text(true))?;
        let xml = std::str::from_utf8(&svg).unwrap();
        assert_eq!(xml.matches("stroke=\"#111111\"").count(), 3);
        assert_eq!(xml.matches("stroke=\"#333333\"").count(), 1);
        assert!(!xml.contains("#222222") && !xml.contains("#555555"));
        Ok(())
    }

    #[test]
    fn spanned_header_and_wrapped_body_publish_exact_cells_without_scientific_layers() -> Result<()>
    {
        let table = Plot::table([
            [
                Cell::new(9_007_199_254_740_992_u64),
                Cell::new(9_007_199_254_740_993_u64),
            ],
            [Cell::new("one\ntwo"), Cell::new(f64::NAN)],
        ])?
        .row_headers(["n", "detail"])?
        .set_column_header(
            0,
            Cell::new("Repeated observations")
                .span(1, 2)?
                .padding(Insets::zero().left(Length::px(3.)?).right(Length::px(7.)?)),
        )?;
        assert!(table.elements(ElementQuery::root())?.is_empty());
        table.preflight()?;
        assert!(table
            .clone()
            .row_track(1, TrackSize::fixed(1.)?)?
            .preflight()
            .is_err());
        let output = Canvas::grid(1, 1)?.panel(0, 0, &table)?.render()?;
        let svg = output.encode(Format::svg().preserve_text(true))?;
        let xml = std::str::from_utf8(&svg).unwrap();
        let doc = roxmltree::Document::parse(xml).unwrap();
        let labels: Vec<_> = doc
            .descendants()
            .filter(|node| node.has_tag_name("text"))
            .filter_map(|node| node.text())
            .collect();
        for label in [
            "detail",
            "9007199254740992",
            "9007199254740993",
            "NaN",
            "one",
            "two",
        ] {
            assert!(labels.contains(&label), "missing {label} in {labels:?}");
        }
        assert!(labels.iter().any(|label| label.contains("Repeated")));
        Ok(())
    }

    #[test]
    fn adaptive_table_precision_compares_values_across_exact_representations() -> Result<()> {
        use crate::{formatting::NumericPrecision, plots::CellValue};
        let format = crate::NumericFormat::default()
            .precision(NumericPrecision::AdaptiveFractional { min: 0, max: 18 })?;
        let table = Plot::table([
            [Cell::new(1)],
            [Cell::new(1.0)],
            [Cell::new(CellValue::decimal(10, 1))],
            [Cell::new(CellValue::decimal(100, 2))],
            [Cell::new(CellValue::decimal(1, 1))],
            [Cell::new(0.1)],
        ])?
        .table_value_format(0, format)?;
        // Binary64 0.1 is 0.10000000000000000555...; the first distinguishing
        // rounding is at 17 places. All four representations of one can repeat.
        let svg = table.render()?.encode(Format::svg().preserve_text(true))?;
        let xml = std::str::from_utf8(&svg).unwrap();
        assert_eq!(xml.matches(">1.00000000000000000</text>").count(), 4);
        assert!(xml.contains(">0.10000000000000000</text>"));
        assert!(xml.contains(">0.10000000000000001</text>"));
        Ok(())
    }

    #[test]
    fn decimal_column_preserves_scale_and_rounds_once_after_a_common_factor() -> Result<()> {
        use crate::{
            formatting::{NumericFactor, NumericOperand, NumericPrefixes},
            plots::CellValue,
            NumericFormat,
        };
        let table = Plot::table([
            [Cell::new(CellValue::decimal(-12250, i32::MIN))],
            [Cell::new(CellValue::decimal(
                -1_225_000_000_000_000_001_i64,
                i32::MIN + 14,
            ))
            .display("override")],
            [Cell::new(CellValue::decimal(1, i32::MAX))],
        ])?;
        let format = NumericFormat::from_specifier(".1f")?
            .multiplier(-2.0)?
            .decimal_scale(1)?
            .prefixes(NumericPrefixes::factor(NumericFactor::AutomaticDecimal)?)?
            .set_function(|context| {
                let NumericOperand::Decimal { coefficient, scale } = context.values()[0].operand()
                else {
                    panic!("lost decimal operand")
                };
                assert_eq!((coefficient.to_i128(), scale), (Some(-12250), i32::MIN));
                assert_eq!(
                    context.common_factors().unwrap().divisor(),
                    &NumericFactor::PowerOfTen("2147483653".into())
                );
                // The first value is exactly 2.45, the overridden second just above.
                let builtin = context.format_builtin()?;
                assert_eq!(builtin.labels(), ["2.4", "2.5", "-0.0"]);
                Ok(builtin)
            });
        let formatted = table.table_value_format(0, format)?;
        let plain = formatted.clone().table_value_format(0, None)?;
        let output = Canvas::grid(1, 2)?
            .panel(0, 0, plain)?
            .panel(0, 1, formatted)?
            .render()?;
        let svg = output.encode(Format::svg().preserve_text(true))?;
        let xml = std::str::from_utf8(&svg).unwrap();
        assert!(xml.contains(">-1.2250E+2147483652</text>"));
        assert!(xml.contains(">1E-2147483647</text>"));
        assert_eq!(xml.matches(">override</text>").count(), 2);
        assert!(xml.contains(">2.4</text>"));
        assert!(xml.contains(">-0.0</text>"));
        Ok(())
    }

    #[test]
    fn column_formatter_receives_only_actual_body_operands_at_their_original_slots() -> Result<()> {
        use crate::formatting::{NumericIdentity, NumericOperand, NumericRole, NumericTarget};
        use crate::NumericFormat;
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let fmt = NumericFormat::from_specifier(".0f")?.set_function(move |context| {
            count.fetch_add(1, Ordering::Relaxed);
            assert_eq!(context.role(), NumericRole::TableValues);
            assert_eq!(context.owner().canvas_cell(), Some((0, 1)));
            assert_eq!(context.values().len(), 2);
            for (v, slot) in context.values().iter().zip([1, 4]) {
                let NumericIdentity::TableCell {
                    row_slot,
                    row_id,
                    column_key,
                } = v.identity()
                else {
                    panic!("not a table cell")
                };
                assert_eq!((row_slot, row_id), (slot, None));
                assert_eq!(column_key, &1usize.into());
                assert!(matches!(v.operand(), NumericOperand::Integer(_)));
            }
            let labels = context.format_builtin()?;
            assert_eq!(labels.labels(), ["9007199254740992", "9007199254740993"]);
            Ok(labels.explanation("count"))
        });
        let t = Plot::table_empty(6, 2)?
            .column_headers([1, 2])?
            .set_cell(0, 0, 42)?
            .set_cell(1, 1, Cell::new(1_u64 << 53).display("baseline"))?
            .set_cell(2, 1, Cell::missing())?
            .set_cell(3, 1, f64::NAN)?
            .set_cell(4, 1, (1_u64 << 53) + 1)?
            .set_cell(5, 1, "note")?
            .table_value_format(1, fmt.clone())?;
        let target = NumericTarget::table_value(1);
        assert_eq!(t.get_numeric_format(&target)?, Some(&fmt));
        assert!(t
            .get_numeric_format(NumericTarget::table_value(true))
            .is_err());
        let cleared = t.clone().numeric_format(None, target.clone())?;
        assert!(cleared.get_numeric_format(target)?.is_none());
        let out = Canvas::grid(1, 2)?
            .panel(0, 0, cleared)?
            .panel(0, 1, t)?
            .render()?;
        let svg = out.encode(Format::svg().preserve_text(true))?;
        let xml = std::str::from_utf8(&svg).unwrap();
        assert_eq!(xml.matches(">count</text>").count(), 1);
        assert_eq!(xml.matches(">baseline</text>").count(), 2);
        out.encode(Format::png())?;
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        Ok(())
    }
}
