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
        crate::output::page::bound_rectangle(&mut curves, clip);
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
