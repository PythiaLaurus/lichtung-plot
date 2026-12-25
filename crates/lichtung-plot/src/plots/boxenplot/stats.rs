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
        let (p_lo, p_hi) = if matches!(k_depth, KDepth::Full) && i == k {
            (0.0, 1.0)
        } else {
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            let exp = -((i as i32) + 1);
            let tail = 2.0_f64.powi(exp);
            (tail, 1.0 - tail)
        };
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

/// Assign normalized relative widths in `(0, 1]` and per-wing coincident-quantile flags to
/// layers ordered from innermost (`idx = 0`) to outermost (`idx = m - 1`).
///
/// Under `BoxenWidthMethod::Area`, each outer layer's lower wing `[layer.lower, inner.lower]`
/// and upper wing `[inner.upper, layer.upper]` compute their own independent probability
/// density `delta_p / delta_y` rather than pooling both sides.
pub(crate) fn assign_layer_widths(
    layers: &mut [BoxenLayer],
    method: BoxenWidthMethod,
) -> Result<()> {
    let m = layers.len();
    if m == 0 {
        return Ok(());
    }

    // Detect zero-height positive-mass wings (coincident quantiles) independently per side.
    let core_height = layers[0].upper - layers[0].lower;
    let core_mass = layers[0].level.mass();
    let core_coincident = core_mass > 0.0 && core_height <= 0.0;
    layers[0].lower_coincident = core_coincident;
    layers[0].upper_coincident = core_coincident;

    for idx in 1..m {
        let lower_height = layers[idx - 1].lower - layers[idx].lower;
        let lower_mass = (layers[idx - 1].level.lower_probability()
            - layers[idx].level.lower_probability())
        .max(0.0);
        let upper_height = layers[idx].upper - layers[idx - 1].upper;
        let upper_mass = (layers[idx].level.upper_probability()
            - layers[idx - 1].level.upper_probability())
        .max(0.0);
        layers[idx].lower_coincident = lower_mass > 0.0 && lower_height <= 0.0;
        layers[idx].upper_coincident = upper_mass > 0.0 && upper_height <= 0.0;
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
            let mut lower_densities = Vec::new();
            let mut upper_densities = Vec::new();
            crate::data::source::reserve_source(&mut lower_densities, m)?;
            crate::data::source::reserve_source(&mut upper_densities, m)?;
            lower_densities.resize(m, 0.0_f64);
            upper_densities.resize(m, 0.0_f64);
            let mut max_density = 0.0_f64;

            if !layers[0].lower_coincident && core_height > 0.0 && core_height.is_finite() {
                let d = core_mass / core_height;
                if d.is_finite() && d > 0.0 {
                    lower_densities[0] = d;
                    upper_densities[0] = d;
                    max_density = d;
                }
            }
            for idx in 1..m {
                if !layers[idx].lower_coincident {
                    let lower_height = layers[idx - 1].lower - layers[idx].lower;
                    let lower_mass = (layers[idx - 1].level.lower_probability()
                        - layers[idx].level.lower_probability())
                    .max(0.0);
                    if lower_height > 0.0 && lower_height.is_finite() {
                        let d = lower_mass / lower_height;
                        if d.is_finite() && d > 0.0 {
                            lower_densities[idx] = d;
                            if d > max_density {
                                max_density = d;
                            }
                        }
                    }
                }
                if !layers[idx].upper_coincident {
                    let upper_height = layers[idx].upper - layers[idx - 1].upper;
                    let upper_mass = (layers[idx].level.upper_probability()
                        - layers[idx - 1].level.upper_probability())
                    .max(0.0);
                    if upper_height > 0.0 && upper_height.is_finite() {
                        let d = upper_mass / upper_height;
                        if d.is_finite() && d > 0.0 {
                            upper_densities[idx] = d;
                            if d > max_density {
                                max_density = d;
                            }
                        }
                    }
                }
            }
            for (idx, layer) in layers.iter_mut().enumerate() {
                layer.lower_width_ratio = if layer.lower_coincident || max_density <= 0.0 {
                    1.0
                } else {
                    (lower_densities[idx] / max_density).clamp(0.0, 1.0)
                };
                layer.upper_width_ratio = if layer.upper_coincident || max_density <= 0.0 {
                    1.0
                } else {
                    (upper_densities[idx] / max_density).clamp(0.0, 1.0)
                };
            }
        }
    }
    Ok(())
}
