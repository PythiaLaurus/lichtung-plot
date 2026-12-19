//! Classic GDI publication. Geometry stays in final CSS coordinates up to the
//! individual writer's checked conversion to its logical device grid.
mod emf;
mod image;
#[cfg(test)]
mod tests;
mod wmf;

use super::{
    format::Encoding, Format, Graphics, PublicationItem as Item, PublicationPaint as Paint,
    PublicationStroke, RegionPlan,
};
use crate::{
    layout::InkExtent,
    operation,
    render::ink::{
        dash_ink,
        geometry::{close_for_fill, ClipPath},
        stroke_outline,
    },
    style::{BlendMode, FillRule},
    Error, Output, Result,
};
use emfsdk::ColorRef;
use image::Dib;
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use std::sync::Arc;

fn failure(message: &str) -> Error {
    Error::Render(message.to_owned().into())
}
#[expect(clippy::needless_pass_by_value, reason = "adapter for Result::map_err")]
fn sdk(error: emfsdk::Error) -> Error {
    Error::Render(format!("metafile record: {error}").into())
}

fn color([red, green, blue]: [u8; 3]) -> ColorRef {
    ColorRef {
        red,
        green,
        blue,
        reserved: 0,
    }
}
fn winding(rule: FillRule) -> u16 {
    match rule {
        FillRule::NonZero => 2,
        FillRule::EvenOdd => 1,
    }
}

fn coordinate(value: f64) -> Result<i32> {
    let value = value.round();
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value) {
        return Err(failure("logical coordinate exceeds signed 32-bit range"));
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "checked signed 32-bit range"
    )]
    Ok(value as i32)
}

fn rectangle(rect: crate::layout::Rect) -> Rect {
    Rect::from_origin_size((rect.left(), rect.top()), (rect.width(), rect.height()))
}

// Recognize only a single, axis-aligned traversal, including reversed winding.
fn rectangular(path: &BezPath) -> Option<Rect> {
    let elements = path
        .elements()
        .strip_suffix(&[PathEl::ClosePath])
        .unwrap_or(path.elements());
    let [PathEl::MoveTo(a), PathEl::LineTo(b), PathEl::LineTo(c), PathEl::LineTo(d), tail @ ..] =
        elements
    else {
        return None;
    };
    if !(tail.is_empty() || tail == [PathEl::LineTo(*a)]) {
        return None;
    }
    let edge =
        |p: &Point, q: &Point| p.x.to_bits() == q.x.to_bits() || p.y.to_bits() == q.y.to_bits();
    let bounds = path.bounding_box();
    (edge(a, b)
        && edge(b, c)
        && edge(c, d)
        && edge(d, a)
        && *a != *c
        && *b != *d
        && !bounds.is_zero_area())
    .then_some(bounds)
}

trait Device {
    fn clip(&mut self, mask: &ClipPath) -> Result<()>;
    fn restore(&mut self) -> Result<()>;
    fn fill(
        &mut self,
        path: &BezPath,
        rule: FillRule,
        rgb: [u8; 3],
        masks: &[ClipPath],
    ) -> Result<()>;
    // Return false when the device needs the exact expanded stroke instead.
    fn stroke(
        &mut self,
        _path: &BezPath,
        _style: &PublicationStroke,
        _map: Affine,
        _rgb: [u8; 3],
    ) -> Result<bool> {
        Ok(false)
    }
    fn bitmap(&mut self, dib: Dib) -> Result<()>;
    fn finish(self) -> Result<Vec<u8>>;
}

pub(super) fn encode(output: &Output, format: &Format) -> Result<Arc<[u8]>> {
    let plan = format.region.resolve(output.scene())?;
    let size = plan.size.dimensions()?;
    let bytes = match format.encoding {
        Encoding::Emf(_) => emf::Emf::new(size)
            .and_then(|device| draw(device, output, format, plan))
            .map_err(|e| e.with_prefix("EMF page 1"))?,
        Encoding::Wmf(_, units) => wmf::Wmf::new(size, units)
            .and_then(|device| draw(device, output, format, plan))
            .map_err(|e| e.with_prefix("WMF page 1"))?,
        _ => unreachable!(),
    };
    Ok(bytes.into())
}

fn draw(
    mut device: impl Device,
    output: &Output,
    format: &Format,
    plan: RegionPlan,
) -> Result<Vec<u8>> {
    let [left, right, top, bottom] = plan.padding;
    let frame = Rect::from_origin_size(Point::ORIGIN, plan.size.dimensions()?);
    if let Some(m) = format.matte {
        device.fill(
            &frame.to_path(0.),
            FillRule::NonZero,
            [m.red(), m.green(), m.blue()],
            &[],
        )?;
    }
    if !format.transparent && plan.padding.iter().any(|x| *x > 0.) {
        if let Some(paper) = output.scene().root_paper() {
            let mut ring = frame.to_path(0.);
            ring.extend(Rect::new(left, top, frame.x1 - right, frame.y1 - bottom).to_path(0.));
            let rgb = image::paper_rgb(paper, format)?;
            if let Some(rgb) = rgb {
                device.fill(&ring, FillRule::EvenOdd, rgb, &[])?;
            }
        }
    }
    let Some(selection) = plan.selected.intersection(plan.viewport) else {
        return device.finish();
    };
    if format.graphics == Some(Graphics::VectorOnly) {
        super::page::validate_vector(output, plan, format.encoding)?;
    }
    let origin = kurbo::Vec2::new(left - plan.selected.left(), top - plan.selected.top());
    let clip = rectangle(selection) + origin;
    let outer = ClipPath {
        path: clip.to_path(0.),
        rule: FillRule::NonZero,
    };
    device.clip(&outer)?;
    let page = output.device_page(format.transparent)?;
    let mut painter = Painter {
        device,
        output,
        format,
        origin,
        state: State {
            transform: Affine::translate(origin),
            clip,
            hidden: false,
            composite: false,
        },
        masks: vec![outer],
        stack: Vec::new(),
    };
    for (index, item) in page.items().enumerate() {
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
            .map_err(|e| e.with_prefix(&format!("layer {layer}, paint item {}", index + 1)))?;
    }
    painter.device.restore()?;
    painter.device.finish()
}

#[derive(Clone, Copy)]
struct State {
    transform: Affine,
    clip: Rect,
    hidden: bool,
    composite: bool,
}

struct Painter<'a, D> {
    device: D,
    output: &'a Output,
    format: &'a Format,
    origin: kurbo::Vec2,
    state: State,
    masks: Vec<ClipPath>,
    stack: Vec<(State, usize)>,
}

impl<D: Device> Painter<'_, D> {
    fn item(&mut self, item: &Item<'_>) -> Result<()> {
        let saved = (self.state, self.masks.len());
        let map = self.state.transform;
        match *item {
            Item::PushTransform(local) => {
                self.stack.push(saved);
                self.state.transform *= Affine::new(local.coeffs());
            }
            Item::PushGroup { opacity, blend, .. } => {
                self.stack.push(saved);
                self.state.hidden |= opacity <= 0.;
                self.state.composite |= opacity < 1. || blend != BlendMode::Normal;
            }
            Item::PushClip { path, rule } => {
                self.stack.push(saved);
                if !self.state.hidden {
                    let path = map * close_for_fill(&path.curves());
                    self.state.clip = self.state.clip.intersect(path.bounding_box());
                    self.state.hidden = path.is_empty() || self.state.clip.is_zero_area();
                    if !self.state.hidden {
                        let mask = ClipPath { path, rule };
                        self.device.clip(&mask)?;
                        self.masks.push(mask);
                    }
                }
            }
            Item::Pop => {
                let (state, count) = self.stack.pop().expect("balanced publication");
                if self.masks.len() > count {
                    self.device.restore()?;
                    self.masks.truncate(count);
                }
                self.state = state;
            }
            _ if self.state.hidden => {}
            Item::Fill {
                path, paint, rule, ..
            } => self.paint(&(map * path.curves()), rule, paint)?,
            Item::Stroke {
                path, style, paint, ..
            } if style.width > 0. => {
                let path = path.curves();
                if let Some(rgb) = paint.opaque_srgb8().filter(|_| !self.state.composite) {
                    if self.device.stroke(&path, style, map, rgb)? {
                        return Ok(());
                    }
                }
                self.paint(&(map * outline(&path, style)?), FillRule::NonZero, paint)?;
            }
            Item::Stroke { .. } => {}
            Item::GlyphRun { glyphs, paint, .. } => {
                for glyph in glyphs {
                    operation::check()?;
                    let path = map * Affine::new(glyph.transform.coeffs()) * glyph.outline.curves();
                    self.paint(&path, FillRule::NonZero, &Paint::Solid(paint))?;
                }
            }
            Item::Image { image, rect, .. } => self.image(image, rect)?,
        }
        Ok(())
    }

    fn paint(&mut self, path: &BezPath, rule: FillRule, paint: &Paint) -> Result<()> {
        if path.is_empty() || matches!(paint, Paint::Solid(c) if c.get_alpha() <= 0.) {
            return Ok(());
        }
        if !path.is_finite() {
            return Err(failure("non-finite path geometry"));
        }
        if path
            .bounding_box()
            .intersect(self.state.clip)
            .is_zero_area()
        {
            return Ok(());
        }
        if let Some(rgb) = paint.opaque_srgb8().filter(|_| !self.state.composite) {
            self.device.fill(path, rule, rgb, &self.masks)
        } else {
            self.local(path, rule)
        }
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
        return Err(failure("dash count exceeds the path budget"));
    }
    Ok(result)
}
