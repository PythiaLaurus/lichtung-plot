//! Exact binary64 visible hit-testing scene built directly from the winning frozen
//! `TextReplayPlan` (only during `render_for_picking()`, zero overhead on ordinary `Output`).
//!
//! Shares the exact same frozen primitives, dash / `gap_paint` cycle split, `FrozenFontRegistry`
//! glyph outlines, `FrozenPixelImage` single-stage pixel sampling, `close_for_fill`, and 4-buffer
//! SVG emission order (`root_surfaces`, `panel_surfaces`, `grid_buf`, `body`), with editable
//! Canvas placements emitted inline and evaluated bottom-to-top under W3C Compositing Level 1.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use kurbo::{
    Affine, BezPath, ParamCurve, ParamCurveArclen, ParamCurveDeriv, ParamCurveNearest, PathEl,
    Point, Rect as KRect, Shape,
};

use crate::composition::{PlacedContent, PngSamples};
use crate::coordinates::Affine2D;
use crate::font::canonical::FrozenFontRegistry;
use crate::layout::{fit, PixelRect, Rect};
use crate::render::backend::{
    Backend, BracketStyle, FillStyle, GradientStop, LayerRole, LineStyle, PlannedSignificanceCall,
    PlannedTextPlacement, Point2D, PointStyle, SignificanceBracket, SurfaceRole, TextStyle,
    POLYGON_MITER_LIMIT,
};
use crate::render::coordinates::{CanonicalBox, CanonicalPoint, CanonicalRoundedBox};
use crate::render::ink::geometry::{self, close_for_fill, covers_rect};
use crate::render::ink::stroke_outline;
use crate::render::pixel_field::FrozenPixelImage;
use crate::render::primitives::{
    CanonicalFillStyle, CanonicalGradientFill, CanonicalLineStyle, CanonicalMarkers,
    CanonicalPlannedBracket, CanonicalPlannedText, CanonicalScatter, PathKind,
};
use crate::render::raster::png_sample;
use crate::render::vector::{
    compute_gap_dash, parse_svg_dasharray, CanonicalInlineImage, CanonicalSvgPaint,
    CanonicalSvgStroke, CanonicalVectorPath,
};
use crate::style::{BlendMode, ColorStop, FillRule, Isolation, LineCap, LineJoin, SpreadMode};
use crate::{Color, Result};

mod composition;
mod extents;

const ALPHA_EPS: f64 = 1e-12;
const ROUNDED_RECT_TOL: f64 = 1e-3;
// Page-space inset for interior witnesses, independent of viewport scale.
const WITNESS_INSET: f64 = 1e-9;

#[derive(Debug, Clone)]
pub(crate) struct PickScene {
    inner: Arc<PickSceneInner>,
}

#[derive(Debug, Default)]
struct PickSceneInner {
    cuts: Vec<((usize, usize), usize)>,
    roots: Vec<PickNode>,
}

impl Default for PickScene {
    fn default() -> Self {
        Self {
            inner: Arc::new(PickSceneInner::default()),
        }
    }
}

/// Summary bounds & paint ordinal collected per semantic owner ID during scene finalization.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct OwnerExtent {
    pub(crate) ink: Option<KRect>,
    pub(crate) visible: Option<KRect>,
    pub(crate) last_op_order: Option<usize>,
}

impl OwnerExtent {
    pub(crate) fn ink_rect(self) -> Option<Rect> {
        self.ink.and_then(krect_to_rect)
    }

    pub(crate) fn visible_rect(self) -> Option<Rect> {
        self.visible.and_then(krect_to_rect)
    }
}

#[derive(Debug)]
enum PickNode {
    Group(PickGroup),
    Leaf(Box<PickLeaf>),
}

impl PickNode {
    fn bounds(&self) -> Option<KRect> {
        match self {
            Self::Group(g) => g.bounds,
            Self::Leaf(l) => Some(l.bounds),
        }
    }
}

#[derive(Debug)]
enum PickClipKind {
    Rect(KRect),
    Path {
        bez: Arc<BezPath>,
        closed: OnceLock<BezPath>,
        rule: FillRule,
        bounds: KRect,
    },
}

impl PickClipKind {
    fn path(bez: BezPath, rule: FillRule) -> Self {
        let bounds = if bez.elements().is_empty() {
            KRect::ZERO
        } else {
            bez.bounding_box()
        };
        Self::Path {
            bez: Arc::new(bez),
            closed: OnceLock::new(),
            rule,
            bounds,
        }
    }

    fn bounds(&self) -> KRect {
        match self {
            Self::Rect(r) => *r,
            Self::Path { bounds, .. } => *bounds,
        }
    }

    fn contains(&self, pt: Point) -> bool {
        match self {
            Self::Rect(r) => rect_contains(*r, pt),
            Self::Path {
                bez,
                closed,
                rule,
                bounds,
            } => {
                if !rect_contains(*bounds, pt) {
                    return false;
                }
                let c = closed.get_or_init(|| close_for_fill(bez));
                geometry::contains(c, *rule, pt)
            }
        }
    }
}

#[derive(Debug)]
struct PickGroup {
    opacity: f64,
    blend: BlendMode,
    isolation: Isolation,
    clip: Option<PickClipKind>,
    bounds: Option<KRect>,
    children: Vec<PickNode>,
}

impl Drop for PickGroup {
    fn drop(&mut self) {
        // This also drains partial scenes on cancellation or backend failure.
        let mut pending = std::mem::take(&mut self.children);
        while let Some(node) = pending.pop() {
            if let PickNode::Group(mut group) = node {
                pending.append(&mut group.children);
            }
        }
    }
}

impl PickGroup {
    fn is_isolated(&self) -> bool {
        self.isolation == Isolation::Isolate
            || self.opacity < 1.0 - ALPHA_EPS
            || self.blend != BlendMode::Normal
    }

    // Keep exact native coverage in local coordinates, including custom
    // symbols, gradients, images and strokes. The scene index is page-space.
    fn place(&mut self, transform: kurbo::Affine, owner_offset: u32) -> Result<()> {
        let mut pending = Vec::new();
        let mut group = self;
        loop {
            crate::operation::check()?;
            group.place_contents(transform, owner_offset)?;
            for child in &mut group.children {
                if let PickNode::Group(child) = child {
                    fit::reserve_growth(&mut pending, 1, "placed pick groups")?;
                    pending.push(child);
                }
            }
            let Some(next) = pending.pop() else {
                return Ok(());
            };
            group = next;
        }
    }

    fn place_contents(&mut self, transform: kurbo::Affine, owner_offset: u32) -> Result<()> {
        self.bounds = self
            .bounds
            .map(|bounds| transform.transform_rect_bbox(bounds));
        match &mut self.clip {
            Some(PickClipKind::Rect(rect)) => *rect = transform.transform_rect_bbox(*rect),
            Some(PickClipKind::Path {
                bez,
                bounds,
                closed,
                ..
            }) => {
                *bez = Arc::new(transform * bez.as_ref());
                *closed = OnceLock::new();
                *bounds = transform.transform_rect_bbox(*bounds);
            }
            None => {}
        }
        self.children = std::mem::take(&mut self.children)
            .into_iter()
            .map(|node| {
                crate::operation::check()?;
                let PickNode::Leaf(mut leaf) = node else {
                    return Ok(node);
                };
                if let Some(id) = &mut leaf.owner {
                    *id = id
                        .checked_add(owner_offset)
                        .ok_or_else(|| crate::Error::Render("placed pick owner overflow".into()))?;
                }
                if transform == kurbo::Affine::IDENTITY {
                    return Ok(PickNode::Leaf(leaf));
                }
                let bounds = transform.transform_rect_bbox(leaf.bounds);
                if let PickLeafGeom::Placed {
                    transform: current, ..
                } = &mut leaf.geom
                {
                    // Collapse nested viewports; depth must not become recursive
                    // work in alpha queries or when dropping a leaf.
                    *current = transform * *current;
                    leaf.bounds = bounds;
                    return Ok(PickNode::Leaf(leaf));
                }
                Ok(PickNode::Leaf(Box::new(PickLeaf {
                    op_order: leaf.op_order,
                    owner: leaf.owner,
                    bounds,
                    geom: PickLeafGeom::Placed {
                        local: leaf,
                        transform,
                    },
                })))
            })
            .collect::<Result<_>>()?;
        Ok(())
    }

    fn finalize_bounds(&mut self) {
        let mut acc: Option<KRect> = None;
        for child in &self.children {
            if let Some(cb) = child.bounds() {
                acc = Some(acc.map_or(cb, |a| a.union(cb)));
            }
        }
        if let (Some(a), Some(clip)) = (acc, &self.clip) {
            acc = krect_intersect(a, clip.bounds());
        }
        self.bounds = acc;
    }
}

#[derive(Debug)]
struct PickLeaf {
    op_order: usize,
    owner: Option<u32>,
    bounds: KRect,
    geom: PickLeafGeom,
}

#[derive(Debug)]
enum PickLeafGeom {
    Placed {
        local: Box<PickLeaf>,
        transform: kurbo::Affine,
    },
    Circle {
        cx: f64,
        cy: f64,
        r: f64,
        alpha: f64,
    },
    CircleStroke {
        cx: f64,
        cy: f64,
        r: f64,
        half_w: f64,
        alpha: f64,
    },
    BuiltinPolygonFill {
        center: crate::render::coordinates::QuantumPoint,
        shape: crate::style::BuiltinPolygonShape,
        radius: u32,
        alpha: f64,
    },
    BuiltinPolygonStroke {
        center: crate::render::coordinates::QuantumPoint,
        shape: crate::style::BuiltinPolygonShape,
        radius: u32,
        width: f64,
        alpha: f64,
    },
    BuiltinOpenStroke {
        center: crate::render::coordinates::QuantumPoint,
        shape: crate::style::BuiltinOpenStrokeShape,
        radius: u32,
        width: f64,
        alpha: f64,
    },
    RectFill {
        rect: KRect,
        paint: Box<CompiledPaint>,
    },
    PathFill {
        bez: Arc<BezPath>,
        closed: OnceLock<BezPath>,
        rule: FillRule,
        paint: Box<CompiledPaint>,
        object_bbox: KRect,
    },
    PathStroke {
        bez: Arc<BezPath>,
        stroke: Box<CompiledStroke>,
        paint: Box<CompiledPaint>,
        object_bbox: KRect,
        expanded: OnceLock<ExpandedStroke>,
    },
    Image {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        inv_transform: Option<Affine2D>,
        source: PickImageSource,
    },
    ForeignFixed {
        frame: KRect,
        object: KRect,
        placed: Box<PlacedContent>,
        decoded: Box<OnceLock<Option<DecodedFixed>>>,
    },
}

enum DecodedFixed {
    Png { png: PngSamples, nearest: bool },
    Svg(Box<resvg::usvg::Tree>),
}

impl std::fmt::Debug for DecodedFixed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Png { .. } => f.write_str("Png(..)"),
            Self::Svg(_) => f.write_str("Svg(..)"),
        }
    }
}

enum PickImageSource {
    Sealed(Box<resvg::usvg::Tree>),
    Field(Arc<FrozenPixelImage>),
    DataUri {
        uri: String,
        pixelated: bool,
        decoded: Box<OnceLock<Option<DecodedFixed>>>,
    },
}

impl std::fmt::Debug for PickImageSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sealed(_) => f.write_str("Sealed(..)"),
            Self::Field(_) => f.write_str("Field(..)"),
            Self::DataUri { pixelated, .. } => f
                .debug_struct("DataUri")
                .field("pixelated", pixelated)
                .finish(),
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledStroke {
    width: f64,
    dashes: Vec<f64>,
    dashoffset: f64,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f64,
}

#[derive(Debug)]
struct ExpandedStroke {
    outline: BezPath,
    zero_caps: Vec<ZeroCap>,
    bounds: Option<KRect>,
}

#[derive(Debug, Clone, Copy)]
enum ZeroCap {
    Disk {
        cx: f64,
        cy: f64,
        r: f64,
    },
    OrientedSquare {
        cx: f64,
        cy: f64,
        tx: f64,
        ty: f64,
        half: f64,
    },
}

impl ZeroCap {
    fn contains(self, pt: Point) -> bool {
        match self {
            Self::Disk { cx, cy, r } => {
                let dx = pt.x - cx;
                let dy = pt.y - cy;
                dx * dx + dy * dy <= r * r + 1e-18
            }
            Self::OrientedSquare {
                cx,
                cy,
                tx,
                ty,
                half,
            } => {
                let dx = pt.x - cx;
                let dy = pt.y - cy;
                let u = (dx * tx + dy * ty).abs();
                let v = (-dx * ty + dy * tx).abs();
                u <= half + 1e-12 && v <= half + 1e-12
            }
        }
    }

    fn bounds(self) -> KRect {
        match self {
            Self::Disk { cx, cy, r } => KRect::new(cx - r, cy - r, cx + r, cy + r),
            Self::OrientedSquare {
                cx,
                cy,
                tx,
                ty,
                half,
            } => {
                let ex = (tx.abs() + ty.abs()) * half;
                KRect::new(cx - ex, cy - ex, cx + ex, cy + ex)
            }
        }
    }

    fn distance(self, pt: Point, to_page: Affine) -> (f64, Point) {
        match self {
            Self::Disk { cx, cy, r } => nearest_ring(pt, to_page, Point::new(cx, cy), 0., r),
            Self::OrientedSquare {
                cx,
                cy,
                tx,
                ty,
                half,
            } => nearest_box(
                pt,
                KRect::new(-half, -half, half, half),
                to_page * Affine::new([tx, ty, -ty, tx, cx, cy]),
            ),
        }
    }
}

impl ExpandedStroke {
    fn build(bez: &BezPath, st: &CompiledStroke) -> Self {
        if st.width <= 0.0 || !st.width.is_finite() {
            return Self {
                outline: BezPath::new(),
                zero_caps: Vec::new(),
                bounds: None,
            };
        }
        let outline = if st.dashes.is_empty() {
            stroke_outline(bez.iter(), st.width, st.cap, st.join, st.miter_limit)
        } else {
            let period: f64 = st.dashes.iter().sum();
            let offset = if period > 0.0 {
                st.dashoffset.rem_euclid(period)
            } else {
                0.0
            };
            let dashed = kurbo::dash(bez.iter(), offset, &st.dashes);
            stroke_outline(dashed, st.width, st.cap, st.join, st.miter_limit)
        };
        let zero_caps =
            collect_zero_length_caps(bez, &st.dashes, st.dashoffset, st.cap, st.width * 0.5);
        let mut bounds = (!outline.elements().is_empty()).then(|| outline.bounding_box());
        for cap in &zero_caps {
            let cb = cap.bounds();
            bounds = Some(bounds.map_or(cb, |b| b.union(cb)));
        }
        Self {
            outline,
            zero_caps,
            bounds,
        }
    }

    fn contains(&self, pt: Point) -> bool {
        if let Some(b) = self.bounds {
            if !rect_contains(b, pt) {
                return false;
            }
        } else {
            return false;
        }
        if !self.outline.elements().is_empty()
            && geometry::contains(&self.outline, FillRule::NonZero, pt)
        {
            return true;
        }
        self.zero_caps.iter().any(|c| c.contains(pt))
    }
}

fn collect_zero_length_caps(
    bez: &BezPath,
    dashes: &[f64],
    dashoffset: f64,
    cap: LineCap,
    half_w: f64,
) -> Vec<ZeroCap> {
    if cap == LineCap::Butt || half_w <= 0.0 {
        return Vec::new();
    }
    let period: f64 = dashes.iter().sum();
    let has_zero_on =
        !dashes.is_empty() && period > 0.0 && dashes.iter().step_by(2).any(|&d| d <= 1e-12);
    let make_cap = |p: Point, tx: f64, ty: f64| match cap {
        LineCap::Round => ZeroCap::Disk {
            cx: p.x,
            cy: p.y,
            r: half_w,
        },
        LineCap::Square => ZeroCap::OrientedSquare {
            cx: p.x,
            cy: p.y,
            tx,
            ty,
            half: half_w,
        },
        LineCap::Butt => unreachable!(),
    };

    let mut out = Vec::new();
    for contour in bez.subpaths() {
        let Some(PathEl::MoveTo(start)) = contour.first().copied() else {
            continue;
        };
        let mut sub = BezPath::new();
        for &el in contour {
            sub.push(el);
        }
        let segs: Vec<kurbo::PathSeg> = sub.segments().collect();
        let seg_lens: Vec<f64> = segs.iter().map(|s| s.arclen(1e-4)).collect();
        let total: f64 = seg_lens.iter().sum();
        if total <= 1e-12 {
            // Degenerate zero-length subpath: SVG 2 emits round/square cap when contour has
            // explicit command beyond MoveTo (e.g. L same, Z) and dash phase is on.
            if contour.len() >= 2 && (dashes.is_empty() || dash_phase_is_on(dashes, dashoffset)) {
                out.push(make_cap(start, 1.0, 0.0));
            }
            continue;
        }
        if !has_zero_on {
            continue;
        }
        // Walk dash cycle along subpath arc length and emit zero-length "on" caps.
        let mut phase = dashoffset.rem_euclid(period);
        let mut idx = 0_usize;
        // An on-zero owns a dot only at the current station. Skip it
        // while consuming a nonzero initial offset, just like the device.
        while idx < dashes.len() && phase > 0.0 && phase >= dashes[idx] {
            phase -= dashes[idx];
            idx += 1;
        }
        if idx == dashes.len() {
            idx = 0;
            phase = 0.;
        }
        let mut s = 0.0_f64;
        let mut remaining = (dashes[idx] - phase).max(0.0);
        // Guard against pathological tiny period creating unbounded dots.
        let cycles = (total / period.max(1e-6)).ceil().clamp(0.0, 1_000_000.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "cycles is clamped to [0.0, 1_000_000.0]"
        )]
        let max_steps = (cycles as usize)
            .saturating_add(4)
            .saturating_mul(dashes.len())
            .min(1_000_000);
        for _ in 0..max_steps {
            let is_on = idx.is_multiple_of(2);
            if is_on && dashes[idx] <= 1e-12 && phase <= 1e-12 {
                if let Some((pt, tx, ty)) = eval_subpath_arclen(&segs, &seg_lens, s) {
                    out.push(make_cap(pt, tx, ty));
                }
            }
            s += remaining;
            if s >= total {
                break;
            }
            idx = (idx + 1) % dashes.len();
            phase = 0.0;
            remaining = dashes[idx];
        }
    }
    out
}

fn dash_phase_is_on(dashes: &[f64], dashoffset: f64) -> bool {
    let period: f64 = dashes.iter().sum();
    if period <= 0.0 {
        return true;
    }
    let mut phase = dashoffset.rem_euclid(period);
    for (i, &len) in dashes.iter().enumerate() {
        if phase < len || (phase == 0.0 && len == 0.0 && i.is_multiple_of(2)) {
            return i.is_multiple_of(2);
        }
        phase -= len;
    }
    true
}

fn eval_subpath_arclen(
    segs: &[kurbo::PathSeg],
    lens: &[f64],
    target: f64,
) -> Option<(Point, f64, f64)> {
    let mut acc = 0.0;
    for (seg, &len) in segs.iter().zip(lens) {
        if len <= 1e-12 {
            continue;
        }
        if target <= acc + len + 1e-9 {
            let local = (target - acc).clamp(0.0, len);
            let t = seg.inv_arclen(local, 1e-4).clamp(0.0, 1.0);
            let pt = seg.eval(t);
            let d = match *seg {
                kurbo::PathSeg::Line(l) => l.deriv().eval(t).to_vec2(),
                kurbo::PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
                kurbo::PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
            };
            let norm = d.hypot();
            let (tx, ty) = if norm > 1e-12 {
                (d.x / norm, d.y / norm)
            } else {
                (1.0, 0.0)
            };
            return Some((pt, tx, ty));
        }
        acc += len;
    }
    segs.last().map(|s| (s.end(), 1.0, 0.0))
}

#[derive(Debug)]
enum CompiledPaint {
    Solid(f64),
    Linear {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        user_space: bool,
        spread: SpreadMode,
        stops: Vec<(f64, f64)>,
        inv_transform: Option<Affine2D>,
    },
    Radial {
        cx: f64,
        cy: f64,
        r: f64,
        fx: f64,
        fy: f64,
        user_space: bool,
        spread: SpreadMode,
        stops: Vec<(f64, f64)>,
        inv_transform: Option<Affine2D>,
    },
    Hatch {
        spacing: f64,
        half_width: f64,
        line_alpha: f64,
        bg_alpha: f64,
        inv_transform: Affine2D,
    },
    Tile {
        width: f64,
        height: f64,
        inv_transform: Option<Affine2D>,
        image: Option<PickImageSource>,
        children: Vec<crate::render::vector::TileOp<PickLeaf>>,
    },
}

impl CompiledPaint {
    #[expect(
        clippy::too_many_lines,
        reason = "compiles solid, linear, radial, hatch, and tile paints with inverted transforms"
    )]
    fn from_canonical(paint: &CanonicalSvgPaint) -> Self {
        match paint {
            CanonicalSvgPaint::Solid(c) => Self::Solid(c.get_alpha().clamp(0.0, 1.0)),
            CanonicalSvgPaint::Linear {
                x1,
                y1,
                x2,
                y2,
                user_space,
                spread,
                stops,
                transform,
            } => Self::Linear {
                x1: *x1,
                y1: *y1,
                x2: *x2,
                y2: *y2,
                user_space: *user_space,
                spread: *spread,
                stops: compile_stops(stops),
                inv_transform: transform.and_then(Affine2D::inverse),
            },
            CanonicalSvgPaint::Radial {
                cx,
                cy,
                r,
                fx,
                fy,
                user_space,
                spread,
                stops,
                transform,
            } => {
                let mut fpx = fx.unwrap_or(*cx);
                let mut fpy = fy.unwrap_or(*cy);
                let dx = fpx - *cx;
                let dy = fpy - *cy;
                let dist = dx.hypot(dy);
                if *r > 0.0 && dist >= *r {
                    let s = (*r * 0.999_999) / dist;
                    fpx = *cx + dx * s;
                    fpy = *cy + dy * s;
                }
                Self::Radial {
                    cx: *cx,
                    cy: *cy,
                    r: *r,
                    fx: fpx,
                    fy: fpy,
                    user_space: *user_space,
                    spread: *spread,
                    stops: compile_stops(stops),
                    inv_transform: transform.and_then(Affine2D::inverse),
                }
            }
            CanonicalSvgPaint::Hatch {
                angle,
                spacing,
                width,
                color,
                background,
                origin,
                transform,
            } => {
                let fwd = Affine2D::rotate_degrees(*angle)
                    .and_then(|rot| {
                        Affine2D::translate(origin.0, origin.1).and_then(|tr| rot.then(tr))
                    })
                    .and_then(|base| match transform {
                        Some(tf) => base.then(*tf),
                        None => Ok(base),
                    })
                    .unwrap_or_else(|_| Affine2D::identity());
                Self::Hatch {
                    spacing: *spacing,
                    half_width: (*width * 0.5).max(0.0),
                    line_alpha: color.get_alpha().clamp(0.0, 1.0),
                    bg_alpha: background.map_or(0.0, |c| c.get_alpha().clamp(0.0, 1.0)),
                    inv_transform: fwd.inverse().unwrap_or_else(Affine2D::identity),
                }
            }
            CanonicalSvgPaint::Tile {
                width,
                height,
                origin,
                transform,
                image_resource,
                paths,
            } => {
                let mut fwd = Affine2D::identity();
                if let Some(tf) = *transform {
                    fwd = tf;
                }
                if origin.0 != 0.0 || origin.1 != 0.0 {
                    if let Ok(tr) = Affine2D::translate(origin.0, origin.1) {
                        if let Ok(comp) = fwd.then(tr) {
                            fwd = comp;
                        }
                    }
                }
                let mut children = Vec::new();
                for op in paths {
                    use crate::render::vector::TileOp;
                    match op {
                        TileOp::Begin(a) => children.push(TileOp::Begin(*a)),
                        TileOp::Draw(batch) => {
                            let leaves = TileOp::drawing(&mut children);
                            for vp in batch {
                                push_canonical_vector_path(vp, None, leaves);
                            }
                        }
                        TileOp::End => children.push(TileOp::End),
                    }
                }
                Self::Tile {
                    width: *width,
                    height: *height,
                    inv_transform: fwd.inverse(),
                    image: image_resource.as_ref().map(|uri| PickImageSource::DataUri {
                        uri: uri.preserved.to_string(),
                        pixelated: false,
                        decoded: Box::new(OnceLock::new()),
                    }),
                    children,
                }
            }
        }
    }

    fn max_possible_alpha(&self) -> f64 {
        match self {
            Self::Solid(a) => *a,
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => {
                stops.iter().fold(0.0_f64, |acc, &(_, a)| acc.max(a))
            }
            Self::Hatch {
                line_alpha,
                bg_alpha,
                ..
            } => line_alpha.max(*bg_alpha),
            Self::Tile {
                width,
                height,
                image,
                children,
                ..
            } => {
                if *width <= 0.0 || *height <= 0.0 {
                    0.0
                } else if image.is_some() {
                    1.0
                } else {
                    children
                        .iter()
                        .flat_map(|op| match op {
                            crate::render::vector::TileOp::Draw(batch) => batch.as_slice(),
                            _ => &[],
                        })
                        .fold(0.0_f64, |acc, l| acc.max(l.geom.max_possible_alpha()))
                }
            }
        }
    }

    fn is_solid_opaque(&self) -> bool {
        matches!(self, Self::Solid(a) if *a >= 1.0 - ALPHA_EPS)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "evaluates exact SVG alpha for solid, linear, radial, hatch, and tile paints in f64"
    )]
    fn alpha_at(&self, pt: Point, object_bbox: KRect) -> f64 {
        match self {
            Self::Solid(a) => *a,
            Self::Linear {
                x1,
                y1,
                x2,
                y2,
                user_space,
                spread,
                stops,
                inv_transform,
            } => {
                if stops.is_empty() {
                    return 0.0;
                }
                let Some((mut px, mut py)) = to_gradient_space(pt, *user_space, object_bbox) else {
                    return 0.0;
                };
                if let Some(inv) = inv_transform {
                    (px, py) = inv.apply((px, py));
                }
                let dx = x2 - x1;
                let dy = y2 - y1;
                let denom = dx * dx + dy * dy;
                let raw_t = if denom <= 1e-24 {
                    1.0
                } else {
                    ((px - x1) * dx + (py - y1) * dy) / denom
                };
                sample_stop_alpha(stops, apply_spread(raw_t, *spread))
            }
            Self::Radial {
                cx,
                cy,
                r,
                fx,
                fy,
                user_space,
                spread,
                stops,
                inv_transform,
            } => {
                if stops.is_empty() {
                    return 0.0;
                }
                let Some((mut px, mut py)) = to_gradient_space(pt, *user_space, object_bbox) else {
                    return 0.0;
                };
                if let Some(inv) = inv_transform {
                    (px, py) = inv.apply((px, py));
                }
                if *r <= 0.0 {
                    return stops.last().map_or(0.0, |&(_, a)| a);
                }
                let dcx = cx - fx;
                let dcy = cy - fy;
                let dx = px - fx;
                let dy = py - fy;
                let raw_t = if dcx.abs() <= 1e-15 && dcy.abs() <= 1e-15 {
                    dx.hypot(dy) / *r
                } else {
                    let a = dcx * dcx + dcy * dcy - r * r;
                    let b = -2.0 * (dx * dcx + dy * dcy);
                    let c = dx * dx + dy * dy;
                    let disc = b * b - 4.0 * a * c;
                    if disc < 0.0 || a.abs() <= 1e-24 {
                        return 0.0;
                    }
                    let sqrt_d = disc.sqrt();
                    let t1 = (-b - sqrt_d) / (2.0 * a);
                    let t2 = (-b + sqrt_d) / (2.0 * a);
                    t1.max(t2).max(0.0)
                };
                sample_stop_alpha(stops, apply_spread(raw_t, *spread))
            }
            Self::Hatch {
                spacing,
                half_width,
                line_alpha,
                bg_alpha,
                inv_transform,
            } => {
                if *spacing <= 0.0 {
                    return *bg_alpha;
                }
                let (_, v) = inv_transform.apply((pt.x, pt.y));
                let vm = v.rem_euclid(*spacing);
                let mid = *spacing * 0.5;
                let d = (vm - mid)
                    .abs()
                    .min((vm + *spacing - mid).abs())
                    .min((mid + *spacing - vm).abs());
                let la = if d <= *half_width + 1e-12 {
                    *line_alpha
                } else {
                    0.0
                };
                (la + *bg_alpha * (1.0 - la)).clamp(0.0, 1.0)
            }
            Self::Tile {
                width,
                height,
                inv_transform,
                image,
                children,
            } => {
                if *width <= 0.0 || *height <= 0.0 {
                    return 0.0;
                }
                let Some(inv) = inv_transform else {
                    return 0.0;
                };
                let (u, v) = inv.apply((pt.x, pt.y));
                let local = Point::new(u.rem_euclid(*width), v.rem_euclid(*height));
                let mut trans = 1.0_f64;
                if let Some(img) = image {
                    let a = img.alpha_at(local.x, local.y, *width, *height);
                    trans *= 1.0 - a.clamp(0.0, 1.0);
                }
                trans *= tile_transmission(children, local);
                (1.0 - trans).clamp(0.0, 1.0)
            }
        }
    }
}

fn compile_stops(stops: &[ColorStop]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = stops
        .iter()
        .map(|s| {
            (
                s.offset().clamp(0.0, 1.0),
                s.color().get_alpha().clamp(0.0, 1.0),
            )
        })
        .collect();
    // Preserve SVG non-decreasing offset clamping without reordering equal offsets.
    let mut prev = 0.0_f64;
    for (off, _) in &mut out {
        if *off < prev {
            *off = prev;
        }
        prev = *off;
    }
    out
}

fn tile_transmission(ops: &[crate::render::vector::TileOp<PickLeaf>], local: Point) -> f64 {
    use crate::render::vector::TileOp;
    let mut stack = Vec::new();
    let mut trans = 1.;
    for op in ops {
        match op {
            TileOp::Begin(alpha) => {
                stack.push((trans, *alpha));
                trans = 1.;
            }
            TileOp::Draw(batch) => {
                for child in batch {
                    if trans <= ALPHA_EPS {
                        break;
                    }
                    trans *= 1. - child.alpha_at(local).clamp(0., 1.);
                }
            }
            TileOp::End => {
                let (prior, alpha) = stack.pop().expect("balanced tile scopes");
                trans = prior * (1. - alpha * (1. - trans));
            }
        }
    }
    trans
}

fn to_gradient_space(pt: Point, user_space: bool, bbox: KRect) -> Option<(f64, f64)> {
    if user_space {
        return Some((pt.x, pt.y));
    }
    let w = bbox.width();
    let h = bbox.height();
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some(((pt.x - bbox.x0) / w, (pt.y - bbox.y0) / h))
}

fn apply_spread(t: f64, spread: SpreadMode) -> f64 {
    if !t.is_finite() {
        return 0.0;
    }
    match spread {
        SpreadMode::Pad => t.clamp(0.0, 1.0),
        SpreadMode::Repeat => t.rem_euclid(1.0),
        SpreadMode::Reflect => {
            let m = t.rem_euclid(2.0);
            if m > 1.0 {
                2.0 - m
            } else {
                m
            }
        }
    }
}

fn sample_stop_alpha(stops: &[(f64, f64)], t: f64) -> f64 {
    let Some(&(first_o, first_a)) = stops.first() else {
        return 0.0;
    };
    if t <= first_o {
        return first_a;
    }
    for win in stops.windows(2) {
        let (o0, a0) = win[0];
        let (o1, a1) = win[1];
        if t <= o1 {
            let span = o1 - o0;
            if span <= 1e-18 {
                return a1;
            }
            let f = ((t - o0) / span).clamp(0.0, 1.0);
            return (a0 + (a1 - a0) * f).clamp(0.0, 1.0);
        }
    }
    stops.last().map_or(0.0, |&(_, a)| a)
}

impl PickImageSource {
    fn alpha_at(&self, lx: f64, ly: f64, w: f64, h: f64) -> f64 {
        if lx < 0.0 || ly < 0.0 || lx > w || ly > h || w <= 0.0 || h <= 0.0 {
            return 0.0;
        }
        match self {
            Self::Sealed(tree) => sample_svg_tree_alpha(tree, lx, ly, w, h),
            Self::Field(field) => field.alpha_at_local(lx, ly),
            Self::DataUri {
                uri,
                pixelated,
                decoded,
            } => {
                let asset = decoded.get_or_init(|| decode_data_uri_asset(uri, *pixelated));
                match asset.as_ref() {
                    Some(DecodedFixed::Png { png, nearest }) => {
                        sample_png_alpha(png, lx, ly, w, h, *nearest)
                    }
                    Some(DecodedFixed::Svg(tree)) => sample_svg_tree_alpha(tree, lx, ly, w, h),
                    None => 0.0,
                }
            }
        }
    }
}

fn decode_data_uri_asset(uri: &str, nearest: bool) -> Option<DecodedFixed> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let bytes = if meta.ends_with(";base64") {
        base64::engine::general_purpose::STANDARD
            .decode(payload.as_bytes())
            .ok()?
    } else {
        payload.as_bytes().to_vec()
    };
    if meta.starts_with("image/png") {
        let png = crate::composition::png_samples(&bytes).ok()?;
        Some(DecodedFixed::Png { png, nearest })
    } else if meta.starts_with("image/svg+xml") {
        let opts = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data(&bytes, &opts).ok()?;
        Some(DecodedFixed::Svg(Box::new(tree)))
    } else {
        None
    }
}

fn decode_placed_content(content: &PlacedContent) -> Option<DecodedFixed> {
    if let Some(native) = content.native_output() {
        let bytes = native.encode(crate::output::Format::svg()).ok()?;
        let opts = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data(&bytes, &opts).ok()?;
        return Some(DecodedFixed::Svg(Box::new(tree)));
    }
    let href = content.href(true).ok()?;
    let nearest = matches!(
        content.rendering,
        crate::composition::ImageRendering::CrispEdges
    );
    decode_data_uri_asset(href, nearest)
}

fn sample_png_alpha(png: &PngSamples, lx: f64, ly: f64, w: f64, h: f64, nearest: bool) -> f64 {
    if png.width == 0 || png.height == 0 || w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    // `png_sample` consumes source pixel coordinates: nearest floors them,
    // while smooth sampling applies its own half-pixel centering.
    let sx = (lx / w) * f64::from(png.width);
    let sy = (ly / h) * f64::from(png.height);
    png_sample(png, sx, sy, nearest)[3].clamp(0.0, 1.0)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "tiny_skia::Transform accepts f32 matrix entries for 1x1 foreign SVG alpha probe"
)]
fn sample_svg_tree_alpha(tree: &resvg::usvg::Tree, lx: f64, ly: f64, w: f64, h: f64) -> f64 {
    let sz = tree.size();
    let tw = f64::from(sz.width());
    let th = f64::from(sz.height());
    if tw <= 0.0 || th <= 0.0 || w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(1, 1) else {
        return 0.0;
    };
    let sx = w / tw;
    let sy = h / th;
    let tx = 0.5 - lx;
    let ty = 0.5 - ly;
    let tf =
        resvg::tiny_skia::Transform::from_row(sx as f32, 0.0, 0.0, sy as f32, tx as f32, ty as f32);
    resvg::render(tree, tf, &mut pixmap.as_mut());
    f64::from(pixmap.data()[3]) / 255.0
}

fn builtin_polygon_bbox(
    center: crate::render::coordinates::QuantumPoint,
    offsets: crate::render::coordinates::BuiltinPolygonOffsets,
) -> KRect {
    use crate::render::coordinates::CanonicalCoordinate;
    KRect::new(
        CanonicalCoordinate::from_quanta(center.x + offsets.min_x()).value(),
        CanonicalCoordinate::from_quanta(center.y + offsets.min_y()).value(),
        CanonicalCoordinate::from_quanta(center.x + offsets.max_x()).value(),
        CanonicalCoordinate::from_quanta(center.y + offsets.max_y()).value(),
    )
}

fn builtin_polygon_bez(
    center: crate::render::coordinates::QuantumPoint,
    shape: crate::style::BuiltinPolygonShape,
    radius: u32,
) -> BezPath {
    use crate::render::coordinates::CanonicalCoordinate;
    let offsets = crate::render::coordinates::BuiltinPolygonOffsets::top_down(shape, radius);
    let slice = offsets.as_slice();
    let mut bez = BezPath::new();
    let first = slice[0];
    bez.move_to(Point::new(
        CanonicalCoordinate::from_quanta(center.x + first.0).value(),
        CanonicalCoordinate::from_quanta(center.y + first.1).value(),
    ));
    for &(ox, oy) in &slice[1..] {
        bez.line_to(Point::new(
            CanonicalCoordinate::from_quanta(center.x + ox).value(),
            CanonicalCoordinate::from_quanta(center.y + oy).value(),
        ));
    }
    bez.close_path();
    bez
}

fn builtin_polygon_stroke(width: f64) -> CompiledStroke {
    CompiledStroke {
        width,
        dashes: Vec::new(),
        dashoffset: 0.0,
        cap: LineCap::Butt,
        join: LineJoin::Miter,
        miter_limit: POLYGON_MITER_LIMIT,
    }
}

fn builtin_open_stroke_bbox(
    center: crate::render::coordinates::QuantumPoint,
    offsets: crate::render::coordinates::BuiltinOpenStrokeOffsets,
    half_w: f64,
) -> KRect {
    use crate::render::coordinates::CanonicalCoordinate;
    KRect::new(
        CanonicalCoordinate::from_quanta(center.x + offsets.min_x()).value() - half_w,
        CanonicalCoordinate::from_quanta(center.y + offsets.min_y()).value() - half_w,
        CanonicalCoordinate::from_quanta(center.x + offsets.max_x()).value() + half_w,
        CanonicalCoordinate::from_quanta(center.y + offsets.max_y()).value() + half_w,
    )
}

fn builtin_open_stroke_bez(
    center: crate::render::coordinates::QuantumPoint,
    shape: crate::style::BuiltinOpenStrokeShape,
    radius: u32,
) -> BezPath {
    use crate::render::coordinates::CanonicalCoordinate;
    let offsets = crate::render::coordinates::BuiltinOpenStrokeOffsets::top_down(shape, radius);
    let mut bez = BezPath::new();
    for &((ox0, oy0), (ox1, oy1)) in offsets.as_slice() {
        bez.move_to(Point::new(
            CanonicalCoordinate::from_quanta(center.x + ox0).value(),
            CanonicalCoordinate::from_quanta(center.y + oy0).value(),
        ));
        bez.line_to(Point::new(
            CanonicalCoordinate::from_quanta(center.x + ox1).value(),
            CanonicalCoordinate::from_quanta(center.y + oy1).value(),
        ));
    }
    bez
}

fn builtin_open_stroke(width: f64) -> CompiledStroke {
    CompiledStroke {
        width,
        dashes: Vec::new(),
        dashoffset: 0.0,
        cap: LineCap::Round,
        join: LineJoin::Round,
        miter_limit: POLYGON_MITER_LIMIT,
    }
}

fn point_to_segment_dist_sq(p: Point, a: Point, b: Point) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let apx = p.x - a.x;
    let apy = p.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 0.0 {
        return apx * apx + apy * apy;
    }
    let t = ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0);
    let dx = apx - t * abx;
    let dy = apy - t * aby;
    dx * dx + dy * dy
}

impl PickLeafGeom {
    fn max_possible_alpha(&self) -> f64 {
        match self {
            Self::Placed { local, .. } => local.geom.max_possible_alpha(),
            Self::Circle { alpha, .. }
            | Self::CircleStroke { alpha, .. }
            | Self::BuiltinPolygonFill { alpha, .. }
            | Self::BuiltinPolygonStroke { alpha, .. }
            | Self::BuiltinOpenStroke { alpha, .. } => *alpha,
            Self::RectFill { paint, .. }
            | Self::PathFill { paint, .. }
            | Self::PathStroke { paint, .. } => paint.max_possible_alpha(),
            Self::Image { .. } | Self::ForeignFixed { .. } => 1.0,
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive opaque coverage test across all PickLeafGeom primitives"
    )]
    fn covers_rect_opaque(&self, query: KRect) -> bool {
        match self {
            Self::Placed { local, transform } => local
                .geom
                .covers_rect_opaque(transform.inverse().transform_rect_bbox(query)),
            Self::RectFill { rect, paint } => {
                paint.is_solid_opaque()
                    && rect.x0 <= query.x0
                    && rect.y0 <= query.y0
                    && rect.x1 >= query.x1
                    && rect.y1 >= query.y1
            }
            Self::Circle { cx, cy, r, alpha } => {
                if *alpha < 1.0 - ALPHA_EPS || *r <= 0.0 {
                    return false;
                }
                let r2 = r * r;
                [
                    (query.x0, query.y0),
                    (query.x1, query.y0),
                    (query.x0, query.y1),
                    (query.x1, query.y1),
                ]
                .into_iter()
                .all(|(x, y)| {
                    let dx = x - cx;
                    let dy = y - cy;
                    dx * dx + dy * dy <= r2
                })
            }
            Self::PathFill {
                bez,
                closed,
                rule,
                paint,
                ..
            } => {
                if !paint.is_solid_opaque() {
                    return false;
                }
                let Some(rect) = krect_to_rect(query) else {
                    return false;
                };
                let c = closed.get_or_init(|| close_for_fill(bez));
                matches!(covers_rect(c, *rule, rect), Ok(Some(true)))
            }
            Self::PathStroke {
                bez,
                stroke,
                paint,
                expanded,
                ..
            } => {
                if !paint.is_solid_opaque() {
                    return false;
                }
                let Some(rect) = krect_to_rect(query) else {
                    return false;
                };
                let exp = expanded.get_or_init(|| ExpandedStroke::build(bez, stroke));
                matches!(
                    covers_rect(&exp.outline, FillRule::NonZero, rect),
                    Ok(Some(true))
                )
            }
            Self::BuiltinPolygonFill {
                center,
                shape,
                radius,
                alpha,
            } => {
                *alpha >= 1.0 - ALPHA_EPS
                    && krect_to_rect(query).is_some_and(|rect| {
                        let bez = builtin_polygon_bez(*center, *shape, *radius);
                        matches!(covers_rect(&bez, FillRule::NonZero, rect), Ok(Some(true)))
                    })
            }
            Self::BuiltinPolygonStroke {
                center,
                shape,
                radius,
                width,
                alpha,
            } => {
                *alpha >= 1.0 - ALPHA_EPS
                    && krect_to_rect(query).is_some_and(|rect| {
                        let bez = builtin_polygon_bez(*center, *shape, *radius);
                        let exp = ExpandedStroke::build(&bez, &builtin_polygon_stroke(*width));
                        matches!(
                            covers_rect(&exp.outline, FillRule::NonZero, rect),
                            Ok(Some(true))
                        )
                    })
            }
            Self::BuiltinOpenStroke {
                center,
                shape,
                radius,
                width,
                alpha,
            } => {
                *alpha >= 1.0 - ALPHA_EPS
                    && krect_to_rect(query).is_some_and(|rect| {
                        let bez = builtin_open_stroke_bez(*center, *shape, *radius);
                        let exp = ExpandedStroke::build(&bez, &builtin_open_stroke(*width));
                        matches!(
                            covers_rect(&exp.outline, FillRule::NonZero, rect),
                            Ok(Some(true))
                        )
                    })
            }
            Self::CircleStroke { .. } | Self::Image { .. } | Self::ForeignFixed { .. } => false,
        }
    }

    // The disk is circular only in page space. Keep coverage and stroke
    // expansion local, but minimize distances on the transformed boundaries.
    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive nearest-witness distance across all PickLeafGeom primitives"
    )]
    fn nearest_witness(&self, pt: Point, to_page: Affine) -> Option<(f64, Point)> {
        match self {
            Self::Placed { local, transform } => {
                local.geom.nearest_witness(pt, to_page * *transform)
            }
            Self::Circle { cx, cy, r, .. } => {
                Some(nearest_ring(pt, to_page, Point::new(*cx, *cy), 0., *r))
            }
            Self::CircleStroke {
                cx, cy, r, half_w, ..
            } => Some(nearest_ring(
                pt,
                to_page,
                Point::new(*cx, *cy),
                (*r - *half_w).max(0.),
                *r + *half_w,
            )),
            Self::BuiltinPolygonFill {
                center,
                shape,
                radius,
                ..
            } => {
                let bez = builtin_polygon_bez(*center, *shape, *radius);
                if geometry::contains(&bez, FillRule::NonZero, to_page.inverse() * pt) {
                    return Some((0., pt));
                }
                nearest_point_on_filled(&bez, FillRule::NonZero, pt, to_page)
            }
            Self::BuiltinPolygonStroke {
                center,
                shape,
                radius,
                width,
                ..
            } => {
                let bez = builtin_polygon_bez(*center, *shape, *radius);
                let stroke = builtin_polygon_stroke(*width);
                let exp = ExpandedStroke::build(&bez, &stroke);
                if exp.contains(to_page.inverse() * pt) {
                    return Some((0., pt));
                }
                let mut best =
                    nearest_point_on_filled(&exp.outline, FillRule::NonZero, pt, to_page);
                for &cap in &exp.zero_caps {
                    let cand = cap.distance(pt, to_page);
                    if best.is_none_or(|b| cand.0 < b.0) {
                        best = Some(cand);
                    }
                }
                best
            }
            Self::BuiltinOpenStroke {
                center,
                shape,
                radius,
                width,
                ..
            } => {
                let bez = builtin_open_stroke_bez(*center, *shape, *radius);
                let stroke = builtin_open_stroke(*width);
                let exp = ExpandedStroke::build(&bez, &stroke);
                if exp.contains(to_page.inverse() * pt) {
                    return Some((0., pt));
                }
                let mut best =
                    nearest_point_on_filled(&exp.outline, FillRule::NonZero, pt, to_page);
                for &cap in &exp.zero_caps {
                    let cand = cap.distance(pt, to_page);
                    if best.is_none_or(|b| cand.0 < b.0) {
                        best = Some(cand);
                    }
                }
                best
            }
            Self::RectFill { rect, .. } => Some(nearest_box(pt, *rect, to_page)),
            Self::PathFill {
                bez, closed, rule, ..
            } => {
                let c = closed.get_or_init(|| close_for_fill(bez));
                if geometry::contains(c, *rule, to_page.inverse() * pt) {
                    return Some((0., pt));
                }
                nearest_point_on_filled(c, *rule, pt, to_page)
            }
            Self::PathStroke {
                bez,
                stroke,
                expanded,
                ..
            } => {
                let exp = expanded.get_or_init(|| ExpandedStroke::build(bez, stroke));
                if exp.contains(to_page.inverse() * pt) {
                    return Some((0., pt));
                }
                let mut best =
                    nearest_point_on_filled(&exp.outline, FillRule::NonZero, pt, to_page);
                for &cap in &exp.zero_caps {
                    let cand = cap.distance(pt, to_page);
                    if best.is_none_or(|b| cand.0 < b.0) {
                        best = Some(cand);
                    }
                }
                best
            }
            Self::Image {
                x,
                y,
                w,
                h,
                inv_transform,
                ..
            } => {
                let local = match inv_transform {
                    Some(inv) => Affine::new(inv.inverse()?.coeffs()),
                    None => Affine::translate((*x, *y)),
                };
                Some(nearest_box(pt, KRect::new(0., 0., *w, *h), to_page * local))
            }
            Self::ForeignFixed { frame, object, .. } => {
                Some(nearest_box(pt, krect_intersect(*frame, *object)?, to_page))
            }
        }
    }
}

/// Viewports only scale and translate. A circle or circular stroke therefore
/// has one or two axis-aligned elliptical boundaries in the page metric.
fn nearest_ring(pt: Point, to_page: Affine, center: Point, inner: f64, outer: f64) -> (f64, Point) {
    let [sx, _, _, sy, _, _] = to_page.as_coeffs();
    let center = to_page * center;
    let delta = pt - center;
    let radius = (delta.x / sx).hypot(delta.y / sy);
    if (inner..=outer).contains(&radius) {
        return (0., pt);
    }

    let inside_hole = radius < inner;
    let edge = if inside_hole { inner } else { outer };
    let (a, b) = (edge * sx, edge * sy);
    let offset = if a.to_bits() == b.to_bits() {
        if radius == 0. {
            kurbo::Vec2::new(a, 0.)
        } else {
            delta.normalize() * a
        }
    } else {
        // Reflect to the first quadrant. For q=(a cos t, b sin t), the
        // derivative of |q-p|² divided by 2 sin t cos t is monotone:
        // a*x/cos t - b*y/sin t + b² - a². Bisect its sign without
        // dividing, including minima on either axis and inside the hole.
        let (x, y) = (delta.x.abs(), delta.y.abs());
        // Use tan(t/2) in [0, 1] so both endpoints are exact.
        let sin_cos = |half_tan: f64| {
            let square = half_tan * half_tan;
            (2. * half_tan / (1. + square), (1. - square) / (1. + square))
        };
        let (mut lo, mut hi) = (0_f64, 1_f64);
        for _ in 0..f64::MANTISSA_DIGITS {
            let mid = lo.midpoint(hi);
            let (sin, cos) = sin_cos(mid);
            if a * sin * (x - a * cos) < b * cos * (y - b * sin) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (sin, cos) = sin_cos(lo.midpoint(hi));
        kurbo::Vec2::new((a * cos).copysign(delta.x), (b * sin).copysign(delta.y))
    };
    // Move into the ink by at most a small CSS distance and never through
    // the opposite boundary, even for an extremely thin outline.
    let step = (WITNESS_INSET / offset.hypot()).min(0.5 * (outer - inner) / edge);
    let witness = center + offset * if inside_hole { 1. + step } else { 1. - step };
    (pt.distance(center + offset), witness)
}

/// A rotated square cap or image becomes a parallelogram after Fill.
fn nearest_box(pt: Point, rect: KRect, to_page: Affine) -> (f64, Point) {
    let [_, xy, yx, _, _, _] = to_page.as_coeffs();
    let edge = if xy == 0. && yx == 0. {
        let r = to_page.transform_rect_bbox(rect);
        Point::new(pt.x.clamp(r.x0, r.x1), pt.y.clamp(r.y0, r.y1))
    } else {
        if rect_contains(rect, to_page.inverse() * pt) {
            return (0., pt);
        }
        let mut closest = (f64::INFINITY, pt);
        for seg in rect.path_segments(0.) {
            let line = to_page * seg;
            let near = line.nearest(pt, 0.);
            if near.distance_sq < closest.0 {
                closest = (near.distance_sq, line.eval(near.t));
            }
        }
        closest.1
    };
    if edge == pt {
        return (0., pt);
    }
    let center = to_page * rect.center();
    let step = (WITNESS_INSET / edge.distance(center)).min(0.5);
    (pt.distance(edge), edge.lerp(center, step))
}

fn nearest_point_on_filled(
    closed: &BezPath,
    rule: FillRule,
    pt: Point,
    to_page: Affine,
) -> Option<(f64, Point)> {
    let mut best_sq = f64::INFINITY;
    let mut best_seg_pt: Option<(kurbo::PathSeg, f64, Point)> = None;
    for seg in closed.segments() {
        let seg = to_page * seg;
        let near = seg.nearest(pt, 1e-9);
        if near.distance_sq < best_sq {
            best_sq = near.distance_sq;
            best_seg_pt = Some((seg, near.t, seg.eval(near.t)));
        }
    }
    let (seg, t, on_edge) = best_seg_pt?;
    let dist = best_sq.sqrt();
    // Nudge slightly inward along both normal orientations to find a strictly interior witness.
    let d = match seg {
        kurbo::PathSeg::Line(l) => l.deriv().eval(t).to_vec2(),
        kurbo::PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
        kurbo::PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
    };
    let nlen = d.hypot();
    if nlen > 1e-12 {
        let nx = -d.y / nlen;
        let ny = d.x / nlen;
        for step in [WITNESS_INSET, 1e-4, 1e-3, 1e-2] {
            for sign in [1.0, -1.0] {
                let cand = Point::new(on_edge.x + nx * sign * step, on_edge.y + ny * sign * step);
                if geometry::contains(closed, rule, to_page.inverse() * cand) {
                    return Some((dist, cand));
                }
            }
        }
    }
    Some((dist, on_edge))
}

impl PickLeaf {
    #[expect(
        clippy::too_many_lines,
        reason = "evaluates exact binary64 coverage and spatial paint alpha for each leaf geometry variant"
    )]
    fn alpha_at(&self, pt: Point) -> f64 {
        if !rect_contains(self.bounds, pt) {
            return 0.0;
        }
        match &self.geom {
            PickLeafGeom::Placed { local, transform } => local.alpha_at(transform.inverse() * pt),
            PickLeafGeom::Circle { cx, cy, r, alpha } => {
                if *alpha <= ALPHA_EPS || *r <= 0.0 {
                    return 0.0;
                }
                let dx = pt.x - cx;
                let dy = pt.y - cy;
                if dx * dx + dy * dy <= r * r + 1e-18 {
                    *alpha
                } else {
                    0.0
                }
            }
            PickLeafGeom::CircleStroke {
                cx,
                cy,
                r,
                half_w,
                alpha,
            } => {
                if *alpha <= ALPHA_EPS || *half_w <= 0.0 {
                    return 0.0;
                }
                let d = (pt.x - cx).hypot(pt.y - cy);
                if (d - *r).abs() <= *half_w + 1e-12 {
                    *alpha
                } else {
                    0.0
                }
            }
            PickLeafGeom::BuiltinPolygonFill {
                center,
                shape,
                radius,
                alpha,
            } => {
                if *alpha <= ALPHA_EPS {
                    return 0.0;
                }
                let bez = builtin_polygon_bez(*center, *shape, *radius);
                if geometry::contains(&bez, FillRule::NonZero, pt) {
                    *alpha
                } else {
                    0.0
                }
            }
            PickLeafGeom::BuiltinPolygonStroke {
                center,
                shape,
                radius,
                width,
                alpha,
            } => {
                if *alpha <= ALPHA_EPS || *width <= 0.0 {
                    return 0.0;
                }
                let bez = builtin_polygon_bez(*center, *shape, *radius);
                let stroke = builtin_polygon_stroke(*width);
                let exp = ExpandedStroke::build(&bez, &stroke);
                if exp.contains(pt) {
                    *alpha
                } else {
                    0.0
                }
            }
            PickLeafGeom::BuiltinOpenStroke {
                center,
                shape,
                radius,
                width,
                alpha,
            } => {
                use crate::render::coordinates::CanonicalCoordinate;
                if *alpha <= ALPHA_EPS || *width <= 0.0 {
                    return 0.0;
                }
                let hw = *width * 0.5;
                let thresh_sq = (hw + 1e-12) * (hw + 1e-12);
                let offsets =
                    crate::render::coordinates::BuiltinOpenStrokeOffsets::top_down(*shape, *radius);
                let hit = offsets.as_slice().iter().any(|&((ox0, oy0), (ox1, oy1))| {
                    let a = Point::new(
                        CanonicalCoordinate::from_quanta(center.x + ox0).value(),
                        CanonicalCoordinate::from_quanta(center.y + oy0).value(),
                    );
                    let b = Point::new(
                        CanonicalCoordinate::from_quanta(center.x + ox1).value(),
                        CanonicalCoordinate::from_quanta(center.y + oy1).value(),
                    );
                    point_to_segment_dist_sq(pt, a, b) <= thresh_sq
                });
                if hit {
                    *alpha
                } else {
                    0.0
                }
            }
            PickLeafGeom::RectFill { rect, paint } => {
                if rect_contains(*rect, pt) {
                    paint.alpha_at(pt, *rect)
                } else {
                    0.0
                }
            }
            PickLeafGeom::PathFill {
                bez,
                closed,
                rule,
                paint,
                object_bbox,
            } => {
                let c = closed.get_or_init(|| close_for_fill(bez));
                if geometry::contains(c, *rule, pt) {
                    paint.alpha_at(pt, *object_bbox)
                } else {
                    0.0
                }
            }
            PickLeafGeom::PathStroke {
                bez,
                stroke,
                paint,
                object_bbox,
                expanded,
            } => {
                let exp = expanded.get_or_init(|| ExpandedStroke::build(bez, stroke));
                if exp.contains(pt) {
                    paint.alpha_at(pt, *object_bbox)
                } else {
                    0.0
                }
            }
            PickLeafGeom::Image {
                x,
                y,
                w,
                h,
                inv_transform,
                source,
            } => {
                let (lx, ly) = if let Some(inv) = inv_transform {
                    inv.apply((pt.x, pt.y))
                } else {
                    (pt.x - *x, pt.y - *y)
                };
                source.alpha_at(lx, ly, *w, *h)
            }
            PickLeafGeom::ForeignFixed {
                frame,
                object,
                placed,
                decoded,
            } => {
                if !rect_contains(*frame, pt) || !rect_contains(*object, pt) {
                    return 0.0;
                }
                let asset = decoded.get_or_init(|| decode_placed_content(placed));
                let lx = pt.x - object.x0;
                let ly = pt.y - object.y0;
                let w = object.width();
                let h = object.height();
                match asset.as_ref() {
                    Some(DecodedFixed::Png { png, nearest }) => {
                        sample_png_alpha(png, lx, ly, w, h, *nearest)
                    }
                    Some(DecodedFixed::Svg(tree)) => sample_svg_tree_alpha(tree, lx, ly, w, h),
                    None => 0.0,
                }
            }
        }
    }
}

/// W3C Compositing Level 1 bottom-to-top transmittance & contributing owner tracker.
struct PointState {
    trans: f64,
    contributors: Vec<(usize, u32)>,
}

impl PointState {
    fn new() -> Self {
        Self {
            trans: 1.0,
            contributors: Vec::new(),
        }
    }
}

fn eval_nodes(mut nodes: &[PickNode], pt: Point, state: &mut PointState) -> Result<()> {
    let mut parents = Vec::new();
    loop {
        while let Some((node, rest)) = nodes.split_first() {
            crate::operation::check()?;
            nodes = rest;
            match node {
                PickNode::Leaf(leaf) => {
                    if !rect_contains(leaf.bounds, pt) {
                        continue;
                    }
                    let a = leaf.alpha_at(pt).clamp(0.0, 1.0);
                    if a <= ALPHA_EPS {
                        continue;
                    }
                    if a >= 1.0 - ALPHA_EPS {
                        state.contributors.clear();
                        state.trans = 0.0;
                    } else {
                        state.trans *= 1.0 - a;
                    }
                    if let Some(owner) = leaf.owner {
                        state.contributors.push((leaf.op_order, owner));
                    }
                }
                PickNode::Group(group) => {
                    if group.opacity <= ALPHA_EPS {
                        continue;
                    }
                    let Some(b) = group.bounds else {
                        continue;
                    };
                    if !rect_contains(b, pt) {
                        continue;
                    }
                    if let Some(clip) = &group.clip {
                        if !clip.contains(pt) {
                            continue;
                        }
                    }

                    let saved = group
                        .is_isolated()
                        .then(|| std::mem::replace(state, PointState::new()));
                    if saved.is_some() || !rest.is_empty() {
                        fit::reserve_growth(&mut parents, 1, "pick compositing")?;
                        parents.push((rest, group, saved));
                    }
                    nodes = &group.children;
                }
            }
        }
        let Some((rest, group, saved)) = parents.pop() else {
            return Ok(());
        };
        nodes = rest;
        if let Some(parent) = saved {
            let sub = std::mem::replace(state, parent);
            let sub_alpha = (1.0 - sub.trans).clamp(0.0, 1.0);
            let eff_alpha = (sub_alpha * group.opacity).clamp(0.0, 1.0);
            if eff_alpha <= ALPHA_EPS {
                continue;
            }
            if group.blend == BlendMode::Normal {
                if eff_alpha >= 1.0 - ALPHA_EPS {
                    state.contributors.clear();
                    state.trans = 0.0;
                } else {
                    state.trans *= 1.0 - eff_alpha;
                }
            } else {
                // Non-Normal W3C blend mode mixes against any visible backdrop (`state.trans < 1`),
                // so existing backdrop contributors continue contributing to the final pixel even
                // when `eff_alpha == 1.0`. Source-over alpha still updates transmittance.
                state.trans *= 1.0 - eff_alpha;
            }
            state.contributors.extend(sub.contributors);
        }
    }
}

/// Carry the current branch's clipping and visibility through scene queries.
/// Ignored groups never enqueue their children.
fn visit_pick_leaves<'a, S: Copy>(
    mut nodes: &'a [PickNode],
    mut state: S,
    enter: impl Fn(&PickGroup, S) -> Option<S>,
    mut visit: impl FnMut(&'a PickLeaf, S) -> Result<()>,
) -> Result<()> {
    let mut pending = Vec::new();
    loop {
        while let Some((node, rest)) = nodes.split_first() {
            crate::operation::check()?;
            nodes = rest;
            match node {
                PickNode::Leaf(leaf) => visit(leaf, state)?,
                PickNode::Group(group) => {
                    if let Some(next) = enter(group, state) {
                        if !rest.is_empty() {
                            fit::reserve_growth(&mut pending, 1, "pick siblings")?;
                            pending.push((rest, state));
                        }
                        nodes = &group.children;
                        state = next;
                    }
                }
            }
        }
        let Some(saved) = pending.pop() else {
            return Ok(());
        };
        (nodes, state) = saved;
    }
}

struct CandidateLeaf<'a> {
    leaf: &'a PickLeaf,
    owner: u32,
    effective_clip: KRect,
}

fn collect_disk_candidates<'a>(
    nodes: &'a [PickNode],
    disk_bbox: KRect,
    clip_bbox: KRect,
    out: &mut Vec<CandidateLeaf<'a>>,
    occluders: &mut Vec<&'a PickLeaf>,
) -> Result<()> {
    visit_pick_leaves(
        nodes,
        (clip_bbox, false),
        |group, (clip_bbox, weakened)| {
            if group.opacity <= ALPHA_EPS {
                return None;
            }
            let next_clip = krect_intersect(group.bounds?, clip_bbox)?;
            krect_intersect(next_clip, disk_bbox)?;
            let weakened = weakened
                || group.opacity < 1.0 - ALPHA_EPS
                || group.blend != BlendMode::Normal
                || matches!(&group.clip, Some(PickClipKind::Path { .. }));
            Some((next_clip, weakened))
        },
        |leaf, (clip_bbox, inside_non_normal_or_translucent)| {
            if leaf.geom.max_possible_alpha() <= ALPHA_EPS {
                return Ok(());
            }
            let Some(eff) = krect_intersect(leaf.bounds, clip_bbox) else {
                return Ok(());
            };
            if krect_intersect(eff, disk_bbox).is_none() {
                return Ok(());
            }
            if !inside_non_normal_or_translucent {
                occluders.push(leaf);
            }
            if let Some(owner) = leaf.owner {
                out.push(CandidateLeaf {
                    leaf,
                    owner,
                    effective_clip: eff,
                });
            }
            Ok(())
        },
    )
}

impl PickScene {
    /// Return unique visible owner IDs ordered strictly front-to-back (descending topmost visible
    /// `op_order`) at top-down CSS pixel `point` with non-negative disk `radius`.
    #[expect(
        clippy::too_many_lines,
        reason = "combines exact center point probe, witness fast-accept, opaque-cover reject, and bounded disk/local sampling"
    )]
    pub(crate) fn hit_owners(&self, point: (f64, f64), radius: f64) -> Result<Vec<u32>> {
        let pt = Point::new(point.0, point.1);
        let mut best: HashMap<u32, usize> = HashMap::new();
        let record_point = |p: Point, best: &mut HashMap<u32, usize>| -> Result<()> {
            let mut state = PointState::new();
            eval_nodes(&self.inner.roots, p, &mut state)?;
            for (ord, owner) in state.contributors {
                let entry = best.entry(owner).or_insert(ord);
                if ord > *entry {
                    *entry = ord;
                }
            }
            Ok(())
        };
        record_point(pt, &mut best)?;

        if radius > 0.0 {
            let r2 = radius * radius;
            let disk_bbox = KRect::new(pt.x - radius, pt.y - radius, pt.x + radius, pt.y + radius);
            let inf = KRect::new(
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::INFINITY,
            );
            let mut candidates = Vec::new();
            let mut occluders = Vec::new();
            collect_disk_candidates(
                &self.inner.roots,
                disk_bbox,
                inf,
                &mut candidates,
                &mut occluders,
            )?;
            candidates.sort_by_key(|c| std::cmp::Reverse(c.leaf.op_order));

            let mut shared_grid_sampled = false;
            for cand in &candidates {
                if best
                    .get(&cand.owner)
                    .is_some_and(|&ord| ord >= cand.leaf.op_order)
                {
                    continue;
                }
                let Some((dist, witness)) = cand.leaf.geom.nearest_witness(pt, Affine::IDENTITY)
                else {
                    continue;
                };
                if dist > radius + 1e-9 {
                    continue;
                }
                let wdx = witness.x - pt.x;
                let wdy = witness.y - pt.y;
                if wdx * wdx + wdy * wdy <= r2 + 1e-6 {
                    record_point(witness, &mut best)?;
                    if best
                        .get(&cand.owner)
                        .is_some_and(|&ord| ord >= cand.leaf.op_order)
                    {
                        continue;
                    }
                }
                let Some(local_box) = krect_intersect(cand.effective_clip, disk_bbox) else {
                    continue;
                };
                let fully_occluded = occluders
                    .iter()
                    .rev()
                    .take_while(|occ| occ.op_order > cand.leaf.op_order)
                    .any(|occ| occ.geom.covers_rect_opaque(local_box));
                if fully_occluded {
                    continue;
                }
                if !shared_grid_sampled {
                    shared_grid_sampled = true;
                    let n = 24_u32;
                    let step = (2.0 * radius) / f64::from(n);
                    for iy in 0..n {
                        let sy = disk_bbox.y0 + (f64::from(iy) + 0.5) * step;
                        let dy = sy - pt.y;
                        let dy2 = dy * dy;
                        if dy2 > r2 {
                            continue;
                        }
                        for ix in 0..n {
                            let sx = disk_bbox.x0 + (f64::from(ix) + 0.5) * step;
                            let dx = sx - pt.x;
                            if dx * dx + dy2 <= r2 {
                                record_point(Point::new(sx, sy), &mut best)?;
                            }
                        }
                    }
                    if best
                        .get(&cand.owner)
                        .is_some_and(|&ord| ord >= cand.leaf.op_order)
                    {
                        continue;
                    }
                }
                // Bounded local sub-grid inside `local_box` catches thin exposed crescents & dashes.
                let ln = 16_u32;
                let lw = local_box.width();
                let lh = local_box.height();
                if lw > 0.0 && lh > 0.0 {
                    for iy in 0..ln {
                        let sy = local_box.y0 + (f64::from(iy) + 0.5) * (lh / f64::from(ln));
                        let dy = sy - pt.y;
                        let dy2 = dy * dy;
                        if dy2 > r2 {
                            continue;
                        }
                        for ix in 0..ln {
                            let sx = local_box.x0 + (f64::from(ix) + 0.5) * (lw / f64::from(ln));
                            let dx = sx - pt.x;
                            if dx * dx + dy2 <= r2 {
                                record_point(Point::new(sx, sy), &mut best)?;
                                if best
                                    .get(&cand.owner)
                                    .is_some_and(|&ord| ord >= cand.leaf.op_order)
                                {
                                    break;
                                }
                            }
                        }
                        if best
                            .get(&cand.owner)
                            .is_some_and(|&ord| ord >= cand.leaf.op_order)
                        {
                            break;
                        }
                    }
                }
            }
        }

        let mut ranked: Vec<(usize, u32)> = best.into_iter().map(|(o, ord)| (ord, o)).collect();
        ranked.sort_by_key(|&(ord, o)| (std::cmp::Reverse(ord), std::cmp::Reverse(o)));
        Ok(ranked.into_iter().map(|(_, o)| o).collect())
    }

    pub(crate) fn owner_extents(&self) -> Result<HashMap<u32, OwnerExtent>> {
        let mut map = HashMap::<u32, OwnerExtent>::new();
        let inf = KRect::new(
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        );
        visit_pick_leaves(
            &self.inner.roots,
            (inf, true),
            |group, (clip_bbox, parent_visible)| {
                let next_vis = parent_visible && group.opacity > ALPHA_EPS;
                let next_clip = match &group.clip {
                    Some(c) => krect_intersect(clip_bbox, c.bounds()).unwrap_or(KRect::ZERO),
                    None => clip_bbox,
                };
                let non_empty_clip = next_clip.width() > 0.0 || next_clip.height() > 0.0;

                Some((
                    next_clip,
                    next_vis && (group.clip.is_none() || non_empty_clip),
                ))
            },
            |leaf, (clip_bbox, parent_visible)| {
                let Some(owner) = leaf.owner else {
                    return Ok(());
                };
                let entry = map.entry(owner).or_default();
                entry.last_op_order = Some(
                    entry
                        .last_op_order
                        .map_or(leaf.op_order, |p| p.max(leaf.op_order)),
                );
                if leaf.geom.max_possible_alpha() <= ALPHA_EPS {
                    return Ok(());
                }
                let Some((ink, visible)) =
                    leaf.owner_bounds(parent_visible.then_some(clip_bbox))?
                else {
                    return Ok(());
                };
                entry.ink = Some(entry.ink.map_or(ink, |a| a.union(ink)));
                if let Some(vis) = visible {
                    entry.visible = Some(entry.visible.map_or(vis, |a| a.union(vis)));
                }
                Ok(())
            },
        )?;
        Ok(map)
    }
}

/// Replays a winning frozen `TextReplayPlan` into a `PickScene` matching `SvgBackend`'s exact
/// 4-buffer order (`root_surfaces`, `panel_surfaces`, `grid_buf`, `body`).
pub(crate) struct PickSceneBuilder {
    cuts: Vec<((usize, usize), usize)>,
    width: f64,
    height: f64,
    fonts: Option<Arc<FrozenFontRegistry>>,
    root_surfaces: Vec<PickNode>,
    panel_surfaces: Vec<PickNode>,
    grid_buf: Vec<PickNode>,
    body: Vec<PickNode>,
    group_stack: Vec<OpenGroup>,
    owner_stack: Vec<u32>,
    in_grid: bool,
}

enum OpenGroupKind {
    Viewport(kurbo::Affine),
    Grid,
    Layer,
    Clip,
    Composite,
}

struct OpenGroup {
    kind: OpenGroupKind,
    group: PickGroup,
}

impl PickSceneBuilder {
    pub(crate) fn new(fonts: Option<Arc<FrozenFontRegistry>>) -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            fonts,
            cuts: Vec::new(),
            root_surfaces: Vec::new(),
            panel_surfaces: Vec::new(),
            grid_buf: Vec::new(),
            body: Vec::new(),
            group_stack: Vec::new(),
            owner_stack: Vec::new(),
            in_grid: false,
        }
    }

    pub(crate) fn mark_cut(&mut self, buffer: usize, offset: usize) -> Result<()> {
        let length = [
            self.root_surfaces.len(),
            self.panel_surfaces.len(),
            self.grid_buf.len(),
            self.body.len(),
        ][buffer];
        fit::reserve_growth(&mut self.cuts, 1, "pick paint cuts")?;
        self.cuts.push(((buffer, offset), length));
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<PickScene> {
        while !self.group_stack.is_empty() {
            self.pop_group()?;
        }
        let mut roots = Vec::with_capacity(
            self.root_surfaces.len()
                + self.panel_surfaces.len()
                + self.grid_buf.len()
                + self.body.len(),
        );
        let starts = [
            0,
            self.root_surfaces.len(),
            self.root_surfaces.len() + self.panel_surfaces.len(),
            self.root_surfaces.len() + self.panel_surfaces.len() + self.grid_buf.len(),
        ];
        for ((buffer, _), cursor) in &mut self.cuts {
            *cursor += starts[*buffer];
        }
        self.cuts.sort_unstable();
        roots.extend(self.root_surfaces);
        roots.extend(self.panel_surfaces);
        roots.extend(self.grid_buf);
        roots.extend(self.body);
        assign_op_orders(&mut roots)?;
        Ok(PickScene {
            inner: Arc::new(PickSceneInner {
                roots,
                cuts: self.cuts,
            }),
        })
    }

    fn current_owner(&self) -> Option<u32> {
        self.owner_stack.last().copied()
    }

    fn push_node_to_active(&mut self, node: PickNode) {
        if let Some(top) = self.group_stack.last_mut() {
            top.group.children.push(node);
        } else if self.in_grid {
            self.grid_buf.push(node);
        } else {
            self.body.push(node);
        }
    }

    fn push_leaf(&mut self, leaf: PickLeaf) {
        self.push_node_to_active(PickNode::Leaf(Box::new(leaf)));
    }

    fn push_group(&mut self, kind: OpenGroupKind, group: PickGroup) -> Result<()> {
        fit::reserve_growth(&mut self.group_stack, 1, "open pick groups")?;
        self.group_stack.push(OpenGroup { kind, group });
        Ok(())
    }

    fn pop_group(&mut self) -> Result<()> {
        if let Some(mut open) = self.group_stack.pop() {
            // Children have already closed. Finalize each group exactly once.
            open.group.finalize_bounds();
            if let OpenGroupKind::Viewport(transform) = open.kind {
                open.group.place(transform, 0)?;
            }
            let was_grid = matches!(open.kind, OpenGroupKind::Grid);
            if was_grid {
                self.in_grid = false;
                if !open.group.children.is_empty() {
                    self.grid_buf.push(PickNode::Group(open.group));
                }
            } else if !open.group.children.is_empty() {
                self.push_node_to_active(PickNode::Group(open.group));
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "emits compact PickLeaf records across all CanonicalMarkers geometry families"
    )]
    fn emit_scatter(&mut self, scatter: &CanonicalScatter, owners: Option<&[u32]>) {
        let fallback_owner = self.current_owner();
        let fill_a = scatter.color.get_alpha().clamp(0.0, 1.0);
        let outline = scatter.outline.and_then(|(c, w)| {
            let a = c.get_alpha().clamp(0.0, 1.0);
            let wv = w.value();
            (a > 0.0 && wv > 0.0).then_some((a, wv))
        });
        match &scatter.markers {
            CanonicalMarkers::Circles { points, radius } => {
                let r = radius.value();
                for (i, &p) in points.iter().enumerate() {
                    let owner = owners.and_then(|o| o.get(i).copied()).or(fallback_owner);
                    let pt = p.value();
                    let (cx, cy) = (pt.x, pt.y);
                    if fill_a > 0.0 && r > 0.0 {
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: KRect::new(cx - r, cy - r, cx + r, cy + r),
                            geom: PickLeafGeom::Circle {
                                cx,
                                cy,
                                r,
                                alpha: fill_a,
                            },
                        });
                    }
                    if let Some((sa, sw)) = outline {
                        let hw = sw * 0.5;
                        let out_r = r + hw;
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: KRect::new(cx - out_r, cy - out_r, cx + out_r, cy + out_r),
                            geom: PickLeafGeom::CircleStroke {
                                cx,
                                cy,
                                r,
                                half_w: hw,
                                alpha: sa,
                            },
                        });
                    }
                }
            }
            CanonicalMarkers::HollowCircles {
                points,
                centerline_radius,
                stroke_width,
                ..
            } => {
                let sw = stroke_width.value();
                if fill_a > 0.0 && sw > 0.0 {
                    let rc = centerline_radius.value();
                    let hw = sw * 0.5;
                    let out_r = rc + hw;
                    for (i, &p) in points.iter().enumerate() {
                        let owner = owners.and_then(|o| o.get(i).copied()).or(fallback_owner);
                        let pt = p.value();
                        let (cx, cy) = (pt.x, pt.y);
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: KRect::new(cx - out_r, cy - out_r, cx + out_r, cy + out_r),
                            geom: PickLeafGeom::CircleStroke {
                                cx,
                                cy,
                                r: rc,
                                half_w: hw,
                                alpha: fill_a,
                            },
                        });
                    }
                }
            }
            CanonicalMarkers::Polygons {
                points,
                shape,
                radius,
            } => {
                let offsets =
                    crate::render::coordinates::BuiltinPolygonOffsets::top_down(*shape, *radius);
                let stroke_pad =
                    outline.map(|(sa, sw)| (sa, sw, sw * POLYGON_MITER_LIMIT * 0.5 + 1.0));
                for (i, &center) in points.iter().enumerate() {
                    let owner = owners.and_then(|o| o.get(i).copied()).or(fallback_owner);
                    let bbox = builtin_polygon_bbox(center, offsets);
                    if fill_a > 0.0 {
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: bbox,
                            geom: PickLeafGeom::BuiltinPolygonFill {
                                center,
                                shape: *shape,
                                radius: *radius,
                                alpha: fill_a,
                            },
                        });
                    }
                    if let Some((sa, sw, pad)) = stroke_pad {
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: bbox.inflate(pad, pad),
                            geom: PickLeafGeom::BuiltinPolygonStroke {
                                center,
                                shape: *shape,
                                radius: *radius,
                                width: sw,
                                alpha: sa,
                            },
                        });
                    }
                }
            }
            CanonicalMarkers::HollowPolygons {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                let sw = stroke_width.value();
                if fill_a > 0.0 && sw > 0.0 {
                    let offsets = crate::render::coordinates::BuiltinPolygonOffsets::top_down(
                        *shape, *radius,
                    );
                    let pad = sw * POLYGON_MITER_LIMIT * 0.5 + 1.0;
                    for (i, &center) in points.iter().enumerate() {
                        let owner = owners.and_then(|o| o.get(i).copied()).or(fallback_owner);
                        let bbox = builtin_polygon_bbox(center, offsets);
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: bbox.inflate(pad, pad),
                            geom: PickLeafGeom::BuiltinPolygonStroke {
                                center,
                                shape: *shape,
                                radius: *radius,
                                width: sw,
                                alpha: fill_a,
                            },
                        });
                    }
                }
            }
            CanonicalMarkers::OpenStrokes {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                let sw = stroke_width.value();
                if fill_a > 0.0 && sw > 0.0 {
                    let offsets = crate::render::coordinates::BuiltinOpenStrokeOffsets::top_down(
                        *shape, *radius,
                    );
                    let hw = sw * 0.5;
                    for (i, &center) in points.iter().enumerate() {
                        let owner = owners.and_then(|o| o.get(i).copied()).or(fallback_owner);
                        let bbox = builtin_open_stroke_bbox(center, offsets, hw);
                        self.push_leaf(PickLeaf {
                            op_order: 0,
                            owner,
                            bounds: bbox,
                            geom: PickLeafGeom::BuiltinOpenStroke {
                                center,
                                shape: *shape,
                                radius: *radius,
                                width: sw,
                                alpha: fill_a,
                            },
                        });
                    }
                }
            }
        }
    }

    fn text_fill(&mut self, path: BezPath, alpha: f64) {
        if path.elements().is_empty() || alpha <= ALPHA_EPS {
            return;
        }
        let bounds = path.bounding_box();
        self.push_leaf(PickLeaf {
            op_order: 0,
            owner: self.current_owner(),
            bounds,
            geom: PickLeafGeom::PathFill {
                bez: Arc::new(path),
                closed: OnceLock::new(),
                rule: FillRule::NonZero,
                paint: Box::new(CompiledPaint::Solid(alpha)),
                object_bbox: bounds,
            },
        });
    }

    fn text_image(
        &mut self,
        image: &crate::render::primitives::CanonicalImage,
        rotation: kurbo::Affine,
    ) -> Result<()> {
        let rect = canonical_box_to_krect(image.viewport);
        let transform = rotation * kurbo::Affine::translate((rect.x0, rect.y0));
        let [xx, yx, xy, yy, dx, dy] = transform.as_coeffs();
        self.draw_inline_image(&CanonicalInlineImage {
            resource: crate::composition::AssetView::encoded(
                image.graphic.content.href(true)?.to_owned(),
            ),
            x: 0.,
            y: 0.,
            width: rect.width(),
            height: rect.height(),
            pixelated: false,
            transform: Some(Affine2D::matrix(xx, yx, xy, yy, dx, dy)?),
            deferred: None,
        })
    }

    fn text_clip(&mut self, clip: PickClipKind) -> Result<()> {
        self.push_group(
            OpenGroupKind::Clip,
            PickGroup {
                opacity: 1.0,
                blend: BlendMode::Normal,
                isolation: Isolation::Auto,
                clip: Some(clip),
                bounds: None,
                children: Vec::new(),
            },
        )
    }

    fn text_unit(
        &mut self,
        mask: Option<BezPath>,
        draw: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let Some(mask) = mask else { return draw(self) };
        if mask.is_empty() {
            return Ok(());
        }
        self.text_clip(PickClipKind::path(mask, FillRule::NonZero))?;
        let result = draw(self);
        self.pop_group()?;
        result
    }

    fn emit_planned_text(&mut self, canonical: &CanonicalPlannedText) -> Result<()> {
        let payload = &canonical.0;
        if payload.suppressed {
            return Ok(());
        }
        let Some(fonts) = canonical
            .retained_fonts()
            .or(self.fonts.as_ref())
            .map(Arc::clone)
        else {
            return Ok(());
        };
        if let Some(rect) = payload.clip {
            self.text_clip(PickClipKind::Rect(canonical_box_to_krect(rect)))?;
        }
        if let Some(frame) = &payload.frame {
            self.draw_vector_path(&frame.vector)?;
        }
        for (index, (line, geometry)) in payload.text.lines.iter().zip(&payload.lines).enumerate() {
            let strip = payload.travel_clip(index);
            let clipped = strip.is_some();
            if let Some(path) = strip {
                self.text_clip(PickClipKind::path(path, FillRule::NonZero))?;
            }
            // The canonical stream interleaves prose, mathematical fragments
            // and rules. All are owned by the same point/element, but can
            // have independent paint, size and visibility.
            let mut images = geometry.images.iter().peekable();
            let mut rules = geometry.rules.iter().peekable();
            for index in 0..=geometry.runs.len() {
                while let Some(image) = images.next_if(|i| i.before_run == index) {
                    self.text_unit(payload.unit_clip(image.unit), |scene| {
                        scene.text_image(image, payload.transform(image.unit))
                    })?;
                }
                while let Some(rule) = rules.next_if(|r| r.before_run == index) {
                    crate::operation::check()?;
                    let groups = rule.groups(payload);
                    if let Some(groups) = groups {
                        for &alpha in groups.open.iter().rev() {
                            self.begin_composite_group(
                                f64::from(alpha),
                                BlendMode::Normal,
                                Isolation::Auto,
                            )?;
                        }
                    }
                    self.text_unit(payload.unit_clip(rule.unit()), |scene| {
                        scene.text_fill(rule.path(payload), rule.paint.get_alpha());
                        Ok(())
                    })?;
                    if let Some(groups) = groups {
                        for _ in 0..groups.close {
                            self.end_composite_group()?;
                        }
                    }
                }
                let Some(geom_run) = geometry.runs.get(index) else {
                    break;
                };
                let run = geom_run.shaped(line);
                let alpha = run
                    .style
                    .as_ref()
                    .map_or(payload.text.style.paint, |s| s.paint)
                    .get_alpha();
                if alpha <= ALPHA_EPS {
                    continue;
                }
                let scale = geom_run.font_size / f64::from(run.units_per_em);
                let mut combined = BezPath::new();
                for (glyph, origin) in geom_run.glyph_slice(line).iter().zip(&geom_run.glyphs) {
                    crate::operation::check()?;
                    if glyph.design_ink.is_none() {
                        continue;
                    }
                    let Ok(path) = payload.glyph_path(geom_run.unit, &fonts, glyph, *origin, scale)
                    else {
                        continue;
                    };
                    for el in path.elements() {
                        combined.push(*el);
                    }
                }
                self.text_unit(payload.unit_clip(geom_run.unit), |scene| {
                    scene.text_fill(combined, alpha);
                    Ok(())
                })?;
            }
            if clipped {
                self.pop_group()?;
            }
        }
        if payload.clip.is_some() {
            self.pop_group()?;
        }
        Ok(())
    }
}

/// Painted vector contours used for label clearance and leader contacts.
/// Reuse picking's dash phasing, gap pen, joins and degenerate caps.
pub(crate) fn vector_contours(
    vp: &CanonicalVectorPath,
    mut visit: impl FnMut(BezPath) -> Result<()>,
) -> Result<()> {
    let mut leaves = Vec::new();
    push_canonical_vector_path(vp, None, &mut leaves);
    for leaf in leaves {
        crate::operation::check()?;
        match leaf.geom {
            PickLeafGeom::PathFill { bez, .. } => visit(close_for_fill(&bez))?,
            PickLeafGeom::PathStroke { bez, stroke, .. } => {
                if !stroke.dashes.is_empty() {
                    use crate::render::vector::{check_dash_capacity, dash_demand};
                    check_dash_capacity(dash_demand(bez.perimeter(1e-4), &stroke.dashes))?;
                }
                let expanded = ExpandedStroke::build(&bez, &stroke);
                visit(expanded.outline)?;
                for cap in expanded.zero_caps {
                    crate::operation::check()?;
                    visit(match cap {
                        ZeroCap::Disk { cx, cy, r } => {
                            kurbo::Circle::new((cx, cy), r).to_path(1. / 1024.)
                        }
                        ZeroCap::OrientedSquare {
                            cx,
                            cy,
                            tx,
                            ty,
                            half,
                        } => {
                            Affine::new([tx, ty, -ty, tx, cx, cy])
                                * KRect::new(-half, -half, half, half).to_path(0.)
                        }
                    })?;
                }
            }
            _ => unreachable!("vector path creates only fill and stroke leaves"),
        }
    }
    Ok(())
}
fn push_canonical_vector_path(
    vp: &CanonicalVectorPath,
    owner: Option<u32>,
    out: &mut Vec<PickLeaf>,
) {
    if vp.contour.native.is_empty() || (vp.fill.is_none() && vp.stroke.is_none()) {
        return;
    }
    let bez = vp.contour.printed().to_kurbo();
    if bez.elements().is_empty() {
        return;
    }
    let obj_bbox = bez.bounding_box();
    let bez = Arc::new(bez);
    if let Some(fill) = &vp.fill {
        let compiled = CompiledPaint::from_canonical(fill);
        if compiled.max_possible_alpha() > ALPHA_EPS {
            out.push(PickLeaf {
                op_order: 0,
                owner,
                bounds: obj_bbox,
                geom: PickLeafGeom::PathFill {
                    bez: Arc::clone(&bez),
                    closed: OnceLock::new(),
                    rule: vp.fill_rule,
                    paint: Box::new(compiled),
                    object_bbox: obj_bbox,
                },
            });
        }
    }
    if let Some(st) = &vp.stroke {
        push_canonical_stroke(&bez, obj_bbox, st, owner, out);
    }
}

fn push_canonical_stroke(
    bez: &Arc<BezPath>,
    obj_bbox: KRect,
    st: &CanonicalSvgStroke,
    owner: Option<u32>,
    out: &mut Vec<PickLeaf>,
) {
    if st.width <= 0.0 || !st.width.is_finite() {
        return;
    }
    let pad = stroke_conservative_pad(st.width, st.cap, st.join, st.miter_limit);
    let stroke_bounds = obj_bbox.inflate(pad, pad);
    // Exact parity with `SvgSerializer::format_vector_path_svg`:
    // (1) optional gap stroke with `LineCap::Butt` and rotated dash cycle,
    // (2) primary dash/solid stroke.
    if let (Some(arr), Some(gp)) = (&st.dasharray, &st.gap_paint) {
        let gap_paint = CompiledPaint::from_canonical(gp);
        if gap_paint.max_possible_alpha() > ALPHA_EPS {
            let (dashes, dashoffset) = compute_gap_dash(arr, st.dashoffset).unwrap_or_default();
            out.push(PickLeaf {
                op_order: 0,
                owner,
                bounds: stroke_bounds,
                geom: PickLeafGeom::PathStroke {
                    bez: Arc::clone(bez),
                    stroke: Box::new(CompiledStroke {
                        width: st.width,
                        dashes,
                        dashoffset,
                        cap: LineCap::Butt,
                        join: st.join,
                        miter_limit: st.miter_limit,
                    }),
                    paint: Box::new(gap_paint),
                    object_bbox: obj_bbox,
                    expanded: OnceLock::new(),
                },
            });
        }
    }
    let main_paint = CompiledPaint::from_canonical(&st.paint);
    if main_paint.max_possible_alpha() > ALPHA_EPS {
        let dashes = st
            .dasharray
            .as_deref()
            .map(|array| {
                if st.cap == LineCap::Butt {
                    crate::render::vector::butt_dashes(array)
                } else {
                    parse_svg_dasharray(array)
                }
            })
            .unwrap_or_default();
        out.push(PickLeaf {
            op_order: 0,
            owner,
            bounds: stroke_bounds,
            geom: PickLeafGeom::PathStroke {
                bez: Arc::clone(bez),
                stroke: Box::new(CompiledStroke {
                    width: st.width,
                    dashes,
                    dashoffset: st.dashoffset,
                    cap: st.cap,
                    join: st.join,
                    miter_limit: st.miter_limit,
                }),
                paint: Box::new(main_paint),
                object_bbox: obj_bbox,
                expanded: OnceLock::new(),
            },
        });
    }
}

fn stroke_conservative_pad(width: f64, cap: LineCap, join: LineJoin, miter_limit: f64) -> f64 {
    let half = width * 0.5;
    let join_mul = match join {
        LineJoin::Miter => miter_limit.max(1.0),
        LineJoin::Round | LineJoin::Bevel => 1.0,
    };
    let cap_mul = match cap {
        LineCap::Square => std::f64::consts::SQRT_2,
        LineCap::Round | LineCap::Butt => 1.0,
    };
    half * join_mul.max(cap_mul) + 1e-3
}

fn assign_op_orders(nodes: &mut [PickNode]) -> Result<()> {
    let mut next = 0;
    let mut siblings = nodes.iter_mut();
    let mut parents = Vec::new();
    loop {
        let Some(node) = siblings.next() else {
            let Some(saved) = parents.pop() else {
                return Ok(());
            };
            siblings = saved;
            continue;
        };
        crate::operation::check()?;
        match node {
            PickNode::Leaf(l) => {
                l.op_order = next;
                next += 1;
            }
            PickNode::Group(g) => {
                if !siblings.as_slice().is_empty() {
                    fit::reserve_growth(&mut parents, 1, "pick order")?;
                    parents.push(siblings);
                }
                siblings = g.children.iter_mut();
            }
        }
    }
}

impl Backend for PickSceneBuilder {
    fn begin(&mut self, width: f64, height: f64) -> Result<()> {
        self.width = width;
        self.height = height;
        Ok(())
    }

    fn end(&mut self) -> Result<()> {
        Ok(())
    }

    fn begin_pick_owner(&mut self, owner: u32) {
        self.owner_stack.push(owner);
    }

    fn end_pick_owner(&mut self) {
        let _ = self.owner_stack.pop();
    }

    fn begin_native_view(&mut self, view: crate::composition::NativeViewport) -> Result<()> {
        let (sx, sy) = view.scale();
        let (dx, dy) = view.translation();
        let transform = kurbo::Affine::new([sx, 0., 0., sy, dx, dy]);
        self.push_group(
            OpenGroupKind::Viewport(transform),
            PickGroup {
                opacity: 1.,
                blend: BlendMode::Normal,
                isolation: Isolation::Auto,
                clip: None,
                bounds: None,
                children: Vec::new(),
            },
        )
    }

    fn begin_layer(&mut self, name: &str) -> Result<()> {
        self.begin_layer_with_role(name, LayerRole::Generic)
    }

    fn begin_layer_with_role(&mut self, _name: &str, role: LayerRole) -> Result<()> {
        let kind = if role == LayerRole::Grid && self.group_stack.is_empty() {
            self.in_grid = true;
            OpenGroupKind::Grid
        } else {
            OpenGroupKind::Layer
        };
        self.push_group(
            kind,
            PickGroup {
                opacity: 1.0,
                blend: BlendMode::Normal,
                isolation: Isolation::Auto,
                clip: None,
                bounds: None,
                children: Vec::new(),
            },
        )
    }

    fn end_layer(&mut self) -> Result<()> {
        self.pop_group()
    }

    fn begin_canonical_clip(&mut self, region: CanonicalBox) -> Result<()> {
        self.push_group(
            OpenGroupKind::Clip,
            PickGroup {
                opacity: 1.0,
                blend: BlendMode::Normal,
                isolation: Isolation::Auto,
                clip: Some(PickClipKind::Rect(canonical_box_to_krect(region))),
                bounds: None,
                children: Vec::new(),
            },
        )
    }

    fn begin_clip(&mut self, region: PixelRect) -> Result<()> {
        let validated = crate::render::backend::validate_clip_region(region)?;
        let cb = CanonicalBox::from_bottom_up(validated, self.height)?;
        self.begin_canonical_clip(cb)
    }

    fn begin_path_clip(
        &mut self,
        contour: &crate::render::vector::FrozenPath,
        fill_rule: FillRule,
    ) -> Result<()> {
        let bez = contour.printed().to_kurbo();
        self.push_group(
            OpenGroupKind::Clip,
            PickGroup {
                opacity: 1.0,
                blend: BlendMode::Normal,
                isolation: Isolation::Auto,
                clip: Some(PickClipKind::path(bez, fill_rule)),
                bounds: None,
                children: Vec::new(),
            },
        )
    }

    fn end_clip(&mut self) -> Result<()> {
        self.pop_group()
    }

    fn begin_composite_group(
        &mut self,
        opacity: f64,
        blend: BlendMode,
        isolation: Isolation,
    ) -> Result<()> {
        self.push_group(
            OpenGroupKind::Composite,
            PickGroup {
                opacity: opacity.clamp(0.0, 1.0),
                blend,
                isolation,
                clip: None,
                bounds: None,
                children: Vec::new(),
            },
        )
    }

    fn end_composite_group(&mut self) -> Result<()> {
        self.pop_group()
    }

    fn draw_surface(&mut self, bounds: PixelRect, paint: Color, role: SurfaceRole) -> Result<()> {
        let validated = crate::render::backend::validate_surface_bounds(bounds)?;
        let cb = CanonicalBox::from_bottom_up(validated, self.height)?;
        self.draw_canonical_surface(cb, paint, role)
    }

    fn draw_canonical_surface(
        &mut self,
        bounds: CanonicalBox,
        paint: Color,
        role: SurfaceRole,
    ) -> Result<()> {
        let a = paint.get_alpha().clamp(0.0, 1.0);
        if a <= ALPHA_EPS {
            return Ok(());
        }
        let rect = canonical_box_to_krect(bounds);
        let node = PickNode::Leaf(Box::new(PickLeaf {
            op_order: 0,
            owner: None,
            bounds: rect,
            geom: PickLeafGeom::RectFill {
                rect,
                paint: Box::new(CompiledPaint::Solid(a)),
            },
        }));
        match role {
            SurfaceRole::CanvasRoot => self.root_surfaces.push(node),
            SurfaceRole::PlotPanel => self.panel_surfaces.push(node),
            SurfaceRole::InlinePanel => self.push_node_to_active(node),
        }
        Ok(())
    }

    fn draw_canonical_scatter(&mut self, scatter: &CanonicalScatter) -> Result<()> {
        self.emit_scatter(scatter, None);
        Ok(())
    }

    fn draw_canonical_scatter_with_pick_owners(
        &mut self,
        scatter: &CanonicalScatter,
        owners: &[u32],
    ) -> Result<()> {
        self.emit_scatter(scatter, Some(owners));
        Ok(())
    }

    fn draw_scatter(&mut self, points: &[Point2D], style: &PointStyle) -> Result<()> {
        if points.is_empty() {
            return Ok(());
        }
        let scatter = CanonicalScatter::new(points, style, self.height, None)?;
        self.emit_scatter(&scatter, None);
        Ok(())
    }

    fn draw_canonical_line(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalLineStyle,
    ) -> Result<()> {
        let a = style.color.get_alpha().clamp(0.0, 1.0);
        let w = style.width.value();
        if points.len() < 2 || a <= ALPHA_EPS || w <= 0.0 {
            return Ok(());
        }
        let mut bez = BezPath::new();
        bez.move_to(Point::new(points[0].x.value(), points[0].y.value()));
        for p in &points[1..] {
            bez.line_to(Point::new(p.x.value(), p.y.value()));
        }
        let obj_bbox = bez.bounding_box();
        let (dashes, dashoffset) = style
            .dash()
            .map(|(array, offset)| (parse_svg_dasharray(&array), offset))
            .unwrap_or_default();
        let pad = stroke_conservative_pad(w, LineCap::Round, LineJoin::Round, 4.0);
        let owner = self.current_owner();
        self.push_leaf(PickLeaf {
            op_order: 0,
            owner,
            bounds: obj_bbox.inflate(pad, pad),
            geom: PickLeafGeom::PathStroke {
                bez: Arc::new(bez),
                stroke: Box::new(CompiledStroke {
                    width: w,
                    dashes,
                    dashoffset,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    miter_limit: 4.0,
                }),
                paint: Box::new(CompiledPaint::Solid(a)),
                object_bbox: obj_bbox,
                expanded: OnceLock::new(),
            },
        });
        Ok(())
    }

    fn draw_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<()> {
        if points.len() < 2 {
            return Ok(());
        }
        let pts = crate::render::primitives::path(points, PathKind::Line, self.height, None)?;
        self.draw_canonical_line(&pts, &CanonicalLineStyle::new(style)?)
    }

    fn draw_canonical_polygon(
        &mut self,
        points: &[CanonicalPoint],
        style: &CanonicalFillStyle,
    ) -> Result<()> {
        if points.len() < 3 {
            return Ok(());
        }
        let mut bez = BezPath::new();
        bez.move_to(Point::new(points[0].x.value(), points[0].y.value()));
        for p in &points[1..] {
            bez.line_to(Point::new(p.x.value(), p.y.value()));
        }
        bez.close_path();
        let bbox = bez.bounding_box();
        let bez = Arc::new(bez);
        let owner = self.current_owner();
        let fill_paint = if style.hatch.is_some() {
            let compiled = CompiledPaint::from_canonical(&style.canonical_fill_paint());
            (compiled.max_possible_alpha() > ALPHA_EPS).then_some(compiled)
        } else {
            let fa = style.color.get_alpha().clamp(0.0, 1.0);
            (fa > ALPHA_EPS).then_some(CompiledPaint::Solid(fa))
        };
        if let Some(paint) = fill_paint {
            self.push_leaf(PickLeaf {
                op_order: 0,
                owner,
                bounds: bbox,
                geom: PickLeafGeom::PathFill {
                    bez: Arc::clone(&bez),
                    closed: OnceLock::new(),
                    rule: FillRule::NonZero,
                    paint: Box::new(paint),
                    object_bbox: bbox,
                },
            });
        }
        let sa = style.stroke.get_alpha().clamp(0.0, 1.0);
        let sw = style.stroke_width.value();
        if sa > ALPHA_EPS && sw > 0.0 {
            if style.stroke_inside {
                if let Some(geometry) =
                    crate::render::primitives::inner_stroke_geometry(points, style.stroke_width)?
                {
                    let path = geometry.path()?;
                    let bez = path.to_kurbo();
                    let bounds = bez.bounding_box();
                    let rule = if geometry.inner.is_some() {
                        FillRule::EvenOdd
                    } else {
                        FillRule::NonZero
                    };
                    self.push_leaf(PickLeaf {
                        op_order: 0,
                        owner,
                        bounds,
                        geom: PickLeafGeom::PathFill {
                            bez: Arc::new(bez),
                            closed: OnceLock::new(),
                            rule,
                            paint: Box::new(CompiledPaint::Solid(sa)),
                            object_bbox: bounds,
                        },
                    });
                }
            } else {
                let pad = stroke_conservative_pad(
                    sw,
                    LineCap::Butt,
                    LineJoin::Miter,
                    POLYGON_MITER_LIMIT,
                );
                self.push_leaf(PickLeaf {
                    op_order: 0,
                    owner,
                    bounds: bbox.inflate(pad, pad),
                    geom: PickLeafGeom::PathStroke {
                        bez,
                        stroke: Box::new(CompiledStroke {
                            width: sw,
                            dashes: Vec::new(),
                            dashoffset: 0.0,
                            cap: LineCap::Butt,
                            join: LineJoin::Miter,
                            miter_limit: POLYGON_MITER_LIMIT,
                        }),
                        paint: Box::new(CompiledPaint::Solid(sa)),
                        object_bbox: bbox,
                        expanded: OnceLock::new(),
                    },
                });
            }
        }
        Ok(())
    }

    fn draw_polygon(&mut self, points: &[Point2D], style: &FillStyle) -> Result<()> {
        if points.len() < 3 {
            return Ok(());
        }
        let pts = crate::render::primitives::path(points, PathKind::Polygon, self.height, None)?;
        self.draw_canonical_polygon(&pts, &CanonicalFillStyle::new(style)?)
    }

    fn draw_canonical_gradient(&mut self, gradient: &CanonicalGradientFill) -> Result<()> {
        let rect = canonical_box_to_krect(gradient.bounds);
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return Ok(());
        }
        let stops: Vec<(f64, f64)> = gradient
            .stops
            .iter()
            .map(|s| (s.offset.value(), s.color.get_alpha()))
            .collect();
        if stops.iter().all(|&(_, alpha)| alpha <= ALPHA_EPS) {
            return Ok(());
        }
        let owner = self.current_owner();
        self.push_leaf(PickLeaf {
            op_order: 0,
            owner,
            bounds: rect,
            geom: PickLeafGeom::RectFill {
                rect,
                paint: Box::new(CompiledPaint::Linear {
                    x1: gradient.start.x.value(),
                    y1: gradient.start.y.value(),
                    x2: gradient.end.x.value(),
                    y2: gradient.end.y.value(),
                    user_space: true,
                    spread: SpreadMode::Pad,
                    stops,
                    inv_transform: None,
                }),
            },
        });
        Ok(())
    }

    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: Point2D,
        end: Point2D,
        stops: &[GradientStop],
    ) -> Result<()> {
        let g = CanonicalGradientFill::new(bounds, start, end, stops, self.height, None)?;
        self.draw_canonical_gradient(&g)
    }

    fn draw_canonical_rounded_rect(&mut self, rounded: CanonicalRoundedBox) -> Result<()> {
        let rect = canonical_box_to_krect(rounded.bounds);
        let r = rounded
            .radius
            .value()
            .min(rect.width() * 0.5)
            .min(rect.height() * 0.5)
            .max(0.0);
        let owner = self.current_owner();
        let fa = rounded.color.get_alpha().clamp(0.0, 1.0);
        let sa = rounded.stroke.get_alpha().clamp(0.0, 1.0);
        let sw = rounded.stroke_width.value();
        let bez = Arc::new(kurbo::RoundedRect::from_rect(rect, r).to_path(ROUNDED_RECT_TOL));
        if fa > ALPHA_EPS {
            if r <= 0.0 {
                self.push_leaf(PickLeaf {
                    op_order: 0,
                    owner,
                    bounds: rect,
                    geom: PickLeafGeom::RectFill {
                        rect,
                        paint: Box::new(CompiledPaint::Solid(fa)),
                    },
                });
            } else {
                self.push_leaf(PickLeaf {
                    op_order: 0,
                    owner,
                    bounds: rect,
                    geom: PickLeafGeom::PathFill {
                        bez: Arc::clone(&bez),
                        closed: OnceLock::new(),
                        rule: FillRule::NonZero,
                        paint: Box::new(CompiledPaint::Solid(fa)),
                        object_bbox: rect,
                    },
                });
            }
        }
        if sa > ALPHA_EPS && sw > 0.0 {
            let pad = stroke_conservative_pad(sw, LineCap::Butt, LineJoin::Miter, 4.0);
            self.push_leaf(PickLeaf {
                op_order: 0,
                owner,
                bounds: rect.inflate(pad, pad),
                geom: PickLeafGeom::PathStroke {
                    bez,
                    stroke: Box::new(CompiledStroke {
                        width: sw,
                        dashes: Vec::new(),
                        dashoffset: 0.0,
                        cap: LineCap::Butt,
                        join: LineJoin::Miter,
                        miter_limit: 4.0,
                    }),
                    paint: Box::new(CompiledPaint::Solid(sa)),
                    object_bbox: rect,
                    expanded: OnceLock::new(),
                },
            });
        }
        Ok(())
    }

    fn draw_rounded_rect(
        &mut self,
        rect_x: f64,
        rect_y: f64,
        rect_w: f64,
        rect_h: f64,
        radius: f64,
        style: &FillStyle,
    ) -> Result<()> {
        let rb =
            crate::render::backend::validate_rounded_rect(rect_x, rect_y, rect_w, rect_h, radius)?;
        self.draw_canonical_rounded_rect(CanonicalRoundedBox::from_bottom_up(
            rb,
            style,
            self.height,
        )?)
    }

    fn draw_canonical_text(&mut self, text: &CanonicalPlannedText) -> Result<()> {
        self.emit_planned_text(text)
    }

    fn draw_planned_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
    ) -> Result<()> {
        let canonical = CanonicalPlannedText::new(placement, plan, self.height, None)?;
        self.emit_planned_text(&canonical)
    }

    fn draw_frozen_text(
        &mut self,
        placement: PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
        fonts: &Arc<FrozenFontRegistry>,
    ) -> Result<()> {
        let canonical = CanonicalPlannedText::new_with_fonts(
            placement,
            plan,
            self.height,
            None,
            Some(Arc::clone(fonts)),
        )?;
        self.emit_planned_text(&canonical)
    }

    fn draw_text(&mut self, _position: Point2D, _text: &str, _style: &TextStyle) -> Result<()> {
        Ok(())
    }

    fn draw_canonical_bracket(&mut self, bracket: &CanonicalPlannedBracket) -> Result<()> {
        let a = bracket.color.get_alpha().clamp(0.0, 1.0);
        let w = bracket.width.value();
        if a > ALPHA_EPS && w > 0.0 {
            let [s, e, t1, t2] = bracket.points;
            let mut bez = BezPath::new();
            bez.move_to(Point::new(t1.x.value(), t1.y.value()));
            bez.line_to(Point::new(s.x.value(), s.y.value()));
            bez.line_to(Point::new(e.x.value(), e.y.value()));
            bez.line_to(Point::new(t2.x.value(), t2.y.value()));
            let bbox = bez.bounding_box();
            let pad = stroke_conservative_pad(w, LineCap::Butt, LineJoin::Miter, 4.0);
            let owner = self.current_owner();
            self.push_leaf(PickLeaf {
                op_order: 0,
                owner,
                bounds: bbox.inflate(pad, pad),
                geom: PickLeafGeom::PathStroke {
                    bez: Arc::new(bez),
                    stroke: Box::new(CompiledStroke {
                        width: w,
                        dashes: Vec::new(),
                        dashoffset: 0.0,
                        cap: LineCap::Butt,
                        join: LineJoin::Miter,
                        miter_limit: 4.0,
                    }),
                    paint: Box::new(CompiledPaint::Solid(a)),
                    object_bbox: bbox,
                    expanded: OnceLock::new(),
                },
            });
        }
        self.emit_planned_text(&bracket.text)
    }

    fn draw_planned_bracket(&mut self, call: PlannedSignificanceCall<'_>) -> Result<()> {
        let c = CanonicalPlannedBracket::new(call, self.height, None)?;
        self.draw_canonical_bracket(&c)
    }

    fn draw_bracket(
        &mut self,
        _bracket: &SignificanceBracket,
        _style: &BracketStyle,
    ) -> Result<()> {
        Ok(())
    }

    fn draw_vector_path(&mut self, path: &CanonicalVectorPath) -> Result<()> {
        let owner = self.current_owner();
        let mut leaves = Vec::new();
        push_canonical_vector_path(path, owner, &mut leaves);
        for leaf in leaves {
            self.push_leaf(leaf);
        }
        Ok(())
    }

    fn draw_inline_image(&mut self, image: &CanonicalInlineImage) -> Result<()> {
        if image.width <= 0.0 || image.height <= 0.0 {
            return Ok(());
        }
        let owner = self.current_owner();
        let (bounds, inv_transform) = if let Some(tf) = image.transform {
            let Some(inv) = tf.inverse() else {
                return Ok(());
            };
            let corners = [
                tf.apply((0.0, 0.0)),
                tf.apply((image.width, 0.0)),
                tf.apply((0.0, image.height)),
                tf.apply((image.width, image.height)),
            ];
            let x0 = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
            let y0 = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
            let x1 = corners
                .iter()
                .map(|c| c.0)
                .fold(f64::NEG_INFINITY, f64::max);
            let y1 = corners
                .iter()
                .map(|c| c.1)
                .fold(f64::NEG_INFINITY, f64::max);
            (KRect::new(x0, y0, x1, y1), Some(inv))
        } else {
            (
                KRect::new(
                    image.x,
                    image.y,
                    image.x + image.width,
                    image.y + image.height,
                ),
                None,
            )
        };
        let source = if let Some(field) = &image.deferred {
            PickImageSource::Field(Arc::clone(field))
        } else {
            PickImageSource::DataUri {
                uri: image.resource.preserved.to_string(),
                pixelated: image.pixelated,
                decoded: Box::new(OnceLock::new()),
            }
        };
        self.push_leaf(PickLeaf {
            op_order: 0,
            owner,
            bounds,
            geom: PickLeafGeom::Image {
                x: image.x,
                y: image.y,
                w: image.width,
                h: image.height,
                inv_transform,
                source,
            },
        });
        Ok(())
    }

    fn draw_fixed_content(&mut self, content: &PlacedContent) -> Result<()> {
        if content.is_empty() {
            return Ok(());
        }
        let frame = rect_to_krect(content.frame);
        let object = rect_to_krect(content.object);
        let Some(bounds) = krect_intersect(frame, object) else {
            return Ok(());
        };
        let owner = self.current_owner();
        self.push_leaf(PickLeaf {
            op_order: 0,
            owner,
            bounds,
            geom: PickLeafGeom::ForeignFixed {
                frame,
                object,
                placed: Box::new(content.clone()),
                decoded: Box::new(OnceLock::new()),
            },
        });
        Ok(())
    }

    fn draw_fixed_content_math(&mut self, content: &PlacedContent) -> Result<()> {
        let content = content.shifted_y(self.height)?;
        self.draw_fixed_content(&content)
    }
    fn draw_legend_ops_math(
        &mut self,
        ops: &[crate::orchestrator::elements_draw::DrawOp],
    ) -> Result<()> {
        let shifted =
            crate::orchestrator::elements_draw::translate_legend_draw_ops(ops, 0.0, self.height)?;
        crate::orchestrator::elements_draw::replay_draw_ops(&shifted, self)
    }
}

fn canonical_box_to_krect(b: CanonicalBox) -> KRect {
    let x0 = b.x.value();
    let y0 = b.y.value();
    KRect::new(x0, y0, x0 + b.width.value(), y0 + b.height.value())
}

fn rect_to_krect(r: Rect) -> KRect {
    KRect::new(
        r.left(),
        r.top(),
        r.left() + r.width(),
        r.top() + r.height(),
    )
}

fn krect_to_rect(r: KRect) -> Option<Rect> {
    let w = r.width();
    let h = r.height();
    if !r.x0.is_finite() || !r.y0.is_finite() || !w.is_finite() || !h.is_finite() {
        return None;
    }
    if w <= 0.0 && h <= 0.0 {
        return None;
    }
    Rect::new(r.x0, r.y0, w.max(0.0), h.max(0.0)).ok()
}

fn rect_contains(r: KRect, pt: Point) -> bool {
    pt.x >= r.x0 && pt.x <= r.x1 && pt.y >= r.y0 && pt.y <= r.y1
}

fn krect_intersect(a: KRect, b: KRect) -> Option<KRect> {
    let x0 = a.x0.max(b.x0);
    let y0 = a.y0.max(b.y0);
    let x1 = a.x1.min(b.x1);
    let y1 = a.y1.min(b.y1);
    (x0 <= x1 && y0 <= y1).then_some(KRect::new(x0, y0, x1, y1))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use crate::coordinates::{AxisRef, DataClip, Transform2D};
    use crate::data::SourceRows;
    use crate::elements::{
        CustomElementCallback, CustomElementScope, Element, ElementEdit, ElementQuery, ElementRole,
        ImageSampling, InterpolationStage, Layer, LayerSlot, Path2D, PixelData,
    };
    use crate::output::{Format, PixelOptions};
    use crate::scales::{
        ColorDomain, ColorExtremes, ColorSpace, ColorStop as ScaleColorStop, ContinuousColorScale,
        SequentialGradient,
    };
    use crate::style::{
        BlendMode, ColorStop, FillRule, Isolation, LineCap, LineJoin, LinePattern, OpaqueColor,
        Paint, PathEffect, Stroke,
    };
    use crate::{Color, Drawing, NumericValues, Plot};

    #[test]
    fn png_picking_samples_source_alpha_without_half_pixel_shift() {
        use super::{sample_png_alpha, PngSamples};

        // 3×2 source shown at 30×20 CSS px: only the top-left pixel is transparent.
        let png = PngSamples {
            width: 3,
            height: 2,
            rgba: vec![
                [0, 0, 0, 0],
                [0, 0, 0, u16::MAX],
                [0, 0, 0, u16::MAX],
                [0, 0, 0, u16::MAX],
                [0, 0, 0, u16::MAX],
                [0, 0, 0, u16::MAX],
            ],
        };
        let expect = |lx: f64, ly: f64, nearest: bool, expected: f64| {
            let actual = sample_png_alpha(&png, lx, ly, 30.0, 20.0, nearest);
            assert!(
                (actual - expected).abs() < 1e-12,
                "({lx}, {ly}, nearest={nearest}): expected {expected}, got {actual}"
            );
        };
        // Nearest neighbor: just inside the opaque right column / bottom row.
        expect(11.0, 5.0, true, 1.0);
        expect(5.0, 11.0, true, 1.0);
        expect(5.0, 5.0, true, 0.0);
        // Smooth: far side of the same opaque spans; the shifted sample mixed in
        // the transparent top-left pixel and produced 0.75 instead of 1.0.
        expect(17.5, 5.0, false, 1.0);
        expect(5.0, 17.5, false, 1.0);
        expect(5.0, 5.0, false, 0.0);
    }

    fn pixel_rgba(out: &crate::Output, x: usize, y: usize) -> (u8, u8, u8, u8) {
        let buf = out
            .pixels_with_options(PixelOptions::default().transparent(true))
            .expect("pixels");
        let off = (y * buf.width() as usize + x) * 4;
        let b = buf.as_bytes();
        (b[off], b[off + 1], b[off + 2], b[off + 3])
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "covers dash gaps, gap_paint, caps, joins, miter limit, and zero-length dashes"
    )]
    fn stroke_dashes_gap_paint_caps_joins_and_zero_length_dots() {
        // 1. Dash gap transparency (round-2 counterexample).
        let dashed = Element::segment(10.0, 20.0, 100.0, 20.0)
            .expect("seg")
            .stroke(
                Stroke::new(Color::rgb(255, 0, 0), 4.0)
                    .expect("st")
                    .pattern(LinePattern::dashes([10.0, 10.0], 0.0).expect("dp"))
                    .cap(LineCap::Butt),
            )
            .transform(Transform2D::figure_px());
        let d = Drawing::new()
            .size(120, 80)
            .add(Layer::new([dashed]).clip(DataClip::Visible).expect("clip"))
            .expect("add");
        let frame = d.render_for_picking().expect("pick");
        assert_eq!(pixel_rgba(frame.output(), 15, 20), (255, 0, 0, 255));
        assert_eq!(pixel_rgba(frame.output(), 25, 20).3, 0);
        assert_eq!(frame.hit_test((15.0, 20.0)).expect("h1").len(), 1);
        assert!(frame.hit_test((25.0, 20.0)).expect("h2").is_empty());

        // Byte-identical SVG between render() and render_for_picking().output().
        let plain_svg = d
            .render()
            .expect("plain")
            .encode(Format::svg())
            .expect("s1");
        let pick_svg = frame.output().encode(Format::svg()).expect("s2");
        assert_eq!(&*plain_svg, &*pick_svg);

        // 2. Opaque gap_paint hits at gap and occludes behind; translucent gap_paint exposes behind!
        let bg = Element::rect(0.0, 0.0, 120.0, 80.0)
            .expect("r")
            .fill(Paint::solid(Color::rgb(0, 200, 0)))
            .no_stroke()
            .transform(Transform2D::figure_px());
        let make_gap = |gap_alpha: f64| {
            let pat = LinePattern::dashes([10.0, 10.0], 0.0)
                .expect("dp")
                .gap_paint(Paint::solid(
                    Color::rgb(0, 0, 255).alpha(gap_alpha).expect("a"),
                ));
            let seg = Element::segment(10.0, 20.0, 100.0, 20.0)
                .expect("seg")
                .stroke(
                    Stroke::new(Color::rgb(255, 0, 0), 6.0)
                        .expect("st")
                        .pattern(pat)
                        .cap(LineCap::Butt),
                )
                .transform(Transform2D::figure_px());
            Drawing::new()
                .size(120, 80)
                .add(
                    Layer::new([bg.clone()])
                        .clip(DataClip::Visible)
                        .expect("clip"),
                )
                .expect("bg")
                .add(Layer::new([seg]).clip(DataClip::Visible).expect("clip"))
                .expect("fg")
                .render_for_picking()
                .expect("pick")
        };
        let f_opaque_gap = make_gap(1.0);
        assert_eq!(
            f_opaque_gap
                .hit_test((25.0, 20.0))
                .expect("og")
                .iter()
                .filter_map(crate::elements::Hit::layer_slot)
                .collect::<Vec<_>>(),
            vec![LayerSlot::Added(1)]
        );
        let f_half_gap = make_gap(0.5);
        assert_eq!(
            f_half_gap
                .hit_test((25.0, 20.0))
                .expect("hg")
                .iter()
                .filter_map(crate::elements::Hit::layer_slot)
                .collect::<Vec<_>>(),
            vec![LayerSlot::Added(1), LayerSlot::Added(0)]
        );
        let f_zero_gap = make_gap(0.0);
        assert_eq!(
            f_zero_gap
                .hit_test((25.0, 20.0))
                .expect("zg")
                .iter()
                .filter_map(crate::elements::Hit::layer_slot)
                .collect::<Vec<_>>(),
            vec![LayerSlot::Added(0)]
        );

        // 3. Caps: Butt vs Round vs Square at endpoint (60, 40) with width 10 (half = 5).
        let cap_frame = |cap| {
            let e = Element::segment(20.0, 40.0, 60.0, 40.0)
                .expect("seg")
                .stroke(
                    Stroke::new(Color::rgb(10, 10, 10), 10.0)
                        .expect("s")
                        .cap(cap),
                )
                .transform(Transform2D::figure_px());
            Drawing::new()
                .size(100, 80)
                .add(Layer::new([e]).clip(DataClip::Visible).expect("clip"))
                .expect("add")
                .render_for_picking()
                .expect("pick")
        };
        let butt = cap_frame(LineCap::Butt);
        let ink = butt.elements()[0].ink_bounds().expect("butt stroke");
        assert_eq!((ink.left(), ink.width(), ink.height()), (20., 40., 10.));
        assert!(butt.hit_test((62.0, 40.0)).expect("b").is_empty());
        assert_eq!(
            cap_frame(LineCap::Round)
                .hit_test((64.0, 40.0))
                .expect("rc")
                .len(),
            1
        );
        assert!(cap_frame(LineCap::Round)
            .hit_test((64.0, 44.0))
            .expect("rcorner")
            .is_empty());
        assert_eq!(
            cap_frame(LineCap::Square)
                .hit_test((64.0, 44.0))
                .expect("scorner")
                .len(),
            1
        );

        // 4. Joins: Miter vs Bevel vs miter_limit on 90-degree corner at (50, 50), width 12.
        let join_frame = |join, limit| {
            let p =
                Path2D::from_points([(20.0, 50.0), (50.0, 50.0), (50.0, 20.0)], false).expect("p");
            let e = Element::path(p)
                .no_fill()
                .stroke(
                    Stroke::new(Color::rgb(10, 10, 10), 12.0)
                        .expect("s")
                        .join(join)
                        .miter_limit(limit)
                        .expect("ml"),
                )
                .transform(Transform2D::figure_px());
            Drawing::new()
                .size(100, 100)
                .add(Layer::new([e]).clip(DataClip::Visible).expect("clip"))
                .expect("add")
                .render_for_picking()
                .expect("pick")
        };
        assert_eq!(
            join_frame(LineJoin::Miter, 4.0)
                .hit_test((55.0, 55.0))
                .expect("m")
                .len(),
            1
        );
        assert!(join_frame(LineJoin::Bevel, 4.0)
            .hit_test((55.0, 55.0))
            .expect("bv")
            .is_empty());
        assert!(join_frame(LineJoin::Miter, 1.1)
            .hit_test((55.0, 55.0))
            .expect("ml")
            .is_empty());

        // A zero-on at the start of the next cycle needs actual
        // remaining travel. A phase inside the space shifts every dot.
        for shift in [0_u16, 4] {
            let phase = f64::from(shift);
            let dot_seg = Element::segment(20.0, 40.0, 68.0 - phase, 40.0)
                .expect("seg")
                .stroke(
                    Stroke::new(Color::rgb(0, 0, 0), 6.0)
                        .expect("s")
                        .pattern(LinePattern::dashes([0.0, 16.0], phase).expect("dp"))
                        .cap(LineCap::Round),
                )
                .transform(Transform2D::figure_px());
            let df = Drawing::new()
                .size(100, 80)
                .add(Layer::new([dot_seg]).clip(DataClip::Visible).expect("clip"))
                .expect("add")
                .render_for_picking()
                .expect("pick");
            for (x, expected) in [
                (20, shift == 0),
                (28 - shift, false),
                (36 - shift, true),
                (68 - shift, false),
            ] {
                assert_eq!(pixel_rgba(df.output(), usize::from(x), 40).3 > 0, expected);
                assert_eq!(
                    !df.hit_test((f64::from(x), 40.)).expect("dot").is_empty(),
                    expected
                );
            }
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "covers W3C occlusion, isolated opacity, Multiply blend, donut/open fill, and glyph holes"
    )]
    fn w3c_compositing_occlusion_groups_blends_holes_and_glyphs() {
        // 1. Opaque [1], translucent [1, 0], transparent [0].
        let rect_layer = |c: Color, name: &str| {
            Layer::new([Element::rect(20.0, 20.0, 40.0, 40.0)
                .expect("r")
                .fill(Paint::solid(c))
                .no_stroke()
                .transform(Transform2D::figure_px())])
            .name(name)
            .expect("n")
            .clip(DataClip::Visible)
            .expect("clip")
        };
        let test_alpha = |a: f64| {
            Drawing::new()
                .size(100, 100)
                .add(rect_layer(Color::rgb(255, 0, 0), "bottom"))
                .expect("b")
                .add(rect_layer(
                    Color::rgb(0, 0, 255).alpha(a).expect("a"),
                    "top",
                ))
                .expect("t")
                .render_for_picking()
                .expect("p")
                .hit_test((40.0, 40.0))
                .expect("h")
                .into_iter()
                .filter_map(|h| h.layer_slot())
                .collect::<Vec<_>>()
        };
        assert_eq!(test_alpha(1.0), vec![LayerSlot::Added(1)]);
        assert_eq!(
            test_alpha(0.5),
            vec![LayerSlot::Added(1), LayerSlot::Added(0)]
        );
        assert_eq!(test_alpha(0.0), vec![LayerSlot::Added(0)]);

        // 2. Isolated opacity=0.5 group with two overlapping opaque siblings over opaque backdrop:
        //    front sibling occludes back sibling inside group, while group's 0.5 opacity keeps backdrop!
        let c_back = Element::rect(10.0, 10.0, 50.0, 50.0)
            .expect("r")
            .fill(Paint::solid(Color::rgb(0, 255, 0)))
            .no_stroke()
            .name("g_back")
            .expect("n");
        let c_front = Element::rect(10.0, 10.0, 50.0, 50.0)
            .expect("r")
            .fill(Paint::solid(Color::rgb(0, 0, 255)))
            .no_stroke()
            .name("g_front")
            .expect("n");
        let grp = Element::group([c_back, c_front])
            .opacity(0.5)
            .expect("op")
            .isolation(Isolation::Isolate)
            .transform(Transform2D::figure_px());
        let gd = Drawing::new()
            .size(100, 100)
            .add(rect_layer(Color::rgb(255, 0, 0), "backdrop"))
            .expect("bg")
            .add(
                Layer::new([grp])
                    .name("grp_layer")
                    .expect("n")
                    .clip(DataClip::Visible)
                    .expect("clip"),
            )
            .expect("gl");
        let g_root = gd
            .element_ref(ElementQuery::default().name("grp_layer"))
            .expect("gr");
        let g_el = gd
            .element_ref(
                ElementQuery::default()
                    .parent(g_root)
                    .role(ElementRole::Group),
            )
            .expect("ge");
        let r_front = gd
            .element_ref(ElementQuery::default().parent(g_el).name("g_front"))
            .expect("rf");
        let g_hits = gd
            .render_for_picking()
            .expect("p")
            .hit_test((30.0, 30.0))
            .expect("h");
        assert_eq!(
            g_hits.len(),
            2,
            "back sibling inside opaque-covered isolated group must be excluded"
        );
        assert_eq!(
            g_hits[0]
                .element()
                .and_then(crate::elements::PickedElement::reference),
            Some(&r_front)
        );
        assert_eq!(g_hits[1].layer_slot(), Some(LayerSlot::Added(0)));

        // 3. Opaque Multiply group over opaque backdrop retains both contributors.
        let mul_top = Element::rect(20.0, 20.0, 40.0, 40.0)
            .expect("r")
            .fill(Paint::solid(Color::rgb(0, 255, 255)))
            .no_stroke()
            .blend(BlendMode::Multiply)
            .transform(Transform2D::figure_px());
        let mf = Drawing::new()
            .size(100, 100)
            .add(rect_layer(Color::rgb(255, 0, 0), "bg"))
            .expect("bg")
            .add(Layer::new([mul_top]).clip(DataClip::Visible).expect("clip"))
            .expect("fg")
            .render_for_picking()
            .expect("p");
        assert_eq!(
            mf.hit_test((40.0, 40.0))
                .expect("h")
                .iter()
                .filter_map(crate::elements::Hit::layer_slot)
                .collect::<Vec<_>>(),
            vec![LayerSlot::Added(1), LayerSlot::Added(0)]
        );

        // 4. Open subpath closing in Path2D::contains_point.
        let open_tri =
            Path2D::from_points([(0.0, 0.0), (100.0, 0.0), (0.0, 100.0)], false).expect("t");
        assert!(open_tri.contains_point((20.0, 20.0), FillRule::NonZero));
        assert!(!open_tri.contains_point((80.0, 80.0), FillRule::NonZero));

        // 5. Donut path clip with hole exposes empty interior inside hole.
        let donut = Path2D::rect(10., 10., 80., 80.)
            .unwrap()
            .extend_path(&Path2D::rect(30., 30., 40., 40.).unwrap())
            .fill_rule(FillRule::EvenOdd);
        let clipped_fg = Element::rect(0.0, 0.0, 100.0, 100.0)
            .expect("r")
            .fill(Paint::solid(Color::rgb(0, 0, 255)))
            .no_stroke()
            .clip(DataClip::path(donut).expect("dclip"))
            .transform(Transform2D::figure_px());
        let cf = Drawing::new()
            .size(100, 100)
            .add(
                Layer::new([clipped_fg])
                    .clip(DataClip::Visible)
                    .expect("clip"),
            )
            .expect("add")
            .render_for_picking()
            .expect("p");
        assert_eq!(cf.hit_test((20.0, 20.0)).expect("ring").len(), 1);
        assert!(cf.hit_test((50.0, 50.0)).expect("hole").is_empty());

        // 6. Text glyph outline: hollow center of large "O" does NOT hit, ink ring DOES hit.
        let big_o = Element::text("O")
            .at((60.0, 60.0), Transform2D::figure_px())
            .expect("at")
            .name("big_o")
            .expect("n");
        let td = Drawing::new()
            .size(120, 120)
            .add(
                Layer::new([big_o])
                    .name("tlayer")
                    .expect("n")
                    .clip(DataClip::Visible)
                    .expect("clip"),
            )
            .expect("add");
        let tl_ref = td
            .element_ref(ElementQuery::default().name("tlayer"))
            .expect("tl");
        let bo_ref = td
            .element_ref(ElementQuery::default().parent(tl_ref).name("big_o"))
            .expect("bo");
        let tf = td
            .edit_elements(
                [bo_ref],
                [
                    ElementEdit::font_size(80.0).expect("fs"),
                    ElementEdit::text_color(Some(crate::scales::ColorChannel::fixed(Color::rgb(
                        0, 0, 0,
                    )))),
                ],
            )
            .expect("edit")
            .render_for_picking()
            .expect("p");
        let vis = tf.elements()[0].visible_bounds().expect("O bounds");
        let mid_x = vis.left() + vis.width() * 0.5;
        let mid_y = vis.top() + vis.height() * 0.5;
        assert!(
            tf.hit_test((mid_x, mid_y)).expect("center").is_empty(),
            "hollow interior of glyph 'O' must not hit"
        );
        let hit_ring = (0..40).any(|i| {
            let x = vis.left() + (f64::from(i) / 40.0) * (vis.width() * 0.45);
            !tf.hit_test((x, mid_y)).expect("ring").is_empty()
        });
        assert!(hit_ring, "glyph 'O' ring must hit");
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "covers gradient/hatch/image alpha, positive radius disk queries, pass-major occlusion, and zero callbacks"
    )]
    fn paints_images_radius_pass_major_and_zero_callbacks() {
        // 1. Linear gradient alpha 0 -> 1 over opaque background (padded stops at 0.2 and 0.8).
        let grad = Paint::linear(
            (0.0, 0.0),
            (1.0, 0.0),
            [
                ColorStop::new(0.0, Color::rgb(0, 0, 255).alpha(0.0).expect("a")).expect("s0"),
                ColorStop::new(0.2, Color::rgb(0, 0, 255).alpha(0.0).expect("a")).expect("s1"),
                ColorStop::new(0.8, Color::rgb(0, 0, 255)).expect("s2"),
                ColorStop::new(1.0, Color::rgb(0, 0, 255)).expect("s3"),
            ],
        )
        .expect("lg");
        let gf = Drawing::new()
            .size(120, 60)
            .add(
                Layer::new([Element::rect(10.0, 10.0, 100.0, 40.0)
                    .expect("r")
                    .fill(Paint::solid(Color::rgb(255, 0, 0)))
                    .no_stroke()
                    .transform(Transform2D::figure_px())])
                .clip(DataClip::Visible)
                .expect("clip"),
            )
            .expect("bg")
            .add(
                Layer::new([Element::rect(10.0, 10.0, 100.0, 40.0)
                    .expect("r")
                    .fill(grad)
                    .no_stroke()
                    .transform(Transform2D::figure_px())])
                .clip(DataClip::Visible)
                .expect("clip"),
            )
            .expect("fg")
            .render_for_picking()
            .expect("p");
        assert_eq!(gf.hit_test((20.0, 30.0)).expect("l").len(), 1);
        assert_eq!(
            gf.hit_test((20.0, 30.0)).expect("l")[0].layer_slot(),
            Some(LayerSlot::Added(0))
        );
        assert_eq!(gf.hit_test((60.0, 30.0)).expect("m").len(), 2);
        assert_eq!(gf.hit_test((100.0, 30.0)).expect("r").len(), 1);
        assert_eq!(
            gf.hit_test((100.0, 30.0)).expect("r")[0].layer_slot(),
            Some(LayerSlot::Added(1))
        );

        // 2. Hatch paint with no background misses inside gap and hits on hatch line.
        let hatch = Paint::hatch(0.0, 20.0, 2.0, Color::rgb(0, 0, 0)).expect("h");
        let hf = Drawing::new()
            .size(100, 100)
            .add(
                Layer::new([Element::rect(0.0, 0.0, 100.0, 100.0)
                    .expect("r")
                    .fill(hatch)
                    .no_stroke()
                    .transform(Transform2D::figure_px())])
                .clip(DataClip::Visible)
                .expect("clip"),
            )
            .expect("h")
            .render_for_picking()
            .expect("p");
        assert_eq!(hf.hit_test((50.0, 10.0)).expect("line").len(), 1);
        assert!(hf.hit_test((50.0, 2.0)).expect("gap").is_empty());

        // 3. Scalar PixelData with missing (transparent) center cell.
        let seq = SequentialGradient::new([
            ScaleColorStop::new(0.0, OpaqueColor::rgb(0, 0, 0)).expect("c0"),
            ScaleColorStop::new(1.0, OpaqueColor::rgb(255, 255, 255)).expect("c1"),
        ])
        .expect("g")
        .in_space(ColorSpace::Srgb);
        let scale = ContinuousColorScale::sequential(
            Some(seq),
            Some(ColorDomain::exact(0.0, 1.0).expect("d")),
        )
        .expect("cs")
        .extremes(ColorExtremes {
            under: None,
            over: None,
            missing: Some(Color::TRANSPARENT),
        });
        let px = PixelData::scalar(3, 1, vec![Some(0.0), None, Some(1.0)])
            .expect("px")
            .color_scale(scale)
            .expect("cs")
            .extent(0.0, 90.0, 0.0, 30.0)
            .expect("ext")
            .sampling(ImageSampling::Nearest)
            .interpolation_stage(InterpolationStage::Values)
            .expect("stage");
        let imf = Drawing::new()
            .size(100, 60)
            .add(
                Layer::new([Element::image(px).transform(Transform2D::figure_px())])
                    .clip(DataClip::Visible)
                    .expect("clip"),
            )
            .expect("add")
            .render_for_picking()
            .expect("p");
        assert_eq!(imf.hit_test((15.0, 15.0)).expect("left").len(), 1);
        assert!(imf.hit_test((45.0, 15.0)).expect("missing").is_empty());
        assert_eq!(imf.hit_test((75.0, 15.0)).expect("right").len(), 1);

        // 4. Positive radius disk catches tiny unoccluded dot at r=25, rejects fully occluded rect.
        let tiny = Element::path(Path2D::circle(60.0, 50.0, 0.8).expect("c"))
            .fill(Paint::solid(Color::rgb(255, 0, 0)))
            .no_stroke()
            .transform(Transform2D::figure_px());
        let rf = Drawing::new()
            .size(120, 100)
            .add(Layer::new([tiny]).clip(DataClip::Visible).expect("clip"))
            .expect("t")
            .render_for_picking()
            .expect("p");
        assert_eq!(
            rf.hit_test_with_radius((40.0, 50.0), 25.0)
                .expect("rad")
                .len(),
            1
        );
        assert!(rf
            .hit_test_with_radius((40.0, 50.0), 18.0)
            .expect("miss")
            .is_empty());

        let occ_f = Drawing::new()
            .size(100, 100)
            .add(
                Layer::new([Element::rect(30.0, 30.0, 20.0, 20.0)
                    .expect("r")
                    .fill(Paint::solid(Color::rgb(255, 0, 0)))
                    .no_stroke()
                    .transform(Transform2D::figure_px())])
                .clip(DataClip::Visible)
                .expect("clip"),
            )
            .expect("b")
            .add(
                Layer::new([Element::rect(10.0, 10.0, 80.0, 80.0)
                    .expect("r")
                    .fill(Paint::solid(Color::rgb(0, 0, 255)))
                    .no_stroke()
                    .transform(Transform2D::figure_px())])
                .clip(DataClip::Visible)
                .expect("clip"),
            )
            .expect("f")
            .render_for_picking()
            .expect("p");
        assert_eq!(
            occ_f
                .hit_test_with_radius((40.0, 40.0), 15.0)
                .expect("occ")
                .iter()
                .filter_map(crate::elements::Hit::layer_slot)
                .collect::<Vec<_>>(),
            vec![LayerSlot::Added(1)]
        );

        // 5. Primary Scatter pass-major PathEffect shadow + zero Custom callbacks on hit_test +
        //    retained opacity=0 declaration with visible_bounds: None.
        let mut sc = Plot::scatter(
            NumericValues::new("x", [10.0, 20.0]),
            NumericValues::new("y", [10.0, 10.0]),
        )
        .source_rows(SourceRows::new([101, 202]).expect("sr"))
        .x_limits(0.0, 30.0)
        .y_limits(0.0, 20.0)
        .size(300, 200);
        let root = sc
            .element_ref(
                ElementQuery::default()
                    .slot(LayerSlot::Primary)
                    .role(ElementRole::Layer),
            )
            .expect("root");
        let pt = sc
            .element_ref(
                ElementQuery::default()
                    .parent(root)
                    .role(ElementRole::Point),
            )
            .expect("pt");
        sc = sc
            .edit_elements(
                [pt],
                [
                    ElementEdit::point_size(6.0).expect("ps"),
                    ElementEdit::path_effects([
                        PathEffect::shadow(Color::rgb(0, 0, 0), (14.0, 0.0)).expect("sh"),
                        PathEffect::Normal,
                    ]),
                ],
            )
            .expect("edit");
        let sf = sc.render_for_picking().expect("sp");
        let (px, py) = sf.project((10.0, 10.0)).expect("pr").expect("some");
        let core = sf.hit_test((px, py)).expect("ch");
        assert_eq!(core.len(), 1);
        assert_eq!(
            core[0].source_rows().map(SourceRows::as_slice),
            Some(&[101][..])
        );
        let sh = sf.hit_test((px + 14.0, py)).expect("sh");
        assert_eq!(sh.len(), 1);
        assert_eq!(
            sh[0].source_rows().map(SourceRows::as_slice),
            Some(&[101][..])
        );

        let calls = Arc::new(AtomicUsize::new(0));
        let cb_calls = Arc::clone(&calls);
        let custom = Element::custom(
            CustomElementScope::Row,
            CustomElementCallback::new(move |ctx| {
                cb_calls.fetch_add(1, Ordering::SeqCst);
                let x = ctx.x[0].unwrap_or(0.0);
                let y = ctx.y[0].unwrap_or(0.0);
                Ok(vec![Element::rect(x, y, 2.0, 2.0)?])
            }),
        );
        let invisible = Element::rect(0.0, 0.0, 10.0, 10.0)
            .expect("r")
            .fill(Paint::solid(Color::rgb(255, 0, 0)))
            .opacity(0.0)
            .expect("op")
            .transform(Transform2D::figure_px());
        let cf = Drawing::new()
            .axes([AxisRef::X, AxisRef::Y])
            .expect("ax")
            .x_limits(0.0, 10.0)
            .y_limits(0.0, 10.0)
            .size(200, 150)
            .add(
                Layer::new([custom])
                    .x(NumericValues::new("x", [2.0, 6.0]))
                    .expect("x")
                    .y(NumericValues::new("y", [2.0, 6.0]))
                    .expect("y")
                    .source_rows(SourceRows::new([11, 22]).expect("sr"))
                    .expect("sr"),
            )
            .expect("a1")
            .add(
                Layer::new([invisible])
                    .clip(DataClip::Visible)
                    .expect("clip"),
            )
            .expect("a2")
            .render_for_picking()
            .expect("cp");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let _ = cf.hit_test((5.0, 5.0)).expect("inv");
        let _ = cf.hit_test_with_radius((50.0, 50.0), 10.0).expect("rad");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "hit_test must not rerun callbacks"
        );
        assert!(
            cf.elements().iter().any(|e| {
                e.layer_slot() == Some(LayerSlot::Added(1)) && e.visible_bounds().is_none()
            }),
            "opacity=0 element must stay inspectable with visible_bounds=None"
        );
    }
}
