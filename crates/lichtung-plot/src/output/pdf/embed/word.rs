//! Group compatible show strings without changing logical source order.
use super::{
    numbers, reserve_source, Affine2D, Cluster, Error, GlyphId, Name, PreparedRun, Result, Run,
    Str, TextOutput, TextStr,
};

// A multi-word LTR phrase in an RTL paragraph can otherwise be moved
// before its label by geometric sorting. Keep it in one positioned array
// where possible. Short values benefit from separate word boundaries.
pub(super) fn can_position_together(runs: &[PreparedRun<'_>]) -> bool {
    let [first, .., last] = runs else {
        return false;
    };
    let phrase = &first.run.source[first.run.span.start..last.run.span.end];
    runs.iter().any(|r| r.run.rtl)
        && runs.iter().any(|r| !r.run.rtl)
        && phrase
            .split_whitespace()
            .filter(|word| {
                word.chars()
                    .any(|c| unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::L)
            })
            .nth(1)
            .is_some()
        && runs.iter().all(|r| {
            r.font.identity == first.font.identity
                && r.run.size.to_bits() == first.run.size.to_bits()
                && !r.run.assembly
        })
}

// A displaced sign and a trailing degree sign can flank the digits in
// the opposite order. Paint that value in physical order and replace
// just the value with its original, contiguous source slice.
pub(super) fn join_values(runs: &mut [PreparedRun<'_>]) -> Result<()> {
    for i in 0..runs.len() {
        let (before, rest) = runs.split_at_mut(i);
        let (value, after) = rest.split_first_mut().expect("current run");
        let mut span = value.run.span.clone();
        let source = value.run.source;
        let number = &source[span.clone()];
        if value.run.rtl
            || !number.starts_with(char::is_numeric)
            || !number
                .chars()
                .all(|c| c.is_numeric() || matches!(c, '.' | ',' | '٫' | '٬'))
            || value.clusters.iter().any(|c| c.glyphs.len() != 1)
        {
            continue;
        }
        let compatible = |other: &PreparedRun<'_>| {
            other.run.rtl
                && other.font.identity == value.font.identity
                && other.run.size.to_bits() == value.run.size.to_bits()
        };
        if let Some(label) = before.last_mut().filter(|r| compatible(r)) {
            if let Some(sign) = label
                .clusters
                .pop_if(|c| c.glyphs.len() == 1 && matches!(c.text, "+" | "-" | "−"))
            {
                reserve_source(&mut value.clusters, 1)?;
                span.start -= sign.text.len();
                value.clusters.push(sign);
            }
        }
        if let Some(unit) = after.first_mut().filter(|r| compatible(r)) {
            if unit
                .clusters
                .first()
                .is_some_and(|c| c.glyphs.len() == 1 && c.text == "°")
                && source[span.end..]
                    .strip_prefix('°')
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(char::is_whitespace))
            {
                reserve_source(&mut value.clusters, 1)?;
                let degree = unit.clusters.remove(0);
                span.end += degree.text.len();
                value.clusters.insert(0, degree);
            }
        }
        if span != value.run.span {
            value.replacement = Some(&source[span]);
        }
    }
    Ok(())
}

impl Run<'_> {
    pub(super) fn show_value(
        &self,
        output: &mut TextOutput<'_, '_>,
        clusters: &[Cluster<'_>],
        text: &str,
    ) -> Result<()> {
        output
            .stream
            .content
            .begin_marked_content_with_properties(Name(b"Span"))
            .properties()
            .actual_text(TextStr(text));
        if !self.show_positioned(output, clusters.iter())? {
            self.show(output, clusters)?;
        }
        output.stream.content.end_marked_content();
        Ok(())
    }

    pub(super) fn show_positioned<'a, 'b: 'a>(
        &self,
        output: &mut TextOutput<'_, '_>,
        clusters: impl Iterator<Item = &'a Cluster<'b>> + Clone,
    ) -> Result<bool> {
        let mut codes = Vec::new();
        reserve_source(&mut codes, clusters.clone().count())?;
        let mut font = None;
        for c in clusters {
            crate::operation::check()?;
            let [g] = c.glyphs else { return Ok(false) };
            if g.glyph_id == 0 || g.glyph_id >= output.face.number_of_glyphs() {
                return Ok(false);
            }
            let (id, code) = output.used.code(output.next, g.glyph_id, c.text)?;
            if font.replace(id).is_some_and(|prev| prev != id) {
                return Ok(false);
            }
            codes.push((c, code));
        }
        let Some(font) = font else { return Ok(false) };
        let first = codes[0].0.glyphs[0].transform.coeffs();
        let [scale, skew, _, _, _, y] = first;
        if scale == 0.
            || skew != 0.
            || codes.iter().any(|(c, _)| {
                let matrix = c.glyphs[0].transform.coeffs();
                matrix[..4] != first[..4] || matrix[5].to_bits() != y.to_bits()
            })
        {
            return Ok(false);
        }
        let em = f64::from(output.face.units_per_em());
        let shift = |left: &Cluster<'_>, right: &Cluster<'_>| -> Result<f64> {
            let g = &left.glyphs[0];
            let width = output
                .face
                .glyph_hor_advance(GlyphId(g.glyph_id))
                .ok_or_else(|| Error::Render("missing glyph width".into()))?;
            let delta = (right.glyphs[0].position().0 - g.position().0) / scale;
            Ok((f64::from(width) - delta) * 1000. / em)
        };

        // ISO 32000-1, 14.8.2.3.3 reverses each string independently.
        // Never split a reversed word at an adjustment or reverse the
        // scalars of a ligature. Other strings in the array are singletons.
        let mut reverse = false;
        for word in codes.chunk_by_mut(|a, b| a.0.rtl && b.0.rtl) {
            if word.len() == 1 {
                continue;
            }
            for pair in word.windows(2) {
                if shift(pair[1].0, pair[0].0)? != 0. {
                    return Ok(false);
                }
            }
            word.reverse();
            reverse = true;
        }
        if reverse && codes.iter().any(|(c, _)| !c.simple()) {
            return Ok(false);
        }
        let design = Affine2D::scale(em / self.size, em / self.size)?;
        let matrix = design
            .then(codes[0].0.glyphs[0].transform)?
            .then(output.transform)?;
        let stream = &mut *output.stream;
        if reverse {
            stream.content.begin_marked_content(Name(b"ReversedChars"));
        }
        stream.content.begin_text();
        stream.use_font(font, self.size)?;
        stream.content.op("Tm").operands(numbers(matrix.coeffs())?);
        let mut bytes = Vec::new();
        reserve_source(&mut bytes, codes.len() * 2)?;
        let mut strings = codes.chunk_by(|a, b| a.0.rtl && b.0.rtl).peekable();
        if codes.len() == 1 || codes.iter().all(|(c, _)| c.rtl) {
            for (_, code) in &codes {
                bytes.extend(code.to_be_bytes());
            }
            stream.content.show(Str(&bytes));
        } else {
            let mut show = stream.content.show_positioned();
            let mut items = show.items();
            while let Some(word) = strings.next() {
                crate::operation::check()?;
                bytes.clear();
                for (_, code) in word {
                    bytes.extend(code.to_be_bytes());
                }
                items.show(Str(&bytes));
                if let Some(next) = strings.peek() {
                    items.item(numbers([shift(word.last().unwrap().0, next[0].0)?])?[0]);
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
