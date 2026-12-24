//! Native appearance selections and exact group/significance policies.

use lichtung_plot as core;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::theme::{
    text_weight, PyDivergingGradient, PyOpaqueColor, PyQualitativePalette, PySequentialGradient,
};
use super::{is_omitted, omitted};
use crate::native_error;

fn map_entries(value: &Bound<'_, PyAny>) -> PyResult<Vec<(String, core::style::OpaqueColor)>> {
    if value.is_instance_of::<pyo3::types::PyString>()
        || value.is_instance_of::<pyo3::types::PyBytes>()
    {
        return Err(PyTypeError::new_err(
            "CategoricalColorMap entries must be a sequence of (key, OpaqueColor | str) pairs",
        ));
    }
    let mut out = Vec::new();
    for item in value.try_iter()? {
        let item = item?;
        let pair = item.cast::<PyTuple>().map_err(|_| {
            PyTypeError::new_err(
                "CategoricalColorMap entries must be (key, OpaqueColor | str) 2-tuples",
            )
        })?;
        if pair.len() != 2 {
            return Err(PyValueError::new_err(
                "CategoricalColorMap entry tuple must have exactly 2 elements (key, color)",
            ));
        }
        let raw: String = pair.get_item(0)?.extract()?;
        let color = super::color_scales::extract_opaque_color_any(&pair.get_item(1)?)?;
        out.push((raw, color));
    }
    Ok(out)
}

/// Parse a `ColorDomain` or `(minimum, maximum)` 2-tuple of `float | Quantity`.
pub(crate) fn extract_color_domain(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::scales::ColorDomain> {
    if let Ok(domain) = value.extract::<PyRef<'_, PyColorDomain>>() {
        return Ok(domain.native.clone());
    }
    if let Ok(pair) = value.cast::<PyTuple>() {
        if pair.len() != 2 {
            return Err(PyTypeError::new_err(format!(
                "domain tuple must have exactly 2 elements (minimum, maximum); got {}",
                pair.len()
            )));
        }
        let minimum = super::data::capture_axis_bound(&pair.get_item(0)?)?;
        let maximum = super::data::capture_axis_bound(&pair.get_item(1)?)?;
        return core::scales::ColorDomain::exact(minimum, maximum).map_err(native_error);
    }
    Err(PyTypeError::new_err(
        "domain must be ColorDomain or a (minimum, maximum) 2-tuple of float or Quantity",
    ))
}

/// Parse `None`, a `ColorDomain`, or a `(minimum, maximum)` 2-tuple of `float | Quantity`.
pub(crate) fn extract_optional_color_domain(
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<core::scales::ColorDomain>> {
    if value.is_none() {
        return Ok(None);
    }
    extract_color_domain(value).map(Some)
}

/// Parse a `CategoricalColorScale`, auto-wrapping `QualitativePalette` via
/// `from_palette(...)` or `CategoricalColorMap` via `from_map(...)`.
pub(crate) fn extract_categorical_color_scale(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::scales::CategoricalColorScale> {
    if let Ok(scale) = value.extract::<PyRef<'_, PyCategoricalColorScale>>() {
        return Ok(scale.native.clone());
    }
    if let Ok(palette) = value.extract::<PyRef<'_, PyQualitativePalette>>() {
        return Ok(core::scales::CategoricalColorScale::from_palette(
            palette.native.clone(),
        ));
    }
    if let Ok(map) = value.extract::<PyRef<'_, PyCategoricalColorMap>>() {
        return Ok(core::scales::CategoricalColorScale::from_map(
            map.native.clone(),
        ));
    }
    Err(PyTypeError::new_err(
        "categorical_color_scale expects CategoricalColorScale, QualitativePalette, or CategoricalColorMap",
    ))
}

/// Parse a `ContinuousColorScale` or auto-wrap a `SequentialGradient` as
/// `ContinuousColorScale.sequential(gradient=...)`. Rejects `DivergingGradient`
/// because diverging scales require an explicit `center`.
pub(crate) fn extract_continuous_color_scale(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(
    core::scales::ContinuousColorScale,
    crate::callbacks::CallbackRoots,
)> {
    if let Ok(scale) = value.extract::<PyRef<'_, PyContinuousColorScale>>() {
        return scale.snapshot(py);
    }
    if let Ok(gradient) = value.extract::<PyRef<'_, PySequentialGradient>>() {
        let native =
            core::scales::ContinuousColorScale::sequential(Some(gradient.native.clone()), None)
                .map_err(native_error)?;
        return Ok((native, Vec::new()));
    }
    Err(PyTypeError::new_err(
        "expected ContinuousColorScale or SequentialGradient (DivergingGradient requires ContinuousColorScale.diverging(center, gradient=...))",
    ))
}

#[pyclass(
    name = "CategoricalColorMap",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyCategoricalColorMap {
    pub(crate) native: core::scales::CategoricalColorMap,
}

#[pymethods]
impl PyCategoricalColorMap {
    #[new]
    fn new(entries: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::scales::CategoricalColorMap::new(map_entries(entries)?)
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn entries<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let entries = self
            .native
            .entries()
            .map(|(raw, native)| Ok((raw, Py::new(py, PyOpaqueColor { native })?)))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, entries)
    }

    fn color(&self, raw: &str) -> Option<PyOpaqueColor> {
        self.native
            .color(raw)
            .map(|native| PyOpaqueColor { native })
    }

    #[pyo3(signature = (*, entries = omitted()),
        text_signature = "($self, *, entries=...)")]
    fn copy_with(&self, py: Python<'_>, entries: Py<PyAny>) -> PyResult<Self> {
        let entries = &entries.into_bound(py);
        if is_omitted(entries) {
            Ok(self.clone())
        } else {
            Self::new(entries)
        }
    }
}

#[pyclass(
    name = "CategoricalColorScale",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyCategoricalColorScale {
    pub(crate) native: core::scales::CategoricalColorScale,
}

#[pymethods]
impl PyCategoricalColorScale {
    #[staticmethod]
    fn from_palette(palette: PyRef<'_, PyQualitativePalette>) -> Self {
        let native = palette.native.clone();
        drop(palette);
        Self {
            native: core::scales::CategoricalColorScale::from_palette(native),
        }
    }

    #[staticmethod]
    fn from_map(map: PyRef<'_, PyCategoricalColorMap>) -> Self {
        let native = map.native.clone();
        drop(map);
        Self {
            native: core::scales::CategoricalColorScale::from_map(native),
        }
    }

    #[getter]
    fn kind(&self) -> &'static str {
        if self.native.palette().is_some() {
            "palette"
        } else {
            "map"
        }
    }

    #[getter]
    fn palette(&self) -> Option<PyQualitativePalette> {
        self.native
            .palette()
            .cloned()
            .map(|native| PyQualitativePalette { native })
    }

    #[getter]
    fn map(&self) -> Option<PyCategoricalColorMap> {
        self.native
            .map()
            .cloned()
            .map(|native| PyCategoricalColorMap { native })
    }

    #[pyo3(signature = (*, palette = omitted(), map = omitted()),
        text_signature = "($self, *, palette=..., map=...)")]
    fn copy_with(&self, py: Python<'_>, palette: Py<PyAny>, map: Py<PyAny>) -> PyResult<Self> {
        let palette = &palette.into_bound(py);
        let map = &map.into_bound(py);
        if let Some(inherited) = self.native.palette() {
            if !is_omitted(map) {
                return Err(PyTypeError::new_err(
                    "copy_with edits only the current palette branch",
                ));
            }
            let palette = if is_omitted(palette) {
                inherited.clone()
            } else {
                palette
                    .extract::<PyRef<'_, PyQualitativePalette>>()?
                    .native
                    .clone()
            };
            Ok(Self {
                native: core::scales::CategoricalColorScale::from_palette(palette),
            })
        } else {
            if !is_omitted(palette) {
                return Err(PyTypeError::new_err(
                    "copy_with edits only the current map branch",
                ));
            }
            let map = if is_omitted(map) {
                self.native.map().expect("native map branch").clone()
            } else {
                map.extract::<PyRef<'_, PyCategoricalColorMap>>()?
                    .native
                    .clone()
            };
            Ok(Self {
                native: core::scales::CategoricalColorScale::from_map(map),
            })
        }
    }
}

/// Rule and optional fixed endpoints used to train a continuous color domain.
#[pyclass(
    name = "ColorRange",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyColorRange {
    pub(crate) native: core::scales::ColorRange,
}

#[pymethods]
impl PyColorRange {
    #[new]
    #[pyo3(signature=(rule="auto",*,quantiles=None,lower=None,upper=None))]
    fn new(
        rule: &str,
        quantiles: Option<(f64, f64)>,
        lower: Option<f64>,
        upper: Option<f64>,
    ) -> PyResult<Self> {
        use core::scales::ColorRange;
        let mut range =
            match (rule, quantiles) {
                ("auto", None) => ColorRange::auto(),
                ("robust", None) => ColorRange::robust(),
                ("quantiles", Some((lo, hi))) => {
                    ColorRange::quantiles(lo, hi).map_err(crate::native_error)?
                }
                _ => return Err(PyValueError::new_err(
                    "color range expects 'auto', 'robust' or 'quantiles' with a probability pair",
                )),
            };
        if let Some(value) = lower {
            range = range.lower(value).map_err(crate::native_error)?;
        }
        if let Some(value) = upper {
            range = range.upper(value).map_err(crate::native_error)?;
        }
        Ok(Self { native: range })
    }

    #[getter]
    fn rule(&self) -> PyResult<&'static str> {
        use core::scales::ColorRangeRule;
        Ok(match self.native.rule() {
            ColorRangeRule::Auto => "auto",
            ColorRangeRule::Robust => "robust",
            ColorRangeRule::Quantiles { .. } => "quantiles",
            _ => return Err(PyValueError::new_err("unsupported color range rule")),
        })
    }

    #[getter]
    fn quantiles(&self) -> Option<(f64, f64)> {
        self.native.quantile_probes()
    }
    #[getter]
    fn lower(&self) -> Option<f64> {
        self.native.get_lower()
    }
    #[getter]
    fn upper(&self) -> Option<f64> {
        self.native.get_upper()
    }
}

#[pyclass(
    name = "ColorDomain",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyColorDomain {
    pub(crate) native: core::scales::ColorDomain,
}

#[pymethods]
impl PyColorDomain {
    #[new]
    fn new(minimum: &Bound<'_, PyAny>, maximum: &Bound<'_, PyAny>) -> PyResult<Self> {
        let minimum = super::data::capture_axis_bound(minimum)?;
        let maximum = super::data::capture_axis_bound(maximum)?;
        Ok(Self {
            native: core::scales::ColorDomain::exact(minimum, maximum).map_err(native_error)?,
        })
    }

    #[getter]
    fn minimum(&self) -> f64 {
        self.native.minimum()
    }

    #[getter]
    fn maximum(&self) -> f64 {
        self.native.maximum()
    }

    #[pyo3(signature = (*, minimum = omitted(), maximum = omitted()),
        text_signature = "($self, *, minimum=..., maximum=...)")]
    fn copy_with(&self, py: Python<'_>, minimum: Py<PyAny>, maximum: Py<PyAny>) -> PyResult<Self> {
        let minimum = &minimum.into_bound(py);
        let maximum = &maximum.into_bound(py);
        let bound =
            |value: &Bound<'_, PyAny>, previous: f64| -> PyResult<core::coordinates::AxisBound> {
                if !is_omitted(value) {
                    return super::data::capture_axis_bound(value);
                }
                if let Some(unit) = self.native.get_unit() {
                    return Ok(core::units::Quantity::new(previous, unit)
                        .map_err(native_error)?
                        .into());
                }
                Ok(previous.into())
            };
        Ok(Self {
            native: core::scales::ColorDomain::exact(
                bound(minimum, self.native.minimum())?,
                bound(maximum, self.native.maximum())?,
            )
            .map_err(native_error)?,
        })
    }

    #[getter]
    fn unit(&self) -> Option<super::units::PyUnit> {
        self.native.get_unit().map(Into::into)
    }
}

#[pyclass(
    name = "ContinuousColorScale",
    module = "lichtung_plot.scales",
    weakref
)]
pub(crate) struct PyContinuousColorScale {
    native: Option<core::scales::ContinuousColorScale>,
    roots: crate::callbacks::CallbackRoots,
}

impl PyContinuousColorScale {
    pub(crate) fn plain(native: core::scales::ContinuousColorScale) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
        }
    }

    pub(crate) fn from_parts(
        native: core::scales::ContinuousColorScale,
        roots: crate::callbacks::CallbackRoots,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    fn cleared() -> PyErr {
        pyo3::exceptions::PyRuntimeError::new_err(
            "this ContinuousColorScale has been cleared by garbage collection",
        )
    }

    pub(crate) fn live_native(
        &self,
        py: Python<'_>,
    ) -> PyResult<&core::scales::ContinuousColorScale> {
        crate::callbacks::ensure_live(py, &self.roots)?;
        self.native.as_ref().ok_or_else(Self::cleared)
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(
        core::scales::ContinuousColorScale,
        crate::callbacks::CallbackRoots,
    )> {
        let native = self.live_native(py)?.clone();
        let roots = crate::callbacks::clone_roots(py, &self.roots)?;
        Ok((native, roots))
    }
}

#[pymethods]
impl PyContinuousColorScale {
    /// Construct a sequential continuous color scale.
    ///
    /// `domain` accepts `ColorDomain`, a `(minimum, maximum)` 2-tuple of `float | Quantity`, or `None`.
    #[staticmethod]
    #[pyo3(signature = (*, gradient = None, domain = None, normalization = None, extremes = None, alpha_range = None))]
    fn sequential(
        py: Python<'_>,
        gradient: Option<PyRef<'_, PySequentialGradient>>,
        domain: Option<&Bound<'_, PyAny>>,
        normalization: Option<PyRef<'_, super::color_scales::PyNormalization>>,
        extremes: Option<PyRef<'_, super::color_scales::PyColorExtremes>>,
        alpha_range: Option<(f64, f64)>,
    ) -> PyResult<Self> {
        let domain = domain.map(extract_color_domain).transpose()?;
        let mut native = core::scales::ContinuousColorScale::sequential(
            gradient.map(|v| v.native.clone()),
            domain,
        )
        .map_err(native_error)?;
        let mut roots = Vec::new();
        if let Some(norm) = normalization {
            let (nn, nr) = norm.snapshot(py)?;
            let pins = crate::callbacks::clone_roots(py, &nr)?;
            native = crate::callbacks::with_operation(
                py,
                pins,
                None,
                core::operation::OperationOptions::default(),
                move |_| native.normalization(nn),
            )?;
            roots = nr;
        }
        if let Some(ext) = extremes {
            native = native.extremes(ext.native);
        }
        if alpha_range.is_some() {
            native = native.alpha_range(alpha_range).map_err(native_error)?;
        }
        Ok(Self::from_parts(native, roots))
    }

    /// Construct a diverging continuous color scale anchored at `center`.
    ///
    /// `domain` accepts `ColorDomain`, a `(minimum, maximum)` 2-tuple of `float | Quantity`, or `None`.
    #[staticmethod]
    #[pyo3(signature = (center, *, gradient = None, domain = None, normalization = None, extremes = None, alpha_range = None))]
    fn diverging(
        py: Python<'_>,
        center: f64,
        gradient: Option<PyRef<'_, PyDivergingGradient>>,
        domain: Option<&Bound<'_, PyAny>>,
        normalization: Option<PyRef<'_, super::color_scales::PyNormalization>>,
        extremes: Option<PyRef<'_, super::color_scales::PyColorExtremes>>,
        alpha_range: Option<(f64, f64)>,
    ) -> PyResult<Self> {
        let domain = domain.map(extract_color_domain).transpose()?;
        let mut native = core::scales::ContinuousColorScale::diverging(
            center,
            gradient.map(|v| v.native.clone()),
            domain,
        )
        .map_err(native_error)?;
        let mut roots = Vec::new();
        if let Some(norm) = normalization {
            let (nn, nr) = norm.snapshot(py)?;
            let pins = crate::callbacks::clone_roots(py, &nr)?;
            native = crate::callbacks::with_operation(
                py,
                pins,
                None,
                core::operation::OperationOptions::default(),
                move |_| native.normalization(nn),
            )?;
            roots = nr;
        }
        if let Some(ext) = extremes {
            native = native.extremes(ext.native);
        }
        if alpha_range.is_some() {
            native = native.alpha_range(alpha_range).map_err(native_error)?;
        }
        Ok(Self::from_parts(native, roots))
    }

    #[staticmethod]
    #[pyo3(signature = (start, period, *, gradient = None, extremes = None, alpha_range = None))]
    fn cyclic(
        start: f64,
        period: f64,
        gradient: Option<PyRef<'_, PySequentialGradient>>,
        extremes: Option<PyRef<'_, super::color_scales::PyColorExtremes>>,
        alpha_range: Option<(f64, f64)>,
    ) -> PyResult<Self> {
        let mut native = core::scales::ContinuousColorScale::cyclic(
            start,
            period,
            gradient.map(|v| v.native.clone()),
        )
        .map_err(native_error)?;
        if let Some(ext) = extremes {
            native = native.extremes(ext.native);
        }
        if alpha_range.is_some() {
            native = native.alpha_range(alpha_range).map_err(native_error)?;
        }
        Ok(Self::plain(native))
    }

    #[staticmethod]
    #[pyo3(signature = (boundaries, *, right_closed = false, gradient = None, extremes = None, alpha_range = None))]
    fn binned(
        boundaries: Vec<f64>,
        right_closed: bool,
        gradient: Option<PyRef<'_, PySequentialGradient>>,
        extremes: Option<PyRef<'_, super::color_scales::PyColorExtremes>>,
        alpha_range: Option<(f64, f64)>,
    ) -> PyResult<Self> {
        let mut native = core::scales::ContinuousColorScale::binned(
            boundaries,
            right_closed,
            gradient.map(|v| v.native.clone()),
        )
        .map_err(native_error)?;
        if let Some(ext) = extremes {
            native = native.extremes(ext.native);
        }
        if alpha_range.is_some() {
            native = native.alpha_range(alpha_range).map_err(native_error)?;
        }
        Ok(Self::plain(native))
    }

    /// Give bare domain, center and normalization parameters a physical reference.
    fn with_reference_unit(&self, py: Python<'_>, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        Ok(Self::from_parts(
            native
                .reference_unit(super::units::extract_unit(unit)?)
                .map_err(native_error)?,
            roots,
        ))
    }

    #[pyo3(signature=(positions=None, *, count=None))]
    fn with_ticks(
        &self,
        py: Python<'_>,
        positions: Option<&Bound<'_, PyAny>>,
        count: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (native, roots) = self.snapshot(py)?;
        let native = match (positions, count) {
            (Some(values), None) => {
                native.tick_positions(crate::values::map_ordered_sequence(values, |item| {
                    let value = crate::input::numeric_argument::<f64>(item)?;
                    if (item.is_instance_of::<pyo3::types::PyInt>()
                        || crate::input::instance(item, "numpy", "integer")?)
                        && !item
                            .py()
                            .get_type::<pyo3::types::PyInt>()
                            .call1((item,))?
                            .eq(value)?
                    {
                        return Err(crate::data_error(
                            "colorbar position is not exactly representable in binary64",
                        ));
                    }
                    Ok(value)
                })?)
            }
            (None, Some(count)) => native.tick_count(crate::input::numeric_argument(count)?),
            _ => return Err(PyValueError::new_err("choose either positions or count")),
        }
        .map_err(native_error)?;
        Ok(Self::from_parts(native, roots))
    }

    #[getter]
    fn tick_positions(&self, py: Python<'_>) -> PyResult<Option<Vec<f64>>> {
        Ok(self
            .live_native(py)?
            .get_tick_positions()
            .map(<[f64]>::to_vec))
    }

    #[getter]
    fn tick_count(&self, py: Python<'_>) -> PyResult<Option<usize>> {
        Ok(self.live_native(py)?.get_tick_count())
    }

    #[getter]
    fn reference_unit(&self, py: Python<'_>) -> PyResult<Option<super::units::PyUnit>> {
        Ok(self.live_native(py)?.get_reference_unit().map(Into::into))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        Ok(match self.live_native(py)?.kind() {
            core::scales::ContinuousScaleKind::Sequential => "sequential",
            core::scales::ContinuousScaleKind::Diverging => "diverging",
            core::scales::ContinuousScaleKind::Cyclic => "cyclic",
            core::scales::ContinuousScaleKind::Binned => "binned",
            _ => return Err(PyValueError::new_err("unsupported native continuous scale")),
        })
    }

    #[getter]
    fn domain(&self, py: Python<'_>) -> PyResult<Option<PyColorDomain>> {
        Ok(self
            .live_native(py)?
            .get_domain()
            .cloned()
            .map(|native| PyColorDomain { native }))
    }

    #[getter]
    fn center(&self, py: Python<'_>) -> PyResult<Option<f64>> {
        Ok(self.live_native(py)?.get_center())
    }

    #[getter]
    fn sequential_gradient(&self, py: Python<'_>) -> PyResult<Option<PySequentialGradient>> {
        Ok(self
            .live_native(py)?
            .get_sequential_gradient()
            .cloned()
            .map(|native| PySequentialGradient { native }))
    }

    #[getter]
    fn diverging_gradient(&self, py: Python<'_>) -> PyResult<Option<PyDivergingGradient>> {
        Ok(self
            .live_native(py)?
            .get_diverging_gradient()
            .cloned()
            .map(|native| PyDivergingGradient { native }))
    }

    #[getter]
    fn normalization(&self, py: Python<'_>) -> PyResult<super::color_scales::PyNormalization> {
        let (native, roots) = self.snapshot(py)?;
        let norm = native.get_normalization().clone();
        let nr = if norm.is_portable() {
            Vec::new()
        } else {
            roots
        };
        Ok(super::color_scales::PyNormalization::from_parts(norm, nr))
    }

    #[getter]
    fn extremes(&self, py: Python<'_>) -> PyResult<super::color_scales::PyColorExtremes> {
        Ok(super::color_scales::PyColorExtremes {
            native: self.live_native(py)?.get_extremes(),
        })
    }

    #[getter]
    fn alpha_range(&self, py: Python<'_>) -> PyResult<Option<(f64, f64)>> {
        Ok(self.live_native(py)?.get_alpha_range())
    }

    #[getter]
    fn is_portable(&self, py: Python<'_>) -> PyResult<bool> {
        Ok(self.live_native(py)?.is_portable())
    }

    #[pyo3(signature = (*, under = None, over = None, missing = None))]
    fn with_extremes(
        slf: &Bound<'_, Self>,
        under: Option<&Bound<'_, PyAny>>,
        over: Option<&Bound<'_, PyAny>>,
        missing: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let py = slf.py();
        let (native, roots) = slf.try_borrow()?.snapshot(py)?;
        let ext = core::scales::ColorExtremes::with(
            under
                .map(super::color_scales::extract_color_any)
                .transpose()?,
            over.map(super::color_scales::extract_color_any)
                .transpose()?,
            missing
                .map(super::color_scales::extract_color_any)
                .transpose()?,
        );
        Ok(Self::from_parts(native.extremes(ext), roots))
    }

    fn map_value(slf: &Bound<'_, Self>, value: Option<f64>) -> PyResult<super::theme::PyColor> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        let color = crate::callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| native.map_value(value),
        )?;
        Ok(super::theme::PyColor { native: color })
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "immutable copy_with mirrors all independent ContinuousColorScale fields across 4 scale kinds"
    )]
    #[pyo3(signature = (*, domain = omitted(), center = omitted(),
        sequential_gradient = omitted(), diverging_gradient = omitted(),
        normalization = omitted(), extremes = omitted(), alpha_range = omitted()),
        text_signature = "($self, *, domain=..., center=..., sequential_gradient=..., diverging_gradient=..., normalization=..., extremes=..., alpha_range=...)")]
    fn copy_with(
        slf: &Bound<'_, Self>,
        domain: Py<PyAny>,
        center: Py<PyAny>,
        sequential_gradient: Py<PyAny>,
        diverging_gradient: Py<PyAny>,
        normalization: Py<PyAny>,
        extremes: Py<PyAny>,
        alpha_range: Py<PyAny>,
    ) -> PyResult<Self> {
        let py = slf.py();
        let (cur_native, cur_roots) = slf.try_borrow()?.snapshot(py)?;
        let domain = &domain.into_bound(py);
        let center = &center.into_bound(py);
        let sequential_gradient = &sequential_gradient.into_bound(py);
        let diverging_gradient = &diverging_gradient.into_bound(py);
        let norm_b = &normalization.into_bound(py);
        let ext_b = &extremes.into_bound(py);
        let alpha_b = &alpha_range.into_bound(py);

        let (next_norm, next_roots) = if is_omitted(norm_b) {
            (cur_native.get_normalization().clone(), cur_roots)
        } else {
            norm_b
                .extract::<PyRef<'_, super::color_scales::PyNormalization>>()?
                .snapshot(py)?
        };
        let next_ext = if is_omitted(ext_b) {
            cur_native.get_extremes()
        } else if ext_b.is_none() {
            core::scales::ColorExtremes::new()
        } else {
            ext_b
                .extract::<PyRef<'_, super::color_scales::PyColorExtremes>>()?
                .native
        };
        let next_alpha = if is_omitted(alpha_b) {
            cur_native.get_alpha_range()
        } else {
            alpha_b.extract::<Option<(f64, f64)>>()?
        };

        let mut base = match cur_native.kind() {
            core::scales::ContinuousScaleKind::Sequential => {
                if !is_omitted(center) || !is_omitted(diverging_gradient) {
                    return Err(PyTypeError::new_err(
                        "copy_with edits only the current sequential branch",
                    ));
                }
                let domain = if is_omitted(domain) {
                    cur_native.get_domain().cloned()
                } else {
                    extract_optional_color_domain(domain)?
                };
                let gradient = if is_omitted(sequential_gradient) {
                    cur_native.get_sequential_gradient().cloned()
                } else {
                    sequential_gradient
                        .extract::<Option<PyRef<'_, PySequentialGradient>>>()?
                        .map(|value| value.native.clone())
                };
                core::scales::ContinuousColorScale::sequential(gradient, domain)
                    .map_err(native_error)?
            }
            core::scales::ContinuousScaleKind::Diverging => {
                if !is_omitted(sequential_gradient) {
                    return Err(PyTypeError::new_err(
                        "copy_with edits only the current diverging branch",
                    ));
                }
                let domain = if is_omitted(domain) {
                    cur_native.get_domain().cloned()
                } else {
                    extract_optional_color_domain(domain)?
                };
                let center = if is_omitted(center) {
                    cur_native.get_center().expect("native diverging branch")
                } else {
                    center.extract()?
                };
                let gradient = if is_omitted(diverging_gradient) {
                    cur_native.get_diverging_gradient().cloned()
                } else {
                    diverging_gradient
                        .extract::<Option<PyRef<'_, PyDivergingGradient>>>()?
                        .map(|value| value.native.clone())
                };
                core::scales::ContinuousColorScale::diverging(center, gradient, domain)
                    .map_err(native_error)?
            }
            core::scales::ContinuousScaleKind::Cyclic
            | core::scales::ContinuousScaleKind::Binned => {
                if !is_omitted(center) || !is_omitted(diverging_gradient) {
                    return Err(PyTypeError::new_err(
                        "copy_with cannot set diverging center/gradient on cyclic or binned scale",
                    ));
                }
                let mut cur = cur_native.clone();
                if !is_omitted(sequential_gradient) {
                    let g = sequential_gradient
                        .extract::<Option<PyRef<'_, PySequentialGradient>>>()?
                        .map(|v| v.native.clone());
                    cur = cur.sequential_gradient(g).map_err(native_error)?;
                }
                if !is_omitted(domain) {
                    let d = extract_optional_color_domain(domain)?;
                    cur = cur.domain(d).map_err(native_error)?;
                }
                cur
            }
            _ => return Err(PyValueError::new_err("unsupported native continuous scale")),
        };
        let norm_pins = crate::callbacks::clone_roots(py, &next_roots)?;
        base = crate::callbacks::with_operation(
            py,
            norm_pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| base.normalization(next_norm),
        )?;
        if let Some(values) = cur_native.get_tick_positions() {
            base = base
                .tick_positions(values.iter().copied())
                .map_err(native_error)?;
        } else if let Some(count) = cur_native.get_tick_count() {
            base = base.tick_count(count).map_err(native_error)?;
        }
        base = base.extremes(next_ext);
        base = base.alpha_range(next_alpha).map_err(native_error)?;
        if let Some(unit) = cur_native
            .get_reference_unit()
            .filter(|_| base.get_reference_unit().is_none())
        {
            if base.get_tick_positions().is_some()
                || base.get_domain().is_some()
                || base.get_center().is_some()
                || !matches!(
                    base.get_normalization(),
                    core::scales::Normalization::Linear | core::scales::Normalization::Power { .. }
                )
            {
                base = base.reference_unit(unit).map_err(native_error)?;
            }
        }
        Ok(Self::from_parts(base, next_roots))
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
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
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

pub(crate) fn line_pattern(value: &str) -> PyResult<core::style::LinePattern> {
    match value {
        "solid" => Ok(core::style::LinePattern::Solid),
        "short_dash" => Ok(core::style::LinePattern::ShortDash),
        "medium_dash" => Ok(core::style::LinePattern::MediumDash),
        "dashed" => Ok(core::style::LinePattern::Dashed),
        _ => Err(PyValueError::new_err(
            "pattern must be 'solid', 'short_dash', 'medium_dash', or 'dashed'",
        )),
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "matches theme/paint.rs choice! macro getter signature"
)]
pub(crate) fn line_pattern_name(value: core::style::LinePattern) -> PyResult<&'static str> {
    Ok(match value {
        core::style::LinePattern::Solid => "solid",
        core::style::LinePattern::ShortDash => "short_dash",
        core::style::LinePattern::MediumDash => "medium_dash",
        core::style::LinePattern::Dashed => "dashed",
        _ => return Err(PyValueError::new_err("unsupported native line pattern")),
    })
}

pub(crate) fn point_shape(value: &str) -> PyResult<core::style::PointShape> {
    match value {
        "circle" => Ok(core::style::PointShape::Circle),
        "square" => Ok(core::style::PointShape::Square),
        "diamond" => Ok(core::style::PointShape::Diamond),
        "triangle_up" => Ok(core::style::PointShape::TriangleUp),
        "triangle_down" => Ok(core::style::PointShape::TriangleDown),
        "plus" => Ok(core::style::PointShape::Plus),
        "cross" => Ok(core::style::PointShape::Cross),
        "asterisk" => Ok(core::style::PointShape::Asterisk),
        "hollow_circle" => Ok(core::style::PointShape::HollowCircle),
        "hollow_square" => Ok(core::style::PointShape::HollowSquare),
        "hollow_triangle_up" => Ok(core::style::PointShape::HollowTriangleUp),
        "hollow_diamond" => Ok(core::style::PointShape::HollowDiamond),
        _ => Err(PyValueError::new_err(
            "shape must be 'circle', 'square', 'diamond', 'triangle_up', 'triangle_down', 'plus', 'cross', 'asterisk', 'hollow_circle', 'hollow_square', 'hollow_triangle_up', or 'hollow_diamond'",
        )),
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "matches theme/paint.rs choice! macro getter signature"
)]
pub(crate) fn point_shape_name(value: core::style::PointShape) -> PyResult<&'static str> {
    Ok(match value {
        core::style::PointShape::Circle => "circle",
        core::style::PointShape::Square => "square",
        core::style::PointShape::Diamond => "diamond",
        core::style::PointShape::TriangleUp => "triangle_up",
        core::style::PointShape::TriangleDown => "triangle_down",
        core::style::PointShape::Plus => "plus",
        core::style::PointShape::Cross => "cross",
        core::style::PointShape::Asterisk => "asterisk",
        core::style::PointShape::HollowCircle => "hollow_circle",
        core::style::PointShape::HollowSquare => "hollow_square",
        core::style::PointShape::HollowTriangleUp => "hollow_triangle_up",
        core::style::PointShape::HollowDiamond => "hollow_diamond",
        _ => return Err(PyValueError::new_err("unsupported native point shape")),
    })
}

#[pyclass(
    name = "InteractionStyle",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyInteractionStyle {
    pub(crate) native: core::plots::InteractionStyle,
}

#[pymethods]
impl PyInteractionStyle {
    #[new]
    #[pyo3(signature = (group, *, point_shape = "circle", line_pattern = "solid"))]
    fn new(group: String, point_shape: &str, line_pattern: &str) -> PyResult<Self> {
        let point_shape = self::point_shape(point_shape)?;
        let line_pattern = self::line_pattern(line_pattern)?;
        Ok(Self {
            native: core::plots::InteractionStyle::new(group)
                .and_then(|value| value.point_shape(point_shape))
                .and_then(|value| value.line_pattern(line_pattern))
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn group(&self) -> &str {
        self.native.group()
    }

    #[getter]
    fn point_shape(&self) -> PyResult<&'static str> {
        point_shape_name(self.native.get_point_shape().clone())
    }

    #[getter]
    fn line_pattern(&self) -> PyResult<&'static str> {
        line_pattern_name(self.native.get_line_pattern().clone())
    }

    #[pyo3(signature = (*, group = omitted(), point_shape = omitted(), line_pattern = omitted()),
        text_signature = "($self, *, group=..., point_shape=..., line_pattern=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        group: Py<PyAny>,
        point_shape: Py<PyAny>,
        line_pattern: Py<PyAny>,
    ) -> PyResult<Self> {
        let group = &group.into_bound(py);
        let point_shape = &point_shape.into_bound(py);
        let line_pattern = &line_pattern.into_bound(py);
        Self::new(
            if is_omitted(group) {
                self.native.group().to_owned()
            } else {
                group.extract()?
            },
            if is_omitted(point_shape) {
                self.point_shape()?
            } else {
                point_shape.extract()?
            },
            if is_omitted(line_pattern) {
                self.line_pattern()?
            } else {
                line_pattern.extract()?
            },
        )
    }
}

#[pyclass(
    name = "SignificanceMarkStyle",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PySignificanceMarkStyle {
    pub(crate) native: core::elements::SignificanceMarkStyle,
}

#[pymethods]
impl PySignificanceMarkStyle {
    #[new]
    #[pyo3(signature = (*, font_size = 16.0, weight = "normal", gap = 8.0))]
    fn new(font_size: f64, weight: &str, gap: f64) -> PyResult<Self> {
        Ok(Self {
            native: core::elements::SignificanceMarkStyle::new(
                font_size,
                text_weight(weight)?,
                gap,
            )
            .map_err(native_error)?,
        })
    }

    #[getter]
    fn font_size(&self) -> f64 {
        self.native.get_font_size()
    }

    #[getter]
    fn weight(&self) -> &'static str {
        match self.native.get_weight() {
            core::text::TextWeight::Normal => "normal",
            core::text::TextWeight::Semibold => "semibold",
            core::text::TextWeight::Bold => "bold",
        }
    }

    #[getter]
    fn gap(&self) -> f64 {
        self.native.get_gap()
    }

    #[pyo3(signature = (*, font_size = omitted(), weight = omitted(), gap = omitted()),
        text_signature = "($self, *, font_size=..., weight=..., gap=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        font_size: Py<PyAny>,
        weight: Py<PyAny>,
        gap: Py<PyAny>,
    ) -> PyResult<Self> {
        let font_size = &font_size.into_bound(py);
        let weight = &weight.into_bound(py);
        let gap = &gap.into_bound(py);
        Self::new(
            if is_omitted(font_size) {
                self.native.get_font_size()
            } else {
                font_size.extract()?
            },
            if is_omitted(weight) {
                self.weight()
            } else {
                weight.extract()?
            },
            if is_omitted(gap) {
                self.native.get_gap()
            } else {
                gap.extract()?
            },
        )
    }
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<super::PyCategoricalColorMap>()?;
    m.add_class::<super::PyCategoricalColorScale>()?;
    m.add_class::<PyColorRange>()?;
    m.add_class::<super::PyColorDomain>()?;
    m.add_class::<super::PyContinuousColorScale>()?;
    m.add_class::<super::moves::PyPositionOffset>()?;
    m.add_class::<super::moves::PyPosition>()?;
    m.add_class::<super::PyInteractionStyle>()?;
    m.add_class::<super::PySignificanceMarkStyle>()
}
