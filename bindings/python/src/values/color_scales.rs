//! Python wrappers for `Normalization`, `ColorExtremes`, and `ComponentColorScale` (`22` / `22a`).

use std::sync::Arc;

use lichtung_plot as core;
use lichtung_plot::scales::{
    ColorCombination, ColorDomain, ColorExtremes, ColorLut, ColorSpace, ComponentColorScale,
    GamutPolicy, HueDirection, Normalization, OutsidePolicy, TableSampling, TableShape,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFloat, PyInt, PyString, PyTuple};

use super::policy::{PyColorDomain, PyContinuousColorScale};
use super::theme::{PyColor, PyOpaqueColor};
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

fn call_py_norm(cb: &Arc<Py<PyAny>>, x: f64, role: &str) -> core::Result<f64> {
    Python::attach(|py| {
        let res = cb.bind(py).call1((x,)).map_err(|err| {
            core::Error::Data(format!("custom normalization {role} callback failed: {err}").into())
        })?;
        let val: f64 = res.extract().map_err(|err| {
            core::Error::Data(
                format!("custom normalization {role} callback must return float: {err}").into(),
            )
        })?;
        if !val.is_finite() {
            return Err(core::Error::Data(
                format!("custom normalization {role}({x}) returned non-finite {val}").into(),
            ));
        }
        Ok(val)
    })
}

#[pyclass(
    name = "Normalization",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyNormalization {
    pub(crate) native: Normalization,
}

#[pymethods]
impl PyNormalization {
    #[staticmethod]
    fn linear() -> Self {
        Self {
            native: Normalization::linear(),
        }
    }

    #[staticmethod]
    #[pyo3(signature = (base = 10.0))]
    fn log(base: f64) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::log(base).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (linthresh, *, linscale = 1.0, base = 10.0))]
    fn symlog(linthresh: f64, linscale: f64, base: f64) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::symlog(linthresh, linscale, base).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (linear_width = 1.0))]
    fn asinh(linear_width: f64) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::asinh(linear_width).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn power(gamma: f64) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::power(gamma).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn two_slope(vcenter: f64) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::two_slope(vcenter).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn control_points(points: Vec<(f64, f64)>) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::control_points(points).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn cyclic(start: f64, period: f64) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::cyclic(start, period).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (boundaries, *, right_closed = false))]
    fn binned(boundaries: Vec<f64>, right_closed: bool) -> PyResult<Self> {
        Ok(Self {
            native: Normalization::binned(boundaries, right_closed).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn function(forward: Py<PyAny>, inverse: Py<PyAny>, py: Python<'_>) -> PyResult<Self> {
        if !forward.bind(py).is_callable() {
            return Err(PyTypeError::new_err(
                "Normalization.function forward must be callable",
            ));
        }
        if !inverse.bind(py).is_callable() {
            return Err(PyTypeError::new_err(
                "Normalization.function inverse must be callable",
            ));
        }
        let fwd = Arc::new(forward);
        let inv = Arc::new(inverse);
        Ok(Self {
            native: Normalization::function(
                move |x| call_py_norm(&fwd, x, "forward"),
                move |y| call_py_norm(&inv, y, "inverse"),
            ),
        })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        self.native.kind_name()
    }

    #[getter]
    fn is_portable(&self) -> bool {
        self.native.is_portable()
    }

    #[getter]
    fn base(&self) -> Option<f64> {
        match &self.native {
            Normalization::Log { base } | Normalization::SymLog { base, .. } => Some(*base),
            _ => None,
        }
    }

    #[getter]
    fn linthresh(&self) -> Option<f64> {
        match &self.native {
            Normalization::SymLog { linthresh, .. } => Some(*linthresh),
            _ => None,
        }
    }

    #[getter]
    fn linscale(&self) -> Option<f64> {
        match &self.native {
            Normalization::SymLog { linscale, .. } => Some(*linscale),
            _ => None,
        }
    }

    #[getter]
    fn linear_width(&self) -> Option<f64> {
        match &self.native {
            Normalization::Asinh { linear_width } => Some(*linear_width),
            _ => None,
        }
    }

    #[getter]
    fn gamma(&self) -> Option<f64> {
        match &self.native {
            Normalization::Power { gamma } => Some(*gamma),
            _ => None,
        }
    }

    #[getter]
    fn vcenter(&self) -> Option<f64> {
        match &self.native {
            Normalization::TwoSlope { vcenter } => Some(*vcenter),
            _ => None,
        }
    }

    #[getter]
    fn points(&self) -> Option<Vec<(f64, f64)>> {
        match &self.native {
            Normalization::ControlPoints { values, positions } => Some(
                values
                    .iter()
                    .copied()
                    .zip(positions.iter().copied())
                    .collect(),
            ),
            _ => None,
        }
    }

    #[getter]
    fn start(&self) -> Option<f64> {
        match &self.native {
            Normalization::Cyclic { start, .. } => Some(*start),
            _ => None,
        }
    }

    #[getter]
    fn period(&self) -> Option<f64> {
        match &self.native {
            Normalization::Cyclic { period, .. } => Some(*period),
            _ => None,
        }
    }

    #[getter]
    fn boundaries(&self) -> Option<Vec<f64>> {
        match &self.native {
            Normalization::Binned { boundaries, .. } => Some(boundaries.to_vec()),
            _ => None,
        }
    }

    #[getter]
    fn right_closed(&self) -> Option<bool> {
        match &self.native {
            Normalization::Binned { right_closed, .. } => Some(*right_closed),
            _ => None,
        }
    }

    #[getter]
    fn closed(&self) -> Option<&'static str> {
        match &self.native {
            Normalization::Binned { right_closed, .. } => {
                Some(if *right_closed { "right" } else { "left" })
            }
            _ => None,
        }
    }

    fn forward(&self, x: f64) -> PyResult<f64> {
        self.native.forward_scalar(x).map_err(native_error)
    }

    fn inverse(&self, domain: (f64, f64), t: f64) -> PyResult<f64> {
        self.native.inverse(domain, t).map_err(native_error)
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

#[pyclass(
    name = "ComponentColorScale",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyComponentColorScale {
    pub(crate) native: ComponentColorScale,
}

type DomainPair<'py> = (
    Option<PyRef<'py, PyColorDomain>>,
    Option<PyRef<'py, PyColorDomain>>,
);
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
        lut: &Bound<'_, PyAny>,
        sampling: &str,
        space: &str,
        hue_direction: &str,
        gamut: &str,
        shape: &str,
        outside: Option<&Bound<'_, PyAny>>,
        missing: Option<&Bound<'_, PyAny>>,
        domains: Option<DomainPair<'_>>,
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
        if let Some((n0, n1)) = normalizations {
            native = native
                .table_normalizations([
                    n0.map_or(Normalization::Linear, |v| v.native.clone()),
                    n1.map_or(Normalization::Linear, |v| v.native.clone()),
                ])
                .map_err(native_error)?;
        }
        if let Some((d0, d1)) = domains {
            let pair: [Option<ColorDomain>; 2] =
                [d0.map(|v| v.native.clone()), d1.map(|v| v.native.clone())];
            native = native.table_domains(pair).map_err(native_error)?;
        }
        if let Some((l0, l1)) = labels {
            native = native.labels([l0, l1]).map_err(native_error)?;
        }
        Ok(Self { native })
    }

    #[staticmethod]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts Python sequences into owned Vec"
    )]
    #[pyo3(signature = (scales, *, mode = "srgb_add", missing = None, labels = None))]
    fn combine(
        scales: Vec<PyRef<'_, PyContinuousColorScale>>,
        mode: &str,
        missing: Option<&Bound<'_, PyAny>>,
        labels: Option<Vec<Option<String>>>,
    ) -> PyResult<Self> {
        let comb = ColorCombination::parse(mode).map_err(native_error)?;
        let raw_scales: Vec<_> = scales.iter().map(|s| s.native.clone()).collect();
        let mut native = ComponentColorScale::combine(raw_scales, comb)
            .map_err(native_error)?
            .missing(missing.map(extract_color_any).transpose()?);
        if let Some(labs) = labels {
            native = native.labels(labs).map_err(native_error)?;
        }
        Ok(Self { native })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        self.native.kind_name()
    }

    #[getter]
    fn arity(&self) -> usize {
        self.native.arity()
    }

    #[getter]
    fn sampling(&self) -> Option<&'static str> {
        self.native.get_sampling().map(TableSampling::as_str)
    }

    #[getter]
    fn space(&self) -> Option<&'static str> {
        self.native.get_space().map(ColorSpace::as_str)
    }

    #[getter]
    fn hue_direction(&self) -> Option<&'static str> {
        self.native.get_hue_direction().map(HueDirection::as_str)
    }

    #[getter]
    fn gamut(&self) -> Option<&'static str> {
        self.native.get_gamut().map(GamutPolicy::as_str)
    }

    #[getter]
    fn shape(&self) -> Option<&'static str> {
        self.native.get_shape().map(TableShape::as_str)
    }

    #[getter]
    fn combination(&self) -> Option<&'static str> {
        self.native.get_combination().map(ColorCombination::as_str)
    }

    #[getter]
    fn missing(&self) -> Option<PyColor> {
        self.native.get_missing().map(|native| PyColor { native })
    }

    #[getter]
    fn labels(&self) -> Vec<Option<String>> {
        self.native.get_labels().to_vec()
    }

    #[getter]
    fn lut_shape(&self) -> Option<(usize, usize)> {
        self.native.get_lut().map(|l| (l.rows(), l.cols()))
    }

    #[getter]
    fn outside<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        match self.native.get_outside() {
            Some(OutsidePolicy::Clamp) => Ok(Some(PyString::new(py, "clamp").into_any())),
            Some(OutsidePolicy::Color(native)) => {
                Ok(Some(Bound::new(py, PyColor { native })?.into_any()))
            }
            None | Some(_) => Ok(None),
        }
    }

    #[getter]
    fn domains(&self) -> Vec<Option<PyColorDomain>> {
        (0..self.native.arity())
            .map(|i| {
                self.native
                    .get_component_domain(i)
                    .cloned()
                    .map(|native| PyColorDomain { native })
            })
            .collect()
    }

    #[getter]
    fn normalizations(&self) -> Vec<PyNormalization> {
        (0..self.native.arity())
            .map(|i| PyNormalization {
                native: self
                    .native
                    .get_component_normalization(i)
                    .cloned()
                    .unwrap_or(Normalization::Linear),
            })
            .collect()
    }

    #[getter]
    fn scales(&self) -> Option<Vec<PyContinuousColorScale>> {
        self.native.get_scales().map(|items| {
            items
                .iter()
                .cloned()
                .map(|native| PyContinuousColorScale { native })
                .collect()
        })
    }

    #[getter]
    fn entries(&self) -> Option<Vec<Vec<PyColor>>> {
        let lut = self.native.get_lut()?;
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
        Some(rows)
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
        &self,
        sampling: Option<&str>,
        space: Option<&str>,
        hue_direction: Option<&str>,
        gamut: Option<&str>,
        shape: Option<&str>,
        outside: Option<&Bound<'_, PyAny>>,
        missing: Option<&Bound<'_, PyAny>>,
        domains: Option<DomainPair<'_>>,
        normalizations: Option<NormPair<'_>>,
        labels: Option<Vec<Option<String>>>,
    ) -> PyResult<Self> {
        let mut native = self.native.clone();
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
        if let Some((d0, d1)) = domains {
            native = native
                .table_domains([d0.map(|v| v.native.clone()), d1.map(|v| v.native.clone())])
                .map_err(native_error)?;
        }
        if let Some((n0, n1)) = normalizations {
            native = native
                .table_normalizations([
                    n0.map_or(Normalization::Linear, |v| v.native.clone()),
                    n1.map_or(Normalization::Linear, |v| v.native.clone()),
                ])
                .map_err(native_error)?;
        }
        if let Some(labs) = labels {
            native = native.labels(labs).map_err(native_error)?;
        }
        Ok(Self { native })
    }

    #[getter]
    fn is_portable(&self) -> bool {
        self.native.is_portable()
    }

    #[getter]
    fn has_transparency(&self) -> bool {
        self.native.has_transparency()
    }

    /// Exact index lookup `lut[row_j, col_i]` where `i` is column (`0..nx`) and `j` is row (`0..ny`).
    fn at_index(&self, i: usize, j: usize) -> PyResult<PyColor> {
        Ok(PyColor {
            native: self.native.at_index(i, j).map_err(native_error)?,
        })
    }

    /// Evaluate color for one tuple when all component domains are explicitly fixed.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts Python sequence into owned Vec"
    )]
    fn at(&self, values: Vec<Option<f64>>) -> PyResult<PyColor> {
        let default_theme = core::Theme::publication();
        Ok(PyColor {
            native: self
                .native
                .at(&values, Some(default_theme.color_scales()))
                .map_err(native_error)?,
        })
    }

    /// Compute joint valid-tuple trained `(min, max)` domains across ordered component columns.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts nested Python sequences into owned Vec"
    )]
    fn train_domains<'py>(
        &self,
        py: Python<'py>,
        columns: Vec<Vec<Option<f64>>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let slices: Vec<&[Option<f64>]> = columns.iter().map(Vec::as_slice).collect();
        let doms = self.native.train_domains(&slices).map_err(native_error)?;
        PyTuple::new(py, doms)
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyNormalization>()?;
    m.add_class::<PyColorExtremes>()?;
    m.add_class::<PyComponentColorScale>()?;
    Ok(())
}
