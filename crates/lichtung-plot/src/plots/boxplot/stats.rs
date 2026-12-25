//! Sample quartile, whisker, notch, mean, and outlier classification algorithms
//! for sampled boxplots.

use crate::spec::{BoxNotch, BoxWhiskers, QuartileMethod};
use crate::stats::cell::CellKey;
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

/// Exact binary64 arithmetic mean without cancellation or overflow.
fn exact_mean(values: &[f64]) -> Result<f64> {
    let mut sum = crate::numeric::binary::BinarySum::new();
    for (idx, &v) in values.iter().enumerate() {
        if idx % 1024 == 0 {
            crate::operation::checkpoint()?;
        }
        sum.add_value(v);
    }
    crate::numeric::binary::signed_ratio(
        sum.finish(),
        num_bigint::BigUint::from(values.len()) << 1074,
    )
    .map_err(|_| Error::Data("boxplot: group mean exceeds finite binary64 representation".into()))
}

fn scaled_fences(q1: f64, q3: f64, factor: f64) -> Result<(f64, f64)> {
    if factor == 0.0 || q3 <= q1 {
        return Ok((q1, q3));
    }
    let lo = crate::numeric::binary::linear_combination(q1, q3, -factor).map_err(|_| {
        Error::Data("boxplot: whisker fences exceed finite binary64 representation".into())
    })?;
    let hi = crate::numeric::binary::linear_combination(q3, q1, -factor).map_err(|_| {
        Error::Data("boxplot: whisker fences exceed finite binary64 representation".into())
    })?;
    if !lo.is_finite() || !hi.is_finite() {
        return Err(Error::Data(
            "boxplot: whisker fences exceed finite binary64 representation".into(),
        ));
    }
    Ok((lo, hi))
}

fn compute_notch(
    sorted: &[f64],
    q1: f64,
    median: f64,
    q3: f64,
    notch: BoxNotch,
    cell_key: Option<CellKey<'_>>,
) -> Result<Option<(f64, f64)>> {
    match notch {
        BoxNotch::None => Ok(None),
        BoxNotch::Supplied => Err(Error::Data(
            "boxplot: BoxNotch::Supplied requires a supplied BoxSummary with notches".into(),
        )),
        BoxNotch::Asymptotic => {
            #[allow(clippy::cast_precision_loss)]
            let sqrt_n = (sorted.len() as f64).sqrt();
            let half = if q3 <= q1 {
                0.0
            } else {
                let iqr = q3 - q1;
                if iqr.is_finite() {
                    1.57 * iqr / sqrt_n
                } else {
                    let half_iqr = 0.5 * q3 - 0.5 * q1;
                    (2.0 * 1.57 / sqrt_n) * half_iqr
                }
            };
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
            let keys = cell_key.ok_or_else(|| {
                Error::Render("boxplot: bootstrap notch requires original group keys".into())
            })?;
            let bounds = crate::stats::cell::bootstrap_median(sorted, resamples, seed, keys)?;
            Ok(Some(bounds))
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
    cell_key: Option<CellKey<'_>>,
) -> Result<BoxStatistics> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return Err(Error::Data(
            "boxplot: samples must be finite and nonempty".into(),
        ));
    }
    crate::data::source::sort_numeric_source(values)?;
    let (q1, median, q3) = quartiles(values, method);
    let mean = exact_mean(values)?;

    let (lo_whisker, hi_whisker, fences, auto_ranged) = match whiskers {
        BoxWhiskers::Iqr(factor) => {
            let (lo_fence, hi_fence) = scaled_fences(q1, q3, factor)?;
            if auto_range && q3 <= q1 {
                (
                    values[0],
                    values[values.len() - 1],
                    Some((lo_fence, hi_fence)),
                    true,
                )
            } else {
                // Clamp to [q1, q3] when no observation falls inside [lo_fence, q1] or [q3, hi_fence]
                // (e.g. factor == 0 on a 2-point sample [0, 100] with Q1 = 25, Q3 = 75).
                let lo_w = values
                    .iter()
                    .copied()
                    .find(|&v| v >= lo_fence)
                    .map_or(q1, |v| v.min(q1));
                let hi_w = values
                    .iter()
                    .rev()
                    .copied()
                    .find(|&v| v <= hi_fence)
                    .map_or(q3, |v| v.max(q3));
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

    let notch_bounds = compute_notch(values, q1, median, q3, notch, cell_key)?;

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
/// Values equal to the inner fence are not outliers.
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

/// Whether an already-identified outlier `value` reaches the 3-IQR outer fence
/// in the common authored analysis unit.
pub(crate) fn is_far_outlier(value: f64, q1: f64, q3: f64) -> bool {
    if q3 <= q1 {
        return value <= q1 || value >= q3;
    }
    let lo_hit = crate::numeric::binary::linear_combination(q1, q3, -3.0)
        .is_ok_and(|lo_far| lo_far.is_finite() && value <= lo_far);
    let hi_hit = crate::numeric::binary::linear_combination(q3, q1, -3.0)
        .is_ok_and(|hi_far| hi_far.is_finite() && value >= hi_far);
    lo_hit || hi_hit
}
