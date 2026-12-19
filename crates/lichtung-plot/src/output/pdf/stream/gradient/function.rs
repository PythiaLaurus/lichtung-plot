//! Piecewise linear functions with strictly increasing PDF stitch bounds.
#![expect(
    clippy::float_cmp,
    reason = "domain endpoints and period indices are exact integers"
)]
use super::{numbers, Document, Gradient, Name, Ref, SpreadMode};
use crate::{Color, Error, Result};

impl Gradient<'_> {
    pub(super) fn function(&self, doc: &mut Document, alpha: bool) -> Result<Ref> {
        let domain = self.geometry.domain;
        let pad = self.spread == SpreadMode::Pad;
        let base = if pad { domain } else { [0., 1.] };
        let mut intervals = Vec::new();
        let mut previous = (base[0], self.stops[0].color());
        let final_stop = (base[1], self.stops[self.stops.len() - 1].color());
        for (offset, color) in self
            .stops
            .iter()
            .map(|s| (s.offset(), s.color()))
            .chain([final_stop])
        {
            crate::operation::check()?;
            if offset < previous.0 {
                return Err(Error::Render("unordered PDF gradient stops".into()));
            }
            // The first colour at a jump ends the preceding interval;
            // the last colour starts the next. Never emit a zero-length
            // interval or shift the stop to simulate a hard edge.
            if offset > previous.0 {
                if intervals.len() == usize::from(super::MAX_INTERVALS) {
                    return Err(Error::Render("too many PDF gradient stop intervals".into()));
                }
                let segment = ramp(doc, previous.1, color, alpha)?;
                intervals.push((offset, segment, false));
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
        while index < domain[1] {
            let reverse = self.spread == SpreadMode::Reflect && index.rem_euclid(2.) == 1.;
            index += 1.;
            repeats.push((index, cycle, reverse));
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

fn stitch(doc: &mut Document, domain: [f64; 2], segments: &[(f64, Ref, bool)]) -> Result<Ref> {
    if let [(_, id, false)] = segments {
        if domain == [0., 1.] {
            return Ok(*id);
        }
    }
    let id = doc.id()?;
    let mut f = doc.pdf.stitching_function(id);
    f.insert(Name(b"Domain")).array().items(domain);
    f.functions(segments.iter().map(|s| s.1));
    {
        let mut bounds = f.insert(Name(b"Bounds")).array();
        for &(end, _, _) in &segments[..segments.len() - 1] {
            bounds.items(numbers([end])?);
        }
    }
    f.encode(
        segments
            .iter()
            .flat_map(|s| if s.2 { [1., 0.] } else { [0., 1.] }),
    );
    Ok(id)
}
