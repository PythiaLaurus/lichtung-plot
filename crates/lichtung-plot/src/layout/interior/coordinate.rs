//! Native coordinate panels. Parents allocate the frame; this common producer
//! selects its axes once and hands the resulting projection to retained marks.

use super::{InteriorRoute, OneCategoricalAxis, StandardCoordinate};
use crate::builder::PlotDescription;
use crate::layout::fit::{self, FitKind, PlanError};
use crate::layout::{Axis, AxisSide, CoordinateLayoutInputs, Layout, Projection};
use crate::spec::{AxisDomain, PlotMeasureContext, PlotRenderResult};
use crate::Error;

/// A single panel owns a primary pair, except for Matrix (per-variable
/// axes) and Heatmap (its cell tracks account for the primary titles).
pub(super) fn title_minima(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> crate::Result<(f64, f64)> {
    use crate::orchestrator::coordinates_extras::titles;
    let mut spans = [0_f64; 2];
    let mut plain = [0_f64; 2];
    if let Some(axes) = registered
        .axes
        .coordinate()
        .filter(|_| registered.source.kind() != crate::plots::PlotKind::Heatmap)
    {
        for (side, span) in spans.iter_mut().enumerate() {
            let (spec, visible) = registered.effective_ticks(side);
            if visible && spec.has_exact() {
                let role = theme.tick_text_appearance([AxisSide::Bottom, AxisSide::Left][side]);
                *span = Axis::exact_minimum(theme, spec.exact_labels(), role, side)?;
            }
            if let Some(text) = axes.label(side) {
                let hard = Axis::title_minimum(theme, text, side == 1)?;
                if titles::default_literal(Some(text)) {
                    plain[side] = hard;
                } else {
                    *span = span.max(hard);
                }
            }
        }
    }
    let [width, height] = titles::minimum(registered, theme, spans)?;
    Ok((width.max(plain[0]), height.max(plain[1])))
}

/// Foundational axis text contributes hard requirements independently from
/// the prepared mark and annotation intrinsics of each family.
#[derive(Debug)]
pub(crate) struct Intrinsics {
    standard: CoordinateLayoutInputs,
    titles: [Option<crate::Text>; 2],
    formats: [Option<std::sync::Arc<crate::numeric::format::NumericFormat>>; 2],
    category_labels: [crate::coordinates::CategoryLabelSelection; 2],
    base_ranges: [(u64, u64); 2],
    logarithmic: bool,
    minimum_body: (f64, f64),
    without_y_categories: f64,
    y_labels_analyzed: bool,
}

impl Intrinsics {
    /// The prepared axis scope is the owner identity. Parent widths, domain
    /// feedback, and hidden shared-axis labels cannot invalidate its analysis.
    pub(crate) fn prepare<'a>(
        intrinsic: &'a crate::orchestrator::root::PlotIntrinsics,
        input: &crate::orchestrator::root::PlotIntrinsicInputs<'_, '_>,
    ) -> Result<&'a Self, Error> {
        let axes = input.registered.axes.coordinate().ok_or_else(|| {
            Error::Render("native coordinate panel requires root-prepared axes".into())
        })?;
        let theme = &input.request;
        let crate::orchestrator::root::PlotIntrinsicKind::Coordinate { value } = intrinsic.kind()
        else {
            unreachable!("coordinate intrinsic slot")
        };
        if value.get().is_none() {
            let summary = Self::analyze(axes, input)?;

            let _ = value.set(Box::new(summary));
        }
        let summary = value.get().expect("initialized panel intrinsics");
        if input.y_visible && !summary.y_labels_analyzed {
            return Err(Error::Render(
                "previously suppressed axis text cannot become active in prepared intrinsics"
                    .into(),
            ));
        }
        let pair = [
            axes.axis(input.registered.source, 0),
            axes.axis(input.registered.source, 1),
        ];
        if summary.formats
            != pair.map(|axis| {
                axis.authored()
                    .expect("coordinate authored intent")
                    .format
                    .clone()
            })
            || summary.category_labels
                != pair.map(|axis| {
                    axis.authored()
                        .expect("coordinate authored intent")
                        .category_labels
                        .clone()
                })
            || summary.base_ranges != axes.ranges().map(|(lo, hi)| (lo.to_bits(), hi.to_bits()))
            || summary.logarithmic != axes.logarithmic()
        {
            return Err(Error::Render(
                "prepared panel intrinsic numeric context changed".into(),
            ));
        }
        if summary.titles.each_ref().map(Option::as_ref) != [axes.label(0), axes.label(1)]
            || !summary.standard.matches(theme)?
        {
            return Err(Error::Render(
                "prepared panel intrinsic typography changed".into(),
            ));
        }
        Ok(summary)
    }

    pub(crate) fn minimum(&self, y_visible: bool) -> (f64, f64) {
        (
            self.minimum_body.0,
            if y_visible {
                self.minimum_body.1
            } else {
                self.without_y_categories
            },
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one traversal owns title, category and formatted terminal intrinsics"
    )]
    fn analyze(
        axes: &crate::orchestrator::registration::PreparedAxesOwner,
        input: &crate::orchestrator::root::PlotIntrinsicInputs<'_, '_>,
    ) -> Result<Self, Error> {
        let theme = &input.request;
        let diagnostic_scope = input.diagnostic_scope;
        let y_labels_visible = input.y_visible;
        let pair = [
            axes.axis(input.registered.source, 0),
            axes.axis(input.registered.source, 1),
        ];
        let _ = diagnostic_scope;
        let standard = CoordinateLayoutInputs::new(theme)?;
        let titles = title_minima(input.registered, theme)?;
        let mut minimum_body = (
            crate::layout::canvas::MINIMUM_PANEL_SPAN.max(titles.0),
            crate::layout::canvas::MINIMUM_PANEL_SPAN.max(titles.1),
        );
        let mut without_y_categories = minimum_body.1;
        for (side, axis) in pair.into_iter().enumerate() {
            let appearance = theme.tick_text_appearance(if side == 0 {
                AxisSide::Bottom
            } else {
                AxisSide::Left
            });
            let (effective, visible) = input.registered.effective_ticks(side);
            if !visible
                || appearance.hidden()
                || appearance.layout.is_some_and(|request| {
                    request.instructions().overlap == Some(crate::text::TextOverlap::Allow)
                        || request
                            .instructions()
                            .visibility
                            .as_ref()
                            .is_some_and(crate::text::TextVisibility::reduces)
                })
            {
                continue;
            }
            if let Some(categories) = axes.categories(side) {
                let labels = &categories.ticks;
                if side == 1 && !y_labels_visible {
                    continue;
                }
                let span = crate::layout::category_label_span(
                    &axis
                        .authored()
                        .expect("coordinate authored intent")
                        .category_labels,
                    labels.len(),
                    |index| {
                        let label = &labels[index].label;
                        let parallel = if side == 0 {
                            fit::intrinsic_widths(
                                theme,
                                label,
                                appearance,
                                "coordinate panel tick label intrinsic",
                            )?
                            .0
                        } else {
                            // Mandatory lines and actual font metrics, not a
                            // nominal single-line height, constrain row slots.
                            theme
                                .measure_appearance_text(
                                    label,
                                    appearance,
                                    crate::layout::PhysicalTextAlignment::Center,
                                    "coordinate panel tick label intrinsic",
                                )?
                                .occupied_size()
                                .1
                        };
                        Ok(parallel + 2.0 * crate::layout::panel::LABEL_CLEARANCE)
                    },
                )?;
                if side == 0 {
                    minimum_body.0 = minimum_body.0.max(span);
                } else {
                    minimum_body.1 = minimum_body.1.max(span);
                }
            } else if !effective.has_exact()
                && axis.source.temporal.is_none()
                && !axis.empty_numeric_source()?
            {
                // The terminal source is derived from this scientific domain,
                // using the same indivisible numeric formatter as tick selection.
                let value = f64::midpoint(axes.ranges()[side].0, axes.ranges()[side].1);
                let power = axes.logarithmic() && side == 0;
                let label = if let Some(probe) =
                    if let Some(shared) = input.registered.shared_primary_ticks[side].as_ref() {
                        let binding = crate::numeric::source::NumericBinding::shared(
                            &input.operation.root_identity(),
                            input.operation,
                            &shared.owner,
                        )?;
                        axis.numeric_probe_with(theme, binding, effective.as_ref())?
                    } else {
                        axis.numeric_probe(
                            theme,
                            input.registered.axis_numeric_binding(input.operation)?,
                        )?
                    } {
                    crate::data::source::copy_source_string(&probe.labels[1])?
                } else {
                    crate::layout::panel::format_label(value, power, false, 0)?
                };
                let plan = theme.measure_appearance_text(
                    &label,
                    appearance,
                    crate::layout::PhysicalTextAlignment::Center,
                    "numeric terminal source intrinsic",
                )?;
                let parallel = terminal_parallel_minimum(
                    &plan,
                    if side == 0 {
                        AxisSide::Bottom
                    } else {
                        AxisSide::Left
                    },
                )?;
                if side == 0 {
                    minimum_body.0 = minimum_body.0.max(parallel);
                } else {
                    minimum_body.1 = minimum_body.1.max(parallel);
                    without_y_categories = minimum_body.1;
                }
            }
        }
        Ok(Self {
            standard,
            titles: [axes.copy_label(0)?, axes.copy_label(1)?],
            formats: pair.map(|axis| {
                axis.authored()
                    .expect("coordinate authored intent")
                    .format
                    .clone()
            }),
            category_labels: pair.map(|axis| {
                axis.authored()
                    .expect("coordinate authored intent")
                    .category_labels
                    .clone()
            }),
            base_ranges: axes.ranges().map(|(lo, hi)| (lo.to_bits(), hi.to_bits())),
            logarithmic: axes.logarithmic(),
            minimum_body,
            without_y_categories,
            y_labels_analyzed: y_labels_visible,
        })
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "text plans and their half extents retain canonical i64 CSS quanta"
)]
pub(crate) fn terminal_parallel_minimum(
    plan: &crate::layout::ResolvedTextPlan,
    side: AxisSide,
) -> Result<f64, Error> {
    use crate::render::backend::{PlannedTextPlacement, Point2D, TextAnchor};
    let (length, half, anchor) = match side {
        AxisSide::Bottom => (plan.width(), plan.width_quanta, TextAnchor::Middle),
        AxisSide::Left => (plan.height(), plan.height_quanta, TextAnchor::End),
    };
    let half = crate::render::backend::nearest_even_text_half(half)
        .ok_or_else(|| Error::Render("numeric intrinsic half extent overflow".into()))?
        as f64
        / 1024.0;
    let (mut lower, mut upper) = match side {
        AxisSide::Bottom => (-half, length - half),
        AxisSide::Left => (half - length, half),
    };
    let placement = PlannedTextPlacement::middle(Point2D::new(0.0, 0.0), anchor, 0.0);
    if let Some(ink) = crate::render::geometry::planned_text_ink_bounds(
        plan,
        placement.position,
        placement.anchor,
        placement.rotation,
        placement.origin,
        placement.reverse_lines,
    ) {
        let (start, end) = match side {
            AxisSide::Bottom => (ink.left, ink.right),
            AxisSide::Left => (ink.bottom, ink.top),
        };
        lower = lower.min(start);
        upper = upper.max(end);
    }
    let parallel = match side {
        AxisSide::Bottom => (upper - lower).max(plan.fit_width()),
        AxisSide::Left => upper - lower,
    };
    crate::layout::kernel::required_length(parallel + 2.0 * crate::layout::panel::LABEL_CLEARANCE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProjectionViewKey {
    panel: [u64; 4],
    ranges: [(u64, u64); 2],
    categories: [Option<usize>; 2],
}

impl ProjectionViewKey {
    fn new(
        panel: crate::layout::PixelRect,
        ranges: [(f64, f64); 2],
        categories: [Option<usize>; 2],
    ) -> Self {
        Self {
            panel: [
                panel.x0.to_bits(),
                panel.x1.to_bits(),
                panel.y0.to_bits(),
                panel.y1.to_bits(),
            ],
            ranges: ranges.map(|(lower, upper)| (lower.to_bits(), upper.to_bits())),
            categories,
        }
    }
}

#[derive(Debug, Default)]
struct ProjectionCacheState {
    round: Option<usize>,
    entries: Vec<(ProjectionViewKey, Projection)>,
}

#[derive(Debug, Default)]
pub(crate) struct ProjectionCache {
    state: std::sync::Mutex<ProjectionCacheState>,
}

impl ProjectionCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

pub(crate) fn projection_for_panel_cached(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    cache: &ProjectionCache,
    round: usize,
    panel: crate::layout::PixelRect,
    ranges: [(f64, f64); 2],
    categories: [Option<usize>; 2],
) -> Result<Projection, crate::Error> {
    crate::operation::check()?;
    let key = ProjectionViewKey::new(panel, ranges, categories);
    {
        let state = cache.state.lock().map_err(|_| {
            crate::Error::Render("Plot projection cache synchronization failed".into())
        })?;
        if state.round == Some(round) {
            if let Some((_, projection)) = state.entries.iter().find(|(cached, _)| *cached == key) {
                return Ok(projection.clone());
            }
        }
    }
    let projection = projection_for_panel(registered, panel, ranges, categories)?;
    crate::operation::check()?;
    let mut state = cache
        .state
        .lock()
        .map_err(|_| crate::Error::Render("Plot projection cache synchronization failed".into()))?;
    if state.round != Some(round) {
        state.round = Some(round);
        state.entries.clear();
    }
    if let Some((_, cached)) = state.entries.iter().find(|(cached, _)| *cached == key) {
        return Ok(cached.clone());
    }
    state.entries.try_reserve(1).map_err(|error| {
        crate::Error::Render(format!("Plot projection cache reservation failed: {error}").into())
    })?;
    state.entries.push((key, projection.clone()));
    Ok(projection)
}

pub(crate) fn projection_for_panel(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    panel: crate::layout::PixelRect,
    ranges: [(f64, f64); 2],
    categories: [Option<usize>; 2],
) -> Result<Projection, crate::Error> {
    let source = registered.source;
    let panel_path = registered.scope.panel_path();
    let orig_facet = registered.scope.numeric_owner.original_facet.as_ref();
    let (horiz, _, _, _) = source.effective_primary_axis_spec(0, orig_facet, &panel_path);
    let (vert, _, _, _) = source.effective_primary_axis_spec(1, orig_facet, &panel_path);
    let forest_log10 = source.kind() == crate::plots::PlotKind::Forest
        && source.axis_scale_spec() == crate::coordinates::AxisScale::Log10;
    let x_scale = if forest_log10 {
        crate::coordinates::AxisScale::Linear
    } else {
        horiz.scale
    };
    let y_scale = vert.scale;
    let inset_box = crate::orchestrator::coordinates_extras::inset_panel_box_for_panel(
        panel.as_tuple(),
        registered,
    );
    Projection::new(ranges[0], ranges[1], inset_box)
        .with_categories(categories)
        .with_axis_transforms(
            x_scale,
            y_scale,
            horiz.reversed,
            vert.reversed,
            horiz.breaks,
            vert.breaks,
            source.aspect_spec(),
        )?
        .with_coordinates(source.coordinates_spec())
}

impl InteriorRoute {
    #[expect(
        clippy::too_many_lines,
        reason = "one native boundary freezes both sibling axes before projecting retained marks"
    )]
    pub(crate) fn measure(
        self,
        plot: &PlotDescription,
        context: &PlotMeasureContext<'_, '_>,
        request: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<PlotRenderResult, PlanError> {
        self.validate(plot)?;
        let inputs = context.registered.axes.coordinate().ok_or_else(|| {
            Error::Render("native coordinate panel requires root-prepared axes".into())
        })?;
        let valid = match self {
            Self::StandardCoordinate(family) => {
                !inputs.logarithmic()
                    && inputs.categories(1).is_none()
                    && (inputs.categories(0).is_none() || family == StandardCoordinate::Trajectory)
            }
            Self::OneCategoricalAxis(family) => {
                // The prepared source owns orientation and midpoint order. New
                // categorical clusters reuse this boundary without rebuilding it.
                let category_side = match family {
                    OneCategoricalAxis::Bar
                    | OneCategoricalAxis::StackedBar
                    | OneCategoricalAxis::Boxplot
                    | OneCategoricalAxis::Violin
                    | OneCategoricalAxis::Raincloud
                    | OneCategoricalAxis::Interaction => 0,
                    OneCategoricalAxis::PointInterval
                    | OneCategoricalAxis::Coefficient
                    | OneCategoricalAxis::Forest
                    | OneCategoricalAxis::Dumbbell
                    | OneCategoricalAxis::HorizontalBar
                    | OneCategoricalAxis::StackedHorizontalBar => 1,
                };
                inputs.categories(category_side).is_some()
                    && inputs.categories(1 - category_side).is_none()
                    && (!inputs.logarithmic()
                        || (family == OneCategoricalAxis::Forest && inputs.categories(0).is_none()))
            }
            Self::SpecializedGrid(_) => false,
        };
        if !valid {
            return Err(Error::Render("invalid native coordinate axis orientation".into()).into());
        }
        let minimum = plot.intrinsic_body_minimum(
            Some(context.registered),
            context.intrinsic(),
            context.operation,
            request,
            context.assignment.local.ranges(),
        )?;
        let panel = context.assignment.local.body;
        if ![panel.x0, panel.x1, panel.y0, panel.y1]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(Error::Render("native panel assignment must be finite".into()).into());
        }
        if panel.width() < minimum.0 || panel.height() < minimum.1 {
            return Err(context
                .fit_scope()
                .failure(
                    FitKind::TrackOrResidual,
                    "assigned coordinate panel is smaller than its foundational intrinsics",
                )
                .into());
        }
        let [x_range, y_range] = [AxisSide::Bottom, AxisSide::Left].map(|side| {
            let index = usize::from(side == AxisSide::Left);
            if inputs.categories(index).is_some() {
                Ok(inputs.ranges()[index])
            } else {
                context.axis_range(side)
            }
        });
        let source = context.registered.source;
        let panel_path = context.registered.scope.panel_path();
        let orig_facet = context
            .registered
            .scope
            .numeric_owner
            .original_facet
            .as_ref();
        let (horiz_spec, _, horiz_visible, horiz_touched) =
            source.effective_primary_axis_spec(0, orig_facet, &panel_path);
        let (vert_spec, _, vert_visible, vert_touched) =
            source.effective_primary_axis_spec(1, orig_facet, &panel_path);
        let eff_specs = [horiz_spec, vert_spec];
        let eff_visible = [horiz_visible, vert_visible];
        let eff_touched = [horiz_touched, vert_touched];
        let projection = projection_for_panel_cached(
            context.registered,
            context.intrinsic().projection_cache(),
            context.assignment.local.round,
            panel,
            [x_range?, y_range?],
            [inputs.categories(0), inputs.categories(1)]
                .map(|categories| categories.map(|categories| categories.raw.len())),
        )?;

        let mut keys = [None, None];
        let domains = [inputs.categories(0), inputs.categories(1)].map(|categories| {
            if categories.is_some() {
                AxisDomain::Categorical
            } else {
                AxisDomain::Continuous
            }
        });
        let assigned = context
            .axis_pair(crate::orchestrator::assignment::AxisPairScope::Pair)?
            .axes;
        let borrowed_channels = context.registered.policy.borrowed_axes;
        let capture_picking = context.operation.pick_collector.is_some();
        let mut borrowed_sources: [Option<crate::layout::panel::BorrowedAxisSource>; 2] =
            [None, None];
        let mut axes = fit::collect(
            "native coordinate axes",
            (0..2).map(|side| {
                let base = inputs.axis(context.registered.source, side);
                let supplied = if let Some(categories) = inputs.categories(side) {
                    let display = &categories.ticks;
                    if display.len() != categories.raw.len() {
                        return Err(Error::Render(
                            "native category sources are not aligned".into(),
                        )
                        .into());
                    }
                    keys[side] = Some(crate::data::source::collect_source(
                        categories
                            .raw
                            .iter()
                            .map(|label| crate::data::source::copy_source_string(label)),
                    )?);
                    crate::data::source::collect_source(display.iter().map(|tick| {
                        Ok(crate::layout::DisplayTick::new(
                            tick.position,
                            crate::data::source::copy_source_string(&tick.label)?,
                        ))
                    }))?
                } else {
                    Vec::new()
                };
                let assigned = assigned[side];
                // A title-only edit must not replace the prepared tick source
                // (including the raw-to-display projection of exact ticks).
                let authored_override = eff_touched[side]
                    .then_some(&eff_specs[side])
                    .filter(|spec| Some(*spec) != base.authored());
                let merged_policy = if authored_override.is_none() {
                    assigned
                        .domain
                        .shared_tick_group
                        .as_ref()
                        .map(|group| group.policy.apply_to_primary(&eff_specs[side]))
                } else {
                    None
                };
                let authored = merged_policy
                    .as_ref()
                    .or(authored_override)
                    .unwrap_or_else(|| base.authored().expect("coordinate authored intent"));
                let has_exact_ticks = authored.has_exact();
                let tick_labels_visible =
                    eff_visible[side] && context.registered.policy.axis_text.tick_labels[side];
                let capture_temporal = base.source.temporal.is_some()
                    && borrowed_channels[side]
                    && capture_picking
                    && eff_visible[side];
                let (ticks, temporal_values) = if side == 0
                    && inputs.logarithmic()
                    && !has_exact_ticks
                    && authored_override.is_none()
                {
                    let binding = context.registered.axis_numeric_binding(context.operation)?;
                    let plan = if let Some(group) = assigned.domain.shared_tick_group.as_ref() {
                        let shared_proj = assigned
                            .domain
                            .shared_tick_span
                            .filter(|s| s.is_finite() && *s > 0.0)
                            .map(|span| projection.with_axis_span(true, span));
                        let eff_projection = shared_proj.as_ref().unwrap_or(&projection);
                        let view = crate::orchestrator::shared_ticks::SharedTickView::new(
                            assigned.domain.extent,
                            assigned.domain.provenance,
                            eff_projection.panel_box().width(),
                            true,
                            base.source.temporal.as_ref(),
                        );
                        let operation = context.operation;
                        group
                            .major
                            .resolve(
                                &group.owner,
                                view,
                                |owner| -> std::result::Result<
                                    (
                                        crate::layout::NumericTickPlan,
                                        Vec<crate::coordinates::AxisValue>,
                                    ),
                                    PlanError,
                                > {
                                    let shared = crate::numeric::source::NumericBinding::shared(
                                        &operation.root_identity(),
                                        operation,
                                        owner,
                                    )
                                    .map_err(PlanError::Fatal)?;
                                    let log_panel = if shared_proj.is_some() {
                                        crate::layout::PixelRect::new(
                                            panel.x0,
                                            panel.x0 + eff_projection.panel_box().width(),
                                            panel.y0,
                                            panel.y1,
                                        )
                                    } else {
                                        panel
                                    };
                                    let plan = crate::plots::interval_estimate::log_tick_plan(
                                        projection.x_range(),
                                        assigned,
                                        log_panel,
                                        request,
                                        context.fit_scope(),
                                        shared,
                                    )?;
                                    Ok((plan, Vec::new()))
                                },
                            )?
                            .0
                    } else {
                        crate::plots::interval_estimate::log_tick_plan(
                            projection.x_range(),
                            assigned,
                            panel,
                            request,
                            context.fit_scope(),
                            binding,
                        )?
                    };
                    (plan, Vec::new())
                } else {
                    assigned.layout_ticks_with_override_values(
                        supplied,
                        &projection,
                        if side == 0 {
                            AxisSide::Bottom
                        } else {
                            AxisSide::Left
                        },
                        request,
                        context.fit_scope(),
                        context.registered.axis_numeric_binding(context.operation)?,
                        authored_override,
                        tick_labels_visible,
                        capture_temporal,
                    )?
                };
                let minor_enabled = eff_visible[side]
                    && inputs.categories(side).is_none()
                    && base.source.temporal.is_none();
                let minor = if authored_override.is_none() {
                    if let Some(group) = assigned.domain.shared_tick_group.as_ref() {
                        let shared_proj = assigned
                            .domain
                            .shared_tick_span
                            .filter(|s| s.is_finite() && *s > 0.0)
                            .map(|span| {
                                projection.with_axis_span(
                                    if side == 0 {
                                        AxisSide::Bottom
                                    } else {
                                        AxisSide::Left
                                    } == AxisSide::Bottom,
                                    span,
                                )
                            });
                        let eff_projection = shared_proj.as_ref().unwrap_or(&projection);
                        let span = if side == 0 {
                            eff_projection.panel_box().width()
                        } else {
                            eff_projection.panel_box().height()
                        };
                        let major_view = crate::orchestrator::shared_ticks::SharedTickView::new(
                            assigned.domain.extent,
                            assigned.domain.provenance,
                            span,
                            base.source.temporal.is_some() && tick_labels_visible,
                            base.source.temporal.as_ref(),
                        );
                        let show_minor_labels =
                            tick_labels_visible && authored.minor_ticks.labels_visible();
                        let minor_view = crate::orchestrator::shared_ticks::SharedMinorView::new(
                            major_view,
                            minor_enabled,
                            show_minor_labels,
                        );
                        let operation = context.operation;
                        let plan = group.minor.resolve(
                            &group.owner,
                            minor_view,
                            |owner| -> std::result::Result<
                                crate::orchestrator::shared_ticks::SharedMinorPlan,
                                PlanError,
                            > {
                                let binding = crate::numeric::source::NumericBinding::shared(
                                    &operation.root_identity(),
                                    operation,
                                    owner,
                                )
                                .map_err(PlanError::Fatal)?;
                                let records = Axis::minor_records(
                                    authored,
                                    &ticks.ticks,
                                    &projection,
                                    side,
                                    assigned.domain.provenance,
                                    minor_enabled,
                                    tick_labels_visible,
                                    request,
                                    || Ok(binding),
                                )?;
                                crate::orchestrator::shared_ticks::SharedMinorPlan::from_records(
                                    records,
                                )
                                .map_err(PlanError::Fatal)
                            },
                        )?;
                        if show_minor_labels {
                            if let Some(set) = &plan.numeric {
                                set.admit_explanation(
                                    request,
                                    &request.typography.axes.tick_label,
                                )?;
                            }
                        }
                        plan.into_records()?
                    } else {
                        Axis::minor_records(
                            authored,
                            &ticks.ticks,
                            &projection,
                            side,
                            assigned.domain.provenance,
                            minor_enabled,
                            tick_labels_visible,
                            request,
                            || context.registered.axis_numeric_binding(context.operation),
                        )?
                    }
                } else {
                    Axis::minor_records(
                        authored,
                        &ticks.ticks,
                        &projection,
                        side,
                        assigned.domain.provenance,
                        minor_enabled,
                        tick_labels_visible,
                        request,
                        || context.registered.axis_numeric_binding(context.operation),
                    )?
                };
                let axis_ticks = if eff_visible[side] {
                    ticks.ticks
                } else {
                    Vec::new()
                };
                if borrowed_channels[side] && capture_picking && eff_visible[side] {
                    let unlabelled_major = if ticks.unlabelled.is_some() {
                        ticks.unlabelled
                    } else if side == 0 && inputs.logarithmic() && has_exact_ticks {
                        authored
                            .exact_ticks
                            .as_deref()
                            .map(|raw| {
                                Ok::<_, Error>(crate::layout::panel::UnlabelledOperands {
                                    operands: crate::data::source::collect_source(raw.iter().map(
                                        |tick| {
                                            Ok(crate::numeric::operand::Operand::number(
                                                tick.position,
                                                false,
                                            ))
                                        },
                                    ))?,
                                    source_indices: None,
                                })
                            })
                            .transpose()?
                    } else {
                        None
                    };
                    let temporal_major = capture_temporal.then_some(temporal_values);
                    let category_keys = inputs
                        .categories(side)
                        .map(|categories| {
                            crate::data::source::collect_source(
                                categories.keys.iter().cloned().map(Ok),
                            )
                        })
                        .transpose()?;
                    if unlabelled_major.is_some()
                        || minor.source_indices.is_some()
                        || temporal_major.is_some()
                        || category_keys.is_some()
                    {
                        borrowed_sources[side] = Some(crate::layout::panel::BorrowedAxisSource {
                            major_scaled: None,
                            minor_scaled: None,
                            temporal_major,
                            category_keys,
                            unlabelled_major,
                            minor_source_indices: minor.source_indices,
                        });
                    }
                }
                Ok(Axis {
                    label: inputs.copy_label(side)?,
                    ticks: axis_ticks,
                    minor_ticks: minor.ticks,
                    minor_numeric: minor.numeric,
                    tick_labels_visible,
                    category_labels: authored.category_labels.clone(),
                    explicit_ticks: has_exact_ticks,
                    assigned_tick_width: None,
                    assigned_cells: None,
                    source: ticks.source,
                    numeric: ticks.numeric,
                    temporal_context: ticks.temporal_context,
                })
            }),
        )?;
        let y_axis = axes.pop().expect("two measured axes");
        let x_axis = axes.pop().expect("two measured axes");
        let layout = Layout {
            projection,
            x_axis,
            y_axis,
        };
        let mut scaled_captures: [Option<crate::layout::panel::AxisScaledCapture>; 2] =
            [AxisSide::Bottom, AxisSide::Left].map(|axis_side| {
                let side = usize::from(axis_side == AxisSide::Left);
                (eff_visible[side] && !layout.projection.axis_mapping(axis_side).scale.is_linear())
                    .then(Default::default)
            });
        let [x_capture, y_capture] = &mut scaled_captures;
        let frozen = layout.measure_axes_with_capture(
            &request.with_text_projection(
                context.registered,
                &layout,
                context.assignment.local.dimensions,
            ),
            context.fit_scope(),
            std::array::from_fn(|side| {
                let mut input = assigned[side].semantic_inputs();
                input
                    .text_layout
                    .clone_from(&request.text_layouts.ticks[side]);
                input
            }),
            [x_capture.as_mut(), y_capture.as_mut()],
            context.registered.policy.replace_default_grid,
            || CoordinateLayoutInputs::new(request),
        )?;
        let mut frozen_primary_scaled: [Option<crate::layout::panel::CapturedAxisScaled>; 2] =
            [None, None];
        for (side, (slot, capture)) in borrowed_sources.iter_mut().zip(scaled_captures).enumerate()
        {
            let Some(capture) = capture else {
                continue;
            };
            let major = if capture.major.is_empty() {
                None
            } else {
                Some(crate::layout::panel::SharedScaled::from_vec(capture.major)?)
            };
            let minor = if capture.minor.is_empty() {
                None
            } else {
                Some(crate::layout::panel::SharedScaled::from_vec(capture.minor)?)
            };
            if major.is_none() && minor.is_none() {
                continue;
            }
            if borrowed_channels[side] {
                let entry = slot.get_or_insert_with(Default::default);
                entry.major_scaled.clone_from(&major);
                entry.minor_scaled.clone_from(&minor);
            }
            frozen_primary_scaled[side] =
                Some(crate::layout::panel::CapturedAxisScaled { major, minor });
        }
        let marks = super::measure_selected_interior(context, &layout, request)?;
        let mut result = PlotRenderResult::new(
            layout,
            crate::orchestrator::registration::guide_descriptor(Some(context.registered))?,
        );
        result.marks = Some(marks.marks);
        result.significance = marks.significance;
        result.deferred_annotation_text = marks.deferred_annotation_text;
        result.numeric_presentation = marks.numeric_presentation;
        result.axes = Some(frozen);
        [result.x_tick_keys, result.y_tick_keys] = keys;
        result.x_domain = domains[0];
        result.y_domain = domains[1];
        result.frozen_primary_scaled = frozen_primary_scaled;
        if borrowed_sources[0].is_some() || borrowed_sources[1].is_some() {
            result.borrowed_axes = Some(Box::new(borrowed_sources));
        }
        Ok(result)
    }
}
