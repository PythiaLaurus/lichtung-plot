//! Canvas Grid tracks use the same quantized allocator as facet and TextPanel
//! owners while keeping each Plot's theme and declared sparse coordinates.

use super::{CanvasHeader, CanvasHeaderPlan};
use crate::decorations::legend::discrete::scoped::{GuideAllocation, GuideUse};
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{
    allocate_cut_axis, allocate_grid_axis, nearest_spatial_quanta, normalize_local_tracks,
    CutAxisKind, CutRequirement, FitKind, GridRequirement, TrackSpec,
};
use crate::layout::text::placement;
use crate::layout::{AddressRole, ComponentAddress, PixelRect, PositionComponent};
use crate::orchestrator::registration::PlotRegistration;
use crate::orchestrator::root::{CanvasHeaderRole, Root};
use crate::render::backend::PlacedText;
use crate::Error;

#[expect(
    clippy::cast_precision_loss,
    reason = "Canvas tracks are bounded by exact public u32 dimensions"
)]
fn pixels(quanta: i64) -> f64 {
    quanta as f64 / 1024.0
}

fn place_header(
    plan: crate::layout::ResolvedTextPlan,
    region: PixelRect,
    scope: &FitScope,
) -> Result<FitOutcome<PlacedText>, Error> {
    let (placement, _) =
        placement::place_block(&plan, region, crate::text::TextAlignment::Center, None)?;
    Ok(
        match fit::outcome(placement::contain(plan, placement, region, scope))? {
            FitOutcome::Measured(plan) => FitOutcome::Measured(PlacedText { plan, placement }),
            FitOutcome::Miss(reason) => FitOutcome::Miss(reason),
        },
    )
}

fn required(value: f64) -> Result<i64, Error> {
    nearest_spatial_quanta(crate::layout::kernel::required_length(value)?)
}

fn checked(value: i128) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::Render("Canvas track arithmetic overflowed".into()))
}

fn interior_insets(insets: &[[i64; 2]], start: usize, span: usize, rows: bool) -> i128 {
    let trailing = usize::from(!rows);
    (start..start + span - 1)
        .map(|index| {
            i128::from(insets[index][trailing]) + i128::from(insets[index + 1][1 - trailing])
        })
        .sum()
}

fn declared_headers<'a>(
    root: &'a Root<'_>,
    role: CanvasHeaderRole,
    declarations: &'a [CanvasHeader],
) -> impl Iterator<Item = &'a CanvasHeader> {
    root.canvas_topology()
        .headers
        .iter()
        .filter(move |source| {
            matches!(
                (&source.role, &role),
                (CanvasHeaderRole::Column, CanvasHeaderRole::Column)
                    | (CanvasHeaderRole::Row, CanvasHeaderRole::Row)
                    | (CanvasHeaderRole::RowTitle, CanvasHeaderRole::RowTitle)
            )
        })
        .map(move |source| &declarations[source.declaration])
}

fn plot_minimum(
    registered: &PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    title: crate::decorations::title_block::plan::RootTitleBlockIntrinsics,
    theme: &crate::text::TextRequestContext<'_, '_>,
    ranges: [(f64, f64); 2],
) -> Result<(f64, f64), Error> {
    let mut hard = crate::layout::interior::intrinsic_body_minimum_for_ranges(
        registered,
        intrinsic,
        operation,
        theme,
        Some(ranges),
    )?;
    let sources = registered.source.prose();
    hard.1 = crate::decorations::title_block::plan::RootTitleBlockPlan::minimum_height(
        theme, sources, hard.1,
    )?;
    let title = title.widths().0;
    hard.0 = hard.0.max(if sources.iter().any(Option::is_some) {
        theme.root_outer_width(title)?
    } else {
        title
    });
    Ok(hard)
}

#[expect(
    clippy::too_many_arguments,
    reason = "resolving one axis minimum shares ordinary track and cut-axis inputs"
)]
fn minimum_axis_span(
    count: usize,
    gap: i64,
    axis_cuts: &[PositionComponent],
    kind: CutAxisKind,
    origin_q: i64,
    requirements: &[GridRequirement<'_>],
    cut_requirements: &[CutRequirement<'_>],
    scope: &FitScope,
) -> Result<FitOutcome<f64>, Error> {
    if !axis_cuts.is_empty() {
        let mut zero_insets = Vec::new();
        fit::reserve(&mut zero_insets, count, "Canvas cut minimum insets")?;
        zero_insets.resize(count, [0_i64; 2]);
        return Ok(
            match allocate_cut_axis(
                kind,
                axis_cuts,
                origin_q,
                None,
                gap,
                &zero_insets,
                cut_requirements,
                None,
                &[],
                scope,
            )? {
                FitOutcome::Measured(assignment) => FitOutcome::Measured(pixels(assignment.total)),
                FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            },
        );
    }
    let base = crate::data::source::collect_source((0..count).map(|_| {
        Ok(TrackSpec {
            min: 0,
            preferred: 0,
            max: None,
            flexible: false,
        })
    }))?;
    Ok(
        match allocate_grid_axis(
            &base,
            requirements,
            None,
            [0, 0],
            gap,
            None,
            &[],
            true,
            scope,
        )? {
            FitOutcome::Measured(assignment) => {
                let sum = assignment
                    .sizes
                    .iter()
                    .map(|&value| i128::from(value))
                    .sum::<i128>()
                    + i128::from(gap)
                        * i128::try_from(count.saturating_sub(1))
                            .map_err(|_| Error::Render("Canvas minimum gap overflow".into()))?;
                FitOutcome::Measured(pixels(checked(sum)?))
            }
            FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
        },
    )
}

fn owner_hard_minimum(
    placements: &super::placement::Placements,
    root: &Root<'_>,
    round: &crate::layout::kernel::FeedbackRound,
    request: &crate::text::TextRequestContext<'_, '_>,
    index: usize,
    address: &ComponentAddress,
) -> Result<Option<(f64, f64)>, Error> {
    if let Some(registered) = root.canvas_plot(index) {
        return Ok(Some(plot_minimum(
            registered,
            root.plot_intrinsic(&registered.scope.id)?,
            &root.operation,
            root.canvas_prose(&registered.scope.id),
            &crate::text::TextRequestContext::new(&registered.appearance, request.text),
            super::sizing::axis_inputs(root, registered, round, false).0,
        )?));
    }
    if let Some((guide, theme)) = root.guide_panel(index) {
        return Ok(Some(guide.intrinsics(&theme)?.0));
    }
    if let Some(super::PanelIntrinsics::Axis(intrinsic)) = root.canvas_panels()[index].as_ref() {
        let cell = address.under_grid(AddressRole::CanvasGrid)?;
        return Ok(Some(
            placements
                .axis(index)
                .expect("prepared axis")
                .minimum(*intrinsic, &cell, round)?,
        ));
    }
    if let Some(super::PanelIntrinsics::Text(text)) = root.canvas_panels()[index].as_ref() {
        return Ok(Some(text.minimum));
    }
    if let Some(super::PanelIntrinsics::Element(element)) = root.canvas_panels()[index].as_ref() {
        return Ok(element.hard_requirement());
    }
    if let Some(image) = placements.fixed(index) {
        return Ok(Some(image.minimum()));
    }
    Ok(placements.reservation(index))
}

pub(super) fn minimum(
    placements: &super::placement::Placements,
    cuts: (&[PositionComponent], &[PositionComponent]),
    origin: (i64, i64),
    root: &Root<'_>,
    round: &crate::layout::kernel::FeedbackRound,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<FitOutcome<(f64, f64)>, Error> {
    let (rows, columns) = placements.shape();
    let owners = crate::data::source::collect_source((0..placements.len()).map(|index| {
        ComponentAddress::root().child(
            AddressRole::CanvasCell,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas minimum owner overflow".into()))?,
        )
    }))?;
    let axis_owners = crate::data::source::collect_source((0..placements.len()).map(|index| {
        placements
            .axis(index)
            .map(|axis| axis.address(&owners[index].under_grid(AddressRole::CanvasGrid)?))
            .transpose()
    }))?;
    let mut requirements = [Vec::new(), Vec::new()];
    let mut cut_requirements = [Vec::new(), Vec::new()];
    for (index, address) in owners.iter().enumerate() {
        let Some(footprint) = placements.footprint(index) else {
            continue;
        };
        let Some(hard) = owner_hard_minimum(placements, root, round, request, index, address)?
        else {
            continue;
        };
        let (cut_address, cut_kind) = match &axis_owners[index] {
            Some(axis_address) => (axis_address, FitKind::Tick),
            None => (address, FitKind::TrackOrResidual),
        };
        for (axis, (start, span, hard)) in [
            (footprint.column, footprint.column_span, hard.0),
            (footprint.row, footprint.row_span, hard.1),
        ]
        .into_iter()
        .enumerate()
        {
            let hard_q = required(hard)?;
            fit::reserve(&mut requirements[axis], 1, "Canvas spanning minimum")?;
            requirements[axis].push(GridRequirement {
                start,
                span,
                hard: hard_q,
                preferred: hard_q,
                fill: true,
                address,
            });
            fit::reserve(&mut cut_requirements[axis], 1, "Canvas cut minimum")?;
            cut_requirements[axis].push(CutRequirement {
                start,
                span,
                hard: hard_q,
                preferred: hard_q,
                kind: cut_kind,
                address: cut_address,
            });
        }
    }
    let gaps = request.canvas_gaps()?;
    let mut result = [0.0; 2];
    for (axis, ((count, axis_cuts), (kind, origin_q))) in [columns, rows]
        .into_iter()
        .zip([cuts.0, cuts.1])
        .zip([
            (CutAxisKind::Columns, origin.0),
            (CutAxisKind::Rows, origin.1),
        ])
        .enumerate()
    {
        let gap = required([gaps.column, gaps.row][axis])?;
        match minimum_axis_span(
            count,
            gap,
            axis_cuts,
            kind,
            origin_q,
            &requirements[axis],
            &cut_requirements[axis],
            scope,
        )? {
            FitOutcome::Measured(span) => result[axis] = span,
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        }
    }
    Ok(FitOutcome::Measured((result[0], result[1])))
}

pub(super) struct CanvasGridAssignment {
    pub owners: Vec<Option<PixelRect>>,
    pub owner_minima: Vec<Option<(f64, f64)>>,
    pub tracks: DeclaredTracks,
    pub headers: Vec<CanvasHeaderPlan>,
    pub row_titles: Vec<CanvasHeaderPlan>,
    pub size: (f64, f64),
    pub content_insets: Vec<[i64; 4]>,
    pub y_upper_clamped: bool,
    pub y_upper_max: Option<f64>,
}

pub(super) struct DeclaredTracks {
    columns: Vec<(f64, f64)>,
    rows: Vec<(f64, f64)>,
}
impl DeclaredTracks {
    pub(super) fn cell(&self, row: usize, column: usize) -> PixelRect {
        let (left, right) = self.columns[column];
        let (bottom, top) = self.rows[row];
        PixelRect::new(left, right, bottom, top)
    }

    pub(super) fn bounds(&self) -> PixelRect {
        PixelRect::new(
            self.columns.first().expect("nonempty columns").0,
            self.columns.last().expect("nonempty columns").1,
            self.rows.last().expect("nonempty rows").0,
            self.rows.first().expect("nonempty rows").1,
        )
    }

    fn owner(&self, footprint: super::placement::Footprint) -> PixelRect {
        PixelRect::new(
            self.columns[footprint.column].0,
            self.columns[footprint.column + footprint.column_span - 1].1,
            self.rows[footprint.row + footprint.row_span - 1].0,
            self.rows[footprint.row].1,
        )
    }
    pub fn observe(&self, round: &mut crate::layout::kernel::FeedbackRound) -> Result<(), Error> {
        for edges in [&self.columns, &self.rows] {
            round.observe_count(edges.len())?;
            for &(lower, upper) in edges {
                round.observe_number(lower)?;
                round.observe_number(upper)?;
            }
        }
        Ok(())
    }
}

pub(super) struct ContentSizing<'a> {
    pub source: &'a super::Canvas,
    pub root: &'a Root<'a>,
    pub output_dimensions: Option<crate::layout::RootSize>,
    pub initial_sizing: bool,
    pub round: &'a crate::layout::kernel::FeedbackRound,
    pub measurements: Option<&'a super::sizing::HeightMeasurements>,
    pub shared_allocation: Option<GuideAllocation>,
    pub natural_width: bool,
    pub natural_height: bool,
}

#[expect(
    clippy::too_many_arguments,
    reason = "the Grid's existing owners and prepared summaries are shared by both measurement phases"
)]
pub(super) fn allocate(
    outer: PixelRect,
    top_origin: i64,
    cuts: (&[PositionComponent], &[PositionComponent]),
    placements: &super::placement::Placements,
    root: &Root<'_>,
    round: Option<&crate::layout::kernel::FeedbackRound>,
    column_headers: &[CanvasHeader],
    row_headers: &[CanvasHeader],
    row_titles: &[CanvasHeader],
    gutters: &[(usize, usize, EdgeSpaceRequirements)],
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_>>,
) -> Result<FitOutcome<CanvasGridAssignment>, Error> {
    Ok(
        match measure(
            outer,
            top_origin,
            cuts,
            placements,
            root,
            round,
            column_headers,
            row_headers,
            row_titles,
            gutters,
            request,
            scope,
            content,
            Phase::Complete,
        )? {
            FitOutcome::Measured(Measurement::Complete(assignment)) => {
                FitOutcome::Measured(assignment)
            }
            FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            FitOutcome::Measured(Measurement::Columns(..)) => unreachable!("complete Grid phase"),
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "natural column width consumes declared cuts, true origin, and header summaries"
)]
pub(super) fn natural_width(
    x_origin: f64,
    cuts: (&[PositionComponent], &[PositionComponent]),
    placements: &super::placement::Placements,
    column_headers: &[CanvasHeader],
    row_headers: &[CanvasHeader],
    row_titles: &[CanvasHeader],
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: &ContentSizing<'_>,
) -> Result<FitOutcome<(f64, Option<f64>)>, Error> {
    if !content.natural_width {
        return Err(Error::Render(
            "natural columns require a natural-width assignment".into(),
        ));
    }
    Ok(
        match measure(
            PixelRect::new(x_origin, x_origin, 0.0, 0.0),
            0,
            cuts,
            placements,
            content.root,
            Some(content.round),
            column_headers,
            row_headers,
            row_titles,
            &[],
            request,
            scope,
            Some(content),
            Phase::Columns,
        )? {
            FitOutcome::Measured(Measurement::Columns(width, upper_max)) => {
                FitOutcome::Measured((width, upper_max))
            }
            FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            FitOutcome::Measured(Measurement::Complete(_)) => {
                unreachable!("column preference phase")
            }
        },
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Columns,
    Complete,
}
enum Measurement {
    Columns(f64, Option<f64>),
    Complete(CanvasGridAssignment),
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one Canvas Grid owns canonical sparse topology, root TextPanels, per-Plot minima, and measured gutters"
)]
fn measure(
    outer: PixelRect,
    top_origin: i64,
    cuts: (&[PositionComponent], &[PositionComponent]),
    placements: &super::placement::Placements,
    root: &Root<'_>,
    round: Option<&crate::layout::kernel::FeedbackRound>,
    column_headers: &[CanvasHeader],
    row_headers: &[CanvasHeader],
    row_titles: &[CanvasHeader],
    gutters: &[(usize, usize, EdgeSpaceRequirements)],
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_>>,
    phase: Phase,
) -> Result<FitOutcome<Measurement>, Error> {
    let (rows, columns) = placements.shape();
    let count = rows
        .checked_mul(columns)
        .ok_or_else(|| Error::Render("Canvas Grid topology overflowed".into()))?;
    if rows == 0
        || columns == 0
        || root.canvas_topology().slots.len() != count
        || root.canvas_panels().len() != count
    {
        return Err(Error::Render(
            "Canvas Grid has mismatched declared slots".into(),
        ));
    }
    let theme = request;

    let gaps = theme.canvas_gaps()?;
    let column_gap = required(gaps.column)?;
    let row_gap = required(gaps.row)?;
    let em = required(
        theme
            .typography
            .composition
            .composition_header
            .get_font_size(),
    )?;
    let header_role = theme.typography.get_composition().get_composition_header();
    let mut row_header_plans = Vec::new();
    crate::layout::fit::reserve(
        &mut row_header_plans,
        row_headers.len(),
        "Canvas row-header plans",
    )?;
    let mut row_header_width = 0.0_f64;
    for header in declared_headers(root, CanvasHeaderRole::Row, row_headers) {
        if header.span == 0
            || header
                .start
                .checked_add(header.span)
                .is_none_or(|end| end > rows)
        {
            return Err(Error::Render(
                "Canvas row header span is outside declared Grid tracks".into(),
            ));
        }
        let appearance = header.text.appearance(header_role).require_single()?;
        let authored = theme.authored(&header.text, appearance)?;
        let (request, display) = authored.bind(theme);
        let plan = placement::reserve_rotation(
            request.measure_appearance_text(
                display,
                appearance,
                header
                    .text
                    .resolved_alignment(crate::text::TextAlignment::Center)
                    .into(),
                "Canvas row header intrinsic",
            )?,
        )?;
        let padding = theme.header_lengths(plan.style.font_size)?.row_header;
        row_header_width = row_header_width.max(crate::theme::composition::hard(
            &padding.horizontal().add_pixels(plan.occupied_size().0)?,
        )?);
        row_header_plans.push((plan, padding));
    }
    let header_outer = outer;
    let outer = PixelRect::new(outer.x0 + row_header_width, outer.x1, outer.y0, outer.y1);
    if outer.width() <= 0.0 && !content.is_some_and(|value| value.natural_width) {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "Canvas row headers leave no width for cell tracks",
        )));
    }
    let mut column_insets = Vec::new();
    let mut row_insets = Vec::new();
    crate::layout::fit::reserve(&mut column_insets, columns, "Canvas column gutters")?;
    crate::layout::fit::reserve(&mut row_insets, rows, "Canvas row gutters")?;
    column_insets.resize(columns, [0_i64; 2]);
    row_insets.resize(rows, [0_i64; 2]);
    if content.is_some_and(|value| value.natural_width) {
        // Natural selection uses the same external gutter columns as assigned
        // layout. Header/body requirements remain inner-track requirements.
        for index in 0..count {
            let Some(registered) = root.canvas_plot(index) else {
                continue;
            };
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, request.text);
            let (left, right) = crate::layout::interior::sizing::horizontal_gutter_preference(
                registered.source,
                Some(registered),
                &root.operation,
                theme,
            )?;
            let footprint = placements.footprint(index).expect("Plot owner");
            column_insets[footprint.column][0] =
                column_insets[footprint.column][0].max(required(left)?);
            let end = footprint.column + footprint.column_span - 1;
            column_insets[end][1] = column_insets[end][1].max(required(right)?);
        }
        for group in &root.canvas_topology().range_groups {
            let aligned = group.iter().fold([0_i64; 2], |maximum, id| {
                let index = usize::try_from(root.plots[id.slot].scope.address.leaf_slot_index())
                    .expect("Canvas slot fits usize");
                let footprint = placements.footprint(index).expect("range group owner");
                [
                    maximum[0].max(column_insets[footprint.column][0]),
                    maximum[1].max(column_insets[footprint.column + footprint.column_span - 1][1]),
                ]
            });
            for id in group {
                let index = usize::try_from(root.plots[id.slot].scope.address.leaf_slot_index())
                    .expect("Canvas slot fits usize");
                let footprint = placements.footprint(index).expect("range group owner");
                column_insets[footprint.column][0] = aligned[0];
                column_insets[footprint.column + footprint.column_span - 1][1] = aligned[1];
            }
        }
    }
    for &(row, column, requirement) in gutters {
        if row >= rows || column >= columns {
            return Err(Error::Render(
                "Canvas gutter lies outside its declared Grid".into(),
            ));
        }
        let Some(footprint) = placements.footprint(row * columns + column) else {
            continue;
        };
        let end_column = column + footprint.column_span - 1;
        let end_row = row + footprint.row_span - 1;
        column_insets[column][0] = column_insets[column][0].max(required(requirement.left)?);
        column_insets[end_column][1] =
            column_insets[end_column][1].max(required(requirement.right)?);
        row_insets[end_row][0] = row_insets[end_row][0].max(required(requirement.bottom)?);
        row_insets[row][1] = row_insets[row][1].max(required(requirement.top)?);
    }
    let grid = ComponentAddress::root().child(AddressRole::CanvasGrid, 0)?;
    let mut owners = Vec::new();
    let mut axis_owners = Vec::new();
    crate::layout::fit::reserve(&mut owners, count, "Canvas cell owners")?;
    crate::layout::fit::reserve(&mut axis_owners, count, "Canvas axis owners")?;
    for index in 0..count {
        let cell = grid.child(
            AddressRole::CanvasCell,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas cell address overflowed".into()))?,
        )?;
        axis_owners.push(
            placements
                .axis(index)
                .map(|axis| axis.address(&cell))
                .transpose()?,
        );
        owners.push(cell);
    }
    let mut widths = Vec::new();
    let mut heights = Vec::new();
    let mut cut_widths = Vec::new();
    let mut cut_heights = Vec::new();
    let local_element_count = root
        .canvas_panels()
        .iter()
        .filter(|panel| {
            matches!(
                panel,
                Some(super::PanelIntrinsics::Element(element)) if element.has_requirements()
            )
        })
        .count();
    let mut local_columns = Vec::new();
    let mut local_rows = Vec::new();
    fit::reserve(
        &mut local_columns,
        local_element_count,
        "Canvas local element column tracks",
    )?;
    fit::reserve(
        &mut local_rows,
        local_element_count,
        "Canvas local element row tracks",
    )?;
    let mut owner_minima = Vec::new();
    fit::reserve(&mut owner_minima, count, "Canvas owner minima")?;
    owner_minima.resize(count, None);
    let width_count = count
        .checked_add(column_headers.len())
        .and_then(|count| count.checked_add(row_titles.len()))
        .ok_or_else(|| Error::Render("Canvas header requirement count overflowed".into()))?;
    crate::layout::fit::reserve(&mut widths, width_count, "Canvas column requirements")?;
    if !cuts.0.is_empty() {
        crate::layout::fit::reserve(
            &mut cut_widths,
            width_count,
            "Canvas cut column requirements",
        )?;
    }
    let height_count = count
        .checked_add(row_headers.len())
        .ok_or_else(|| Error::Render("Canvas row-header requirement count overflowed".into()))?;
    crate::layout::fit::reserve(&mut heights, height_count, "Canvas row requirements")?;
    if !cuts.1.is_empty() {
        crate::layout::fit::reserve(
            &mut cut_heights,
            height_count,
            "Canvas cut row requirements",
        )?;
    }
    let mut has_guide_panels = false;
    for (index, address) in owners.iter().enumerate() {
        let minimum = if let Some(registered) = root.canvas_plot(index) {
            let intrinsic = root.plot_intrinsic(&registered.scope.id)?;
            let ranges = super::sizing::axis_inputs(
                root,
                registered,
                round.expect("Plot tracks consume their root round"),
                content.is_some_and(|value| value.initial_sizing),
            )
            .0;
            let child_theme =
                &crate::text::TextRequestContext::new(&registered.appearance, request.text);
            let hard = plot_minimum(
                registered,
                intrinsic,
                &root.operation,
                root.canvas_prose(&registered.scope.id),
                child_theme,
                ranges,
            )?;
            let title = root.canvas_prose(&registered.scope.id).widths();
            let sources = registered.source.prose();
            let present = sources.map(|value| value.is_some());
            let preferred = if content.is_some() {
                let body = crate::layout::interior::sizing::body_preference(
                    registered.source,
                    Some(registered),
                    intrinsic,
                    &root.operation,
                    child_theme,
                    crate::layout::interior::intrinsic_body_minimum_for_ranges(
                        registered,
                        intrinsic,
                        &root.operation,
                        child_theme,
                        Some(ranges),
                    )?,
                )?;
                let mut width = body.0;
                if root.canvas_guide_use(index, registered) == GuideUse::Local {
                    if let Some(guide) = crate::layout::interior::sizing::guided_preference(
                        registered.source,
                        Some(registered),
                    )? {
                        let size = guide.preference(child_theme)?;
                        width = if guide.horizontal() {
                            width.max(size.0)
                        } else {
                            width + size.0 + guide.gap(child_theme)?
                        };
                    }
                }
                for (source, appearance) in sources.into_iter().zip(
                    crate::decorations::title_block::plan::RootTitleBlockPlan::appearances(
                        child_theme,
                        sources,
                    ),
                ) {
                    if let Some(source) = source {
                        width = width.max(child_theme.root_outer_width(
                            crate::layout::interior::sizing::text_width(
                                child_theme,
                                source,
                                appearance,
                            )?,
                        )?);
                    }
                }
                width
            } else if present.into_iter().any(|value| value) {
                child_theme.root_outer_width(title.1)?
            } else {
                title.1
            };
            Some((hard, hard.0.max(preferred)))
        } else if let Some(super::PanelIntrinsics::Axis(intrinsic)) =
            root.canvas_panels()[index].as_ref()
        {
            let axis = placements.axis(index).expect("prepared axis");
            let hard = axis.minimum(*intrinsic, address, round.expect("Canvas axis round"))?;
            Some((
                hard,
                if content.is_some_and(|c| c.natural_width) {
                    intrinsic.preferred_width
                } else {
                    hard.0
                },
            ))
        } else if let Some(super::PanelIntrinsics::Text(text)) =
            root.canvas_panels()[index].as_ref()
        {
            Some((text.minimum, text.preferred_width))
        } else if let Some(super::PanelIntrinsics::Element(element)) =
            root.canvas_panels()[index].as_ref()
        {
            element.width_requirements()
        } else if let Some((guide, theme)) = root.guide_panel(index) {
            has_guide_panels = true;
            Some(guide.intrinsics(&theme)?)
        } else if let Some(image) = placements.fixed(index) {
            Some((
                image.minimum(),
                image.preferred_width(content.is_some_and(|value| value.natural_width))?,
            ))
        } else {
            placements
                .reservation(index)
                .map(|minimum| (minimum, minimum.0))
        };
        let Some((hard, preferred_width)) = minimum else {
            continue;
        };
        owner_minima[index] = Some((pixels(required(hard.0)?), pixels(required(hard.1)?)));
        let footprint = placements
            .footprint(index)
            .ok_or_else(|| Error::Render("Canvas intrinsic has no canonical owner".into()))?;
        if matches!(
            root.canvas_panels()[index].as_ref(),
            Some(super::PanelIntrinsics::Element(_))
        ) {
            local_columns.push((footprint.column, footprint.column + footprint.column_span));
            local_rows.push((footprint.row, footprint.row + footprint.row_span));
        }
        let horizontal = interior_insets(
            &column_insets,
            footprint.column,
            footprint.column_span,
            false,
        );
        let vertical = interior_insets(&row_insets, footprint.row, footprint.row_span, true);
        let raw_hard_w = required(hard.0)?;
        let raw_pref_w = required(preferred_width.max(hard.0))?;
        let raw_hard_h = required(hard.1)?;
        let (cut_address, cut_kind) = match &axis_owners[index] {
            Some(axis_address) => (axis_address, FitKind::Tick),
            None => (address, FitKind::TrackOrResidual),
        };
        widths.push(GridRequirement {
            start: footprint.column,
            span: footprint.column_span,
            hard: checked((i128::from(raw_hard_w) - horizontal).max(0))?,
            preferred: checked((i128::from(raw_pref_w) - horizontal).max(0))?,
            fill: true,
            address,
        });
        if !cuts.0.is_empty() {
            cut_widths.push(CutRequirement {
                start: footprint.column,
                span: footprint.column_span,
                hard: raw_hard_w,
                preferred: raw_pref_w,
                kind: cut_kind,
                address: cut_address,
            });
        }
        heights.push(GridRequirement {
            start: footprint.row,
            span: footprint.row_span,
            hard: checked((i128::from(raw_hard_h) - vertical).max(0))?,
            preferred: checked((i128::from(raw_hard_h) - vertical).max(0))?,
            fill: true,
            address,
        });
        if !cuts.1.is_empty() {
            cut_heights.push(CutRequirement {
                start: footprint.row,
                span: footprint.row_span,
                hard: raw_hard_h,
                preferred: raw_hard_h,
                kind: cut_kind,
                address: cut_address,
            });
        }
    }
    normalize_local_tracks(&mut local_columns)?;
    normalize_local_tracks(&mut local_rows)?;
    let mut row_header_owners = Vec::new();
    crate::layout::fit::reserve(
        &mut row_header_owners,
        row_headers.len(),
        "Canvas row-header owners",
    )?;
    for index in 0..row_headers.len() {
        let ordinal = column_headers
            .len()
            .checked_add(index)
            .and_then(|index| u32::try_from(index).ok())
            .ok_or_else(|| Error::Render("Canvas row-header address overflowed".into()))?;
        row_header_owners.push(ComponentAddress::root().child(AddressRole::CanvasHeader, ordinal)?);
    }
    for ((header, (plan, padding)), owner) in
        declared_headers(root, CanvasHeaderRole::Row, row_headers)
            .zip(&row_header_plans)
            .zip(&row_header_owners)
    {
        let height = required(crate::theme::composition::hard(
            &padding.vertical().add_pixels(plan.occupied_size().1)?,
        )?)?;
        heights.push(GridRequirement {
            start: header.start,
            span: header.span,
            hard: height,
            preferred: height,
            fill: false,
            address: owner,
        });
        if !cuts.1.is_empty() {
            cut_heights.push(CutRequirement {
                start: header.start,
                span: header.span,
                hard: height,
                preferred: height,
                kind: FitKind::TrackOrResidual,
                address: owner,
            });
        }
    }
    let mut header_owners = Vec::new();
    crate::layout::fit::reserve(
        &mut header_owners,
        column_headers.len(),
        "Canvas header owners",
    )?;
    for (index, header) in
        declared_headers(root, CanvasHeaderRole::Column, column_headers).enumerate()
    {
        if header.span == 0
            || header
                .start
                .checked_add(header.span)
                .is_none_or(|end| end > columns)
        {
            return Err(Error::Render(
                "Canvas column header span is outside declared Grid tracks".into(),
            ));
        }
        header_owners.push(
            ComponentAddress::root().child(
                AddressRole::CanvasHeader,
                u32::try_from(index)
                    .map_err(|_| Error::Render("Canvas header address overflowed".into()))?,
            )?,
        );
    }
    for (header, owner) in
        declared_headers(root, CanvasHeaderRole::Column, column_headers).zip(&header_owners)
    {
        let appearance = header.text.appearance(header_role);
        let minimum = super::minimum_text_size(appearance)?;
        let minimum_padding = theme.header_lengths(minimum)?.column_header.horizontal();
        let padding = theme
            .header_lengths(appearance.theme.get_font_size().max(minimum))?
            .column_header
            .horizontal();
        let (hard, preferred) = crate::layout::fit::authored_widths(
            theme,
            &header.text,
            appearance,
            "Canvas column header intrinsic",
        )?;
        let hard_q = required(crate::theme::composition::hard(
            &minimum_padding.add_pixels(hard)?,
        )?)?;
        let pref_q = required(crate::theme::composition::hard(
            &padding.add_pixels(preferred.max(hard))?,
        )?)?;
        widths.push(GridRequirement {
            start: header.start,
            span: header.span,
            hard: hard_q,
            preferred: pref_q,
            fill: false,
            address: owner,
        });
        if !cuts.0.is_empty() {
            cut_widths.push(CutRequirement {
                start: header.start,
                span: header.span,
                hard: hard_q,
                preferred: pref_q,
                kind: FitKind::TrackOrResidual,
                address: owner,
            });
        }
    }
    let mut row_title_owners = Vec::new();
    crate::layout::fit::reserve(
        &mut row_title_owners,
        row_titles.len(),
        "Canvas row-title owners",
    )?;
    for (index, title) in declared_headers(root, CanvasHeaderRole::RowTitle, row_titles).enumerate()
    {
        if title.span != 1 || title.start >= rows {
            return Err(Error::Render(
                "Canvas row title lies outside declared Grid tracks".into(),
            ));
        }
        let owner = ComponentAddress::root().child(
            AddressRole::CanvasRowTitle,
            u32::try_from(index)
                .map_err(|_| Error::Render("Canvas row-title address overflowed".into()))?,
        )?;
        row_title_owners.push(owner);
    }
    for (title, owner) in
        declared_headers(root, CanvasHeaderRole::RowTitle, row_titles).zip(&row_title_owners)
    {
        let appearance = title.text.appearance(header_role);
        let (hard, preferred) =
            fit::authored_widths(theme, &title.text, appearance, "Canvas row title intrinsic")?;
        let minimum = super::minimum_text_size(appearance)?;
        let minimum_padding = theme.header_lengths(minimum)?.row_title.horizontal();
        let padding = theme
            .header_lengths(appearance.theme.get_font_size().max(minimum))?
            .row_title
            .horizontal();
        let hard_q = required(crate::theme::composition::hard(
            &minimum_padding.add_pixels(hard)?,
        )?)?;
        let pref_q = required(crate::theme::composition::hard(
            &padding.add_pixels(preferred.max(hard))?,
        )?)?;
        widths.push(GridRequirement {
            start: 0,
            span: columns,
            hard: hard_q,
            preferred: pref_q,
            fill: false,
            address: owner,
        });
        if !cuts.0.is_empty() {
            cut_widths.push(CutRequirement {
                start: 0,
                span: columns,
                hard: hard_q,
                preferred: pref_q,
                kind: FitKind::TrackOrResidual,
                address: owner,
            });
        }
    }
    let x0 = nearest_spatial_quanta(outer.x0)?;
    let x1 = nearest_spatial_quanta(outer.x1)?;
    let y0 = nearest_spatial_quanta(outer.y0)?;
    let y1 = nearest_spatial_quanta(outer.y1)?;
    let horizontal_gutters = column_insets
        .iter()
        .flat_map(|edges| edges.iter())
        .map(|&value| i128::from(value))
        .sum::<i128>();
    let vertical_gutters = row_insets
        .iter()
        .flat_map(|edges| edges.iter())
        .map(|&value| i128::from(value))
        .sum::<i128>();
    let width = i128::from(x1) - i128::from(x0) - horizontal_gutters;
    let height = i128::from(y1) - i128::from(y0) - vertical_gutters;
    if (cuts.0.is_empty() && width <= 0 && !content.is_some_and(|value| value.natural_width))
        || (cuts.1.is_empty()
            && phase == Phase::Complete
            && height <= 0
            && !content.is_some_and(|value| value.natural_height))
    {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "Canvas measured gutters leave no cell tracks",
        )));
    }
    let base = TrackSpec {
        min: 0,
        preferred: 0,
        max: None,
        flexible: false,
    };
    let mut column_base = Vec::new();
    let mut row_base = Vec::new();
    crate::layout::fit::reserve(&mut column_base, columns, "Canvas column tracks")?;
    crate::layout::fit::reserve(&mut row_base, rows, "Canvas row tracks")?;
    column_base.resize(columns, base);
    row_base.resize(rows, base);
    // A single ruler may already exceed the entire available track span.
    // Keep that miss at the offending declaration; joint shortages remain
    // grid conflicts.
    let diagnose = |requests: &[GridRequirement<'_>],
                    available: i128,
                    reason|
     -> Result<_, Error> {
        for child in requests {
            if i128::from(child.hard) > available
                && child.address.leaf_role() == AddressRole::CanvasCell
            {
                let index =
                    usize::try_from(child.address.leaf_slot_index()).expect("actual grid index");
                if let Some(axis) = placements.axis(index) {
                    let owner = FitScope::new(&axis.address(child.address)?, scope.ordinal);
                    let cell = (index / columns, index % columns);
                    let edge = axis.side.as_str();
                    return Ok(owner.failure(FitKind::Tick, format!(
                            "Canvas {cell:?} {edge} axis cannot fit its measured span and text bands"
                        )));
                }
                if placements.element(index).is_some() {
                    let owner = FitScope::new(child.address, scope.ordinal);
                    let cell = (index / columns, index % columns);
                    if let Some(super::PanelIntrinsics::Element(element)) =
                        root.canvas_panels()[index].as_ref()
                    {
                        if element.is_responsive() {
                            let width = i64::try_from(available).map_err(|_| {
                                Error::Render("Canvas available width overflowed".into())
                            })?;
                            let constraints = crate::layout::Constraints::new(
                                0.0,
                                Some(pixels(width)),
                                0.0,
                                None,
                            )?;
                            if let FitOutcome::Miss(mut failure) =
                                element.measure_plan(constraints, &owner)?
                            {
                                failure.message = format!("Canvas {cell:?}: {}", failure.message);
                                return Ok(failure);
                            }
                        }
                    }
                    return Ok(owner.failure(
                        FitKind::TrackOrResidual,
                        format!("Canvas {cell:?} local element cannot fit its allocated track"),
                    ));
                }
            }
        }
        Ok(reason)
    };
    let (columns, x_positions, grid_width, x_upper_max) = if cuts.0.is_empty() {
        let columns = match allocate_grid_axis(
            &column_base,
            &widths,
            if content.is_some_and(|value| value.natural_width) {
                None
            } else {
                Some(checked(width)?)
            },
            [0, 0],
            column_gap,
            Some(em),
            &local_columns,
            true,
            scope,
        )? {
            FitOutcome::Measured(value) => value.sizes,
            FitOutcome::Miss(reason) => {
                return Ok(FitOutcome::Miss(diagnose(&widths, width, reason)?))
            }
        };
        let mut x_positions = Vec::new();
        crate::layout::fit::reserve(&mut x_positions, columns.len(), "Canvas x positions")?;
        let mut cursor = i128::from(x0);
        for (index, &width) in columns.iter().enumerate() {
            cursor += i128::from(column_insets[index][0]);
            x_positions.push(checked(cursor)?);
            cursor += i128::from(width) + i128::from(column_insets[index][1]);
            if index + 1 < columns.len() {
                cursor += i128::from(column_gap);
            }
        }
        let grid_width = pixels(checked(
            cursor - i128::from(nearest_spatial_quanta(header_outer.x0)?),
        )?);
        (columns, x_positions, grid_width, None)
    } else {
        let alloc = match allocate_cut_axis(
            CutAxisKind::Columns,
            cuts.0,
            x0,
            if content.is_some_and(|value| value.natural_width) {
                None
            } else {
                Some(checked(i128::from(x1) - i128::from(x0))?)
            },
            column_gap,
            &column_insets,
            &cut_widths,
            Some(em),
            &local_columns,
            scope,
        )? {
            FitOutcome::Measured(value) => value,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let mut x_positions = Vec::new();
        crate::layout::fit::reserve(&mut x_positions, alloc.tracks.len(), "Canvas x positions")?;
        for (index, &(start, _)) in alloc.tracks.iter().enumerate() {
            x_positions.push(checked(
                i128::from(x0) + i128::from(start) + i128::from(column_insets[index][0]),
            )?);
        }
        let header_x0 = i128::from(nearest_spatial_quanta(header_outer.x0)?);
        let grid_width = pixels(checked(
            i128::from(x0) + i128::from(alloc.total) - header_x0,
        )?);
        let x_upper_max = alloc
            .upper_bound
            .map(|limit| {
                Ok::<_, Error>(pixels(checked(
                    i128::from(x0) + i128::from(limit) - header_x0,
                )?))
            })
            .transpose()?;
        (alloc.inner_sizes, x_positions, grid_width, x_upper_max)
    };
    if phase == Phase::Columns {
        return Ok(FitOutcome::Measured(Measurement::Columns(
            grid_width,
            x_upper_max,
        )));
    }
    let mut column_plans = Vec::new();
    crate::layout::fit::reserve(
        &mut column_plans,
        column_headers.len(),
        "Canvas measured column headers",
    )?;
    let mut header_height = 0.0_f64;
    for (index, header) in
        declared_headers(root, CanvasHeaderRole::Column, column_headers).enumerate()
    {
        let end = header.start + header.span - 1;
        let left = pixels(x_positions[header.start]);
        let right = pixels(checked(
            i128::from(x_positions[end]) + i128::from(columns[end]),
        )?);
        let appearance = header.text.appearance(header_role);
        let mut assigned = *theme;
        assigned.trial.padding = Some(theme.composition.get_headers().get_column_header_padding());
        let plan = match fit::single_authored(
            &assigned,
            &header.text,
            appearance,
            right - left,
            header
                .text
                .resolved_alignment(crate::text::TextAlignment::Center)
                .into(),
            "Canvas column header",
            &FitScope::new(&header_owners[index], 0),
        )? {
            FitOutcome::Measured(plan) => placement::reserve_rotation(plan)?,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let padding = theme.header_lengths(plan.style.font_size)?.column_header;
        header_height = header_height.max(crate::theme::composition::hard(
            &padding.vertical().add_pixels(plan.occupied_size().1)?,
        )?);
        column_plans.push((plan, left, right, padding));
    }
    let mut row_title_plans = Vec::new();
    crate::layout::fit::reserve(
        &mut row_title_plans,
        row_titles.len(),
        "Canvas measured row titles",
    )?;
    let title_left = pixels(x_positions[0]);
    let last = columns.len() - 1;
    let title_right = pixels(checked(
        i128::from(x_positions[last]) + i128::from(columns[last]),
    )?);
    let mut row_title_heights = Vec::new();
    crate::layout::fit::reserve(&mut row_title_heights, rows, "Canvas row-title heights")?;
    row_title_heights.resize(rows, 0_i64);
    for (index, title) in declared_headers(root, CanvasHeaderRole::RowTitle, row_titles).enumerate()
    {
        let appearance = title.text.appearance(header_role);
        let mut assigned = *theme;
        assigned.trial.padding = Some(theme.composition.get_headers().get_row_title_padding());
        let plan = match fit::single_authored(
            &assigned,
            &title.text,
            appearance,
            title_right - title_left,
            title
                .text
                .resolved_alignment(crate::text::TextAlignment::Center)
                .into(),
            "Canvas row title",
            &FitScope::new(&row_title_owners[index], 0),
        )? {
            FitOutcome::Measured(plan) => placement::reserve_rotation(plan)?,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let padding = theme.header_lengths(plan.style.font_size)?.row_title;
        let reserve = required(crate::theme::composition::hard(
            &padding.vertical().add_pixels(plan.occupied_size().1)?,
        )?)?;
        row_title_heights[title.start] = reserve;
        row_title_plans.push((plan, padding));
    }
    let title_gutters = row_title_heights
        .iter()
        .map(|&height| i128::from(height))
        .sum::<i128>();
    let mut axis_row_tops = Vec::new();
    crate::layout::fit::reserve(&mut axis_row_tops, rows, "Canvas row axis tops")?;
    axis_row_tops.extend(row_insets.iter().map(|insets| insets[1]));
    for (insets, &title_height) in row_insets.iter_mut().zip(&row_title_heights) {
        insets[1] = checked(i128::from(insets[1]) + i128::from(title_height))?;
    }
    let header_quanta = required(header_height)?;
    if content.is_some() || has_guide_panels {
        for (req_index, child) in heights.iter_mut().enumerate() {
            if child.address.leaf_role() != AddressRole::CanvasCell {
                continue;
            }

            let index = usize::try_from(child.address.leaf_slot_index())
                .map_err(|_| Error::Render("Canvas content slot index overflowed".into()))?;
            let guide = root.guide_panel(index);
            if content.is_none() && guide.is_none() {
                continue;
            }
            let footprint = placements.footprint(index).expect("height owner");
            let end_column = footprint.column + footprint.column_span - 1;
            let end_row = footprint.row + footprint.row_span - 1;
            let width = pixels(checked(
                i128::from(x_positions[end_column]) + i128::from(columns[end_column])
                    - i128::from(x_positions[footprint.column]),
            )?);
            let height = if let Some((guide, theme)) = guide {
                match guide.measure(width, None, &theme)? {
                    FitOutcome::Measured(legend) => legend.allocation_height(),
                    FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
                }
            } else if let (Some(content), Some(registered)) = (content, root.canvas_plot(index)) {
                let dependencies = content.source.consumed_guide_dependencies(
                    index,
                    width,
                    content.shared_allocation,
                    content.round,
                )?;
                super::sizing::cell_height(
                    registered,
                    &root.operation,
                    content.source,
                    &crate::text::TextRequestContext::new(&registered.appearance, request.text),
                    width,
                    root.plot_intrinsic(&registered.scope.id)?,
                    content.output_dimensions,
                    super::sizing::axis_inputs(
                        root,
                        registered,
                        content.round,
                        content.initial_sizing,
                    ),
                    root.canvas_guide_use(index, registered),
                    content.round,
                    child.address,
                    [
                        column_insets[footprint.column][0],
                        column_insets[end_column][1],
                        row_insets[end_row][0],
                        row_insets[footprint.row][1],
                    ],
                    content.measurements,
                    &dependencies,
                )?
            } else if let (Some(content), Some(super::PanelIntrinsics::Axis(intrinsic))) =
                (content, root.canvas_panels()[index].as_ref())
            {
                placements
                    .axis(index)
                    .expect("prepared axis")
                    .preferred_height(*intrinsic, child.address, content.round)?
            } else if let Some(text) = placements.text(index) {
                super::text_panel::natural_height(text, width, theme)?
            } else if let Some(super::PanelIntrinsics::Element(element)) =
                root.canvas_panels()[index].as_ref()
            {
                let scope = FitScope::new(child.address, 0);
                match element.natural_height(width, &scope)? {
                    FitOutcome::Measured(height) => height,
                    FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                }
            } else if let Some(image) = placements.fixed(index) {
                image.preferred_height(width)?
            } else {
                0.0
            };
            let height_q = required(height)?;
            child.preferred = checked(
                (i128::from(height_q)
                    - interior_insets(&row_insets, footprint.row, footprint.row_span, true))
                .max(i128::from(child.hard)),
            )?;
            if !cuts.1.is_empty() {
                cut_heights[req_index].preferred = height_q.max(cut_heights[req_index].hard);
            }
        }
    }
    let mut y1 = checked(i128::from(y1) - i128::from(header_quanta))?;
    let height = height - i128::from(header_quanta) - title_gutters;
    let natural_height = content.is_some_and(|value| value.natural_height);
    let (rows, grid_height, y_positions, y_upper_clamped, y_upper_max) = if cuts.1.is_empty() {
        if height <= 0 && !natural_height {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                "Canvas measured headers and row titles leave no row tracks",
            )));
        }
        let rows = match allocate_grid_axis(
            &row_base,
            &heights,
            if natural_height {
                None
            } else {
                Some(checked(height)?)
            },
            [0, 0],
            row_gap,
            Some(em),
            &local_rows,
            true,
            scope,
        )? {
            FitOutcome::Measured(value) => value.sizes,
            FitOutcome::Miss(reason) => {
                return Ok(FitOutcome::Miss(diagnose(&heights, height, reason)?))
            }
        };
        let grid_height = pixels(checked(
            rows.iter().map(|&value| i128::from(value)).sum::<i128>()
                + i128::from(row_gap)
                    * i128::try_from(rows.len().saturating_sub(1))
                        .map_err(|_| Error::Render("Canvas row gap overflowed".into()))?
                + vertical_gutters
                + title_gutters
                + i128::from(header_quanta),
        )?);
        if natural_height {
            y1 = checked(
                i128::from(nearest_spatial_quanta(header_outer.y0 + grid_height)?)
                    - i128::from(header_quanta),
            )?;
        }
        let mut y_positions = Vec::new();
        crate::layout::fit::reserve(&mut y_positions, rows.len(), "Canvas y positions")?;
        let mut cursor = i128::from(y1);
        for (index, &height) in rows.iter().enumerate() {
            cursor -= i128::from(row_insets[index][1]);
            y_positions.push(checked(cursor)?);
            cursor -= i128::from(height) + i128::from(row_insets[index][0]);
            if index + 1 < rows.len() {
                cursor -= i128::from(row_gap);
            }
        }
        (rows, grid_height, y_positions, false, None)
    } else {
        let mut y_cut_insets = Vec::new();
        crate::layout::fit::reserve(&mut y_cut_insets, rows, "Canvas cut row gutters")?;
        for edges in &row_insets {
            y_cut_insets.push([edges[1], edges[0]]);
        }
        let y_track_top_origin = checked(i128::from(top_origin) + i128::from(header_quanta))?;
        let total_y = if natural_height {
            None
        } else {
            let span = i128::from(y1) - i128::from(y0);
            if span <= 0 {
                return Ok(FitOutcome::Miss(scope.failure(
                    FitKind::TrackOrResidual,
                    "Canvas measured column headers leave no row tracks",
                )));
            }
            Some(checked(span)?)
        };
        let alloc = match allocate_cut_axis(
            CutAxisKind::Rows,
            cuts.1,
            y_track_top_origin,
            total_y,
            row_gap,
            &y_cut_insets,
            &cut_heights,
            Some(em),
            &local_rows,
            scope,
        )? {
            FitOutcome::Measured(value) => value,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let grid_height = pixels(checked(
            i128::from(alloc.total) + i128::from(header_quanta),
        )?);
        let y_upper_max = alloc
            .upper_bound
            .map(|limit| {
                Ok::<_, Error>(pixels(checked(
                    i128::from(limit) + i128::from(header_quanta),
                )?))
            })
            .transpose()?;
        if natural_height {
            y1 = checked(
                i128::from(nearest_spatial_quanta(header_outer.y0 + grid_height)?)
                    - i128::from(header_quanta),
            )?;
        }
        let mut y_positions = Vec::new();
        crate::layout::fit::reserve(&mut y_positions, alloc.tracks.len(), "Canvas y positions")?;
        for (index, &(top_offset, _)) in alloc.tracks.iter().enumerate() {
            y_positions.push(checked(
                i128::from(y1) - i128::from(top_offset) - i128::from(row_insets[index][1]),
            )?);
        }
        (
            alloc.inner_sizes,
            grid_height,
            y_positions,
            alloc.upper_clamped,
            y_upper_max,
        )
    };
    let tracks = DeclaredTracks {
        columns: crate::data::source::collect_source(x_positions.iter().zip(&columns).map(
            |(&left, &width)| {
                Ok((
                    pixels(left),
                    pixels(checked(i128::from(left) + i128::from(width))?),
                ))
            },
        ))?,
        rows: crate::data::source::collect_source(y_positions.iter().zip(&rows).map(
            |(&top, &height)| {
                Ok((
                    pixels(checked(i128::from(top) - i128::from(height))?),
                    pixels(top),
                ))
            },
        ))?,
    };
    let mut assigned = Vec::new();
    let mut content_insets = Vec::new();
    if content.is_some() {
        crate::layout::fit::reserve(
            &mut content_insets,
            count,
            "Canvas content dependency insets",
        )?;
    }
    crate::layout::fit::reserve(&mut assigned, count, "Canvas assigned owners")?;

    for (row, _) in row_insets.iter().enumerate() {
        for (column, _) in column_insets.iter().enumerate() {
            let footprint = placements.footprint(row * columns.len() + column);
            assigned.push(footprint.map(|footprint| tracks.owner(footprint)));
            if content.is_some() {
                content_insets.push(footprint.map_or([0; 4], |footprint| {
                    [
                        column_insets[footprint.column][0],
                        column_insets[footprint.column + footprint.column_span - 1][1],
                        row_insets[footprint.row + footprint.row_span - 1][0],
                        row_insets[footprint.row][1],
                    ]
                }));
            }
        }
    }
    let mut headers = Vec::new();
    let header_count = column_headers
        .len()
        .checked_add(row_headers.len())
        .ok_or_else(|| Error::Render("Canvas header storage overflowed".into()))?;
    crate::render::backend::reserve_text_records(&mut headers, header_count)?;
    for (index, (header, (plan, left, right, padding))) in
        declared_headers(root, CanvasHeaderRole::Column, column_headers)
            .zip(column_plans)
            .enumerate()
    {
        let bounds = PixelRect::new(
            left,
            right,
            header_outer.y1 - pixels(header_quanta),
            header_outer.y1,
        );
        let region = padding.inset(bounds)?;
        let text = match place_header(plan, region, &FitScope::new(&header_owners[index], 0))? {
            FitOutcome::Measured(text) => text,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        headers.push(CanvasHeaderPlan {
            request: header.text.try_copy()?,
            text,
            bounds,
            role: crate::layout::LayoutRole::ColumnHeader,
            declaration: index,
            start: header.start,
        });
    }
    for (index, (header, (plan, padding))) in
        declared_headers(root, CanvasHeaderRole::Row, row_headers)
            .zip(row_header_plans)
            .enumerate()
    {
        let top = tracks.rows[header.start].1;
        let bottom = tracks.rows[header.start + header.span - 1].0;
        let bounds = PixelRect::new(
            header_outer.x0,
            header_outer.x0 + row_header_width,
            bottom,
            top,
        );
        let region = padding.inset(bounds)?;
        let text = match place_header(plan, region, &FitScope::new(&row_header_owners[index], 0))? {
            FitOutcome::Measured(text) => text,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        headers.push(CanvasHeaderPlan {
            request: header.text.try_copy()?,
            text,
            bounds,
            role: crate::layout::LayoutRole::RowHeader,
            declaration: index,
            start: header.start,
        });
    }
    let mut measured_row_titles = Vec::new();
    crate::render::backend::reserve_text_records(&mut measured_row_titles, row_titles.len())?;
    for (index, (title, (plan, padding))) in
        declared_headers(root, CanvasHeaderRole::RowTitle, row_titles)
            .zip(row_title_plans)
            .enumerate()
    {
        let row = title.start;
        let lower = tracks.rows[row].1 + pixels(axis_row_tops[row]);
        let bounds = PixelRect::new(
            title_left,
            title_right,
            lower,
            lower + pixels(row_title_heights[row]),
        );
        let region = padding.inset(bounds)?;
        let text = match place_header(plan, region, &FitScope::new(&row_title_owners[index], 0))? {
            FitOutcome::Measured(text) => text,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        measured_row_titles.push(CanvasHeaderPlan {
            request: title.text.try_copy()?,
            text,
            bounds,
            role: crate::layout::LayoutRole::RowTitle,
            declaration: index,
            start: row,
        });
    }
    Ok(FitOutcome::Measured(Measurement::Complete(
        CanvasGridAssignment {
            owners: assigned,
            owner_minima,
            tracks,
            headers,
            row_titles: measured_row_titles,
            size: (grid_width, grid_height),
            content_insets,
            y_upper_clamped,
            y_upper_max,
        },
    )))
}
