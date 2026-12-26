//! Natural root composition at one chosen width. Public constructors stay exact.

use crate::builder::PlotDescription;
use crate::decorations::legend::{discrete::PreparedGuide, Legend};
use crate::layout::fit::{self, FitScope};
use crate::layout::kernel::{root_dimension, FeedbackKind, FeedbackRound};
use crate::layout::RootSize;
use crate::layout::{ComponentAddress, PhysicalTextAlignment};
use crate::{plots::PlotKind, Error};

pub(crate) struct GuidedPreference {
    pub(crate) descriptor: std::sync::Arc<PreparedGuide>,
    pub(crate) position: crate::guides::LegendPosition,
}

impl GuidedPreference {
    pub(crate) fn horizontal(&self) -> bool {
        matches!(
            self.position,
            crate::guides::LegendPosition::OutsideTopLeft
                | crate::guides::LegendPosition::OutsideTop
                | crate::guides::LegendPosition::OutsideTopRight
                | crate::guides::LegendPosition::OutsideBottomLeft
                | crate::guides::LegendPosition::OutsideBottom
                | crate::guides::LegendPosition::OutsideBottomRight
        )
    }

    pub(crate) fn preference(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        crate::decorations::legend::Legend::natural_preference(&self.descriptor, theme)
    }

    pub(crate) fn gap(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, Error> {
        Legend::outside_gap(&self.descriptor, theme)
    }

    pub(crate) fn at_width(
        &self,
        width: f64,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> Result<Legend, Error> {
        fit::measured(crate::decorations::legend::Legend::measure_assigned(
            std::sync::Arc::clone(&self.descriptor),
            (width, None),
            crate::decorations::legend::GuidePlacement::Outside {
                horizontal: self.horizontal(),
            },
            false,
            theme,
            &mut false,
            scope,
        ))
        .map_err(fit::PlanError::into_error)
    }
}

/// The prepared scope owns the guide. No panel assignment or edge trial occurs
/// while this intrinsic input is retained.
pub(crate) fn guided_preference(
    plot: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
) -> Result<Option<GuidedPreference>, Error> {
    let native = plot.kind().has_colorbar_track();
    let position = if native {
        crate::guides::LegendPosition::OutsideRight
    } else {
        plot.legend_position_spec()
    };
    if crate::orchestrator::registration::legend_policy(plot, registered)
        == crate::guides::LegendPolicy::Hidden
        || (position != crate::guides::LegendPosition::Auto
            && !crate::decorations::plan::is_outside(position))
        || plot.kind() == PlotKind::Matrix
        || (native && crate::orchestrator::registration::continuous_guide_suppressed(registered))
    {
        return Ok(None);
    }
    let Some(descriptor) = crate::orchestrator::registration::guide_descriptor(registered)? else {
        return Ok(None);
    };
    Ok(Some(GuidedPreference {
        descriptor,
        position,
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "the guide shares the occurrence's explicit operation without loading fonts or numeric presentations early"
)]
pub(crate) fn guided_body_height(
    plot: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    guide: Option<&GuidedPreference>,
    scope: &FitScope,
    ranges: Option<[(f64, f64); 2]>,
) -> Result<f64, Error> {
    let hard = plot.intrinsic_body_minimum(registered, intrinsic, operation, theme, ranges)?;
    let preference = body_preference(plot, registered, intrinsic, operation, theme, hard)?;
    let Some(guide) = guide else {
        return plot.natural_body_height(
            registered,
            intrinsic,
            operation,
            theme,
            width,
            preference.1,
            ranges,
        );
    };
    let natural = guide.preference(theme)?;
    let gap = guide.gap(theme)?;
    if guide.horizontal() {
        let measured = guide.at_width(width, theme, scope)?;
        return Ok(plot.natural_body_height(
            registered,
            intrinsic,
            operation,
            theme,
            width,
            preference.1,
            ranges,
        )? + measured.allocation_height()
            + gap);
    }
    let available = width - hard.0 - gap;
    if available <= 0.0 || (available < natural.0 && !plot.kind().has_colorbar_track()) {
        // This proposal does not select an Auto edge. The existing containing
        // frame trials report the selected width-dependent content height.
        return Ok(plot
            .natural_body_height(
                registered,
                intrinsic,
                operation,
                theme,
                width,
                preference.1,
                ranges,
            )?
            .max(natural.1));
    }
    let allocated = natural.0.min(available);
    let measured = guide.at_width(allocated, theme, scope)?;
    measured.height_for_body(
        plot.kind(),
        plot.natural_body_height(
            registered,
            intrinsic,
            operation,
            theme,
            width - measured.allocation_width() - gap,
            preference.1,
            ranges,
        )?,
    )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "root-bounded spatial quanta convert exactly to CSS pixels"
)]
fn pixels(value: i64) -> f64 {
    value as f64 / 1024.0
}

pub(crate) fn text_width<'a>(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &crate::Text,
    role: impl Into<crate::text::TextAppearance<'a>>,
) -> Result<f64, Error> {
    let role = role.into();
    let (hard, natural) =
        fit::authored_widths(theme, source, role, "natural root text preference")?;
    if natural <= hard {
        return Ok(hard);
    }
    let ch = theme
        .measure_text(
            "0",
            role.theme,
            PhysicalTextAlignment::Start,
            "natural root 66ch",
            role.exact_override,
        )?
        .width();
    Ok(hard.max(natural.min(66.0 * ch)))
}

pub(crate) fn body_preference(
    plot: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    hard: (f64, f64),
) -> Result<(f64, f64), Error> {
    use super::{InteriorRoute, SpecializedGrid};
    let preference = match InteriorRoute::classify(plot.kind()) {
        InteriorRoute::SpecializedGrid(SpecializedGrid::Waffle) => {
            Ok((hard.0.max(300.), hard.1.max(300.)))
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Table) => {
            return Err(Error::Data("Table owns its grid preferences".into()))
        }
        InteriorRoute::StandardCoordinate(_) => {
            let preference = super::preference::mark_preference(
                registered.expect("prepared standard preference"),
                crate::builder::RootFrameDomainInput::Prepared,
                theme,
                hard,
            )?;
            Ok((
                pixels(preference.body_quanta.0),
                pixels(preference.body_quanta.1),
            ))
        }
        InteriorRoute::OneCategoricalAxis(_) => {
            let preference = super::preference::categorical_preference(
                registered.expect("prepared categorical preference"),
                crate::builder::RootFrameDomainInput::Prepared,
                theme,
                hard,
            )?;
            Ok((
                pixels(preference.body_quanta.0),
                pixels(preference.body_quanta.1),
            ))
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Marginal) => {
            crate::plots::marginal::natural_body_preference(
                plot, registered, intrinsic, operation, theme,
            )
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Matrix) => {
            crate::plots::matrix::natural_body_preference(plot, registered, operation, theme)
        }
        InteriorRoute::SpecializedGrid(
            SpecializedGrid::Heatmap | SpecializedGrid::ConfusionMatrix,
        ) => {
            crate::plots::heatmap::natural_body_preference(registered, intrinsic, operation, theme)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::CalendarHeatmap) => {
            Ok((hard.0.max(620.0), hard.1.max(150.0)))
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Indicator) => {
            crate::plots::indicator::natural_body_preference(registered, theme, hard)
        }
        InteriorRoute::SpecializedGrid(
            SpecializedGrid::Beeswarm
            | SpecializedGrid::Waterfall
            | SpecializedGrid::Euler
            | SpecializedGrid::Upset
            | SpecializedGrid::StageFunnel
            | SpecializedGrid::Drawing,
        ) => {
            let ch = theme
                .measure_text(
                    "0",
                    &theme.typography.axes.tick_label,
                    PhysicalTextAlignment::Start,
                    "specialized numeric 66ch",
                    false,
                )?
                .width();
            let count = registered
                .and_then(|registered| registered.axes.coordinate())
                .and_then(|axes| axes.groups(1))
                .map_or(0, |categories| categories.raw.len());
            let count = u32::try_from(count).map_err(|_| {
                Error::Render("specialized category preference count overflow".into())
            })?;
            let height = hard
                .1
                .max(2.0 * theme.typography.axes.tick_label.font_size * f64::from(count));
            let width = hard.0.max(66.0 * ch).max(4.0 * height / 3.0);
            Ok((width, height.max(coordinate_height(width))))
        }
    }?;
    Ok((
        preference
            .0
            .max(hard.0)
            .max(crate::numeric::values::preferred_width(
                plot, registered, operation, theme,
            )?),
        preference.1.max(hard.1),
    ))
}

/// Hard minimum of the plot body cell including its outside local component rails.
pub(crate) fn combined_body_minimum(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    ranges: Option<[(f64, f64); 2]>,
) -> Result<(f64, f64), Error> {
    let body =
        super::intrinsic_body_minimum_for_ranges(registered, intrinsic, operation, theme, ranges)?;
    let envelope = crate::layout::rail::envelope(intrinsic.rail_set())?;
    Ok(envelope.hard(body))
}

/// Preferred dimensions of the plot body cell including its outside component rails.
#[expect(
    clippy::type_complexity,
    reason = "paired hard and preferred CSS dimensions are explicit layout operands"
)]
pub(crate) fn combined_body_preference(
    plot: &PlotDescription,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    ranges: Option<[(f64, f64); 2]>,
) -> Result<((f64, f64), (f64, f64)), Error> {
    let body_hard =
        super::intrinsic_body_minimum_for_ranges(registered, intrinsic, operation, theme, ranges)?;
    let body_pref = body_preference(
        plot,
        Some(registered),
        intrinsic,
        operation,
        theme,
        body_hard,
    )?;
    let envelope = crate::layout::rail::envelope(intrinsic.rail_set())?;
    let hard = envelope.hard(body_hard);
    let axis_width = intrinsic
        .rail_set()
        .map_or(0., |set| set.preferred_axis_span(true, [0.; 2]));
    let preferred = envelope.preferred((body_pref.0.max(axis_width), body_pref.1));
    Ok((
        hard,
        (
            preferred.0.max(hard.0).max(body_pref.0),
            preferred.1.max(hard.1).max(body_pref.1),
        ),
    ))
}

/// The unwrapped rich box sets the initial perpendicular preference.
/// A data direction can only be resolved later against the assigned panel.
fn axis_title_preference(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    side: usize,
) -> Result<(f64, f64), Error> {
    let role = &theme.typography.axes.axis_title;
    let Some(text) = registered
        .and_then(|r| r.axes.coordinate())
        .and_then(|axes| axes.label(side))
    else {
        return Ok((role.get_font_size(), role.line_pitch_pixels()));
    };
    axis_text_preference(theme, text, role, side)
}

pub(crate) fn axis_text_preference(
    theme: &crate::text::TextRequestContext<'_, '_>,
    text: &crate::Text,
    role: &crate::theme::TextTheme,
    side: usize,
) -> Result<(f64, f64), Error> {
    let appearance = text.appearance(role);
    let style = appearance.theme;
    if appearance.hidden() {
        return Ok((style.get_font_size(), 0.));
    }
    if (!text.needs_prose() && !text.as_str().contains(['\n', '\r']))
        || text
            .get_layout()
            .and_then(crate::text::TextLayout::get_orientation)
            .is_some_and(|orientation| orientation.get_data_direction().is_some())
    {
        return Ok((style.get_font_size(), style.line_pitch_pixels()));
    }
    let authored = theme.authored(text, appearance)?;
    let (request, display) = authored.bind(theme);
    let plan = request.measure_appearance_text(
        display,
        appearance,
        PhysicalTextAlignment::Center,
        "natural axis text",
    )?;
    if plan.lines.is_empty() {
        return Ok((style.get_font_size(), 0.));
    }
    let axis = [
        crate::layout::AxisSide::Bottom,
        crate::layout::AxisSide::Left,
    ][side];
    let local = crate::layout::Axis::title_placement(
        &plan,
        crate::render::backend::Point2D::new(0., 0.),
        axis,
    )?;
    let bounds = crate::layout::text::placement::footprint(local, &plan)?;
    Ok((
        plan.style.font_size,
        if side == 0 {
            bounds.height()
        } else {
            bounds.width()
        },
    ))
}

/// Intrinsic horizontal axis/chrome preference before a root chooses its width.
/// Actual selected-source gutters subsequently replace this estimate via feedback.
#[expect(
    clippy::too_many_lines,
    reason = "category, exact and numeric gutter sources retain their distinct original admission order"
)]
pub(crate) fn horizontal_gutter_preference(
    plot: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let (title_size, title_extent) = axis_title_preference(registered, theme, 1)?;
    let lengths = theme
        .axes
        .get_spacing()
        .lengths(theme.typography.axes.tick_label.get_font_size(), title_size)?;
    let chrome = if plot.kind() == PlotKind::Matrix {
        theme.axes.cell_axis_chrome()
    } else {
        theme.axes.coordinate_chrome()
    };
    let exact = registered
        .map(|reg| crate::layout::Axis::exact_gutter(theme, reg, crate::layout::AxisSide::Left))
        .transpose()?
        .flatten();
    let mut label_width = 0.0_f64;
    let mut explanation_width = 0.0_f64;
    let mut include_label = |label: &str| -> Result<(), Error> {
        if !label.is_empty() {
            let mut role = theme.tick_text_appearance(crate::layout::AxisSide::Left);
            // The preferred gutter uses the first angle. Leave an empty
            // program to the actual group, which may have no visible labels.
            let fixed;
            if let Some(layout) = role.layout {
                if let Some(angles) = layout
                    .get_orientation()
                    .and_then(crate::text::TextOrientation::get_automatic_angles)
                {
                    let Some(&angle) = angles.first() else {
                        return Ok(());
                    };
                    fixed = layout.clone().rotation(angle);
                    role = role.layout(Some(&fixed));
                }
            }
            let plan = theme.measure_appearance_text(
                label,
                role,
                PhysicalTextAlignment::End,
                "natural vertical gutter",
            )?;
            label_width = label_width.max(plan.occupied_size().0.max(plan.fit_width()));
        }
        Ok(())
    };
    if let Some(axes) = registered
        .and_then(|registered| registered.axes.coordinate())
        .filter(|_| {
            exact.is_none()
                && crate::orchestrator::registration::axis_tick_labels_visible(registered, 1)
        })
    {
        let base = axes.axis(registered.expect("prepared axis occurrence").source, 1);
        if let Some(categories) = axes.categories(1) {
            let labels = &categories.ticks;
            let eligible = crate::data::source::collect_source(
                base.authored()
                    .expect("coordinate authored intent")
                    .category_labels
                    .indices(labels.len())
                    .map(Ok),
            )?;
            for &index in &eligible {
                if !theme
                    .tick_text_appearance(crate::layout::AxisSide::Left)
                    .includes(index, &eligible)
                {
                    continue;
                }
                include_label(&labels[index].label)?;
            }
        } else if let Some(probe) = base.numeric_probe(
            theme,
            registered
                .expect("prepared axis occurrence")
                .axis_numeric_binding(operation)?,
        )? {
            for label in &probe.labels {
                include_label(label)?;
            }
        } else if let Some(temporal) = base.source.temporal.as_ref() {
            let policy = base
                .authored()
                .and_then(|spec| spec.time_generation.as_ref());
            for label in temporal.probe_labels(policy)? {
                include_label(&label)?;
            }
        } else if !base.empty_numeric_source()? {
            for value in [
                axes.ranges()[1].0,
                f64::midpoint(axes.ranges()[1].0, axes.ranges()[1].1),
                axes.ranges()[1].1,
            ] {
                include_label(&crate::layout::format_guide_label(value, 0)?)?;
            }
        }
    } else if plot.kind() == PlotKind::Matrix {
        if let Some(registered) = registered {
            if let Some(grid) = plot.matrix_variables() {
                let numeric = registered.axis_numeric_binding(operation)?;
                for &index in grid.rows() {
                    let base = registered.axes.axis_at(
                        plot,
                        crate::orchestrator::registration::AxisSlot::MatrixVariable(index),
                    );
                    // The outer ruler also consumes space with the built-in
                    // formatter, especially for small spans far from zero.
                    let request = crate::numeric::source::AxisRequest::base(
                        numeric,
                        base,
                        crate::layout::AxisSide::Left,
                    )?
                    .expect("Matrix variable has a numeric axis");
                    if let Some((labels, explanation)) = request.preference_labels(theme)? {
                        if !theme
                            .tick_text_appearance(crate::layout::AxisSide::Left)
                            .hidden()
                        {
                            for label in &labels {
                                include_label(label)?;
                            }
                        }
                        if let Some(text) = &explanation {
                            let (_, extent) = axis_text_preference(
                                theme,
                                text,
                                &theme.typography.axes.tick_label,
                                1,
                            )?;
                            if extent > 0. {
                                explanation_width =
                                    explanation_width.max(crate::theme::AxisLengths::hard(
                                        &lengths.y_title_tick_label_gap.add_pixels(extent)?,
                                    )?);
                            }
                        }
                    }
                }
            }
        }
    }
    let edge = theme.panel_edge_lengths()?;
    let gap = match exact {
        Some(span) => crate::theme::spacing::ExactLength::pixels(span)?,
        None => lengths.y_tick_label_gap,
    };
    let left = gap
        .add_length(&lengths.y_title_tick_label_gap)
        .add_length(&lengths.y_title_edge_padding)
        .add_pixels(title_extent)?
        .add_length(&chrome.outward(crate::layout::AxisSide::Left, true)?)
        .add_length(&edge.left)
        .add_pixels(label_width + explanation_width)?;
    // Matrix's native variable Grid owns its trailing horizontal edge. Its
    // outer preference estimates only the leading axis column here.
    if plot.kind() == PlotKind::Matrix {
        return Ok((crate::theme::AxisLengths::hard(&left)?, 0.0));
    }
    let frame = chrome
        .frame
        .filter(|frame| frame.get_sides().get_right())
        .map_or(0.0, |frame| f64::from(frame.get_stroke().get_width()) / 2.0);
    let tick = theme
        .axes
        .get_ticks()
        .map_or(0.0, |ticks| f64::from(ticks.get_stroke().get_width()) / 2.0);
    let channel = registered.map_or(Ok(0.), |plot| {
        crate::orchestrator::coordinates_extras::channel_titles::right_overhang(plot, theme)
    })?;
    let right = edge.right.add_pixels(frame.max(tick).max(channel))?;
    Ok((
        crate::theme::AxisLengths::hard(&left)?,
        crate::theme::AxisLengths::hard(&right)?,
    ))
}

/// A wide exact label can protrude past the spine even away from the
/// endpoints. Measure it before locking a natural width. Never run a locator.
fn exact_x_margins(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    preferred: (f64, f64),
) -> Result<[f64; 2], Error> {
    use crate::layout::{Axis, AxisSide, PixelRect};
    use crate::orchestrator::assignment::{seed_domain, AssignedAxisRef};
    let Some(axes) = registered.axes.coordinate() else {
        return Ok([0.; 2]);
    };
    let (spec, visible) = registered.effective_ticks(0);
    if !visible
        || !spec.has_exact()
        || theme.tick_text_appearance(AxisSide::Bottom).hidden()
        || !registered.component_axis_visible(0)
        || axes.categories(0).is_some()
    {
        return Ok([0.; 2]);
    }
    let base = axes.axis(registered.source, 0);
    let domain = seed_domain(base.source);
    let assigned = AssignedAxisRef {
        base,
        domain: &domain,
    };
    let panel = PixelRect::new(0., preferred.0, 0., preferred.1);
    let projection =
        super::coordinate::projection_for_panel(registered, panel, axes.ranges(), [None; 2])?;
    let measured = assigned
        .layout_ticks(
            registered,
            &projection,
            AxisSide::Bottom,
            theme,
            &fit::ROOT_SCOPE,
            registered.axis_numeric_binding(operation)?,
        )
        .and_then(|ticks| Axis::exact_x_overhang(ticks, &projection, theme));
    let fit::FitOutcome::Measured([left, right]) = fit::outcome(measured)? else {
        return Ok([0.; 2]);
    };
    let edge = theme.panel_edge_lengths()?;
    Ok([
        crate::theme::composition::hard(&edge.left.add_pixels(left)?)?.ceil(),
        crate::theme::composition::hard(&edge.right.add_pixels(right)?)?.ceil(),
    ])
}

/// A continuous bottom axis can require more parallel span than the soft
/// body preference and can extend past both panel edges. Measure the selected
/// built-in tick labels once at the preferred span before locking natural width.
/// User callbacks and view-dependent text are left to the ordinary fit path.
#[expect(
    clippy::too_many_lines,
    reason = "temporal, numeric, automatic frame and endpoint margins share one intrinsic tick probe"
)]
fn intrinsic_x_tick_requirement(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    preferred: (f64, f64),
) -> Result<Option<(f64, [f64; 2])>, Error> {
    use crate::layout::{AxisSide, PixelRect};
    use crate::orchestrator::assignment::{seed_domain, AssignedAxisRef};

    let plot = registered.source;
    let Some(axes) = registered.axes.coordinate() else {
        return Ok(None);
    };
    match super::InteriorRoute::classify(plot.kind()) {
        super::InteriorRoute::StandardCoordinate(_) => {}
        super::InteriorRoute::OneCategoricalAxis(_) if axes.categories(0).is_none() => {}
        _ => return Ok(None),
    }
    if !registered.component_axis_visible(0) || axes.categories(0).is_some() {
        return Ok(None);
    }
    let (spec, visible) = registered.effective_ticks(0);
    if !visible || spec.has_exact() {
        return Ok(None);
    }
    let tick = theme.tick_text_appearance(AxisSide::Bottom);
    if tick.hidden()
        || tick.layout.is_some_and(|request| {
            request.instructions().overlap == Some(crate::text::TextOverlap::Allow)
                || request
                    .instructions()
                    .visibility
                    .as_ref()
                    .is_some_and(crate::text::TextVisibility::reduces)
        })
    {
        return Ok(None);
    }
    let needs_projection = |layout: &crate::text::TextLayout| {
        layout
            .get_orientation()
            .is_some_and(|o| o.get_data_direction().is_some())
    };
    if tick.layout.is_some_and(needs_projection)
        || axes
            .label(0)
            .and_then(crate::Text::get_layout)
            .is_some_and(needs_projection)
    {
        return Ok(None);
    }
    let base = axes.axis(plot, 0);
    let temporal = base.source.temporal.is_some();
    if temporal {
        if spec
            .time_generation
            .as_ref()
            .is_some_and(crate::coordinates::TimeTicks::is_function)
        {
            return Ok(None);
        }
    } else if spec.format.is_some()
        || !spec.generation.is_automatic()
        || spec.scale.is_nonlinear()
        || !spec.breaks.is_empty()
    {
        return Ok(None);
    }
    let domain = seed_domain(base.source);
    let assigned = AssignedAxisRef {
        base,
        domain: &domain,
    };
    let minimum = crate::layout::canvas::MINIMUM_PANEL_SPAN;
    let panel = PixelRect::new(0., preferred.0.max(minimum), 0., preferred.1.max(minimum));
    let projection =
        super::coordinate::projection_for_panel(registered, panel, axes.ranges(), [None; 2])?;
    let ticks = assigned
        .layout_ticks(
            registered,
            &projection,
            AxisSide::Bottom,
            theme,
            &fit::ROOT_SCOPE,
            registered.axis_numeric_binding(operation)?,
        )
        .map_err(fit::PlanError::into_error)?;
    let eligible = crate::data::source::collect_source(
        (0..ticks.ticks.len())
            .filter(|&index| !ticks.ticks[index].suppressed())
            .map(Ok),
    )?;
    let Some(requirement) = crate::layout::panel::parallel_tick_requirement(
        &ticks.ticks,
        &eligible,
        None,
        &projection,
        panel,
        true,
        AxisSide::Bottom,
        theme,
        &fit::ROOT_SCOPE,
    )?
    else {
        return Ok(None);
    };
    let edge = theme.panel_edge_lengths()?;
    Ok(Some((
        requirement.spine,
        [
            crate::theme::composition::hard(&edge.left.add_pixels(requirement.ends[0])?)?.ceil(),
            crate::theme::composition::hard(&edge.right.add_pixels(requirement.ends[1])?)?.ceil(),
        ],
    )))
}

fn coordinate_height(width: f64) -> f64 {
    3.0 * width / 4.0
}

/// Exact ticks and categorical slots can consume the entire preferred width.
/// A vertical title that wraps across a short panel also widens the gutter.
/// The low/mid/high y probe may omit a wider fractional label. Compose
/// the hard body with the built-in locator's band at both the preferred body
/// and the first unguttered frame. Never preview user callbacks.
fn intrinsic_tick_frame_width(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    preferred: (f64, f64),
    preferred_frame: f64,
    hard_width: f64,
    right: f64,
) -> Result<f64, Error> {
    use crate::layout::{Axis, AxisSide, Projection};
    use crate::orchestrator::assignment::{seed_domain, AssignedAxisRef};

    let plot = registered.source;
    match super::InteriorRoute::classify(plot.kind()) {
        super::InteriorRoute::StandardCoordinate(_) => {
            let (x, visible) = registered.effective_ticks(0);
            if !visible || !x.has_exact() || theme.tick_text_appearance(AxisSide::Bottom).hidden() {
                return Ok(0.);
            }
        }
        super::InteriorRoute::OneCategoricalAxis(_) if registered.axes.categories(0).is_some() => {}
        _ => return Ok(0.),
    }
    let (y, visible) = registered.effective_ticks(1);
    let axes = registered.axes.coordinate().expect("standard coordinates");
    let base = axes.axis(plot, 1);
    let tick = theme.tick_text_appearance(AxisSide::Left);
    // Data-relative directions need the assigned scientific transform.
    let needs_projection = |layout: &crate::text::TextLayout| {
        layout
            .get_orientation()
            .is_some_and(|o| o.get_data_direction().is_some())
    };
    if !visible
        || y.has_exact()
        || y.format.is_some()
        || !y.generation.is_automatic()
        || base.source.temporal.is_some()
        || axes.categories(1).is_some()
        || y.scale.is_nonlinear()
        || !y.breaks.is_empty()
        || tick.hidden()
        || tick.layout.is_some_and(needs_projection)
        || axes
            .label(1)
            .and_then(crate::Text::get_layout)
            .is_some_and(needs_projection)
    {
        return Ok(0.);
    }
    let domain = seed_domain(base.source);
    let assigned = AssignedAxisRef {
        base,
        domain: &domain,
    };
    let [xr, yr] = axes.ranges();
    let band = |width, height| -> Result<f64, Error> {
        let projection = Projection::new(xr, yr, (0., width, 0., height));
        let measured = Axis::automatic_y_gutter(
            &projection,
            axes.copy_label(1)?,
            assigned.automatic_tick_frame(theme.axes.get_frame()),
            theme,
        );
        let gutter = match fit::outcome(measured)? {
            fit::FitOutcome::Measured(value) => value,
            fit::FitOutcome::Miss(_) => return Ok(0.),
        };
        let left =
            crate::theme::composition::hard(&theme.panel_edge_lengths()?.left.add_pixels(gutter)?)?;
        Ok(hard_width + left.ceil() + right.ceil())
    };
    let body = band(preferred.0, preferred.1)?;
    // Before any gutters have been consumed the whole frame determines
    // automatic height. Its taller axis can admit finer fractional ticks.
    let width = preferred_frame.max(body).ceil();
    let height = coordinate_height(width);
    if height > preferred.1 {
        Ok(body.max(band(width, height)?))
    } else {
        Ok(body)
    }
}

/// Measure natural outer height after width selection, under consumed root feedback.
#[expect(
    clippy::too_many_lines,
    reason = "preserve the original root preference, feedback and prose ordering"
)]
pub(crate) fn plot_size(
    occurrence: &crate::orchestrator::registration::PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    requested: crate::layout::RootRequest,
    round: &FeedbackRound,
) -> Result<RootSize, Error> {
    let requested_width = requested.exact_width();
    if let Some(size) = requested.exact_size() {
        return Ok(size);
    }

    let plot = occurrence.source;
    let registered = Some(occurrence);
    let viewport = crate::plots::drawing::axisless(plot);
    // Keep natural outer preferences independent of the zero hard insets
    // of a borderless Drawing. Only the root frame consumes actual padding.
    let preferred = if crate::plots::drawing::borderless_root(occurrence) {
        &occurrence.appearance
    } else {
        theme.theme
    };
    let content_hard =
        plot.intrinsic_body_minimum(registered, intrinsic, operation, theme, None)?;
    let rails = crate::layout::rail::envelope(intrinsic.rail_set())?;
    let preference = body_preference(plot, registered, intrinsic, operation, theme, content_hard)?;
    let joint_bands = plot
        .payload
        .joint_panel()
        .map(|_| round.insets(&occurrence.scope.address, FeedbackKind::LinkedFrame));
    let (initial_left, initial_right) = if let Some([left, right, ..]) = joint_bands {
        (left, right)
    } else {
        horizontal_gutter_preference(plot, registered, operation, theme)?
    };
    let guide = guided_preference(plot, registered)?;
    let (guide_width, guide_height) = if plot.kind() == PlotKind::Matrix {
        crate::plots::matrix::natural_guide_preference(registered, theme)?
    } else if let Some(guide) = &guide {
        guide.preference(theme)?
    } else {
        (0.0, 0.0)
    };
    let guide_width = guide_width
        + if guide_width > 0.0 {
            let descriptor = crate::orchestrator::registration::guide_descriptor(registered)?
                .ok_or_else(|| {
                    Error::Render("natural guide preference has no descriptor".into())
                })?;
            Legend::outside_gap(&descriptor, theme)?
        } else {
            0.0
        };
    let horizontal = guide.as_ref().is_some_and(GuidedPreference::horizontal);
    let width = requested.select_width(if requested_width.is_none() {
        let mut frame_preference = preference;
        let mut initial_left = initial_left;
        let mut initial_right = initial_right;
        let [start, end] = exact_x_margins(occurrence, operation, theme, preference)?;
        if start > 0. {
            initial_left = initial_left.ceil().max(start);
        }
        if end > 0. {
            initial_right = initial_right.ceil().max(end);
        }
        if let Some((body, [left, right])) =
            intrinsic_x_tick_requirement(occurrence, operation, theme, frame_preference)?
        {
            frame_preference.0 = frame_preference.0.max(body);
            initial_left = initial_left.ceil().max(left);
            initial_right = initial_right.ceil().max(right);
        }
        let axis_width = intrinsic.rail_set().map_or(0., |set| {
            set.preferred_axis_span(true, [initial_left, initial_right])
        });
        let preferred_frame = (frame_preference.0 + initial_left + initial_right).max(axis_width);
        let hard_frame = intrinsic_tick_frame_width(
            occurrence,
            theme,
            frame_preference,
            preferred_frame,
            content_hard.0,
            initial_right,
        )?;
        let frame_min = preferred_frame.max(hard_frame);
        let has_rails = intrinsic
            .rail_set()
            .is_some_and(|set| !set.rails.is_empty());
        let mut width = if has_rails {
            let content_pref = if horizontal {
                frame_min.max(guide_width)
            } else {
                frame_min + guide_width
            };
            let total_pref = rails.left_right_pref_w + content_pref.max(rails.top_bottom_pref_w);
            preferred.root_outer_width(
                total_pref.max(rails.left_right_hard_w + rails.top_bottom_hard_w),
            )?
        } else {
            let mut width = preferred
                .root_outer_width(frame_min + if horizontal { 0.0 } else { guide_width })?;
            if horizontal {
                width = width.max(preferred.root_outer_width(guide_width)?);
            }
            width
        };
        for (source, role) in plot.prose().into_iter().zip(
            crate::decorations::title_block::plan::RootTitleBlockPlan::appearances(
                theme,
                plot.prose(),
            ),
        ) {
            if let Some(source) = source {
                width = width.max(preferred.root_outer_width(text_width(theme, source, role)?)?);
            }
        }
        width
    } else {
        0.0
    })?;
    if let Some(height) = requested.exact_height() {
        return Ok(RootSize::new(width, height));
    }
    let owner = ComponentAddress::root().child(crate::layout::AddressRole::PlotBody, 0)?;
    let gutters = round.assigned_axis_gutters(&owner);
    let ink = round.insets(&owner, FeedbackKind::OwnedInk);
    let left = if viewport || gutters[0] > 0.0 {
        gutters[0]
    } else {
        initial_left
    };
    let right = if viewport || gutters[1] > 0.0 {
        gutters[1]
    } else {
        initial_right
    };
    // This initial content proposal is not a guide placement. The owning panel
    // trial derives its height from the selected guide edge at this fixed width.
    let plot_cell_width = theme.root_inner_width(width)?;
    let (vertical_rails, content_cell_width) = match crate::layout::rail::envelope_for_width(
        intrinsic.rail_set(),
        plot_cell_width,
        content_hard.0 + left + right + ink[0] + ink[1],
        theme,
        &occurrence.scope.address,
        round,
    )? {
        fit::FitOutcome::Measured(value) => value,
        fit::FitOutcome::Miss(failure) => return Err(failure.into_error()),
    };
    let body_width = (content_cell_width - left - right - ink[0] - ink[1]).max(content_hard.0);
    let body_height = if viewport {
        let width = body_width.min(preferred.root_inner_width(width)?.max(content_hard.0));
        guided_body_height(
            plot,
            registered,
            intrinsic,
            operation,
            theme,
            width,
            guide.as_ref(),
            &FitScope::root(),
            None,
        )?
    } else {
        plot.natural_body_height(
            registered,
            intrinsic,
            operation,
            theme,
            body_width,
            preference.1,
            None,
        )?
    };
    let sources = plot.prose();
    let prose = crate::decorations::title_block::plan::RootTitleBlockPlan::content_reserves(
        theme,
        sources,
        theme.root_inner_width(width)?,
        crate::decorations::title_block::plan::RootAlignments::resolve(
            theme,
            plot.prose_alignments(),
            [None; 2],
        ),
        &FitScope::root(),
    )
    .map_err(fit::PlanError::into_error)?;
    let bottom = if let Some([_, _, bottom, top]) = joint_bands {
        bottom + top
    } else if viewport || gutters[2] > 0.0 {
        gutters[2]
    } else {
        bottom_gutter_preference(occurrence, theme)?
    };
    let content_height = body_height.max(guide_height) + bottom + gutters[3] + ink[2] + ink[3];
    let total_height =
        content_height.max(vertical_rails.left_right_pref_h) + vertical_rails.top_bottom_pref_h;
    let height =
        root_dimension(preferred.root_outer_height(&prose.height_with_body(total_height)?)?)?;
    Ok(RootSize::new(width, height))
}

impl PlotDescription {
    #[expect(
        clippy::too_many_arguments,
        reason = "the existing height reader keeps registration, intrinsic, operation, request and independent allocation operands explicit"
    )]
    pub(crate) fn natural_body_height(
        &self,
        registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
        intrinsic: &crate::orchestrator::root::PlotIntrinsics,
        operation: &crate::font::canonical::OperationContext,
        theme: &crate::text::TextRequestContext<'_, '_>,
        width: f64,
        preference: f64,
        ranges: Option<[(f64, f64); 2]>,
    ) -> Result<f64, Error> {
        let hard = self.intrinsic_body_minimum(registered, intrinsic, operation, theme, ranges)?;
        let height = match self.kind() {
            PlotKind::Horizon => Ok(preference.max(hard.1)),
            PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
                crate::plots::heatmap::natural_body_height(self, registered, theme, width)
            }
            PlotKind::Beeswarm => crate::plots::beeswarm::natural_body_height(
                self,
                registered,
                intrinsic,
                operation,
                theme,
                width,
                ranges.map(|ranges| ranges[0]),
            ),
            PlotKind::Waffle => {
                let Some(crate::orchestrator::registration::PreparedFamily::Waffle(m)) =
                    registered.map(|r| &r.family)
                else {
                    return Err(Error::Render("waffle grid missing".into()));
                };
                #[allow(clippy::cast_precision_loss)]
                let h = width * m.rows as f64 / m.columns as f64;
                Ok(h.min(width * 2.).max(hard.1))
            }
            PlotKind::Waterfall => crate::plots::waterfall::natural_body_height(
                self, registered, intrinsic, operation, theme, width, ranges,
            ),
            PlotKind::StageFunnel => crate::plots::stage_funnel::natural_body_height(
                self, registered, intrinsic, operation, theme, width, ranges,
            ),
            PlotKind::Matrix => {
                Ok(crate::plots::matrix::body_height(self, width, theme)?.max(hard.1))
            }
            PlotKind::Marginal => crate::plots::marginal::natural_body_height(
                self, registered, intrinsic, operation, theme, width,
            ),
            PlotKind::Indicator => Ok(hard.1.max(preference)),
            _ => {
                let density = match super::InteriorRoute::classify(self.kind()) {
                    super::InteriorRoute::StandardCoordinate(_) => {
                        super::preference::mark_preference(
                            registered.expect("prepared standard preference"),
                            crate::builder::RootFrameDomainInput::Prepared,
                            theme,
                            hard,
                        )?
                        .density_side
                    }
                    super::InteriorRoute::OneCategoricalAxis(_) => {
                        let categorical = super::preference::categorical_preference(
                            registered.expect("prepared categorical preference"),
                            crate::builder::RootFrameDomainInput::Prepared,
                            theme,
                            hard,
                        )?;
                        if categorical.axis == crate::layout::AxisSide::Left {
                            pixels(categorical.body_quanta.1)
                        } else {
                            0.0
                        }
                    }
                    super::InteriorRoute::SpecializedGrid(_) => preference,
                };
                Ok(hard.1.max(coordinate_height(width)).max(density))
            }
        }?;
        let axis_height = intrinsic
            .rail_set()
            .map_or(0., |set| set.preferred_axis_span(false, [0.; 2]));
        crate::layout::kernel::required_length(
            height
                .max(axis_height)
                .max(crate::numeric::values::axis_preferences(registered, operation, theme)?.1)
                + crate::numeric::values::natural_height(self, registered, theme, width)?,
        )
    }
}

pub(crate) fn bottom_gutter_preference(
    occurrence: &crate::orchestrator::registration::PlotRegistration<'_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    let registered = Some(occurrence);
    let plot = occurrence.source;
    let (title_size, title_extent) = axis_title_preference(registered, theme, 0)?;
    let lengths = theme
        .axes
        .get_spacing()
        .lengths(theme.typography.axes.tick_label.get_font_size(), title_size)?;
    let common_chrome = if plot.kind() == PlotKind::Matrix {
        theme.axes.cell_axis_chrome()
    } else {
        theme.axes.coordinate_chrome()
    };
    let panel_edge = theme.panel_edge_lengths()?;
    let bottom_outward = common_chrome.outward(crate::layout::AxisSide::Bottom, true)?;
    let exact =
        crate::layout::Axis::exact_gutter(theme, occurrence, crate::layout::AxisSide::Bottom)?;
    let gap = match exact {
        Some(span) => crate::theme::spacing::ExactLength::pixels(span)?,
        None => lengths
            .x_tick_label_gap
            .add_pixels(theme.typography.axes.tick_label.line_pitch_pixels())?,
    };
    crate::theme::AxisLengths::hard(
        &gap.add_length(if exact == Some(0.) {
            &lengths.x_title_without_tick_labels_gap
        } else {
            &lengths.x_title_tick_label_gap
        })
        .add_pixels(title_extent)?
        .add_length(&bottom_outward)
        .add_length(&panel_edge.bottom),
    )
}
