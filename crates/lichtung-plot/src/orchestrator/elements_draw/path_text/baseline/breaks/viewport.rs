//! Pull the closed panel rectangle back through one continuous branch.
//! All intersections are on the original source, before offset or reversal.

mod mixed;

use super::{
    axes, push, retained, Axis, AxisScale, CurveMap, Cut, FrameContext, Piece, Source, Transform2D,
};
use crate::{Error, Result};
use num_bigint::Sign;
use std::ops::Range;

pub(super) struct Panel<'a> {
    pub tf: &'a Transform2D,
    pub frame: &'a FrameContext<'a>,
    pub map: &'a CurveMap,
}

impl Panel<'_> {
    pub(super) fn clip(
        &self,
        source: Source,
        command: usize,
        spans: Vec<Range<Cut>>,
    ) -> Result<Vec<Range<Cut>>> {
        let mut visible = Vec::new();
        for span in spans {
            crate::operation::checkpoint()?;
            let piece = Piece {
                command,
                source,
                span,
            };
            let clipped = self
                .intersect(&piece)
                .map_err(|e| piece.locate(e.with_prefix("visible_only panel intersection")))?;
            for interval in clipped {
                push(&mut visible, interval)?;
            }
        }
        Ok(visible)
    }

    fn intersect(&self, piece: &Piece) -> Result<Vec<Range<Cut>>> {
        // Scale a break branch only after establishing its topology. Its
        // raw limits need not coincide with any of the four CSS edges.
        let map = self
            .tf
            .curve_map(self.frame, Some(piece.branch(self.map)))?;
        let source = piece.source;
        let mut rows = Vec::new();
        for row in axes(&map)? {
            push(&mut rows, row)?;
        }
        let mut hidden = Vec::new();
        let span = &piece.span;
        if span.start.t > 0. || span.start.singular {
            push(&mut hidden, Cut::at(0.)..span.start)?;
        }
        if span.end.t < 1. || span.end.singular {
            push(&mut hidden, span.end..Cut::at(1.))?;
        }
        let [a, b, c, d, x, y] = map.after.coeffs();
        let f = self.frame;
        let mut mixed = [None; 2];
        for (row, ([u, v, mut shift], lo, width)) in [
            ([a, c, x], f.panel_left, f.panel_width),
            ([b, d, y], f.panel_top, f.panel_height),
        ]
        .into_iter()
        .enumerate()
        {
            let hi = lo + width;
            if !lo.is_finite() || !hi.is_finite() || hi <= lo {
                return Err(Error::Render("unrepresentable CSS panel rectangle".into()));
            }
            let mut weights = [u, v];
            if u != 0. && v != 0. {
                // Equal scale inputs with opposite weights cancel even
                // on a nonlinear axis. This includes travel exactly along
                // the edge, where no strict derivative sign is possible.
                if map.affine()
                    || u + v == 0.
                        && map.scales[0] == map.scales[1]
                        && rows[0].same_input(&rows[1], source)?
                {
                    let i = rows.len();
                    let row = Axis::page(&rows, map.origins, [u, v, shift])?;
                    row.exclude(i, source, lo, Sign::Plus, false, &mut hidden)?;
                    row.exclude(i, source, hi, Sign::Minus, false, &mut hidden)?;
                    push(&mut rows, row)?;
                    continue;
                }
                let p = map.before.apply(source.point(0.).into());
                for i in 0..2 {
                    if rows[i].constant(source)? {
                        shift +=
                            weights[i] * (map.scales[i].forward([p.0, p.1][i])? - map.origins[i]);
                        weights[i] = 0.;
                    }
                }
                if weights[0] != 0. && weights[1] != 0. {
                    mixed[row] = Some((lo, hi));
                    continue;
                }
            }
            let Some(i) = weights.iter().position(|&w| w != 0.) else {
                if !(lo..=hi).contains(&shift) {
                    return Ok(Vec::new());
                }
                continue;
            };
            let slope = weights[i];
            let lower = if slope > 0. { Sign::Plus } else { Sign::Minus };
            for (edge, keep) in [(lo, lower), (hi, -lower)] {
                let (level, other) = self.level(&map, i, slope, shift, edge)?;
                let begin = hidden.len();
                rows[i].exclude(i, source, level, keep, false, &mut hidden)?;
                if let Some(bound) = other {
                    let mut opposite = Vec::new();
                    rows[i].exclude(i, source, bound, keep, false, &mut opposite)?;
                    enclose(&mut hidden[begin..], opposite)?;
                }
            }
        }
        let spans = retained(source, &rows, hidden)?;
        if mixed.iter().any(Option::is_some) {
            mixed::clip(piece, map, mixed, spans)
        } else {
            Ok(spans)
        }
    }

    // A built-in scale is increasing. Prefer an exact declared limit
    // when it maps to this edge (inverse(forward(x)) can differ from x).
    fn level(
        &self,
        map: &CurveMap,
        i: usize,
        slope: f64,
        shift: f64,
        edge: f64,
    ) -> Result<(f64, Option<f64>)> {
        let scale = &map.scales[i];
        let origin = map.origins[i];
        let target = origin + (edge - shift) / slope;
        let css = |x| -> Result<f64> { Ok(shift + slope * (scale.forward(x)? - origin)) };
        if let Some(p) = self
            .frame
            .projection
            .filter(|_| [self.tf.uses_data_x(), self.tf.uses_data_y()][i])
        {
            let (lo, hi) = [p.x_range(), p.y_range()][i];
            for value in [lo, hi] {
                if css(value).is_ok_and(|v| v.total_cmp(&edge).is_eq()) {
                    return Ok((value, None));
                }
            }
        }
        let value = scale.inverse(target)?;
        // An inverse may not round-trip. Bracket in raw space, stopping
        // only at an exact edge or two adjacent binary64 inputs. Even
        // subpixel residuals can mean large travel along the other axis.
        let distance = |x| -> Result<f64> { Ok((css(x)? - edge) * slope.signum()) };
        let mut near = value;
        let mut delta = distance(near)?;
        let increasing = delta < 0.;
        let mut far = if increasing {
            match scale {
                AxisScale::Logit => 1.,
                _ => f64::MAX,
            }
        } else if super::open_domain(scale) {
            0.
        } else {
            -f64::MAX
        };
        loop {
            crate::operation::check()?;
            if delta == 0. {
                return Ok((near, None));
            }
            let next = if increasing {
                near.next_up()
            } else {
                near.next_down()
            };
            let step = distance(next)?;
            if step == 0. {
                return Ok((next, None));
            }
            if (step < 0.) != increasing {
                if delta.abs().max(step.abs()) <= super::super::ACCURACY {
                    return Ok((near, Some(next)));
                }
                break;
            }
            let mid = near.midpoint(far);
            if !(near.min(far) < mid && mid < near.max(far)) {
                break;
            }
            let d = distance(mid)?;
            if (d < 0.) == increasing || d == 0. {
                near = mid;
                delta = d;
            } else {
                far = mid;
            }
        }
        Err(Error::Render(
            format!(
                "cannot bound {} inverse at CSS panel edge {edge}",
                scale.kind_name()
            )
            .into(),
        ))
    }
}

// Compare complete half-space intersections, including command endpoints,
// not samples. Keep the isolating box for the two-dimensional CSS check.
fn enclose(ranges: &mut [Range<Cut>], other: Vec<Range<Cut>>) -> Result<()> {
    let unresolved = || {
        Error::Render("cannot separate visible_only crossings at scale inverse precision".into())
    };
    if ranges.len() != other.len() {
        return Err(unresolved());
    }
    let mut previous = None;
    for (range, bound) in ranges.iter_mut().zip(other) {
        crate::operation::check()?;
        for (cut, end) in [(&mut range.start, bound.start), (&mut range.end, bound.end)] {
            if cut.edge.is_none() && end.edge.is_none() {
                continue;
            }
            if cut.edge.is_none() || end.edge.is_none() {
                return Err(unresolved());
            }
            cut.radius = cut.radius.max((cut.t - end.t).abs() + end.radius).next_up();
            cut.bracketed = true;
            if cut.t - cut.radius <= previous.unwrap_or(0.) || cut.t + cut.radius >= 1. {
                return Err(unresolved());
            }
            previous = Some(cut.t + cut.radius);
        }
    }
    Ok(())
}
