//! Continuous support of the frozen native drawing vocabulary. Foreign SVG
//! programs use the same geometry where their paint and clipping semantics
//! can be established; unsupported effects keep an unknown extent.

pub(crate) mod geometry;
pub(crate) mod polyline;

use kurbo::{Affine, BezPath, PathEl, Point, Vec2};
use roxmltree::{Document, Node};
use svgtypes::{
    Align, AspectRatio, Length, LengthUnit, Paint, TransformListParser, TransformListToken,
};

use crate::{
    composition::ImageRendering,
    layout::{InkExtent, Rect},
    style::{FillRule, LineCap, LineJoin},
    Error, Result,
};

use geometry::{Cap, Join, Pen};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Precision {
    Continuous,
    OutwardQuantum,
}

#[derive(Default)]
struct InkUnion {
    proven: Option<Rect>,
    possible: Option<Rect>,
}

impl InkUnion {
    fn add(&mut self, ink: InkExtent, limit: Rect) {
        let (destination, rect) = match ink {
            InkExtent::Empty => return,
            InkExtent::Bounds(rect) => (&mut self.proven, rect),
            InkExtent::Unknown => (&mut self.possible, limit),
        };
        *destination = Some(destination.map_or(rect, |prior| prior.union(rect)));
    }

    fn finish(self) -> InkExtent {
        if self
            .possible
            .is_some_and(|possible| !self.proven.is_some_and(|proven| proven.contains(possible)))
        {
            InkExtent::Unknown
        } else {
            self.proven.map_or(InkExtent::Empty, InkExtent::Bounds)
        }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    transform: Affine,
    viewport: (f64, f64),
    clip: Rect,
}

impl Frame {
    fn mapped_rect(self, rect: Rect) -> Result<Option<Rect>> {
        // All viewports and rectangular native clips are axis-aligned. A
        // rotated/skewed outer clip cannot be reduced to its enclosing box.
        if !axis_aligned(self.transform) {
            return Ok(None);
        }
        Ok(Some(map_rect(rect, self.transform)?))
    }

    fn length(self, node: Node<'_, '_>, name: &str, default: f64, axis: usize) -> Option<f64> {
        let Some(value) = node.attribute(name) else {
            return Some(default);
        };
        let length = value.parse::<Length>().ok()?;
        let base = match axis {
            0 => self.viewport.0,
            1 => self.viewport.1,
            _ => self.viewport.0.hypot(self.viewport.1) / 2_f64.sqrt(),
        };
        let number = match length.unit {
            LengthUnit::None | LengthUnit::Px => length.number,
            LengthUnit::Percent => length.number * base / 100.,
            _ => return None,
        };
        number.is_finite().then_some(number)
    }

    fn point(self, node: Node<'_, '_>, x: &str, y: &str) -> Option<Point> {
        Some(Point::new(
            self.length(node, x, 0., 0)?,
            self.length(node, y, 0., 1)?,
        ))
    }

    fn rect(self, node: Node<'_, '_>) -> Option<Rect> {
        let p = self.point(node, "x", "y")?;
        Rect::new(
            p.x,
            p.y,
            self.length(node, "width", 0., 0)?,
            self.length(node, "height", 0., 1)?,
        )
        .ok()
    }
}

fn axis_aligned(transform: Affine) -> bool {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    (b == 0. && c == 0. && a != 0. && d != 0.) || (a == 0. && d == 0. && b != 0. && c != 0.)
}

fn map_rect(rect: Rect, transform: Affine) -> Result<Rect> {
    let first = transform * Point::new(rect.left(), rect.top());
    let last = transform * Point::new(rect.left() + rect.width(), rect.top() + rect.height());
    Rect::new(
        first.x.min(last.x),
        first.y.min(last.y),
        (last.x - first.x).abs(),
        (last.y - first.y).abs(),
    )
}

fn transform(node: Node<'_, '_>) -> Option<Affine> {
    let mut transform = Affine::IDENTITY;
    if let Some(value) = node.attribute("transform") {
        for token in TransformListParser::from(value) {
            let next = match token.ok()? {
                TransformListToken::Matrix { a, b, c, d, e, f } => Affine::new([a, b, c, d, e, f]),
                TransformListToken::Translate { tx, ty } => Affine::translate(Vec2::new(tx, ty)),
                TransformListToken::Scale { sx, sy } => Affine::scale_non_uniform(sx, sy),
                TransformListToken::Rotate { angle } => Affine::rotate(angle.to_radians()),
                TransformListToken::SkewX { angle } => {
                    Affine::new([1., 0., angle.to_radians().tan(), 1., 0., 0.])
                }
                TransformListToken::SkewY { angle } => {
                    Affine::new([1., angle.to_radians().tan(), 0., 1., 0., 0.])
                }
            };
            transform *= next;
        }
    }
    transform.is_finite().then_some(transform)
}

fn view_box(node: Node<'_, '_>, viewport: Rect) -> Option<(Affine, (f64, f64))> {
    let x = viewport.left();
    let y = viewport.top();
    let w = viewport.width();
    let h = viewport.height();
    let Some(value) = node.attribute("viewBox") else {
        return Some((Affine::translate(Vec2::new(x, y)), (w, h)));
    };
    let view = value.parse::<svgtypes::ViewBox>().ok()?;
    if view.w <= 0. || view.h <= 0. {
        return None;
    }
    let aspect = node
        .attribute("preserveAspectRatio")
        .unwrap_or("xMidYMid meet")
        .parse::<AspectRatio>()
        .ok()?;
    let (sx, sy) = (w / view.w, h / view.h);
    let offset = Affine::translate(Vec2::new(-view.x, -view.y));
    let mapping = if aspect.align == Align::None {
        Affine::translate(Vec2::new(x, y)) * Affine::scale_non_uniform(sx, sy) * offset
    } else {
        let scale = if aspect.slice { sx.max(sy) } else { sx.min(sy) };
        let (fx, fy) = match aspect.align {
            Align::XMinYMin => (0., 0.),
            Align::XMidYMin => (0.5, 0.),
            Align::XMaxYMin => (1., 0.),
            Align::XMinYMid => (0., 0.5),
            Align::XMidYMid => (0.5, 0.5),
            Align::XMaxYMid => (1., 0.5),
            Align::XMinYMax => (0., 1.),
            Align::XMidYMax => (0.5, 1.),
            Align::XMaxYMax => (1., 1.),
            Align::None => unreachable!(),
        };
        Affine::translate(Vec2::new(
            x + (w - view.w * scale) * fx,
            y + (h - view.h * scale) * fy,
        )) * Affine::scale(scale)
            * offset
    };
    Some((mapping, (view.w, view.h)))
}

fn opacity(node: Node<'_, '_>, attr: &str) -> Option<bool> {
    let value = node.attribute(attr).unwrap_or("1").parse::<Length>().ok()?;
    (value.number.is_finite() && matches!(value.unit, LengthUnit::None | LengthUnit::Percent))
        .then_some(value.number > 0.)
}

fn color_support(paint: &str) -> Option<bool> {
    match Paint::from_str(paint).ok()? {
        Paint::None => Some(false),
        Paint::Color(color) if color.alpha > 0 => Some(true),
        // An authored rgba value can round down to zero in svgtypes. Only
        // explicitly zero alpha is established by these spellings.
        Paint::Color(_)
            if paint == "transparent"
                || (paint.starts_with('#') && paint.len() == 9 && paint.ends_with("00"))
                || (paint.starts_with('#') && paint.len() == 5 && paint.ends_with('0')) =>
        {
            Some(false)
        }
        _ => None,
    }
}

fn fill_rule(node: Node<'_, '_>, attribute: &str) -> Option<FillRule> {
    parse_fill_rule(node.attribute(attribute).unwrap_or("nonzero"))
}

fn parse_fill_rule(value: &str) -> Option<FillRule> {
    match value {
        "nonzero" => Some(FillRule::NonZero),
        "evenodd" => Some(FillRule::EvenOdd),
        _ => None,
    }
}

fn parse_path(node: Node<'_, '_>) -> Option<BezPath> {
    let d = node.attribute("d")?;
    // Elliptical arcs require their own conic extrema. Kurbo's SVG
    // convenience parser approximates them with cubics.
    if d.contains(['A', 'a']) {
        return None;
    }
    BezPath::from_svg(d).ok()
}

fn polygon_path(points: &[Point], close: bool) -> BezPath {
    let mut path = BezPath::new();
    if let Some((&first, rest)) = points.split_first() {
        path.move_to(first);
        for &point in rest {
            path.line_to(point);
        }
        if close {
            path.close_path();
        }
    }
    path
}

fn points(node: Node<'_, '_>, frame: Frame) -> Option<Vec<Point>> {
    if node.has_tag_name("line") {
        return Some(vec![
            frame.point(node, "x1", "y1")?,
            frame.point(node, "x2", "y2")?,
        ]);
    }
    let mut numbers = svgtypes::NumberListParser::from(node.attribute("points")?);
    let mut points = Vec::new();
    while let Some(x) = numbers.next() {
        let x = x.ok()?;
        let y = numbers.next()?.ok()?;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        points.push(Point::new(x, y));
    }
    Some(points)
}

/// Use one cap, join and curve tolerance for picking and frozen extents.
/// The caller supplies the painted runs (already dashed, when applicable).
pub(crate) fn stroke_outline(
    runs: impl Iterator<Item = PathEl>,
    width: f64,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f64,
) -> BezPath {
    let style = stroke_style(width, cap, cap, join, miter_limit);
    kurbo::stroke(runs, &style, &kurbo::StrokeOpts::default(), 1e-3)
}

fn stroke_style(
    width: f64,
    start: LineCap,
    end: LineCap,
    join: LineJoin,
    miter_limit: f64,
) -> kurbo::Stroke {
    use kurbo::{Cap, Join, Stroke};
    let cap = |value| match value {
        LineCap::Butt => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    };
    Stroke::new(width)
        .with_start_cap(cap(start))
        .with_end_cap(cap(end))
        .with_join(match join {
            LineJoin::Miter => Join::Miter,
            LineJoin::Round => Join::Round,
            LineJoin::Bevel => Join::Bevel,
        })
        .with_miter_limit(miter_limit.max(1.))
}

/// Expand a single retained traversal. All traversals of a painted
/// operation share one nonzero fill, including translucent overlaps.
pub(crate) fn append_span(
    out: &mut crate::elements::Path2D,
    center: &[PathEl],
    stroke: &super::vector::CanonicalSvgStroke,
    start: LineCap,
    end: LineCap,
) -> Result<()> {
    let style = stroke_style(stroke.width, start, end, stroke.join, stroke.miter_limit);
    let mut ink = kurbo::stroke(
        center.iter().copied(),
        &style,
        &kurbo::StrokeOpts::default(),
        0.0001,
    );
    if ink.is_empty() && stroke.dasharray.is_none() && start == end && start != LineCap::Butt {
        // An uncut M..L or M..Z with no travel still owns a cap.
        if let Some(PathEl::MoveTo(point)) = center.first() {
            append_dot(out, *point, stroke);
            return Ok(());
        }
    }
    if ink.is_empty() || !ink.is_finite() {
        return Err(Error::Render(
            "pathtext gap loses retained stroke precision".into(),
        ));
    }
    // Kurbo leaves some caps implicitly closed. Frozen clip extents
    // also need to see the closing edge of the fill.
    if !matches!(ink.elements().last(), Some(PathEl::ClosePath)) {
        ink.close_path();
    }
    out.extend_bez(&ink);
    Ok(())
}

/// Only an original, explicitly zero-length operand owns a cap here.
pub(crate) fn append_dot(
    out: &mut crate::elements::Path2D,
    point: Point,
    stroke: &super::vector::CanonicalSvgStroke,
) {
    out.extend_bez(&dot_outline(point, stroke.width, stroke.cap));
}

pub(crate) fn stationary_cap(contour: &[PathEl]) -> Option<Point> {
    let [PathEl::MoveTo(start), rest @ ..] = contour else {
        return None;
    };
    // Coincident endpoints alone do not imply a stationary curve.
    let stationary = !rest.is_empty()
        && rest.iter().all(|el| match el {
            PathEl::MoveTo(_) => false,
            PathEl::LineTo(p) => p == start,
            PathEl::QuadTo(p, q) => p == start && q == start,
            PathEl::CurveTo(p, q, r) => p == start && q == start && r == start,
            PathEl::ClosePath => true,
        });
    stationary.then_some(*start)
}

pub(crate) fn dot_outline(point: Point, width: f64, cap: LineCap) -> BezPath {
    use kurbo::Shape;
    match cap {
        LineCap::Butt => BezPath::new(),
        LineCap::Round => kurbo::Circle::new(point, width / 2.).to_path(0.0001),
        LineCap::Square => kurbo::Rect::from_center_size(point, (width, width)).to_path(0.0001),
    }
}

pub(crate) fn dash_phase_is_on<T: Copy + Into<f64>>(dashes: &[T], dashoffset: f64) -> bool {
    let period: f64 = dashes.iter().copied().map(Into::into).sum();
    if period <= 0.0 {
        return true;
    }
    let mut phase = dashoffset.rem_euclid(period);
    for (i, &len) in dashes.iter().enumerate() {
        let len = len.into();
        if phase < len || (phase == 0.0 && len == 0.0 && i.is_multiple_of(2)) {
            return i.is_multiple_of(2);
        }
        phase -= len;
    }
    true
}

/// A dashed curve can leave the clip entirely in a blank
/// interval. Stream the same painted runs as picking, keeping only the
/// outline of one run at a time.
pub(super) fn dashed_outline_ink(
    path: &BezPath,
    stroke: &super::vector::CanonicalSvgStroke,
    array: &str,
    clip: Option<Rect>,
) -> Result<InkExtent> {
    dashed_runs(path, stroke, array, |run| {
        outlined_stroke(run, stroke, clip)
    })
}

pub(super) fn dashed_outline_masked(
    path: &BezPath,
    stroke: &super::vector::CanonicalSvgStroke,
    array: &str,
    clip: Rect,
    masks: &[geometry::ClipPath],
) -> Result<InkExtent> {
    dashed_runs(path, stroke, array, |run| {
        outlined_stroke_masked(run, stroke, clip, masks)
    })
}

fn dashed_runs(
    path: &BezPath,
    stroke: &super::vector::CanonicalSvgStroke,
    array: &str,
    measure: impl FnMut(&BezPath) -> Result<InkExtent>,
) -> Result<InkExtent> {
    let cycle = if stroke.cap == LineCap::Butt {
        super::vector::butt_dashes(array)
    } else {
        let cycle = super::vector::parse_svg_dasharray(array);
        // A zero-length painted interval can leave a standalone cap,
        // which cannot be inferred from the positive-length runs.
        if cycle.iter().step_by(2).any(|&len| len == 0.) {
            return Ok(InkExtent::Unknown);
        }
        cycle
    };
    if cycle.is_empty() {
        return Ok(InkExtent::Unknown);
    }
    dash_ink(path, stroke.dashoffset, &cycle, measure)
}

/// Kurbo's dash iterator can emit a stray close after a lone move, and
/// measures a quadratic at a single point as NaN. Use equivalent zero-length
/// lines for both, preserving real closing joins and returning curves.
pub(crate) fn dash_elements(path: &[PathEl]) -> impl Iterator<Item = PathEl> + '_ {
    let mut start = Point::ZERO;
    let mut current = Point::ZERO;
    let mut previous = None;
    path.iter().copied().filter_map(move |mut el| {
        let prev = previous.replace(el);
        match el {
            PathEl::MoveTo(point) => {
                start = point;
                current = point;
            }
            PathEl::ClosePath => {
                if matches!(prev, Some(PathEl::ClosePath)) {
                    return None;
                }
                current = start;
                if matches!(prev, Some(PathEl::MoveTo(_))) {
                    el = PathEl::LineTo(start);
                }
            }
            PathEl::QuadTo(ctrl, end) if current == ctrl && ctrl == end => {
                el = PathEl::LineTo(end);
            }
            PathEl::LineTo(end) | PathEl::QuadTo(_, end) | PathEl::CurveTo(_, _, end) => {
                current = end;
            }
        }
        Some(el)
    })
}

pub(crate) fn dash_ink(
    path: &BezPath,
    offset: f64,
    cycle: &[f64],
    mut measure: impl FnMut(&BezPath) -> Result<InkExtent>,
) -> Result<InkExtent> {
    use kurbo::ParamCurveArclen;
    // Compact patterns may encode arbitrarily many subpixel dashes.
    // One-pass sequences are already bounded by the supplied array.
    let mut length = 0.;
    for seg in kurbo::segments(dash_elements(path.elements())) {
        crate::operation::check()?;
        length += seg.arclen(1e-6);
        if !length.is_finite() {
            return Ok(InkExtent::Unknown);
        }
    }
    if length > cycle.iter().sum::<f64>()
        && super::vector::dash_demand(length, cycle) > f64::from(super::vector::MAX_RASTER_DASHES)
    {
        return Ok(InkExtent::Unknown);
    }
    let mut ink = InkExtent::Empty;
    let mut run = BezPath::new();
    for el in kurbo::dash(dash_elements(path.elements()), offset, cycle) {
        crate::operation::check()?;
        if matches!(el, PathEl::MoveTo(_)) && !run.is_empty() {
            ink = ink.union(measure(&run)?);
            run.truncate(0);
        }
        run.push(el);
    }
    Ok(ink.union(measure(&run)?))
}

fn outlined_stroke_masked(
    path: &BezPath,
    stroke: &super::vector::CanonicalSvgStroke,
    clip: Rect,
    masks: &[geometry::ClipPath],
) -> Result<InkExtent> {
    let outline = stroke_outline(
        path.iter(),
        stroke.width,
        stroke.cap,
        stroke.join,
        stroke.miter_limit,
    );
    if outline.is_empty() {
        return Ok(
            if stroke.cap != LineCap::Butt && !path.elements().is_empty() {
                InkExtent::Unknown
            } else {
                InkExtent::Empty
            },
        );
    }
    fill_ink(&outline, FillRule::NonZero, clip, masks)
}

fn outlined_stroke(
    path: &BezPath,
    stroke: &super::vector::CanonicalSvgStroke,
    clip: Option<Rect>,
) -> Result<InkExtent> {
    let outline = stroke_outline(
        path.iter(),
        stroke.width,
        stroke.cap,
        stroke.join,
        stroke.miter_limit,
    );
    if outline.is_empty() {
        return Ok(
            if stroke.cap != LineCap::Butt
                && stroke.dasharray.is_none()
                && !path.elements().is_empty()
            {
                InkExtent::Unknown
            } else {
                InkExtent::Empty
            },
        );
    }
    let Some(bounds) = geometry::path_bounds(&outline)? else {
        return Ok(InkExtent::Unknown);
    };
    match clip {
        Some(c) if !c.contains(bounds) => fill_ink(&outline, FillRule::NonZero, c, &[]),
        _ => Ok(InkExtent::Bounds(bounds)),
    }
}

fn clip_rect_path(rect: Rect) -> BezPath {
    polygon_path(&geometry::corners(rect), true)
}

/// Resolve a fill extent with the existing exact straight-clip geometry, and
/// fall back to the exact planar Bézier region kernel only when that cannot
/// prove the result (for example cancelling EvenOdd contours or curved masks).
fn exact_fill_ink(
    path: &BezPath,
    rule: FillRule,
    clip: Rect,
    masks: &[geometry::ClipPath],
) -> Result<InkExtent> {
    use crate::render::region::{union_clipped_regions, RegionComponent, RegionTarget};
    use kurbo::Shape as _;
    let Some(bounds) = geometry::path_bounds(path)? else {
        return Ok(InkExtent::Unknown);
    };
    if clip.width() <= 0. || clip.height() <= 0. {
        return Ok(InkExtent::Empty);
    }
    let rect = (!clip.contains(bounds)).then(|| clip_rect_path(clip));
    let component_count = 1_usize
        .checked_add(usize::from(rect.is_some()))
        .and_then(|count| count.checked_add(masks.len()))
        .ok_or_else(|| Error::Render("frozen fill component count overflow".into()))?;
    let mut components = Vec::new();
    crate::data::source::reserve_source(&mut components, component_count)?;
    let mut clip_indices = Vec::new();
    crate::data::source::reserve_source(&mut clip_indices, component_count - 1)?;
    components.push(RegionComponent {
        path,
        fill_rule: rule,
    });
    if let Some(rect) = rect.as_ref() {
        clip_indices.push(components.len());
        components.push(RegionComponent {
            path: rect,
            fill_rule: FillRule::NonZero,
        });
    }
    for mask in masks {
        clip_indices.push(components.len());
        components.push(RegionComponent {
            path: &mask.path,
            fill_rule: mask.rule,
        });
    }
    let filled = union_clipped_regions(
        &components,
        &[RegionTarget {
            shape: 0,
            clips: &clip_indices,
        }],
    )?;
    if filled.elements().is_empty() {
        return Ok(InkExtent::Empty);
    }
    let bounds = filled.bounding_box();
    if !bounds.is_finite() || bounds.width() <= 0. || bounds.height() <= 0. {
        return Ok(InkExtent::Unknown);
    }
    let extent = Rect::new(bounds.x0, bounds.y0, bounds.width(), bounds.height())?;
    Ok(match extent.intersection(clip) {
        Some(clamped) => InkExtent::Bounds(clamped),
        None => InkExtent::Unknown,
    })
}

fn fill_ink(
    path: &BezPath,
    rule: FillRule,
    clip: Rect,
    masks: &[geometry::ClipPath],
) -> Result<InkExtent> {
    if clip.width() <= 0. || clip.height() <= 0. {
        return Ok(InkExtent::Empty);
    }
    let extent = if masks.is_empty() {
        geometry::filled_path(path, rule, clip, Precision::Continuous)?
    } else {
        geometry::intersect_fill(path, rule, clip, masks)?
    };
    if extent == InkExtent::Unknown {
        exact_fill_ink(path, rule, clip, masks)
    } else {
        Ok(extent)
    }
}

/// A compound fill keeps all contours together for winding, even when
/// the stroke is recorded separately. A clip inside a hole has no ink.
pub(crate) fn frozen_path(
    path: &crate::elements::Path2D,
    has_fill: bool,
    stroke: Option<&super::vector::CanonicalSvgStroke>,
    clip: Option<Rect>,
) -> Result<InkExtent> {
    let bez = path.to_kurbo();
    let mut ink = InkExtent::Empty;
    if has_fill {
        let closed = geometry::close_for_fill(&bez);
        if !closed.is_empty() {
            let Some(bounds) = geometry::path_bounds(&closed)? else {
                return Ok(InkExtent::Unknown);
            };
            let clip = clip.unwrap_or(bounds);
            ink = ink.union(fill_ink(&closed, path.get_fill_rule(), clip, &[])?);
        }
    }
    if let Some(stroke) = stroke {
        ink = ink.union(stroke_ink(&bez, stroke, clip)?);
    }
    Ok(ink)
}

/// Exact clipped extent for a frozen path under straight-edged or curved path
/// clip masks.
pub(crate) fn frozen_path_masked(
    path: &crate::elements::Path2D,
    has_fill: bool,
    stroke: Option<&super::vector::CanonicalSvgStroke>,
    clip: Rect,
    masks: &[geometry::ClipPath],
) -> Result<InkExtent> {
    if masks.is_empty() {
        return frozen_path(path, has_fill, stroke, Some(clip));
    }
    let bez = path.to_kurbo();
    let mut ink = InkExtent::Empty;
    if has_fill {
        let closed = geometry::close_for_fill(&bez);
        if !closed.is_empty() {
            ink = ink.union(fill_ink(&closed, path.get_fill_rule(), clip, masks)?);
        }
    }
    if let Some(stroke) = stroke {
        if stroke.gap_paint.is_some() {
            return Ok(InkExtent::Unknown);
        }
        if let Some(array) = stroke.dasharray.as_deref() {
            if stroke.cap != LineCap::Butt {
                return Ok(InkExtent::Unknown);
            }
            ink = ink.union(dashed_outline_masked(&bez, stroke, array, clip, masks)?);
        } else {
            ink = ink.union(outlined_stroke_masked(&bez, stroke, clip, masks)?);
        }
    }
    Ok(ink)
}

/// Stream the same painted runs as picking. A closed contour needs its
/// original join, including where the last dash continues into the first.
fn stroke_ink(
    path: &BezPath,
    stroke: &super::vector::CanonicalSvgStroke,
    clip: Option<Rect>,
) -> Result<InkExtent> {
    if stroke.gap_paint.is_some() {
        return Ok(InkExtent::Unknown);
    }
    if stroke.cap != LineCap::Butt {
        if stroke.dasharray.is_some() {
            return Ok(InkExtent::Unknown);
        }
        return outlined_stroke(path, stroke, clip);
    }
    if path.iter().any(|e| {
        matches!(
            e,
            PathEl::QuadTo(..) | PathEl::CurveTo(..) | PathEl::ClosePath
        )
    }) {
        return match stroke.dasharray.as_deref() {
            Some(array) => dashed_outline_ink(path, stroke, array, clip),
            None => outlined_stroke(path, stroke, clip),
        };
    }
    let pen = Pen {
        radius: stroke.width * 0.5,
        cap: Cap::Butt,
        join: match stroke.join {
            LineJoin::Round => Join::Round,
            LineJoin::Bevel => Join::Bevel,
            LineJoin::Miter => Join::Miter(stroke.miter_limit),
        },
        dash: Vec::new(),
    };
    let clip = if let Some(c) = clip {
        c
    } else {
        use kurbo::Shape;
        let b = path.bounding_box();
        let pad = pen.radius * stroke.miter_limit.max(1.);
        Rect::new(
            b.x0 - pad,
            b.y0 - pad,
            b.width() + 2. * pad,
            b.height() + 2. * pad,
        )?
    };
    let frame = Frame {
        transform: Affine::IDENTITY,
        clip,
        viewport: (clip.width(), clip.height()),
    };
    let dashes = stroke
        .dasharray
        .as_deref()
        .map(super::vector::parse_svg_dasharray)
        .unwrap_or_default();
    if dashes.is_empty() {
        linear_path_stroke(path.iter(), &pen, frame)
    } else {
        // Do not expand arbitrarily many subpixel dashes for an extent.
        // An unresolved extent falls back to the conservative stroke box.
        let mut runs = kurbo::dash(dash_elements(path.elements()), stroke.dashoffset, &dashes);
        let extent = linear_path_stroke(runs.by_ref().take(1_000_000), &pen, frame)?;
        Ok(if runs.next().is_none() {
            extent
        } else {
            InkExtent::Unknown
        })
    }
}

fn linear_path_stroke(
    path: impl Iterator<Item = PathEl>,
    pen: &Pen,
    frame: Frame,
) -> Result<InkExtent> {
    let mut points = Vec::new();
    let mut ink = InkExtent::Empty;
    for element in path {
        match element {
            PathEl::MoveTo(point) => {
                ink = ink.union(geometry::linear_stroke(
                    &points,
                    false,
                    pen,
                    frame.transform,
                    frame.clip,
                )?);
                points.clear();
                points.push(point);
            }
            PathEl::LineTo(point) => points.push(point),
            PathEl::ClosePath => {
                ink = ink.union(geometry::linear_stroke(
                    &points,
                    true,
                    pen,
                    frame.transform,
                    frame.clip,
                )?);
                points.truncate(1);
            }
            _ => return Ok(InkExtent::Unknown),
        }
    }
    Ok(ink.union(geometry::linear_stroke(
        &points,
        false,
        pen,
        frame.transform,
        frame.clip,
    )?))
}

fn pen(node: Node<'_, '_>, frame: Frame) -> Option<Pen> {
    let radius = frame.length(node, "stroke-width", 1., 2)? / 2.;
    if radius < 0. {
        return None;
    }
    let cap = match node.attribute("stroke-linecap").unwrap_or("butt") {
        "butt" => Cap::Butt,
        "round" => Cap::Round,
        "square" => Cap::Square,
        _ => return None,
    };
    let join = match node.attribute("stroke-linejoin").unwrap_or("miter") {
        "miter" => Join::Miter(
            node.attribute("stroke-miterlimit")
                .unwrap_or("4")
                .parse()
                .ok()?,
        ),
        "round" => Join::Round,
        "bevel" => Join::Bevel,
        _ => return None,
    };
    let mut dash = Vec::new();
    if let Some(value) = node
        .attribute("stroke-dasharray")
        .filter(|value| *value != "none")
    {
        for value in svgtypes::NumberListParser::from(value) {
            let value = value.ok()?;
            if value <= 0. || !value.is_finite() {
                return None;
            }
            dash.push(value);
        }
        if dash.len() % 2 != 0 {
            dash.extend_from_within(..);
        }
    }
    if node
        .attribute("stroke-dashoffset")
        .is_some_and(|value| value != "0")
    {
        return None;
    }
    Some(Pen {
        radius,
        cap,
        join,
        dash,
    })
}

enum Clip {
    Empty,
    Rect(Rect),
    Path(BezPath, FillRule),
    Unknown,
}

struct Search<'a> {
    masks: &'a [geometry::ClipPath],
    precision: Precision,
    issue: std::cell::RefCell<Option<String>>,
}

impl Search<'_> {
    fn record(&self, node: Node<'_, '_>) {
        let mut issue = self.issue.borrow_mut();
        if issue.is_none() {
            let tag = node.tag_name().name();
            *issue = Some(
                node.attribute("id")
                    .map_or_else(|| format!("SVG {tag}"), |id| format!("SVG {tag} {id:?}")),
            );
        }
    }
}

struct Drawing<'a, 'input> {
    document: &'a Document<'input>,
    native: bool,
    search: &'a Search<'a>,
}

impl<'a, 'input> Drawing<'a, 'input> {
    fn definition(&self, reference: &str) -> Option<Node<'a, 'input>> {
        let id = reference.strip_prefix("url(#")?.strip_suffix(')')?;
        self.document
            .descendants()
            .find(|node| node.attribute("id") == Some(id))
    }

    fn paint(&self, node: Node<'_, '_>, name: &str) -> Option<bool> {
        let alpha = opacity(
            node,
            if name == "fill" {
                "fill-opacity"
            } else {
                "stroke-opacity"
            },
        )?;
        if !alpha {
            return Some(false);
        }
        let value = node
            .attribute(name)
            .unwrap_or(if name == "fill" { "black" } else { "none" });
        if !value.starts_with("url(") {
            return color_support(value);
        }
        let gradient = self.definition(value)?;
        if !gradient.has_tag_name("linearGradient") && !gradient.has_tag_name("radialGradient") {
            return None;
        }
        // Strictly positive stops prove support of the entire filled shape.
        // All-zero stops prove empty; mixed zero intervals need a separate
        // gradient support calculation.
        if gradient.attribute("href").is_some() || gradient.attribute("style").is_some() {
            return None;
        }
        let mut yes = false;
        let mut no = false;
        for stop in gradient.children().filter(Node::is_element) {
            if !stop.has_tag_name("stop") || stop.attribute("style").is_some() {
                return None;
            }
            if opacity(stop, "stop-opacity")?
                && color_support(stop.attribute("stop-color").unwrap_or("black"))?
            {
                yes = true;
            } else {
                no = true;
            }
        }
        if yes && no {
            None
        } else {
            Some(yes)
        }
    }

    fn clip(&self, node: Node<'_, '_>, frame: Frame) -> Result<Clip> {
        let Some(reference) = node.attribute("clip-path").filter(|value| *value != "none") else {
            return Ok(Clip::Rect(frame.clip));
        };
        let Some(definition) = self.definition(reference) else {
            return Ok(Clip::Unknown);
        };
        if !definition.has_tag_name("clipPath")
            || definition
                .attribute("clipPathUnits")
                .is_some_and(|units| units != "userSpaceOnUse")
            || definition.attribute("clip-path").is_some()
            || definition.attribute("style").is_some()
        {
            return Ok(Clip::Unknown);
        }
        let mut children = definition.children().filter(Node::is_element);
        let Some(child) = children.next() else {
            return Ok(Clip::Empty);
        };
        if children.next().is_some()
            || child.attribute("clip-path").is_some()
            || child.attribute("style").is_some()
            || child.attribute("display").is_some()
            || child.attribute("visibility").is_some()
        {
            return Ok(Clip::Unknown);
        }
        let (Some(a), Some(b)) = (transform(definition), transform(child)) else {
            return Ok(Clip::Unknown);
        };
        let frame = Frame {
            transform: frame.transform * a * b,
            ..frame
        };
        if child.has_tag_name("rect")
            && child.attribute("rx").is_none()
            && child.attribute("ry").is_none()
        {
            if let Some(rect) = frame.rect(child) {
                if let Some(rect) = frame.mapped_rect(rect)? {
                    return Ok(rect
                        .intersection(frame.clip)
                        .map_or(Clip::Empty, Clip::Rect));
                }
            }
        }
        let path = match child.tag_name().name() {
            "path" => parse_path(child),
            "polygon" => points(child, frame).map(|points| polygon_path(&points, true)),
            "rect" if child.attribute("rx").is_none() && child.attribute("ry").is_none() => frame
                .rect(child)
                .map(|rect| polygon_path(&geometry::corners(rect), true)),
            _ => None,
        };
        let rule = child
            .attribute("clip-rule")
            .or_else(|| definition.attribute("clip-rule"))
            .unwrap_or("nonzero");
        let (Some(path), Some(rule)) = (path, parse_fill_rule(rule)) else {
            return Ok(Clip::Unknown);
        };
        let path = frame.transform * geometry::close_for_fill(&path);
        Ok(Clip::Path(path, rule))
    }

    fn children(&self, node: Node<'_, '_>, frame: Frame) -> Result<InkExtent> {
        self.children_with_seed(node, frame, InkExtent::Empty)
    }

    fn children_with_seed(
        &self,
        node: Node<'_, '_>,
        frame: Frame,
        seed: InkExtent,
    ) -> Result<InkExtent> {
        let mut ink = InkUnion::default();
        ink.add(seed, frame.clip);
        for child in node.children().filter(Node::is_element) {
            crate::operation::check()?;
            let extent = self.node(child, frame)?;
            if extent == InkExtent::Unknown {
                if let Some(limit) = self.possible_child(child, frame)? {
                    self.search.record(child);
                    ink.add(extent, limit);
                }
            } else {
                ink.add(extent, frame.clip);
            }
        }
        Ok(ink.finish())
    }

    // Only actual hidden viewports and unfiltered image objects supply
    // a narrower outer bound for an otherwise unknown contributor.
    fn possible_child(&self, node: Node<'_, '_>, mut frame: Frame) -> Result<Option<Rect>> {
        if self.admitted(node, false)
            && matches!(node.tag_name().name(), "image" | "svg")
            && node.attribute("overflow") != Some("visible")
        {
            if let (Some(local), Some(rect)) = (transform(node), frame.rect(node)) {
                frame.transform *= local;
                if let Some(mapped) = frame.mapped_rect(rect)? {
                    return Ok(mapped.intersection(frame.clip));
                }
            }
        }
        Ok(Some(frame.clip))
    }

    fn node(&self, node: Node<'_, '_>, mut frame: Frame) -> Result<InkExtent> {
        use InkExtent::{Empty, Unknown};
        if matches!(
            node.tag_name().name(),
            "defs" | "title" | "desc" | "metadata" | "style"
        ) {
            return Ok(Empty);
        }
        if !self.admitted(node, false) || opacity(node, "opacity").is_none() {
            return Ok(Unknown);
        }
        if node.attribute("display") == Some("none") || opacity(node, "opacity") == Some(false) {
            return Ok(Empty);
        }
        if let Some(visibility) = node.attribute("visibility") {
            match visibility {
                "visible" => {}
                "hidden" | "collapse" if !node.children().any(|child| child.is_element()) => {
                    return Ok(Empty)
                }
                _ => return Ok(Unknown),
            }
        }
        let Some(transform) = transform(node) else {
            return Ok(Unknown);
        };
        frame.transform *= transform;
        if !frame.transform.is_finite() {
            return Ok(Unknown);
        }
        if frame.transform.determinant() == 0. {
            use crate::numeric::binary::units;
            let [a, b, c, d, _, _] = frame.transform.as_coeffs();
            return Ok(if units(a)? * units(d)? == units(b)? * units(c)? {
                Empty
            } else {
                Unknown
            });
        }
        let clip = self.clip(node, frame)?;
        match clip {
            Clip::Empty => return Ok(Empty),
            Clip::Unknown => return Ok(Unknown),
            Clip::Rect(rect) => frame.clip = rect,
            Clip::Path(_, _) => {}
        }
        if let Clip::Path(ref path, rule) = clip {
            match geometry::covers_rect(path, rule, frame.clip)? {
                Some(false) => return Ok(Empty),
                Some(true) => {}
                None => {
                    // Narrow by the clip's actual conic/path support; the
                    // resulting rectangle is only an outer bound at this step.
                    match geometry::filled_path(path, rule, frame.clip, self.search.precision)? {
                        InkExtent::Empty => return Ok(Empty),
                        InkExtent::Bounds(bounds) => {
                            frame.clip = bounds;
                            if node.has_tag_name("g") {
                                return self.clipped_children(node, frame, path, rule);
                            }
                        }
                        InkExtent::Unknown => return Ok(Unknown),
                    }
                }
            }
        }
        let ink = match node.tag_name().name() {
            "g" => self.children(node, frame)?,
            "svg" => self.viewport(node, frame)?,
            "image" if !self.search.masks.is_empty() => Unknown,
            "image" => self.image(node, frame)?,
            _ => self.shape(node, frame)?,
        };
        if let (Clip::Path(path, rule), InkExtent::Bounds(bounds)) = (clip, ink) {
            if let Some(inside) = geometry::covers_rect(&path, rule, bounds)? {
                return Ok(if inside { ink } else { Empty });
            }
            // A solid rectangular fill containing the entire actual clip
            // contributes exactly that clip. For partial path intersections
            // we cannot infer visible ink from the intersecting envelopes.
            if node.has_tag_name("rect")
                && axis_aligned(frame.transform)
                && node.attribute("rx").is_none()
                && node.attribute("ry").is_none()
                && self.paint(node, "fill") == Some(true)
                && self.paint(node, "stroke") == Some(false)
            {
                return geometry::filled_path(&path, rule, bounds, self.search.precision);
            }
            return Ok(Unknown);
        }
        Ok(ink)
    }

    fn clipped_children(
        &self,
        node: Node<'_, '_>,
        frame: Frame,
        path: &BezPath,
        rule: FillRule,
    ) -> Result<InkExtent> {
        let mut union = InkUnion::default();
        for child in node.children().filter(Node::is_element) {
            crate::operation::check()?;
            let ink = self.node(child, frame)?;
            let extent = if let InkExtent::Bounds(bounds) = ink {
                match geometry::covers_rect(path, rule, bounds)? {
                    Some(true) => ink,
                    Some(false) => InkExtent::Empty,
                    None if child.has_tag_name("rect")
                        && child.attribute("rx").is_none()
                        && child.attribute("ry").is_none()
                        && child.attribute("clip-path").is_none()
                        && transform(child)
                            .is_some_and(|local| axis_aligned(frame.transform * local))
                        && self.paint(child, "fill") == Some(true)
                        && self.paint(child, "stroke") == Some(false) =>
                    {
                        geometry::filled_path(path, rule, bounds, self.search.precision)?
                    }
                    None => InkExtent::Unknown,
                }
            } else {
                ink
            };
            let limit = if let InkExtent::Bounds(bounds) = ink {
                bounds
            } else {
                frame.clip
            };
            if extent == InkExtent::Unknown {
                self.search.record(child);
            }
            union.add(extent, limit);
        }
        Ok(union.finish())
    }

    fn viewport(&self, node: Node<'_, '_>, frame: Frame) -> Result<InkExtent> {
        let Some(rect) = frame.rect(node) else {
            return Ok(InkExtent::Unknown);
        };
        let Some(mapped) = frame.mapped_rect(rect)? else {
            return Ok(InkExtent::Unknown);
        };
        let clip = if node.attribute("overflow") == Some("visible") {
            frame.clip
        } else {
            let Some(clip) = mapped.intersection(frame.clip) else {
                return Ok(InkExtent::Empty);
            };
            clip
        };
        let Some((mapping, viewport)) = view_box(node, rect) else {
            return Ok(InkExtent::Unknown);
        };
        self.children(
            node,
            Frame {
                transform: frame.transform * mapping,
                viewport,
                clip,
            },
        )
    }

    fn image(&self, node: Node<'_, '_>, frame: Frame) -> Result<InkExtent> {
        let Some(rect) = frame.rect(node) else {
            return Ok(InkExtent::Unknown);
        };
        let Some(object) = frame.mapped_rect(rect)? else {
            return Ok(InkExtent::Unknown);
        };
        let Some(clip) = object.intersection(frame.clip) else {
            return Ok(InkExtent::Empty);
        };
        if node.attribute("preserveAspectRatio") != Some("none") {
            return Ok(InkExtent::Unknown);
        }
        let Some(href) = node
            .attribute("href")
            .filter(|value| value.starts_with("data:") && !value.contains('#'))
        else {
            return Ok(InkExtent::Unknown);
        };
        let (mime, bytes) = crate::composition::read_data_uri(href)?;
        // Native images are axis-aligned and never reflected. An arbitrary
        // foreign image transform's orientation cannot be inferred from its box.
        let [scale_x, skew_y, skew_x, scale_y, _, _] = frame.transform.as_coeffs();
        if scale_x <= 0. || scale_y <= 0. || skew_y != 0. || skew_x != 0. {
            return Ok(InkExtent::Unknown);
        }
        match mime.as_str() {
            "image/png" => {
                let rendering = if node.attribute("image-rendering") == Some("crisp-edges") {
                    ImageRendering::CrispEdges
                } else {
                    ImageRendering::Auto
                };
                crate::composition::png_alpha_ink(&bytes, object, clip, rendering)
            }
            "image/svg+xml" => {
                let source = std::str::from_utf8(&bytes).map_err(|error| {
                    Error::Render(format!("retained SVG image: {error}").into())
                })?;
                let document = Document::parse(source).map_err(|error| {
                    Error::Render(format!("retained SVG image: {error}").into())
                })?;
                let root = document.root_element();
                let size = |name: &str| {
                    root.attribute(name)?
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite() && *value > 0.)
                };
                let (Some(w), Some(h)) = (size("width"), size("height")) else {
                    return Ok(InkExtent::Unknown);
                };
                let source_box = Rect::new(0., 0., w, h)?;
                let transform = Affine::translate(Vec2::new(object.left(), object.top()))
                    * Affine::scale_non_uniform(object.width() / w, object.height() / h);
                svg_document_ink(
                    &document,
                    source_box,
                    transform,
                    clip,
                    false,
                    self.search,
                    InkExtent::Empty,
                )
            }
            _ => Ok(InkExtent::Unknown),
        }
    }

    fn shape(&self, node: Node<'_, '_>, frame: Frame) -> Result<InkExtent> {
        let (Some(fill), Some(stroke)) = (self.paint(node, "fill"), self.paint(node, "stroke"))
        else {
            return Ok(InkExtent::Unknown);
        };
        if !fill && !stroke {
            return Ok(InkExtent::Empty);
        }
        let pen = if stroke {
            let Some(pen) = pen(node, frame) else {
                return Ok(InkExtent::Unknown);
            };
            (pen.radius > 0.).then_some(pen)
        } else {
            None
        };
        if !self.search.masks.is_empty() {
            if pen.is_some() {
                return Ok(InkExtent::Unknown);
            }
            match node.tag_name().name() {
                "rect" if node.attribute("rx").is_none() && node.attribute("ry").is_none() => {
                    let Some(rect) = frame.rect(node) else {
                        return Ok(InkExtent::Unknown);
                    };
                    return geometry::masked_rectangle(
                        rect,
                        frame.transform,
                        frame.clip,
                        self.search.masks,
                    );
                }
                "polygon" | "polyline" | "path" | "line" => {}
                _ => return Ok(InkExtent::Unknown),
            }
        }
        match node.tag_name().name() {
            "circle" | "ellipse" => ellipse(node, frame, fill, pen.as_ref()),
            "rect" => rectangle(node, frame, fill, pen.as_ref()),
            "line" | "polyline" | "polygon" => {
                let Some(points) = points(node, frame) else {
                    return Ok(InkExtent::Unknown);
                };
                let path = polygon_path(&points, node.has_tag_name("polygon"));
                self.painted_path(
                    node,
                    frame,
                    &path,
                    fill && !node.has_tag_name("line"),
                    pen.as_ref(),
                )
            }
            "path" => {
                let Some(path) = parse_path(node) else {
                    return Ok(InkExtent::Unknown);
                };
                self.painted_path(node, frame, &path, fill, pen.as_ref())
            }
            _ => Ok(InkExtent::Unknown),
        }
    }

    fn painted_path(
        &self,
        node: Node<'_, '_>,
        frame: Frame,
        path: &BezPath,
        fill: bool,
        pen: Option<&Pen>,
    ) -> Result<InkExtent> {
        let mut ink = InkUnion::default();
        if fill {
            let Some(rule) = fill_rule(node, "fill-rule") else {
                return Ok(InkExtent::Unknown);
            };
            let path = frame.transform * geometry::close_for_fill(path);
            let fill = if self.search.masks.is_empty() {
                geometry::filled_path(&path, rule, frame.clip, self.search.precision)?
            } else {
                geometry::intersect_fill(&path, rule, frame.clip, self.search.masks)?
            };
            // A fill with unproved extrema is still enclosed by its full
            // actual path. A separately proven stroke may establish all of
            // the combined shape's extrema, even when the fill cancels.
            let limit =
                geometry::path_bounds(&path)?.and_then(|rect| rect.intersection(frame.clip));
            if let Some(limit) = limit {
                ink.add(fill, limit);
            } else if fill != InkExtent::Empty {
                ink.add(fill, frame.clip);
            }
        }
        if let Some(pen) = pen {
            ink.add(linear_path_stroke(path.iter(), pen, frame)?, frame.clip);
        }
        Ok(ink.finish())
    }

    fn admitted(&self, node: Node<'_, '_>, root: bool) -> bool {
        let container = matches!(node.tag_name().name(), "g" | "svg");
        node.attributes().all(|attr| match attr.name() {
            "class" | "aria-label" | "data-missing-semantics" => self.native,
            "style" => {
                // Native isolated opacity groups keep source-over alpha;
                // the separate opacity attribute controls their support.
                (self.native && matches!(attr.value(), "vector-effect:none" | "isolation:isolate;"))
                    || (root && forced_image_size(node, attr.value()))
            }
            "id"
            | "transform"
            | "opacity"
            | "clip-path"
            | "display"
            | "visibility"
            | "width"
            | "height"
            | "x"
            | "y"
            | "viewBox"
            | "preserveAspectRatio"
            | "overflow"
            | "version"
            | "role" => true,
            "fill" | "fill-opacity" | "fill-rule" | "stroke" | "stroke-opacity"
            | "stroke-width" | "stroke-linecap" | "stroke-linejoin" | "stroke-miterlimit"
            | "stroke-dasharray" | "stroke-dashoffset" | "rx" | "ry" | "cx" | "cy" | "r" | "x1"
            | "x2" | "y1" | "y2" | "d" | "points" | "href" | "image-rendering" => !container,
            _ => false,
        })
    }
}

fn ellipse(node: Node<'_, '_>, frame: Frame, fill: bool, pen: Option<&Pen>) -> Result<InkExtent> {
    let Some(center) = frame.point(node, "cx", "cy") else {
        return Ok(InkExtent::Unknown);
    };
    let radii = if node.has_tag_name("circle") {
        let Some(r) = frame.length(node, "r", 0., 2) else {
            return Ok(InkExtent::Unknown);
        };
        (r, r)
    } else {
        let (Some(rx), Some(ry)) = (
            frame.length(node, "rx", 0., 0),
            frame.length(node, "ry", 0., 1),
        ) else {
            return Ok(InkExtent::Unknown);
        };
        (rx, ry)
    };
    if radii.0 <= 0. || radii.1 <= 0. {
        return Ok(InkExtent::Empty);
    }
    if let Some(pen) = pen {
        if radii.0.to_bits() != radii.1.to_bits() || !pen.dash.is_empty() {
            return Ok(InkExtent::Unknown);
        }
        let outer = (radii.0 + pen.radius, radii.1 + pen.radius);
        let inner = (!fill).then_some((radii.0 - pen.radius, radii.1 - pen.radius));
        geometry::ellipse_band(center, outer, inner, frame.transform, frame.clip)
    } else if fill {
        geometry::ellipse_band(center, radii, None, frame.transform, frame.clip)
    } else {
        Ok(InkExtent::Empty)
    }
}

fn rectangle(node: Node<'_, '_>, frame: Frame, fill: bool, pen: Option<&Pen>) -> Result<InkExtent> {
    let Some(rect) = frame.rect(node) else {
        return Ok(InkExtent::Unknown);
    };
    if rect.width() == 0. || rect.height() == 0. {
        return Ok(InkExtent::Empty);
    }
    let (Some(rx), Some(ry)) = (
        frame.length(node, "rx", 0., 0),
        frame.length(node, "ry", 0., 1),
    ) else {
        return Ok(InkExtent::Unknown);
    };
    let rx = if node.attribute("rx").is_none() {
        ry
    } else {
        rx
    }
    .min(rect.width() / 2.);
    let ry = if node.attribute("ry").is_none() {
        rx
    } else {
        ry
    }
    .min(rect.height() / 2.);
    if rx < 0. || ry < 0. {
        return Ok(InkExtent::Unknown);
    }
    if rx == 0. || ry == 0. {
        let mut ink = if fill {
            geometry::rectangle(rect, frame.transform, frame.clip)?
        } else {
            InkExtent::Empty
        };
        if let Some(pen) = pen {
            ink = ink.union(geometry::linear_stroke(
                &geometry::corners(rect),
                true,
                pen,
                frame.transform,
                frame.clip,
            )?);
        }
        Ok(ink)
    } else if rx.to_bits() == ry.to_bits() {
        geometry::rounded_rectangle(rect, rx, fill, pen, frame.transform, frame.clip)
    } else {
        Ok(InkExtent::Unknown)
    }
}

// ImageAsset freezes the author's concrete viewport by appending these
// declarations. They do not change any of the source's paint attributes.
fn forced_image_size(node: Node<'_, '_>, value: &str) -> bool {
    let (Some(w), Some(h)) = (node.attribute("width"), node.attribute("height")) else {
        return false;
    };
    value == format!(";width:{w}px !important;height:{h}px !important;")
}

fn svg_document_ink(
    document: &Document<'_>,
    viewport: Rect,
    placement: Affine,
    clip: Rect,
    native: bool,
    search: &Search<'_>,
    seed: InkExtent,
) -> Result<InkExtent> {
    let Some(clip) = (if axis_aligned(placement) {
        map_rect(viewport, placement)?.intersection(clip)
    } else {
        match geometry::rectangle(viewport, placement, clip)? {
            InkExtent::Bounds(bounds) => Some(bounds),
            other => return Ok(other),
        }
    }) else {
        return Ok(InkExtent::Empty);
    };
    let root = document.root_element();
    let drawing = Drawing {
        document,
        native,
        search,
    };
    if !root.has_tag_name("svg")
        || !drawing.admitted(root, true)
        || document.descendants().any(|node| {
            node.has_tag_name("style")
                && !(native && node.text() == Some(super::svg_backend::NATIVE_STROKE_STYLE))
        })
    {
        search.record(root);
        return Ok(InkExtent::Unknown);
    }
    if root.attribute("display") == Some("none") || opacity(root, "opacity") == Some(false) {
        return Ok(InkExtent::Empty);
    }
    if root.attribute("clip-path").is_some()
        || root.attribute("visibility").is_some()
        || root.attribute("transform").is_some()
        || opacity(root, "opacity").is_none()
    {
        return Ok(InkExtent::Unknown);
    }
    let source = viewport;
    let Some((transform, viewport)) = view_box(root, viewport) else {
        return Ok(InkExtent::Unknown);
    };
    // The inverse of an oblique clip is a polygon. Its bounding box
    // can prove that the source viewport does not cut any contributing
    // paths; otherwise a second, nonrectangular clip would be required.
    if !axis_aligned(placement) {
        let local = placement
            .inverse()
            .transform_rect_bbox(kurbo::Rect::from_origin_size(
                (clip.left(), clip.top()),
                (clip.width(), clip.height()),
            ));
        let region = Rect::new(local.x0, local.y0, local.width(), local.height())?;
        if !source.contains(region) {
            // Check source support in its own frame, before page masks.
            let local_search = Search {
                masks: &[],
                precision: search.precision,
                issue: std::cell::RefCell::new(None),
            };
            let local_drawing = Drawing {
                search: &local_search,
                ..drawing
            };
            match local_drawing.children(
                root,
                Frame {
                    transform,
                    viewport,
                    clip: region,
                },
            )? {
                InkExtent::Empty => return Ok(InkExtent::Empty),
                InkExtent::Bounds(b) if source.contains(b) => {}
                _ => return Ok(InkExtent::Unknown),
            }
        }
    }
    drawing.children_with_seed(
        root,
        Frame {
            transform: placement * transform,
            viewport,
            clip,
        },
        seed,
    )
}

pub(crate) fn projected_svg_ink(
    source: &str,
    viewport: Rect,
    placement: Affine,
    clip: Rect,
    masks: &[geometry::ClipPath],
) -> Result<InkExtent> {
    let document = Document::parse(source)
        .map_err(|error| Error::Render(format!("retained SVG: {error}").into()))?;
    let search = Search {
        masks,
        precision: Precision::Continuous,
        issue: std::cell::RefCell::new(None),
    };
    svg_document_ink(
        &document,
        viewport,
        placement,
        clip,
        false,
        &search,
        InkExtent::Empty,
    )
}

pub(crate) fn svg_ink(
    source: &str,
    viewport: Rect,
    clip: Rect,
    native: bool,
    precision: Precision,
    seed: InkExtent,
) -> Result<InkExtent> {
    let document = Document::parse(source)
        .map_err(|error| Error::Render(format!("visible ink SVG: {error}").into()))?;
    let search = Search {
        masks: &[],
        precision,
        issue: std::cell::RefCell::new(None),
    };
    let extent = svg_document_ink(
        &document,
        viewport,
        Affine::IDENTITY,
        clip,
        native,
        &search,
        seed,
    )?;
    if extent == InkExtent::Unknown && precision == Precision::OutwardQuantum {
        let issue = search
            .issue
            .into_inner()
            .unwrap_or_else(|| "frozen scene".to_owned());
        Err(Error::Render(format!("cannot determine actual visible ink for {issue}; use an explicit rectangle or pixel coverage").into()))
    } else {
        Ok(extent)
    }
}
