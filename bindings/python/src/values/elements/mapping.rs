//! Typed post-statistic coordinate selection and discovery.
use crate::values::{
    data, distribution,
    results::{field_input, field_object},
    units::PyQuantity,
};
use lichtung_plot::elements::{
    after_stat, Element, ElementMapping, MappingExpression, MappingOp, MappingValue,
};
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
    #[staticmethod]
    fn literal(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        use pyo3::types::{PyBool, PyInt};
        let scalar = if let Ok(quantity) = value.cast::<PyQuantity>() {
            MappingValue::Quantity(quantity.get().0.clone())
        } else if !value.is_instance_of::<PyBool>()
            && (value.is_instance_of::<PyInt>()
                || crate::input::instance(value, "numpy", "integer")?
                    && !crate::input::instance(value, "numpy", "timedelta64")?)
        {
            MappingValue::Integer(data::exact_integer(value)?)
        } else {
            MappingValue::Axis(data::capture_axis_value(value)?)
        };
        Ok(Self {
            native: MappingExpression::literal(scalar),
        })
    }

    fn get_literal(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_literal()
            .map(|value| match value {
                MappingValue::Quantity(q) => Ok(Py::new(py, PyQuantity(q.clone()))?.into_any()),
                MappingValue::Integer(n) => data::integer_object(py, n),
                MappingValue::Axis(v) => data::axis_value_object(py, v),
                _ => Err(PyTypeError::new_err("unsupported mapping literal")),
            })
            .transpose()
    }

    #[staticmethod]
    fn binary(op: &str, left: &Self, right: &Self) -> PyResult<Self> {
        let op = MappingOp::from_name(op).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(
                "mapping operator must be add, subtract, multiply or divide",
            )
        })?;
        Ok(Self {
            native: MappingExpression::binary(op, left.native.clone(), right.native.clone())
                .map_err(crate::native_error)?,
        })
    }

    fn get_binary(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Self, Self)>> {
        self.native
            .get_binary()
            .map(|(op, left, right)| {
                Ok((
                    data::enum_member(py, "lichtung_plot.elements", "MappingOp", op.as_str())?,
                    Self {
                        native: left.clone(),
                    },
                    Self {
                        native: right.clone(),
                    },
                ))
            })
            .transpose()
    }

    #[pyo3(signature=(scope=None,*,by=None))]
    fn normalize_max(&self, scope: Option<&str>, by: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .clone()
                .normalize_max(distribution::scope(scope, by)?)
                .map_err(crate::native_error)?,
        })
    }

    fn get_normalize_max(&self, py: Python<'_>) -> PyResult<Option<(Self, Py<PyAny>)>> {
        self.native
            .get_normalize_max()
            .map(|(value, scope)| {
                Ok((
                    Self {
                        native: value.clone(),
                    },
                    distribution::get_scope(py, scope)?,
                ))
            })
            .transpose()
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let name = match &self.native {
            MappingExpression::Literal(_) => "literal",
            MappingExpression::Stat(_) => "stat",
            MappingExpression::Binary { .. } => "binary",
            MappingExpression::NormalizeMax { .. } => "normalize_max",
            _ => return Err(PyTypeError::new_err("unsupported mapping expression")),
        };
        data::enum_member(py, "lichtung_plot.elements", "MappingExpressionKind", name)
    }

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
