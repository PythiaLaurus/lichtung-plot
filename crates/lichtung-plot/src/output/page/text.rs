//! Visual runs, rules and graphics use the same placement masks and pen
//! coordinates as native outlined text. No source lookup or shaping here.
use std::collections::hash_map::Entry;
use std::ops::Range;
use std::sync::Arc;

use crate::composition::ImageRendering;
use crate::coordinates::Affine2D;
use crate::elements::Path2D;
use crate::font::canonical::{DesignMetrics, FrozenFontRegistry, GlyphInk};
use crate::layout::text::inline::boxes::stretch::Record;
use crate::layout::Rect;
use crate::render::primitives::{
    outline_design_glyph, validate_design_glyph, CanonicalImage, CanonicalPlannedText,
    CanonicalRule, CanonicalTextPayload,
};
use crate::style::{BlendMode, FillRule, Isolation};
use crate::{Color, Error, Result};

use super::build::{matrix, Builder};
use super::{Op, PublicationFont, PublicationItem, PublicationPath};

/// A positioned occurrence in a single native face. Paint each nonempty
/// outline independently with the nonzero rule and its own design transform.
#[derive(Debug, Clone)]
pub struct PublicationGlyph {
    /// Actual glyph identifier within the run's face.
    pub glyph_id: u16,
    /// Shaping cluster, a byte offset in the run's source.
    pub cluster: u32,
    /// Design units (y up) to the current CSS space (y down).
    pub transform: Affine2D,
    /// Shared outline in face design units. A space can have an empty path.
    pub outline: PublicationPath,
}

impl PublicationGlyph {
    /// Final baseline origin before any enclosing `PushTransform`.
    pub fn position(&self) -> (f64, f64) {
        let [_, _, _, _, x, y] = self.transform.coeffs();
        (x, y)
    }
}

pub(super) struct CachedGlyph {
    metrics: DesignMetrics,
    ink: Option<GlyphInk>,
    path: PublicationPath,
}

pub(super) struct Run {
    font: PublicationFont,
    glyphs: Vec<PublicationGlyph>,
    source: Arc<str>,
    span: Range<usize>,
    font_size: f64,
    paint: Color,
    bidi_level: u8,
    construction_part: bool,
    pub(super) math: bool,
}

impl Run {
    pub(super) fn view<'a>(&'a self, layer: Option<&'a str>) -> PublicationItem<'a> {
        PublicationItem::GlyphRun {
            font: &self.font,
            glyphs: &self.glyphs,
            source: &self.source,
            span: self.span.clone(),
            font_size: self.font_size,
            paint: self.paint,
            bidi_level: self.bidi_level,
            construction_part: self.construction_part,
            layer,
        }
    }
}

impl Builder {
    fn mask(&mut self, mask: Option<kurbo::BezPath>) -> Result<bool> {
        let Some(path) = mask else { return Ok(false) };
        self.push(Op::Clip(
            Path2D::from_bez_checked(&path, FillRule::NonZero)?.into(),
            FillRule::NonZero,
        ))?;
        Ok(true)
    }

    fn graphic(&mut self, text: &CanonicalTextPayload, image: &CanonicalImage) -> Result<()> {
        let content = &image.graphic.content;
        let resource = self.resource(content.asset_view(), None)?;
        let masked = self.mask(text.unit_clip(image.unit))?;
        let transform = matrix(text.transform(image.unit).as_coeffs())?;
        if !transform.is_identity() {
            self.push(Op::Transform(transform))?;
        }
        self.push(Op::Image(
            resource,
            Rect::from_canonical(image.viewport)?,
            ImageRendering::Auto,
        ))?;
        if !transform.is_identity() {
            self.push(Op::Pop)?;
        }
        if masked {
            self.push(Op::Pop)?;
        }
        Ok(())
    }

    fn rule(&mut self, text: &CanonicalTextPayload, rule: &CanonicalRule) -> Result<()> {
        let masked = self.mask(text.unit_clip(rule.unit()))?;
        let groups = rule.groups(text);
        if let Some(groups) = groups {
            for &alpha in groups.open.iter().rev() {
                self.push(Op::Group(
                    f64::from(alpha),
                    BlendMode::Normal,
                    Isolation::Isolate,
                ))?;
            }
        }
        let path = rule.path(text);
        if !path.is_empty() {
            self.shape(
                Path2D::from_bez_checked(&path, FillRule::NonZero)?.into(),
                rule.paint,
                false,
                None,
            )?;
        }
        if let Some(groups) = groups {
            for _ in 0..groups.close {
                self.push(Op::Pop)?;
            }
        }
        if masked {
            self.push(Op::Pop)?;
        }
        Ok(())
    }

    pub(super) fn text(
        &mut self,
        command: &CanonicalPlannedText,
        fonts: Option<&FrozenFontRegistry>,
    ) -> Result<()> {
        let fonts = command.retained_fonts().map(AsRef::as_ref).or(fonts);
        let text = &command.0;
        let reading = text.reading.as_ref().map_or_else(
            || text.text.original_source(),
            |reading| reading.text.as_str(),
        );
        if !reading.is_empty() {
            if !self.description.is_empty() {
                self.description.push('\n');
            }
            self.description.push_str(reading);
        }
        let source = Arc::<str>::from(text.text.source.as_str());
        for (line, placed) in text.lines.iter().enumerate() {
            let masked = self.mask(text.travel_clip(line))?;
            let mut images = placed.images.iter().peekable();
            let mut rules = placed.rules.iter().peekable();
            for index in 0..placed.runs.len() {
                while let Some(image) = images.next_if(|image| image.before_run == index) {
                    self.graphic(text, image)?;
                }
                while let Some(rule) = rules.next_if(|rule| rule.before_run == index) {
                    self.rule(text, rule)?;
                }
                let fonts = fonts
                    .ok_or_else(|| Error::Render("missing frozen publication fonts".into()))?;
                self.run(text, fonts, &source, line, index)?;
            }
            // Trailing graphics and rules also occur on lines with no runs.
            for image in images {
                self.graphic(text, image)?;
            }
            for rule in rules {
                self.rule(text, rule)?;
            }
            if masked {
                self.push(Op::Pop)?;
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        text: &CanonicalTextPayload,
        fonts: &FrozenFontRegistry,
        source: &Arc<str>,
        line_index: usize,
        index: usize,
    ) -> Result<()> {
        let line = &text.text.lines[line_index];
        let geometry = &text.lines[line_index].runs[index];
        let run = geometry.shaped(line);
        if geometry.glyphs.is_empty() {
            return Ok(());
        }
        let font =
            if let Some(font) = self.fonts.iter().find(|f| {
                f.file_digest() == run.face.sha256 && f.face_index() == run.face.face_index
            }) {
                font.clone()
            } else {
                let font = PublicationFont::new(fonts, run.face)?;
                self.fonts.push(font.clone());
                font
            };
        let scale = geometry.font_size / f64::from(run.units_per_em);
        let mut glyphs = Vec::new();
        crate::data::source::reserve_source(&mut glyphs, geometry.glyphs.len())?;
        for (glyph, origin) in geometry.glyph_slice(line).iter().zip(&geometry.glyphs) {
            crate::operation::check()?;
            let outline = match self.glyphs.entry((glyph.face, glyph.glyph_id)) {
                Entry::Occupied(entry) => {
                    let design = entry.get();
                    validate_design_glyph(run, glyph, design.metrics, design.ink)?;
                    design.path.clone()
                }
                Entry::Vacant(entry) => {
                    let design = outline_design_glyph(fonts, run, glyph)?;
                    let path = PublicationPath::from(Path2D::from_bez_checked(
                        &design.path,
                        FillRule::NonZero,
                    )?);
                    entry.insert(CachedGlyph {
                        metrics: design.metrics,
                        ink: design.ink,
                        path: path.clone(),
                    });
                    path
                }
            };
            glyphs.push(PublicationGlyph {
                glyph_id: glyph.glyph_id,
                cluster: glyph.cluster,
                outline,
                transform: matrix(
                    text.glyph_transform(geometry.unit, *origin, scale)
                        .as_coeffs(),
                )?,
            });
        }
        let fragment = geometry.fragment(line);
        let source =
            fragment.map_or_else(|| source.clone(), |f| Arc::from(f.source.display.as_str()));
        let construction_part = fragment.is_some_and(|f| {
            f.construction
                .is_some_and(|origin| matches!(origin.record, Record::Part(_)))
        });
        let masked = self.mask(text.unit_clip(geometry.unit))?;
        self.push(Op::GlyphRun(Box::new(Run {
            font,
            glyphs,
            source,
            span: geometry.span.start_byte as usize..geometry.span.end_byte as usize,
            font_size: geometry.font_size,
            paint: run
                .style
                .as_ref()
                .map_or(text.text.style.paint, |style| style.paint),
            bidi_level: run.bidi_level,
            construction_part,
            math: fragment.is_some_and(|f| matches!(f.source.declaration, crate::TextRun::Math(_))),
        })))?;
        if masked {
            self.push(Op::Pop)?;
        }
        Ok(())
    }
}
