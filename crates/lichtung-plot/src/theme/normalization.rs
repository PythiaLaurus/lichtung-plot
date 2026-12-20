//! Scalar color-scale normalizations and out-of-range/missing extreme colors (`22`).

use std::fmt;
use std::panic::{AssertUnwindSafe, RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

use crate::numeric::mapping::linear_fraction;
use crate::{Error, Result};

use super::Color;

/// Explicit color overrides for values below domain (`under`), above domain (`over`),
/// and missing observations (`missing`).
///
/// Finite values inside the normalization's mathematical domain but outside the exact
/// color domain select `under` / `over` when provided (otherwise saturating to endpoints).
/// Domain-invalid values such as non-positive inputs under [`Normalization::log`] are
/// always errors, never coerced to `under`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColorExtremes {
    /// Color for finite in-math-domain values strictly below `domain.minimum`.
    pub under: Option<Color>,
    /// Color for finite in-math-domain values strictly above `domain.maximum`.
    pub over: Option<Color>,
    /// Color for missing (`None`) observations.
    pub missing: Option<Color>,
}

impl ColorExtremes {
    /// Construct empty (saturating endpoints, caller default missing) extremes.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            under: None,
            over: None,
            missing: None,
        }
    }

    /// Construct with explicit optional `under`, `over`, and `missing` colors.
    #[must_use]
    pub const fn with(under: Option<Color>, over: Option<Color>, missing: Option<Color>) -> Self {
        Self {
            under,
            over,
            missing,
        }
    }

    /// Whether all three overrides are unset.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.under.is_none() && self.over.is_none() && self.missing.is_none()
    }
}

type NormFn = dyn Fn(f64) -> Result<f64> + Send + Sync;

/// Opaque user-supplied forward/inverse scalar normalization callback (`22`).
///
/// Non-portable: cannot be serialized into a TOML recipe.
#[derive(Clone)]
pub struct CustomNormalization {
    forward: Arc<AssertUnwindSafe<Box<NormFn>>>,
    inverse: Arc<AssertUnwindSafe<Box<NormFn>>>,
}

impl UnwindSafe for CustomNormalization {}
impl RefUnwindSafe for CustomNormalization {}

impl fmt::Debug for CustomNormalization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomNormalization")
            .finish_non_exhaustive()
    }
}

impl PartialEq for CustomNormalization {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.forward, &other.forward) && Arc::ptr_eq(&self.inverse, &other.inverse)
    }
}
impl Eq for CustomNormalization {}

impl std::hash::Hash for CustomNormalization {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.forward), state);
        std::ptr::hash(Arc::as_ptr(&self.inverse), state);
    }
}

impl CustomNormalization {
    /// Construct from thread-safe forward and inverse functions.
    pub fn new(
        forward: impl Fn(f64) -> Result<f64> + Send + Sync + 'static,
        inverse: impl Fn(f64) -> Result<f64> + Send + Sync + 'static,
    ) -> Self {
        Self {
            forward: Arc::new(AssertUnwindSafe(Box::new(forward))),
            inverse: Arc::new(AssertUnwindSafe(Box::new(inverse))),
        }
    }

    /// Evaluate the forward transform, rejecting non-finite outputs.
    pub fn apply(&self, x: f64) -> Result<f64> {
        let y = (self.forward.0)(x)?;
        if !y.is_finite() {
            return Err(Error::Data(
                format!("custom normalization forward({x}) returned non-finite value {y}").into(),
            ));
        }
        Ok(y)
    }

    /// Evaluate the inverse transform, rejecting non-finite outputs.
    pub fn invert(&self, y: f64) -> Result<f64> {
        let x = (self.inverse.0)(y)?;
        if !x.is_finite() {
            return Err(Error::Data(
                format!("custom normalization inverse({y}) returned non-finite value {x}").into(),
            ));
        }
        Ok(x)
    }
}

/// Scalar domain-to-gradient normalization strategy (`22`).
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub enum Normalization {
    /// Standard linear normalization `(x - lo) / (hi - lo)`.
    #[default]
    Linear,
    /// Logarithmic normalization in the given positive base (`base != 1.0`).
    /// Non-positive inputs (`x <= 0.0`) fail with `Error::Data` (never `under`).
    Log {
        /// Positive logarithm base (`base > 0`, `base != 1`).
        base: f64,
    },
    /// Symmetric logarithm with a linear zone `[-linthresh, +linthresh]`.
    SymLog {
        /// Half-width of the linear central zone (`> 0`).
        linthresh: f64,
        /// Visual stretch factor for the linear zone (`> 0`, default `1.0`).
        linscale: f64,
        /// Finite logarithm base (`> 1`, default `10.0`).
        base: f64,
    },
    /// Inverse hyperbolic sine normalization `asinh(x / linear_width)`.
    Asinh {
        /// Scale controlling linear-to-log transition (`> 0`).
        linear_width: f64,
    },
    /// Power-law normalization `sign(t) * |t|^gamma` over `[lo, hi]` (`gamma > 0`).
    Power {
        /// Positive exponent.
        gamma: f64,
    },
    /// Two-slope piecewise-linear normalization pinning `vcenter` to `0.5`.
    TwoSlope {
        /// Exact finite center inside `[lo, hi]`.
        vcenter: f64,
    },
    /// Strictly monotonic piecewise-linear control points `(values[i] -> positions[i] in [0, 1])`.
    ControlPoints {
        /// Strictly ascending finite data values (`len >= 2`).
        values: Arc<[f64]>,
        /// Strictly ascending finite gradient positions in `[0, 1]` (`len == values.len()`).
        positions: Arc<[f64]>,
    },
    /// Periodic wrap modulo `period` starting at `start`: `((x - start) mod period) / period`.
    Cyclic {
        /// Cycle origin.
        start: f64,
        /// Positive cycle period (`> 0`).
        period: f64,
    },
    /// Discrete ordered bins without a unique continuous inverse (`BoundaryNorm`).
    Binned {
        /// Strictly ascending finite bin boundaries (`len >= 2`, defining `len - 1` bins).
        boundaries: Arc<[f64]>,
        /// If `false` (default): `[b_k, b_{k+1})` with last bin `[b_{n-1}, b_n]`.
        /// If `true`: `(b_k, b_{k+1}]` with first bin `[b_0, b_1]`.
        right_closed: bool,
    },
    /// Non-portable user-supplied forward/inverse normalization callbacks (`FuncNorm`).
    Function(CustomNormalization),
}

impl Eq for Normalization {}

/// Result of classifying and normalizing a single scalar observation against `domain`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum NormalizedSample {
    /// Inside domain with normalized fraction `t` in `[0, 1]` (or discrete bin fraction).
    Fraction(f64),
    /// Strictly below domain (valid in the normalization's mathematical domain).
    Under,
    /// Strictly above domain (valid in the normalization's mathematical domain).
    Over,
    /// Missing (`None`) input.
    Missing,
}

impl Normalization {
    /// Standard linear normalization.
    #[must_use]
    pub const fn linear() -> Self {
        Self::Linear
    }

    /// Logarithmic normalization with finite `base > 0`, `base != 1`.
    /// A base below one gives decreasing scalar logs; the normalized
    /// fraction still increases from the low to the high domain endpoint.
    pub fn log(base: f64) -> Result<Self> {
        let norm = Self::Log { base };
        norm.validate_log_parameters()?;
        Ok(norm)
    }

    /// Symmetric log normalization with finite `base > 1` and finite,
    /// positive `linthresh` and `linscale`. At `±linthresh` the linear
    /// center meets the logarithmic branches at `±linscale`.
    pub fn symlog(linthresh: f64, linscale: f64, base: f64) -> Result<Self> {
        let norm = Self::SymLog {
            linthresh,
            linscale,
            base,
        };
        norm.validate_log_parameters()?;
        Ok(norm)
    }

    // Rust callers can also construct the public variants directly.
    pub(crate) fn validate_log_parameters(&self) -> Result<()> {
        match *self {
            Self::Log { base } => {
                if !base.is_finite() || base <= 0.0 || base.to_bits() == 1.0_f64.to_bits() {
                    return Err(Error::Data(
                        format!("log normalization base must be finite, > 0, and != 1; got {base}")
                            .into(),
                    ));
                }
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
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
                // A decreasing wing would fold back over the increasing center.
                if !base.is_finite() || base <= 1.0 {
                    return Err(Error::Data(
                        format!("symlog base must be finite and > 1; got {base}").into(),
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Inverse hyperbolic sine normalization (`linear_width > 0`).
    pub fn asinh(linear_width: f64) -> Result<Self> {
        if !linear_width.is_finite() || linear_width <= 0.0 {
            return Err(Error::Data(
                format!("asinh linear_width must be finite and > 0; got {linear_width}").into(),
            ));
        }
        Ok(Self::Asinh { linear_width })
    }

    /// Power-law normalization (`gamma > 0`).
    pub fn power(gamma: f64) -> Result<Self> {
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(Error::Data(
                format!("power normalization gamma must be finite and > 0; got {gamma}").into(),
            ));
        }
        Ok(Self::Power { gamma })
    }

    /// Two-slope normalization centered at finite `vcenter`.
    pub fn two_slope(vcenter: f64) -> Result<Self> {
        if !vcenter.is_finite() {
            return Err(Error::Data(
                format!("two_slope vcenter must be finite; got {vcenter}").into(),
            ));
        }
        Ok(Self::TwoSlope {
            vcenter: if vcenter == 0.0 { 0.0 } else { vcenter },
        })
    }

    /// Strictly monotonic piecewise-linear control points `(data_value, gradient_position)`.
    pub fn control_points(points: impl IntoIterator<Item = (f64, f64)>) -> Result<Self> {
        let mut values = Vec::new();
        let mut positions = Vec::new();
        for (v, p) in points {
            if !v.is_finite() || !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(Error::Data(
                    "control_points require finite values and positions in [0, 1]".into(),
                ));
            }
            values.push(if v == 0.0 { 0.0 } else { v });
            positions.push(if p == 0.0 { 0.0 } else { p });
        }
        if values.len() < 2
            || values.windows(2).any(|w| w[0] >= w[1])
            || positions.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(Error::Data(
                "control_points require at least 2 strictly ascending values and positions".into(),
            ));
        }
        Ok(Self::ControlPoints {
            values: values.into(),
            positions: positions.into(),
        })
    }

    /// Cyclic wrap normalization modulo `period > 0` from `start`.
    pub fn cyclic(start: f64, period: f64) -> Result<Self> {
        if !start.is_finite() || !period.is_finite() || period <= 0.0 {
            return Err(Error::Data(
                format!("cyclic normalization requires finite start and period > 0; got ({start}, {period})")
                    .into(),
            ));
        }
        Ok(Self::Cyclic {
            start: if start == 0.0 { 0.0 } else { start },
            period,
        })
    }

    /// Discrete boundary normalization (`len >= 2`, strictly ascending finite boundaries).
    pub fn binned(boundaries: impl IntoIterator<Item = f64>, right_closed: bool) -> Result<Self> {
        let mut bounds: Vec<f64> = boundaries
            .into_iter()
            .map(|b| if b == 0.0 { 0.0 } else { b })
            .collect();
        if bounds.len() < 2
            || bounds.iter().any(|b| !b.is_finite())
            || bounds.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(Error::Data(
                "binned normalization requires at least 2 strictly ascending finite boundaries"
                    .into(),
            ));
        }
        bounds.shrink_to_fit();
        Ok(Self::Binned {
            boundaries: bounds.into(),
            right_closed,
        })
    }

    /// Original interval of a painted bin. The domain's outer limits always belong
    /// to their adjacent bin, independent of the internal boundary convention.
    pub(crate) fn bin_interval(
        &self,
        index: usize,
    ) -> Result<(f64, f64, crate::data::IntervalClosed)> {
        use crate::data::IntervalClosed;
        let Self::Binned {
            boundaries,
            right_closed,
        } = self
        else {
            return Err(Error::Render("colorbar sample lacks bin boundaries".into()));
        };
        let [lower, upper, rest @ ..] = boundaries.get(index..).unwrap_or_default() else {
            return Err(Error::Render(
                "colorbar bin index exceeds its boundaries".into(),
            ));
        };
        let closed = match (*right_closed, index) {
            (true, 0) => IntervalClosed::Both,
            (true, _) => IntervalClosed::Right,
            (false, _) if rest.is_empty() => IntervalClosed::Both,
            (false, _) => IntervalClosed::Left,
        };
        Ok((*lower, *upper, closed))
    }

    /// Non-portable user-supplied forward/inverse normalization (`FuncNorm`).
    pub fn function(
        forward: impl Fn(f64) -> Result<f64> + Send + Sync + 'static,
        inverse: impl Fn(f64) -> Result<f64> + Send + Sync + 'static,
    ) -> Self {
        Self::Function(CustomNormalization::new(forward, inverse))
    }

    /// Whether this normalization can be serialized into a portable TOML recipe.
    #[must_use]
    pub const fn is_portable(&self) -> bool {
        !matches!(self, Self::Function(_))
    }

    /// Whether this normalization is linear (default `0.3.0` behavior).
    #[must_use]
    pub const fn is_linear(&self) -> bool {
        matches!(self, Self::Linear)
    }

    /// Canonical kind tag.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Log { .. } => "log",
            Self::SymLog { .. } => "symlog",
            Self::Asinh { .. } => "asinh",
            Self::Power { .. } => "power",
            Self::TwoSlope { .. } => "two_slope",
            Self::ControlPoints { .. } => "control_points",
            Self::Cyclic { .. } => "cyclic",
            Self::Binned { .. } => "binned",
            Self::Function(_) => "function",
        }
    }

    /// Validate that `x` belongs to the mathematical domain of this normalization.
    pub fn validate_input(&self, x: f64) -> Result<()> {
        self.validate_log_parameters()?;
        if !x.is_finite() {
            return Err(Error::Data(
                format!("color scale observation must be finite; got {x}").into(),
            ));
        }
        if let Self::Log { .. } = self {
            if x <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "log color normalization requires strictly positive values; got {x} (non-positive inputs are domain errors, not 'under')"
                    )
                    .into(),
                ));
            }
        }
        Ok(())
    }

    /// Forward scalar transform `g(x)` for continuous monotone normalizations.
    pub fn forward_scalar(&self, x: f64) -> Result<f64> {
        self.validate_input(x)?;
        match self {
            Self::Linear | Self::Power { .. } | Self::TwoSlope { .. } | Self::Cyclic { .. } => {
                Ok(x)
            }
            Self::Log { base } => Ok(x.log(*base)),
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                let ax = x.abs();
                let s = if ax <= *linthresh {
                    (x / linthresh) * linscale
                } else {
                    x.signum() * (linscale + (ax / linthresh).log(*base))
                };
                Ok(s)
            }
            Self::Asinh { linear_width } => Ok((x / linear_width).asinh()),
            Self::ControlPoints { values, positions } => Ok(piecewise_linear(values, positions, x)),
            Self::Binned { .. } => Err(Error::Data(
                "binned normalization maps directly to discrete bins and has no scalar transform"
                    .into(),
            )),
            Self::Function(custom) => custom.apply(x),
        }
    }

    /// Validate that `domain = (lo, hi)` is admissible for this normalization.
    pub fn validate_domain(&self, domain: (f64, f64)) -> Result<()> {
        self.validate_log_parameters()?;
        let (lo, hi) = domain;
        if !lo.is_finite() || !hi.is_finite() || hi < lo {
            return Err(Error::Data(
                format!("color domain must be finite with lo <= hi; got ({lo}, {hi})").into(),
            ));
        }
        match self {
            Self::Log { .. } => {
                if lo <= 0.0 || hi <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "log color normalization requires strictly positive domain bounds; got ({lo}, {hi})"
                        )
                        .into(),
                    ));
                }
            }
            Self::TwoSlope { vcenter } => {
                if *vcenter < lo || *vcenter > hi {
                    return Err(Error::Data(
                        format!(
                            "two_slope vcenter {vcenter} must lie within color domain [{lo}, {hi}]"
                        )
                        .into(),
                    ));
                }
            }
            Self::Function(custom) => {
                let glo = custom.apply(lo)?;
                let ghi = custom.apply(hi)?;
                let mid = f64::midpoint(lo, hi);
                let gmid = if lo < hi {
                    let gm = custom.apply(mid)?;
                    if ghi <= glo || gm <= glo || ghi <= gm {
                        return Err(Error::Data(
                            format!(
                                "custom normalization must be strictly increasing on [{lo}, {hi}]; got forward({lo})={glo}, forward({mid})={gm}, forward({hi})={ghi}"
                            )
                            .into(),
                        ));
                    }
                    Some(gm)
                } else {
                    None
                };
                // Reuse evaluated forward outputs to avoid redundant callback invocations.
                let checks: [(f64, f64); 3] = match gmid {
                    Some(gm) => [(lo, glo), (mid, gm), (hi, ghi)],
                    None => [(lo, glo), (lo, glo), (hi, ghi)],
                };
                for &(pt, y) in checks.iter().take(if gmid.is_some() { 3 } else { 1 }) {
                    let back = custom.invert(y)?;
                    let tol = 1e-5 * (1.0 + pt.abs());
                    if (back - pt).abs() > tol {
                        return Err(Error::Data(
                            format!(
                                "custom normalization inverse(forward({pt})) returned {back} (incompatible with {pt})"
                            )
                            .into(),
                        ));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Normalize an optional scalar observation against `domain` into `NormalizedSample`.
    /// Validates mathematical domain (e.g. non-positive log is ALWAYS an error, never `Under`).
    pub(crate) fn normalize(
        &self,
        domain: (f64, f64),
        value: Option<f64>,
    ) -> Result<NormalizedSample> {
        let Some(x) = value else {
            return Ok(NormalizedSample::Missing);
        };
        self.validate_input(x)?;
        match self {
            Self::Cyclic { start, period } => {
                let u = (x - start).rem_euclid(*period) / *period;
                let clamped = u.clamp(0.0, 1.0);
                Ok(NormalizedSample::Fraction(if clamped == 0.0 {
                    0.0
                } else {
                    clamped
                }))
            }
            Self::Binned {
                boundaries,
                right_closed,
            } => {
                let first = boundaries[0];
                let last = boundaries[boundaries.len() - 1];
                if x < first {
                    return Ok(NormalizedSample::Under);
                }
                if x > last {
                    return Ok(NormalizedSample::Over);
                }
                let n_bins = boundaries.len() - 1;
                let bin = if n_bins == 1 {
                    0
                } else if *right_closed {
                    // [b0, b1], (b1, b2], ..., (b_{n-1}, b_n]
                    if x <= first {
                        0
                    } else {
                        let pos = boundaries.partition_point(|&b| b < x);
                        pos.saturating_sub(1).min(n_bins - 1)
                    }
                } else {
                    // [b0, b1), [b1, b2), ..., [b_{n-1}, b_n]
                    if x >= last {
                        n_bins - 1
                    } else {
                        let pos = boundaries.partition_point(|&b| b <= x);
                        pos.saturating_sub(1).min(n_bins - 1)
                    }
                };
                #[expect(clippy::cast_precision_loss, reason = "discrete bin index")]
                let frac = if n_bins == 1 {
                    0.5
                } else {
                    bin as f64 / (n_bins - 1) as f64
                };
                Ok(NormalizedSample::Fraction(frac))
            }
            Self::ControlPoints { values, positions } => {
                let first = values[0];
                let last = values[values.len() - 1];
                if x < first {
                    return Ok(NormalizedSample::Under);
                }
                if x > last {
                    return Ok(NormalizedSample::Over);
                }
                let val = piecewise_linear(values, positions, x).clamp(0.0, 1.0);
                Ok(NormalizedSample::Fraction(if val == 0.0 {
                    0.0
                } else {
                    val
                }))
            }
            _ => {
                let (lo, hi) = domain;
                if x < lo {
                    return Ok(NormalizedSample::Under);
                }
                if x > hi {
                    return Ok(NormalizedSample::Over);
                }
                if lo.to_bits() == hi.to_bits() {
                    return Ok(NormalizedSample::Fraction(0.5));
                }
                let t = self.normalize_unclamped(domain, x)?.clamp(0.0, 1.0);
                Ok(NormalizedSample::Fraction(if t == 0.0 { 0.0 } else { t }))
            }
        }
    }

    /// Interval of the original gradient actually reached by this guide. A
    /// boundary center or control points need not cover all of [0, 1].
    pub(crate) fn guide_span(&self, domain: (f64, f64)) -> Result<(f64, f64)> {
        if !matches!(self, Self::ControlPoints { .. } | Self::TwoSlope { .. }) {
            return Ok((0., 1.));
        }
        let position = |value| match self.normalize(domain, Some(value))? {
            NormalizedSample::Fraction(t) => Ok(t),
            _ => Err(Error::Data(
                "continuous guide domain extends beyond its normalization control points".into(),
            )),
        };
        let span = (position(domain.0)?, position(domain.1)?);
        if domain.0 < domain.1 && span.0 >= span.1 {
            return Err(Error::Data(
                "continuous guide domain has no representable normalized span".into(),
            ));
        }
        Ok(span)
    }

    /// Normalize a finite value `x` WITHOUT clamping outside `[0, 1]` (needed by `22a`
    /// circular radial clamp `c + 0.5 * (p - c) / ||p - c||`).
    pub(crate) fn normalize_unclamped(&self, domain: (f64, f64), x: f64) -> Result<f64> {
        self.validate_input(x)?;
        let (lo, hi) = domain;
        match self {
            Self::Linear => {
                if lo.to_bits() == hi.to_bits() {
                    Ok(0.5)
                } else {
                    Ok(linear_fraction(domain, x))
                }
            }
            Self::Power { gamma } => {
                if lo.to_bits() == hi.to_bits() {
                    return Ok(0.5);
                }
                let u = linear_fraction(domain, x);
                Ok(u.signum() * u.abs().powf(*gamma))
            }
            Self::TwoSlope { vcenter } => {
                if lo.to_bits() == hi.to_bits() {
                    return Ok(0.5);
                }
                if x.to_bits() == vcenter.to_bits() || (x == 0.0 && *vcenter == 0.0) {
                    Ok(0.5)
                } else if x < *vcenter {
                    let span = *vcenter - lo;
                    if span == 0.0 {
                        Ok(0.0)
                    } else {
                        Ok(0.5 * linear_fraction((lo, *vcenter), x))
                    }
                } else {
                    let span = hi - *vcenter;
                    if span == 0.0 {
                        Ok(1.0)
                    } else {
                        Ok(0.5 + 0.5 * linear_fraction((*vcenter, hi), x))
                    }
                }
            }
            Self::Cyclic { start, period } => Ok((x - start).rem_euclid(*period) / *period),
            Self::ControlPoints { values, positions } => Ok(piecewise_linear(values, positions, x)),
            Self::Binned { boundaries, .. } => match self.normalize(domain, Some(x))? {
                NormalizedSample::Fraction(f) => Ok(f),
                NormalizedSample::Under | NormalizedSample::Over => {
                    let b0 = boundaries[0];
                    let b1 = boundaries[boundaries.len() - 1];
                    let span = b1 - b0;
                    if span > 0.0 && span.is_finite() {
                        Ok((x - b0) / span)
                    } else if x < b0 {
                        Ok(-1.0)
                    } else {
                        Ok(2.0)
                    }
                }
                NormalizedSample::Missing => unreachable!(),
            },
            Self::Log { .. } | Self::SymLog { .. } | Self::Asinh { .. } | Self::Function(_) => {
                let glo = self.forward_scalar(lo)?;
                let ghi = self.forward_scalar(hi)?;
                let gx = self.forward_scalar(x)?;
                if (ghi - glo).abs() == 0.0 {
                    Ok(0.5)
                } else {
                    Ok(linear_fraction((glo, ghi), gx))
                }
            }
        }
    }

    /// Invert a normalized fraction `t` in `[0, 1]` back into a data value for colorbar tick placement.
    pub fn inverse(&self, domain: (f64, f64), t: f64) -> Result<f64> {
        if matches!(self, Self::Log { .. } | Self::SymLog { .. }) {
            self.validate_domain(domain)?;
        }
        if !t.is_finite() {
            return Err(Error::Data(
                format!("normalization inverse fraction must be finite; got {t}").into(),
            ));
        }
        let (lo, hi) = domain;
        if lo.to_bits() == hi.to_bits() {
            return Ok(lo);
        }
        match self {
            Self::Linear => Ok(lo + (hi - lo) * t),
            Self::Log { base } => {
                let glo = lo.log(*base);
                let ghi = hi.log(*base);
                Ok(base.powf(glo + (ghi - glo) * t))
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                let glo = self.forward_scalar(lo)?;
                let ghi = self.forward_scalar(hi)?;
                let s = glo + (ghi - glo) * t;
                let a = s.abs();
                if a <= *linscale {
                    Ok(s / linscale * linthresh)
                } else {
                    Ok(s.signum() * linthresh * base.powf(a - linscale))
                }
            }
            Self::Asinh { linear_width } => {
                let glo = (lo / linear_width).asinh();
                let ghi = (hi / linear_width).asinh();
                Ok((glo + (ghi - glo) * t).sinh() * linear_width)
            }
            Self::Power { gamma } => {
                let u = t.signum() * t.abs().powf(1.0 / gamma);
                Ok(lo + (hi - lo) * u)
            }
            Self::TwoSlope { vcenter } => {
                if t <= 0.5 {
                    Ok(lo + (vcenter - lo) * (t * 2.0))
                } else {
                    Ok(vcenter + (hi - vcenter) * ((t - 0.5) * 2.0))
                }
            }
            Self::ControlPoints { values, positions } => Ok(piecewise_linear(positions, values, t)),
            Self::Cyclic { start, period } => Ok(start + t * period),
            Self::Binned { .. } => Err(Error::Data(
                "binned normalization has no unique continuous inverse".into(),
            )),
            Self::Function(custom) => {
                let glo = custom.apply(lo)?;
                let ghi = custom.apply(hi)?;
                custom.invert(glo + (ghi - glo) * t)
            }
        }
    }
}

fn piecewise_linear(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    // The first and last segments also serve extrapolation. Return exact
    // knots before arithmetic, including the endpoints of the inverse map.
    let upper = xs.partition_point(|&v| v < x).clamp(1, xs.len() - 1);
    let (lo, hi) = (xs[upper - 1], xs[upper]);
    let (a, b) = (ys[upper - 1], ys[upper]);
    if x.total_cmp(&lo).is_eq() {
        return a;
    }
    if x.total_cmp(&hi).is_eq() {
        return b;
    }
    let t = linear_fraction((lo, hi), x);
    let delta = b - a;
    if delta.is_finite() {
        delta.mul_add(t, a)
    } else {
        // The inverse can span -MAX..MAX. Form a convex combination
        // instead of constructing the unrepresentable output difference.
        a * (1.0 - t) + b * t
    }
}

#[cfg(test)]
mod tests {
    use super::{Normalization, NormalizedSample};

    #[test]
    fn symlog_rejects_folded_wings_even_on_direct_variants() {
        // With base 1/2 the outer branch maps 2 to 1 + log_(1/2)(2) = 0,
        // the same value as the origin. No inverse can recover both.
        let folded = Normalization::SymLog {
            linthresh: 1.0,
            linscale: 1.0,
            base: 0.5,
        };
        assert!(folded.inverse((0.0, 2.0), 1.0).is_err());
        assert!(folded.inverse((0.0, 0.0), 0.0).is_err());
        assert!(folded.forward_scalar(2.0).is_err());
        assert!(folded.validate_domain((0.0, 2.0)).is_err());
        assert!(folded.validate_input(0.0).is_err());
        for base in [f64::NAN, f64::INFINITY, -2.0, 0.0, 0.5, 1.0] {
            assert!(Normalization::symlog(1.0, 1.0, base).is_err());
        }
    }

    #[test]
    fn symlog_increases_through_both_joins_and_inverts_the_gradient() {
        let norm = Normalization::symlog(2.0, 1.5, 2.0).unwrap();
        let domain = (-8.0, 8.0);
        let mut previous = f64::NEG_INFINITY;
        for (x, expected) in [
            (-8.0, -3.5),
            (-4.0, -2.5),
            (-2.0, -1.5),
            (-1.0, -0.75),
            (0.0, 0.0),
            (1.0, 0.75),
            (2.0, 1.5),
            (4.0, 2.5),
            (8.0, 3.5),
        ] {
            let scalar = norm.forward_scalar(x).unwrap();
            assert!(scalar > previous);
            assert!((scalar - expected).abs() < 1e-12);
            previous = scalar;
            let NormalizedSample::Fraction(t) = norm.normalize(domain, Some(x)).unwrap() else {
                panic!("in-domain symlog value");
            };
            assert!((norm.inverse(domain, t).unwrap() - x).abs() < 1e-12);
        }
    }

    #[test]
    fn implicit_color_domains_validate_log_parameters_at_declaration() {
        use crate::scales::{ColorLut, ComponentColorScale, ContinuousColorScale};
        for invalid in [
            Normalization::SymLog {
                linthresh: 1.,
                linscale: 1.,
                base: 0.5,
            },
            Normalization::SymLog {
                linthresh: 0.,
                linscale: 1.,
                base: 2.,
            },
            Normalization::SymLog {
                linthresh: 1.,
                linscale: -1.,
                base: 2.,
            },
            Normalization::Log { base: 1. },
        ] {
            assert!(ContinuousColorScale::sequential(None, None)
                .unwrap()
                .normalization(invalid.clone())
                .is_err());
            let lut = ColorLut::from_rgb8(1, 1, &[0, 0, 0]).unwrap();
            assert!(ComponentColorScale::table(lut)
                .unwrap()
                .table_normalizations([Normalization::Linear, invalid])
                .is_err());
        }
    }

    #[test]
    fn reciprocal_log_preserves_data_order_and_inverts_color_positions() {
        let norm = Normalization::log(0.5).unwrap();
        let domain = (0.25, 4.0);
        norm.validate_domain(domain).unwrap();
        assert!((norm.forward_scalar(4.0).unwrap() + 2.0).abs() < 1e-12);
        for (value, fraction) in [
            (0.25, 0.0),
            (0.5, 0.25),
            (1.0, 0.5),
            (2.0, 0.75),
            (4.0, 1.0),
        ] {
            assert_eq!(
                norm.normalize(domain, Some(value)).unwrap(),
                NormalizedSample::Fraction(fraction)
            );
            assert!((norm.inverse(domain, fraction).unwrap() - value).abs() < 1e-12);
        }
        assert!(norm.validate_input(0.0).is_err());
    }
}
