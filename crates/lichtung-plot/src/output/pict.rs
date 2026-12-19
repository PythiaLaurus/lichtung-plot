//! PICT v2 over the frozen publication page. One QuickDraw unit is one CSS
//! pixel. Clip before padding, and never send partial records to the caller.
mod records;
mod region;
#[cfg(test)]
mod tests;

use super::{
    ExportRegion, Format, Graphics, PngSizing, PublicationItem as Item, PublicationPaint as Paint,
    PublicationStroke,
};
use crate::{
    layout::{InkExtent, Rect},
    operation,
    render::ink::{dash_ink, stroke_outline},
    style::{BlendMode, FillRule},
    Color, Error, Output, Result,
};
use kurbo::{Affine, BezPath, PathEl, Shape};
use records::Picture;
use region::{grid, Region};
use std::sync::Arc;

// All coordinates in records are clipped to the nonnegative half of i16.
type Bounds = [u16; 4];

fn failure(reason: &str) -> Error {
    Error::Render(reason.to_owned().into())
}

fn bound(value: u32) -> Result<u16> {
    i16::try_from(value)
        .ok()
        .filter(|n| *n > 0)
        .map(i16::cast_unsigned)
        .ok_or_else(|| failure("QuickDraw dimensions must be 1..=32767"))
}

pub(super) fn encode(output: &Output, format: &Format) -> Result<Arc<[u8]>> {
    let plan = format.region.resolve(output.scene())?;
    let (width, height) = plan.size.raster_dimensions(PngSizing::Source)?;
    let frame = [0, 0, bound(height)?, bound(width)?];
    let mut file = Picture::new(frame);
    if let Some(m) = format.matte {
        file.color([m.red(), m.green(), m.blue()]);
        file.rect(frame);
    }
    let [left, right, top, bottom] = plan.padding;
    if !format.transparent && plan.padding.iter().any(|v| *v > 0.) {
        if let Some(paper) = output.scene().root_paper() {
            let [_, _, height, width] = frame;
            let r = width.saturating_sub(grid(right));
            let b = height.saturating_sub(grid(bottom));
            let l = grid(left);
            let t = grid(top);
            file.color(paper_color(paper, format)?);
            for bounds in [
                [0, 0, t, width],
                [b, 0, height, width],
                [t, 0, b, l],
                [t, r, b, width],
            ] {
                if !Region::rect(bounds).empty() {
                    file.rect(bounds);
                }
            }
        }
    }
    if let Some(clip) = plan.selected.intersection(plan.viewport) {
        if format.graphics == Some(Graphics::VectorOnly) {
            super::page::validate_vector(output, plan, format.encoding)?;
        }
        let origin = (left - plan.selected.left(), top - plan.selected.top());
        let transform = Affine::translate(origin);
        let clip = Region::rect(frame).shape(&(transform * rectangle(clip)), FillRule::NonZero)?;
        let state = State {
            transform,
            clip: Arc::new(clip),
            hidden: false,
            composite: false,
        };
        let page = output.device_page(format.transparent)?;
        let mut painter = Painter {
            file: &mut file,
            output,
            format,
            origin,
            state,
            stack: Vec::new(),
        };
        for (i, item) in page.items().enumerate() {
            operation::check()?;
            let layer = match item {
                Item::Fill { layer, .. }
                | Item::Stroke { layer, .. }
                | Item::GlyphRun { layer, .. }
                | Item::Image { layer, .. } => layer.unwrap_or("page"),
                _ => "page",
            };
            painter
                .item(&item)
                .map_err(|e| e.with_prefix(&format!("layer {layer}, paint item {}", i + 1)))?;
        }
    }
    Ok(file.finish().into())
}

fn rectangle(r: Rect) -> BezPath {
    kurbo::Rect::from_origin_size((r.left(), r.top()), (r.width(), r.height())).to_path(0.1)
}

fn paper_color(paper: Color, format: &Format) -> Result<[u8; 3]> {
    let a = paper.get_alpha();
    let rgb = [paper.red(), paper.green(), paper.blue()];
    if a >= 1. {
        return Ok(rgb);
    }
    let m = format
        .matte
        .ok_or_else(|| failure("translucent padding requires matte"))?;
    let back = [m.red(), m.green(), m.blue()];
    Ok(std::array::from_fn(|i| {
        crate::render::raster::sample_byte(
            (f64::from(rgb[i]) * a + f64::from(back[i]) * (1. - a)) / 255.,
        )
    }))
}

#[derive(Clone)]
struct State {
    transform: Affine,
    clip: Arc<Region>,
    hidden: bool,
    composite: bool,
}

struct Painter<'a> {
    file: &'a mut Picture,
    output: &'a Output,
    format: &'a Format,
    origin: (f64, f64),
    state: State,
    stack: Vec<State>,
}

impl Painter<'_> {
    fn item(&mut self, item: &Item<'_>) -> Result<()> {
        let st = &mut self.state;
        let map = st.transform;
        match *item {
            Item::PushTransform(matrix) => {
                self.stack.push(st.clone());
                st.transform *= Affine::new(matrix.coeffs());
            }
            Item::PushGroup { opacity, blend, .. } => {
                self.stack.push(st.clone());
                st.hidden |= opacity <= 0.;
                st.composite |= opacity < 1. || blend != BlendMode::Normal;
            }
            Item::PushClip { path, rule } => {
                self.stack.push(st.clone());
                st.clip = Arc::new(st.clip.shape(&(map * path.curves()), rule)?);
            }
            Item::Pop => *st = self.stack.pop().expect("balanced publication"),
            _ if st.hidden || st.clip.empty() => {}
            Item::Fill {
                path, paint, rule, ..
            } => self.paint(&(map * path.curves()), rule, paint, false)?,
            Item::Stroke {
                path, style, paint, ..
            } => {
                let path = path.curves();
                let line = style.dashes.is_empty()
                    && matches!(path.elements(), [PathEl::MoveTo(_), PathEl::LineTo(_)]);
                self.paint(
                    &(map * outline(&path, style)?),
                    FillRule::NonZero,
                    paint,
                    line,
                )?;
            }
            Item::GlyphRun { glyphs, paint, .. } => {
                for glyph in glyphs {
                    let shape =
                        map * Affine::new(glyph.transform.coeffs()) * glyph.outline.curves();
                    self.paint(&shape, FillRule::NonZero, &Paint::Solid(paint), false)?;
                }
            }
            Item::Image { image, rect, .. } => {
                let Some(dpi) = self.format.local_dpi() else {
                    return Ok(());
                };
                let footprint = map * rectangle(rect);
                let mask = st.clip.shape(&footprint, FillRule::NonZero)?;
                if mask.empty() {
                    return Ok(());
                }
                let [a, b, c, d, _, _] = map.as_coeffs();
                let bounds = footprint.bounding_box();
                if !st.composite
                    && b == 0.
                    && c == 0.
                    && a > 0.
                    && d > 0.
                    && bounds.x0 >= 0.
                    && bounds.y0 >= 0.
                    && bounds.x1 <= 32767.
                    && bounds.y1 <= 32767.
                {
                    let (width, height, rgba) = image.samples(rect, map.as_coeffs(), dpi)?;
                    if rgba.chunks_exact(4).all(|p| p[3] == 0) {
                        return Ok(());
                    }
                    if rgba.chunks_exact(4).all(|p| p[3] == 255) {
                        mask.emit(self.file, true)?;
                        let dst = [bounds.y0, bounds.x0, bounds.y1, bounds.x1].map(grid);
                        self.file.bitmap(dst, width, height, &rgba)?;
                        return Ok(());
                    }
                }
                self.local(&mask)?;
            }
        }
        Ok(())
    }

    fn paint(&mut self, path: &BezPath, rule: FillRule, paint: &Paint, line: bool) -> Result<()> {
        if matches!(paint, Paint::Solid(c) if c.get_alpha() <= 0.) {
            return Ok(());
        }
        let shape = self.state.clip.shape(path, rule)?;
        if shape.empty() {
            return Ok(());
        }
        if let Some(rgb) = paint.opaque_srgb8().filter(|_| !self.state.composite) {
            self.file.color(rgb);
            // Clips were intersected geometrically. Restore the page clip
            // after any preceding DirectBitsRect with its own local mask.
            self.file.clip(self.state.clip.bounds);
            let [t, l, b, r] = shape.bounds;
            if line && shape.rectangular() && (b - t == 1 || r - l == 1) {
                // QuickDraw includes both endpoints of a one-pixel line.
                self.file.words(&[7, 1, 1, 8, 8, 0x20, t, l, b - 1, r - 1]);
                Ok(())
            } else {
                shape.emit(self.file, false)
            }
        } else {
            self.local(&shape)
        }
    }

    // Sample the actual backdrop and dependent paint together, restricted to
    // this mark's support. A matte belongs behind the entire scene, never
    // between a translucent mark and an earlier vector.
    fn local(&mut self, shape: &Region) -> Result<()> {
        let dpi = self.format.local_dpi().ok_or_else(|| {
            failure("graphics=vector_only cannot express this paint or compositing group; select graphics=mixed")
        })?;
        let [t, l, b, r] = shape.bounds;
        let rect = Rect::new(
            f64::from(l) - self.origin.0,
            f64::from(t) - self.origin.1,
            f64::from(r - l),
            f64::from(b - t),
        )?;
        let options = self
            .format
            .pixel_options(PngSizing::Dpi(dpi))
            .region(ExportRegion::rect(rect));
        let pixels = self.output.scene().pixels(&options, None)?;
        let rgba = pixels.straight_rgba()?;
        if rgba.chunks_exact(4).any(|p| p[3] != 255) {
            return Err(failure(
                "QuickDraw cannot composite on an unknown background; supply matte or choose PNG",
            ));
        }
        shape.emit(self.file, true)?;
        self.file.bitmap(
            shape.bounds,
            pixels.width() as usize,
            pixels.height() as usize,
            &rgba,
        )
    }
}

fn outline(path: &BezPath, style: &PublicationStroke) -> Result<BezPath> {
    let expand = |run: &BezPath| {
        stroke_outline(
            run.iter(),
            style.width,
            style.cap,
            style.join,
            style.miter_limit,
        )
    };
    if style.dashes.is_empty() {
        return Ok(expand(path));
    }
    let mut result = BezPath::new();
    let extent = dash_ink(path, style.dash_offset, &style.dashes, |run| {
        result.extend(expand(run));
        Ok(InkExtent::Empty)
    })?;
    if extent == InkExtent::Unknown {
        return Err(failure("dash count exceeds QuickDraw path budget"));
    }
    Ok(result)
}
