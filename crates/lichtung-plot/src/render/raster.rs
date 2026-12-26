//! Raster publication of the frozen, outlined native scene. Geometry is
//! normalized by usvg and sampled by tiny-skia. Only coverage is sampled at
//! that point: authored opacity participates in source-over compositing before
//! the completed pixel is encoded as straight RGBA8.

use std::collections::HashMap;
use std::sync::Arc;

use resvg::{tiny_skia as skia, usvg};

use crate::composition::{ImageRendering, PngSamples};
use crate::coordinates::Affine2D;
use crate::output::{PixelFormat, PixelOptions, RowOrder};
use crate::render::pixel_field::FrozenPixelImage;
use crate::{Error, Result};

pub(crate) mod layers;

const TILE: u32 = 256;
const OPACITY_ID: &str = "__lichtung_raster_opacity_";

type Pixel = [f64; 4];

#[derive(Clone, Copy)]
struct Opacity {
    fill: f64,
    stroke: f64,
    group: f64,
}

enum ImageSamples {
    Png {
        samples: PngSamples,
        rendering: ImageRendering,
    },
    Svg(Box<ForeignSvg>),
    Field {
        field: Arc<FrozenPixelImage>,
        local_to_root_css: Affine2D,
    },
}

struct ForeignSvg {
    tree: usvg::Tree,
    raster: std::sync::Mutex<Option<(skia::IntRect, skia::Pixmap)>>,
}

struct RasterImage {
    geometry: usvg::Tree,
    samples: ImageSamples,
}

impl RasterImage {
    fn prepare(href: &str, rendering: Option<&str>) -> Result<Self> {
        let (mime, bytes) = crate::composition::read_data_uri(href)?;
        let samples = match mime.as_str() {
            "image/png" => ImageSamples::Png {
                samples: crate::composition::png_samples(&bytes)?,
                // usvg drops crisp-edges as a presentation attribute. Keep the
                // native sampling mode per placement before normalizing geometry.
                rendering: rendering.unwrap_or("auto").parse()?,
            },
            "image/svg+xml" => ImageSamples::Svg(Box::new(ForeignSvg {
                tree: crate::composition::raster_svg(&bytes)?,
                raster: std::sync::Mutex::new(None),
            })),
            _ => {
                return Err(Error::Render(
                    format!("unsupported retained image MIME type {mime}").into(),
                ))
            }
        };
        let (width, height) = match &samples {
            ImageSamples::Png { samples, .. } => {
                (f64::from(samples.width), f64::from(samples.height))
            }
            ImageSamples::Svg(svg) => (
                f64::from(svg.tree.size().width()),
                f64::from(svg.tree.size().height()),
            ),
            ImageSamples::Field { .. } => unreachable!("prepare only constructs Png or Svg"),
        };
        // The parser resolves placement using the source's actual viewport.
        // Its image node is a geometry carrier; sampling is performed by the
        // retained resource below, with its own alpha and color interpretation.
        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><rect width=\"{width}\" height=\"{height}\"/></svg>");
        let geometry = usvg::Tree::from_str(&svg, &usvg::Options::default())
            .map_err(|error| Error::Render(format!("fixed image viewport: {error}").into()))?;
        Ok(Self { geometry, samples })
    }

    fn prepare_field(
        width: f64,
        height: f64,
        field: Arc<FrozenPixelImage>,
        local_to_root_css: Affine2D,
    ) -> Result<Self> {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><rect width=\"{width}\" height=\"{height}\"/></svg>"
        );
        let geometry = usvg::Tree::from_str(&svg, &usvg::Options::default())
            .map_err(|error| Error::Render(format!("deferred image viewport: {error}").into()))?;
        Ok(Self {
            geometry,
            samples: ImageSamples::Field {
                field,
                local_to_root_css,
            },
        })
    }
}

pub(crate) fn parse_svg_transform_attr(raw: &str) -> Result<Affine2D> {
    let mut acc = Affine2D::identity();
    for token in svgtypes::TransformListParser::from(raw) {
        let token = token.map_err(|error| {
            Error::Render(format!("invalid SVG transform on raster element: {error}").into())
        })?;
        let step = match token {
            svgtypes::TransformListToken::Matrix { a, b, c, d, e, f } => {
                Affine2D::matrix(a, b, c, d, e, f)?
            }
            svgtypes::TransformListToken::Translate { tx, ty } => Affine2D::translate(tx, ty)?,
            svgtypes::TransformListToken::Scale { sx, sy } => Affine2D::scale(sx, sy)?,
            svgtypes::TransformListToken::Rotate { angle } => Affine2D::rotate_degrees(angle)?,
            svgtypes::TransformListToken::SkewX { angle } => Affine2D::skew_degrees(angle, 0.0)?,
            svgtypes::TransformListToken::SkewY { angle } => Affine2D::skew_degrees(0.0, angle)?,
        };
        // SVG transform lists apply right-to-left (`T1 T2` => `T1(T2(p))`).
        acc = step.then(acc)?;
    }
    Ok(acc)
}

pub(crate) fn parse_svg_viewport_transform(node: roxmltree::Node<'_, '_>) -> Result<Affine2D> {
    let x = node
        .attribute("x")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    let y = node
        .attribute("y")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    let width = node.attribute("width").and_then(|v| v.parse::<f64>().ok());
    let height = node.attribute("height").and_then(|v| v.parse::<f64>().ok());
    if let (Some(w), Some(h), Some(vb_raw)) = (width, height, node.attribute("viewBox")) {
        let mut parts = vb_raw
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty());
        if let (Some(vx), Some(vy), Some(vw), Some(vh)) = (
            parts.next().and_then(|s| s.parse::<f64>().ok()),
            parts.next().and_then(|s| s.parse::<f64>().ok()),
            parts.next().and_then(|s| s.parse::<f64>().ok()),
            parts.next().and_then(|s| s.parse::<f64>().ok()),
        ) {
            if vw > 0.0 && vh > 0.0 && w > 0.0 && h > 0.0 {
                let sx = if w.to_bits() == vw.to_bits() {
                    1.0
                } else {
                    w / vw
                };
                let sy = if h.to_bits() == vh.to_bits() {
                    1.0
                } else {
                    h / vh
                };
                return Affine2D::matrix(sx, 0.0, 0.0, sy, x - vx * sx, y - vy * sy);
            }
        }
    }
    Affine2D::translate(x, y)
}

fn collect_image_transforms(
    node: roxmltree::Node<'_, '_>,
    parent_to_root: Affine2D,
    out: &mut HashMap<String, (f64, f64, Affine2D)>,
) -> Result<()> {
    if !node.is_element() {
        return Ok(());
    }
    let mut local_to_root = parent_to_root;
    if let Some(tf_attr) = node.attribute("transform") {
        let tf = parse_svg_transform_attr(tf_attr)?;
        local_to_root = tf.then(local_to_root)?;
    }
    if node.has_tag_name("svg") {
        let vp = parse_svg_viewport_transform(node)?;
        local_to_root = vp.then(local_to_root)?;
    } else if node.has_tag_name("image") {
        if let Some(id) = node.attribute("id") {
            let x = node
                .attribute("x")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
            let y = node
                .attribute("y")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
            let w = node
                .attribute("width")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
            let h = node
                .attribute("height")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
            let img_to_root = Affine2D::translate(x, y)?.then(local_to_root)?;
            out.insert(id.to_owned(), (w, h, img_to_root));
        }
        return Ok(());
    }
    for child in node.children() {
        collect_image_transforms(child, local_to_root, out)?;
    }
    Ok(())
}

impl Default for Opacity {
    fn default() -> Self {
        Self {
            fill: 1.0,
            stroke: 1.0,
            group: 1.0,
        }
    }
}

impl Opacity {
    fn present(node: roxmltree::Node<'_, '_>) -> bool {
        ["fill-opacity", "stroke-opacity", "opacity"]
            .iter()
            .any(|attribute| node.has_attribute(*attribute))
    }

    fn read(node: roxmltree::Node<'_, '_>) -> Result<Self> {
        let coefficient = |attribute| -> Result<f64> {
            let Some(value) = node.attribute(attribute) else {
                return Ok(1.0);
            };
            let value = value
                .parse::<f64>()
                .map_err(|_| Error::Render("invalid opacity in the frozen native scene".into()))?;
            if !(0.0..=1.0).contains(&value) {
                return Err(Error::Render(
                    "invalid opacity in the frozen native scene".into(),
                ));
            }
            Ok(value)
        };
        let opacity = Self {
            fill: coefficient("fill-opacity")?,
            stroke: coefficient("stroke-opacity")?,
            group: coefficient("opacity")?,
        };
        // The native vocabulary has explicit path paints, and independently
        // composited groups. No inherited or CSS opacity is emitted.
        if (node.tag_name().name() == "g" && (opacity.fill < 1.0 || opacity.stroke < 1.0))
            || (node.tag_name().name() != "g" && opacity.group < 1.0)
        {
            return Err(Error::Render(
                "unsupported opacity in the frozen native scene".into(),
            ));
        }
        Ok(opacity)
    }
}

/// Geometry normalization keeps the source's paint identities. usvg's opacity
/// fields are binary32, so retain the original binary64 operands separately.
pub(crate) struct RasterScene {
    tree: usvg::Tree,
    opacities: Vec<Opacity>,
    images: std::collections::HashMap<String, RasterImage>,
}

impl RasterScene {
    #[cfg(test)]
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        Self::parse_with_fields(bytes, &HashMap::new())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "single XML pass extracts binary64 opacities, image hrefs, and exact f64 deferred field transforms"
    )]
    pub(super) fn parse_with_fields(
        bytes: &[u8],
        inline_fields: &HashMap<String, Arc<FrozenPixelImage>>,
    ) -> Result<Self> {
        let svg = std::str::from_utf8(bytes)
            .map_err(|error| Error::Render(format!("invalid frozen SVG: {error}").into()))?;
        let doc = roxmltree::Document::parse(svg).map_err(|error| {
            Error::Render(format!("parse native paint operands: {error}").into())
        })?;
        let mut image_transforms = HashMap::new();
        if !inline_fields.is_empty() {
            collect_image_transforms(
                doc.root_element(),
                Affine2D::identity(),
                &mut image_transforms,
            )?;
        }
        let mut opacities = Vec::new();
        let mut images = std::collections::HashMap::new();
        let mut edits = Vec::new();
        for (index, node) in doc.descendants().enumerate() {
            if index.is_multiple_of(64) {
                crate::operation::checkpoint()?;
            }
            if node
                .attribute("id")
                .is_some_and(|id| id.starts_with(OPACITY_ID))
            {
                return Err(Error::Render(
                    "reserved raster paint identity in native SVG".into(),
                ));
            }
            if node.has_tag_name("image") {
                let id = node
                    .attribute("id")
                    .ok_or_else(|| Error::Render("native image has no frozen identity".into()))?;
                let href = node
                    .attribute_node("href")
                    .ok_or_else(|| Error::Render("native image has no retained source".into()))?;
                let rendering = node.attribute("image-rendering");
                let image = if let (Some(field), Some(&(iw, ih, local_to_root))) =
                    (inline_fields.get(id), image_transforms.get(id))
                {
                    if iw > 0.0 && ih > 0.0 {
                        RasterImage::prepare_field(iw, ih, Arc::clone(field), local_to_root)?
                    } else {
                        RasterImage::prepare(href.value(), rendering)?
                    }
                } else {
                    RasterImage::prepare(href.value(), rendering)?
                };
                if images.insert(id.to_owned(), image).is_some() {
                    return Err(Error::Render("duplicate native image identity".into()));
                }
                edits.push((href.range_value(), id.to_owned()));
            }
            if !Opacity::present(node) {
                continue;
            }
            let index = opacities.len();
            crate::data::source::reserve_source(&mut opacities, 1)?;
            opacities.push(Opacity::read(node)?);
            let id = format!("{OPACITY_ID}{index}");
            if let Some(attribute) = node.attribute_node("id") {
                edits.push((attribute.range_value(), id));
            } else {
                let end = node.range().start + 1 + node.tag_name().name().len();
                edits.push((end..end, format!(" id=\"{id}\"")));
            }
        }
        let normalized = if edits.is_empty() {
            std::borrow::Cow::Borrowed(svg)
        } else {
            edits.sort_by_key(|(range, _)| (range.start, range.end));
            let mut normalized = String::new();
            let mut cursor = 0;
            for (range, text) in edits {
                crate::data::source::reserve_source_string(
                    &mut normalized,
                    range.start - cursor + text.len(),
                )?;
                normalized.push_str(&svg[cursor..range.start]);
                normalized.push_str(&text);
                cursor = range.end;
            }
            normalized.push_str(&svg[cursor..]);
            std::borrow::Cow::Owned(normalized)
        };
        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_string: Box::new(|href, _| {
                    images
                        .get(href)
                        .map(|image| usvg::ImageKind::SVG(image.geometry.clone()))
                }),
                resolve_data: Box::new(|_, _, _| None),
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(&normalized, &options).map_err(|error| {
            Error::Render(format!("parse svg for png rasterization: {error}").into())
        })?;
        drop(options);
        Ok(Self {
            tree,
            opacities,
            images,
        })
    }
    pub(super) fn size(&self) -> skia::Size {
        self.tree.size()
    }

    fn opacity(&self, id: &str) -> Result<Opacity> {
        let Some(index) = id.strip_prefix(OPACITY_ID) else {
            return Ok(Opacity::default());
        };
        index
            .parse::<usize>()
            .ok()
            .and_then(|index| self.opacities.get(index).copied())
            .ok_or_else(|| Error::Render("unknown raster paint identity".into()))
    }
}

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
    viewport: skia::IntRect,
    pixels: Vec<Pixel>,
}

impl Tile {
    fn new(region: skia::IntRect, viewport: skia::IntRect) -> Result<Self> {
        let count = region.width() as usize * region.height() as usize;
        crate::operation::check()?;
        Ok(Self {
            region,
            viewport,
            pixels: storage(count, [0.0; 4])?,
        })
    }

    fn composite(
        &mut self,
        source: &Self,
        mask: Option<&skia::Mask>,
        opacity: f64,
        blend: usvg::BlendMode,
    ) {
        debug_assert_eq!(self.region, source.region);
        for (index, (pixel, sample)) in self.pixels.iter_mut().zip(&source.pixels).enumerate() {
            let coverage = mask.map_or(1.0, |mask| f64::from(mask.data()[index]) / 255.0);
            let src = sample.map(|channel| channel * coverage * opacity);
            if blend == usvg::BlendMode::Normal {
                over(pixel, src);
            } else {
                blend_over(pixel, src, blend);
            }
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

pub(crate) fn over(destination: &mut Pixel, source: Pixel) {
    let remaining = 1.0 - source[3];
    for (destination, source) in destination.iter_mut().zip(source) {
        *destination = source + *destination * remaining;
    }
}

/// W3C Compositing and Blending Level 1 source-over with arbitrary blend mode
/// in binary64 premultiplied sRGB (`[r*a, g*a, b*a, a]`).
#[allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "W3C Compositing and Blending Level 1 formulas use spec variable names (cb, cs, ab, as_, l, s)"
)]
pub(crate) fn blend_over(destination: &mut Pixel, source: Pixel, mode: usvg::BlendMode) {
    let as_ = source[3].clamp(0.0, 1.0);
    if as_ <= 0.0 {
        return;
    }
    let ab = destination[3].clamp(0.0, 1.0);
    if ab <= 0.0 {
        *destination = source;
        return;
    }
    let cs = [
        (source[0] / as_).clamp(0.0, 1.0),
        (source[1] / as_).clamp(0.0, 1.0),
        (source[2] / as_).clamp(0.0, 1.0),
    ];
    let cb = [
        (destination[0] / ab).clamp(0.0, 1.0),
        (destination[1] / ab).clamp(0.0, 1.0),
        (destination[2] / ab).clamp(0.0, 1.0),
    ];
    let blended = w3c_blend_rgb(cb, cs, mode);
    let ao = as_ + ab * (1.0 - as_);
    let ab_rem = 1.0 - ab;
    let as_rem = 1.0 - as_;
    let prod = as_ * ab;
    for i in 0..3 {
        destination[i] =
            (ab_rem * source[i] + as_rem * destination[i] + prod * blended[i]).clamp(0.0, 1.0);
    }
    destination[3] = ao.clamp(0.0, 1.0);
}

fn w3c_blend_rgb(cb: [f64; 3], cs: [f64; 3], mode: usvg::BlendMode) -> [f64; 3] {
    match mode {
        usvg::BlendMode::Normal => cs,
        usvg::BlendMode::Multiply => [cb[0] * cs[0], cb[1] * cs[1], cb[2] * cs[2]],
        usvg::BlendMode::Screen => [
            cb[0] + cs[0] - cb[0] * cs[0],
            cb[1] + cs[1] - cb[1] * cs[1],
            cb[2] + cs[2] - cb[2] * cs[2],
        ],
        usvg::BlendMode::Overlay => [
            hard_light(cs[0], cb[0]),
            hard_light(cs[1], cb[1]),
            hard_light(cs[2], cb[2]),
        ],
        usvg::BlendMode::Darken => [cb[0].min(cs[0]), cb[1].min(cs[1]), cb[2].min(cs[2])],
        usvg::BlendMode::Lighten => [cb[0].max(cs[0]), cb[1].max(cs[1]), cb[2].max(cs[2])],
        usvg::BlendMode::ColorDodge => [
            color_dodge(cb[0], cs[0]),
            color_dodge(cb[1], cs[1]),
            color_dodge(cb[2], cs[2]),
        ],
        usvg::BlendMode::ColorBurn => [
            color_burn(cb[0], cs[0]),
            color_burn(cb[1], cs[1]),
            color_burn(cb[2], cs[2]),
        ],
        usvg::BlendMode::HardLight => [
            hard_light(cb[0], cs[0]),
            hard_light(cb[1], cs[1]),
            hard_light(cb[2], cs[2]),
        ],
        usvg::BlendMode::SoftLight => [
            soft_light(cb[0], cs[0]),
            soft_light(cb[1], cs[1]),
            soft_light(cb[2], cs[2]),
        ],
        usvg::BlendMode::Difference => [
            (cb[0] - cs[0]).abs(),
            (cb[1] - cs[1]).abs(),
            (cb[2] - cs[2]).abs(),
        ],
        usvg::BlendMode::Exclusion => [
            cb[0] + cs[0] - 2.0 * cb[0] * cs[0],
            cb[1] + cs[1] - 2.0 * cb[1] * cs[1],
            cb[2] + cs[2] - 2.0 * cb[2] * cs[2],
        ],
        usvg::BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        usvg::BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        usvg::BlendMode::Color => set_lum(cs, lum(cb)),
        usvg::BlendMode::Luminosity => set_lum(cb, lum(cs)),
    }
}

fn color_dodge(cb: f64, cs: f64) -> f64 {
    if cb == 0.0 {
        0.0
    } else if cs >= 1.0 {
        1.0
    } else {
        (cb / (1.0 - cs)).min(1.0)
    }
}

fn color_burn(cb: f64, cs: f64) -> f64 {
    if cb >= 1.0 {
        1.0
    } else if cs == 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - cb) / cs).min(1.0)
    }
}

fn hard_light(cb: f64, cs: f64) -> f64 {
    if cs <= 0.5 {
        cb * (2.0 * cs)
    } else {
        let s = 2.0 * cs - 1.0;
        cb + s - cb * s
    }
}

fn soft_light(cb: f64, cs: f64) -> f64 {
    if cs <= 0.5 {
        cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
    } else {
        let d = if cb <= 0.25 {
            ((16.0 * cb - 12.0) * cb + 4.0) * cb
        } else {
            cb.sqrt()
        };
        cb + (2.0 * cs - 1.0) * (d - cb)
    }
}

fn lum(c: [f64; 3]) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[allow(
    clippy::many_single_char_names,
    reason = "W3C ClipColor uses canonical spec names (l, n, x, d)"
)]
fn clip_color(mut c: [f64; 3]) -> [f64; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 {
        let d = l - n;
        if d > 0.0 {
            for ch in &mut c {
                *ch = l + ((*ch - l) * l) / d;
            }
        }
    }
    if x > 1.0 {
        let d = x - l;
        if d > 0.0 {
            for ch in &mut c {
                *ch = l + ((*ch - l) * (1.0 - l)) / d;
            }
        }
    }
    c.map(|v| v.clamp(0.0, 1.0))
}

fn set_lum(c: [f64; 3], l: f64) -> [f64; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f64; 3]) -> f64 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

#[allow(
    clippy::similar_names,
    reason = "W3C SetSat indexes minimum, middle, and maximum channels"
)]
fn set_sat(c: [f64; 3], s: f64) -> [f64; 3] {
    let mut idx = [0_usize, 1, 2];
    idx.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (i_min, i_mid, i_max) = (idx[0], idx[1], idx[2]);
    let mut out = [0.0; 3];
    if c[i_max] > c[i_min] {
        out[i_mid] = ((c[i_mid] - c[i_min]) * s) / (c[i_max] - c[i_min]);
        out[i_max] = s;
    }
    out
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

fn convert_stops(stops: &[usvg::Stop]) -> Vec<skia::GradientStop> {
    stops
        .iter()
        .map(|stop| {
            let color = stop.color();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "normalized opacity in [0, 1]"
            )]
            let a = (stop.opacity().get() * 255.0).round().clamp(0.0, 255.0) as u8;
            skia::GradientStop::new(
                stop.offset().get(),
                skia::Color::from_rgba8(color.red, color.green, color.blue, a),
            )
        })
        .collect()
}

fn convert_spread(method: usvg::SpreadMethod) -> skia::SpreadMode {
    match method {
        usvg::SpreadMethod::Pad => skia::SpreadMode::Pad,
        usvg::SpreadMethod::Reflect => skia::SpreadMode::Reflect,
        usvg::SpreadMethod::Repeat => skia::SpreadMode::Repeat,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "handles Color, LinearGradient, RadialGradient, and validated Pattern tile shaders"
)]
fn coverage_paint<'p>(
    scene: &RasterScene,
    source: &usvg::Paint,
    device_transform: skia::Transform,
    antialias: bool,
    pattern_store: &'p mut Option<skia::Pixmap>,
) -> Result<(skia::Paint<'p>, Option<usvg::Color>)> {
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
            let stops = convert_stops(gradient.stops());
            let spread = convert_spread(gradient.spread_method());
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
        usvg::Paint::RadialGradient(gradient) => {
            let stops = convert_stops(gradient.stops());
            let spread = convert_spread(gradient.spread_method());
            paint.shader = skia::RadialGradient::new(
                (gradient.fx(), gradient.fy()).into(),
                0.0,
                (gradient.cx(), gradient.cy()).into(),
                gradient.r().get(),
                stops,
                spread,
                gradient.transform(),
            )
            .ok_or_else(|| Error::Render("invalid frozen radial gradient".into()))?;
            Ok((paint, None))
        }
        usvg::Paint::Pattern(pattern) => {
            let rect = pattern.rect();
            let combined = device_transform.pre_concat(pattern.transform());
            let scale_x = combined.sx.hypot(combined.ky).max(1.0);
            let scale_y = combined.kx.hypot(combined.sy).max(1.0);
            let cell_width = (f64::from(rect.width()) * f64::from(scale_x))
                .ceil()
                .max(1.0);
            let cell_height = (f64::from(rect.height()) * f64::from(scale_y))
                .ceil()
                .max(1.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "validated immediately by validate_png_target_dimensions"
            )]
            let pw = if cell_width.is_finite() && cell_width <= f64::from(u32::MAX) {
                cell_width as u32
            } else {
                u32::MAX
            };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "validated immediately by validate_png_target_dimensions"
            )]
            let ph = if cell_height.is_finite() && cell_height <= f64::from(u32::MAX) {
                cell_height as u32
            } else {
                u32::MAX
            };
            crate::scene::validate_png_target_dimensions(pw, ph)?;
            let cell_region = skia::IntRect::from_xywh(0, 0, pw, ph)
                .ok_or_else(|| Error::Render("invalid pattern tile region".into()))?;
            let mut cell = Tile::new(cell_region, cell_region)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "pw/ph validated by validate_png_target_dimensions"
            )]
            let sx = pw as f32 / rect.width().max(1e-6);
            #[expect(
                clippy::cast_precision_loss,
                reason = "pw/ph validated by validate_png_target_dimensions"
            )]
            let sy = ph as f32 / rect.height().max(1e-6);
            let cell_tf = skia::Transform::from_scale(sx, sy).pre_translate(-rect.x(), -rect.y());
            let cell_css_tf = Affine2D::matrix(
                f64::from(cell_tf.sx),
                f64::from(cell_tf.ky),
                f64::from(cell_tf.kx),
                f64::from(cell_tf.sy),
                f64::from(cell_tf.tx),
                f64::from(cell_tf.ty),
            )?;
            children(scene, pattern.root(), cell_tf, cell_css_tf, &mut cell)?;
            let mut pm = skia::Pixmap::new(pw, ph)
                .ok_or_else(|| Error::Render("allocate pattern tile pixmap".into()))?;
            for (dst, src) in pm.pixels_mut().iter_mut().zip(&cell.pixels) {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "clamped premultiplied channel"
                )]
                let ch = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let a = ch(src[3]);
                let r = ch(src[0]).min(a);
                let g = ch(src[1]).min(a);
                let b = ch(src[2]).min(a);
                *dst = skia::PremultipliedColorU8::from_rgba(r, g, b, a)
                    .unwrap_or(skia::PremultipliedColorU8::TRANSPARENT);
            }
            let pm_ref = pattern_store.insert(pm).as_ref();
            let pat_tf = pattern
                .transform()
                .pre_translate(rect.x(), rect.y())
                .pre_scale(1.0 / sx, 1.0 / sy);
            paint.shader = skia::Pattern::new(
                pm_ref,
                skia::SpreadMode::Repeat,
                skia::FilterQuality::Bilinear,
                1.0,
                pat_tf,
            );
            Ok((paint, None))
        }
    }
}

/// Tiny-skia's dash walker skips contours with no travel. Restore their
/// original caps in the same coverage mask before applying stroke opacity.
fn stationary_dashes(path: &skia::Path, stroke: &usvg::Stroke) -> Result<Option<skia::Path>> {
    use skia::PathSegment as Seg;
    let Some(dashes) = stroke.dasharray() else {
        return Ok(None);
    };
    if stroke.linecap() == usvg::LineCap::Butt
        || !super::ink::dash_phase_is_on(dashes, f64::from(stroke.dashoffset()))
    {
        return Ok(None);
    }
    let mut dots = skia::PathBuilder::new();
    let mut segments = path.segments().peekable();
    while let Some(segment) = segments.next() {
        let Seg::MoveTo(start) = segment else {
            continue;
        };
        crate::operation::check()?;
        let mut drawn = false;
        let mut stationary = true;
        while let Some(el) = segments.next_if(|el| !matches!(el, Seg::MoveTo(_))) {
            drawn = true;
            stationary &= match el {
                Seg::MoveTo(_) => unreachable!(),
                Seg::LineTo(p) => p == start,
                Seg::QuadTo(p, q) => p == start && q == start,
                Seg::CubicTo(p, q, r) => p == start && q == start && r == start,
                Seg::Close => true,
            };
        }
        if drawn && stationary {
            dots.move_to(start.x, start.y);
            dots.line_to(start.x, start.y);
        }
    }
    Ok(dots.finish())
}

/// One path may carry independent fill and stroke paints. Rasterize them
/// separately, preserving the authored paint order and exact opacity.
fn path(
    scene: &RasterScene,
    path: &usvg::Path,
    transform: skia::Transform,
    tile: &mut Tile,
    region: skia::IntRect,
    opacity: Opacity,
) -> Result<()> {
    if !path.is_visible() {
        return Ok(());
    }
    let transform = local_transform(region, transform).pre_concat(path.abs_transform());
    let antialias = path.rendering_mode().use_shape_antialiasing();
    crate::operation::check()?;
    let mut samples = skia::Pixmap::new(region.width(), region.height())
        .ok_or_else(|| Error::Render("allocate raster coverage samples".into()))?;
    for stroke in match path.paint_order() {
        usvg::PaintOrder::FillAndStroke => [false, true],
        usvg::PaintOrder::StrokeAndFill => [true, false],
    } {
        samples.fill(skia::Color::TRANSPARENT);
        let mut pattern_store = None;
        let (color, opacity) = if stroke {
            let Some(stroke) = path.stroke() else {
                continue;
            };
            if opacity.stroke >= 1.0 && stroke.opacity().get() < 1.0 {
                return Err(Error::Render("untracked native stroke opacity".into()));
            }
            let (paint, color) = coverage_paint(
                scene,
                stroke.paint(),
                transform,
                antialias,
                &mut pattern_store,
            )?;
            crate::operation::check()?;
            let mut pen = stroke.to_tiny_skia();
            samples.stroke_path(path.data(), &paint, &pen, transform, None);
            if let Some(dots) = stationary_dashes(path.data(), stroke)? {
                pen.dash = None;
                samples.stroke_path(&dots, &paint, &pen, transform, None);
            }
            (color, opacity.stroke)
        } else {
            let Some(fill) = path.fill() else { continue };
            if opacity.fill >= 1.0 && fill.opacity().get() < 1.0 {
                return Err(Error::Render("untracked native fill opacity".into()));
            }
            let (paint, color) = coverage_paint(
                scene,
                fill.paint(),
                transform,
                antialias,
                &mut pattern_store,
            )?;
            crate::operation::check()?;
            samples.fill_path(path.data(), &paint, fill_rule(fill.rule()), transform, None);
            (color, opacity.fill)
        };
        tile.paint(region, &samples, color, opacity);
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

fn view_mask(
    placement: &usvg::Image,
    transform: skia::Transform,
    region: skia::IntRect,
) -> Result<skia::Mask> {
    let mut mask = skia::Mask::new(region.width(), region.height())
        .ok_or_else(|| Error::Render("allocate image viewport coverage".into()))?;
    mask.fill_path(
        &skia::PathBuilder::from_rect(placement.bounding_box()),
        skia::FillRule::Winding,
        true,
        local_transform(region, transform),
    );
    Ok(mask)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "source indices are clamped to the validated PNG sample dimensions"
)]
pub(crate) fn png_sample(png: &PngSamples, x: f64, y: f64, nearest: bool) -> Pixel {
    let at = |x: f64, y: f64| {
        let x = x.clamp(0., f64::from(png.width - 1)) as usize;
        let y = y.clamp(0., f64::from(png.height - 1)) as usize;
        let [red, green, blue, alpha] =
            png.rgba[y * png.width as usize + x].map(|value| f64::from(value) / 65535.);
        [red * alpha, green * alpha, blue * alpha, alpha]
    };
    sample_image(x, y, nearest, at)
}

pub(crate) fn sample_image(x: f64, y: f64, nearest: bool, at: impl Fn(f64, f64) -> Pixel) -> Pixel {
    if nearest {
        return at(x.floor(), y.floor());
    }
    let x = x - 0.5;
    let y = y - 0.5;
    let left = x.floor();
    let top = y.floor();
    let dx = x - left;
    let dy = y - top;
    let mut result = [0.; 4];
    for (sx, wx) in [(left, 1. - dx), (left + 1., dx)] {
        for (sy, wy) in [(top, 1. - dy), (top + 1., dy)] {
            for (destination, sample) in result.iter_mut().zip(at(sx, sy)) {
                *destination += sample * wx * wy;
            }
        }
    }
    result
}

#[expect(
    clippy::cast_precision_loss,
    reason = "actual target pixel coordinates are bounded by the raster device"
)]
fn draw_png_image(
    png: &PngSamples,
    rendering: ImageRendering,
    transform: skia::Transform,
    tile: &mut Tile,
    mask: &skia::Mask,
) -> Result<()> {
    let inverse = transform
        .invert()
        .ok_or_else(|| Error::Render("image transform is singular on the raster device".into()))?;
    let nearest = rendering == ImageRendering::CrispEdges;
    let width = tile.region.width() as usize;
    for (index, (pixel, coverage)) in tile.pixels.iter_mut().zip(mask.data()).enumerate() {
        if *coverage == 0 {
            continue;
        }
        let mut point = skia::Point::from_xy(
            tile.region.x() as f32 + (index % width) as f32 + 0.5,
            tile.region.y() as f32 + (index / width) as f32 + 0.5,
        );
        inverse.map_point(&mut point);
        let sample = png_sample(png, f64::from(point.x), f64::from(point.y), nearest);
        let coverage = f64::from(*coverage) / 255.;
        over(pixel, sample.map(|channel| channel * coverage));
    }
    Ok(())
}

#[expect(
    clippy::cast_precision_loss,
    reason = "actual target pixel coordinates are bounded by the raster device"
)]
fn draw_field_image(
    field: &FrozenPixelImage,
    local_to_root_css: Affine2D,
    root_css_to_device: Affine2D,
    tile: &mut Tile,
    mask: &skia::Mask,
) -> Result<()> {
    let local_to_dev = local_to_root_css.then(root_css_to_device)?;
    let [a, b, c, d, tx, ty] = local_to_dev.coeffs();
    let width = tile.region.width() as usize;
    let x_base = f64::from(tile.region.x());
    let y_base = f64::from(tile.region.y());
    if b == 0.0 && c == 0.0 {
        if a == 0.0 || d == 0.0 {
            return Err(Error::Render(
                "deferred image transform is singular on the raster device".into(),
            ));
        }
        let inv_a = 1.0 / a;
        let inv_d = 1.0 / d;
        for (index, (pixel, coverage)) in tile.pixels.iter_mut().zip(mask.data()).enumerate() {
            if *coverage == 0 {
                continue;
            }
            let dev_x = x_base + (index % width) as f64 + 0.5;
            let dev_y = y_base + (index / width) as f64 + 0.5;
            let lx = if a.to_bits() == 1.0_f64.to_bits() {
                dev_x - tx
            } else {
                (dev_x - tx) / a
            };
            let ly = if d.to_bits() == 1.0_f64.to_bits() {
                dev_y - ty
            } else {
                (dev_y - ty) / d
            };
            let sample = field.sample_local(lx, ly, inv_a, 0.0, 0.0, inv_d)?;
            let cov = f64::from(*coverage) / 255.0;
            over(pixel, sample.map(|channel| channel * cov));
        }
    } else {
        let inverse = local_to_dev.inverse().ok_or_else(|| {
            Error::Render("deferred image transform is singular on the raster device".into())
        })?;
        let [ia, ib, ic, id, itx, ity] = inverse.coeffs();
        for (index, (pixel, coverage)) in tile.pixels.iter_mut().zip(mask.data()).enumerate() {
            if *coverage == 0 {
                continue;
            }
            let dev_x = x_base + (index % width) as f64 + 0.5;
            let dev_y = y_base + (index / width) as f64 + 0.5;
            let lx = ia * dev_x + ic * dev_y + itx;
            let ly = ib * dev_x + id * dev_y + ity;
            let sample = field.sample_local(lx, ly, ia, ic, ib, id)?;
            let cov = f64::from(*coverage) / 255.0;
            over(pixel, sample.map(|channel| channel * cov));
        }
    }
    Ok(())
}

fn draw_image(
    image: &RasterImage,
    placement: &usvg::Image,
    transform: skia::Transform,
    root_css_to_device: Affine2D,
    tile: &mut Tile,
) -> Result<()> {
    if !placement.is_visible() {
        return Ok(());
    }
    let transform = transform.pre_concat(placement.abs_transform());
    let mask = view_mask(placement, transform, tile.region)?;
    match &image.samples {
        ImageSamples::Png { samples, rendering } => {
            draw_png_image(samples, *rendering, transform, tile, &mask)
        }
        ImageSamples::Svg(svg) => draw_foreign_svg(svg, placement, transform, tile, &mask),
        ImageSamples::Field {
            field,
            local_to_root_css,
        } => draw_field_image(field, *local_to_root_css, root_css_to_device, tile, &mask),
    }
}

fn draw_foreign_svg(
    svg: &ForeignSvg,
    placement: &usvg::Image,
    transform: skia::Transform,
    tile: &mut Tile,
    mask: &skia::Mask,
) -> Result<()> {
    let mut cache = svg
        .raster
        .lock()
        .map_err(|_| Error::Render("embedded SVG raster cache poisoned".into()))?;
    if cache.is_none() {
        let Some(region) = crop(placement.bounding_box(), transform, tile.viewport) else {
            return Ok(());
        };
        let mut samples = skia::Pixmap::new(region.width(), region.height())
            .ok_or_else(|| Error::Render("allocate embedded SVG device region".into()))?;
        // Filters and masks can depend on adjacent samples. Render the actual
        // visible device region once, rather than introducing tile edges inside
        // the foreign document's compositing program.
        crate::operation::check()?;
        resvg::render(
            &svg.tree,
            local_transform(region, transform),
            &mut samples.as_mut(),
        );
        *cache = Some((region, samples));
    }
    let (region, samples) = cache.as_ref().expect("prepared foreign image");
    let Some(overlap) = tile.region.intersect(region) else {
        return Ok(());
    };
    let tile_width = tile.region.width() as usize;
    let sample_width = region.width() as usize;
    for y in overlap.top()..overlap.bottom() {
        let tile_row = usize::try_from(y - tile.region.top()).expect("tile row") * tile_width;
        let sample_row = usize::try_from(y - region.top()).expect("image row") * sample_width;
        for x in overlap.left()..overlap.right() {
            let index = tile_row + usize::try_from(x - tile.region.left()).expect("tile column");
            let source = sample_row + usize::try_from(x - region.left()).expect("image column");
            let sample = samples.pixels()[source];
            let coverage = f64::from(mask.data()[index]) / 255.;
            over(
                &mut tile.pixels[index],
                [sample.red(), sample.green(), sample.blue(), sample.alpha()]
                    .map(|channel| f64::from(channel) / 255. * coverage),
            );
        }
    }
    Ok(())
}
fn group(
    scene: &RasterScene,
    source: &usvg::Group,
    transform: skia::Transform,
    root_css_to_device: Affine2D,
    tile: &mut Tile,
) -> Result<()> {
    if let Some(image) = scene.images.get(source.id()) {
        let [usvg::Node::Image(placement)] = source.children() else {
            return Err(Error::Render(
                "native image lost its isolated placement".into(),
            ));
        };
        return draw_image(image, placement, transform, root_css_to_device, tile);
    }
    if source.mask().is_some() || !source.filters().is_empty() {
        return Err(Error::Render(
            "unsupported group effect in the frozen native raster scene".into(),
        ));
    }
    let blend = source.blend_mode();
    let opacity = scene.opacity(source.id())?.group;
    if opacity >= 1.0 && source.opacity().get() < 1.0 {
        return Err(Error::Render("untracked native group opacity".into()));
    }
    let isolated_backdrop = source.isolate() || opacity < 1.0 || blend != usvg::BlendMode::Normal;
    if !isolated_backdrop && source.clip_path().is_none() {
        return children(scene, source, transform, root_css_to_device, tile);
    }
    let mut layer = Tile::new(tile.region, tile.viewport)?;
    if !isolated_backdrop {
        // Non-isolated clipped group: preserve the parent backdrop so descendant
        // `mix-blend-mode` elements blend against the real backdrop per W3C Compositing Level 1.
        layer.pixels.clone_from(&tile.pixels);
    }
    children(scene, source, transform, root_css_to_device, &mut layer)?;
    crate::operation::check()?;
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
    crate::operation::check()?;
    if isolated_backdrop {
        tile.composite(&layer, mask.as_ref(), opacity, blend);
    } else if let Some(mask) = mask.as_ref() {
        for ((dst, src), &cov) in tile.pixels.iter_mut().zip(&layer.pixels).zip(mask.data()) {
            if cov == 0 {
                continue;
            }
            if cov == 255 {
                *dst = *src;
            } else {
                let m = f64::from(cov) / 255.0;
                let inv = 1.0 - m;
                for c in 0..4 {
                    dst[c] = dst[c] * inv + src[c] * m;
                }
            }
        }
    } else {
        tile.pixels = layer.pixels;
    }
    Ok(())
}

fn children(
    scene: &RasterScene,
    source: &usvg::Group,
    transform: skia::Transform,
    root_css_to_device: Affine2D,
    tile: &mut Tile,
) -> Result<()> {
    paint_nodes(
        scene,
        source.children(),
        transform,
        root_css_to_device,
        tile,
    )
}

fn paint_nodes(
    scene: &RasterScene,
    nodes: &[usvg::Node],
    transform: skia::Transform,
    root_css_to_device: Affine2D,
    tile: &mut Tile,
) -> Result<()> {
    for (index, node) in nodes.iter().enumerate() {
        if index % 64 == 0 {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        let Some(region) = crop(node.abs_stroke_bounding_box(), transform, tile.region) else {
            continue;
        };
        match node {
            usvg::Node::Path(value) => {
                path(
                    scene,
                    value,
                    transform,
                    tile,
                    region,
                    scene.opacity(value.id())?,
                )?;
            }
            usvg::Node::Group(value) => {
                group(scene, value, transform, root_css_to_device, tile)?;
            }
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
    reason = "final samples are clamped and rounded to the complete byte range"
)]
pub(crate) fn sample_byte(value: f64) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let scaled = value * 255.0;
    let mut rounded = scaled.round_ties_even();
    if scaled.fract().to_bits() == 0.5_f64.to_bits() {
        // A rounded multiply can create a false tie. The fused residual
        // recovers which side of the half-byte the represented value lies.
        let residual = value.mul_add(255.0, -scaled);
        if residual < 0.0 {
            rounded = scaled.floor();
        } else if residual > 0.0 {
            rounded = scaled.ceil();
        }
    }
    rounded as u8
}

fn rgba8(pixel: Pixel) -> [u8; 4] {
    let alpha = sample_byte(pixel[3]);
    if alpha == 0 {
        [0; 4]
    } else {
        [
            sample_byte(pixel[0] / pixel[3]),
            sample_byte(pixel[1] / pixel[3]),
            sample_byte(pixel[2] / pixel[3]),
            alpha,
        ]
    }
}

fn write_pixel(
    destination: &mut [u8],
    pixel: Pixel,
    format: PixelFormat,
    observer: Option<&crate::theme::cvd::Observer>,
) -> Result<()> {
    // Observe the actual straight sample only after all layers and the matte.
    let straight = || -> Result<[u8; 4]> {
        let [r, g, b, a] = rgba8(pixel);
        let [r, g, b] = match observer {
            Some(view) => view.rgb([r, g, b])?,
            None => [r, g, b],
        };
        Ok([r, g, b, a])
    };
    match format {
        PixelFormat::Rgba8 => destination.copy_from_slice(&straight()?),
        PixelFormat::Bgra8 => {
            let [r, g, b, a] = straight()?;
            destination.copy_from_slice(&[b, g, r, a]);
        }
        PixelFormat::Rgb8 => {
            if pixel[3] < 1.0 {
                return Err(Error::Render(
                    "RGB8 cannot represent residual transparency; supply an opaque matte".into(),
                ));
            }
            destination.copy_from_slice(&straight()?[..3]);
        }
        PixelFormat::PremultipliedRgba8 | PixelFormat::PremultipliedBgra8 => {
            let mut samples = if observer.is_some() {
                let [r, g, b, a] = straight()?;
                let premultiply = |v| sample_byte(f64::from(v) / 255.0 * pixel[3]);
                [premultiply(r), premultiply(g), premultiply(b), a]
            } else {
                pixel.map(sample_byte)
            };
            if format == PixelFormat::PremultipliedBgra8 {
                samples.swap(0, 2);
            }
            destination.copy_from_slice(&samples);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn render(
    scene: &RasterScene,
    transform: skia::Transform,
    size: skia::IntSize,
    options: &PixelOptions,
) -> Result<Vec<u8>> {
    let root_css_to_device = Affine2D::matrix(
        f64::from(transform.sx),
        f64::from(transform.ky),
        f64::from(transform.kx),
        f64::from(transform.sy),
        f64::from(transform.tx),
        f64::from(transform.ty),
    )?;
    render_with_css_transform(scene, transform, root_css_to_device, size, options)
}

/// Tile-local premultiplied binary64 compositing bounds working storage by
/// the actual tile and isolated-group depth, rather than the entire page.
pub(crate) fn render_with_css_transform(
    scene: &RasterScene,
    transform: skia::Transform,
    root_css_to_device: Affine2D,
    size: skia::IntSize,
    options: &PixelOptions,
) -> Result<Vec<u8>> {
    let width = size.width() as usize;
    let height = size.height() as usize;
    let format = options.format.unwrap_or_default();
    let channels = format.channels();
    let order = options.row_order.unwrap_or_default();
    let observer = options.observer.map(crate::scales::CvdSpec::observer);
    let paper = options.matte.map_or([0.; 4], |matte| {
        [
            f64::from(matte.red()) / 255.,
            f64::from(matte.green()) / 255.,
            f64::from(matte.blue()) / 255.,
            1.,
        ]
    });
    let count = width
        .checked_mul(height)
        .and_then(|count| count.checked_mul(channels))
        .ok_or_else(|| Error::Render("raster sample count overflow".into()))?;
    crate::operation::check()?;
    let mut result = storage(count, 0_u8)?;
    let viewport = skia::IntRect::from_xywh(0, 0, size.width(), size.height())
        .expect("admitted raster viewport");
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
            let mut tile = Tile::new(region, viewport)?;
            if options.matte.is_some() {
                tile.pixels.fill(paper);
            }
            children(
                scene,
                scene.tree.root(),
                transform,
                root_css_to_device,
                &mut tile,
            )?;
            let span = region.width() as usize;
            crate::operation::check()?;
            for (row, pixels) in tile.pixels.chunks_exact(span).enumerate() {
                let row = y as usize + row;
                let stored_row = match order {
                    RowOrder::TopDown => row,
                    RowOrder::BottomUp => height - 1 - row,
                };
                let start = (stored_row * width + x as usize) * channels;
                for (destination, pixel) in result[start..start + span * channels]
                    .chunks_exact_mut(channels)
                    .zip(pixels)
                {
                    write_pixel(destination, *pixel, format, observer.as_ref())?;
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
          <g id="precise" opacity="0.49999999999999994">
            <rect x="400" y="2" width="20" height="16" fill="#B43214"/>
            <rect x="405" y="2" width="20" height="16" fill="#B43214"/>
          </g>
          <rect x="440" y="2" width="20" height="16" fill="#B43214" fill-opacity="0.49999999999999994"/>
          <path d="M 480 2 L 480 18" fill="none" stroke="#B43214" stroke-width="8" stroke-opacity="0.49999999999999994"/>
        </svg>"##;
        let scene = RasterScene::parse(svg.as_bytes()).unwrap();
        let pixels = render(
            &scene,
            skia::Transform::identity(),
            skia::IntSize::from_wh(520, 20).unwrap(),
            &PixelOptions::default(),
        )
        .unwrap();
        let at = |x: usize| &pixels[(10 * 520 + x) * 4..(10 * 520 + x + 1) * 4];
        assert_eq!(at(249), &[0, 0, 0, 0]);
        assert_eq!(at(251), &[180, 50, 20, 128]);
        assert_eq!(at(260), &[180, 50, 20, 128]);
        assert_eq!(at(280), &[0, 0, 0, 0]);
        assert_eq!(at(345), &[180, 50, 20, 128]);
        assert_eq!(at(355), &[180, 50, 20, 191]);
        assert_eq!(at(412), &[180, 50, 20, 127]);
        assert_eq!(at(450), &[180, 50, 20, 127]);
        assert_eq!(at(480), &[180, 50, 20, 127]);
    }

    #[test]
    fn final_sampling_disambiguates_a_rounded_half_byte() {
        // This represented alpha is just below 1.5/255, although the
        // ordinary binary64 multiply rounds its product to exactly 1.5.
        let alpha = 1.5 / 255.0;
        assert_eq!(rgba8([alpha, alpha, alpha, alpha]), [255, 255, 255, 1]);
        assert_eq!(rgba8([0.5, 0.5, 0.5, 0.5]), [255, 255, 255, 128]);
    }
}
