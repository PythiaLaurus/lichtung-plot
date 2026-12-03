//! Raster publication of the frozen, outlined native scene. Geometry is
//! normalized by usvg and sampled by tiny-skia. Only coverage is sampled at
//! that point: authored opacity participates in source-over compositing before
//! the completed pixel is encoded as straight RGBA8.

use resvg::{tiny_skia as skia, usvg};

use crate::{Error, Result};

const TILE: u32 = 256;

type Pixel = [f64; 4];

fn storage<T: Clone>(len: usize, value: T) -> Result<Vec<T>> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(len)
        .map_err(|error| Error::Render(format!("raster sample reservation: {error}").into()))?;
    result.resize(len, value);
    Ok(result)
}

struct Tile {
    region: skia::IntRect,
    pixels: Vec<Pixel>,
    _storage: crate::operation::Scratch,
}

impl Tile {
    fn new(region: skia::IntRect) -> Result<Self> {
        let count = region.width() as usize * region.height() as usize;
        let storage_budget =
            crate::operation::scratch(count as u128 * std::mem::size_of::<Pixel>() as u128)?;
        Ok(Self {
            region,
            pixels: storage(count, [0.0; 4])?,
            _storage: storage_budget,
        })
    }

    fn composite(&mut self, source: &Self, mask: Option<&skia::Mask>, opacity: f64) {
        debug_assert_eq!(self.region, source.region);
        for (index, (pixel, sample)) in self.pixels.iter_mut().zip(&source.pixels).enumerate() {
            let coverage = mask.map_or(1.0, |mask| f64::from(mask.data()[index]) / 255.0);
            over(pixel, sample.map(|channel| channel * coverage * opacity));
        }
    }

    fn paint(
        &mut self,
        region: skia::IntRect,
        samples: &skia::Pixmap,
        solid: Option<usvg::Color>,
        opacity: f64,
    ) {
        let width = self.region.width() as usize;
        let x = usize::try_from(region.x() - self.region.x()).expect("cropped raster region");
        let y = usize::try_from(region.y() - self.region.y()).expect("cropped raster region");
        let span = region.width() as usize;
        for (row, samples) in samples.pixels().chunks_exact(span).enumerate() {
            let start = (y + row) * width + x;
            for (pixel, sample) in self.pixels[start..start + span].iter_mut().zip(samples) {
                let alpha = f64::from(sample.alpha()) / 255.0 * opacity;
                let color = if let Some(color) = solid {
                    [
                        f64::from(color.red) / 255.0 * alpha,
                        f64::from(color.green) / 255.0 * alpha,
                        f64::from(color.blue) / 255.0 * alpha,
                    ]
                } else {
                    // Gradient channels are already premultiplied by sampled
                    // coverage. Their stop colors are opaque device RGB samples.
                    [sample.red(), sample.green(), sample.blue()]
                        .map(|value| f64::from(value) / 255.0 * opacity)
                };
                over(pixel, [color[0], color[1], color[2], alpha]);
            }
        }
    }
}

fn over(destination: &mut Pixel, source: Pixel) {
    let remaining = 1.0 - source[3];
    for (destination, source) in destination.iter_mut().zip(source) {
        *destination = source + *destination * remaining;
    }
}

/// All region coordinates are bounded by the admitted raster viewport.
#[expect(
    clippy::cast_precision_loss,
    reason = "the admitted pixel viewport is at most 32768 on either axis"
)]
fn local_transform(region: skia::IntRect, transform: skia::Transform) -> skia::Transform {
    transform.post_translate(-(region.x() as f32), -(region.y() as f32))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "floor/ceil bounds are clipped to the admitted, exactly representable tile coordinates"
)]
fn crop(
    bounds: skia::Rect,
    transform: skia::Transform,
    region: skia::IntRect,
) -> Option<skia::IntRect> {
    let bounds = bounds.transform(transform)?;
    let left = (bounds.left().floor() - 2.0).max(region.left() as f32);
    let top = (bounds.top().floor() - 2.0).max(region.top() as f32);
    let right = (bounds.right().ceil() + 2.0).min(region.right() as f32);
    let bottom = (bounds.bottom().ceil() + 2.0).min(region.bottom() as f32);
    if right <= left || bottom <= top {
        return None;
    }
    skia::IntRect::from_ltrb(left as i32, top as i32, right as i32, bottom as i32)
}

fn fill_rule(rule: usvg::FillRule) -> skia::FillRule {
    match rule {
        usvg::FillRule::NonZero => skia::FillRule::Winding,
        usvg::FillRule::EvenOdd => skia::FillRule::EvenOdd,
    }
}

fn coverage_paint(
    source: &usvg::Paint,
    antialias: bool,
) -> Result<(skia::Paint<'static>, Option<usvg::Color>)> {
    let mut paint = skia::Paint {
        anti_alias: antialias,
        ..skia::Paint::default()
    };
    match source {
        usvg::Paint::Color(color) => {
            // Rasterize coverage with opaque ink; retain RGB and opacity
            // independently so even full-coverage pixels aren't prequantized.
            paint.set_color_rgba8(0, 0, 0, 255);
            Ok((paint, Some(*color)))
        }
        usvg::Paint::LinearGradient(gradient) => {
            let stops = gradient
                .stops()
                .iter()
                .map(|stop| {
                    if stop.opacity().get() < 1.0 {
                        return Err(Error::Render(
                            "native color gradient requires opaque stops".into(),
                        ));
                    }
                    let color = stop.color();
                    Ok(skia::GradientStop::new(
                        stop.offset().get(),
                        skia::Color::from_rgba8(color.red, color.green, color.blue, 255),
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            let spread = match gradient.spread_method() {
                usvg::SpreadMethod::Pad => skia::SpreadMode::Pad,
                usvg::SpreadMethod::Reflect => skia::SpreadMode::Reflect,
                usvg::SpreadMethod::Repeat => skia::SpreadMode::Repeat,
            };
            paint.shader = skia::LinearGradient::new(
                (gradient.x1(), gradient.y1()).into(),
                (gradient.x2(), gradient.y2()).into(),
                stops,
                spread,
                gradient.transform(),
            )
            .ok_or_else(|| Error::Render("invalid frozen linear gradient".into()))?;
            Ok((paint, None))
        }
        _ => Err(Error::Render(
            "unsupported paint in the frozen native raster scene".into(),
        )),
    }
}

/// One path may carry independent fill and stroke paints. Rasterize them
/// separately, preserving the authored paint order and exact opacity.
fn path(
    path: &usvg::Path,
    transform: skia::Transform,
    tile: &mut Tile,
    region: skia::IntRect,
) -> Result<()> {
    if !path.is_visible() {
        return Ok(());
    }
    let transform = local_transform(region, transform).pre_concat(path.abs_transform());
    let antialias = path.rendering_mode().use_shape_antialiasing();
    let area = region.width() as usize * region.height() as usize;
    let _coverage = crate::operation::scratch(area as u128 * 4)?;
    let mut samples = skia::Pixmap::new(region.width(), region.height())
        .ok_or_else(|| Error::Render("allocate raster coverage samples".into()))?;
    for stroke in match path.paint_order() {
        usvg::PaintOrder::FillAndStroke => [false, true],
        usvg::PaintOrder::StrokeAndFill => [true, false],
    } {
        samples.fill(skia::Color::TRANSPARENT);
        let (color, opacity) = if stroke {
            let Some(stroke) = path.stroke() else {
                continue;
            };
            let (paint, color) = coverage_paint(stroke.paint(), antialias)?;
            crate::operation::work(area)?;
            samples.stroke_path(path.data(), &paint, &stroke.to_tiny_skia(), transform, None);
            (color, stroke.opacity())
        } else {
            let Some(fill) = path.fill() else { continue };
            let (paint, color) = coverage_paint(fill.paint(), antialias)?;
            crate::operation::work(area)?;
            samples.fill_path(path.data(), &paint, fill_rule(fill.rule()), transform, None);
            (color, fill.opacity())
        };
        tile.paint(region, &samples, color, f64::from(opacity.get()));
    }
    Ok(())
}

fn clip_children(
    group: &usvg::Group,
    transform: skia::Transform,
    mask: &mut skia::Mask,
) -> Result<()> {
    for node in group.children() {
        crate::operation::checkpoint()?;
        crate::operation::work(1)?;
        match node {
            usvg::Node::Path(path) if path.is_visible() => {
                if let Some(fill) = path.fill() {
                    mask.fill_path(
                        path.data(),
                        fill_rule(fill.rule()),
                        path.rendering_mode().use_shape_antialiasing(),
                        transform.pre_concat(path.abs_transform()),
                    );
                }
            }
            usvg::Node::Path(_) => {}
            usvg::Node::Group(group) if group.clip_path().is_none() => {
                clip_children(group, transform, mask)?;
            }
            _ => {
                return Err(Error::Render(
                    "unsupported clip in the frozen native raster scene".into(),
                ))
            }
        }
    }
    Ok(())
}

fn clip_mask(
    clip: &usvg::ClipPath,
    transform: skia::Transform,
    region: skia::IntRect,
) -> Result<skia::Mask> {
    let mut mask = skia::Mask::new(region.width(), region.height())
        .ok_or_else(|| Error::Render("allocate raster clip coverage".into()))?;
    clip_children(
        clip.root(),
        local_transform(region, transform).pre_concat(clip.transform()),
        &mut mask,
    )?;
    // Native nested clipping is represented by separate isolated groups.
    if clip.clip_path().is_some() {
        return Err(Error::Render(
            "unexpected chained clip definition in native scene".into(),
        ));
    }
    Ok(mask)
}

fn group(source: &usvg::Group, transform: skia::Transform, tile: &mut Tile) -> Result<()> {
    if source.mask().is_some()
        || !source.filters().is_empty()
        || source.blend_mode() != usvg::BlendMode::Normal
    {
        return Err(Error::Render(
            "unsupported group effect in the frozen native raster scene".into(),
        ));
    }
    if !source.should_isolate() {
        return children(source, transform, tile);
    }
    let mut layer = Tile::new(tile.region)?;
    children(source, transform, &mut layer)?;
    let area = tile.region.width() as usize * tile.region.height() as usize;
    let _mask_storage = crate::operation::scratch(if source.clip_path().is_some() {
        area as u128
    } else {
        0
    })?;
    let mask = source
        .clip_path()
        .map(|clip| {
            clip_mask(
                clip,
                transform.pre_concat(source.abs_transform()),
                tile.region,
            )
        })
        .transpose()?;
    crate::operation::work(area)?;
    tile.composite(&layer, mask.as_ref(), f64::from(source.opacity().get()));
    Ok(())
}

fn children(source: &usvg::Group, transform: skia::Transform, tile: &mut Tile) -> Result<()> {
    for (index, node) in source.children().iter().enumerate() {
        if index % 64 == 0 {
            crate::operation::checkpoint()?;
        }
        crate::operation::work(1)?;
        let Some(region) = crop(node.abs_stroke_bounding_box(), transform, tile.region) else {
            continue;
        };
        match node {
            usvg::Node::Path(value) => path(value, transform, tile, region)?,
            usvg::Node::Group(value) => group(value, transform, tile)?,
            _ => {
                return Err(Error::Render(
                    "raster publication requires the outlined native scene".into(),
                ))
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "final straight samples are clamped and rounded to the complete byte range"
)]
fn rgba8(pixel: Pixel) -> [u8; 4] {
    let sample = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
    let alpha = sample(pixel[3]);
    if alpha == 0 {
        [0; 4]
    } else {
        [
            sample(pixel[0] / pixel[3]),
            sample(pixel[1] / pixel[3]),
            sample(pixel[2] / pixel[3]),
            alpha,
        ]
    }
}

/// Tile-local premultiplied binary64 compositing bounds working storage by
/// the actual tile and isolated-group depth, rather than the entire page.
pub(super) fn render(
    tree: &usvg::Tree,
    transform: skia::Transform,
    size: skia::IntSize,
) -> Result<Vec<u8>> {
    let width = size.width() as usize;
    let count = width
        .checked_mul(size.height() as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| Error::Render("raster sample count overflow".into()))?;
    crate::operation::memory(count as u128)?;
    let mut result = storage(count, 0_u8)?;
    for y in (0..size.height()).step_by(TILE as usize) {
        for x in (0..size.width()).step_by(TILE as usize) {
            crate::operation::checkpoint()?;
            let region = skia::IntRect::from_xywh(
                i32::try_from(x).expect("admitted raster width"),
                i32::try_from(y).expect("admitted raster height"),
                TILE.min(size.width() - x),
                TILE.min(size.height() - y),
            )
            .expect("nonempty raster tile");
            let mut tile = Tile::new(region)?;
            children(tree.root(), transform, &mut tile)?;
            let span = region.width() as usize;
            crate::operation::work(tile.pixels.len())?;
            for (row, pixels) in tile.pixels.chunks_exact(span).enumerate() {
                let start = ((y as usize + row) * width + x as usize) * 4;
                for (destination, pixel) in result[start..start + span * 4]
                    .chunks_exact_mut(4)
                    .zip(pixels)
                {
                    destination.copy_from_slice(&rgba8(*pixel));
                }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_group_opacity_applies_after_children_and_across_tiles() {
        // Actual normalized SVG paths, including a real clip crossing the
        // device's tile boundary. The publication accumulator is the same one
        // used by Output::png.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="520" height="20">
          <defs><clipPath id="clip"><rect x="250" y="0" width="30" height="20"/></clipPath></defs>
          <g opacity="0.5" clip-path="url(#clip)">
            <rect x="240" y="2" width="40" height="16" fill="#B43214"/>
            <rect x="255" y="2" width="40" height="16" fill="#B43214"/>
          </g>
          <rect x="340" y="2" width="40" height="16" fill="#B43214" fill-opacity="0.5"/>
          <rect x="350" y="2" width="40" height="16" fill="#B43214" fill-opacity="0.5"/>
        </svg>"##;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
        let pixels = render(
            &tree,
            skia::Transform::identity(),
            skia::IntSize::from_wh(520, 20).unwrap(),
        )
        .unwrap();
        let at = |x: usize| &pixels[(10 * 520 + x) * 4..(10 * 520 + x + 1) * 4];
        assert_eq!(at(249), &[0, 0, 0, 0]);
        assert_eq!(at(251), &[180, 50, 20, 128]);
        assert_eq!(at(260), &[180, 50, 20, 128]);
        assert_eq!(at(280), &[0, 0, 0, 0]);
        assert_eq!(at(345), &[180, 50, 20, 128]);
        assert_eq!(at(355), &[180, 50, 20, 191]);
    }
}
