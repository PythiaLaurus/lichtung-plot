//! A `before` matrix acts in the author's frame. When positions change by
//! C(p) = S p + o, express the same action in the new frame as C A C⁻¹.
//! The post-projection `after` chain is already in CSS pixels.
use super::{convert::Plan, Frame, Pair, Space, Transform2D, Unit};
use crate::{coordinates::Affine2D, Error, Result};

pub(super) fn capture(transform: &mut Transform2D, axes: Frame, reference: [Option<&Unit>; 2]) {
    if transform.has_before() {
        for i in 0..2 {
            if axes[i] == Space::Data && transform.before_units[i].is_none() {
                transform.before_units[i] = reference[i].cloned();
            }
        }
    }
}

impl Plan<'_> {
    pub(super) fn transform(&self, transform: &mut Transform2D, axes: Frame) -> Result<()> {
        if self.training.is_some() || !transform.has_before() {
            return Ok(());
        }
        let refs: &Pair = &transform.before_units;
        let points = self.mapping(axes, refs, false)?;
        if points.iter().all(Option::is_none) {
            return Ok(());
        }
        if points.iter().flatten().any(|c| !c.is_affine()) {
            return Err(Error::Data("before transform requires affine units".into()));
        }
        let delta = self.mapping(axes, refs, true)?;
        let (sx, sy) = super::convert::pair(&delta, (1., 1.))?;
        let (ox, oy) = super::convert::pair(&points, (0., 0.))?;
        transform.map_before(&|matrix| {
            let [a, b, c, d, tx, ty] = matrix.coeffs();
            let b = if b == 0. { 0. } else { b * (sy / sx) };
            let c = if c == 0. { 0. } else { c * (sx / sy) };
            let (x, y) = super::convert::pair(&delta, (tx, ty))?;
            Affine2D::matrix(
                a,
                b,
                c,
                d,
                x + (1. - a) * ox - c * oy,
                y + (1. - d) * oy - b * ox,
            )
        })
    }
}
