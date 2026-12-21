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
    use std::{
        collections::HashMap,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
    };

    use super::super::super::Pass;
    use super::super::geometry::{Axis, Geometry};
    use super::*;
    use crate::{
        operation::{self, CancelToken, OperationOptions},
        output::pdf::writer::Pdf,
        style::{ColorStop, FillRule},
    };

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

    fn gradient(stops: &[ColorStop], spread: SpreadMode, bounds: kurbo::Rect) -> Gradient<'_> {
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

    fn stop_offset(index: u32, intervals: u32) -> f64 {
        let units = (u64::from(index) * 1_000_000) / u64::from(intervals);
        f64::from(u32::try_from(units).unwrap()) / 1_000_000.
    }

    fn dense_color(index: u32, intervals: u32, alpha: bool) -> Color {
        let alpha = if alpha {
            0.2 + 0.8 * f64::from(index) / f64::from(intervals)
        } else {
            1.
        };
        Color::rgba(
            u8::try_from((index * 7) % 256).unwrap(),
            u8::try_from((index * 13) % 256).unwrap(),
            u8::try_from((index * 29) % 256).unwrap(),
            alpha,
        )
        .unwrap()
    }

    fn dense_stops(intervals: u32, alpha: bool) -> Vec<ColorStop> {
        (0..=intervals)
            .map(|index| {
                ColorStop::new(
                    stop_offset(index, intervals),
                    dense_color(index, intervals, alpha),
                )
                .unwrap()
            })
            .collect()
    }

    fn parts(color: Color, alpha: bool) -> Vec<f64> {
        if alpha {
            vec![color.get_alpha()]
        } else {
            vec![
                f64::from(color.red()) / 255.,
                f64::from(color.green()) / 255.,
                f64::from(color.blue()) / 255.,
            ]
        }
    }

    fn arrays(pdf: &str, key: &str) -> Vec<Vec<f64>> {
        pdf.split(key)
            .skip(1)
            .map(|tail| {
                let (_, rest) = tail.split_once('[').expect("array start");
                let (inside, _) = rest.split_once(']').expect("array end");
                inside
                    .split_whitespace()
                    .map(|value| value.parse().expect("real operand"))
                    .collect()
            })
            .collect()
    }

    fn check_stitching(pdf: &str, roots: &[[f64; 2]]) {
        for tail in pdf.split("/Functions [").skip(1) {
            let (inside, _) = tail.split_once(']').unwrap();
            let tokens = inside.split_whitespace().count();
            assert_eq!(tokens % 3, 0);
            assert!(tokens / 3 <= 256);
        }
        for bounds in arrays(pdf, "/Bounds ") {
            assert!(bounds.len() <= 255);
            assert!(bounds.windows(2).all(|window| window[0] < window[1]));
        }
        let domains = arrays(pdf, "/Domain ");
        assert!(domains.iter().all(|domain| domain.len() <= 8191));
        for values in arrays(pdf, "/C0 ").into_iter().chain(arrays(pdf, "/C1 ")) {
            assert!(values.len() <= 8191);
        }
        let encodes = arrays(pdf, "/Encode ");
        let mut pairs = Vec::new();
        for encode in &encodes {
            assert!(encode.len().is_multiple_of(2) && encode.len() <= 512);
            pairs.extend(encode.chunks_exact(2).map(|pair| [pair[0], pair[1]]));
        }
        for pair in &pairs {
            let reversed = [pair[1], pair[0]];
            assert!(domains.iter().any(|domain| {
                domain.as_slice() == pair.as_slice() || domain.as_slice() == reversed.as_slice()
            }));
        }
        for domain in domains
            .iter()
            .filter(|domain| domain.len() == 2 && domain.as_slice() != [0., 1.])
        {
            if roots
                .iter()
                .any(|root| root.as_slice() == domain.as_slice())
            {
                continue;
            }
            let reversed = [domain[1], domain[0]];
            assert!(pairs.iter().any(|pair| {
                pair.as_slice() == domain.as_slice() || pair.as_slice() == reversed.as_slice()
            }));
        }
    }

    #[test]
    fn dense_gradient_capacity_groups_preserve_stops_and_limits() {
        for intervals in [4095_u32, 4096] {
            let stops = dense_stops(intervals, false);
            let mut doc = document();
            let gradient = gradient(&stops, SpreadMode::Pad, kurbo::Rect::new(0., 0., 1., 1.));
            gradient.function(&mut doc, false).unwrap();
            let bytes = doc.pdf.finish();
            let pdf = String::from_utf8_lossy(&bytes);
            check_stitching(&pdf, &[[0., 1.]]);
            let starts = arrays(&pdf, "/C0 ");
            let ends = arrays(&pdf, "/C1 ");
            let expected = usize::try_from(intervals).unwrap();
            assert_eq!(starts.len(), expected);
            assert_eq!(ends.len(), expected);
            for index in 0..expected {
                let start = u32::try_from(index).unwrap();
                assert_eq!(
                    starts[index],
                    parts(dense_color(start, intervals, false), false)
                );
                assert_eq!(
                    ends[index],
                    parts(dense_color(start + 1, intervals, false), false)
                );
            }
        }
    }

    #[test]
    fn dense_gradient_tail_jump_and_alpha_keep_child_domains() {
        let intervals = 257_u32;
        let boundary = stop_offset(256, intervals);
        let jump = Color::rgba(255, 0, 255, 0.9).unwrap();
        let mut stops = dense_stops(intervals, true);
        stops.insert(257, ColorStop::new(boundary, jump).unwrap());
        let mut doc = document();
        let gradient = gradient(&stops, SpreadMode::Pad, kurbo::Rect::new(0., 0., 1., 1.));
        gradient.function(&mut doc, true).unwrap();
        gradient.function(&mut doc, false).unwrap();
        let bytes = doc.pdf.finish();
        let pdf = String::from_utf8_lossy(&bytes);
        check_stitching(&pdf, &[[0., 1.]]);
        let domains = arrays(&pdf, "/Domain ");
        assert!(domains
            .iter()
            .any(|domain| domain.as_slice() == [0., boundary]));
        assert!(domains
            .iter()
            .any(|domain| domain.as_slice() == [boundary, 1.]));
        assert!(arrays(&pdf, "/Bounds ").iter().any(Vec::is_empty));
        assert!(arrays(&pdf, "/Encode ")
            .iter()
            .any(|encode| encode.as_slice() == [0., boundary, boundary, 1.]));
        let starts = arrays(&pdf, "/C0 ");
        let ends = arrays(&pdf, "/C1 ");
        for alpha in [false, true] {
            let channels = if alpha { 1 } else { 3 };
            let left = parts(dense_color(256, intervals, alpha), alpha);
            let right = parts(jump, alpha);
            let last = parts(dense_color(257, intervals, alpha), alpha);
            assert!(ends
                .iter()
                .any(|value| value.len() == channels && *value == left));
            assert!(starts
                .iter()
                .any(|value| value.len() == channels && *value == right));
            assert!(ends
                .iter()
                .any(|value| value.len() == channels && *value == last));
            assert_ne!(left, right);
        }
    }

    #[test]
    fn dense_gradient_reflection_groups_reverse_repeated_domain() {
        let intervals = 300_u32;
        let stops = dense_stops(intervals, false);
        let mut doc = document();
        let gradient = gradient(
            &stops,
            SpreadMode::Reflect,
            kurbo::Rect::new(-1., 0., 4., 1.),
        );
        gradient.function(&mut doc, false).unwrap();
        let bytes = doc.pdf.finish();
        let pdf = String::from_utf8_lossy(&bytes);
        check_stitching(&pdf, &[[-1., 4.], [0., 1.]]);
        let boundary = stop_offset(256, intervals);
        let encodes = arrays(&pdf, "/Encode ");
        assert!(encodes
            .iter()
            .any(|encode| encode.as_slice() == [1., 0., 0., 1., 1., 0., 0., 1., 1., 0.]));
        assert!(encodes
            .iter()
            .any(|encode| encode.as_slice() == [0., boundary, boundary, 1.]));
        assert!(arrays(&pdf, "/Bounds ")
            .iter()
            .any(|bounds| bounds.as_slice() == [0., 1., 2., 3.]));
    }

    #[test]
    fn dense_gradient_rejects_unrepresentable_offset() {
        let stops = [
            ColorStop::new(0., Color::rgb(255, 0, 0)).unwrap(),
            ColorStop::new(f64::from_bits(1), Color::rgb(0, 0, 255)).unwrap(),
            ColorStop::new(1., Color::rgb(0, 0, 255)).unwrap(),
        ];
        let mut doc = document();
        let gradient = gradient(&stops, SpreadMode::Pad, kurbo::Rect::new(0., 0., 1., 1.));
        let err = gradient.function(&mut doc, false).unwrap_err();
        assert!(
            err.to_string()
                .contains("PDF cannot represent real operand"),
            "{err}"
        );
    }

    #[test]
    fn dense_gradient_checkpoints_are_chunked_and_cancel() {
        let intervals = 257_u32;
        let stops = dense_stops(intervals, false);
        let gradient = gradient(&stops, SpreadMode::Pad, kurbo::Rect::new(0., 0., 1., 1.));
        let calls = Arc::new(AtomicUsize::new(0));
        let hook_calls = Arc::clone(&calls);
        let options = OperationOptions::default().with_interrupt_check(move |_| {
            hook_calls.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        let mut doc = document();
        operation::run(&options, || gradient.function(&mut doc, false)).unwrap();
        let callbacks = calls.load(Ordering::Relaxed);
        assert!(callbacks > 2 && callbacks < usize::try_from(intervals).unwrap());

        let token = CancelToken::new();
        let seen = Arc::new(AtomicUsize::new(0));
        let hook_seen = Arc::clone(&seen);
        let midpoint = callbacks / 2;
        let options = OperationOptions::default()
            .cancellation(token.clone())
            .with_interrupt_check(move |_| {
                if hook_seen.fetch_add(1, Ordering::Relaxed) == midpoint {
                    token.cancel();
                }
                Ok(())
            });
        let mut doc = document();
        let err = operation::run(&options, || gradient.function(&mut doc, false)).unwrap_err();
        assert!(matches!(err, Error::Cancelled), "{err}");
        assert!(seen.load(Ordering::Relaxed) > midpoint);
    }
}
