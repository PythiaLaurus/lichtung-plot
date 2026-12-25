//! Sample letter-value depth, quantile layers, outlier filtering, and box width scaling.

use crate::plots::boxenplot::letter_values::LetterLevel;
use crate::spec::{BoxenWidthMethod, KDepth, MAX_BOXEN_DEPTH};
use crate::stats::distribution::{sorted_quantile, standard_normal_quantile};
use crate::{Error, Result};

/// One computed or supplied nested quantile layer for a single group.
///
/// For the innermost layer (`idx == 0`), `lower_width_ratio == upper_width_ratio` and
/// `lower_coincident == upper_coincident` describe the core box `[lower, upper]`.
/// For outer layers (`idx >= 1`), `lower_*` describes the lower wing `[layer.lower, inner.lower]`
/// and `upper_*` describes the upper wing `[inner.upper, layer.upper]`.
#[derive(Debug, Clone)]
pub(crate) struct BoxenLayer {
    pub(crate) level: LetterLevel,
    pub(crate) lower: f64,
    pub(crate) upper: f64,
    pub(crate) lower_coincident: bool,
    pub(crate) upper_coincident: bool,
    pub(crate) lower_width_ratio: f64,
    pub(crate) upper_width_ratio: f64,
}

/// Complete letter-value statistics for one sampled group in authored units.
#[derive(Debug)]
pub(crate) struct GroupLetterStats {
    pub(crate) median: f64,
    pub(crate) layers: Vec<BoxenLayer>,
    pub(crate) outer_lower: f64,
    pub(crate) outer_upper: f64,
}

/// Compute the positive nesting depth `k` for sample size `n` under `k_depth`.
///
/// With `I = trunc` (truncation toward zero) and `k = max(1, k_0)`:
/// - `Tukey`: `k_0 = I(log2(n)) - 3`
/// - `Full`: `k_0 = I(log2(n)) + 1`
/// - `Proportion(p)`: `k_0 = I(log2(n)) - I(log2(n * p)) + 1`
/// - `Trustworthy(alpha)`: `k_0 = I(log2(n / (2 * z^2))) + 1`, `z = Phi^-1(1 - alpha / 2)`
/// - `Count(k)`: explicit `k`
pub(crate) fn compute_k(n: usize, k_depth: KDepth) -> Result<usize> {
    if n == 0 {
        return Err(Error::Data(
            "boxenplot: cannot compute letter-value depth from an empty group".into(),
        ));
    }
    k_depth.validate()?;
    #[allow(clippy::cast_precision_loss)]
    let nf = n as f64;
    let k_raw: i64 = match k_depth {
        KDepth::Tukey => {
            #[allow(clippy::cast_possible_truncation)]
            let base = nf.log2().trunc() as i64;
            base - 3
        }
        KDepth::Full => {
            #[allow(clippy::cast_possible_truncation)]
            let base = nf.log2().trunc() as i64;
            base + 1
        }
        KDepth::Count(k) => return Ok(k),
        KDepth::Proportion(p) => {
            #[allow(clippy::cast_possible_truncation)]
            let a = nf.log2().trunc() as i64;
            #[allow(clippy::cast_possible_truncation)]
            let b = (nf * p).log2().trunc() as i64;
            a - b + 1
        }
        KDepth::Trustworthy(alpha) => {
            // Use the lower tail `-Phi^-1(alpha / 2)` instead of `Phi^-1(1 - alpha / 2)`
            // to avoid binary64 rounding of `1 - alpha / 2` to `1.0` for tiny `alpha`.
            let half_alpha = alpha / 2.0;
            if !(half_alpha > 0.0 && half_alpha < 0.5) {
                return Err(Error::Data(
                    format!(
                        "boxenplot k_depth: trustworthy alpha {alpha} underflows binary64 tail probability"
                    )
                    .into(),
                ));
            }
            let z = -standard_normal_quantile(half_alpha)?;
            let ratio = nf / (2.0 * z * z);
            if !ratio.is_finite() || ratio <= 0.0 {
                1
            } else {
                #[allow(clippy::cast_possible_truncation)]
                let base = ratio.log2().trunc() as i64;
                base + 1
            }
        }
    };
    let k = usize::try_from(k_raw.max(1)).unwrap_or(MAX_BOXEN_DEPTH);
    if k > MAX_BOXEN_DEPTH {
        return Err(Error::Data(
            format!(
                "boxenplot k_depth: computed depth {k} exceeds binary64 probability resolution ({MAX_BOXEN_DEPTH})"
            )
            .into(),
        ));
    }
    Ok(k)
}

/// Paired tail probabilities `(p_lo, p_hi)` for 1-based layer `i` of `k` under `k_depth`.
pub(crate) fn layer_probabilities(i: usize, k: usize, k_depth: KDepth) -> (f64, f64) {
    if matches!(k_depth, KDepth::Full) && i == k {
        (0.0, 1.0)
    } else {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let exp = -((i as i32) + 1);
        let tail = 2.0_f64.powi(exp);
        (tail, 1.0 - tail)
    }
}

/// Whether a sampled group of `n` valid finite observations under `k_depth`
/// produces a letter-value layer whose `LetterLevel::key()` equals `level_key`.
pub(crate) fn sample_has_level_key(
    n: usize,
    k_depth: KDepth,
    level_key: &crate::data::RawKey,
) -> Result<bool> {
    if n == 0 {
        return Ok(false);
    }
    let k = compute_k(n, k_depth)?;
    for i in 1..=k {
        if i % 16 == 0 {
            crate::operation::checkpoint()?;
        }
        let (p_lo, p_hi) = layer_probabilities(i, k, k_depth);
        let candidate = crate::data::RawKey::Tuple(vec![
            crate::data::RawKey::Float(p_lo),
            crate::data::RawKey::Float(p_hi),
        ]);
        if &candidate == level_key {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Compute nested letter-value layers for one nonempty finite sample group.
pub(crate) fn compute_group_letter_stats(
    values: &mut [f64],
    k_depth: KDepth,
) -> Result<GroupLetterStats> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return Err(Error::Data(
            "boxenplot: samples must be finite and nonempty".into(),
        ));
    }
    crate::data::source::sort_numeric_source(values)?;
    let n = values.len();
    let k = compute_k(n, k_depth)?;
    let median = sorted_quantile(values, 0.5);

    let mut layers = Vec::new();
    crate::data::source::reserve_source(&mut layers, k)?;
    for i in 1..=k {
        if i % 16 == 0 {
            crate::operation::checkpoint()?;
        }
        let (p_lo, p_hi) = layer_probabilities(i, k, k_depth);
        let level = LetterLevel::probabilities(p_lo, p_hi)?;
        let lo = sorted_quantile(values, p_lo);
        let hi = sorted_quantile(values, p_hi);
        layers.push(BoxenLayer {
            level,
            lower: lo,
            upper: hi,
            lower_coincident: false,
            upper_coincident: false,
            lower_width_ratio: 1.0,
            upper_width_ratio: 1.0,
        });
    }

    let outer = layers.last().expect("at least one letter-value layer");
    let outer_lower = outer.lower;
    let outer_upper = outer.upper;

    Ok(GroupLetterStats {
        median,
        layers,
        outer_lower,
        outer_upper,
    })
}

/// Whether `value` is strictly outside the outermost letter-value interval.
///
/// Values equal to the outermost endpoints are not outliers.
#[must_use]
pub(crate) fn is_outlier(value: f64, outer_lower: f64, outer_upper: f64) -> bool {
    value < outer_lower || value > outer_upper
}

/// Compute `ln(b - a)` for any finite strictly ordered span `a < b` without
/// overflowing `f64::MAX` on huge spans or misclassifying subnormal positive spans as zero.
fn log_positive_span(a: f64, b: f64) -> Option<f64> {
    if !matches!(a.partial_cmp(&b), Some(std::cmp::Ordering::Less)) {
        return None;
    }
    let diff = b - a;
    if diff.is_finite() && diff > 0.0 {
        Some(diff.ln())
    } else {
        // Finite `a < b` whose difference overflows `f64::MAX`:
        // `b - a = 2 * (0.5 * b - 0.5 * a)`, which is always finite and positive.
        let half = 0.5 * b - 0.5 * a;
        (half.is_finite() && half > 0.0).then(|| half.ln() + std::f64::consts::LN_2)
    }
}

/// Assign normalized relative widths in `[0, 1]` and per-wing coincident-quantile flags to
/// layers ordered from innermost (`idx = 0`) to outermost (`idx = m - 1`).
///
/// Under `BoxenWidthMethod::Area`, each outer layer's lower wing `[layer.lower, inner.lower]`
/// and upper wing `[inner.upper, layer.upper]` compute their own independent log-density
/// `ln(delta_p) - ln(delta_y)` and normalize against the group's maximum log-density so
/// extreme tiny positive heights (including subnormal spans) and extreme large spans remain
/// numerically stable without overflow, underflow-to-NaN, or false zero-height classification.
pub(crate) fn assign_layer_widths(
    layers: &mut [BoxenLayer],
    method: BoxenWidthMethod,
) -> Result<()> {
    let m = layers.len();
    if m == 0 {
        return Ok(());
    }

    // Detect zero-height positive-mass wings (coincident quantiles) independently per side.
    // Strictly ordered finite endpoints (`a < b`) are never treated as zero-height, even for
    // subnormal spans.
    let core_log_h = log_positive_span(layers[0].lower, layers[0].upper);
    let core_mass = layers[0].level.mass();
    let core_coincident = core_mass > 0.0 && core_log_h.is_none();
    layers[0].lower_coincident = core_coincident;
    layers[0].upper_coincident = core_coincident;

    for idx in 1..m {
        let lower_mass = (layers[idx - 1].level.lower_probability()
            - layers[idx].level.lower_probability())
        .max(0.0);
        let upper_mass = (layers[idx].level.upper_probability()
            - layers[idx - 1].level.upper_probability())
        .max(0.0);
        layers[idx].lower_coincident = lower_mass > 0.0
            && log_positive_span(layers[idx].lower, layers[idx - 1].lower).is_none();
        layers[idx].upper_coincident = upper_mass > 0.0
            && log_positive_span(layers[idx - 1].upper, layers[idx].upper).is_none();
    }

    match method {
        BoxenWidthMethod::Exponential => {
            for (idx, layer) in layers.iter_mut().enumerate() {
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                let exp = -(idx as i32);
                let ratio = 2.0_f64.powi(exp);
                layer.lower_width_ratio = ratio;
                layer.upper_width_ratio = ratio;
            }
        }
        BoxenWidthMethod::Linear => {
            #[allow(clippy::cast_precision_loss)]
            let denom = m as f64;
            for (idx, layer) in layers.iter_mut().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let num = (m - idx) as f64;
                let ratio = num / denom;
                layer.lower_width_ratio = ratio;
                layer.upper_width_ratio = ratio;
            }
        }
        BoxenWidthMethod::Area => {
            let mut lower_log_densities: Vec<Option<f64>> = Vec::new();
            let mut upper_log_densities: Vec<Option<f64>> = Vec::new();
            crate::data::source::reserve_source(&mut lower_log_densities, m)?;
            crate::data::source::reserve_source(&mut upper_log_densities, m)?;
            lower_log_densities.resize(m, None);
            upper_log_densities.resize(m, None);
            let mut max_log_density: Option<f64> = None;

            let mut record = |slot: &mut Option<f64>, mass: f64, log_h: Option<f64>| {
                if mass > 0.0 {
                    if let Some(lh) = log_h {
                        let ld = mass.ln() - lh;
                        if ld.is_finite() {
                            *slot = Some(ld);
                            max_log_density = Some(match max_log_density {
                                Some(prev) => prev.max(ld),
                                None => ld,
                            });
                        }
                    }
                }
            };

            if !layers[0].lower_coincident {
                record(&mut lower_log_densities[0], core_mass, core_log_h);
                upper_log_densities[0] = lower_log_densities[0];
            }
            for idx in 1..m {
                if !layers[idx].lower_coincident {
                    let lower_mass = (layers[idx - 1].level.lower_probability()
                        - layers[idx].level.lower_probability())
                    .max(0.0);
                    let log_h = log_positive_span(layers[idx].lower, layers[idx - 1].lower);
                    record(&mut lower_log_densities[idx], lower_mass, log_h);
                }
                if !layers[idx].upper_coincident {
                    let upper_mass = (layers[idx].level.upper_probability()
                        - layers[idx - 1].level.upper_probability())
                    .max(0.0);
                    let log_h = log_positive_span(layers[idx - 1].upper, layers[idx].upper);
                    record(&mut upper_log_densities[idx], upper_mass, log_h);
                }
            }
            for (idx, layer) in layers.iter_mut().enumerate() {
                layer.lower_width_ratio = if layer.lower_coincident {
                    1.0
                } else if let (Some(ld), Some(max_ld)) = (lower_log_densities[idx], max_log_density)
                {
                    (ld - max_ld).exp().clamp(0.0, 1.0)
                } else if max_log_density.is_none() {
                    1.0
                } else {
                    0.0
                };
                layer.upper_width_ratio = if layer.upper_coincident {
                    1.0
                } else if let (Some(ld), Some(max_ld)) = (upper_log_densities[idx], max_log_density)
                {
                    (ld - max_ld).exp().clamp(0.0, 1.0)
                } else if max_log_density.is_none() {
                    1.0
                } else {
                    0.0
                };
            }
        }
    }
    Ok(())
}
