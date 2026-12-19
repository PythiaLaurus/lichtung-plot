//! Each isolated group owns its resource dictionary and is painted once.
//! All nesting is represented on an explicit stack.
use super::{
    numbers, path,
    writer::{writers::Resources, Content, Finish, Name, Ref},
    Document,
};
use crate::{
    composition::ImageRendering,
    coordinates::Affine2D,
    layout::Rect,
    output::{PublicationImage, PublicationItem, PublicationPage, PublicationPaint},
    style::{BlendMode, FillRule, Isolation},
    Color, Error, Result,
};

impl Default for Stream {
    fn default() -> Self {
        Self {
            content: Content::new(),
            resources: Inventory::default(),
        }
    }
}

pub(super) struct Stream {
    pub(super) content: Content,
    pub(super) resources: Inventory,
}

#[derive(Default)]
pub(super) struct Inventory {
    states: Vec<Ref>,
    objects: Vec<Ref>,
}

impl Inventory {
    pub(super) fn write(self, mut resources: Resources<'_>) {
        if !self.states.is_empty() {
            let mut dict = resources.ext_g_states();
            for (i, id) in self.states.into_iter().enumerate() {
                dict.pair(Name(format!("S{i}").as_bytes()), id);
            }
        }
        if !self.objects.is_empty() {
            let mut dict = resources.x_objects();
            for (i, id) in self.objects.into_iter().enumerate() {
                dict.pair(Name(format!("X{i}").as_bytes()), id);
            }
        }
    }
}

struct Group {
    parent: Stream,
    opacity: f64,
    blend: BlendMode,
    bounds: [f64; 4],
}

enum Scope {
    Graphics(Affine2D),
    Group(Group),
}

fn bounds(transform: Affine2D, clip: Rect) -> Result<[f64; 4]> {
    let inverse = transform
        .inverse()
        .ok_or_else(|| Error::Render("non-invertible PDF group transform".into()))?;
    let mut low = (f64::INFINITY, f64::INFINITY);
    let mut high = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for x in [clip.left(), clip.left() + clip.width()] {
        for y in [clip.top(), clip.top() + clip.height()] {
            let (u, v) = inverse.apply((x, y));
            low = (low.0.min(u), low.1.min(v));
            high = (high.0.max(u), high.1.max(v));
        }
    }
    numbers([low.0, low.1, high.0, high.1])
}

fn solid(paint: &PublicationPaint, layer: Option<&str>) -> Result<Color> {
    match paint {
        PublicationPaint::Solid(color) => Ok(*color),
        _ => Err(Error::Render(
            format!(
                "PDF layer {} needs a gradient or pattern",
                layer.unwrap_or("<unnamed>")
            )
            .into(),
        )),
    }
}

impl Stream {
    fn object(&mut self, id: Ref) {
        let n = self.resources.objects.len();
        self.resources.objects.push(id);
        self.content.x_object(Name(format!("X{n}").as_bytes()));
    }

    fn state(&mut self, doc: &mut Document, alpha: f64, blend: BlendMode) -> Result<()> {
        if alpha < 1. || blend != BlendMode::Normal {
            let id = doc.state(alpha, blend)?;
            let n = self.resources.states.len();
            self.resources.states.push(id);
            self.content
                .set_parameters(Name(format!("S{n}").as_bytes()));
        }
        Ok(())
    }

    pub(super) fn color(&mut self, doc: &mut Document, c: Color, stroke: bool) -> Result<()> {
        self.state(doc, c.get_alpha(), BlendMode::Normal)?;
        self.content
            .op(if stroke { "RG" } else { "rg" })
            .operands([c.red(), c.green(), c.blue()].map(|v| f64::from(v) / 255.));
        Ok(())
    }

    fn image(
        &mut self,
        doc: &mut Document,
        image: &PublicationImage,
        rect: Rect,
        sampling: ImageRendering,
        transform: Affine2D,
    ) -> Result<()> {
        if image.mime_type() == "image/svg+xml" {
            return Err(Error::Render(
                "PDF cannot directly replay an external SVG asset".into(),
            ));
        }
        // Strict preflight ruled out effective raster marks. Omit hidden
        // resources too, so the PDF contains no unused bitmap XObjects.
        let Some(dpi) = doc.dpi else {
            return Ok(());
        };
        let (width, height, rgba) = if let Some(field) = image.field() {
            let [a, b, c, d, _, _] = transform.coeffs();
            let size =
                crate::layout::RootSize::css(rect.width() * a.hypot(b), rect.height() * c.hypot(d));
            let (width, height) = size.raster_dimensions(crate::output::PngSizing::Dpi(dpi))?;
            let (cols, rows, data) = field.bake_rgba8(
                width.max(1) as usize,
                height.max(1) as usize,
                rect.width(),
                rect.height(),
            )?;
            (cols as usize, rows as usize, data)
        } else {
            image.decode_srgba8()?
        };
        let (w, h) = (super::count(width)?, super::count(height)?);
        let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
        let mut alpha = Vec::with_capacity(rgba.len() / 4);
        for row in rgba.chunks_exact(width * 4) {
            crate::operation::checkpoint()?;
            for px in row.chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
                alpha.push(px[3]);
            }
        }
        let interpolate = sampling == ImageRendering::Auto;
        let mask = if alpha.iter().any(|&v| v != 255) {
            let id = doc.id()?;
            let mut plane = doc.pdf.image_xobject(id, super::data(&alpha)?);
            plane
                .width(w)
                .height(h)
                .bits_per_component(8)
                .interpolate(interpolate)
                .color_space()
                .device_gray();
            Some(id)
        } else {
            None
        };
        let id = doc.id()?;
        let mut plane = doc.pdf.image_xobject(id, super::data(&rgb)?);
        plane
            .width(w)
            .height(h)
            .bits_per_component(8)
            .interpolate(interpolate)
            .color_space()
            .device_rgb();
        if let Some(mask) = mask {
            plane.s_mask(mask);
        }
        plane.finish();
        self.content.save_state().op("cm").operands(numbers([
            rect.width(),
            0.,
            0.,
            -rect.height(),
            rect.left(),
            rect.top() + rect.height(),
        ])?);
        self.object(id);
        self.content.restore_state();
        Ok(())
    }

    pub(super) fn paint(
        &mut self,
        doc: &mut Document,
        page: &PublicationPage,
        clip: Rect,
    ) -> Result<()> {
        let mut transform = Affine2D::identity();
        let mut stack = Vec::new();
        for item in page.items() {
            crate::operation::checkpoint()?;
            match item {
                PublicationItem::PushTransform(local) => {
                    stack.push(Scope::Graphics(transform));
                    transform = local.then(transform)?;
                    self.content
                        .save_state()
                        .op("cm")
                        .operands(numbers(local.coeffs())?);
                }
                PublicationItem::PushClip { path, rule } => {
                    stack.push(Scope::Graphics(transform));
                    self.content.save_state();
                    path::contours(&mut self.content, path)?;
                    path::clip(&mut self.content, rule);
                }
                PublicationItem::PushGroup {
                    opacity,
                    blend,
                    isolation,
                } => {
                    if opacity >= 1. && blend == BlendMode::Normal && isolation == Isolation::Auto {
                        stack.push(Scope::Graphics(transform));
                        self.content.save_state();
                    } else {
                        stack.push(Scope::Group(Group {
                            parent: std::mem::take(self),
                            opacity,
                            blend,
                            bounds: bounds(transform, clip)?,
                        }));
                    }
                }
                PublicationItem::Pop => match stack
                    .pop()
                    .ok_or_else(|| Error::Render("unbalanced PDF scope".into()))?
                {
                    Scope::Graphics(previous) => {
                        self.content.restore_state();
                        transform = previous;
                    }
                    Scope::Group(group) => {
                        let inner = std::mem::replace(self, group.parent);
                        let id = doc.form(inner, group.bounds)?;
                        self.content.save_state();
                        self.state(doc, group.opacity, group.blend)?;
                        self.object(id);
                        self.content.restore_state();
                    }
                },
                item => self.mark(doc, &item, transform)?,
            }
        }
        if !stack.is_empty() {
            return Err(Error::Render("unclosed PDF scope".into()));
        }
        Ok(())
    }

    fn mark(
        &mut self,
        doc: &mut Document,
        item: &PublicationItem<'_>,
        transform: Affine2D,
    ) -> Result<()> {
        self.content.save_state();
        match *item {
            PublicationItem::Fill {
                path,
                paint,
                rule,
                layer,
                ..
            } => {
                self.color(doc, solid(paint, layer)?, false)?;
                path::contours(&mut self.content, path)?;
                path::fill(&mut self.content, rule);
            }
            PublicationItem::Stroke {
                path,
                paint,
                style,
                layer,
            } => {
                self.color(doc, solid(paint, layer)?, true)?;
                path::pen(&mut self.content, style)?;
                path::contours(&mut self.content, path)?;
                self.content.stroke();
            }
            PublicationItem::GlyphRun { glyphs, paint, .. } => {
                self.color(doc, paint, false)?;
                for glyph in glyphs {
                    self.content
                        .save_state()
                        .op("cm")
                        .operands(numbers(glyph.transform.coeffs())?);
                    path::contours(&mut self.content, &glyph.outline)?;
                    path::fill(&mut self.content, FillRule::NonZero);
                    self.content.restore_state();
                }
            }
            PublicationItem::Image {
                image,
                rect,
                sampling,
                layer,
            } => {
                self.image(doc, image, rect, sampling, transform)
                    .map_err(|e| {
                        e.with_prefix(&format!("PDF layer {}", layer.unwrap_or("<unnamed>")))
                    })?;
            }
            _ => unreachable!("only leaf marks are passed to mark"),
        }
        self.content.restore_state();
        Ok(())
    }
}
