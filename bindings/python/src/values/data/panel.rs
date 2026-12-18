//! Immutable Python view of declared panel projections.

use lichtung_plot::data::{DataPayload, PanelData};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyDict, PyString, PyTuple},
};

use super::{
    access::{self, roles_tuple, rows_tuple, PyDataValue, PyPanelPath},
    enum_member, key_object, PyBooleanValues, PyCategoryValues, PyEstimateStatusBinding,
    PyIntegerValues, PyNumericValues, PyTextValues,
};

#[pyclass(
    name = "PanelData",
    module = "lichtung_plot.data",
    frozen,
    skip_from_py_object
)]
pub(crate) struct PyPanelData {
    pub(crate) native: PanelData,
}

fn data_key(py: Python<'_>, info: &lichtung_plot::data::DataRoleInfo) -> PyResult<Py<PyAny>> {
    if let Some(role) = info.role() {
        return enum_member(py, "lichtung_plot.data", "DataRole", role.as_str());
    }
    match info.name() {
        Some(name) => Ok(PyString::new(py, name).into_any().unbind()),
        None => Err(PyTypeError::new_err(
            "panel column has no declared alias or role",
        )),
    }
}

#[pymethods]
impl PyPanelData {
    #[getter]
    fn path(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.path().clone(),
        }
    }

    #[getter]
    fn slots<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.slots().iter().copied())
    }

    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        rows_tuple(py, self.native.source_rows())
    }

    #[getter]
    fn x(&self) -> PyResult<PyNumericValues> {
        Ok(PyNumericValues {
            native: self.native.x().map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn y(&self) -> PyResult<PyNumericValues> {
        Ok(PyNumericValues {
            native: self.native.y().map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn value(&self) -> PyResult<PyNumericValues> {
        Ok(PyNumericValues {
            native: self.native.value().map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn data(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let columns = PyDict::new(py);
        for info in self.native.data_roles() {
            let key = data_key(py, info)?;
            let value = self
                .native
                .values(info.reference().clone())
                .map_err(crate::native_error)?;
            let column = access::payload_object(py, value.value())?;
            columns.set_item(key.bind(py), column)?;
        }
        Ok(py
            .import("types")?
            .getattr("MappingProxyType")?
            .call1((columns,))?
            .unbind())
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    #[pyo3(signature = (*, role = None))]
    fn data_roles<'py>(
        &self,
        py: Python<'py>,
        role: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        roles_tuple(py, self.native.data_roles().cloned().collect(), role)
    }

    fn values(&self, value: &Bound<'_, PyAny>) -> PyResult<PyDataValue> {
        let selector = access::selector(value)?;
        self.native
            .values(selector)
            .map(|native| PyDataValue { native })
            .map_err(crate::native_error)
    }

    fn numeric(&self, value: &Bound<'_, PyAny>) -> PyResult<PyNumericValues> {
        let selector = access::selector(value)?;
        self.native
            .numeric(selector)
            .map(|native| PyNumericValues { native })
            .map_err(crate::native_error)
    }

    fn category(&self, value: &Bound<'_, PyAny>) -> PyResult<PyCategoryValues> {
        let selector = access::selector(value)?;
        self.native
            .category(selector)
            .map(|native| PyCategoryValues { native })
            .map_err(crate::native_error)
    }

    fn boolean(&self, value: &Bound<'_, PyAny>) -> PyResult<PyBooleanValues> {
        let selector = access::selector(value)?;
        self.native
            .boolean(selector)
            .map(|native| PyBooleanValues { native })
            .map_err(crate::native_error)
    }

    fn text_values(&self, value: &Bound<'_, PyAny>) -> PyResult<PyTextValues> {
        let selector = access::selector(value)?;
        let selected = self.native.values(selector).map_err(crate::native_error)?;
        match selected.value() {
            DataPayload::TextValues(native) => Ok(PyTextValues {
                native: native.clone(),
            }),
            _ => Err(crate::data_error(
                "selected panel field is not native TextValues",
            )),
        }
    }

    fn estimate_status(&self, value: &Bound<'_, PyAny>) -> PyResult<PyEstimateStatusBinding> {
        let selector = access::selector(value)?;
        self.native
            .estimate_status(selector)
            .map(|native| PyEstimateStatusBinding { native })
            .map_err(crate::native_error)
    }

    fn id(&self, value: &Bound<'_, PyAny>) -> PyResult<PyIntegerValues> {
        let selector = access::selector(value)?;
        self.native
            .id(selector)
            .map(|native| PyIntegerValues { native })
            .map_err(crate::native_error)
    }

    fn key(&self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let selector = access::selector(value)?;
        let key = self.native.key(selector).map_err(crate::native_error)?;
        key_object(py, &key)
    }
}
