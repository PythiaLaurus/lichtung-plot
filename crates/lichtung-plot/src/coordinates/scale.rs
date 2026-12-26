//! Continuous axis scales, open-interval axis breaks, minor ticks and aspect ratio.

use std::fmt;
use std::sync::Arc;

use super::ProjectionTransformId;
use crate::numeric::binary::{units, SegmentParameter};
use crate::numeric::format::NumericFormat;
use crate::{Error, Result};

type ScaleFn = dyn Fn(f64) -> Result<f64> + Send + Sync + 'static;

/// Opaque custom forward/inverse scalar scale callback pair, compared by identity.
#[derive(Clone)]
pub struct ScaleFunction {
    forward: Arc<ScaleFn>,
    inverse: Arc<ScaleFn>,
    identity: ProjectionTransformId,
}

impl ScaleFunction {
    /// Construct a custom forward/inverse scale pair.
    pub fn new<F, I>(forward: F, inverse: I) -> Self
    where
        F: Fn(f64) -> Result<f64> + Send + Sync + 'static,
        I: Fn(f64) -> Result<f64> + Send + Sync + 'static,
    {
        Self {
            forward: Arc::new(forward),
            inverse: Arc::new(inverse),
            identity: ProjectionTransformId::new(),
        }
    }

    /// Opaque identity of this custom transform, preserved across clones.
    #[must_use]
    pub fn transform_identity(&self) -> &ProjectionTransformId {
        &self.identity
    }

    /// Evaluate the forward transform `data -> scale`.
    pub(crate) fn forward(&self, value: f64) -> Result<f64> {
        let out = (self.forward)(value)?;
        if !out.is_finite() {
            return Err(Error::Data(
                format!("custom axis scale forward({value}) returned non-finite value {out}")
                    .into(),
            ));
        }
        Ok(out)
    }

    /// Evaluate the inverse transform `scale -> data`.
    pub(crate) fn inverse(&self, value: f64) -> Result<f64> {
        let out = (self.inverse)(value)?;
        if !out.is_finite() {
            return Err(Error::Data(
                format!("custom axis scale inverse({value}) returned non-finite value {out}")
                    .into(),
            ));
        }
        Ok(out)
    }

    fn identity_usize(&self) -> usize {
        Arc::as_ptr(&self.forward).cast::<()>() as usize
    }
}

impl PartialEq for ScaleFunction {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.forward, &other.forward) && Arc::ptr_eq(&self.inverse, &other.inverse)
    }
}

impl fmt::Debug for ScaleFunction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ScaleFunction(..)")
    }
}

/// Monotonic 1D continuous scale transforming scientific data into projected axis units.
///
/// `AxisScale::Log10` preserves exact power-of-10 exponent semantics (including
/// Forest exact `log10` display rules). Real singularities (e.g. `x <= 0` on
/// logarithmic scales, `x <= 0` or `x >= 1` on `Logit`) always fail cleanly and
/// are never silently clamped.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub enum AxisScale {
    /// Untransformed additive scale.
    #[default]
    Linear,
    /// Base-10 logarithmic scale for strictly positive values.
    Log10,
    /// General logarithmic scale for strictly positive values with finite `base > 1`.
    Log {
        /// Finite logarithm base greater than one.
        base: f64,
    },
    /// Symmetric logarithmic scale: linear inside `[-linthresh, linthresh]`,
    /// joined continuously to increasing logarithmic branches outside.
    SymLog {
        /// Positive half-width of the central linear region.
        linthresh: f64,
        /// Relative visual stretch of the linear region (Matplotlib convention, default `1.0`).
        linscale: f64,
        /// Finite logarithm base greater than one outside the central region.
        base: f64,
    },
    /// Inverse hyperbolic sine scale `asinh(x / linear_width)`.
    Asinh {
        /// Positive linear transition scale near zero.
        linear_width: f64,
    },
    /// Log-odds scale `ln(p / (1 - p))` on the strictly open interval `(0, 1)`.
    Logit,
    /// Application-supplied monotonic forward/inverse transform pair (non-portable in recipes).
    Function(ScaleFunction),
}

impl PartialEq for AxisScale {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Linear, Self::Linear)
            | (Self::Log10, Self::Log10)
            | (Self::Logit, Self::Logit) => true,
            (Self::Log { base: a }, Self::Log { base: b }) => a.to_bits() == b.to_bits(),
            (
                Self::SymLog {
                    linthresh: la,
                    linscale: sa,
                    base: ba,
                },
                Self::SymLog {
                    linthresh: lb,
                    linscale: sb,
                    base: bb,
                },
            ) => {
                la.to_bits() == lb.to_bits()
                    && sa.to_bits() == sb.to_bits()
                    && ba.to_bits() == bb.to_bits()
            }
            (Self::Asinh { linear_width: a }, Self::Asinh { linear_width: b }) => {
                a.to_bits() == b.to_bits()
            }
            (Self::Function(a), Self::Function(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for AxisScale {}

fn validate_log_base(base: f64) -> Result<f64> {
    if !base.is_finite() || base <= 1.0 {
        return Err(Error::Data(
            format!("logarithmic base must be finite and strictly greater than 1; got {base}")
                .into(),
        ));
    }
    Ok(base)
}

impl AxisScale {
    /// Linear untransformed scale.
    #[must_use]
    pub const fn linear() -> Self {
        Self::Linear
    }

    /// Exact base-10 logarithmic scale.
    #[must_use]
    pub const fn log10() -> Self {
        Self::Log10
    }

    /// Logarithmic scale with finite `base > 1` on positive data.
    ///
    /// Axis transforms and tick values increase in data order. For a decreasing
    /// display, use `x_reversed(true)` or `y_reversed(true)`.
    ///
    /// Passing exact `10.0` returns [`Self::Log10`] so a single canonical
    /// representation handles base-10 logarithmic axes.
    pub fn log(base: f64) -> Result<Self> {
        let base = validate_log_base(base)?;
        if base.to_bits() == 10.0_f64.to_bits() {
            Ok(Self::Log10)
        } else {
            Ok(Self::Log { base })
        }
    }

    /// Symmetric logarithmic scale with finite `base > 1` and positive finite
    /// `linthresh` and `linscale`. The linear region reaches a magnitude of
    /// `linscale / (1 - 1/base)` at each join.
    pub fn symlog(linthresh: f64, linscale: f64, base: f64) -> Result<Self> {
        if !linthresh.is_finite() || linthresh <= 0.0 {
            return Err(Error::Data(
                format!("symlog linthresh must be finite and > 0; got {linthresh}").into(),
            ));
        }
        if !linscale.is_finite() || linscale <= 0.0 {
            return Err(Error::Data(
                format!("symlog linscale must be finite and > 0; got {linscale}").into(),
            ));
        }
        let base = validate_log_base(base)?;
        Ok(Self::SymLog {
            linthresh,
            linscale,
            base,
        })
    }

    /// Inverse hyperbolic sine scale (`linear_width > 0`).
    pub fn asinh(linear_width: f64) -> Result<Self> {
        if !linear_width.is_finite() || linear_width <= 0.0 {
            return Err(Error::Data(
                format!("asinh linear_width must be finite and > 0; got {linear_width}").into(),
            ));
        }
        Ok(Self::Asinh { linear_width })
    }

    /// Logit scale `ln(p / (1 - p))` on the open interval `(0, 1)`.
    #[must_use]
    pub const fn logit() -> Self {
        Self::Logit
    }

    /// Custom forward/inverse function scale (non-portable for recipes).
    pub fn function<F, I>(forward: F, inverse: I) -> Self
    where
        F: Fn(f64) -> Result<f64> + Send + Sync + 'static,
        I: Fn(f64) -> Result<f64> + Send + Sync + 'static,
    {
        Self::Function(ScaleFunction::new(forward, inverse))
    }

    /// Opaque identity of this custom transform, if it carries user callbacks.
    #[must_use]
    pub fn transform_identity(&self) -> Option<&ProjectionTransformId> {
        match self {
            Self::Function(function) => Some(function.transform_identity()),
            _ => None,
        }
    }

    /// Validate parameters of a directly constructed variant.
    pub fn validate(&self) -> Result<()> {
        match *self {
            Self::Linear | Self::Log10 | Self::Logit | Self::Function(_) => Ok(()),
            Self::Log { base } => validate_log_base(base).map(|_| ()),
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => Self::symlog(linthresh, linscale, base).map(|_| ()),
            Self::Asinh { linear_width } => Self::asinh(linear_width).map(|_| ()),
        }
    }

    /// Short canonical scale kind label.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Log10 => "log10",
            Self::Log { .. } => "log",
            Self::SymLog { .. } => "symlog",
            Self::Asinh { .. } => "asinh",
            Self::Logit => "logit",
            Self::Function(_) => "function",
        }
    }

    /// Whether this scale is the identity linear scale.
    #[must_use]
    pub const fn is_linear(&self) -> bool {
        matches!(self, Self::Linear)
    }

    /// Whether this scale is strictly `Log10`.
    #[must_use]
    pub const fn is_log10(&self) -> bool {
        matches!(self, Self::Log10)
    }

    /// Whether this scale applies any nonlinear transformation.
    #[must_use]
    pub const fn is_nonlinear(&self) -> bool {
        !self.is_linear()
    }

    /// Whether this scale uses an application callback (non-portable).
    #[must_use]
    pub const fn is_function(&self) -> bool {
        matches!(self, Self::Function(_))
    }

    /// Return the logarithmic base if this scale is `Log10` or `Log`.
    #[must_use]
    pub const fn log_base(&self) -> Option<f64> {
        match *self {
            Self::Log10 => Some(10.0),
            Self::Log { base } => Some(base),
            _ => None,
        }
    }

    /// Statically evaluate a built-in scale for projection prevalidation.
    ///
    /// Custom callbacks return `Ok(None)` and are evaluated exactly once later.
    pub(crate) fn evaluate_projection_value(&self, value: f64) -> Result<Option<f64>> {
        self.validate()?;
        if self.is_function() {
            Ok(None)
        } else {
            self.forward(value).map(Some)
        }
    }

    /// Transform a raw scientific coordinate into projected scale space.
    pub fn forward(&self, value: f64) -> Result<f64> {
        if !value.is_finite() {
            return Err(Error::Data(
                format!(
                    "{} scale requires finite coordinates; got {value}",
                    self.kind_name()
                )
                .into(),
            ));
        }
        match self {
            Self::Linear => Ok(value),
            Self::Log10 => {
                if value <= 0.0 {
                    return Err(Error::Data(
                        format!("log10 scale requires strictly positive coordinates; got {value}")
                            .into(),
                    ));
                }
                crate::numeric::log10(value)
            }
            Self::Log { base } => {
                let base = validate_log_base(*base)?;
                if value <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "log({base}) scale requires strictly positive coordinates; got {value}"
                        )
                        .into(),
                    ));
                }
                let out = value.log(base);
                if !out.is_finite() {
                    return Err(Error::Data(
                        format!("log({base}) overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                Self::symlog(*linthresh, *linscale, *base)?;
                let abs = value.abs();
                let sign = if value < 0.0 { -1.0 } else { 1.0 };
                let lin_adj = *linscale / (1.0 - base.recip());
                let out = if abs <= *linthresh {
                    value * (lin_adj / *linthresh)
                } else {
                    sign * (lin_adj + (abs / *linthresh).log(*base))
                };
                if !out.is_finite() {
                    return Err(Error::Data(
                        format!("symlog scale overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Asinh { linear_width } => {
                Self::asinh(*linear_width)?;
                let out = (value / *linear_width).asinh();
                if !out.is_finite() {
                    return Err(Error::Data(
                        format!("asinh scale overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Logit => {
                if value <= 0.0 || value >= 1.0 {
                    return Err(Error::Data(
                        format!(
                            "logit scale requires coordinates strictly inside (0, 1); got {value}"
                        )
                        .into(),
                    ));
                }
                let out = (value / (1.0 - value)).ln();
                if !out.is_finite() {
                    return Err(Error::Data(
                        format!("logit scale overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Function(func) => func.forward(value),
        }
    }

    /// Transform a projected scale coordinate back into raw scientific units.
    pub fn inverse(&self, value: f64) -> Result<f64> {
        if !value.is_finite() {
            return Err(Error::Data(
                format!(
                    "{} scale inverse requires finite input; got {value}",
                    self.kind_name()
                )
                .into(),
            ));
        }
        match self {
            Self::Linear => Ok(value),
            Self::Log10 => {
                let out = 10.0_f64.powf(value);
                if !out.is_finite() || out <= 0.0 {
                    return Err(Error::Data(
                        format!("log10 inverse overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Log { base } => {
                let base = validate_log_base(*base)?;
                let out = base.powf(value);
                if !out.is_finite() || out <= 0.0 {
                    return Err(Error::Data(
                        format!("log({base}) inverse overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                Self::symlog(*linthresh, *linscale, *base)?;
                let abs = value.abs();
                let sign = if value < 0.0 { -1.0 } else { 1.0 };
                let lin_adj = *linscale / (1.0 - base.recip());
                let out = if abs <= lin_adj {
                    value * (*linthresh / lin_adj)
                } else {
                    sign * (*linthresh) * base.powf(abs - lin_adj)
                };
                if !out.is_finite() {
                    return Err(Error::Data(
                        format!("symlog inverse overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Asinh { linear_width } => {
                Self::asinh(*linear_width)?;
                let out = *linear_width * value.sinh();
                if !out.is_finite() {
                    return Err(Error::Data(
                        format!("asinh inverse overflowed at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Logit => {
                let out = if value >= 0.0 {
                    let e = (-value).exp();
                    1.0 / (1.0 + e)
                } else {
                    let e = value.exp();
                    e / (1.0 + e)
                };
                if !out.is_finite() || out <= 0.0 || out >= 1.0 {
                    return Err(Error::Data(
                        format!("logit inverse underflowed/saturated at {value}").into(),
                    ));
                }
                Ok(out)
            }
            Self::Function(func) => func.inverse(value),
        }
    }

    /// Check domain validity and monotonicity across `(lo, hi)` (for custom functions,
    /// verifies finite increasing values and approximate round-trip consistency at endpoints & midpoint).
    pub(crate) fn validate_range(&self, range: (f64, f64), axis: &str) -> Result<(f64, f64)> {
        self.validate()?;
        let (lo, hi) = range;
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return Err(Error::Data(
                format!("{axis}: invalid coordinate range ({lo}, {hi})").into(),
            ));
        }
        let flo = self
            .forward(lo)
            .map_err(|e| Error::Data(format!("{axis}: {e}").into()))?;
        let fhi = self
            .forward(hi)
            .map_err(|e| Error::Data(format!("{axis}: {e}").into()))?;
        if lo < hi && flo >= fhi {
            return Err(Error::Data(
                format!(
                    "{axis}: {} scale must be strictly increasing on [{lo}, {hi}] (got [{flo}, {fhi}])",
                    self.kind_name()
                )
                .into(),
            ));
        }
        if matches!(self, Self::Function(_)) && lo < hi {
            let mut prev_x = lo;
            let mut prev_y = flo;
            for k in 1..=8_u8 {
                let x = if k == 8 {
                    hi
                } else {
                    lo + (f64::from(k) / 8.0) * (hi - lo)
                };
                let y = if k == 8 { fhi } else { self.forward(x)? };
                if prev_y >= y || !y.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "{axis}: custom scale is not strictly increasing between {prev_x} ({prev_y}) and {x} ({y})"
                        )
                        .into(),
                    ));
                }
                let back = self.inverse(y)?;
                let tol = 1e-4 * x.abs().max(1.0);
                if (back - x).abs() > tol {
                    return Err(Error::Data(
                        format!(
                            "{axis}: custom scale inverse({y}) returned {back}, inconsistent with {x}"
                        )
                        .into(),
                    ));
                }
                prev_x = x;
                prev_y = y;
            }
            let back_lo = self.inverse(flo)?;
            let tol_lo = 1e-4 * lo.abs().max(1.0);
            if (back_lo - lo).abs() > tol_lo {
                return Err(Error::Data(
                    format!(
                        "{axis}: custom scale inverse({flo}) returned {back_lo}, inconsistent with {lo}"
                    )
                    .into(),
                ));
            }
        }
        Ok((flo, fhi))
    }

    /// Check the observed extrema without inferring a display interval or
    /// probing an inverse outside a configured calibration.
    pub(crate) fn validate_observations(&self, (lo, hi): (f64, f64)) -> Result<()> {
        self.forward(lo)?;
        if hi > lo {
            self.forward(hi)?;
        }
        Ok(())
    }

    /// Compute padded auto-range in raw data units by applying a 5% margin in scale space,
    /// guaranteeing logarithmic/logit bounds remain strictly inside the valid domain.
    pub(crate) fn auto_range(&self, observed: (f64, f64), axis: &str) -> Result<(f64, f64)> {
        if self.is_linear() {
            return crate::layout::continuous_auto_range(observed, None);
        }
        let (flo, fhi) = self.validate_range(observed, axis)?;
        let span = fhi - flo;
        let pad = if span.abs() == 0.0 { 0.5 } else { span * 0.05 };
        let lo = self.inverse(flo - pad).unwrap_or(observed.0);
        let hi = self.inverse(fhi + pad).unwrap_or(observed.1);
        if !lo.is_finite() || !hi.is_finite() || lo >= hi {
            return Err(Error::Data(
                format!(
                    "{axis}: unable to expand singleton domain on {} scale",
                    self.kind_name()
                )
                .into(),
            ));
        }
        Ok((lo, hi))
    }

    /// Generate clean automatic tick positions in raw scientific units for a nonlinear axis.
    #[expect(
        clippy::too_many_lines,
        reason = "handles linear, log, symlog, and inverse-spaced fallback tick generation together"
    )]
    pub(crate) fn automatic_ticks(&self, range: (f64, f64), max_ticks: usize) -> Result<Vec<f64>> {
        self.validate()?;
        let max_ticks = max_ticks.clamp(2, 10);
        let (lo, hi) = range;
        if let Some(base) = self.log_base() {
            let flo = self.forward(lo)?;
            let fhi = self.forward(hi)?;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "bounded float log exponent fits i32"
            )]
            let k_min = flo.ceil() as i32;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "bounded float log exponent fits i32"
            )]
            let k_max = fhi.floor() as i32;
            let mut ticks = Vec::new();
            if k_max >= k_min {
                let count = i64::from(k_max) - i64::from(k_min) + 1;
                let max_i64 = i64::try_from(max_ticks).unwrap_or(i64::MAX).max(1);
                let step = ((count + max_i64 - 1) / max_i64).max(1);
                let mut k = i64::from(k_min);
                while k <= i64::from(k_max) {
                    #[expect(clippy::cast_possible_truncation, reason = "within k_min..=k_max")]
                    let val = base.powi(k as i32);
                    if val.is_finite() && val >= lo * (1.0 - 1e-12) && val <= hi * (1.0 + 1e-12) {
                        ticks.push(val.clamp(lo, hi));
                    }
                    k += step;
                }
            }
            if ticks.len() < 2 && base.to_bits() == 10.0_f64.to_bits() {
                ticks.clear();
                for k in (k_min - 1)..=(k_max + 1) {
                    let decade = 10.0_f64.powi(k);
                    for m in [1.0, 2.0, 5.0] {
                        let v = m * decade;
                        if v >= lo && v <= hi && v.is_finite() {
                            ticks.push(v);
                        }
                    }
                }
            }
            if ticks.len() >= 2 {
                return Ok(ticks);
            }
        }
        if matches!(self, Self::Logit) {
            let candidates = [
                0.0001, 0.001, 0.01, 0.05, 0.1, 0.2, 0.25, 0.5, 0.75, 0.8, 0.9, 0.95, 0.99, 0.999,
                0.9999,
            ];
            let mut ticks: Vec<f64> = candidates
                .into_iter()
                .filter(|&v| v >= lo && v <= hi)
                .collect();
            if ticks.len() > max_ticks {
                let stride = ticks.len().div_ceil(max_ticks);
                ticks = ticks.into_iter().step_by(stride).collect();
            }
            if ticks.len() >= 2 {
                return Ok(ticks);
            }
        }
        if let Self::SymLog {
            linthresh, base, ..
        } = *self
        {
            let mut ticks = Vec::new();
            if lo <= 0.0 && hi >= 0.0 {
                ticks.push(0.0);
            }
            let max_abs = lo.abs().max(hi.abs());
            let exp_step = if max_abs > linthresh && base > 1.0 {
                let est = (max_abs / linthresh).ln() / base.ln();
                if est.is_finite() && est > 4_096.0 {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "bounded positive exponent stride for extreme symlog spans"
                    )]
                    let step = (est / 1_024.0).ceil().min(f64::from(i32::MAX)) as i32;
                    step.max(1)
                } else {
                    1
                }
            } else {
                1
            };
            for sign in [-1.0_f64, 1.0_f64] {
                let mut exp = 0_i32;
                loop {
                    let power = base.powi(exp);
                    if !power.is_finite() {
                        break;
                    }
                    let mag = linthresh * power;
                    if !mag.is_finite() {
                        break;
                    }
                    let v = sign * mag;
                    if v >= lo && v <= hi {
                        ticks.push(v);
                    }
                    if mag > max_abs {
                        break;
                    }
                    let Some(next) = exp.checked_add(exp_step) else {
                        break;
                    };
                    exp = next;
                }
            }
            ticks.sort_by(f64::total_cmp);
            ticks.dedup_by(|a, b| (*a - *b).abs() == 0.0);
            if ticks.len() > max_ticks {
                let stride = ticks.len().div_ceil(max_ticks);
                ticks = ticks.into_iter().step_by(stride).collect();
            }
            if ticks.len() >= 2 {
                return Ok(ticks);
            }
        }
        let flo = self.forward(lo)?;
        let fhi = self.forward(hi)?;
        let n = max_ticks.clamp(2, 6);
        let mut ticks = Vec::with_capacity(n);
        for i in 0..n {
            #[expect(clippy::cast_precision_loss, reason = "n <= 6")]
            let frac = i as f64 / (n - 1) as f64;
            let raw = self.inverse(flo + frac * (fhi - flo))?;
            ticks.push(raw.clamp(lo, hi));
        }
        Ok(ticks)
    }

    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<()> {
        match *self {
            Self::Linear => round.observe_count(0),
            Self::Log10 => round.observe_count(1),
            Self::Log { base } => {
                round.observe_count(2)?;
                round.observe_number(base)
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                round.observe_count(3)?;
                round.observe_number(linthresh)?;
                round.observe_number(linscale)?;
                round.observe_number(base)
            }
            Self::Asinh { linear_width } => {
                round.observe_count(4)?;
                round.observe_number(linear_width)
            }
            Self::Logit => round.observe_count(5),
            Self::Function(ref func) => {
                round.observe_count(6)?;
                round.observe_count(func.identity_usize())
            }
        }
    }

    pub(crate) fn schema() -> serde_json::Value {
        serde_json::json!({
            "oneOf": [
                { "type": "string", "enum": ["linear", "log10", "logit"] },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "base"],
                    "properties": {
                        "kind": { "const": "log" },
                        "base": { "type": "number", "exclusiveMinimum": 1.0 }
                    }
                },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "linthresh"],
                    "properties": {
                        "kind": { "const": "symlog" },
                        "linthresh": { "type": "number", "exclusiveMinimum": 0.0 },
                        "linscale": { "type": "number", "exclusiveMinimum": 0.0 },
                        "base": { "type": "number", "exclusiveMinimum": 1.0 }
                    }
                },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "linear_width"],
                    "properties": {
                        "kind": { "const": "asinh" },
                        "linear_width": { "type": "number", "exclusiveMinimum": 0.0 }
                    }
                }
            ]
        })
    }

    pub(crate) fn recipe_value(&self) -> Result<toml_edit::Value> {
        self.validate()?;
        match *self {
            Self::Linear => Ok("linear".into()),
            Self::Log10 => Ok("log10".into()),
            Self::Logit => Ok("logit".into()),
            Self::Log { base } => {
                let mut table = toml_edit::InlineTable::new();
                table.insert("kind", "log".into());
                table.insert("base", base.into());
                Ok(toml_edit::Value::InlineTable(table))
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                let mut table = toml_edit::InlineTable::new();
                table.insert("kind", "symlog".into());
                table.insert("linthresh", linthresh.into());
                if linscale.to_bits() != 1.0_f64.to_bits() {
                    table.insert("linscale", linscale.into());
                }
                if base.to_bits() != 10.0_f64.to_bits() {
                    table.insert("base", base.into());
                }
                Ok(toml_edit::Value::InlineTable(table))
            }
            Self::Asinh { linear_width } => {
                let mut table = toml_edit::InlineTable::new();
                table.insert("kind", "asinh".into());
                table.insert("linear_width", linear_width.into());
                Ok(toml_edit::Value::InlineTable(table))
            }
            Self::Function(_) => Err(Error::Data(
                "AxisScale::function cannot be exported to a portable recipe".into(),
            )),
        }
    }

    pub(crate) fn from_recipe_item(item: &toml_edit::Item) -> Result<Self> {
        if let Some(name) = item.as_str() {
            return match name {
                "linear" => Ok(Self::Linear),
                "log10" => Ok(Self::Log10),
                "logit" => Ok(Self::Logit),
                other => Err(Error::Data(
                    format!("unknown axis scale name {other:?}").into(),
                )),
            };
        }
        let table = item
            .as_table_like()
            .ok_or_else(|| Error::Data("axis scale must be a string or table".into()))?;
        let kind = table
            .get("kind")
            .and_then(toml_edit::Item::as_str)
            .ok_or_else(|| Error::Data("axis scale table requires string field `kind`".into()))?;
        let num = |key: &str| -> Option<Result<f64>> {
            let entry = table.get(key)?;
            if let Some(v) = entry.as_float() {
                Some(Ok(v))
            } else if let Some(v) = entry.as_integer() {
                #[expect(clippy::cast_precision_loss, reason = "TOML integer parameter to f64")]
                Some(Ok(v as f64))
            } else {
                Some(Err(Error::Data(
                    format!("axis scale field {key:?} must be numeric").into(),
                )))
            }
        };
        let allowed: &[&str] = match kind {
            "log" => &["kind", "base"],
            "symlog" => &["kind", "linthresh", "linscale", "base"],
            "asinh" => &["kind", "linear_width"],
            other => {
                return Err(Error::Data(
                    format!("unknown axis scale kind {other:?}").into(),
                ));
            }
        };
        for (k, _) in table.iter() {
            if !allowed.contains(&k) {
                return Err(Error::Data(
                    format!("unexpected field {k:?} for axis scale kind {kind:?}").into(),
                ));
            }
        }
        match kind {
            "log" => {
                let base = num("base")
                    .ok_or_else(|| Error::Data("log scale requires `base`".into()))??;
                Self::log(base)
            }
            "symlog" => {
                let linthresh = num("linthresh")
                    .ok_or_else(|| Error::Data("symlog scale requires `linthresh`".into()))??;
                let linscale = num("linscale").transpose()?.unwrap_or(1.0);
                let base = num("base").transpose()?.unwrap_or(10.0);
                Self::symlog(linthresh, linscale, base)
            }
            "asinh" => {
                let linear_width = num("linear_width")
                    .ok_or_else(|| Error::Data("asinh scale requires `linear_width`".into()))??;
                Self::asinh(linear_width)
            }
            _ => unreachable!("checked above"),
        }
    }
}

/// Strictly open finite interval `(lower, upper)` removed from a continuous axis.
#[derive(Debug, Clone, Copy)]
pub struct AxisInterval {
    lower: f64,
    upper: f64,
}

impl PartialEq for AxisInterval {
    fn eq(&self, other: &Self) -> bool {
        self.lower.to_bits() == other.lower.to_bits()
            && self.upper.to_bits() == other.upper.to_bits()
    }
}

impl AxisInterval {
    /// Construct a finite open interval `(lower, upper)` with `lower < upper`.
    pub fn open(lower: f64, upper: f64) -> Result<Self> {
        if !lower.is_finite() || !upper.is_finite() || lower >= upper {
            return Err(Error::Data(
                format!(
                    "axis break interval must be finite with lower < upper; got ({lower}, {upper})"
                )
                .into(),
            ));
        }
        Ok(Self { lower, upper })
    }

    /// Open lower endpoint.
    #[must_use]
    pub const fn lower(self) -> f64 {
        self.lower
    }

    /// Open upper endpoint.
    #[must_use]
    pub const fn upper(self) -> f64 {
        self.upper
    }

    /// Whether `value` lies strictly inside the open interval `(lower, upper)`.
    #[must_use]
    pub fn contains_open(self, value: f64) -> bool {
        value > self.lower && value < self.upper
    }
}

/// Validate, sort and check disjointness of open axis break intervals.
pub(crate) fn normalize_breaks(breaks: &[AxisInterval], axis: &str) -> Result<Vec<AxisInterval>> {
    if breaks.is_empty() {
        return Ok(Vec::new());
    }
    let mut sorted = Vec::new();
    crate::data::source::reserve_source(&mut sorted, breaks.len())?;
    for interval in breaks {
        let _ = AxisInterval::open(interval.lower, interval.upper)?;
        sorted.push(*interval);
    }
    sorted.sort_by(|a, b| {
        a.lower
            .total_cmp(&b.lower)
            .then(a.upper.total_cmp(&b.upper))
    });
    for pair in sorted.windows(2) {
        if pair[1].lower < pair[0].upper {
            return Err(Error::Data(
                format!(
                    "{axis}: overlapping axis breaks ({}, {}) and ({}, {})",
                    pair[0].lower, pair[0].upper, pair[1].lower, pair[1].upper
                )
                .into(),
            ));
        }
    }
    Ok(sorted)
}

type BreakSegment = ((f64, f64), (f64, f64));

/// Visible segment decomposition for one axis after removing open break intervals.
#[derive(Debug, Clone)]
pub(crate) struct PiecewiseBreakMap {
    /// Scientific span in scale units and the fraction of the panel it occupies.
    visible_span: f64,
    usable: f64,
    /// Scaled `(s_lo, s_hi)` and unit output fraction `(f_lo, f_hi)` for each visible piece.
    segments: Box<[BreakSegment]>,
    /// Output unit fraction `(gap_lo, gap_hi)` for each visual gap between pieces.
    gaps: Box<[(f64, f64)]>,
}

impl PiecewiseBreakMap {
    /// Build a compressed piecewise-linear map in scaled space over `[range.0, range.1]`.
    pub(crate) fn build(
        range: (f64, f64),
        scale: &AxisScale,
        breaks: &[AxisInterval],
    ) -> Result<Option<Self>> {
        if breaks.is_empty() {
            return Ok(None);
        }
        let mut active: Vec<(f64, f64)> = Vec::new();
        for b in breaks {
            if b.upper <= range.0 || b.lower >= range.1 {
                continue;
            }
            active.push((b.lower.max(range.0), b.upper.min(range.1)));
        }
        if active.is_empty() {
            return Ok(None);
        }
        active.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut raw_pieces: Vec<(f64, f64)> = Vec::new();
        let mut cursor = range.0;
        for (blo, bhi) in active {
            if blo > cursor {
                raw_pieces.push((cursor, blo));
            }
            cursor = cursor.max(bhi);
        }
        if cursor < range.1 {
            raw_pieces.push((cursor, range.1));
        }
        if raw_pieces.is_empty() {
            return Err(Error::Data(
                "axis breaks remove the entire visible domain".into(),
            ));
        }
        let mut scaled_pieces = Vec::with_capacity(raw_pieces.len());
        let mut total_scaled = 0.0;
        for (lo, hi) in raw_pieces {
            let slo = scale.forward(lo)?;
            let shi = scale.forward(hi)?;
            let len = (shi - slo).max(0.0);
            if len > 0.0 {
                scaled_pieces.push((slo, shi));
                total_scaled += len;
            }
        }
        if scaled_pieces.is_empty() || total_scaled <= 0.0 {
            return Err(Error::Data(
                "axis breaks leave zero positive scaled length".into(),
            ));
        }
        let gap_count = scaled_pieces.len().saturating_sub(1);
        #[expect(clippy::cast_precision_loss, reason = "small number of axis breaks")]
        let total_gap = (gap_count as f64 * 0.04).min(0.35);
        #[expect(clippy::cast_precision_loss, reason = "small number of axis breaks")]
        let each_gap = if gap_count == 0 {
            0.0
        } else {
            total_gap / gap_count as f64
        };
        let usable = 1.0 - total_gap;
        let mut segments = Vec::with_capacity(scaled_pieces.len());
        let mut gaps = Vec::with_capacity(gap_count);
        let mut f_cursor = 0.0;
        for (idx, (slo, shi)) in scaled_pieces.into_iter().enumerate() {
            let width = usable * ((shi - slo) / total_scaled);
            let f_end = if idx == gap_count {
                1.0
            } else {
                f_cursor + width
            };
            segments.push(((slo, shi), (f_cursor, f_end)));
            if idx < gap_count {
                gaps.push((f_end, f_end + each_gap));
                f_cursor = f_end + each_gap;
            }
        }
        Ok(Some(Self {
            visible_span: total_scaled,
            usable,
            segments: segments.into_boxed_slice(),
            gaps: gaps.into_boxed_slice(),
        }))
    }

    /// Map a scaled value into `[0.0, 1.0]`, returning `None` inside an open gap.
    pub(crate) fn project_scaled(&self, scaled: f64) -> Option<f64> {
        let ((lo, hi), (start, end)) = self.piece_at(scaled)?;
        let span = hi - lo;
        if scaled > hi {
            return Some(end + (scaled - hi) / span.max(f64::MIN_POSITIVE) * (end - start));
        }
        let divisor = if scaled < lo {
            span.max(f64::MIN_POSITIVE)
        } else {
            span
        };
        Some(start + (scaled - lo) / divisor * (end - start))
    }

    /// The actual scaled and output intervals, including extrapolation
    /// outside the ordinary viewing window.
    pub(crate) fn piece_at(&self, scaled: f64) -> Option<BreakSegment> {
        if !scaled.is_finite() {
            return None;
        }
        let i = self.segments.partition_point(|&((_, hi), _)| hi < scaled);
        if i == self.segments.len() {
            return self.segments.last().copied();
        }
        let piece = self.segments[i];
        (i == 0 || scaled >= piece.0 .0).then_some(piece)
    }

    /// Invert a unit fraction `[0.0, 1.0]` into scaled space, returning `None` inside a visual gap.
    pub(crate) fn unproject_fraction(&self, frac: f64) -> Option<f64> {
        for &((slo, shi), (flo, fhi)) in &self.segments {
            if frac >= flo && frac <= fhi {
                let t = if (fhi - flo).abs() == 0.0 {
                    0.0
                } else {
                    (frac - flo) / (fhi - flo)
                };
                return Some(slo + t * (shi - slo));
            }
        }
        None
    }

    /// Visual gap fractions `(gap_lo, gap_hi)` in `[0, 1]` along the axis.
    pub(crate) fn gaps(&self) -> &[(f64, f64)] {
        &self.gaps
    }

    /// Total retained scientific length, excluding trimmed ends and all gaps.
    pub(crate) const fn visible_span(&self) -> f64 {
        self.visible_span
    }

    /// Extend the retained pieces' scale through gaps without adding visual gutters.
    pub(crate) fn continuous_fraction(&self, delta: f64) -> f64 {
        delta / self.visible_span * self.usable
    }

    /// A break may remove an end of the domain without creating an interior gap.
    pub(crate) fn retained_range(&self) -> (f64, f64) {
        let ((lo, _), _) = self.segments[0];
        let ((_, hi), _) = self.segments[self.segments.len() - 1];
        (lo, hi)
    }

    /// Scaled gap boundary pairs between consecutive retained pieces.
    pub(crate) fn scaled_gaps(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.segments
            .windows(2)
            .map(|pair| (pair[0].0 .1, pair[1].0 .0))
    }
}

/// A retained part of one segment. Endpoint incidence, not screen
/// coincidence, determines whether two consecutive pieces can join.
pub(crate) struct SegmentPiece<T> {
    pub points: T,
    pub from_start: bool,
    pub to_end: bool,
}

pub(crate) fn clip_polygon_axis(
    points: &[[f64; 2]],
    side: usize,
    bound: f64,
    lower: bool,
) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let Some(mut a) = points.last().copied() else {
        return out;
    };
    for &b in points {
        let inside = |p: [f64; 2]| {
            if lower {
                p[side] >= bound
            } else {
                p[side] <= bound
            }
        };
        if inside(a) != inside(b) {
            let mut p = a;
            p[side] = bound;
            let width = b[side] - a[side];
            let t = if width.is_finite() {
                (bound - a[side]) / width
            } else {
                (bound * 0.5 - a[side] * 0.5) / (b[side] * 0.5 - a[side] * 0.5)
            };
            p[1 - side] = crate::numeric::binary::lerp(a[1 - side], b[1 - side], t);
            out.push(p);
        }
        if inside(b) {
            out.push(b);
        }
        a = b;
    }
    out
}

/// Cut a source polygon at each open strip before projecting its vertices.
pub(crate) fn split_polygon_by_breaks(
    points: Vec<[f64; 2]>,
    x_breaks: &[AxisInterval],
    y_breaks: &[AxisInterval],
) -> Result<Vec<Vec<[f64; 2]>>> {
    use crate::data::source::push_source;
    let mut pieces = vec![points];
    for (axis, breaks) in [x_breaks, y_breaks].into_iter().enumerate() {
        if breaks.is_empty() {
            continue;
        }
        let mut next = Vec::new();
        for face in pieces {
            let range = face
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[axis]), hi.max(p[axis]))
                });
            for (lo, hi) in crate::coordinates::FloatingAxis::sample_varying_segments(range, breaks)
            {
                crate::operation::check()?;
                let piece =
                    clip_polygon_axis(&clip_polygon_axis(&face, axis, lo, true), axis, hi, false);
                if piece.len() >= 3 {
                    push_source(&mut next, piece)?;
                }
            }
        }
        pieces = next;
    }
    Ok(pieces)
}

struct BreakCrossing {
    parameter: SegmentParameter,
    axis: usize,
    edge: f64,
    entering: bool,
}

type Segment = [(f64, f64); 2];

/// Remove the union of both axes' open strips in source travel order.
/// Only interior crossings need a parameter. Keep originals at t=0,1.
pub(crate) fn split_segment_by_breaks(
    p0: (f64, f64),
    p1: (f64, f64),
    x_breaks: &[AxisInterval],
    y_breaks: &[AxisInterval],
) -> Result<Vec<SegmentPiece<Segment>>> {
    let axes = [(p0.0, p1.0), (p0.1, p1.1)];
    let mut crossings = Vec::new();
    let mut depth = 0;
    for (axis, breaks) in [x_breaks, y_breaks].into_iter().enumerate() {
        let (a, b) = axes[axis];
        let (lo, hi) = (a.min(b), a.max(b));
        for gap in breaks {
            if hi <= gap.lower || lo >= gap.upper {
                continue;
            }
            // Membership immediately after t=0, including departure
            // into a gap from its boundary and constant axes inside it.
            if (gap.lower..=gap.upper).contains(&a) {
                depth += 1;
            }
            for (edge, entering) in [(gap.lower, a < b), (gap.upper, a > b)] {
                if lo < edge && edge < hi {
                    let first = units(a)?;
                    crossings.push(BreakCrossing {
                        parameter: SegmentParameter::new(units(edge)? - &first, units(b)? - first),
                        axis,
                        edge,
                        entering,
                    });
                }
            }
        }
    }

    crossings.sort_unstable_by(|a, b| a.parameter.compare(&b.parameter));
    let mut pieces = Vec::new();
    let mut start = p0;
    let mut from_start = true;
    for group in crossings.chunk_by(|a, b| a.parameter.compare(&b.parameter).is_eq()) {
        // Simultaneous entry and exit leave at most an isolated point.
        // Only a transition across the union boundary ends/starts a run.
        let retained = depth == 0;
        let mut edges = [None; 2];
        for cut in group {
            edges[cut.axis] = Some(cut.edge);
            if cut.entering {
                depth += 1;
            } else {
                depth -= 1;
            }
        }
        if retained == (depth == 0) {
            continue;
        }
        let coordinate = |axis: usize| -> Result<f64> {
            if let Some(edge) = edges[axis] {
                return Ok(edge);
            }
            let (a, b) = axes[axis];
            let first = units(a)?;
            group[0]
                .parameter
                .interpolate(&first, &(units(b)? - &first))
        };
        let point = (coordinate(0)?, coordinate(1)?);
        if retained {
            if start == point {
                return Err(Error::Render(format!(
                    "axis breaks on segment {p0:?} -> {p1:?}: cannot separate distinct retained endpoints at {point:?} in binary64"
                ).into()));
            }
            pieces.push(SegmentPiece {
                points: [start, point],
                from_start,
                to_end: false,
            });
        } else {
            start = point;
            from_start = false;
        }
    }
    if depth == 0 {
        pieces.push(SegmentPiece {
            points: [start, p1],
            from_start,
            to_end: true,
        });
    }
    Ok(pieces)
}

/// Strategy for positioning minor ticks on a continuous axis.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum MinorTickKind {
    /// No minor ticks (default; preserves established 0.3 theme appearance).
    #[default]
    None,
    /// Renderer-chosen default minor ticks (log subdivisions on log scales, 2 subdivisions otherwise).
    Automatic,
    /// Equal subdivisions between adjacent major ticks (`n >= 2` produces `n - 1` interior minor ticks).
    Subdivisions(u32),
    /// Logarithmic interior subdivisions (`2..base-1` per decade/power).
    LogSubdivisions,
    /// Explicit minor tick positions in raw scientific units.
    Positions(Vec<f64>),
}

/// Configuration for axis minor ticks and optional minor tick labels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MinorTicks {
    pub(crate) kind: MinorTickKind,
    pub(crate) show_labels: bool,
    pub(crate) format: Option<Arc<NumericFormat>>,
}

/// Validated minor tick coordinates with optional original declared slot indices.
#[derive(Debug)]
pub(crate) struct GeneratedMinorTicks {
    pub(crate) positions: Vec<f64>,
    /// Original declared slots for [`MinorTicks::positions`], retained across
    /// window, open-break, major-tick, sort, and deduplication filtering.
    /// `None` for generated subdivisions whose slots are `0..positions.len()`.
    pub(crate) source_indices: Option<Vec<usize>>,
}

impl MinorTicks {
    /// Disable minor ticks.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            kind: MinorTickKind::None,
            show_labels: false,
            format: None,
        }
    }

    /// Enable automatic minor ticks (`log_subdivisions` on logarithmic scales, `2` subdivisions otherwise).
    #[must_use]
    pub const fn automatic() -> Self {
        Self {
            kind: MinorTickKind::Automatic,
            show_labels: false,
            format: None,
        }
    }

    /// Divide each adjacent major-tick interval into `count` equal sub-intervals (`count >= 2`).
    pub fn subdivisions(count: u32) -> Result<Self> {
        if !(2..=20).contains(&count) {
            return Err(Error::Data(
                format!("minor tick subdivisions must be in 2..=20; got {count}").into(),
            ));
        }
        Ok(Self {
            kind: MinorTickKind::Subdivisions(count),
            show_labels: false,
            format: None,
        })
    }

    /// Place logarithmic minor subdivisions between consecutive powers of the axis base.
    #[must_use]
    pub const fn log_subdivisions() -> Self {
        Self {
            kind: MinorTickKind::LogSubdivisions,
            show_labels: false,
            format: None,
        }
    }

    /// Place explicit finite minor tick positions in raw scientific coordinates.
    pub fn positions(values: impl IntoIterator<Item = f64>) -> Result<Self> {
        let positions: Vec<f64> = values.into_iter().collect();
        for &v in &positions {
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("minor tick positions must be finite; got {v}").into(),
                ));
            }
        }
        Ok(Self {
            kind: MinorTickKind::Positions(positions),
            show_labels: false,
            format: None,
        })
    }

    /// Toggle whether minor ticks display formatted numeric labels.
    #[must_use]
    pub const fn show_labels(mut self, visible: bool) -> Self {
        self.show_labels = visible;
        self
    }

    /// Attach or clear an explicit [`NumericFormat`] (shares the same slot as `*_minor_tick_format`).
    ///
    /// Accepts [`NumericFormat`], `Some(NumericFormat)`, or `None` to clear.
    #[must_use]
    pub fn format(mut self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.format = format.into().map(Arc::new);
        self
    }

    /// Whether minor ticks are enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        !matches!(self.kind, MinorTickKind::None)
    }

    /// Whether minor tick labels are shown.
    #[must_use]
    pub const fn labels_visible(&self) -> bool {
        self.show_labels
    }

    /// Borrow the explicit numeric format, if set.
    #[must_use]
    pub fn get_format(&self) -> Option<&NumericFormat> {
        self.format.as_deref()
    }

    /// Compute minor tick coordinates inside `[range.0, range.1]`, excluding major ticks and open breaks.
    #[expect(
        clippy::too_many_lines,
        reason = "handles automatic, uniform subdivision, log subdivision, and explicit minor ticks together"
    )]
    pub(crate) fn generate(
        &self,
        majors: &[f64],
        range: (f64, f64),
        scale: &AxisScale,
        breaks: &[AxisInterval],
    ) -> Result<GeneratedMinorTicks> {
        enum MinorSource<'a> {
            Positions(&'a [f64]),
            LogSubdivisions,
            Subdivisions(u32),
        }

        struct MinorTolerance<'a> {
            scale: &'a AxisScale,
            raw_tol: f64,
            forward_tol: Option<f64>,
        }

        impl<'a> MinorTolerance<'a> {
            fn new(lo: f64, hi: f64, scale: &'a AxisScale) -> Self {
                let raw_tol = (hi - lo).abs() * 1e-9;
                let forward_tol = scale
                    .forward(lo)
                    .ok()
                    .zip(scale.forward(hi).ok())
                    .map(|(a, b)| (b - a).abs() * 1e-9);
                Self {
                    scale,
                    raw_tol,
                    forward_tol,
                }
            }

            fn close(&self, a: f64, b: f64) -> bool {
                if let Some(ftol) = self.forward_tol {
                    if let (Ok(fa), Ok(fb)) = (self.scale.forward(a), self.scale.forward(b)) {
                        return (fa - fb).abs() <= ftol.max(1e-12 * fb.abs());
                    }
                }
                (a - b).abs() <= self.raw_tol.max(1e-12 * b.abs())
            }
        }

        const MINOR_TICK_LIMIT: usize = 4_096;
        let raw_limit = MINOR_TICK_LIMIT * 2;
        let (lo, hi) = range;
        if lo >= hi || matches!(self.kind, MinorTickKind::None) {
            return Ok(GeneratedMinorTicks {
                positions: Vec::new(),
                source_indices: matches!(self.kind, MinorTickKind::Positions(_)).then(Vec::new),
            });
        }
        let mode = match &self.kind {
            MinorTickKind::None => unreachable!("handled above"),
            MinorTickKind::Positions(values) => MinorSource::Positions(values),
            MinorTickKind::Automatic if scale.log_base().is_some() => MinorSource::LogSubdivisions,
            MinorTickKind::Automatic => MinorSource::Subdivisions(2),
            MinorTickKind::LogSubdivisions => MinorSource::LogSubdivisions,
            MinorTickKind::Subdivisions(count) => MinorSource::Subdivisions(*count),
        };
        let mut raw: Vec<(f64, usize)> = Vec::new();
        let mut tolerance = None;
        match mode {
            MinorSource::Positions(values) => {
                if !values.is_empty() {
                    let tol = MinorTolerance::new(lo, hi, scale);
                    for (source_index, &v) in values.iter().enumerate() {
                        crate::operation::check()?;
                        if v >= lo
                            && v <= hi
                            && !breaks.iter().any(|b| b.contains_open(v))
                            && !majors.iter().any(|m| tol.close(v, *m))
                        {
                            if raw.len() == raw.capacity() {
                                let additional = raw.len().max(1).min(values.len() - source_index);
                                crate::data::source::reserve_source(&mut raw, additional)?;
                            }
                            raw.push((v, source_index));
                        }
                    }
                    tolerance = Some(tol);
                }
            }
            MinorSource::LogSubdivisions => {
                let base = scale.log_base().ok_or_else(|| {
                    Error::Data(
                        "MinorTicks::log_subdivisions requires a logarithmic axis scale".into(),
                    )
                })?;
                if !base.is_finite() || base <= 1.0 {
                    return Err(Error::Data(
                        "MinorTicks::log_subdivisions requires a finite log base > 1".into(),
                    ));
                }
                let flo = scale.forward(lo)?;
                let fhi = scale.forward(hi)?;
                #[expect(clippy::cast_possible_truncation, reason = "bounded log exponent")]
                let k_min = flo.floor() as i32;
                #[expect(clippy::cast_possible_truncation, reason = "bounded log exponent")]
                let k_max = fhi.ceil() as i32;
                let max_sub = base.floor();
                if max_sub > 2.0 {
                    for k in k_min..=k_max {
                        crate::operation::check()?;
                        let power = base.powi(k);
                        if !power.is_finite() {
                            continue;
                        }
                        let mut m = 2_u64;
                        loop {
                            crate::operation::check()?;
                            #[expect(
                                clippy::cast_precision_loss,
                                reason = "guarded by raw_limit early exit before precision matters"
                            )]
                            let mf = m as f64;
                            if mf >= max_sub {
                                break;
                            }
                            let v = mf * power;
                            if v.is_finite()
                                && v > lo
                                && v < hi
                                && !breaks.iter().any(|b| b.contains_open(v))
                            {
                                if raw.len() >= raw_limit {
                                    return Err(Error::Data(
                                        format!(
                                            "minor tick generation exceeded limit {MINOR_TICK_LIMIT}"
                                        )
                                        .into(),
                                    ));
                                }
                                if raw.len() == raw.capacity() {
                                    let additional = raw.len().max(1).min(raw_limit - raw.len());
                                    crate::data::source::reserve_source(&mut raw, additional)?;
                                }
                                raw.push((v, 0));
                            }
                            if v >= hi {
                                break;
                            }
                            let Some(next_m) = m.checked_add(1) else {
                                break;
                            };
                            m = next_m;
                        }
                    }
                }
            }
            MinorSource::Subdivisions(count) => {
                let flo = scale.forward(lo)?;
                let fhi = scale.forward(hi)?;
                let mut sorted: Vec<f64> = Vec::new();
                for &v in majors {
                    crate::operation::check()?;
                    if v.is_finite() {
                        if sorted.len() == sorted.capacity() {
                            let additional = sorted.len().max(1).min(majors.len() - sorted.len());
                            crate::data::source::reserve_source(&mut sorted, additional)?;
                        }
                        sorted.push(v);
                    }
                }
                crate::data::source::sort_source_by(&mut sorted, f64::total_cmp)?;
                sorted.dedup_by(|a, b| (*a - *b).abs() == 0.0);
                if sorted.len() >= 2 {
                    let step_f = scale.forward(sorted[1])? - scale.forward(sorted[0])?;
                    // Extend one interval below first and above last major tick so edges get minor ticks too.
                    let mut anchors = Vec::new();
                    crate::data::source::reserve_source(&mut anchors, sorted.len() + 2)?;
                    if let Ok(prev) = scale.inverse(scale.forward(sorted[0])? - step_f) {
                        anchors.push(prev);
                    }
                    anchors.extend_from_slice(&sorted);
                    if let Some(&last) = sorted.last() {
                        if let Ok(next) = scale.inverse(scale.forward(last)? + step_f) {
                            anchors.push(next);
                        }
                    }
                    let f_min = flo.min(fhi);
                    let f_max = flo.max(fhi);
                    for pair in anchors.windows(2) {
                        crate::operation::check()?;
                        let Ok(a) = scale.forward(pair[0]) else {
                            continue;
                        };
                        let Ok(b) = scale.forward(pair[1]) else {
                            continue;
                        };
                        let span = b - a;
                        if span.abs() == 0.0 || !span.is_finite() {
                            continue;
                        }
                        let t0 = ((f_min - a) / span).min((f_max - a) / span).clamp(0.0, 1.0);
                        let t1 = ((f_min - a) / span).max((f_max - a) / span).clamp(0.0, 1.0);
                        #[expect(
                            clippy::cast_possible_truncation,
                            clippy::cast_sign_loss,
                            reason = "t0/t1 clamped to [0, 1] scaled by u32 count"
                        )]
                        let i_start = ((t0 * f64::from(count)).floor() as u32).max(1);
                        #[expect(
                            clippy::cast_possible_truncation,
                            clippy::cast_sign_loss,
                            reason = "t0/t1 clamped to [0, 1] scaled by u32 count"
                        )]
                        let i_end =
                            ((t1 * f64::from(count)).ceil() as u32).min(count.saturating_sub(1));
                        for i in i_start..=i_end {
                            crate::operation::check()?;
                            let f = a + span * (f64::from(i) / f64::from(count));
                            if let Ok(v) = scale.inverse(f) {
                                if v >= lo
                                    && v <= hi
                                    && !breaks.iter().any(|brk| brk.contains_open(v))
                                {
                                    if raw.len() >= raw_limit {
                                        return Err(Error::Data(
                                            format!(
                                                "minor tick generation exceeded limit {MINOR_TICK_LIMIT}"
                                            )
                                            .into(),
                                        ));
                                    }
                                    if raw.len() == raw.capacity() {
                                        let additional =
                                            raw.len().max(1).min(raw_limit - raw.len());
                                        crate::data::source::reserve_source(&mut raw, additional)?;
                                    }
                                    raw.push((v, 0));
                                }
                            }
                        }
                    }
                }
            }
        }
        let tol = tolerance.unwrap_or_else(|| MinorTolerance::new(lo, hi, scale));
        if !matches!(mode, MinorSource::Positions(_)) {
            raw.retain(|&(v, _)| !majors.iter().any(|m| tol.close(v, *m)));
        }
        crate::data::source::sort_source_by(&mut raw, |a, b| {
            a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1))
        })?;
        raw.dedup_by(|later, kept| tol.close(later.0, kept.0));
        if raw.len() > MINOR_TICK_LIMIT {
            return Err(Error::Data(
                format!(
                    "minor tick generation produced {} ticks, exceeding limit {MINOR_TICK_LIMIT}",
                    raw.len()
                )
                .into(),
            ));
        }
        let positions = crate::data::source::collect_source(raw.iter().map(|&(v, _)| Ok(v)))?;
        let source_indices = if matches!(mode, MinorSource::Positions(_)) {
            Some(crate::data::source::collect_source(
                raw.into_iter().map(|(_, index)| Ok(index)),
            )?)
        } else {
            None
        };
        Ok(GeneratedMinorTicks {
            positions,
            source_indices,
        })
    }

    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<()> {
        match &self.kind {
            MinorTickKind::None => round.observe_count(0)?,
            MinorTickKind::Automatic => round.observe_count(1)?,
            MinorTickKind::Subdivisions(n) => {
                round.observe_count(2)?;
                round.observe_count(*n as usize)?;
            }
            MinorTickKind::LogSubdivisions => round.observe_count(3)?,
            MinorTickKind::Positions(vals) => {
                round.observe_count(4)?;
                round.observe_count(vals.len())?;
                for &v in vals {
                    round.observe_number(v)?;
                }
            }
        }
        round.observe_count(usize::from(self.show_labels))
    }

    pub(crate) fn schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "kind": { "type": "string", "enum": ["none", "automatic", "subdivisions", "log_subdivisions", "positions"] },
                "count": { "type": "integer", "minimum": 2, "maximum": 20 },
                "positions": { "type": "array", "items": { "type": "number" } },
                "show_labels": { "type": "boolean" }
            }
        })
    }

    pub(crate) fn recipe_value(&self) -> toml_edit::Value {
        let mut table = toml_edit::InlineTable::new();
        match &self.kind {
            MinorTickKind::None => {
                table.insert("kind", "none".into());
            }
            MinorTickKind::Automatic => {
                table.insert("kind", "automatic".into());
            }
            MinorTickKind::Subdivisions(count) => {
                table.insert("kind", "subdivisions".into());
                table.insert("count", i64::from(*count).into());
            }
            MinorTickKind::LogSubdivisions => {
                table.insert("kind", "log_subdivisions".into());
            }
            MinorTickKind::Positions(vals) => {
                table.insert("kind", "positions".into());
                let mut arr = toml_edit::Array::new();
                for &v in vals {
                    arr.push(v);
                }
                table.insert("positions", toml_edit::Value::Array(arr));
            }
        }
        if self.show_labels {
            table.insert("show_labels", true.into());
        }
        toml_edit::Value::InlineTable(table)
    }

    pub(crate) fn from_recipe_item(item: &toml_edit::Item) -> Result<Self> {
        let table = item
            .as_table_like()
            .ok_or_else(|| Error::Data("minor_ticks must be a table".into()))?;
        let kind_item = table
            .get("kind")
            .ok_or_else(|| Error::Data("minor_ticks requires string `kind`".into()))?;
        let kind = kind_item
            .as_str()
            .ok_or_else(|| Error::Data("minor_ticks `kind` must be a string".into()))?;
        let allowed: &[&str] = match kind {
            "none" | "automatic" | "log_subdivisions" => &["kind", "show_labels"],
            "subdivisions" => &["kind", "count", "show_labels"],
            "positions" => &["kind", "positions", "show_labels"],
            other => {
                return Err(Error::Data(
                    format!("unknown minor_ticks kind {other:?}").into(),
                ));
            }
        };
        for (k, _) in table.iter() {
            if !allowed.contains(&k) {
                return Err(Error::Data(
                    format!("unknown field {k:?} for minor_ticks kind {kind:?}").into(),
                ));
            }
        }
        let mut out = match kind {
            "none" => Self::none(),
            "automatic" => Self::automatic(),
            "log_subdivisions" => Self::log_subdivisions(),
            "subdivisions" => {
                let count = table
                    .get("count")
                    .and_then(toml_edit::Item::as_integer)
                    .ok_or_else(|| {
                        Error::Data("subdivisions minor_ticks requires integer `count`".into())
                    })?;
                let count = u32::try_from(count)
                    .map_err(|_| Error::Data("minor_ticks count out of range".into()))?;
                Self::subdivisions(count)?
            }
            "positions" => {
                let arr = table
                    .get("positions")
                    .and_then(toml_edit::Item::as_array)
                    .ok_or_else(|| {
                        Error::Data("positions minor_ticks requires array `positions`".into())
                    })?;
                let mut vals = Vec::with_capacity(arr.len());
                for v in arr {
                    if let Some(f) = v.as_float() {
                        vals.push(f);
                    } else if let Some(i) = v.as_integer() {
                        #[expect(clippy::cast_precision_loss, reason = "TOML integer tick to f64")]
                        vals.push(i as f64);
                    } else {
                        return Err(Error::Data("minor_ticks positions must be numeric".into()));
                    }
                }
                Self::positions(vals)?
            }
            _ => unreachable!("checked above"),
        };
        if let Some(show_item) = table.get("show_labels") {
            let show = show_item
                .as_bool()
                .ok_or_else(|| Error::Data("minor_ticks `show_labels` must be a boolean".into()))?;
            out.show_labels = show;
        }
        Ok(out)
    }
}

/// Data-to-pixel aspect ratio constraint for a 2D plot panel.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub enum Aspect {
    /// Fill the allocated panel rectangle freely (default).
    #[default]
    Auto,
    /// One scaled y unit occupies the exact same CSS pixel length as one scaled x unit (`ratio = 1.0`).
    Equal,
    /// One scaled y unit occupies `ratio` times the CSS pixel length of one scaled x unit (`ratio > 0`).
    Ratio(f64),
}

impl PartialEq for Aspect {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Auto, Self::Auto) | (Self::Equal, Self::Equal) => true,
            (Self::Ratio(a), Self::Ratio(b)) => a.to_bits() == b.to_bits(),
            _ => false,
        }
    }
}

impl Aspect {
    /// Construct a finite strictly positive explicit aspect ratio (`y_px_per_unit / x_px_per_unit`).
    pub fn ratio(value: f64) -> Result<Self> {
        if !value.is_finite() || value <= 0.0 {
            return Err(Error::Data(
                format!("aspect ratio must be finite and strictly positive; got {value}").into(),
            ));
        }
        if value.to_bits() == 1.0_f64.to_bits() {
            Ok(Self::Equal)
        } else {
            Ok(Self::Ratio(value))
        }
    }

    /// Return the numeric ratio `y_scale / x_scale`, or `None` for [`Self::Auto`].
    #[must_use]
    pub const fn numeric_ratio(self) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::Equal => Some(1.0),
            Self::Ratio(r) => Some(r),
        }
    }

    /// Constrain and center `pixel_box = (x0, x1, y0, y1)` within the allocated area
    /// so `(height / dy) / (width / dx) == ratio`.
    #[must_use]
    pub(crate) fn apply_to_box(
        self,
        pixel_box: (f64, f64, f64, f64),
        dx: f64,
        dy: f64,
    ) -> (f64, f64, f64, f64) {
        let Some(ratio) = self.numeric_ratio() else {
            return pixel_box;
        };
        if !dx.is_finite() || !dy.is_finite() || dx <= 0.0 || dy <= 0.0 {
            return pixel_box;
        }
        let (x0, x1, y0, y1) = pixel_box;
        let width = x1 - x0;
        let height = y1 - y0;
        if width <= 0.0 || height <= 0.0 {
            return pixel_box;
        }
        let desired_h_over_w = ratio * (dy / dx);
        let (new_w, new_h) = if height / width > desired_h_over_w {
            (width, width * desired_h_over_w)
        } else {
            (height / desired_h_over_w, height)
        };
        let cx = 0.5 * (x0 + x1);
        let cy = 0.5 * (y0 + y1);
        (
            cx - 0.5 * new_w,
            cx + 0.5 * new_w,
            cy - 0.5 * new_h,
            cy + 0.5 * new_h,
        )
    }

    pub(crate) fn schema() -> serde_json::Value {
        serde_json::json!({
            "oneOf": [
                { "type": "string", "enum": ["auto", "equal"] },
                { "type": "number", "exclusiveMinimum": 0.0 }
            ]
        })
    }

    pub(crate) fn recipe_value(self) -> toml_edit::Value {
        match self {
            Self::Auto => "auto".into(),
            Self::Equal => "equal".into(),
            Self::Ratio(r) => r.into(),
        }
    }

    pub(crate) fn from_recipe_item(item: &toml_edit::Item) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "auto" => Ok(Self::Auto),
                "equal" => Ok(Self::Equal),
                other => Err(Error::Data(format!("unknown aspect {other:?}").into())),
            };
        }
        if let Some(f) = item.as_float() {
            return Self::ratio(f);
        }
        if let Some(i) = item.as_integer() {
            #[expect(
                clippy::cast_precision_loss,
                reason = "TOML integer aspect ratio to f64"
            )]
            return Self::ratio(i as f64);
        }
        Err(Error::Data(
            "aspect must be 'auto', 'equal', or a positive number".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logarithmic_axes_require_increasing_transforms() -> Result<()> {
        for base in [0.5, 1.0, f64::INFINITY, f64::NAN] {
            assert!(AxisScale::log(base).is_err());
            assert!(AxisScale::symlog(1., 1., base).is_err());
            for scale in [
                AxisScale::Log { base },
                AxisScale::SymLog {
                    linthresh: 1.,
                    linscale: 1.,
                    base,
                },
            ] {
                assert!(scale.validate_range((1., 4.), "x").is_err());
                assert!(scale.inverse(1.).is_err());
                assert!(scale.automatic_ticks((1., 4.), 5).is_err());
                assert!(scale.recipe_value().is_err());
            }
        }
        // The axis convention stretches the center by 1/(1 - 1/base).
        let scale = AxisScale::symlog(2., 1.5, 2.)?;
        for (x, expected) in [(-4., -4.), (-2., -3.), (0., 0.), (2., 3.), (4., 4.)] {
            assert!((scale.forward(x)? - expected).abs() < 1e-12);
            assert!((scale.inverse(expected)? - x).abs() < 1e-12);
        }
        Ok(())
    }

    #[test]
    fn nonlinear_scales_invert_accurately_and_reject_singularities() {
        let log2 = AxisScale::log(2.0).unwrap();
        assert!((log2.forward(8.0).unwrap() - 3.0).abs() < 1e-12);
        assert!((log2.inverse(3.0).unwrap() - 8.0).abs() < 1e-12);
        assert!(log2.forward(0.0).is_err());
        assert!(log2.forward(-1.0).is_err());
        assert_eq!(AxisScale::log(10.0).unwrap(), AxisScale::Log10);

        let symlog = AxisScale::symlog(1.0, 1.0, 10.0).unwrap();
        for x in [-100.0, -10.0, -1.0, -0.25, 0.0, 0.25, 1.0, 10.0, 100.0] {
            let y = symlog.forward(x).unwrap();
            let back = symlog.inverse(y).unwrap();
            assert!((back - x).abs() < 1e-10, "symlog mismatch for {x}: {back}");
        }

        let asinh = AxisScale::asinh(2.0).unwrap();
        assert!((asinh.forward(1.5).unwrap() - std::f64::consts::LN_2).abs() < 1e-12);
        for x in [-50.0, 0.0, 50.0] {
            let back = asinh.inverse(asinh.forward(x).unwrap()).unwrap();
            assert!((back - x).abs() < 1e-10);
        }

        let logit = AxisScale::logit();
        assert!((logit.forward(0.8).unwrap() - 2. * std::f64::consts::LN_2).abs() < 1e-12);
        for p in [0.001, 0.5, 0.999] {
            let back = logit.inverse(logit.forward(p).unwrap()).unwrap();
            assert!((back - p).abs() < 1e-12);
        }
        assert!(logit.forward(0.0).is_err());
        assert!(logit.forward(1.0).is_err());
        assert!(logit.forward(-0.1).is_err());
        assert!(logit.forward(1.1).is_err());

        let sqrt = AxisScale::function(|x| Ok(x.sqrt()), |y| Ok(y * y));
        assert!((sqrt.forward(9.0).unwrap() - 3.0).abs() < 1e-12);
        assert!((sqrt.inverse(3.0).unwrap() - 9.0).abs() < 1e-12);
        assert!(sqrt.recipe_value().is_err());
    }

    #[test]
    fn break_splitting_matches_spec_counterexample() {
        let brk = AxisInterval::open(0.5, 1.5).unwrap();
        let parts: Vec<_> = split_segment_by_breaks((0.0, 1.0), (2.0, 5.0), &[brk], &[])
            .unwrap()
            .into_iter()
            .map(|piece| piece.points)
            .collect();
        assert_eq!(parts.len(), 2);
        assert!((parts[0][0].0 - 0.0).abs() < 1e-12 && (parts[0][0].1 - 1.0).abs() < 1e-12);
        assert!((parts[0][1].0 - 0.5).abs() < 1e-12 && (parts[0][1].1 - 2.0).abs() < 1e-12);
        assert!((parts[1][0].0 - 1.5).abs() < 1e-12 && (parts[1][0].1 - 4.0).abs() < 1e-12);
        assert!((parts[1][1].0 - 2.0).abs() < 1e-12 && (parts[1][1].1 - 5.0).abs() < 1e-12);
    }

    #[test]
    fn break_splitting_preserves_common_edges_in_reverse_and_original_incidence() -> Result<()> {
        let x = [AxisInterval::open(4., 8.)?, AxisInterval::open(25., 31.)?];
        let y = [AxisInterval::open(16., 28.)?];
        let parts = split_segment_by_breaks((39., -0.), (0., 78.), &x, &y)?;
        assert_eq!(parts.len(), 3);
        assert!(parts[0].from_start && !parts[0].to_end);
        assert_eq!(parts[0].points[0].1.to_bits(), (-0_f64).to_bits());
        assert_eq!(parts[0].points[1], (31., 16.));
        assert_eq!(parts[1].points, [(25., 28.), (8., 62.)]);
        assert_eq!(parts[2].points, [(4., 70.), (0., 78.)]);
        assert!(!parts[2].from_start && parts[2].to_end);

        // Leaving a boundary into the gap retains no isolated endpoint.
        assert!(split_segment_by_breaks((25., 0.), (31., 1.), &x, &[])?.is_empty());
        let edge = (25., 0.);
        let duplicate = split_segment_by_breaks(edge, edge, &x, &[])?;
        assert_eq!(duplicate.len(), 1);
        assert!(duplicate[0].from_start && duplicate[0].to_end);
        assert!(split_segment_by_breaks((26., 0.), (26., 1.), &x, &[])?.is_empty());
        Ok(())
    }

    #[test]
    fn break_splitting_separates_real_short_runs_from_contacts() -> Result<()> {
        let split = |start_y, edge| {
            split_segment_by_breaks(
                (0., start_y),
                (39., 39.),
                &[AxisInterval::open(10., 25.)?],
                &[AxisInterval::open(edge, 31.)?],
            )
        };
        assert_eq!(split(0., 25.)?.len(), 2);
        // These two different edges have identical rounded t = edge / 39.
        let next = 25_f64.next_up();
        let parts = split(0., next)?;
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1].points, [(25., 25.), (next, next)]);
        // A smaller separation survives exact ordering, but both endpoints
        // now round to (25,25). Do not silently turn the run into contact.
        let error = split(-f64::EPSILON, 25.).err().unwrap().to_string();
        assert!(
            error.contains("cannot separate") && error.contains("binary64"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn aspect_equal_constrains_and_centers_pixel_box() {
        let constrained = Aspect::Equal.apply_to_box((0.0, 200.0, 0.0, 100.0), 10.0, 10.0);
        assert!((constrained.0 - 50.0).abs() < 1e-12);
        assert!((constrained.1 - 150.0).abs() < 1e-12);
        assert!((constrained.2 - 0.0).abs() < 1e-12);
        assert!((constrained.3 - 100.0).abs() < 1e-12);
    }

    #[test]
    fn symlog_auto_ticks_span_beyond_1e16_without_fixed_cap() {
        let scale = AxisScale::symlog(1.0, 1.0, 10.0).unwrap();
        let ticks = scale.automatic_ticks((-1e24, 1e24), 7).unwrap();
        assert!(
            ticks.iter().any(|v| v.abs() >= 1e20),
            "expected symlog ticks beyond legacy 1e16 cap, got {ticks:?}"
        );
        assert!(ticks.iter().any(|&v| v < -1e18));
        assert!(ticks.iter().any(|&v| v > 1e18));
    }

    #[test]
    fn minor_log_subdivisions_preserve_base_above_16_and_reject_runaway_counts_early() {
        let base20 = AxisScale::log(20.0).unwrap();
        let minor = MinorTicks::log_subdivisions()
            .generate(&[1.0, 20.0], (1.0, 20.0), &base20, &[])
            .unwrap()
            .positions;
        assert_eq!(minor.len(), 18, "base-20 decade should yield 2..=19");
        assert!((minor.last().copied().unwrap() - 19.0).abs() < 1e-12);

        let base10 = AxisScale::log(10.0).unwrap();
        let ok_wide = MinorTicks::log_subdivisions()
            .generate(&[1.0, 1e40], (1.0, 1e40), &base10, &[])
            .unwrap()
            .positions;
        assert_eq!(ok_wide.len(), 40 * 8);

        let huge_base = AxisScale::log(100_000.0).unwrap();
        let err = MinorTicks::log_subdivisions()
            .generate(&[1.0, 100_000.0], (1.0, 100_000.0), &huge_base, &[])
            .unwrap_err();
        assert!(err.to_string().contains("4096"), "unexpected error: {err}");

        let lin = AxisScale::linear();
        let dense_majors: Vec<f64> = (0..500).map(f64::from).collect();
        let sub_err = MinorTicks::subdivisions(20)
            .unwrap()
            .generate(&dense_majors, (0.0, 499.0), &lin, &[])
            .unwrap_err();
        assert!(
            sub_err.to_string().contains("4096"),
            "unexpected error: {sub_err}"
        );
    }

    #[test]
    fn minor_positions_preserve_declared_slots_and_honor_cancellation() {
        let minor = MinorTicks::positions([0.5, 1.0, 980.0, 33.0, 2.0, 2.0, 11_000.0]).unwrap();
        let brk = [AxisInterval::open(11.0, 800.0).unwrap()];
        let generated = minor
            .generate(&[1.0, 10_000.0], (1.0, 10_000.0), &AxisScale::Log10, &brk)
            .unwrap();
        assert_eq!(generated.positions, vec![2.0, 980.0]);
        assert_eq!(generated.source_indices, Some(vec![4, 2]));

        let token = crate::operation::CancelToken::new();
        let cancel = token.clone();
        let cancelling_scale = AxisScale::function(
            move |x| {
                cancel.cancel();
                Ok(x)
            },
            Ok,
        );
        let options = crate::operation::OperationOptions::default().cancellation(token);
        let cancelled = crate::operation::run(&options, || {
            minor.generate(&[1.0], (1.0, 10_000.0), &cancelling_scale, &brk)
        });
        assert!(matches!(cancelled, Err(Error::Cancelled)));
    }
}
