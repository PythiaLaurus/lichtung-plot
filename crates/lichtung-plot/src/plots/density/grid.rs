//! Common evaluation nodes for groups with independent fitted widths.
use super::{
    scaled_difference_ratio, scaled_lerp, Kernel, MAX_GRID_POINTS, MIN_GRID_POINTS,
    POINTS_PER_BANDWIDTH, SUPPORT_BANDWIDTHS,
};
use crate::{
    data::source::{reserve_source, sort_source_by},
    Error, Result,
};
use std::{cmp::Reverse, collections::BinaryHeap};

fn unrepresentable() -> Error {
    Error::Data("grid not representable at this numeric scale".into())
}

fn too_sparse(bandwidth: f64) -> Error {
    Error::Data(format!("cannot resolve bandwidth {bandwidth} within {MAX_GRID_POINTS} density grid points; supply explicit evaluation points").into())
}

pub(super) fn density_grid(
    samples: &[f64],
    low: f64,
    high: f64,
    bandwidth: f64,
    kernel: &Kernel,
) -> Result<Vec<f64>> {
    shared_grid(std::iter::once((samples, bandwidth)), low, high, kernel)
}

pub(super) fn shared_grid<'a>(
    groups: impl Iterator<Item = (&'a [f64], f64)> + Clone,
    low: f64,
    high: f64,
    kernel: &Kernel,
) -> Result<Vec<f64>> {
    let Some(bandwidth) = groups.clone().map(|(_, h)| h).min_by(f64::total_cmp) else {
        // A zero-mass grid class has no width to estimate.
        return Ok(vec![low, high]);
    };
    let span = scaled_difference_ratio(high, low, bandwidth);
    let mut grid = Vec::new();
    if span <= (MAX_GRID_POINTS - 1) as f64 / 4. {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let intervals = (span * POINTS_PER_BANDWIDTH)
            .ceil()
            .clamp((MIN_GRID_POINTS - 1) as f64, (MAX_GRID_POINTS - 1) as f64)
            as usize;
        let step = scaled_difference_ratio(high, low, intervals as f64);
        if !step.is_finite() || step <= 0. {
            return Err(unrepresentable());
        }
        reserve_source(&mut grid, intervals + 1)?;
        grid.extend((0..=intervals).map(|i| scaled_lerp(low, high, i as f64 / intervals as f64)));
    } else {
        let segments = occupied(groups, low, high, kernel)?;
        sparse_grid(&mut grid, &segments, low, high, bandwidth)?;
    }
    if grid.iter().any(|x| !x.is_finite()) || grid.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(unrepresentable());
    }
    Ok(grid)
}

#[derive(Clone, Copy)]
struct Region {
    start: f64,
    end: f64,
    width: f64,
}

impl Region {
    fn length(&self) -> f64 {
        scaled_difference_ratio(self.end, self.start, self.width)
    }
}

// At every occupied coordinate use the narrowest active width. Heap entries
// expire lazily when a narrower region ends. Coincident observations and
// overlapping bands of identical widths consume the same node budget.
fn occupied<'a>(
    groups: impl Iterator<Item = (&'a [f64], f64)>,
    low: f64,
    high: f64,
    kernel: &Kernel,
) -> Result<Vec<Region>> {
    let mut regions = Vec::new();
    // exp(-40²/2) underflows to zero; a custom law may have heavier tails.
    let radius = match kernel {
        Kernel::Gaussian => 40.,
        Kernel::Function(f) => {
            f.validate()?;
            let Some((a, b)) = f.get_support() else {
                return Err(Error::Data(
                    "an unbounded custom kernel needs explicit evaluation points on a sparse grid"
                        .into(),
                ));
            };
            a.abs().max(b.abs()).max(SUPPORT_BANDWIDTHS)
        }
        Kernel::Triangular | Kernel::Epanechnikov | Kernel::Uniform => SUPPORT_BANDWIDTHS,
    };
    for (samples, width) in groups {
        let pad = radius * width;
        if regions.capacity() - regions.len() < samples.len() {
            let additional = samples.len().max(regions.len());
            reserve_source(&mut regions, additional)?;
        }
        for &x in samples {
            crate::operation::check()?;
            let start = low.max(x - pad);
            let end = high.min(x + pad);
            if start < end {
                regions.push(Region { start, end, width });
            } else if (low..=high).contains(&x) {
                return Err(unrepresentable());
            }
        }
    }
    sort_source_by(&mut regions, |a, b| a.start.total_cmp(&b.start))?;
    let mut active = BinaryHeap::new();
    active
        .try_reserve(regions.len())
        .map_err(|e| Error::Render(format!("density grid storage: {e}").into()))?;
    let mut segments: Vec<Region> = Vec::new();
    reserve_source(
        &mut segments,
        MAX_GRID_POINTS.min(regions.len().saturating_mul(2)),
    )?;
    let mut next = 0;
    let mut x = low;
    while x < high {
        crate::operation::check()?;
        while next < regions.len() && regions[next].start <= x {
            // Finite positive binary64 widths are ordered by their bits.
            active.push(Reverse((regions[next].width.to_bits(), next)));
            next += 1;
        }
        let upcoming = regions.get(next).map_or(high, |r| r.start);
        let Some(&Reverse((_, index))) = active.peek() else {
            x = upcoming;
            continue;
        };
        let Region { end, width, .. } = regions[index];
        if end <= x {
            active.pop();
            continue;
        }
        let end = end.min(upcoming);
        if let Some(last) = segments
            .last_mut()
            .filter(|r| r.end >= x && r.width.to_bits() == width.to_bits())
        {
            last.end = end;
        } else {
            if segments.len() >= MAX_GRID_POINTS {
                return Err(too_sparse(width));
            }
            segments.push(Region {
                start: x,
                end,
                width,
            });
        }
        x = end;
    }
    Ok(segments)
}

fn sparse_grid(
    grid: &mut Vec<f64>,
    segments: &[Region],
    low: f64,
    high: f64,
    bandwidth: f64,
) -> Result<()> {
    reserve_source(grid, MAX_GRID_POINTS)?;
    if segments.is_empty() {
        grid.extend(
            (0..MIN_GRID_POINTS)
                .map(|i| scaled_lerp(low, high, i as f64 / (MIN_GRID_POINTS - 1) as f64)),
        );
        return Ok(());
    }
    let total: f64 = segments.iter().map(Region::length).sum();
    let budget = MAX_GRID_POINTS as f64 - 2. * segments.len() as f64 - 2.;
    let resolution = POINTS_PER_BANDWIDTH
        .max(MIN_GRID_POINTS as f64 / total)
        .min(budget / total);
    if !total.is_finite() || total <= 0. || resolution < 4. {
        return Err(too_sparse(bandwidth));
    }
    grid.push(low);
    for segment in segments {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = (segment.length() * resolution).ceil().max(1.) as usize;
        let Region { start, end, .. } = *segment;
        if count > MAX_GRID_POINTS || grid.len() + count + 1 > MAX_GRID_POINTS {
            return Err(too_sparse(bandwidth));
        }
        if grid.last().is_some_and(|x| *x < start) {
            grid.push(start);
        }
        grid.extend((1..=count).map(|i| scaled_lerp(start, end, i as f64 / count as f64)));
    }
    if grid.last().is_some_and(|x| *x < high) {
        grid.push(high);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_bandwidths_resolve_local_peaks_without_duplicate_grid_cost() -> Result<()> {
        let broad = [-2., 2.];
        let narrow = [0.];
        let groups = std::iter::once((broad.as_slice(), 1.))
            .chain(std::iter::repeat_n((narrow.as_slice(), 0.0001), 200));
        let grid = shared_grid(groups, -5., 5., &Kernel::Gaussian)?;
        for (samples, h) in [(broad.as_slice(), 1.), (narrow.as_slice(), 0.0001)] {
            let curve =
                crate::stats::distribution::density_kde(samples, &grid, h, &Kernel::Gaussian)?;
            let integral: f64 = grid
                .windows(2)
                .zip(curve.windows(2))
                .map(|(x, y)| (x[1] - x[0]) * (y[0] + y[1]) * 0.5)
                .sum();
            assert!((integral - 1.).abs() < 0.003, "{integral}");
        }
        Ok(())
    }
}
