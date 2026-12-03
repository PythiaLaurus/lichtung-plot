//! Owning Python representations of native source selections.

use lichtung_plot::data::{
    BindingGeneration, BindingSelector, BindingSelectorKind, DataSourceInfo, DataSourceRef,
};
use pyo3::{prelude::*, types::PyTuple};

use super::{enum_member, integer_object, key_object};

const MODULE: &str = "lichtung_plot.data";

#[pyclass(
    name = "DataSourceRef",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyDataSourceRef {
    pub(crate) native: DataSourceRef,
}

#[pymethods]
impl PyDataSourceRef {
    fn same_source(&self, other: &Self) -> bool {
        self.native.same_source(&other.native)
    }
}

#[pyclass(
    name = "BindingSelector",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyBindingSelector {
    pub(crate) native: BindingSelector,
}

#[pyclass(
    name = "DataSourceInfo",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyDataSourceInfo {
    pub(crate) native: DataSourceInfo,
}

#[pymethods]
impl PyBindingSelector {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let name = match self.native.kind() {
            BindingSelectorKind::Key => "key",
            BindingSelectorKind::Keys => "keys",
            BindingSelectorKind::Index => "index",
            BindingSelectorKind::Indices => "indices",
            BindingSelectorKind::Slice => "slice",
            BindingSelectorKind::All => "all",
            BindingSelectorKind::NumericOnly => "numeric_only",
            BindingSelectorKind::Whole => "whole",
            _ => unreachable!("all current selector types"),
        };
        enum_member(py, MODULE, "BindingSelectorKind", name)
    }
    #[getter]
    fn key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_key()
            .map(|key| key_object(py, key))
            .transpose()
    }
    #[getter]
    fn keys<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .get_keys()
            .map(|keys| keys_tuple(py, keys))
            .transpose()
    }
    #[getter]
    fn index(&self) -> Option<isize> {
        self.native.get_index()
    }
    #[getter]
    fn indices<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .get_indices()
            .map(|indices| PyTuple::new(py, indices))
            .transpose()
    }
    #[getter]
    fn slice(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_slice()
            .map(|slice| {
                Ok(PyModule::import(py, "builtins")?
                    .getattr("slice")?
                    .call1((
                        slice.start(),
                        slice.stop(),
                        integer_object(py, slice.step())?,
                    ))?
                    .unbind())
            })
            .transpose()
    }
}

pub(super) fn keys_tuple<'py>(
    py: Python<'py>,
    keys: &[lichtung_plot::data::RawKey],
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        keys.iter()
            .map(|key| key_object(py, key))
            .collect::<PyResult<Vec<_>>>()?,
    )
}

#[pymethods]
impl PyDataSourceInfo {
    #[getter]
    fn reference(&self) -> PyDataSourceRef {
        PyDataSourceRef {
            native: self.native.reference().clone(),
        }
    }

    #[getter]
    fn binding_name(&self) -> Option<&str> {
        self.native.binding_name()
    }

    #[getter]
    fn selector(&self) -> Option<PyBindingSelector> {
        self.native
            .selector()
            .cloned()
            .map(|native| PyBindingSelector { native })
    }

    #[getter]
    fn selected_keys<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .selected_keys()
            .map(|keys| keys_tuple(py, keys))
            .transpose()
    }

    #[getter]
    fn logical_keys<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .logical_keys()
            .map(|keys| keys_tuple(py, keys))
            .transpose()
    }

    #[getter]
    fn selected_indices<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .selected_indices()
            .map(|indices| PyTuple::new(py, indices))
            .transpose()
    }

    #[getter]
    fn source_shape<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.source_shape())
    }

    #[getter]
    fn selected_shape<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.selected_shape())
    }

    #[getter]
    fn generation(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .generation()
            .map(|generation| {
                let name = match generation {
                    BindingGeneration::RowPosition => "row_position",
                    BindingGeneration::ColumnNames => "column_names",
                    BindingGeneration::GridPosition => "grid_position",
                    BindingGeneration::WideExpansion => "wide_expansion",
                    _ => unreachable!("all current binding generation rules"),
                };
                enum_member(py, MODULE, "BindingGeneration", name)
            })
            .transpose()
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyDataSourceRef>()?;
    module.add_class::<PyBindingSelector>()?;
    module.add_class::<PyDataSourceInfo>()
}
