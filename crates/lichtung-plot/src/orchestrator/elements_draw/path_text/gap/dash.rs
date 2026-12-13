//! One non-repeating dash sequence on the *uncut* painted contour.
//! The rasterizer measures chords at the output scale. Splitting a curve,
//! even at an exact period, changes that measurement for the entire tail.

use crate::elements::Path2D;
use crate::render::vector::{dash_demand, MAX_RASTER_DASHES};
use crate::{Error, Result};
use std::fmt::Write as _;

fn capacity(required: f64) -> Result<()> {
    use crate::errors::{BudgetResource, Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
    if required <= f64::from(MAX_RASTER_DASHES) {
        return Ok(());
    }
    if !required.is_finite() || required >= 2_f64.powi(128) {
        return Err(Error::Render("dash count is not representable".into()));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "finite nonnegative ceiling below 2^128"
    )]
    let required = required as u128;
    let kind = DiagnosticKind::BudgetExceeded {
        resource: BudgetResource::RasterDashes,
        required,
        limit: u128::from(MAX_RASTER_DASHES),
    };
    let diagnostic = Diagnostic::new(
        kind,
        format!("dash demand {required} exceeds raster capacity {MAX_RASTER_DASHES}"),
    );
    let phase = crate::operation::current_phase().unwrap_or(OperationPhase::Layout);
    Err(Error::Render(
        diagnostic.with_context(ErrorContext::new().with_operation(phase)),
    ))
}

// Use the control polygon only to keep the final cycle from wrapping.
// Neither label metrics nor dash positions come from this upper bound.
fn control_length(path: &Path2D) -> Result<f64> {
    use kurbo::PathSeg;
    let mut length = 0.;
    for seg in path.to_kurbo().segments() {
        crate::operation::check()?;
        length += match seg {
            PathSeg::Line(l) => l.p0.distance(l.p1),
            PathSeg::Quad(q) => q.p0.distance(q.p1) + q.p1.distance(q.p2),
            PathSeg::Cubic(c) => c.p0.distance(c.p1) + c.p1.distance(c.p2) + c.p2.distance(c.p3),
        };
    }
    Ok(length)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "native raster dash arithmetic"
)]
fn device(v: f64) -> f32 {
    v as f32
}

// Mirror tiny-skia-path's find_first_interval and dash_impl. It subtracts
// the offset from successive widths, then adds each remaining width in f32.
#[derive(Clone, Copy, PartialEq)]
struct Raster {
    offset: f32,
    distance: f32,
}

impl Raster {
    fn step(mut self, width: f64) -> Result<Self> {
        let w = device(width);
        if !w.is_finite() || width < 0. || (width > 0. && w == 0.) {
            return Err(Error::Render("unrepresentable raster dash length".into()));
        }
        if self.offset >= w {
            self.offset -= w;
        } else {
            let end = self.distance + (w - self.offset);
            if !end.is_finite() || end <= self.distance {
                return Err(Error::Render(
                    "dash phase loses raster station precision".into(),
                ));
            }
            self.distance = end;
            self.offset = 0.;
        }
        Ok(self)
    }
}

struct Sequence {
    array: String,
    raster: Raster,
    entries: u32,
    period: f32,
}

impl Sequence {
    fn push(&mut self, width: f64) -> Result<()> {
        self.raster = self.raster.step(width)?;
        self.period += device(width);
        self.entries = self
            .entries
            .checked_add(1)
            .ok_or_else(|| Error::Render("dash sequence length overflow".into()))?;
        self.array
            .try_reserve(64)
            .map_err(|e| Error::Render(format!("dash sequence reservation: {e}").into()))?;
        if !self.array.is_empty() {
            self.array.push(' ');
        }
        write!(self.array, "{width}").expect("string write");
        Ok(())
    }

    // Splitting an on interval can change its final f32 sum. Reassociate
    // only the blank, using an invisible zero-width butt dash. Try the two
    // sides of a rounding tie (one or two station increments). Both parts
    // must still sum to the exact CSS space, and the old end must match.
    fn space(&mut self, blank: f64, suffix: f64, target: Raster) -> Result<()> {
        let edge = self.raster.step(blank)?;
        if edge.step(suffix)? != target {
            let tie = 1.5 * (edge.distance.next_up() - edge.distance);
            for part in [tie.next_down(), tie, tie.next_up()].map(f64::from) {
                let rest = blank - part;
                if rest > 0.
                    && (rest + part).to_bits() == blank.to_bits()
                    && self
                        .raster
                        .step(rest)
                        .and_then(|r| r.step(part))
                        .and_then(|r| r.step(suffix))
                        .ok()
                        == Some(target)
                {
                    self.push(rest)?;
                    self.push(0.)?;
                    return self.push(part);
                }
            }
            return Err(Error::Render(
                format!(
                    "cannot preserve raster dash phase at original dash end {}",
                    target.distance
                )
                .into(),
            ));
        }
        self.push(blank)
    }

    fn paint(
        &mut self,
        start: f64,
        width: f64,
        holes: &[(f64, f64)],
        terminal: bool,
    ) -> Result<()> {
        let end = start + width;
        let target = self.raster.step(width)?;
        let mut cursor = start;
        for (i, &(a, b)) in holes.iter().enumerate() {
            if a >= end {
                break;
            }
            crate::operation::check()?;
            // At the origin, keep the offset inside the closed interval.
            // An artificial on span ending exactly at the offset could
            // otherwise leave a hairline after f32 phase subtraction.
            let a = if a == 0. { cursor } else { a };
            self.push((a - cursor).max(0.))?;
            let blank = if a <= start && b >= end {
                width
            } else {
                b.min(end) - a.max(cursor)
            };
            cursor = b.min(end);
            if !terminal && holes.get(i + 1).is_none_or(|h| h.0 >= end) {
                self.space(blank, end - cursor, target)?;
            } else {
                self.push(blank)?;
            }
        }
        self.push(if cursor <= start { width } else { end - cursor })
    }
}

pub(super) fn plan(
    path: &Path2D,
    length: f64,
    cycle: &[f64],
    offset: f64,
    holes: &[(f64, f64)],
) -> Result<(String, f64)> {
    // Check the original demand before expanding anything. A fully
    // suppressed contour is removed by the caller without a dash plan.
    capacity(dash_demand(length, cycle))?;
    let period = cycle.iter().sum::<f64>();
    let bound = control_length(path)?.max(length);
    let phase = offset.rem_euclid(period);
    let raster_period = cycle.iter().copied().map(device).sum::<f32>();
    if !device(bound).is_finite()
        || !raster_period.is_finite()
        || device(phase) >= raster_period
        || (device(offset) % raster_period).to_bits() != device(phase).to_bits()
    {
        return Err(Error::Render("unrepresentable raster dash phase".into()));
    }
    let mut seq = Sequence {
        array: String::new(),
        raster: Raster {
            offset: device(phase),
            distance: 0.,
        },
        entries: 0,
        period: 0.,
    };
    let mut station = -phase;
    let (mut remaining, tail) = match holes.split_last() {
        Some((&(a, b), rest)) if b >= length => (rest, Some(a)),
        _ => (holes, None),
    };
    for (i, pair) in cycle.chunks_exact(2).cycle().enumerate() {
        if i.is_multiple_of(128) {
            crate::operation::checkpoint()?;
        }
        if i == cycle.len() / 2 && seq.raster.offset > 0. {
            return Err(Error::Render(
                "raster dash offset outlasts the first cycle".into(),
            ));
        }
        if station > bound && f64::from(seq.raster.distance) > bound {
            // Keep the origin from repeating even when device summation
            // over many control segments rounds above the CSS bound.
            seq.push(0.)?;
            seq.push(bound + period)?;
            break;
        }
        while remaining.first().is_some_and(|&(_, b)| b <= station) {
            crate::operation::check()?;
            remaining = &remaining[1..];
        }
        let on = pair[0];
        if let Some(last) = tail.filter(|&a| a <= station + on) {
            seq.paint(station, (last - station).max(0.), remaining, true)?;
            seq.push(bound + period)?;
            break;
        }
        if on > 0. && remaining.first().is_some_and(|&(a, _)| a < station + on) {
            seq.paint(station, on, remaining, false)?;
        } else {
            seq.push(on)?;
        }
        seq.push(pair[1])?;
        station += on;
        station += pair[1];
    }
    if !seq.period.is_finite() || seq.period <= device(phase) {
        return Err(Error::Render("unrepresentable one-pass dash period".into()));
    }
    let demand = device(length) * device(f64::from(seq.entries / 2)) / seq.period;
    capacity(f64::from(demand).ceil())?;
    Ok((seq.array, phase))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::{self, OperationOptions};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn dense_one_pass_expansion_can_be_interrupted() -> Result<()> {
        let path = Path2D::new()
            .move_to(0., 0.)?
            .cubic_to(0., 100., 100., 100., 100., 0.)?;
        let calls = AtomicUsize::new(0);
        let options = OperationOptions::default().with_interrupt_check(move |_| {
            if calls.fetch_add(1, Ordering::Relaxed) >= 2 {
                return Err(Error::Cancelled);
            }
            Ok(())
        });
        let result = operation::run(&options, || {
            plan(&path, 200., &[0.0001, 0.0001], 0., &[(50., 60.)])
        });
        assert!(matches!(result, Err(Error::Cancelled)));
        Ok(())
    }
}
