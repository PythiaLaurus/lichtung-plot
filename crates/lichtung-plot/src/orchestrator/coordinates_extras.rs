//! Measurement and rendering of secondary axes, custom 2D coordinate grids,
//! floating axes, and active numeric aesthetic channel guides (`point_size`,
//! `line_width`, and `Scatter::point_color`).

use crate::builder::PlotDescription;
use crate::coordinates::{
    AxisRef, AxisScale, AxisSide, CoordinateFrame, CoordinateGrid, Coordinates, FloatingAxis,
    SecondaryAxis, SecondaryAxisKind,
};
use crate::layout::{fit, FacetCell, PanelPath, PixelRect, Projection, RangeProvenance};
use crate::numeric::context::{NumericRangeOrigin, NumericRole};
use crate::numeric::source::{
    format_axis_tick_set, format_minor_axis_ticks, AxisRequest, NumericBinding,
};
use crate::render::backend::{
    with_clip, Backend, FillStyle, GradientStop, LineStyle, PlacedText, PlannedTextPlacement,
    Point2D, PointStyle, TextAnchor,
};
use crate::render::geometry::GeometrySnapshot;
use crate::scales::{ColorChannel, ScaleChannel};
use crate::style::LinePattern;
use crate::text::TextRequestContext;
use crate::theme::ResolvedTheme;
use crate::{Color, Error, Result};

const SECONDARY_AXIS_STRIDE_PX: f64 = 64.0;
const CHANNEL_GUIDE_WIDTH_PX: f64 = 112.0;

/// Compute extra inner-panel inset margins `(left, right, bottom, top)` in CSS px
/// needed when a plot declares secondary axes or channel guides.
/// Returns `(0.0, 0.0, 0.0, 0.0)` when none are active so existing `0.3.0` plots
/// remain byte-identical.
#[must_use]
pub(crate) fn extra_gutters_for_panel(
    source: &PlotDescription,
    original_facet: Option<&FacetCell>,
    panel_path: Option<&PanelPath>,
) -> (f64, f64, f64, f64) {
    let mut left = 0.0_f64;
    let mut right = 0.0_f64;
    let mut bottom = 0.0_f64;
    let mut top = 0.0_f64;
    let mut decl_counts = [0_usize; 4];
    let default_path = PanelPath::root();
    let eff_path = panel_path.unwrap_or(&default_path);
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
            .effective_secondary_axis(sec, axis_idx, original_facet, eff_path)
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
    let heights = estimate_channel_guide_heights(source, original_facet, eff_path);
    if !heights.is_empty() {
        right += CHANNEL_GUIDE_WIDTH_PX;
    }
    (left, right, bottom, top)
}

fn layer_matches_panel(
    facet_target: Option<&crate::elements::ViewTarget>,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
) -> bool {
    if let (Some(cell), Some(target)) = (original_facet, facet_target) {
        return target.matches_panel(Some(cell), panel_path);
    }
    true
}

fn estimate_color_channel_height(ch: &ColorChannel) -> Option<f64> {
    match ch {
        ColorChannel::Numeric { .. } => Some(116.0),
        ColorChannel::Categorical(cats) => {
            #[expect(clippy::cast_precision_loss, reason = "bounded categorical count")]
            let n = cats.levels().len().max(1) as f64;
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

fn estimate_channel_guide_heights(
    source: &PlotDescription,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
) -> Vec<f64> {
    let mut heights = Vec::new();
    if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
        return heights;
    }
    if source.payload.primary_present {
        if source.point_size_spec().is_some() && source.point_size_legend_spec() {
            heights.push(86.0);
        }
        if source.line_width_spec().is_some() && source.line_width_legend_spec() {
            heights.push(74.0);
        }
        if let Some(ch) = source.point_color_spec() {
            if let Some(h) = estimate_color_channel_height(ch) {
                heights.push(h);
            }
        }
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
                let child = &sci.source;
                if child.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
                    continue;
                }
                if child.point_size_spec().is_some() && child.point_size_legend_spec() {
                    heights.push(86.0);
                }
                if child.line_width_spec().is_some() && child.line_width_legend_spec() {
                    heights.push(74.0);
                }
                if let Some(ch) = child.point_color_spec() {
                    if let Some(h) = estimate_color_channel_height(ch) {
                        heights.push(h);
                    }
                } else if matches!(
                    child.kind(),
                    crate::spec::PlotKind::Heatmap | crate::spec::PlotKind::Beeswarm
                ) && child
                    .color_col()
                    .and_then(|c| child.data_column(c))
                    .is_some_and(|col| matches!(col, crate::data::DataColumn::Numeric(_)))
                {
                    heights.push(116.0);
                }
            }
            crate::builder::AddedLayerContent::Authored(layer) => {
                if layer.point_size.is_some() {
                    heights.push(86.0);
                }
                if layer.line_width.is_some() {
                    heights.push(74.0);
                }
                if let Some(ch) = layer.point_color.as_ref() {
                    if let Some(h) = estimate_color_channel_height(ch) {
                        heights.push(h);
                    }
                }
            }
        }
    }
    heights
}

fn channel_guide_column_count(heights: &[f64], panel_height: f64) -> usize {
    if heights.is_empty() {
        return 0;
    }
    if heights.len() == 1 {
        return 1;
    }
    let avail = (panel_height - 10.0).max(1.0);
    let mut cols = 1_usize;
    let mut used = 0.0_f64;
    for &h in heights {
        if used > 0.0 && used + h > avail {
            cols += 1;
            used = h;
        } else {
            used += h;
        }
    }
    cols
}

#[must_use]
pub(crate) fn has_visible_channel_guide_for_panel(
    source: &PlotDescription,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
) -> bool {
    !estimate_channel_guide_heights(source, original_facet, panel_path).is_empty()
}

const GUIDE_NUMERIC_ALPHABET: &[char] = &[
    ' ', '%', '(', ')', '+', ',', '-', '.', '/', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
    ':', 'E', 'e', '·', '×', '−',
];

fn push_guide_format_census(
    push: &mut impl FnMut(&str, &[char]) -> Result<()>,
    fmt: Option<&crate::numeric::format::NumericFormat>,
) -> Result<()> {
    if let Some(f) = fmt {
        if let Some(p) = f.get_prefix() {
            if !p.is_empty() {
                push(p, GUIDE_NUMERIC_ALPHABET)?;
            }
        }
        if let Some(s) = f.get_suffix() {
            if !s.is_empty() {
                push(s, GUIDE_NUMERIC_ALPHABET)?;
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "registers static guide titles, labels, and format affixes for one plot source"
)]
fn push_plot_source_guide_census(
    host: &PlotDescription,
    desc: &PlotDescription,
    include_native_color: bool,
    slot: crate::elements::LayerSlot,
    push: &mut impl FnMut(&str, &[char]) -> Result<()>,
) -> Result<()> {
    let root = PanelPath::root();
    if let Some((vals, _)) = desc.point_size_spec() {
        if desc.point_size_legend_spec() {
            let raw = desc.point_size_label_spec().as_str();
            let title = if raw.is_empty() { vals.name() } else { raw };
            push(title, GUIDE_NUMERIC_ALPHABET)?;
            push_guide_format_census(push, desc.point_size_label_format_spec())?;
        }
    }
    if let Some((vals, _)) = desc.line_width_spec() {
        if desc.line_width_legend_spec() {
            let raw = desc.line_width_label_spec().as_str();
            let title = if raw.is_empty() { vals.name() } else { raw };
            push(title, GUIDE_NUMERIC_ALPHABET)?;
            push_guide_format_census(push, desc.line_width_label_format_spec())?;
        }
    }
    if let Some(ch) = desc.point_color_spec() {
        match ch {
            ColorChannel::Numeric { values, unit } => {
                let default_title = match unit {
                    Some(u) => format!("{} ({u})", values.name()),
                    None => values.name().to_owned(),
                };
                let title = desc
                    .color_label_text()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&default_title);
                push(title, GUIDE_NUMERIC_ALPHABET)?;
                push_guide_format_census(
                    push,
                    host.effective_color_format_for(&root, slot, ScaleChannel::PointColor, None)
                        .or_else(|| desc.color_label_format_spec().map(std::sync::Arc::as_ref)),
                )?;
            }
            ColorChannel::Categorical(cats) => {
                let title = desc
                    .color_label_text()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| cats.original_name());
                if !title.is_empty() {
                    push(title, &[])?;
                }
                for raw in cats.levels() {
                    let key = desc.resolve_level_key(Some(cats), raw);
                    let text = desc
                        .get_labels()
                        .source_explicit_display(raw, &key)
                        .map_or_else(
                            || crate::labels::format_raw_key_display(&key),
                            str::to_owned,
                        );
                    if !text.is_empty() {
                        push(&text, &[])?;
                    }
                }
            }
            ColorChannel::Components {
                values,
                scale,
                units,
            } => {
                for (idx, val_col) in values.iter().enumerate().take(scale.arity()) {
                    let base = scale
                        .get_labels()
                        .get(idx)
                        .and_then(|o| o.as_deref())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| val_col.name());
                    let title = match units.get(idx).and_then(|u| u.as_deref()) {
                        Some(u) if !u.is_empty() => format!("{base} ({u})"),
                        _ => base.to_owned(),
                    };
                    push(&title, GUIDE_NUMERIC_ALPHABET)?;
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
            if let Some(crate::data::DataColumn::Numeric(nv)) = desc.data_column(col) {
                let title = desc
                    .color_label_text()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| nv.name());
                push(title, GUIDE_NUMERIC_ALPHABET)?;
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
    source: &PlotDescription,
    mut push: impl FnMut(&str, &[char]) -> Result<()>,
) -> Result<()> {
    if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
        return Ok(());
    }
    if source.payload.primary_present {
        push_plot_source_guide_census(
            source,
            source,
            false,
            crate::elements::LayerSlot::Primary,
            &mut push,
        )?;
    }
    for entry in source.added_layers_spec() {
        let content = &entry.content;
        if !content.visible() || matches!(content.layer_key(), crate::elements::LayerKey::Hidden) {
            continue;
        }
        let slot = crate::elements::LayerSlot::Added(entry.slot);
        match content {
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if sci.source.legend_policy_spec() != crate::guides::LegendPolicy::Hidden {
                    push_plot_source_guide_census(source, &sci.source, true, slot, &mut push)?;
                }
            }
            crate::builder::AddedLayerContent::Authored(layer) => {
                let root = PanelPath::root();
                if let Some((vals, _)) = layer.point_size.as_ref() {
                    push(vals.name(), GUIDE_NUMERIC_ALPHABET)?;
                }
                if let Some((vals, _)) = layer.line_width.as_ref() {
                    push(vals.name(), GUIDE_NUMERIC_ALPHABET)?;
                }
                if let Some(ch) = layer.point_color.as_ref() {
                    match ch {
                        ColorChannel::Numeric { values, unit } => {
                            let title = match unit {
                                Some(u) => format!("{} ({u})", values.name()),
                                None => values.name().to_owned(),
                            };
                            push(&title, GUIDE_NUMERIC_ALPHABET)?;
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
                            if !cats.original_name().is_empty() {
                                push(cats.original_name(), &[])?;
                            }
                            for raw in cats.levels() {
                                let key = source.resolve_level_key(Some(cats), raw);
                                let text = source
                                    .get_labels()
                                    .source_explicit_display(raw, &key)
                                    .map_or_else(
                                        || crate::labels::format_raw_key_display(&key),
                                        str::to_owned,
                                    );
                                if !text.is_empty() {
                                    push(&text, &[])?;
                                }
                            }
                        }
                        ColorChannel::Components {
                            values,
                            scale,
                            units,
                        } => {
                            for (idx, val_col) in values.iter().enumerate().take(scale.arity()) {
                                let base = scale
                                    .get_labels()
                                    .get(idx)
                                    .and_then(|o| o.as_deref())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| val_col.name());
                                let title = match units.get(idx).and_then(|u| u.as_deref()) {
                                    Some(u) if !u.is_empty() => format!("{base} ({u})"),
                                    _ => base.to_owned(),
                                };
                                push(&title, GUIDE_NUMERIC_ALPHABET)?;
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
            }
        }
    }
    for fmt in source.payload.scale_color_formats.values() {
        push_guide_format_census(&mut push, Some(fmt.as_ref()))?;
    }
    Ok(())
}

/// Apply secondary-axis / channel-guide insets while ensuring the remaining panel box stays positive.
#[must_use]
pub(crate) fn inset_panel_box_for_panel(
    panel: (f64, f64, f64, f64),
    source: &PlotDescription,
    original_facet: Option<&FacetCell>,
    panel_path: Option<&PanelPath>,
) -> (f64, f64, f64, f64) {
    let (dl, mut dr, db, dt) = extra_gutters_for_panel(source, original_facet, panel_path);
    let default_path = PanelPath::root();
    let eff_path = panel_path.unwrap_or(&default_path);
    let heights = estimate_channel_guide_heights(source, original_facet, eff_path);
    if heights.len() > 1 {
        let avail_h = (panel.3 - panel.2 - db - dt).max(1.0);
        let cols = channel_guide_column_count(&heights, avail_h);
        if cols > 1 {
            #[expect(clippy::cast_precision_loss, reason = "small guide column count")]
            let extra_cols = (cols - 1) as f64;
            dr += extra_cols * CHANNEL_GUIDE_WIDTH_PX;
        }
    }
    if dl == 0.0 && dr == 0.0 && db == 0.0 && dt == 0.0 {
        return panel;
    }
    let (x0, x1, y0, y1) = panel;
    let w = x1 - x0;
    let h = y1 - y0;
    let scale_x = if dl + dr > w * 0.6 && (dl + dr) > 0.0 {
        (w * 0.6) / (dl + dr)
    } else {
        1.0
    };
    let scale_y = if db + dt > h * 0.6 && (db + dt) > 0.0 {
        (h * 0.6) / (db + dt)
    } else {
        1.0
    };
    let nx0 = x0 + dl * scale_x;
    let nx1 = (x1 - dr * scale_x).max(nx0 + 10.0);
    let ny0 = y0 + db * scale_y;
    let ny1 = (y1 - dt * scale_y).max(ny0 + 10.0);
    (nx0, nx1, ny0, ny1)
}

/// Build a top-down SVG clip path `d` (`FillRule::EvenOdd`) representing the projected
/// boundary loops (including interior holes) of a host `Coordinates` when
/// `coords.get_frame() == CoordinateFrame::Domain`.
pub(crate) fn host_domain_clip_svg_d(projection: &Projection, root_height: f64) -> Option<String> {
    let coords = projection.coordinates()?;
    if coords.get_frame() != CoordinateFrame::Domain {
        return None;
    }
    let dom = coords.domain()?;
    projected_rings_svg_d(
        dom,
        |uv| {
            let [cx, cy] = coords.forward(uv).ok()?;
            let (px, py) = projection.project_plane_point(cx, cy)?;
            (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
        },
        root_height,
    )
}

fn projected_rings_svg_d(
    dom: &crate::coordinates::Domain2D,
    map_math: impl Fn([f64; 2]) -> Option<Point2D>,
    root_height: f64,
) -> Option<String> {
    use std::fmt::Write as _;
    let mut d = String::new();
    let mut any_ring = false;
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
            any_ring = true;
            for (idx, p) in pts.iter().enumerate() {
                let sy = root_height - p.y;
                if idx == 0 {
                    let _ = write!(d, "M {:.4} {:.4}", p.x, sy);
                } else {
                    let _ = write!(d, " L {:.4} {:.4}", p.x, sy);
                }
            }
            d.push_str(" Z ");
        }
    }
    any_ring.then(|| d.trim_end().to_owned())
}

type StyledPolyline = (Vec<Point2D>, LineStyle);
type OverlayGridBatch = (Option<String>, Vec<StyledPolyline>);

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
type ClippedGuideBatch = (String, Vec<StyledPolygon>);

#[derive(Debug)]
pub(crate) struct CoordinateExtrasSnapshot {
    panel_clip: PixelRect,
    host_domain_clip_d: Option<String>,
    grid_lines: Vec<StyledPolyline>,
    overlay_grid_batches: Vec<OverlayGridBatch>,
    clipped_lines: Vec<StyledPolyline>,
    unclipped_lines: Vec<StyledPolyline>,
    unclipped_polygons: Vec<(Vec<Point2D>, FillStyle)>,
    clipped_guide_polygons: Vec<ClippedGuideBatch>,
    unclipped_gradients: Vec<(PixelRect, Point2D, Point2D, Vec<GradientStop>)>,
    unclipped_points: Vec<(Point2D, PointStyle)>,
    texts: Vec<PlacedText>,
    context_owners: std::collections::BTreeMap<usize, u32>,
}

impl CoordinateExtrasSnapshot {
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "collects all optional coordinate/secondary/channel decorations in one deterministic pass"
    )]
    pub(crate) fn measure(
        source: &PlotDescription,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        result: &mut crate::spec::PlotRenderResult,
        body: PixelRect,
        root_box: PixelRect,
        theme: &ResolvedTheme,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        binding: NumericBinding<'_>,
        shared_secondary: &std::collections::HashMap<AxisRef, ((f64, f64), Option<f64>)>,
        original_facet: Option<&FacetCell>,
        panel_path: &PanelPath,
        geometry: &mut GeometrySnapshot,
    ) -> Result<Option<Self>> {
        let projection = &result.layout.projection;
        let coords = source.coordinates_spec();
        let has_coords = !coords.is_cartesian();
        let has_grids = !source.coordinate_grids_spec().is_empty();
        let has_floating = !source.floating_axes_spec().is_empty();
        let has_secondary = !source.secondary_axes_spec().is_empty();
        let has_guides = has_visible_channel_guide_for_panel(source, original_facet, panel_path);
        if !has_coords && !has_grids && !has_floating && !has_secondary && !has_guides {
            return Ok(None);
        }

        let root_height = root_box.height();
        let host_domain_clip_d = host_domain_clip_svg_d(projection, root_height);

        let mut snap = Self {
            panel_clip: projection.panel_box(),
            host_domain_clip_d,
            grid_lines: Vec::new(),
            overlay_grid_batches: Vec::new(),
            clipped_lines: Vec::new(),
            unclipped_lines: Vec::new(),
            unclipped_polygons: Vec::new(),
            clipped_guide_polygons: Vec::new(),
            unclipped_gradients: Vec::new(),
            unclipped_points: Vec::new(),
            texts: Vec::new(),
            context_owners: std::collections::BTreeMap::new(),
        };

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

        // 3. Floating curved axes (host Coordinates or named CoordinateGrid).
        // Validate even when hidden so invalid grid references or ticks never silently pass.
        for floating in source.floating_axes_spec() {
            let eff = source.effective_floating_axis(floating, original_facet, panel_path);
            emit_floating_axis(
                source,
                &eff,
                projection,
                theme,
                request,
                scope,
                binding,
                original_facet,
                panel_path,
                spine_color,
                &mut snap,
            )?;
        }

        // 4. Secondary axes (Converted and Independent) stacked cleanly per physical edge.
        // Separate declaration index (AxisRef identity) from visible stack slot (gutter offset),
        // and validate hidden axes before skipping rendering.
        let mut decl_counts = [0_usize; 4];
        // Clamp placed labels within root box so edge ticks never spill outside `[0, width] x [0, height]`.
        let safe_root = PixelRect::new(
            root_box.x0 + 1.0,
            (root_box.x1 - 1.0).max(root_box.x0 + 1.0),
            root_box.y0 + 1.0,
            (root_box.y1 - 1.0).max(root_box.y0 + 1.0),
        );
        let mut clamp_from = 0;
        let mut offsets = [0.0_f64; 4];
        let primary = result
            .axes
            .as_ref()
            .map(crate::layout::AxisSystemPlan::requirements)
            .unwrap_or_default();
        let mut extra = crate::layout::canvas::EdgeSpaceRequirements::default();
        for sec in source.secondary_axes_spec() {
            let slot = match sec.side() {
                AxisSide::Top => 0,
                AxisSide::Right => 1,
                AxisSide::Bottom => 2,
                AxisSide::Left => 3,
            };
            let axis_index = decl_counts[slot];
            decl_counts[slot] += 1;
            let eff_sec =
                source.effective_secondary_axis(sec, axis_index, original_facet, panel_path)?;
            let start = snap.texts.len();
            let opts = eff_sec.get_options();
            let generated_time = opts.visible
                && opts.temporal_exact_ticks.is_none()
                && opts.exact_ticks.is_none()
                && registered
                    .secondary_temporal
                    .contains_key(&AxisRef::secondary(sec.side(), axis_index));
            if generated_time {
                let primary_extent = match sec.side() {
                    AxisSide::Left => primary.left,
                    AxisSide::Bottom => primary.bottom,
                    _ => 0.,
                };
                offsets[slot] = offsets[slot].max(primary_extent - SECONDARY_AXIS_STRIDE_PX);
            }
            offsets[slot] += emit_secondary_axis(
                source,
                registered,
                &eff_sec,
                axis_index,
                offsets[slot],
                generated_time,
                projection,
                theme,
                request,
                scope,
                binding,
                shared_secondary,
                original_facet,
                panel_path,
                spine_color,
                &mut snap,
            )?;
            if generated_time {
                // A provisional root can be too small. Keep the measured stack
                // intact and ask the parent for only the excess outside the body:
                // the existing secondary inset is already inside that box.
                for text in &mut snap.texts[clamp_from..start] {
                    clamp_placed_text(text, safe_root);
                }
                clamp_from = snap.texts.len();
                for text in &snap.texts[start..] {
                    let ink =
                        crate::layout::text::placement::footprint(text.placement, &text.plan)?;
                    extra.left = extra.left.max(body.x0 - ink.x0);
                    extra.right = extra.right.max(ink.x1 - body.x1);
                    extra.bottom = extra.bottom.max(body.y0 - ink.y0);
                    extra.top = extra.top.max(ink.y1 - body.y1);
                }
            }
        }
        if let Some(axes) = &mut result.axes {
            axes.reserve_secondary_text(extra);
        } else if let Some(gutters) = &mut result.grid_axis_gutters {
            for (gutter, value) in
                gutters
                    .iter_mut()
                    .zip([extra.left, extra.right, extra.bottom, extra.top])
            {
                *gutter = gutter.max(value);
            }
        }

        // 5. Channel guides (host Primary + visible matching Scientific & Authored overlays),
        // offset only by *visible* right axes and wrapped across columns when vertical space is tight.
        if has_guides {
            emit_channel_guides(
                source,
                registered,
                original_facet,
                panel_path,
                offsets[1],
                projection,
                root_height,
                theme,
                request,
                scope,
                binding,
                &mut snap,
            )?;
        }

        for txt in &mut snap.texts[clamp_from..] {
            clamp_placed_text(txt, safe_root);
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
        Ok(Some(snap))
    }

    /// Projected host domain clip SVG `d` (`FillRule::EvenOdd`), when `frame == Domain`.
    #[must_use]
    pub(crate) fn host_domain_clip(&self) -> Option<&str> {
        self.host_domain_clip_d.as_deref()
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
                if let Some(d) = &self.host_domain_clip_d {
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
                if let Some(d) = &self.host_domain_clip_d {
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
        for (index, txt) in self.texts.iter().enumerate() {
            if let Some(&owner) = self.context_owners.get(&index) {
                crate::elements::picking::draw_axis_text(
                    backend,
                    Some(owner),
                    &txt.plan,
                    txt.placement,
                )?;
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
) -> Option<PlacedText> {
    if text.is_empty() {
        return None;
    }
    let mut style = theme.typography.axes.tick_label.clone();
    style.font_size = (style.font_size * scale_factor).max(6.0);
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
    ))
    .ok()?;
    Some(PlacedText {
        plan,
        placement: PlannedTextPlacement::middle(pos, anchor, rotation),
    })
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
            projected_rings_svg_d(dom, map_uv, root_height)
        } else {
            None
        }
    } else {
        None
    };
    snap.overlay_grid_batches.push((clip_d, lines));
}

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
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
) -> Result<(Vec<f64>, Vec<String>, Option<crate::Text>)> {
    let origin = match provenance {
        RangeProvenance::Automatic => NumericRangeOrigin::Automatic,
        RangeProvenance::Configured => NumericRangeOrigin::Explicit,
        RangeProvenance::Shared => NumericRangeOrigin::ParentResolved,
    };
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
        let tick_request = AxisRequest::for_axis(
            binding,
            axis_ref.clone(),
            format,
            generation,
            plan_range,
            scale.clone(),
            provenance,
            raw_opt,
            span,
        );
        let mut scaled_appearance = request.theme.clone();
        scaled_appearance.typography.axes.tick_label.font_size =
            (scaled_appearance.typography.axes.tick_label.font_size * 0.78).max(6.0);
        let scaled_request = TextRequestContext {
            theme: &scaled_appearance,
            ..*request
        };
        let format_arg =
            (format.is_some() || generation.position_function().is_some()).then_some(&tick_request);
        match crate::layout::panel::numeric_tick_plan(
            plan_range,
            generation.clone(),
            is_log,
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
                for tick in plan.ticks {
                    let raw_pos = if is_log {
                        10.0_f64.powf(tick.position).clamp(range.0, range.1)
                    } else {
                        tick.position
                    };
                    if !breaks.iter().any(|b| b.contains_open(raw_pos)) {
                        pos.push(raw_pos);
                        labs.push(tick.label);
                    }
                }
                let explanation = plan.numeric.as_ref().and_then(|s| s.explanation.clone());
                return Ok((pos, labs, explanation));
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
            range,
            scale,
            origin,
            fmt,
            &pos,
            true,
        )?;
        Ok((pos, set.labels, set.explanation))
    } else {
        let labs = pos
            .iter()
            .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
            .collect::<Result<Vec<_>>>()?;
        Ok((pos, labs, None))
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
) -> Result<()> {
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
        ));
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
        return Ok(());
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

    // Generate major tick positions & labels along the varying coordinate.
    let (positions, labels, explanation): (Vec<f64>, Vec<String>, Option<crate::Text>) =
        if let Some(exact) = &opts.exact_ticks {
            let filtered: Vec<_> = exact
                .iter()
                .filter(|t| !eff_breaks.iter().any(|b| b.contains_open(t.position)))
                .collect();
            (
                filtered.iter().map(|t| t.position).collect(),
                filtered.iter().map(|t| t.label.clone()).collect(),
                None,
            )
        } else {
            generate_major_ticks_for_axis(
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
                request,
                scope,
                binding,
            )?
        };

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

    for (&val, label) in positions.iter().zip(&labels) {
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
        ) {
            snap.texts.push(placed);
        }
    }

    // Optional minor ticks & formatted minor labels on floating axis.
    if eff_minor.is_enabled() {
        let mpos = eff_minor.generate(&positions, extent, &eff_scale, &eff_breaks)?;
        let origin = match provenance {
            RangeProvenance::Automatic => NumericRangeOrigin::Automatic,
            RangeProvenance::Configured => NumericRangeOrigin::Explicit,
            RangeProvenance::Shared => NumericRangeOrigin::ParentResolved,
        };
        let mlabs = if eff_minor.labels_visible() {
            if let Some(mfmt) = eff_minor.get_format() {
                format_minor_axis_ticks(
                    binding, &axis_ref, extent, &eff_scale, origin, mfmt, &mpos,
                )?
            } else {
                mpos.iter()
                    .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
                    .collect::<Result<Vec<_>>>()?
            }
        } else {
            vec![String::new(); mpos.len()]
        };
        for (&val, label) in mpos.iter().zip(&mlabs) {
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
                ) {
                    snap.texts.push(placed);
                }
            }
        }
    }

    let title_owned: Option<String> = match (
        opts.label
            .as_ref()
            .map(crate::Text::as_str)
            .filter(|s| !s.is_empty()),
        explanation
            .as_ref()
            .map(crate::Text::as_str)
            .filter(|s| !s.is_empty()),
    ) {
        (Some(t), Some(e)) => Some(format!("{t} ({e})")),
        (Some(t), None) => Some(t.to_owned()),
        (None, Some(e)) => Some(e.to_owned()),
        (None, None) => None,
    };
    if let Some(title) = title_owned.as_deref() {
        let mid = f64::midpoint(extent.0, extent.1);
        let anchor_pt = map_pt(mid).or_else(|| {
            pieces
                .iter()
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
                .and_then(|&(s0, s1)| map_pt(f64::midpoint(s0, s1)))
        });
        if let Some(pt) = anchor_pt {
            let (nx, ny) = local_normal(mid, pt);
            let title_pt =
                Point2D::new(pt.x + nx * 24.0 * label_sign, pt.y + ny * 24.0 * label_sign);
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                title,
                0.95,
                title_pt,
                TextAnchor::Middle,
                0.0,
            ) {
                snap.texts.push(placed);
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "validates, measures, and emits spine, break marks, major/minor ticks, labels, and title for one secondary axis"
)]
fn emit_secondary_axis(
    source: &PlotDescription,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    sec: &SecondaryAxis,
    axis_index: usize,
    offset: f64,
    generated_time: bool,
    projection: &Projection,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    shared_secondary: &std::collections::HashMap<AxisRef, ((f64, f64), Option<f64>)>,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<f64> {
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
    let shared_sec = shared_secondary
        .get(&sec_axis_ref)
        .copied()
        .or_else(|| source.shared_secondary_range(&sec_axis_ref));

    // Determine secondary value range, effective spacing scale, and provenance.
    let (sec_range, scale_used, provenance) = match sec.kind() {
        SecondaryAxisKind::Converted(transform) => {
            transform.validate_domain(base_range, &[])?;
            let (pair, prov) = if let Some((sr, _)) = shared_sec {
                (sr, RangeProvenance::Shared)
            } else {
                let a = transform.forward(base_range.0)?;
                let b = transform.forward(base_range.1)?;
                let p = if a <= b { (a, b) } else { (b, a) };
                (p, RangeProvenance::Automatic)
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
        SecondaryAxisKind::Independent => {
            if let Some(temp) = registered.secondary_temporal.get(&sec_axis_ref) {
                let ext = temp.display_extent()?;
                let prov = if shared_sec.is_some() {
                    RangeProvenance::Shared
                } else if opts.temporal_window.is_some() {
                    RangeProvenance::Configured
                } else {
                    RangeProvenance::Automatic
                };
                (ext, AxisScale::Linear, prov)
            } else {
                let (r, prov) = if let Some((sr, _)) = shared_sec {
                    (sr, RangeProvenance::Shared)
                } else if let Some(w) = opts.window {
                    (w, RangeProvenance::Configured)
                } else {
                    let auto = registered
                        .secondary_auto_ranges
                        .get(&sec_axis_ref)
                        .copied()
                        .or_else(|| {
                            let slices = [registered.scientific_overlays.as_slice()];
                            crate::elements::overlay::independent_secondary_auto_bounds(
                                source,
                                sec.side(),
                                axis_index,
                                horiz,
                                original_facet,
                                Some(panel_path),
                                &slices,
                            )
                        })
                        .unwrap_or(base_range);
                    (auto, RangeProvenance::Automatic)
                };
                let _ = opts.scale.validate_range(r, "secondary axis")?;
                (r, opts.scale.clone(), prov)
            }
        }
    };

    let break_map = if matches!(sec.kind(), SecondaryAxisKind::Independent) {
        crate::coordinates::scale::PiecewiseBreakMap::build(sec_range, &scale_used, &opts.breaks)?
    } else {
        None
    };

    let ctx_name = format!("secondary axis {:?}[{axis_index}]", sec.side());
    if let Some(exact) = &opts.exact_ticks {
        crate::coordinates::secondary::validate_exact_numeric_ticks(exact, sec_range, &ctx_name)?;
        if let SecondaryAxisKind::Converted(transform) = sec.kind() {
            let vals: Vec<f64> = exact.iter().map(|t| t.position).collect();
            transform.validate_inverse_points(&vals)?;
        }
    }

    // Hidden secondary axes retain full validation above, but emit no geometry.
    if !opts.visible {
        return Ok(0.);
    }

    let perp_ref = if horiz {
        safe_axis_reference(projection.y_range(), projection.y_breaks())
    } else {
        safe_axis_reference(projection.x_range(), projection.x_breaks())
    };
    let map_sec_to_pixel = |val: f64| -> Option<f64> {
        match sec.kind() {
            SecondaryAxisKind::Converted(transform) => {
                let primary = transform.inverse(val).ok()?;
                let (px, py) = if horiz {
                    projection.project(primary, perp_ref)
                } else {
                    projection.project(perp_ref, primary)
                };
                let coord = if horiz { px } else { py };
                let (lo, hi) = if horiz { (x0, x1) } else { (y0, y1) };
                (coord.is_finite() && coord >= lo - 0.5 && coord <= hi + 0.5).then_some(coord)
            }
            SecondaryAxisKind::Independent => {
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
                Some(lo + frac.clamp(0.0, 1.0) * (hi - lo))
            }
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

    let eff_span = shared_sec.and_then(|(_, span)| span).unwrap_or_else(|| {
        if horiz {
            (x1 - x0).abs()
        } else {
            (y1 - y0).abs()
        }
    });
    let temporal_axis: Option<&crate::coordinates::time::PreparedTemporalAxis> =
        if matches!(sec.kind(), SecondaryAxisKind::Independent) {
            registered.secondary_temporal.get(&sec_axis_ref)
        } else {
            None
        };
    if temporal_axis.is_none()
        && opts
            .time_generation
            .as_ref()
            .is_some_and(crate::coordinates::TimeTicks::uses_concise)
    {
        return Err(Error::Data(
            format!("{ctx_name}: concise time formatting requires dates or instants").into(),
        ));
    }
    let first_tick = snap.texts.len();
    let tick_len = 4.5;
    // The shared span selects density. Retain text on the actual spine,
    // with the same projected centers for every generated time format.
    let major_tick = |coord| {
        if horiz {
            (
                Point2D::new(coord, spine_pos),
                Point2D::new(coord, spine_pos + sign * tick_len),
                Point2D::new(coord, spine_pos + sign * (tick_len + 9.0)),
                TextAnchor::Middle,
            )
        } else {
            (
                Point2D::new(spine_pos, coord),
                Point2D::new(spine_pos + sign * tick_len, coord),
                Point2D::new(spine_pos + sign * (tick_len + 4.0), coord),
                if sign > 0.0 {
                    TextAnchor::Start
                } else {
                    TextAnchor::End
                },
            )
        }
    };
    let place_time = |set: &crate::coordinates::time::GeneratedTemporalTicks,
                      span: f64|
     -> std::result::Result<Vec<PlacedText>, fit::PlanError> {
        let style = &theme.typography.axes.tick_label;
        set.admit(request, style.into(), &ctx_name)?;
        let mut placed = Vec::new();
        crate::data::source::reserve_source(&mut placed, set.ticks.len())?;
        for tick in &set.ticks {
            let Some(coord) = map_sec_to_pixel(tick.position) else {
                continue;
            };
            if tick.label.is_empty() {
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
                &tick.label,
                style,
                if horiz { span } else { x1 - x0 },
                align,
                &ctx_name,
                scope,
            ))?;
            // Reserve the actual endpoint overhang in the parent rather
            // than clamping an edge label into its neighbor.
            placed.push(PlacedText {
                plan,
                placement: PlannedTextPlacement::middle(pos, anchor, 0.),
            });
            let len = placed.len();
            if len > 1 {
                crate::layout::text::visibility::require_nonoverlap(&mut placed[len - 2..], scope)?;
            }
        }
        Ok(placed)
    };
    let (positions, labels, explanation, temporal_context): (
        Vec<f64>,
        Vec<String>,
        Option<crate::Text>,
        Option<crate::Text>,
    ) = if let Some(exact) = &opts.exact_ticks {
        (
            exact.iter().map(|t| t.position).collect(),
            exact.iter().map(|t| t.label.clone()).collect(),
            None,
            None,
        )
    } else if let Some(temp) = &temporal_axis {
        let bounds = temp.effective_bounds(sec_range);
        let generated = if let Some(exact_t) = opts.temporal_exact_ticks.as_deref() {
            crate::coordinates::time::GeneratedTemporalTicks {
                ticks: temp.validate_exact_ticks(exact_t, bounds, &ctx_name)?,
                context_note: None,
            }
        } else {
            temp.generate_ticks(
                sec_axis_ref.clone(),
                binding,
                eff_span,
                sec_range,
                opts.time_generation.as_ref(),
                |candidate| match place_time(candidate, eff_span) {
                    Ok(_) => Ok(true),
                    Err(fit::PlanError::Fit(_)) => Ok(false),
                    Err(fit::PlanError::Fatal(error)) => Err(error),
                },
            )?
        };
        if generated_time {
            snap.texts.extend(
                place_time(&generated, edge_hi - edge_lo).map_err(fit::PlanError::into_error)?,
            );
        } else {
            generated.admit(
                request,
                (&theme.typography.axes.tick_label).into(),
                &ctx_name,
            )?;
        }
        (
            generated.ticks.iter().map(|t| t.position).collect(),
            generated.ticks.into_iter().map(|t| t.label).collect(),
            None,
            generated.context_note,
        )
    } else {
        let generated = generate_major_ticks_for_axis(
            &sec_axis_ref,
            NumericRole::SecondaryAxis,
            sec_range,
            &scale_used,
            &opts.generation,
            opts.format.as_deref(),
            &opts.breaks,
            provenance,
            eff_span,
            horiz,
            request,
            scope,
            binding,
        )?;
        if let SecondaryAxisKind::Converted(transform) = sec.kind() {
            transform.validate_inverse_points(&generated.0)?;
        }
        (generated.0, generated.1, generated.2, None)
    };

    for (&val, label) in positions.iter().zip(&labels) {
        let Some(coord) = map_sec_to_pixel(val) else {
            continue;
        };
        let (p0, p1, lbl_pt, anchor) = major_tick(coord);
        snap.unclipped_lines
            .push((vec![p0, p1], spine_style.clone()));
        if generated_time {
            continue;
        }
        if let Some(mut placed) =
            plan_label(request, theme, scope, label, 0.78, lbl_pt, anchor, 0.0)
        {
            if horiz {
                clamp_placed_text(
                    &mut placed,
                    PixelRect::new(x0, x1, spine_pos - 60.0, spine_pos + 60.0),
                );
            }
            snap.texts.push(placed);
        }
    }

    // Optional minor ticks & formatted labels on secondary axis (exact owner = `sec_axis_ref`!).
    if opts.minor_ticks.is_enabled() {
        let mpos = opts
            .minor_ticks
            .generate(&positions, sec_range, &scale_used, &opts.breaks)?;
        if let SecondaryAxisKind::Converted(transform) = sec.kind() {
            transform.validate_inverse_points(&mpos)?;
        }
        let origin = match provenance {
            RangeProvenance::Automatic => NumericRangeOrigin::Automatic,
            RangeProvenance::Configured => NumericRangeOrigin::Explicit,
            RangeProvenance::Shared => NumericRangeOrigin::ParentResolved,
        };
        let mlabs = if opts.minor_ticks.labels_visible() {
            if let Some(mfmt) = opts.minor_ticks.get_format() {
                format_minor_axis_ticks(
                    binding,
                    &sec_axis_ref,
                    sec_range,
                    &scale_used,
                    origin,
                    mfmt,
                    &mpos,
                )?
            } else {
                mpos.iter()
                    .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
                    .collect::<Result<Vec<_>>>()?
            }
        } else {
            vec![String::new(); mpos.len()]
        };
        let minor_len = 2.8;
        for (&val, label) in mpos.iter().zip(&mlabs) {
            let Some(coord) = map_sec_to_pixel(val) else {
                continue;
            };
            let seg = if horiz {
                vec![
                    Point2D::new(coord, spine_pos),
                    Point2D::new(coord, spine_pos + sign * minor_len),
                ]
            } else {
                vec![
                    Point2D::new(spine_pos, coord),
                    Point2D::new(spine_pos + sign * minor_len, coord),
                ]
            };
            snap.unclipped_lines.push((seg, spine_style.clone()));
            if !label.is_empty() {
                let (lbl_pt, anchor) = if horiz {
                    (
                        Point2D::new(coord, spine_pos + sign * (minor_len + 8.0)),
                        TextAnchor::Middle,
                    )
                } else {
                    (
                        Point2D::new(spine_pos + sign * (minor_len + 4.0), coord),
                        if sign > 0.0 {
                            TextAnchor::Start
                        } else {
                            TextAnchor::End
                        },
                    )
                };
                if let Some(placed) =
                    plan_label(request, theme, scope, label, 0.72, lbl_pt, anchor, 0.0)
                {
                    snap.texts.push(placed);
                }
            }
        }
    }

    // Explicit axis title, appending shared numeric explanation when produced.
    let title_owned: Option<String> = match (
        opts.label
            .as_ref()
            .map(crate::Text::as_str)
            .filter(|s| !s.is_empty()),
        explanation
            .as_ref()
            .map(crate::Text::as_str)
            .filter(|s| !s.is_empty()),
    ) {
        (Some(t), Some(e)) => Some(format!("{t} ({e})")),
        (Some(t), None) => Some(t.to_owned()),
        (None, Some(e)) => Some(e.to_owned()),
        (None, None) => None,
    };
    if generated_time {
        // Stack title and context after the measured outermost tick ink,
        // relative to this particular secondary spine, including its side.
        let mut edge = sign * spine_pos;
        for tick in &snap.texts[first_tick..] {
            let bounds = crate::layout::text::placement::footprint(tick.placement, &tick.plan)?;
            edge = edge.max(match sec.side() {
                AxisSide::Top => bounds.y1,
                AxisSide::Right => bounds.x1,
                AxisSide::Bottom => -bounds.y0,
                AxisSide::Left => -bounds.x0,
            });
        }
        let tick = &theme.typography.axes.tick_label;
        let lengths = theme.axes.get_spacing().lengths(
            tick.get_font_size(),
            theme.typography.axes.axis_title.get_font_size(),
        )?;
        let gap = crate::theme::AxisLengths::hard(if horiz {
            &lengths.x_title_tick_label_gap
        } else {
            &lengths.y_title_tick_label_gap
        })?;
        let span = if horiz { x1 - x0 } else { y1 - y0 };
        for (text, is_context) in [
            (title_owned.as_deref(), false),
            (temporal_context.as_ref().map(crate::Text::as_str), true),
        ] {
            let Some(text) = text else { continue };
            let style = if is_context {
                tick
            } else {
                &theme.typography.axes.axis_title
            };
            let plan = fit::measured(fit::text(
                request,
                text,
                style,
                span,
                crate::layout::PhysicalTextAlignment::Center,
                &ctx_name,
                scope,
            ))
            .map_err(fit::PlanError::into_error)?;
            let mut placement = PlannedTextPlacement::middle(
                Point2D::new(0., 0.),
                TextAnchor::Middle,
                if horiz { 0. } else { sign * 90. },
            );
            let local = crate::layout::text::placement::footprint(placement, &plan)?;
            let (near, far) = match sec.side() {
                AxisSide::Top => (local.y0, local.y1),
                AxisSide::Right => (local.x0, local.x1),
                AxisSide::Bottom => (-local.y1, -local.y0),
                AxisSide::Left => (-local.x1, -local.x0),
            };
            let center = edge + gap - near;
            placement.position = if horiz {
                Point2D::new(f64::midpoint(x0, x1), sign * center)
            } else {
                Point2D::new(sign * center, f64::midpoint(y0, y1))
            };
            edge = center + far;
            if is_context {
                if let Some(owner) = crate::elements::picking::axis_context_owner(
                    binding.operation,
                    panel_path,
                    sec_axis_ref.clone(),
                )? {
                    snap.context_owners.insert(snap.texts.len(), owner);
                }
            }
            snap.texts.push(PlacedText { plan, placement });
        }
        return Ok(SECONDARY_AXIS_STRIDE_PX.max(edge + gap - sign * spine_pos));
    }
    if let Some(title) = title_owned.as_deref() {
        let (pos, rot) = if horiz {
            (
                Point2D::new(f64::midpoint(x0, x1), spine_pos + sign * 34.0),
                0.0,
            )
        } else {
            (
                Point2D::new(spine_pos + sign * 52.0, f64::midpoint(y0, y1)),
                if sign > 0.0 { 90.0 } else { -90.0 },
            )
        };
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            title,
            0.95,
            pos,
            TextAnchor::Middle,
            rot,
        ) {
            snap.texts.push(placed);
        }
    }
    Ok(SECONDARY_AXIS_STRIDE_PX)
}

struct GuideColumnCursor {
    origin_x: f64,
    panel_y0: f64,
    panel_y1: f64,
    col_width: f64,
    col_index: usize,
    cursor_y: f64,
    placed_in_col: bool,
}

impl GuideColumnCursor {
    fn new(origin_x: f64, panel_y0: f64, panel_y1: f64) -> Self {
        Self {
            origin_x,
            panel_y0,
            panel_y1,
            col_width: CHANNEL_GUIDE_WIDTH_PX,
            col_index: 0,
            cursor_y: panel_y1 - 8.0,
            placed_in_col: false,
        }
    }

    fn reserve(&mut self, height: f64) -> f64 {
        if self.placed_in_col && self.cursor_y - height < self.panel_y0 + 2.0 {
            self.col_index += 1;
            self.cursor_y = self.panel_y1 - 8.0;
        }
        self.placed_in_col = true;
        #[expect(clippy::cast_precision_loss, reason = "small guide column index")]
        let x = self.origin_x + (self.col_index as f64) * self.col_width;
        x
    }
}

#[derive(Clone, PartialEq)]
struct EmittedFullGuide {
    group_id: usize,
    kind: &'static str,
    mapping_sig: String,
    domains: Vec<(f64, f64)>,
    titles: Vec<String>,
    formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>>,
}

fn should_dedup_full(
    seen: &mut Vec<EmittedFullGuide>,
    group_id: Option<usize>,
    kind: &'static str,
    mapping_sig: String,
    domains: Vec<(f64, f64)>,
    titles: Vec<String>,
    formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>>,
) -> bool {
    let Some(gid) = group_id else {
        return false;
    };
    let candidate = EmittedFullGuide {
        group_id: gid,
        kind,
        mapping_sig,
        domains,
        titles,
        formats,
    };
    if seen.iter().any(|existing| {
        existing.group_id == candidate.group_id
            && existing.kind == candidate.kind
            && existing.mapping_sig == candidate.mapping_sig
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
    host_registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    original_facet: Option<&FacetCell>,
    panel_path: &PanelPath,
    right_secondary_width: f64,
    projection: &Projection,
    root_height: f64,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    host_binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    if host.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
        return Ok(());
    }
    let (_x0, x1, y0, y1) = projection.pixel_box();
    let origin_x = x1 + right_secondary_width + 14.0;
    let mut layout_cursor = GuideColumnCursor::new(origin_x, y0, y1);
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
                    let selection = host.continuous_selection_in(theme.color_scales())?;
                    if let Ok(dom) = resolve_numeric_color_domain(
                        host,
                        Some(&host_registered.scope.scales),
                        crate::elements::LayerSlot::Primary,
                        concrete,
                        nv,
                        &selection,
                    ) {
                        let title = host
                            .color_label_text()
                            .filter(|s| !s.is_empty())
                            .map_or_else(
                                || {
                                    host.get_labels()
                                        .resolve(nv.name())
                                        .unwrap_or_else(|_| nv.name().to_owned())
                                },
                                str::to_owned,
                            );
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
                    layer,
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
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "emits bubble size, line width, numeric/categorical/component color guides for one PlotDescription owner"
)]
fn emit_plot_source_channel_guides(
    source: &PlotDescription,
    scales: &crate::orchestrator::registration::EffectiveScaleOverrides,
    include_native_color: bool,
    root_height: f64,
    layout_cursor: &mut GuideColumnCursor,
    seen_full: &mut Vec<EmittedFullGuide>,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let primary = crate::elements::LayerSlot::Primary;

    if let Some((values, size_scale)) = source.point_size_spec() {
        if source.point_size_legend_spec() {
            let domain = scales
                .numeric_domain(primary, ScaleChannel::PointSize, None)
                .or_else(|| source.shared_channel_domain(ScaleChannel::PointSize))
                .or_else(|| size_scale.get_domain())
                .or_else(|| finite_numeric_domain(values))
                .unwrap_or((0.0, 1.0));
            let raw_title = source.point_size_label_spec().as_str();
            let title = if raw_title.is_empty() {
                values.name()
            } else {
                raw_title
            };
            let fmt = source
                .point_size_label_format_spec()
                .map(|f| std::sync::Arc::new(f.try_copy().unwrap_or_default()));
            if !should_dedup_full(
                seen_full,
                scales.full_group(primary, ScaleChannel::PointSize, None),
                "size",
                format!("{size_scale:?}"),
                vec![domain],
                vec![title.to_owned()],
                vec![fmt],
            ) {
                emit_size_guide_block(
                    title,
                    size_scale,
                    domain,
                    source.point_size_label_format_spec(),
                    layout_cursor,
                    theme,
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
            let raw_title = source.line_width_label_spec().as_str();
            let title = if raw_title.is_empty() {
                values.name()
            } else {
                raw_title
            };
            let fmt = source
                .line_width_label_format_spec()
                .map(|f| std::sync::Arc::new(f.try_copy().unwrap_or_default()));
            if !should_dedup_full(
                seen_full,
                scales.full_group(primary, ScaleChannel::LineWidth, None),
                "width",
                format!("{width_scale:?}"),
                vec![domain],
                vec![title.to_owned()],
                vec![fmt],
            ) {
                emit_width_guide_block(
                    title,
                    width_scale,
                    domain,
                    source.line_width_label_format_spec(),
                    layout_cursor,
                    theme,
                    request,
                    scope,
                    binding,
                    snap,
                )?;
            }
        }
    }

    if let Some(ColorChannel::Numeric { values, unit }) = source.point_color_spec() {
        let selection = source.continuous_selection_in(theme.color_scales())?;
        let domain = resolve_numeric_color_domain(
            source,
            Some(scales),
            primary,
            ScaleChannel::PointColor,
            values,
            &selection,
        )?;
        let default_title = match unit {
            Some(u) => format!("{} ({u})", values.name()),
            None => values.name().to_owned(),
        };
        let title = source
            .color_label_text()
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_title);
        let fmt_arc = scales
            .color_format(primary, ScaleChannel::PointColor, None)
            .cloned()
            .or_else(|| source.color_label_format_spec().cloned());
        if !should_dedup_full(
            seen_full,
            scales.full_group(primary, ScaleChannel::PointColor, None),
            "color_num",
            format!("{selection:?}"),
            vec![domain],
            vec![title.to_owned()],
            vec![fmt_arc.clone()],
        ) {
            emit_numeric_colorbar_block(
                title,
                &selection,
                domain,
                fmt_arc.as_deref(),
                layout_cursor,
                theme,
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
                let selection = source.continuous_selection_in(theme.color_scales())?;
                let domain = resolve_numeric_color_domain(
                    source,
                    Some(scales),
                    primary,
                    concrete,
                    values,
                    &selection,
                )?;
                let default_title = source
                    .get_labels()
                    .resolve(values.name())
                    .unwrap_or_else(|_| values.name().to_owned());
                let title = source
                    .color_label_text()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&default_title);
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
                    vec![title.to_owned()],
                    vec![fmt_arc.clone()],
                ) {
                    emit_numeric_colorbar_block(
                        title,
                        &selection,
                        domain,
                        fmt_arc.as_deref(),
                        layout_cursor,
                        theme,
                        request,
                        scope,
                        binding,
                        snap,
                    )?;
                }
            }
        }
    }

    if let Some(ColorChannel::Categorical(cats)) = source.point_color_spec() {
        let title_text = source
            .color_label_text()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| cats.original_name());
        let shared_order = scales.categorical_order(primary, ScaleChannel::PointColor, None);
        let explicit_cat = source.categorical_color_scale_spec();
        if !should_dedup_full(
            seen_full,
            scales.full_group(primary, ScaleChannel::PointColor, None),
            "color_cat",
            format!("{explicit_cat:?}|{shared_order:?}"),
            Vec::new(),
            vec![title_text.to_owned()],
            Vec::new(),
        ) {
            emit_categorical_color_block(
                source,
                cats,
                title_text,
                explicit_cat,
                shared_order,
                layout_cursor,
                theme,
                request,
                scope,
                snap,
            )?;
        }
    }

    if let Some(ColorChannel::Components {
        values,
        scale,
        units,
    }) = source.point_color_spec()
    {
        let raw_cols: Vec<Vec<Option<f64>>> = values
            .iter()
            .map(|col| (0..col.len()).map(|i| col.get(i).flatten()).collect())
            .collect();
        let slices: Vec<&[Option<f64>]> = raw_cols.iter().map(Vec::as_slice).collect();
        let mut domains = scale.train_domains(&slices)?;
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
        let titles: Vec<String> = (0..scale.arity())
            .map(|idx| {
                let base = scale
                    .get_labels()
                    .get(idx)
                    .and_then(|o| o.as_deref())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| values[idx].name());
                match units.get(idx).and_then(|u| u.as_deref()) {
                    Some(u) if !u.is_empty() => format!("{base} ({u})"),
                    _ => base.to_owned(),
                }
            })
            .collect();
        let formats: Vec<Option<std::sync::Arc<crate::numeric::format::NumericFormat>>> = (0
            ..scale.arity())
            .map(|idx| {
                scales
                    .color_format(primary, ScaleChannel::PointColor, Some(idx))
                    .cloned()
                    .or_else(|| {
                        source
                            .component_color_format_spec(idx)
                            .and_then(|f| f.try_copy().ok())
                            .map(std::sync::Arc::new)
                    })
            })
            .collect();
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
    layer: &crate::elements::scene::AuthoredLayer,
    root_height: f64,
    layout_cursor: &mut GuideColumnCursor,
    seen_full: &mut Vec<EmittedFullGuide>,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    if let Some((values, size_scale)) = layer.point_size.as_ref() {
        let domain = host_scales
            .numeric_domain(slot, ScaleChannel::PointSize, None)
            .or_else(|| size_scale.get_domain())
            .or_else(|| finite_numeric_domain(values))
            .unwrap_or((0.0, 1.0));
        let title = values.name();
        if !should_dedup_full(
            seen_full,
            host_scales.full_group(slot, ScaleChannel::PointSize, None),
            "size",
            format!("{size_scale:?}"),
            vec![domain],
            vec![title.to_owned()],
            vec![None],
        ) {
            emit_size_guide_block(
                title,
                size_scale,
                domain,
                None,
                layout_cursor,
                theme,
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
        let title = values.name();
        if !should_dedup_full(
            seen_full,
            host_scales.full_group(slot, ScaleChannel::LineWidth, None),
            "width",
            format!("{width_scale:?}"),
            vec![domain],
            vec![title.to_owned()],
            vec![None],
        ) {
            emit_width_guide_block(
                title,
                width_scale,
                domain,
                None,
                layout_cursor,
                theme,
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
                let selection = match layer
                    .continuous_color_scale
                    .as_ref()
                    .or_else(|| host.continuous_color_scale_spec())
                {
                    Some(s) => s.resolved_in(theme.color_scales())?,
                    None => crate::theme::ContinuousColorScale::sequential(
                        Some(theme.color_scales().get_sequential().clone()),
                        None,
                    )?,
                };
                let domain = resolve_numeric_color_domain(
                    host,
                    Some(host_scales),
                    slot,
                    ScaleChannel::PointColor,
                    values,
                    &selection,
                )?;
                let title = match unit {
                    Some(u) => format!("{} ({u})", values.name()),
                    None => values.name().to_owned(),
                };
                let fmt_arc = host_scales
                    .color_format(slot, ScaleChannel::PointColor, None)
                    .cloned();
                if !should_dedup_full(
                    seen_full,
                    host_scales.full_group(slot, ScaleChannel::PointColor, None),
                    "color_num",
                    format!("{selection:?}"),
                    vec![domain],
                    vec![title.clone()],
                    vec![fmt_arc.clone()],
                ) {
                    emit_numeric_colorbar_block(
                        &title,
                        &selection,
                        domain,
                        fmt_arc.as_deref(),
                        layout_cursor,
                        theme,
                        request,
                        scope,
                        binding,
                        snap,
                    )?;
                }
            }
            ColorChannel::Categorical(cats) => {
                let title = cats.original_name();
                let explicit_cat = layer
                    .categorical_color_scale
                    .as_ref()
                    .or_else(|| host.categorical_color_scale_spec());
                let shared_order =
                    host_scales.categorical_order(slot, ScaleChannel::PointColor, None);
                if !should_dedup_full(
                    seen_full,
                    host_scales.full_group(slot, ScaleChannel::PointColor, None),
                    "color_cat",
                    format!("{explicit_cat:?}|{shared_order:?}"),
                    Vec::new(),
                    vec![title.to_owned()],
                    Vec::new(),
                ) {
                    emit_categorical_color_block(
                        host,
                        cats,
                        title,
                        explicit_cat,
                        shared_order,
                        layout_cursor,
                        theme,
                        request,
                        scope,
                        snap,
                    )?;
                }
            }
            ColorChannel::Components {
                values,
                scale,
                units,
            } => {
                let raw_cols: Vec<Vec<Option<f64>>> = values
                    .iter()
                    .map(|col| (0..col.len()).map(|i| col.get(i).flatten()).collect())
                    .collect();
                let slices: Vec<&[Option<f64>]> = raw_cols.iter().map(Vec::as_slice).collect();
                let mut domains = scale.train_domains(&slices)?;
                for (idx, dom) in domains.iter_mut().enumerate() {
                    if let Some(shared) =
                        host_scales.numeric_domain(slot, ScaleChannel::PointColor, Some(idx))
                    {
                        *dom = shared;
                    }
                }
                let titles: Vec<String> = (0..scale.arity())
                    .map(|idx| {
                        let base = scale
                            .get_labels()
                            .get(idx)
                            .and_then(|o| o.as_deref())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| values[idx].name());
                        match units.get(idx).and_then(|u| u.as_deref()) {
                            Some(u) if !u.is_empty() => format!("{base} ({u})"),
                            _ => base.to_owned(),
                        }
                    })
                    .collect();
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
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders one bubble size guide block"
)]
fn emit_size_guide_block(
    title: &str,
    size_scale: &crate::scales::SizeScale,
    domain: (f64, f64),
    format: Option<&crate::numeric::format::NumericFormat>,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let base_x = layout_cursor.reserve(86.0);
    let cursor_y = &mut layout_cursor.cursor_y;
    if let Some(placed) = plan_label(
        request,
        theme,
        scope,
        title,
        0.9,
        Point2D::new(base_x, *cursor_y),
        TextAnchor::Start,
        0.0,
    ) {
        snap.texts.push(placed);
        *cursor_y -= 16.0;
    }
    let reps = crate::scales::channels::representative_values(domain);
    let labs = format_guide_values(binding, NumericRole::PointSizeLabels, domain, format, &reps)?;
    let max_r = size_scale.radius_range().1.max(4.0);
    for (&val, label) in reps.iter().zip(&labs) {
        let r = size_scale.map(val, domain);
        let step = (r * 2.0 + 4.0).max(14.0);
        let cy = *cursor_y - step * 0.5;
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
        snap.unclipped_points
            .push((Point2D::new(base_x + max_r, cy), p_style));
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            label,
            0.82,
            Point2D::new(base_x + max_r * 2.0 + 6.0, cy),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
        }
        *cursor_y -= step;
    }
    *cursor_y -= 10.0;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "renders one line width guide block"
)]
fn emit_width_guide_block(
    title: &str,
    width_scale: &crate::scales::WidthScale,
    domain: (f64, f64),
    format: Option<&crate::numeric::format::NumericFormat>,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let base_x = layout_cursor.reserve(74.0);
    let cursor_y = &mut layout_cursor.cursor_y;
    if let Some(placed) = plan_label(
        request,
        theme,
        scope,
        title,
        0.9,
        Point2D::new(base_x, *cursor_y),
        TextAnchor::Start,
        0.0,
    ) {
        snap.texts.push(placed);
        *cursor_y -= 16.0;
    }
    let reps = crate::scales::channels::representative_values(domain);
    let labs = format_guide_values(binding, NumericRole::LineWidthLabels, domain, format, &reps)?;
    for (&val, label) in reps.iter().zip(&labs) {
        let w = width_scale.map(val, domain);
        let cy = *cursor_y - 7.0;
        #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
        let l_style = solid_line(Color::rgb(60, 90, 130), w as f32);
        snap.unclipped_lines.push((
            vec![Point2D::new(base_x, cy), Point2D::new(base_x + 22.0, cy)],
            l_style,
        ));
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            label,
            0.82,
            Point2D::new(base_x + 28.0, cy),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
        }
        *cursor_y -= 14.0;
    }
    *cursor_y -= 10.0;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "renders one continuous colorbar block with extremes and ticks"
)]
fn emit_numeric_colorbar_block(
    title: &str,
    selection: &crate::theme::ContinuousColorScale,
    domain: (f64, f64),
    format: Option<&crate::numeric::format::NumericFormat>,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let base_x = layout_cursor.reserve(116.0);
    let cursor_y = &mut layout_cursor.cursor_y;
    if let Some(placed) = plan_label(
        request,
        theme,
        scope,
        title,
        0.9,
        Point2D::new(base_x, *cursor_y),
        TextAnchor::Start,
        0.0,
    ) {
        snap.texts.push(placed);
        *cursor_y -= 14.0;
    }
    let resolved_color = crate::theme::ContinuousColors::selected(domain, selection)?;
    let bar_h = 84.0_f64;
    let bar_w = 12.0_f64;
    let bar_bot = *cursor_y - bar_h;
    if let Some(blocks) = resolved_color.binned_blocks()? {
        for (f0, f1, rgb) in blocks {
            let col = Color::rgb(rgb.0, rgb.1, rgb.2);
            let sy0 = bar_bot + f0 * bar_h;
            let sy1 = bar_bot + f1 * bar_h;
            snap.unclipped_polygons.push((
                vec![
                    Point2D::new(base_x, sy0),
                    Point2D::new(base_x + bar_w, sy0),
                    Point2D::new(base_x + bar_w, sy1),
                    Point2D::new(base_x, sy1),
                ],
                FillStyle::new(col, col, 0.0),
            ));
        }
    } else if !selection.has_transparency() && (domain.1 - domain.0).abs() > 0.0 {
        let stops = resolved_color.guide_stops(&[])?;
        let rect = PixelRect::new(base_x, base_x + bar_w, bar_bot, *cursor_y);
        let start = Point2D::new(base_x + 0.5 * bar_w, bar_bot);
        let end = Point2D::new(base_x + 0.5 * bar_w, *cursor_y);
        snap.unclipped_gradients.push((rect, start, end, stops));
    } else {
        let slices = 24_usize;
        for i in 0..slices {
            #[expect(
                clippy::cast_precision_loss,
                reason = "small fixed colorbar slice count"
            )]
            let t0 = i as f64 / slices as f64;
            #[expect(
                clippy::cast_precision_loss,
                reason = "small fixed colorbar slice count"
            )]
            let t1 = (i + 1) as f64 / slices as f64;
            let tm = f64::midpoint(t0, t1);
            let data_v = resolved_color.invert_or_linear(tm)?;
            let rgb = resolved_color.color_rgba(Some(data_v))?;
            let sy0 = bar_bot + t0 * bar_h;
            let sy1 = bar_bot + t1 * bar_h;
            snap.unclipped_polygons.push((
                vec![
                    Point2D::new(base_x, sy0),
                    Point2D::new(base_x + bar_w, sy0),
                    Point2D::new(base_x + bar_w, sy1),
                    Point2D::new(base_x, sy1),
                ],
                FillStyle::new(rgb, rgb, 0.0),
            ));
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
        let top = *cursor_y;
        snap.unclipped_polygons.push((
            vec![
                Point2D::new(base_x, top + 1.0),
                Point2D::new(base_x + bar_w, top + 1.0),
                Point2D::new(base_x + 0.5 * bar_w, top + 1.0 + cap_h),
            ],
            FillStyle::new(over, over, 0.0),
        ));
    }
    let (reps, fracs) = crate::decorations::legend::descriptor::domain_tick_values_and_fractions(
        domain,
        selection.get_center(),
        Some(selection),
    )?;
    let labs = format_guide_values(binding, NumericRole::ContinuousColor, domain, format, &reps)?;
    for (label, f) in labs.iter().zip(fracs.iter().copied()) {
        let ty = bar_bot + f * bar_h;
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            label,
            0.8,
            Point2D::new(base_x + bar_w + 5.0, ty),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
        }
    }
    *cursor_y -= bar_h + 18.0;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "renders one categorical point_color legend block with RawKey order and zero token leaks"
)]
fn emit_categorical_color_block(
    source: &PlotDescription,
    cats: &crate::CategoryValues,
    title_text: &str,
    explicit_cat: Option<&crate::theme::CategoricalColorScale>,
    shared_order: Option<&[crate::data::RawKey]>,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let mut order: Vec<(String, crate::data::RawKey, Option<String>)> = Vec::new();
    let labels_policy = source.get_labels();
    if let Some(shared) = shared_order {
        for key in shared {
            if order.iter().any(|(_, k, _)| k == key) {
                continue;
            }
            let local_raw = (0..cats.len()).find_map(|i| {
                (cats.key_at(i).as_ref() == Some(key))
                    .then(|| cats.get(i).flatten())
                    .flatten()
                    .map(str::to_owned)
            });
            let raw = local_raw.unwrap_or_else(|| crate::labels::format_raw_key_display(key));
            let disp = labels_policy
                .source_explicit_display(&raw, key)
                .map(str::to_owned);
            order.push((raw, key.clone(), disp));
        }
    }
    for i in 0..cats.len() {
        if let Some(raw) = cats.get(i).flatten() {
            let key = cats
                .key_at(i)
                .unwrap_or_else(|| source.resolve_level_key(Some(cats), raw));
            if order.iter().any(|(_, k, _)| k == &key) {
                continue;
            }
            let disp = labels_policy
                .source_explicit_display(raw, &key)
                .map(str::to_owned);
            order.push((raw.to_owned(), key, disp));
        }
    }
    if order.is_empty() {
        return Ok(());
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "bounded categorical legend count"
    )]
    let est_h = 24.0 + (order.len() as f64) * 13.0;
    let base_x = layout_cursor.reserve(est_h);
    let cursor_y = &mut layout_cursor.cursor_y;
    if !title_text.is_empty() {
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            title_text,
            0.85,
            Point2D::new(base_x, *cursor_y),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
        }
        *cursor_y -= 14.0;
    }
    let entry_refs: Vec<(&str, &crate::data::RawKey, Option<&str>, bool)> = order
        .iter()
        .map(|(r, k, d)| (r.as_str(), k, d.as_deref(), true))
        .collect();
    let resolved_cat_labels =
        labels_policy.resolve_key_domain("point color legend", &entry_refs)?;
    let palette = explicit_cat
        .and_then(crate::theme::CategoricalColorScale::palette)
        .map(crate::theme::QualitativePalette::colors);
    let mapping = explicit_cat.and_then(crate::theme::CategoricalColorScale::map);
    let acc = crate::theme::AccentColors::resolve(theme.marks.get_accents(), order.len().max(1))?;
    let swatch = 8.0_f64;
    let row_step = 13.0_f64;
    for (idx, ((_, key, _), display_label)) in order.iter().zip(&resolved_cat_labels).enumerate() {
        let mapped = mapping.and_then(|m| {
            let key_str = match key {
                crate::data::RawKey::String(s) => Some(s.as_str()),
                _ => None,
            };
            key_str.and_then(|ks| m.entries().find(|&(k, _)| k == ks).map(|(_, c)| c))
        });
        let col = if let Some(c) = mapped {
            Color::from(c)
        } else if let Some(seeds) = palette.filter(|s| !s.is_empty()) {
            Color::from(seeds[idx % seeds.len()])
        } else {
            let (r, g, b) = acc.color(idx)?;
            Color::rgb(r, g, b)
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "bounded categorical legend index"
        )]
        let cy = *cursor_y - (idx as f64) * row_step;
        let half = 0.5 * swatch;
        snap.unclipped_polygons.push((
            vec![
                Point2D::new(base_x, cy - half),
                Point2D::new(base_x + swatch, cy - half),
                Point2D::new(base_x + swatch, cy + half),
                Point2D::new(base_x, cy + half),
            ],
            FillStyle::new(col, col, 0.0),
        ));
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            display_label,
            0.8,
            Point2D::new(base_x + swatch + 5.0, cy),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
        }
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "bounded categorical legend count"
    )]
    {
        *cursor_y -= (order.len() as f64) * row_step + 10.0;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "renders bivariate 2D or multi-bar 3+ component color key block"
)]
fn emit_component_color_block(
    scale: &crate::scales::ComponentColorScale,
    domains: &[(f64, f64)],
    titles: &[String],
    formats: &[Option<std::sync::Arc<crate::numeric::format::NumericFormat>>],
    root_height: f64,
    layout_cursor: &mut GuideColumnCursor,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let est_h = if scale.arity() == 2 {
        104.0
    } else {
        #[expect(clippy::cast_precision_loss, reason = "small arity")]
        let a = scale.arity() as f64;
        20.0 + a * 34.0
    };
    let base_x = layout_cursor.reserve(est_h);
    let cursor_y = layout_cursor.cursor_y;
    let resolved = scale.prepare(domains, Some(theme.color_scales()))?;
    let comp_title = |idx: usize| -> String { titles.get(idx).cloned().unwrap_or_default() };
    let comp_fmt = |idx: usize| -> Option<&crate::numeric::format::NumericFormat> {
        formats.get(idx).and_then(Option::as_deref)
    };
    if scale.arity() == 2 {
        let is_circle = scale.get_shape() == Some(crate::scales::TableShape::Circle);
        let (nx, ny) = match (scale.get_lut(), scale.get_sampling()) {
            (Some(lut), Some(crate::scales::TableSampling::Cells)) => (lut.cols(), lut.rows()),
            _ => (16, 16),
        };
        let key_size = 56.0_f64;
        let kx0 = base_x + 4.0;
        let ky0 = cursor_y - key_size - 14.0;
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            &comp_title(1),
            0.78,
            Point2D::new(kx0, ky0 + key_size + 7.0),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
        }
        #[expect(clippy::cast_precision_loss, reason = "bounded guide grid")]
        let (nxf, nyf) = (nx as f64, ny as f64);
        let mut circle_polys = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                let u0 = i as f64 / nxf;
                #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                let u1 = (i + 1) as f64 / nxf;
                #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                let v0 = j as f64 / nyf;
                #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                let v1 = (j + 1) as f64 / nyf;
                let mut u = f64::midpoint(u0, u1);
                let mut v = f64::midpoint(v0, v1);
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
                let Some(c) = resolved.sample_unit_2d(u, v)? else {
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
            snap.clipped_guide_polygons.push((circle_d, circle_polys));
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
        // Independent axis 0 (horizontal) & axis 1 (vertical) formatting!
        let x_vals = [domains[0].0, domains[0].1];
        let x_labs = format_guide_values(
            binding,
            NumericRole::ContinuousColor,
            domains[0],
            comp_fmt(0),
            &x_vals,
        )?;
        let y_vals = [domains[1].0, domains[1].1];
        let y_labs = format_guide_values(
            binding,
            NumericRole::ContinuousColor,
            domains[1],
            comp_fmt(1),
            &y_vals,
        )?;
        for (idx, lab) in x_labs.iter().enumerate() {
            let tx = if idx == 0 { kx0 } else { kx0 + key_size };
            let anchor = if idx == 0 {
                TextAnchor::Start
            } else {
                TextAnchor::End
            };
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                lab,
                0.72,
                Point2D::new(tx, ky0 - 8.0),
                anchor,
                0.0,
            ) {
                snap.texts.push(placed);
            }
        }
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            &comp_title(0),
            0.76,
            Point2D::new(kx0 + key_size * 0.5, ky0 - 18.0),
            TextAnchor::Middle,
            0.0,
        ) {
            snap.texts.push(placed);
        }
        for (idx, lab) in y_labs.iter().enumerate() {
            let ty = if idx == 0 { ky0 } else { ky0 + key_size };
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                lab,
                0.72,
                Point2D::new(kx0 + key_size + 4.0, ty),
                TextAnchor::Start,
                0.0,
            ) {
                snap.texts.push(placed);
            }
        }
        if let Some(mode) = scale.get_combination() {
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                &format!("mode: {}", mode.as_str()),
                0.70,
                Point2D::new(kx0, ky0 - 29.0),
                TextAnchor::Start,
                0.0,
            ) {
                snap.texts.push(placed);
            }
        }
        layout_cursor.cursor_y = ky0 - 40.0;
    } else if let (Some(comp_scales), Some(mode)) = (scale.get_scales(), scale.get_combination()) {
        // 3+ component combination: explicit per-component ramps + formula label (never 1 scalar bar!).
        let mut cy = cursor_y;
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            &format!("combine: {}", mode.as_str()),
            0.80,
            Point2D::new(base_x, cy),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
            cy -= 13.0;
        }
        let bar_w = 56.0_f64;
        let bar_h = 8.0_f64;
        for (k, cs) in comp_scales.iter().enumerate() {
            let dom = domains[k];
            let sel = cs.resolved_in(theme.color_scales())?;
            let rc = crate::theme::ContinuousColors::selected(dom, &sel)?;
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                &comp_title(k),
                0.74,
                Point2D::new(base_x, cy),
                TextAnchor::Start,
                0.0,
            ) {
                snap.texts.push(placed);
                cy -= 10.0;
            }
            for s in 0..12_u8 {
                let t0 = f64::from(s) / 12.0;
                let t1 = f64::from(s + 1) / 12.0;
                let c = rc.color_rgba(Some(rc.invert_or_linear(f64::midpoint(t0, t1))?))?;
                snap.unclipped_polygons.push((
                    vec![
                        Point2D::new(base_x + t0 * bar_w, cy - bar_h),
                        Point2D::new(base_x + t1 * bar_w, cy - bar_h),
                        Point2D::new(base_x + t1 * bar_w, cy),
                        Point2D::new(base_x + t0 * bar_w, cy),
                    ],
                    FillStyle::new(c, c, 0.0),
                ));
            }
            let labs = format_guide_values(
                binding,
                NumericRole::ContinuousColor,
                dom,
                comp_fmt(k),
                &[dom.0, dom.1],
            )?;
            for (li, lab) in labs.iter().enumerate() {
                let lx = if li == 0 { base_x } else { base_x + bar_w };
                let anchor = if li == 0 {
                    TextAnchor::Start
                } else {
                    TextAnchor::End
                };
                if let Some(placed) = plan_label(
                    request,
                    theme,
                    scope,
                    lab,
                    0.68,
                    Point2D::new(lx, cy - bar_h - 7.0),
                    anchor,
                    0.0,
                ) {
                    snap.texts.push(placed);
                }
            }
            cy -= bar_h + 18.0;
        }
        layout_cursor.cursor_y = cy;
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

fn resolve_numeric_color_domain(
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
) -> Result<Vec<String>> {
    if let Some(fmt) = format {
        Ok(format_axis_tick_set(
            binding,
            role,
            None,
            range,
            &AxisScale::Linear,
            NumericRangeOrigin::Automatic,
            fmt,
            values,
            false,
        )?
        .labels)
    } else {
        values
            .iter()
            .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
            .collect()
    }
}
