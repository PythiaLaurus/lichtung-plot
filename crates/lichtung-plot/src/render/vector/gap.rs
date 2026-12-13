//! Anchor paints to the uncut device operand before cutting either pen.
use super::{gap_dash_svg, Affine2D, CanonicalSvgPaint as Paint, CanonicalSvgStroke, LineCap};
use crate::{elements::Path2D, Error, Result};

/// One reservation owner across the entire effect list. Count the
/// effective pen before geometry, clipping or a full cut can remove it.
#[derive(Default)]
pub(crate) struct GapStroke {
    present: bool,
}

impl GapStroke {
    pub(crate) fn require(&self) -> Result<()> {
        if self.present {
            Ok(())
        } else {
            Err(Error::Render(
                "pathtext gap requires a carrier stroke in the effective passes".into(),
            ))
        }
    }
}

impl CanonicalSvgStroke {
    pub(crate) fn needs_object_box(&self) -> bool {
        self.paint.object_relative() || self.gap_paint.as_ref().is_some_and(Paint::object_relative)
    }

    /// Rotate the original cycle, never the cut one. Both passes are
    /// standalone, in the same order as uncut SVG and exact picking.
    pub(crate) fn visit_gap_pens(
        &self,
        printed: &Path2D,
        owner: &mut GapStroke,
        mut visit: impl FnMut(&Self) -> Result<()>,
    ) -> Result<()> {
        if self.width <= 0. {
            return Ok(());
        }
        let main_visible = self.paint.visible();
        let gap_visible = self.gap_paint.as_ref().is_some_and(Paint::visible);
        owner.present |= main_visible || gap_visible;
        let bounds = if self.needs_object_box() {
            Some(printed.bounds().ok_or_else(|| {
                Error::Render("pathtext gap cannot measure the original gradient box".into())
            })?)
        } else {
            None
        };
        if self.gap_paint.is_none() && bounds.is_none() {
            if main_visible {
                visit(self)?;
            }
            return Ok(());
        }
        let mut main = self.clone();
        if let Some(mut paint) = main.gap_paint.take() {
            if gap_visible && paint.anchor(bounds)? {
                let (array, phase) = self
                    .dasharray
                    .as_deref()
                    .and_then(|a| gap_dash_svg(a, self.dashoffset))
                    .ok_or_else(|| {
                        Error::Render(
                            "pathtext gap cannot preserve the complementary dash cycle".into(),
                        )
                    })?;
                visit(&Self {
                    paint,
                    width: self.width,
                    dasharray: Some(array),
                    dashoffset: phase,
                    gap_paint: None,
                    cap: LineCap::Butt,
                    join: self.join,
                    miter_limit: self.miter_limit,
                })?;
            }
        }
        if main_visible && main.paint.anchor(bounds)? {
            visit(&main)?;
        }
        Ok(())
    }
}

impl Paint {
    fn object_relative(&self) -> bool {
        matches!(
            self,
            Self::Linear {
                user_space: false,
                ..
            } | Self::Radial {
                user_space: false,
                ..
            }
        )
    }

    fn visible(&self) -> bool {
        match self {
            Self::Solid(c) => c.get_alpha() > 0.,
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => {
                stops.iter().any(|s| s.color().get_alpha() > 0.)
            }
            Self::Hatch {
                color, background, ..
            } => color.get_alpha() > 0. || background.is_some_and(|c| c.get_alpha() > 0.),
            Self::Tile { .. } => true,
        }
    }

    // Map gradient coordinates through their own matrix first, then
    // through the tight unstroked box. Keep the radial circle and focal
    // point in the original (possibly skewed) frame.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "check the raster device's f32 frame"
    )]
    fn anchor(&mut self, bounds: Option<(f64, f64, f64, f64)>) -> Result<bool> {
        if matches!(self, Self::Radial {user_space: false, r, ..}
            if *r as f32 <= 0. || !(*r as f32).is_finite())
        {
            return Err(Error::Render(
                "pathtext gap cannot preserve a radial gradient radius outside raster precision"
                    .into(),
            ));
        }
        let (user_space, transform, stops) = match self {
            Self::Linear {
                user_space,
                transform,
                stops,
                ..
            }
            | Self::Radial {
                user_space,
                transform,
                stops,
                ..
            } if !*user_space => (user_space, transform, stops),
            _ => return Ok(true),
        };
        let (left, top, right, bottom) = bounds.expect("original object box");
        if right <= left || bottom <= top {
            // usvg resolves a single stop to a solid *before* checking
            // the box; SVG and picking discard the object gradient.
            if stops.len() == 1 {
                return Err(Error::Render("pathtext gap cannot reconcile raster and pick coverage of a single-stop gradient on a degenerate object box".into()));
            }
            return Ok(false);
        }
        let unsupported = || {
            Error::Render("pathtext gap cannot preserve the original gradient transform or object box at device precision".into())
        };
        let matrix = transform.unwrap_or_default();
        let frame = Affine2D::matrix(right - left, 0., 0., bottom - top, left, top)
            .map_err(|_| unsupported())?;
        let anchored = matrix.then(frame).map_err(|_| unsupported())?;
        let [a, b, c, d, tx, ty] = anchored.coeffs().map(|v| v as f32);
        let det = a * d - b * c;
        if matrix.inverse().is_none()
            || anchored.inverse().is_none()
            || right as f32 <= left as f32
            || bottom as f32 <= top as f32
            || !det.is_finite()
            || det == 0.
            || !tx.is_finite()
            || !ty.is_finite()
        {
            return Err(unsupported());
        }
        *user_space = true;
        *transform = Some(anchored);
        Ok(true)
    }

    /// Multiple overlapping operands can share one group opacity only
    /// when opacity is constant everywhere in the paint.
    pub(crate) fn stroke_opacity(&self) -> Result<f64> {
        match self {
            Self::Solid(c) => return Ok(c.get_alpha()),
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => {
                let alpha = stops[0].color().get_alpha();
                if stops
                    .iter()
                    .all(|s| s.color().get_alpha().to_bits() == alpha.to_bits())
                {
                    return Ok(alpha);
                }
            }
            Self::Hatch { .. } | Self::Tile { .. } => (),
        }
        Err(Error::Render("native pathtext gap cannot composite a pattern or varying gradient alpha once across separate curved dash operands".into()))
    }

    pub(crate) fn make_opaque(&mut self) -> Result<()> {
        match self {
            Self::Solid(c) => *c = c.with_alpha(1.),
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => {
                for s in stops {
                    *s = crate::style::ColorStop::new(s.offset(), s.color().with_alpha(1.))?;
                }
            }
            _ => unreachable!("constant stroke opacity checked"),
        }
        Ok(())
    }
}
