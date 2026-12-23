//! Display-only distribution primitives.
//!
//! KDE primitives support violin and standalone density plots. Type-7 sample
//! quantiles support box, violin, and Q-Q reference geometry; standard-normal
//! quantiles provide deterministic Q-Q theoretical positions.

/// Kernel density estimate using a Gaussian kernel and
/// Scott's rule bandwidth.
///
/// `kde(samples, grid_points)` evaluates the KDE at each
/// point in `grid_points` and returns the density values
/// (one per grid point). The bandwidth is computed from
/// `samples` via Scott's rule (`h = n^(-1/5) * std(samples)`);
/// all grid points share the same bandwidth. A singleton or a constant
/// sample has no positive Scott bandwidth and uses `1e-6` in sample units.
///
/// # Errors
///
/// Returns `Error::Data` if samples, grid points, or the derived
/// bandwidth cannot produce finite density values.
///
/// # Examples
///
/// ```
/// use lichtung_plot::stats::distribution::kde;
///
/// let samples = vec![0.0, 1.0, 2.0, 3.0, 4.0];
/// let grid = vec![0.0, 1.0, 2.0, 3.0, 4.0];
/// let densities = kde(&samples, &grid).unwrap();
/// // The density is highest at the center (2.0) and
/// // falls off symmetrically.
/// assert!(densities[2] > densities[0]);
/// assert!(densities[2] > densities[4]);
/// ```
pub fn kde(samples: &[f64], grid_points: &[f64]) -> Result<Vec<f64>, crate::Error> {
    kde_with_operation(
        samples,
        grid_points,
        &crate::operation::OperationOptions::default(),
    )
}

/// Evaluate the same KDE with per-call cancellation.
pub fn kde_with_operation(
    samples: &[f64],
    grid_points: &[f64],
    options: &crate::operation::OperationOptions,
) -> Result<Vec<f64>, crate::Error> {
    crate::operation::run(options, || {
        crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
        let densities = kde_in_operation(samples, grid_points)?;
        crate::operation::checkpoint()?;
        Ok(densities)
    })
}

pub(crate) fn kde_in_operation(
    samples: &[f64],
    grid_points: &[f64],
) -> Result<Vec<f64>, crate::Error> {
    Ok(kde_with_bandwidth(samples, grid_points)?.0)
}

/// Retain the exact bandwidth used by the same evaluation pass.
pub(crate) fn kde_with_bandwidth(
    samples: &[f64],
    grid_points: &[f64],
) -> Result<(Vec<f64>, f64), crate::Error> {
    let bandwidth = kde_bandwidth(samples)?;
    Ok((gaussian_kde(samples, grid_points, bandwidth)?, bandwidth))
}

#[cfg(test)]
thread_local! {
    pub(crate) static KDE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Evaluate a Gaussian KDE with an already validated bandwidth.
pub(crate) fn gaussian_kde(
    samples: &[f64],
    grid_points: &[f64],
    bandwidth: f64,
) -> Result<Vec<f64>, crate::Error> {
    use crate::Error;
    #[cfg(test)]
    KDE_CALLS.with(|count| count.set(count.get() + 1));
    if samples.is_empty() || !bandwidth.is_finite() || bandwidth <= 0.0 {
        return Err(Error::Data(
            "kde: samples and a positive finite bandwidth are required".into(),
        ));
    }

    for chunk in samples.chunks(1024).chain(grid_points.chunks(1024)) {
        crate::operation::checkpoint()?;
        if chunk.iter().any(|value| !value.is_finite()) {
            return Err(Error::Data(
                "kde: samples and grid points must be finite".into(),
            ));
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let n = samples.len() as f64;
    let normal_factor = (2.0 * std::f64::consts::PI).sqrt();
    let mut densities = Vec::new();
    crate::data::source::reserve_source(&mut densities, grid_points.len())?;
    for &x in grid_points {
        let mut sum = 0.0;
        for chunk in samples.chunks(1024) {
            crate::operation::checkpoint()?;
            for &s in chunk {
                let difference = x - s;
                let z = if difference.is_finite() {
                    difference / bandwidth
                } else {
                    x / bandwidth - s / bandwidth
                };
                sum += (-0.5 * z * z).exp();
            }
        }
        let density = ((sum / n) / normal_factor) / bandwidth;
        if !density.is_finite() {
            return Err(Error::Data("kde: computed a non-finite density".into()));
        }
        densities.push(density);
    }
    Ok(densities)
}

fn kernel_shape(kernel: crate::stats::Kernel, z: f64) -> f64 {
    let distance = z.abs();
    match kernel {
        crate::stats::Kernel::Gaussian => {
            (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt()
        }
        crate::stats::Kernel::Epanechnikov => {
            if distance < 1.0 {
                0.75 * (1.0 - z * z)
            } else {
                0.0
            }
        }
        crate::stats::Kernel::Triangular => {
            if distance < 1.0 {
                1.0 - distance
            } else {
                0.0
            }
        }
        crate::stats::Kernel::Uniform => {
            if distance <= 1.0 {
                0.5
            } else {
                0.0
            }
        }
    }
}

/// Evaluate the selected built-in one-dimensional kernel at every grid point.
pub(crate) fn density_kde(
    samples: &[f64],
    grid_points: &[f64],
    bandwidth: f64,
    kernel: crate::stats::Kernel,
) -> Result<Vec<f64>, crate::Error> {
    use crate::Error;
    if kernel == crate::stats::Kernel::Gaussian {
        return gaussian_kde(samples, grid_points, bandwidth);
    }
    #[cfg(test)]
    KDE_CALLS.with(|count| count.set(count.get() + 1));
    if samples.is_empty() || !bandwidth.is_finite() || bandwidth <= 0.0 {
        return Err(Error::Data(
            "kde: samples and a positive finite bandwidth are required".into(),
        ));
    }
    for chunk in samples.chunks(1024).chain(grid_points.chunks(1024)) {
        crate::operation::checkpoint()?;
        if chunk.iter().any(|value| !value.is_finite()) {
            return Err(Error::Data(
                "kde: samples and grid points must be finite".into(),
            ));
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let n = samples.len() as f64;
    let mut densities = Vec::new();
    crate::data::source::reserve_source(&mut densities, grid_points.len())?;
    for &x in grid_points {
        let mut sum = 0.0;
        for chunk in samples.chunks(1024) {
            crate::operation::checkpoint()?;
            for &s in chunk {
                let difference = x - s;
                let z = if difference.is_finite() {
                    difference / bandwidth
                } else {
                    x / bandwidth - s / bandwidth
                };
                sum += kernel_shape(kernel, z);
            }
        }
        let density = (sum / n) / bandwidth;
        if !density.is_finite() || density < 0.0 {
            return Err(Error::Data(
                "kde: computed a non-finite or negative density".into(),
            ));
        }
        densities.push(density);
    }
    Ok(densities)
}

/// The actual zero-valued endpoints of a closed painted density profile.
pub(crate) fn closed_density(
    values: &[f64],
) -> impl DoubleEndedIterator<Item = f64> + ExactSizeIterator + '_ {
    values.iter().enumerate().map(|(index, &density)| {
        if index == 0 || index == values.len() - 1 {
            0.
        } else {
            density
        }
    })
}

/// Strict, scale-robust Scott bandwidth for standalone density plots.
pub(crate) fn strict_scott_bandwidth(samples: &[f64]) -> Result<f64, crate::Error> {
    strict_rule_bandwidth(samples, "Scott", |n| n.powf(-0.2))
}

/// Strict, scale-robust Silverman bandwidth for standalone density plots.
pub(crate) fn strict_silverman_bandwidth(samples: &[f64]) -> Result<f64, crate::Error> {
    strict_rule_bandwidth(samples, "Silverman", |n| (3.0 * n / 4.0).powf(-0.2))
}

#[allow(clippy::cast_precision_loss)]
fn strict_rule_bandwidth(
    samples: &[f64],
    rule: &str,
    factor: impl Fn(f64) -> f64,
) -> Result<f64, crate::Error> {
    use crate::Error;
    if samples.len() < 2 {
        return Err(Error::Data(
            format!("requires at least 2 observations for {rule} bandwidth").into(),
        ));
    }
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    for chunk in samples.chunks(1024) {
        crate::operation::checkpoint()?;
        for &value in chunk {
            if !value.is_finite() {
                return Err(Error::Data("kde: samples must be finite".into()));
            }
            minimum = minimum.min(value);
            maximum = maximum.max(value);
        }
    }
    if minimum >= maximum {
        return Err(Error::Data(
            format!("has constant values; {rule} bandwidth requires nonzero scale").into(),
        ));
    }
    // Center before scaling: adjacent finite observations at a large offset
    // must not lose their variance when divided by the offset itself.
    let center = minimum.midpoint(maximum);
    let scale = (maximum - center).max(center - minimum);
    let mut mean = 0.0;
    let mut sum_squared_deviations = 0.0;
    for (index, value) in samples.iter().copied().enumerate() {
        if index.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        let normalized = (value - center) / scale;
        let count = (index + 1) as f64;
        let delta = normalized - mean;
        mean += delta / count;
        sum_squared_deviations += delta * (normalized - mean);
    }
    let variance = sum_squared_deviations / (samples.len() - 1) as f64;
    let bandwidth = variance.sqrt() * factor(samples.len() as f64) * scale;
    if !bandwidth.is_finite() || bandwidth <= 0.0 {
        return Err(Error::Data(
            format!("has nonzero scale but {rule} bandwidth is not representable").into(),
        ));
    }
    Ok(bandwidth)
}

/// Public KDE and individual violin/raincloud groups admit zero spread.
/// The fallback applies only when all finite observations coincide.
pub(crate) fn kde_bandwidth(samples: &[f64]) -> Result<f64, crate::Error> {
    scott_bandwidth(samples, false)
}

#[allow(clippy::cast_precision_loss)]
fn scott_bandwidth(samples: &[f64], reject_degenerate: bool) -> Result<f64, crate::Error> {
    use crate::Error;
    if samples.is_empty() || (reject_degenerate && samples.len() < 2) {
        return Err(Error::Data(
            if reject_degenerate {
                "requires at least 2 observations for Scott bandwidth"
            } else {
                "kde: samples is empty; bandwidth is undefined"
            }
            .into(),
        ));
    }
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    for chunk in samples.chunks(1024) {
        crate::operation::checkpoint()?;
        for &value in chunk {
            if !value.is_finite() {
                return Err(Error::Data("kde: samples must be finite".into()));
            }
            minimum = minimum.min(value);
            maximum = maximum.max(value);
        }
    }
    if minimum >= maximum {
        return if reject_degenerate {
            Err(Error::Data(
                "has constant values; Scott bandwidth requires nonzero scale".into(),
            ))
        } else {
            Ok(1e-6)
        };
    }
    // Center before scaling: adjacent finite observations at a large offset
    // must not lose their variance when divided by the offset itself.
    let center = minimum.midpoint(maximum);
    let scale = (maximum - center).max(center - minimum);
    let mut mean = 0.0;
    let mut sum_squared_deviations = 0.0;
    for (index, value) in samples.iter().copied().enumerate() {
        if index.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        let normalized = (value - center) / scale;
        let count = (index + 1) as f64;
        let delta = normalized - mean;
        mean += delta / count;
        sum_squared_deviations += delta * (normalized - mean);
    }
    let variance = sum_squared_deviations / (samples.len() - 1) as f64;
    let bandwidth = variance.sqrt() * (samples.len() as f64).powf(-0.2) * scale;
    if !bandwidth.is_finite() || bandwidth <= 0.0 {
        return Err(Error::Data(
            "has nonzero scale but Scott bandwidth is not representable".into(),
        ));
    }
    Ok(bandwidth)
}

/// Union KDE support for one or more sample groups.
pub(crate) fn kde_support_range<'a>(
    groups: impl IntoIterator<Item = &'a [f64]>,
    cut: f64,
) -> Result<Option<(f64, f64)>, crate::Error> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for samples in groups {
        if samples.is_empty() {
            continue;
        }
        let bandwidth = kde_bandwidth(samples)?;
        let mut group_lo = f64::INFINITY;
        let mut group_hi = f64::NEG_INFINITY;
        for chunk in samples.chunks(1024) {
            crate::operation::checkpoint()?;
            for &value in chunk {
                group_lo = group_lo.min(value);
                group_hi = group_hi.max(value);
            }
        }
        lo = lo.min(group_lo - cut * bandwidth);
        hi = hi.max(group_hi + cut * bandwidth);
    }
    if !(lo.is_finite() && hi.is_finite()) {
        return Ok(None);
    }
    // A positive span can be arbitrarily small in the chosen sample unit.
    Ok(Some(if lo >= hi {
        (lo - 1.0, hi + 1.0)
    } else {
        (lo, hi)
    }))
}

/// Actual distinct binary64 nodes of the nominal uniform grid. Exact affine
/// rounding neither overflows between finite endpoints nor repeats a rounded
/// coordinate that the supplying geometry would reject.
pub(crate) fn representable_grid(
    range: (f64, f64),
    count: usize,
) -> Result<Vec<f64>, crate::Error> {
    if count < 2 || !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
        return Err(crate::Error::Data(
            "KDE requires a finite increasing support".into(),
        ));
    }
    let mut grid = Vec::new();
    crate::data::source::reserve_source(&mut grid, count)?;
    for index in 0..count - 1 {
        if index.is_multiple_of(64) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        let point = crate::numeric::binary::affine(range.0, range.1, index, count - 1)?;
        if point < range.1 && grid.last().is_none_or(|previous| *previous < point) {
            grid.push(point);
        }
    }
    crate::operation::check()?;
    grid.push(range.1);
    Ok(grid)
}

pub(crate) fn tukey_fences(q1: f64, q3: f64) -> Result<(f64, f64), crate::Error> {
    let iqr = q3 - q1;
    let lower = q1 - 1.5 * iqr;
    let upper = q3 + 1.5 * iqr;
    if !lower.is_finite() || !upper.is_finite() {
        return Err(crate::Error::Data(
            "Tukey fences exceed finite binary64 representation".into(),
        ));
    }
    Ok((lower, upper))
}

/// Quantile (q-th percentile) of `samples`.
///
/// Returns the value below which `q * 100%` of the
/// `samples` lie, using linear interpolation between
/// order statistics (the "Type 7" quantile method in
/// Hyndman & Fan, the same convention as R's default
/// `quantile(type=7)` and NumPy's default
/// `numpy.quantile(method='linear')`).
///
/// `q` must be in `[0.0, 1.0]`.
///
/// # Errors
///
/// Returns `Error::Data` if `samples` is empty, `q` is non-finite or
/// outside `[0, 1]`, or any sample is non-finite.
///
/// # Examples
///
/// ```
/// use lichtung_plot::stats::distribution::quantile;
///
/// let samples = vec![1.0, 2.0, 3.0, 4.0, 5.0];
/// assert!((quantile(&samples, 0.5).unwrap() - 3.0).abs() < 1e-9);
/// assert!((quantile(&samples, 0.0).unwrap() - 1.0).abs() < 1e-9);
/// assert!((quantile(&samples, 1.0).unwrap() - 5.0).abs() < 1e-9);
/// ```
pub fn quantile(samples: &[f64], q: f64) -> Result<f64, crate::Error> {
    quantile_with_operation(samples, q, &crate::operation::OperationOptions::default())
}

/// Compute the Type-7 quantile using this call's operation options.
pub fn quantile_with_operation(
    samples: &[f64],
    q: f64,
    options: &crate::operation::OperationOptions,
) -> Result<f64, crate::Error> {
    crate::operation::run(options, || {
        crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
        let result = quantile_in_operation(samples, q)?;
        crate::operation::checkpoint()?;
        Ok(result)
    })
}

fn quantile_in_operation(samples: &[f64], q: f64) -> Result<f64, crate::Error> {
    use crate::Error;
    if samples.is_empty() {
        return Err(Error::Data("quantile: samples is empty".into()));
    }
    if !q.is_finite() || !(0.0..=1.0).contains(&q) {
        return Err(Error::Data(
            format!("quantile: q must be finite and in [0, 1], got {q}").into(),
        ));
    }
    for (chunk_index, chunk) in samples.chunks(1024).enumerate() {
        crate::operation::checkpoint()?;
        if let Some((index, value)) = chunk
            .iter()
            .copied()
            .enumerate()
            .find(|(_, value)| !value.is_finite())
        {
            let index = chunk_index * 1024 + index;
            return Err(Error::Data(
                format!("quantile: sample at index {index} must be finite, got {value}").into(),
            ));
        }
    }
    let mut sorted = Vec::new();
    crate::data::source::reserve_source(&mut sorted, samples.len())?;
    sorted.extend_from_slice(samples);
    crate::data::source::sort_numeric_source(&mut sorted)?;
    Ok(sorted_quantile(&sorted, q))
}

/// Type-7 interpolation for a nonempty sorted finite sample and a validated q.
pub(crate) fn sorted_quantile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 1 || q == 0.0 {
        return sorted[0];
    }
    if q.to_bits() == 1.0_f64.to_bits() {
        return sorted[n - 1];
    }
    // Type 7 quantile: h = (n - 1) * q; index = floor(h);
    // fraction = h - index; result = sorted[index] +
    // fraction * (sorted[index + 1] - sorted[index]).
    // Casts are intentional: n is small (≤ thousands)
    // and fits in f64 without loss; h is non-negative
    // and < n - 1 (because q < 1), so the index cast
    // is in range.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let h = (n - 1) as f64 * q;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = h.floor() as usize;
    #[allow(clippy::cast_precision_loss)]
    let fraction = h - index as f64;
    if index >= n - 1 {
        return sorted[n - 1];
    }
    if fraction == 0.0 {
        return sorted[index];
    }
    let lower = sorted[index];
    let upper = sorted[index + 1];
    let difference = upper - lower;
    if difference.is_finite() {
        lower + fraction * difference
    } else {
        // Center/half-span form is algebraically equivalent when the direct
        // difference overflows for finite opposite-sign endpoints.
        let midpoint = f64::midpoint(lower, upper);
        let half_span = upper / 2.0 - lower / 2.0;
        midpoint + (2.0 * fraction - 1.0) * half_span
    }
}

/// Inverse CDF of the standard normal distribution.
///
/// Uses Peter J. Acklam's rational approximation and is intended for
/// deterministic display statistics such as normal Q-Q plots. The tested
/// absolute error is below `1e-7` across central and representable lower-tail
/// probabilities; this API does not claim full-f64 inverse-CDF accuracy.
///
/// # Errors
///
/// Returns `Error::Data` unless `probability` is finite and strictly
/// between zero and one.
pub fn standard_normal_quantile(probability: f64) -> Result<f64, crate::Error> {
    use crate::Error;
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    const LOWER: f64 = 0.024_25;
    const UPPER: f64 = 1.0 - LOWER;

    if !probability.is_finite() || probability <= 0.0 || probability >= 1.0 {
        return Err(Error::Data(
            format!(
            "standard normal quantile: probability must be finite and in (0, 1), got {probability}"
        )
            .into(),
        ));
    }

    let quantile = if probability < LOWER {
        let q = (-2.0 * probability.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if probability <= UPPER {
        let q = probability - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - probability).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    if quantile.is_finite() {
        Ok(quantile)
    } else {
        Err(Error::Data(
            "standard normal quantile: approximation produced a non-finite value".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- kde ----

    #[test]
    fn kde_integrates_to_approximately_one() {
        // The KDE integrates to 1 over the real line
        // (it's a probability density). With Scott's
        // rule bandwidth and a fine grid, the
        // trapezoidal sum should be ≈ 1.
        let samples: Vec<f64> = (0..100).map(f64::from).map(|i| i / 10.0).collect();
        let grid: Vec<f64> = (-50..=150).map(f64::from).map(|i| i / 10.0).collect();
        let d = kde(&samples, &grid).unwrap();
        let dx = grid[1] - grid[0];
        let integral: f64 = d.iter().sum::<f64>() * dx;
        // Looser tolerance because the trapezoidal
        // rule is approximate and Scott's bandwidth
        // is itself approximate.
        assert!(
            (integral - 1.0).abs() < 0.1,
            "KDE integral should be ≈ 1.0, got {integral}"
        );
    }

    #[test]
    fn kde_and_support_follow_the_scale_of_nonconstant_samples() {
        let grid = [-1., 0., 1., 2., 3.];
        let reference = kde(&[0., 1., 2.], &grid).unwrap();
        let h = 3_f64.powf(-0.2);
        for scale in [1e-9, 1e-18] {
            let samples = [0., scale, 2. * scale];
            let scaled = kde(&samples, &grid.map(|x| x * scale)).unwrap();
            for (value, expected) in scaled.iter().zip(&reference) {
                assert!((value * scale - expected).abs() < 1e-14);
            }
            let (lo, hi) = kde_support_range([samples.as_slice()], 2.)
                .unwrap()
                .unwrap();
            assert!((lo / scale + 2. * h).abs() < 1e-14);
            assert!((hi / scale - (2. + 2. * h)).abs() < 1e-14);
        }
    }

    #[test]
    fn only_singletons_and_constant_samples_use_the_display_fallback() {
        for samples in [&[1.][..], &[2., 2.], &[-0., 0.]] {
            assert_eq!(
                kde_bandwidth(samples).unwrap().to_bits(),
                1e-6_f64.to_bits()
            );
            assert!(strict_scott_bandwidth(samples).is_err());
        }
        assert!(kde_bandwidth(&[]).is_err());
        assert!(kde_bandwidth(&[f64::NAN]).is_err());
        // The nonzero spread is real, but its Scott bandwidth rounds to zero.
        assert!(kde_bandwidth(&[0., 0., f64::from_bits(1)]).is_err());
    }

    #[test]
    fn scott_bandwidth_and_kernel_preserve_large_finite_scales() {
        let bandwidth = strict_scott_bandwidth(&[1e16, 1e16 + 2.0]).unwrap();
        let expected = 2_f64.powf(-0.2) * 2_f64.sqrt();
        assert!((bandwidth - expected).abs() < 1e-14);
        let samples = [-1e308, 1e308];
        let grid = [-1e308, 0.0, 1e308];
        let densities = kde(&samples, &grid).unwrap();
        assert!(densities
            .iter()
            .all(|value| value.is_finite() && *value > 0.0));
        assert_eq!(densities[0].to_bits(), densities[2].to_bits());
    }

    #[test]
    fn silverman_bandwidth_uses_the_stated_factor_and_strict_scale() {
        let samples = [0., 1., 2.];
        let scott = strict_scott_bandwidth(&samples).unwrap();
        let silverman = strict_silverman_bandwidth(&samples).unwrap();
        assert!((scott - 3_f64.powf(-0.2)).abs() < 1e-14);
        assert!((silverman - (3.0 * 3.0 / 4.0_f64).powf(-0.2)).abs() < 1e-14);
        let large = strict_silverman_bandwidth(&[1e16, 1e16 + 2.0]).unwrap();
        let expected = (3.0 * 2.0 / 4.0_f64).powf(-0.2) * 2_f64.sqrt();
        assert!((large - expected).abs() < 1e-14);
        for degenerate in [&[1.][..], &[2., 2.], &[]] {
            assert!(strict_silverman_bandwidth(degenerate).is_err());
        }
    }

    #[test]
    fn built_in_kernels_match_normalized_shapes_and_integrate() {
        use crate::stats::Kernel;
        let grid = [-2., -1., 0., 1., 2., 3.];
        let triangular = density_kde(&[0.], &grid, 2., Kernel::Triangular).unwrap();
        for (actual, expected) in triangular.iter().zip([0., 0.25, 0.5, 0.25, 0., 0.]) {
            assert!((actual - expected).abs() < 1e-14, "{actual} != {expected}");
        }
        let epanechnikov = density_kde(&[0.], &grid, 2., Kernel::Epanechnikov).unwrap();
        for (actual, expected) in epanechnikov
            .iter()
            .zip([0., 0.28125, 0.375, 0.28125, 0., 0.])
        {
            assert!((actual - expected).abs() < 1e-14, "{actual} != {expected}");
        }
        let uniform = density_kde(&[0.], &grid, 2., Kernel::Uniform).unwrap();
        for (actual, expected) in uniform.iter().zip([0.25, 0.25, 0.25, 0.25, 0.25, 0.]) {
            assert!((actual - expected).abs() < 1e-14, "{actual} != {expected}");
        }
        let gaussian = density_kde(&[0.], &[0.], 2., Kernel::Gaussian).unwrap();
        let expected = 1.0 / (2.0 * (2.0 * std::f64::consts::PI).sqrt());
        assert!((gaussian[0] - expected).abs() < 1e-14);

        let fine: Vec<f64> = (-1000..=1000).map(|i| f64::from(i) / 1000.0).collect();
        for kernel in [Kernel::Epanechnikov, Kernel::Triangular, Kernel::Uniform] {
            let values = density_kde(&[0.], &fine, 1., kernel).unwrap();
            let integral: f64 = values
                .windows(2)
                .zip(fine.windows(2))
                .map(|(y, x)| (x[1] - x[0]) * (y[0] + y[1]) / 2.0)
                .sum();
            assert!((integral - 1.0).abs() < 1e-6, "{kernel:?}: {integral}");
        }
    }

    #[test]
    fn compact_kernels_preserve_scale_and_observe_cancellation() {
        use crate::stats::Kernel;
        let grid = [0., 1., 2.];
        let reference = density_kde(&[0., 2.], &grid, 2., Kernel::Triangular).unwrap();
        let scaled = density_kde(&[0., 2e-9], &[0., 1e-9, 2e-9], 2e-9, Kernel::Triangular).unwrap();
        for (actual, expected) in scaled.iter().zip(&reference) {
            assert!((actual * 1e-9 - expected).abs() < 1e-14);
        }
        let offset = 1e12;
        let shifted = density_kde(
            &[offset, offset + 2.],
            &[offset, offset + 1., offset + 2.],
            2.,
            Kernel::Triangular,
        )
        .unwrap();
        for (actual, expected) in shifted.iter().zip(&reference) {
            assert!((actual - expected).abs() < 1e-12);
        }
        assert!(density_kde(&[0.], &[0.], 0., Kernel::Triangular).is_err());
        let token = crate::operation::CancelToken::new();
        token.cancel();
        let options = crate::operation::OperationOptions::default().cancellation(token);
        let cancelled = crate::operation::run(&options, || {
            density_kde(&[0., 1.], &[0., 1.], 1., Kernel::Triangular)
        });
        assert!(matches!(cancelled, Err(crate::Error::Cancelled)));
    }

    // ---- quantile ----

    fn quartiles(samples: &[f64]) -> [f64; 3] {
        [
            quantile(samples, 0.25).unwrap(),
            quantile(samples, 0.5).unwrap(),
            quantile(samples, 0.75).unwrap(),
        ]
    }

    fn bits<const N: usize>(values: [f64; N]) -> [u64; N] {
        values.map(f64::to_bits)
    }

    #[test]
    fn quantile_type_7_quartiles_are_exact_for_two_samples() {
        assert_eq!(bits(quartiles(&[0.0, 4.0])), bits([1.0, 2.0, 3.0]));
    }

    #[test]
    fn quantile_type_7_interpolates_opposite_extreme_finite_values_without_overflow() {
        let samples = [-f64::MAX, f64::MAX];

        assert_eq!(
            bits([
                quantile(&samples, 0.25).unwrap(),
                quantile(&samples, 0.5).unwrap(),
                quantile(&samples, 0.75).unwrap(),
            ]),
            bits([-f64::MAX / 2.0, 0.0, f64::MAX / 2.0])
        );
    }

    #[test]
    fn quantile_rejects_each_non_finite_sample_exactly() {
        for value in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
            let error = quantile(&[1.0, value, 3.0], 0.5).unwrap_err();

            assert_eq!(
                error.to_string(),
                format!("data error: quantile: sample at index 1 must be finite, got {value}")
            );
        }
    }

    #[test]
    fn standard_normal_quantile_matches_central_tail_and_subnormal_references() {
        let references = [
            (0.1, -1.281_551_565_544_600_4),
            (0.9, 1.281_551_565_544_600_4),
            (1e-10, -6.361_340_902_404_056),
            (1e-50, -14.933_337_534_788_487),
            (f64::MIN_POSITIVE, -37.519_379_347_144_5),
            (f64::from_bits(1), -38.467_405_617_144_344),
        ];

        for (probability, expected) in references {
            let actual = standard_normal_quantile(probability).unwrap();
            assert!(
                (actual - expected).abs() < 1e-7,
                "p={probability}: {actual}"
            );
        }
    }
}
