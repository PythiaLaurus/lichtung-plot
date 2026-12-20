//! Assign codes as visible glyphs are emitted. Finalize each face only
//! after all pages and isolated groups have contributed their glyphs.
mod font;
mod word;

use super::{
    numbers,
    writer::{Name, Ref, Str, TextStr},
    Document, Stream,
};
use crate::{
    coordinates::Affine2D,
    data::source::{reserve_source, reserve_source_string},
    output::{PublicationFont, PublicationGlyph, PublicationItem},
    Error, Result,
};
use std::{
    borrow::Cow,
    collections::{btree_map::Entry, BTreeMap},
    ops::Range,
};
use subsetter::GlyphRemapper;
use ttf_parser::{Face, GlyphId};

type Key = crate::font::canonical::FaceIdentity;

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
    let mut face = Face::parse(bytes, font.face_index())
        .map_err(|e| Error::Render(format!("cannot parse retained font: {e}").into()))?;
    font.identity
        .apply(&mut face)
        .map_err(|e| Error::Render(e.to_string().into()))?;
    Ok(face)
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

// A paragraph can interleave visual runs of Arabic, Latin and numbers.
// Keep contiguous, non-base embeddings from one frozen source together.
// A new source, paint, clip, object or non-text mark ends the sequence.
fn adjacent(left: &PublicationItem<'_>, right: &PublicationItem<'_>) -> bool {
    let (
        PublicationItem::GlyphRun {
            source,
            span,
            paint,
            bidi_level: 1..,
            ..
        },
        PublicationItem::GlyphRun {
            source: next,
            span: range,
            paint: color,
            bidi_level: 1..,
            ..
        },
    ) = (left, right)
    else {
        return false;
    };
    std::ptr::eq(*source, *next) && span.end == range.start && paint == color
}

// A left-to-right prefix and a terminal right-to-left embedding can
// have opposite paragraph directions when considered independently.
// Keep the prefix in its own local text space. Do not split a word or
// a longer sequence which returns to the base direction.
pub(super) fn prefix_origin(item: &PublicationItem<'_>) -> Option<Affine2D> {
    use unicode_bidi::BidiClass::{AL, L, R};
    let PublicationItem::GlyphRun {
        source,
        span,
        glyphs,
        bidi_level: 0,
        ..
    } = item
    else {
        return None;
    };
    let prefix = source.get(span.clone())?;
    let tail = source.get(span.end..)?;
    if span.start != 0
        || !prefix.ends_with(char::is_whitespace)
        || !tail.starts_with(|c| matches!(unicode_bidi::bidi_class(c), R | AL))
        || tail.chars().any(|c| unicode_bidi::bidi_class(c) == L)
    {
        return None;
    }
    Some(glyphs.first()?.transform)
}

pub(super) fn collect_phrase<'a>(
    phrase: &mut Vec<PublicationItem<'a>>,
    item: PublicationItem<'a>,
    items: &mut std::iter::Peekable<impl Iterator<Item = (usize, PublicationItem<'a>)>>,
) -> Result<()> {
    phrase.clear();
    reserve_source(phrase, 1)?;
    phrase.push(item);
    while let Some((_, next)) =
        items.next_if(|(_, next)| adjacent(phrase.last().expect("first run"), next))
    {
        phrase
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("PDF text runs: {e}").into()))?;
        phrase.push(next);
    }
    Ok(())
}

impl Fonts {
    fn used(
        &mut self,
        font: &PublicationFont,
        face: &Face<'_>,
        page: usize,
        context: &str,
    ) -> Result<&mut UsedFace> {
        Ok(match self.0.entry(font.identity) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(UsedFace::new(
                font,
                face,
                format!("page {page}: {context}"),
            )?),
        })
    }

    pub(super) fn show(
        &mut self,
        stream: &mut Stream,
        items: &[PublicationItem<'_>],
        transform: Affine2D,
        page: usize,
        next: &mut i32,
    ) -> Result<()> {
        let (runs, mut replacement, moved_sign) = PreparedRun::prepare(items)?;
        let separate = word::separate_value(&runs);
        if separate {
            replacement.clear();
        } else if !moved_sign && word::can_position_together(&runs) {
            // A single TJ retains the character bounds. A phrase-wide
            // replacement can collapse selection onto just one glyph.
            let first = &runs[0];
            let face = parse(first.font).map_err(|e| e.with_prefix(&first.context))?;
            let mut output = TextOutput {
                used: self
                    .used(first.font, &face, page, &first.context)
                    .map_err(|e| e.with_prefix(&first.context))?,
                face: &face,
                stream,
                transform,
                next,
                mark: false,
            };
            if first
                .run
                .show_positioned(&mut output, runs.iter().flat_map(|r| r.clusters.iter()))
                .map_err(|e| e.with_prefix(&first.context))?
            {
                return Ok(());
            }
        }
        // A reader can otherwise recompute visual order from the origins
        // and move a number ahead of its label. Mark the contiguous bidi
        // sequence once; nested replacement strings duplicate selection.
        if !replacement.is_empty() {
            stream
                .content
                .begin_marked_content_with_properties(Name(b"Span"))
                .properties()
                .actual_text(TextStr(&replacement));
        }
        for (
            index,
            PreparedRun {
                font,
                run,
                clusters,
                context,
            },
        ) in runs.into_iter().enumerate()
        {
            (|| {
                if clusters.is_empty() {
                    return Ok(());
                }
                let face = parse(font)?;
                let used = self.used(font, &face, page, &context)?;
                let mut output = TextOutput {
                    used,
                    face: &face,
                    stream,
                    transform,
                    next,
                    mark: replacement.is_empty(),
                };
                if separate && index < 2 {
                    return run.show_value(&mut output, &clusters);
                }
                run.show(&mut output, &clusters)
            })()
            .map_err(|e: Error| e.with_prefix(&context))?;
        }
        if !replacement.is_empty() {
            stream.content.end_marked_content();
        }
        Ok(())
    }
}

struct PreparedRun<'a> {
    font: &'a PublicationFont,
    run: Run<'a>,
    clusters: Vec<Cluster<'a>>,
    context: String,
}

impl<'a> PreparedRun<'a> {
    fn prepare(items: &'a [PublicationItem<'a>]) -> Result<(Vec<Self>, String, bool)> {
        let mut runs: Vec<Self> = Vec::new();
        reserve_source(&mut runs, items.len())?;
        let mut replacement = String::new();
        let mut moved_sign = false;
        for item in items {
            let mut current = PreparedRun::new(item)?;
            if items.len() > 1 {
                replacement
                    .try_reserve(current.run.span.len())
                    .map_err(|e| Error::Render(format!("{}: {e}", current.context).into()))?;
                for cluster in &current.clusters {
                    replacement.push_str(&cluster.text);
                }
            }
            if let Some(previous) = runs.last_mut() {
                moved_sign |= current.join_sign(previous)?;
            }
            runs.push(current);
        }
        Ok((runs, replacement, moved_sign))
    }

    fn new(item: &'a PublicationItem<'a>) -> Result<Self> {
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
            rtl: *bidi_level % 2 == 1,
            assembly: *construction_part,
        };
        let clusters = run.clusters().map_err(|e| e.with_prefix(&context))?;
        Ok(Self {
            font,
            run,
            clusters,
            context,
        })
    }

    // A sign resolved into an odd level before an even-level number is
    // physically to its right. Keep that uninterrupted visual sequence
    // inside the replacement span, so readers do not infer a line break
    // between sign and digits. No origin or source mapping changes.
    fn join_sign(&mut self, previous: &mut Self) -> Result<bool> {
        if previous.run.rtl
            && !self.run.rtl
            && previous.font.identity == self.font.identity
            && previous.run.size.to_bits() == self.run.size.to_bits()
            && previous
                .clusters
                .last()
                .is_some_and(|c| matches!(c.text.as_ref(), "+" | "-" | "−"))
            && self
                .clusters
                .first()
                .is_some_and(|c| c.text.starts_with(char::is_numeric))
        {
            reserve_source(&mut self.clusters, 1)?;
            self.clusters.push(previous.clusters.pop().expect("sign"));
            return Ok(true);
        }
        Ok(false)
    }
}

struct Run<'a> {
    glyphs: &'a [PublicationGlyph],
    source: &'a str,
    span: Range<usize>,
    size: f64,
    rtl: bool,
    assembly: bool,
}

struct TextOutput<'a, 'b> {
    used: &'a mut UsedFace,
    face: &'a Face<'b>,
    stream: &'a mut Stream,
    transform: Affine2D,
    next: &'a mut i32,
    mark: bool,
}

impl<'a> Run<'a> {
    fn show(&self, output: &mut TextOutput<'_, '_>, clusters: &[Cluster<'_>]) -> Result<()> {
        // Glyph transforms take design units. PDF Tm instead receives
        // em coordinates already scaled by Tf. Use a fresh Tm for every
        // origin: the nominal /W widths do not encode shaping or placement.
        let factor = f64::from(output.face.units_per_em()) / self.size;
        let design = Affine2D::scale(factor, factor)?;
        let mut active = None;
        output.stream.content.begin_text();
        for segment in clusters.chunk_by(|a, b| a.reverse == b.reverse) {
            let reverse = segment[0].reverse;
            if reverse && output.mark {
                output
                    .stream
                    .content
                    .begin_marked_content(Name(b"ReversedChars"));
            }
            // A zero-advance mark can make a following standalone space
            // disappear during extraction. Include that actual space in the
            // replacement, retaining its own glyph and Unicode mapping.
            let keep_space = output.mark && !self.rtl;
            for span in segment.chunk_by(|a, b| {
                keep_space && a.glyphs.len() > 1 && b.glyphs.len() == 1 && b.text == " "
            }) {
                let multiple = output.mark && span[0].glyphs.len() > 1;
                if multiple {
                    let text = if let [first, space] = span {
                        self.cluster_text(
                            first.glyphs[0].cluster as usize..space.glyphs[0].cluster as usize + 1,
                        )?
                    } else {
                        &span[0].text
                    };
                    output
                        .stream
                        .content
                        .begin_marked_content_with_properties(Name(b"Span"))
                        .properties()
                        .actual_text(TextStr(text));
                }
                for cluster in span {
                    self.show_cluster(output, cluster, design, &mut active)?;
                }
                if multiple {
                    output.stream.content.end_marked_content();
                }
            }
            if reverse && output.mark {
                output.stream.content.end_marked_content();
            }
        }
        output.stream.content.end_text();
        Ok(())
    }

    fn show_cluster(
        &self,
        output: &mut TextOutput<'_, '_>,
        cluster: &Cluster<'_>,
        design: Affine2D,
        active: &mut Option<Ref>,
    ) -> Result<()> {
        let TextOutput {
            used,
            face,
            stream,
            transform,
            next,
            ..
        } = output;
        let reverse = cluster.reverse;
        let text = cluster.text.as_ref();
        let direct = !self.assembly
            && !reverse
            && cluster.glyphs.len() > 1
            && text.chars().count() == cluster.glyphs.len()
            && text
                .chars()
                .zip(cluster.glyphs)
                .all(|(c, g)| face.glyph_index(c) == Some(GlyphId(g.glyph_id)));
        // For a proven scalar mapping keep the per-glyph fallback.
        // Otherwise the cluster owns its slice once. Continuations
        // have no independent ToUnicode entry, only real ink and /W.
        let mut chars = text.char_indices();
        for index in 0..cluster.glyphs.len() {
            let glyph = &cluster.glyphs[if reverse {
                cluster.glyphs.len() - 1 - index
            } else {
                index
            }];
            crate::operation::check()?;
            let gid = glyph.glyph_id;
            if gid == 0 || gid >= face.number_of_glyphs() {
                return Err(Error::Render(
                    format!("missing glyph {gid} at cluster {}", glyph.cluster).into(),
                ));
            }
            let value = if direct {
                let (offset, c) = chars.next().expect("verified scalar assignment");
                &text[offset..offset + c.len_utf8()]
            } else if index == 0 {
                text
            } else {
                ""
            };
            let (id, code) = used.code(next, gid, value)?;
            if *active != Some(id) {
                stream.use_font(id, self.size)?;
                *active = Some(id);
            }
            let matrix = design.then(glyph.transform)?.then(*transform)?;
            stream.content.op("Tm").operands(numbers(matrix.coeffs())?);
            stream.content.show(Str(&code.to_be_bytes()));
        }

        Ok(())
    }

    fn clusters(&self) -> Result<Vec<Cluster<'a>>> {
        self.validate_span()?;
        let mut clusters = Vec::new();
        reserve_source(&mut clusters, self.glyphs.len())?;
        let mut groups = self
            .glyphs
            .chunk_by(|a, b| a.cluster == b.cluster)
            .peekable();
        let mut end = self.span.end;
        while let Some(glyphs) = groups.next() {
            crate::operation::check()?;
            let start = glyphs[0].cluster as usize;
            if !self.rtl {
                end = groups
                    .peek()
                    .map_or(self.span.end, |next| next[0].cluster as usize);
            }
            let text = self.cluster_text(start..end)?;
            let reverse = self.rtl && rtl_letter(text);
            let text = if reverse && text.chars().nth(1).is_some() {
                let mut visual = String::new();
                reserve_source_string(&mut visual, text.len())?;
                visual.extend(text.chars().rev());
                Cow::Owned(visual)
            } else {
                Cow::Borrowed(text)
            };
            clusters.push(Cluster {
                glyphs,
                text,
                reverse,
            });
            end = start;
        }
        // Readers apply bidi to RTL letters in physical order, including
        // the scalars inside one ligature. Keep the visual spelling of
        // each such word, but emit words, signs and spaces in source order.
        // In particular never reverse an embedded number or its unit.
        if self.rtl {
            clusters.reverse();
            for segment in clusters.chunk_by_mut(|a, b| a.reverse == b.reverse) {
                if segment[0].reverse {
                    segment.reverse();
                }
            }
        }
        Ok(clusters)
    }

    fn validate_span(&self) -> Result<()> {
        if self.source.get(self.span.clone()).is_none_or(str::is_empty) {
            return Err(Error::Render("invalid logical UTF-8 source span".into()));
        }
        if self.assembly
            && (self.source[self.span.clone()].chars().count() != 1
                || self.glyphs.iter().any(|g| g.cluster != 0))
        {
            return Err(Error::Render("invalid assembled symbol source".into()));
        }
        let first = if self.rtl {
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

    fn cluster_text(&self, range: Range<usize>) -> Result<&'a str> {
        let text = self
            .source
            .get(range.clone())
            .filter(|s| {
                !s.is_empty() && range.start >= self.span.start && range.end <= self.span.end
            })
            .ok_or_else(|| Error::Render(format!("invalid cluster range {range:?}").into()))?;
        Ok(text)
    }
}

struct Cluster<'a> {
    glyphs: &'a [PublicationGlyph],
    text: Cow<'a, str>,
    reverse: bool,
}

fn rtl_letter(text: &str) -> bool {
    use unicode_bidi::BidiClass::{AL, R};
    text.chars()
        .any(|c| matches!(unicode_bidi::bidi_class(c), R | AL))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::Path2D;

    #[test]
    fn no_repair_for_missing_or_inconsistent_utf8_clusters() {
        let glyph = |cluster| PublicationGlyph {
            cluster,
            glyph_id: 1,
            transform: Affine2D::identity(),
            outline: Path2D::new().into(),
        };
        for (rtl, starts) in [
            (false, [2, 3, 4]),
            (false, [0, 1, 4]),
            (false, [0, 4, 2]),
            (true, [2, 4, 0]),
            (true, [4, 3, 2]),
        ] {
            let glyphs = starts.map(glyph);
            let run = Run {
                glyphs: &glyphs,
                source: "éabc",
                span: 0..5,
                size: 12.,
                rtl,
                assembly: false,
            };
            assert!(run.clusters().is_err());
        }
    }
}
