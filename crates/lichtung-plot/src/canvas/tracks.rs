//! Canvas Grid tracks use the same quantized allocator as facet and TextPanel
//! owners while keeping each Plot's theme and declared sparse coordinates.

use super::{CanvasHeader, CanvasHeaderPlan, CanvasScope};
use crate::decorations::legend::discrete::scoped::{GuideAllocation, GuideUse};
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{
    allocate_cut_axis, allocate_free_axis, allocate_grid_axis, nearest_spatial_quanta,
    normalize_local_tracks, CutAxisKind, CutRequirement, FeedbackKind, FitKind,
    FreeAxisRequirement, GridRequirement, OriginParity, TrackSizing, TrackSpec,
};
use crate::layout::text::placement;
use crate::layout::{AddressRole, ComponentAddress, PixelRect, PositionComponent, TrackSizeKind};
use crate::orchestrator::registration::PlotRegistration;
use crate::orchestrator::root::CanvasHeaderRole;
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

fn check_cancellation(index: usize) -> Result<(), Error> {
    if index.is_multiple_of(128) {
        crate::operation::checkpoint()?;
    }
    crate::operation::check()
}

fn base_track_specs(
    declarations: &super::TrackDeclarations,
    count: usize,
    owner: &str,
) -> Result<Vec<TrackSpec>, Error> {
    let legacy = TrackSpec {
        min: 0,
        preferred: 0,
        max: None,
        flexible: false,
        sizing: TrackSizing::Legacy,
        weight: 0.0,
    };
    let mut specs = Vec::new();
    fit::reserve(&mut specs, count, owner)?;
    for index in 0..count {
        check_cancellation(index)?;
        specs.push(legacy);
    }
    for (position, &(index, size)) in declarations.entries().iter().enumerate() {
        check_cancellation(position)?;
        if index >= count {
            return Err(Error::Render(
                format!("{owner}: track declaration {index} lies outside the axis").into(),
            ));
        }
        let spec = match size.kind() {
            TrackSizeKind::Natural => TrackSpec {
                sizing: TrackSizing::Natural,
                ..legacy
            },
            TrackSizeKind::Fixed(css_px) => {
                let size = nearest_spatial_quanta(css_px)?;
                TrackSpec {
                    min: size,
                    preferred: size,
                    max: Some(size),
                    sizing: TrackSizing::Fixed,
                    ..legacy
                }
            }
            TrackSizeKind::Weight(weight) => TrackSpec {
                sizing: TrackSizing::Weight,
                weight,
                ..legacy
            },
            TrackSizeKind::MinMax { minimum, maximum } => {
                let min = nearest_spatial_quanta(minimum)?;
                let max = nearest_spatial_quanta(maximum)?;
                if min > max {
                    return Err(Error::Render(
                        format!("{owner}: quantized minimum exceeds maximum").into(),
                    ));
                }
                TrackSpec {
                    min,
                    preferred: min,
                    max: Some(max),
                    sizing: TrackSizing::MinMax,
                    ..legacy
                }
            }
        };
        specs[index] = spec;
    }
    Ok(specs)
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
    root: CanvasScope<'a, '_>,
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
    let mut hard = crate::layout::interior::sizing::combined_body_minimum(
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

type MeasuredRowHeaders = (
    Vec<(
        crate::layout::ResolvedTextPlan,
        crate::layout::ResolvedInsets,
    )>,
    f64,
);

fn measure_row_headers(
    root: CanvasScope<'_, '_>,
    rows: usize,
    row_headers: &[CanvasHeader],
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredRowHeaders, Error> {
    let header_role = theme.typography.get_composition().get_composition_header();
    let mut plans = Vec::new();
    fit::reserve(&mut plans, row_headers.len(), "Canvas row-header plans")?;
    let mut width = 0.0_f64;
    for (index, header) in declared_headers(root, CanvasHeaderRole::Row, row_headers).enumerate() {
        check_cancellation(index)?;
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
        width = width.max(crate::theme::composition::hard(
            &padding.horizontal().add_pixels(plan.occupied_size().0)?,
        )?);
        plans.push((plan, padding));
    }
    Ok((plans, width))
}

struct MinimumHeader {
    start: usize,
    span: usize,
    hard: i64,
    address: ComponentAddress,
}

#[derive(Default)]
struct MinimumHeaderSummary {
    row_header_width: f64,
    column_header_height: f64,
    row_title_insets: Vec<[i64; 2]>,
    headers: [Vec<MinimumHeader>; 2],
}

#[expect(
    clippy::too_many_lines,
    reason = "collects exact header and row-title hard minima for both grid axes in one pass"
)]
fn minimum_headers(
    root: CanvasScope<'_, '_>,
    rows: usize,
    columns: usize,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MinimumHeaderSummary, Error> {
    let source = root.canvas();
    let column_headers = &source.column_headers;
    let row_headers = &source.row_headers;
    let row_titles = &source.row_titles;
    if column_headers.is_empty() && row_headers.is_empty() && row_titles.is_empty() {
        return Ok(MinimumHeaderSummary::default());
    }
    let header_role = theme.typography.get_composition().get_composition_header();
    let (row_plans, row_header_width) = if row_headers.is_empty() {
        (Vec::new(), 0.0)
    } else {
        measure_row_headers(root, rows, row_headers, theme)?
    };
    let mut summary = MinimumHeaderSummary {
        row_header_width,
        ..MinimumHeaderSummary::default()
    };
    let column_count = column_headers
        .len()
        .checked_add(row_titles.len())
        .ok_or_else(|| Error::Render("Canvas column-header minimum count overflowed".into()))?;
    if column_count > 0 {
        fit::reserve(
            &mut summary.headers[0],
            column_count,
            "Canvas column-header minimum requirements",
        )?;
    }
    if !row_headers.is_empty() {
        fit::reserve(
            &mut summary.headers[1],
            row_headers.len(),
            "Canvas row-header minimum requirements",
        )?;
        for (index, (header, (plan, padding))) in
            declared_headers(root, CanvasHeaderRole::Row, row_headers)
                .zip(&row_plans)
                .enumerate()
        {
            check_cancellation(index)?;
            let ordinal = column_headers
                .len()
                .checked_add(index)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| Error::Render("Canvas row-header address overflowed".into()))?;
            let address = root
                .prefix_address()
                .child(AddressRole::CanvasHeader, ordinal)?;
            let height = required(crate::theme::composition::hard(
                &padding.vertical().add_pixels(plan.occupied_size().1)?,
            )?)?;
            summary.headers[1].push(MinimumHeader {
                start: header.start,
                span: header.span,
                hard: height,
                address,
            });
        }
    }
    if !column_headers.is_empty() {
        for (index, header) in
            declared_headers(root, CanvasHeaderRole::Column, column_headers).enumerate()
        {
            check_cancellation(index)?;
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
            let address = root.prefix_address().child(
                AddressRole::CanvasHeader,
                u32::try_from(index)
                    .map_err(|_| Error::Render("Canvas header address overflowed".into()))?,
            )?;
            let appearance = header.text.appearance(header_role);
            let minimum = super::minimum_text_size(appearance)?;
            let padding = theme.header_lengths(minimum)?.column_header;
            let (hard, _, min_height) = fit::authored_intrinsics(
                theme,
                &header.text,
                appearance,
                "Canvas column header intrinsic",
            )?;
            let hard_q = required(crate::theme::composition::hard(
                &padding.horizontal().add_pixels(hard)?,
            )?)?;
            summary.headers[0].push(MinimumHeader {
                start: header.start,
                span: header.span,
                hard: hard_q,
                address,
            });
            summary.column_header_height =
                summary
                    .column_header_height
                    .max(crate::theme::composition::hard(
                        &padding.vertical().add_pixels(min_height)?,
                    )?);
        }
    }
    if !row_titles.is_empty() {
        fit::reserve(
            &mut summary.row_title_insets,
            rows,
            "Canvas row-title minimum insets",
        )?;
        summary.row_title_insets.resize(rows, [0_i64; 2]);
        for (index, title) in
            declared_headers(root, CanvasHeaderRole::RowTitle, row_titles).enumerate()
        {
            check_cancellation(index)?;
            if title.span != 1 || title.start >= rows {
                return Err(Error::Render(
                    "Canvas row title lies outside declared Grid tracks".into(),
                ));
            }
            let address = root.prefix_address().child(
                AddressRole::CanvasRowTitle,
                u32::try_from(index)
                    .map_err(|_| Error::Render("Canvas row-title address overflowed".into()))?,
            )?;
            let appearance = title.text.appearance(header_role);
            let minimum = super::minimum_text_size(appearance)?;
            let padding = theme.header_lengths(minimum)?.row_title;
            let (hard, _, min_height) = fit::authored_intrinsics(
                theme,
                &title.text,
                appearance,
                "Canvas row title intrinsic",
            )?;
            let hard_q = required(crate::theme::composition::hard(
                &padding.horizontal().add_pixels(hard)?,
            )?)?;
            summary.headers[0].push(MinimumHeader {
                start: 0,
                span: columns,
                hard: hard_q,
                address,
            });
            let reserve = required(crate::theme::composition::hard(
                &padding.vertical().add_pixels(min_height)?,
            )?)?;
            summary.row_title_insets[title.start][0] = reserve;
        }
    }
    Ok(summary)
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
    insets: Option<&[[i64; 2]]>,
    base: &[TrackSpec],
    requirements: &[GridRequirement<'_>],
    cut_requirements: &[CutRequirement<'_>],
    scope: &FitScope,
    parity: &mut OriginParity,
) -> Result<FitOutcome<f64>, Error> {
    if !axis_cuts.is_empty() {
        let mut owned_insets = Vec::new();
        let active_insets = if let Some(insets) = insets {
            insets
        } else {
            fit::reserve(&mut owned_insets, count, "Canvas cut minimum insets")?;
            owned_insets.resize(count, [0_i64; 2]);
            &owned_insets
        };
        return Ok(
            match allocate_cut_axis(
                kind,
                axis_cuts,
                origin_q,
                None,
                gap,
                active_insets,
                cut_requirements,
                None,
                &[],
                scope,
                parity,
            )? {
                FitOutcome::Measured(assignment) => FitOutcome::Measured(pixels(assignment.total)),
                FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            },
        );
    }
    Ok(
        match allocate_grid_axis(
            base,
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
                let inset_sum = insets.map_or(0_i128, |edges| {
                    edges
                        .iter()
                        .map(|&[leading, trailing]| i128::from(leading) + i128::from(trailing))
                        .sum::<i128>()
                });
                let sum = assignment
                    .sizes
                    .iter()
                    .map(|&value| i128::from(value))
                    .sum::<i128>()
                    + inset_sum
                    + i128::from(gap)
                        * i128::try_from(count.saturating_sub(1))
                            .map_err(|_| Error::Render("Canvas minimum gap overflow".into()))?;
                FitOutcome::Measured(pixels(checked(sum)?))
            }
            FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
        },
    )
}

enum EmptyCanvasOwner {
    DormantLegend,
    Reserved((f64, f64)),
    Vacant,
    EmptyCell,
}

fn empty_canvas_owner(
    placements: &super::placement::Placements,
    root: CanvasScope<'_, '_>,
    index: usize,
) -> Result<EmptyCanvasOwner, Error> {
    use super::placement::Payload;
    use crate::guides::LegendSource;
    use crate::orchestrator::root::CanvasAnchor;

    let slot =
        root.canvas_topology().slots.get(index).ok_or_else(|| {
            Error::Render("Canvas panel index lies outside declared slots".into())
        })?;
    if matches!(slot.as_ref(), Some(CanvasAnchor::DormantLegend)) {
        return match placements.payload(index) {
            Some(Payload::Legend(legend))
                if !matches!(legend.source(), LegendSource::Groups(_)) =>
            {
                Ok(EmptyCanvasOwner::DormantLegend)
            }
            _ => Err(Error::Render(
                "Canvas dormant legend is missing its declared route".into(),
            )),
        };
    }
    if slot.is_some() {
        return Err(Error::Render(
            "Canvas panel has an active owner without prepared content".into(),
        ));
    }
    match placements.payload(index) {
        Some(Payload::Reserved(minimum)) => Ok(EmptyCanvasOwner::Reserved(*minimum)),
        Some(Payload::Vacant) => Ok(EmptyCanvasOwner::Vacant),
        Some(_) => Err(Error::Render(
            "Canvas panel is missing its prepared content owner".into(),
        )),
        None if placements.grid_coord(index).is_some() => Ok(EmptyCanvasOwner::EmptyCell),
        None => Err(Error::Render(
            "Canvas panel is missing its declared payload".into(),
        )),
    }
}

fn owner_hard_minimum(
    placements: &super::placement::Placements,
    root: CanvasScope<'_, '_>,
    round: &crate::layout::kernel::FeedbackRound,
    request: &crate::text::TextRequestContext<'_, '_>,
    index: usize,
    container_address: &ComponentAddress,
    parity: &mut OriginParity,
) -> Result<Option<(f64, f64)>, Error> {
    if let Some(registered) = root.canvas_plot(index) {
        let mut hard = plot_minimum(
            registered,
            root.plot_intrinsic(&registered.scope.id)?,
            &root.operation,
            root.canvas_prose(&registered.scope.id),
            &crate::text::TextRequestContext::new(&registered.appearance, request.text),
            super::sizing::axis_inputs(root, registered, round, false).0,
        )?;
        if placements.free_order(index).is_some() {
            let owner = &registered.scope.address;
            let gutters = round.assigned_axis_gutters(owner);
            let ink = round.insets(owner, FeedbackKind::OwnedInk);
            let body_min = crate::layout::interior::intrinsic_body_minimum_for_ranges(
                registered,
                root.plot_intrinsic(&registered.scope.id)?,
                &root.operation,
                &crate::text::TextRequestContext::new(&registered.appearance, request.text),
                Some(super::sizing::axis_inputs(root, registered, round, false).0),
            )?;
            hard.0 = hard
                .0
                .max(body_min.0 + gutters[0] + gutters[1] + ink[0] + ink[1]);
            hard.1 += gutters[2] + gutters[3] + ink[2] + ink[3];
        }
        return Ok(Some(hard));
    }
    if let Some((guide, theme)) = root.guide_panel(index) {
        return Ok(Some(guide.intrinsics(&theme)?.0));
    }
    if let Some(super::PanelIntrinsics::Axis(intrinsic)) = root.canvas_panels()[index].as_ref() {
        return Ok(Some(
            placements.axis(index).expect("prepared axis").minimum(
                *intrinsic,
                container_address,
                round,
            )?,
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
    if let Some(child_scope) = root.child_scope(index) {
        return Ok(Some(super::sizing::nested_minimum(
            child_scope,
            round,
            parity,
        )?));
    }
    match empty_canvas_owner(placements, root, index)? {
        EmptyCanvasOwner::Reserved(minimum) => Ok(Some(minimum)),
        EmptyCanvasOwner::DormantLegend
        | EmptyCanvasOwner::Vacant
        | EmptyCanvasOwner::EmptyCell => Ok(None),
    }
}

struct PreparedFreeRequirements {
    orders: Vec<usize>,
    owners: Vec<ComponentAddress>,
    containers: Vec<ComponentAddress>,
    axis_owners: Vec<Option<ComponentAddress>>,
    labels: Vec<String>,
    minima: Vec<(f64, f64)>,
    hard_x: Vec<i64>,
    pref_x: Vec<i64>,
    hard_y: Vec<i64>,
}

#[expect(
    clippy::too_many_lines,
    reason = "collects exact free-panel addresses, hard minima, and width preferences in one pass"
)]
fn prepare_free_requirements(
    placements: &super::placement::Placements,
    root: CanvasScope<'_, '_>,
    round: Option<&crate::layout::kernel::FeedbackRound>,
    request: &crate::text::TextRequestContext<'_, '_>,
    content: Option<&ContentSizing<'_, '_>>,
    parity: &mut OriginParity,
) -> Result<PreparedFreeRequirements, Error> {
    let grid_len = placements.grid_len();
    let layout_count = placements.layout_free_count();
    let mut orders = Vec::new();
    let mut owners = Vec::new();
    let mut containers = Vec::new();
    let mut axis_owners = Vec::new();
    let mut labels = Vec::new();
    let mut minima = Vec::new();
    let mut hard_x = Vec::new();
    let mut pref_x = Vec::new();
    let mut hard_y = Vec::new();
    fit::reserve(&mut orders, layout_count, "Canvas free panel orders")?;
    fit::reserve(&mut owners, layout_count, "Canvas free panel owners")?;
    fit::reserve(
        &mut containers,
        layout_count,
        "Canvas free panel containers",
    )?;
    fit::reserve(&mut axis_owners, layout_count, "Canvas free axis owners")?;
    fit::reserve(&mut labels, layout_count, "Canvas free panel labels")?;
    fit::reserve(&mut minima, layout_count, "Canvas free panel minima")?;
    fit::reserve(&mut hard_x, layout_count, "Canvas free panel hard widths")?;
    fit::reserve(
        &mut pref_x,
        layout_count,
        "Canvas free panel preferred widths",
    )?;
    fit::reserve(&mut hard_y, layout_count, "Canvas free panel hard heights")?;
    for (order, free_owner) in placements.free_layout_owners() {
        let rect = free_owner.rect().expect("layout free owner");
        let index = grid_len + order;
        let owner_addr = root.owner_address(index)?;
        let container_addr = root.owner_container_address(index)?;
        let axis_addr = placements
            .axis(index)
            .map(|axis| axis.address(&container_addr))
            .transpose()?;
        let (hard, preferred_width) = if let Some(registered) = root.canvas_plot(index) {
            let round = round.expect("Plot tracks consume their root round");
            let intrinsic = root.plot_intrinsic(&registered.scope.id)?;
            let ranges = super::sizing::axis_inputs(
                root,
                registered,
                round,
                content.is_some_and(|value| value.initial_sizing),
            )
            .0;
            let child_theme =
                &crate::text::TextRequestContext::new(&registered.appearance, request.text);
            let body_min = crate::layout::interior::sizing::combined_body_minimum(
                registered,
                intrinsic,
                &root.operation,
                child_theme,
                Some(ranges),
            )?;
            let mut hard = plot_minimum(
                registered,
                intrinsic,
                &root.operation,
                root.canvas_prose(&registered.scope.id),
                child_theme,
                ranges,
            )?;
            let gutters = round.assigned_axis_gutters(&owner_addr);
            let ink = round.insets(&owner_addr, FeedbackKind::OwnedInk);
            let gutter_w = gutters[0] + gutters[1] + ink[0] + ink[1];
            let gutter_h = gutters[2] + gutters[3] + ink[2] + ink[3];
            hard.0 = hard.0.max(body_min.0 + gutter_w);
            hard.1 += gutter_h;
            let title = root.canvas_prose(&registered.scope.id).widths();
            let sources = registered.source.prose();
            let present = sources.map(|value| value.is_some());
            let preferred = if content.is_some() {
                let (_, body) = crate::layout::interior::sizing::combined_body_preference(
                    registered.source,
                    registered,
                    intrinsic,
                    &root.operation,
                    child_theme,
                    Some(ranges),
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
                let pref_gutters = if content.is_some_and(|value| value.width.is_natural()) {
                    let (left, right) =
                        crate::layout::interior::sizing::horizontal_gutter_preference(
                            registered.source,
                            Some(registered),
                            &root.operation,
                            child_theme,
                        )?;
                    (left + right).max(gutter_w)
                } else {
                    gutter_w
                };
                width += pref_gutters;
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
            (hard, hard.0.max(preferred))
        } else if let Some(super::PanelIntrinsics::Axis(intrinsic)) =
            root.canvas_panels()[index].as_ref()
        {
            let axis = placements.axis(index).expect("prepared axis");
            let hard = axis.minimum(
                *intrinsic,
                &container_addr,
                round.expect("Canvas axis round"),
            )?;
            (
                hard,
                if content.is_some_and(|c| c.width.is_natural()) {
                    intrinsic.preferred_width.max(hard.0)
                } else {
                    hard.0
                },
            )
        } else if let Some(super::PanelIntrinsics::Text(text)) =
            root.canvas_panels()[index].as_ref()
        {
            (text.minimum, text.preferred_width)
        } else if let Some(super::PanelIntrinsics::Element(element)) =
            root.canvas_panels()[index].as_ref()
        {
            element.width_requirements().unwrap_or(((0.0, 0.0), 0.0))
        } else if let Some((guide, theme)) = root.guide_panel(index) {
            guide.intrinsics(&theme)?
        } else if let Some(image) = placements.fixed(index) {
            (
                image.minimum(),
                image.preferred_width(
                    content.is_some_and(|value| value.width.requires_fixed_width())
                        && rect.is_fraction(),
                )?,
            )
        } else if let Some(child_scope) = root.child_scope(index) {
            let child_round = round.expect("Canvas nested free panel round");
            let hard = super::sizing::nested_minimum(child_scope, child_round, parity)?;
            let preferred = if let Some(content) = content.filter(|_| rect.is_fraction()) {
                super::sizing::nested_preferred_width(
                    child_scope,
                    content.round,
                    content.measurements,
                    content.width.requires_fixed_width(),
                    parity,
                )?
            } else {
                hard.0
            };
            (hard, hard.0.max(preferred))
        } else {
            match empty_canvas_owner(placements, root, index)? {
                EmptyCanvasOwner::DormantLegend => ((0.0, 0.0), 0.0),
                EmptyCanvasOwner::Reserved(_)
                | EmptyCanvasOwner::Vacant
                | EmptyCanvasOwner::EmptyCell => {
                    return Err(Error::Render(
                        "Canvas free panel has no supported content payload".into(),
                    ));
                }
            }
        };
        let raw_hard_w = required(hard.0)?;
        let raw_pref_w = required(preferred_width.max(hard.0))?;
        let raw_hard_h = required(hard.1)?;
        orders.push(order);
        owners.push(owner_addr);
        containers.push(container_addr);
        axis_owners.push(axis_addr);
        labels.push(placements.owner_label_prefixed(&root.prefix_path(), index));
        minima.push((pixels(raw_hard_w), pixels(raw_hard_h)));
        hard_x.push(raw_hard_w);
        pref_x.push(raw_pref_w);
        hard_y.push(raw_hard_h);
    }
    Ok(PreparedFreeRequirements {
        orders,
        owners,
        containers,
        axis_owners,
        labels,
        minima,
        hard_x,
        pref_x,
        hard_y,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "free-panel width diagnosis needs requirements, owner, source, text request and allocation inputs"
)]
fn resolve_free_width_miss(
    placements: &super::placement::Placements,
    prepared: &PreparedFreeRequirements,
    root: CanvasScope<'_, '_>,
    scope: &FitScope,
    request: &crate::text::TextRequestContext<'_, '_>,
    origin_q: i64,
    total: Option<i64>,
    fallback: crate::layout::fit::FitFailure,
    parity: &mut OriginParity,
) -> Result<crate::layout::fit::FitFailure, Error> {
    let mut least = None;
    for (pos, &order) in prepared.orders.iter().enumerate() {
        let free_owner = &placements.free_owners()[order];
        let rect = free_owner.rect().expect("layout free owner");
        if total.is_none() && !rect.is_pixels() {
            continue;
        }
        let index = placements.grid_len() + order;
        let Some(super::PanelIntrinsics::Element(element)) =
            root.canvas_panels().get(index).and_then(Option::as_ref)
        else {
            continue;
        };
        if !element.is_responsive() {
            continue;
        }
        let span_q = crate::layout::kernel::free_axis_span(
            rect,
            CutAxisKind::Columns,
            origin_q,
            total.unwrap_or(0),
            parity,
        )?;
        if span_q <= 0 || span_q >= prepared.hard_x[pos] {
            continue;
        }
        let owner = FitScope::new(&prepared.containers[pos], scope.ordinal);
        let constraints = crate::layout::Constraints::new(0.0, Some(pixels(span_q)), 0.0, None)?;
        if let FitOutcome::Miss(mut failure) = element.measure_plan(constraints, &owner, request)? {
            failure.message = format!("Canvas {}: {}", prepared.labels[pos], failure.message);
            crate::layout::fit::FitFailure::retain_least(&mut least, failure);
        }
    }
    Ok(least.unwrap_or(fallback))
}

fn free_x_requirements<'a>(
    placements: &super::placement::Placements,
    prepared: &'a PreparedFreeRequirements,
) -> Result<Vec<FreeAxisRequirement<'a>>, Error> {
    let mut reqs = Vec::new();
    fit::reserve(
        &mut reqs,
        prepared.orders.len(),
        "Canvas free column requirements",
    )?;
    for (pos, &order) in prepared.orders.iter().enumerate() {
        let free_owner = &placements.free_owners()[order];
        let (address, kind) = match &prepared.axis_owners[pos] {
            Some(axis_address) => (axis_address, FitKind::Tick),
            None => (&prepared.owners[pos], FitKind::TrackOrResidual),
        };
        reqs.push(FreeAxisRequirement {
            rect: free_owner.rect().expect("layout free owner"),
            hard: prepared.hard_x[pos],
            preferred: prepared.pref_x[pos],
            kind,
            address,
            label: &prepared.labels[pos],
        });
    }
    Ok(reqs)
}

fn build_free_assignment(
    placements: &super::placement::Placements,
    prepared: &PreparedFreeRequirements,
    boxes: Vec<PixelRect>,
    y_upper_clamped: bool,
) -> Result<FreeAssignment, Error> {
    let free_count = placements.free_count();
    let mut owners = Vec::new();
    fit::reserve(&mut owners, free_count, "Canvas free panel boxes")?;
    owners.resize(free_count, None);
    let mut minima = Vec::new();
    fit::reserve(&mut minima, free_count, "Canvas free panel minima")?;
    minima.resize(free_count, None);
    if boxes.len() != prepared.orders.len() || prepared.orders.len() != prepared.minima.len() {
        return Err(Error::Render(
            "Canvas free panel assignment count mismatch".into(),
        ));
    }
    for ((order, box_rect), minimum) in prepared
        .orders
        .iter()
        .copied()
        .zip(boxes)
        .zip(prepared.minima.iter().copied())
    {
        crate::operation::check()?;
        let slot = owners
            .get_mut(order)
            .ok_or_else(|| Error::Render("Canvas free panel order out of bounds".into()))?;
        *slot = Some(box_rect);
        let minimum_slot = minima
            .get_mut(order)
            .ok_or_else(|| Error::Render("Canvas free panel order out of bounds".into()))?;
        *minimum_slot = Some(minimum);
    }
    Ok(FreeAssignment {
        owners,
        minima,
        y_upper_clamped,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "free-panel height requirements cover plots, axes, text, elements, nested canvases and dormant legends"
)]
fn free_y_requirements<'a>(
    placements: &super::placement::Placements,
    prepared: &'a PreparedFreeRequirements,
    x_intervals: &[(i64, i64)],
    root: CanvasScope<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    content: Option<&ContentSizing<'_, '_>>,
    parity: &mut OriginParity,
) -> Result<FitOutcome<Vec<FreeAxisRequirement<'a>>>, Error> {
    let grid_len = placements.grid_len();
    let mut reqs = Vec::new();
    fit::reserve(
        &mut reqs,
        prepared.orders.len(),
        "Canvas free row requirements",
    )?;
    for (pos, &order) in prepared.orders.iter().enumerate() {
        let free_owner = &placements.free_owners()[order];
        let rect = free_owner.rect().expect("layout free owner");
        let index = grid_len + order;
        let (rel_x0, rel_x1) = x_intervals[pos];
        let width = pixels(checked(i128::from(rel_x1) - i128::from(rel_x0))?);
        let guide = root.guide_panel(index);
        let preferred_height = if content.is_none() && guide.is_none() {
            0.0
        } else if let Some((guide, theme)) = guide {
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
                super::sizing::axis_inputs(root, registered, content.round, content.initial_sizing),
                root.canvas_guide_use(index, registered),
                content.round,
                &prepared.owners[pos],
                [0; 4],
                content.measurements,
                &dependencies,
            )?
        } else if let (Some(content), Some(super::PanelIntrinsics::Axis(intrinsic))) =
            (content, root.canvas_panels()[index].as_ref())
        {
            placements
                .axis(index)
                .expect("prepared axis")
                .preferred_height(*intrinsic, &prepared.containers[pos], content.round)?
        } else if let Some(text) = placements.text(index) {
            if rect.is_fraction() {
                super::text_panel::natural_height(text.as_ref(), width, request)?
            } else {
                0.0
            }
        } else if let Some(super::PanelIntrinsics::Element(element)) =
            root.canvas_panels()[index].as_ref()
        {
            if rect.is_fraction() {
                let scope = FitScope::new(&prepared.containers[pos], 0);
                match element.natural_height(width, &scope, request)? {
                    FitOutcome::Measured(height) => height,
                    FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                }
            } else {
                0.0
            }
        } else if let Some(image) = placements.fixed(index) {
            if rect.is_fraction() {
                image.preferred_height(width)?
            } else {
                0.0
            }
        } else if let Some(child_scope) = root.child_scope(index) {
            if let Some(content) = content.filter(|_| rect.is_fraction()) {
                super::sizing::nested_preferred_height(
                    child_scope,
                    width,
                    content.round,
                    content.measurements,
                    parity,
                )?
            } else {
                0.0
            }
        } else {
            match empty_canvas_owner(placements, root, index)? {
                EmptyCanvasOwner::DormantLegend => 0.0,
                EmptyCanvasOwner::Reserved(_)
                | EmptyCanvasOwner::Vacant
                | EmptyCanvasOwner::EmptyCell => {
                    return Err(Error::Render(
                        "Canvas free panel has no supported content payload".into(),
                    ));
                }
            }
        };
        let pref_q = required(preferred_height)?.max(prepared.hard_y[pos]);
        let (address, kind) = match &prepared.axis_owners[pos] {
            Some(axis_address) => (axis_address, FitKind::Tick),
            None => (&prepared.owners[pos], FitKind::TrackOrResidual),
        };
        reqs.push(FreeAxisRequirement {
            rect,
            hard: prepared.hard_y[pos],
            preferred: pref_q,
            kind,
            address,
            label: &prepared.labels[pos],
        });
    }
    Ok(FitOutcome::Measured(reqs))
}

fn free_boxes_from_intervals(
    content_left_q: i64,
    content_top_q: i64,
    x_intervals: &[(i64, i64)],
    y_intervals: &[(i64, i64)],
) -> Result<Vec<PixelRect>, Error> {
    let mut boxes = Vec::new();
    fit::reserve(&mut boxes, x_intervals.len(), "Canvas free panel boxes")?;
    for (&(rel_left, rel_right), &(rel_top, rel_bot)) in x_intervals.iter().zip(y_intervals) {
        let left = checked(i128::from(content_left_q) + i128::from(rel_left))?;
        let right = checked(i128::from(content_left_q) + i128::from(rel_right))?;
        let top = checked(i128::from(content_top_q) - i128::from(rel_top))?;
        let bottom = checked(i128::from(content_top_q) - i128::from(rel_bot))?;
        boxes.push(PixelRect::new(
            pixels(left),
            pixels(right),
            pixels(bottom),
            pixels(top),
        ));
    }
    Ok(boxes)
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "computes combined hard minima across grid tracks, split cuts, and free LayoutRect panels"
)]
pub(super) fn minimum(
    placements: &super::placement::Placements,
    cuts: (&[PositionComponent], &[PositionComponent]),
    origin: (i64, i64),
    root: CanvasScope<'_, '_>,
    round: &crate::layout::kernel::FeedbackRound,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    parity: &mut OriginParity,
) -> Result<FitOutcome<(f64, f64)>, Error> {
    let mut result = [0.0; 2];
    if placements.is_grid() {
        let (rows, columns) = placements.shape();
        let grid_len = placements.grid_len();
        let owners = crate::data::source::collect_source(
            (0..grid_len).map(|index| root.owner_address(index)),
        )?;
        let containers = crate::data::source::collect_source(
            (0..grid_len).map(|index| root.owner_container_address(index)),
        )?;
        let axis_owners = crate::data::source::collect_source((0..grid_len).map(|index| {
            placements
                .axis(index)
                .map(|axis| axis.address(&containers[index]))
                .transpose()
        }))?;
        let mut requirements = [Vec::new(), Vec::new()];
        let mut cut_requirements = [Vec::new(), Vec::new()];
        for (index, address) in owners.iter().enumerate() {
            check_cancellation(index)?;
            let Some(footprint) = placements.footprint(index) else {
                continue;
            };
            let Some(hard) = owner_hard_minimum(
                placements,
                root,
                round,
                request,
                index,
                &containers[index],
                parity,
            )?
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
        let header_min = minimum_headers(root, rows, columns, request)?;
        for (axis, headers) in header_min.headers.iter().enumerate() {
            if headers.is_empty() {
                continue;
            }
            fit::reserve(
                &mut requirements[axis],
                headers.len(),
                "Canvas header minimum requirements",
            )?;
            fit::reserve(
                &mut cut_requirements[axis],
                headers.len(),
                "Canvas header cut minimum requirements",
            )?;
            for (index, header) in headers.iter().enumerate() {
                check_cancellation(index)?;
                requirements[axis].push(GridRequirement {
                    start: header.start,
                    span: header.span,
                    hard: header.hard,
                    preferred: header.hard,
                    fill: false,
                    address: &header.address,
                });
                cut_requirements[axis].push(CutRequirement {
                    start: header.start,
                    span: header.span,
                    hard: header.hard,
                    preferred: header.hard,
                    kind: FitKind::TrackOrResidual,
                    address: &header.address,
                });
            }
        }
        let row_header_q = required(header_min.row_header_width)?;
        let col_header_q = required(header_min.column_header_height)?;
        let col_origin = checked(i128::from(origin.0) + i128::from(row_header_q))?;
        let row_origin = checked(i128::from(origin.1) + i128::from(col_header_q))?;
        let row_insets = (!header_min.row_title_insets.is_empty())
            .then_some(header_min.row_title_insets.as_slice());
        let column_base = base_track_specs(
            &root.canvas().column_tracks,
            columns,
            "Canvas column minimum tracks",
        )?;
        let row_base =
            base_track_specs(&root.canvas().row_tracks, rows, "Canvas row minimum tracks")?;
        let gaps = request.canvas_gaps()?;
        for (axis, ((count, axis_cuts), (kind, origin_q, extra_q, insets, base))) in [columns, rows]
            .into_iter()
            .zip([cuts.0, cuts.1])
            .zip([
                (
                    CutAxisKind::Columns,
                    col_origin,
                    row_header_q,
                    None,
                    column_base.as_slice(),
                ),
                (
                    CutAxisKind::Rows,
                    row_origin,
                    col_header_q,
                    row_insets,
                    row_base.as_slice(),
                ),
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
                insets,
                base,
                &requirements[axis],
                &cut_requirements[axis],
                scope,
                parity,
            )? {
                FitOutcome::Measured(span) => {
                    result[axis] = if extra_q > 0 {
                        pixels(checked(i128::from(extra_q) + i128::from(required(span)?))?)
                    } else {
                        span
                    };
                }
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            }
        }
    }
    if placements.has_layout_free_panels() {
        let grid_len = placements.grid_len();
        let layout_count = placements.layout_free_count();
        let orders = crate::data::source::collect_source(
            placements.free_layout_owners().map(|(order, _)| Ok(order)),
        )?;
        let owners = crate::data::source::collect_source(
            orders
                .iter()
                .map(|&order| root.owner_address(grid_len + order)),
        )?;
        let containers = crate::data::source::collect_source(
            orders
                .iter()
                .map(|&order| root.owner_container_address(grid_len + order)),
        )?;
        let axis_owners =
            crate::data::source::collect_source(orders.iter().enumerate().map(|(pos, &order)| {
                placements
                    .axis(grid_len + order)
                    .map(|axis| axis.address(&containers[pos]))
                    .transpose()
            }))?;
        let labels = crate::data::source::collect_source(orders.iter().map(|&order| {
            Ok(placements.owner_label_prefixed(&root.prefix_path(), grid_len + order))
        }))?;
        let mut free_reqs = [Vec::new(), Vec::new()];
        fit::reserve(&mut free_reqs[0], layout_count, "Canvas free minimum x")?;
        fit::reserve(&mut free_reqs[1], layout_count, "Canvas free minimum y")?;
        for (pos, &order) in orders.iter().enumerate() {
            let index = grid_len + order;
            let free_owner = &placements.free_owners()[order];
            let rect = free_owner.rect().expect("layout free owner");
            let Some(hard) = owner_hard_minimum(
                placements,
                root,
                round,
                request,
                index,
                &containers[pos],
                parity,
            )?
            else {
                continue;
            };
            let (address, kind) = match &axis_owners[pos] {
                Some(axis_address) => (axis_address, FitKind::Tick),
                None => (&owners[pos], FitKind::TrackOrResidual),
            };
            for (axis, span) in [hard.0, hard.1].into_iter().enumerate() {
                let hard_q = required(span)?;
                free_reqs[axis].push(FreeAxisRequirement {
                    rect,
                    hard: hard_q,
                    preferred: hard_q,
                    kind,
                    address,
                    label: &labels[pos],
                });
            }
        }
        for (axis, (kind, origin_q)) in [
            (CutAxisKind::Columns, origin.0),
            (CutAxisKind::Rows, origin.1),
        ]
        .into_iter()
        .enumerate()
        {
            let min_total = placements
                .is_grid()
                .then(|| required(result[axis]))
                .transpose()?;
            match allocate_free_axis(
                kind,
                origin_q,
                None,
                min_total,
                None,
                &free_reqs[axis],
                scope,
                parity,
            )? {
                FitOutcome::Measured(alloc) => result[axis] = pixels(alloc.total),
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            }
        }
    }
    Ok(FitOutcome::Measured((result[0], result[1])))
}

pub(super) struct FreeAssignment {
    pub owners: Vec<Option<PixelRect>>,
    pub minima: Vec<Option<(f64, f64)>>,
    pub y_upper_clamped: bool,
}

pub(super) struct CanvasGridAssignment {
    pub owners: Vec<Option<PixelRect>>,
    pub owner_minima: Vec<Option<(f64, f64)>>,
    pub free: Option<Box<FreeAssignment>>,
    pub tracks: Option<DeclaredTracks>,
    pub headers: Vec<CanvasHeaderPlan>,
    pub row_titles: Vec<CanvasHeaderPlan>,
    pub size: (f64, f64),
    pub content_insets: Vec<[i64; 4]>,
    pub y_upper_clamped: bool,
    pub y_upper_max: Option<f64>,
}

impl CanvasGridAssignment {
    pub(super) fn free_owners(&self) -> &[Option<PixelRect>] {
        self.free
            .as_deref()
            .map_or(&[], |free| free.owners.as_slice())
    }

    pub(super) fn free_owner_minima(&self) -> &[Option<(f64, f64)>] {
        self.free
            .as_deref()
            .map_or(&[], |free| free.minima.as_slice())
    }

    pub(super) fn free_y_upper_clamped(&self) -> bool {
        self.free
            .as_deref()
            .is_some_and(|free| free.y_upper_clamped)
    }

    pub(super) fn owner_rect(&self, index: usize) -> Option<PixelRect> {
        if index < self.owners.len() {
            self.owners[index]
        } else {
            self.free_owners()
                .get(index - self.owners.len())
                .copied()
                .flatten()
        }
    }

    pub(super) fn all_owners(&self) -> Result<std::borrow::Cow<'_, [Option<PixelRect>]>, Error> {
        let free_owners = self.free_owners();
        if free_owners.is_empty() {
            return Ok(std::borrow::Cow::Borrowed(&self.owners));
        }
        let total = self
            .owners
            .len()
            .checked_add(free_owners.len())
            .ok_or_else(|| Error::Render("Canvas owner count overflowed".into()))?;
        let mut all = Vec::new();
        fit::reserve(&mut all, total, "Canvas combined owners")?;
        all.extend_from_slice(&self.owners);
        all.extend_from_slice(free_owners);
        Ok(std::borrow::Cow::Owned(all))
    }

    pub(super) fn observe(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        if let Some(tracks) = &self.tracks {
            tracks.observe(round)?;
        }
        let free_owners = self.free_owners();
        if !free_owners.is_empty() {
            round.observe_count(free_owners.len())?;
            for &rect in free_owners {
                if let Some(rect) = rect {
                    round.observe_box(rect)?;
                }
            }
        }
        Ok(())
    }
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WidthSizing {
    Assigned,
    Natural,
    NaturalRelaxedFixed,
}

impl WidthSizing {
    pub(super) const fn is_natural(self) -> bool {
        !matches!(self, Self::Assigned)
    }

    pub(super) const fn requires_fixed_width(self) -> bool {
        matches!(self, Self::Natural)
    }
}

pub(super) struct ContentSizing<'a, 'src> {
    pub source: &'a super::Canvas,
    pub root: CanvasScope<'a, 'src>,
    pub output_dimensions: Option<crate::layout::RootSize>,
    pub initial_sizing: bool,
    pub round: &'a crate::layout::kernel::FeedbackRound,
    pub measurements: Option<&'a super::sizing::HeightMeasurements>,
    pub shared_allocation: Option<GuideAllocation>,
    pub width: WidthSizing,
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
    root: CanvasScope<'_, '_>,
    round: Option<&crate::layout::kernel::FeedbackRound>,
    column_headers: &[CanvasHeader],
    row_headers: &[CanvasHeader],
    row_titles: &[CanvasHeader],
    gutters: &[(usize, usize, EdgeSpaceRequirements)],
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_, '_>>,
    parity: &mut OriginParity,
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
            parity,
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
    content: &ContentSizing<'_, '_>,
    parity: &mut OriginParity,
) -> Result<FitOutcome<(f64, Option<f64>)>, Error> {
    if !content.width.is_natural() {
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
            parity,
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
    reason = "gridless Canvas::free() layout solves X then constrained Y directly over LayoutRect declarations"
)]
fn measure_free_only(
    outer: PixelRect,
    top_origin: i64,
    placements: &super::placement::Placements,
    root: CanvasScope<'_, '_>,
    round: Option<&crate::layout::kernel::FeedbackRound>,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_, '_>>,
    phase: Phase,
    parity: &mut OriginParity,
) -> Result<FitOutcome<Measurement>, Error> {
    if !placements.has_layout_free_panels() {
        return Err(Error::Render(
            "Canvas::free() has no placed free panels".into(),
        ));
    }
    let prepared = prepare_free_requirements(placements, root, round, request, content, parity)?;
    let column_reqs = free_x_requirements(placements, &prepared)?;
    let content_left_q = nearest_spatial_quanta(outer.x0)?;
    let natural_width = content.is_some_and(|value| value.width.is_natural());
    let total_x = if natural_width {
        None
    } else {
        let span = i128::from(nearest_spatial_quanta(outer.x1)?) - i128::from(content_left_q);
        if span <= 0 {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                "Canvas leaves no width for free panels",
            )));
        }
        Some(checked(span)?)
    };
    let free_x = match allocate_free_axis(
        CutAxisKind::Columns,
        content_left_q,
        total_x,
        None,
        None,
        &column_reqs,
        scope,
        parity,
    )? {
        FitOutcome::Measured(value) => value,
        FitOutcome::Miss(reason) => {
            let reason = resolve_free_width_miss(
                placements,
                &prepared,
                root,
                scope,
                request,
                content_left_q,
                total_x,
                reason,
                parity,
            )?;
            return Ok(FitOutcome::Miss(reason));
        }
    };
    if phase == Phase::Columns {
        return Ok(FitOutcome::Measured(Measurement::Columns(
            pixels(free_x.total),
            None,
        )));
    }
    let row_reqs = match free_y_requirements(
        placements,
        &prepared,
        &free_x.intervals,
        root,
        request,
        content,
        parity,
    )? {
        FitOutcome::Measured(reqs) => reqs,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    let natural_height = content.is_some_and(|value| value.natural_height);
    let content_bottom_q = nearest_spatial_quanta(outer.y0)?;
    let content_top_q = nearest_spatial_quanta(outer.y1)?;
    let total_y = if natural_height {
        None
    } else {
        let span = i128::from(content_top_q) - i128::from(content_bottom_q);
        if span <= 0 {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                "Canvas leaves no height for free panels",
            )));
        }
        Some(checked(span)?)
    };
    let free_y = match allocate_free_axis(
        CutAxisKind::Rows,
        top_origin,
        total_y,
        None,
        None,
        &row_reqs,
        scope,
        parity,
    )? {
        FitOutcome::Measured(value) => value,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    let resolved_top_q = if natural_height {
        checked(i128::from(content_bottom_q) + i128::from(free_y.total))?
    } else {
        content_top_q
    };
    let free_owners = free_boxes_from_intervals(
        content_left_q,
        resolved_top_q,
        &free_x.intervals,
        &free_y.intervals,
    )?;
    let free = build_free_assignment(placements, &prepared, free_owners, free_y.upper_clamped)?;
    Ok(FitOutcome::Measured(Measurement::Complete(
        CanvasGridAssignment {
            owners: Vec::new(),
            owner_minima: Vec::new(),
            free: Some(Box::new(free)),
            tracks: None,
            headers: Vec::new(),
            row_titles: Vec::new(),
            size: (pixels(free_x.total), pixels(free_y.total)),
            content_insets: Vec::new(),
            y_upper_clamped: free_y.upper_clamped,
            y_upper_max: None,
        },
    )))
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
    root: CanvasScope<'_, '_>,
    round: Option<&crate::layout::kernel::FeedbackRound>,
    column_headers: &[CanvasHeader],
    row_headers: &[CanvasHeader],
    row_titles: &[CanvasHeader],
    gutters: &[(usize, usize, EdgeSpaceRequirements)],
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_, '_>>,
    phase: Phase,
    parity: &mut OriginParity,
) -> Result<FitOutcome<Measurement>, Error> {
    if root.canvas_topology().slots.len() != placements.len()
        || root.canvas_panels().len() != placements.len()
    {
        return Err(Error::Render(
            "Canvas layout has mismatched declared slots".into(),
        ));
    }
    if !placements.is_grid() {
        if !placements.has_layout_free_panels() {
            return Ok(FitOutcome::Measured(match phase {
                Phase::Columns => Measurement::Columns(outer.width(), None),
                Phase::Complete => Measurement::Complete(CanvasGridAssignment {
                    owners: Vec::new(),
                    owner_minima: Vec::new(),
                    free: None,
                    tracks: None,
                    headers: Vec::new(),
                    row_titles: Vec::new(),
                    size: (outer.width(), outer.height()),
                    content_insets: Vec::new(),
                    y_upper_clamped: false,
                    y_upper_max: None,
                }),
            }));
        }
        return measure_free_only(
            outer, top_origin, placements, root, round, request, scope, content, phase, parity,
        );
    }
    let (rows, columns) = placements.shape();
    let count = rows
        .checked_mul(columns)
        .ok_or_else(|| Error::Render("Canvas Grid topology overflowed".into()))?;
    if rows == 0 || columns == 0 || placements.grid_len() != count {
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
    let (row_header_plans, row_header_width) = measure_row_headers(root, rows, row_headers, theme)?;
    let header_outer = outer;
    let outer = PixelRect::new(outer.x0 + row_header_width, outer.x1, outer.y0, outer.y1);
    if outer.width() <= 0.0 && !content.is_some_and(|value| value.width.is_natural()) {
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
    if content.is_some_and(|value| value.width.is_natural()) {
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
                let Some(footprint) = root.plots[id.slot]
                    .scope
                    .canvas_slot
                    .and_then(|index| placements.footprint(index))
                else {
                    return maximum;
                };
                [
                    maximum[0].max(column_insets[footprint.column][0]),
                    maximum[1].max(column_insets[footprint.column + footprint.column_span - 1][1]),
                ]
            });
            for id in group {
                let Some(footprint) = root.plots[id.slot]
                    .scope
                    .canvas_slot
                    .and_then(|index| placements.footprint(index))
                else {
                    continue;
                };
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
    let grid = root.grid_address()?;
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
                let (_, body) = crate::layout::interior::sizing::combined_body_preference(
                    registered.source,
                    registered,
                    intrinsic,
                    &root.operation,
                    child_theme,
                    Some(ranges),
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
        } else if let Some(child_scope) = root.child_scope(index) {
            let child_round = round.expect("Canvas nested grid round");
            let hard = super::sizing::nested_minimum(child_scope, child_round, parity)?;
            let preferred = if let Some(content) = content {
                super::sizing::nested_preferred_width(
                    child_scope,
                    content.round,
                    content.measurements,
                    content.width.requires_fixed_width(),
                    parity,
                )?
            } else {
                hard.0
            };
            Some((hard, hard.0.max(preferred)))
        } else if let Some(super::PanelIntrinsics::Axis(intrinsic)) =
            root.canvas_panels()[index].as_ref()
        {
            let axis = placements.axis(index).expect("prepared axis");
            let hard = axis.minimum(*intrinsic, address, round.expect("Canvas axis round"))?;
            Some((
                hard,
                if content.is_some_and(|c| c.width.is_natural()) {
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
                image.preferred_width(
                    content.is_some_and(|value| value.width.requires_fixed_width()),
                )?,
            ))
        } else {
            match empty_canvas_owner(placements, root, index)? {
                EmptyCanvasOwner::Reserved(minimum) => Some((minimum, minimum.0)),
                EmptyCanvasOwner::DormantLegend
                | EmptyCanvasOwner::Vacant
                | EmptyCanvasOwner::EmptyCell => None,
            }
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
        row_header_owners.push(
            root.prefix_address()
                .child(AddressRole::CanvasHeader, ordinal)?,
        );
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
            root.prefix_address().child(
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
        let owner = root.prefix_address().child(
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
    if (cuts.0.is_empty() && width <= 0 && !content.is_some_and(|value| value.width.is_natural()))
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
    let column_base = base_track_specs(
        &root.canvas().column_tracks,
        columns,
        "Canvas column tracks",
    )?;
    let row_base = base_track_specs(&root.canvas().row_tracks, rows, "Canvas row tracks")?;
    let column_require_full = root.canvas().column_tracks.is_empty();
    let row_require_full = root.canvas().row_tracks.is_empty();
    // A single ruler may already exceed the entire available track span.
    // Keep that miss at the offending declaration; joint shortages remain
    // grid conflicts.
    let diagnose =
        |requests: &[GridRequirement<'_>], available: i128, reason| -> Result<_, Error> {
            for child in requests {
                if i128::from(child.hard) > available
                    && child.address.leaf_role() == AddressRole::CanvasCell
                {
                    let index = usize::try_from(child.address.leaf_slot_index())
                        .expect("actual grid index");
                    if let Some(axis) = placements.axis(index) {
                        let owner = FitScope::new(&axis.address(child.address)?, scope.ordinal);
                        let edge = axis.side.as_str();
                        let label = if root.is_root_level() {
                            format!("{:?}", (index / columns, index % columns))
                        } else {
                            placements.owner_label_prefixed(&root.prefix_path(), index)
                        };
                        return Ok(owner.failure(
                            FitKind::Tick,
                            format!(
                            "Canvas {label} {edge} axis cannot fit its measured span and text bands"
                        ),
                        ));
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
                                    element.measure_plan(constraints, &owner, request)?
                                {
                                    failure.message =
                                        format!("Canvas {cell:?}: {}", failure.message);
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
    let (columns, x_positions, grid_width_q, x_upper_max_q) = if cuts.0.is_empty() {
        let columns = match allocate_grid_axis(
            &column_base,
            &widths,
            if content.is_some_and(|value| value.width.is_natural()) {
                None
            } else {
                Some(checked(width)?)
            },
            [0, 0],
            column_gap,
            Some(em),
            &local_columns,
            column_require_full,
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
        let grid_width_q = checked(cursor - i128::from(nearest_spatial_quanta(header_outer.x0)?))?;
        (columns, x_positions, grid_width_q, None)
    } else {
        let alloc = match allocate_cut_axis(
            CutAxisKind::Columns,
            cuts.0,
            x0,
            if content.is_some_and(|value| value.width.is_natural()) {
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
            parity,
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
        let grid_width_q = checked(i128::from(x0) + i128::from(alloc.total) - header_x0)?;
        let x_upper_max_q = alloc
            .upper_bound
            .map(|limit| checked(i128::from(x0) + i128::from(limit) - header_x0))
            .transpose()?;
        (alloc.inner_sizes, x_positions, grid_width_q, x_upper_max_q)
    };
    let content_left_q = nearest_spatial_quanta(header_outer.x0)?;
    let (prepared_free, free_x_alloc, grid_width, x_upper_max) = if placements
        .has_layout_free_panels()
    {
        let prepared =
            prepare_free_requirements(placements, root, round, request, content, parity)?;
        let column_reqs = free_x_requirements(placements, &prepared)?;
        let natural_width = content.is_some_and(|value| value.width.is_natural());
        let total_x = if natural_width {
            None
        } else {
            Some(checked(
                i128::from(nearest_spatial_quanta(header_outer.x1)?) - i128::from(content_left_q),
            )?)
        };
        let free_x = match allocate_free_axis(
            CutAxisKind::Columns,
            content_left_q,
            total_x,
            natural_width.then_some(grid_width_q),
            if natural_width { x_upper_max_q } else { None },
            &column_reqs,
            scope,
            parity,
        )? {
            FitOutcome::Measured(value) => value,
            FitOutcome::Miss(reason) => {
                let reason = resolve_free_width_miss(
                    placements,
                    &prepared,
                    root,
                    scope,
                    request,
                    content_left_q,
                    total_x,
                    reason,
                    parity,
                )?;
                return Ok(FitOutcome::Miss(reason));
            }
        };
        if natural_width && !cuts.0.is_empty() && free_x.total > grid_width_q {
            let expanded_grid_x =
                checked(i128::from(content_left_q) + i128::from(free_x.total) - i128::from(x0))?;
            if let FitOutcome::Miss(reason) = allocate_cut_axis(
                CutAxisKind::Columns,
                cuts.0,
                x0,
                Some(expanded_grid_x),
                column_gap,
                &column_insets,
                &cut_widths,
                Some(em),
                &local_columns,
                scope,
                parity,
            )? {
                return Ok(FitOutcome::Miss(reason));
            }
        }
        let width_q = if natural_width {
            free_x.total
        } else {
            grid_width_q
        };
        (
            Some(prepared),
            Some(free_x),
            pixels(width_q),
            x_upper_max_q.map(pixels),
        )
    } else {
        (None, None, pixels(grid_width_q), x_upper_max_q.map(pixels))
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
            } else if let (Some(content), Some(child_scope)) = (content, root.child_scope(index)) {
                super::sizing::nested_preferred_height(
                    child_scope,
                    width,
                    content.round,
                    content.measurements,
                    parity,
                )?
            } else if let Some(text) = placements.text(index) {
                super::text_panel::natural_height(text.as_ref(), width, theme)?
            } else if let Some(super::PanelIntrinsics::Element(element)) =
                root.canvas_panels()[index].as_ref()
            {
                let scope = FitScope::new(child.address, 0);
                match element.natural_height(width, &scope, request)? {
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
    let (rows, grid_height_q, y_positions, y_upper_clamped, y_upper_max_q) = if cuts.1.is_empty() {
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
            row_require_full,
            scope,
        )? {
            FitOutcome::Measured(value) => value.sizes,
            FitOutcome::Miss(reason) => {
                return Ok(FitOutcome::Miss(diagnose(&heights, height, reason)?))
            }
        };
        let grid_height_q = checked(
            rows.iter().map(|&value| i128::from(value)).sum::<i128>()
                + i128::from(row_gap)
                    * i128::try_from(rows.len().saturating_sub(1))
                        .map_err(|_| Error::Render("Canvas row gap overflowed".into()))?
                + vertical_gutters
                + title_gutters
                + i128::from(header_quanta),
        )?;
        if natural_height {
            y1 = checked(
                i128::from(nearest_spatial_quanta(header_outer.y0)?) + i128::from(grid_height_q)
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
        (rows, grid_height_q, y_positions, false, None)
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
            parity,
        )? {
            FitOutcome::Measured(value) => value,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let grid_height_q = checked(i128::from(alloc.total) + i128::from(header_quanta))?;
        let y_upper_max_q = alloc
            .upper_bound
            .map(|limit| checked(i128::from(limit) + i128::from(header_quanta)))
            .transpose()?;
        if natural_height {
            y1 = checked(
                i128::from(nearest_spatial_quanta(header_outer.y0)?) + i128::from(grid_height_q)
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
            grid_height_q,
            y_positions,
            alloc.upper_clamped,
            y_upper_max_q,
        )
    };
    let (free, grid_height, y_upper_max) = if let (Some(prepared), Some(free_x)) =
        (prepared_free, free_x_alloc)
    {
        let row_reqs = match free_y_requirements(
            placements,
            &prepared,
            &free_x.intervals,
            root,
            request,
            content,
            parity,
        )? {
            FitOutcome::Measured(reqs) => reqs,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let content_bottom_q = nearest_spatial_quanta(header_outer.y0)?;
        let content_top_q = nearest_spatial_quanta(header_outer.y1)?;
        let total_y = if natural_height {
            None
        } else {
            Some(checked(
                i128::from(content_top_q) - i128::from(content_bottom_q),
            )?)
        };
        let free_y = match allocate_free_axis(
            CutAxisKind::Rows,
            top_origin,
            total_y,
            natural_height.then_some(grid_height_q),
            if natural_height { y_upper_max_q } else { None },
            &row_reqs,
            scope,
            parity,
        )? {
            FitOutcome::Measured(value) => value,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        if natural_height && !cuts.1.is_empty() && free_y.total > grid_height_q {
            let mut y_cut_insets = Vec::new();
            crate::layout::fit::reserve(&mut y_cut_insets, rows.len(), "Canvas cut row gutters")?;
            for edges in &row_insets {
                y_cut_insets.push([edges[1], edges[0]]);
            }
            let y_track_top_origin = checked(i128::from(top_origin) + i128::from(header_quanta))?;
            let expanded_grid_y = checked(i128::from(free_y.total) - i128::from(header_quanta))?;
            if let FitOutcome::Miss(reason) = allocate_cut_axis(
                CutAxisKind::Rows,
                cuts.1,
                y_track_top_origin,
                Some(expanded_grid_y),
                row_gap,
                &y_cut_insets,
                &cut_heights,
                Some(em),
                &local_rows,
                scope,
                parity,
            )? {
                return Ok(FitOutcome::Miss(reason));
            }
        }
        let total_h_q = if natural_height {
            free_y.total
        } else {
            grid_height_q
        };
        let resolved_top_q = if natural_height {
            checked(i128::from(content_bottom_q) + i128::from(total_h_q))?
        } else {
            content_top_q
        };
        let free_owners = free_boxes_from_intervals(
            content_left_q,
            resolved_top_q,
            &free_x.intervals,
            &free_y.intervals,
        )?;
        let free = build_free_assignment(placements, &prepared, free_owners, free_y.upper_clamped)?;
        (
            Some(Box::new(free)),
            pixels(total_h_q),
            y_upper_max_q.map(pixels),
        )
    } else {
        (None, pixels(grid_height_q), y_upper_max_q.map(pixels))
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
            free,
            tracks: Some(tracks),
            headers,
            row_titles: measured_row_titles,
            size: (grid_width, grid_height),
            content_insets,
            y_upper_clamped,
            y_upper_max,
        },
    )))
}
