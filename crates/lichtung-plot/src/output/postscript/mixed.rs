//! Replay only the intersecting prefix into bounded tiles. Keep premultiplied
//! binary64 samples until all groups close; holes never acquire a background.
mod cell;
mod paint;
use super::{
    plan::{outline, Ink},
    writer::Stream,
    Mark, Source,
};
use crate::{
    composition::ImageRendering,
    layout::{Rect, RootSize},
    output::PngSizing,
    render::{
        pixel_field::allocate_rgba8_buffer,
        raster::{blend_over, over, sample_byte},
    },
    style::{BlendMode, FillRule, OpaqueColor},
    Error, Result,
};
use kurbo::{Affine, BezPath, PathEl, Point, Shape};
use resvg::{tiny_skia as sk, usvg};

type Pixel = [f64; 4];
const TILE: u32 = 256;

struct Tile {
    size: sk::IntSize,
    css_to_pixel: Affine,
    bounds: Rect,
}

impl Stream {
    pub fn patch(
        &mut self,
        bounds: Rect,
        dpi: f64,
        matte: Option<OpaqueColor>,
        prefix: &[Mark<'_>],
        marks: &[Mark<'_>],
    ) -> Result<()> {
        let (w, h) = RootSize::css(bounds.width(), bounds.height())
            .raster_dimensions(PngSizing::Dpi(dpi))?;
        let (w, h, mut rgba) = allocate_rgba8_buffer(w.max(1) as usize, h.max(1) as usize)?;
        let sx = f64::from(w) / bounds.width();
        let sy = f64::from(h) / bounds.height();
        let background = matte.map_or([0.; 4], |m| paint::solid(m.into()));
        for y in (0..h).step_by(TILE as usize) {
            for x in (0..w).step_by(TILE as usize) {
                crate::operation::checkpoint()?;
                let size = sk::IntSize::from_wh((w - x).min(TILE), (h - y).min(TILE))
                    .expect("nonempty tile");
                let area = Rect::new(
                    bounds.left() + f64::from(x) / sx,
                    bounds.top() + f64::from(y) / sy,
                    f64::from(size.width()) / sx,
                    f64::from(size.height()) / sy,
                )?;
                let tile = Tile {
                    size,
                    css_to_pixel: Affine::scale_non_uniform(sx, sy)
                        * Affine::translate((-area.left(), -area.top())),
                    bounds: area,
                };
                let count = (size.width() * size.height()) as usize;
                let mut pixels = vec![background; count];
                let mut touched = vec![false; count];
                tile.draw(prefix, &mut pixels, &mut touched, true)?;
                touched.fill(false);
                tile.draw(marks, &mut pixels, &mut touched, true)?;
                for (i, (pixel, active)) in pixels.into_iter().zip(touched).enumerate() {
                    if !active {
                        continue;
                    }
                    if pixel[3] < 1. {
                        return Err(Error::Render(
                            "partial alpha over an unknown background requires an opaque matte"
                                .into(),
                        ));
                    }
                    let col = x as usize + i % size.width() as usize;
                    let row = y as usize + i / size.width() as usize;
                    let offset = (row * w as usize + col) * 4;
                    rgba[offset..offset + 4].copy_from_slice(&pixel.map(sample_byte));
                }
            }
        }
        if rgba.chunks_exact(4).any(|p| p[3] > 0) {
            self.0.push_str("gsave\n");
            self.concat([
                bounds.width(),
                0.,
                0.,
                bounds.height(),
                bounds.left(),
                bounds.top(),
            ])?;
            self.image(w as usize, h as usize, &rgba, false)?;
            self.0.push_str("grestore\n");
        }
        Ok(())
    }
}

impl Tile {
    fn draw(
        &self,
        marks: &[Mark<'_>],
        pixels: &mut [Pixel],
        touched: &mut [bool],
        root: bool,
    ) -> Result<()> {
        for mark in marks {
            crate::operation::check()?;
            if mark.bounds.intersection(self.bounds).is_none() {
                continue;
            }
            match &mark.source {
                Source::Group {
                    opacity,
                    blend,
                    children,
                } => {
                    let mut layer = vec![[0.; 4]; pixels.len()];
                    let mut covered = vec![false; pixels.len()];
                    self.draw(children, &mut layer, &mut covered, false)?;
                    for (i, src) in layer.into_iter().enumerate() {
                        if src[3] <= 0. {
                            continue;
                        }
                        touched[i] = true;
                        let src = src.map(|v| v * opacity);
                        if *blend == BlendMode::Normal {
                            over(&mut pixels[i], src);
                        } else {
                            if root && pixels[i][3] < 1. {
                                return Err(Error::Render(
                                    "blending over an unknown background requires an opaque matte"
                                        .into(),
                                ));
                            }
                            blend_over(&mut pixels[i], src, mode(*blend));
                        }
                    }
                }
                Source::Path {
                    curves,
                    map,
                    ink,
                    pen,
                    rule,
                    crisp,
                } => {
                    let mask = self.path_mask(curves, *map, *pen, *rule, *crisp, mark)?;
                    match ink {
                        Ink::Direct(paint) => {
                            let sample = paint::sampler(paint, curves, *map)?;
                            self.apply(&mask, pixels, touched, |p| Ok(sample(p)))?;
                        }
                        Ink::Pattern(cell) => self.pattern(cell, &mask, pixels, touched)?,
                    }
                }
                Source::Text {
                    glyphs, map, color, ..
                } => {
                    let ink = paint::solid(*color);
                    for g in *glyphs {
                        let path = *map * Affine::new(g.transform.coeffs()) * g.outline.curves();
                        if !path.is_empty() {
                            let mask = self.mask(&path, FillRule::NonZero, true, mark)?;
                            self.apply(&mask, pixels, touched, |_| Ok(ink))?;
                        }
                    }
                }
                Source::Image {
                    width,
                    height,
                    rgba,
                    placement,
                    sampling,
                    field,
                } => {
                    let path = *placement * kurbo::Rect::new(0., 0., 1., 1.).to_path(0.);
                    let mask = self.mask(&path, FillRule::NonZero, true, mark)?;
                    if let Some((field, local)) = field {
                        // A field inside a blend or a backdrop is sampled on
                        // this patch's own grid, before byte quantization.
                        let [a, b, c, d, _, _] = (self.css_to_pixel * *local).inverse().as_coeffs();
                        let inverse = local.inverse();
                        self.apply(&mask, pixels, touched, |pt| {
                            let point = inverse * pt;
                            field.sample_local(point.x, point.y, a, c, b, d)
                        })?;
                        continue;
                    }
                    let inverse = placement.inverse();
                    self.apply(&mask, pixels, touched, |pt| {
                        Ok(paint::image(
                            rgba,
                            *width,
                            *height,
                            *sampling == ImageRendering::CrispEdges,
                            inverse * pt,
                        ))
                    })?;
                }
            }
        }
        Ok(())
    }

    fn path_mask(
        &self,
        curves: &BezPath,
        map: Affine,
        pen: Option<&crate::output::PublicationStroke>,
        rule: FillRule,
        crisp: bool,
        mark: &Mark<'_>,
    ) -> Result<sk::Mask> {
        let shape = if let Some(style) = pen {
            map * outline(curves, style)?
        } else {
            let mut path = map * curves;
            crate::output::page::bound_rectangle(&mut path, self.bounds);
            path
        };
        self.mask(&shape, rule, !crisp, mark)
    }

    fn center(&self, index: usize) -> Point {
        let width = self.size.width() as usize;
        Point::new(
            f64::from(u32::try_from(index % width).unwrap()) + 0.5,
            f64::from(u32::try_from(index / width).unwrap()) + 0.5,
        )
    }

    fn apply(
        &self,
        mask: &sk::Mask,
        pixels: &mut [Pixel],
        touched: &mut [bool],
        sample: impl Fn(Point) -> Result<Pixel>,
    ) -> Result<()> {
        let inverse = self.css_to_pixel.inverse();
        for (i, &cov) in mask.data().iter().enumerate() {
            if cov == 0 {
                continue;
            }
            let src = sample(inverse * self.center(i))?;
            if src[3] > 0. {
                touched[i] = true;
                over(&mut pixels[i], src.map(|v| v * (f64::from(cov) / 255.)));
            }
        }
        Ok(())
    }

    fn mask(&self, path: &BezPath, rule: FillRule, aa: bool, mark: &Mark<'_>) -> Result<sk::Mask> {
        let mut coverage =
            sk::Mask::new(self.size.width(), self.size.height()).expect("nonempty tile");
        coverage.fill_path(
            &self.path(path)?,
            winding(rule),
            aa,
            sk::Transform::identity(),
        );
        for clip in &*mark.clips {
            coverage.intersect_path(
                &self.path(&clip.path)?,
                winding(clip.rule),
                true,
                sk::Transform::identity(),
            );
        }
        Ok(coverage)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "tiny-skia uses binary32 coordinates after tile-local translation"
    )]
    fn path(&self, path: &BezPath) -> Result<sk::Path> {
        let mut builder = sk::PathBuilder::new();
        let point = |p: Point| {
            let q = self.css_to_pixel * p;
            (q.x as f32, q.y as f32)
        };
        for el in path.iter() {
            match el {
                PathEl::MoveTo(p) => {
                    let (x, y) = point(p);
                    builder.move_to(x, y);
                }
                PathEl::LineTo(p) => {
                    let (x, y) = point(p);
                    builder.line_to(x, y);
                }
                PathEl::QuadTo(a, p) => {
                    let (ax, ay) = point(a);
                    let (x, y) = point(p);
                    builder.quad_to(ax, ay, x, y);
                }
                PathEl::CurveTo(a, b, end) => {
                    let (ax, ay) = point(a);
                    let (bx, by) = point(b);
                    let (x, y) = point(end);
                    builder.cubic_to(ax, ay, bx, by, x, y);
                }
                PathEl::ClosePath => builder.close(),
            }
        }
        builder
            .finish()
            .ok_or_else(|| Error::Render("unrepresentable local raster path".into()))
    }
}

fn winding(rule: FillRule) -> sk::FillRule {
    match rule {
        FillRule::EvenOdd => sk::FillRule::EvenOdd,
        FillRule::NonZero => sk::FillRule::Winding,
    }
}

fn mode(blend: BlendMode) -> usvg::BlendMode {
    use usvg::BlendMode as B;
    match blend {
        BlendMode::Normal => B::Normal,
        BlendMode::Multiply => B::Multiply,
        BlendMode::Screen => B::Screen,
        BlendMode::Overlay => B::Overlay,
        BlendMode::Darken => B::Darken,
        BlendMode::Lighten => B::Lighten,
        BlendMode::ColorDodge => B::ColorDodge,
        BlendMode::ColorBurn => B::ColorBurn,
        BlendMode::HardLight => B::HardLight,
        BlendMode::SoftLight => B::SoftLight,
        BlendMode::Difference => B::Difference,
        BlendMode::Exclusion => B::Exclusion,
        BlendMode::Hue => B::Hue,
        BlendMode::Saturation => B::Saturation,
        BlendMode::Color => B::Color,
        BlendMode::Luminosity => B::Luminosity,
    }
}
