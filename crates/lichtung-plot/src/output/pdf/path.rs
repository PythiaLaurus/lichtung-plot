//! Emit the frozen curves directly. PDF has only cubic Beziers, so a quadratic
//! uses its exactly degree-elevated cubic; arcs use the core's path conversion.
use kurbo::{PathEl, Point};

use super::{numbers, writer::Content};
use crate::output::{PublicationPath, PublicationStroke};
use crate::style::{FillRule, LineCap, LineJoin};
use crate::{coordinates::Affine2D, layout::Rect, Result};

pub(super) fn contours(out: &mut Content, path: &PublicationPath) -> Result<()> {
    mapped_contours(out, path, Affine2D::identity(), None)
}

// Apply page transforms while coordinates still have binary64 precision.
// A large placement translation and its scaled local coordinate can almost
// cancel. Multiplying them in a reader's binary32 CTM loses the visible edge.
pub(super) fn mapped_contours(
    out: &mut Content,
    path: &PublicationPath,
    transform: Affine2D,
    clip: Option<Rect>,
) -> Result<()> {
    let map = kurbo::Affine::new(transform.coeffs());
    let mut curves = path.curves();
    curves.apply_affine(map);
    if let Some(clip) = clip {
        bound_rectangle(&mut curves, clip);
    }
    let mut start = Point::ZERO;
    let mut current = start;
    for elem in curves.iter() {
        crate::operation::checkpoint()?;
        match elem {
            PathEl::MoveTo(p) => {
                out.op("m").operands(numbers([p.x, p.y])?);
                start = p;
                current = p;
            }
            PathEl::LineTo(p) => {
                out.op("l").operands(numbers([p.x, p.y])?);
                current = p;
            }
            PathEl::QuadTo(ctrl, p) => {
                cubic(out, current.lerp(ctrl, 2. / 3.), p.lerp(ctrl, 2. / 3.), p)?;
                current = p;
            }
            PathEl::CurveTo(a, b, p) => {
                cubic(out, a, b, p)?;
                current = p;
            }
            PathEl::ClosePath => {
                out.close_path();
                current = start;
            }
        }
    }
    Ok(())
}

// Some readers lose the *near* edge when computing the width of a
// rectangle with a very distant far edge. Limit only axis-aligned fill
// and clip rectangles, leaving one viewport of bleed so no new edge can
// coincide with a visible edge. Never alter a pen, a curve or a hole.
#[expect(
    clippy::float_cmp,
    reason = "only exactly axis-aligned rectangles may be shortened"
)]
fn bound_rectangle(curves: &mut kurbo::BezPath, clip: Rect) {
    use PathEl::{ClosePath, LineTo, MoveTo};
    let [MoveTo(a), LineTo(b), LineTo(c), LineTo(d), ClosePath] = curves.elements_mut() else {
        return;
    };
    if !((a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y)
        || (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x))
    {
        return;
    }
    let left = clip.left() - clip.width();
    let top = clip.top() - clip.height();
    let right = clip.left() + 2. * clip.width();
    let bottom = clip.top() + 2. * clip.height();
    for corner in [a, b, c, d] {
        if corner.is_finite() {
            corner.x = corner.x.clamp(left, right);
            corner.y = corner.y.clamp(top, bottom);
        }
    }
}

fn cubic(out: &mut Content, a: Point, b: Point, p: Point) -> Result<()> {
    out.op("c")
        .operands(numbers([a.x, a.y, b.x, b.y, p.x, p.y])?);
    Ok(())
}

pub(super) fn fill(out: &mut Content, rule: FillRule) {
    match rule {
        FillRule::NonZero => out.fill_nonzero(),
        FillRule::EvenOdd => out.fill_even_odd(),
    };
}

pub(super) fn clip(out: &mut Content, rule: FillRule) {
    match rule {
        FillRule::NonZero => out.clip_nonzero(),
        FillRule::EvenOdd => out.clip_even_odd(),
    }
    .end_path();
}

pub(super) fn pen(out: &mut Content, style: &PublicationStroke) -> Result<()> {
    let [width, limit, offset] = numbers([style.width, style.miter_limit, style.dash_offset])?;
    out.op("w").operand(width);
    out.op("M").operand(limit);
    out.op("J").operand(match style.cap {
        LineCap::Butt => 0,
        LineCap::Round => 1,
        LineCap::Square => 2,
    });
    out.op("j").operand(match style.join {
        LineJoin::Miter => 0,
        LineJoin::Round => 1,
        LineJoin::Bevel => 2,
    });
    if !style.dashes.is_empty() {
        let mut op = out.op("d");
        {
            let mut pattern = op.obj().array();
            for &dash in &style.dashes {
                pattern.item(numbers([dash])?[0]);
            }
        }
        op.operand(offset);
    }
    Ok(())
}
