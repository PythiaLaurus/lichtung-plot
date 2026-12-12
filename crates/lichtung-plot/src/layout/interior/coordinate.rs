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
            if let Some(text) = axes.label(side) {
                let hard = Axis::title_minimum(theme, text, side == 1)?;
                if titles::default_literal(Some(text)) {
                    plain[side] = hard;
                } else {
                    *span = hard;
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
        let crate::orchestrator::root::PlotIntrinsics::Coordinate { value } = intrinsic else {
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
        let windows = input.registered.raw_windows();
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
        for side in 0..2 {
            let appearance = theme.tick_text_appearance(if side == 0 {
                AxisSide::Bottom
            } else {
                AxisSide::Left
            });
            if appearance.hidden()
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
                    &pair[side]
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
            } else if pair[side].exact_ticks()?.is_none()
                && !pair[side].empty_numeric_source(windows[side].map(|window| window.pair()))?
            {
                // The terminal source is derived from this scientific domain,
                // using the same indivisible numeric formatter as tick selection.
                let value = f64::midpoint(axes.ranges()[side].0, axes.ranges()[side].1);
                let power = axes.logarithmic() && side == 0;
                let label = if let Some(probe) = pair[side].numeric_probe(
                    theme,
                    input.registered.axis_numeric_binding(input.operation)?,
                )? {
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
        let forest_log10 = source.kind() == crate::plots::PlotKind::Forest
            && source.axis_scale_spec() == crate::coordinates::AxisScale::Log10;
        let x_scale = if forest_log10 {
            crate::coordinates::AxisScale::Linear
        } else {
            eff_specs[0].scale.clone()
        };
        let y_scale = eff_specs[1].scale.clone();
        let inset_box = crate::orchestrator::coordinates_extras::inset_panel_box_for_panel(
            panel.as_tuple(),
            context.registered,
        );
        let projection = Projection::new(x_range?, y_range?, inset_box)
            .with_categories(
                [inputs.categories(0), inputs.categories(1)]
                    .map(|categories| categories.map(|categories| categories.raw.len())),
            )
            .with_axis_transforms(
                x_scale,
                y_scale,
                eff_specs[0].reversed,
                eff_specs[1].reversed,
                eff_specs[0].breaks.clone(),
                eff_specs[1].breaks.clone(),
                source.aspect_spec(),
            )?
            .with_coordinates(source.coordinates_spec())?;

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
                        Ok(crate::layout::AxisTick {
                            position: tick.position,
                            label: crate::data::source::copy_source_string(&tick.label)?,
                        })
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
                let has_exact_ticks = if let Some(ov) = authored_override {
                    ov.exact_ticks.is_some()
                } else {
                    base.exact_ticks()?.is_some()
                };
                let tick_labels_visible = eff_visible[side]
                    && (side == 0
                        || crate::orchestrator::registration::axis_tick_labels_visible(
                            Some(context.registered),
                            1,
                        ));
                let ticks = if side == 0
                    && inputs.logarithmic()
                    && !has_exact_ticks
                    && authored_override.is_none()
                {
                    crate::plots::interval_estimate::log_tick_plan(
                        projection.x_range(),
                        assigned,
                        panel,
                        request,
                        context.fit_scope(),
                        context.registered.axis_numeric_binding(context.operation)?,
                    )?
                } else {
                    assigned.layout_ticks_with_override(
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
                    )?
                };
                let authored = authored_override
                    .unwrap_or_else(|| base.authored().expect("coordinate authored intent"));
                let minor_origin = match assigned.domain.provenance {
                    crate::layout::RangeProvenance::Automatic => {
                        crate::formatting::NumericRangeOrigin::Automatic
                    }
                    crate::layout::RangeProvenance::Configured => {
                        crate::formatting::NumericRangeOrigin::Explicit
                    }
                    crate::layout::RangeProvenance::Shared => {
                        crate::formatting::NumericRangeOrigin::ParentResolved
                    }
                };
                let mut minor_numeric = None;
                let minor_ticks = if eff_visible[side]
                    && inputs.categories(side).is_none()
                    && authored.minor_ticks.is_enabled()
                    && base.source.temporal.is_none()
                {
                    let axis_range = if side == 0 {
                        projection.x_range()
                    } else {
                        projection.y_range()
                    };
                    let axis_scale = if side == 0 {
                        projection.x_scale()
                    } else {
                        projection.y_scale()
                    };
                    let axis_breaks = if side == 0 {
                        projection.x_breaks()
                    } else {
                        projection.y_breaks()
                    };
                    let major_pos: Vec<f64> = ticks.ticks.iter().map(|t| t.position).collect();
                    let positions = authored.minor_ticks.generate(
                        &major_pos,
                        axis_range,
                        &axis_scale,
                        axis_breaks,
                    )?;
                    let labels: Vec<String> = if authored.minor_ticks.labels_visible() {
                        if let Some(fmt) = authored.minor_ticks.get_format() {
                            let binding =
                                context.registered.axis_numeric_binding(context.operation)?;
                            let set = crate::numeric::source::format_minor_axis_ticks(
                                binding,
                                if side == 0 {
                                    &crate::coordinates::AxisRef::X
                                } else {
                                    &crate::coordinates::AxisRef::Y
                                },
                                axis_range,
                                &axis_scale,
                                minor_origin,
                                fmt,
                                &positions,
                            )?;
                            if tick_labels_visible {
                                set.admit_explanation(
                                    request,
                                    &request.typography.axes.tick_label,
                                )?;
                            }
                            let labels = crate::data::source::collect_source(
                                set.labels
                                    .iter()
                                    .map(|s| crate::data::source::copy_source_string(s)),
                            )?;
                            minor_numeric = Some(crate::data::source::source_arc(set)?);
                            labels
                        } else {
                            positions
                                .iter()
                                .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
                                .collect::<Result<Vec<_>, _>>()?
                        }
                    } else {
                        vec![String::new(); positions.len()]
                    };
                    positions
                        .into_iter()
                        .zip(labels)
                        .map(|(position, label)| crate::layout::AxisTick::new(position, label))
                        .collect()
                } else {
                    Vec::new()
                };
                let axis_ticks = if eff_visible[side] {
                    ticks.ticks
                } else {
                    Vec::new()
                };
                Ok(Axis {
                    label: inputs.copy_label(side)?,
                    ticks: axis_ticks,
                    minor_ticks,
                    minor_numeric,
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
        let frozen = layout.measure_axes_with_inputs(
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
            || CoordinateLayoutInputs::new(request),
        )?;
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
        Ok(result)
    }
}
