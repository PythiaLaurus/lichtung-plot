//! Bounds of a frozen fill under straight-edged clips. Sweep each page
//! axis separately: a clip can cut through a counter or several contours.
//! Only open spans with a common filled interior contribute ink.

use super::{
    covers_rect, crossings::residual_roots, edges, filled_path, segment_pieces, witness, ClipPath,
    FillRule, InkExtent, Precision, Rect, Result,
};
use crate::data::source::reserve_source;
use kurbo::{BezPath, ParamCurve, ParamCurveExtrema, PathSeg};

pub(crate) fn intersect_fill(
    path: &BezPath,
    rule: FillRule,
    clip: Rect,
    masks: &[ClipPath],
) -> Result<InkExtent> {
    let mut fills = vec![(path, rule)];
    for mask in masks {
        match covers_rect(&mask.path, mask.rule, clip)? {
            Some(false) => return Ok(InkExtent::Empty),
            Some(true) => {}
            None => {
                reserve_source(&mut fills, 1)?;
                fills.push((&mask.path, mask.rule));
            }
        }
    }
    if fills.len() == 1 {
        return filled_path(path, rule, clip, Precision::OutwardQuantum);
    }
    match covers_rect(path, rule, clip)? {
        Some(false) => return Ok(InkExtent::Empty),
        Some(true) if fills.len() == 2 => {
            let (mask, rule) = fills[1];
            return filled_path(mask, rule, clip, Precision::OutwardQuantum);
        }
        _ => {}
    }

    // Include the extrema of each boundary in the rectangle, plus
    // intersections between the mask edges and all other boundaries.
    // No curve/curve boolean operation is implied by this solver.
    let [left, top, right, bottom] = edges(clip);
    let mut events = [vec![left, right], vec![top, bottom]];
    let mut segments = Vec::new();
    let mut mark_end = 0;
    for (index, (shape, _)) in fills.iter().enumerate() {
        for seg in shape.segments() {
            crate::operation::check()?;
            if index > 0 && !matches!(seg, PathSeg::Line(_)) {
                return Ok(InkExtent::Unknown);
            }
            // Segment pieces include crossings with the rectangular
            // viewport. A quadratic/cubic has at most 12 such cuts.
            reserve_source(&mut segments, 13)?;
            segment_pieces(seg, clip, |piece, _| segments.push(piece));
        }
        if index == 0 {
            mark_end = segments.len();
        }
    }
    for (i, &seg) in segments.iter().enumerate() {
        let bounds = seg.bounding_box();
        reserve_source(&mut events[0], 2)?;
        reserve_source(&mut events[1], 2)?;
        events[0].extend([bounds.x0, bounds.x1]);
        events[1].extend([bounds.y0, bounds.y1]);
        if i < mark_end {
            continue;
        }
        let PathSeg::Line(line) = seg else { continue };
        let direction = line.p1 - line.p0;
        for &other in &segments[..i] {
            crate::operation::check()?;
            for t in residual_roots(other, |p| direction.cross(p - line.p0)) {
                let point = other.eval(t);
                if (point - line.p0).dot(point - line.p1) <= 0. {
                    reserve_source(&mut events[0], 1)?;
                    reserve_source(&mut events[1], 1)?;
                    events[0].push(point.x);
                    events[1].push(point.y);
                }
            }
        }
    }
    let mut extent = [(left, right), (top, bottom)];
    for (axis, values) in events.iter_mut().enumerate() {
        let (lo, hi) = extent[axis];
        values.retain(|&v| lo <= v && v <= hi);
        values.sort_unstable_by(f64::total_cmp);
        values.dedup();
        let occupied = |pair: &[f64]| {
            let probe = pair[0].midpoint(pair[1]);
            if probe <= pair[0] || probe >= pair[1] {
                return Ok(false);
            }
            witness(&fills, axis, probe, clip)
        };
        let mut spans = values.windows(2);
        let first = loop {
            let Some(pair) = spans.next() else {
                return Ok(InkExtent::Empty);
            };
            if occupied(pair)? {
                break pair;
            }
        };
        let mut end = first[1];
        for pair in spans.rev() {
            if occupied(pair)? {
                end = pair[1];
                break;
            }
        }
        extent[axis] = (first[0], end);
    }
    let [(x0, x1), (y0, y1)] = extent;
    Ok(InkExtent::Bounds(Rect::new(x0, y0, x1 - x0, y1 - y0)?))
}

#[test]
fn oblique_cut_and_ancestor_bound_the_same_curved_fill() -> Result<()> {
    // x² <= y <= 2x+3 and x >= 1, so the last ink is at (3, 9).
    let path = BezPath::from_svg("M0 0 Q2 0 4 16 H0 Z").unwrap();
    let oblique =
        crate::elements::Path2D::from_points([(0., 0.), (4., 0.), (4., 11.), (0., 3.)], true)?;
    let right = crate::elements::Path2D::rect(1., 0., 3., 16.)?;
    let masks = [
        ClipPath::new(&oblique.into(), FillRule::NonZero),
        ClipPath::new(&right.into(), FillRule::EvenOdd),
    ];
    let clip = Rect::new(0., 0., 4., 16.)?;
    let InkExtent::Bounds(b) = intersect_fill(&path, FillRule::NonZero, clip, &masks)? else {
        panic!("missing intersection")
    };
    for (actual, expected) in edges(b).into_iter().zip([1., 1., 3., 9.]) {
        assert!((actual - expected).abs() < 1e-8, "{b:?}");
    }
    Ok(())
}
