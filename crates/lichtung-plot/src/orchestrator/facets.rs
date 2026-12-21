//! Faceted chart coordination.

use crate::Error;
use std::fmt::Write;

use super::plan::{MeasuredOwnedPlan, MeasuredRootContent};
use super::registration::PlotOccurrenceId;
use super::registration::RowSelection;
use super::root::{PreparedFacetTopology, Root};
#[cfg(test)]
use crate::builder::Plot;
use crate::builder::PlotDescription;
use crate::decorations::plan::ResolvedLegend;
use crate::layout::fit::{self, FitFailure, FitOutcome, FitScope};
use crate::layout::kernel::{FitKind, TrialOutcome};
use crate::render::backend::Backend;
#[cfg(test)]
use crate::spec::FacetScales;
use crate::spec::LegendPosition;
use crate::text::TextRequestContext;

mod data;
mod empty;
pub(crate) use empty::{check_capacity, EmptyCell, MeasuredCell};
pub(crate) use rendering::FacetStripText;
mod legend;
pub(crate) use legend::{prepare_parent_orders, validate_shared_colors};
mod planning;
mod rendering;
mod sizing;
mod space;
mod tracks;
pub(crate) use sizing::natural_size;
pub(crate) use space::SpanAxis;

#[cfg(test)]
thread_local! {
    #[expect(
        clippy::type_complexity,
        reason = "one test observation retains occurrence, phase, extents and provenance without another owner record"
    )]
    static FACTORY_PHASES: std::cell::RefCell<Vec<(
        PlotOccurrenceId,
        Option<crate::decorations::plan::children::MeasurementPhase>,
        [(f64, f64); 2],
        [crate::layout::RangeProvenance; 2],
    )>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn scientific_rows(
    source: &PlotDescription,
    cell: &crate::layout::FacetCell,
) -> Result<(crate::layout::FacetCell, RowSelection), Error> {
    let panels = data::partition(source)?.panels;
    for (_, actual, rows) in panels {
        crate::operation::check()?;
        if rows.original_cell(source).as_ref() == Some(cell) {
            return Ok((actual, rows));
        }
    }
    Err(Error::Data(
        "selected facet has no scientific observations".into(),
    ))
}

#[cfg(test)]
fn observe_factory_phase(
    id: &PlotOccurrenceId,
    phase: Option<crate::decorations::plan::children::MeasurementPhase>,
    assignment: &super::assignment::PlotMeasureAssignment,
) {
    if let super::assignment::AxisDomainAssignments::Pair(axes) = &assignment.domains {
        FACTORY_PHASES.with(|events| {
            events.borrow_mut().push((
                id.clone(),
                phase,
                axes.each_ref().map(|axis| axis.extent.pair()),
                axes.each_ref().map(|axis| axis.provenance),
            ));
        });
    }
}

pub(crate) fn text_census_labels(
    source: &crate::builder::PlotDescription,
    plots: Option<&[super::registration::PlotRegistration<'_>]>,
    theme: &crate::theme::ResolvedTheme,
    mut visit: impl FnMut(
        crate::font::canonical::CensusSource<'_>,
        &crate::theme::TextTheme,
    ) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut census = |source: &PlotDescription,
                      cell: &crate::layout::FacetCell,
                      appearance: &crate::theme::ResolvedTheme|
     -> Result<(), Error> {
        let mut visit = |label: crate::font::canonical::CensusSource<'_>| {
            visit(label, &appearance.typography.composition.facet_header)
        };
        let fields = data::fields(source, cell);
        if source.text_layouts().facet.iter().any(Option::is_some) {
            for (index, (_, values, level)) in fields.iter().enumerate() {
                let role = if cell.dimensions() == 1 { 1 } else { index };
                if source.text_layouts().facet[role]
                    .as_ref()
                    .is_some_and(crate::text::TextLayout::hidden)
                {
                    continue;
                }
                visit(
                    format_args!(
                        "{} = {}",
                        source.resolve_label(values.name())?,
                        source.resolve_label(level)?
                    )
                    .into(),
                )?;
            }
            return Ok(());
        }
        match fields.as_slice() {
            [] => visit("".into())?,
            [(_, values, level)] => visit(
                format_args!(
                    "{} = {}",
                    source.resolve_label(values.name())?,
                    source.resolve_label(level)?
                )
                .into(),
            )?,
            [(_, row, row_level), (_, column, column_level)] => visit(
                format_args!(
                    "{} = {} | {} = {}",
                    source.resolve_label(row.name())?,
                    source.resolve_label(row_level)?,
                    source.resolve_label(column.name())?,
                    source.resolve_label(column_level)?
                )
                .into(),
            )?,
            _ => {
                return Err(Error::Render(
                    "facet text census has more than two selectors".into(),
                ));
            }
        }
        Ok(())
    };
    if let Some(plots) = plots.filter(|plots| !plots.is_empty()) {
        for plot in plots {
            if let Some(cell) = &plot.scope.numeric_owner.facet {
                census(plot.source, cell, &plot.appearance)?;
            }
        }
    } else {
        // A source-only census precedes registration.
        for (_, cell, _) in data::partition(source)?.panels {
            census(source, &cell, theme)?;
        }
    }
    Ok(())
}

pub(crate) struct FacetMount<'a> {
    pub(crate) canvas: &'a crate::Canvas,
    pub(crate) address: crate::layout::ComponentAddress,
    pub(crate) prefix: &'a crate::layout::PanelPath,
    pub(crate) occurrence: crate::elements::OccurrenceIdentity,
    pub(crate) origin: crate::numeric::context::CanvasPanelOrigin,
    pub(crate) level: usize,
    pub(crate) slot: usize,
}

#[derive(Clone, Copy)]
pub(crate) enum FacetHost<'a> {
    Standalone,
    Canvas(&'a FacetMount<'a>),
    Inset {
        level: usize,
        address: &'a crate::layout::ComponentAddress,
        occurrence: &'a crate::elements::OccurrenceIdentity,
        name: &'a str,
    },
}

impl FacetHost<'_> {
    fn location(self) -> (crate::layout::ComponentAddress, crate::layout::PanelPath) {
        let (address, occurrence) = match self {
            Self::Standalone => {
                return (
                    crate::layout::ComponentAddress::root(),
                    crate::layout::PanelPath::root(),
                )
            }
            Self::Canvas(mount) => (&mount.address, &mount.occurrence),
            Self::Inset {
                address,
                occurrence,
                ..
            } => (address, occurrence),
        };
        (address.clone(), occurrence.declaring_panel.clone())
    }

    fn install(self, scope: &mut super::registration::Scope) -> crate::Result<()> {
        match self {
            Self::Standalone => {}
            Self::Canvas(mount) => mount.install(scope),
            Self::Inset {
                level,
                occurrence,
                name,
                ..
            } => {
                scope.inset_partition = Some(level);
                scope.panel_prefix = occurrence.declaring_panel.clone();
                scope.occurrence = occurrence.clone();
                scope.numeric_owner.canvas_occurrence = Some(scope.id.slot);
                scope.axis_numeric_owner.canvas_occurrence = Some(scope.id.slot);
                scope.set_render_name(format!(
                    "{name}-{}",
                    scope.render_name.as_deref().expect("facet name")
                ))?;
            }
        }

        Ok(())
    }
}

impl FacetMount<'_> {
    fn install(&self, scope: &mut super::registration::Scope) {
        for info in [&mut scope.numeric_owner, &mut scope.axis_numeric_owner] {
            info.canvas = self.origin.grid_cell();
            info.free_panel = self.origin.free_panel();
            info.canvas_occurrence = Some(self.level);
        }
        scope.panel_prefix = self.prefix.clone();
        scope.canvas_slot = Some(self.slot);
        scope.occurrence = self.occurrence.clone();
    }
}

pub(crate) fn panel_appearance(
    source: &PlotDescription,
    parent: &crate::theme::ResolvedTheme,
    explicit: Option<&crate::Theme>,
) -> crate::Result<crate::theme::ResolvedTheme> {
    let Some(theme) = explicit else {
        return Ok(parent.clone());
    };
    let mut resolved = theme.resolve()?;
    resolved.canvas_surface_override = Some(parent.surfaces.canvas_root);
    resolved.ordered_under_panel = parent
        .ordered_under_panel
        .or(parent.canvas_surface_override);
    resolved.text_layouts = source.text_layouts().clone();
    resolved.apply_text_defaults(source.kind());
    Ok(resolved)
}

fn validate_significance_support(source: &crate::builder::PlotDescription) -> crate::Result<()> {
    if !source.significance_annotations().is_empty()
        && !source.kind().supports_significance_annotations()
    {
        return Err(Error::Data(
            format!(
                "significance annotations are not supported for {:?}",
                source.kind()
            )
            .into(),
        ));
    }
    Ok(())
}

/// Match temporal observations by original key, using the same row selections
/// as the subsequent native preparation (including crossed facets).
pub(crate) fn visit_frame_rows(
    source: &PlotDescription,
    mut visit: impl FnMut(&RowSelection, &crate::layout::FacetCell) -> crate::Result<()>,
) -> crate::Result<()> {
    for (_, _, rows) in data::partition(source)?.panels {
        if let Some(key) = rows.original_cell(source) {
            visit(&rows, &key)?;
        }
    }
    Ok(())
}

pub(crate) fn measured_facet_source<'a>(
    source: &'a PlotDescription,
    key: Option<&crate::layout::FacetCell>,
) -> &'a PlotDescription {
    key.and_then(|key| source.payload.measured_facets.get(key))
        .unwrap_or(source)
}

pub(crate) fn prepare_facet_scopes<'src>(
    source: &'src crate::builder::PlotDescription,
    builder: &mut super::registration::PlotRegistryBuilder<'src>,
    appearance: &crate::theme::ResolvedTheme,
    operation: &crate::font::canonical::OperationContext,
    mount: FacetHost<'_>,
) -> Result<PreparedFacetTopology, Error> {
    validate_significance_support(source)?;
    let data::Partition {
        rows,
        columns,
        panels,
    } = data::partition(source)?;
    data::validate_significance_facet_anchors(source, &panels)?;
    let mut producers = Vec::new();
    crate::data::source::reserve_source(&mut producers, panels.len())?;
    let shared = source.facet_scales_spec().shared();
    let mut shared_axis_members = [Vec::new(), Vec::new()];
    for (axis, fixed) in shared_axis_members.iter_mut().zip(shared) {
        if fixed {
            crate::data::source::reserve_source(axis, panels.len())?;
        }
    }
    let (address, owner) = mount.location();
    let mut shared_titles_from = None;
    let edges = super::registration::FacetEdges::new(
        source.facet_spec().expect("facet plot").get_axes(),
        rows,
        columns,
        panels
            .iter()
            .map(|(slot, ..)| (slot.0 / columns, slot.0 % columns)),
    )?;
    let mut themes = source.payload.panel_themes.facets()?;
    for (slot, (grid_slot, cell, rows)) in panels.into_iter().enumerate() {
        let source = measured_facet_source(source, rows.original_cell(source).as_ref());
        let render_name = data::render_scope(source, &rows)?;
        let scope = super::registration::Scope::new(
            source,
            operation,
            slot,
            address.child(
                crate::layout::AddressRole::FacetCell,
                u32::try_from(slot)
                    .map_err(|_| Error::Render("facet address overflowed".into()))?,
            )?,
            rows,
            Some(&cell),
            Some(render_name),
        )?;
        let key = scope.numeric_owner.original_facet.as_ref();
        let mut policy = super::registration::PlotScopePolicy::for_source(source, key);
        // Host axes must stay inside the rail split, not paint over a rail
        // between the data area and the shared facet gutter.
        if source.selected_rails(key).next().is_some() {
            policy.gutter_owner = super::registration::GutterOwner::LocalPanel;
        }
        edges.apply(&mut policy, grid_slot.0 / columns, grid_slot.0 % columns);
        if let FacetHost::Canvas(mount) = mount {
            mount.canvas.configure_mounted_guides(source, &mut policy);
        }
        let panel_theme =
            panel_appearance(source, appearance, key.and_then(|key| themes.remove(key)))?;
        let id = builder.reserve(
            source,
            scope.address,
            scope.numeric_owner,
            scope.axis_numeric_owner,
            scope.rows,
            scope.render_name,
            policy,
            panel_theme,
            operation,
        )?;
        mount.install(&mut builder.panels[id.slot].scope)?;
        shared_titles_from.get_or_insert_with(|| id.clone());
        for (axis, fixed) in shared_axis_members.iter_mut().zip(shared) {
            if fixed {
                axis.push(id.clone());
            }
        }
        producers.push((grid_slot, id));
    }
    let empty = empty::prepare(source, appearance, &producers, &mut themes)?;
    if let Some(key) = themes.keys().next() {
        return Err(Error::Data(
            format!("theme_in: no current facet panel for {key:?}").into(),
        ));
    }
    Ok(PreparedFacetTopology {
        canvas_domains: None,
        appearance: Box::new(appearance.clone()),
        owner,
        address,
        rows,
        columns,
        producers,
        empty,
        shared_axis_members,
        shared_titles_from: shared_titles_from.expect("observed facet producer"),
        parent_guide: None,
    })
}

pub(crate) struct PreparedFacetGuide {
    pub(crate) descriptor:
        Option<std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
}

pub(crate) fn prepare_discrete_guide(
    source: &PlotDescription,
    appearance: &crate::theme::ResolvedTheme,
    inputs: &mut [super::registration::PlotRegistrationBuild<'_>],
    resources: &crate::font::canonical::OperationContext,
) -> Result<PreparedFacetGuide, Error> {
    legend::prepare_discrete_guide(source, appearance, inputs, resources)
}

pub(crate) struct OwnedFacetPlan {
    owner: crate::layout::PanelPath,
    picking: Option<std::sync::Arc<std::sync::Mutex<crate::elements::picking::PickCollector>>>,
    grid: crate::layout::PixelRect,
    shared_axis_origin: (f64, f64),
    children: Vec<OwnedFacetChild>,
    empty: Vec<empty::MeasuredCell>,
    shared_titles: Vec<rendering::SharedTitle>,
    parent_guide: Option<(String, crate::decorations::legend::LegendDrawPlan)>,
    pub(crate) guide_placement: Option<crate::decorations::legend::GuidePlacement>,
}

pub(super) struct OwnedFacetChild {
    cell: crate::layout::PixelRect,
    plot: std::sync::Arc<crate::decorations::plan::MeasuredPlotPlan>,
    borrowed: BorrowedComponents,
    strips: Vec<rendering::FacetStripText>,
    strip_layer: String,
    legend: Option<(String, crate::decorations::legend::LegendDrawPlan)>,
}

#[derive(Default)]
struct BorrowedComponents {
    rails: Box<[crate::canvas::plot_rail::PlotRailPlan]>,
    grid: Option<crate::layout::panel::GridPlan>,
}

impl OwnedFacetChild {
    fn select_borrowed<'a>(
        &self,
        root: &Root<'_>,
        supplier: impl Fn(usize) -> Option<&'a crate::spec::PlotRenderResult> + Copy,
        round: &mut crate::layout::kernel::FeedbackRound,
        content_sizing: bool,
    ) -> Result<BorrowedComponents, fit::PlanError> {
        let rails = fit::measured(crate::canvas::plot_rail::select_borrowed(
            root,
            &self.plot,
            supplier,
            round,
            content_sizing,
        ))?;
        let registered = root.plot(&self.plot.plot_id)?;
        let grid = if let Some(grids) = registered
            .policy
            .grid_lines
            .as_deref()
            .filter(|grid| grid.deferred)
        {
            let axes = self
                .plot
                .result
                .axes
                .as_ref()
                .ok_or_else(|| Error::Render("missing facet grid axes".into()))?;
            crate::layout::panel::build_plot_grid_lines(
                registered.source.grid_lines_spec(),
                |index| registered.source.grid_line_input(index),
                &grids.sources,
                axes,
                supplier,
                &TextRequestContext::new(&registered.appearance, &root.text),
                || registered.axis_numeric_binding(&root.operation),
                &FitScope::new(&registered.scope.address, 0),
            )?
        } else {
            None
        };
        Ok(BorrowedComponents { rails, grid })
    }
}

impl PreparedFacetTopology {
    fn axis_labels(&self, root: &Root<'_>) -> crate::Result<[Option<crate::Text>; 2]> {
        let owner = root.plot(&self.shared_titles_from)?;
        let start = self.shared_titles_from.slot;
        super::registration::prepare_axis_labels(
            owner.source,
            &root.plots[start..start + self.producers.len()],
        )
    }

    pub(crate) fn append_mounted_requirements(
        &self,
        plots: &[super::registration::PlotRegistration<'_>],
        plot_intrinsics: &[(PlotOccurrenceId, super::root::PlotIntrinsics)],
        text: &crate::text::TextService,
        requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
        prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> crate::Result<()> {
        let start = self.shared_titles_from.slot;
        let producers = &plots[start..start + self.producers.len()];
        let plot = producers[0].source;
        let theme = &crate::text::TextRequestContext::new(&self.appearance, text);
        crate::layout::PreparedTextRequirement::append_plot(
            Some(producers),
            self.parent_guide.as_ref().map(|g| &g.descriptor),
            requirements,
            plot,
            plot.kind(),
            theme,
            &self.address,
            true,
            true,
            true,
            Some(prepared_stage),
            None,
        )?;
        self.append_rail_requirements(plots, plot_intrinsics, theme, requirements, prepared_stage)?;
        self.append_empty_requirements(plot, theme, requirements, prepared_stage)?;
        crate::layout::PreparedTextRequirement::append_preference_metrics(
            requirements,
            theme,
            &self.address,
            prepared_stage,
        )?;
        Ok(())
    }

    pub(crate) fn append_rail_requirements(
        &self,
        plots: &[super::registration::PlotRegistration<'_>],
        intrinsics: &[(PlotOccurrenceId, super::root::PlotIntrinsics)],
        request: &TextRequestContext<'_, '_>,
        requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> crate::Result<()> {
        for (_, id) in &self.producers {
            crate::operation::check()?;
            let registered = &plots[id.slot];
            let local = TextRequestContext::new(&registered.appearance, request.text);
            intrinsics[id.slot]
                .1
                .rail_set()
                .expect("registered facet rails")
                .append_requirements(
                    plots,
                    &local,
                    &registered.scope.address,
                    requirements,
                    stage,
                )?;
        }
        Ok(())
    }

    // Aligned with minima and rectangles; compact producer indices never change.
    fn slots(&self) -> impl Iterator<Item = super::root::GridSlot> + '_ {
        self.producers
            .iter()
            .map(|(slot, _)| *slot)
            .chain(self.empty.iter().map(|cell| cell.slot))
    }

    pub(crate) fn body_minima(
        &self,
        root: &Root<'_>,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<Vec<(f64, f64)>, Error> {
        let panels = &self.producers;
        let operation = &root.operation;
        let mut minima = Vec::new();
        crate::data::source::reserve_source(&mut minima, panels.len())?;
        for (_, id) in panels {
            let registered = root.plot(id)?;
            crate::operation::check()?;
            let theme = &TextRequestContext::new(&registered.appearance, theme.text);
            let mut minimum = crate::layout::interior::intrinsic_body_minimum(
                registered,
                crate::builder::RootFrameDomainInput::Prepared,
                root.plot_intrinsic(&registered.scope.id)?,
                operation,
                theme,
            )?;
            if registered
                .source
                .facet_spec()
                .is_some_and(|spec| spec.get_space().columns())
            {
                // A short scientific window must still fit the strip's
                // longest unbreakable run, including its horizontal padding.
                let cell = registered
                    .scope
                    .numeric_owner
                    .facet
                    .as_ref()
                    .expect("prepared facet occurrence");
                let (hard, _) = rendering::strip_widths(registered.source, cell, theme)?;
                minimum.0 = minimum.0.max(crate::theme::composition::hard(
                    &theme
                        .facet_strip_lengths()?
                        .padding
                        .horizontal()
                        .add_pixels(hard)?,
                )?);
            }
            minima.push(minimum);
        }
        crate::data::source::reserve_source(&mut minima, self.empty.len())?;
        for cell in &self.empty {
            crate::operation::check()?;
            let local = TextRequestContext::new(cell.theme(self), theme.text);
            minima.push(cell.minimum(root.plot(&self.shared_titles_from)?.source, &local)?);
        }
        Ok(minima)
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "track counts are bounded by the observed facet layout"
    )]
    pub(crate) fn grid_minimum(
        &self,
        minima: &[(f64, f64)],
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        let positive_span = crate::layout::canvas::MINIMUM_PANEL_SPAN;
        let mut columns =
            crate::data::source::collect_source((0..self.columns).map(|_| Ok(positive_span)))?;
        let mut rows =
            crate::data::source::collect_source((0..self.rows).map(|_| Ok(positive_span)))?;

        for (slot, hard) in self.slots().zip(minima) {
            columns[slot.0 % self.columns] = columns[slot.0 % self.columns].max(hard.0);
            rows[slot.0 / self.columns] = rows[slot.0 / self.columns].max(hard.1);
        }
        let minimum = (
            columns.iter().sum::<f64>()
                + self.columns.saturating_sub(1) as f64 * theme.facet_gaps()?.column,
            rows.iter().sum::<f64>() + self.rows.saturating_sub(1) as f64 * theme.facet_gaps()?.row,
        );
        if !minimum.0.is_finite() || !minimum.1.is_finite() {
            return Err(Error::Render("facet intrinsic grid span overflowed".into()));
        }
        Ok(minimum)
    }
}

pub(crate) struct FacetScene<'a, 'src> {
    pub(crate) root: &'a Root<'src>,
    pub(crate) measured: &'a crate::orchestrator::plan::MeasuredOwnedPlan,
    pub(crate) placements: &'a crate::canvas::CanvasPlacementContext<'a>,
    pub(crate) picking: Option<&'a std::sync::Mutex<crate::elements::picking::PickCollector>>,
}

impl OwnedFacetPlan {
    pub(crate) fn plots(
        &self,
    ) -> impl ExactSizeIterator<Item = &std::sync::Arc<crate::decorations::plan::MeasuredPlotPlan>>
    {
        self.children.iter().map(|child| &child.plot)
    }

    pub(crate) fn inset_topology<'a>(
        &self,
        root: &'a Root<'_>,
    ) -> crate::Result<&'a PreparedFacetTopology> {
        let registered = root.plot(&self.plot_at(0).plot_id)?;
        let level = registered.scope.inset_partition.expect("mounted facet");
        Ok(root.inset_level(level).facets().expect("row partition"))
    }

    pub(crate) fn plot_at(
        &self,
        index: usize,
    ) -> &std::sync::Arc<crate::decorations::plan::MeasuredPlotPlan> {
        &self.children[index].plot
    }

    pub(crate) fn finish_local(
        &mut self,
        root: &Root<'_>,
        round: &mut crate::layout::kernel::FeedbackRound,
        content_sizing: bool,
    ) -> Result<(), fit::PlanError> {
        for i in 0..self.children.len() {
            let supplier = |slot| {
                self.children
                    .binary_search_by_key(&slot, |child| child.plot.plot_id.slot)
                    .ok()
                    .map(|index| &self.children[index].plot.result)
            };
            self.children[i].borrowed =
                self.children[i].select_borrowed(root, supplier, round, content_sizing)?;
        }
        Ok(())
    }

    pub(crate) fn finish_borrowed<'a>(
        &mut self,
        root: &Root<'_>,
        supplier: impl Fn(usize) -> Option<&'a crate::spec::PlotRenderResult> + Copy,
        round: &mut crate::layout::kernel::FeedbackRound,
        content_sizing: bool,
    ) -> Result<(), crate::layout::fit::PlanError> {
        for child in &mut self.children {
            child.borrowed = child.select_borrowed(root, supplier, round, content_sizing)?;
        }
        Ok(())
    }

    pub(crate) fn report_grid(
        &self,
        root: &Root<'_>,
        measured: &crate::orchestrator::plan::MeasuredOwnedPlan,
        height: f64,
    ) -> Result<crate::layout::LayoutNode, Error> {
        self.report_with(root, height, |index, node| {
            crate::layout::append_inset_report_children(
                root,
                measured,
                &self.plot_at(index).plot_id,
                node,
                height,
            )
        })
    }

    pub(crate) fn report_with(
        &self,
        root: &Root<'_>,
        height: f64,
        mut append: impl FnMut(usize, &mut crate::layout::LayoutNode) -> crate::Result<()>,
    ) -> crate::Result<crate::layout::LayoutNode> {
        use crate::layout::{LayoutNode, LayoutRole, Rect, RectRef};
        let mut grid = LayoutNode::new(
            self.owner.clone(),
            LayoutRole::Grid,
            Rect::from_panel(self.grid, height)?,
            Some(RectRef::panel(self.owner.clone())),
        );
        let count = self.children.len() + self.empty.len();
        crate::data::source::reserve_source(&mut grid.children, count)?;
        let mut empty = self.empty.iter().peekable();
        let mut producers = self.children.iter().enumerate();
        for slot in 0..count {
            crate::operation::check()?;
            if let Some(cell) = empty.next_if(|cell| cell.slot.0 == slot) {
                grid.children.push(cell.report(height)?);
                continue;
            }
            let (index, child) = producers.next().expect("occupied facet slot");
            let registered = root.plot(&child.plot.plot_id)?;
            let mut node = LayoutNode::from_plot(
                &child.plot,
                &child.borrowed.rails,
                registered.source,
                Rect::from_panel(child.cell, height)?,
                height,
            )?;
            if index != 0 || self.parent_guide.is_none() {
                if let Some((_, guide)) = &child.legend {
                    node.children
                        .push(guide.report_node(&child.plot.panel_path, height, false)?);
                }
            }
            for (index, strip) in child.strips.iter().enumerate() {
                node.children
                    .push(crate::layout::LayoutNode::text_decoration(
                        &child.plot.panel_path,
                        LayoutRole::FacetStrip,
                        index,
                        strip.bounds,
                        strip.text.placement,
                        &strip.text.plan,
                        height,
                    )?);
            }
            append(index, &mut node)?;
            grid.children.push(node);
        }
        if let Some((_, guide)) = &self.parent_guide {
            grid.children
                .push(guide.report_node(&self.owner, height, true)?);
        }
        Ok(grid)
    }

    #[expect(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        reason = "the legacy parent adapter keeps complete-frame guide trials explicit"
    )]
    pub(crate) fn measure(
        source: &PlotDescription,
        root: &Root<'_>,
        topology: &PreparedFacetTopology,
        measurement: super::assignment::RootAssignment,
        theme: &TextRequestContext<'_, '_>,
        round: &mut crate::layout::kernel::FeedbackRound,
        children: &mut crate::decorations::plan::children::ChildPlans,
        content_sizing: bool,
        assigned: Option<crate::layout::PixelRect>,
    ) -> Result<MeasuredOwnedPlan, crate::layout::fit::PlanError> {
        let kind = source.kind();
        if !source.significance_annotations().is_empty()
            && !kind.supports_significance_annotations()
        {
            return Err(Error::Data(
                format!("significance annotations are not supported for {kind:?}").into(),
            )
            .into());
        }

        let panels = topology.producers.as_slice();
        let [horizontal_axis_label, vertical_axis_label] = topology.axis_labels(root)?;
        let parent = FitScope::new(&topology.address, 0);
        let (width, height) = measurement.measurement_size.layout_dimensions()?;
        let mut canvas_layout = planning::canvas_layout(
            source,
            assigned.unwrap_or_else(|| crate::layout::PixelRect::new(0., width, 0., height)),
            &parent,
            theme,
            horizontal_axis_label.as_ref(),
            vertical_axis_label.as_ref(),
            round,
        )?;
        let mut outer = canvas_layout.panel_box;
        round.observe_canvas(&canvas_layout)?;
        theme.text.prepared_font_environment()?;
        data::parent_orders(source, kind)?;
        let inputs = space::GridInputs::new(root, topology, theme, round)?;
        let provisional_content = content_sizing.then_some(tracks::ContentSizing {
            root,
            windows: [source.x_axis_spec(), source.y_axis_spec()]
                .map(|axis| axis.window.map(crate::layout::RawWindow::pair)),
            round,
            natural_width: false,
            natural_height: false,
        });
        let provisional = fit::measured(tracks::allocate(
            outer,
            &inputs,
            &[],
            theme,
            &parent.child(crate::layout::AddressRole::FacetGrid, 0)?,
            provisional_content.as_ref(),
        ))?
        .cells;
        let facet_scales = source.facet_scales_spec();

        let preflight = legend::preflight_coordinated_panels(
            source,
            root,
            &measurement,
            panels,
            &provisional,
            theme,
            children,
            round,
        )?;
        let [fix_x, fix_y] = facet_scales.shared();
        let horizontal = legend::resolve_shared_facet_axis(&preflight, fix_x, true)?;
        let vertical = legend::resolve_shared_facet_axis(&preflight, fix_y, false)?;
        let windows = planning::feedback_domains(
            source,
            root,
            panels,
            [horizontal, vertical],
            facet_scales,
            round,
        )?;
        let discrete_guide = topology
            .parent_guide
            .as_ref()
            .map(|guide| &guide.descriptor);
        let position = source.legend_position_spec();
        let automatic = position == LegendPosition::Auto && discrete_guide.is_some();
        let automatic_edges = [
            LegendPosition::OutsideRight,
            LegendPosition::OutsideTop,
            LegendPosition::OutsideBottom,
            LegendPosition::OutsideLeft,
        ];
        let edges = if automatic {
            &automatic_edges[..]
        } else {
            std::slice::from_ref(&position)
        };
        let owner = topology
            .address
            .child(crate::decorations::legend::address_role(position), 0)?;
        let mut minimum = topology.grid_minimum(&inputs.minima, theme)?;
        // The guide and grid share one containing frame. Reserve the consumed
        // column/row gutters before measuring flow, not after fixing its width.
        let grid_owner = topology
            .address
            .child(crate::layout::AddressRole::FacetGrid, 0)?;
        let mut columns = Vec::new();
        crate::data::source::reserve_source(&mut columns, topology.columns)?;
        columns.resize(topology.columns, [0.0_f64; 2]);
        let mut rows = Vec::new();
        crate::data::source::reserve_source(&mut rows, topology.rows)?;
        rows.resize(topology.rows, [0.0_f64; 2]);
        for (index, (slot, _)) in panels.iter().enumerate() {
            let address = grid_owner.child(
                crate::layout::AddressRole::FacetCell,
                u32::try_from(index)
                    .map_err(|_| Error::Render("facet address overflowed".into()))?,
            )?;
            let [left, right, bottom, top] = round.assigned_axis_gutters(&address);
            columns[slot.0 % topology.columns][0] = columns[slot.0 % topology.columns][0].max(left);
            columns[slot.0 % topology.columns][1] =
                columns[slot.0 % topology.columns][1].max(right);
            rows[slot.0 / topology.columns][0] = rows[slot.0 / topology.columns][0].max(bottom);
            rows[slot.0 / topology.columns][1] = rows[slot.0 / topology.columns][1].max(top);
        }
        minimum.0 += columns.iter().flatten().sum::<f64>();
        minimum.1 += rows.iter().flatten().sum::<f64>();
        let baseline = if automatic
            || (discrete_guide.is_some() && crate::decorations::plan::is_outside(position))
        {
            planning::shared_axis_requirements(
                &topology.address,
                horizontal_axis_label.as_ref(),
                vertical_axis_label.as_ref(),
                theme,
                canvas_layout.panel_box,
            )?
        } else {
            [0.0; 4]
        };
        let mut first_miss = None;
        for (edge_index, &edge) in edges.iter().enumerate() {
            let outside = discrete_guide.is_some() && crate::decorations::plan::is_outside(edge);
            let mut compact_changes = true;
            'trial: for compact in [false, true] {
                if compact && (!outside || !compact_changes) {
                    continue;
                }
                let ordinal = u32::try_from(edge_index * 2 + usize::from(compact))
                    .map_err(|_| Error::Render("facet guide ordinal overflowed".into()))?;
                let scope = FitScope::new(&topology.address, ordinal);
                let guide_scope = FitScope::new(&owner, ordinal);
                let (reserved_outer, mut outside_legend) = if outside {
                    round.claim_guide_trial(&owner, if automatic { 8 } else { 2 }, ordinal)?;
                    let horizontal = matches!(
                        edge,
                        LegendPosition::OutsideTopLeft
                            | LegendPosition::OutsideTop
                            | LegendPosition::OutsideTopRight
                            | LegendPosition::OutsideBottomLeft
                            | LegendPosition::OutsideBottom
                            | LegendPosition::OutsideBottomRight
                    );
                    let gap = crate::decorations::legend::Legend::outside_gap(
                        discrete_guide.expect("contributing facet guide"),
                        theme,
                    )?;
                    let frame =
                        crate::decorations::plan::AssignedGuideFrame::new(edge, minimum, gap);
                    let available = frame.available(canvas_layout.panel_box, [0.0; 4]);
                    let guide = match crate::decorations::legend::Legend::measure_assigned(
                        std::sync::Arc::clone(discrete_guide.expect("contributing facet guide")),
                        (available.0, (!content_sizing).then_some(available.1)),
                        crate::decorations::legend::GuidePlacement::Outside { horizontal },
                        compact,
                        theme,
                        &mut compact_changes,
                        &guide_scope,
                    )? {
                        FitOutcome::Measured(guide) => guide,
                        FitOutcome::Miss(reason) => {
                            FitFailure::retain_least(&mut first_miss, reason);
                            continue;
                        }
                    };
                    if content_sizing {
                        let gap = guide.metrics.outside_gap;
                        let grid_width = canvas_layout.panel_box.width()
                            - if horizontal {
                                0.0
                            } else {
                                guide.allocation_width() + gap
                            };
                        let height = match sizing::grid_height(
                            root, &inputs, windows, theme, round, grid_width,
                        )? {
                            FitOutcome::Measured(height) => height,
                            FitOutcome::Miss(reason) => {
                                FitFailure::retain_least(&mut first_miss, reason);
                                continue;
                            }
                        };
                        let height = if horizontal {
                            height + guide.allocation_height() + gap
                        } else {
                            height.max(guide.allocation_height())
                        };
                        let height = crate::layout::kernel::root_dimension(
                            canvas_layout.height_for_body(height, theme)?,
                        )?;
                        canvas_layout = planning::canvas_layout(
                            source,
                            crate::layout::PixelRect::new(0., width, 0., f64::from(height)),
                            &parent,
                            theme,
                            horizontal_axis_label.as_ref(),
                            vertical_axis_label.as_ref(),
                            round,
                        )?;
                    }
                    match crate::decorations::plan::place_outside_legend(
                        guide,
                        edge,
                        canvas_layout.panel_box,
                        minimum,
                        &scope,
                    )? {
                        FitOutcome::Measured((panel, guide)) => (panel, Some(guide)),
                        FitOutcome::Miss(reason) => {
                            FitFailure::retain_least(&mut first_miss, reason);
                            continue;
                        }
                    }
                } else {
                    if content_sizing {
                        let height = fit::measured(sizing::grid_height(
                            root,
                            &inputs,
                            windows,
                            theme,
                            round,
                            canvas_layout.panel_box.width(),
                        ))?;
                        let height = crate::layout::kernel::root_dimension(
                            canvas_layout.height_for_body(height, theme)?,
                        )?;
                        canvas_layout = planning::canvas_layout(
                            source,
                            crate::layout::PixelRect::new(0., width, 0., f64::from(height)),
                            &parent,
                            theme,
                            horizontal_axis_label.as_ref(),
                            vertical_axis_label.as_ref(),
                            round,
                        )?;
                    }
                    (canvas_layout.panel_box, None)
                };
                if outside {
                    let measured = match fit::outcome(planning::shared_axis_requirements(
                        &topology.address,
                        horizontal_axis_label.as_ref(),
                        vertical_axis_label.as_ref(),
                        theme,
                        reserved_outer,
                    ))? {
                        FitOutcome::Measured(insets) => insets,
                        FitOutcome::Miss(reason) => {
                            FitFailure::retain_least(&mut first_miss, reason);
                            continue 'trial;
                        }
                    };
                    if reserved_outer.width() - (measured[0] - baseline[0]).max(0.0) < minimum.0
                        || reserved_outer.height() - (measured[2] - baseline[2]).max(0.0)
                            < minimum.1
                    {
                        FitFailure::retain_least(
                            &mut first_miss,
                            scope
                                .child(crate::layout::AddressRole::FacetGrid, 0)?
                                .failure(
                                    FitKind::TrackOrResidual,
                                    "shared facet titles leave insufficient assigned grid space",
                                ),
                        );
                        continue;
                    }
                }
                let checkpoint = round.begin_trial()?;
                round.observe_count(edge as usize)?;
                round.observe_count(usize::from(compact))?;
                outer = match fit::outcome(planning::reserve_rewrapped_shared_axis_titles(
                    &topology.address,
                    horizontal_axis_label.as_ref(),
                    vertical_axis_label.as_ref(),
                    theme,
                    canvas_layout.panel_box,
                    reserved_outer,
                    round,
                ))? {
                    FitOutcome::Measured(outer) => outer,
                    FitOutcome::Miss(reason) => {
                        round.record_failure(reason)?;
                        if let TrialOutcome::Miss(reason) = round.finish_trial(checkpoint) {
                            FitFailure::retain_least(&mut first_miss, reason);
                        }
                        continue;
                    }
                };
                let shared_axis_origin = position_shared_axis_guides(
                    edge,
                    canvas_layout.panel_box,
                    reserved_outer,
                    outer,
                    outside_legend.as_mut(),
                );
                let measured = planning::native_parent(
                    source,
                    root,
                    &measurement,
                    &inputs,
                    windows,
                    outer,
                    theme,
                    round,
                    &preflight,
                    &provisional,
                    outside,
                    discrete_guide,
                    &scope,
                    children,
                    content_sizing,
                )?;
                let planning::PlannedGrid {
                    mut children,
                    mut empty,
                } = match measured {
                    FitOutcome::Measured(value) => value,
                    FitOutcome::Miss(failure) => {
                        round.record_failure(failure)?;
                        if let TrialOutcome::Miss(failure) = round.finish_trial(checkpoint) {
                            FitFailure::retain_least(&mut first_miss, failure);
                        }
                        continue;
                    }
                };
                match round.finish_trial(checkpoint) {
                    TrialOutcome::Miss(reason) => {
                        FitFailure::retain_least(&mut first_miss, reason);
                        continue;
                    }
                    _outcome @ (TrialOutcome::Fit | TrialOutcome::Provisional) => {}
                }
                let mut strip_text = Vec::new();
                crate::render::backend::reserve_text_records(
                    &mut strip_text,
                    panels.len() + empty.len(),
                )?;
                for child in &children {
                    let registered = &root.plots[child.plot.plot_id.slot];
                    strip_text.push(rendering::plan_facet_strip(
                        registered.source,
                        registered
                            .scope
                            .numeric_owner
                            .facet
                            .as_ref()
                            .expect("prepared facet occurrence"),
                        &registered.scope.address,
                        child.cell,
                        &TextRequestContext::new(&registered.appearance, theme.text),
                    )?);
                }
                for cell in &mut empty {
                    strip_text.push(std::mem::take(&mut cell.strips));
                }
                for role in 0..2 {
                    let members = crate::data::source::collect_source(
                        strip_text
                            .iter()
                            .enumerate()
                            .flat_map(|(panel, parts)| {
                                parts
                                    .iter()
                                    .enumerate()
                                    .filter(move |(part, _)| {
                                        if parts.len() == 1 {
                                            role == 1
                                        } else {
                                            *part == role
                                        }
                                    })
                                    .map(move |(part, _)| (panel, part))
                            })
                            .map(Ok),
                    )?;
                    let mut text = crate::data::source::collect_source(
                        members
                            .iter()
                            .map(|&(panel, part)| Ok(strip_text[panel][part].text.clone())),
                    )?;
                    crate::layout::text::font_fit::uniform_placed(
                        theme,
                        &mut text,
                        &parent.child(crate::layout::AddressRole::FacetHeader, role)?,
                    )?;
                    for (&(panel, part), text) in members.iter().zip(text) {
                        strip_text[panel][part].text = text;
                    }
                }
                for cell in empty.iter_mut().rev() {
                    cell.strips = strip_text.pop().expect("measured empty strip");
                }
                let mut legends = Vec::new();
                let mut strip_layers = Vec::new();
                theme.text.prepared_font_environment()?;

                crate::data::source::reserve_source(&mut legends, panels.len())?;
                crate::data::source::reserve_source(&mut strip_layers, panels.len())?;
                for (index, ((slot, _), child)) in panels.iter().zip(&children).enumerate() {
                    let panel = &child.plot;
                    let registered = &root.plots[child.plot.plot_id.slot];
                    let scope = registered
                        .scope
                        .render_name
                        .as_deref()
                        .expect("facet scope");
                    let mut legend_layer = crate::data::source::copy_source_string(scope)?;
                    crate::data::source::reserve_source_string(&mut legend_layer, "-legend".len())?;
                    legend_layer.push_str("-legend");
                    let legend = if index == 0 {
                        outside_legend.as_ref().or(panel.legend.as_ref())
                    } else {
                        panel.legend.as_ref()
                    };
                    legends.push(
                        legend
                            .map(|legend| legend.legend.select(legend.bounds))
                            .transpose()?
                            .map(|legend| (legend_layer, legend)),
                    );
                    let mut layer = String::new();
                    crate::data::source::reserve_source_string(&mut layer, 32)?;
                    write!(layer, "facet-strip-{}", slot.0).expect("reserved index");
                    strip_layers.push(layer);
                }
                let size = measurement.measurement_size.finish_height(
                    canvas_layout.panel_box.y1 + canvas_layout.insets.top,
                    content_sizing,
                )?;
                let shared_axis_text = rendering::plan_shared_facet_axis_labels(
                    &topology.address,
                    horizontal_axis_label.as_ref(),
                    vertical_axis_label.as_ref(),
                    outer,
                    shared_axis_origin,
                    theme,
                )?;
                let parent_guide = if outside_legend.is_some() {
                    legends.first_mut().and_then(Option::take)
                } else {
                    None
                };
                for (((child, strips), strip_layer), legend) in children
                    .iter_mut()
                    .zip(strip_text)
                    .zip(strip_layers)
                    .zip(legends)
                {
                    child.strips = strips;
                    child.strip_layer = strip_layer;
                    child.legend = legend;
                }
                let mut plan = Self {
                    owner: topology.owner.clone(),
                    picking: root.operation.pick_collector.clone(),
                    grid: outer,
                    shared_axis_origin,
                    children,
                    empty,
                    shared_titles: shared_axis_text,
                    guide_placement: outside_legend
                        .as_ref()
                        .map(|guide| guide.legend.placement()),
                    parent_guide,
                };
                if assigned.is_none() {
                    plan.finish_local(root, round, content_sizing)?;
                }
                plan.observe_arranged(
                    &grid_owner,
                    [horizontal_axis_label.as_ref(), vertical_axis_label.as_ref()],
                    outside_legend.as_ref(),
                    round,
                )?;
                return Ok(MeasuredOwnedPlan {
                    measurement,
                    size,
                    frame: canvas_layout.into_shared(),
                    root_paint: theme.surfaces.canvas_root,
                    content: MeasuredRootContent::Facets(plan),
                    inset_levels: Vec::new(),
                    inset_roots: crate::orchestrator::insets::InsetRootIndex::default(),
                });
            }
        }
        Err(first_miss
            .unwrap_or_else(|| {
                FitScope::new(&owner, 0).failure(
                    FitKind::LegendOrGuide,
                    "facet containing frame cannot fit its guide",
                )
            })
            .into())
    }

    fn observe_arranged(
        &self,
        grid_owner: &crate::layout::ComponentAddress,
        labels: [Option<&crate::Text>; 2],
        outside_legend: Option<&ResolvedLegend>,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        use crate::decorations::legend::discrete::scoped::GuideAllocation;

        round.begin_owner(grid_owner)?;
        round.observe_box(self.grid)?;
        for label in labels.into_iter().flatten() {
            round.observe_authored_text(label)?;
        }
        round.observe_number(self.shared_axis_origin.0)?;
        round.observe_number(self.shared_axis_origin.1)?;
        round.observe_count(self.children.len())?;
        for (index, child) in self.children.iter().enumerate() {
            let plan = &child.plot;
            round.observe_box(plan.panel_box)?;
            let legend = if index == 0 {
                outside_legend.or(plan.legend.as_ref())
            } else {
                plan.legend.as_ref()
            };
            round.observe_count(usize::from(legend.is_some()))?;
            if let Some(legend) = legend {
                let available_width = match (
                    index,
                    outside_legend,
                    plan.selected.guide.allocation.as_ref(),
                ) {
                    (0, Some(parent), _) => parent.legend.available_width(),
                    (_, _, Some(GuideAllocation::Width(width)))
                        if crate::decorations::plan::is_outside(plan.selected.guide.edge) =>
                    {
                        *width
                    }
                    _ => legend.legend.available_width(),
                };
                legend.observe_feedback(round, available_width)?;
            }
        }
        rendering::observe_arranged_chrome(self, round)
    }

    pub(crate) fn render_frame(
        &self,
        source: &PlotDescription,
        frame: &crate::layout::RootFramePlan,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        rendering::render_scene(source, source.kind(), self, frame, backend)
    }

    pub(crate) fn render(
        &self,
        source: &PlotDescription,
        frame: &crate::layout::RootFramePlan,
        backend: &mut dyn Backend,
        scene: &FacetScene<'_, '_>,
    ) -> Result<(), Error> {
        self.render_frame(source, frame, backend)?;
        if !source.insets_spec().is_empty() || !source.floating_components_spec().is_empty() {
            for plot in self.plots() {
                scene.placements.defer_plot(source, plot, backend)?;
                super::insets::render_parent_insets(
                    scene.root,
                    scene.measured,
                    &plot.plot_id,
                    plot.result.layout.projection.panel_box(),
                    scene.placements,
                    backend,
                    scene.picking,
                )?;
            }
            scene.placements.defer_plot_connectors(
                scene.root,
                &self.plot_at(0).plot_id,
                frame.panel_box,
                backend,
            )?;
        }
        Ok(())
    }
}

fn position_shared_axis_guides(
    position: LegendPosition,
    canvas_panel: crate::layout::PixelRect,
    reserved_outer: crate::layout::PixelRect,
    outer: crate::layout::PixelRect,
    legend: Option<&mut ResolvedLegend>,
) -> (f64, f64) {
    let mut origin = (outer.x0, outer.y0);
    let Some(legend) = legend else {
        return origin;
    };
    let extra_left = outer.x0 - reserved_outer.x0;
    let extra_bottom = outer.y0 - reserved_outer.y0;
    match position {
        LegendPosition::OutsideLeftTop
        | LegendPosition::OutsideLeft
        | LegendPosition::OutsideLeftBottom => {
            origin.0 = canvas_panel.x0 + extra_left;
            legend.bounds = legend.bounds.translated(extra_left, 0.0);
        }
        LegendPosition::OutsideBottomLeft
        | LegendPosition::OutsideBottom
        | LegendPosition::OutsideBottomRight => {
            origin.1 = canvas_panel.y0 + extra_bottom;
            legend.bounds = legend.bounds.translated(0.0, extra_bottom);
        }
        _ => {}
    }
    origin
}

#[cfg(test)]
mod feedback_tests {
    use super::*;

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the production regression compares free and fixed scales through complete cached and uncached roots"
    )]
    fn dirty_facet_child_reuses_only_independent_neighbors_with_exact_output() {
        use crate::decorations::plan::children::{CHILD_MEASUREMENTS, DISABLE_CHILD_REUSE};
        use crate::layout::{AddressRole, ComponentAddress};
        let owner = ComponentAddress::root()
            .child(AddressRole::FacetCell, 0)
            .unwrap();
        let neighbor = ComponentAddress::root()
            .child(AddressRole::FacetCell, 1)
            .unwrap();
        for scales in [FacetScales::Free, FacetScales::Fixed] {
            let source = Plot::scatter(
                crate::NumericValues::new("x", [0.0, 1.0, 0.0, 1.0]),
                crate::NumericValues::new("y", [0.0, 1.0, 1.0, 0.0]),
            )
            .facet(
                crate::layout::FacetSpec::column(
                    crate::CategoryValues::new("facet", ["first", "first", "second", "second"])
                        .unwrap(),
                )
                .scales(scales),
            )
            .x_ticks(vec![
                crate::layout::AxisTick::new(0.0, "zero"),
                crate::layout::AxisTick::new(1.0, "one"),
            ])
            .text_annotation(
                crate::elements::PlotTextAnnotation::new(
                    crate::coordinates::DataAreaCorner::TopLeft,
                    "annotation",
                )
                .unwrap()
                .target(crate::elements::ViewTarget::each()),
            )
            .legend(crate::guides::LegendPolicy::Hidden)
            .size(1200, 800)
            .erase();
            let mut expected = None;
            for disabled in [true, false] {
                DISABLE_CHILD_REUSE.with(|value| value.set(disabled));
                CHILD_MEASUREMENTS.with(|events| events.borrow_mut().clear());
                let appearance = crate::Theme::publication().resolve().unwrap();
                let mut calls = 0;
                let mut retained_neighbor = None;
                let root = crate::layout::plan_root(
                    source.description().sizing_request(),
                    |stage| {
                        let (registry, composition) = crate::plots::shared_x::prepare_plot(
                            source.description(),
                            &stage.operation(),
                            &appearance,
                        )?;
                        super::super::complete_prepared_plot_for_test(
                            source.description(),
                            appearance,
                            registry,
                            composition,
                            stage,
                        )
                    },
                    |prepared, assigned, round| {
                        calls += 1;
                        let super::super::root::PreparedComposition::Facets(topology) =
                            &prepared.composition
                        else {
                            panic!("facet topology")
                        };
                        let theme = prepared.request();
                        let mut caches = prepared.caches.borrow_mut();
                        let children = &mut caches.children;
                        let plan = OwnedFacetPlan::measure(
                            source.description(),
                            prepared,
                            topology,
                            prepared
                                .assignment_factory()
                                .assign(assigned.assigned_size()?),
                            &theme,
                            round,
                            children,
                            false,
                            None,
                        )
                        .map_err(crate::layout::fit::PlanError::into_error)?;
                        let MeasuredRootContent::Facets(content) = &plan.content else {
                            panic!("measured facet content")
                        };
                        for (index, (child, registered)) in
                            content.children.iter().zip(&prepared.plots).enumerate()
                        {
                            assert_eq!(child.plot.plot_id, registered.scope.id);
                            assert_eq!(child.plot.selected.plot_id, child.plot.plot_id);
                            assert_eq!(
                                registered.scope.address,
                                crate::layout::ComponentAddress::root()
                                    .child(
                                        crate::layout::AddressRole::FacetCell,
                                        u32::try_from(index).unwrap()
                                    )
                                    .unwrap()
                            );
                        }
                        if calls == 2 {
                            retained_neighbor =
                                Some(std::sync::Arc::clone(&content.children[1].plot));
                            round.request_domain(
                                &owner,
                                &owner,
                                crate::layout::kernel::FeedbackKind::AutomaticDomainX,
                                (-1.0, 2.0),
                            )?;
                        } else if calls == 3 {
                            assert_eq!(
                                std::sync::Arc::ptr_eq(
                                    retained_neighbor.as_ref().unwrap(),
                                    &content.children[1].plot
                                ),
                                !disabled && scales == FacetScales::Free
                            );
                        }
                        children.finish_round(round);
                        Ok(crate::layout::MeasuredLayout::new(
                            assigned.assigned_size()?,
                            plan,
                        ))
                    },
                    |prepared, assigned, plan, stage| {
                        let MeasuredRootContent::Facets(content) = &plan.content else {
                            panic!("measured facet content")
                        };
                        let (width, height) = assigned.dimensions()?;
                        let panels = content
                            .children
                            .iter()
                            .map(|child| {
                                let panel = &child.plot;
                                let layout = &panel.result.layout;
                                let bounds = layout.projection.panel_box();
                                (
                                    panel.panel_box,
                                    layout.projection.x_range(),
                                    layout.projection.y_range(),
                                    layout.x_axis.ticks.clone(),
                                    layout.y_axis.ticks.clone(),
                                    panel
                                        .result
                                        .panel_text
                                        .iter()
                                        .map(|annotation| {
                                            (
                                                annotation.bounds_in(bounds),
                                                annotation.placement_in(bounds),
                                                annotation.text_plan.clone(),
                                            )
                                        })
                                        .collect::<Vec<_>>(),
                                )
                            })
                            .collect::<Vec<_>>();
                        let verifier = prepared.sealed_verifier()?;
                        let replay = crate::orchestrator::capture_calls(
                            assigned,
                            &verifier,
                            stage,
                            None,
                            crate::text::target::LayoutTexts::default(),
                            None,
                            |backend| {
                                rendering::render_scene(
                                    source.description(),
                                    source.description().kind(),
                                    content,
                                    &plan.frame,
                                    backend,
                                )?;
                                Ok(None)
                            },
                        )?;
                        crate::orchestrator::validate_text_replay_plan(
                            width,
                            height,
                            &replay,
                            "facet child reuse test",
                        )?;
                        let text = replay
                            .retained_text()
                            .into_iter()
                            .map(|(placement, text)| (placement, text.clone()))
                            .collect::<Vec<_>>();
                        for source in ["annotation", "zero", "one"] {
                            assert!(text.iter().any(|(_, plan)| plan.source == source));
                        }
                        let mut svg = replay.take_svg_backend()?;
                        replay.replay(width, height, &mut svg, "facet child reuse test")?;
                        Ok((svg.into_bytes()?, text, panels))
                    },
                )
                .unwrap();
                DISABLE_CHILD_REUSE.with(|value| value.set(false));
                assert_eq!(calls, 3);
                CHILD_MEASUREMENTS.with(|events| {
                    let events = events.borrow();
                    assert!(events.iter().all(|(_, phase)| *phase != "layout"));
                    for phase in ["probe", "panel"] {
                        assert_eq!(
                            events
                                .iter()
                                .filter(|(address, stage)| address == &owner && *stage == phase)
                                .count(),
                            3,
                            "dirty {phase}"
                        );
                        assert_eq!(
                            events
                                .iter()
                                .filter(|(address, stage)| address == &neighbor && *stage == phase)
                                .count(),
                            if disabled || (scales == FacetScales::Fixed && phase != "probe") {
                                3
                            } else {
                                2
                            },
                            "neighbor {phase}"
                        );
                    }
                });
                if let Some(expected) = &expected {
                    assert_eq!(root.plan(), expected);
                } else {
                    expected = Some(root.plan().clone());
                }
            }
        }
    }
}
