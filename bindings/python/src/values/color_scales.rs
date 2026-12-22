//! Python wrappers for `Normalization`, `ColorExtremes`, and `ComponentColorScale` (`22` / `22a`).

use lichtung_plot as core;
use lichtung_plot::scales::{
    ColorCombination, ColorDomain, ColorExtremes, ColorLut, ColorSpace, ComponentColorScale,
    GamutPolicy, HueDirection, Normalization, OutsidePolicy, TableSampling, TableShape,
};
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFloat, PyInt, PyString, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use super::policy::{PyColorDomain, PyContinuousColorScale};
use super::theme::{PyColor, PyOpaqueColor};
use crate::callbacks::{self, CallbackRoots};
use crate::native_error;

/// Parse a `Color`, `OpaqueColor`, or hex `#RRGGBB[AA]` / namespaced named string into `core::Color`.
pub(crate) fn extract_color_any(value: &Bound<'_, PyAny>) -> PyResult<core::Color> {
    if let Ok(c) = value.extract::<PyRef<'_, PyColor>>() {
        return Ok(c.native);
    }
    if let Ok(c) = value.extract::<PyRef<'_, PyOpaqueColor>>() {
        return Ok(c.native.into());
    }
    if let Ok(s) = value.extract::<&str>() {
        if s.starts_with('#') {
            return core::Color::hex(s).map_err(native_error);
        }
        if s.contains(':') {
            return core::Color::named(s).map_err(native_error);
        }
        return Err(crate::data_error(format!(
            "color string {s:?} must be ASCII hex (#RRGGBB or #RRGGBBAA) or namespaced ('css:...', 'xkcd:...', 'crayon:...')"
        )));
    }
    Err(PyTypeError::new_err(
        "expected Color, OpaqueColor, or hex/namespaced color string",
    ))
}

/// Parse an `OpaqueColor`, opaque hex `#RRGGBB`, or namespaced named string into `OpaqueColor`.
/// Rejects `Color` values (which may carry alpha) and 8-digit `#RRGGBBAA` hex strings.
pub(crate) fn extract_opaque_color_any(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::style::OpaqueColor> {
    if let Ok(c) = value.extract::<PyRef<'_, PyOpaqueColor>>() {
        return Ok(c.native);
    }
    if let Ok(s) = value.extract::<&str>() {
        if s.starts_with('#') {
            return core::style::OpaqueColor::hex(s).map_err(native_error);
        }
        if s.contains(':') {
            return core::style::OpaqueColor::named(s).map_err(native_error);
        }
        return Err(crate::data_error(format!(
            "opaque color string {s:?} must be ASCII hex (#RRGGBB) or namespaced ('css:...', 'xkcd:...', 'crayon:...')"
        )));
    }
    Err(PyTypeError::new_err(
        "expected OpaqueColor or opaque hex (#RRGGBB)/namespaced color string",
    ))
}

#[pyclass(name = "Normalization", module = "lichtung_plot.scales", weakref)]
pub(crate) struct PyNormalization {
    native: Option<Normalization>,
    roots: CallbackRoots,
}

impl PyNormalization {
    pub(crate) fn plain(native: Normalization) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
        }
    }

    pub(crate) fn from_parts(native: Normalization, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn cleared() -> PyErr {
        PyRuntimeError::new_err("this Normalization has been cleared by garbage collection")
    }

    pub(crate) fn live_native(&self, py: Python<'_>) -> PyResult<&Normalization> {
        callbacks::ensure_live(py, &self.roots)?;
        self.native.as_ref().ok_or_else(Self::cleared)
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(Normalization, CallbackRoots)> {
        let native = self.live_native(py)?.clone();
        let roots = callbacks::clone_roots(py, &self.roots)?;
        Ok((native, roots))
    }
}

#[pymethods]
impl PyNormalization {
    #[staticmethod]
    fn linear() -> Self {
        Self::plain(Normalization::linear())
    }

    #[staticmethod]
    #[pyo3(signature = (base = 10.0))]
    fn log(base: f64) -> PyResult<Self> {
        Ok(Self::plain(Normalization::log(base).map_err(native_error)?))
    }

    #[staticmethod]
    #[pyo3(signature = (linthresh, *, linscale = 1.0, base = 10.0))]
    fn symlog(linthresh: f64, linscale: f64, base: f64) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::symlog(linthresh, linscale, base).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (linear_width = 1.0))]
    fn asinh(linear_width: f64) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::asinh(linear_width).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    fn power(gamma: f64) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::power(gamma).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    fn two_slope(vcenter: f64) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::two_slope(vcenter).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    fn control_points(points: Vec<(f64, f64)>) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::control_points(points).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    fn cyclic(start: f64, period: f64) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::cyclic(start, period).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    #[pyo3(signature = (boundaries, *, right_closed = false))]
    fn binned(boundaries: Vec<f64>, right_closed: bool) -> PyResult<Self> {
        Ok(Self::plain(
            Normalization::binned(boundaries, right_closed).map_err(native_error)?,
        ))
    }

    #[staticmethod]
    fn function(
        forward: &Bound<'_, PyAny>,
        inverse: &Bound<'_, PyAny>,
        py: Python<'_>,
    ) -> PyResult<Self> {
        let (native, roots) = callbacks::normalization_functions(py, forward, inverse)?;
        Ok(Self::from_parts(native, roots))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.live_native(py)?.kind_name())
    }

    #[getter]
    fn is_portable(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_portable())
    }

    #[getter]
    fn base(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::Log { base } | Normalization::SymLog { base, .. } => Some(*base),
            _ => None,
        })
    }

    #[getter]
    fn linthresh(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::SymLog { linthresh, .. } => Some(*linthresh),
            _ => None,
        })
    }

    #[getter]
    fn linscale(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::SymLog { linscale, .. } => Some(*linscale),
            _ => None,
        })
    }

    #[getter]
    fn linear_width(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::Asinh { linear_width } => Some(*linear_width),
            _ => None,
        })
    }

    #[getter]
    fn gamma(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::Power { gamma } => Some(*gamma),
            _ => None,
        })
    }

    #[getter]
    fn vcenter(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::TwoSlope { vcenter } => Some(*vcenter),
            _ => None,
        })
    }

    #[getter]
    fn points(&self, py: Python<'_>) -> PyResult<Option<Vec<(f64, f64)>>> {
        Ok(match self.live_native(py)? {
            Normalization::ControlPoints { values, positions } => Some(
                values
                    .iter()
                    .copied()
                    .zip(positions.iter().copied())
                    .collect(),
            ),
            _ => None,
        })
    }

    #[getter]
    fn start(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::Cyclic { start, .. } => Some(*start),
            _ => None,
        })
    }

    #[getter]
    fn period(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(match self.live_native(py)? {
            Normalization::Cyclic { period, .. } => Some(*period),
            _ => None,
        })
    }

    #[getter]
    fn boundaries(&self, py: Python<'_>) -> PyResult<Option<Vec<f64>>> {
        Ok(match self.live_native(py)? {
            Normalization::Binned { boundaries, .. } => Some(boundaries.to_vec()),
            _ => None,
        })
    }

    #[getter]
    fn right_closed(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        Ok(match self.live_native(py)? {
            Normalization::Binned { right_closed, .. } => Some(*right_closed),
            _ => None,
        })
    }

    #[getter]
    fn closed(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(match self.live_native(py)? {
            Normalization::Binned { right_closed, .. } => {
                Some(if *right_closed { "right" } else { "left" })
            }
            _ => None,
        })
    }

    fn forward(slf: &Bound<'_, Self>, x: f64) -> PyResult<f64> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| native.forward_scalar(x),
        )
    }

    fn inverse(slf: &Bound<'_, Self>, domain: (f64, f64), t: f64) -> PyResult<f64> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| native.inverse(domain, t),
        )
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.extract::<PyRef<'_, Self>>() else {
            return Ok(false);
        };
        Ok(self.live_native(py)? == other.live_native(py)?)
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((inner.native.take(), std::mem::take(&mut inner.roots)))
        } else {
            None
        };
        drop(dropped);
    }
}

#[pyclass(
    name = "ColorExtremes",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyColorExtremes {
    pub(crate) native: ColorExtremes,
}

#[pymethods]
impl PyColorExtremes {
    #[new]
    #[pyo3(signature = (*, under = None, over = None, missing = None))]
    fn new(
        under: Option<&Bound<'_, PyAny>>,
        over: Option<&Bound<'_, PyAny>>,
        missing: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: ColorExtremes::with(
                under.map(extract_color_any).transpose()?,
                over.map(extract_color_any).transpose()?,
                missing.map(extract_color_any).transpose()?,
            ),
        })
    }

    #[getter]
    fn under(&self) -> Option<PyColor> {
        self.native.under.map(|native| PyColor { native })
    }

    #[getter]
    fn over(&self) -> Option<PyColor> {
        self.native.over.map(|native| PyColor { native })
    }

    #[getter]
    fn missing(&self) -> Option<PyColor> {
        self.native.missing.map(|native| PyColor { native })
    }
}

fn extract_lut_cell(cell: &Bound<'_, PyAny>) -> PyResult<core::Color> {
    if let Ok(c) = extract_color_any(cell) {
        return Ok(c);
    }
    if cell.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(
            "invalid LUT color string (expected #RRGGBB[AA] or namespaced color)",
        ));
    }
    let items: Vec<Bound<'_, PyAny>> = cell
        .try_iter()
        .map_err(|_| {
            PyTypeError::new_err(
                "LUT cell must be Color, OpaqueColor, hex/named str, or (r, g, b[, a]) sequence",
            )
        })?
        .collect::<PyResult<_>>()?;
    if items.len() != 3 && items.len() != 4 {
        return Err(PyValueError::new_err(format!(
            "LUT cell tuple must have 3 (RGB) or 4 (RGBA) channels; got {}",
            items.len()
        )));
    }
    if items.iter().any(PyAnyMethods::is_instance_of::<PyBool>) {
        return Err(PyTypeError::new_err(
            "LUT cell channels must be numeric (int or float), not bool",
        ));
    }
    let all_int = items
        .iter()
        .take(3)
        .all(PyAnyMethods::is_instance_of::<PyInt>);
    let is_uint8_elem = items[0]
        .get_type()
        .name()
        .is_ok_and(|n| n.to_string().contains("uint8") || n.to_string().contains("int"));
    if all_int || is_uint8_elem {
        let r: u8 = items[0]
            .extract()
            .map_err(|_| PyValueError::new_err("integer LUT RGB channel must be in 0..=255"))?;
        let g: u8 = items[1]
            .extract()
            .map_err(|_| PyValueError::new_err("integer LUT RGB channel must be in 0..=255"))?;
        let b: u8 = items[2]
            .extract()
            .map_err(|_| PyValueError::new_err("integer LUT RGB channel must be in 0..=255"))?;
        let a = if items.len() == 4 {
            if items[3].is_instance_of::<PyFloat>()
                || items[3]
                    .get_type()
                    .name()
                    .is_ok_and(|n| n.to_string().contains("float"))
            {
                items[3].extract::<f64>()?
            } else {
                let ab: u8 = items[3].extract().map_err(|_| {
                    PyValueError::new_err("integer LUT alpha channel must be in 0..=255")
                })?;
                f64::from(ab) / 255.0
            }
        } else {
            1.0
        };
        return core::Color::rgba(r, g, b, a).map_err(native_error);
    }
    let rf: f64 = items[0].extract()?;
    let gf: f64 = items[1].extract()?;
    let bf: f64 = items[2].extract()?;
    if ![rf, gf, bf]
        .into_iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
    {
        return Err(PyValueError::new_err(format!(
            "float LUT RGB channels must be finite in [0, 1]; got ({rf}, {gf}, {bf})"
        )));
    }
    let af: f64 = if items.len() == 4 {
        items[3].extract()?
    } else {
        1.0
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated in [0.0, 1.0]"
    )]
    let to_u8 = |v: f64| (v * 255.0).round() as u8;
    core::Color::rgba(to_u8(rf), to_u8(gf), to_u8(bf), af).map_err(native_error)
}

fn extract_color_lut(value: &Bound<'_, PyAny>) -> PyResult<ColorLut> {
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(
            "ComponentColorScale.table lut must be a 2D sequence of colors or [ny, nx, 3|4] array",
        ));
    }
    // Check optional ndarray rank early to catch transposed/1D/4D mistakes cleanly.
    if let Ok(ndim_obj) = value.getattr("ndim") {
        if let Ok(ndim) = ndim_obj.extract::<usize>() {
            if ndim != 3 && ndim != 2 {
                return Err(PyValueError::new_err(format!(
                    "bivariate LUT array must have shape [ny, nx, 3|4] (ndim=3) or [ny, nx] colors (ndim=2); got ndim={ndim}"
                )));
            }
            if ndim == 3 {
                if let Ok(shape) = value.getattr("shape")?.extract::<Vec<usize>>() {
                    if shape[2] != 3 && shape[2] != 4 {
                        return Err(PyValueError::new_err(format!(
                            "bivariate LUT array last dimension must be 3 (RGB) or 4 (RGBA); got shape {shape:?}"
                        )));
                    }
                }
            }
        }
    }
    let rows: Vec<Bound<'_, PyAny>> = value
        .try_iter()
        .map_err(|_| PyTypeError::new_err("bivariate LUT must be iterable along rows"))?
        .collect::<PyResult<_>>()?;
    if rows.is_empty() {
        return Err(crate::data_error(
            "bivariate color LUT must have at least 1 row",
        ));
    }
    let ny = rows.len();
    let mut nx: Option<usize> = None;
    let mut entries = Vec::new();
    for row in rows {
        let cols: Vec<Bound<'_, PyAny>> = row
            .try_iter()
            .map_err(|_| PyTypeError::new_err("bivariate LUT row must be iterable"))?
            .collect::<PyResult<_>>()?;
        match nx {
            None => {
                if cols.is_empty() {
                    return Err(crate::data_error(
                        "bivariate color LUT must have at least 1 column",
                    ));
                }
                nx = Some(cols.len());
                entries.reserve(ny * cols.len());
            }
            Some(expected) if cols.len() != expected => {
                return Err(crate::data_error(format!(
                    "bivariate color LUT rows must have uniform width {expected}; got {}",
                    cols.len()
                )));
            }
            _ => {}
        }
        for cell in cols {
            entries.push(extract_lut_cell(&cell)?);
        }
    }
    ColorLut::new(ny, nx.unwrap_or(0), entries).map_err(native_error)
}

#[pyclass(name = "ComponentColorScale", module = "lichtung_plot.scales", weakref)]
pub(crate) struct PyComponentColorScale {
    native: Option<ComponentColorScale>,
    roots: CallbackRoots,
}

impl PyComponentColorScale {
    pub(crate) fn from_parts(native: ComponentColorScale, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn cleared() -> PyErr {
        PyRuntimeError::new_err("this ComponentColorScale has been cleared by garbage collection")
    }

    pub(crate) fn live_native(&self, py: Python<'_>) -> PyResult<&ComponentColorScale> {
        callbacks::ensure_live(py, &self.roots)?;
        self.native.as_ref().ok_or_else(Self::cleared)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(ComponentColorScale, CallbackRoots)> {
        let native = self.live_native(py)?.clone();
        let roots = callbacks::clone_roots(py, &self.roots)?;
        Ok((native, roots))
    }
}

fn extract_domain_pair(pair: &Bound<'_, PyTuple>) -> PyResult<[Option<ColorDomain>; 2]> {
    if pair.len() != 2 {
        return Err(PyTypeError::new_err(format!(
            "domains must be a 2-tuple of (ColorDomain | (min, max) | None, ...); got {} elements",
            pair.len()
        )));
    }
    let d0 = super::policy::extract_optional_color_domain(&pair.get_item(0)?)?;
    let d1 = super::policy::extract_optional_color_domain(&pair.get_item(1)?)?;
    Ok([d0, d1])
}

type NormPair<'py> = (
    Option<PyRef<'py, PyNormalization>>,
    Option<PyRef<'py, PyNormalization>>,
);

#[pymethods]
impl PyComponentColorScale {
    #[staticmethod]
    #[expect(
        clippy::too_many_arguments,
        reason = "complete 2D bivariate table color-scale constructor mirrors DF16 22a"
    )]
    #[pyo3(signature = (
        lut,
        *,
        sampling = "cells",
        space = "oklab",
        hue_direction = "shorter",
        gamut = "reduce_chroma",
        shape = "square",
        outside = None,
        missing = None,
        domains = None,
        normalizations = None,
        labels = None,
    ))]
    fn table(
        py: Python<'_>,
        lut: &Bound<'_, PyAny>,
        sampling: &str,
        space: &str,
        hue_direction: &str,
        gamut: &str,
        shape: &str,
        outside: Option<&Bound<'_, PyAny>>,
        missing: Option<&Bound<'_, PyAny>>,
        domains: Option<&Bound<'_, PyTuple>>,
        normalizations: Option<NormPair<'_>>,
        labels: Option<(Option<String>, Option<String>)>,
    ) -> PyResult<Self> {
        let color_lut = extract_color_lut(lut)?;
        let outside_policy = match outside {
            None => OutsidePolicy::Clamp,
            Some(obj) => {
                if let Ok(s) = obj.extract::<&str>() {
                    if s == "clamp" {
                        OutsidePolicy::Clamp
                    } else {
                        OutsidePolicy::Color(extract_color_any(obj)?)
                    }
                } else {
                    OutsidePolicy::Color(extract_color_any(obj)?)
                }
            }
        };
        let mut native = ComponentColorScale::table(color_lut)
            .map_err(native_error)?
            .sampling(TableSampling::parse(sampling).map_err(native_error)?)
            .map_err(native_error)?
            .space(ColorSpace::parse(space).map_err(native_error)?)
            .map_err(native_error)?
            .hue_direction(HueDirection::parse(hue_direction).map_err(native_error)?)
            .map_err(native_error)?
            .gamut(GamutPolicy::parse(gamut).map_err(native_error)?)
            .map_err(native_error)?
            .shape(TableShape::parse(shape).map_err(native_error)?)
            .map_err(native_error)?
            .outside(outside_policy)
            .map_err(native_error)?
            .missing(missing.map(extract_color_any).transpose()?);
        let mut roots = Vec::new();
        if let Some((n0, n1)) = normalizations {
            let (norm0, r0) = match n0 {
                Some(v) => v.snapshot(py)?,
                None => (Normalization::Linear, Vec::new()),
            };
            let (norm1, r1) = match n1 {
                Some(v) => v.snapshot(py)?,
                None => (Normalization::Linear, Vec::new()),
            };
            roots.extend(r0);
            roots.extend(r1);
            let pins = callbacks::clone_roots(py, &roots)?;
            native = callbacks::with_operation(
                py,
                pins,
                None,
                core::operation::OperationOptions::default(),
                move |_| native.table_normalizations([norm0, norm1]),
            )?;
        }
        if let Some(domains) = domains {
            let pair = extract_domain_pair(domains)?;
            let pins = callbacks::clone_roots(py, &roots)?;
            native = callbacks::with_operation(
                py,
                pins,
                None,
                core::operation::OperationOptions::default(),
                move |_| native.table_domains(pair),
            )?;
        }
        if let Some((l0, l1)) = labels {
            native = native.labels([l0, l1]).map_err(native_error)?;
        }
        Ok(Self::from_parts(native, roots))
    }

    #[staticmethod]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts Python sequences into owned Vec"
    )]
    #[pyo3(signature = (scales, *, mode = "srgb_add", missing = None, labels = None))]
    fn combine(
        py: Python<'_>,
        scales: Vec<PyRef<'_, PyContinuousColorScale>>,
        mode: &str,
        missing: Option<&Bound<'_, PyAny>>,
        labels: Option<Vec<Option<String>>>,
    ) -> PyResult<Self> {
        let comb = ColorCombination::parse(mode).map_err(native_error)?;
        let mut raw_scales = Vec::with_capacity(scales.len());
        let mut roots = Vec::new();
        for s in &scales {
            let (sn, sr) = s.snapshot(py)?;
            raw_scales.push(sn);
            roots.extend(sr);
        }
        let mut native = ComponentColorScale::combine(raw_scales, comb)
            .map_err(native_error)?
            .missing(missing.map(extract_color_any).transpose()?);
        if let Some(labs) = labels {
            native = native.labels(labs).map_err(native_error)?;
        }
        Ok(Self::from_parts(native, roots))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(self.live_native(py)?.kind_name())
    }

    #[getter]
    fn arity(&self, py: Python<'_>) -> PyResult<usize> {
        Ok(self.live_native(py)?.arity())
    }

    #[getter]
    fn sampling(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self
            .live_native(py)?
            .get_sampling()
            .map(TableSampling::as_str))
    }

    #[getter]
    fn space(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self.live_native(py)?.get_space().map(ColorSpace::as_str))
    }

    #[getter]
    fn hue_direction(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self
            .live_native(py)?
            .get_hue_direction()
            .map(HueDirection::as_str))
    }

    #[getter]
    fn gamut(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self.live_native(py)?.get_gamut().map(GamutPolicy::as_str))
    }

    #[getter]
    fn shape(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self.live_native(py)?.get_shape().map(TableShape::as_str))
    }

    #[getter]
    fn combination(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        Ok(self
            .live_native(py)?
            .get_combination()
            .map(ColorCombination::as_str))
    }

    #[getter]
    fn missing(&self, py: Python<'_>) -> PyResult<Option<PyColor>> {
        Ok(self
            .live_native(py)?
            .get_missing()
            .map(|native| PyColor { native }))
    }

    #[getter]
    fn labels(&self, py: Python<'_>) -> PyResult<Vec<Option<String>>> {
        Ok(self.live_native(py)?.get_labels().to_vec())
    }

    #[getter]
    fn lut_shape(&self, py: Python<'_>) -> PyResult<Option<(usize, usize)>> {
        Ok(self
            .live_native(py)?
            .get_lut()
            .map(|l| (l.rows(), l.cols())))
    }

    #[getter]
    fn outside<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        match self.live_native(py)?.get_outside() {
            Some(OutsidePolicy::Clamp) => Ok(Some(PyString::new(py, "clamp").into_any())),
            Some(OutsidePolicy::Color(native)) => {
                Ok(Some(Bound::new(py, PyColor { native })?.into_any()))
            }
            None | Some(_) => Ok(None),
        }
    }

    #[getter]
    fn domains(&self, py: Python<'_>) -> PyResult<Vec<Option<PyColorDomain>>> {
        let native = self.live_native(py)?;
        Ok((0..native.arity())
            .map(|i| {
                native
                    .get_component_domain(i)
                    .cloned()
                    .map(|native| PyColorDomain { native })
            })
            .collect())
    }

    #[getter]
    fn normalizations(&self, py: Python<'_>) -> PyResult<Vec<PyNormalization>> {
        let (native, roots) = self.snapshot(py)?;
        let mut out = Vec::with_capacity(native.arity());
        for i in 0..native.arity() {
            let norm = native
                .get_component_normalization(i)
                .cloned()
                .unwrap_or(Normalization::Linear);
            let nr = if norm.is_portable() {
                Vec::new()
            } else {
                callbacks::clone_roots(py, &roots)?
            };
            out.push(PyNormalization::from_parts(norm, nr));
        }
        Ok(out)
    }

    #[getter]
    fn scales(&self, py: Python<'_>) -> PyResult<Option<Vec<PyContinuousColorScale>>> {
        let (native, roots) = self.snapshot(py)?;
        match native.get_scales() {
            None => Ok(None),
            Some(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let sr = if item.is_portable() {
                        Vec::new()
                    } else {
                        callbacks::clone_roots(py, &roots)?
                    };
                    out.push(PyContinuousColorScale::from_parts(item.clone(), sr));
                }
                Ok(Some(out))
            }
        }
    }

    #[getter]
    fn entries(&self, py: Python<'_>) -> PyResult<Option<Vec<Vec<PyColor>>>> {
        let Some(lut) = self.live_native(py)?.get_lut() else {
            return Ok(None);
        };
        let mut rows = Vec::with_capacity(lut.rows());
        for j in 0..lut.rows() {
            let mut row = Vec::with_capacity(lut.cols());
            for i in 0..lut.cols() {
                row.push(PyColor {
                    native: lut.entries()[j * lut.cols() + i],
                });
            }
            rows.push(row);
        }
        Ok(Some(rows))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors ComponentColorScale optional override parameters"
    )]
    #[pyo3(signature = (
        *,
        sampling = None,
        space = None,
        hue_direction = None,
        gamut = None,
        shape = None,
        outside = None,
        missing = None,
        domains = None,
        normalizations = None,
        labels = None,
    ))]
    fn copy_with(
        slf: &Bound<'_, Self>,
        sampling: Option<&str>,
        space: Option<&str>,
        hue_direction: Option<&str>,
        gamut: Option<&str>,
        shape: Option<&str>,
        outside: Option<&Bound<'_, PyAny>>,
        missing: Option<&Bound<'_, PyAny>>,
        domains: Option<&Bound<'_, PyTuple>>,
        normalizations: Option<NormPair<'_>>,
        labels: Option<Vec<Option<String>>>,
    ) -> PyResult<Self> {
        let py = slf.py();
        let (mut native, mut roots) = slf.try_borrow()?.snapshot(py)?;
        if let Some(s) = sampling {
            native = native
                .sampling(TableSampling::parse(s).map_err(native_error)?)
                .map_err(native_error)?;
        }
        if let Some(s) = space {
            native = native
                .space(ColorSpace::parse(s).map_err(native_error)?)
                .map_err(native_error)?;
        }
        if let Some(s) = hue_direction {
            native = native
                .hue_direction(HueDirection::parse(s).map_err(native_error)?)
                .map_err(native_error)?;
        }
        if let Some(s) = gamut {
            native = native
                .gamut(GamutPolicy::parse(s).map_err(native_error)?)
                .map_err(native_error)?;
        }
        if let Some(s) = shape {
            native = native
                .shape(TableShape::parse(s).map_err(native_error)?)
                .map_err(native_error)?;
        }
        if let Some(obj) = outside {
            let pol = if let Ok(s) = obj.extract::<&str>() {
                if s == "clamp" {
                    OutsidePolicy::Clamp
                } else {
                    OutsidePolicy::Color(extract_color_any(obj)?)
                }
            } else {
                OutsidePolicy::Color(extract_color_any(obj)?)
            };
            native = native.outside(pol).map_err(native_error)?;
        }
        if let Some(obj) = missing {
            native = native.missing(Some(extract_color_any(obj)?));
        }
        if let Some(domains) = domains {
            let pair = extract_domain_pair(domains)?;
            let pins = callbacks::clone_roots(py, &roots)?;
            native = callbacks::with_operation(
                py,
                pins,
                None,
                core::operation::OperationOptions::default(),
                move |_| native.table_domains(pair),
            )?;
        }
        if let Some((n0, n1)) = normalizations {
            let (norm0, r0) = match n0 {
                Some(v) => v.snapshot(py)?,
                None => (Normalization::Linear, Vec::new()),
            };
            let (norm1, r1) = match n1 {
                Some(v) => v.snapshot(py)?,
                None => (Normalization::Linear, Vec::new()),
            };
            roots.clear();
            roots.extend(r0);
            roots.extend(r1);
            let pins = callbacks::clone_roots(py, &roots)?;
            native = callbacks::with_operation(
                py,
                pins,
                None,
                core::operation::OperationOptions::default(),
                move |_| native.table_normalizations([norm0, norm1]),
            )?;
        }
        if let Some(labs) = labels {
            native = native.labels(labs).map_err(native_error)?;
        }
        Ok(Self::from_parts(native, roots))
    }

    #[getter]
    fn is_portable(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_portable())
    }

    #[getter]
    fn has_transparency(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.has_transparency())
    }

    /// Exact index lookup `lut[row_j, col_i]` where `i` is column (`0..nx`) and `j` is row (`0..ny`).
    fn at_index(&self, py: Python<'_>, i: usize, j: usize) -> PyResult<PyColor> {
        Ok(PyColor {
            native: self.live_native(py)?.at_index(i, j).map_err(native_error)?,
        })
    }

    /// Evaluate color for one tuple when all component domains are explicitly fixed.
    fn at(slf: &Bound<'_, Self>, values: Vec<Option<f64>>) -> PyResult<PyColor> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        let color = callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| {
                let default_theme = core::Theme::publication();
                native.at(&values, Some(default_theme.color_scales()))
            },
        )?;
        Ok(PyColor { native: color })
    }

    /// Compute joint valid-tuple trained `(min, max)` domains across ordered component columns.
    fn train_domains<'py>(
        slf: &Bound<'py, Self>,
        columns: Vec<Vec<Option<f64>>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        let doms = callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| {
                let slices: Vec<&[Option<f64>]> = columns.iter().map(Vec::as_slice).collect();
                native.train_domains(&slices)
            },
        )?;
        PyTuple::new(py, doms)
    }

    fn __eq__(&self, py: Python<'_>, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        let Ok(other) = other.extract::<PyRef<'_, Self>>() else {
            return Ok(false);
        };
        Ok(self.live_native(py)? == other.live_native(py)?)
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((inner.native.take(), std::mem::take(&mut inner.roots)))
        } else {
            None
        };
        drop(dropped);
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyNormalization>()?;
    m.add_class::<PyColorExtremes>()?;
    m.add_class::<PyComponentColorScale>()?;
    Ok(())
}
