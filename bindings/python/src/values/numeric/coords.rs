//! Secondary axes, joint 2D coordinates, floating axes, and multi-scale sharing values.

use lichtung_plot as core;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use super::axis::{AxisRoots, PyAxisOptions};
use super::{cleared, PyMinorTicks, PyNumericFormat, PyTickGeneration, PyTimeTicks};
use crate::callbacks::{self, CallbackRoots};
use crate::native_error;
use crate::values::units::{extract_unit, PyEquivalency, PyUnit};
use crate::values::{text_value, PyColor, PyText};

/// Reference to a primary, secondary, or named floating coordinate axis.
#[pyclass(name = "AxisRef", module = "lichtung_plot.coordinates", frozen)]
pub(crate) struct PyAxisRef {
    pub(crate) native: core::coordinates::AxisRef,
}

#[pymethods]
impl PyAxisRef {
    #[staticmethod]
    fn x() -> Self {
        Self {
            native: core::coordinates::AxisRef::X,
        }
    }

    #[staticmethod]
    fn y() -> Self {
        Self {
            native: core::coordinates::AxisRef::Y,
        }
    }

    #[staticmethod]
    #[pyo3(signature = (side, index=0))]
    fn secondary(
        side: &str,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> PyResult<Self> {
        let side = core::coordinates::AxisSide::parse(side).map_err(native_error)?;
        Ok(Self {
            native: core::coordinates::AxisRef::secondary(side, index),
        })
    }

    #[staticmethod]
    fn floating(name: String) -> Self {
        Self {
            native: core::coordinates::AxisRef::floating(name),
        }
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native {
            core::coordinates::AxisRef::X => "x",
            core::coordinates::AxisRef::Y => "y",
            core::coordinates::AxisRef::Secondary { .. } => "secondary",
            core::coordinates::AxisRef::Floating(_) => "floating",
            _ => "other",
        }
    }

    #[getter]
    fn side(&self) -> Option<&'static str> {
        match self.native {
            core::coordinates::AxisRef::Secondary { side, .. } => Some(side.as_str()),
            _ => None,
        }
    }

    #[getter]
    fn index(&self) -> Option<usize> {
        match self.native {
            core::coordinates::AxisRef::Secondary { index, .. } => Some(index),
            _ => None,
        }
    }

    #[getter]
    fn name(&self) -> Option<String> {
        match &self.native {
            core::coordinates::AxisRef::Floating(name) => Some(name.clone()),
            _ => None,
        }
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|rhs| self.native == rhs.native)
    }

    fn __hash__(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.native.hash(&mut h);
        h.finish()
    }

    fn __repr__(&self) -> String {
        match &self.native {
            core::coordinates::AxisRef::X => "AxisRef.x()".to_owned(),
            core::coordinates::AxisRef::Y => "AxisRef.y()".to_owned(),
            core::coordinates::AxisRef::Secondary { side, index } => {
                format!("AxisRef.secondary({:?}, {index})", side.as_str())
            }
            core::coordinates::AxisRef::Floating(name) => format!("AxisRef.floating({name:?})"),
            _ => "AxisRef(...)".to_owned(),
        }
    }
}

pub(crate) fn extract_axis_ref(value: &Bound<'_, PyAny>) -> PyResult<core::coordinates::AxisRef> {
    if value.is_instance_of::<PyString>() {
        return match value.extract::<&str>()? {
            "x" => Ok(core::coordinates::AxisRef::X),
            "y" => Ok(core::coordinates::AxisRef::Y),
            other => Err(PyValueError::new_err(format!(
                "axis string must be 'x' or 'y' (use AxisRef for secondary/floating); got {other:?}"
            ))),
        };
    }
    if let Ok(r) = value.extract::<PyRef<'_, PyAxisRef>>() {
        return Ok(r.native.clone());
    }
    Err(PyTypeError::new_err(
        "axis must be 'x', 'y', or an AxisRef instance",
    ))
}

/// Manual numeric transform for converted secondary axes.
#[pyclass(name = "UnitTransform", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyUnitTransform {
    native: Option<core::coordinates::UnitTransform>,
    roots: CallbackRoots,
}

impl PyUnitTransform {
    fn plain(native: core::coordinates::UnitTransform) -> Self {
        Self {
            native: Some(native),
            roots: Vec::new(),
        }
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::UnitTransform, CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

#[pymethods]
impl PyUnitTransform {
    fn forward(&self, py: Python<'_>, value: f64) -> PyResult<f64> {
        self.snapshot(py)?.0.forward(value).map_err(native_error)
    }

    fn inverse(&self, py: Python<'_>, value: f64) -> PyResult<f64> {
        self.snapshot(py)?.0.inverse(value).map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (scale, offset=0.0))]
    fn affine(
        #[pyo3(from_py_with = crate::input::numeric_argument)] scale: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] offset: f64,
    ) -> PyResult<Self> {
        core::coordinates::UnitTransform::affine(scale, offset)
            .map(Self::plain)
            .map_err(native_error)
    }

    #[staticmethod]
    fn reciprocal(
        #[pyo3(from_py_with = crate::input::numeric_argument)] constant: f64,
    ) -> PyResult<Self> {
        core::coordinates::UnitTransform::reciprocal(constant)
            .map(Self::plain)
            .map_err(native_error)
    }

    #[staticmethod]
    fn function(
        py: Python<'_>,
        forward: &Bound<'_, PyAny>,
        inverse: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let (native, roots) = callbacks::unit_transform_functions(py, forward, inverse)?;
        Ok(Self {
            native: Some(native),
            roots,
        })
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

/// Class access constructs a declaration; instance access reads its independent options.
#[pyclass(module = "lichtung_plot.coordinates", frozen)]
struct IndependentAxis;

#[pymethods]
impl IndependentAxis {
    fn __get__(
        slf: &Bound<'_, Self>,
        instance: Option<PyRef<'_, PySecondaryAxis>>,
        _owner: Option<&Bound<'_, pyo3::types::PyType>>,
    ) -> PyResult<Py<PyAny>> {
        let Some(instance) = instance else {
            return Ok(slf.clone().into_any().unbind());
        };
        let py = slf.py();
        let (axis, roots) = instance.snapshot(py)?;
        let Some(options) = axis.get_independent() else {
            return Ok(py.None());
        };
        let roots = AxisRoots {
            scale: callbacks::clone_roots(py, &roots)?,
            generation: callbacks::clone_roots(py, &roots)?,
            format: callbacks::clone_roots(py, &roots)?,
            minor: roots,
        };
        Ok(Py::new(
            py,
            PyAxisOptions {
                options: options.clone(),
                roots,
            },
        )?
        .into_any())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "axis options or individual independent-axis keywords"
    )]
    #[pyo3(signature = (side, options=None, *, limits=None, scale=None, reversed=None, label=None, visible=None,
        unit=None, target_unit=None, equivalency=None))]
    fn __call__(
        slf: &Bound<'_, Self>,
        side: &str,
        options: Option<&PyAxisOptions>,
        limits: Option<&Bound<'_, PyTuple>>,
        scale: Option<&Bound<'_, PyAny>>,
        reversed: Option<bool>,
        label: Option<&Bound<'_, PyAny>>,
        visible: Option<bool>,
        unit: Option<&Bound<'_, PyAny>>,
        target_unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<PySecondaryAxis> {
        let py = slf.py();
        let side = core::coordinates::AxisSide::parse(side).map_err(native_error)?;
        let (options, roots) = if let Some(options) = options {
            if limits.is_some()
                || scale.is_some()
                || reversed.is_some()
                || label.is_some()
                || visible.is_some()
                || unit.is_some()
                || target_unit.is_some()
                || equivalency.is_some()
            {
                return Err(PyTypeError::new_err(
                    "pass AxisOptions or individual independent axis keywords",
                ));
            }
            (options.options.clone(), options.roots.pinned_roots(py)?)
        } else {
            let (options, roots) = crate::values::object_model::extract_axis_options(
                limits.map(Bound::as_any),
                scale,
                reversed,
                None,
                None,
                None,
                None,
                None,
                None,
                false,
                None,
                false,
                label,
                visible,
                unit,
                target_unit,
                equivalency,
                (false, false),
                None,
                false,
            )?;
            (options, roots.pinned_roots(py)?)
        };
        let axis = core::coordinates::SecondaryAxis::independent(side)
            .options(options)
            .map_err(native_error)?;
        Ok(PySecondaryAxis::from_parts(axis, roots))
    }
}

/// Secondary axis declaration (`converted` or `independent`).
#[pyclass(name = "SecondaryAxis", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PySecondaryAxis {
    native: Option<core::coordinates::SecondaryAxis>,
    roots: CallbackRoots,
}

impl PySecondaryAxis {
    pub(crate) fn from_parts(
        native: core::coordinates::SecondaryAxis,
        roots: CallbackRoots,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::SecondaryAxis, CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

#[pymethods]
impl PySecondaryAxis {
    #[staticmethod]
    #[pyo3(signature = (side, transform, *, label=None, result_unit=None, visible=true))]
    fn converted(
        py: Python<'_>,
        side: &str,
        transform: &PyUnitTransform,
        label: Option<&Bound<'_, PyAny>>,
        result_unit: Option<&Bound<'_, PyAny>>,
        visible: bool,
    ) -> PyResult<Self> {
        let side = core::coordinates::AxisSide::parse(side).map_err(native_error)?;
        let (tr, roots) = transform.snapshot(py)?;
        let mut axis =
            core::coordinates::SecondaryAxis::converted(side, tr).map_err(native_error)?;
        if let Some(lbl) = label {
            axis = axis.label(text_value(lbl)?);
        }
        if let Some(unit) = result_unit {
            axis = axis
                .result_unit(extract_unit(unit)?)
                .map_err(native_error)?;
        }
        axis = axis.visible(visible);
        Ok(Self::from_parts(axis, roots))
    }

    #[staticmethod]
    #[pyo3(signature = (side, unit, *, equivalency=None, label=None, visible=true))]
    fn converted_unit(
        side: &str,
        unit: &Bound<'_, PyAny>,
        equivalency: Option<&PyEquivalency>,
        label: Option<&Bound<'_, PyAny>>,
        visible: bool,
    ) -> PyResult<Self> {
        let side = core::coordinates::AxisSide::parse(side).map_err(native_error)?;
        let unit = extract_unit(unit)?;
        let mut axis = match equivalency {
            Some(eq) => core::coordinates::SecondaryAxis::converted_unit_with(side, unit, eq.0),
            None => core::coordinates::SecondaryAxis::converted_unit(side, unit),
        }
        .map_err(native_error)?;
        if let Some(label) = label {
            axis = axis.label(text_value(label)?);
        }
        Ok(Self::from_parts(axis.visible(visible), Vec::new()))
    }

    #[classattr]
    fn independent() -> IndependentAxis {
        IndependentAxis
    }

    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Option<PyUnit>> {
        Ok(self.snapshot(py)?.0.get_unit().map(Into::into))
    }

    #[getter]
    fn input_unit(&self, py: Python<'_>) -> PyResult<Option<PyUnit>> {
        Ok(self.snapshot(py)?.0.get_input_unit().map(Into::into))
    }

    #[getter]
    fn equivalency(&self, py: Python<'_>) -> PyResult<Option<PyEquivalency>> {
        Ok(self.snapshot(py)?.0.get_equivalency().map(PyEquivalency))
    }

    #[getter]
    fn transform(&self, py: Python<'_>) -> PyResult<Option<PyUnitTransform>> {
        let (axis, roots) = self.snapshot(py)?;
        Ok(axis.get_transform().map(|transform| PyUnitTransform {
            native: Some(transform.clone()),
            roots,
        }))
    }

    fn format(&self, py: Python<'_>, format: Option<&PyNumericFormat>) -> PyResult<Self> {
        let (native, mut roots) = self.snapshot(py)?;
        let updated = match format {
            Some(fmt) => {
                let (fnative, froots) = fmt.snapshot(py)?;
                roots.extend(froots);
                native.format(Some(fnative))
            }
            None => native.format(None),
        };
        Ok(Self::from_parts(updated, roots))
    }

    fn minor_ticks(&self, py: Python<'_>, minor: &PyMinorTicks) -> PyResult<Self> {
        let (native, mut roots) = self.snapshot(py)?;
        let (mnative, mroots) = minor.snapshot(py)?;
        roots.extend(mroots);
        Ok(Self::from_parts(native.minor_ticks(mnative), roots))
    }

    fn breaks(slf: &Bound<'_, Self>, breaks: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = slf.py();
        let (native, roots) = slf.try_borrow()?.snapshot(py)?;
        let list = crate::values::object_model::extract_breaks_seq(breaks)?;
        let updated = native.breaks(list).map_err(native_error)?;
        Ok(Self::from_parts(updated, roots))
    }

    fn ticks(slf: &Bound<'_, Self>, ticks: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = slf.py();
        let (native, roots) = slf.try_borrow()?.snapshot(py)?;
        let options = native
            .get_options()
            .clone()
            .major(core::coordinates::MajorTicks::exact(
                crate::input::display_ticks(ticks)?,
            ))
            .map_err(native_error)?;
        Ok(Self::from_parts(
            native.options(options).map_err(native_error)?,
            roots,
        ))
    }

    fn generation(&self, py: Python<'_>, generation: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native, mut roots) = self.snapshot(py)?;
        let options = native.get_options().clone();
        let options = if let Ok(policy) = generation.extract::<PyRef<'_, PyTimeTicks>>() {
            let (ticks, callbacks) = policy.snapshot(py)?;
            roots.extend(callbacks);
            options.time_generation(ticks)
        } else {
            let policy = generation
                .extract::<PyRef<'_, PyTickGeneration>>()
                .map_err(|_| {
                    PyTypeError::new_err(
                        "tick generation policy must be TickGeneration or TimeTicks",
                    )
                })?;
            let (ticks, callbacks) = policy.snapshot(py)?;
            roots.extend(callbacks);
            options.generation(ticks)
        };
        Ok(Self::from_parts(
            native.options(options).map_err(native_error)?,
            roots,
        ))
    }

    #[getter]
    fn label(&self, py: Python<'_>) -> PyResult<Option<PyText>> {
        let (native, _) = self.snapshot(py)?;
        Ok(native
            .get_options()
            .label
            .clone()
            .map(|native| PyText { native }))
    }

    #[getter]
    fn window(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        let (native, _) = self.snapshot(py)?;
        native
            .get_options()
            .get_axis_limits()
            .map(|(lo, hi)| {
                Ok((
                    crate::values::data::axis_value_object(py, &lo)?,
                    crate::values::data::axis_value_object(py, &hi)?,
                ))
            })
            .transpose()
    }

    #[getter]
    fn is_reversed(&self, py: Python<'_>) -> PyResult<bool> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_options().reversed)
    }

    #[getter]
    fn side(&self, py: Python<'_>) -> PyResult<&'static str> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.side().as_str())
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        let (native, _) = self.snapshot(py)?;
        Ok(if native.is_converted() {
            "converted"
        } else {
            "independent"
        })
    }

    #[getter]
    fn result_unit(&self, py: Python<'_>) -> PyResult<Option<PyUnit>> {
        Ok(self.snapshot(py)?.0.get_result_unit().map(Into::into))
    }

    #[getter]
    fn visible(&self, py: Python<'_>) -> PyResult<bool> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_options().visible)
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

/// Validated two-dimensional typed scientific source window.
#[pyclass(
    name = "AxisWindow2D",
    module = "lichtung_plot.coordinates",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyAxisWindow2D {
    pub(crate) native: core::coordinates::AxisWindow2D,
}

#[pymethods]
impl PyAxisWindow2D {
    #[new]
    #[pyo3(signature = (x, y))]
    fn new(x: &Bound<'_, PyTuple>, y: &Bound<'_, PyTuple>) -> PyResult<Self> {
        let (x_lower, x_upper) = crate::values::data::capture_axis_window(x)?;
        let x = core::coordinates::AxisWindow::from_bounds(x_lower.into(), x_upper.into())
            .map_err(native_error)?;
        let (y_lower, y_upper) = crate::values::data::capture_axis_window(y)?;
        let y = core::coordinates::AxisWindow::from_bounds(y_lower.into(), y_upper.into())
            .map_err(native_error)?;
        Ok(Self {
            native: core::coordinates::AxisWindow2D::from_windows(x, y),
        })
    }

    #[getter]
    fn x<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let lower = crate::values::data::axis_value_object(py, self.native.get_x().lower())?;
        let upper = crate::values::data::axis_value_object(py, self.native.get_x().upper())?;
        PyTuple::new(py, [lower, upper])
    }

    #[getter]
    fn y<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let lower = crate::values::data::axis_value_object(py, self.native.get_y().lower())?;
        let upper = crate::values::data::axis_value_object(py, self.native.get_y().upper())?;
        PyTuple::new(py, [lower, upper])
    }
}

/// 2D source domain (`rect`, `polygon`, `branches`).
#[pyclass(name = "Domain2D", module = "lichtung_plot.coordinates", frozen)]
pub(crate) struct PyDomain2D {
    pub(crate) native: core::coordinates::Domain2D,
}

#[pymethods]
impl PyDomain2D {
    #[staticmethod]
    fn rect(u: (f64, f64), v: (f64, f64)) -> PyResult<Self> {
        core::coordinates::Domain2D::rect(u, v)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[pyo3(signature = (outer, holes=None))]
    fn polygon(outer: Vec<[f64; 2]>, holes: Option<Vec<Vec<[f64; 2]>>>) -> PyResult<Self> {
        core::coordinates::Domain2D::polygon(outer, holes.unwrap_or_default())
            .map(|native| Self { native })
            .map_err(native_error)
    }

    #[staticmethod]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 sequence extraction produces owned Vec"
    )]
    fn branches(branches: Vec<PyRef<'_, Self>>) -> PyResult<Self> {
        let parts = branches.iter().map(|b| b.native.clone()).collect();
        core::coordinates::Domain2D::branches(parts)
            .map(|native| Self { native })
            .map_err(native_error)
    }

    fn contains(&self, u: f64, v: f64) -> bool {
        self.native.contains([u, v])
    }

    #[getter]
    fn bounds(&self) -> ((f64, f64), (f64, f64)) {
        self.native.bounds()
    }
}

#[derive(Clone, PartialEq)]
pub(crate) enum PyInversePayload {
    Numeric(core::coordinates::Inverse2D),
    Positioned(core::coordinates::Inverse2D<core::coordinates::DataPosition>),
}

/// Five-outcome 2D inverse projection result (`unique`, `multiple`, `continuous`, `none`, `unsupported`).
#[pyclass(name = "Inverse2D", module = "lichtung_plot.coordinates", frozen)]
pub(crate) struct PyInverse2D {
    pub(crate) native: PyInversePayload,
}

impl PyInverse2D {
    pub(crate) const fn from_numeric(inv: core::coordinates::Inverse2D) -> Self {
        Self {
            native: PyInversePayload::Numeric(inv),
        }
    }

    pub(crate) const fn from_positioned(
        inv: core::coordinates::Inverse2D<core::coordinates::DataPosition>,
    ) -> Self {
        Self {
            native: PyInversePayload::Positioned(inv),
        }
    }

    pub(crate) fn to_numeric(&self) -> Option<core::coordinates::Inverse2D> {
        match &self.native {
            PyInversePayload::Numeric(inv) => Some(inv.clone()),
            PyInversePayload::Positioned(inv) => inv.as_numeric(),
        }
    }
}

#[pymethods]
impl PyInverse2D {
    #[staticmethod]
    fn unique(u: f64, v: f64) -> Self {
        Self::from_numeric(core::coordinates::Inverse2D::Unique([u, v]))
    }

    #[staticmethod]
    fn multiple(points: Vec<[f64; 2]>) -> Self {
        Self::from_numeric(core::coordinates::Inverse2D::many(points))
    }

    #[staticmethod]
    fn continuous() -> Self {
        Self::from_numeric(core::coordinates::Inverse2D::Continuous)
    }

    #[staticmethod]
    fn none() -> Self {
        Self::from_numeric(core::coordinates::Inverse2D::None)
    }

    #[staticmethod]
    fn unsupported() -> Self {
        Self::from_numeric(core::coordinates::Inverse2D::Unsupported)
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match &self.native {
            PyInversePayload::Numeric(core::coordinates::Inverse2D::Unique(_))
            | PyInversePayload::Positioned(core::coordinates::Inverse2D::Unique(_)) => "unique",
            PyInversePayload::Numeric(core::coordinates::Inverse2D::Multiple(_))
            | PyInversePayload::Positioned(core::coordinates::Inverse2D::Multiple(_)) => "multiple",
            PyInversePayload::Numeric(core::coordinates::Inverse2D::Continuous)
            | PyInversePayload::Positioned(core::coordinates::Inverse2D::Continuous) => {
                "continuous"
            }
            PyInversePayload::Numeric(core::coordinates::Inverse2D::None)
            | PyInversePayload::Positioned(core::coordinates::Inverse2D::None) => "none",
            PyInversePayload::Numeric(core::coordinates::Inverse2D::Unsupported)
            | PyInversePayload::Positioned(core::coordinates::Inverse2D::Unsupported) => {
                "unsupported"
            }
        }
    }

    #[getter]
    fn point(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match &self.native {
            PyInversePayload::Numeric(core::coordinates::Inverse2D::Unique([u, v])) => {
                Ok(PyTuple::new(py, [*u, *v])?.into_any().unbind())
            }
            PyInversePayload::Positioned(core::coordinates::Inverse2D::Unique(pos)) => {
                let x = crate::values::text::data_coord_value_to_py(py, pos.get_x())?;
                let y = crate::values::text::data_coord_value_to_py(py, pos.get_y())?;
                Ok(PyTuple::new(py, [x, y])?.into_any().unbind())
            }
            _ => Ok(py.None()),
        }
    }

    #[getter]
    fn points<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        match &self.native {
            PyInversePayload::Numeric(inv) => {
                let pts: Vec<(f64, f64)> = inv.points().into_iter().map(|[u, v]| (u, v)).collect();
                PyTuple::new(py, pts)
            }
            PyInversePayload::Positioned(inv) => {
                let mut out = Vec::new();
                for pos in inv.points() {
                    let x = crate::values::text::data_coord_value_to_py(py, pos.get_x())?;
                    let y = crate::values::text::data_coord_value_to_py(py, pos.get_y())?;
                    out.push(PyTuple::new(py, [x, y])?.into_any().unbind());
                }
                PyTuple::new(py, out)
            }
        }
    }

    #[getter]
    fn position(&self) -> PyResult<Option<crate::values::text::PyDataPosition>> {
        match &self.native {
            PyInversePayload::Positioned(core::coordinates::Inverse2D::Unique(pos)) => {
                Ok(Some(crate::values::text::PyDataPosition {
                    native: pos.clone(),
                }))
            }
            PyInversePayload::Numeric(core::coordinates::Inverse2D::Unique([u, v])) => {
                let x = core::coordinates::DataCoordinate::numeric(*u).map_err(native_error)?;
                let y = core::coordinates::DataCoordinate::numeric(*v).map_err(native_error)?;
                Ok(Some(crate::values::text::PyDataPosition {
                    native: core::coordinates::DataPosition::new(x, y),
                }))
            }
            _ => Ok(None),
        }
    }

    #[getter]
    fn positions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        match &self.native {
            PyInversePayload::Positioned(inv) => {
                let items: Vec<crate::values::text::PyDataPosition> = inv
                    .points()
                    .into_iter()
                    .map(|native| crate::values::text::PyDataPosition { native })
                    .collect();
                PyTuple::new(py, items)
            }
            PyInversePayload::Numeric(inv) => {
                let mut items = Vec::new();
                for [u, v] in inv.points() {
                    let x = core::coordinates::DataCoordinate::numeric(u).map_err(native_error)?;
                    let y = core::coordinates::DataCoordinate::numeric(v).map_err(native_error)?;
                    items.push(crate::values::text::PyDataPosition {
                        native: core::coordinates::DataPosition::new(x, y),
                    });
                }
                PyTuple::new(py, items)
            }
        }
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|rhs| match (&self.native, &rhs.native) {
                (PyInversePayload::Numeric(a), PyInversePayload::Numeric(b)) => a == b,
                (PyInversePayload::Positioned(a), PyInversePayload::Positioned(b)) => a == b,
                (PyInversePayload::Numeric(a), PyInversePayload::Positioned(b)) => {
                    b.as_numeric().is_some_and(|bn| bn == *a)
                }
                (PyInversePayload::Positioned(a), PyInversePayload::Numeric(b)) => {
                    a.as_numeric().is_some_and(|an| an == *b)
                }
            })
    }
}

/// Joint 2D coordinate projection with GC-visible callback roots.
#[pyclass(name = "Coordinates", module = "lichtung_plot.coordinates", weakref)]
pub(crate) struct PyCoordinates {
    native: Option<core::coordinates::Coordinates>,
    roots: CallbackRoots,
}

impl PyCoordinates {
    pub(crate) fn from_parts(native: core::coordinates::Coordinates, roots: CallbackRoots) -> Self {
        Self {
            native: Some(native),
            roots,
        }
    }

    pub(crate) fn snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(core::coordinates::Coordinates, CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(cleared)?;
        callbacks::ensure_live(py, &self.roots)?;
        Ok((native.clone(), callbacks::clone_roots(py, &self.roots)?))
    }
}

#[pymethods]
impl PyCoordinates {
    #[staticmethod]
    fn cartesian() -> Self {
        Self::from_parts(core::coordinates::Coordinates::cartesian(), Vec::new())
    }

    #[staticmethod]
    #[pyo3(signature = (matrix, translation=(0.0, 0.0), *, domain=None, frame="panel"))]
    fn affine(
        matrix: [[f64; 2]; 2],
        translation: (f64, f64),
        domain: Option<PyRef<'_, PyDomain2D>>,
        frame: &str,
    ) -> PyResult<Self> {
        let frame = core::coordinates::CoordinateFrame::parse(frame).map_err(native_error)?;
        let dom = domain.map(|d| d.native.clone());
        let coords =
            core::coordinates::Coordinates::affine(matrix, [translation.0, translation.1], dom)
                .map_err(native_error)?
                .frame(frame);
        Ok(Self::from_parts(coords, Vec::new()))
    }

    #[staticmethod]
    #[pyo3(signature = (*, domain, forward, inverse=None, frame="panel"))]
    fn curvilinear(
        py: Python<'_>,
        domain: &PyDomain2D,
        forward: &Bound<'_, PyAny>,
        inverse: Option<&Bound<'_, PyAny>>,
        frame: &str,
    ) -> PyResult<Self> {
        let frame = core::coordinates::CoordinateFrame::parse(frame).map_err(native_error)?;
        let (coords, roots) =
            callbacks::curvilinear_functions(py, domain.native.clone(), forward, inverse)?;
        Ok(Self::from_parts(coords.frame(frame), roots))
    }

    #[staticmethod]
    #[pyo3(signature = (*, u, v, triangles, x, y, frame="panel"))]
    fn triangulated(
        u: Vec<f64>,
        v: Vec<f64>,
        triangles: Vec<[usize; 3]>,
        x: Vec<f64>,
        y: Vec<f64>,
        frame: &str,
    ) -> PyResult<Self> {
        let frame = core::coordinates::CoordinateFrame::parse(frame).map_err(native_error)?;
        let coords = core::coordinates::Coordinates::triangulated(u, v, triangles, x, y)
            .map_err(native_error)?
            .frame(frame);
        Ok(Self::from_parts(coords, Vec::new()))
    }

    fn forward(slf: &Bound<'_, Self>, u: f64, v: f64) -> PyResult<(f64, f64)> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        let [x, y] = callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| native.forward([u, v]),
        )?;
        Ok((x, y))
    }

    fn inverse(slf: &Bound<'_, Self>, x: f64, y: f64) -> PyResult<PyInverse2D> {
        let py = slf.py();
        let (native, pins) = slf.try_borrow()?.snapshot(py)?;
        let res = callbacks::with_operation(
            py,
            pins,
            None,
            core::operation::OperationOptions::default(),
            move |_| native.inverse([x, y]),
        )?;
        Ok(PyInverse2D::from_numeric(res))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.kind_name())
    }

    #[getter]
    fn frame(&self, py: Python<'_>) -> PyResult<&'static str> {
        let (native, _) = self.snapshot(py)?;
        Ok(native.get_frame().as_str())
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

/// Stable scale declaration address (`ScaleRef.at(panel, layer=..., channel=...)`).
#[pyclass(name = "ScaleRef", module = "lichtung_plot.scales", frozen)]
pub(crate) struct PyScaleRef {
    pub(crate) native: core::scales::ScaleRef,
}

pub(crate) fn extract_scale_channel(
    value: &Bound<'_, PyAny>,
) -> PyResult<core::scales::ScaleChannel> {
    let py = value.py();
    let enum_cls = py.import("lichtung_plot.scales")?.getattr("ScaleChannel")?;
    if !value.is_instance(&enum_cls)? {
        return Err(PyTypeError::new_err(
            "scale channel must be a ScaleChannel enum member",
        ));
    }
    let raw = value.getattr("value")?.extract::<String>()?;
    core::scales::ScaleChannel::parse(&raw).map_err(native_error)
}

#[pymethods]
impl PyScaleRef {
    #[staticmethod]
    #[pyo3(signature = (panel, *, channel, layer=None))]
    fn at(
        panel: &Bound<'_, PyAny>,
        channel: &Bound<'_, PyAny>,
        layer: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let panel_path = crate::values::data::access::panel_selector(panel)?;
        let slot = match layer {
            None => core::elements::LayerSlot::Primary,
            Some(obj) if obj.hasattr("__index__")? => {
                core::elements::LayerSlot::Added(crate::input::numeric_argument(obj)?)
            }
            Some(obj) => crate::values::data::access::layer_slot_from_py(obj)?,
        };
        let ch = extract_scale_channel(channel)?;
        Ok(Self {
            native: core::scales::ScaleRef::at(panel_path, slot, ch),
        })
    }

    fn component(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Self {
        Self {
            native: self.native.clone().component(index),
        }
    }

    #[getter]
    fn channel_name(&self) -> &'static str {
        self.native.channel().as_str()
    }

    #[getter]
    fn component_index(&self) -> Option<usize> {
        self.native.component_index()
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|rhs| self.native == rhs.native)
    }

    fn __hash__(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.native.hash(&mut h);
        h.finish()
    }
}

/// Point marker size scale (`area` or `radius`).
#[pyclass(name = "SizeScale", module = "lichtung_plot.scales", frozen)]
pub(crate) struct PySizeScale {
    pub(crate) native: core::scales::SizeScale,
}

#[pymethods]
impl PySizeScale {
    #[getter]
    fn domain(&self) -> Option<(f64, f64)> {
        self.native.get_domain()
    }

    #[getter]
    fn domain_unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native.get_domain_unit().map(Into::into)
    }

    #[staticmethod]
    #[pyo3(signature = (min_radius, max_radius, *, domain=None))]
    fn area(
        min_radius: f64,
        max_radius: f64,
        domain: Option<(Bound<'_, PyAny>, Bound<'_, PyAny>)>,
    ) -> PyResult<Self> {
        let mut s = core::scales::SizeScale::area(min_radius, max_radius).map_err(native_error)?;
        if let Some((lo, hi)) = domain {
            s = s
                .domain(
                    crate::values::data::capture_axis_bound(&lo)?,
                    crate::values::data::capture_axis_bound(&hi)?,
                )
                .map_err(native_error)?;
        }
        Ok(Self { native: s })
    }

    #[staticmethod]
    #[pyo3(signature = (min_radius, max_radius, *, domain=None))]
    fn radius(
        min_radius: f64,
        max_radius: f64,
        domain: Option<(Bound<'_, PyAny>, Bound<'_, PyAny>)>,
    ) -> PyResult<Self> {
        let mut s =
            core::scales::SizeScale::radius(min_radius, max_radius).map_err(native_error)?;
        if let Some((lo, hi)) = domain {
            s = s
                .domain(
                    crate::values::data::capture_axis_bound(&lo)?,
                    crate::values::data::capture_axis_bound(&hi)?,
                )
                .map_err(native_error)?;
        }
        Ok(Self { native: s })
    }

    #[getter]
    fn mode(&self) -> &'static str {
        match self.native.mode() {
            core::scales::SizeMode::Area => "area",
            core::scales::SizeMode::Radius => "radius",
        }
    }

    #[getter]
    fn radius_range(&self) -> (f64, f64) {
        self.native.radius_range()
    }
}

/// Line stroke width scale (`linear`).
#[pyclass(name = "WidthScale", module = "lichtung_plot.scales", frozen)]
pub(crate) struct PyWidthScale {
    pub(crate) native: core::scales::WidthScale,
}

#[pymethods]
impl PyWidthScale {
    #[getter]
    fn domain(&self) -> Option<(f64, f64)> {
        self.native.get_domain()
    }

    #[getter]
    fn domain_unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native.get_domain_unit().map(Into::into)
    }

    #[staticmethod]
    #[pyo3(signature = (min_width, max_width, *, domain=None))]
    fn linear(
        min_width: f64,
        max_width: f64,
        domain: Option<(Bound<'_, PyAny>, Bound<'_, PyAny>)>,
    ) -> PyResult<Self> {
        let mut s = core::scales::WidthScale::linear(min_width, max_width).map_err(native_error)?;
        if let Some((lo, hi)) = domain {
            s = s
                .domain(
                    crate::values::data::capture_axis_bound(&lo)?,
                    crate::values::data::capture_axis_bound(&hi)?,
                )
                .map_err(native_error)?;
        }
        Ok(Self { native: s })
    }

    #[getter]
    fn width_range(&self) -> (f64, f64) {
        self.native.width_range()
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "complete coordinate grid overlay options"
)]
pub(crate) fn build_coordinate_grid(
    py: Python<'_>,
    coordinates: &PyCoordinates,
    name: Option<String>,
    frame: Option<&str>,
    u_count: usize,
    v_count: usize,
    color: Option<PyRef<'_, PyColor>>,
    width: Option<f32>,
    visible: bool,
) -> PyResult<(core::coordinates::CoordinateGrid, CallbackRoots)> {
    let (coords, roots) = coordinates.snapshot(py)?;
    let mut grid = core::coordinates::CoordinateGrid::new(coords)
        .lines(u_count, v_count)
        .visible(visible);
    if let Some(n) = name {
        grid = grid.name(n);
    }
    if let Some(f) = frame {
        grid = grid.frame(core::coordinates::CoordinateFrame::parse(f).map_err(native_error)?);
    }
    if let Some(c) = color {
        grid = grid.color(c.native);
    }
    if let Some(w) = width {
        grid = grid.width(w).map_err(native_error)?;
    }
    Ok((grid, roots))
}

#[allow(clippy::too_many_arguments, reason = "complete floating axis options")]
pub(crate) fn build_floating_axis(
    py: Python<'_>,
    fixed: &str,
    at: f64,
    name: Option<String>,
    grid: Option<String>,
    extent: Option<(f64, f64)>,
    label: Option<&Bound<'_, PyAny>>,
    format: Option<&PyNumericFormat>,
    visible: bool,
    scale: Option<&Bound<'_, PyAny>>,
    reversed: Option<bool>,
    breaks: Option<&Bound<'_, PyAny>>,
    ticks: Option<&Bound<'_, PyAny>>,
    generation: Option<&PyTickGeneration>,
    minor_ticks: Option<&PyMinorTicks>,
    tick_side: Option<&str>,
    label_side: Option<&str>,
) -> PyResult<(core::coordinates::FloatingAxis, CallbackRoots)> {
    let axis_ref = match fixed {
        "x" => core::coordinates::AxisRef::X,
        "y" => core::coordinates::AxisRef::Y,
        other => {
            return Err(PyValueError::new_err(format!(
                "floating axis `fixed` must be 'x' or 'y'; got {other:?}"
            )));
        }
    };
    let mut axis = core::coordinates::FloatingAxis::at(axis_ref, at)
        .map_err(native_error)?
        .visible(visible);
    if let Some(n) = name {
        axis = axis.name(n);
    }
    if let Some(g) = grid {
        axis = axis.grid(g);
    }
    if let Some((lo, hi)) = extent {
        axis = axis.extent(lo, hi).map_err(native_error)?;
    }
    if let Some(lbl) = label {
        axis = axis.label(text_value(lbl)?);
    }
    let mut roots = Vec::new();
    if let Some(fmt) = format {
        let (fnative, froots) = fmt.snapshot(py)?;
        axis = axis.format(Some(fnative));
        roots.extend(froots);
    }
    if let Some(sc) = scale {
        let (snative, sroots) = super::scale::extract_axis_scale(py, sc)?;
        axis = axis.scale(snative).map_err(native_error)?;
        roots.extend(sroots);
    }
    if let Some(rev) = reversed {
        axis = axis.reversed(rev);
    }
    if let Some(br) = breaks {
        let list = crate::values::object_model::extract_breaks_seq(br)?;
        axis = axis.breaks(list).map_err(native_error)?;
    }
    if let Some(tk) = ticks {
        let raw = crate::input::ticks(tk)?;
        let mut out = Vec::with_capacity(raw.len());
        for t in raw {
            let pos = t.position.as_numeric().ok_or_else(|| {
                PyTypeError::new_err("floating axis exact ticks must have numeric positions")
            })?;
            out.push(core::coordinates::AxisTick::new(pos, t.label));
        }
        axis = axis.ticks(out);
    }
    if let Some(gen) = generation {
        let (gnative, groots) = gen.snapshot(py)?;
        axis = axis.generation(gnative);
        roots.extend(groots);
    }
    if let Some(mn) = minor_ticks {
        let (mnative, mroots) = mn.snapshot(py)?;
        axis = axis.minor_ticks(mnative);
        roots.extend(mroots);
    }
    if let Some(ts) = tick_side {
        axis = match ts {
            "positive" => axis.tick_side_positive(true),
            "negative" => axis.tick_side_positive(false),
            other => {
                return Err(PyValueError::new_err(format!(
                    "floating axis `tick_side` must be 'positive' or 'negative'; got {other:?}"
                )));
            }
        };
    }
    if let Some(ls) = label_side {
        axis = match ls {
            "positive" => axis.label_side_positive(true),
            "negative" => axis.label_side_positive(false),
            other => {
                return Err(PyValueError::new_err(format!(
                    "floating axis `label_side` must be 'positive' or 'negative'; got {other:?}"
                )));
            }
        };
    }
    Ok((axis, roots))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyAxisRef>()?;
    module.add_class::<PyUnitTransform>()?;
    module.add_class::<PySecondaryAxis>()?;
    module.add_class::<PyAxisWindow2D>()?;
    module.add_class::<PyDomain2D>()?;
    module.add_class::<PyInverse2D>()?;
    module.add_class::<PyCoordinates>()?;
    module.add_class::<PyScaleRef>()?;
    module.add_class::<PySizeScale>()?;
    module.add_class::<PyWidthScale>()
}
