//! Final-size measurement of frozen `PublicationPage` marks and resources.

use std::collections::{HashMap, HashSet};

use kurbo::{Affine, BezPath, PathEl, Rect as KRect, Shape};

use crate::font::canonical::FaceIdentity;
use crate::layout::{InkExtent, Rect, SizeUnit};
use crate::output::page::{
    PathVerb, PublicationItem, PublicationPage, PublicationPaint, PublicationPath,
    PublicationStroke,
};
use crate::output::AccessibilityRole;
use crate::render::ink::geometry::{close_for_fill, intersect_fill, masked_rectangle, ClipPath};
use crate::style::{FillRule, LineCap, LineJoin};
use crate::{Output, Result};

use super::{local, spec::PublicationSpec};

const MM_PER_INCH: f64 = 25.4;
const CSS_PX_PER_INCH: f64 = 96.0;
const PT_PER_CSS_PX: f64 = 0.75;
const ANISOTROPY_REL_TOL: f64 = 1e-4;
const CLIP_EPS: f64 = 1e-6;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum BoldStatus {
    #[default]
    Unseen,
    Bold,
    NonBold,
    Unknown,
}

impl BoldStatus {
    fn observe(&mut self, bold: Option<bool>) {
        match (*self, bold) {
            (Self::NonBold, _) | (_, Some(false)) => *self = Self::NonBold,
            (Self::Unknown, _) | (_, None) => *self = Self::Unknown,
            (Self::Unseen | Self::Bold, Some(true)) => *self = Self::Bold,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct InspectionFlags(u16);

impl InspectionFlags {
    pub(super) const MATH_CONSTRUCTION: u16 = 1 << 0;
    pub(super) const VIEWER_FONT_SVG: u16 = 1 << 1;
    pub(super) const ANISOTROPIC_TEXT: u16 = 1 << 2;
    pub(super) const ANISOTROPIC_STROKE: u16 = 1 << 3;
    pub(super) const ANISOTROPIC_MARKER: u16 = 1 << 4;
    pub(super) const SHEARED_RASTER: u16 = 1 << 5;
    pub(super) const CLIPPED_TEXT: u16 = 1 << 6;
    pub(super) const CLIPPED_STROKE: u16 = 1 << 7;
    pub(super) const CLIPPED_MARKER: u16 = 1 << 8;
    pub(super) const HOLLOW_FILL_PATH: u16 = 1 << 9;
    pub(super) const HOLLOW_STROKE_PATH: u16 = 1 << 10;
    pub(super) const PATTERN_TILE: u16 = 1 << 11;

    pub(super) fn set(&mut self, bit: u16) {
        self.0 |= bit;
    }

    pub(super) const fn has(self, bit: u16) -> bool {
        (self.0 & bit) != 0
    }

    pub(super) const fn any(self, mask: u16) -> bool {
        (self.0 & mask) != 0
    }
}

#[derive(Debug, Default)]
pub(super) struct PanelTagObservation {
    pub(super) text: String,
    pub(super) label_hint: Option<String>,
    pub(super) min_pt: Option<f64>,
    pub(super) max_pt: Option<f64>,
    pub(super) bold: BoldStatus,
    pub(super) has_math: bool,
    pub(super) has_anisotropic: bool,
}

impl PanelTagObservation {
    pub(super) fn effective_text(&self) -> &str {
        self.label_hint.as_deref().unwrap_or(&self.text)
    }
}

#[derive(Debug, Default)]
pub(super) struct Observations {
    pub(super) local: local::Scene,
    pub(super) color_review: super::color::ColorScopeReview,
    pub(super) source_width_mm: f64,
    pub(super) source_height_mm: f64,
    pub(super) final_height_mm: f64,
    pub(super) scale: f64,

    pub(super) min_text_pt: Option<f64>,
    pub(super) max_text_pt: Option<f64>,
    pub(super) text_run_count: usize,
    pub(super) ordinary_text_min_pt: Option<f64>,
    pub(super) ordinary_text_max_pt: Option<f64>,
    pub(super) panel_tag_min_pt: Option<f64>,
    pub(super) panel_tag_max_pt: Option<f64>,
    pub(super) panel_tags: HashMap<usize, PanelTagObservation>,
    pub(super) math_run_count: usize,
    pub(super) math_min_pt: Option<f64>,
    pub(super) unknown_role_text_count: usize,

    pub(super) min_stroke_pt: Option<f64>,
    pub(super) max_stroke_pt: Option<f64>,
    pub(super) stroke_count: usize,

    pub(super) min_raster_dpi: Option<f64>,
    pub(super) max_raster_dpi: Option<f64>,
    pub(super) raster_image_count: usize,
    pub(super) unknown_raster_count: usize,
    pub(super) deferred_pixel_field_count: usize,
    pub(super) external_svg_count: usize,
    pub(super) image_font_substitution_count: usize,

    pub(super) min_marker_pt: Option<f64>,
    pub(super) max_marker_pt: Option<f64>,
    pub(super) marker_count: usize,

    pub(super) font_count: usize,
    pub(super) embeddable_font_count: usize,
    pub(super) subsettable_font_count: usize,

    pub(super) flags: InspectionFlags,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipStatus {
    Unclipped,
    PartiallyClipped,
    ClippedOut,
}

struct ActiveClip {
    clip: ClipPath,
    bbox: KRect,
    exact_rect: Option<KRect>,
}

fn update_min(slot: &mut Option<f64>, value: f64) {
    if value.is_finite() {
        *slot = Some(slot.map_or(value, |cur| cur.min(value)));
    }
}

fn update_max(slot: &mut Option<f64>, value: f64) {
    if value.is_finite() {
        *slot = Some(slot.map_or(value, |cur| cur.max(value)));
    }
}

fn phys_to_mm(value: f64, unit: SizeUnit) -> f64 {
    match unit {
        SizeUnit::Millimeter => value,
        SizeUnit::Centimeter => value * 10.0,
        SizeUnit::Inch => value * MM_PER_INCH,
        SizeUnit::Point => value * (MM_PER_INCH / 72.0),
    }
}

/// Exact singular values `(sigma_max, sigma_min)` of the 2x2 linear part of `affine`.
pub(super) fn singular_values(affine: Affine) -> (f64, f64) {
    let [xx, yx, xy, yy, _, _] = affine.as_coeffs();
    let sum_term = (xx + yy).hypot(yx - xy);
    let diff_term = (xx - yy).hypot(yx + xy);
    let sigma_max = 0.5 * (sum_term + diff_term);
    let sigma_min = 0.5 * (sum_term - diff_term).abs();
    (sigma_max, sigma_min)
}

fn is_anisotropic(sigma_max: f64, sigma_min: f64) -> bool {
    (sigma_max - sigma_min) > ANISOTROPY_REL_TOL * sigma_max.max(1e-12)
}

fn is_sheared_axes(affine: Affine) -> bool {
    let [a, b, c, d, _, _] = affine.as_coeffs();
    let sx = a.hypot(b);
    let sy = c.hypot(d);
    let denom = sx * sy;
    if denom <= 1e-18 {
        return true;
    }
    (a * c + b * d).abs() > ANISOTROPY_REL_TOL * denom
}

fn paint_is_visible(paint: &PublicationPaint) -> bool {
    match paint {
        PublicationPaint::Solid(color) => color.get_alpha() > 0.0,
        PublicationPaint::Linear { stops, .. } | PublicationPaint::Radial { stops, .. } => {
            stops.iter().any(|stop| stop.color().get_alpha() > 0.0)
        }
        PublicationPaint::Hatch {
            color,
            background,
            width,
            ..
        } => {
            (color.get_alpha() > 0.0 && *width > 0.0)
                || background.is_some_and(|bg| bg.get_alpha() > 0.0)
        }
        PublicationPaint::Tile(_) => true,
    }
}

#[expect(
    clippy::float_cmp,
    reason = "fast axis-aligned rectangle check for clip paths"
)]
pub(super) fn exact_axis_aligned_rect(path: &BezPath, rule: FillRule) -> Option<KRect> {
    if rule != FillRule::NonZero {
        return None;
    }
    let [PathEl::MoveTo(a), PathEl::LineTo(b), PathEl::LineTo(c), PathEl::LineTo(d), PathEl::ClosePath] =
        path.elements()
    else {
        return None;
    };
    let axis_aligned = (a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y)
        || (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x);
    if !axis_aligned {
        return None;
    }
    let min_x = a.x.min(b.x).min(c.x).min(d.x);
    let max_x = a.x.max(b.x).max(c.x).max(d.x);
    let min_y = a.y.min(b.y).min(c.y).min(d.y);
    let max_y = a.y.max(b.y).max(c.y).max(d.y);
    Some(KRect::new(min_x, min_y, max_x, max_y))
}

pub(super) fn intersect_krect(a: KRect, b: KRect) -> Option<KRect> {
    let x0 = a.x0.max(b.x0);
    let y0 = a.y0.max(b.y0);
    let x1 = a.x1.min(b.x1);
    let y1 = a.y1.min(b.y1);
    (x0 < x1 && y0 < y1).then_some(KRect::new(x0, y0, x1, y1))
}

pub(super) fn contains_krect(outer: KRect, inner: KRect) -> bool {
    inner.x0 >= outer.x0 - CLIP_EPS
        && inner.y0 >= outer.y0 - CLIP_EPS
        && inner.x1 <= outer.x1 + CLIP_EPS
        && inner.y1 <= outer.y1 + CLIP_EPS
}

fn effective_clip_bbox(viewport: KRect, masks: &[ActiveClip]) -> Option<KRect> {
    let mut box_rect = viewport;
    for mask in masks {
        box_rect = intersect_krect(box_rect, mask.bbox)?;
    }
    Some(box_rect)
}

fn all_exact_rects(masks: &[ActiveClip]) -> bool {
    masks.iter().all(|mask| mask.exact_rect.is_some())
}

fn classify_fill_clip(
    shape: &BezPath,
    rule: FillRule,
    viewport: Rect,
    viewport_box: KRect,
    masks: &[ActiveClip],
) -> Result<ClipStatus> {
    let bbox = shape.bounding_box();
    let Some(clip_box) = effective_clip_bbox(viewport_box, masks) else {
        return Ok(ClipStatus::ClippedOut);
    };
    if intersect_krect(bbox, clip_box).is_none() {
        return Ok(ClipStatus::ClippedOut);
    }
    if all_exact_rects(masks) && contains_krect(clip_box, bbox) {
        return Ok(ClipStatus::Unclipped);
    }
    let clip_paths: Vec<ClipPath> = masks.iter().map(|m| m.clip.clone()).collect();
    match intersect_fill(shape, rule, viewport, &clip_paths)? {
        InkExtent::Empty => Ok(ClipStatus::ClippedOut),
        InkExtent::Bounds(_) | InkExtent::Unknown => Ok(ClipStatus::PartiallyClipped),
    }
}

fn classify_bbox_clip(
    bbox: KRect,
    viewport: Rect,
    viewport_box: KRect,
    masks: &[ActiveClip],
) -> Result<ClipStatus> {
    let Some(clip_box) = effective_clip_bbox(viewport_box, masks) else {
        return Ok(ClipStatus::ClippedOut);
    };
    if intersect_krect(bbox, clip_box).is_none() {
        return Ok(ClipStatus::ClippedOut);
    }
    if all_exact_rects(masks) && contains_krect(clip_box, bbox) {
        return Ok(ClipStatus::Unclipped);
    }
    let rect_path = bbox.to_path(0.01);
    let clip_paths: Vec<ClipPath> = masks.iter().map(|m| m.clip.clone()).collect();
    match intersect_fill(&rect_path, FillRule::NonZero, viewport, &clip_paths)? {
        InkExtent::Empty => Ok(ClipStatus::ClippedOut),
        InkExtent::Bounds(_) | InkExtent::Unknown => Ok(ClipStatus::PartiallyClipped),
    }
}

fn stroke_padding(path: &BezPath, style: &PublicationStroke, sigma_max: f64) -> f64 {
    let corner = if style.join == LineJoin::Round && style.cap != LineCap::Square {
        1.0
    } else if matches!(path.elements(), [PathEl::MoveTo(_), PathEl::LineTo(_)]) {
        if style.cap == LineCap::Square {
            std::f64::consts::SQRT_2
        } else {
            1.0
        }
    } else {
        style.miter_limit.max(1.5)
    };
    0.5 * style.width * sigma_max * corner
}

fn classify_stroke_clip(
    path: &BezPath,
    style: &PublicationStroke,
    transform: Affine,
    bbox: KRect,
    viewport: Rect,
    viewport_box: KRect,
    masks: &[ActiveClip],
) -> Result<ClipStatus> {
    let Some(clip_box) = effective_clip_bbox(viewport_box, masks) else {
        return Ok(ClipStatus::ClippedOut);
    };
    if intersect_krect(bbox, clip_box).is_none() {
        return Ok(ClipStatus::ClippedOut);
    }
    if all_exact_rects(masks) && contains_krect(clip_box, bbox) {
        return Ok(ClipStatus::Unclipped);
    }
    let clip_paths: Vec<ClipPath> = masks.iter().map(|m| m.clip.clone()).collect();
    let pen = crate::render::ink::stroke_outline(
        path.iter(),
        style.width,
        style.cap,
        style.join,
        style.miter_limit,
    );
    if pen.is_empty() {
        return Ok(if style.cap == LineCap::Butt {
            ClipStatus::ClippedOut
        } else {
            ClipStatus::PartiallyClipped
        });
    }
    match intersect_fill(
        &(transform * close_for_fill(&pen)),
        FillRule::NonZero,
        viewport,
        &clip_paths,
    )? {
        InkExtent::Empty => Ok(ClipStatus::ClippedOut),
        InkExtent::Bounds(_) | InkExtent::Unknown => Ok(ClipStatus::PartiallyClipped),
    }
}

// Frozen page traversal holds no preparation locks. Poll the host by block
// and retain cheap token checks between host calls.
fn poll_geometry(index: usize) -> Result<()> {
    if index.is_multiple_of(256) {
        crate::operation::checkpoint()
    } else {
        crate::operation::check()
    }
}

fn path_subpath_stats(path: &PublicationPath) -> Result<(usize, bool)> {
    let mut moves = 0usize;
    let mut closed = false;
    for (index, verb) in path.verbs().enumerate() {
        if index > 0 {
            poll_geometry(index)?;
        }
        match verb {
            PathVerb::MoveTo(..) => moves += 1,
            PathVerb::Close => closed = true,
            _ => {}
        }
    }
    Ok((moves, closed))
}

fn same_path(a: &PublicationPath, b: &PublicationPath) -> Result<bool> {
    if a.verbs().len() != b.verbs().len() {
        return Ok(false);
    }
    for (index, (left, right)) in a.verbs().zip(b.verbs()).enumerate() {
        if index > 0 {
            poll_geometry(index)?;
        }
        if left != right {
            return Ok(false);
        }
    }
    Ok(true)
}

fn geometry_for(page: &PublicationPage, spec: PublicationSpec) -> (f64, f64, f64, f64) {
    let final_width_mm = spec.width_mm();
    if let Some(phys) = page.physical_size() {
        let source_width_mm = phys_to_mm(phys.width(), phys.unit());
        let source_height_mm = phys_to_mm(phys.height(), phys.unit());
        let exact_match = (phys.unit() == SizeUnit::Millimeter
            && phys.width().to_bits() == final_width_mm.to_bits())
            || (phys.unit() == SizeUnit::Inch
                && spec
                    .authored_inches()
                    .is_some_and(|inches| phys.width().to_bits() == inches.to_bits()));
        let (scale, final_height_mm) = if exact_match {
            (1.0, source_height_mm)
        } else {
            let scale = final_width_mm / source_width_mm;
            (scale, source_height_mm * scale)
        };
        (source_width_mm, source_height_mm, final_height_mm, scale)
    } else {
        let (w_css, h_css) = page.size_css_px();
        let source_width_mm = w_css * (MM_PER_INCH / CSS_PX_PER_INCH);
        let source_height_mm = h_css * (MM_PER_INCH / CSS_PX_PER_INCH);
        let scale = final_width_mm / source_width_mm;
        let final_height_mm = final_width_mm * (h_css / w_css);
        (source_width_mm, source_height_mm, final_height_mm, scale)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "single pass over frozen publication marks keeps graphics state coherent"
)]
pub(super) fn inspect(output: &Output, spec: PublicationSpec) -> Result<Observations> {
    let (page, color_review) = output.audit_device_page(spec)?;
    let mut assets_without_source = 0;
    let sampled = spec.get_dpi().is_some() || spec.get_raster_width_px().is_some();
    let (page_w, page_h) = page.size_css_px();
    let viewport = Rect::new(0.0, 0.0, page_w, page_h)?;
    let viewport_box = KRect::new(0.0, 0.0, page_w, page_h);

    let (source_width_mm, source_height_mm, final_height_mm, scale) = geometry_for(&page, spec);
    let final_pt_per_css_px = PT_PER_CSS_PX * scale;
    let final_in_per_css_px = scale / CSS_PX_PER_INCH;

    let mut obs = Observations {
        local: local::Scene::new(page.accessibility().clone(), viewport_box),
        color_review,
        source_width_mm,
        source_height_mm,
        final_height_mm,
        scale,
        image_font_substitution_count: output.image_font_substitutions().len(),
        ..Observations::default()
    };

    let mut transform = Affine::IDENTITY;
    let mut visible = true;
    let mut masks: Vec<ActiveClip> = Vec::new();
    let mut scopes = Vec::new();
    let mut group = false;
    let mut rect_clip = Some(viewport_box);
    let mut seen_fonts: HashSet<FaceIdentity> = HashSet::new();
    let mut raster_dims_cache: HashMap<*const u8, Option<(u32, u32)>> = HashMap::new();
    let mut last_visible_fill: Option<PublicationPath> = None;

    for (index, item) in page.items().enumerate() {
        poll_geometry(index)?;
        let site = local::Occurrence {
            index,
            node: page.item_node(index),
            group,
            rect_clip,
        };
        match item {
            PublicationItem::PushTransform(matrix) => {
                scopes.push((transform, visible, masks.len(), group, rect_clip));
                transform *= Affine::new(matrix.coeffs());
                last_visible_fill = None;
            }
            PublicationItem::PushGroup { opacity, .. } => {
                scopes.push((transform, visible, masks.len(), group, rect_clip));
                visible &= opacity > 0.0;
                group = true;
                last_visible_fill = None;
            }
            PublicationItem::PushClip { path, rule } => {
                scopes.push((transform, visible, masks.len(), group, rect_clip));
                let mapped = transform * close_for_fill(&path.curves());
                let bbox = mapped.bounding_box();
                let exact_rect = exact_axis_aligned_rect(&mapped, rule);
                rect_clip = rect_clip
                    .zip(exact_rect)
                    .and_then(|(a, b)| intersect_krect(a, b));
                masks.push(ActiveClip {
                    clip: ClipPath { path: mapped, rule },
                    bbox,
                    exact_rect,
                });
                last_visible_fill = None;
            }
            PublicationItem::Pop => {
                let (prev_tf, prev_vis, prev_masks, prev_group, prev_rect) =
                    scopes.pop().expect("balanced frozen publication page");
                transform = prev_tf;
                visible = prev_vis;
                masks.truncate(prev_masks);
                group = prev_group;
                rect_clip = prev_rect;
                last_visible_fill = None;
            }
            PublicationItem::GlyphRun {
                font,
                glyphs,
                source,
                span,
                font_size,
                paint,
                construction_part,
                ..
            } if visible && paint.get_alpha() > 0.0 => {
                last_visible_fill = None;
                let mut glyph_bbox: Option<KRect> = None;
                let mut run_min_css = f64::INFINITY;
                let mut run_max_css = 0.0_f64;
                let mut run_anisotropic = false;

                for (i, glyph) in glyphs.iter().enumerate() {
                    if i > 0 {
                        poll_geometry(i)?;
                    }
                    if glyph.outline.verbs().len() == 0 {
                        continue;
                    }
                    let glyph_tf = transform * Affine::new(glyph.transform.coeffs());
                    let b = (glyph_tf * glyph.outline.curves()).bounding_box();
                    glyph_bbox = Some(glyph_bbox.map_or(b, |acc| acc.union(b)));

                    let (s_max, s_min) = if let Some(upem) = font.units_per_em().filter(|&u| u > 0)
                    {
                        singular_values(glyph_tf * Affine::scale(f64::from(upem)))
                    } else {
                        let (m_max, m_min) = singular_values(transform);
                        (m_max * font_size, m_min * font_size)
                    };
                    if is_anisotropic(s_max, s_min) {
                        run_anisotropic = true;
                    }
                    run_min_css = run_min_css.min(s_min);
                    run_max_css = run_max_css.max(s_max);
                }

                let Some(bbox) = glyph_bbox else {
                    continue;
                };
                let clip_status = classify_bbox_clip(bbox, viewport, viewport_box, &masks)?;
                obs.local.push(
                    site,
                    Some(local::Class::Text),
                    bbox,
                    clip_status == ClipStatus::ClippedOut,
                    None,
                    (sampled && !construction_part).then_some(local::Profile::Box),
                    false,
                )?;
                if clip_status == ClipStatus::ClippedOut {
                    continue;
                }
                let partially_clipped = clip_status == ClipStatus::PartiallyClipped;
                if partially_clipped {
                    obs.flags.set(InspectionFlags::CLIPPED_TEXT);
                }

                if seen_fonts.insert(font.identity) {
                    obs.font_count += 1;
                    if font.embedding_bytes().is_some() {
                        obs.embeddable_font_count += 1;
                    }
                    if font.allows_subsetting() {
                        obs.subsettable_font_count += 1;
                    }
                }

                let (text_id, is_math, is_panel_tag) =
                    page.text_run_meta(index).unwrap_or((index, false, false));

                if construction_part {
                    obs.math_run_count += 1;
                    obs.flags.set(InspectionFlags::MATH_CONSTRUCTION);
                    continue;
                }

                let run_min_pt = run_min_css * final_pt_per_css_px;
                let run_max_pt = run_max_css * final_pt_per_css_px;
                obs.text_run_count += 1;
                update_min(&mut obs.min_text_pt, run_min_pt);
                update_max(&mut obs.max_text_pt, run_max_pt);

                if run_anisotropic {
                    obs.flags.set(InspectionFlags::ANISOTROPIC_TEXT);
                }

                let node = page
                    .item_node(index)
                    .and_then(|id| page.accessibility().node(id));

                if is_panel_tag {
                    let entry = obs.panel_tags.entry(text_id).or_default();
                    if let Some(slice) = source.get(span) {
                        entry.text.push_str(slice);
                    }
                    if entry.label_hint.is_none() {
                        if let Some(label) = node.and_then(|n| n.label()) {
                            entry.label_hint = Some(label.to_owned());
                        }
                    }
                    update_min(&mut entry.min_pt, run_min_pt);
                    update_max(&mut entry.max_pt, run_max_pt);
                    update_min(&mut obs.panel_tag_min_pt, run_min_pt);
                    update_max(&mut obs.panel_tag_max_pt, run_max_pt);
                    entry.bold.observe(font.is_bold());
                    entry.has_math |= is_math;
                    entry.has_anisotropic |= run_anisotropic;
                    if is_math {
                        obs.math_run_count += 1;
                        update_min(&mut obs.math_min_pt, run_min_pt);
                    }
                } else if is_math {
                    obs.math_run_count += 1;
                    update_min(&mut obs.math_min_pt, run_min_pt);
                } else if node.is_none() {
                    obs.unknown_role_text_count += 1;
                } else if !run_anisotropic {
                    update_min(&mut obs.ordinary_text_min_pt, run_min_pt);
                    update_max(&mut obs.ordinary_text_max_pt, run_max_pt);
                }
            }
            PublicationItem::Fill {
                path, paint, rule, ..
            } if visible && paint_is_visible(paint) && path.verbs().len() > 0 => {
                let surface = page.item_is_surface(index);
                if surface && spec.get_transparent() {
                    last_visible_fill = None;
                    continue;
                }
                let shape = transform * close_for_fill(&path.curves());
                let clip_status = classify_fill_clip(&shape, rule, viewport, viewport_box, &masks)?;
                if let Some(inner_width) = page.item_inner_stroke_width(index) {
                    // A native inset rectangle border sits strictly inside its
                    // parent fill. Observe its stroke width without flagging it
                    // as an unclassified compound fill or occluding its bar.
                    if !surface && clip_status != ClipStatus::ClippedOut {
                        if clip_status == ClipStatus::PartiallyClipped {
                            obs.flags.set(InspectionFlags::CLIPPED_STROKE);
                        }
                        observe_stroke_width(&mut obs, inner_width, transform, final_pt_per_css_px);
                    }
                    last_visible_fill = None;
                    continue;
                }
                let marker = page.item_marker_size(index).is_some();
                let filled_area = match paint {
                    PublicationPaint::Solid(_) => true,
                    PublicationPaint::Hatch {
                        background: Some(bg),
                        ..
                    } => bg.get_alpha() > 0.0,
                    _ => false,
                };
                // Area fills provide local ground; marker and authored shape ink can also
                // be a subject of review. Structural paper is never a subject.
                let role = site
                    .node
                    .and_then(|id| page.accessibility().node(id))
                    .map(crate::output::AccessibilityNode::role);
                let scientific = matches!(
                    role,
                    Some(AccessibilityRole::Series | AccessibilityRole::Overlay)
                );
                let class = (!surface
                    && (marker || scientific || exact_axis_aligned_rect(&shape, rule).is_none()))
                .then_some(local::Class::Mark);
                let bounds = shape.bounding_box();
                let profile = (sampled
                    && filled_area
                    && class.is_some()
                    && !group
                    && site.rect_clip.is_some()
                    && clip_status != ClipStatus::ClippedOut)
                    .then(|| local::Profile::fill(&shape, bounds, rule, marker));
                let flat = if site.rect_clip.is_some()
                    && !group
                    && clip_status != ClipStatus::ClippedOut
                {
                    local::Flat::from_fill(shape, rule, paint, sampled)
                } else {
                    None
                };
                obs.local.push(
                    site,
                    class,
                    bounds,
                    clip_status == ClipStatus::ClippedOut,
                    flat,
                    profile,
                    marker,
                )?;
                if surface || clip_status == ClipStatus::ClippedOut {
                    last_visible_fill = None;
                    continue;
                }
                last_visible_fill = Some(path.clone());

                if let Some(local_marker_size) = page.item_marker_size(index) {
                    observe_marker(
                        &mut obs,
                        local_marker_size,
                        transform,
                        clip_status,
                        final_pt_per_css_px,
                    );
                } else {
                    let (moves, _) = path_subpath_stats(path)?;
                    if rule == FillRule::EvenOdd || moves > 1 {
                        obs.flags.set(InspectionFlags::HOLLOW_FILL_PATH);
                    }
                }

                match paint {
                    PublicationPaint::Hatch {
                        width,
                        color,
                        transform: paint_tf,
                        ..
                    } if color.get_alpha() > 0.0 && *width > 0.0 => {
                        let hatch_tf =
                            paint_tf.map_or(transform, |ptf| transform * Affine::new(ptf.coeffs()));
                        observe_stroke_width(&mut obs, *width, hatch_tf, final_pt_per_css_px);
                    }
                    PublicationPaint::Tile(_) => {
                        obs.flags.set(InspectionFlags::PATTERN_TILE);
                    }
                    _ => {}
                }
            }
            PublicationItem::Stroke {
                path, paint, style, ..
            } if visible
                && style.width > 0.0
                && paint_is_visible(paint)
                && path.verbs().len() > 0 =>
            {
                let paired_fill = last_visible_fill
                    .as_ref()
                    .map_or(Ok(false), |prev| same_path(prev, path))?;
                last_visible_fill = None;

                let (s_max, _) = singular_values(transform);
                let path_curves = path.curves();
                let centerline = transform * &path_curves;
                let padding = stroke_padding(&centerline, style, s_max);
                let stroke_bounds = centerline.bounding_box().inflate(padding, padding);
                let clip_status = classify_stroke_clip(
                    &path_curves,
                    style,
                    transform,
                    stroke_bounds,
                    viewport,
                    viewport_box,
                    &masks,
                )?;
                let profile = if sampled
                    && !group
                    && clip_status != ClipStatus::ClippedOut
                    && style.dashes.is_empty()
                    && matches!(paint, PublicationPaint::Solid(_))
                {
                    Some(local::Profile::pen(path, transform, padding))
                } else {
                    None
                };
                obs.local.stroke(
                    site,
                    stroke_bounds,
                    clip_status == ClipStatus::ClippedOut,
                    profile,
                    paired_fill,
                    page.item_marker_size(index).is_some(),
                )?;
                if clip_status == ClipStatus::ClippedOut {
                    continue;
                }
                if clip_status == ClipStatus::PartiallyClipped {
                    obs.flags.set(InspectionFlags::CLIPPED_STROKE);
                }

                observe_stroke_width(&mut obs, style.width, transform, final_pt_per_css_px);

                if let Some(local_marker_size) = page.item_marker_size(index) {
                    observe_marker(
                        &mut obs,
                        local_marker_size,
                        transform,
                        clip_status,
                        final_pt_per_css_px,
                    );
                } else if !paired_fill {
                    let (_, closed) = path_subpath_stats(path)?;
                    let role = page
                        .item_node(index)
                        .and_then(|id| page.accessibility().node(id))
                        .map(crate::output::AccessibilityNode::role);
                    if closed
                        && matches!(
                            role,
                            Some(AccessibilityRole::Series | AccessibilityRole::Overlay)
                        )
                    {
                        obs.flags.set(InspectionFlags::HOLLOW_STROKE_PATH);
                    }
                }

                if matches!(paint, PublicationPaint::Tile(_)) {
                    obs.flags.set(InspectionFlags::PATTERN_TILE);
                }
            }
            PublicationItem::Image { image, rect, .. }
                if visible && rect.width() > 0.0 && rect.height() > 0.0 =>
            {
                last_visible_fill = None;
                let clip_paths: Vec<ClipPath> = masks.iter().map(|m| m.clip.clone()).collect();
                let clipped =
                    masked_rectangle(rect, transform, viewport, &clip_paths)? == InkExtent::Empty;
                let bbox = transform.transform_rect_bbox(KRect::new(
                    rect.left(),
                    rect.top(),
                    rect.left() + rect.width(),
                    rect.top() + rect.height(),
                ));
                obs.local.push(
                    site,
                    Some(local::Class::Mark),
                    bbox,
                    clipped,
                    None,
                    None,
                    false,
                )?;
                if clipped {
                    continue;
                }

                assets_without_source += 1;
                if image.has_pixel_field() {
                    obs.deferred_pixel_field_count += 1;
                } else if image.mime_type() == "image/svg+xml" {
                    obs.external_svg_count += 1;
                    if image.requires_viewer_fonts() {
                        obs.flags.set(InspectionFlags::VIEWER_FONT_SVG);
                    }
                } else {
                    let key = image.as_bytes().as_ptr();
                    let dims = *raster_dims_cache
                        .entry(key)
                        .or_insert_with(|| image.raster_dimensions());
                    let Some((px_w, px_h)) = dims else {
                        obs.unknown_raster_count += 1;
                        continue;
                    };
                    let [a, b, c, d, _, _] = transform.as_coeffs();
                    let w_in = rect.width() * a.hypot(b) * final_in_per_css_px;
                    let h_in = rect.height() * c.hypot(d) * final_in_per_css_px;
                    if !w_in.is_finite() || !h_in.is_finite() || w_in <= 0.0 || h_in <= 0.0 {
                        obs.unknown_raster_count += 1;
                        continue;
                    }
                    if is_sheared_axes(transform) {
                        obs.flags.set(InspectionFlags::SHEARED_RASTER);
                    }
                    let eff_dpi = (f64::from(px_w) / w_in).min(f64::from(px_h) / h_in);
                    if eff_dpi.is_finite() && eff_dpi > 0.0 {
                        obs.raster_image_count += 1;
                        update_min(&mut obs.min_raster_dpi, eff_dpi);
                        update_max(&mut obs.max_raster_dpi, eff_dpi);
                    } else {
                        obs.unknown_raster_count += 1;
                    }
                }
            }
            _ => {
                last_visible_fill = None;
            }
        }
    }

    obs.color_review
        .assets_without_source(assets_without_source)?;
    Ok(obs)
}

fn observe_stroke_width(
    obs: &mut Observations,
    local_width_css: f64,
    transform: Affine,
    final_pt_per_css_px: f64,
) {
    let (s_max, s_min) = singular_values(transform);
    if is_anisotropic(s_max, s_min) {
        obs.flags.set(InspectionFlags::ANISOTROPIC_STROKE);
    }
    let min_pt = local_width_css * s_min * final_pt_per_css_px;
    let max_pt = local_width_css * s_max * final_pt_per_css_px;
    if min_pt.is_finite() && max_pt.is_finite() && max_pt > 0.0 {
        obs.stroke_count += 1;
        update_min(&mut obs.min_stroke_pt, min_pt);
        update_max(&mut obs.max_stroke_pt, max_pt);
    }
}

fn observe_marker(
    obs: &mut Observations,
    local_size_css: f64,
    transform: Affine,
    clip_status: ClipStatus,
    final_pt_per_css_px: f64,
) {
    if clip_status == ClipStatus::PartiallyClipped {
        obs.flags.set(InspectionFlags::CLIPPED_MARKER);
        return;
    }
    let (s_max, s_min) = singular_values(transform);
    if is_anisotropic(s_max, s_min) {
        obs.flags.set(InspectionFlags::ANISOTROPIC_MARKER);
        return;
    }
    let marker_pt = local_size_css * s_min * final_pt_per_css_px;
    if marker_pt.is_finite() && marker_pt > 0.0 {
        obs.marker_count += 1;
        update_min(&mut obs.min_marker_pt, marker_pt);
        update_max(&mut obs.max_marker_pt, marker_pt);
    }
}
