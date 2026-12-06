//! Measurement and rendering of secondary axes, custom 2D coordinate grids,
//! floating axes, and active numeric aesthetic channel guides (`point_size`,
//! `line_width`, and `Scatter::point_color`).

use crate::builder::PlotDescription;
use crate::coordinates::{
    AxisRef, AxisScale, AxisSide, CoordinateFrame, CoordinateGrid, Coordinates, FloatingAxis,
    SecondaryAxis, SecondaryAxisKind,
};
use crate::layout::{fit, PixelRect, Projection};
use crate::numeric::source::{format_minor_axis_ticks, NumericBinding};
use crate::render::backend::{
    with_clip, Backend, FillStyle, LineStyle, PlacedText, PlannedTextPlacement, Point2D,
    PointStyle, TextAnchor,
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
pub(crate) fn extra_gutters(source: &PlotDescription) -> (f64, f64, f64, f64) {
    let mut left = 0.0_f64;
    let mut right = 0.0_f64;
    let mut bottom = 0.0_f64;
    let mut top = 0.0_f64;
    for sec in source.secondary_axes_spec() {
        if !sec.get_options().visible {
            continue;
        }
        match sec.side() {
            AxisSide::Top => top += SECONDARY_AXIS_STRIDE_PX,
            AxisSide::Right => right += SECONDARY_AXIS_STRIDE_PX,
            AxisSide::Bottom => bottom += SECONDARY_AXIS_STRIDE_PX,
            AxisSide::Left => left += SECONDARY_AXIS_STRIDE_PX,
        }
    }
    if has_visible_channel_guide(source) {
        right += CHANNEL_GUIDE_WIDTH_PX;
    }
    (left, right, bottom, top)
}

#[must_use]
pub(crate) fn has_visible_channel_guide(source: &PlotDescription) -> bool {
    if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
        return false;
    }
    let has_size = source.point_size_spec().is_some() && source.point_size_legend_spec();
    let has_width = source.line_width_spec().is_some() && source.line_width_legend_spec();
    let has_color = matches!(
        source.point_color_spec(),
        Some(
            ColorChannel::Numeric { .. }
                | ColorChannel::Categorical(_)
                | ColorChannel::Components { .. }
        )
    );
    has_size || has_width || has_color
}

/// Apply secondary-axis / channel-guide insets while ensuring the remaining panel box stays positive.
#[must_use]
pub(crate) fn inset_panel_box(
    panel: (f64, f64, f64, f64),
    source: &PlotDescription,
) -> (f64, f64, f64, f64) {
    let (dl, dr, db, dt) = extra_gutters(source);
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

#[derive(Debug)]
pub(crate) struct CoordinateExtrasSnapshot {
    panel_clip: PixelRect,
    clipped_lines: Vec<(Vec<Point2D>, LineStyle)>,
    unclipped_lines: Vec<(Vec<Point2D>, LineStyle)>,
    unclipped_polygons: Vec<(Vec<Point2D>, FillStyle)>,
    unclipped_points: Vec<(Point2D, PointStyle)>,
    texts: Vec<PlacedText>,
}

impl CoordinateExtrasSnapshot {
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "collects all optional coordinate/secondary/channel decorations in one deterministic pass"
    )]
    pub(crate) fn measure(
        source: &PlotDescription,
        projection: &Projection,
        root_box: PixelRect,
        theme: &ResolvedTheme,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        binding: NumericBinding<'_>,
        shared_secondary: &std::collections::HashMap<AxisRef, ((f64, f64), Option<f64>)>,
        geometry: &mut GeometrySnapshot,
    ) -> Result<Option<Self>> {
        let coords = source.coordinates_spec();
        let has_coords = !coords.is_cartesian();
        let has_grids = !source.coordinate_grids_spec().is_empty();
        let has_floating = !source.floating_axes_spec().is_empty();
        let has_secondary = !source.secondary_axes_spec().is_empty();
        let has_guides = has_visible_channel_guide(source);
        if !has_coords && !has_grids && !has_floating && !has_secondary && !has_guides {
            return Ok(None);
        }

        let mut snap = Self {
            panel_clip: projection.panel_box(),
            clipped_lines: Vec::new(),
            unclipped_lines: Vec::new(),
            unclipped_polygons: Vec::new(),
            unclipped_points: Vec::new(),
            texts: Vec::new(),
        };

        let spine_color = Color::rgb(60, 60, 60);
        let grid_color = Color::rgba(140, 140, 140, 0.45)?;

        // 1. Host custom 2D coordinate isolines & domain boundary frame.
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

        // 2. Overlay readable coordinate grids (output lies in host scientific plane; host data untouched).
        for grid in source.coordinate_grids_spec() {
            if !grid.visible {
                continue;
            }
            emit_overlay_grid(grid, projection, grid_color, &mut snap);
        }

        // 3. Floating curved axes (host Coordinates or named CoordinateGrid).
        for floating in source.floating_axes_spec() {
            if !floating.options.visible {
                continue;
            }
            emit_floating_axis(
                source,
                floating,
                projection,
                theme,
                request,
                scope,
                binding,
                spine_color,
                &mut snap,
            )?;
        }

        // 4. Secondary axes (Converted and Independent) stacked cleanly per physical edge.
        let mut counts = [0_usize; 4];
        for sec in source.secondary_axes_spec() {
            let slot = match sec.side() {
                AxisSide::Top => 0,
                AxisSide::Right => 1,
                AxisSide::Bottom => 2,
                AxisSide::Left => 3,
            };
            let idx = counts[slot];
            counts[slot] += 1;
            if !sec.get_options().visible {
                continue;
            }
            emit_secondary_axis(
                source,
                sec,
                idx,
                projection,
                theme,
                request,
                scope,
                binding,
                shared_secondary,
                spine_color,
                &mut snap,
            )?;
        }

        // 5. Channel guides (point_size, line_width, Scatter point_color).
        if has_guides {
            emit_channel_guides(
                source, counts[1], projection, theme, request, scope, binding, &mut snap,
            )?;
        }

        // Clamp every placed label strictly within the root box so formatted
        // edge ticks or tight trial rounds never spill outside `[0, width] x [0, height]`.
        let safe_root = PixelRect::new(
            root_box.x0 + 1.0,
            (root_box.x1 - 1.0).max(root_box.x0 + 1.0),
            root_box.y0 + 1.0,
            (root_box.y1 - 1.0).max(root_box.y0 + 1.0),
        );
        for txt in &mut snap.texts {
            clamp_placed_text(txt, safe_root);
        }

        // Register all frozen geometry into GeometrySnapshot.
        let clip_rect = crate::render::backend::validate_clip_region(snap.panel_clip)?.panel();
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
        for (pt, style) in &snap.unclipped_points {
            geometry.scatter(&[*pt], style, root_box)?;
        }
        for txt in &snap.texts {
            geometry.text(txt.placement, &txt.plan, Some(root_box))?;
        }
        Ok(Some(snap))
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        if !self.clipped_lines.is_empty() {
            with_clip(backend, self.panel_clip, |backend| {
                for (pts, style) in &self.clipped_lines {
                    if pts.len() >= 2 {
                        backend.draw_line(pts, style)?;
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
        for (pts, style) in &self.unclipped_lines {
            if pts.len() >= 2 {
                backend.draw_line(pts, style)?;
            }
        }
        for (pt, style) in &self.unclipped_points {
            backend.draw_scatter(&[*pt], style)?;
        }
        for txt in &self.texts {
            txt.draw(backend)?;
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
    source: &PlotDescription,
    coords: &Coordinates,
    projection: &Projection,
    grid_color: Color,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) {
    let ((u0, u1), (v0, v1)) = coords.domain().map_or(
        (projection.x_range(), projection.y_range()),
        crate::coordinates::Domain2D::bounds,
    );
    let x_breaks = &source.x_axis_spec().breaks;
    let y_breaks = &source.y_axis_spec().breaks;
    let grid_style = solid_line(grid_color, 0.75);
    let samples = 48_usize;
    for i in 0..=4_usize {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small fixed 4-step isoline loop"
        )]
        let t = i as f64 / 4.0;
        let u = u0 + t * (u1 - u0);
        if !x_breaks.iter().any(|b| b.contains_open(u)) {
            for (s0, s1) in FloatingAxis::sample_varying_segments((v0, v1), y_breaks) {
                let mut pts = Vec::new();
                for k in 0..=samples {
                    #[expect(clippy::cast_precision_loss, reason = "fixed sample count")]
                    let f = k as f64 / samples as f64;
                    let v = s0 + f * (s1 - s0);
                    let (px, py) = projection.project(u, v);
                    if px.is_finite() && py.is_finite() {
                        pts.push(Point2D::new(px, py));
                    }
                }
                if pts.len() >= 2 {
                    snap.clipped_lines.push((pts, grid_style.clone()));
                }
            }
        }
        let v = v0 + t * (v1 - v0);
        if !y_breaks.iter().any(|b| b.contains_open(v)) {
            for (s0, s1) in FloatingAxis::sample_varying_segments((u0, u1), x_breaks) {
                let mut pts = Vec::new();
                for k in 0..=samples {
                    #[expect(clippy::cast_precision_loss, reason = "fixed sample count")]
                    let f = k as f64 / samples as f64;
                    let uu = s0 + f * (s1 - s0);
                    let (px, py) = projection.project(uu, v);
                    if px.is_finite() && py.is_finite() {
                        pts.push(Point2D::new(px, py));
                    }
                }
                if pts.len() >= 2 {
                    snap.clipped_lines.push((pts, grid_style.clone()));
                }
            }
        }
    }
    if coords.get_frame() == CoordinateFrame::Domain {
        if let Some(dom) = coords.domain() {
            let border = solid_line(spine_color, 1.2);
            for ring in dom.boundary_loops() {
                let mut pts = Vec::new();
                for seg in ring.windows(2) {
                    for k in 0..=24_usize {
                        #[expect(clippy::cast_precision_loss, reason = "fixed sample count")]
                        let f = k as f64 / 24.0;
                        let u = seg[0][0] + f * (seg[1][0] - seg[0][0]);
                        let v = seg[0][1] + f * (seg[1][1] - seg[0][1]);
                        let (px, py) = projection.project(u, v);
                        if px.is_finite() && py.is_finite() {
                            pts.push(Point2D::new(px, py));
                        }
                    }
                }
                if pts.len() >= 2 {
                    snap.unclipped_lines.push((pts, border.clone()));
                }
            }
        }
    }
}

fn emit_overlay_grid(
    grid: &CoordinateGrid,
    projection: &Projection,
    default_color: Color,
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
    let samples = 48_usize;
    let nu = grid.u_count.max(2);
    let nv = grid.v_count.max(2);
    for iu in 0..nu {
        #[expect(clippy::cast_precision_loss, reason = "small isoline count")]
        let u = u0 + (iu as f64 / (nu - 1) as f64) * (u1 - u0);
        let mut pts = Vec::new();
        for k in 0..=samples {
            #[expect(clippy::cast_precision_loss, reason = "fixed sample count")]
            let v = v0 + (k as f64 / samples as f64) * (v1 - v0);
            if let Ok([hx, hy]) = grid.coordinates.forward([u, v]) {
                let (px, py) = projection.project(hx, hy);
                if px.is_finite() && py.is_finite() {
                    pts.push(Point2D::new(px, py));
                }
            }
        }
        if pts.len() >= 2 {
            snap.clipped_lines.push((pts, style.clone()));
        }
    }
    for iv in 0..nv {
        #[expect(clippy::cast_precision_loss, reason = "small isoline count")]
        let v = v0 + (iv as f64 / (nv - 1) as f64) * (v1 - v0);
        let mut pts = Vec::new();
        for k in 0..=samples {
            #[expect(clippy::cast_precision_loss, reason = "fixed sample count")]
            let u = u0 + (k as f64 / samples as f64) * (u1 - u0);
            if let Ok([hx, hy]) = grid.coordinates.forward([u, v]) {
                let (px, py) = projection.project(hx, hy);
                if px.is_finite() && py.is_finite() {
                    pts.push(Point2D::new(px, py));
                }
            }
        }
        if pts.len() >= 2 {
            snap.clipped_lines.push((pts, style.clone()));
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "projects a single floating isoline axis with breaks, normal ticks, and formatted labels"
)]
fn emit_floating_axis(
    source: &PlotDescription,
    floating: &FloatingAxis,
    projection: &Projection,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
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
    let ((u0, u1), (v0, v1)) = coords.domain().map_or(
        (projection.x_range(), projection.y_range()),
        crate::coordinates::Domain2D::bounds,
    );
    let fix_x = floating.fixed == AxisRef::X;
    let extent = floating
        .extent
        .unwrap_or(if fix_x { (v0, v1) } else { (u0, u1) });
    let breaks = if overlay_grid.is_some() {
        &[][..]
    } else if fix_x {
        &source.y_axis_spec().breaks
    } else {
        &source.x_axis_spec().breaks
    };

    let map_pt = |t: f64| -> Option<Point2D> {
        let uv = if fix_x {
            [floating.at, t]
        } else {
            [t, floating.at]
        };
        let (px, py) = if let Some(grid) = overlay_grid {
            let [hx, hy] = grid.coordinates.forward(uv).ok()?;
            projection.project(hx, hy)
        } else {
            projection.project(uv[0], uv[1])
        };
        (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
    };

    let style = solid_line(spine_color, 1.1);
    let pieces = FloatingAxis::sample_varying_segments(extent, breaks);
    for &(s0, s1) in &pieces {
        let mut pts = Vec::new();
        for k in 0..=48_usize {
            #[expect(clippy::cast_precision_loss, reason = "fixed isoline sample count")]
            let t = s0 + (k as f64 / 48.0) * (s1 - s0);
            if let Some(pt) = map_pt(t) {
                pts.push(pt);
            }
        }
        if pts.len() >= 2 {
            snap.clipped_lines.push((pts, style.clone()));
        }
    }

    // Generate tick positions & labels along the varying coordinate.
    let (positions, labels): (Vec<f64>, Vec<String>) =
        if let Some(exact) = &floating.options.exact_ticks {
            let filtered: Vec<_> = exact
                .iter()
                .filter(|t| {
                    t.position >= extent.0
                        && t.position <= extent.1
                        && !breaks.iter().any(|b| b.contains_open(t.position))
                })
                .collect();
            (
                filtered.iter().map(|t| t.position).collect(),
                filtered.iter().map(|t| t.label.clone()).collect(),
            )
        } else {
            let mut pos = crate::coordinates::AxisScale::Linear.automatic_ticks(extent, 5)?;
            pos.retain(|&v| !breaks.iter().any(|b| b.contains_open(v)));
            let labs = format_axis_values(
                binding,
                if fix_x { &AxisRef::Y } else { &AxisRef::X },
                extent,
                &AxisScale::Linear,
                floating.options.format.as_deref(),
                &pos,
            )?;
            (pos, labs)
        };

    let eps = ((extent.1 - extent.0) * 1e-4).max(1e-7);
    for (&val, label) in positions.iter().zip(&labels) {
        let Some(pt) = map_pt(val) else { continue };
        let p_prev = map_pt((val - eps).max(extent.0)).unwrap_or(pt);
        let p_next = map_pt((val + eps).min(extent.1)).unwrap_or(pt);
        let tx = p_next.x - p_prev.x;
        let ty = p_next.y - p_prev.y;
        let len = tx.hypot(ty);
        let (nx, ny) = if len > 1e-9 {
            (ty / len, -tx / len)
        } else if fix_x {
            (-1.0, 0.0)
        } else {
            (0.0, -1.0)
        };
        let tick_end = Point2D::new(pt.x + nx * 4.5, pt.y + ny * 4.5);
        snap.clipped_lines.push((vec![pt, tick_end], style.clone()));
        let label_pt = Point2D::new(pt.x + nx * 12.0, pt.y + ny * 12.0);
        if let Some(mut placed) = plan_label(
            request,
            theme,
            scope,
            label,
            0.8,
            label_pt,
            TextAnchor::Middle,
            0.0,
        ) {
            clamp_placed_text(&mut placed, snap.panel_clip);
            snap.texts.push(placed);
        }
    }

    if let Some(title) = floating
        .options
        .label
        .as_ref()
        .map(crate::Text::as_str)
        .filter(|s| !s.is_empty())
    {
        let mid = f64::midpoint(extent.0, extent.1);
        let anchor_pt = map_pt(mid).or_else(|| {
            pieces
                .iter()
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
                .and_then(|&(s0, s1)| map_pt(f64::midpoint(s0, s1)))
        });
        if let Some(pt) = anchor_pt {
            if let Some(mut placed) = plan_label(
                request,
                theme,
                scope,
                title,
                0.95,
                Point2D::new(pt.x, pt.y - 22.0),
                TextAnchor::Middle,
                0.0,
            ) {
                clamp_placed_text(&mut placed, snap.panel_clip);
                snap.texts.push(placed);
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "measures and emits spine, major/minor ticks, labels and title for one secondary axis"
)]
fn emit_secondary_axis(
    source: &PlotDescription,
    sec: &SecondaryAxis,
    stack_index: usize,
    projection: &Projection,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    shared_secondary: &std::collections::HashMap<AxisRef, ((f64, f64), Option<f64>)>,
    spine_color: Color,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let (x0, x1, y0, y1) = projection.pixel_box();
    #[expect(
        clippy::cast_precision_loss,
        reason = "small number of stacked secondary axes"
    )]
    let offset = stack_index as f64 * SECONDARY_AXIS_STRIDE_PX;
    let horiz = sec.side().is_horizontal();
    let opts = sec.get_options();
    let base_range = if horiz {
        projection.x_range()
    } else {
        projection.y_range()
    };

    let sec_axis_ref = AxisRef::Secondary {
        side: sec.side(),
        index: stack_index,
    };
    let shared_sec = shared_secondary
        .get(&sec_axis_ref)
        .copied()
        .or_else(|| source.shared_secondary_range(&sec_axis_ref));
    // Determine secondary value range and mapping from secondary value -> pixel coordinate.
    let (sec_range, scale_used) = match sec.kind() {
        SecondaryAxisKind::Converted(transform) => {
            let scale_choice = opts.scale.clone();
            if let Some((sr, _)) = shared_sec {
                (sr, scale_choice)
            } else {
                let a = transform.forward(base_range.0)?;
                let b = transform.forward(base_range.1)?;
                let pair = if a <= b { (a, b) } else { (b, a) };
                (pair, scale_choice)
            }
        }
        SecondaryAxisKind::Independent => {
            let r = shared_sec
                .map(|(sr, _)| sr)
                .or(opts.window)
                .or_else(|| {
                    crate::elements::overlay::independent_secondary_auto_bounds(
                        source,
                        sec.side(),
                        stack_index,
                        horiz,
                    )
                })
                .unwrap_or(base_range);
            let _ = opts.scale.validate_range(r, "secondary axis")?;
            (r, opts.scale.clone())
        }
    };

    let map_sec_to_pixel = |val: f64| -> Option<f64> {
        match sec.kind() {
            SecondaryAxisKind::Converted(transform) => {
                let primary = transform.inverse(val).ok()?;
                let (px, py) = if horiz {
                    projection.project(primary, projection.y_range().0)
                } else {
                    projection.project(projection.x_range().0, primary)
                };
                let coord = if horiz { px } else { py };
                let (lo, hi) = if horiz { (x0, x1) } else { (y0, y1) };
                (coord.is_finite() && coord >= lo - 0.5 && coord <= hi + 0.5).then_some(coord)
            }
            SecondaryAxisKind::Independent => {
                if opts.breaks.iter().any(|b| b.contains_open(val)) {
                    return None;
                }
                let s_lo = scale_used.forward(sec_range.0).ok()?;
                let s_hi = scale_used.forward(sec_range.1).ok()?;
                let s = scale_used.forward(val).ok()?;
                let span = s_hi - s_lo;
                if span == 0.0 || !span.is_finite() {
                    return None;
                }
                let mut frac = (s - s_lo) / span;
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
    let spine_seg = if horiz {
        vec![Point2D::new(x0, spine_pos), Point2D::new(x1, spine_pos)]
    } else {
        vec![Point2D::new(spine_pos, y0), Point2D::new(spine_pos, y1)]
    };
    snap.unclipped_lines.push((spine_seg, spine_style.clone()));

    let (positions, labels): (Vec<f64>, Vec<String>) = if let Some(exact) = &opts.exact_ticks {
        (
            exact.iter().map(|t| t.position).collect(),
            exact.iter().map(|t| t.label.clone()).collect(),
        )
    } else {
        let eff_span = shared_sec.and_then(|(_, span)| span).unwrap_or_else(|| {
            if horiz {
                (x1 - x0).abs()
            } else {
                (y1 - y0).abs()
            }
        });
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded positive tick hint from CSS pixel span"
        )]
        let max_ticks = if shared_sec.and_then(|(_, s)| s).is_some() {
            ((eff_span.max(0.0) / 80.0).floor() as usize).clamp(2, 8)
        } else {
            5
        };
        let mut pos = scale_used.automatic_ticks(sec_range, max_ticks)?;
        pos.retain(|&v| !opts.breaks.iter().any(|b| b.contains_open(v)));
        let labs = format_axis_values(
            binding,
            &sec_axis_ref,
            sec_range,
            &scale_used,
            opts.format.as_deref(),
            &pos,
        )?;
        (pos, labs)
    };

    let tick_len = 4.5;
    for (&val, label) in positions.iter().zip(&labels) {
        let Some(coord) = map_sec_to_pixel(val) else {
            continue;
        };
        let (p0, p1, lbl_pt, anchor) = if horiz {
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
        };
        snap.unclipped_lines
            .push((vec![p0, p1], spine_style.clone()));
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

    // Optional minor ticks & formatted labels on secondary axis.
    if opts.minor_ticks.is_enabled() {
        let mpos = opts
            .minor_ticks
            .generate(&positions, sec_range, &scale_used, &opts.breaks)?;
        let mlabs = if opts.minor_ticks.labels_visible() {
            format_axis_values(
                binding,
                if horiz { &AxisRef::X } else { &AxisRef::Y },
                sec_range,
                &scale_used,
                opts.minor_ticks.get_format(),
                &mpos,
            )?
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

    // Optional axis title (or result_unit fallback if label omitted? No, only render explicit label).
    let title_text = opts
        .label
        .as_ref()
        .map(crate::Text::as_str)
        .filter(|s| !s.is_empty());
    if let Some(title) = title_text {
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
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "draws real proportional size, stroke width, and scatter color guides in right margin"
)]
fn emit_channel_guides(
    source: &PlotDescription,
    right_secondary_count: usize,
    projection: &Projection,
    theme: &ResolvedTheme,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    binding: NumericBinding<'_>,
    snap: &mut CoordinateExtrasSnapshot,
) -> Result<()> {
    let (_x0, x1, _y0, y1) = projection.pixel_box();
    #[expect(clippy::cast_precision_loss, reason = "small axis count")]
    let base_x = x1 + right_secondary_count as f64 * SECONDARY_AXIS_STRIDE_PX + 14.0;
    let mut cursor_y = y1 - 8.0;

    // 1. Point size bubble guide.
    if let Some((values, size_scale)) = source.point_size_spec() {
        if source.point_size_legend_spec() {
            let domain = source
                .shared_channel_domain(ScaleChannel::PointSize)
                .or_else(|| size_scale.get_domain())
                .or_else(|| finite_numeric_domain(values))
                .unwrap_or((0.0, 1.0));
            let raw_title = source.point_size_label_spec().as_str();
            let title = if raw_title.is_empty() {
                values.name()
            } else {
                raw_title
            };
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                title,
                0.9,
                Point2D::new(base_x, cursor_y),
                TextAnchor::Start,
                0.0,
            ) {
                snap.texts.push(placed);
                cursor_y -= 16.0;
            }
            let reps = crate::scales::channels::representative_values(domain);
            let labs = format_axis_values(
                binding,
                &AxisRef::Y,
                domain,
                &AxisScale::Linear,
                source.point_size_label_format_spec(),
                &reps,
            )?;
            let max_r = size_scale.radius_range().1.max(4.0);
            for (&val, label) in reps.iter().zip(&labs) {
                let r = size_scale.map(val, domain);
                let step = (r * 2.0 + 4.0).max(14.0);
                let cy = cursor_y - step * 0.5;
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
                cursor_y -= step;
            }
            cursor_y -= 10.0;
        }
    }

    // 2. Line width guide.
    if let Some((values, width_scale)) = source.line_width_spec() {
        if source.line_width_legend_spec() {
            let domain = source
                .shared_channel_domain(ScaleChannel::LineWidth)
                .or_else(|| width_scale.get_domain())
                .or_else(|| finite_numeric_domain(values))
                .unwrap_or((0.0, 1.0));
            let raw_title = source.line_width_label_spec().as_str();
            let title = if raw_title.is_empty() {
                values.name()
            } else {
                raw_title
            };
            if let Some(placed) = plan_label(
                request,
                theme,
                scope,
                title,
                0.9,
                Point2D::new(base_x, cursor_y),
                TextAnchor::Start,
                0.0,
            ) {
                snap.texts.push(placed);
                cursor_y -= 16.0;
            }
            let reps = crate::scales::channels::representative_values(domain);
            let labs = format_axis_values(
                binding,
                &AxisRef::Y,
                domain,
                &AxisScale::Linear,
                source.line_width_label_format_spec(),
                &reps,
            )?;
            for (&val, label) in reps.iter().zip(&labs) {
                let w = width_scale.map(val, domain);
                let cy = cursor_y - 7.0;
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
                cursor_y -= 14.0;
            }
            cursor_y -= 10.0;
        }
    }

    // 3. Scatter ColorChannel::Numeric colorbar guide.
    if let Some(ColorChannel::Numeric { values, unit }) = source.point_color_spec() {
        let domain = resolve_scatter_color_domain(source, values);
        let default_title = match unit {
            Some(u) => format!("{} ({u})", values.name()),
            None => values.name().to_owned(),
        };
        let title = source
            .color_label_text()
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_title);
        if let Some(placed) = plan_label(
            request,
            theme,
            scope,
            title,
            0.9,
            Point2D::new(base_x, cursor_y),
            TextAnchor::Start,
            0.0,
        ) {
            snap.texts.push(placed);
            cursor_y -= 14.0;
        }
        let selection = source.continuous_selection_in(theme.color_scales())?;
        let resolved_color = crate::theme::ContinuousColors::selected(domain, &selection)?;
        let bar_h = 84.0_f64;
        let bar_w = 12.0_f64;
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
            let sy0 = cursor_y - bar_h + t0 * bar_h;
            let sy1 = cursor_y - bar_h + t1 * bar_h;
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
        let extremes = selection.get_extremes();
        if let Some(under) = extremes.under {
            let cap_h = 6.0_f64;
            let bot = cursor_y - bar_h;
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
            let top = cursor_y;
            snap.unclipped_polygons.push((
                vec![
                    Point2D::new(base_x, top + 1.0),
                    Point2D::new(base_x + bar_w, top + 1.0),
                    Point2D::new(base_x + 0.5 * bar_w, top + 1.0 + cap_h),
                ],
                FillStyle::new(over, over, 0.0),
            ));
        }
        let mid_v = resolved_color.invert_or_linear(0.5)?;
        let reps = vec![domain.0, mid_v, domain.1];
        let labs = format_axis_values(
            binding,
            &AxisRef::Y,
            domain,
            &AxisScale::Linear,
            source.color_label_format_spec().map(std::sync::Arc::as_ref),
            &reps,
        )?;
        for (i, label) in labs.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "3 colorbar ticks")]
            let f = i as f64 / 2.0;
            let ty = cursor_y - bar_h + f * bar_h;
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
        cursor_y -= bar_h + 18.0;
    }

    // 3b. Categorical point_color guide matching first-seen AccentColors / palette order.
    if let Some(ColorChannel::Categorical(cats)) = source.point_color_spec() {
        let mut order: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for label in cats.iter().flatten() {
            if seen.insert(label.to_owned()) {
                order.push(label.to_owned());
            }
        }
        if !order.is_empty() {
            let title_text = source
                .color_label_text()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cats.name());
            if !title_text.is_empty() {
                if let Some(placed) = plan_label(
                    request,
                    theme,
                    scope,
                    title_text,
                    0.85,
                    Point2D::new(base_x, cursor_y),
                    TextAnchor::Start,
                    0.0,
                ) {
                    snap.texts.push(placed);
                }
                cursor_y -= 14.0;
            }
            let acc =
                crate::theme::AccentColors::resolve(theme.marks.get_accents(), order.len().max(1))?;
            let swatch = 8.0_f64;
            let row_step = 13.0_f64;
            for (idx, label) in order.iter().enumerate() {
                let (r, g, b) = acc.color(idx)?;
                let col = Color::rgb(r, g, b);
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "bounded categorical legend index"
                )]
                let cy = cursor_y - (idx as f64) * row_step;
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
                    label,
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
                cursor_y -= (order.len() as f64) * row_step + 10.0;
            }
        }
    }

    // 4. Multi-component 2D bivariate square/circle key or 3+ component multi-bar + formula key (`22a`).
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
            if let Some(shared) = source.shared_channel_domain_for(
                crate::elements::LayerSlot::Primary,
                ScaleChannel::PointColor,
                Some(idx),
            ) {
                *dom = shared;
            }
        }
        let resolved = scale.prepare(&domains, Some(theme.color_scales()))?;
        let comp_title = |idx: usize| -> String {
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
        };
        if scale.arity() == 2 {
            let is_circle = scale.get_shape() == Some(crate::scales::TableShape::Circle);
            let (nx, ny) = match (scale.get_lut(), scale.get_sampling()) {
                (Some(lut), Some(crate::scales::TableSampling::Cells)) => {
                    (lut.cols().min(24), lut.rows().min(24))
                }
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
            for j in 0..ny {
                for i in 0..nx {
                    #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                    let u = (i as f64 + 0.5) / nxf;
                    #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                    let v = (j as f64 + 0.5) / nyf;
                    if is_circle && (u - 0.5).hypot(v - 0.5) > 0.5 {
                        continue;
                    }
                    let Some(c) = resolved.sample_unit_2d(u, v)? else {
                        continue;
                    };
                    #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                    let x0 = kx0 + (i as f64 / nxf) * key_size;
                    #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                    let x1 = kx0 + ((i + 1) as f64 / nxf) * key_size;
                    #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                    let y0 = ky0 + (j as f64 / nyf) * key_size;
                    #[expect(clippy::cast_precision_loss, reason = "bounded guide cell index")]
                    let y1 = ky0 + ((j + 1) as f64 / nyf) * key_size;
                    snap.unclipped_polygons.push((
                        vec![
                            Point2D::new(x0, y0),
                            Point2D::new(x1, y0),
                            Point2D::new(x1, y1),
                            Point2D::new(x0, y1),
                        ],
                        FillStyle::new(c, c, 0.0),
                    ));
                }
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
            let x_labs = format_axis_values(
                binding,
                &AxisRef::X,
                domains[0],
                &AxisScale::Linear,
                source.component_color_format_spec(0),
                &x_vals,
            )?;
            let y_vals = [domains[1].0, domains[1].1];
            let y_labs = format_axis_values(
                binding,
                &AxisRef::Y,
                domains[1],
                &AxisScale::Linear,
                source.component_color_format_spec(1),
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
        } else if let (Some(comp_scales), Some(mode)) =
            (scale.get_scales(), scale.get_combination())
        {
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
                let labs = format_axis_values(
                    binding,
                    &AxisRef::X,
                    dom,
                    &AxisScale::Linear,
                    source.component_color_format_spec(k),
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

#[must_use]
pub(crate) fn resolve_scatter_color_domain(
    source: &PlotDescription,
    values: &crate::NumericValues,
) -> (f64, f64) {
    if let Some(shared) = source.shared_channel_domain(ScaleChannel::PointColor) {
        return shared;
    }
    if let Some(scale) = source.continuous_color_scale_spec() {
        if let Some(dom) = scale.get_domain() {
            return dom.as_pair();
        }
    }
    finite_numeric_domain(values).unwrap_or((0.0, 1.0))
}

fn format_axis_values(
    binding: NumericBinding<'_>,
    axis: &AxisRef,
    range: (f64, f64),
    scale: &AxisScale,
    format: Option<&crate::NumericFormat>,
    values: &[f64],
) -> Result<Vec<String>> {
    if let Some(fmt) = format {
        format_minor_axis_ticks(binding, axis, range, scale, fmt, values)
    } else {
        values
            .iter()
            .map(|&v| crate::layout::panel::format_label(v, false, false, 0))
            .collect()
    }
}
