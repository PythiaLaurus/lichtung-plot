//! Original named fields for external table producers.
use super::{
    array::{self, Scratch},
    arrow,
};
use pyo3::{exceptions::PyTypeError, prelude::*};

pub(super) fn version(module: &Bound<'_, PyModule>, expected: &str) -> PyResult<()> {
    let version = module.getattr("__version__")?.extract::<String>()?;
    if version != expected {
        return Err(PyTypeError::new_err(format!(
            "{} input requires version {expected}; found {version}",
            module.name()?
        )));
    }
    Ok(())
}

pub(super) struct Table<'py> {
    pub(super) object: Bound<'py, PyAny>,
    pub(super) names: Vec<String>,
    pub(super) rows: usize,
}

impl<'py> Table<'py> {
    pub(super) fn new(object: &Bound<'py, PyAny>) -> PyResult<Self> {
        let names = object.getattr("column_names")?.extract::<Vec<String>>()?;
        if names.iter().collect::<std::collections::HashSet<_>>().len() != names.len() {
            return Err(crate::data_error("ambiguous duplicate table field name"));
        }
        Ok(Self {
            object: object.clone(),
            names,
            rows: object.len()?,
        })
    }
    pub(super) fn verify(&self) -> PyResult<()> {
        if self.rows != self.object.len()?
            || self.names
                != self
                    .object
                    .getattr("column_names")?
                    .extract::<Vec<String>>()?
        {
            return Err(crate::data_error("table schema changed during preparation"));
        }
        Ok(())
    }
    pub(super) fn dtype(&self, index: usize) -> PyResult<Bound<'py, PyAny>> {
        arrow::field(&self.object, index)?.getattr("type")
    }
    pub(super) fn numeric(&self, index: usize) -> PyResult<bool> {
        Ok(arrow::dtype(&self.dtype(index)?)?.is_some_and(array::Dtype::numeric))
    }
    pub(super) fn column(&self, index: usize) -> PyResult<Scratch> {
        arrow::column(&self.object, index)
    }
}
