use super::Pixel;
use crate::{
    output::PublicationPaint as Paint,
    style::{ColorStop, SpreadMode},
    Color, Error, Result,
};
use kurbo::{Affine, BezPath, Point, Shape};

fn straight(c: Color) -> Pixel {
    [
        f64::from(c.red()) / 255.,
        f64::from(c.green()) / 255.,
        f64::from(c.blue()) / 255.,
        c.get_alpha(),
    ]
}

fn premultiply([r, g, b, a]: Pixel) -> Pixel {
    [r * a, g * a, b * a, a]
}

pub(super) use crate::render::pixel_field::color_to_premul as solid;

pub(super) fn sampler<'a>(
    paint: &'a Paint,
    path: &BezPath,
    map: Affine,
) -> Result<impl Fn(Point) -> Pixel + 'a> {
    let mut local = map;
    match *paint {
        Paint::Linear {
            user_space,
            transform,
            ..
        }
        | Paint::Radial {
            user_space,
            transform,
            ..
        } => {
            if !user_space {
                let b = path.bounding_box();
                local *= Affine::translate((b.x0, b.y0))
                    * Affine::scale_non_uniform(b.width(), b.height());
            }
            if let Some(t) = transform {
                local *= Affine::new(t.coeffs());
            }
        }
        Paint::Hatch {
            transform,
            origin,
            angle,
            ..
        } => {
            if let Some(t) = transform {
                local *= Affine::new(t.coeffs());
            }
            local *= Affine::translate(origin) * Affine::rotate(angle.to_radians());
        }
        Paint::Solid(_) => {}
        Paint::Tile(_) => unreachable!("tile paint has its own cell plan"),
    }
    let inverse = local.inverse();
    if !inverse.is_finite() {
        return Err(Error::Render("singular local paint transform".into()));
    }
    Ok(move |point: Point| {
        let p = inverse * point;
        match *paint {
            Paint::Solid(color) => solid(color),
            Paint::Linear {
                start,
                end,
                ref stops,
                spread,
                ..
            } => {
                let axis = Point::from(end) - Point::from(start);
                let t = if axis.hypot2() == 0. {
                    1.
                } else {
                    (p - Point::from(start)).dot(axis) / axis.hypot2()
                };
                gradient(t, spread, stops)
            }
            Paint::Radial {
                center,
                focus,
                radius,
                ref stops,
                spread,
                ..
            } => {
                let center = Point::from(center);
                let mut focus = focus.map_or(center, Point::from);
                if focus.distance(center) >= radius {
                    focus = center + (focus - center).normalize() * (radius * 0.999_999);
                }
                let v = center - focus;
                let q = p - focus;
                let dot = q.dot(v);
                let coefficient = radius * radius - v.hypot2();
                let root = (dot * dot + q.hypot2() * coefficient).sqrt();
                let t = if dot > 0. {
                    q.hypot2() / (root + dot)
                } else {
                    (root - dot) / coefficient
                };
                gradient(t, spread, stops)
            }
            Paint::Hatch {
                color,
                background,
                spacing,
                width,
                ..
            } => {
                let mut ink = background.map_or([0.; 4], solid);
                if (p.y.rem_euclid(spacing) - spacing / 2.).abs() < width / 2. {
                    crate::render::raster::over(&mut ink, solid(color));
                }
                ink
            }
            Paint::Tile(_) => unreachable!(),
        }
    })
}

fn gradient(t: f64, spread: SpreadMode, stops: &[ColorStop]) -> Pixel {
    let t = match spread {
        SpreadMode::Pad => t.clamp(0., 1.),
        SpreadMode::Repeat => t.rem_euclid(1.),
        SpreadMode::Reflect => 1. - (t.rem_euclid(2.) - 1.).abs(),
    };
    let i = stops.partition_point(|s| s.offset() <= t);
    if i == 0 {
        return solid(stops[0].color());
    }
    if i == stops.len() {
        return solid(stops[i - 1].color());
    }
    let (low, high) = (stops[i - 1], stops[i]);
    let weight = (t - low.offset()) / (high.offset() - low.offset());
    let low = straight(low.color());
    let high = straight(high.color());
    premultiply(std::array::from_fn(|i| {
        low[i] * (1. - weight) + high[i] * weight
    }))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "source indices are clamped to admitted image dimensions"
)]
pub(super) fn image(
    rgba: &[u8],
    width: usize,
    height: usize,
    nearest: bool,
    point: Point,
) -> Pixel {
    let read = |x: f64, y: f64| {
        let x = x.clamp(0., (width - 1) as f64) as usize;
        let y = y.clamp(0., (height - 1) as f64) as usize;
        let i = (y * width + x) * 4;
        premultiply(std::array::from_fn(|c| f64::from(rgba[i + c]) / 255.))
    };
    let (x, y) = (point.x * width as f64, point.y * height as f64);
    crate::render::raster::sample_image(x, y, nearest, read)
}
