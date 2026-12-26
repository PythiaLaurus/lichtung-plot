//! Measurement and rendering of secondary axes, custom 2D coordinate grids,
//! floating axes, and active numeric aesthetic channel guides (`point_size`,
//! `line_width`, and `Scatter::point_color`).

use crate::builder::PlotDescription;
use crate::coordinates::{
    AxisRef, AxisScale, AxisSide, CoordinateFrame, CoordinateGrid, Coordinates, FloatingAxis,
    SecondaryAxis, SecondaryAxisKind,
};
use crate::layout::panel::{
    BorrowedAxisMapping, BorrowedAxisSource, BorrowedSecondaryMinorTick, BorrowedSecondaryTick,
    FrozenAxis, UnlabelledOperands,
};
use crate::layout::{fit, FacetCell, PanelPath, PixelRect, Projection, RangeProvenance};
use crate::numeric::context::{DomainInfo, NumericRole};
use crate::numeric::set::FormattedSet;
use crate::numeric::source::{
    format_axis_tick_set, format_minor_axis_ticks, AxisRequest, NumericBinding,
};
use crate::orchestrator::paint_scales::{
    ContinuousPaintGuide, PaintGuideMaterial, PreparedPaintGuide,
};
use crate::orchestrator::registration::{
    local_category_count, CategoryRows, PlotRegistration, PreparedCategoryChannel,
};
use crate::orchestrator::shared_ticks::{
    SecondaryTickPlan as GeneratedSecondaryTicks, SharedMinorPlan, SharedMinorView, SharedTickView,
};
use crate::render::backend::{
    with_clip, Backend, FillStyle, GradientStop, LineStyle, PlacedText, PlannedTextPlacement,
    Point2D, PointStyle, TextAnchor,
};
use crate::render::geometry::GeometrySnapshot;
use crate::render::vector::FrozenPath;
use crate::scales::{ColorChannel, ScaleChannel};
use crate::style::LinePattern;
use crate::text::{
    target::{AxisText, GuideText, LayoutTextSlot, ScaleGuide},
    TextRequestContext,
};
use crate::theme::{CategoryColors, ResolvedTheme};
use crate::{Color, Error, Result};
use std::sync::Arc;

pub(crate) mod channel_titles;
pub(crate) mod titles;
use channel_titles::{numeric_title, point_size_title, ChannelText, Key, Kind};

const SECONDARY_AXIS_STRIDE_PX: f64 = 64.0;
const MAX_INSET_FRACTION: f64 = 0.6;
const CHANNEL_GUIDE_INSET: f64 = 14.0;

// Seed the inset before scale labels have been formatted. A desktop
// column allows seven label em plus its gap. Larger text and keys grow
// the column through measured feedback, even beyond this initial width.
fn channel_column_width(theme: &ResolvedTheme) -> f64 {
    let em = theme.typography.guides.legend_label.get_font_size();
    CHANNEL_GUIDE_INSET + 7. * em.min(14.)
}

/// Compute extra inner-panel inset margins `(left, right, bottom, top)` in CSS px
/// needed when a plot declares secondary axes or channel guides.
/// Returns `(0.0, 0.0, 0.0, 0.0)` when none are active so existing `0.3.0` plots
/// remain byte-identical.
#[must_use]
fn extra_gutters_for_panel(
    registered: &PlotRegistration<'_>,
    has_guides: bool,
) -> (f64, f64, f64, f64) {
    let source = registered.source;
    let original_facet = registered.scope.numeric_owner.original_facet.as_ref();
    let mut left = 0.0_f64;
    let mut right = 0.0_f64;
    let mut bottom = 0.0_f64;
    let mut top = 0.0_f64;
    let mut decl_counts = [0_usize; 4];
    let eff_path = &registered.scope.local_panel_path();
    for sec in source.secondary_axes_spec() {
        let slot = match sec.side() {
            AxisSide::Top => 0,
            AxisSide::Right => 1,
            AxisSide::Bottom => 2,
            AxisSide::Left => 3,
        };
        let axis_idx = decl_counts[slot];
        decl_counts[slot] += 1;
        let visible = source
            .effective_secondary_axis_cow(sec, axis_idx, original_facet, eff_path)
            .map_or(sec.get_options().visible, |s| s.get_options().visible);
        if !visible {
            continue;
        }
        match sec.side() {
            AxisSide::Top => top += SECONDARY_AXIS_STRIDE_PX,
            AxisSide::Right => right += SECONDARY_AXIS_STRIDE_PX,
            AxisSide::Bottom => bottom += SECONDARY_AXIS_STRIDE_PX,
            AxisSide::Left => left += SECONDARY_AXIS_STRIDE_PX,
        }
    }
    if has_guides {
        right += channel_column_width(&registered.appearance);
    }
    (left, right, bottom, top)
}

fn layer_matches_panel(
    facet_target: Option<&crate::elements::ViewTarget>,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
) -> bool {
    facet_target.is_none_or(|target| target.matches_panel(original_facet, panel_path))
}

fn estimate_color_channel_height(
    ch: &ColorChannel,
    local_categories: Option<usize>,
) -> Option<f64> {
    match ch {
        ColorChannel::Numeric { .. } => Some(Kind::Color.estimated_height()),
        ColorChannel::Categorical(_) => {
            let n = local_categories?;
            if n == 0 {
                return None;
            }
            #[expect(clippy::cast_precision_loss, reason = "bounded categorical count")]
            let n = n as f64;
            Some(24.0 + n * 13.0)
        }
        ColorChannel::Components { scale, .. } => {
            if scale.arity() == 2 {
                Some(104.0)
            } else {
                #[expect(clippy::cast_precision_loss, reason = "small arity")]
                let a = scale.arity() as f64;
                Some(20.0 + a * 34.0)
            }
        }
        ColorChannel::Fixed(_) | ColorChannel::Literal(_) => None,
    }
}

fn local_point_color_count(
    source: &PlotDescription,
    ch: &ColorChannel,
    rows: CategoryRows<'_>,
    prepared: Option<&PreparedCategoryChannel>,
) -> Option<usize> {
    match ch {
        ColorChannel::Categorical(cats) => Some(prepared.map_or_else(
            || {
                // Fallback only when the caller has no occurrence-prepared projection.
                local_category_count(source, cats, rows).unwrap_or_else(|_| cats.levels().len())
            },
            |channel| channel.entries().len(),
        )),
        _ => None,
    }
}

fn push_plot_channel_blocks<'a>(
    blocks: &mut Vec<(f64, Option<&'a crate::Text>)>,
    plot: &'a PlotDescription,
    native_overlay: bool,
    rows: CategoryRows<'_>,
    prepared: Option<&PreparedCategoryChannel>,
) {
    if plot.point_size_spec().is_some() && plot.point_size_legend_spec() {
        blocks.push((
            Kind::Size.estimated_height(),
            plot.point_size_label_spec().provided(),
        ));
    }
    if plot.line_width_spec().is_some() && plot.line_width_legend_spec() {
        blocks.push((
            Kind::Width.estimated_height(),
            plot.line_width_label_spec().provided(),
        ));
    }
    if let Some(ch) = plot.primary_color_spec() {
        let local_categories = local_point_color_count(plot, ch, rows, prepared);
        if let Some(h) = estimate_color_channel_height(ch, local_categories) {
            blocks.push((h, plot.color_label_spec().provided()));
        }
    } else if native_overlay
        && matches!(
            plot.kind(),
            crate::spec::PlotKind::Heatmap | crate::spec::PlotKind::Beeswarm
        )
        && plot.color_dimension_key().is_some()
    {
        blocks.push((
            Kind::Color.estimated_height(),
            plot.color_label_spec().provided(),
        ));
    }
}

fn push_registered_channels<'a>(
    blocks: &mut Vec<(f64, Option<&'a crate::Text>)>,
    source: &'a PlotDescription,
    registered: &PlotRegistration<'_>,
    overlay: bool,
) {
    let rows = registered
        .scope
        .rows
        .selected()
        .map_or(CategoryRows::All, |(slots, _)| CategoryRows::Slots(slots));
    let prepared = registered
        .scope
        .scales
        .categorical_channel(
            crate::elements::LayerSlot::Primary,
            source.primary_color_channel(),
            None,
        )
        .map(Arc::as_ref);
    push_plot_channel_blocks(blocks, source, overlay, rows, prepared);
}

// Inset estimates precede the scientific projection. Retain the authored
// title for the perpendicular intrinsic; the actual stack uses fitted plans.
#[expect(
    clippy::too_many_lines,
    reason = "measures primary and all authored overlay channel blocks including paint mapping guides"
)]
fn channel_blocks<'a>(registered: &'a PlotRegistration<'_>) -> Vec<(f64, Option<&'a crate::Text>)> {
    let source = registered.source;
    let original_facet = registered.scope.numeric_owner.original_facet.as_ref();
    let panel_path = &registered.scope.local_panel_path();
    let mut blocks = Vec::new();
    if crate::orchestrator::registration::legend_policy(source, Some(registered))
        == crate::guides::LegendPolicy::Hidden
    {
        return blocks;
    }
    if source.payload.primary_present {
        push_registered_channels(&mut blocks, source, registered, false);
    }
    for entry in source.added_layers_spec() {
        let content = &entry.content;
        if !content.visible()
            || matches!(content.layer_key(), crate::elements::LayerKey::Hidden)
            || !layer_matches_panel(content.facet_target(), original_facet, panel_path)
        {
            continue;
        }
        match content {
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if sci.source.legend_policy_spec() != crate::guides::LegendPolicy::Hidden {
                    if let Some(overlay) =
                        crate::orchestrator::scientific_overlay::find_prepared_overlay(
                            &registered.scientific_overlays,
                            entry.slot,
                        )
                    {
                        push_registered_channels(
                            &mut blocks,
                            &sci.source,
                            &overlay.registration,
                            true,
                        );
                    }
                }
            }
            crate::builder::AddedLayerContent::Authored(layer) => {
                let Some(guides) = crate::orchestrator::scientific_overlay::stat::guides(
                    &registered.scientific_overlays,
                    entry.slot,
                    layer,
                ) else {
                    continue;
                };
                let layer = guides.layer;
                for _ in guides.sizes() {
                    blocks.push((Kind::Size.estimated_height(), None));
                }
                if layer.line_width.is_some() {
                    blocks.push((Kind::Width.estimated_height(), None));
                }
                let slot = crate::elements::LayerSlot::Added(entry.slot);
                if let Some(ch) = layer.point_color.as_ref() {
                    let prepared = registered
                        .scope
                        .scales
                        .categorical_channel(slot, ScaleChannel::PointColor, None)
                        .map(Arc::as_ref);
                    let local_categories = match ch {
                        ColorChannel::Categorical(cats) => Some(prepared.map_or_else(
                            || {
                                // Fallback only when no occurrence projection was installed.
                                let mask = layer.row_mask(original_facet);
                                let rows = mask
                                    .as_deref()
                                    .map_or(CategoryRows::All, CategoryRows::Mask);
                                local_category_count(source, cats, rows)
                                    .unwrap_or_else(|_| cats.levels().len())
                            },
                            |channel| channel.entries().len(),
                        )),
                        _ => None,
                    };
                    if let Some(h) = estimate_color_channel_height(ch, local_categories) {
                        blocks.push((h, None));
                    }
                }
                if let Some(preparations) = registered.scope.scales.paint_mappings(slot) {
                    for (_, mapping) in preparations.ordered() {
                        let Some(guide) = mapping.guide() else {
                            continue;
                        };
                        let height = if let Some(channel) = &guide.categorical {
                            if channel.entries().is_empty() {
                                continue;
                            }
                            #[expect(
                                clippy::cast_precision_loss,
                                reason = "bounded categorical count"
                            )]
                            let n = channel.entries().len() as f64;
                            Some(24.0 + n * 13.0)
                        } else if guide.continuous.is_some() {
                            Some(Kind::Color.estimated_height())
                        } else {
                            None
                        };
                        if let Some(h) = height {
                            blocks.push((h, guide.title.provided()));
                        }
                    }
                }
            }
        }
    }
    blocks
}
fn section_gap(theme: &ResolvedTheme) -> Result<f64> {
    theme
        .legend
        .section_gap_pixels(theme.typography.guides.legend_label.get_font_size())
}

fn channel_guide_column_count(
    heights: &[(f64, Option<&crate::Text>)],
    panel_height: f64,
    gap: f64,
) -> usize {
    if heights.is_empty() {
        return 0;
    }
    if heights.len() == 1 {
        return 1;
    }
    let avail = (panel_height - 10.0).max(1.0);
    let mut cols = 1_usize;
    let mut used = 0.0_f64;
    for &(h, _) in heights {
        let advance = if used > 0.0 { gap + h } else { h };
        if used > 0.0 && used + advance > avail {
            cols += 1;
            used = h;
        } else {
            used += advance;
        }
    }
    cols
}

const GUIDE_NUMERIC_ALPHABET: &[char] = &[
    ' ', '%', '(', ')', '+', ',', '-', '.', '/', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
    ':', 'E', 'e', '·', '×', '−',
];

fn push_guide_format_census(
    push: &mut impl FnMut(ChannelText<'_>, &[char]) -> Result<()>,
    fmt: Option<&crate::numeric::format::NumericFormat>,
) -> Result<()> {
    if let Some(f) = fmt {
        if let Some(p) = f.get_prefix() {
            if !p.is_empty() {
                push(ChannelText::Literal(p), GUIDE_NUMERIC_ALPHABET)?;
            }
        }
        if let Some(s) = f.get_suffix() {
            if !s.is_empty() {
                push(ChannelText::Literal(s), GUIDE_NUMERIC_ALPHABET)?;
            }
        }
    }
    Ok(())
}

fn push_size_and_width_guide_census(
    desc: &PlotDescription,
    slot: crate::elements::LayerSlot,
    push: &mut impl FnMut(ChannelText<'_>, &[char]) -> Result<()>,
) -> Result<()> {
    if let Some((vals, _)) = desc.point_size_spec() {
        if desc.point_size_legend_spec() {
            let title = point_size_title(desc.point_size_label_spec(), desc.get_labels(), vals)?;
            push(
                ChannelText::Title(&title, slot, Kind::Size, None),
                GUIDE_NUMERIC_ALPHABET,
            )?;
            push_guide_format_census(push, desc.point_size_label_format_spec())?;
        }
    }
    if let Some((vals, _)) = desc.line_width_spec() {
        if desc.line_width_legend_spec() {
            let title = numeric_title(desc.line_width_label_spec(), vals)?;
            push(
                ChannelText::Title(&title, slot, Kind::Width, None),
                GUIDE_NUMERIC_ALPHABET,
            )?;
            push_guide_format_census(push, desc.line_width_label_format_spec())?;
        }
    }
    Ok(())
}

fn push_plot_source_guide_census(
    host: &PlotDescription,
    desc: &PlotDescription,
    include_native_color: bool,
    slot: crate::elements::LayerSlot,
    channel: Option<&PreparedCategoryChannel>,
    push: &mut impl FnMut(ChannelText<'_>, &[char]) -> Result<()>,
) -> Result<()> {
    let root = PanelPath::root();
    push_size_and_width_guide_census(desc, slot, push)?;
    if let Some(ch) = desc.primary_color_spec() {
        match ch {
            ColorChannel::Numeric { values, unit } => {
                let title = desc.prepare_numeric_color_label(None, values, unit.as_ref())?;
                push(
                    ChannelText::Title(&title, slot, Kind::Color, None),
                    GUIDE_NUMERIC_ALPHABET,
                )?;
                push_guide_format_census(
                    push,
                    host.effective_color_format_for(
                        &root,
                        slot,
                        desc.primary_color_channel(),
                        None,
                    )
                    .or_else(|| desc.color_label_format_spec().map(std::sync::Arc::as_ref)),
                )?;
            }
            ColorChannel::Categorical(cats) => {
                let channel = channel.ok_or_else(|| {
                    Error::Render("categorical point_color mapping was not prepared".into())
                })?;
                if !channel.entries().is_empty() {
                    let title = desc.prepare_categorical_color_label(None, cats)?;
                    push(ChannelText::Title(&title, slot, Kind::Color, None), &[])?;
                    for label in channel.labels() {
                        if !label.is_empty() {
                            push(ChannelText::Literal(label), &[])?;
                        }
                    }
                }
            }
            ColorChannel::Components { values, scale, .. } => {
                let titles = desc.prepare_component_color_labels(None, values, scale)?;
                for (idx, title) in titles.iter().enumerate() {
                    push(
                        ChannelText::Title(title, slot, Kind::Color, Some(idx)),
                        GUIDE_NUMERIC_ALPHABET,
                    )?;
                    push_guide_format_census(
                        push,
                        host.effective_color_format_for(
                            &root,
                            slot,
                            ScaleChannel::PointColor,
                            Some(idx),
                        )
                        .or_else(|| desc.component_color_format_spec(idx)),
                    )?;
                }
            }
            ColorChannel::Fixed(_) | ColorChannel::Literal(_) => {}
        }
    } else if include_native_color
        && matches!(
            desc.kind(),
            crate::spec::PlotKind::Heatmap | crate::spec::PlotKind::Beeswarm
        )
    {
        if let Some(col) = desc.color_col() {
            if let Some(crate::data::DataColumn::Numeric(_)) = desc.data_column(col) {
                let title = desc.prepare_color_label(None)?;
                push(
                    ChannelText::Title(&title, slot, Kind::Color, None),
                    GUIDE_NUMERIC_ALPHABET,
                )?;
                let concrete = if desc.kind() == crate::spec::PlotKind::Heatmap {
                    ScaleChannel::FillColor
                } else {
                    ScaleChannel::PointColor
                };
                push_guide_format_census(
                    push,
                    host.effective_color_format_for(&root, slot, concrete, None)
                        .or_else(|| desc.color_label_format_spec().map(std::sync::Arc::as_ref)),
                )?;
            }
        }
    }
    Ok(())
}

/// Register all visible channel guide titles, categorical labels, and static numeric format
/// affixes in the plot's foundational font census before sealing the font environment.
#[expect(
    clippy::too_many_lines,
    reason = "traverses host primary and visible overlay layer channel guides for font census"
)]
pub(crate) fn collect_channel_guide_census_texts(
    registered: &PlotRegistration<'_>,
    mut push: impl FnMut(ChannelText<'_>, &[char]) -> Result<()>,
) -> Result<()> {
    let source = registered.source;
    let facet = registered.scope.numeric_owner.original_facet.as_ref();
    let path = registered.scope.local_panel_path();
    if crate::orchestrator::registration::legend_policy(source, Some(registered))
        == crate::guides::LegendPolicy::Hidden
    {
        return Ok(());
    }
    if source.payload.primary_present {
        let channel = registered
            .scope
            .scales
            .categorical_channel(
                crate::elements::LayerSlot::Primary,
                source.primary_color_channel(),
                None,
            )
            .map(Arc::as_ref);
        push_plot_source_guide_census(
            source,
            source,
            false,
            crate::elements::LayerSlot::Primary,
            channel,
            &mut push,
        )?;
    }
    for entry in source.added_layers_spec() {
        let content = &entry.content;
        crate::operation::check()?;
        if !content.visible()
            || matches!(content.layer_key(), crate::elements::LayerKey::Hidden)
            || !layer_matches_panel(content.facet_target(), facet, &path)
        {
            continue;
        }
        let slot = crate::elements::LayerSlot::Added(entry.slot);
        match content {
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if sci.source.legend_policy_spec() != crate::guides::LegendPolicy::Hidden {
                    if let Some(ov) = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                        &registered.scientific_overlays,
                        entry.slot,
                    ) {
                        let channel = ov
                            .registration
                            .scope
                            .scales
                            .categorical_channel(
                                crate::elements::LayerSlot::Primary,
                                ScaleChannel::PointColor,
                                None,
                            )
                            .map(Arc::as_ref);
                        push_plot_source_guide_census(
                            source,
                            &sci.source,
                            true,
                            slot,
                            channel,
                            &mut push,
                        )?;
                    }
                }
            }
            crate::builder::AddedLayerContent::Authored(layer) => {
                let Some(guides) = crate::orchestrator::scientific_overlay::stat::guides(
                    &registered.scientific_overlays,
                    entry.slot,
                    layer,
                ) else {
                    continue;
                };
                let root = PanelPath::root();
                let layer = guides.layer;
                for (vals, _) in guides.sizes() {
                    push(ChannelText::Literal(vals.name()), GUIDE_NUMERIC_ALPHABET)?;
                }
                if let Some((vals, _)) = layer.line_width.as_ref() {
                    push(ChannelText::Literal(vals.name()), GUIDE_NUMERIC_ALPHABET)?;
                }
                if let Some(ch) = layer.point_color.as_ref() {
                    match ch {
                        ColorChannel::Numeric { values, unit } => {
                            let unit = unit.as_ref().or_else(|| values.get_unit());
                            let title = PlotDescription::automatic_color_title(
                                source.get_labels(),
                                Some(values.raw_name()),
                                unit,
                            )?;
                            push(
                                ChannelText::Title(&title, slot, Kind::Color, None),
                                GUIDE_NUMERIC_ALPHABET,
                            )?;
                            push_guide_format_census(
                                &mut push,
                                source.effective_color_format_for(
                                    &root,
                                    slot,
                                    ScaleChannel::PointColor,
                                    None,
                                ),
                            )?;
                        }
                        ColorChannel::Categorical(cats) => {
                            let channel = registered
                                .scope
                                .scales
                                .categorical_channel(slot, ScaleChannel::PointColor, None)
                                .ok_or_else(|| {
                                    Error::Render(
                                        "authored layer categorical color mapping was not prepared"
                                            .into(),
                                    )
                                })?;
                            if !channel.entries().is_empty() {
                                let title = PlotDescription::automatic_color_title(
                                    source.get_labels(),
                                    Some(cats.name()),
                                    None,
                                )?;
                                push(ChannelText::Title(&title, slot, Kind::Color, None), &[])?;
                                for label in channel.labels() {
                                    if !label.is_empty() {
                                        push(ChannelText::Literal(label), &[])?;
                                    }
                                }
                            }
                        }
                        ColorChannel::Components { values, scale, .. } => {
                            let titles = PlotDescription::automatic_component_color_titles(
                                source.get_labels(),
                                values,
                                scale,
                            )?;
                            for (idx, title) in titles.iter().enumerate() {
                                push(
                                    ChannelText::Title(title, slot, Kind::Color, Some(idx)),
                                    GUIDE_NUMERIC_ALPHABET,
                                )?;
                                push_guide_format_census(
                                    &mut push,
                                    source.effective_color_format_for(
                                        &root,
                                        slot,
                                        ScaleChannel::PointColor,
                                        Some(idx),
                                    ),
                                )?;
                            }
                        }
                        ColorChannel::Fixed(_) | ColorChannel::Literal(_) => {}
                    }
                }
                if let Some(preparations) = registered.scope.scales.paint_mappings(slot) {
                    for (_, mapping) in preparations.ordered() {
                        let Some(guide) = mapping.guide() else {
                            continue;
                        };
                        if guide.title.provided().is_some() {
                            let alphabet = if guide.continuous.is_some() {
                                GUIDE_NUMERIC_ALPHABET
                            } else {
                                &[]
                            };
                            push(
                                ChannelText::Title(
                                    &guide.title,
                                    slot,
                                    Kind::Color,
                                    Some(guide.component),
                                ),
                                alphabet,
                            )?;
                        }
                        if let Some(channel) = &guide.categorical {
                            for label in channel.labels() {
                                if !label.is_empty() {
                                    push(ChannelText::Literal(label), &[])?;
                                }
                            }
                        }
                        if guide.continuous.is_some() {
                            push_guide_format_census(
                                &mut push,
                                registered
                                    .scope
                                    .scales
                                    .color_format(slot, guide.channel, Some(guide.component))
                                    .map(std::sync::Arc::as_ref),
                            )?;
                        }
                    }
                }
            }
        }
    }
    for fmt in source.payload.scale_color_formats.values() {
        push_guide_format_census(&mut push, Some(fmt.as_ref()))?;
    }
    Ok(())
}

/// Apply secondary-axis / channel-guide insets while ensuring the remaining panel box stays positive.
pub(crate) fn inset_panel_box_for_panel(
    panel: (f64, f64, f64, f64),
    registered: &PlotRegistration<'_>,
) -> Result<(f64, f64, f64, f64)> {
    let heights = channel_blocks(registered);
    let (dl, mut dr, db, dt) = extra_gutters_for_panel(registered, !heights.is_empty());
    if heights.len() > 1 {
        let avail_h = (panel.3 - panel.2 - db - dt).max(1.0);
        let cols =
            channel_guide_column_count(&heights, avail_h, section_gap(&registered.appearance)?);
        if cols > 1 {
            #[expect(clippy::cast_precision_loss, reason = "small guide column count")]
            let extra_cols = (cols - 1) as f64;
            dr += extra_cols * channel_column_width(&registered.appearance);
        }
    }
    if dl == 0.0 && dr == 0.0 && db == 0.0 && dt == 0.0 {
        return Ok(panel);
    }
    let (x0, x1, y0, y1) = panel;
    let w = x1 - x0;
    let h = y1 - y0;
    let scale_x = if dl + dr > w * MAX_INSET_FRACTION && (dl + dr) > 0.0 {
        (w * MAX_INSET_FRACTION) / (dl + dr)
    } else {
        1.0
    };
    let scale_y = if db + dt > h * MAX_INSET_FRACTION && (db + dt) > 0.0 {
        (h * MAX_INSET_FRACTION) / (db + dt)
    } else {
        1.0
    };
    let nx0 = x0 + dl * scale_x;
    let nx1 = (x1 - dr * scale_x).max(nx0 + 10.0);
    let ny0 = y0 + db * scale_y;
    let ny1 = (y1 - dt * scale_y).max(ny0 + 10.0);
    Ok((nx0, nx1, ny0, ny1))
}

/// Build a top-down clip path (`FillRule::EvenOdd`) representing the projected
/// boundary loops (including interior holes) of a host `Coordinates` when
/// `coords.get_frame() == CoordinateFrame::Domain`.
pub(crate) fn projected_host_clip(projection: &Projection, root_height: f64) -> Option<FrozenPath> {
    let coords = projection.coordinates()?;
    if coords.get_frame() != CoordinateFrame::Domain {
        return None;
    }
    let dom = coords.domain()?;
    projected_rings(
        dom,
        |uv| {
            let [cx, cy] = coords.forward(uv).ok()?;
            let (px, py) = projection.project_plane_point(cx, cy)?;
            (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
        },
        root_height,
    )
}

fn projected_rings(
    dom: &crate::coordinates::Domain2D,
    map_math: impl Fn([f64; 2]) -> Option<Point2D>,
    root_height: f64,
) -> Option<FrozenPath> {
    use std::fmt::Write as _;
    let mut d = String::new();
    let mut native = kurbo::BezPath::new();
    for ring in dom.boundary_loops() {
        let mut pts: Vec<Point2D> = Vec::new();
        for seg in ring.windows(2) {
            let [u0, v0] = seg[0];
            let [u1, v1] = seg[1];
            let pieces = sample_curve_split(
                0.0,
                1.0,
                |t| map_math([u0 + t * (u1 - u0), v0 + t * (v1 - v0)]),
                0.25,
            );
            for piece in pieces {
                for p in piece {
                    if pts
                        .last()
                        .is_none_or(|prev| (prev.x - p.x).hypot(prev.y - p.y) > 1e-6)
                    {
                        pts.push(p);
                    }
                }
            }
        }
        if pts.len() >= 3 {
            for (idx, p) in pts.iter().enumerate() {
                let sy = root_height - p.y;
                if idx == 0 {
                    native.move_to((p.x, sy));
                    let _ = write!(d, "M {:.4} {:.4}", p.x, sy);
                } else {
                    native.line_to((p.x, sy));
                    let _ = write!(d, " L {:.4} {:.4}", p.x, sy);
                }
            }
            native.close_path();
            d.push_str(" Z ");
        }
    }
    if native.is_empty() {
        return None;
    }
    let mut path = crate::elements::Path2D::new();
    path.extend_bez(&native);
    let round = |v: f64| (v * 1e4).round_ties_even() / 1e4;
    let printed = path.map_affine(|(x, y)| (round(x), round(y)));
    Some(FrozenPath::positioned(
        path,
        printed,
        d.trim_end().to_owned(),
    ))
}

type StyledPolyline = (Vec<Point2D>, LineStyle);
type OverlayGridBatch = (Option<FrozenPath>, Vec<StyledPolyline>);

#[expect(
    clippy::too_many_arguments,
    reason = "recursive adaptive curve splitter"
)]
fn subdivide_curve_segment(
    ta: f64,
    pa: Point2D,
    tb: f64,
    pb: Point2D,
    depth: u8,
    tol: f64,
    map_pt: &impl Fn(f64) -> Option<Point2D>,
    current: &mut Vec<Point2D>,
    out: &mut Vec<Vec<Point2D>>,
) {
    if depth >= 7 || (tb - ta).abs() <= 1e-12 * ta.abs().max(tb.abs()).max(1.0) {
        current.push(pb);
        return;
    }
    let tm = 0.5 * (ta + tb);
    let Some(pm) = map_pt(tm) else {
        // Narrow hole discovered at midpoint: bisect both edges and split polyline.
        let (mut l_in, mut lp, mut l_out) = (ta, pa, tm);
        for _ in 0..10 {
            let m = 0.5 * (l_in + l_out);
            if let Some(p) = map_pt(m) {
                l_in = m;
                lp = p;
            } else {
                l_out = m;
            }
        }
        if current
            .last()
            .is_none_or(|prev| (prev.x - lp.x).hypot(prev.y - lp.y) > 1e-6)
        {
            current.push(lp);
        }
        if current.len() >= 2 {
            out.push(std::mem::take(current));
        } else {
            current.clear();
        }
        let (mut r_out, mut r_in, mut rp) = (tm, tb, pb);
        for _ in 0..10 {
            let m = 0.5 * (r_out + r_in);
            if let Some(p) = map_pt(m) {
                r_in = m;
                rp = p;
            } else {
                r_out = m;
            }
        }
        current.push(rp);
        if (rp.x - pb.x).hypot(rp.y - pb.y) > 1e-6 {
            current.push(pb);
        }
        return;
    };
    let mx = 0.5 * (pa.x + pb.x);
    let my = 0.5 * (pa.y + pb.y);
    if (pm.x - mx).hypot(pm.y - my) <= tol {
        current.push(pb);
    } else {
        subdivide_curve_segment(ta, pa, tm, pm, depth + 1, tol, map_pt, current, out);
        subdivide_curve_segment(tm, pm, tb, pb, depth + 1, tol, map_pt, current, out);
    }
}

/// Adaptively sample a parametric curve over `[t0, t1]`, splitting cleanly across invalid
/// domain holes / non-finite gaps (with bisection boundary refinement) so visible curves
/// never bridge chords across holes or breaks.
pub(crate) fn sample_curve_split(
    t0: f64,
    t1: f64,
    map_pt: impl Fn(f64) -> Option<Point2D>,
    err_tol_px: f64,
) -> Vec<Vec<Point2D>> {
    if !t0.is_finite() || !t1.is_finite() || t0 >= t1 {
        return Vec::new();
    }
    let base_steps = 64_usize;
    let mut out: Vec<Vec<Point2D>> = Vec::new();
    let mut current: Vec<Point2D> = Vec::new();

    let refine_edge = |mut t_in: f64, mut p_in: Point2D, mut t_out: f64| -> (f64, Point2D) {
        for _ in 0..12 {
            let tm = 0.5 * (t_in + t_out);
            if let Some(pm) = map_pt(tm) {
                t_in = tm;
                p_in = pm;
            } else {
                t_out = tm;
            }
        }
        (t_in, p_in)
    };

    let mut prev_t = t0;
    let mut prev_p = map_pt(t0);
    if let Some(p) = prev_p {
        current.push(p);
    }
    for k in 1..=base_steps {
        #[expect(clippy::cast_precision_loss, reason = "fixed 64-step initial grid")]
        let t = if k == base_steps {
            t1
        } else {
            t0 + (k as f64 / base_steps as f64) * (t1 - t0)
        };
        let curr_p = map_pt(t);
        match (prev_p, curr_p) {
            (Some(pa), Some(pb)) => {
                subdivide_curve_segment(
                    prev_t,
                    pa,
                    t,
                    pb,
                    0,
                    err_tol_px,
                    &map_pt,
                    &mut current,
                    &mut out,
                );
            }
            (Some(pa), None) => {
                let (te, pe) = refine_edge(prev_t, pa, t);
                if te > prev_t {
                    subdivide_curve_segment(
                        prev_t,
                        pa,
                        te,
                        pe,
                        0,
                        err_tol_px,
                        &map_pt,
                        &mut current,
                        &mut out,
                    );
                }
                if current.len() >= 2 {
                    out.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
            }
            (None, Some(pb)) => {
                let (ts, ps) = refine_edge(t, pb, prev_t);
                current.clear();
                current.push(ps);
                if t > ts {
                    subdivide_curve_segment(
                        ts,
                        ps,
                        t,
                        pb,
                        0,
                        err_tol_px,
                        &map_pt,
                        &mut current,
                        &mut out,
                    );
                }
            }
            (None, None) => {}
        }
        prev_t = t;
        prev_p = curr_p;
    }
    if current.len() >= 2 {
        out.push(current);
    }
    out
}

/// Choose a finite value in `range` outside any open break interval for perpendicular reference.
pub(crate) fn safe_axis_reference(
    range: (f64, f64),
    breaks: &[crate::coordinates::AxisInterval],
) -> f64 {
    let mid = f64::midpoint(range.0, range.1);
    if !breaks.iter().any(|b| b.contains_open(range.0)) {
        return range.0;
    }
    if !breaks.iter().any(|b| b.contains_open(mid)) {
        return mid;
    }
    if !breaks.iter().any(|b| b.contains_open(range.1)) {
        return range.1;
    }
    if let Some((s0, s1)) = FloatingAxis::sample_varying_segments(range, breaks)
        .into_iter()
        .next()
    {
        return f64::midpoint(s0, s1);
    }
    range.0
}

type StyledPolygon = (Vec<Point2D>, FillStyle);
type ClippedGuideBatch = (FrozenPath, Vec<StyledPolygon>);

#[derive(Debug)]
pub(crate) struct CoordinateExtrasSnapshot {
    panel_clip: PixelRect,
    host_domain_clip: Option<FrozenPath>,
    grid_lines: Vec<StyledPolyline>,
    overlay_grid_batches: Vec<OverlayGridBatch>,
    clipped_lines: Vec<StyledPolyline>,
    unclipped_lines: Vec<StyledPolyline>,
    unclipped_polygons: Vec<(Vec<Point2D>, FillStyle)>,
    clipped_guide_polygons: Vec<ClippedGuideBatch>,
    unclipped_gradients: Vec<(PixelRect, Point2D, Point2D, Arc<Vec<GradientStop>>)>,
    unclipped_points: Vec<(Point2D, PointStyle)>,
    texts: Vec<PlacedText>,
    numeric: Vec<Arc<FormattedSet>>,
    // Slots point into the actual text vector, which is clamped in place
    // after planning. Axis and scale slots are bound before appending each text.
    text_slots: Vec<(usize, LayoutTextSlot)>,
    hidden_slots: Vec<(LayoutTextSlot, f64)>,
    context_owners: std::collections::BTreeMap<usize, u32>,
    secondary_axes: Vec<crate::elements::projection::CapturedSecondaryAxis>,
}

impl CoordinateExtrasSnapshot {
    fn bind_text(&mut self, slot: LayoutTextSlot) -> Result<()> {
        crate::render::backend::reserve_text_records(&mut self.text_slots, 1)?;
        self.text_slots.push((self.texts.len(), slot));
        Ok(())
    }

    fn hide_text(&mut self, slot: LayoutTextSlot, size: f64) -> Result<()> {
        crate::render::backend::reserve_text_records(&mut self.hidden_slots, 1)?;
        self.hidden_slots.push((slot, size));
        Ok(())
    }

    fn push_guide_text(&mut self, slot: LayoutTextSlot, text: PlacedText) -> Result<()> {
        crate::render::backend::reserve_text_records(&mut self.texts, 1)?;
        self.bind_text(slot)?;
        self.texts.push(text);
        Ok(())
    }

    fn bind_axis_text(&mut self, axis: &AxisRef, role: AxisText) -> Result<()> {
        self.bind_text(LayoutTextSlot::Axis(axis.clone(), role))
    }

    fn hide_axis_text(&mut self, axis: &AxisRef, role: AxisText, size: f64) -> Result<()> {
        self.hide_text(LayoutTextSlot::Axis(axis.clone(), role), size)
    }

    fn retain_set(&mut self, set: Arc<FormattedSet>) -> Result<()> {
        crate::data::source::reserve_source(&mut self.numeric, 1)?;
        self.numeric.push(set);
        Ok(())
    }

    // Retain the complete selected source even when breaks exclude a tick
    // or its explanation is hidden. The visible stack borrows just the Text.
    fn axis_explanation<'a>(
        &mut self,
        set: Option<&'a Arc<FormattedSet>>,
        axis: Option<&AxisRef>,
        role: AxisText,
        theme: &ResolvedTheme,
        time: bool,
    ) -> Result<Option<&'a crate::Text>> {
        let Some(set) = set else { return Ok(None) };
        self.retain_set(set.clone())?;
        let visible = titles::visible(set.explanation.as_ref());
        if let (None, Some(text), Some(axis)) = (visible, &set.explanation, axis) {
            let size = text
                .appearance(&titles::role(theme, time)?)
                .theme
                .get_font_size();
            self.hide_axis_text(axis, role, size)?;
        }
        Ok(visible)
    }

    pub(crate) fn observe_numeric(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<()> {
        round.observe_count(self.numeric.len())?;
        for set in &self.numeric {
            set.observe_feedback(round)?;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "collects all optional coordinate/secondary/channel decorations in one deterministic pass"
    )]
    pub(crate) fn measure(
        source: &PlotDescription,
        registered: &PlotRegistration<'_>,
        result: &mut crate::spec::PlotRenderResult,
        dimensions: crate::orchestrator::assignment::PlotMeasureDimensions,
        body: PixelRect,
        root_box: PixelRect,
        theme: &ResolvedTheme,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        binding: NumericBinding<'_>,
        shared_secondary: &std::collections::HashMap<
            AxisRef,
            crate::orchestrator::assignment::SharedSecondaryRange,
        >,
        original_facet: Option<&FacetCell>,
        panel_path: &PanelPath,
        geometry: &mut GeometrySnapshot,
    ) -> std::result::Result<Option<Self>, fit::PlanError> {
        let request = &request.with_text_projection(registered, &result.layout, dimensions);
        let projection = &result.layout.projection;
        let coords = source.coordinates_spec();
        let has_coords = !coords.is_cartesian();
        let has_grids = !source.coordinate_grids_spec().is_empty();
        let has_floating = !source.floating_axes_spec().is_empty();
        let has_secondary = !source.secondary_axes_spec().is_empty();
        let has_guides = !channel_blocks(registered).is_empty();
        if !has_coords && !has_grids && !has_floating && !has_secondary && !has_guides {
            return Ok(None);
        }

        let root_height = root_box.height();
        let host_domain_clip = projected_host_clip(projection, root_height);

        let mut snap = Self {
            panel_clip: projection.panel_box(),
            host_domain_clip,
            grid_lines: Vec::new(),
            overlay_grid_batches: Vec::new(),
            clipped_lines: Vec::new(),
            unclipped_lines: Vec::new(),
            unclipped_polygons: Vec::new(),
            clipped_guide_polygons: Vec::new(),
            unclipped_gradients: Vec::new(),
            unclipped_points: Vec::new(),
            texts: Vec::new(),
            numeric: Vec::new(),
            text_slots: Vec::new(),
            hidden_slots: Vec::new(),
            context_owners: std::collections::BTreeMap::new(),
            secondary_axes: Vec::new(),
        };
        let secondary_count = source.secondary_axes_spec().len();
        if secondary_count > 0 {
            crate::data::source::reserve_source(&mut snap.secondary_axes, secondary_count)?;
        }

        let spine_color = Color::rgb(60, 60, 60);
        let grid_color = Color::rgba(140, 140, 140, 0.45)?;

        // 1. Host custom 2D coordinate isolines (under data) & domain boundary frame (above data).
        if has_coords {
            emit_host_coordinate_lines(
                source,
                coords,
                projection,
                grid_color,
                spine_color,
                &mut snap,
            );
        }

        // 2. Overlay readable coordinate grids (under data; output lies in host scientific plane).
        for grid in source.coordinate_grids_spec() {
            if !grid.visible {
                continue;
            }
            emit_overlay_grid(
                grid,
                projection,
                root_height,
                grid_color,
                spine_color,
                &mut snap,
            );
        }

        let mut extra = crate::layout::canvas::EdgeSpaceRequirements::default();
        let mut reserve = |texts: &[PlacedText]| -> Result<()> {
            for text in texts {
                let ink = crate::layout::text::placement::footprint(text.placement, &text.plan)?;
                extra.left = extra.left.max(body.x0 - ink.x0);
                extra.right = extra.right.max(ink.x1 - body.x1);
                extra.bottom = extra.bottom.max(body.y0 - ink.y0);
                extra.top = extra.top.max(ink.y1 - body.y1);
            }
            Ok(())
        };
        let safe_root = PixelRect::new(
            root_box.x0 + 1.0,
            (root_box.x1 - 1.0).max(root_box.x0 + 1.0),
            root_box.y0 + 1.0,
            (root_box.y1 - 1.0).max(root_box.y0 + 1.0),
        );
        // 3. Floating curved axes (host Coordinates or named CoordinateGrid).
        // Validate even when hidden so invalid grid references or ticks never silently pass.
        for (index, floating) in source.floating_axes_spec().iter().enumerate() {
            let eff = source.effective_floating_axis(floating, original_facet, panel_path);
            if let Some(name) = &eff.name {
                snap.retain_hidden_title(&AxisRef::floating(name), &eff.options, theme, false)?;
            }
            let start = snap.texts.len();
            let title_start = emit_floating_axis(
                source,
                &eff,
                projection,
                theme,
                request,
                &scope.child(crate::layout::AddressRole::OtherOverlay, index)?,
                binding,
                original_facet,
                panel_path,
                spine_color,
                &mut snap,
            )?;
            for tick in &mut snap.texts[start..title_start] {
                clamp_placed_text(tick, safe_root);
            }
            reserve(&snap.texts[title_start..])?;
        }

        // 4. Secondary axes (Converted and Independent) stacked cleanly per physical edge.
        // Separate declaration index (AxisRef identity) from visible stack slot (gutter offset),
        // and validate hidden axes before skipping rendering.
        let mut decl_counts = [0_usize; 4];
        let mut offsets = [0.0_f64; 4];
        let primary = result
            .axes
            .as_ref()
            .map(crate::layout::AxisSystemPlan::requirements)
            .unwrap_or_default();
        for sec in source.secondary_axes_spec() {
            let (slot, owner) = titles::side_slot(sec.side());
            let axis_index = decl_counts[slot];
            decl_counts[slot] += 1;
            let eff_sec =
                source.effective_secondary_axis_cow(sec, axis_index, original_facet, panel_path)?;
            let start = snap.texts.len();
            let opts = eff_sec.get_options();
            let generated_time = titles::generated_time(registered, eff_sec.as_ref(), axis_index);
            snap.retain_hidden_title(
                &AxisRef::secondary(sec.side(), axis_index),
                opts,
                theme,
                generated_time,
            )?;
            if opts.visible {
                let primary_extent = match sec.side() {
                    AxisSide::Left => primary.left,
                    AxisSide::Bottom => primary.bottom,
                    _ => 0.,
                };
                offsets[slot] = offsets[slot].max(primary_extent - SECONDARY_AXIS_STRIDE_PX);
            }
            let stride = emit_secondary_axis(
                source,
                registered,
                eff_sec.as_ref(),
                axis_index,
                offsets[slot],
                generated_time,
                projection,
                theme,
                request,
                &scope.child(owner, decl_counts[slot])?,
                binding,
                shared_secondary,
                original_facet,
                panel_path,
                spine_color,
                &mut snap,
            )?;
            offsets[slot] += stride;
            reserve(&snap.texts[start..])?;
        }
        // 5. Channel guides (host Primary + visible matching Scientific & Authored overlays),
        // offset only by *visible* right axes and wrapped across columns when vertical space is tight.
        let first_guide = snap.texts.len();
        if has_guides {
            let cursor = emit_channel_guides(
                source,
                registered,
                original_facet,
                panel_path,
                offsets[1],
                projection,
                root_box,
                theme,
                request,
                scope,
                binding,
                &mut snap,
            )?;
            reserve(&snap.texts[first_guide..])?;
            // A taller block can move its marks below the original band
            // or move subsequent blocks into another column.
            if cursor.placed_in_col {
                extra.bottom = extra
                    .bottom
                    .max(body.y0 - cursor.lowest.min(cursor.cursor_y));
                extra.right = extra
                    .right
                    .max(cursor.origin_x + cursor.col_width - CHANNEL_GUIDE_INSET - body.x1);
            }
        }
        if let Some(axes) = &mut result.axes {
            axes.reserve_edge_space(extra);
        } else if let Some(gutters) = &mut result.grid_axis_gutters {
            for (gutter, value) in
                gutters
                    .iter_mut()
                    .zip([extra.left, extra.right, extra.bottom, extra.top])
            {
                *gutter = gutter.max(value);
            }
        }

        // Register all frozen geometry into GeometrySnapshot.
        let clip_rect = crate::render::backend::validate_clip_region(snap.panel_clip)?.panel();
        for (pts, style) in &snap.grid_lines {
            if pts.len() >= 2 {
                geometry.line(pts, style, Some(clip_rect))?;
            }
        }
        for (_, lines) in &snap.overlay_grid_batches {
            for (pts, style) in lines {
                if pts.len() >= 2 {
                    geometry.line(pts, style, Some(clip_rect))?;
                }
            }
        }
        for (pts, style) in &snap.clipped_lines {
            if pts.len() >= 2 {
                geometry.line(pts, style, Some(clip_rect))?;
            }
        }
        for (pts, style) in &snap.unclipped_lines {
            if pts.len() >= 2 {
                geometry.line(pts, style, Some(root_box))?;
            }
        }
        for (pts, style) in &snap.unclipped_polygons {
            if pts.len() >= 3 {
                geometry.polygon(pts, style, Some(root_box))?;
            }
        }
        for (_, polys) in &snap.clipped_guide_polygons {
            for (pts, style) in polys {
                if pts.len() >= 3 {
                    geometry.polygon(pts, style, Some(root_box))?;
                }
            }
        }
        for (bounds, start, end, stops) in &snap.unclipped_gradients {
            geometry.linear_gradient(*bounds, *start, *end, stops, Some(root_box))?;
        }
        for (pt, style) in &snap.unclipped_points {
            geometry.scatter(&[*pt], style, root_box)?;
        }
        for txt in &snap.texts {
            geometry.text(txt.placement, &txt.plan, Some(root_box))?;
        }
        if !snap.secondary_axes.is_empty() {
            result.secondary_axes = Some(crate::data::source::source_arc(std::mem::take(
                &mut snap.secondary_axes,
            ))?);
        }
        Ok(Some(snap))
    }

    /// Projected host domain clip (`FillRule::EvenOdd`), when `frame == Domain`.
    #[must_use]
    pub(crate) fn host_domain_clip(&self) -> Option<&FrozenPath> {
        self.host_domain_clip.as_ref()
    }

    /// Whether there are coordinate gridlines to draw beneath primary data marks.
    #[must_use]
    pub(crate) fn has_grids(&self) -> bool {
        !self.grid_lines.is_empty()
            || self
                .overlay_grid_batches
                .iter()
                .any(|(_, lines)| !lines.is_empty())
    }

    /// Draw host and overlay coordinate gridlines underneath data marks.
    pub(crate) fn draw_grids(&self, backend: &mut dyn Backend) -> Result<()> {
        if !self.has_grids() {
            return Ok(());
        }
        with_clip(backend, self.panel_clip, |backend| {
            if !self.grid_lines.is_empty() {
                if let Some(d) = &self.host_domain_clip {
                    backend.begin_path_clip(d, crate::style::FillRule::EvenOdd)?;
                    let res: Result<()> = (|| {
                        for (pts, style) in &self.grid_lines {
                            if pts.len() >= 2 {
                                backend.draw_line(pts, style)?;
                            }
                        }
                        Ok(())
                    })();
                    let end = backend.end_clip();
                    res?;
                    end?;
                } else {
                    for (pts, style) in &self.grid_lines {
                        if pts.len() >= 2 {
                            backend.draw_line(pts, style)?;
                        }
                    }
                }
            }
            for (clip_d, lines) in &self.overlay_grid_batches {
                if lines.is_empty() {
                    continue;
                }
                if let Some(d) = clip_d {
                    backend.begin_path_clip(d, crate::style::FillRule::EvenOdd)?;
                    let res: Result<()> = (|| {
                        for (pts, style) in lines {
                            if pts.len() >= 2 {
                                backend.draw_line(pts, style)?;
                            }
                        }
                        Ok(())
                    })();
                    let end = backend.end_clip();
                    res?;
                    end?;
                } else {
                    for (pts, style) in lines {
                        if pts.len() >= 2 {
                            backend.draw_line(pts, style)?;
                        }
                    }
                }
            }
            Ok(())
        })
    }

    /// Draw domain frames, floating axes, secondary axes, and channel guides above data marks.
    pub(crate) fn draw_decorations(&self, backend: &mut dyn Backend) -> Result<()> {
        if !self.clipped_lines.is_empty() {
            with_clip(backend, self.panel_clip, |backend| {
                if let Some(d) = &self.host_domain_clip {
                    backend.begin_path_clip(d, crate::style::FillRule::EvenOdd)?;
                    let res: Result<()> = (|| {
                        for (pts, style) in &self.clipped_lines {
                            if pts.len() >= 2 {
                                backend.draw_line(pts, style)?;
                            }
                        }
                        Ok(())
                    })();
                    let end = backend.end_clip();
                    res?;
                    end?;
                } else {
                    for (pts, style) in &self.clipped_lines {
                        if pts.len() >= 2 {
                            backend.draw_line(pts, style)?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        for (pts, style) in &self.unclipped_polygons {
            if pts.len() >= 3 {
                backend.draw_polygon(pts, style)?;
            }
        }
        for (clip_d, polys) in &self.clipped_guide_polygons {
            if polys.is_empty() {
                continue;
            }
            backend.begin_path_clip(clip_d, crate::style::FillRule::NonZero)?;
            let res: Result<()> = (|| {
                for (pts, style) in polys {
                    if pts.len() >= 3 {
                        backend.draw_polygon(pts, style)?;
                    }
                }
                Ok(())
            })();
            let end = backend.end_clip();
            res?;
            end?;
        }
        for (bounds, start, end, stops) in &self.unclipped_gradients {
            backend.draw_linear_gradient(*bounds, *start, *end, stops)?;
        }
        for (pts, style) in &self.unclipped_lines {
            if pts.len() >= 2 {
                backend.draw_line(pts, style)?;
            }
        }
        for (pt, style) in &self.unclipped_points {
            backend.draw_scatter(&[*pt], style)?;
        }
        for (slot, size) in &self.hidden_slots {
            backend.hidden_layout_text(slot.clone(), *size)?;
        }
        let mut slots = self.text_slots.iter().peekable();
        for (index, txt) in self.texts.iter().enumerate() {
            if let Some((_, slot)) = slots.next_if(|(at, _)| *at == index) {
                if let Some(&owner) = self.context_owners.get(&index) {
                    crate::elements::picking::draw_axis_text(
                        backend,
                        Some(owner),
                        slot.clone(),
                        &txt.plan,
                        txt.placement,
                    )?;
                } else {
                    backend.draw_layout_text(slot.clone(), txt.placement, &txt.plan)?;
                }
            } else {
                txt.draw(backend)?;
            }
        }
        Ok(())
    }
}

fn clamp_placed_text(placed: &mut PlacedText, bounds: PixelRect) {
    let (raw_w, raw_h) = placed.plan.occupied_size();
    let rotated_quarter = (placed.placement.rotation.abs() - 90.0).abs() < 1e-3;
    let (w, h) = if rotated_quarter {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
    let (min_x, max_x) = match (rotated_quarter, placed.placement.anchor) {
        (true, _) | (false, TextAnchor::Middle) => (bounds.x0 + w * 0.5, bounds.x1 - w * 0.5),
        (false, TextAnchor::Start) => (bounds.x0, bounds.x1 - w),
        (false, TextAnchor::End) => (bounds.x0 + w, bounds.x1),
    };
    if min_x <= max_x {
        placed.placement.position.x = placed.placement.position.x.clamp(min_x, max_x);
    } else {
        placed.placement.position.x = f64::midpoint(bounds.x0, bounds.x1);
    }
    let min_y = bounds.y0 + h * 0.5;
    let max_y = bounds.y1 - h * 0.5;
    if min_y <= max_y {
        placed.placement.position.y = placed.placement.position.y.clamp(min_y, max_y);
    } else {
        placed.placement.position.y = f64::midpoint(bounds.y0, bounds.y1);
    }
}

fn solid_line(color: Color, width: f32) -> LineStyle {
    LineStyle {
        color,
        width,
        pattern: LinePattern::Solid,
    }
}

const SECONDARY_MAJOR_SCALE: f64 = 0.78;
const SECONDARY_MINOR_SCALE: f64 = 0.72;

/// An attached ruler uses the source axis's effective text roles. Generated
/// time labels use the full tick role; exact and numeric labels use the
/// compact secondary role. Neither inherits the primary tick layout.
pub(crate) fn secondary_rail_theme(
    supplier: &PlotRegistration<'_>,
    secondary: &crate::coordinates::SecondaryAxis,
    index: usize,
) -> Result<ResolvedTheme> {
    let theme = &supplier.appearance;
    let time = titles::generated_time(supplier, secondary, index);
    let mut local = theme.clone();
    local.typography.axes.axis_title = titles::role(theme, time)?;
    if !time {
        local.typography.axes.tick_label = label_style(theme, SECONDARY_MAJOR_SCALE)?;
    }
    local.text_layouts.ticks = [None, None];
    Ok(local)
}

pub(crate) fn secondary_minor_size(major_size: f64) -> f64 {
    (major_size * SECONDARY_MINOR_SCALE / SECONDARY_MAJOR_SCALE).max(6.)
}

fn label_style(theme: &ResolvedTheme, scale_factor: f64) -> Result<crate::theme::TextTheme> {
    let mut style = theme.typography.axes.tick_label.try_copy()?;
    style.font_size = (style.font_size * scale_factor).max(6.0);
    Ok(style)
}

#[expect(
    clippy::too_many_arguments,
    reason = "places a single measured text label at explicit position, anchor, scale, and rotation"
)]
fn plan_label(
    request: &TextRequestContext<'_, '_>,
    theme: &ResolvedTheme,
    scope: &fit::FitScope,
    text: &str,
    scale_factor: f64,
    pos: Point2D,
    anchor: TextAnchor,
    rotation: f64,
) -> std::result::Result<Option<PlacedText>, fit::PlanError> {
    if text.is_empty() {
        return Ok(None);
    }
    let style = label_style(theme, scale_factor)?;
    let align = match anchor {
        TextAnchor::Start => crate::text::TextAlignment::Start,
        TextAnchor::Middle => crate::text::TextAlignment::Center,
        TextAnchor::End => crate::text::TextAlignment::End,
    };
    let plan = fit::measured(fit::text(
        request,
        text,
        &style,
        240.0,
        align.into(),
        "coordinate axis label",
        scope,
    ))?;
    Ok(Some(PlacedText {
        plan,
        placement: PlannedTextPlacement::middle(pos, anchor, rotation),
    }))
}

fn emit_host_coordinate_lines(
    _source: &PlotDescription,
    coords: &Coordinates,
    projection: &Projection,
    grid_color: Color,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) {
    let x_scale = projection.x_scale();
    let y_scale = projection.y_scale();
    let x_breaks = projection.x_breaks();
    let y_breaks = projection.y_breaks();
    // Convert raw open breaks into scaled source (u, v) space matching `coords.domain()`.
    let u_breaks: Vec<crate::coordinates::AxisInterval> = x_breaks
        .iter()
        .filter_map(|b| {
            let lo = x_scale.forward(b.lower()).ok()?;
            let hi = x_scale.forward(b.upper()).ok()?;
            crate::coordinates::AxisInterval::open(lo, hi).ok()
        })
        .collect();
    let v_breaks: Vec<crate::coordinates::AxisInterval> = y_breaks
        .iter()
        .filter_map(|b| {
            let lo = y_scale.forward(b.lower()).ok()?;
            let hi = y_scale.forward(b.upper()).ok()?;
            crate::coordinates::AxisInterval::open(lo, hi).ok()
        })
        .collect();
    let fallback_u = x_scale
        .validate_range(projection.x_range(), "x-axis")
        .unwrap_or_else(|_| projection.x_range());
    let fallback_v = y_scale
        .validate_range(projection.y_range(), "y-axis")
        .unwrap_or_else(|_| projection.y_range());
    let ((u0, u1), (v0, v1)) = coords.domain().map_or(
        (fallback_u, fallback_v),
        crate::coordinates::Domain2D::bounds,
    );
    let map_scaled = |u: f64, v: f64| -> Option<Point2D> {
        if u_breaks.iter().any(|b| b.contains_open(u))
            || v_breaks.iter().any(|b| b.contains_open(v))
        {
            return None;
        }
        if coords.domain().is_some_and(|d| !d.contains([u, v])) {
            return None;
        }
        let [cx, cy] = coords.forward([u, v]).ok()?;
        let (px, py) = projection.project_plane_point(cx, cy)?;
        (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
    };
    let grid_style = solid_line(grid_color, 0.75);
    for i in 0..=4_usize {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small fixed 4-step isoline loop"
        )]
        let t = i as f64 / 4.0;
        let u = u0 + t * (u1 - u0);
        if !u_breaks.iter().any(|b| b.contains_open(u)) {
            for (s0, s1) in FloatingAxis::sample_varying_segments((v0, v1), &v_breaks) {
                for pts in sample_curve_split(s0, s1, |v| map_scaled(u, v), 0.25) {
                    snap.grid_lines.push((pts, grid_style.clone()));
                }
            }
        }
        let v = v0 + t * (v1 - v0);
        if !v_breaks.iter().any(|b| b.contains_open(v)) {
            for (s0, s1) in FloatingAxis::sample_varying_segments((u0, u1), &u_breaks) {
                for pts in sample_curve_split(s0, s1, |uu| map_scaled(uu, v), 0.25) {
                    snap.grid_lines.push((pts, grid_style.clone()));
                }
            }
        }
    }
    if coords.get_frame() == CoordinateFrame::Domain {
        if let Some(dom) = coords.domain() {
            let border = solid_line(spine_color, 1.2);
            for ring in dom.boundary_loops() {
                for seg in ring.windows(2) {
                    let [a0, a1] = seg[0];
                    let [b0, b1] = seg[1];
                    for pts in sample_curve_split(
                        0.0,
                        1.0,
                        |f| {
                            let u = a0 + f * (b0 - a0);
                            let v = a1 + f * (b1 - a1);
                            let [cx, cy] = coords.forward([u, v]).ok()?;
                            let (px, py) = projection.project_plane_point(cx, cy)?;
                            (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
                        },
                        0.25,
                    ) {
                        snap.unclipped_lines.push((pts, border.clone()));
                    }
                }
            }
        }
    }
}

fn emit_overlay_grid(
    grid: &CoordinateGrid,
    projection: &Projection,
    root_height: f64,
    default_color: Color,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) {
    let ((u0, u1), (v0, v1)) = grid.coordinates.domain().map_or(
        (projection.x_range(), projection.y_range()),
        crate::coordinates::Domain2D::bounds,
    );
    let style = solid_line(
        grid.color.unwrap_or(default_color),
        grid.width.unwrap_or(0.8),
    );
    let map_uv = |uv: [f64; 2]| -> Option<Point2D> {
        if grid.coordinates.domain().is_some_and(|d| !d.contains(uv)) {
            return None;
        }
        let [hx, hy] = grid.coordinates.forward(uv).ok()?;
        let (px, py) = projection.project(hx, hy);
        (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
    };
    let mut lines: Vec<(Vec<Point2D>, LineStyle)> = Vec::new();
    let nu = grid.u_count.max(2);
    let nv = grid.v_count.max(2);
    for iu in 0..nu {
        #[expect(clippy::cast_precision_loss, reason = "small isoline count")]
        let u = u0 + (iu as f64 / (nu - 1) as f64) * (u1 - u0);
        for pts in sample_curve_split(v0, v1, |v| map_uv([u, v]), 0.25) {
            lines.push((pts, style.clone()));
        }
    }
    for iv in 0..nv {
        #[expect(clippy::cast_precision_loss, reason = "small isoline count")]
        let v = v0 + (iv as f64 / (nv - 1) as f64) * (v1 - v0);
        for pts in sample_curve_split(u0, u1, |u| map_uv([u, v]), 0.25) {
            lines.push((pts, style.clone()));
        }
    }
    let clip_d = if grid.frame == CoordinateFrame::Domain {
        if let Some(dom) = grid.coordinates.domain() {
            let border = solid_line(
                grid.color.unwrap_or(spine_color),
                (grid.width.unwrap_or(0.8) * 1.25).max(1.0),
            );
            for ring in dom.boundary_loops() {
                for seg in ring.windows(2) {
                    let [a0, a1] = seg[0];
                    let [b0, b1] = seg[1];
                    for pts in sample_curve_split(
                        0.0,
                        1.0,
                        |f| map_uv([a0 + f * (b0 - a0), a1 + f * (b1 - a1)]),
                        0.25,
                    ) {
                        snap.clipped_lines.push((pts, border.clone()));
                    }
                }
            }
            projected_rings(dom, map_uv, root_height)
        } else {
            None
        }
    } else {
        None
    };
    snap.overlay_grid_batches.push((clip_d, lines));
}

/// Detached formatted sets already retain their original operands.
/// Only a separately filtered lattice needs its own copy.
fn frozen_numeric_ticks(
    operands: Vec<crate::numeric::operand::Operand>,
    indices: Vec<usize>,
    formatted: Option<&FormattedSet>,
) -> (Option<UnlabelledOperands>, Option<Vec<usize>>) {
    let slots = indices
        .iter()
        .enumerate()
        .any(|(i, &slot)| slot != i)
        .then_some(indices);
    if operands.is_empty() || formatted.is_some_and(|set| set.members == operands) {
        return (None, slots);
    }
    (
        Some(UnlabelledOperands {
            operands,
            source_indices: slots,
        }),
        None,
    )
}

// Filtered display positions and labels, plus their complete numeric source and slots.
type MajorTicks = (Vec<f64>, Vec<String>, Option<Arc<FormattedSet>>);

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "runs the unified TickGeneration + NumericFormat program for secondary and floating axes"
)]
fn generate_major_ticks_for_axis(
    axis_ref: &AxisRef,
    role: NumericRole,
    range: (f64, f64),
    scale: &AxisScale,
    generation: &crate::coordinates::TickGeneration,
    format: Option<&crate::NumericFormat>,
    breaks: &[crate::coordinates::AxisInterval],
    provenance: RangeProvenance,
    span_px: f64,
    horizontal: bool,
    capture_metadata: bool,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
) -> Result<GeneratedSecondaryTicks> {
    let span = span_px.max(40.0);
    let layout_side = if horizontal {
        crate::layout::AxisSide::Bottom
    } else {
        crate::layout::AxisSide::Left
    };
    let use_log10_plan = scale.is_log10() && range.0 > 0.0 && range.1 > 0.0;
    let use_plan = scale.is_linear()
        || use_log10_plan
        || generation.position_function().is_some()
        || generation.interval_parameters().is_some()
        || generation.multiplicative_parameters().is_some()
        || generation.exact_parameters().is_some();
    if use_plan {
        use crate::layout::panel::TickCoordinates;
        let (plan_range, is_log, raw_opt) = if use_log10_plan {
            (
                (
                    crate::numeric::log10(range.0)?,
                    crate::numeric::log10(range.1)?,
                ),
                true,
                Some(range),
            )
        } else {
            (range, false, Some(range))
        };
        let dummy_box = if horizontal {
            (0.0, span, 0.0, 100.0)
        } else {
            (0.0, 100.0, 0.0, span)
        };
        let dummy_proj = if horizontal {
            Projection::new(plan_range, (0.0, 1.0), dummy_box)
        } else {
            Projection::new((0.0, 1.0), plan_range, dummy_box)
        };
        let mut tick_request = AxisRequest::for_axis(
            binding,
            axis_ref.clone(),
            format,
            generation,
            crate::numeric::context::DomainInfo::axis(
                plan_range,
                scale.clone(),
                provenance,
                raw_opt,
            ),
            crate::numeric::source::AxisNumericPhase::Actual {
                parallel_span: span.max(1.),
            },
        );
        let explanation_role = titles::role(request, false)?;
        tick_request.explanation_role = Some(&explanation_role);
        let mut scaled_appearance = request.theme.clone();
        scaled_appearance.typography.axes.tick_label.font_size =
            (scaled_appearance.typography.axes.tick_label.font_size * SECONDARY_MAJOR_SCALE)
                .max(6.0);
        let scaled_request = TextRequestContext {
            theme: &scaled_appearance,
            ..*request
        };
        let format_arg =
            (format.is_some() || generation.position_function().is_some()).then_some(&tick_request);
        match crate::layout::NumericTickPlan::measure_selected_source(
            plan_range,
            generation.clone(),
            if is_log {
                TickCoordinates::Exponents { raw: raw_opt }
            } else {
                TickCoordinates::Data
            },
            &dummy_proj,
            layout_side,
            &scaled_request,
            format_arg,
            scope,
            None,
        ) {
            Ok(plan) => {
                let mut pos = Vec::with_capacity(plan.ticks.len());
                let mut labs = Vec::with_capacity(plan.ticks.len());
                let mut operands = Vec::new();
                let mut indices = Vec::new();
                if capture_metadata {
                    crate::data::source::reserve_source(&mut operands, plan.ticks.len())?;
                    crate::data::source::reserve_source(&mut indices, plan.ticks.len())?;
                }
                let numeric = plan.numeric.clone();
                let source = plan.source;
                let declared_positions = generation.position_function().is_some();
                for (plan_index, tick) in plan.ticks.into_iter().enumerate() {
                    let raw_pos = if is_log {
                        10.0_f64.powf(tick.position).clamp(range.0, range.1)
                    } else {
                        tick.position
                    };
                    if !breaks.iter().any(|b| b.contains_open(raw_pos)) {
                        let kept_index = pos.len();
                        pos.push(raw_pos);
                        labs.push(crate::data::source::copy_source_string(
                            tick.label.required_source("generated tick")?,
                        )?);
                        if capture_metadata {
                            let operand = numeric
                                .as_ref()
                                .and_then(|set| set.members.get(plan_index).cloned())
                                .unwrap_or_else(|| {
                                    crate::numeric::operand::Operand::number(raw_pos, is_log)
                                });
                            let index = if declared_positions {
                                numeric.as_ref().map_or(kept_index, |set| {
                                    set.tick_source_index(plan_index, kept_index)
                                })
                            } else {
                                kept_index
                            };
                            operands.push(operand);
                            indices.push(index);
                        }
                    }
                }
                return Ok(GeneratedSecondaryTicks {
                    positions: pos,
                    labels: labs,
                    numeric,
                    operands,
                    source_indices: indices,
                    source,
                });
            }
            Err(crate::layout::fit::PlanError::Fatal(err)) => return Err(err),
            Err(_) => {
                // Tight span: fall through only for automatic generation; non-automatic fails cleanly.
                if !generation.is_automatic()
                    && generation.target_count().is_none()
                    && generation.get_maximum_count().is_none()
                {
                    return Err(Error::Render(
                        format!("axis {axis_ref:?} ticks did not fit within {span:.1} px").into(),
                    ));
                }
            }
        }
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded positive tick hint from CSS pixel span"
    )]
    let default_hint = ((span / 80.0).floor() as usize).clamp(2, 8);
    let max_ticks = generation
        .target_count()
        .or_else(|| generation.get_maximum_count())
        .unwrap_or(default_hint)
        .clamp(2, 10);
    let mut pos = scale.automatic_ticks(range, max_ticks)?;
    pos.retain(|&v| !breaks.iter().any(|b| b.contains_open(v)));
    if pos.is_empty() {
        pos.push(range.0);
        pos.push(range.1);
    }
    if let Some(fmt) = format {
        let set = format_axis_tick_set(
            binding,
            role,
            Some(axis_ref),
            DomainInfo::axis(range, scale.clone(), provenance, Some(range)),
            fmt,
            &pos,
            None,
            true,
        )?;
        set.admit_explanation(request, &titles::role(request, false)?)?;
        let labels = set.copy_labels()?;
        let operands = if capture_metadata {
            crate::data::source::collect_source(set.members.iter().cloned().map(Ok))?
        } else {
            Vec::new()
        };
        let source_indices = if capture_metadata {
            crate::data::source::collect_source(
                (0..pos.len()).map(|index| Ok(set.tick_source_index(index, index))),
            )?
        } else {
            Vec::new()
        };
        Ok(GeneratedSecondaryTicks {
            positions: pos,
            labels,
            numeric: Some(crate::data::source::source_arc(set)?),
            operands,
            source_indices,
            source: crate::layout::TickSource::EXACT,
        })
    } else {
        let labs = crate::numeric::profiles::format_automatic_values(&pos)?;
        let operands = if capture_metadata {
            crate::data::source::collect_source(
                pos.iter()
                    .map(|&v| Ok(crate::numeric::operand::Operand::number(v, false))),
            )?
        } else {
            Vec::new()
        };
        let source_indices = if capture_metadata {
            crate::data::source::collect_source((0..pos.len()).map(Ok))?
        } else {
            Vec::new()
        };
        Ok(GeneratedSecondaryTicks {
            positions: pos,
            labels: labs,
            numeric: None,
            operands,
            source_indices,
            source: crate::layout::TickSource::EXACT,
        })
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "projects a single floating isoline axis with full AxisOptions inheritance, minor ticks, breaks, normal ticks, and formatted labels"
)]
fn emit_floating_axis(
    source: &PlotDescription,
    floating: &FloatingAxis,
    projection: &Projection,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<usize, fit::PlanError> {
    let overlay_grid = if let Some(grid_name) = &floating.grid {
        Some(
            source
                .coordinate_grids_spec()
                .iter()
                .find(|g| g.name.as_deref() == Some(grid_name.as_str()))
                .ok_or_else(|| {
                    Error::Data(
                        format!("floating axis references unknown grid {grid_name:?}").into(),
                    )
                })?,
        )
    } else {
        None
    };
    let coords = overlay_grid.map_or_else(|| source.coordinates_spec(), |g| &g.coordinates);
    let fix_x = floating.fixed == AxisRef::X;
    let varying_side = usize::from(fix_x);
    let (host_spec, _, _, _) =
        source.effective_primary_axis_spec(varying_side, original_facet, panel_path);

    // Resolve effective options: inherit unset fields from the host varying axis when attached
    // to host coordinates (`DF16 §07`).
    let opts = &floating.options;
    let eff_scale = if opts.patch.scale || opts.scale.is_nonlinear() {
        opts.scale.clone()
    } else if overlay_grid.is_none() {
        host_spec.scale.clone()
    } else {
        AxisScale::Linear
    };
    eff_scale.validate()?;
    let eff_reversed = if opts.patch.reversed || opts.reversed {
        opts.reversed
    } else if overlay_grid.is_none() {
        host_spec.reversed
    } else {
        false
    };
    let eff_breaks: Vec<crate::coordinates::AxisInterval> =
        if opts.patch.breaks || !opts.breaks.is_empty() {
            crate::coordinates::scale::normalize_breaks(&opts.breaks, "floating axis")?
        } else if overlay_grid.is_none() {
            host_spec.breaks.clone()
        } else {
            Vec::new()
        };
    let eff_generation = if opts.patch.generation || !opts.generation.is_automatic() {
        opts.generation.clone()
    } else if overlay_grid.is_none() {
        host_spec.generation.clone()
    } else {
        crate::coordinates::TickGeneration::automatic()
    };
    let eff_format = if opts.patch.format_clear {
        None
    } else if opts.format.is_some() {
        opts.format.as_deref()
    } else if overlay_grid.is_none() {
        host_spec.format.as_deref()
    } else {
        None
    };
    let eff_minor =
        if opts.patch.minor_ticks || opts.minor_ticks != crate::coordinates::MinorTicks::none() {
            let mut m = opts.minor_ticks.clone();
            if m.format.is_none() && !opts.patch.minor_format_clear && overlay_grid.is_none() {
                m.format.clone_from(&host_spec.minor_ticks.format);
            }
            m
        } else if overlay_grid.is_none() {
            let mut m = host_spec.minor_ticks.clone();
            if opts.patch.minor_format_clear {
                m.format = None;
            } else if let Some(mf) = &opts.minor_ticks.format {
                m.format = Some(std::sync::Arc::clone(mf));
            }
            m
        } else {
            opts.minor_ticks.clone()
        };

    let ((u0, u1), (v0, v1)) = coords.domain().map_or(
        (projection.x_range(), projection.y_range()),
        crate::coordinates::Domain2D::bounds,
    );
    let default_extent = if fix_x { (v0, v1) } else { (u0, u1) };
    let extent = opts.window.or(floating.extent).unwrap_or(default_extent);
    if !extent.0.is_finite() || !extent.1.is_finite() || extent.0 >= extent.1 {
        return Err(Error::Data(
            format!(
                "floating axis extent must be finite with min < max; got ({}, {})",
                extent.0, extent.1
            )
            .into(),
        )
        .into());
    }
    let _ = eff_scale.validate_range(extent, "floating axis")?;
    let provenance = if opts.window.is_some() || floating.extent.is_some() {
        RangeProvenance::Configured
    } else {
        RangeProvenance::Automatic
    };
    let ctx_name = floating.name.as_deref().map_or_else(
        || "floating axis".to_owned(),
        |n| format!("floating axis {n:?}"),
    );
    if let Some(exact) = &opts.exact_ticks {
        crate::coordinates::secondary::validate_exact_numeric_ticks(exact, extent, &ctx_name)?;
    }

    // Hidden floating axes retain full validation above, but emit no geometry.
    if !opts.visible {
        return Ok(snap.texts.len());
    }

    let axis_ref = AxisRef::Floating(floating.name.clone().unwrap_or_else(|| {
        format!(
            "unnamed:{}:{}",
            if fix_x { "x" } else { "y" },
            floating.at.to_bits()
        )
    }));

    let map_pt = |raw_t: f64| -> Option<Point2D> {
        if eff_breaks.iter().any(|b| b.contains_open(raw_t)) {
            return None;
        }
        // Apply optional local reversal relative to the host varying direction when overridden.
        let t = if opts.patch.reversed && overlay_grid.is_some() && eff_reversed {
            extent.0 + (extent.1 - raw_t)
        } else {
            raw_t
        };
        let uv = if fix_x {
            [floating.at, t]
        } else {
            [t, floating.at]
        };
        if let Some(grid) = overlay_grid {
            if grid.coordinates.domain().is_some_and(|d| !d.contains(uv)) {
                return None;
            }
            let [hx, hy] = grid.coordinates.forward(uv).ok()?;
            let (px, py) = projection.project(hx, hy);
            (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
        } else {
            let (px, py) = projection.project(uv[0], uv[1]);
            (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
        }
    };

    let style = solid_line(spine_color, 1.1);
    let pieces = FloatingAxis::sample_varying_segments(extent, &eff_breaks);
    let mut approx_arc_px = 0.0_f64;
    for &(s0, s1) in &pieces {
        for pts in sample_curve_split(s0, s1, map_pt, 0.25) {
            for seg in pts.windows(2) {
                approx_arc_px += (seg[1].x - seg[0].x).hypot(seg[1].y - seg[0].y);
            }
            snap.clipped_lines.push((pts, style.clone()));
        }
    }
    let eff_span = if approx_arc_px > 10.0 {
        approx_arc_px
    } else if fix_x {
        projection.panel_box().height()
    } else {
        projection.panel_box().width()
    };

    // Only named floating axes have a public AxisRef. Preserve exact input
    // slots across the break filter, independently of the locator's positions.
    let owner = floating.name.as_ref().map(|_| &axis_ref);
    let mut source_indices = Vec::new();
    let (positions, labels, major_numeric): MajorTicks = if let Some(exact) = &opts.exact_ticks {
        let mut positions = Vec::new();
        let mut labels = Vec::new();
        crate::data::source::reserve_source(&mut positions, exact.len())?;
        crate::data::source::reserve_source(&mut labels, exact.len())?;
        crate::data::source::reserve_source(&mut source_indices, exact.len())?;
        for (index, tick) in exact.iter().enumerate() {
            if !eff_breaks.iter().any(|b| b.contains_open(tick.position)) {
                positions.push(tick.position);
                labels.push(crate::data::source::copy_source_string(&tick.label)?);
                source_indices.push(index);
            }
        }
        (positions, labels, None)
    } else {
        let generated = generate_major_ticks_for_axis(
            &axis_ref,
            NumericRole::FloatingAxis,
            extent,
            &eff_scale,
            &eff_generation,
            eff_format,
            &eff_breaks,
            provenance,
            eff_span,
            !fix_x,
            false,
            request,
            scope,
            binding,
        )?;
        (generated.positions, generated.labels, generated.numeric)
    };

    let first_tick = snap.texts.len();
    let tick_sign = f64::from(if floating.tick_side < 0 { -1 } else { 1 });
    let label_sign = f64::from(if floating.label_side < 0 { -1 } else { 1 });
    let eps = ((extent.1 - extent.0) * 1e-4).max(1e-7);
    let local_normal = |val: f64, pt: Point2D| -> (f64, f64) {
        let p_prev = map_pt((val - eps).max(extent.0)).unwrap_or(pt);
        let p_next = map_pt((val + eps).min(extent.1)).unwrap_or(pt);
        let tx = p_next.x - p_prev.x;
        let ty = p_next.y - p_prev.y;
        let len = tx.hypot(ty);
        if len > 1e-9 {
            (ty / len, -tx / len)
        } else if fix_x {
            (-1.0, 0.0)
        } else {
            (0.0, -1.0)
        }
    };

    for (index, (&val, label)) in positions.iter().zip(&labels).enumerate() {
        let Some(pt) = map_pt(val) else { continue };
        let (nx, ny) = local_normal(val, pt);
        let tick_end = Point2D::new(pt.x + nx * 4.5 * tick_sign, pt.y + ny * 4.5 * tick_sign);
        snap.unclipped_lines
            .push((vec![pt, tick_end], style.clone()));
        let label_pt = Point2D::new(pt.x + nx * 12.0 * label_sign, pt.y + ny * 12.0 * label_sign);
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            label,
            0.8,
            label_pt,
            TextAnchor::Middle,
            0.0,
        )? {
            if let Some(axis) = owner {
                let source = if opts.exact_ticks.is_some() {
                    source_indices[index]
                } else {
                    index
                };
                snap.bind_axis_text(axis, AxisText::Tick(source))?;
            }
            snap.texts.push(placed);
        }
    }

    // Optional minor ticks & formatted minor labels on floating axis.
    let mut minor_numeric = None;
    if eff_minor.is_enabled() {
        let generated = eff_minor.generate(&positions, extent, &eff_scale, &eff_breaks)?;
        let mpos = generated.positions;
        let mlabs = if eff_minor.labels_visible() {
            if let Some(mfmt) = eff_minor.get_format() {
                let set = format_minor_axis_ticks(
                    binding,
                    &axis_ref,
                    DomainInfo::axis(extent, eff_scale.clone(), provenance, Some(extent)),
                    mfmt,
                    &mpos,
                    generated.source_indices.as_deref(),
                )?;
                set.admit_explanation(request, &titles::role(theme, false)?)?;
                let labels = set.copy_labels()?;
                minor_numeric = Some(crate::data::source::source_arc(set)?);
                labels
            } else {
                crate::numeric::profiles::format_automatic_values(&mpos)?
            }
        } else {
            vec![String::new(); mpos.len()]
        };
        for (index, (&val, label)) in mpos.iter().zip(&mlabs).enumerate() {
            let Some(pt) = map_pt(val) else { continue };
            let (nx, ny) = local_normal(val, pt);
            let tick_end = Point2D::new(pt.x + nx * 2.8 * tick_sign, pt.y + ny * 2.8 * tick_sign);
            snap.unclipped_lines
                .push((vec![pt, tick_end], style.clone()));
            if !label.is_empty() {
                let label_pt =
                    Point2D::new(pt.x + nx * 10.0 * label_sign, pt.y + ny * 10.0 * label_sign);
                if let Some(placed) = plan_label(
                    request,
                    theme,
                    scope,
                    label,
                    0.72,
                    label_pt,
                    TextAnchor::Middle,
                    0.0,
                )? {
                    if let Some(axis) = owner {
                        snap.bind_axis_text(axis, AxisText::MinorTick(index))?;
                    }
                    snap.texts.push(placed);
                }
            }
        }
    }

    let title_start = snap.texts.len();
    let title = titles::visible(opts.label.as_ref());
    let explanation = snap.axis_explanation(
        major_numeric.as_ref(),
        owner,
        AxisText::Explanation,
        theme,
        false,
    )?;
    let minor_explanation = snap.axis_explanation(
        minor_numeric.as_ref(),
        owner,
        AxisText::MinorExplanation,
        theme,
        false,
    )?;
    let literal =
        titles::default_literal(title) && explanation.is_none() && minor_explanation.is_none();
    if title.is_some() || explanation.is_some() || minor_explanation.is_some() {
        let mid = f64::midpoint(extent.0, extent.1);
        let anchor_pt = map_pt(mid).or_else(|| {
            pieces
                .iter()
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
                .and_then(|&(s0, s1)| map_pt(f64::midpoint(s0, s1)))
        });
        if let Some(pt) = anchor_pt {
            let (nx, ny) = local_normal(mid, pt);
            let mut stack = titles::Stack {
                fixed: literal,
                origin: pt,
                normal: (nx * label_sign, ny * label_sign),
                rotation: 0.,
                span: projection.panel_box().width(),
                edge: 0.,
                minimum_center: 24.,
            };
            let style = titles::role(theme, false)?;
            for (text, role) in [
                (title, AxisText::Title),
                (explanation, AxisText::Explanation),
                (minor_explanation, AxisText::MinorExplanation),
            ] {
                let Some(text) = text else { continue };
                let ticks = &snap.texts[first_tick..title_start];
                let placed = stack.place(request, scope, text, &style, &ctx_name, ticks)?;
                snap.push_axis_text(owner, role, text, &style, placed)?;
            }
        }
    }
    Ok(if literal {
        snap.texts.len()
    } else {
        title_start
    })
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "validates, measures, and emits spine, break marks, major/minor ticks, labels, and title for one secondary axis"
)]
fn emit_secondary_axis(
    source: &PlotDescription,
    registered: &PlotRegistration<'_>,
    sec: &SecondaryAxis,
    axis_index: usize,
    offset: f64,
    generated_time: bool,
    projection: &Projection,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    shared_secondary: &std::collections::HashMap<
        AxisRef,
        crate::orchestrator::assignment::SharedSecondaryRange,
    >,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<f64, fit::PlanError> {
    let (x0, x1, y0, y1) = projection.pixel_box();
    let horiz = sec.side().is_horizontal();
    let opts = sec.get_options();
    let base_range = if horiz {
        projection.x_range()
    } else {
        projection.y_range()
    };
    let primary_scale = if horiz {
        projection.x_scale()
    } else {
        projection.y_scale()
    };

    let sec_axis_ref = AxisRef::Secondary {
        side: sec.side(),
        index: axis_index,
    };
    let shared_entry = shared_secondary.get(&sec_axis_ref);
    let shared_sec = shared_entry.and_then(|entry| entry.independent);
    let shared_group = shared_entry.and_then(|entry| entry.tick_group.as_ref());
    let tick_opts = shared_group.map_or(opts, |group| group.policy.secondary());

    // Determine secondary value range, effective spacing scale, and provenance.
    let mut independent_scaled_range = None;
    let mapping = sec.mapping()?;
    let (sec_range, scale_used, provenance) = match mapping {
        Some(transform) => {
            transform.validate_domain(base_range, &[])?;
            // Feedback can move the common primary window between layout attempts.
            let pair = transform.converted_range(base_range)?;
            let prov = if shared_entry.is_some() {
                RangeProvenance::Shared
            } else {
                RangeProvenance::Automatic
            };
            // On a nonlinear primary axis (e.g. Log10), derive tick spacing from the primary
            // scale when the converted range lies cleanly inside its valid domain.
            let scale_choice = if opts.scale.is_nonlinear() {
                opts.scale.clone()
            } else if primary_scale.is_nonlinear()
                && primary_scale.validate_range(pair, "secondary axis").is_ok()
            {
                primary_scale
            } else {
                AxisScale::Linear
            };
            (pair, scale_choice, prov)
        }
        None => {
            if let Some(temp) = registered.secondary_temporal.get(&sec_axis_ref) {
                let ext = temp.display_extent()?;
                independent_scaled_range = Some(ext);
                let prov = if shared_sec.is_some() {
                    RangeProvenance::Shared
                } else if opts.temporal_window.is_some() {
                    RangeProvenance::Configured
                } else {
                    RangeProvenance::Automatic
                };
                (ext, AxisScale::Linear, prov)
            } else {
                let (r, prov) = if let Some(sr) = shared_sec {
                    (sr, RangeProvenance::Shared)
                } else if let Some(w) = opts.window {
                    (w, RangeProvenance::Configured)
                } else {
                    let auto = registered
                        .secondary_auto_ranges
                        .get(&sec_axis_ref)
                        .copied()
                        .map_or_else(
                            || {
                                let slices = [registered.scientific_overlays.as_slice()];
                                crate::elements::overlay::independent_secondary_auto_bounds(
                                    source,
                                    sec.side(),
                                    axis_index,
                                    &opts.scale,
                                    original_facet,
                                    Some(panel_path),
                                    &slices,
                                )
                            },
                            |range| Ok(Some(range)),
                        )?
                        .unwrap_or(base_range);
                    (auto, RangeProvenance::Automatic)
                };
                let scaled = opts.scale.validate_range(r, "secondary axis")?;
                independent_scaled_range = Some(scaled);
                (r, opts.scale.clone(), prov)
            }
        }
    };

    let break_map = if matches!(sec.kind(), SecondaryAxisKind::Independent) {
        crate::coordinates::scale::PiecewiseBreakMap::build(sec_range, &scale_used, &opts.breaks)?
    } else {
        None
    };
    let borrowed_mapping = match mapping {
        Some(_) => projection.borrowed_mapping(if horiz {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        }),
        None => BorrowedAxisMapping {
            scaled_range: independent_scaled_range.unwrap_or((0., 1.)),
            reversed: opts.reversed,
            map: break_map.clone(),
        },
    };

    let ctx_name = format!("secondary axis {:?}[{axis_index}]", sec.side());
    if shared_entry.is_none() {
        sec.validate_numeric_ticks(sec_range, &ctx_name)?;
    }
    let temporal_axis: Option<&crate::coordinates::time::PreparedTemporalAxis> =
        if matches!(sec.kind(), SecondaryAxisKind::Independent) {
            registered.secondary_temporal.get(&sec_axis_ref)
        } else {
            None
        };
    let minor_supported = temporal_axis.is_none() && tick_opts.minor_ticks.is_enabled();
    let minor_has_format = tick_opts.minor_ticks.get_format().is_some();
    let authored = if let Some(ticks) = &tick_opts.inherited_ticks {
        Some(crate::data::source::collect_source(
            ticks.iter().map(crate::layout::DisplayTick::try_copy),
        )?)
    } else if let Some(exact) = tick_opts.temporal_exact_ticks.as_deref() {
        let temp = temporal_axis.ok_or_else(|| {
            Error::Data(format!("{ctx_name}: exact temporal ticks require a temporal axis").into())
        })?;
        Some(temp.validate_exact_ticks(exact, temp.tick_bounds(sec_range), &ctx_name)?)
    } else {
        None
    };
    let captured_projection = match mapping {
        Some(transform) => crate::elements::projection::CapturedSecondaryProjection::Converted {
            transform: transform.clone(),
            domain: sec_range,
        },
        None => crate::elements::projection::CapturedSecondaryProjection::Independent {
            range: sec_range,
            scale: scale_used.clone(),
            mapping: borrowed_mapping.clone(),
            breaks: opts.breaks.clone(),
            temporal: registered.secondary_temporal.get(&sec_axis_ref).cloned(),
        },
    };
    crate::data::source::reserve_source(&mut snap.secondary_axes, 1)?;
    let borrowable = source.coordinates_spec().is_cartesian()
        && crate::layout::interior::InteriorRoute::classify(source.kind())
            .supports_secondary_axis_components()
        && registered.secondary_has_domain(&sec_axis_ref, sec)
        && !(sec.is_converted() && registered.axes.categories(usize::from(!horiz)).is_some());
    // Hidden secondary axes retain full validation above, but emit no geometry.
    if !opts.visible {
        snap.secondary_axes
            .push(crate::elements::projection::CapturedSecondaryAxis {
                axis: sec_axis_ref.clone(),
                projection: captured_projection,
                borrowable,
                frozen: FrozenAxis::hidden(borrowed_mapping, minor_supported, minor_has_format),
            });
        return Ok(0.);
    }

    let perp_ref = if horiz {
        safe_axis_reference(projection.y_range(), projection.y_breaks())
    } else {
        safe_axis_reference(projection.x_range(), projection.x_breaks())
    };
    let map_sec_to_pixel = |val: f64| -> Option<(f64, Option<f64>)> {
        if let Some(transform) = mapping {
            let primary = transform.inverse(val).ok()?;
            let (coord, scaled) = projection.project_axis_with_scaled(
                if horiz {
                    crate::layout::AxisSide::Bottom
                } else {
                    crate::layout::AxisSide::Left
                },
                primary,
                perp_ref,
            );
            let (lo, hi) = if horiz { (x0, x1) } else { (y0, y1) };
            (coord.is_finite() && coord >= lo - 0.5 && coord <= hi + 0.5).then_some((coord, scaled))
        } else {
            if opts.breaks.iter().any(|b| b.contains_open(val)) {
                return None;
            }
            let s = scale_used.forward(val).ok()?;
            let mut frac = if let Some(map) = &break_map {
                map.project_scaled(s)?
            } else {
                let s_lo = scale_used.forward(sec_range.0).ok()?;
                let s_hi = scale_used.forward(sec_range.1).ok()?;
                let span = s_hi - s_lo;
                if span == 0.0 || !span.is_finite() {
                    return None;
                }
                (s - s_lo) / span
            };
            if opts.reversed {
                frac = 1.0 - frac;
            }
            if !(-1e-6..=1.0 + 1e-6).contains(&frac) {
                return None;
            }
            let (lo, hi) = if horiz { (x0, x1) } else { (y0, y1) };
            Some((lo + frac.clamp(0.0, 1.0) * (hi - lo), Some(s)))
        }
    };

    let spine_style = solid_line(spine_color, 1.0);
    let sign = match sec.side() {
        AxisSide::Top | AxisSide::Right => 1.0,
        AxisSide::Bottom | AxisSide::Left => -1.0,
    };
    let spine_pos = match sec.side() {
        AxisSide::Top => y1 + offset,
        AxisSide::Right => x1 + offset,
        AxisSide::Bottom => y0 - (SECONDARY_AXIS_STRIDE_PX + offset),
        AxisSide::Left => x0 - (SECONDARY_AXIS_STRIDE_PX + offset),
    };

    // Emit spine split across any Independent axis break gaps, plus visible break slash marks.
    let gap_fracs: Vec<(f64, f64)> = break_map.as_ref().map_or_else(Vec::new, |map| {
        let mut g: Vec<(f64, f64)> = map
            .gaps()
            .iter()
            .map(|&(a, b)| {
                if opts.reversed {
                    (1.0 - b, 1.0 - a)
                } else {
                    (a, b)
                }
            })
            .collect();
        g.sort_by(|a, b| a.0.total_cmp(&b.0));
        g
    });
    let (edge_lo, edge_hi) = if horiz { (x0, x1) } else { (y0, y1) };
    let mut cursor = 0.0_f64;
    for &(ga, gb) in &gap_fracs {
        if ga > cursor {
            let a = edge_lo + cursor * (edge_hi - edge_lo);
            let b = edge_lo + ga * (edge_hi - edge_lo);
            let seg = if horiz {
                vec![Point2D::new(a, spine_pos), Point2D::new(b, spine_pos)]
            } else {
                vec![Point2D::new(spine_pos, a), Point2D::new(spine_pos, b)]
            };
            snap.unclipped_lines.push((seg, spine_style.clone()));
        }
        // Diagonal break marks on both sides of the compressed gap.
        for gf in [ga, gb] {
            let c = edge_lo + gf * (edge_hi - edge_lo);
            let slash = if horiz {
                vec![
                    Point2D::new(c - 2.5, spine_pos - 4.0),
                    Point2D::new(c + 2.5, spine_pos + 4.0),
                ]
            } else {
                vec![
                    Point2D::new(spine_pos - 4.0, c - 2.5),
                    Point2D::new(spine_pos + 4.0, c + 2.5),
                ]
            };
            snap.unclipped_lines.push((slash, spine_style.clone()));
        }
        cursor = cursor.max(gb);
    }
    if cursor < 1.0 || gap_fracs.is_empty() {
        let a = edge_lo + cursor * (edge_hi - edge_lo);
        let seg = if horiz {
            vec![Point2D::new(a, spine_pos), Point2D::new(edge_hi, spine_pos)]
        } else {
            vec![Point2D::new(spine_pos, a), Point2D::new(spine_pos, edge_hi)]
        };
        snap.unclipped_lines.push((seg, spine_style.clone()));
    }

    let eff_span = shared_entry
        .and_then(|entry| entry.tick_span)
        .unwrap_or_else(|| {
            if horiz {
                (x1 - x0).abs()
            } else {
                (y1 - y0).abs()
            }
        });
    let shared_view = shared_group.map(|_| {
        SharedTickView::new(
            crate::orchestrator::registration::DisplayExtent {
                lower: sec_range.0,
                upper: sec_range.1,
            },
            provenance,
            eff_span,
            true,
            temporal_axis,
        )
    });
    if temporal_axis.is_none()
        && tick_opts
            .time_generation
            .as_ref()
            .is_some_and(crate::coordinates::TimeTicks::uses_concise)
    {
        return Err(Error::Data(
            format!("{ctx_name}: concise time formatting requires dates or instants").into(),
        )
        .into());
    }
    let first_tick = snap.texts.len();
    let sec_axis_side = if horiz {
        crate::layout::AxisSide::Bottom
    } else {
        crate::layout::AxisSide::Left
    };
    let ticks = theme.axes.get_ticks();
    let tick_style = ticks
        .map(|t| crate::theme::axis::stroke_style(t.get_stroke()))
        .transpose()?;
    let (major_out, major_in) = ticks.map_or((0., 0.), |t| {
        t.major_direction_for(sec_axis_side)
            .split(f64::from(t.get_length()))
    });
    let (minor_out, minor_in) = ticks.map_or((0., 0.), |t| {
        t.minor_direction_for(sec_axis_side).split(t.minor_length())
    });
    let emit_tick = |snap: &mut CoordinateExtrasSnapshot, start, end| {
        if let Some(style) = &tick_style {
            snap.unclipped_lines.push((vec![start, end], style.clone()));
        }
    };
    let label_out = if minor_supported {
        major_out.max(minor_out)
    } else {
        major_out
    };
    // The shared span selects density. Retain text on the actual spine,
    // with the same projected centers for every generated time format.
    let major_tick = |coord| {
        if horiz {
            (
                Point2D::new(coord, spine_pos - sign * major_in),
                Point2D::new(coord, spine_pos + sign * major_out),
                Point2D::new(coord, spine_pos),
                TextAnchor::Middle,
            )
        } else {
            (
                Point2D::new(spine_pos - sign * major_in, coord),
                Point2D::new(spine_pos + sign * major_out, coord),
                Point2D::new(spine_pos, coord),
                if sign > 0.0 {
                    TextAnchor::Start
                } else {
                    TextAnchor::End
                },
            )
        }
    };
    let place_time = |set: &crate::coordinates::time::GeneratedTemporalTicks,
                      span: f64,
                      mut slots: Option<&mut Vec<usize>>|
     -> std::result::Result<Vec<PlacedText>, fit::PlanError> {
        let style = &theme.typography.axes.tick_label;
        set.admit(request, style.into(), &ctx_name)?;
        let mut placed = Vec::new();
        crate::data::source::reserve_source(&mut placed, set.ticks.len())?;
        for (index, tick) in set.ticks.iter().enumerate() {
            let Some((coord, _)) = map_sec_to_pixel(tick.position) else {
                continue;
            };
            if tick.suppressed() {
                continue;
            }
            let coord = edge_lo + (coord - edge_lo) * (span / (edge_hi - edge_lo));
            let (_, _, pos, anchor) = major_tick(coord);
            let align = match anchor {
                TextAnchor::Start => crate::layout::PhysicalTextAlignment::Start,
                TextAnchor::Middle => crate::layout::PhysicalTextAlignment::Center,
                TextAnchor::End => crate::layout::PhysicalTextAlignment::End,
            };
            let plan = fit::measured(fit::text(
                request,
                tick.label.required_source(&ctx_name)?,
                style,
                if horiz { span } else { x1 - x0 },
                align,
                &ctx_name,
                scope,
            ))?;
            if let Some(indices) = &mut slots {
                indices.push(index);
            }
            // Reserve the actual endpoint overhang in the parent rather
            // than clamping an edge label into its neighbor.
            let mut placement = PlannedTextPlacement::middle(pos, anchor, 0.);
            crate::layout::text::placement::center_tick_ink(&mut placement, &plan, horiz, coord);
            placed.push(PlacedText { plan, placement });
            let len = placed.len();
            if len > 1 {
                crate::layout::text::visibility::require_nonoverlap(&mut placed[len - 2..], scope)?;
            }
        }
        Ok(placed)
    };
    let has_assigned_cells = authored.is_some();
    let mut major_operands = Vec::new();
    let mut major_source_indices = Vec::new();
    let mut captured_major = Vec::new();
    let mut captured_major_operands = Vec::new();
    let mut captured_major_source_indices = Vec::new();
    // A later composition can borrow any eligible winning secondary.
    let capture_operands = borrowable
        || (binding.operation.pick_collector.is_some()
            && registered
                .policy
                .borrowed_secondary_axes
                .contains(&(sec.side(), axis_index)));
    let mut captured_temporal_major = None;
    let mut captured_temporal_source_indices = None;
    let mut tick_source = crate::layout::TickSource::EXACT;
    let mut explicit_ticks = false;
    let (positions, labels, major_numeric, temporal_context): (
        Vec<f64>,
        Vec<String>,
        Option<Arc<FormattedSet>>,
        Option<crate::Text>,
    ) = if let Some(mut ticks) = authored {
        explicit_ticks = true;
        let positions =
            crate::data::source::collect_source(ticks.iter().map(|tick| Ok(tick.position)))?;
        let exact_temporal = tick_opts
            .inherited_ticks
            .is_none()
            .then_some(tick_opts.temporal_exact_ticks.as_deref())
            .flatten();
        crate::data::source::reserve_source(&mut captured_major, ticks.len())?;
        if capture_operands {
            if let Some(exact) = exact_temporal {
                captured_temporal_major = Some(crate::data::source::collect_source(
                    exact.iter().map(|tick| Ok(tick.position.clone())),
                )?);
            } else {
                crate::data::source::reserve_source(&mut captured_major_operands, ticks.len())?;
            }
        }
        for (index, tick) in ticks.iter_mut().enumerate() {
            let (coord, scaled) = map_sec_to_pixel(tick.position).ok_or_else(|| {
                Error::Data(format!("{ctx_name}: exact tick {index} cannot be projected").into())
            })?;
            let (start, end, _, _) = major_tick(coord);
            emit_tick(snap, start, end);
            let scaled = scaled.ok_or_else(|| {
                Error::Render(
                    "borrowed secondary exact tick missing supplier scaled coordinate".into(),
                )
            })?;
            captured_major.push(BorrowedSecondaryTick {
                position: tick.position,
                scaled,
                label: tick.label.try_copy()?,
            });
            if capture_operands && exact_temporal.is_none() {
                captured_major_operands.push(crate::numeric::operand::Operand::number(
                    tick.position,
                    false,
                ));
            }
            tick.position = coord;
        }
        let mut local = request.theme.clone();
        local.typography.axes.tick_label = label_style(theme, SECONDARY_MAJOR_SCALE)?;
        local.text_layouts.ticks = [None, None];
        let local_request = TextRequestContext {
            theme: &local,
            ..*request
        };
        let side = if horiz {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        };
        crate::layout::Axis::secondary_labels(
            ticks,
            side,
            projection.panel_box(),
            spine_pos,
            sign,
            &local_request,
            scope,
            |index, placed, size| {
                let role = AxisText::Tick(index);
                if let Some(placed) = placed {
                    snap.bind_axis_text(&sec_axis_ref, role)?;
                    crate::render::backend::reserve_text_records(&mut snap.texts, 1)?;
                    snap.texts.push(placed);
                } else {
                    snap.hide_axis_text(&sec_axis_ref, role, size)?;
                }
                Ok(())
            },
        )?;
        (positions, Vec::new(), None, None)
    } else if let Some(exact) = &tick_opts.exact_ticks {
        explicit_ticks = true;
        let positions = crate::data::source::collect_source(exact.iter().map(|t| Ok(t.position)))?;
        let labels = crate::data::source::collect_source(
            exact
                .iter()
                .map(|t| crate::data::source::copy_source_string(&t.label)),
        )?;
        if capture_operands {
            major_operands = crate::data::source::collect_source(
                positions
                    .iter()
                    .map(|&v| Ok(crate::numeric::operand::Operand::number(v, false))),
            )?;
            major_source_indices =
                crate::data::source::collect_source((0..positions.len()).map(Ok))?;
        }
        (positions, labels, None, None)
    } else if let Some(temp) = &temporal_axis {
        tick_source = crate::layout::TickSource::temporal(
            tick_opts
                .time_generation
                .as_ref()
                .is_none_or(crate::coordinates::TimeTicks::automatic_locator),
        );
        let generate_temporal = |binding: NumericBinding<'_>,
                                 capture_values: bool|
         -> Result<(
            crate::coordinates::time::GeneratedTemporalTicks,
            Vec<crate::coordinates::AxisValue>,
        )> {
            temp.generate_ticks_with_values(
                sec_axis_ref.clone(),
                binding,
                eff_span,
                sec_range,
                tick_opts.time_generation.as_ref(),
                capture_values,
                Some(
                    |candidate: &crate::coordinates::time::GeneratedTemporalTicks| match place_time(
                        candidate, eff_span, None,
                    ) {
                        Ok(_) => Ok(true),
                        Err(fit::PlanError::Fit(_)) => Ok(false),
                        Err(fit::PlanError::Fatal(error)) => Err(error),
                    },
                ),
            )
        };
        let (generated, values) = if let (Some(group), Some(view)) = (shared_group, shared_view) {
            let operation = binding.operation;
            let (plan, values) = group.major.resolve(
                group,
                view,
                |owner| -> std::result::Result<
                    (
                        crate::layout::NumericTickPlan,
                        Vec<crate::coordinates::AxisValue>,
                    ),
                    fit::PlanError,
                > {
                    let shared =
                        NumericBinding::shared(&operation.root_identity(), operation, owner)
                            .map_err(fit::PlanError::Fatal)?;
                    let (generated, values) =
                        generate_temporal(shared, true).map_err(fit::PlanError::Fatal)?;
                    let source = crate::layout::TickSource::temporal(
                        tick_opts
                            .time_generation
                            .as_ref()
                            .is_none_or(crate::coordinates::TimeTicks::automatic_locator),
                    );
                    Ok((
                        crate::layout::NumericTickPlan {
                            ticks: generated.ticks,
                            source,
                            numeric: None,
                            unlabelled: None,
                            temporal_context: generated.context_note,
                        },
                        values,
                    ))
                },
            )?;
            (
                crate::coordinates::time::GeneratedTemporalTicks {
                    ticks: plan.ticks,
                    context_note: plan.temporal_context,
                },
                values,
            )
        } else {
            generate_temporal(binding, capture_operands)?
        };
        let mut slots = Vec::new();
        crate::data::source::reserve_source(&mut slots, generated.ticks.len())?;
        let placed = place_time(&generated, edge_hi - edge_lo, Some(&mut slots))
            .map_err(fit::PlanError::into_error)?;
        crate::render::backend::reserve_text_records(&mut snap.texts, placed.len())?;
        for (index, text) in slots.into_iter().zip(placed) {
            snap.bind_axis_text(&sec_axis_ref, AxisText::Tick(index))?;
            snap.texts.push(text);
        }
        let mut temp_values = Vec::new();
        let mut temp_slots = Vec::new();
        crate::data::source::reserve_source(&mut captured_major, generated.ticks.len())?;
        if capture_operands {
            crate::data::source::reserve_source(&mut temp_values, generated.ticks.len())?;
            crate::data::source::reserve_source(&mut temp_slots, generated.ticks.len())?;
        }
        for (index, tick) in generated.ticks.iter().enumerate() {
            if let Some((coord, scaled)) = map_sec_to_pixel(tick.position) {
                let (start, end, _, _) = major_tick(coord);
                emit_tick(snap, start, end);
                let scaled = scaled.ok_or_else(|| {
                    Error::Render(
                        "borrowed secondary temporal tick missing supplier scaled coordinate"
                            .into(),
                    )
                })?;
                captured_major.push(BorrowedSecondaryTick {
                    position: tick.position,
                    scaled,
                    label: tick.label.try_copy()?,
                });
                if capture_operands {
                    let value = values.get(index).cloned().ok_or_else(|| {
                        Error::Render(
                            "borrowed secondary temporal tick value metadata mismatch".into(),
                        )
                    })?;
                    temp_values.push(value);
                    temp_slots.push(index);
                }
            }
        }
        if capture_operands {
            if temp_slots.iter().enumerate().any(|(i, &slot)| slot != i) {
                captured_temporal_source_indices = Some(temp_slots);
            }
            captured_temporal_major = Some(temp_values);
        }
        (
            generated.ticks.iter().map(|t| t.position).collect(),
            Vec::new(),
            None,
            generated.context_note,
        )
    } else {
        let generated = if let (Some(group), Some(view)) = (shared_group, shared_view) {
            let operation = binding.operation;
            group.secondary.resolve(
                group,
                view,
                |owner| -> std::result::Result<GeneratedSecondaryTicks, fit::PlanError> {
                    let shared =
                        NumericBinding::shared(&operation.root_identity(), operation, owner)
                            .map_err(fit::PlanError::Fatal)?;
                    generate_major_ticks_for_axis(
                        &sec_axis_ref,
                        NumericRole::SecondaryAxis,
                        sec_range,
                        &scale_used,
                        &tick_opts.generation,
                        tick_opts.format.as_deref(),
                        &opts.breaks,
                        provenance,
                        eff_span,
                        horiz,
                        true,
                        request,
                        scope,
                        shared,
                    )
                    .map_err(fit::PlanError::Fatal)
                },
            )?
        } else {
            generate_major_ticks_for_axis(
                &sec_axis_ref,
                NumericRole::SecondaryAxis,
                sec_range,
                &scale_used,
                &tick_opts.generation,
                tick_opts.format.as_deref(),
                &opts.breaks,
                provenance,
                eff_span,
                horiz,
                capture_operands,
                request,
                scope,
                binding,
            )?
        };
        if let Some(transform) = mapping {
            transform.validate_inverse_points(&generated.positions)?;
        }
        tick_source = generated.source;
        if capture_operands {
            major_operands = generated.operands;
            major_source_indices = generated.source_indices;
        }
        (
            generated.positions,
            generated.labels,
            generated.numeric,
            None,
        )
    };

    if !labels.is_empty() {
        crate::data::source::reserve_source(&mut captured_major, positions.len())?;
        if capture_operands {
            crate::data::source::reserve_source(&mut captured_major_operands, positions.len())?;
            crate::data::source::reserve_source(
                &mut captured_major_source_indices,
                positions.len(),
            )?;
        }
    }
    for (index, (&val, label)) in positions.iter().zip(&labels).enumerate() {
        let Some((coord, scaled)) = map_sec_to_pixel(val) else {
            continue;
        };
        let (p0, p1, lbl_pt, anchor) = major_tick(coord);
        emit_tick(snap, p0, p1);

        if let Some(mut placed) = plan_label(
            request,
            theme,
            scope,
            label,
            SECONDARY_MAJOR_SCALE,
            lbl_pt,
            anchor,
            0.0,
        )? {
            crate::layout::text::placement::center_tick_ink(
                &mut placed.placement,
                &placed.plan,
                horiz,
                coord,
            );
            snap.bind_axis_text(&sec_axis_ref, AxisText::Tick(index))?;
            snap.texts.push(placed);
        }
        let scaled = scaled.ok_or_else(|| {
            Error::Render("borrowed secondary tick missing supplier scaled coordinate".into())
        })?;
        captured_major.push(BorrowedSecondaryTick {
            position: val,
            scaled,
            label: crate::Text::new(label.as_str()),
        });
        if capture_operands {
            captured_major_operands.push(
                major_operands
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| crate::numeric::operand::Operand::number(val, false)),
            );
            captured_major_source_indices
                .push(major_source_indices.get(index).copied().unwrap_or(index));
        }
    }

    let first_unplaced = if has_assigned_cells {
        snap.texts.len()
    } else {
        first_tick
    };
    // Optional minor ticks & formatted labels on secondary axis (exact owner = `sec_axis_ref`!).
    let mut minor_numeric = None;
    let mut captured_minor = Vec::new();
    let mut captured_minor_operands = Vec::new();
    let mut captured_minor_source_indices = Vec::new();
    let record_minor = temporal_axis.is_none();
    let record_minor_operands = capture_operands && temporal_axis.is_none();
    if tick_opts.minor_ticks.is_enabled() {
        let generate_minor = |binding: NumericBinding<'_>| -> Result<SharedMinorPlan> {
            let generated =
                tick_opts
                    .minor_ticks
                    .generate(&positions, sec_range, &scale_used, &opts.breaks)?;
            let mpos = generated.positions;
            if let Some(transform) = mapping {
                transform.validate_inverse_points(&mpos)?;
            }
            let (labels, numeric): (Vec<String>, Option<Arc<FormattedSet>>) =
                if tick_opts.minor_ticks.labels_visible() {
                    if let Some(mfmt) = tick_opts.minor_ticks.get_format() {
                        let set = format_minor_axis_ticks(
                            binding,
                            &sec_axis_ref,
                            DomainInfo::axis(
                                sec_range,
                                scale_used.clone(),
                                provenance,
                                Some(sec_range),
                            ),
                            mfmt,
                            &mpos,
                            generated.source_indices.as_deref(),
                        )?;
                        set.admit_explanation(request, &titles::role(theme, generated_time)?)?;
                        let labels = set.copy_labels()?;
                        let numeric = Some(crate::data::source::source_arc(set)?);
                        (labels, numeric)
                    } else {
                        let labels = crate::numeric::profiles::format_automatic_values(&mpos)?;
                        (labels, None)
                    }
                } else {
                    (
                        crate::data::source::collect_source(
                            (0..mpos.len()).map(|_| Ok(String::new())),
                        )?,
                        None,
                    )
                };
            Ok(SharedMinorPlan {
                positions: mpos,
                labels,
                numeric,
                source_indices: generated.source_indices,
            })
        };
        let plan = if let (Some(group), Some(view)) = (shared_group, shared_view) {
            let operation = binding.operation;
            group.minor.resolve(
                group,
                SharedMinorView::new(view, true, tick_opts.minor_ticks.labels_visible()),
                |owner| -> std::result::Result<SharedMinorPlan, fit::PlanError> {
                    let shared =
                        NumericBinding::shared(&operation.root_identity(), operation, owner)
                            .map_err(fit::PlanError::Fatal)?;
                    generate_minor(shared).map_err(fit::PlanError::Fatal)
                },
            )?
        } else {
            generate_minor(binding)?
        };
        let mpos = plan.positions;
        let mlabs = plan.labels;
        minor_numeric = plan.numeric;
        let minor_source_indices_base = plan.source_indices;
        if let Some(set) = &minor_numeric {
            if tick_opts.minor_ticks.labels_visible() {
                set.admit_explanation(request, &titles::role(theme, generated_time)?)?;
            }
        }
        let (minor_operands, minor_source_indices): (Vec<_>, Vec<usize>) = if record_minor_operands
        {
            if let Some(set) = &minor_numeric {
                let operands =
                    crate::data::source::collect_source(set.members.iter().cloned().map(Ok))?;
                let fallback = minor_source_indices_base.as_deref();
                let source_indices =
                    crate::data::source::collect_source((0..mpos.len()).map(|index| {
                        let fallback = fallback
                            .and_then(|values| values.get(index).copied())
                            .unwrap_or(index);
                        Ok(set.tick_source_index(index, fallback))
                    }))?;
                (operands, source_indices)
            } else {
                let operands = crate::data::source::collect_source(
                    mpos.iter()
                        .map(|&v| Ok(crate::numeric::operand::Operand::number(v, false))),
                )?;
                let fallback = minor_source_indices_base.as_deref();
                let source_indices =
                    crate::data::source::collect_source((0..mpos.len()).map(|index| {
                        Ok(fallback
                            .and_then(|values| values.get(index).copied())
                            .unwrap_or(index))
                    }))?;
                (operands, source_indices)
            }
        } else {
            (Vec::new(), Vec::new())
        };
        if record_minor {
            crate::data::source::reserve_source(&mut captured_minor, mpos.len())?;
            if record_minor_operands {
                crate::data::source::reserve_source(&mut captured_minor_operands, mpos.len())?;
                crate::data::source::reserve_source(
                    &mut captured_minor_source_indices,
                    mpos.len(),
                )?;
            }
        }
        for (index, (&val, label)) in mpos.iter().zip(&mlabs).enumerate() {
            let Some((coord, scaled)) = map_sec_to_pixel(val) else {
                continue;
            };
            let (start, end) = if horiz {
                (
                    Point2D::new(coord, spine_pos - sign * minor_in),
                    Point2D::new(coord, spine_pos + sign * minor_out),
                )
            } else {
                (
                    Point2D::new(spine_pos - sign * minor_in, coord),
                    Point2D::new(spine_pos + sign * minor_out, coord),
                )
            };
            emit_tick(snap, start, end);
            if !label.is_empty() {
                let (lbl_pt, anchor) = if horiz {
                    (Point2D::new(coord, spine_pos), TextAnchor::Middle)
                } else {
                    (
                        Point2D::new(spine_pos, coord),
                        if sign > 0.0 {
                            TextAnchor::Start
                        } else {
                            TextAnchor::End
                        },
                    )
                };
                if let Some(mut placed) = plan_label(
                    request,
                    theme,
                    scope,
                    label,
                    SECONDARY_MINOR_SCALE,
                    lbl_pt,
                    anchor,
                    0.0,
                )? {
                    crate::layout::text::placement::center_tick_ink(
                        &mut placed.placement,
                        &placed.plan,
                        horiz,
                        coord,
                    );
                    snap.bind_axis_text(&sec_axis_ref, AxisText::MinorTick(index))?;
                    snap.texts.push(placed);
                }
            }
            if record_minor {
                let scaled = scaled.ok_or_else(|| {
                    Error::Render(
                        "borrowed secondary minor tick missing supplier scaled coordinate".into(),
                    )
                })?;
                captured_minor.push(BorrowedSecondaryMinorTick {
                    position: val,
                    scaled,
                    label: label.clone(),
                });
                if record_minor_operands {
                    captured_minor_operands.push(
                        minor_operands.get(index).cloned().unwrap_or_else(|| {
                            crate::numeric::operand::Operand::number(val, false)
                        }),
                    );
                    captured_minor_source_indices
                        .push(minor_source_indices.get(index).copied().unwrap_or(index));
                }
            }
        }
    }

    let title = titles::visible(opts.label.as_ref());
    let mut operands = BorrowedAxisSource {
        temporal_major: captured_temporal_major,
        temporal_source_indices: captured_temporal_source_indices,
        ..Default::default()
    };
    (operands.unlabelled_major, operands.major_source_indices) = frozen_numeric_ticks(
        captured_major_operands,
        captured_major_source_indices,
        major_numeric.as_deref(),
    );
    (operands.unlabelled_minor, operands.minor_source_indices) = frozen_numeric_ticks(
        captured_minor_operands,
        captured_minor_source_indices,
        minor_numeric.as_deref(),
    );
    let operands = operands.freeze()?;
    let frozen = FrozenAxis::from_secondary(
        true,
        borrowed_mapping,
        minor_supported,
        minor_has_format,
        opts.label.as_ref().map(crate::Text::try_copy).transpose()?,
        operands,
        captured_major,
        captured_minor,
        major_numeric.as_ref(),
        minor_numeric.as_ref(),
        temporal_context.as_ref(),
        tick_source,
        explicit_ticks,
    )?;
    snap.secondary_axes
        .push(crate::elements::projection::CapturedSecondaryAxis {
            axis: sec_axis_ref.clone(),
            projection: captured_projection,
            borrowable,
            frozen,
        });
    let explanation = snap.axis_explanation(
        major_numeric.as_ref(),
        Some(&sec_axis_ref),
        AxisText::Explanation,
        theme,
        generated_time,
    )?;
    let minor_explanation = snap.axis_explanation(
        minor_numeric.as_ref(),
        Some(&sec_axis_ref),
        AxisText::MinorExplanation,
        theme,
        generated_time,
    )?;
    let tick = &theme.typography.axes.tick_label;
    let title_role = titles::role(theme, generated_time)?;
    let lengths = theme
        .axes
        .get_spacing()
        .lengths(tick.get_font_size(), title_role.get_font_size())?;
    // Automatic and numeric labels start on the spine. Move the whole
    // row together so the nearest measured edge clears the tick ink.
    // Authored display cells already use Axis::measure, including offsets.
    let cap = ticks.map_or(0., |t| f64::from(t.get_stroke().get_width()) / 2.);
    let ink_edge = (label_out + cap).max(0.5);
    if first_unplaced < snap.texts.len() {
        let gap = crate::theme::AxisLengths::hard(if horiz {
            &lengths.x_tick_label_gap
        } else {
            &lengths.y_tick_label_gap
        })?;
        let row = &mut snap.texts[first_unplaced..];
        let mut shift = 0_f64;
        for text in row.iter() {
            crate::operation::check()?;
            let b = crate::layout::text::placement::footprint(text.placement, &text.plan)?;
            let near = match sec.side() {
                AxisSide::Top => b.y0 - spine_pos,
                AxisSide::Bottom => spine_pos - b.y1,
                AxisSide::Right => b.x0 - spine_pos,
                AxisSide::Left => spine_pos - b.x1,
            };
            shift = shift.max(ink_edge + gap - near);
        }
        for text in row {
            let delta = sign * shift;
            *text = if horiz {
                text.shifted(0., delta)
            } else {
                text.shifted(delta, 0.)
            };
        }
    }
    let mut stack = titles::Stack {
        fixed: false,
        origin: if horiz {
            Point2D::new(f64::midpoint(x0, x1), spine_pos)
        } else {
            Point2D::new(spine_pos, f64::midpoint(y0, y1))
        },
        normal: if horiz { (0., sign) } else { (sign, 0.) },
        rotation: if horiz { 0. } else { sign * 90. },
        span: edge_hi - edge_lo,
        edge: ink_edge,
        minimum_center: 0.,
    };
    stack.include_ticks(&snap.texts[first_tick..], None)?;
    for (text, style, role) in [
        (title, &title_role, AxisText::Title),
        (explanation, &title_role, AxisText::Explanation),
        (minor_explanation, &title_role, AxisText::MinorExplanation),
        (temporal_context.as_ref(), tick, AxisText::TimeContext),
    ] {
        let Some(text) = text else { continue };
        let placed = stack.place(request, scope, text, style, &ctx_name, &[])?;
        if role == AxisText::TimeContext && placed.is_some() {
            if let Some(owner) = crate::elements::picking::axis_context_owner(
                binding.operation,
                panel_path,
                sec_axis_ref.clone(),
            )? {
                snap.context_owners.insert(snap.texts.len(), owner);
            }
        }
        snap.push_axis_text(Some(&sec_axis_ref), role, text, style, placed)?;
    }
    let gap = crate::theme::AxisLengths::hard(if horiz {
        &lengths.x_title_tick_label_gap
    } else {
        &lengths.y_title_tick_label_gap
    })?;
    Ok(SECONDARY_AXIS_STRIDE_PX.max(stack.edge + gap))
}

struct GuideColumnCursor {
    origin_x: f64,
    panel_y0: f64,
    panel_y1: f64,
    initial_width: f64,
    col_width: f64,
    cursor_y: f64,
    placed_in_col: bool,
    section_gap: f64,
    root_width: f64,
    root_height: f64,
    first_unmeasured: usize,
    lowest: f64,
}

impl GuideColumnCursor {
    fn new(
        origin_x: f64,
        panel_y0: f64,
        panel_y1: f64,
        root_box: PixelRect,
        first_unmeasured: usize,
        theme: &ResolvedTheme,
    ) -> Result<Self> {
        let initial_width = channel_column_width(theme);
        Ok(Self {
            origin_x,
            panel_y0,
            panel_y1,
            initial_width,
            col_width: initial_width,
            cursor_y: panel_y1 - 8.0,
            placed_in_col: false,
            section_gap: section_gap(theme)?,
            root_width: root_box.width(),
            root_height: root_box.height(),
            first_unmeasured,
            lowest: panel_y1,
        })
    }

    // Account for actual placed ink before advancing to the next column.
    // Titles, keys, numbers and explanations share the same column origin.
    fn measure_pending(&mut self, snap: &CoordinateExtrasSnapshot) -> Result<()> {
        for text in &snap.texts[self.first_unmeasured..] {
            let ink = crate::layout::text::placement::footprint(text.placement, &text.plan)?;
            self.col_width = self
                .col_width
                .max(ink.x1 - self.origin_x + CHANNEL_GUIDE_INSET);
        }
        self.first_unmeasured = snap.texts.len();
        Ok(())
    }

    fn reserve(
        &mut self,
        height: f64,
        snap: &CoordinateExtrasSnapshot,
        scope: &fit::FitScope,
    ) -> std::result::Result<f64, fit::PlanError> {
        // A narrow bin can require an arbitrarily long ramp. Reject an
        // impossible block before projecting it into device coordinates.
        if !height.is_finite() || height > self.root_height {
            return Err(scope
                .failure(
                    fit::FitKind::LegendOrGuide,
                    "channel guide exceeds the page height",
                )
                .into());
        }
        self.measure_pending(snap)?;
        self.lowest = self.lowest.min(self.cursor_y);
        if self.placed_in_col && self.cursor_y - self.section_gap - height < self.panel_y0 + 2.0 {
            self.origin_x += self.col_width;
            self.col_width = self.initial_width;
            self.cursor_y = self.panel_y1 - 8.0;
        } else if self.placed_in_col {
            self.cursor_y -= self.section_gap;
        }
        self.placed_in_col = true;
        Ok(self.origin_x)
    }
}

// Explicit samples belong to the source for the entire panel pass. Compare
// them in place; a large sample list must not generate a second string key.
#[derive(PartialEq)]
enum FullMapping<'a> {
    Signature(String),
    Size(crate::scales::SizeScale, Option<&'a [f64]>),
}

impl From<String> for FullMapping<'_> {
    fn from(signature: String) -> Self {
        Self::Signature(signature)
    }
}

struct EmittedFullGuide<'a> {
    group_id: usize,
    kind: &'static str,
    mapping: FullMapping<'a>,
    domains: Vec<(f64, f64)>,
    titles: Vec<crate::Text>,
    formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>>,
}

fn should_dedup_full<'a>(
    seen: &mut Vec<EmittedFullGuide<'a>>,
    group_id: Option<usize>,
    kind: &'static str,
    mapping: impl Into<FullMapping<'a>>,
    domains: Vec<(f64, f64)>,
    titles: Vec<crate::Text>,
    formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>>,
) -> bool {
    let Some(gid) = group_id else {
        return false;
    };
    let candidate = EmittedFullGuide {
        group_id: gid,
        kind,
        mapping: mapping.into(),
        domains,
        titles,
        formats,
    };
    if seen.iter().any(|existing| {
        existing.group_id == candidate.group_id
            && existing.kind == candidate.kind
            && existing.mapping == candidate.mapping
            && existing.domains.len() == candidate.domains.len()
            && existing
                .domains
                .iter()
                .zip(&candidate.domains)
                .all(|(a, b)| (a.0 - b.0).abs() == 0.0 && (a.1 - b.1).abs() == 0.0)
            && existing.titles == candidate.titles
            && existing.formats == candidate.formats
    }) {
        return true;
    }
    seen.push(candidate);
    false
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits scoped channel guides for host primary and all visible matching Scientific & Authored overlay layers with Full-share deduplication and multi-column wrapping"
)]
fn emit_channel_guides(
    host: &PlotDescription,
    host_registered: &PlotRegistration<'_>,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
    right_secondary_width: f64,
    projection: &Projection,
    root_box: PixelRect,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    host_binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<GuideColumnCursor, fit::PlanError> {
    let root_height = root_box.height();
    let (_x0, x1, y0, y1) = projection.pixel_box();
    let origin_x = x1 + right_secondary_width + CHANNEL_GUIDE_INSET;
    let mut layout_cursor =
        GuideColumnCursor::new(origin_x, y0, y1, root_box, snap.texts.len(), theme)?;
    let mut seen_full: Vec<EmittedFullGuide> = Vec::new();

    if host.payload.primary_present
        && matches!(
            host.kind(),
            crate::spec::PlotKind::Heatmap | crate::spec::PlotKind::Beeswarm
        )
    {
        if let Some(col) = host.color_col() {
            if let Some(crate::data::DataColumn::Numeric(nv)) = host.data_column(col) {
                let concrete = if host.kind() == crate::spec::PlotKind::Heatmap {
                    ScaleChannel::FillColor
                } else {
                    ScaleChannel::PointColor
                };
                if let Some(gid) = host_registered.scope.scales.full_group(
                    crate::elements::LayerSlot::Primary,
                    concrete,
                    None,
                ) {
                    let selection = host_registered.scope.scales.continuous_selection(
                        host,
                        theme.color_scales(),
                        concrete,
                    )?;
                    let dom = resolve_numeric_color_domain(
                        host,
                        Some(&host_registered.scope.scales),
                        crate::elements::LayerSlot::Primary,
                        concrete,
                        nv,
                        &selection,
                    )?;
                    let title = host.prepare_color_label(Some(&host_registered.policy.labels))?;
                    let fmt = host_registered
                        .scope
                        .scales
                        .color_format(crate::elements::LayerSlot::Primary, concrete, None)
                        .cloned()
                        .or_else(|| host.color_label_format_spec().cloned());
                    let _ = should_dedup_full(
                        &mut seen_full,
                        Some(gid),
                        "color_num",
                        format!("{selection:?}"),
                        vec![dom],
                        vec![title],
                        vec![fmt],
                    );
                }
            }
        }
    }

    if host.payload.primary_present {
        emit_plot_source_channel_guides(
            host,
            &host_registered.scope.scales,
            false,
            root_height,
            &mut layout_cursor,
            &mut seen_full,
            theme,
            request,
            scope,
            host_binding,
            snap,
        )?;
    }

    for entry in host.added_layers_spec() {
        let content = &entry.content;
        if !content.visible()
            || matches!(content.layer_key(), crate::elements::LayerKey::Hidden)
            || !layer_matches_panel(content.facet_target(), original_facet, panel_path)
        {
            continue;
        }
        match content {
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if sci.source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
                    continue;
                }
                let Some(ov) = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                    &host_registered.scientific_overlays,
                    entry.slot,
                ) else {
                    continue;
                };
                let child_binding = ov.registration.numeric_binding(host_binding.operation)?;
                emit_plot_source_channel_guides(
                    &sci.source,
                    &ov.registration.scope.scales,
                    true,
                    root_height,
                    &mut layout_cursor,
                    &mut seen_full,
                    theme,
                    request,
                    scope,
                    child_binding,
                    snap,
                )?;
            }
            crate::builder::AddedLayerContent::Authored(layer) => {
                let Some(guides) = crate::orchestrator::scientific_overlay::stat::guides(
                    &host_registered.scientific_overlays,
                    entry.slot,
                    layer,
                ) else {
                    continue;
                };
                let mut child_owner = host_binding.owner.try_copy()?;
                child_owner.layer_slot = crate::elements::LayerSlot::Added(entry.slot);
                let child_binding = NumericBinding {
                    operation: host_binding.operation,
                    owner: &child_owner,
                    plot_id: host_binding.plot_id,
                };
                emit_authored_layer_channel_guides(
                    host,
                    &host_registered.scope.scales,
                    crate::elements::LayerSlot::Added(entry.slot),
                    guides,
                    root_height,
                    &mut layout_cursor,
                    &mut seen_full,
                    theme,
                    request,
                    scope,
                    child_binding,
                    snap,
                )?;
            }
        }
    }
    layout_cursor.measure_pending(snap)?;
    Ok(layout_cursor)
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits bubble size, line width, numeric/categorical/component color guides for one PlotDescription owner"
)]
fn emit_plot_source_channel_guides<'a>(
    source: &'a PlotDescription,
    scales: &crate::orchestrator::registration::EffectiveScaleOverrides,
    include_native_color: bool,
    root_height: f64,
    layout_cursor: &mut GuideColumnCursor,
    seen_full: &mut Vec<EmittedFullGuide<'a>>,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let primary = crate::elements::LayerSlot::Primary;

    if let Some((values, size_scale)) = source.point_size_spec() {
        if source.point_size_legend_spec() {
            let domain = scales
                .numeric_domain(primary, ScaleChannel::PointSize, None)
                .or_else(|| source.shared_channel_domain(ScaleChannel::PointSize))
                .or_else(|| size_scale.get_domain())
                .or_else(|| finite_numeric_domain(values))
                .unwrap_or((0.0, 1.0));
            let title =
                point_size_title(source.point_size_label_spec(), source.get_labels(), values)?;
            let fmt = source
                .point_size_label_format_spec()
                .map(|f| f.try_copy().map(std::sync::Arc::new))
                .transpose()?;
            let explicit_samples = source.point_size_legend_values_spec();
            if !should_dedup_full(
                seen_full,
                scales.full_group(primary, ScaleChannel::PointSize, None),
                "size",
                FullMapping::Size(size_scale.clone(), explicit_samples),
                vec![domain],
                vec![title.try_copy()?],
                vec![fmt],
            ) {
                emit_size_guide_block(
                    ScaleGuide::new(binding.owner.layer_slot, ScaleChannel::PointSize),
                    &title,
                    size_scale,
                    domain,
                    explicit_samples,
                    source.point_size_label_format_spec(),
                    layout_cursor,
                    request,
                    scope,
                    binding,
                    snap,
                )?;
            }
        }
    }

    if let Some((values, width_scale)) = source.line_width_spec() {
        if source.line_width_legend_spec() {
            let domain = scales
                .numeric_domain(primary, ScaleChannel::LineWidth, None)
                .or_else(|| source.shared_channel_domain(ScaleChannel::LineWidth))
                .or_else(|| width_scale.get_domain())
                .or_else(|| finite_numeric_domain(values))
                .unwrap_or((0.0, 1.0));
            let title = numeric_title(source.line_width_label_spec(), values)?;
            let fmt = source
                .line_width_label_format_spec()
                .map(|f| f.try_copy().map(std::sync::Arc::new))
                .transpose()?;
            if !should_dedup_full(
                seen_full,
                scales.full_group(primary, ScaleChannel::LineWidth, None),
                "width",
                format!("{width_scale:?}"),
                vec![domain],
                vec![title.try_copy()?],
                vec![fmt],
            ) {
                emit_width_guide_block(
                    &title,
                    width_scale,
                    domain,
                    source.line_width_label_format_spec(),
                    layout_cursor,
                    request,
                    scope,
                    binding,
                    snap,
                )?;
            }
        }
    }

    if let Some(ColorChannel::Numeric { values, unit }) = source.primary_color_spec() {
        let selection = scales.continuous_selection(
            source,
            theme.color_scales(),
            source.primary_color_channel(),
        )?;
        let domain = resolve_numeric_color_domain(
            source,
            Some(scales),
            primary,
            source.primary_color_channel(),
            values,
            &selection,
        )?;
        let title = source.prepare_numeric_color_label(None, values, unit.as_ref())?;
        let fmt_arc = scales
            .color_format(primary, source.primary_color_channel(), None)
            .cloned()
            .or_else(|| source.color_label_format_spec().cloned());
        if !should_dedup_full(
            seen_full,
            scales.full_group(primary, source.primary_color_channel(), None),
            "color_num",
            format!("{selection:?}"),
            vec![domain],
            vec![title.try_copy()?],
            vec![fmt_arc.clone()],
        ) {
            emit_numeric_colorbar_block(
                source.primary_color_channel(),
                &title,
                &selection,
                domain,
                fmt_arc.as_deref(),
                None,
                1.0,
                layout_cursor,
                request,
                scope,
                binding,
                snap,
            )?;
        }
    } else if include_native_color
        && matches!(
            source.kind(),
            crate::spec::PlotKind::Heatmap | crate::spec::PlotKind::Beeswarm
        )
    {
        if let Some(col) = source.color_col() {
            if let Some(crate::data::DataColumn::Numeric(values)) = source.data_column(col) {
                let concrete = if source.kind() == crate::spec::PlotKind::Heatmap {
                    ScaleChannel::FillColor
                } else {
                    ScaleChannel::PointColor
                };
                let selection =
                    scales.continuous_selection(source, theme.color_scales(), concrete)?;
                let domain = resolve_numeric_color_domain(
                    source,
                    Some(scales),
                    primary,
                    concrete,
                    values,
                    &selection,
                )?;
                let title = source.prepare_color_label(None)?;
                let fmt_arc = scales
                    .color_format(primary, concrete, None)
                    .cloned()
                    .or_else(|| source.color_label_format_spec().cloned());
                if !should_dedup_full(
                    seen_full,
                    scales.full_group(primary, concrete, None),
                    "color_num",
                    format!("{selection:?}"),
                    vec![domain],
                    vec![title.try_copy()?],
                    vec![fmt_arc.clone()],
                ) {
                    emit_numeric_colorbar_block(
                        concrete,
                        &title,
                        &selection,
                        domain,
                        fmt_arc.as_deref(),
                        None,
                        1.0,
                        layout_cursor,
                        request,
                        scope,
                        binding,
                        snap,
                    )?;
                }
            }
        }
    }

    if let Some(ColorChannel::Categorical(cats)) = source.primary_color_spec() {
        let title = source.prepare_categorical_color_label(None, cats)?;
        let channel = scales
            .categorical_channel(primary, source.primary_color_channel(), None)
            .ok_or_else(|| {
                Error::Render("categorical point_color mapping was not prepared".into())
            })?;
        if !channel.entries().is_empty()
            && !should_dedup_full(
                seen_full,
                scales.full_group(primary, source.primary_color_channel(), None),
                "color_cat",
                channel.dedup_signature(),
                Vec::new(),
                vec![title.try_copy()?],
                Vec::new(),
            )
        {
            let use_auxiliary_point_shape = channel.colors_arc().uses_auxiliary_cue()
                && crate::orchestrator::registration::scatter_auxiliary_shape_allowed(
                    source, theme,
                );
            emit_categorical_color_block(
                ScaleGuide::new(binding.owner.layer_slot, source.primary_color_channel()),
                channel,
                use_auxiliary_point_shape,
                source
                    .payload
                    .path_color
                    .is_some()
                    .then_some(PaintGuideMaterial::Line),
                &title,
                layout_cursor,
                theme,
                request,
                scope,
                snap,
            )?;
        }
    }

    if let Some(ColorChannel::Components { values, scale, .. }) = source.primary_color_spec() {
        let mut domains = scale.train_numeric_domains(values, 0..values[0].len())?;
        for (idx, dom) in domains.iter_mut().enumerate() {
            if let Some(shared) = scales
                .numeric_domain(primary, ScaleChannel::PointColor, Some(idx))
                .or_else(|| {
                    source.shared_channel_domain_for(primary, ScaleChannel::PointColor, Some(idx))
                })
            {
                *dom = shared;
            }
        }
        let titles = source.prepare_component_color_labels(None, values, scale)?;
        let formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>> = (0
            ..scale.arity())
            .map(|idx| {
                if let Some(format) =
                    scales.color_format(primary, ScaleChannel::PointColor, Some(idx))
                {
                    return Ok(Some(format.clone()));
                }
                source
                    .component_color_format_spec(idx)
                    .map(|f| f.try_copy().map(std::sync::Arc::new))
                    .transpose()
            })
            .collect::<Result<_>>()?;
        if !should_dedup_full(
            seen_full,
            scales.full_group(primary, ScaleChannel::PointColor, None),
            "color_comp",
            format!("{scale:?}"),
            domains.clone(),
            titles.clone(),
            formats.clone(),
        ) {
            emit_component_color_block(
                scale,
                &domains,
                &titles,
                &formats,
                root_height,
                layout_cursor,
                theme,
                request,
                scope,
                binding,
                snap,
            )?;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits scoped channel guides for an AuthoredLayer overlay using host EffectiveScaleOverrides"
)]
fn emit_authored_layer_channel_guides(
    host: &PlotDescription,
    host_scales: &crate::orchestrator::registration::EffectiveScaleOverrides,
    slot: crate::elements::LayerSlot,
    guides: crate::orchestrator::scientific_overlay::stat::GuideViews<'_>,
    root_height: f64,
    layout_cursor: &mut GuideColumnCursor,
    seen_full: &mut Vec<EmittedFullGuide<'_>>,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let layer = guides.layer;
    for (index, (values, size_scale)) in guides.sizes().enumerate() {
        let domain = host_scales
            .numeric_domain(slot, ScaleChannel::PointSize, None)
            .or_else(|| size_scale.get_domain())
            .or_else(|| finite_numeric_domain(values))
            .unwrap_or((0.0, 1.0));
        let title = crate::Text::new(values.name());
        if !should_dedup_full(
            seen_full,
            host_scales.full_group(slot, ScaleChannel::PointSize, None),
            "size",
            FullMapping::Size(size_scale.clone(), None),
            vec![domain],
            vec![title.try_copy()?],
            vec![None],
        ) {
            let guide = ScaleGuide::new(slot, ScaleChannel::PointSize);
            emit_size_guide_block(
                if index == 0 {
                    guide
                } else {
                    guide.component(index)
                },
                &title,
                size_scale,
                domain,
                None,
                None,
                layout_cursor,
                request,
                scope,
                binding,
                snap,
            )?;
        }
    }
    if let Some((values, width_scale)) = layer.line_width.as_ref() {
        let domain = host_scales
            .numeric_domain(slot, ScaleChannel::LineWidth, None)
            .or_else(|| width_scale.get_domain())
            .or_else(|| finite_numeric_domain(values))
            .unwrap_or((0.0, 1.0));
        let title = crate::Text::new(values.name());
        if !should_dedup_full(
            seen_full,
            host_scales.full_group(slot, ScaleChannel::LineWidth, None),
            "width",
            format!("{width_scale:?}"),
            vec![domain],
            vec![title.try_copy()?],
            vec![None],
        ) {
            emit_width_guide_block(
                &title,
                width_scale,
                domain,
                None,
                layout_cursor,
                request,
                scope,
                binding,
                snap,
            )?;
        }
    }
    if let Some(ch) = layer.point_color.as_ref() {
        match ch {
            ColorChannel::Numeric { values, unit } => {
                let selection = if let Some(scale) =
                    host_scales.continuous_scale(slot, ScaleChannel::PointColor)
                {
                    scale.clone()
                } else {
                    match layer
                        .continuous_color_scale
                        .as_ref()
                        .or_else(|| host.continuous_color_scale_spec())
                    {
                        Some(scale) => scale.resolved_in(theme.color_scales())?,
                        None => crate::theme::ContinuousColorScale::sequential(None, None)?
                            .resolved_in(theme.color_scales())?,
                    }
                };
                let domain = resolve_numeric_color_domain(
                    host,
                    Some(host_scales),
                    slot,
                    ScaleChannel::PointColor,
                    values,
                    &selection,
                )?;
                let unit = unit.as_ref().or_else(|| values.get_unit());
                let title = PlotDescription::automatic_color_title(
                    host.get_labels(),
                    Some(values.raw_name()),
                    unit,
                )?;
                let fmt_arc = host_scales
                    .color_format(slot, ScaleChannel::PointColor, None)
                    .cloned();
                if !should_dedup_full(
                    seen_full,
                    host_scales.full_group(slot, ScaleChannel::PointColor, None),
                    "color_num",
                    format!("{selection:?}"),
                    vec![domain],
                    vec![title.try_copy()?],
                    vec![fmt_arc.clone()],
                ) {
                    emit_numeric_colorbar_block(
                        ScaleChannel::PointColor,
                        &title,
                        &selection,
                        domain,
                        fmt_arc.as_deref(),
                        None,
                        1.0,
                        layout_cursor,
                        request,
                        scope,
                        binding,
                        snap,
                    )?;
                }
            }
            ColorChannel::Categorical(cats) => {
                let title = PlotDescription::automatic_color_title(
                    host.get_labels(),
                    Some(cats.name()),
                    None,
                )?;
                let channel = host_scales
                    .categorical_channel(slot, ScaleChannel::PointColor, None)
                    .ok_or_else(|| {
                        Error::Render(
                            "authored layer categorical color mapping was not prepared".into(),
                        )
                    })?;
                if !channel.entries().is_empty()
                    && !should_dedup_full(
                        seen_full,
                        host_scales.full_group(slot, ScaleChannel::PointColor, None),
                        "color_cat",
                        channel.dedup_signature(),
                        Vec::new(),
                        vec![title.try_copy()?],
                        Vec::new(),
                    )
                {
                    emit_categorical_color_block(
                        ScaleGuide::new(slot, ScaleChannel::PointColor),
                        channel,
                        false,
                        None,
                        &title,
                        layout_cursor,
                        theme,
                        request,
                        scope,
                        snap,
                    )?;
                }
            }
            ColorChannel::Components { values, scale, .. } => {
                let mut domains = scale.train_numeric_domains(values, 0..values[0].len())?;
                for (idx, dom) in domains.iter_mut().enumerate() {
                    if let Some(shared) =
                        host_scales.numeric_domain(slot, ScaleChannel::PointColor, Some(idx))
                    {
                        *dom = shared;
                    }
                }
                let titles = PlotDescription::automatic_component_color_titles(
                    host.get_labels(),
                    values,
                    scale,
                )?;
                let formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>> =
                    (0..scale.arity())
                        .map(|idx| {
                            host_scales
                                .color_format(slot, ScaleChannel::PointColor, Some(idx))
                                .cloned()
                        })
                        .collect();
                if !should_dedup_full(
                    seen_full,
                    host_scales.full_group(slot, ScaleChannel::PointColor, None),
                    "color_comp",
                    format!("{scale:?}"),
                    domains.clone(),
                    titles.clone(),
                    formats.clone(),
                ) {
                    emit_component_color_block(
                        scale,
                        &domains,
                        &titles,
                        &formats,
                        root_height,
                        layout_cursor,
                        theme,
                        request,
                        scope,
                        binding,
                        snap,
                    )?;
                }
            }
            ColorChannel::Fixed(_) | ColorChannel::Literal(_) => {}
        }
    }
    if let Some(preparations) = host_scales.paint_mappings(slot) {
        for (_, mapping) in preparations.ordered() {
            let Some(guide) = mapping.guide() else {
                continue;
            };
            emit_prepared_paint_guide(
                host,
                host_scales,
                slot,
                guide,
                layout_cursor,
                seen_full,
                theme,
                request,
                scope,
                binding,
                snap,
            )?;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders one paint mapping channel guide block"
)]
fn emit_prepared_paint_guide(
    host: &PlotDescription,
    host_scales: &crate::orchestrator::registration::EffectiveScaleOverrides,
    slot: crate::elements::LayerSlot,
    guide: &PreparedPaintGuide,
    layout_cursor: &mut GuideColumnCursor,
    seen_full: &mut Vec<EmittedFullGuide<'_>>,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    if let Some(channel) = &guide.categorical {
        if channel.entries().is_empty() {
            return Ok(());
        }
        if !should_dedup_full(
            seen_full,
            host_scales.full_group(slot, guide.channel, Some(guide.component)),
            "color_cat_paint",
            format!("{}:{}", guide.property.as_str(), channel.dedup_signature()),
            Vec::new(),
            vec![guide.title.try_copy()?],
            Vec::new(),
        ) {
            emit_categorical_color_block(
                ScaleGuide::new(slot, guide.channel).component(guide.component),
                channel,
                false,
                Some(guide.material),
                &guide.title,
                layout_cursor,
                theme,
                request,
                scope,
                snap,
            )?;
        }
    } else if let Some(ContinuousPaintGuide {
        selection,
        domain,
        alpha,
    }) = &guide.continuous
    {
        let format = host_scales
            .color_format(slot, guide.channel, Some(guide.component))
            .cloned()
            .or_else(|| host_scales.color_format(slot, guide.channel, None).cloned())
            .or_else(|| host.color_label_format_spec().cloned());
        if !should_dedup_full(
            seen_full,
            host_scales.full_group(slot, guide.channel, Some(guide.component)),
            "color_num_paint",
            format!(
                "{}:{selection:?}:{}:{}",
                guide.property.as_str(),
                domain.0.to_bits(),
                domain.1.to_bits()
            ),
            vec![*domain],
            vec![guide.title.try_copy()?],
            vec![format.clone()],
        ) {
            emit_numeric_colorbar_block(
                guide.channel,
                &guide.title,
                selection,
                *domain,
                format.as_deref(),
                Some(guide.component),
                *alpha,
                layout_cursor,
                request,
                scope,
                binding,
                snap,
            )?;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders one bubble size guide block"
)]
fn emit_size_guide_block(
    guide: ScaleGuide,
    title: &crate::Text,
    size_scale: &crate::scales::SizeScale,
    domain: (f64, f64),
    explicit_samples: Option<&[f64]>,
    format: Option<&crate::numeric::format::NumericFormat>,
    layout_cursor: &mut GuideColumnCursor,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let auto_reps;
    let reps: &[f64] = if let Some(samples) = explicit_samples {
        samples
    } else {
        auto_reps = crate::scales::channels::representative_values(domain);
        &auto_reps
    };
    let (base_x, numbers, key) = layout_cursor.start_block(
        title,
        Key::Size(size_scale, domain, reps),
        guide,
        request,
        scope,
        snap,
        || format_guide_values(binding, NumericRole::PointSizeLabels, domain, format, reps),
    )?;
    let cursor_y = &mut layout_cursor.cursor_y;

    let max_r = size_scale.radius_range().1.max(4.0);
    for (index, (&val, (offset, label))) in reps.iter().zip(key.labels).enumerate() {
        let r = size_scale.map(val, domain);
        let cy = *cursor_y - offset;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped positive CSS pixel radius"
        )]
        let p_style = PointStyle {
            color: Color::rgb(70, 110, 150),
            radius: r.round().max(1.0) as u32,
            outline: None,
            shape: crate::style::PointShape::Circle,
        };
        if r > 0.0 {
            snap.unclipped_points
                .push((Point2D::new(base_x + max_r, cy), p_style));
        }
        if let Some(placed) = label {
            snap.push_guide_text(
                numbers.guide.number(index),
                placed.shifted(base_x + key.label_x, cy),
            )?;
        }
    }
    *cursor_y -= key.height;
    layout_cursor.finish_numbers(numbers, snap)?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders one line width guide block"
)]
fn emit_width_guide_block(
    title: &crate::Text,
    width_scale: &crate::scales::WidthScale,
    domain: (f64, f64),
    format: Option<&crate::numeric::format::NumericFormat>,
    layout_cursor: &mut GuideColumnCursor,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let reps = crate::scales::channels::representative_values(domain);
    let (base_x, numbers, key) = layout_cursor.start_block(
        title,
        Key::Width(width_scale, domain, &reps),
        ScaleGuide::new(binding.owner.layer_slot, ScaleChannel::LineWidth),
        request,
        scope,
        snap,
        || format_guide_values(binding, NumericRole::LineWidthLabels, domain, format, &reps),
    )?;
    let cursor_y = &mut layout_cursor.cursor_y;

    for (index, (&val, (offset, label))) in reps.iter().zip(key.labels).enumerate() {
        let w = width_scale.map(val, domain);
        let cy = *cursor_y - offset;
        #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
        let l_style = solid_line(Color::rgb(60, 90, 130), w as f32);
        snap.unclipped_lines.push((
            vec![
                Point2D::new(base_x, cy),
                Point2D::new(base_x + 2. * key.em, cy),
            ],
            l_style,
        ));
        if let Some(placed) = label {
            snap.push_guide_text(
                numbers.guide.number(index),
                placed.shifted(base_x + key.label_x, cy),
            )?;
        }
    }
    *cursor_y -= key.height;
    layout_cursor.finish_numbers(numbers, snap)?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "renders one continuous paint guide block with native scale colors and effective alpha"
)]
fn emit_numeric_colorbar_block(
    channel: ScaleChannel,
    title: &crate::Text,
    selection: &crate::theme::ContinuousColorScale,
    domain: (f64, f64),
    format: Option<&crate::numeric::format::NumericFormat>,
    component: Option<usize>,
    alpha: f64,
    layout_cursor: &mut GuideColumnCursor,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let (reps, fracs) = crate::decorations::legend::descriptor::domain_tick_values_and_fractions(
        domain,
        selection.get_center(),
        Some(selection),
    )?;
    let mut scale_guide = ScaleGuide::new(binding.owner.layer_slot, channel);
    if let Some(component) = component {
        scale_guide = scale_guide.component(component);
    }
    let (base_x, numbers, key) = layout_cursor.start_block(
        title,
        Key::Color(&fracs),
        scale_guide,
        request,
        scope,
        snap,
        || format_guide_values(binding, NumericRole::ContinuousColor, domain, format, &reps),
    )?;
    let cursor_y = &mut layout_cursor.cursor_y;
    let resolved_color = crate::theme::ContinuousColors::selected(domain, selection)?;
    let bar_h = key.span;
    let bar = crate::decorations::legend::ColorbarStyle::new(request, key.em)?;
    let bar_w = bar.thickness;
    let bar_top = *cursor_y - key.inset;
    let bar_bot = bar_top - bar_h;
    let mut block = |f0: f64, f1: f64, fill| {
        let sy0 = bar_bot + f0 * bar_h;
        let sy1 = bar_bot + f1 * bar_h;
        snap.unclipped_polygons.push((
            vec![
                Point2D::new(base_x, sy0),
                Point2D::new(base_x + bar_w, sy0),
                Point2D::new(base_x + bar_w, sy1),
                Point2D::new(base_x, sy1),
            ],
            fill,
        ));
    };
    let alpha = alpha.clamp(0.0, 1.0);
    match resolved_color.guide_paint([])? {
        crate::theme::ColorbarPaint::Bins(blocks) => {
            for &(f0, f1, paint) in blocks.iter() {
                let paint = paint
                    .alpha((paint.get_alpha() * alpha).clamp(0.0, 1.0))
                    .unwrap_or(paint);
                block(f0, f1, FillStyle::tile(paint));
            }
        }
        crate::theme::ColorbarPaint::Gradient(stops)
            if domain.0.total_cmp(&domain.1).is_eq() && !selection.has_transparency() =>
        {
            // Keep the established opaque constant swatch geometry. A
            // translucent swatch needs a single fill to avoid seams.
            let color = stops[0].color();
            let paint = color
                .alpha((color.get_alpha() * alpha).clamp(0.0, 1.0))
                .unwrap_or(color);
            for i in 0..24 {
                block(
                    f64::from(i) / 24.,
                    f64::from(i + 1) / 24.,
                    FillStyle::new(paint, paint, 0.),
                );
            }
        }
        crate::theme::ColorbarPaint::Gradient(mut stops) => {
            if alpha < 1.0 {
                let stops = Arc::make_mut(&mut stops);
                for stop in stops {
                    stop.scale_alpha(alpha);
                }
            }
            let rect = PixelRect::new(base_x, base_x + bar_w, bar_bot, bar_top);
            let start = Point2D::new(base_x + 0.5 * bar_w, bar_bot);
            let end = Point2D::new(base_x + 0.5 * bar_w, bar_top);
            snap.unclipped_gradients.push((rect, start, end, stops));
        }
    }
    let extremes = selection.get_extremes();
    if let Some(under) = extremes.under {
        let cap_h = 6.0_f64;
        let bot = bar_bot;
        snap.unclipped_polygons.push((
            vec![
                Point2D::new(base_x, bot - 1.0),
                Point2D::new(base_x + bar_w, bot - 1.0),
                Point2D::new(base_x + 0.5 * bar_w, bot - 1.0 - cap_h),
            ],
            FillStyle::new(under, under, 0.0),
        ));
    }
    if let Some(over) = extremes.over {
        let cap_h = 6.0_f64;
        let top = bar_top;
        snap.unclipped_polygons.push((
            vec![
                Point2D::new(base_x, top + 1.0),
                Point2D::new(base_x + bar_w, top + 1.0),
                Point2D::new(base_x + 0.5 * bar_w, top + 1.0 + cap_h),
            ],
            FillStyle::new(over, over, 0.0),
        ));
    }

    for (index, (offset, label)) in key.labels.into_iter().enumerate() {
        if let Some((points, stroke)) =
            bar.tick(Point2D::new(base_x + bar_w, *cursor_y - offset), false)
        {
            snap.unclipped_lines.push((points.to_vec(), stroke));
        }
        if let Some(placed) = label {
            snap.push_guide_text(
                numbers.guide.number(index),
                placed.shifted(base_x + key.label_x, *cursor_y - offset),
            )?;
        }
    }
    *cursor_y -= key.height;
    layout_cursor.finish_numbers(numbers, snap)?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "renders one categorical paint material guide block from resolved local members and raw-key slots"
)]
fn emit_categorical_color_block(
    guide: ScaleGuide,
    channel: &PreparedCategoryChannel,
    use_auxiliary_point_shape: bool,
    material: Option<PaintGuideMaterial>,
    title: &crate::Text,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let entries = channel.entries();
    let resolved_cat_labels = channel.labels();
    if entries.is_empty() {
        return Ok(());
    }
    let em = label_style(theme, 0.8)?.get_font_size();
    let swatch = 0.7 * em;
    let gap = 0.3 * em;
    let heading = channel_titles::generated_title(title, 0.85, guide, request, scope, snap)?;
    let title_height = channel_titles::label_height(heading.as_ref())?;
    let mut height = if heading.is_some() {
        title_height + gap
    } else {
        0.
    };
    let mut rows = Vec::new();
    crate::data::source::reserve_source(&mut rows, resolved_cat_labels.len())?;
    for label in resolved_cat_labels {
        let placed = plan_label(
            request,
            theme,
            scope,
            label,
            0.8,
            Point2D::new(0., 0.),
            TextAnchor::Start,
            0.,
        )?;
        let h = channel_titles::label_height(placed.as_ref())?.max(swatch);
        rows.push((height + 0.5 * h, placed));
        height += h + gap;
    }
    height += 0.5 * em;
    let mut base_x = layout_cursor.reserve(height, snap, scope)?;
    let cursor_y = layout_cursor.cursor_y;
    let label_x = swatch + 0.4 * em;
    if let Some(placed) = heading {
        let body = channel_titles::row_width(&rows, label_x)?;
        let (title_dx, body_dx) = channel_titles::heading_offsets(&placed, body);
        snap.push_guide_text(
            guide.title(),
            placed.shifted(base_x + title_dx, cursor_y - 0.5 * title_height),
        )?;
        base_x += body_dx;
    }
    for (entry, (offset, placed)) in entries.iter().zip(rows) {
        let (red, green, blue) = channel.colors_arc().color_at(entry.slot)?;
        let col = Color::rgb(red, green, blue).with_alpha(channel.key_alpha);
        let cy = cursor_y - offset;
        let half = 0.5 * swatch;
        match material {
            None | Some(PaintGuideMaterial::Fill) if use_auxiliary_point_shape => {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "positive legend swatch half-size in CSS pixels"
                )]
                let radius = half.round().max(1.0) as u32;
                snap.unclipped_points.push((
                    Point2D::new(base_x + half, cy),
                    PointStyle {
                        color: col,
                        radius,
                        shape: CategoryColors::auxiliary_point_shape(entry.slot),
                        outline: None,
                    },
                ));
            }
            Some(PaintGuideMaterial::Line) => {
                snap.unclipped_lines.push((
                    vec![Point2D::new(base_x, cy), Point2D::new(base_x + swatch, cy)],
                    solid_line(col, 2.0),
                ));
            }
            Some(PaintGuideMaterial::PointOutline) => {
                snap.unclipped_polygons.push((
                    vec![
                        Point2D::new(base_x, cy - half),
                        Point2D::new(base_x + swatch, cy - half),
                        Point2D::new(base_x + swatch, cy + half),
                        Point2D::new(base_x, cy + half),
                    ],
                    FillStyle::new(Color::TRANSPARENT, col, 1.5),
                ));
            }
            None | Some(PaintGuideMaterial::Fill) => {
                snap.unclipped_polygons.push((
                    vec![
                        Point2D::new(base_x, cy - half),
                        Point2D::new(base_x + swatch, cy - half),
                        Point2D::new(base_x + swatch, cy + half),
                        Point2D::new(base_x, cy + half),
                    ],
                    FillStyle::new(col, col, 0.0),
                ));
            }
        }
        if let Some(placed) = placed {
            snap.push_guide_text(
                LayoutTextSlot::Scale(
                    guide,
                    GuideText::Label(crate::guides::GuideTextRole::Entry, entry.slot),
                ),
                placed.shifted(base_x + label_x, cy),
            )?;
        }
    }
    layout_cursor.cursor_y -= height;
    Ok(())
}

fn component_anchor(fraction: f64) -> TextAnchor {
    if fraction <= 0. {
        TextAnchor::Start
    } else if fraction >= 1. {
        TextAnchor::End
    } else {
        TextAnchor::Middle
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "renders bivariate 2D or multi-bar 3+ component color key block"
)]
fn emit_component_color_block(
    scale: &crate::scales::ComponentColorScale,
    domains: &[(f64, f64)],
    titles: &[crate::Text],
    formats: &[Option<std::sync::Arc<crate::numeric::format::NumericFormat>>],
    root_height: f64,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<(), fit::PlanError> {
    let guide = ScaleGuide::new(binding.owner.layer_slot, ScaleChannel::PointColor);
    let resolved = scale.prepare(domains, Some(theme.color_scales()))?;
    let comp_fmt = |idx: usize| -> Option<&crate::numeric::format::NumericFormat> {
        formats.get(idx).and_then(Option::as_deref)
    };
    let mut numbers = Vec::new();
    crate::data::source::reserve_source(&mut numbers, scale.arity())?;
    let mut positions = Vec::new();
    crate::data::source::reserve_source(&mut positions, scale.arity())?;
    let mut height = 0.;
    for (index, &dom) in domains.iter().enumerate().take(scale.arity()) {
        let selection = scale.get_scales().map(|scales| &scales[index]);
        let (values, fractions) =
            crate::decorations::legend::descriptor::domain_tick_values_and_fractions(
                dom,
                selection.and_then(crate::scales::ContinuousColorScale::get_center),
                selection,
            )?;
        positions.push(fractions);
        let set = format_guide_values(
            binding,
            NumericRole::ContinuousColor,
            dom,
            comp_fmt(index),
            &values,
        )?;
        let member = layout_cursor.measure_numbers(
            guide.component(index),
            set,
            if scale.arity() == 2 { 0.72 } else { 0.68 },
            request,
            scope,
        )?;
        height += member.height;
        numbers.push(member);
    }
    // A ramp must be wide enough for both endpoint values at their
    // own precision. Keep them attached to the ends when type grows.
    let bivariate = scale.arity() == 2;
    let factor = if bivariate { 0.72 } else { 0.68 };
    let em = label_style(theme, factor)?.get_font_size();
    let mut row = 1.5 * em;
    let mut span = 5. * em;
    let measure =
        |text: &str, factor: f64, row: &mut f64| -> std::result::Result<_, fit::PlanError> {
            let label = plan_label(
                request,
                theme,
                scope,
                text,
                factor,
                Point2D::new(0., 0.),
                TextAnchor::Start,
                0.,
            )?;
            *row = row.max(channel_titles::label_height(label.as_ref())? + 0.25 * em);
            Ok(label.map_or(0., |l| l.plan.occupied_size().0))
        };
    for (i, member) in numbers.iter().enumerate() {
        let mut previous: Option<(f64, f64)> = None;
        for (label, &fraction) in member.set.labels.iter().zip(&positions[i]) {
            let width = measure(label, factor, &mut row)?;
            let (before, after) = if bivariate && i == 1 {
                (0.5 * row, 0.5 * row)
            } else {
                match component_anchor(fraction) {
                    TextAnchor::Start => (0., width),
                    TextAnchor::End => (width, 0.),
                    TextAnchor::Middle => (width / 2., width / 2.),
                }
            };
            if let Some((prev, extent)) = previous {
                let need = (extent + before + 0.5 * em) / (fraction - prev);
                if fraction <= prev || !need.is_finite() {
                    return Err(scope
                        .failure(
                            fit::FitKind::LegendOrGuide,
                            "component colorbar labels have no usable separation",
                        )
                        .into());
                }
                span = span.max(need);
            }
            previous = Some((fraction, after));
        }
    }
    if let Some(mode) = scale.get_combination() {
        if bivariate {
            measure(&format!("mode: {}", mode.as_str()), 0.70, &mut row)?;
        } else {
            measure(&format!("combine: {}", mode.as_str()), 0.80, &mut row)?;
        }
    }
    let mut headings = Vec::new();
    crate::data::source::reserve_source(&mut headings, numbers.len())?;
    for (i, member) in numbers.iter().enumerate() {
        let title_factor = match (bivariate, i) {
            (true, 0) => 0.76,
            (true, _) => 0.78,
            (false, _) => 0.74,
        };
        let title = channel_titles::generated_title(
            &titles[i],
            title_factor,
            member.guide,
            request,
            scope,
            snap,
        )?;
        if let Some(placed) = &title {
            span = span.max(placed.plan.occupied_size().0);
            row = row.max(channel_titles::label_height(Some(placed))? + 0.25 * em);
        }
        headings.push(title);
    }
    let heading_at = |idx: usize, x: f64, y: f64| {
        headings[idx].as_ref().map(|text| {
            let (dx, _) = channel_titles::heading_offsets(text, span);
            text.shifted(x + dx, y)
        })
    };
    let bar = crate::decorations::legend::ColorbarStyle::new(theme, em)?;
    let bar_h = bar.thickness;
    let ticks = if bivariate && scale.get_shape() == Some(crate::scales::TableShape::Circle) {
        0.
    } else {
        bar.outward
    };
    // A hidden heading occupies no row, including when checking for a column break.
    let title_row = |idx: usize| if headings[idx].is_some() { row } else { 0. };
    if bivariate {
        height += span + ticks + 3. * row + title_row(0) + title_row(1);
    } else {
        height += row;
        for k in 0..numbers.len() {
            height += 1.5 * row + bar_h + ticks + title_row(k);
        }
    }
    let base_x = layout_cursor.reserve(height, snap, scope)?;
    layout_cursor.col_width = layout_cursor.col_width.max(span + 4. + CHANNEL_GUIDE_INSET);
    let cursor_y = layout_cursor.cursor_y;
    if scale.arity() == 2 {
        let is_circle = scale.get_shape() == Some(crate::scales::TableShape::Circle);
        let (nx, ny) = match (scale.get_lut(), scale.get_sampling()) {
            (Some(lut), Some(crate::scales::TableSampling::Cells)) => (lut.cols(), lut.rows()),
            _ => (16, 16),
        };
        let key_size = span;
        let kx0 = base_x + 4.0;
        let ky0 = cursor_y - key_size - 0.5 * row - title_row(1);
        if let Some(placed) = heading_at(1, kx0, ky0 + key_size + row) {
            snap.push_guide_text(numbers[1].guide.title(), placed)?;
        }
        let columns = resolved.guide_axis(0, nx)?;
        let rows = resolved.guide_axis(1, ny)?;
        let mut circle_polys = Vec::new();
        let capacity = columns
            .len()
            .checked_mul(rows.len())
            .ok_or_else(|| Error::Render("bivariate key dimensions overflow".into()))?;
        crate::data::source::reserve_source(
            if is_circle {
                &mut circle_polys
            } else {
                &mut snap.unclipped_polygons
            },
            capacity,
        )?;
        for &(v0, v1, vy) in &rows {
            for &(u0, u1, ux) in &columns {
                crate::operation::checkpoint()?;
                let (mut u, mut v) = (ux, vy);
                if is_circle {
                    let nearest_u = 0.5_f64.clamp(u0, u1);
                    let nearest_v = 0.5_f64.clamp(v0, v1);
                    if (nearest_u - 0.5).hypot(nearest_v - 0.5) > 0.5 {
                        continue;
                    }
                    let dist = (u - 0.5).hypot(v - 0.5);
                    if dist > 0.5 {
                        let s = 0.499_999 / dist;
                        u = 0.5 + (u - 0.5) * s;
                        v = 0.5 + (v - 0.5) * s;
                    }
                }
                let Some(c) = resolved.sample_guide_2d(u, v)? else {
                    continue;
                };
                let x0 = kx0 + u0 * key_size;
                let x1 = kx0 + u1 * key_size;
                let y0 = ky0 + v0 * key_size;
                let y1 = ky0 + v1 * key_size;
                let poly = (
                    vec![
                        Point2D::new(x0, y0),
                        Point2D::new(x1, y0),
                        Point2D::new(x1, y1),
                        Point2D::new(x0, y1),
                    ],
                    FillStyle::new(c, c, 0.0),
                );
                if is_circle {
                    circle_polys.push(poly);
                } else {
                    snap.unclipped_polygons.push(poly);
                }
            }
        }
        if is_circle && !circle_polys.is_empty() {
            let cx = kx0 + key_size * 0.5;
            let cy_svg = root_height - (ky0 + key_size * 0.5);
            let r = key_size * 0.5;
            let circle_d = format!(
                "M {:.6} {:.6} A {:.6} {:.6} 0 1 0 {:.6} {:.6} A {:.6} {:.6} 0 1 0 {:.6} {:.6} Z",
                cx - r,
                cy_svg,
                r,
                r,
                cx + r,
                cy_svg,
                r,
                r,
                cx - r,
                cy_svg
            );
            let circle = crate::elements::Path2D::circle(cx, cy_svg, r)?;
            snap.clipped_guide_polygons
                .push((FrozenPath::exact(circle, circle_d), circle_polys));
        }
        let frame_style = solid_line(Color::rgb(60, 60, 60), 0.9);
        if is_circle {
            let cx = kx0 + key_size * 0.5;
            let cy = ky0 + key_size * 0.5;
            let r = key_size * 0.5;
            let ring: Vec<Point2D> = (0..=48)
                .map(|k| {
                    let a = std::f64::consts::TAU * (f64::from(k) / 48.0);
                    Point2D::new(cx + r * a.cos(), cy + r * a.sin())
                })
                .collect();
            snap.unclipped_lines.push((ring, frame_style));
        } else {
            snap.unclipped_lines.push((
                vec![
                    Point2D::new(kx0, ky0),
                    Point2D::new(kx0 + key_size, ky0),
                    Point2D::new(kx0 + key_size, ky0 + key_size),
                    Point2D::new(kx0, ky0 + key_size),
                    Point2D::new(kx0, ky0),
                ],
                frame_style,
            ));
        }
        // Project each component independently on its own axis.
        for (idx, lab) in numbers[0].set.labels.iter().enumerate() {
            let fraction = positions[0][idx];
            let tx = kx0 + fraction * key_size;
            let anchor = component_anchor(fraction);
            if !is_circle {
                if let Some((line, style)) = bar.tick(Point2D::new(tx, ky0), true) {
                    snap.unclipped_lines.push((line.to_vec(), style));
                }
            }
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                lab,
                0.72,
                Point2D::new(tx, ky0 - ticks - row * 0.6),
                anchor,
                0.0,
            )? {
                snap.push_guide_text(numbers[0].guide.number(idx), placed)?;
            }
        }
        if let Some(placed) = heading_at(0, kx0, ky0 - ticks - row * 1.6) {
            snap.push_guide_text(numbers[0].guide.title(), placed)?;
        }
        for (idx, lab) in numbers[1].set.labels.iter().enumerate() {
            let ty = ky0 + positions[1][idx] * key_size;
            if !is_circle {
                if let Some((line, style)) = bar.tick(Point2D::new(kx0 + key_size, ty), false) {
                    snap.unclipped_lines.push((line.to_vec(), style));
                }
            }
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                lab,
                0.72,
                Point2D::new(kx0 + key_size + ticks + 4.0, ty),
                TextAnchor::Start,
                0.0,
            )? {
                snap.push_guide_text(numbers[1].guide.number(idx), placed)?;
            }
        }
        if let Some(mode) = scale.get_combination() {
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                &format!("mode: {}", mode.as_str()),
                0.70,
                Point2D::new(kx0, ky0 - ticks - row * 1.6 - title_row(0)),
                TextAnchor::Start,
                0.0,
            )? {
                snap.push_guide_text(LayoutTextSlot::Scale(guide, GuideText::Combination), placed)?;
            }
        }
        layout_cursor.cursor_y = ky0 - ticks - row * 2.5 - title_row(0);
        for set in numbers {
            layout_cursor.finish_numbers(set, snap)?;
        }
    } else if let crate::scales::components::ResolvedComponentScale::Combine {
        scales: comp_scales,
        mode,
        ..
    } = &resolved
    {
        // 3+ component combination: explicit per-component ramps + formula label (never 1 scalar bar!).
        let mut cy = cursor_y;
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            &format!("combine: {}", mode.as_str()),
            0.80,
            Point2D::new(base_x, cy - 0.5 * row),
            TextAnchor::Start,
            0.0,
        )? {
            snap.push_guide_text(LayoutTextSlot::Scale(guide, GuideText::Combination), placed)?;
            cy -= row;
        }
        let bar_w = span;
        for (k, (rc, member)) in comp_scales.iter().zip(numbers).enumerate() {
            if let Some(placed) = heading_at(k, base_x, cy - 0.5 * row) {
                snap.push_guide_text(member.guide.title(), placed)?;
                cy -= row;
            }
            // Use the same projected stop and boundary positions as a
            // standalone colorbar, including cropped domains and alpha.
            match rc.guide_paint([])? {
                crate::theme::ColorbarPaint::Gradient(stops) => {
                    let rect = PixelRect::new(base_x, base_x + bar_w, cy - bar_h, cy);
                    let middle = cy - 0.5 * bar_h;
                    snap.unclipped_gradients.push((
                        rect,
                        Point2D::new(base_x, middle),
                        Point2D::new(base_x + bar_w, middle),
                        stops,
                    ));
                }
                crate::theme::ColorbarPaint::Bins(blocks) => {
                    for &(t0, t1, paint) in blocks.iter() {
                        let x0 = base_x + t0 * bar_w;
                        let x1 = base_x + t1 * bar_w;
                        snap.unclipped_polygons.push((
                            vec![
                                Point2D::new(x0, cy - bar_h),
                                Point2D::new(x1, cy - bar_h),
                                Point2D::new(x1, cy),
                                Point2D::new(x0, cy),
                            ],
                            FillStyle::tile(paint),
                        ));
                    }
                }
            }
            for (li, lab) in member.set.labels.iter().enumerate() {
                let fraction = positions[k][li];
                let lx = base_x + fraction * bar_w;
                let anchor = component_anchor(fraction);
                if let Some((line, style)) = bar.tick(Point2D::new(lx, cy - bar_h), true) {
                    snap.unclipped_lines.push((line.to_vec(), style));
                }
                if let Some(placed) = plan_label(
                    request,
                    theme,
                    scope,
                    lab,
                    0.68,
                    Point2D::new(lx, cy - bar_h - ticks - row * 0.5),
                    anchor,
                    0.0,
                )? {
                    snap.push_guide_text(member.guide.number(li), placed)?;
                }
            }
            layout_cursor.cursor_y = cy - bar_h - ticks - row * 1.5;
            layout_cursor.finish_numbers(member, snap)?;
            cy = layout_cursor.cursor_y;
        }
    }
    Ok(())
}

/// Extract finite `(min, max)` from a `NumericValues` column.
#[must_use]
pub(crate) fn finite_numeric_domain(values: &crate::NumericValues) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for v in values.iter().flatten() {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

pub(crate) fn resolve_numeric_color_domain(
    source: &PlotDescription,
    scales: Option<&crate::orchestrator::registration::EffectiveScaleOverrides>,
    slot: crate::elements::LayerSlot,
    channel: ScaleChannel,
    values: &crate::NumericValues,
    selection: &crate::theme::ContinuousColorScale,
) -> Result<(f64, f64)> {
    if let Some(shared) = scales
        .and_then(|s| s.numeric_domain(slot, channel, None))
        .or_else(|| source.shared_channel_domain_for(slot, channel, None))
    {
        return Ok(shared);
    }
    if let Some(dom) = selection.get_domain() {
        return Ok(dom.as_pair());
    }
    let finite: Vec<f64> = values.iter().flatten().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return Err(Error::Data(
            "continuous color channel must contain at least one finite value unless an explicit color domain is set"
                .into(),
        ));
    }
    Ok(selection
        .prepared_domain(&finite, "continuous color channel")?
        .as_pair())
}

pub(crate) fn resolve_scatter_color_domain_in(
    source: &PlotDescription,
    scales: Option<&crate::orchestrator::registration::EffectiveScaleOverrides>,
    values: &crate::NumericValues,
    selection: &crate::theme::ContinuousColorScale,
) -> Result<(f64, f64)> {
    resolve_numeric_color_domain(
        source,
        scales,
        crate::elements::LayerSlot::Primary,
        ScaleChannel::PointColor,
        values,
        selection,
    )
}

fn format_guide_values(
    binding: NumericBinding<'_>,
    role: NumericRole,
    range: (f64, f64),
    format: Option<&crate::NumericFormat>,
    values: &[f64],
) -> Result<FormattedSet> {
    if let Some(fmt) = format {
        format_axis_tick_set(
            binding,
            role,
            None,
            DomainInfo::axis(
                range,
                AxisScale::Linear,
                RangeProvenance::Automatic,
                Some(range),
            ),
            fmt,
            values,
            None,
            false,
        )
    } else if matches!(role, NumericRole::ContinuousColor) {
        Ok(FormattedSet {
            labels: crate::numeric::profiles::format_automatic_values(values)?,
            ..Default::default()
        })
    } else {
        Ok(FormattedSet {
            labels: crate::data::source::collect_source(
                values
                    .iter()
                    .map(|&v| crate::layout::panel::format_label(v, false, false, 0)),
            )?,
            ..Default::default()
        })
    }
}
