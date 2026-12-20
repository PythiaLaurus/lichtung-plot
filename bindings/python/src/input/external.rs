//! Typed vectors and original named fields from external producers.
use super::{
    array::{self, Scratch},
    arrow,
};
use pyo3::{exceptions::PyTypeError, prelude::*};

pub(super) const ASTROPY: &[&str] = &["6.1.7", "8.0.3"];

pub(super) fn version(module: &Bound<'_, PyModule>, supported: &[&str]) -> PyResult<()> {
    let version = module.getattr("__version__")?.extract::<String>()?;
    if !supported.contains(&version.as_str()) {
        return Err(PyTypeError::new_err(format!(
            "{} input requires version {}; found {version}",
            module.name()?,
            supported.join(" or ")
        )));
    }
    Ok(())
}

pub(super) fn vector(value: &Bound<'_, PyAny>) -> PyResult<Option<Scratch>> {
    if super::quantity::is_vector(value)? {
        super::quantity::vector(value).map(Some)
    } else if arrow::is_vector(value)? {
        arrow::vector(value).map(Some)
    } else {
        Ok(None)
    }
}

pub(super) fn is_table(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(arrow::is_table(value)? || super::instance(value, "astropy.table", "Table")?)
}

pub(super) struct Table<'py> {
    pub(super) object: Bound<'py, PyAny>,
    pub(super) names: Vec<String>,
    pub(super) rows: usize,
    astropy: bool,
}

impl<'py> Table<'py> {
    pub(super) fn new(object: &Bound<'py, PyAny>) -> PyResult<Self> {
        let astropy = super::instance(object, "astropy.table", "Table")?;
        if astropy {
            version(&PyModule::import(object.py(), "astropy")?, ASTROPY)?;
        }
        let names = object
            .getattr(if astropy { "colnames" } else { "column_names" })?
            .extract::<Vec<String>>()?;
        if names.iter().collect::<std::collections::HashSet<_>>().len() != names.len() {
            return Err(crate::data_error("ambiguous duplicate table field name"));
        }
        Ok(Self {
            object: object.clone(),
            names,
            rows: object.len()?,
            astropy,
        })
    }
    pub(super) fn verify(&self) -> PyResult<()> {
        if self.rows != self.object.len()?
            || self.names
                != self
                    .object
                    .getattr(if self.astropy {
                        "colnames"
                    } else {
                        "column_names"
                    })?
                    .extract::<Vec<String>>()?
        {
            return Err(crate::data_error("table schema changed during preparation"));
        }
        Ok(())
    }
    pub(super) fn dtype(&self, index: usize) -> PyResult<Bound<'py, PyAny>> {
        if self.astropy {
            return self.object.get_item(&self.names[index])?.getattr("dtype");
        }
        arrow::field(&self.object, index)?.getattr("type")
    }
    pub(super) fn numeric(&self, index: usize) -> PyResult<bool> {
        let dtype = self.dtype(index)?;
        let kind = if self.astropy {
            array::dtype(&dtype)?
        } else {
            arrow::dtype(&dtype)?
        };
        Ok(kind.is_some_and(array::Dtype::numeric))
    }
    pub(super) fn temporal(
        &self,
        index: usize,
    ) -> PyResult<Option<lichtung_plot::data::AxisValues>> {
        if self.astropy {
            return Ok(None);
        }
        arrow::temporal(&self.object, index, &self.names[index])
    }
    pub(super) fn column(&self, index: usize) -> PyResult<Scratch> {
        if self.astropy {
            let value = self.object.get_item(&self.names[index])?;
            if !super::quantity::is_vector(&value)? {
                return Err(PyTypeError::new_err(format!(
                    "unsupported Astropy mixin column {:?}",
                    self.names[index]
                )));
            }
            return super::quantity::vector(&value);
        }
        arrow::column(&self.object, index)
    }
}
