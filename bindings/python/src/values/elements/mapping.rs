//! Typed post-statistic coordinate selection and discovery.
use crate::values::{
    data,
    results::{field_input, field_object},
};
use lichtung_plot::elements::{after_stat, Element, ElementMapping, MappingExpression};
use pyo3::{exceptions::PyTypeError, prelude::*};

#[pyclass(
    name = "MappingExpression",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(super) struct PyMappingExpression {
    pub(super) native: MappingExpression,
}

#[pymethods]
impl PyMappingExpression {
    fn get_stat(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match &self.native {
            MappingExpression::Stat(field) => field_object(py, field).map(Some),
            _ => Ok(None),
        }
    }
}

#[pyfunction(name="after_stat",signature=(field,/))]
fn select_field(field: &Bound<'_, PyAny>) -> PyResult<PyMappingExpression> {
    Ok(PyMappingExpression {
        native: after_stat(field_input(field)?),
    })
}

#[pyclass(name = "ElementMapping", module = "lichtung_plot.elements", frozen)]
pub(super) struct PyElementMapping {
    pub(super) native: ElementMapping,
}

#[pymethods]
impl PyElementMapping {
    #[getter]
    fn target(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        data::enum_member(
            py,
            "lichtung_plot.data",
            "DataRole",
            self.native.target().as_str(),
        )
    }
    #[getter]
    fn expression(&self) -> PyMappingExpression {
        PyMappingExpression {
            native: self.native.expression().clone(),
        }
    }
    #[getter]
    fn size_scale(&self) -> Option<crate::values::numeric::coords::PySizeScale> {
        self.native
            .size_scale()
            .map(|scale| crate::values::numeric::coords::PySizeScale {
                native: scale.clone(),
            })
    }

    #[getter]
    fn stat_field(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .stat_field()
            .map(|field| field_object(py, field))
            .transpose()
    }
}

/// Inline coordinates and statistical columns cannot share a single template.
pub(super) fn template<const N: usize>(
    mut element: Element,
    values: [Option<&Bound<'_, PyAny>>; N],
) -> PyResult<Option<Element>> {
    if !values
        .iter()
        .flatten()
        .any(|v| v.is_instance_of::<PyMappingExpression>())
    {
        return Ok(None);
    }
    for (i, value) in values.into_iter().enumerate() {
        let Some(value) = value else { continue };
        let expr = value
            .cast::<PyMappingExpression>()
            .map_err(|_| {
                PyTypeError::new_err("cannot combine inline coordinates with statistical mappings")
            })?
            .get()
            .native
            .clone();
        element = match (N, i) {
            (_, 0) => element.x(expr),
            (2, 1) => element.y(expr),
            (3, 1) => element.lower(expr),
            (3, 2) => element.upper(expr),
            _ => unreachable!("point, line or ribbon template"),
        };
    }
    Ok(Some(element))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(select_field, module)?)?;
    module.add_class::<PyMappingExpression>()?;
    module.add_class::<PyElementMapping>()
}
