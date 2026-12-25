//! Sample letter-value depth, quantile layers, outlier filtering, and box width scaling.

use crate::plots::boxenplot::letter_values::LetterLevel;
use crate::spec::{BoxenWidthMethod, KDepth, MAX_BOXEN_DEPTH};
use crate::stats::distribution::{sorted_quantile, standard_normal_quantile};
use crate::{Error, Result};

/// One computed or supplied nested quantile layer for a single group.
#[derive(Debug, Clone)]
pub(crate) struct BoxenLayer {
    pub(crate) level: LetterLevel,
    pub(crate) lower: f64,
    pub(crate) upper: f64,
    pub(crate) coincident: bool,
    pub(crate) width_ratio: f64,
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
            let z = standard_normal_quantile(1.0 - alpha / 2.0)?;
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
            coincident: false,
            width_ratio: 1.0,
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

/// Assign normalized relative widths in `(0, 1]` and coincident-quantile flags to
/// layers ordered from innermost (`idx = 0`) to outermost (`idx = m - 1`).
pub(crate) fn assign_layer_widths(layers: &mut [BoxenLayer], method: BoxenWidthMethod) {
    let m = layers.len();
    if m == 0 {
        return;
    }

    // Detect zero-height positive-mass bands (coincident quantiles) regardless of width method.
    for idx in 0..m {
        let band_height = if idx == 0 {
            layers[0].upper - layers[0].lower
        } else {
            (layers[idx - 1].lower - layers[idx].lower)
                + (layers[idx].upper - layers[idx - 1].upper)
        };
        let band_mass = if idx == 0 {
            layers[0].level.mass()
        } else {
            layers[idx].level.mass() - layers[idx - 1].level.mass()
        };
        layers[idx].coincident = band_mass > 0.0 && band_height <= 0.0;
    }

    match method {
        BoxenWidthMethod::Exponential => {
            for (idx, layer) in layers.iter_mut().enumerate() {
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                let exp = -(idx as i32);
                layer.width_ratio = 2.0_f64.powi(exp);
            }
        }
        BoxenWidthMethod::Linear => {
            #[allow(clippy::cast_precision_loss)]
            let denom = m as f64;
            for (idx, layer) in layers.iter_mut().enumerate() {
                #[allow(clippy::cast_precision_loss)]
                let num = (m - idx) as f64;
                layer.width_ratio = num / denom;
            }
        }
        BoxenWidthMethod::Area => {
            let mut densities = vec![0.0_f64; m];
            let mut max_density = 0.0_f64;
            for idx in 0..m {
                if layers[idx].coincident {
                    continue;
                }
                let band_height = if idx == 0 {
                    layers[0].upper - layers[0].lower
                } else {
                    (layers[idx - 1].lower - layers[idx].lower)
                        + (layers[idx].upper - layers[idx - 1].upper)
                };
                let band_mass = if idx == 0 {
                    layers[0].level.mass()
                } else {
                    (layers[idx].level.mass() - layers[idx - 1].level.mass()).max(0.0)
                };
                if band_height > 0.0 && band_height.is_finite() {
                    let d = band_mass / band_height;
                    if d.is_finite() && d > 0.0 {
                        densities[idx] = d;
                        if d > max_density {
                            max_density = d;
                        }
                    }
                }
            }
            for (idx, layer) in layers.iter_mut().enumerate() {
                if layer.coincident || max_density <= 0.0 {
                    // Coincident quantile band: keep bounded finite width without creating infinite width or fake area.
                    layer.width_ratio = 1.0;
                } else {
                    layer.width_ratio = (densities[idx] / max_density).clamp(0.0, 1.0);
                }
            }
        }
    }
}
