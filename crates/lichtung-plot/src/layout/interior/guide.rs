//! Typed guide sections from one selected prepared semantic owner, without a panel
//! assignment, font environment, or backend measurement.

use crate::decorations::legend::discrete::PreparedGuide;
use crate::decorations::legend::{GuidePlacement, GuideSourceKey};
use crate::orchestrator::registration::{
    CategoricalBinding, FamilyRef as F, GuideContribution, ParentOrders, PlotRegistrationBuild,
    PlotScopePolicy, PreparedAxesOwner, Scope,
};
use crate::{plots::PlotKind, Error};

/// One measured mandatory right guide beside the flexible scientific body.
#[expect(
    clippy::too_many_lines,
    reason = "one ordered transaction measures the complete legend before track allocation and optional content-height callbacks"
)]
pub(crate) fn native_right(
    descriptor: std::sync::Arc<PreparedGuide>,
    panel: crate::layout::PixelRect,
    minimum: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,

    content_plot: Option<&crate::spec::PlotMeasureContext<'_, '_>>,
) -> Result<
    (crate::layout::PixelRect, crate::decorations::legend::Legend),
    crate::layout::fit::PlanError,
> {
    use crate::layout::fit::{self, FitKind};
    use crate::layout::kernel::{allocate_grid_axis, GridRequirement, TrackSpec};
    let widths = crate::decorations::legend::Legend::vertical_widths(&descriptor, theme)?;
    let available = panel.width() - minimum - widths.outside_gap;
    if widths.title_minimum > available {
        return Err(scope
            .child(crate::layout::AddressRole::GuideTitle, 0)?
            .failure(
                FitKind::Text,
                "continuous guide title cannot preserve its text and the hard data tracks",
            )
            .into());
    }
    let width = widths.preferred.min(available);
    if width < widths.minimum {
        return Err(scope
            .failure(
                FitKind::LegendOrGuide,
                "continuous guide cannot preserve its values and the hard data tracks",
            )
            .into());
    }
    let guide = fit::measured(crate::decorations::legend::Legend::measure_assigned(
        descriptor,
        (width, content_plot.is_none().then_some(panel.height())),
        GuidePlacement::Outside { horizontal: false },
        false,
        theme,
        &mut false,
        scope,
    ))?;
    let hard = crate::layout::kernel::ceil_spatial_quanta(minimum)?;
    let width = crate::layout::kernel::ceil_spatial_quanta(guide.allocation_width())?;
    let tracks = [
        TrackSpec {
            min: hard,
            preferred: hard,
            max: None,
            flexible: true,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        },
        TrackSpec {
            min: width,
            preferred: width,
            max: Some(width),
            flexible: false,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        },
    ];
    let children: [GridRequirement<'_>; 0] = [];
    let start = crate::layout::kernel::nearest_spatial_quanta(panel.x0)?;
    let end = crate::layout::kernel::nearest_spatial_quanta(panel.x1)?;
    let span = end
        .checked_sub(start)
        .ok_or_else(|| Error::Render("continuous guide containing span overflow".into()))?;
    let assigned = fit::measured(allocate_grid_axis(
        &tracks,
        &children,
        span,
        [0, 0],
        crate::layout::kernel::ceil_spatial_quanta(guide.metrics.outside_gap)?,
        None,
        &[],
        true,
        scope,
    ))?;
    let edge = start
        .checked_add(assigned.sizes[0])
        .ok_or_else(|| Error::Render("continuous guide body edge overflow".into()))?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "root-bounded spatial quanta convert exactly to CSS pixels"
    )]
    let body_right = edge as f64 / 1024.0;
    let top = if let Some(context) = content_plot {
        let plot = context.registered.source;
        let registered = Some(context.registered);
        let intrinsic = context.intrinsic;
        let operation = context.operation;
        let hard = plot.intrinsic_body_minimum(
            registered,
            intrinsic,
            operation,
            theme,
            context.assignment.local.ranges(),
        )?;
        let preference = crate::layout::interior::sizing::body_preference(
            plot, registered, intrinsic, operation, theme, hard,
        )?;
        panel.y0
            + guide.height_for_body(
                plot.kind(),
                plot.natural_body_height(
                    registered,
                    intrinsic,
                    operation,
                    theme,
                    body_right - panel.x0,
                    preference.1,
                    context.assignment.local.ranges(),
                )?,
            )?
    } else {
        panel.y1
    };
    Ok((
        crate::layout::PixelRect::new(panel.x0, body_right, panel.y0, top),
        guide,
    ))
}

fn family_marks<'a, T>(
    family: F<'a>,
    scope: &Scope,
    kind: PlotKind,
    select: impl FnOnce(F<'a>) -> Option<&'a T>,
) -> Result<&'a T, Error> {
    select(family).ok_or_else(|| {
        let scope = scope.render_name.as_deref();
        Error::Render(format!("{kind:?} guide is missing prepared semantics for {scope:?}").into())
    })
}

/// Scientific color membership is independent of guide visibility, display
/// aliases and eventual section projection. No body probe participates.
#[expect(
    clippy::too_many_lines,
    reason = "collects observed categorical color keys across all native plot families"
)]
pub(crate) fn observed_color_levels(
    chart: &crate::builder::PlotDescription,
    panels: &[PlotRegistrationBuild<'_>],
) -> Result<Vec<String>, Error> {
    if chart.categorical_color_field().is_none() {
        return Ok(Vec::new());
    }
    let mut levels = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut include = |value: &str| -> Result<(), Error> {
        if seen.insert(value.to_owned()) {
            crate::data::source::reserve_source(&mut levels, 1)?;
            levels.push(crate::data::source::copy_source_string(value)?);
        }
        Ok(())
    };
    for registered in panels {
        let local_values = || {
            registered
                .categorical
                .as_ref()
                .expect("prepared color binding")
                .local_values()
        };
        match registered
            .family
            .as_ref()
            .expect("prepared family")
            .as_ref()
        {
            F::Scatter(marks) | F::Strip(marks) => {
                for value in marks.hue_levels() {
                    include(value)?;
                }
            }
            F::Stackplot(_) | F::Fills { .. } | F::Line { .. } | F::Matrix(_) => {
                for value in local_values() {
                    include(value)?;
                }
            }
            F::Bars { marks, .. } => {
                for value in marks.observed_hue_levels(local_values()) {
                    include(value)?;
                }
            }
            F::Distribution { marks, .. } => {
                for value in marks.observed_hue_levels(local_values()) {
                    include(value)?;
                }
            }
            F::Histogram(marks) => {
                for value in marks.hue_levels() {
                    include(value)?;
                }
            }
            F::Density(marks) => {
                for value in marks.hue_levels() {
                    include(value)?;
                }
            }
            F::Ecdf(marks) => {
                for value in marks.hue_levels() {
                    include(value)?;
                }
            }
            F::SummaryLine(marks) => {
                for value in marks.hue_levels() {
                    include(value)?;
                }
            }
            F::Interaction(marks) => {
                for value in marks.color_keys() {
                    include(value)?;
                }
            }
            F::Stem(marks) => {
                for value in marks.color_keys() {
                    include(value)?;
                }
            }
            F::Errorbar(marks) => {
                for value in marks.color_keys() {
                    include(value)?;
                }
            }
            F::Rugplot(marks) => {
                for value in marks.ticks.color_keys() {
                    include(value)?;
                }
            }
            F::Eventplot(marks) => {
                for value in marks.ticks.color_keys() {
                    include(value)?;
                }
            }
            F::Timeline(marks) => {
                for value in marks.color_keys() {
                    include(value)?;
                }
            }
            F::Marginal(marks) => {
                for value in marks.hue_levels() {
                    include(value)?;
                }
            }
            F::Waffle(marks) => {
                for value in marks.observed_hue_levels() {
                    include(value)?;
                }
            }
            F::Waterfall(marks) => {
                if let Some(binding) = registered.categorical.as_ref() {
                    for value in marks.observed_hue_levels(binding.local_values()) {
                        include(value)?;
                    }
                }
            }
            F::StageFunnel(marks) => {
                if let Some(binding) = registered.categorical.as_ref() {
                    for value in marks.observed_hue_levels(binding.local_values()) {
                        include(value)?;
                    }
                }
            }
            _ => {}
        }
    }
    if levels.is_empty() {
        return Err(Error::Render(
            "categorical color domain has no prepared observed source".into(),
        ));
    }
    Ok(levels)
}

/// Prepare complete categorical identity domains once through the same
/// occurrence resolver used by marks, legends and channel blocks, including
/// Hidden guides and recipe validation.
pub(crate) fn validate_categorical_scale(
    panels: &mut [PlotRegistrationBuild<'_>],
    operation: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    for panel in panels {
        crate::orchestrator::registration::prepare_panel_categorical_colors(panel, operation)?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the closed guide dispatch borrows each family's actual scientific and axis owners"
)]
pub(crate) fn guide_sources(
    chart: &crate::builder::PlotDescription,
    scope: &Scope,
    family: F<'_>,
    axes: &PreparedAxesOwner,
    categorical: Option<&CategoricalBinding>,
    parent_orders: &ParentOrders,
    theme: &crate::theme::ResolvedTheme,
    operation: &crate::font::canonical::OperationContext,
    legend_inside: bool,
) -> Result<Vec<GuideSourceKey>, Error> {
    let kind = chart.kind();
    match kind {
        PlotKind::Stackplot => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Stackplot(m) => Some(m),
                _ => None,
            })?;
            marks.guides(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
            )
        }
        PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Fills { marks, .. } => Some(marks),
                _ => None,
            })?;
            marks.guides(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
            )
        }
        PlotKind::Scatter | PlotKind::Strip => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Scatter(marks) | F::Strip(marks) => Some(marks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            let order = marks.group_order(binding)?;
            marks.guide_entries_in_order(chart, binding, theme, operation, &order)
        }
        PlotKind::Stem => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Stem(marks) => Some(marks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            let order = marks.group_order(binding)?;
            marks.guide_entries_in_order(chart, binding, theme, operation, &order)
        }
        PlotKind::Errorbar => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Errorbar(marks) => Some(marks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            let order = marks.group_order(binding)?;
            marks.guide_entries_in_order(chart, binding, theme, operation, &order)
        }
        PlotKind::Rugplot | PlotKind::Eventplot => {
            let ticks = family_marks(family, scope, kind, |family| match family {
                F::Rugplot(marks) => Some(&marks.ticks),
                F::Eventplot(marks) => Some(&marks.ticks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            let order = ticks.group_order(binding)?;
            ticks.guide_entries_in_order(chart, binding, theme, operation, &order)
        }
        PlotKind::Dotplot => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Dotplot(marks) => Some(marks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            marks.guide_entries(chart, binding, theme, operation)
        }
        PlotKind::Timeline => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Timeline(marks) => Some(marks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            let order = marks.group_order(binding)?;
            marks.guide_entries_in_order(chart, binding, theme, operation, &order)
        }
        PlotKind::PartialDependence
        | PlotKind::Line
        | PlotKind::Step
        | PlotKind::Trajectory
        | PlotKind::LinePath => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Line { marks, .. } => Some(marks),
                _ => None,
            })?;
            let order = marks.group_order(
                chart,
                parent_orders.collectives.as_deref().map(Vec::as_slice),
                parent_orders.groups.as_deref().map(Vec::as_slice),
            )?;
            marks.guide_entries_in_order(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
                &order,
            )
        }
        PlotKind::SummaryLine => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::SummaryLine(marks) => Some(marks),
                _ => None,
            })?;
            marks.guide_entries(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
            )
        }
        PlotKind::Bar
        | PlotKind::HorizontalBar
        | PlotKind::StackedBar
        | PlotKind::StackedHorizontalBar => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Bars { marks, .. } => Some(marks),
                _ => None,
            })?;
            let binding = categorical.expect("prepared color binding");
            let (colors, accents) =
                crate::plots::bar_data::resolved_colors(chart, axes, binding, theme, operation)?;
            crate::plots::bar_data::guide_sources(
                marks,
                chart,
                binding,
                theme,
                &colors,
                &accents,
                legend_inside,
            )
        }
        PlotKind::Boxplot
        | PlotKind::Boxenplot
        | PlotKind::Violin
        | PlotKind::Ridgeline
        | PlotKind::Raincloud => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Distribution { marks, .. } => Some(marks),
                _ => None,
            })?;
            marks.guide_entries(
                chart,
                axes,
                categorical.expect("prepared color binding"),
                theme,
                operation,
            )
        }
        PlotKind::Histogram => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Histogram(marks) => Some(marks),
                _ => None,
            })?;
            let order =
                marks.group_order(parent_orders.collectives.as_deref().map(Vec::as_slice))?;
            marks.guide_entries_in_order(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
                &order,
            )
        }
        PlotKind::Density => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Density(marks) => Some(marks),
                _ => None,
            })?;
            let order =
                marks.group_order(parent_orders.collectives.as_deref().map(Vec::as_slice))?;
            marks.guide_entries_in_order(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
                &order,
            )
        }
        PlotKind::Ecdf => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Ecdf(marks) => Some(marks),
                _ => None,
            })?;
            let order =
                marks.group_order(parent_orders.collectives.as_deref().map(Vec::as_slice))?;
            marks.guide_entries_in_order(
                chart,
                categorical.expect("prepared color binding"),
                theme,
                operation,
                &order,
            )
        }
        PlotKind::Interaction => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Interaction(marks) => Some(marks),
                _ => None,
            })?;
            marks.guide_entries(
                chart,
                theme,
                operation,
                categorical.expect("prepared color binding"),
            )
        }
        PlotKind::Marginal => match family {
            F::Marginal(marks) => Some(marks),
            _ => None,
        }
        .ok_or_else(|| Error::Render("Marginal guide is missing prepared semantics".into()))?
        .guide_entries(
            chart,
            categorical.expect("prepared color binding"),
            theme,
            operation,
        ),
        PlotKind::Regression => {
            family_marks(family, scope, kind, |family| match family {
                F::Regression(marks) => Some(marks),
                _ => None,
            })?;
            let color =
                crate::theme::AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
            crate::plots::regression::PreparedRegression::guide_entries(chart, theme, color)
        }
        PlotKind::Dumbbell => {
            family_marks(family, scope, kind, |family| match family {
                F::Dumbbell(marks) => Some(marks),
                _ => None,
            })?;
            crate::plots::dumbbell::DumbbellData::guide_entries(chart, theme)
        }
        PlotKind::Waffle => {
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Waffle(marks) => Some(marks),
                _ => None,
            })?;
            marks.guide_entries(
                chart,
                categorical.expect("waffle color binding"),
                theme,
                operation,
            )
        }
        PlotKind::Waterfall => {
            let Some(binding) = categorical else {
                return Ok(Vec::new());
            };
            let marks = family_marks(family, scope, kind, |family| match family {
                F::Waterfall(marks) => Some(marks),
                _ => None,
            })?;
            marks.guide_entries(chart, binding, theme, operation)
        }
        PlotKind::StageFunnel => {
            let Some(binding) = categorical else {
                return Ok(Vec::new());
            };
            let marks = family_marks(family, scope, kind, |family| match family {
                F::StageFunnel(marks) => Some(marks),
                _ => None,
            })?;
            marks.guide_entries(chart, binding, theme, operation)
        }
        PlotKind::Qq
        | PlotKind::DataEllipse
        | PlotKind::CovarianceEllipse
        | PlotKind::Ohlc
        | PlotKind::Stairs
        | PlotKind::PointInterval
        | PlotKind::Coefficient
        | PlotKind::Forest
        | PlotKind::Heatmap
        | PlotKind::CalendarHeatmap
        | PlotKind::ConfusionMatrix
        | PlotKind::Beeswarm
        | PlotKind::Euler
        | PlotKind::Upset
        | PlotKind::Indicator
        | PlotKind::Drawing
        | PlotKind::Table => Ok(Vec::new()),
        PlotKind::Matrix => Err(Error::Render(
            "self-managed Matrix has no parent-owned guide entry".into(),
        )),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one guide contribution borrows the occurrence's actual owners before publication"
)]
pub(crate) fn prepare_guide_contribution(
    source: &crate::builder::PlotDescription,
    scope: &Scope,
    policy: &PlotScopePolicy,
    family: F<'_>,
    axes: &PreparedAxesOwner,
    categorical: Option<&CategoricalBinding>,
    parent_orders: &ParentOrders,
    appearance: &crate::theme::ResolvedTheme,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    operation: &crate::font::canonical::OperationContext,
    shared_continuous: Option<&crate::decorations::legend::descriptor::ContinuousDescriptor>,
) -> Result<GuideContribution, Error> {
    let alpha = alpha_sources(source, scope, family, axes, appearance)?;
    let content = source.legend_content_spec();
    let suppress_auto = policy.discrete_guide_use
        == crate::decorations::legend::discrete::scoped::GuideUse::Local
        && content.is_replace()
        && !content.has_native_refs();
    let descriptor = if policy.discrete_guide_use
        == crate::decorations::legend::discrete::scoped::GuideUse::Hidden
        || suppress_auto
    {
        None
    } else {
        let legend_inside = !source.has_facets()
            && policy.discrete_guide_use
                == crate::decorations::legend::discrete::scoped::GuideUse::Local
            && source.legend_uses_panel_backdrop();
        let mut keys = if source.kind() == PlotKind::Matrix {
            match family {
                F::Matrix(marks) => Some(marks),
                _ => None,
            }
            .ok_or_else(|| Error::Render("Matrix guide preparation missing".into()))?
            .guide_sources(
                source,
                categorical.expect("prepared color binding"),
                appearance,
                operation,
            )?
        } else {
            guide_sources(
                source,
                scope,
                family,
                axes,
                categorical,
                parent_orders,
                appearance,
                operation,
                legend_inside,
            )?
        };
        append_series_key(source, scope, family, appearance, &mut keys)?;
        append_added_layer_guide_keys(
            source,
            scope,
            appearance,
            scientific_overlays,
            operation,
            legend_inside,
            &mut keys,
        )?;
        let continuous = if let Some(mut descriptor) = shared_continuous.cloned() {
            let channel = source.primary_color_channel();
            descriptor.channel = Some(channel);
            bind_continuous_source(scope, &mut descriptor, channel)?;
            Some(crate::data::source::source_arc(descriptor)?)
        } else {
            continuous_source(source, scope, family, appearance)?
        };
        let facet_shared_alpha = source.has_facets() && !source.kind().has_colorbar_track();
        let defer_local_alpha = policy.discrete_guide_use
            == crate::decorations::legend::discrete::scoped::GuideUse::Local
            && (content.is_replace() || (content.has_edits() && !facet_shared_alpha));
        let alpha_mode = if defer_local_alpha {
            crate::decorations::legend::alpha::AlphaMaterialization::DeferredLocal
        } else if policy.discrete_guide_use
            == crate::decorations::legend::discrete::scoped::GuideUse::SharedSuppressed
            || facet_shared_alpha
        {
            crate::decorations::legend::alpha::AlphaMaterialization::Shared
        } else {
            crate::decorations::legend::alpha::AlphaMaterialization::Immediate
        };
        let alpha_sections = alpha.sections(
            &policy.labels,
            source,
            crate::numeric::source::NumericBinding {
                operation,
                owner: &scope.numeric_owner,
                plot_id: Some(&scope.id),
            },
            alpha_mode,
        )?;
        PreparedGuide::prepare(
            source,
            policy,
            appearance,
            &scope.address,
            keys,
            continuous,
            alpha_sections,
        )?
    };
    Ok(GuideContribution { descriptor, alpha })
}

fn append_series_key(
    source: &crate::builder::PlotDescription,
    scope: &Scope,
    family: F<'_>,
    appearance: &crate::theme::ResolvedTheme,
    keys: &mut Vec<GuideSourceKey>,
) -> Result<(), Error> {
    let crate::elements::LayerKey::Label(label) = &source.payload.series_key else {
        return Ok(());
    };
    if !source.primary_present_spec() || !source.primary_visible_spec() {
        return Ok(());
    }
    let complete_band = match family {
        F::Scatter(marks) | F::Strip(marks) if marks.checked_primary_mark_count()? > 0 => false,
        F::Line { marks, .. }
            if source.kind() == PlotKind::Line && marks.checked_primary_mark_count()? > 0 =>
        {
            source.line_band_configured() && marks.complete_band()
        }
        F::Line { marks, .. }
            if source.kind() == PlotKind::LinePath && marks.checked_primary_mark_count()? > 0 =>
        {
            source.normal_band_configured() && marks.complete_band()
        }
        _ => return Ok(()),
    };
    let panel = scope
        .numeric_owner
        .original_facet
        .as_ref()
        .map(|_| scope.local_panel_path());
    if let Some(key) =
        GuideSourceKey::series(source, appearance, label, panel.as_ref(), complete_band)?
    {
        crate::data::source::reserve_source(keys, 1)?;
        keys.insert(0, key);
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "dispatches LayerKey::Hidden, explicit LayerKey::Label glyphs, and LayerKey::Auto scientific mapping entries"
)]
fn append_added_layer_guide_keys(
    host: &crate::builder::PlotDescription,
    scope: &Scope,
    host_appearance: &crate::theme::ResolvedTheme,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    operation: &crate::font::canonical::OperationContext,
    legend_inside: bool,
    keys: &mut Vec<GuideSourceKey>,
) -> Result<(), Error> {
    use crate::builder::AddedLayerContent;
    use crate::decorations::legend::source::{LayerLabelContext, LineRole, PointRole};
    use crate::elements::{LayerKey, LayerSlot};
    use crate::orchestrator::scientific_overlay::{find_overlay_slot, ScientificOverlaySlot};
    let added = host.added_layers_spec();
    if added.is_empty() {
        return Ok(());
    }
    let facet_cell = scope.numeric_owner.original_facet.as_ref();
    let panel_path = scope.local_panel_path();
    let is_composite_host = matches!(host.kind(), PlotKind::Marginal | PlotKind::Matrix);
    let label_ctx = LayerLabelContext::for_plot(host);
    for entry in added {
        if !entry.visible()
            || (!is_composite_host
                && entry
                    .content
                    .facet_target()
                    .is_some_and(|target| !target.matches_panel(facet_cell, &panel_path)))
        {
            continue;
        }
        let directive = entry.content.layer_key();
        if let AddedLayerContent::Scientific(sci) = &entry.content {
            let source = &sci.source;
            let native_series = crate::kind::Capability::SeriesKey.admits(source.kind());
            if native_series && source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
                continue;
            }
            if native_series || matches!(directive, LayerKey::Auto) {
                let has_mapping = source.hue_col().is_some()
                    || source.payload.series.is_some()
                    || source.input_ref().required_series().is_some()
                    || source.kind() == PlotKind::Interaction;
                if !has_mapping
                    && source.point_layers().is_empty()
                    && !matches!(source.payload.series_key, LayerKey::Label(_))
                {
                    continue;
                }
                let reg = match find_overlay_slot(scientific_overlays, entry.slot) {
                    Some(ScientificOverlaySlot::Prepared(ov)) => &ov.registration,
                    Some(ScientificOverlaySlot::Empty { .. }) => continue,
                    Some(
                        ScientificOverlaySlot::Stat { .. }
                        | ScientificOverlaySlot::DeferredHostAxis { .. },
                    )
                    | None => {
                        return Err(Error::Render(
                            format!(
                            "prepared scientific overlay registration missing for guide slot {}",
                            entry.slot
                        )
                            .into(),
                        ))
                    }
                };
                let mut extra = guide_sources(
                    source,
                    &reg.scope,
                    reg.family.as_ref(),
                    &reg.axes,
                    reg.categorical.as_ref(),
                    &reg.parent_orders,
                    &reg.appearance,
                    operation,
                    legend_inside,
                )?;
                if !matches!(directive, LayerKey::Auto) {
                    // Explicit attachment policy replaces automatic primary symbols.
                    // A PointLayer is an independent contributor.
                    extra.retain(|key| !key.is_primary_symbol());
                }
                append_series_key(
                    source,
                    &reg.scope,
                    reg.family.as_ref(),
                    &reg.appearance,
                    &mut extra,
                )?;
                crate::data::source::reserve_source(keys, extra.len())?;
                for item in extra {
                    keys.push(item.prepare_for_overlay_source(
                        source,
                        reg.policy.labels.clone(),
                        LayerSlot::Added(entry.slot),
                    )?);
                }
                continue;
            }
        }
        let LayerKey::Label(text) = directive else {
            continue;
        };
        let rgb = match &entry.content {
            AddedLayerContent::Scientific(sci) => {
                if let Some(ov) = find_overlay_slot(scientific_overlays, entry.slot)
                    .and_then(ScientificOverlaySlot::prepared)
                {
                    crate::theme::AccentColors::resolve(
                        ov.registration.appearance.marks.get_accents(),
                        1,
                    )?
                    .color(0)?
                } else {
                    let app = crate::orchestrator::scientific_overlay::resolve_overlay_appearance(
                        sci,
                        host_appearance,
                    )?;
                    crate::theme::AccentColors::resolve(app.marks.get_accents(), 1)?.color(0)?
                }
            }
            AddedLayerContent::Authored(layer) => layer
                .elements
                .iter()
                .find_map(|el| {
                    if let crate::style::StyleOverride::Set(ref stroke) = el.stroke {
                        if let crate::style::Paint::Solid(c) = stroke.get_paint() {
                            return Some((c.red(), c.green(), c.blue()));
                        }
                    }
                    if let crate::style::StyleOverride::Set(crate::style::Paint::Solid(c)) = el.fill
                    {
                        return Some((c.red(), c.green(), c.blue()));
                    }
                    None
                })
                .unwrap_or(
                    crate::theme::AccentColors::resolve(host_appearance.marks.get_accents(), 1)?
                        .color(0)?,
                ),
        };
        let is_line_like = match &entry.content {
            AddedLayerContent::Scientific(sci) => matches!(
                sci.source.kind(),
                PlotKind::Step
                    | PlotKind::Trajectory
                    | PlotKind::LinePath
                    | PlotKind::Regression
                    | PlotKind::Histogram
                    | PlotKind::Density
                    | PlotKind::Ecdf
                    | PlotKind::Rugplot
                    | PlotKind::Eventplot
            ),
            AddedLayerContent::Authored(layer) => layer.elements.iter().any(|el| {
                matches!(
                    el.role(),
                    crate::elements::ElementRole::Line
                        | crate::elements::ElementRole::FitLine
                        | crate::elements::ElementRole::Segment
                        | crate::elements::ElementRole::Path
                )
            }),
        };
        let gkey = GuideSourceKey::layer(text, label_ctx, LayerSlot::Added(entry.slot))?;
        let gkey = if is_line_like {
            let style = crate::render::backend::LineStyle {
                color: crate::Color::rgb(rgb.0, rgb.1, rgb.2),
                width: 2.0,
                pattern: crate::style::LinePattern::Solid,
            };
            gkey.with_role_line(style, LineRole::SeriesLine)
        } else {
            let style = host.legend_point_style(
                host_appearance,
                rgb,
                host_appearance.marks.get_points().get_radii().get_scatter(),
            );
            gkey.with_exact_point(style, PointRole::Supplemental)
        };
        crate::data::source::reserve_source(keys, 1)?;
        keys.push(gkey);
    }
    Ok(())
}

pub(crate) fn prepare_discrete_guides(
    chart: &crate::builder::PlotDescription,
    registered: &mut [PlotRegistrationBuild<'_>],
    resources: &crate::font::canonical::OperationContext,
    facet_theme: Option<&crate::theme::ResolvedTheme>,
    canvas_owner: Option<(
        &crate::canvas::Placements,
        usize,
        Option<&crate::decorations::legend::descriptor::ContinuousDescriptor>,
    )>,
) -> Result<Option<std::sync::Arc<PreparedGuide>>, Error> {
    let mut panels = Vec::new();
    crate::data::source::reserve_source(&mut panels, registered.len())?;
    crate::orchestrator::registration::prepare_scope_categorical_colors(
        registered,
        facet_theme,
        resources,
    )?;
    for panel in registered.iter() {
        panel.data(resources)?;
        panels.push(prepare_guide_contribution(
            chart,
            &panel.scope,
            &panel.policy,
            panel.family.as_ref().expect("prepared family").as_ref(),
            panel.axes.as_ref().expect("prepared axes"),
            panel.categorical.as_ref(),
            &panel.parent_orders,
            &panel.appearance,
            &panel.scientific_overlays,
            resources,
            canvas_owner.and_then(|(_, _, continuous)| continuous),
        )?);
    }
    let order = parent_guide_order(
        chart,
        registered.first().map_or_else(
            || chart.legend_composition_spec(),
            |registered| registered.policy.guide_composition,
        ),
        registered
            .first()
            .and_then(|registered| registered.parent_orders.collectives.as_deref())
            .map(Vec::as_slice),
        registered.first().and_then(|registered| {
            registered
                .parent_orders
                .groups
                .as_deref()
                .map(Vec::as_slice)
        }),
        registered
            .first()
            .and_then(|registered| registered.parent_orders.hues.as_deref()),
        &panels,
        facet_theme.is_some(),
    )?;
    let root = finalize_discrete_guides(
        chart,
        registered,
        &mut panels,
        &order,
        resources,
        facet_theme,
        canvas_owner.map(|(placements, slot, _)| (placements, slot)),
    )?;
    for (registered, guide) in registered.iter_mut().zip(panels) {
        registered.guide = Some(guide);
    }
    Ok(root)
}

fn finalize_discrete_guides(
    chart: &crate::builder::PlotDescription,
    registered: &[PlotRegistrationBuild<'_>],
    panels: &mut [GuideContribution],
    order: &[crate::decorations::legend::GuideEntryIdentity],
    resources: &crate::font::canonical::OperationContext,
    facet_theme: Option<&crate::theme::ResolvedTheme>,
    canvas_owner: Option<(&crate::canvas::Placements, usize)>,
) -> Result<Option<std::sync::Arc<PreparedGuide>>, Error> {
    use crate::decorations::legend::discrete::{
        scoped::GuideUse, AuthoredGuideOwner, LegendOwnerScope,
    };
    let content = chart.legend_content_spec();
    let shared = registered
        .first()
        .is_some_and(|panel| panel.policy.discrete_guide_use == GuideUse::SharedSuppressed);
    if facet_theme.is_some() && !shared && chart.kind().has_colorbar_track() {
        // Native color bodies belong to each actual facet. Their domains,
        // missing blocks and alpha members are not a parent-wide union.
        if !content.is_auto() {
            for (panel_reg, panel_guide) in registered.iter().zip(panels.iter_mut()) {
                if panel_reg.policy.discrete_guide_use == GuideUse::Local {
                    panel_guide.descriptor = PreparedGuide::apply_content(
                        panel_guide.descriptor.take(),
                        content,
                        panel_reg.policy.guide_composition,
                        AuthoredGuideOwner::for_panel(&panel_reg.scope),
                        LegendOwnerScope::Facets {
                            panels: std::slice::from_ref(panel_reg),
                        },
                        &panel_reg.appearance,
                        Some(&panel_reg.policy.labels),
                        resources,
                        false,
                    )?;
                }
            }
        }
        return Ok(None);
    }
    let merged = if panels.len() == 1 && order.is_empty() {
        panels[0].descriptor.clone()
    } else {
        PreparedGuide::merge(
            panels.iter().filter_map(|panel| panel.descriptor.as_ref()),
            order,
            "prepared discrete guide",
        )?
    };
    // A Canvas union resolves edits and materializes shared alpha only once,
    // after contributions from every direct child have been combined.
    if shared {
        return Ok(merged);
    }
    if let Some(parent) = facet_theme {
        if let Some(first) = registered
            .first()
            .filter(|panel| panel.policy.discrete_guide_use == GuideUse::Local)
        {
            return PreparedGuide::apply_content(
                merged,
                content,
                first.policy.guide_composition,
                AuthoredGuideOwner::faceted_plot(chart.kind()),
                LegendOwnerScope::Facets { panels: registered },
                parent,
                Some(&first.policy.labels),
                resources,
                true,
            );
        }
        let occurrence = registered
            .first()
            .and_then(|panel| panel.scope.numeric_owner.canvas_occurrence);
        return PreparedGuide::finalize_shared_alpha(merged, resources, occurrence);
    }
    if let Some(first) = registered
        .first()
        .filter(|panel| panel.policy.discrete_guide_use == GuideUse::Local && !content.is_auto())
    {
        let owner_scope = match canvas_owner {
            Some((placements, slot)) => LegendOwnerScope::CanvasPlot {
                scope: &first.scope,
                placements,
                slot,
            },
            None => LegendOwnerScope::Standalone {
                address: &first.scope.address,
            },
        };
        let final_guide = PreparedGuide::apply_content(
            merged,
            content,
            first.policy.guide_composition,
            AuthoredGuideOwner::for_panel(&first.scope),
            owner_scope,
            &first.appearance,
            Some(&first.policy.labels),
            resources,
            false,
        )?;
        panels[0].descriptor.clone_from(&final_guide);
        return Ok(final_guide);
    }
    Ok(merged)
}

pub(crate) fn continuous_source(
    chart: &crate::builder::PlotDescription,
    scope: &Scope,
    family: F<'_>,
    theme: &crate::theme::ResolvedTheme,
) -> Result<
    Option<std::sync::Arc<crate::decorations::legend::descriptor::ContinuousDescriptor>>,
    Error,
> {
    let Some(field) = chart.color_guide_field() else {
        return Ok(None);
    };
    let mut descriptor = match chart.kind() {
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
            family_marks(family, scope, chart.kind(), |family| match family {
                F::Heatmap(marks) => Some(marks),
                _ => None,
            })?
            .guide_descriptor(field, theme)?
        }
        PlotKind::CalendarHeatmap => {
            family_marks(family, scope, chart.kind(), |family| match family {
                F::CalendarHeatmap(marks) => Some(marks),
                _ => None,
            })?
            .guide_descriptor(field, theme)?
        }
        PlotKind::Beeswarm => family_marks(family, scope, chart.kind(), |family| match family {
            F::Beeswarm(marks) => Some(marks),
            _ => None,
        })?
        .guide_descriptor(field)?,
        _ => return Ok(None),
    };
    if let Some(descriptor) = &mut descriptor {
        if let Some(channel) = descriptor.channel {
            bind_continuous_source(scope, descriptor, channel)?;
        }
    }
    descriptor.map(crate::data::source::source_arc).transpose()
}

fn bind_continuous_source(
    scope: &Scope,
    descriptor: &mut crate::decorations::legend::descriptor::ContinuousDescriptor,
    channel: crate::scales::ScaleChannel,
) -> Result<(), Error> {
    let mut sources = Vec::new();
    crate::data::source::reserve_source(&mut sources, 1)?;
    sources.push(
        crate::decorations::legend::descriptor::ContinuousGuideSource {
            owner: scope.address.clone(),
            channel,
        },
    );
    descriptor.sources = crate::decorations::legend::discrete::shared_slice(sources)?;
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive per-family alpha-guide source dispatch"
)]
pub(crate) fn alpha_sources(
    chart: &crate::builder::PlotDescription,
    scope: &Scope,
    family: F<'_>,
    axes: &PreparedAxesOwner,
    theme: &crate::theme::ResolvedTheme,
) -> Result<std::sync::Arc<crate::decorations::legend::alpha::PreparedAlphaInputs>, Error> {
    let mut guide = crate::decorations::legend::alpha::AlphaGuideBuilder::new(
        chart,
        scope.render_name.as_deref(),
        theme,
        &scope.address,
    );
    if !guide.any_enabled() {
        return guide.finish();
    }
    macro_rules! standard {
        ($pattern:pat => $marks:ident) => {
            family_marks(family, scope, chart.kind(), |family| {
                if let $pattern = family {
                    Some($marks)
                } else {
                    None
                }
            })?
            .alpha_guide(chart, theme, &mut guide)?
        };
    }
    match chart.kind() {
        PlotKind::Scatter | PlotKind::Strip => {
            standard!(F::Scatter(marks) | F::Strip(marks) => marks);
        }
        PlotKind::Qq => standard!(F::Qq(marks) => marks),
        PlotKind::Regression => standard!(F::Regression(marks) => marks),
        PlotKind::PartialDependence
        | PlotKind::Line
        | PlotKind::Step
        | PlotKind::Trajectory
        | PlotKind::LinePath => {
            standard!(F::Line { marks, .. } => marks);
        }
        PlotKind::Stem => standard!(F::Stem(marks) => marks),
        PlotKind::Errorbar => standard!(F::Errorbar(marks) => marks),
        PlotKind::SummaryLine => standard!(F::SummaryLine(marks) => marks),
        PlotKind::Density => standard!(F::Density(marks) => marks),
        PlotKind::Ecdf => standard!(F::Ecdf(marks) => marks),
        PlotKind::Rugplot | PlotKind::Eventplot => {
            family_marks(family, scope, chart.kind(), |family| match family {
                F::Rugplot(marks) => Some(&marks.ticks),
                F::Eventplot(marks) => Some(&marks.ticks),
                _ => None,
            })?
            .alpha_guide(chart, theme, &mut guide)?;
        }
        PlotKind::Dotplot => standard!(F::Dotplot(marks) => marks),
        PlotKind::Timeline => standard!(F::Timeline(marks) => marks),
        PlotKind::Ohlc => standard!(F::Ohlc(marks) => marks),
        PlotKind::Stairs => standard!(F::Stairs(marks) => marks),
        PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
            standard!(F::Fills { marks, .. } => marks);
        }
        PlotKind::Interaction => standard!(F::Interaction(marks) => marks),
        PlotKind::Dumbbell => standard!(F::Dumbbell(marks) => marks),
        PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest => {
            standard!(F::Estimate { marks, .. } => marks);
        }
        PlotKind::Histogram => standard!(F::Histogram(marks) => marks),
        PlotKind::Bar
        | PlotKind::HorizontalBar
        | PlotKind::StackedBar
        | PlotKind::StackedHorizontalBar => {
            let marks = family_marks(family, scope, chart.kind(), |family| {
                if let F::Bars { marks, .. } = family {
                    Some(marks)
                } else {
                    None
                }
            })?;
            let categories = &axes
                .groups(usize::from(matches!(
                    chart.kind(),
                    PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
                )))
                .expect("prepared Bar categories")
                .raw;
            marks.alpha_guide(chart, categories, &marks.series, theme, &mut guide)?;
        }
        PlotKind::Boxplot
        | PlotKind::Boxenplot
        | PlotKind::Violin
        | PlotKind::Ridgeline
        | PlotKind::Raincloud => {
            standard!(F::Distribution { marks, .. } => marks);
        }
        PlotKind::Beeswarm => standard!(F::Beeswarm(marks) => marks),
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => standard!(F::Heatmap(marks) => marks),
        PlotKind::CalendarHeatmap => standard!(F::CalendarHeatmap(marks) => marks),
        PlotKind::Waterfall => standard!(F::Waterfall(marks) => marks),
        PlotKind::StageFunnel => standard!(F::StageFunnel(marks) => marks),
        PlotKind::DataEllipse
        | PlotKind::CovarianceEllipse
        | PlotKind::Stackplot
        | PlotKind::Euler
        | PlotKind::Upset
        | PlotKind::Indicator
        | PlotKind::Drawing
        | PlotKind::Waffle
        | PlotKind::Table => {}
        PlotKind::Marginal => match family {
            F::Marginal(marks) => Some(marks),
            _ => None,
        }
        .ok_or_else(|| Error::Render("Marginal alpha guide is missing actual groups".into()))?
        .alpha_guide(chart, theme, &mut guide)?,
        PlotKind::Matrix => match family {
            F::Matrix(marks) => Some(marks),
            _ => None,
        }
        .ok_or_else(|| Error::Render("Matrix alpha guide is missing actual groups".into()))?
        .alpha_guide(chart, theme, &mut guide)?,
    }
    guide.finish()
}
fn parent_guide_order(
    chart: &crate::builder::PlotDescription,
    composition: crate::guides::LegendComposition,
    collectives: Option<&[crate::data::CollectivePair]>,
    groups: Option<&[String]>,
    hues: Option<&crate::data::category::CategoryDomain>,
    panels: &[GuideContribution],
    facet_cells: bool,
) -> Result<Vec<crate::decorations::legend::GuideEntryIdentity>, Error> {
    use crate::decorations::legend::discrete::GuideSectionIdentity;
    use crate::guides::LegendComposition;
    let mut order = Vec::new();
    if composition == LegendComposition::Separate {
        // Facet marginals follow their own full parent domains, not the first
        // pair or occupied facet containing them. Canvas color domains also
        // include Hidden marks and cannot order visible guide contributions.
        if facet_cells {
            for (field, levels) in [
                (
                    chart.group_name(),
                    groups.map(crate::data::category::CategoryOrderRef::Raw),
                ),
                (
                    chart.hue_dimension_key(),
                    hues.map(crate::data::category::CategoryOrderRef::Keys),
                ),
            ] {
                if let (Some(field), Some(levels)) = (field, levels) {
                    let consumed = panels
                        .iter()
                        .filter_map(|panel| panel.descriptor.as_ref())
                        .flat_map(|guide| guide.sections.iter())
                        .any(|section| match &section.identity {
                            GuideSectionIdentity::GroupStyle(raw)
                            | GuideSectionIdentity::Joint(raw)
                            | GuideSectionIdentity::HueColor(raw) => raw.as_str() == field,
                            _ => false,
                        });
                    if !consumed {
                        continue;
                    }
                    crate::data::source::reserve_source(&mut order, levels.len())?;
                    // A Canvas-wide color order can contain raw keys from
                    // other plots. Their projected palette slots need not be
                    // present in this declaration's local dictionary.
                    for index in 0..levels.len() {
                        let identity = match levels {
                            crate::data::category::CategoryOrderRef::Raw(values) => {
                                chart.guide_category_identity(field, &values[index])?
                            }
                            crate::data::category::CategoryOrderRef::Keys(domain) => {
                                let (field, value) = domain.ordered[index].parts();
                                crate::decorations::legend::GuideEntryIdentity::category(
                                    field.clone(),
                                    value.clone(),
                                )
                            }
                        };
                        if !order.contains(&identity) {
                            order.push(identity);
                        }
                    }
                }
            }
        }
    } else if let Some(pairs) = collectives {
        crate::data::source::reserve_source(&mut order, pairs.len())?;
        for pair in pairs
            .iter()
            .filter(|pair| pair.group.is_some() || pair.hue.is_some())
        {
            order.push(chart.collective_legend_identity(pair)?);
        }
    } else if let Some(hues) = hues {
        crate::data::source::reserve_source(&mut order, hues.ordered.len())?;
        for key in &hues.ordered {
            let (field, value) = key.parts();
            order.push(crate::decorations::legend::GuideEntryIdentity::category(
                field.clone(),
                value.clone(),
            ));
        }
    }
    Ok(order)
}
