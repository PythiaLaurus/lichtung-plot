//! Common evaluation nodes for groups with independent fitted widths.
#![allow(clippy::cast_precision_loss)]
use crate::{
    data::source::{reserve_source, sort_source_by},
    stats::Kernel,
    Error, Result,
};
use std::{cmp::Reverse, collections::BinaryHeap};

pub(crate) const MIN_GRID_POINTS: usize = 128;
pub(crate) const MAX_GRID_POINTS: usize = 2_048;
const POINTS_PER_BANDWIDTH: f64 = 12.0;
pub(crate) const SUPPORT_BANDWIDTHS: f64 = 3.0;

fn unrepresentable() -> Error {
    Error::Data("grid not representable at this numeric scale".into())
}

fn too_sparse(bandwidth: f64) -> Error {
    Error::Data(
        format!(
            "cannot resolve bandwidth {bandwidth} within {MAX_GRID_POINTS} density grid points"
        )
        .into(),
    )
}

fn scaled_difference_ratio(high: f64, low: f64, denominator: f64) -> f64 {
    // Prefer the representable subtraction before dividing. Scaling each
    // endpoint first loses narrow differences at large offsets and subnormals;
    // only scale when the difference itself overflows.
    let difference = high - low;
    if difference.is_finite() {
        return difference / denominator;
    }
    let scale = high.abs().max(low.abs()).max(f64::MIN_POSITIVE);
    ((high / scale - low / scale) / denominator) * scale
}

fn spacing_within_quarter_bandwidth(left: f64, right: f64, bandwidth: f64) -> bool {
    if right <= left {
        return false;
    }
    let ratio = scaled_difference_ratio(right, left, bandwidth);
    ratio.is_finite() && ratio <= 0.25 * (1.0 + 32.0 * f64::EPSILON)
}

pub(crate) fn density_grid(
    samples: &[f64],
    low: f64,
    high: f64,
    bandwidth: f64,
    kernel: &Kernel,
) -> Result<Vec<f64>> {
    shared_grid(std::iter::once((samples, bandwidth)), low, high, kernel)
}

/// Preserve a family's regular nominal nodes when every fitted width gets at
/// least four intervals per bandwidth. Otherwise add nodes near the samples on
/// the same family support within the shared node budget.
pub(crate) fn resolved_grid<'a>(
    groups: impl Iterator<Item = (&'a [f64], f64)> + Clone,
    low: f64,
    high: f64,
    kernel: &Kernel,
    nominal_points: usize,
) -> Result<Vec<f64>> {
    let nominal = crate::stats::distribution::representable_grid((low, high), nominal_points)?;
    let Some(bandwidth) = groups.clone().map(|(_, h)| h).min_by(f64::total_cmp) else {
        return Ok(nominal);
    };
    if !bandwidth.is_finite() || bandwidth <= 0. {
        return Err(Error::Data(
            "density grid bandwidth must be positive and finite".into(),
        ));
    }
    let mut sufficient = true;
    for (index, pair) in nominal.windows(2).enumerate() {
        if index.is_multiple_of(64) {
            crate::operation::check()?;
        }
        if !spacing_within_quarter_bandwidth(pair[0], pair[1], bandwidth) {
            sufficient = false;
            break;
        }
    }
    if sufficient {
        Ok(nominal)
    } else {
        let grid = automatic_grid(groups.clone(), low, high, kernel)?;
        merge_observation_nodes(grid, groups, low, high)
    }
}

fn merge_observation_nodes<'a>(
    mut grid: Vec<f64>,
    groups: impl Iterator<Item = (&'a [f64], f64)> + Clone,
    low: f64,
    high: f64,
) -> Result<Vec<f64>> {
    // Keep the resolved grid unchanged when the observations exceed the
    // remaining budget. Selecting a prefix would make peaks depend on row order.
    let available = MAX_GRID_POINTS.saturating_sub(grid.len());
    let mut total = 0usize;
    for (samples, _) in groups.clone() {
        crate::operation::check()?;
        total = total.saturating_add(samples.len());
        if total > available {
            return Ok(grid);
        }
    }
    reserve_source(&mut grid, total)?;
    for (samples, _) in groups {
        grid.extend(samples.iter().copied().filter(|x| (low..=high).contains(x)));
    }
    crate::data::source::sort_numeric_source(&mut grid)?;
    // A total ordering places the two signed zeros next to one another.
    // They denote the same coordinate.
    grid.dedup_by(|a, b| f64::partial_cmp(a, b) == Some(std::cmp::Ordering::Equal));
    if grid.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(unrepresentable());
    }
    Ok(grid)
}

pub(crate) fn shared_grid<'a>(
    groups: impl Iterator<Item = (&'a [f64], f64)> + Clone,
    low: f64,
    high: f64,
    kernel: &Kernel,
) -> Result<Vec<f64>> {
    let has_fit = groups.clone().next().is_some();
    let grid = automatic_grid(groups, low, high, kernel)?;
    if has_fit && grid.len() < MIN_GRID_POINTS {
        return Err(unrepresentable());
    }
    Ok(grid)
}

fn automatic_grid<'a>(
    groups: impl Iterator<Item = (&'a [f64], f64)> + Clone,
    low: f64,
    high: f64,
    kernel: &Kernel,
) -> Result<Vec<f64>> {
    if !low.is_finite() || !high.is_finite() || low >= high {
        return Err(Error::Data(
            "KDE requires a finite increasing support".into(),
        ));
    }
    let Some(bandwidth) = groups.clone().map(|(_, h)| h).min_by(f64::total_cmp) else {
        // A zero-mass grid class has no width to estimate.
        return Ok(vec![low, high]);
    };
    if !bandwidth.is_finite() || bandwidth <= 0. {
        return Err(Error::Data(
            "density grid bandwidth must be positive and finite".into(),
        ));
    }
    let span = scaled_difference_ratio(high, low, bandwidth);
    let mut grid = Vec::new();
    if span.is_finite() && span <= (MAX_GRID_POINTS - 1) as f64 / 4. {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let intervals = (span * POINTS_PER_BANDWIDTH)
            .ceil()
            .clamp((MIN_GRID_POINTS - 1) as f64, (MAX_GRID_POINTS - 1) as f64)
            as usize;
        let step = scaled_difference_ratio(high, low, intervals as f64);
        if !step.is_finite() || step <= 0. {
            return Err(unrepresentable());
        }
        grid = crate::stats::distribution::representable_grid((low, high), intervals + 1)?;
        ensure_spacing(&grid, bandwidth)?;
    } else {
        let segments = occupied(groups, low, high, kernel)?;
        sparse_grid(&mut grid, &segments, low, high, bandwidth)?;
    }
    if grid.iter().any(|x| !x.is_finite()) || grid.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(unrepresentable());
    }
    Ok(grid)
}

fn ensure_spacing(grid: &[f64], bandwidth: f64) -> Result<()> {
    if grid.len() < 2 {
        return Err(unrepresentable());
    }
    for (index, pair) in grid.windows(2).enumerate() {
        if index.is_multiple_of(64) {
            crate::operation::check()?;
        }
        if !spacing_within_quarter_bandwidth(pair[0], pair[1], bandwidth) {
            return Err(unrepresentable());
        }
    }
    Ok(())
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
            let extent = a.abs().max(b.abs());
            if extent < SUPPORT_BANDWIDTHS {
                SUPPORT_BANDWIDTHS
            } else {
                let widened = extent + 1.0;
                let radius = if widened.is_finite() && widened > extent {
                    widened
                } else {
                    extent.next_up()
                };
                if !radius.is_finite() {
                    return Err(unrepresentable());
                }
                radius
            }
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
    sort_source_by(&mut regions, |a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.width.to_bits().cmp(&b.width.to_bits()))
            .then_with(|| a.end.total_cmp(&b.end))
    })?;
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
        grid.extend(crate::stats::distribution::representable_grid(
            (low, high),
            MIN_GRID_POINTS,
        )?);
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
        let scaled = segment.length() * resolution;
        let adjusted = scaled - 1e-12 * scaled.abs().max(1.);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = adjusted.ceil().max(1.) as usize;
        let Region { start, end, width } = *segment;
        if count > MAX_GRID_POINTS
            || grid.len().saturating_add(count).saturating_add(2) > MAX_GRID_POINTS
        {
            return Err(too_sparse(bandwidth));
        }
        let previous = grid[grid.len() - 1];
        if previous > start {
            return Err(unrepresentable());
        }
        let begin = grid.len() - usize::from(previous >= start);
        crate::stats::distribution::append_grid(grid, (start, end), count + 1)?;
        ensure_spacing(&grid[begin..], width)?;
    }
    if grid.last().is_some_and(|last| *last < high) {
        if grid.len() >= MAX_GRID_POINTS {
            return Err(too_sparse(bandwidth));
        }
        grid.push(high);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numeric_eq(left: f64, right: f64) -> bool {
        left.partial_cmp(&right)
            .is_some_and(std::cmp::Ordering::is_eq)
    }

    fn strictly_increasing(grid: &[f64]) -> bool {
        grid.iter().all(|point| point.is_finite()) && grid.windows(2).all(|pair| pair[1] > pair[0])
    }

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

    #[test]
    fn nominal_nodes_survive_normal_spacing_and_narrow_representable_supports() -> Result<()> {
        let samples = [0., 1., 2.];
        let domain = (0., 2.);
        let nominal = crate::stats::distribution::representable_grid(domain, 64)?;
        let normal = resolved_grid(
            std::iter::once((samples.as_slice(), 0.4)),
            domain.0,
            domain.1,
            &Kernel::Gaussian,
            64,
        )?;
        assert_eq!(normal, nominal);

        let base = 1e16_f64;
        let narrow_range = (base, base + 16.);
        let narrow = crate::stats::distribution::representable_grid(narrow_range, 64)?;
        let kept = resolved_grid(
            std::iter::once(([base, base + 4.].as_slice(), 8.)),
            narrow_range.0,
            narrow_range.1,
            &Kernel::Triangular,
            64,
        )?;
        assert_eq!(kept, narrow);
        assert_eq!((kept[0], *kept.last().unwrap()), narrow_range);
        Ok(())
    }

    #[test]
    fn narrow_peaks_and_signed_zero_are_independent_of_input_order() -> Result<()> {
        let mut samples = [-0., 0., 100., 900., 1000.];
        let resolve = |values: &[f64]| {
            resolved_grid(
                std::iter::once((values, 0.01)),
                -50.,
                1050.,
                &Kernel::Triangular,
                128,
            )
        };
        let grid = resolve(&samples)?;
        samples.reverse();
        assert_eq!(grid, resolve(&samples)?);
        assert_eq!((grid[0], *grid.last().unwrap()), (-50., 1050.));
        assert!(strictly_increasing(&grid));
        for sample in [0., 100., 900., 1000.] {
            assert_eq!(grid.iter().filter(|&&x| numeric_eq(x, sample)).count(), 1);
        }
        Ok(())
    }

    #[test]
    fn custom_compact_support_reaches_zero_at_sparse_gap_endpoints() -> Result<()> {
        // The support includes both endpoints. Gaps must start and end
        // strictly outside every translated kernel, even on the longer side.
        let kernel: Kernel = Kernel::function(|_| Ok(0.2)).support((-1., 4.)).into();
        let samples = [0., 1000.];
        let grid = resolved_grid(
            std::iter::once((samples.as_slice(), 0.01)),
            -50.,
            1050.,
            &kernel,
            128,
        )?;
        let gap = grid
            .windows(2)
            .find(|x| x[0] < 500. && x[1] > 500.)
            .unwrap();
        assert!(gap[0] > 0.04 && gap[1] < 1000. - 0.01);
        Ok(())
    }

    #[test]
    fn large_offset_duplicate_samples_keep_one_grid_node() -> Result<()> {
        let base = 1e12_f64;
        let samples = [base, base];
        let domain = (base - 100., base + 100.);
        let grid = resolved_grid(
            std::iter::once((samples.as_slice(), 0.01)),
            domain.0,
            domain.1,
            &Kernel::Triangular,
            64,
        )?;
        assert!(strictly_increasing(&grid));
        assert_eq!((grid[0], *grid.last().unwrap()), domain);
        assert_eq!(
            grid.iter()
                .filter(|point| numeric_eq(**point, base))
                .count(),
            1
        );
        Ok(())
    }

    #[test]
    fn scaled_difference_ratio_keeps_representable_differences_and_scales_overflow() {
        let base = 1e16;
        let ratio = scaled_difference_ratio(base + 2., base, 1e-3);
        assert!((ratio - 2000.).abs() < 1e-9, "{ratio}");
        let subnormal_ratio =
            scaled_difference_ratio(f64::from_bits(3), f64::from_bits(2), f64::from_bits(5));
        assert!((subnormal_ratio - 0.2).abs() < 1e-12, "{subnormal_ratio}");
        let overflow = scaled_difference_ratio(f64::MAX, -f64::MAX, f64::MAX);
        assert!((overflow - 2.).abs() < 1e-12, "{overflow}");
    }

    #[test]
    fn separated_peaks_exceeding_the_node_limit_return_an_error() {
        let samples: Vec<f64> = (0..400).map(|index| f64::from(index) * 10.).collect();
        let error = resolved_grid(
            std::iter::once((samples.as_slice(), 1.)),
            0.,
            4000.,
            &Kernel::Triangular,
            64,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("cannot resolve bandwidth"),
            "{error}"
        );
    }
}
