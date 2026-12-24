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
    pub(super) text_id: usize,
    pub(super) math: bool,
    pub(super) panel_tag: bool,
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
        let text_id = self.next_text_id;
        self.next_text_id += 1;
        let source = Arc::<str>::from(text.text.source.as_str());
        for (line, placed) in text.lines.iter().enumerate() {
            let masked = self.mask(text.travel_clip(line))?;
            let mut images = placed.images.iter().peekable();
            let mut rules = placed.rules.iter().peekable();
            let start = self.items.len();
            let mut index = 0;
            while index < placed.runs.len() {
                while let Some(image) = images.next_if(|image| image.before_run == index) {
                    self.graphic(text, image)?;
                }
                while let Some(rule) = rules.next_if(|rule| rule.before_run == index) {
                    self.rule(text, rule)?;
                }
                let fonts = fonts
                    .ok_or_else(|| Error::Render("missing frozen publication fonts".into()))?;
                let end = if self.text_order == super::build::TextOrder::Logical {
                    construction_end(text, line, index)?
                } else {
                    index + 1
                };
                self.run(text, fonts, &source, line, index..end, text_id)?;
                index = end;
            }
            if self.text_order == super::build::TextOrder::Logical {
                order_prose(&mut self.items[start..], &source)?;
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
        indices: Range<usize>,
        text_id: usize,
    ) -> Result<()> {
        let line = &text.text.lines[line_index];
        let pieces = &text.lines[line_index].runs[indices];
        let geometry = &pieces[0];
        let run = geometry.shaped(line);
        if geometry.glyphs.is_empty() {
            return Ok(());
        }
        let font = if let Some(font) = self.fonts.iter().find(|f| f.identity == run.face) {
            font.clone()
        } else {
            let font = PublicationFont::new(fonts, run.face)?;
            self.fonts.push(font.clone());
            font
        };
        let scale = geometry.font_size / f64::from(run.units_per_em);
        let mut glyphs = Vec::new();
        crate::data::source::reserve_source(
            &mut glyphs,
            if pieces.len() > 1 {
                pieces.len()
            } else {
                geometry.glyphs.len()
            },
        )?;
        for (glyph, origin) in pieces
            .iter()
            .flat_map(|piece| piece.glyph_slice(line).iter().zip(&piece.glyphs))
        {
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
        let mut source =
            fragment.map_or_else(|| source.clone(), |f| Arc::from(f.source.display.as_str()));
        let construction_part = fragment.is_some_and(|f| {
            f.construction
                .is_some_and(|origin| matches!(origin.record, Record::Part(_)))
        });
        let mut span = geometry.span.start_byte as usize..geometry.span.end_byte as usize;
        if self.text_order == super::build::TextOrder::Logical {
            if let Some(origin) = fragment.and_then(|f| f.construction) {
                // The selected spelling can be mirrored or a font-specific
                // accent. Construction glyphs all address the same scalar.
                source = Arc::from(origin.character.to_string());
                span = 0..source.len();
            }
        }
        let masked = self.mask(text.unit_clip(geometry.unit))?;
        self.push(Op::GlyphRun(Box::new(Run {
            font,
            glyphs,
            source,
            span,
            font_size: geometry.font_size,
            paint: run
                .style
                .as_ref()
                .map_or(text.text.style.paint, |style| style.paint),
            bidi_level: run.bidi_level,
            construction_part,
            text_id,
            math: fragment.is_some_and(|f| matches!(f.source.declaration, crate::TextRun::Math(_))),
            panel_tag: text.text.panel_tag,
        })))?;
        if masked {
            self.push(Op::Pop)?;
        }
        Ok(())
    }
}

// Reorder only within one line and one paint scope. Equal-colour text
// commutes even where glyphs overlap. Do not move a mark across a mask,
// decoration, inline object or change of paint.
fn order_prose(items: &mut [super::Mark], source: &Arc<str>) -> Result<()> {
    let prose = |m: &super::Mark| match &m.op {
        Op::GlyphRun(r) if Arc::ptr_eq(&r.source, source) => Some((r.paint, r.span.start)),
        _ => None,
    };
    let mut last = 0;
    for group in items
        .chunk_by_mut(|a, b| matches!((prose(a),prose(b)), (Some((l,_)),Some((r,_))) if l == r))
    {
        if prose(&group[0]).is_none() {
            continue;
        }
        group.sort_unstable_by_key(|m| prose(m).unwrap().1);
        for mark in group {
            let Op::GlyphRun(r) = &mark.op else {
                unreachable!()
            };
            if r.span.start < last {
                return Err(Error::Render(format!(
                    "PDF text=embedded, layer {}, face {:02x?}#{}, source bytes {:?}: cannot restore logical order across paint scopes",
                    mark.layer.as_deref().unwrap_or("<unnamed>"), &r.font.file_digest()[..6],r.font.face_index(),r.span
                ).into()));
            }
            last = r.span.end;
        }
    }
    Ok(())
}

// A MATH construction owns one selected scalar and an ordered list of
// parts. The same extender can occur many times. Neither its glyph ID nor
// the displayed spelling identifies the construction.
fn construction_end(text: &CanonicalTextPayload, line: usize, index: usize) -> Result<usize> {
    let plan = &text.text.lines[line];
    let runs = &text.lines[line].runs;
    let first = &runs[index];
    let Some(fragment) = first.fragment(plan) else {
        return Ok(index + 1);
    };
    let Some(origin) = fragment
        .construction
        .filter(|c| matches!(c.record, Record::Part(_)))
    else {
        return Ok(index + 1);
    };
    let invalid = || {
        Error::Render(
            format!(
                "PDF text=embedded, source bytes {}..{}: incomplete assembly for {:?}",
                first.span.start_byte, first.span.end_byte, origin.character
            )
            .into(),
        )
    };
    let mut offset = 0;
    for (i, run) in runs.iter().enumerate().skip(index) {
        crate::operation::check()?;
        let part = run.fragment(plan).ok_or_else(invalid)?;
        let record = part.construction.ok_or_else(invalid)?;
        if !Arc::ptr_eq(&fragment.source, &part.source)
            || part.node != fragment.node
            || first.unit != run.unit
            || run.glyphs.len() != 1
            || part.run.face != fragment.run.face
            || !matches!(record.record, Record::Part(_))
            || record.character != origin.character
            || record.extent != origin.extent
            || record.offset != offset - i64::from(record.overlap)
        {
            return Err(invalid());
        }
        offset = record
            .offset
            .checked_add(i64::from(record.length))
            .ok_or_else(invalid)?;
        if offset == origin.extent {
            return Ok(i + 1);
        }
    }
    Err(invalid())
}
