use crate::Error;

const DEFAULT_RANGE_MARGIN_FRACTION: f64 = 0.05;
const NICE_RANGE_SEED_COUNT: usize = 5;
const NICE_STEPS: [f64; 5] = [10.0, 5.0, 2.5, 2.0, 1.0];

impl crate::orchestrator::registration::PrimaryInput<'_> {
    /// Pad an observed physical range before combining it with other panels.
    /// Nonlinear scales expand in their own transformed coordinate space so
    /// linear padding cannot manufacture an invalid shared scientific bound.
    pub(crate) fn physical_range(
        &self,
        observed: (f64, f64),
        axis: &str,
    ) -> crate::Result<(f64, f64)> {
        if self.spec.scale.is_nonlinear() {
            if self.window.is_none() {
                return self.spec.scale.auto_range(observed, axis);
            }
            if self.grouped {
                // A fixed viewport suppresses padding, not the scale's domain
                // restrictions on the observations (including clipped marks).
                self.spec.scale.validate_observations(observed)?;
            }
        }
        continuous_auto_range(observed, self.window.map(super::RawWindow::pair))
    }
}

pub(crate) fn continuous_auto_range(
    range: (f64, f64),
    limits: Option<(f64, f64)>,
) -> Result<(f64, f64), Error> {
    if let Some(limits) = limits {
        return Ok(limits);
    }
    if !(range.0.is_finite() && range.1.is_finite()) {
        return Ok(range);
    }
    let lo = range.0.min(range.1);
    let hi = range.0.max(range.1);
    // The display window follows the actual geometry. Rounding to a nice
    // lattice before adding the margin can introduce large empty regions and
    // put the next locator's first tick exactly on the panel corner.
    let (lo, hi) = if lo >= hi {
        nice_range(lo, lo, NICE_RANGE_SEED_COUNT)?
    } else {
        (lo, hi)
    };
    let padding = relative_padding(lo, hi);
    Ok((pad_down(lo, padding), pad_up(hi, padding)))
}

pub(crate) fn anchored_auto_range(
    range: (f64, f64),
    limits: Option<(f64, f64)>,
    anchor: f64,
) -> Result<(f64, f64), Error> {
    if let Some(limits) = limits {
        return Ok(limits);
    }
    if !(range.0.is_finite() && range.1.is_finite() && anchor.is_finite()) {
        return Ok(range);
    }
    let lo = range.0.min(range.1);
    let hi = range.0.max(range.1);
    if lo.total_cmp(&hi).is_eq() {
        if hi.total_cmp(&anchor).is_eq() {
            return Ok(if anchor == 0.0 {
                (0.0, 1.0)
            } else if hi >= anchor {
                (anchor, pad_up(hi, relative_padding(anchor, hi)))
            } else {
                (pad_down(lo, relative_padding(lo, anchor)), anchor)
            });
        }
        return Ok(if hi >= anchor {
            (anchor, pad_up(hi, relative_padding(anchor, hi)))
        } else {
            (pad_down(lo, relative_padding(lo, anchor)), anchor)
        });
    }
    let (nice_min, nice_max) = nice_range(lo, hi, NICE_RANGE_SEED_COUNT)?;
    let pad = relative_padding(nice_min, nice_max);
    Ok(if lo >= anchor {
        (anchor, pad_up(nice_max.max(hi), pad))
    } else if hi <= anchor {
        (pad_down(nice_min.min(lo), pad), anchor)
    } else {
        (
            pad_down(nice_min.min(lo), pad),
            pad_up(nice_max.max(hi), pad),
        )
    })
}

fn relative_padding(minimum: f64, maximum: f64) -> f64 {
    let direct = maximum - minimum;
    if direct.is_finite() && direct > 0.0 {
        return direct * DEFAULT_RANGE_MARGIN_FRACTION;
    }
    let scale = minimum.abs().max(maximum.abs()).max(f64::MIN_POSITIVE);
    ((maximum / scale - minimum / scale).abs() * DEFAULT_RANGE_MARGIN_FRACTION) * scale
}

fn pad_up(value: f64, padding: f64) -> f64 {
    let padded = value + padding;
    if padded.is_finite() && padded > value {
        padded
    } else {
        let adjacent = value.next_up();
        if adjacent.is_finite() {
            adjacent
        } else {
            value
        }
    }
}

fn pad_down(value: f64, padding: f64) -> f64 {
    let padded = value - padding;
    if padded.is_finite() && padded < value {
        padded
    } else {
        let adjacent = value.next_down();
        if adjacent.is_finite() {
            adjacent
        } else {
            value
        }
    }
}

/// The range owner's snapping grammar is deliberately independent of tick sources.
fn nice_range(lo: f64, hi: f64, target_ticks: usize) -> Result<(f64, f64), Error> {
    if !(lo.is_finite() && hi.is_finite()) || lo > hi || target_ticks == 0 {
        return Ok((lo, hi));
    }
    if lo.total_cmp(&hi).is_eq() {
        let broad = (lo - 1.0, hi + 1.0);
        if broad.0.is_finite() && broad.1.is_finite() && broad.0 < broad.1 {
            return Ok(broad);
        }
        return Ok(finite_adjacent_range(lo));
    }
    let step = best_tick_step(lo, hi, target_ticks)?;
    if !step.is_finite() || step <= 0.0 {
        return Ok((lo, hi));
    }
    let nice_lo = (lo / step).floor() * step;
    let nice_hi = (hi / step).ceil() * step;
    if nice_lo.is_finite()
        && nice_hi.is_finite()
        && nice_lo <= lo
        && nice_hi >= hi
        && nice_lo < nice_hi
    {
        Ok((nice_lo, nice_hi))
    } else {
        Ok((lo, hi))
    }
}

fn finite_adjacent_range(value: f64) -> (f64, f64) {
    let lower = value.next_down();
    let upper = value.next_up();
    if lower.is_finite() && lower < value {
        if upper.is_finite() && value < upper {
            (lower, upper)
        } else {
            (lower, value)
        }
    } else if upper.is_finite() && value < upper {
        (value, upper)
    } else {
        (value, value)
    }
}

fn best_tick_step(lo: f64, hi: f64, target_ticks: usize) -> Result<f64, Error> {
    let range = finite_span(lo, hi);
    if !range.is_finite() || range <= 0.0 || target_ticks == 0 {
        return Ok(f64::NAN);
    }
    let raw_step = range / target_ticks as f64;
    if !raw_step.is_finite() || raw_step <= 0.0 {
        return Ok(f64::NAN);
    }
    let mag = super::sources::decimal_power(crate::numeric::log10(raw_step)?.floor() as i32);
    if !mag.is_finite() || mag <= 0.0 {
        return Ok(raw_step);
    }
    let target_n = target_ticks.saturating_add(1);
    let mut best_step = raw_step;
    let mut best_dist = usize::MAX;
    for &n in &NICE_STEPS {
        let step = n * mag;
        let Some(nticks) = snapped_tick_count(lo, hi, step) else {
            continue;
        };
        let dist = nticks.abs_diff(target_n);
        if dist < best_dist {
            best_dist = dist;
            best_step = step;
        }
    }
    Ok(best_step)
}

fn finite_span(lo: f64, hi: f64) -> f64 {
    let direct = hi - lo;
    if direct.is_finite() {
        return direct;
    }
    let scale = lo.abs().max(hi.abs());
    (hi / scale - lo / scale) * scale
}

fn snapped_tick_count(lo: f64, hi: f64, step: f64) -> Option<usize> {
    let snapped_lo = (lo / step).floor() * step;
    let snapped_hi = (hi / step).ceil() * step;
    let intervals = (snapped_hi - snapped_lo) / step;
    if snapped_lo.is_finite()
        && snapped_hi.is_finite()
        && intervals.is_finite()
        && intervals >= 0.0
        && intervals < usize::MAX as f64
    {
        Some(intervals.round() as usize + 1)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_windows_pad_actual_geometry_and_keep_authored_or_anchored_edges() {
        // Previously snapped to [-20, 80] and padded to [-25, 85].
        let extent = (-1.8, 70.5);
        let padding = (extent.1 - extent.0) * DEFAULT_RANGE_MARGIN_FRACTION;
        assert_eq!(
            continuous_auto_range(extent, None).unwrap(),
            (extent.0 - padding, extent.1 + padding)
        );
        let limits = (0.0, 80.0);
        assert_eq!(continuous_auto_range(extent, Some(limits)).unwrap(), limits);
        assert_eq!(
            anchored_auto_range((0.0, 70.5), None, 0.0)
                .unwrap()
                .0
                .to_bits(),
            0.0_f64.to_bits()
        );
        for range in [(1.0, 1.0), (0.0, 0.0), (-f64::MAX, f64::MAX)] {
            let (lo, hi) = continuous_auto_range(range, None).unwrap();
            assert!(lo.is_finite() && hi.is_finite() && lo < hi);
            assert!(lo <= range.0 && hi >= range.1);
        }
        assert_eq!(
            continuous_auto_range((-0.0, 0.0), None).unwrap(),
            continuous_auto_range((0.0, 0.0), None).unwrap()
        );
    }
}
