//! Keep an RTL label and its numeric value independently selectable.
use super::{
    numbers, reserve_source, Affine2D, Cluster, Error, GlyphId, Name, PreparedRun, Result, Run,
    Str, TextOutput, TextStr,
};

// A right-to-left label followed by one number and an optional unbroken
// unit has a natural word boundary. A single replacement around the
// whole label can move the unit before the number in RTL readers. Keep
// the label and value separately selectable in this case.
pub(super) fn separate_value(runs: &[PreparedRun<'_>]) -> bool {
    use unicode_bidi::BidiClass::{AL, L, NSM, R};
    let [label, value, ..] = runs else {
        return false;
    };
    let source = label.run.source;
    let number = &source[value.run.span.clone()];
    if !label.run.rtl
        || value.run.rtl
        || runs.last().unwrap().run.span.end != source.len()
        || !number.starts_with(char::is_numeric)
        || !number
            .chars()
            .all(|c| c.is_numeric() || matches!(c, '.' | ',' | '٫' | '٬'))
        || !label.clusters.first().is_some_and(|c| c.reverse)
        || !label
            .clusters
            .iter()
            .all(|c| c.reverse || c.text.trim().is_empty())
    {
        return false;
    }
    let unit = &source[value.run.span.end..];
    unit.trim()
        .trim_start_matches('°')
        .chars()
        .all(|c| matches!(unicode_bidi::bidi_class(c), L | NSM))
        && source[label.run.span.clone()]
            .trim_end_matches(['+', '-', '−'])
            .trim_end()
            .chars()
            .all(|c| c.is_whitespace() || matches!(unicode_bidi::bidi_class(c), R | AL | NSM))
}

pub(super) fn can_position_together(runs: &[PreparedRun<'_>]) -> bool {
    runs.len() > 1
        && runs.iter().any(|r| r.run.rtl)
        && runs.iter().any(|r| !r.run.rtl)
        && runs.iter().all(|r| {
            r.font.identity == runs[0].font.identity
                && r.run.size.to_bits() == runs[0].run.size.to_bits()
                && !r.run.assembly
        })
}

impl Run<'_> {
    pub(super) fn show_value(
        &self,
        output: &mut TextOutput<'_, '_>,
        clusters: &[Cluster<'_>],
    ) -> Result<()> {
        if self.rtl {
            // The boundary space belongs to neither reversed word. Including
            // it in the label replacement moves it in front of the word.
            for part in clusters.chunk_by(|a, b| a.reverse == b.reverse) {
                if !part[0].reverse {
                    self.show(output, part)?;
                    continue;
                }
                if !self.show_positioned(output, part.iter())? {
                    self.show(output, part)?;
                }
            }
            return Ok(());
        }
        // Only a sign moved by join_sign requires replacement. Unsigned
        // values already have a one-to-one text map.
        let start = clusters.last().expect("nonempty value").glyphs[0].cluster as usize;
        if start >= self.span.start {
            return self.show(output, clusters);
        }
        let text = &self.source[start..self.span.end];
        output
            .stream
            .content
            .begin_marked_content_with_properties(Name(b"Span"))
            .properties()
            .actual_text(TextStr(text));
        if !self.show_positioned(output, clusters.iter())? {
            output.mark = false;
            self.show(output, clusters)?;
        }
        output.stream.content.end_marked_content();
        Ok(())
    }

    // Keep a horizontal word in one PDF text object. Each displacement is
    // the nominal /W advance less the difference between frozen origins.
    // Other matrices and encoding changes use individual Tm.
    pub(super) fn show_positioned<'a, 'b: 'a>(
        &self,
        output: &mut TextOutput<'_, '_>,
        clusters: impl Iterator<Item = &'a Cluster<'b>> + Clone,
    ) -> Result<bool> {
        let Some(first) = clusters.clone().next() else {
            return Ok(false);
        };
        let first = first.glyphs[0].transform;
        let [scale, skew, _, _, _, y] = first.coeffs();
        if scale == 0.
            || skew != 0.
            || clusters.clone().any(|c| {
                let glyph = &c.glyphs[0];
                let matrix = glyph.transform.coeffs();
                c.glyphs.len() != 1
                    || glyph.glyph_id == 0
                    || glyph.glyph_id >= output.face.number_of_glyphs()
                    || matrix[..4] != first.coeffs()[..4]
                    || matrix[5].to_bits() != y.to_bits()
            })
        {
            return Ok(false);
        }
        let mut codes = Vec::new();
        reserve_source(&mut codes, clusters.clone().count())?;
        for c in clusters {
            crate::operation::check()?;
            let g = &c.glyphs[0];
            let (id, code) = output.used.code(output.next, g.glyph_id, &c.text)?;
            if codes.first().is_some_and(|&(font, _, _)| font != id) {
                return Ok(false);
            }
            codes.push((id, code, g));
        }
        let em = f64::from(output.face.units_per_em());
        let design = Affine2D::scale(em / self.size, em / self.size)?;
        let stream = &mut *output.stream;
        let reverse = self.rtl && output.mark;
        if reverse {
            stream.content.begin_marked_content(Name(b"ReversedChars"));
        }
        stream.content.begin_text();
        stream.use_font(codes[0].0, self.size)?;
        let matrix = design.then(first)?.then(output.transform)?;
        stream.content.op("Tm").operands(numbers(matrix.coeffs())?);
        {
            let mut show = stream.content.show_positioned();
            let mut items = show.items();
            for (i, (_, code, g)) in codes.iter().enumerate() {
                crate::operation::check()?;
                items.show(Str(&code.to_be_bytes()));
                if let Some((_, _, next)) = codes.get(i + 1) {
                    let width = output
                        .face
                        .glyph_hor_advance(GlyphId(g.glyph_id))
                        .ok_or_else(|| Error::Render("missing glyph width".into()))?;
                    let delta = (next.position().0 - g.position().0) / scale;
                    let adjustment = (f64::from(width) - delta) * 1000. / em;
                    items.item(numbers([adjustment])?[0]);
                }
            }
        }
        stream.content.end_text();
        if reverse {
            stream.content.end_marked_content();
        }
        Ok(true)
    }
}
