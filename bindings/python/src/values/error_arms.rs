//! Immutable Python wrappers for `BooleanBinding`, `RangeErrors`, and `ErrorArms`.

use lichtung_plot as core;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyString, PyTuple};

use crate::input::bar_controls;
use crate::native_error;
use crate::values::bar::quantity_object;
use crate::values::data::access::{
    member_address, PyDataDomainInfo, PyDataDomainRef, PySourceMembers,
};
use crate::values::data::{PyBooleanValues, PyNdArray};
use crate::values::numeric::coords::PyAxisRef;
use crate::values::units::PyUnit;

pub(crate) fn extract_axis_xy(value: &Bound<'_, PyAny>) -> PyResult<core::coordinates::AxisRef> {
    if let Ok(axis) = value.extract::<PyRef<'_, PyAxisRef>>() {
        if matches!(
            axis.native,
            core::coordinates::AxisRef::X | core::coordinates::AxisRef::Y
        ) {
            return Ok(axis.native.clone());
        }
        return Err(PyValueError::new_err(
            "errorbar axis must be 'x' or 'y' (AxisRef.x() or AxisRef.y())",
        ));
    }
    if let Ok(s) = value.extract::<String>() {
        return match s.as_str() {
            "x" | "X" => Ok(core::coordinates::AxisRef::X),
            "y" | "Y" => Ok(core::coordinates::AxisRef::Y),
            _ => Err(PyValueError::new_err(format!(
                "errorbar axis must be 'x' or 'y', got {s:?}"
            ))),
        };
    }
    Err(PyTypeError::new_err(
        "errorbar axis must be 'x', 'y', or an AxisRef",
    ))
}

fn extract_unit(value: &Bound<'_, PyAny>) -> PyResult<core::units::Unit> {
    if let Ok(unit) = value.extract::<PyRef<'_, PyUnit>>() {
        return Ok(unit.0.clone());
    }
    if let Ok(text) = value.cast::<PyString>() {
        return core::units::Unit::parse(text.to_str()?).map_err(native_error);
    }
    Err(PyTypeError::new_err(
        "unit must be a Unit or physical unit expression string",
    ))
}

pub(crate) fn direct_boolean_binding(
    value: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<core::data::BooleanBinding> {
    if let Ok(existing) = value.extract::<PyRef<'_, PyBooleanBinding>>() {
        return Ok(existing.native.clone());
    }
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Ok(core::data::BooleanBinding::Fixed(value.extract::<bool>()?));
    }
    if let Ok(values) = value.extract::<PyRef<'_, PyBooleanValues>>() {
        return Ok(core::data::BooleanBinding::Values(values.native.clone()));
    }
    let values = crate::input::panel::direct_boolean(value, role)?;
    Ok(core::data::BooleanBinding::Values(values))
}

#[pyclass(
    name = "BooleanBinding",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyBooleanBinding {
    pub(crate) native: core::data::BooleanBinding,
}

#[pymethods]
impl PyBooleanBinding {
    #[staticmethod]
    fn fixed(value: bool) -> Self {
        Self {
            native: core::data::BooleanBinding::Fixed(value),
        }
    }

    #[staticmethod]
    fn values(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let binding = direct_boolean_binding(value, "boolean_binding")?;
        if let core::data::BooleanBinding::Fixed(_) = binding {
            return Err(PyTypeError::new_err(
                "BooleanBinding.values requires a Boolean sequence or BooleanValues; use BooleanBinding.fixed for a scalar bool",
            ));
        }
        Ok(Self { native: binding })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match &self.native {
            core::data::BooleanBinding::Fixed(_) => "fixed",
            core::data::BooleanBinding::Values(_) => "values",
            core::data::BooleanBinding::Matrix(_) => "matrix",
            core::data::BooleanBinding::Keyed(_) => "keyed",
            _ => "other",
        }
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match &self.native {
            core::data::BooleanBinding::Fixed(v) => {
                Ok((*v).into_pyobject(py)?.to_owned().into_any().unbind())
            }
            core::data::BooleanBinding::Values(v) => {
                Ok(Py::new(py, PyBooleanValues { native: v.clone() })?.into_any())
            }
            core::data::BooleanBinding::Matrix(a) => Ok(Py::new(
                py,
                PyNdArray {
                    native: core::data::ArrayValues::BoolD2(a.clone()),
                },
            )?
            .into_any()),
            core::data::BooleanBinding::Keyed(c) => {
                Ok(Py::new(py, crate::input::PyCellValues { native: c.clone() })?.into_any())
            }
            _ => Err(PyTypeError::new_err("unsupported BooleanBinding variant")),
        }
    }

    fn get_fixed(&self) -> Option<bool> {
        match &self.native {
            core::data::BooleanBinding::Fixed(v) => Some(*v),
            _ => None,
        }
    }

    fn get_values(&self) -> Option<PyBooleanValues> {
        match &self.native {
            core::data::BooleanBinding::Values(v) => Some(PyBooleanValues { native: v.clone() }),
            _ => None,
        }
    }

    fn __repr__(&self) -> String {
        format!("BooleanBinding({:?})", self.native)
    }
}

#[pyclass(
    name = "RangeErrors",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyRangeErrors {
    pub(crate) native: core::data::RangeErrors,
}

#[pymethods]
impl PyRangeErrors {
    #[staticmethod]
    fn symmetric(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let q = bar_controls::direct_quantity(value, "symmetric error")?;
        Ok(Self {
            native: core::data::RangeErrors::symmetric(q),
        })
    }

    #[staticmethod]
    fn offsets(minus: &Bound<'_, PyAny>, plus: &Bound<'_, PyAny>) -> PyResult<Self> {
        let m = bar_controls::direct_quantity(minus, "lower offset")?;
        let p = bar_controls::direct_quantity(plus, "upper offset")?;
        Ok(Self {
            native: core::data::RangeErrors::offsets(m, p),
        })
    }

    #[staticmethod]
    fn endpoints(lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>) -> PyResult<Self> {
        let lo = bar_controls::direct_quantity(lower, "lower endpoint")?;
        let hi = bar_controls::direct_quantity(upper, "upper endpoint")?;
        Ok(Self {
            native: core::data::RangeErrors::endpoints(lo, hi),
        })
    }

    fn limits(
        &self,
        lower_only: &Bound<'_, PyAny>,
        upper_only: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let lo = direct_boolean_binding(lower_only, "lower_only")?;
        let hi = direct_boolean_binding(upper_only, "upper_only")?;
        Ok(Self {
            native: self.native.clone().limits(lo, hi),
        })
    }

    fn with_lower_only(&self, lower_only: &Bound<'_, PyAny>) -> PyResult<Self> {
        let lo = direct_boolean_binding(lower_only, "lower_only")?;
        Ok(Self {
            native: self.native.clone().lower_only(lo),
        })
    }

    fn with_upper_only(&self, upper_only: &Bound<'_, PyAny>) -> PyResult<Self> {
        let hi = direct_boolean_binding(upper_only, "upper_only")?;
        Ok(Self {
            native: self.native.clone().upper_only(hi),
        })
    }

    fn with_unit(&self, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let u = extract_unit(unit)?;
        Ok(Self {
            native: self.native.clone().unit(u).map_err(native_error)?,
        })
    }

    fn clear_unit(&self) -> Self {
        Self {
            native: self.native.clone().clear_unit(),
        }
    }

    #[getter]
    fn branch(&self) -> &'static str {
        if self.native.get_symmetric().is_some() {
            "symmetric"
        } else if self.native.get_offsets().is_some() {
            "offsets"
        } else {
            "endpoints"
        }
    }

    fn get_symmetric(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_symmetric()
            .map(|q| quantity_object(py, q))
            .transpose()
    }

    fn get_offsets(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        self.native
            .get_offsets()
            .map(|(m, p)| Ok((quantity_object(py, m)?, quantity_object(py, p)?)))
            .transpose()
    }

    fn get_endpoints(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        self.native
            .get_endpoints()
            .map(|(lo, hi)| Ok((quantity_object(py, lo)?, quantity_object(py, hi)?)))
            .transpose()
    }

    #[getter]
    fn lower_only(&self) -> Option<PyBooleanBinding> {
        self.native
            .get_lower_only()
            .cloned()
            .map(|native| PyBooleanBinding { native })
    }

    #[getter]
    fn upper_only(&self) -> Option<PyBooleanBinding> {
        self.native
            .get_upper_only()
            .cloned()
            .map(|native| PyBooleanBinding { native })
    }

    #[getter]
    fn unit(&self) -> Option<PyUnit> {
        self.native.get_unit().cloned().map(PyUnit)
    }

    #[getter]
    fn reference_unit(&self) -> Option<PyUnit> {
        self.native.get_reference_unit().cloned().map(PyUnit)
    }

    fn __repr__(&self) -> String {
        format!("RangeErrors({:?})", self.native)
    }
}

#[pyclass(
    name = "ErrorArms",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyErrorArms {
    pub(crate) native: core::data::ErrorArms,
}

#[pymethods]
impl PyErrorArms {
    #[staticmethod]
    fn horizontal(x: &PyRangeErrors) -> Self {
        Self {
            native: core::data::ErrorArms::horizontal(x.native.clone()),
        }
    }

    #[staticmethod]
    fn vertical(y: &PyRangeErrors) -> Self {
        Self {
            native: core::data::ErrorArms::vertical(y.native.clone()),
        }
    }

    #[staticmethod]
    fn both(x: &PyRangeErrors, y: &PyRangeErrors) -> Self {
        Self {
            native: core::data::ErrorArms::both(x.native.clone(), y.native.clone()),
        }
    }

    #[getter]
    fn x(&self) -> Option<PyRangeErrors> {
        self.native
            .get_x()
            .cloned()
            .map(|native| PyRangeErrors { native })
    }

    #[getter]
    fn y(&self) -> Option<PyRangeErrors> {
        self.native
            .get_y()
            .cloned()
            .map(|native| PyRangeErrors { native })
    }

    #[getter]
    fn z(&self) -> Option<PyRangeErrors> {
        self.native
            .get_z()
            .cloned()
            .map(|native| PyRangeErrors { native })
    }

    #[getter]
    fn axes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let mut axes = Vec::new();
        if self.native.get_x().is_some() {
            axes.push(PyAxisRef {
                native: core::coordinates::AxisRef::X,
            });
        }
        if self.native.get_y().is_some() {
            axes.push(PyAxisRef {
                native: core::coordinates::AxisRef::Y,
            });
        }
        PyTuple::new(py, axes)
    }

    fn get_axis(&self, axis: &Bound<'_, PyAny>) -> PyResult<Option<PyRangeErrors>> {
        let axis = extract_axis_xy(axis)?;
        Ok(self
            .native
            .get_axis(axis)
            .map_err(native_error)?
            .cloned()
            .map(|native| PyRangeErrors { native }))
    }

    #[getter]
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .domains()
                .into_iter()
                .map(|native| PyDataDomainInfo { native }),
        )
    }

    fn members_in(
        &self,
        domain: &PyDataDomainRef,
        at: &Bound<'_, PyAny>,
    ) -> PyResult<Option<PySourceMembers>> {
        let domains = self.native.domains();
        let address = member_address(at, &domains, Some(domain))?;
        self.native
            .members_in(&domain.native, address)
            .map_err(native_error)
            .map(|opt| opt.map(|native| PySourceMembers { native }))
    }

    fn __repr__(&self) -> String {
        format!("ErrorArms({:?})", self.native)
    }
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyBooleanBinding>()?;
    m.add_class::<PyRangeErrors>()?;
    m.add_class::<PyErrorArms>()
}
