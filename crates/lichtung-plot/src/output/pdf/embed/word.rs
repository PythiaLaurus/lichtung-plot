//! Keep an RTL label and its numeric value independently selectable.
use super::{
    numbers, reserve_source, reserve_source_string, Affine2D, Cluster, Error, GlyphId, Name,
    PreparedRun, Result, Run, Str, TextOutput, TextStr,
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
    if label.run.span.start != 0
        || !label.run.rtl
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
        .chars()
        .all(|c| matches!(unicode_bidi::bidi_class(c), L | NSM))
        && source[..label.run.span.end]
            .trim_end_matches(['+', '-', '−'])
            .trim_end()
            .chars()
            .all(|c| matches!(unicode_bidi::bidi_class(c), R | AL | NSM))
}

impl Run<'_> {
    pub(super) fn show_value(
        &self,
        output: &mut TextOutput<'_, '_>,
        clusters: &[Cluster<'_>],
    ) -> Result<()> {
        let mut label = String::new();
        let text = if self.rtl {
            reserve_source_string(&mut label, self.span.len())?;
            for c in clusters {
                label.push_str(&c.text);
            }
            &label
        } else {
            // The sign belongs to the preceding level, but was joined to
            // this number for painting. Read its original source slice.
            let start = self
                .span
                .start
                .min(clusters.last().unwrap().glyphs[0].cluster as usize);
            &self.source[start..self.span.end]
        };
        output
            .stream
            .content
            .begin_marked_content_with_properties(Name(b"Span"))
            .properties()
            .actual_text(TextStr(text));
        if !self.show_word(output, clusters)? {
            output.mark = false;
            self.show(output, clusters)?;
        }
        output.stream.content.end_marked_content();
        Ok(())
    }

    // Keep a horizontal word in one PDF text object. Each displacement is
    // the nominal /W advance less the difference between frozen origins.
    // Other matrices and encoding changes use individual Tm.
    fn show_word(&self, output: &mut TextOutput<'_, '_>, clusters: &[Cluster<'_>]) -> Result<bool> {
        let first = clusters[0].glyphs[0].transform;
        let [scale, skew, _, _, _, y] = first.coeffs();
        if scale == 0.
            || skew != 0.
            || clusters.iter().any(|c| {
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
        reserve_source(&mut codes, clusters.len())?;
        for c in clusters {
            crate::operation::check()?;
            let g = &c.glyphs[0];
            let (id, code) = output.used.code(output.next, g.glyph_id, &c.text)?;
            if codes.first().is_some_and(|&(font, _)| font != id) {
                return Ok(false);
            }
            codes.push((id, code));
        }
        let em = f64::from(output.face.units_per_em());
        let design = Affine2D::scale(em / self.size, em / self.size)?;
        let stream = &mut *output.stream;
        stream.content.begin_text();
        stream.use_font(codes[0].0, self.size)?;
        let matrix = design.then(first)?.then(output.transform)?;
        stream.content.op("Tm").operands(numbers(matrix.coeffs())?);
        {
            let mut show = stream.content.show_positioned();
            let mut items = show.items();
            for (i, (_, code)) in codes.iter().enumerate() {
                crate::operation::check()?;
                items.show(Str(&code.to_be_bytes()));
                if let Some(next) = clusters.get(i + 1) {
                    let g = &clusters[i].glyphs[0];
                    let width = output
                        .face
                        .glyph_hor_advance(GlyphId(g.glyph_id))
                        .ok_or_else(|| Error::Render("missing glyph width".into()))?;
                    let delta = (next.glyphs[0].position().0 - g.position().0) / scale;
                    let adjustment = (f64::from(width) - delta) * 1000. / em;
                    items.item(numbers([adjustment])?[0]);
                }
            }
        }
        stream.content.end_text();
        Ok(true)
    }
}
