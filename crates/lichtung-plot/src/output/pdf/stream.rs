//! Each isolated group owns its resource dictionary and is painted once.
//! Each stream tracks nested graphics scopes on an explicit stack.
mod gradient;
mod pattern;

use super::{
    numbers, path,
    writer::{writers::Resources, Content, Finish, Name, Ref},
    Document,
};
use crate::{
    composition::ImageRendering,
    coordinates::Affine2D,
    layout::Rect,
    output::{
        PublicationImage, PublicationItem, PublicationPage, PublicationPaint, PublicationPath,
        PublicationStroke,
    },
    style::{BlendMode, FillRule, Isolation},
    Color, Error, Result,
};

impl Default for Stream {
    fn default() -> Self {
        Self {
            tags: super::structure::StreamTags::default(),
            content: Content::new(),
            resources: Inventory::default(),
            initial: Affine2D::identity(),
            to_page: Affine2D::identity(),
        }
    }
}

pub(super) struct Stream {
    pub(super) tags: super::structure::StreamTags,
    pub(super) content: Content,
    pub(super) resources: Inventory,
    // Patterns refer to the initial user space of their enclosing stream.
    // Sampling, in contrast, always refers to the final CSS page axes.
    initial: Affine2D,
    to_page: Affine2D,
}

#[derive(Default)]
pub(super) struct Inventory {
    fonts: std::collections::BTreeSet<Ref>,
    states: Vec<Ref>,
    objects: Vec<Ref>,
    patterns: Vec<Ref>,
}

impl Inventory {
    pub(super) fn write(self, mut resources: Resources<'_>) {
        if !self.fonts.is_empty() {
            let mut dict = resources.fonts();
            for id in self.fonts {
                dict.pair(Name(format!("F{}", id.get()).as_bytes()), id);
            }
        }
        if !self.states.is_empty() {
            let mut dict = resources.ext_g_states();
            for (i, id) in self.states.into_iter().enumerate() {
                dict.pair(Name(format!("S{i}").as_bytes()), id);
            }
        }
        if !self.patterns.is_empty() {
            let mut dict = resources.patterns();
            for (i, id) in self.patterns.into_iter().enumerate() {
                dict.pair(Name(format!("P{i}").as_bytes()), id);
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
    Group(Box<Group>),
}

// The sampled resource covers only this mark. Its final local axes
// determine density; the surrounding page and supplied photos stay intact.
fn samples(
    image: &PublicationImage,
    rect: Rect,
    transform: Affine2D,
    dpi: f64,
) -> Result<(usize, usize, Vec<u8>)> {
    use resvg::tiny_skia::{IntSize, Pixmap, Transform};

    if !image.has_pixel_field() && image.mime_type() != "image/svg+xml" {
        return image.decode_srgba8();
    }
    let [a, b, c, d, _, _] = transform.coeffs();
    let size = crate::layout::RootSize::css(rect.width() * a.hypot(b), rect.height() * c.hypot(d));
    let (width, height) = size.raster_dimensions(crate::output::PngSizing::Dpi(dpi))?;
    let (cols, rows) = (width.max(1) as usize, height.max(1) as usize);
    if let Some(field) = image.field() {
        let (_, _, data) = field.bake_rgba8(cols, rows, rect.width(), rect.height())?;
        return Ok((cols, rows, data));
    }
    if image.requires_viewer_fonts() {
        return Err(Error::Render(
            "PDF requires outlined text in sealed SVG assets".into(),
        ));
    }
    let tree = crate::composition::raster_svg(image.as_bytes())?;
    let (width, height, rgba) = crate::render::pixel_field::allocate_rgba8_buffer(cols, rows)?;
    let target = IntSize::from_wh(width, height)
        .ok_or_else(|| Error::Render("invalid PDF image dimensions".into()))?;
    let mut pixmap = Pixmap::from_vec(rgba, target)
        .ok_or_else(|| Error::Render("invalid PDF image storage".into()))?;
    let source = tree.size();
    let scale = Transform::from_scale(
        target.to_size().width() / source.width(),
        target.to_size().height() / source.height(),
    );
    if !scale.is_valid() {
        return Err(Error::Render("unrepresentable PDF image transform".into()));
    }
    crate::operation::checkpoint()?;
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    crate::operation::checkpoint()?;
    Ok((cols, rows, pixmap.take_demultiplied()))
}

#[derive(Clone, Copy)]
enum Pass<'a> {
    Fill(FillRule),
    Stroke(&'a PublicationStroke),
}

impl Pass<'_> {
    fn draw(self, content: &mut Content, path: &PublicationPath) -> Result<()> {
        if let Self::Stroke(style) = self {
            path::pen(content, style)?;
        }
        path::contours(content, path)?;
        match self {
            Self::Fill(rule) => path::fill(content, rule),
            Self::Stroke(_) => {
                content.stroke();
            }
        }
        Ok(())
    }
}

impl Stream {
    fn paint_path(
        &mut self,
        doc: &mut Document,
        path: &PublicationPath,
        paint: &PublicationPaint,
        pass: Pass<'_>,
        layer: Option<&str>,
        transform: Affine2D,
    ) -> Result<()> {
        if let PublicationPaint::Solid(color) = paint {
            self.color(doc, *color, matches!(pass, Pass::Stroke(_)))?;
            return pass.draw(&mut self.content, path);
        }
        match paint {
            PublicationPaint::Hatch { .. } | PublicationPaint::Tile(_) => {
                self.pattern(doc, path, paint, pass, transform)
            }
            _ => self.gradient(doc, path, paint, pass),
        }
        .map_err(|e| e.with_prefix(&format!("PDF layer {}", layer.unwrap_or("<unnamed>"))))
    }

    pub(super) fn use_font(&mut self, id: Ref, size: f64) -> Result<()> {
        self.resources.fonts.insert(id);
        self.content
            .op("Tf")
            .operand(Name(format!("F{}", id.get()).as_bytes()))
            .operand(numbers([size])?[0]);
        Ok(())
    }

    fn object(&mut self, id: Ref) {
        let n = self.resources.objects.len();
        self.resources.objects.push(id);
        self.content.x_object(Name(format!("X{n}").as_bytes()));
    }

    fn apply_state(&mut self, id: Ref) {
        let n = self.resources.states.len();
        self.resources.states.push(id);
        self.content
            .set_parameters(Name(format!("S{n}").as_bytes()));
    }

    fn state(&mut self, doc: &mut Document, alpha: f64, blend: BlendMode) -> Result<()> {
        if alpha < 1. || blend != BlendMode::Normal {
            let id = doc.state(alpha, blend)?;
            self.apply_state(id);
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
        // Strict preflight ruled out effective raster marks. Omit hidden
        // resources too, so the PDF contains no unused bitmap XObjects.
        let Some(dpi) = doc.dpi else {
            return Ok(());
        };
        let (width, height, rgba) = samples(image, rect, transform.then(self.to_page)?, dpi)?;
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
        let placement = Affine2D::matrix(
            rect.width(),
            0.,
            0.,
            -rect.height(),
            rect.left(),
            rect.top() + rect.height(),
        )?
        .then(transform)?;
        self.content
            .save_state()
            .op("cm")
            .operands(numbers(placement.coeffs())?);
        self.object(id);
        self.content.restore_state();
        Ok(())
    }

    pub(super) fn paint(
        &mut self,
        doc: &mut Document,
        page: &PublicationPage,
        clip: Rect,
        css_to_pt: [f64; 6],
    ) -> Result<()> {
        let [xx, yx, xy, yy, tx, ty] = css_to_pt;
        self.initial = Affine2D::matrix(xx, yx, xy, yy, tx, ty)?;
        self.items(doc, page.items(), clip, doc.tags.is_some())
    }

    fn items<'a>(
        &mut self,
        doc: &mut Document,
        items: impl Iterator<Item = PublicationItem<'a>>,
        clip: Rect,
        tagged: bool,
    ) -> Result<()> {
        let mut transform = Affine2D::identity();
        let mut stack = Vec::new();
        for (index, item) in items.enumerate() {
            crate::operation::checkpoint()?;
            match item {
                PublicationItem::PushTransform(local) => {
                    stack.push(Scope::Graphics(transform));
                    transform = local.then(transform)?;
                    self.content.save_state();
                }
                PublicationItem::PushClip { path, rule } => {
                    stack.push(Scope::Graphics(transform));
                    self.content.save_state();
                    path::mapped_contours(&mut self.content, path, transform, Some(clip))?;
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
                        let mut group = Self {
                            to_page: self.to_page,
                            ..Self::default()
                        };
                        if tagged {
                            group.tags.form = Some(doc.id()?);
                        }
                        stack.push(Scope::Group(Box::new(Group {
                            parent: std::mem::replace(self, group),
                            opacity,
                            blend,
                            // A group's children and its BBox share the page's CSS
                            // coordinate system, including in nested placements.
                            bounds: numbers([
                                clip.left(),
                                clip.top(),
                                clip.left() + clip.width(),
                                clip.top() + clip.height(),
                            ])?,
                        })));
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
                item => {
                    if tagged {
                        doc.tags.as_mut().expect("page structure").begin(
                            doc.structure.as_mut().expect("document structure"),
                            &mut self.tags,
                            index,
                            &mut self.content,
                        )?;
                    }
                    self.mark(doc, &item, transform, clip)?;
                    if tagged {
                        self.content.end_marked_content();
                    }
                }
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
        clip: Rect,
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
                if let PublicationPaint::Solid(color) = paint {
                    self.color(doc, *color, false)?;
                    path::mapped_contours(&mut self.content, path, transform, Some(clip))?;
                    path::fill(&mut self.content, rule);
                } else {
                    self.content.op("cm").operands(numbers(transform.coeffs())?);
                    self.paint_path(doc, path, paint, Pass::Fill(rule), layer, transform)?;
                }
            }
            PublicationItem::Stroke {
                path,
                paint,
                style,
                layer,
            } => {
                // Both the original pen and any shading use local coordinates.
                self.content.op("cm").operands(numbers(transform.coeffs())?);
                self.paint_path(doc, path, paint, Pass::Stroke(style), layer, transform)?;
            }
            PublicationItem::GlyphRun { glyphs, paint, .. } => {
                self.color(doc, paint, false)?;
                if let Some(fonts) = &mut doc.fonts {
                    fonts.show(self, item, transform, doc.page_number, &mut doc.next)?;
                } else {
                    for glyph in glyphs {
                        self.content
                            .save_state()
                            .op("cm")
                            .operands(numbers(glyph.transform.then(transform)?.coeffs())?);
                        path::contours(&mut self.content, &glyph.outline)?;
                        path::fill(&mut self.content, FillRule::NonZero);
                        self.content.restore_state();
                    }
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
