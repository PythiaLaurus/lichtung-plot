//! Assign codes as visible glyphs are emitted. Finalize each face only
//! after all pages and isolated groups have contributed their glyphs.
mod font;

use super::{
    numbers,
    writer::{Name, Ref, Str, TextStr},
    Document, Stream,
};
use crate::{
    coordinates::Affine2D,
    output::{PublicationFont, PublicationGlyph, PublicationItem},
    Error, Result,
};
use std::{
    collections::{btree_map::Entry, BTreeMap},
    ops::Range,
};
use subsetter::GlyphRemapper;
use ttf_parser::{Face, GlyphId};

type Key = ([u8; 32], u32);

#[derive(Default)]
pub(super) struct Fonts(BTreeMap<Key, UsedFace>);

impl Fonts {
    pub(super) fn write(self, doc: &mut Document) -> Result<()> {
        for (_, used) in self.0 {
            crate::operation::checkpoint()?;
            used.write(doc).map_err(|e| e.with_prefix(&used.context))?;
        }
        Ok(())
    }
}

struct UsedFace {
    font: PublicationFont,
    context: String,
    subset: Option<GlyphRemapper>,
    maps: Vec<Mapping>,
}

struct Mapping {
    id: Ref,
    unicode: BTreeMap<u16, String>,
}

fn parse(font: &PublicationFont) -> Result<Face<'_>> {
    let bytes = font.embedding_bytes().ok_or_else(|| {
        Error::Render("font embedding permission unavailable for the retained file".into())
    })?;
    Face::parse(bytes, font.face_index())
        .map_err(|e| Error::Render(format!("cannot parse retained font: {e}").into()))
}

impl UsedFace {
    // The same glyph can mean both "fi" and U+FB01, or both a composed
    // and a decomposed character. Give conflicting meanings their own
    // Type 0 encoding, sharing the descendant font and its subset.
    fn code(&mut self, next: &mut i32, gid: u16, text: &str) -> Result<(Ref, u16)> {
        let cid = self.subset.as_mut().map_or(gid, |subset| subset.remap(gid));
        for map in &mut self.maps {
            if let Some(existing) = map.unicode.get(&cid) {
                if existing != text {
                    continue;
                }
            } else {
                map.unicode.insert(cid, text.to_owned());
            }
            return Ok((map.id, cid));
        }
        let id = super::allocate(next)?;
        self.maps.push(Mapping {
            id,
            unicode: BTreeMap::from([(cid, text.to_owned())]),
        });
        Ok((id, cid))
    }
}

impl Fonts {
    pub(super) fn show(
        &mut self,
        stream: &mut Stream,
        item: &PublicationItem<'_>,
        transform: Affine2D,
        page: usize,
        next: &mut i32,
    ) -> Result<()> {
        let PublicationItem::GlyphRun {
            font,
            glyphs,
            source,
            span,
            font_size,
            layer,
            bidi_level,
            construction_part,
            ..
        } = item
        else {
            unreachable!()
        };
        let context = format!(
            "PDF text=embedded, layer {}, face {:02x?}#{}, source bytes {}..{}",
            layer.unwrap_or("<unnamed>"),
            &font.file_digest()[..6],
            font.face_index(),
            span.start,
            span.end
        );
        let run = Run {
            glyphs,
            source,
            span: span.clone(),
            size: *font_size,
            level: *bidi_level,
        };
        if *construction_part {
            return Err(Error::Render(
                format!("{context}: assembled symbol parts have no independent Unicode mapping")
                    .into(),
            ));
        }
        (|| {
            run.validate_span()?;
            let face = parse(font)?;
            let key = (font.file_digest(), font.face_index());
            let used = match self.0.entry(key) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(UsedFace::new(
                    font,
                    &face,
                    format!("page {page}: {context}"),
                )?),
            };
            run.show(used, &face, stream, transform, next)
        })()
        .map_err(|e| e.with_prefix(&context))
    }
}

struct Run<'a> {
    glyphs: &'a [PublicationGlyph],
    source: &'a str,
    span: Range<usize>,
    size: f64,
    level: u8,
}

impl Run<'_> {
    fn show(
        &self,
        used: &mut UsedFace,
        face: &Face<'_>,
        stream: &mut Stream,
        transform: Affine2D,
        next: &mut i32,
    ) -> Result<()> {
        // Glyph transforms take design units. PDF Tm instead receives
        // em coordinates already scaled by Tf. Use a fresh Tm for every
        // origin: the nominal /W widths do not encode shaping or placement.
        let factor = f64::from(face.units_per_em()) / self.size;
        let design = Affine2D::scale(factor, factor)?;
        let mut active = None;
        stream.content.begin_text();
        let mut clusters = self
            .glyphs
            .chunk_by(|a, b| a.cluster == b.cluster)
            .peekable();
        let mut end = self.span.end;
        while let Some(cluster) = clusters.next() {
            crate::operation::check()?;
            let start = cluster[0].cluster as usize;
            if self.level == 0 {
                end = clusters
                    .peek()
                    .map_or(self.span.end, |next| next[0].cluster as usize);
            }
            let text = self.cluster_text(start..end)?;
            if self.level == 1 {
                end = start;
            }
            let multiple = cluster.len() > 1;
            if multiple {
                stream
                    .content
                    .begin_marked_content_with_properties(Name(b"Span"))
                    .properties()
                    .actual_text(TextStr(text));
            }
            let mut chars = text.char_indices();
            for glyph in cluster {
                let gid = glyph.glyph_id;
                if gid == 0 || gid >= face.number_of_glyphs() {
                    return Err(Error::Render(
                        format!("missing glyph {gid} at cluster {start}").into(),
                    ));
                }
                // A many-to-one ligature owns its entire UTF-8 slice.
                // A many-to-many cluster may be split only when the
                // original face proves every scalar-to-glyph assignment.
                let value = if multiple {
                    let (offset, ch) = chars
                        .next()
                        .filter(|&(_, c)| face.glyph_index(c) == Some(GlyphId(gid)))
                        .ok_or_else(|| {
                            Error::Render(
                                format!("ambiguous multi-glyph cluster {start} at glyph {gid}")
                                    .into(),
                            )
                        })?;
                    &text[offset..offset + ch.len_utf8()]
                } else {
                    text
                };
                let (id, code) = used.code(next, gid, value)?;
                if active != Some(id) {
                    stream.use_font(id, self.size)?;
                    active = Some(id);
                }
                let matrix = design.then(glyph.transform)?.then(transform)?;
                stream.content.op("Tm").operands(numbers(matrix.coeffs())?);
                stream.content.show(Str(&code.to_be_bytes()));
            }
            if multiple {
                if chars.next().is_some() {
                    return Err(Error::Render(
                        format!("incomplete multi-glyph cluster {start}").into(),
                    ));
                }
                stream.content.end_marked_content();
            }
        }
        stream.content.end_text();
        Ok(())
    }

    fn validate_span(&self) -> Result<()> {
        if self.source.get(self.span.clone()).is_none_or(str::is_empty) {
            return Err(Error::Render("invalid logical UTF-8 source span".into()));
        }
        // Readers reverse visual RTL glyphs themselves. A second reversal
        // through run-wide ActualText is not interoperable. A run alone
        // cannot restore the order of mixed-direction visual neighbours.
        if self.level > 1
            || (self.level == 1
                && self.source.chars().any(|c| {
                    use unicode_bidi::BidiClass::{AL, B, R, WS};
                    !matches!(unicode_bidi::bidi_class(c), R | AL | WS | B)
                }))
        {
            return Err(Error::Render(
                "cannot guarantee logical extraction of mixed or reordered RTL text".into(),
            ));
        }
        let first = if self.level == 1 {
            self.glyphs.last()
        } else {
            self.glyphs.first()
        };
        if first.is_none_or(|g| g.cluster as usize != self.span.start) {
            return Err(Error::Render(
                "glyph clusters do not cover the source span".into(),
            ));
        }
        Ok(())
    }

    fn cluster_text(&self, range: Range<usize>) -> Result<&str> {
        let text = self
            .source
            .get(range.clone())
            .filter(|s| {
                !s.is_empty() && range.start >= self.span.start && range.end <= self.span.end
            })
            .ok_or_else(|| Error::Render(format!("invalid cluster range {range:?}").into()))?;
        if self.level == 1 && text.chars().nth(1).is_some() {
            return Err(Error::Render(
                format!("RTL cluster {range:?} has ambiguous character order").into(),
            ));
        }
        Ok(text)
    }
}
