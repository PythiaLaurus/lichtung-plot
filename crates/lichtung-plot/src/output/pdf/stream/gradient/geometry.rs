//! Map the paint frame independently of the path and its pen.
use super::{numbers, Pass};
use crate::{
    coordinates::Affine2D,
    output::pdf::writer::{types::FunctionShadingType, writers::FunctionShading, Name},
    style::{ColorStop, LineJoin, SpreadMode},
    Error, Result,
};

type Point = (f64, f64);

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Linear {
        start: Point,
        end: Point,
    },
    Radial {
        center: Point,
        radius: f64,
        focus: Point,
    },
}

impl Axis {
    pub(super) fn radial(center: Point, radius: f64, focus: Option<Point>) -> Self {
        let mut focus = focus.unwrap_or(center);
        let dx = focus.0 - center.0;
        let dy = focus.1 - center.1;
        let distance = dx.hypot(dy);
        // Match the frozen picker for a focus on or outside the circle.
        if distance >= radius {
            let scale = radius * 0.999_999 / distance;
            focus = (center.0 + dx * scale, center.1 + dy * scale);
        }
        Self::Radial {
            center,
            radius,
            focus,
        }
    }

    #[expect(
        clippy::float_cmp,
        reason = "integer period: preserve the exact original endpoint"
    )]
    fn at(self, t: f64) -> Point {
        let (from, to) = match self {
            Self::Linear { start, end } => (start, end),
            Self::Radial { center, focus, .. } => (focus, center),
        };
        if t == 1. {
            return to;
        }
        (from.0 + t * (to.0 - from.0), from.1 + t * (to.1 - from.1))
    }

    // MuPDF tessellates a concentric radial shading starting on the
    // horizontal diameter. At some zooms its last sector misses a whole
    // scanline there. Choose the vertical diameter as the seam instead.
    // Rotation by an exact quarter-turn needs only swaps and sign changes:
    // (x, y) -> (-y, x), with the inverse absorbed by the pattern matrix.
    // Both the colour and opacity shadings use this same basis.
    fn shading_frame(self, matrix: [f64; 6]) -> (Self, [f64; 6]) {
        if let Self::Radial {
            center,
            focus,
            radius,
        } = self
        {
            if center == focus {
                let center = (-center.1, center.0);
                let [xx, yx, xy, yy, tx, ty] = matrix;
                return (
                    Self::Radial {
                        center,
                        focus: center,
                        radius,
                    },
                    [-xy, -yy, xx, yx, tx, ty],
                );
            }
        }
        (self, matrix)
    }

    fn parameter(self, point: Point) -> f64 {
        match self {
            Self::Linear { start, end } => {
                let (dx, dy) = (end.0 - start.0, end.1 - start.1);
                ((point.0 - start.0) * dx + (point.1 - start.1) * dy) / (dx * dx + dy * dy)
            }
            Self::Radial {
                center,
                focus,
                radius,
            } => {
                // Positive solution for the nested circle through point.
                let (dx, dy) = (center.0 - focus.0, center.1 - focus.1);
                let (px, py) = (point.0 - focus.0, point.1 - focus.1);
                let dot = px * dx + py * dy;
                let norm = px * px + py * py;
                let coeff = radius * radius - (dx * dx + dy * dy);
                let root = (dot * dot + norm * coeff).sqrt();
                if dot > 0. {
                    norm / (root + dot)
                } else {
                    (root - dot) / coeff
                }
            }
        }
    }
}

pub(super) struct Geometry {
    axis: Axis,
    pub(super) bounds: [f64; 4],
    pub(super) matrix: [f64; 6],
    pub(super) domain: [f64; 2],
}

impl Geometry {
    pub(super) fn new(
        axis: Axis,
        object: kurbo::Rect,
        user_space: bool,
        transform: Option<Affine2D>,
        pass: Pass<'_>,
        spread: SpreadMode,
        stops: &[ColorStop],
    ) -> Result<Self> {
        let mut map = transform.unwrap_or_else(Affine2D::identity);
        if !user_space {
            map = map.then(Affine2D::matrix(
                object.width(),
                0.,
                0.,
                object.height(),
                object.x0,
                object.y0,
            )?)?;
        }
        let inverse = map
            .inverse()
            .ok_or_else(|| Error::Render("non-invertible PDF gradient transform".into()))?;
        // Only the Form envelope includes the cap and miter reach. The
        // gradient itself uses the tight, unstroked Bézier extrema.
        let extent = match pass {
            Pass::Fill(_) => object,
            Pass::Stroke(pen) => {
                let miter = if pen.join == LineJoin::Miter {
                    pen.miter_limit
                } else {
                    1.
                };
                let reach = pen.width * 0.5 * miter.max(std::f64::consts::SQRT_2);
                object.inflate(reach, reach)
            }
        };
        let bounds = numbers([extent.x0, extent.y0, extent.x1, extent.y1])?;
        let domain = if spread == SpreadMode::Pad {
            // An abrupt jump exactly at an endpoint needs a nonzero
            // exterior interval: PDF Extend repeats the adjacent limit.
            let before = matches!(axis, Axis::Linear { .. }) && stops[1].offset() == 0.;
            let after = stops[stops.len() - 2].offset() >= 1.;
            [if before { -1. } else { 0. }, if after { 2. } else { 1. }]
        } else {
            periods(axis, inverse, bounds)?
        };
        let (axis, matrix) = axis.shading_frame(numbers(map.coeffs())?);
        Ok(Self {
            axis,
            bounds,
            matrix,
            domain,
        })
    }

    pub(super) fn write(&self, shading: &mut FunctionShading<'_>) -> Result<()> {
        let [low, high] = self.domain;
        let (x0, y0) = self.axis.at(low);
        let (x1, y1) = self.axis.at(high);
        shading.insert(Name(b"Domain")).array().items(self.domain);
        match self.axis {
            Axis::Linear { .. } => {
                shading.shading_type(FunctionShadingType::Axial);
                shading
                    .insert(Name(b"Coords"))
                    .array()
                    .items(numbers([x0, y0, x1, y1])?);
            }
            Axis::Radial { radius, .. } => {
                shading.shading_type(FunctionShadingType::Radial);
                shading.insert(Name(b"Coords")).array().items(numbers([
                    x0,
                    y0,
                    0.,
                    x1,
                    y1,
                    radius * high,
                ])?);
            }
        }
        Ok(())
    }
}

// Linear extrema occur at corners. Radial sublevel sets are nested
// disks, so the largest corner parameter covers the entire rectangle.
fn periods(
    axis: Axis,
    inverse: Affine2D,
    [left, top, right, bottom]: [f64; 4],
) -> Result<[f64; 2]> {
    let mut low = if matches!(axis, Axis::Radial { .. }) {
        0.
    } else {
        f64::INFINITY
    };
    let mut high = f64::NEG_INFINITY;
    for x in [left, right] {
        for y in [top, bottom] {
            let t = axis.parameter(inverse.apply((x, y)));
            numbers([t])?;
            low = low.min(t.floor());
            high = high.max(t.ceil());
        }
    }
    if high <= low
        || high - low > f64::from(super::MAX_INTERVALS)
        || low.abs().max(high.abs()) > f64::from(i32::MAX)
    {
        return Err(Error::Render(
            "PDF gradient exceeds the supported range of spread periods".into(),
        ));
    }
    Ok([low, high])
}
