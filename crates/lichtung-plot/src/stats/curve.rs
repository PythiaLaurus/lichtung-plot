//! Univariate function lines and 2D parametric curve declarations, sampling
//! policies, and owning sample results (`19` / `27az`).

mod sampler;

use std::sync::Arc;

use crate::data::{
    DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, ExactInteger, MemberAddress,
    RawKey, SourceMembers,
};
use crate::elements::{ElementRef, Geometry2D};
use crate::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
use crate::stats::results::ResultDomains;
use crate::units::{IntoUnit, Quantity, Unit};
use crate::{BooleanValues, Error, NumericValues, Result};

pub(crate) use sampler::{sample_parametric, sample_univariate};

/// Canonical bit equality for finite floats (`-0.0` equals `+0.0`).
#[inline]
fn canon_bits(value: f64) -> u64 {
    if value == 0.0 {
        0.0_f64.to_bits()
    } else {
        value.to_bits()
    }
}

fn check_finite(value: f64, role: &str) -> Result<f64> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::Data(
            Diagnostic::new(
                DiagnosticKind::InvalidValue {
                    value: Some(RawKey::Float(value)),
                    constraint: "finite numeric value".to_owned(),
                },
                format!("{role} must be finite; got {value}"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
        ))
    }
}

/// Output accepted from a Rust scalar curve callback (`f(x)`).
///
/// Direct `f64`, optional `Option<f64>`, fallible `Result<f64>`, and
/// `Result<Option<f64>>` are supported. `None` / `Ok(None)` marks an explicit
/// discontinuity (gap); non-finite `f64` values are rejected as data errors.
pub trait ScalarOutput {
    /// Normalize the callback return value into `Result<Option<f64>>`.
    fn into_curve_output(self) -> Result<Option<f64>>;
}

impl ScalarOutput for f64 {
    fn into_curve_output(self) -> Result<Option<f64>> {
        Ok(Some(self))
    }
}

impl ScalarOutput for Option<f64> {
    fn into_curve_output(self) -> Result<Option<f64>> {
        Ok(self)
    }
}

impl ScalarOutput for Result<f64> {
    fn into_curve_output(self) -> Result<Option<f64>> {
        self.map(Some)
    }
}

impl ScalarOutput for Result<Option<f64>> {
    fn into_curve_output(self) -> Result<Option<f64>> {
        self
    }
}

/// Output accepted from a Rust 2D parametric curve callback (`f(t)`).
///
/// Direct `[f64; 2]` / `(f64, f64)`, optional, and fallible variants are
/// supported. `None` / `Ok(None)` marks an explicit gap; non-finite
/// coordinates are rejected as data errors.
pub trait Parametric2DOutput {
    /// Normalize the callback return value into `Result<Option<[f64; 2]>>`.
    fn into_curve_output(self) -> Result<Option<[f64; 2]>>;
}

impl Parametric2DOutput for [f64; 2] {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        Ok(Some(self))
    }
}

impl Parametric2DOutput for (f64, f64) {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        Ok(Some([self.0, self.1]))
    }
}

impl Parametric2DOutput for Option<[f64; 2]> {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        Ok(self)
    }
}

impl Parametric2DOutput for Option<(f64, f64)> {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        Ok(self.map(|(x, y)| [x, y]))
    }
}

impl Parametric2DOutput for Result<[f64; 2]> {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        self.map(Some)
    }
}

impl Parametric2DOutput for Result<(f64, f64)> {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        self.map(|(x, y)| Some([x, y]))
    }
}

impl Parametric2DOutput for Result<Option<[f64; 2]>> {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        self
    }
}

impl Parametric2DOutput for Result<Option<(f64, f64)>> {
    fn into_curve_output(self) -> Result<Option<[f64; 2]>> {
        self.map(|opt| opt.map(|(x, y)| [x, y]))
    }
}

type ScalarCallbackFn =
    dyn Fn(f64) -> Result<Option<f64>> + Send + Sync + std::panic::RefUnwindSafe;
type ParametricCallbackFn =
    dyn Fn(f64) -> Result<Option<[f64; 2]>> + Send + Sync + std::panic::RefUnwindSafe;

/// Opaque identity handle for a process-local univariate callback.
#[derive(Clone)]
pub struct ScalarFunctionHandle(Arc<ScalarCallbackFn>);

impl ScalarFunctionHandle {
    pub(crate) fn new<F, O>(callback: F) -> Self
    where
        F: Fn(f64) -> O + Send + Sync + std::panic::RefUnwindSafe + 'static,
        O: ScalarOutput + 'static,
    {
        Self(Arc::new(move |x| callback(x).into_curve_output()))
    }

    pub(crate) fn call(&self, x: f64) -> Result<Option<f64>> {
        crate::operation::external(|| (self.0)(x))
    }
}

impl std::fmt::Debug for ScalarFunctionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScalarFunctionHandle(..)")
    }
}

impl PartialEq for ScalarFunctionHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ScalarFunctionHandle {}

impl std::hash::Hash for ScalarFunctionHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0).cast::<()>(), state);
    }
}

/// Opaque identity handle for a process-local 2D parametric callback.
#[derive(Clone)]
pub struct ParametricFunctionHandle(Arc<ParametricCallbackFn>);

impl ParametricFunctionHandle {
    pub(crate) fn new<F, O>(callback: F) -> Self
    where
        F: Fn(f64) -> O + Send + Sync + std::panic::RefUnwindSafe + 'static,
        O: Parametric2DOutput + 'static,
    {
        Self(Arc::new(move |t| callback(t).into_curve_output()))
    }

    pub(crate) fn call(&self, t: f64) -> Result<Option<[f64; 2]>> {
        crate::operation::external(|| (self.0)(t))
    }
}

impl std::fmt::Debug for ParametricFunctionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ParametricFunctionHandle(..)")
    }
}

impl PartialEq for ParametricFunctionHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ParametricFunctionHandle {}

impl std::hash::Hash for ParametricFunctionHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0).cast::<()>(), state);
    }
}

/// Trigonometric component parameters: `offset + amplitude * trig(frequency * t + phase)`.
#[derive(Debug, Clone, Copy)]
pub struct TrigParameters {
    /// Multiplicative amplitude.
    pub amplitude: f64,
    /// Angular frequency multiplier on the input parameter.
    pub frequency: f64,
    /// Additive phase shift in radians.
    pub phase: f64,
    /// Additive vertical offset.
    pub offset: f64,
}

impl PartialEq for TrigParameters {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.amplitude) == canon_bits(other.amplitude)
            && canon_bits(self.frequency) == canon_bits(other.frequency)
            && canon_bits(self.phase) == canon_bits(other.phase)
            && canon_bits(self.offset) == canon_bits(other.offset)
    }
}

impl Eq for TrigParameters {}

/// Portable or process-local univariate mathematical function `y = f(x)`.
///
/// Built-in declarations (`polynomial`, `bspline`, `constant`, `sin`/`cos`)
/// are portable in [`crate::recipe::Recipe`]. Process-local closures execute
/// only during explicit sampling or rendering and are explicitly rejected when
/// capturing a recipe.
#[derive(Debug, Clone)]
pub struct Function(FunctionRepr);

#[derive(Debug, Clone)]
pub(crate) enum FunctionRepr {
    /// `c_0 + c_1 x + c_2 x^2 + ... + c_d x^d`.
    Polynomial { coefficients: Arc<[f64]> },
    /// Cox–de Boor B-spline over non-decreasing knots.
    BSpline {
        knots: Arc<[f64]>,
        coefficients: Arc<[f64]>,
        degree: usize,
    },
    /// `offset + amplitude * sin(frequency * t + phase)`.
    Sin(TrigParameters),
    /// `offset + amplitude * cos(frequency * t + phase)`.
    Cos(TrigParameters),
    /// Process-local Rust or host-language callback.
    Custom(ScalarFunctionHandle),
}

impl PartialEq for Function {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (
                FunctionRepr::Polynomial { coefficients: a },
                FunctionRepr::Polynomial { coefficients: b },
            ) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|(&x, &y)| canon_bits(x) == canon_bits(y))
            }
            (
                FunctionRepr::BSpline {
                    knots: ka,
                    coefficients: ca,
                    degree: da,
                },
                FunctionRepr::BSpline {
                    knots: kb,
                    coefficients: cb,
                    degree: db,
                },
            ) => {
                da == db
                    && ka.len() == kb.len()
                    && ca.len() == cb.len()
                    && ka
                        .iter()
                        .zip(kb.iter())
                        .all(|(&x, &y)| canon_bits(x) == canon_bits(y))
                    && ca
                        .iter()
                        .zip(cb.iter())
                        .all(|(&x, &y)| canon_bits(x) == canon_bits(y))
            }
            (FunctionRepr::Sin(a), FunctionRepr::Sin(b))
            | (FunctionRepr::Cos(a), FunctionRepr::Cos(b)) => a == b,
            (FunctionRepr::Custom(a), FunctionRepr::Custom(b)) => a == b,
            _ => false,
        }
    }
}

impl Function {
    /// Portable polynomial `c_0 + c_1 x + c_2 x^2 + ...` in ascending powers.
    pub fn polynomial(coefficients: impl IntoIterator<Item = f64>) -> Result<Self> {
        let mut coeffs = Vec::new();
        for (i, c) in coefficients.into_iter().enumerate() {
            if !c.is_finite() {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(c)),
                            constraint: "finite polynomial coefficient".to_owned(),
                        },
                        format!("Function::polynomial coefficient {i} must be finite; got {c}"),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
                ));
            }
            crate::data::source::reserve_source(&mut coeffs, 1)?;
            coeffs.push(c);
        }
        if coeffs.is_empty() {
            return Err(Error::Data(
                "Function::polynomial requires at least one coefficient".into(),
            ));
        }
        Ok(Self(FunctionRepr::Polynomial {
            coefficients: coeffs.into(),
        }))
    }

    /// Portable constant function `f(x) = value`.
    pub fn constant(value: f64) -> Result<Self> {
        Self::polynomial([check_finite(value, "Function::constant value")?])
    }

    /// Portable B-spline `B(x)` with non-decreasing `knots`, control
    /// `coefficients`, and polynomial `degree` (`knots.len() == coefficients.len() + degree + 1`).
    pub fn bspline(
        knots: impl IntoIterator<Item = f64>,
        coefficients: impl IntoIterator<Item = f64>,
        degree: usize,
    ) -> Result<Self> {
        let mut t = Vec::new();
        for (i, knot) in knots.into_iter().enumerate() {
            if !knot.is_finite() {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(knot)),
                            constraint: "finite B-spline knot".to_owned(),
                        },
                        format!("Function::bspline knot {i} must be finite; got {knot}"),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
                ));
            }
            if let Some(&prev) = t.last() {
                if knot < prev {
                    return Err(Error::Data(
                        format!(
                            "Function::bspline knots must be non-decreasing; knot {i} ({knot}) < knot {} ({prev})",
                            i - 1
                        )
                        .into(),
                    ));
                }
            }
            crate::data::source::reserve_source(&mut t, 1)?;
            t.push(knot);
        }
        let mut c = Vec::new();
        for (i, coeff) in coefficients.into_iter().enumerate() {
            if !coeff.is_finite() {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(coeff)),
                            constraint: "finite B-spline coefficient".to_owned(),
                        },
                        format!("Function::bspline coefficient {i} must be finite; got {coeff}"),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
                ));
            }
            crate::data::source::reserve_source(&mut c, 1)?;
            c.push(coeff);
        }
        let n = c.len();
        if n <= degree {
            return Err(Error::Data(
                format!(
                    "Function::bspline degree {degree} requires more than {degree} coefficients; got {n}"
                )
                .into(),
            ));
        }
        let expected_knots = n
            .checked_add(degree)
            .and_then(|v| v.checked_add(1))
            .ok_or_else(|| Error::Data("Function::bspline knot count overflowed".into()))?;
        if t.len() != expected_knots {
            return Err(Error::Data(
                format!(
                    "Function::bspline requires {expected_knots} knots for {n} coefficients and degree {degree}; got {}",
                    t.len()
                )
                .into(),
            ));
        }
        if t[degree] >= t[n] {
            return Err(Error::Data(
                "Function::bspline requires a non-degenerate support interval t[degree] < t[n]"
                    .into(),
            ));
        }
        Ok(Self(FunctionRepr::BSpline {
            knots: t.into(),
            coefficients: c.into(),
            degree,
        }))
    }

    /// Portable sine `sin(x)`.
    #[must_use]
    pub const fn sin() -> Self {
        Self(FunctionRepr::Sin(TrigParameters {
            amplitude: 1.0,
            frequency: 1.0,
            phase: 0.0,
            offset: 0.0,
        }))
    }

    /// Portable cosine `cos(x)`.
    #[must_use]
    pub const fn cos() -> Self {
        Self(FunctionRepr::Cos(TrigParameters {
            amplitude: 1.0,
            frequency: 1.0,
            phase: 0.0,
            offset: 0.0,
        }))
    }

    /// Portable generalized sine `offset + amplitude * sin(frequency * x + phase)`.
    pub fn sine(amplitude: f64, frequency: f64, phase: f64, offset: f64) -> Result<Self> {
        Ok(Self(FunctionRepr::Sin(TrigParameters {
            amplitude: check_finite(amplitude, "Function::sine amplitude")?,
            frequency: check_finite(frequency, "Function::sine frequency")?,
            phase: check_finite(phase, "Function::sine phase")?,
            offset: check_finite(offset, "Function::sine offset")?,
        })))
    }

    /// Portable generalized cosine `offset + amplitude * cos(frequency * x + phase)`.
    pub fn cosine(amplitude: f64, frequency: f64, phase: f64, offset: f64) -> Result<Self> {
        Ok(Self(FunctionRepr::Cos(TrigParameters {
            amplitude: check_finite(amplitude, "Function::cosine amplitude")?,
            frequency: check_finite(frequency, "Function::cosine frequency")?,
            phase: check_finite(phase, "Function::cosine phase")?,
            offset: check_finite(offset, "Function::cosine offset")?,
        })))
    }

    /// Compose two univariate functions into a 2D parametric curve `(x(t), y(t))`.
    #[must_use]
    pub fn parametric(x: Self, y: Self) -> ParametricFunction {
        ParametricFunction::components(x, y)
    }

    /// Wrap a process-local Rust closure or function pointer.
    #[must_use]
    pub fn custom<F, O>(callback: F) -> Self
    where
        F: Fn(f64) -> O + Send + Sync + std::panic::RefUnwindSafe + 'static,
        O: ScalarOutput + 'static,
    {
        Self(FunctionRepr::Custom(ScalarFunctionHandle::new(callback)))
    }

    /// Whether this function is natively portable in recipes.
    #[must_use]
    pub const fn is_portable(&self) -> bool {
        !matches!(self.0, FunctionRepr::Custom(_))
    }

    /// Canonical kind spelling (`"polynomial"`, `"bspline"`, `"sin"`, `"cos"`, or `"custom"`).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match &self.0 {
            FunctionRepr::Polynomial { .. } => "polynomial",
            FunctionRepr::BSpline { .. } => "bspline",
            FunctionRepr::Sin(_) => "sin",
            FunctionRepr::Cos(_) => "cos",
            FunctionRepr::Custom(_) => "custom",
        }
    }

    /// Polynomial or B-spline coefficients, when applicable.
    #[must_use]
    pub fn coefficients(&self) -> Option<&[f64]> {
        match &self.0 {
            FunctionRepr::Polynomial { coefficients }
            | FunctionRepr::BSpline { coefficients, .. } => Some(coefficients),
            _ => None,
        }
    }

    /// B-spline knot vector, when applicable.
    #[must_use]
    pub fn knots(&self) -> Option<&[f64]> {
        match &self.0 {
            FunctionRepr::BSpline { knots, .. } => Some(knots),
            _ => None,
        }
    }

    /// B-spline degree, when applicable.
    #[must_use]
    pub const fn degree(&self) -> Option<usize> {
        match &self.0 {
            FunctionRepr::BSpline { degree, .. } => Some(*degree),
            _ => None,
        }
    }

    /// Trigonometric parameters for `sin` / `cos`, when applicable.
    #[must_use]
    pub const fn trig_parameters(&self) -> Option<TrigParameters> {
        match &self.0 {
            FunctionRepr::Sin(p) | FunctionRepr::Cos(p) => Some(*p),
            _ => None,
        }
    }

    /// Opaque handle for process-local callbacks, for host-language GC integration.
    #[doc(hidden)]
    #[must_use]
    pub fn custom_handle(&self) -> Option<&ScalarFunctionHandle> {
        match &self.0 {
            FunctionRepr::Custom(handle) => Some(handle),
            _ => None,
        }
    }

    pub(crate) const fn repr(&self) -> &FunctionRepr {
        &self.0
    }

    /// Evaluate the function at one finite point `x`.
    ///
    /// Returns `Ok(None)` for explicit gaps and rejects non-finite outputs.
    pub fn eval(&self, x: f64) -> Result<Option<f64>> {
        if !x.is_finite() {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: Some(RawKey::Float(x)),
                        constraint: "finite evaluation coordinate".to_owned(),
                    },
                    format!("function evaluation coordinate must be finite; got {x}"),
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
            ));
        }
        let value = match &self.0 {
            FunctionRepr::Polynomial { coefficients } => {
                let mut acc = 0.0_f64;
                for &c in coefficients.iter().rev() {
                    acc = acc.mul_add(x, c);
                }
                Some(acc)
            }
            FunctionRepr::BSpline {
                knots,
                coefficients,
                degree,
            } => eval_bspline(knots, coefficients, *degree, x)?,
            FunctionRepr::Sin(p) => {
                Some(p.offset + p.amplitude * (p.frequency * x + p.phase).sin())
            }
            FunctionRepr::Cos(p) => {
                Some(p.offset + p.amplitude * (p.frequency * x + p.phase).cos())
            }
            FunctionRepr::Custom(handle) => handle.call(x)?,
        };
        if let Some(y) = value {
            if !y.is_finite() {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::InvalidValue {
                            value: Some(RawKey::Float(y)),
                            constraint: "finite function value or explicit None gap".to_owned(),
                        },
                        format!(
                            "function returned non-finite value {y} at parameter {x}; return None for an explicit gap"
                        ),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                ));
            }
        }
        Ok(value)
    }
}

/// Evaluate a B-spline via de Boor's algorithm on `[knots[degree], knots[n]]`.
fn eval_bspline(
    knots: &[f64],
    coefficients: &[f64],
    degree: usize,
    coord: f64,
) -> Result<Option<f64>> {
    use crate::numeric::binary::{units, SegmentParameter};
    let count = coefficients.len();
    let t_min = knots[degree];
    let t_max = knots[count];
    if coord < t_min || coord > t_max {
        return Ok(None);
    }
    // Locate knot span `span` such that knots[span] <= coord < knots[span + 1],
    // clamping the right endpoint coord == t_max to the last non-empty span.
    let span = if coord.partial_cmp(&t_max) == Some(std::cmp::Ordering::Equal) {
        let mut idx = count - 1;
        while idx > degree && knots[idx].partial_cmp(&t_max) == Some(std::cmp::Ordering::Equal) {
            idx -= 1;
        }
        idx
    } else {
        let mut lo = degree;
        let mut hi = count;
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if knots[mid] <= coord {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    };
    let mut work = Vec::new();
    crate::data::source::reserve_source(&mut work, degree + 1)?;
    work.extend_from_slice(&coefficients[span - degree..=span]);
    // Every active knot interval contains the selected non-empty span.
    // Preserve the exact ratio through the blend even if its span overflows
    // binary64 or a very small ratio would round to zero before scaling.
    let x = units(coord)?;
    for level in 1..=degree {
        crate::operation::check()?;
        for offset in (level..=degree).rev() {
            let knot_idx = span - degree + offset;
            let low = units(knots[knot_idx])?;
            let high = units(knots[knot_idx + degree + 1 - level])?;
            let t = SegmentParameter::new(&x - &low, high - low);
            let left = units(work[offset - 1])?;
            let delta = units(work[offset])? - &left;
            work[offset] = t.interpolate(&left, &delta)?;
        }
    }
    Ok(Some(work[degree]))
}

/// Sealed conversion into a univariate [`Function`].
pub trait IntoFunction<Marker = ()> {
    /// Convert into an owned [`Function`].
    fn into_function(self) -> Function;
}

impl IntoFunction<()> for Function {
    fn into_function(self) -> Function {
        self
    }
}

impl<F, O> IntoFunction<(O,)> for F
where
    F: Fn(f64) -> O + Send + Sync + std::panic::RefUnwindSafe + 'static,
    O: ScalarOutput + 'static,
{
    fn into_function(self) -> Function {
        Function::custom(self)
    }
}

/// Portable component pair or process-local 2D parametric curve `(x(t), y(t))`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParametricFunction(ParametricFunctionRepr);

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ParametricFunctionRepr {
    /// Two univariate component functions evaluated at the same parameter `t`.
    Components { x: Function, y: Function },
    /// Process-local Rust or host-language callback returning `(x, y)`.
    Custom(ParametricFunctionHandle),
}

impl ParametricFunction {
    /// Construct a 2D parametric curve from independent `x(t)` and `y(t)` functions.
    ///
    /// Portable in recipes whenever both components are portable.
    #[must_use]
    pub const fn components(x: Function, y: Function) -> Self {
        Self(ParametricFunctionRepr::Components { x, y })
    }

    /// Wrap a process-local Rust closure or function pointer returning `[f64; 2]` / `(f64, f64)`.
    #[must_use]
    pub fn custom<F, O>(callback: F) -> Self
    where
        F: Fn(f64) -> O + Send + Sync + std::panic::RefUnwindSafe + 'static,
        O: Parametric2DOutput + 'static,
    {
        Self(ParametricFunctionRepr::Custom(
            ParametricFunctionHandle::new(callback),
        ))
    }

    /// Whether this parametric curve can be serialized in a portable recipe.
    #[must_use]
    pub const fn is_portable(&self) -> bool {
        match &self.0 {
            ParametricFunctionRepr::Components { x, y } => x.is_portable() && y.is_portable(),
            ParametricFunctionRepr::Custom(_) => false,
        }
    }

    /// Borrow the `x(t)` component when constructed from two [`Function`] values.
    #[must_use]
    pub const fn x_component(&self) -> Option<&Function> {
        match &self.0 {
            ParametricFunctionRepr::Components { x, .. } => Some(x),
            ParametricFunctionRepr::Custom(_) => None,
        }
    }

    /// Borrow the `y(t)` component when constructed from two [`Function`] values.
    #[must_use]
    pub const fn y_component(&self) -> Option<&Function> {
        match &self.0 {
            ParametricFunctionRepr::Components { y, .. } => Some(y),
            ParametricFunctionRepr::Custom(_) => None,
        }
    }

    /// Opaque handle for process-local callbacks, for host-language GC integration.
    #[doc(hidden)]
    #[must_use]
    pub fn custom_handle(&self) -> Option<&ParametricFunctionHandle> {
        match &self.0 {
            ParametricFunctionRepr::Custom(handle) => Some(handle),
            ParametricFunctionRepr::Components { .. } => None,
        }
    }

    pub(crate) const fn repr(&self) -> &ParametricFunctionRepr {
        &self.0
    }

    /// Evaluate the 2D parametric curve at one finite parameter `t`.
    pub fn eval(&self, t: f64) -> Result<Option<[f64; 2]>> {
        if !t.is_finite() {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: Some(RawKey::Float(t)),
                        constraint: "finite parameter value".to_owned(),
                    },
                    format!("parametric curve parameter must be finite; got {t}"),
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
            ));
        }
        match &self.0 {
            ParametricFunctionRepr::Components { x, y } => {
                let Some(xv) = x.eval(t)? else {
                    return Ok(None);
                };
                let Some(yv) = y.eval(t)? else {
                    return Ok(None);
                };
                Ok(Some([xv, yv]))
            }
            ParametricFunctionRepr::Custom(handle) => {
                let Some([xv, yv]) = handle.call(t)? else {
                    return Ok(None);
                };
                if !xv.is_finite() {
                    return Err(Error::Data(
                        Diagnostic::new(
                            DiagnosticKind::InvalidValue {
                                value: Some(RawKey::Float(xv)),
                                constraint: "finite x coordinate or explicit None gap".to_owned(),
                            },
                            format!(
                                "parametric function returned non-finite x={xv} at parameter {t}; return None for an explicit gap"
                            ),
                        )
                        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                    ));
                }
                if !yv.is_finite() {
                    return Err(Error::Data(
                        Diagnostic::new(
                            DiagnosticKind::InvalidValue {
                                value: Some(RawKey::Float(yv)),
                                constraint: "finite y coordinate or explicit None gap".to_owned(),
                            },
                            format!(
                                "parametric function returned non-finite y={yv} at parameter {t}; return None for an explicit gap"
                            ),
                        )
                        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
                    ));
                }
                Ok(Some([xv, yv]))
            }
        }
    }
}

/// Sealed conversion into a 2D [`ParametricFunction`].
pub trait IntoParametricFunction<Marker = ()> {
    /// Convert into an owned [`ParametricFunction`].
    fn into_parametric_function(self) -> ParametricFunction;
}

impl IntoParametricFunction<()> for ParametricFunction {
    fn into_parametric_function(self) -> ParametricFunction {
        self
    }
}

impl IntoParametricFunction<(Function, Function)> for (Function, Function) {
    fn into_parametric_function(self) -> ParametricFunction {
        ParametricFunction::components(self.0, self.1)
    }
}

impl<F, O> IntoParametricFunction<(O,)> for F
where
    F: Fn(f64) -> O + Send + Sync + std::panic::RefUnwindSafe + 'static,
    O: Parametric2DOutput + 'static,
{
    fn into_parametric_function(self) -> ParametricFunction {
        ParametricFunction::custom(self)
    }
}

/// Domain or explicit evaluation nodes for a univariate or parametric curve.
#[derive(Debug, Clone)]
pub enum CurveDomain {
    /// Continuous parameter interval `[start, end]`, closed unless `periodic` is true.
    Interval {
        /// Interval start in source quantity space.
        start: f64,
        /// Interval end in source quantity space.
        end: f64,
        /// When true, samples the half-open period `[start, end)` and closes the seam.
        periodic: bool,
        /// Optional physical unit of the interval endpoints.
        unit: Option<Unit>,
    },
    /// Explicit evaluation nodes evaluated strictly in author order.
    Nodes {
        /// Finite parameter nodes, retaining their source binding and optional unit.
        values: NumericValues,
        /// When true, closes the seam from the last node back to the first node.
        periodic: bool,
    },
    /// Adopt an existing independent host axis window when overlaid on a plot.
    HostAxis,
}

impl PartialEq for CurveDomain {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Interval {
                    start: s1,
                    end: e1,
                    periodic: p1,
                    unit: u1,
                },
                Self::Interval {
                    start: s2,
                    end: e2,
                    periodic: p2,
                    unit: u2,
                },
            ) => {
                canon_bits(*s1) == canon_bits(*s2)
                    && canon_bits(*e1) == canon_bits(*e2)
                    && p1 == p2
                    && u1 == u2
            }
            (
                Self::Nodes {
                    values: v1,
                    periodic: p1,
                },
                Self::Nodes {
                    values: v2,
                    periodic: p2,
                },
            ) => p1 == p2 && crate::geometry::numeric_equal(v1, v2),
            (Self::HostAxis, Self::HostAxis) => true,
            _ => false,
        }
    }
}

impl CurveDomain {
    /// Construct a validated finite non-degenerate interval `[start, end]`.
    pub fn interval(start: f64, end: f64) -> Result<Self> {
        let start = check_finite(start, "curve domain start")?;
        let end = check_finite(end, "curve domain end")?;
        if start.partial_cmp(&end) == Some(std::cmp::Ordering::Equal) {
            return Err(Error::Data(
                format!("curve domain interval must be non-degenerate; got ({start}, {end})")
                    .into(),
            ));
        }
        Ok(Self::Interval {
            start,
            end,
            periodic: false,
            unit: None,
        })
    }

    /// Construct a validated interval from two physical [`Quantity`] endpoints.
    ///
    /// `end` is converted into `start`'s physical unit so evaluation runs in a
    /// single consistent source unit.
    pub fn quantities(
        start: impl std::borrow::Borrow<Quantity>,
        end: impl std::borrow::Borrow<Quantity>,
    ) -> Result<Self> {
        let start = start.borrow();
        let end = end.borrow();
        let unit = start.unit().clone();
        let end_in_start = end.to(&unit)?;
        let mut domain = Self::interval(start.value(), end_in_start.value())?;
        if let Self::Interval { unit: slot, .. } = &mut domain {
            *slot = Some(unit);
        }
        Ok(domain)
    }

    /// Construct a domain from explicit evaluation nodes in author order.
    #[must_use]
    pub const fn nodes(values: NumericValues) -> Self {
        Self::Nodes {
            values,
            periodic: false,
        }
    }

    /// Adopt the host plot's independent x-axis window when overlaid.
    #[must_use]
    pub const fn host_axis() -> Self {
        Self::HostAxis
    }

    /// Enable or disable periodic half-open sampling and seam closure.
    #[must_use]
    pub fn periodic(mut self, enabled: bool) -> Self {
        match &mut self {
            Self::Interval { periodic, .. } | Self::Nodes { periodic, .. } => {
                *periodic = enabled;
            }
            Self::HostAxis => {}
        }
        self
    }

    /// Attach or replace the physical unit of this domain in source space.
    pub fn with_unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        let unit = unit.into_unit()?;
        match &mut self {
            Self::Interval { unit: slot, .. } => *slot = Some(unit),
            Self::Nodes { values, .. } => {
                *values = values.clone().unit(unit)?;
            }
            Self::HostAxis => {
                return Err(Error::Data(
                    "curve domain: HostAxis inherits its axis unit from the host plot".into(),
                ));
            }
        }
        Ok(self)
    }

    /// Whether periodic half-open sampling and seam closure is enabled.
    #[must_use]
    pub const fn is_periodic(&self) -> bool {
        match self {
            Self::Interval { periodic, .. } | Self::Nodes { periodic, .. } => *periodic,
            Self::HostAxis => false,
        }
    }

    /// Whether this domain defers to an independent host axis window.
    #[must_use]
    pub const fn is_host_axis(&self) -> bool {
        matches!(self, Self::HostAxis)
    }

    /// Interval bounds `(start, end)` if this domain is a continuous interval.
    #[must_use]
    pub const fn interval_bounds(&self) -> Option<(f64, f64)> {
        match self {
            Self::Interval { start, end, .. } => Some((*start, *end)),
            Self::Nodes { .. } | Self::HostAxis => None,
        }
    }

    /// Explicit evaluation nodes if this domain is node-based.
    #[must_use]
    pub const fn get_nodes(&self) -> Option<&NumericValues> {
        match self {
            Self::Nodes { values, .. } => Some(values),
            Self::Interval { .. } | Self::HostAxis => None,
        }
    }

    /// Source physical unit attached directly to the domain, if any.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        match self {
            Self::Interval { unit, .. } => unit.as_ref(),
            Self::Nodes { values, .. } => values.get_unit(),
            Self::HostAxis => None,
        }
    }
}

impl From<(f64, f64)> for CurveDomain {
    fn from((start, end): (f64, f64)) -> Self {
        Self::Interval {
            start,
            end,
            periodic: false,
            unit: None,
        }
    }
}

impl From<NumericValues> for CurveDomain {
    fn from(values: NumericValues) -> Self {
        Self::nodes(values)
    }
}

/// Default fixed sample count for one-dimensional curves (`§19`).
pub const DEFAULT_CURVE_SAMPLES: usize = 101;
/// Maximum allowed fixed sample count or adaptive initial segment count.
pub(crate) const MAX_CURVE_SAMPLES: usize = 1_000_000;
/// Default initial segments for adaptive curve sampling.
pub const DEFAULT_ADAPTIVE_INITIAL_SEGMENTS: usize = 16;
/// Default maximum bisection depth for adaptive curve sampling.
pub const DEFAULT_ADAPTIVE_MAX_DEPTH: usize = 12;
/// Default maximum function evaluation budget for adaptive curve sampling.
pub const DEFAULT_ADAPTIVE_MAX_EVALS: usize = 65_536;

/// Sampling policy for a univariate or 2D parametric function curve.
#[derive(Debug, Clone)]
pub struct CurveSampling(pub(crate) CurveSamplingRepr);

#[derive(Debug, Clone)]
pub(crate) enum CurveSamplingRepr {
    Fixed {
        samples: usize,
        max_evals: Option<usize>,
    },
    Adaptive {
        atol: [f64; 2],
        rtol: f64,
        initial_segments: usize,
        max_depth: usize,
        max_evals: usize,
        second_derivative_bound: Option<[f64; 2]>,
    },
}

impl Default for CurveSampling {
    fn default() -> Self {
        Self(CurveSamplingRepr::Fixed {
            samples: DEFAULT_CURVE_SAMPLES,
            max_evals: None,
        })
    }
}

impl PartialEq for CurveSampling {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (
                CurveSamplingRepr::Fixed {
                    samples: s1,
                    max_evals: m1,
                },
                CurveSamplingRepr::Fixed {
                    samples: s2,
                    max_evals: m2,
                },
            ) => s1 == s2 && m1 == m2,
            (
                CurveSamplingRepr::Adaptive {
                    atol: a1,
                    rtol: r1,
                    initial_segments: i1,
                    max_depth: d1,
                    max_evals: e1,
                    second_derivative_bound: b1,
                },
                CurveSamplingRepr::Adaptive {
                    atol: a2,
                    rtol: r2,
                    initial_segments: i2,
                    max_depth: d2,
                    max_evals: e2,
                    second_derivative_bound: b2,
                },
            ) => {
                canon_bits(a1[0]) == canon_bits(a2[0])
                    && canon_bits(a1[1]) == canon_bits(a2[1])
                    && canon_bits(*r1) == canon_bits(*r2)
                    && i1 == i2
                    && d1 == d2
                    && e1 == e2
                    && match (b1, b2) {
                        (None, None) => true,
                        (Some(x), Some(y)) => {
                            canon_bits(x[0]) == canon_bits(y[0])
                                && canon_bits(x[1]) == canon_bits(y[1])
                        }
                        _ => false,
                    }
            }
            _ => false,
        }
    }
}

impl Eq for CurveSampling {}

fn check_non_negative(value: f64, role: &str) -> Result<f64> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(Error::Data(
            Diagnostic::new(
                DiagnosticKind::InvalidValue {
                    value: Some(RawKey::Float(value)),
                    constraint: "finite non-negative number".to_owned(),
                },
                format!("{role} must be finite and non-negative; got {value}"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
        ))
    }
}

impl CurveSampling {
    /// Uniformly sample `samples` points across the interval (`2 <= samples <= 1_000_000`).
    pub fn fixed(samples: usize) -> Result<Self> {
        if !(2..=MAX_CURVE_SAMPLES).contains(&samples) {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: Some(RawKey::from(ExactInteger::from(samples))),
                        constraint: format!("fixed curve samples in 2..={MAX_CURVE_SAMPLES}"),
                    },
                    format!(
                        "CurveSampling::fixed requires between 2 and {MAX_CURVE_SAMPLES} samples; got {samples}"
                    ),
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
            ));
        }
        Ok(Self(CurveSamplingRepr::Fixed {
            samples,
            max_evals: None,
        }))
    }

    /// Adaptive subdivision testing 1/4, 1/2, and 3/4 probes against each chord.
    ///
    /// A segment is accepted only when every component satisfies
    /// `|actual - interp| <= atol_j + rtol * max(|actual|, |interp|)` at all
    /// three interior probes (plus `M * dt^2 / 8` when a second-derivative
    /// bound `M` is configured).
    pub fn adaptive(atol: f64, rtol: f64) -> Result<Self> {
        let atol = check_non_negative(atol, "CurveSampling::adaptive atol")?;
        let rtol = check_non_negative(rtol, "CurveSampling::adaptive rtol")?;
        Ok(Self(CurveSamplingRepr::Adaptive {
            atol: [atol, atol],
            rtol,
            initial_segments: DEFAULT_ADAPTIVE_INITIAL_SEGMENTS,
            max_depth: DEFAULT_ADAPTIVE_MAX_DEPTH,
            max_evals: DEFAULT_ADAPTIVE_MAX_EVALS,
            second_derivative_bound: None,
        }))
    }

    /// Configure component-specific absolute tolerances `(atol_x, atol_y)` for
    /// 2D parametric curves whose output axes have distinct units or scales.
    pub fn atol_components(mut self, atol_x: f64, atol_y: f64) -> Result<Self> {
        let atol_x = check_non_negative(atol_x, "CurveSampling atol_x")?;
        let atol_y = check_non_negative(atol_y, "CurveSampling atol_y")?;
        match &mut self.0 {
            CurveSamplingRepr::Adaptive { atol, .. } => {
                *atol = [atol_x, atol_y];
                Ok(self)
            }
            CurveSamplingRepr::Fixed { .. } => Err(Error::Data(
                "CurveSampling::atol_components applies only to adaptive sampling".into(),
            )),
        }
    }

    /// Set the initial uniform segment count before adaptive refinement (`1 <= segments <= 1_000_000`).
    pub fn initial_segments(mut self, segments: usize) -> Result<Self> {
        if !(1..=MAX_CURVE_SAMPLES).contains(&segments) {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: Some(RawKey::from(ExactInteger::from(segments))),
                        constraint: format!("initial_segments in 1..={MAX_CURVE_SAMPLES}"),
                    },
                    format!(
                        "CurveSampling::initial_segments requires between 1 and {MAX_CURVE_SAMPLES} segments; got {segments}"
                    ),
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Bind)),
            ));
        }
        match &mut self.0 {
            CurveSamplingRepr::Adaptive {
                initial_segments, ..
            } => {
                *initial_segments = segments;
                Ok(self)
            }
            CurveSamplingRepr::Fixed { .. } => Err(Error::Data(
                "CurveSampling::initial_segments applies only to adaptive sampling".into(),
            )),
        }
    }

    /// Set the maximum bisection depth (`0` tests the initial segments without subdividing).
    pub fn max_depth(mut self, depth: usize) -> Result<Self> {
        match &mut self.0 {
            CurveSamplingRepr::Adaptive { max_depth, .. } => {
                *max_depth = depth;
                Ok(self)
            }
            CurveSamplingRepr::Fixed { .. } => Err(Error::Data(
                "CurveSampling::max_depth applies only to adaptive sampling".into(),
            )),
        }
    }

    /// Cap the total number of function evaluations allowed for one sampling run.
    ///
    /// Setting `0` imposes a zero evaluation budget and fails with
    /// [`crate::errors::BudgetResource::FunctionEvaluations`] on the first evaluation.
    #[must_use]
    pub const fn max_evals(mut self, limit: usize) -> Self {
        match &mut self.0 {
            CurveSamplingRepr::Fixed { max_evals, .. } => *max_evals = Some(limit),
            CurveSamplingRepr::Adaptive { max_evals, .. } => *max_evals = limit,
        }
        self
    }

    /// Require the linear-interpolation error bound `M * dt^2 / 8` using a
    /// caller-supplied global upper bound `M >= 0` on `|f''(t)|`.
    pub fn second_derivative_bound(mut self, bound: f64) -> Result<Self> {
        let bound = check_non_negative(bound, "CurveSampling second_derivative_bound")?;
        match &mut self.0 {
            CurveSamplingRepr::Adaptive {
                second_derivative_bound,
                ..
            } => {
                *second_derivative_bound = Some([bound, bound]);
                Ok(self)
            }
            CurveSamplingRepr::Fixed { .. } => Err(Error::Data(
                "CurveSampling::second_derivative_bound applies only to adaptive sampling".into(),
            )),
        }
    }

    /// Require component-wise second-derivative bounds `(M_x, M_y)` for 2D parametric curves.
    pub fn second_derivative_bounds(mut self, bound_x: f64, bound_y: f64) -> Result<Self> {
        let bound_x = check_non_negative(bound_x, "CurveSampling second_derivative_bound x")?;
        let bound_y = check_non_negative(bound_y, "CurveSampling second_derivative_bound y")?;
        match &mut self.0 {
            CurveSamplingRepr::Adaptive {
                second_derivative_bound,
                ..
            } => {
                *second_derivative_bound = Some([bound_x, bound_y]);
                Ok(self)
            }
            CurveSamplingRepr::Fixed { .. } => Err(Error::Data(
                "CurveSampling::second_derivative_bounds applies only to adaptive sampling".into(),
            )),
        }
    }

    /// Whether adaptive subdivision is selected.
    #[must_use]
    pub const fn is_adaptive(&self) -> bool {
        matches!(self.0, CurveSamplingRepr::Adaptive { .. })
    }

    /// Configured fixed sample count, when using fixed sampling.
    #[must_use]
    pub const fn get_samples(&self) -> Option<usize> {
        match self.0 {
            CurveSamplingRepr::Fixed { samples, .. } => Some(samples),
            CurveSamplingRepr::Adaptive { .. } => None,
        }
    }

    /// Configured absolute tolerance pair `[atol_x_or_y, atol_y]`, when adaptive.
    #[must_use]
    pub const fn get_atol(&self) -> Option<[f64; 2]> {
        match self.0 {
            CurveSamplingRepr::Adaptive { atol, .. } => Some(atol),
            CurveSamplingRepr::Fixed { .. } => None,
        }
    }

    /// Configured relative tolerance, when adaptive.
    #[must_use]
    pub const fn get_rtol(&self) -> Option<f64> {
        match self.0 {
            CurveSamplingRepr::Adaptive { rtol, .. } => Some(rtol),
            CurveSamplingRepr::Fixed { .. } => None,
        }
    }

    /// Configured initial segment count, when adaptive.
    #[must_use]
    pub const fn get_initial_segments(&self) -> Option<usize> {
        match self.0 {
            CurveSamplingRepr::Adaptive {
                initial_segments, ..
            } => Some(initial_segments),
            CurveSamplingRepr::Fixed { .. } => None,
        }
    }

    /// Configured maximum bisection depth, when adaptive.
    #[must_use]
    pub const fn get_max_depth(&self) -> Option<usize> {
        match self.0 {
            CurveSamplingRepr::Adaptive { max_depth, .. } => Some(max_depth),
            CurveSamplingRepr::Fixed { .. } => None,
        }
    }

    /// Configured function evaluation limit, if any.
    #[must_use]
    pub const fn get_max_evals(&self) -> Option<usize> {
        match self.0 {
            CurveSamplingRepr::Fixed { max_evals, .. } => max_evals,
            CurveSamplingRepr::Adaptive { max_evals, .. } => Some(max_evals),
        }
    }

    /// Configured second-derivative upper bound pair `[M_x_or_y, M_y]`, if set.
    #[must_use]
    pub const fn get_second_derivative_bound(&self) -> Option<[f64; 2]> {
        match self.0 {
            CurveSamplingRepr::Adaptive {
                second_derivative_bound,
                ..
            } => second_derivative_bound,
            CurveSamplingRepr::Fixed { .. } => None,
        }
    }
}

/// One contiguous defined run within a [`SampleResult`], bounded by explicit `None` gaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleSegment {
    start: usize,
    len: usize,
}

impl SampleSegment {
    pub(crate) const fn new(start: usize, len: usize) -> Self {
        Self { start, len }
    }

    /// Inclusive start index into [`SampleResult::parameters`], `x`, and `y`.
    #[must_use]
    pub const fn start(&self) -> usize {
        self.start
    }

    /// Exclusive end index (`start + len`).
    #[must_use]
    pub const fn end(&self) -> usize {
        self.start + self.len
    }

    /// Number of defined sample points in this run.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether the run contains zero points.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Native owning payload branch inside a [`SampleResult`] (`§19` / `27az`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SampleValue {
    /// Piecewise-linear 2D curve geometry in source coordinates.
    Geometry2D(Geometry2D),
}

#[derive(Debug)]
struct SampleData {
    parameters: NumericValues,
    x: NumericValues,
    y: NumericValues,
    defined: BooleanValues,
    value: SampleValue,
    segments: Arc<[SampleSegment]>,
    periodic: bool,
    closed: bool,
    evaluations: usize,
    max_depth_reached: usize,
    domains: ResultDomains,
}

/// Owning scientific result from one univariate or 2D parametric curve sampling.
///
/// Generated function samples carry parameter-domain identity and never
/// fabricate observation [`crate::data::SourceRows`]; member queries return
/// `Ok(None)` for valid parameter positions.
#[derive(Debug, Clone)]
pub struct SampleResult(Arc<SampleData>);

impl SampleResult {
    #[expect(
        clippy::too_many_arguments,
        reason = "assembles immutable owning sample columns, geometry, runs and diagnostics once"
    )]
    pub(crate) fn new(
        owner: Option<&ElementRef>,
        parameters: NumericValues,
        x: NumericValues,
        y: NumericValues,
        defined: BooleanValues,
        geometry: Geometry2D,
        segments: Vec<SampleSegment>,
        periodic: bool,
        closed: bool,
        evaluations: usize,
        max_depth_reached: usize,
    ) -> Result<Self> {
        let domains = build_sample_domains(owner, &parameters, &x, &y, &defined)?;
        Ok(Self(crate::data::source::source_arc(SampleData {
            parameters,
            x,
            y,
            defined,
            value: SampleValue::Geometry2D(geometry),
            segments: segments.into(),
            periodic,
            closed,
            evaluations,
            max_depth_reached,
            domains,
        })?))
    }

    /// Bind this sampled result to the actual producing layer reference without re-evaluating.
    pub(crate) fn bind_owner(&self, owner: &ElementRef) -> Result<Self> {
        let data = &self.0;
        let domains = build_sample_domains(
            Some(owner),
            &data.parameters,
            &data.x,
            &data.y,
            &data.defined,
        )?;
        Ok(Self(crate::data::source::source_arc(SampleData {
            parameters: data.parameters.clone(),
            x: data.x.clone(),
            y: data.y.clone(),
            defined: data.defined.clone(),
            value: data.value.clone(),
            segments: data.segments.clone(),
            periodic: data.periodic,
            closed: data.closed,
            evaluations: data.evaluations,
            max_depth_reached: data.max_depth_reached,
            domains,
        })?))
    }

    /// Evaluated parameter coordinates (`x` for univariate lines, `t` for parametric curves).
    #[must_use]
    pub fn parameters(&self) -> &NumericValues {
        &self.0.parameters
    }

    /// Evaluated x coordinates in source quantity space (nullable at `None` gaps).
    #[must_use]
    pub fn x(&self) -> &NumericValues {
        &self.0.x
    }

    /// Evaluated y coordinates in source quantity space (nullable at `None` gaps).
    #[must_use]
    pub fn y(&self) -> &NumericValues {
        &self.0.y
    }

    /// Boolean validity mask indicating defined points vs explicit `None` gaps.
    #[must_use]
    pub fn defined(&self) -> &BooleanValues {
        &self.0.defined
    }

    /// Real 2D piecewise-linear geometry in source coordinates, ready for supplied rendering.
    #[must_use]
    pub fn geometry(&self) -> &Geometry2D {
        match &self.0.value {
            SampleValue::Geometry2D(geometry) => geometry,
        }
    }

    /// Native owning value union for this sampled curve.
    #[must_use]
    pub fn value(&self) -> &SampleValue {
        &self.0.value
    }

    /// Contiguous defined runs separated by explicit `None` gaps.
    #[must_use]
    pub fn segments(&self) -> &[SampleSegment] {
        &self.0.segments
    }

    /// Whether periodic half-open sampling was configured.
    #[must_use]
    pub fn periodic(&self) -> bool {
        self.0.periodic
    }

    /// Whether the periodic seam closed across defined boundary points.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.0.closed
    }

    /// Exact number of function evaluations executed in this sampling run.
    #[must_use]
    pub fn evaluations(&self) -> usize {
        self.0.evaluations
    }

    /// Maximum adaptive subdivision depth actually reached (`0` for fixed/nodes).
    #[must_use]
    pub fn max_depth_reached(&self) -> usize {
        self.0.max_depth_reached
    }

    /// Actual scientific domains of this owning result.
    #[must_use]
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    /// Read observation membership at `address` in the single parameter domain.
    ///
    /// Generated curve points have no source observations and return `Ok(None)`.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    /// Read observation membership in an explicitly selected domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
}

fn build_sample_domains(
    owner: Option<&ElementRef>,
    parameters: &NumericValues,
    x: &NumericValues,
    y: &NumericValues,
    defined: &BooleanValues,
) -> Result<ResultDomains> {
    let count = parameters.len();
    let members = vec![None; count];
    let components = vec![
        DataComponentInfo::scientific_with_members(
            "parameters",
            &DataPayload::Numeric(parameters.clone()),
            &members,
        )?,
        DataComponentInfo::scientific_with_members(
            "x",
            &DataPayload::Numeric(x.clone()),
            &members,
        )?,
        DataComponentInfo::scientific_with_members(
            "y",
            &DataPayload::Numeric(y.clone()),
            &members,
        )?,
        DataComponentInfo::scientific_with_members(
            "defined",
            &DataPayload::Boolean(defined.clone()),
            &members,
        )?,
    ];
    let mut domains = ResultDomains::default();
    let reference = if let Some(owner) = owner {
        DataDomainRef::scientific(owner, None)
    } else {
        let synthetic = crate::Layer::new([]);
        DataDomainRef::scientific(synthetic.reference(), None)
    };
    let info = DataDomainInfo::bound(reference, count, None, components);
    domains.push_info(info, members)?;
    Ok(domains)
}
