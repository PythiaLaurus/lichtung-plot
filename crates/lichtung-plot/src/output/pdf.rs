//! A direct PDF device. Geometry never passes through an f32 `Rect`.
mod embed;
mod metadata;
mod outline;
mod path;
mod stream;
mod structure;
use structure::{PageTags, Structure};
#[rustfmt::skip]
mod writer;

use std::{collections::HashMap, sync::Arc};

use super::{Format, PdfBookmark};
use crate::{operation, style::BlendMode, Error, Output, Result};
use stream::Stream;
use writer::{Finish, Name, Pdf, Ref};

/// How PDF publishes the frozen native glyphs of a page.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PdfText {
    /// Draw the original glyph outlines without embedding font files.
    #[default]
    Outline,
    /// Show real text with the original face and Unicode mappings.
    /// Fail if the face or the source clusters cannot be embedded faithfully.
    Embedded,
}

const CATALOG: Ref = Ref::new(1);
const PAGES: Ref = Ref::new(2);

struct Document {
    dpi: Option<f64>,
    fonts: Option<embed::Fonts>,
    page_number: usize,
    structure: Option<Structure>,
    tags: Option<PageTags>,
    pdf: Pdf,
    next: i32,
    states: HashMap<(u64, BlendMode), Ref>,
}

fn count(n: usize) -> Result<i32> {
    i32::try_from(n).map_err(|_| Error::Render("PDF integer capacity exceeded".into()))
}

fn data(bytes: &[u8]) -> Result<&[u8]> {
    count(bytes.len())?;
    Ok(bytes)
}

// Keep binary64 precision in the file, within the real-number range of
// PDF readers using single-precision arithmetic. This also bounds the length
// of the fixed decimal representation of very small nonzero operands.
fn numbers<const N: usize>(values: [f64; N]) -> Result<[f64; N]> {
    for v in values {
        if v != 0. && !(f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&v.abs()) {
            return Err(Error::Render(
                format!("PDF cannot represent real operand {v}").into(),
            ));
        }
    }
    Ok(values)
}

pub(super) fn encode(
    outputs: &[Output],
    format: &Format,
    bookmarks: &[PdfBookmark],
) -> Result<Arc<[u8]>> {
    let total = count(outputs.len())?;
    let mut doc = Document {
        pdf: Pdf::new(),
        dpi: format.local_dpi(),
        fonts: (format.text == Some(PdfText::Embedded)).then(embed::Fonts::default),
        page_number: 0,
        structure: None,
        tags: None,
        next: 3,
        states: HashMap::new(),
    };
    doc.pdf.set_version(1, 7);
    if format.tagged.unwrap_or(false) {
        doc.structure = Some(Structure::new(&mut doc.next)?);
    }
    let outline = (!bookmarks.is_empty()).then(|| doc.id()).transpose()?;
    let metadata = format
        .metadata
        .as_deref()
        .map(|metadata| doc.metadata(metadata))
        .transpose()?;
    {
        let mut catalog = doc.pdf.catalog(CATALOG);
        catalog.pages(PAGES);
        if let Some(tree) = &doc.structure {
            catalog.pair(Name(b"StructTreeRoot"), tree.root);
            catalog.mark_info().marked(true);
        }
        if let Some(id) = metadata {
            catalog.metadata(id);
        }
        if let Some(root) = outline {
            catalog.outlines(root);
        }
    }
    let mut pages = Vec::with_capacity(outputs.len());
    for (index, output) in outputs.iter().enumerate() {
        operation::checkpoint()?;
        doc.page_number = index + 1;
        pages.push(
            doc.page(output, format)
                .map_err(|e| e.with_prefix(&format!("page {}", index + 1)))?,
        );
    }
    if let Some(root) = outline {
        doc.outline(root, bookmarks, &pages)?;
    }
    if let Some(tree) = doc.structure.take() {
        tree.write(&mut doc)?;
    }
    if let Some(fonts) = doc.fonts.take() {
        fonts.write(&mut doc)?;
    }
    doc.pdf.pages(PAGES).kids(pages).count(total);
    if doc.pdf.len() as u64 >= 10_000_000_000 {
        return Err(Error::Render(
            "PDF cross-reference offset exceeds ten digits".into(),
        ));
    }
    Ok(doc.pdf.finish().into())
}

// Content streams may allocate font references while borrowing the
// document's font inventory. Only the counter needs to be shared.
fn allocate(next: &mut i32) -> Result<Ref> {
    let id = Ref::new(*next);
    *next = next
        .checked_add(1)
        .ok_or_else(|| Error::Render("too many PDF objects".into()))?;
    Ok(id)
}

impl Document {
    fn id(&mut self) -> Result<Ref> {
        allocate(&mut self.next)
    }

    fn state(&mut self, alpha: f64, blend: BlendMode) -> Result<Ref> {
        let key = (alpha.to_bits(), blend);
        if let Some(&id) = self.states.get(&key) {
            return Ok(id);
        }
        let id = self.id()?;
        let [alpha] = numbers([alpha])?;
        let mut state = self.pdf.ext_graphics(id);
        state
            .pair(Name(b"ca"), alpha)
            .pair(Name(b"CA"), alpha)
            .pair(Name(b"BM"), Name(blend_name(blend)));
        self.states.insert(key, id);
        Ok(id)
    }

    fn form(&mut self, inner: Stream, bounds: [f64; 4]) -> Result<Ref> {
        let id = if let Some(id) = inner.tags.form {
            id
        } else {
            self.id()?
        };
        let stream = inner.content.finish();
        let mut form = self.pdf.form_xobject(id, data(stream.as_slice())?);
        if let Some(key) = inner.tags.key {
            form.struct_parents(key);
        }
        form.insert(Name(b"BBox")).array().items(bounds);
        form.insert(Name(b"Matrix"))
            .array()
            .items([1., 0., 0., 1., 0., 0.]);
        form.group()
            .transparency()
            .isolated(true)
            .color_space()
            .device_rgb();
        inner.resources.write(form.resources());
        Ok(id)
    }

    fn page(&mut self, output: &Output, format: &Format) -> Result<Ref> {
        let scene = output.scene();
        let plan = format.region.resolve(scene)?;
        let frame = plan.point_frame()?;
        let [x, y, width, height] = numbers(frame.page_box)?;
        // Acrobat's supported page range without a UserUnit override.
        if !(3.0..=14_400.).contains(&width) || !(3.0..=14_400.).contains(&height) {
            return Err(Error::Render(
                "PDF page must be between 3 and 14400 points per side".into(),
            ));
        }
        let page_id = if self.structure.is_some() {
            Some(self.id()?)
        } else {
            None
        };
        let mut stream = Stream::default();
        if page_id.is_some() {
            stream.content.begin_marked_content(Name(b"Artifact"));
        }
        if let Some(matte) = format.matte {
            stream.color(self, matte.into(), false)?;
            stream.content.op("re").operands([x, y, width, height]);
            stream.content.fill_nonzero();
        }
        if !format.transparent && plan.padding.iter().any(|&p| p > 0.) {
            if let Some(paper) = scene.root_paper() {
                let [left, right, top, bottom] = plan.padding.map(|p| p * 0.75);
                stream.content.save_state();
                stream.color(self, paper, false)?;
                stream.content.op("re").operands([x, y, width, height]);
                stream.content.op("re").operands(numbers([
                    left,
                    bottom,
                    width - left - right,
                    height - top - bottom,
                ])?);
                stream.content.fill_even_odd().restore_state();
            }
        }
        if page_id.is_some() {
            stream.content.end_marked_content();
        }
        if let Some(clip) = frame.clip_css_px {
            if format.graphics == Some(super::Graphics::VectorOnly) {
                super::page::validate_vector(output, plan, format.encoding)
                    .map_err(|e| e.with_prefix("PDF"))?;
            }
            let page = if self.fonts.is_some() {
                output.embedded_device_page(format.transparent)?
            } else {
                output.device_page(format.transparent)?
            };
            if let (Some(tree), Some(id)) = (&mut self.structure, page_id) {
                self.tags = Some(PageTags::prepare(&page, id, tree, &mut self.next)?);
            }
            stream
                .content
                .save_state()
                .op("cm")
                .operands(numbers(frame.css_to_pt)?);
            stream.content.op("re").operands(numbers([
                clip.left(),
                clip.top(),
                clip.width(),
                clip.height(),
            ])?);
            stream.content.clip_nonzero().end_path();
            stream.paint(self, &page, clip, frame.css_to_pt)?;
            stream.content.restore_state();
        }
        let id = if let Some(page_id) = page_id {
            let tags = if let Some(tags) = self.tags.take() {
                tags
            } else {
                PageTags::blank(
                    page_id,
                    self.structure.as_mut().expect("tagged document"),
                    &mut self.next,
                )?
            };
            tags.write(self)?;
            page_id
        } else {
            self.id()?
        };
        let contents = self.id()?;
        let bytes = stream.content.finish();
        self.pdf.stream(contents, data(bytes.as_slice())?).finish();
        let mut page = self.pdf.page(id);
        page.parent(PAGES).contents(contents);
        if let Some(key) = stream.tags.key {
            page.struct_parents(key);
        }
        for key in [Name(b"MediaBox"), Name(b"CropBox")] {
            page.insert(key).array().items(frame.page_box);
        }
        stream.resources.write(page.resources());
        Ok(id)
    }
}

fn blend_name(blend: BlendMode) -> &'static [u8] {
    match blend {
        BlendMode::Normal => b"Normal",
        BlendMode::Multiply => b"Multiply",
        BlendMode::Screen => b"Screen",
        BlendMode::Overlay => b"Overlay",
        BlendMode::Darken => b"Darken",
        BlendMode::Lighten => b"Lighten",
        BlendMode::ColorDodge => b"ColorDodge",
        BlendMode::ColorBurn => b"ColorBurn",
        BlendMode::HardLight => b"HardLight",
        BlendMode::SoftLight => b"SoftLight",
        BlendMode::Difference => b"Difference",
        BlendMode::Exclusion => b"Exclusion",
        BlendMode::Hue => b"Hue",
        BlendMode::Saturation => b"Saturation",
        BlendMode::Color => b"Color",
        BlendMode::Luminosity => b"Luminosity",
    }
}
