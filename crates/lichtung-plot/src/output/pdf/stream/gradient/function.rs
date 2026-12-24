//! Piecewise linear functions with strictly increasing PDF stitch bounds.
#![expect(
    clippy::float_cmp,
    reason = "domain endpoints and period indices are exact integers"
)]
use super::{numbers, Document, Gradient, Name, Ref, SpreadMode};
use crate::{data::source::reserve_source, Color, Error, Result};

// Native cancellation is checked per stop; host interrupt hooks are polled
// once per block to keep high-frequency callback boundaries cheap.
const CHECKPOINT_STRIDE: usize = 256;

struct Piece {
    end: f64,
    function: Ref,
    domain: [f64; 2],
    reverse: bool,
}

impl Gradient<'_> {
    pub(super) fn function(&self, doc: &mut Document, alpha: bool) -> Result<Ref> {
        let domain = self.geometry.domain;
        let pad = self.spread == SpreadMode::Pad;
        let base = if pad { domain } else { [0., 1.] };
        let capacity = self
            .stops
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::Render("PDF gradient stop count overflow".into()))?;
        let mut intervals = Vec::new();
        reserve_source(&mut intervals, capacity)?;
        let mut previous = (base[0], self.stops[0].color());
        let final_stop = (base[1], self.stops[self.stops.len() - 1].color());
        for (index, (offset, color)) in self
            .stops
            .iter()
            .map(|s| (s.offset(), s.color()))
            .chain([final_stop])
            .enumerate()
        {
            if index.is_multiple_of(CHECKPOINT_STRIDE) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            if offset < previous.0 {
                return Err(Error::Render("unordered PDF gradient stops".into()));
            }
            // The first colour at a jump ends the preceding interval;
            // the last colour starts the next. Never emit a zero-length
            // interval or shift the stop to simulate a hard edge.
            if offset > previous.0 {
                let segment = ramp(doc, previous.1, color, alpha)?;
                intervals.push(Piece {
                    end: offset,
                    function: segment,
                    domain: [0., 1.],
                    reverse: false,
                });
            }
            previous = (offset, color);
        }
        let cycle = stitch(doc, base, &intervals)?;
        if pad || domain == [0., 1.] {
            return Ok(cycle);
        }
        // Each whole period references the same function. Reverse its
        // input on odd reflected periods, including negative ones.
        let mut repeats = Vec::new();
        let mut index = domain[0];
        let mut period = 0usize;
        while index < domain[1] {
            if period.is_multiple_of(CHECKPOINT_STRIDE) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            if repeats.len() == repeats.capacity() {
                let additional = repeats.len().max(1);
                reserve_source(&mut repeats, additional)?;
            }
            let reverse = self.spread == SpreadMode::Reflect && index.rem_euclid(2.) == 1.;
            index += 1.;
            repeats.push(Piece {
                end: index,
                function: cycle,
                domain: [0., 1.],
                reverse,
            });
            period += 1;
        }
        stitch(doc, domain, &repeats)
    }
}

fn ramp(doc: &mut Document, from: Color, to: Color, alpha: bool) -> Result<Ref> {
    let id = doc.id()?;
    let mut f = doc.pdf.exponential_function(id);
    f.domain([0., 1.]).n(1.);
    for (key, color) in [(Name(b"C0"), from), (Name(b"C1"), to)] {
        let mut components = f.insert(key).array();
        if alpha {
            components.items(numbers([color.get_alpha()])?);
        } else {
            components
                .items([color.red(), color.green(), color.blue()].map(|v| f64::from(v) / 255.));
        }
    }
    Ok(id)
}

fn stitch(doc: &mut Document, domain: [f64; 2], pieces: &[Piece]) -> Result<Ref> {
    let domain = numbers(domain)?;
    if pieces.is_empty() {
        return Err(Error::Render("PDF gradient has no stitch intervals".into()));
    }
    if pieces.len() > super::MAX_STITCHED_FUNCTIONS {
        let chunks = pieces.len().div_ceil(super::MAX_STITCHED_FUNCTIONS);
        let mut groups = Vec::new();
        reserve_source(&mut groups, chunks)?;
        let mut start = domain[0];
        for (index, chunk) in pieces.chunks(super::MAX_STITCHED_FUNCTIONS).enumerate() {
            if index.is_multiple_of(CHECKPOINT_STRIDE) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let end = chunk[chunk.len() - 1].end;
            let function = stitch(doc, [start, end], chunk)?;
            groups.push(Piece {
                end,
                function,
                domain: [start, end],
                reverse: false,
            });
            start = end;
        }
        return stitch(doc, domain, &groups);
    }
    if let [piece] = pieces {
        if !piece.reverse && piece.domain == domain && piece.end == domain[1] {
            return Ok(piece.function);
        }
    }
    let id = doc.id()?;
    let mut f = doc.pdf.stitching_function(id);
    f.insert(Name(b"Domain")).array().items(domain);
    f.functions(pieces.iter().map(|piece| piece.function));
    {
        let mut bounds = f.insert(Name(b"Bounds")).array();
        for (index, piece) in pieces[..pieces.len() - 1].iter().enumerate() {
            if index.is_multiple_of(CHECKPOINT_STRIDE) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            bounds.items(numbers([piece.end])?);
        }
    }
    {
        let mut encode = f.insert(Name(b"Encode")).array();
        for (index, piece) in pieces.iter().enumerate() {
            if index.is_multiple_of(CHECKPOINT_STRIDE) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let pair = if piece.reverse {
                [piece.domain[1], piece.domain[0]]
            } else {
                piece.domain
            };
            encode.items(numbers(pair)?);
        }
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::super::super::Pass;
    use super::super::geometry::{Axis, Geometry};
    use super::*;
    use crate::{
        output::pdf::writer::Pdf,
        style::{ColorStop, FillRule},
    };
    use std::collections::HashMap;

    fn document() -> Document {
        Document {
            dpi: None,
            fonts: None,
            page_number: 0,
            structure: None,
            tags: None,
            pdf: Pdf::new(),
            next: 3,
            states: HashMap::new(),
        }
    }

    fn gradient(stops: &[ColorStop]) -> Gradient<'_> {
        let spread = SpreadMode::Pad;
        let bounds = kurbo::Rect::new(0., 0., 1., 1.);
        let geometry = Geometry::new(
            Axis::Linear {
                start: (0., 0.),
                end: (1., 0.),
            },
            bounds,
            true,
            None,
            Pass::Fill(FillRule::NonZero),
            spread,
            stops,
        )
        .unwrap();
        Gradient {
            geometry,
            stops,
            spread,
        }
    }

    #[test]
    fn an_unrepresentable_gradient_stop_cannot_collapse_into_its_neighbor() {
        let stops = [
            ColorStop::new(0., Color::rgb(255, 0, 0)).unwrap(),
            ColorStop::new(f64::from_bits(1), Color::rgb(0, 0, 255)).unwrap(),
            ColorStop::new(1., Color::rgb(0, 0, 255)).unwrap(),
        ];
        let mut doc = document();
        let gradient = gradient(&stops);
        let err = gradient.function(&mut doc, false).unwrap_err();
        assert!(
            err.to_string()
                .contains("PDF cannot represent real operand"),
            "{err}"
        );
    }
}
