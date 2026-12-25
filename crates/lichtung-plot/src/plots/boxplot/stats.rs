//! Sample quartile, whisker, notch, mean, and outlier classification algorithms
//! for sampled boxplots (DF16 §27g, §27ce).

use crate::data::RawKey;
use crate::spec::{BoxNotch, BoxWhiskers, QuartileMethod};
use crate::stats::distribution::sorted_quantile;
use crate::{Error, Result};

/// Complete computed sample statistics for one boxplot group in authored units.
#[derive(Debug, PartialEq)]
pub(crate) struct BoxStatistics {
    pub(crate) q1: f64,
    pub(crate) median: f64,
    pub(crate) q3: f64,
    pub(crate) lo_whisker: f64,
    pub(crate) hi_whisker: f64,
    pub(crate) mean: f64,
    pub(crate) notch: Option<(f64, f64)>,
    pub(crate) fences: Option<(f64, f64)>,
    pub(crate) auto_ranged: bool,
}

/// Plotly.js `Lib.interp` linear quantile: zero-based rank `n * p - 0.5`, clamped to `[0, n - 1]`.
pub(crate) fn plotly_interp(sorted: &[f64], p: f64) -> f64 {
    let n = sorted.len();
    debug_assert!(n > 0);
    if n == 1 {
        return sorted[0];
    }
    #[allow(clippy::cast_precision_loss)]
    let rank = (n as f64) * p - 0.5;
    if rank <= 0.0 {
        return sorted[0];
    }
    #[allow(clippy::cast_precision_loss)]
    let last = (n - 1) as f64;
    if rank >= last {
        return sorted[n - 1];
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let lo = rank.floor() as usize;
    #[allow(clippy::cast_precision_loss)]
    let frac = rank - (lo as f64);
    if frac == 0.0 {
        return sorted[lo];
    }
    crate::numeric::binary::lerp(sorted[lo], sorted[lo + 1], frac)
}

/// Exact median of a nonempty sorted slice.
fn slice_median(sorted: &[f64]) -> f64 {
    let m = sorted.len();
    debug_assert!(m > 0);
    if m % 2 == 1 {
        sorted[m / 2]
    } else {
        crate::numeric::binary::lerp(sorted[m / 2 - 1], sorted[m / 2], 0.5)
    }
}

/// Compute `(Q1, median, Q3)` of a nonempty sorted finite sample using `method`.
pub(crate) fn quartiles(sorted: &[f64], method: QuartileMethod) -> (f64, f64, f64) {
    let n = sorted.len();
    debug_assert!(n > 0);
    if n == 1 {
        return (sorted[0], sorted[0], sorted[0]);
    }
    match method {
        QuartileMethod::Linear => (
            sorted_quantile(sorted, 0.25),
            sorted_quantile(sorted, 0.5),
            sorted_quantile(sorted, 0.75),
        ),
        QuartileMethod::PlotlyLinear => (
            plotly_interp(sorted, 0.25),
            plotly_interp(sorted, 0.5),
            plotly_interp(sorted, 0.75),
        ),
        QuartileMethod::Inclusive => {
            if n % 2 == 1 {
                let mid = n / 2;
                (
                    slice_median(&sorted[..=mid]),
                    sorted[mid],
                    slice_median(&sorted[mid..]),
                )
            } else {
                // Plotly v4.1.1 uses full-sample Lib.interp for even n.
                (
                    plotly_interp(sorted, 0.25),
                    plotly_interp(sorted, 0.5),
                    plotly_interp(sorted, 0.75),
                )
            }
        }
        QuartileMethod::Exclusive => {
            if n % 2 == 1 {
                let mid = n / 2;
                (
                    slice_median(&sorted[..mid]),
                    sorted[mid],
                    slice_median(&sorted[mid + 1..]),
                )
            } else {
                // Plotly v4.1.1 uses full-sample Lib.interp for even n.
                (
                    plotly_interp(sorted, 0.25),
                    plotly_interp(sorted, 0.5),
                    plotly_interp(sorted, 0.75),
                )
            }
        }
    }
}

fn quantile_for_method(sorted: &[f64], p: f64, method: QuartileMethod) -> f64 {
    match method {
        QuartileMethod::Linear => sorted_quantile(sorted, p),
        QuartileMethod::PlotlyLinear | QuartileMethod::Inclusive | QuartileMethod::Exclusive => {
            plotly_interp(sorted, p)
        }
    }
}

/// Overflow-safe arithmetic mean of a nonempty sorted finite sample.
fn sorted_mean(sorted: &[f64]) -> Result<f64> {
    let n = sorted.len();
    let center = sorted[0].midpoint(sorted[n - 1]);
    let mut sum = 0.0;
    for (idx, &v) in sorted.iter().enumerate() {
        if idx % 1024 == 0 {
            crate::operation::checkpoint()?;
        }
        sum += v - center;
    }
    #[allow(clippy::cast_precision_loss)]
    let mean = center + sum / (n as f64);
    if !mean.is_finite() {
        return Err(Error::Data(
            "boxplot: group mean exceeds finite binary64 representation".into(),
        ));
    }
    Ok(mean)
}

fn scaled_fences(q1: f64, q3: f64, factor: f64) -> Result<(f64, f64)> {
    let iqr = q3 - q1;
    let delta = factor * iqr;
    let lo = q1 - delta;
    let hi = q3 + delta;
    if !lo.is_finite() || !hi.is_finite() {
        return Err(Error::Data(
            "boxplot: whisker fences exceed finite binary64 representation".into(),
        ));
    }
    Ok((lo, hi))
}

/// Deterministic SplitMix64 PRNG for bootstrap median notches.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn index(&mut self, len: usize) -> usize {
        let bound = len as u64;
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                #[allow(clippy::cast_possible_truncation)]
                return (value % bound) as usize;
            }
        }
    }
}

fn derive_group_seed(seed: u64, keys: &[RawKey]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(&mut hash, b"lichtung-boxplot-notch");
    mix(&mut hash, &seed.to_le_bytes());
    for key in keys {
        let repr = format!("{key:?}");
        mix(&mut hash, &(repr.len() as u64).to_le_bytes());
        mix(&mut hash, repr.as_bytes());
    }
    hash
}

fn compute_notch(
    sorted: &[f64],
    q1: f64,
    median: f64,
    q3: f64,
    notch: BoxNotch,
    group_keys: &[RawKey],
) -> Result<Option<(f64, f64)>> {
    match notch {
        BoxNotch::None => Ok(None),
        BoxNotch::Supplied => Err(Error::Data(
            "boxplot: BoxNotch::Supplied requires a supplied BoxSummary with notches".into(),
        )),
        BoxNotch::Asymptotic => {
            #[allow(clippy::cast_precision_loss)]
            let half = 1.57 * (q3 - q1) / (sorted.len() as f64).sqrt();
            let lo = median - half;
            let hi = median + half;
            if !lo.is_finite() || !hi.is_finite() {
                return Err(Error::Data(
                    "boxplot: asymptotic notch bounds exceed finite binary64 representation".into(),
                ));
            }
            Ok(Some((lo, hi)))
        }
        BoxNotch::Bootstrap { resamples, seed } => {
            if resamples == 0 {
                return Err(Error::Data(
                    "boxplot notch: bootstrap resamples must be positive".into(),
                ));
            }
            let n = sorted.len();
            let mut rng = SplitMix64::new(derive_group_seed(seed, group_keys));
            let mut draw = Vec::new();
            crate::data::source::reserve_source(&mut draw, n)?;
            let mut medians = Vec::new();
            crate::data::source::reserve_source(&mut medians, resamples)?;
            for iter in 0..resamples {
                if iter % 64 == 0 {
                    crate::operation::checkpoint()?;
                }
                draw.clear();
                for _ in 0..n {
                    draw.push(sorted[rng.index(n)]);
                }
                draw.sort_by(f64::total_cmp);
                medians.push(slice_median(&draw));
            }
            crate::data::source::sort_numeric_source(&mut medians)?;
            let lo = sorted_quantile(&medians, 0.025);
            let hi = sorted_quantile(&medians, 0.975);
            if !lo.is_finite() || !hi.is_finite() {
                return Err(Error::Data(
                    "boxplot: bootstrap notch bounds exceed finite binary64 representation".into(),
                ));
            }
            Ok(Some((lo, hi)))
        }
    }
}

/// Compute all boxplot summary statistics for one sample group.
pub(crate) fn compute_box_stats(
    values: &mut [f64],
    method: QuartileMethod,
    whiskers: BoxWhiskers,
    auto_range: bool,
    notch: BoxNotch,
    group_keys: &[RawKey],
) -> Result<BoxStatistics> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return Err(Error::Data(
            "boxplot: samples must be finite and nonempty".into(),
        ));
    }
    crate::data::source::sort_numeric_source(values)?;
    let (q1, median, q3) = quartiles(values, method);
    let iqr = q3 - q1;
    let mean = sorted_mean(values)?;

    let (lo_whisker, hi_whisker, fences, auto_ranged) = match whiskers {
        BoxWhiskers::Iqr(factor) => {
            let (lo_fence, hi_fence) = scaled_fences(q1, q3, factor)?;
            if auto_range && iqr == 0.0 {
                (
                    values[0],
                    values[values.len() - 1],
                    Some((lo_fence, hi_fence)),
                    true,
                )
            } else {
                let lo_w = values
                    .iter()
                    .copied()
                    .find(|v| *v >= lo_fence)
                    .unwrap_or(q1);
                let hi_w = values
                    .iter()
                    .rev()
                    .copied()
                    .find(|v| *v <= hi_fence)
                    .unwrap_or(q3);
                (lo_w, hi_w, Some((lo_fence, hi_fence)), false)
            }
        }
        BoxWhiskers::TheoreticalFences(factor) => {
            let (lo_fence, hi_fence) = scaled_fences(q1, q3, factor)?;
            (lo_fence, hi_fence, Some((lo_fence, hi_fence)), false)
        }
        BoxWhiskers::Percentiles(p_lo, p_hi) => {
            let lo_raw = quantile_for_method(values, p_lo / 100.0, method);
            let hi_raw = quantile_for_method(values, p_hi / 100.0, method);
            (lo_raw.min(q1), hi_raw.max(q3), None, false)
        }
    };

    let notch_bounds = compute_notch(values, q1, median, q3, notch, group_keys)?;

    Ok(BoxStatistics {
        q1,
        median,
        q3,
        lo_whisker,
        hi_whisker,
        mean,
        notch: notch_bounds,
        fences,
        auto_ranged,
    })
}

/// Whether `value` is an outlier for a group with `stats`.
///
/// Values strictly equal to the inner fence are NOT outliers (DF16 §27ce).
pub(crate) fn is_outlier(value: f64, stats: &BoxStatistics) -> bool {
    if stats.auto_ranged {
        return false;
    }
    if let Some((lo_fence, hi_fence)) = stats.fences {
        value < lo_fence || value > hi_fence
    } else {
        value < stats.lo_whisker || value > stats.hi_whisker
    }
}

/// Whether an already-identified outlier `value` reaches the 3-IQR outer fence (DF16 §27ce).
pub(crate) fn is_far_outlier(value: f64, q1: f64, q3: f64) -> bool {
    let iqr = q3 - q1;
    let delta = 3.0 * iqr;
    let lo_far = q1 - delta;
    let hi_far = q3 + delta;
    let lo_hit = lo_far.is_finite() && value <= lo_far;
    let hi_hit = hi_far.is_finite() && value >= hi_far;
    lo_hit || hi_hit
}
