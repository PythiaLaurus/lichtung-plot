//! Immutable typed expressions and their GC-visible callback holders.
use crate::{
    callbacks::{self, CallbackRoots, ElementCallbacks},
    values::{
        data, distribution,
        results::{field_input, field_object},
        units::PyQuantity,
    },
};
use lichtung_plot::data::RawKey;
use lichtung_plot::elements::{
    after_stat, Element, ElementMapping, MappingExpression, MappingOp, MappingValue,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyInt, PyTuple},
};

pub(crate) fn scalar(value: &Bound<'_, PyAny>) -> PyResult<MappingValue> {
    Ok(if let Ok(quantity) = value.cast::<PyQuantity>() {
        MappingValue::Quantity(quantity.get().0.clone())
    } else if !value.is_instance_of::<PyBool>()
        && (value.is_instance_of::<PyInt>()
            || crate::input::instance(value, "numpy", "integer")?
                && !crate::input::instance(value, "numpy", "timedelta64")?)
    {
        MappingValue::Integer(data::exact_integer(value)?)
    } else {
        MappingValue::Axis(data::capture_axis_value(value)?)
    })
}

pub(crate) fn returned(value: &Bound<'_, PyAny>) -> PyResult<MappingValue> {
    if let Ok(quantity) = value.cast::<PyQuantity>() {
        return Ok(MappingValue::Quantity(quantity.get().0.clone()));
    }
    Ok(match data::mapping_key(value)? {
        RawKey::Float(n) => n.into(),
        RawKey::Integer(n) => n.into(),
        RawKey::Boolean(b) => MappingValue::Boolean(b),
        RawKey::Instant(t) => t.into(),
        RawKey::Date(d) => d.into(),
        RawKey::Duration(d) => d.into(),
        key => MappingValue::Key(key),
    })
}

pub(crate) fn to_py(py: Python<'_>, value: &MappingValue) -> PyResult<Py<PyAny>> {
    match value {
        MappingValue::Quantity(q) => Ok(Py::new(py, PyQuantity(q.clone()))?.into_any()),
        MappingValue::Integer(n) => data::integer_object(py, n),
        MappingValue::Axis(v) => data::axis_value_object(py, v),
        MappingValue::Key(key) => data::key_object(py, key),
        MappingValue::Boolean(value) => Ok(PyBool::new(py, *value).to_owned().into_any().unbind()),
        _ => Err(PyTypeError::new_err("unsupported mapping operand")),
    }
}

#[pyclass(
    name = "MappingExpression",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
pub(super) struct PyMappingExpression {
    pub(super) native: MappingExpression,
    pub(super) roots: CallbackRoots,
}

impl PartialEq for PyMappingExpression {
    fn eq(&self, rhs: &Self) -> bool {
        self.native == rhs.native
    }
}
impl PyMappingExpression {
    fn plain(native: MappingExpression) -> Self {
        Self {
            native,
            roots: Vec::new(),
        }
    }
    fn child(&self, py: Python<'_>, native: &MappingExpression) -> PyResult<Self> {
        let roots = ElementCallbacks::index(py, &self.roots)?.mapping(py, native)?;
        Ok(Self {
            native: native.clone(),
            roots,
        })
    }
}
type ReadFunction = (Py<PyTuple>, Py<PyAny>, Py<PyAny>);

#[pymethods]
impl PyMappingExpression {
    #[staticmethod]
    fn literal(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self::plain(MappingExpression::literal(scalar(value)?)))
    }

    fn get_literal(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_literal()
            .map(|value| to_py(py, value))
            .transpose()
    }

    #[staticmethod]
    fn binary(py: Python<'_>, op: &str, left: &Self, right: &Self) -> PyResult<Self> {
        let op = MappingOp::from_name(op).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(
                "mapping operator must be add, subtract, multiply or divide",
            )
        })?;
        let native = MappingExpression::binary(op, left.native.clone(), right.native.clone())
            .map_err(crate::native_error)?;
        let mut roots = callbacks::clone_live_roots(py, &left.roots)?;
        roots.extend(callbacks::clone_live_roots(py, &right.roots)?);
        Ok(Self { native, roots })
    }

    fn get_binary(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Self, Self)>> {
        self.native
            .get_binary()
            .map(|(op, left, right)| {
                Ok((
                    data::enum_member(py, "lichtung_plot.elements", "MappingOp", op.as_str())?,
                    self.child(py, left)?,
                    self.child(py, right)?,
                ))
            })
            .transpose()
    }

    #[pyo3(signature=(scope=None,*,by=None))]
    fn normalize_max(
        &self,
        py: Python<'_>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let native = self
            .native
            .clone()
            .normalize_max(distribution::scope(scope, by)?)
            .map_err(crate::native_error)?;
        Ok(Self {
            native,
            roots: callbacks::clone_live_roots(py, &self.roots)?,
        })
    }

    fn get_normalize_max(&self, py: Python<'_>) -> PyResult<Option<(Self, Py<PyAny>)>> {
        self.native
            .get_normalize_max()
            .map(|(value, scope)| Ok((self.child(py, value)?, distribution::get_scope(py, scope)?)))
            .transpose()
    }

    #[staticmethod]
    fn function(
        inputs: &Bound<'_, PyAny>,
        output: &Bound<'_, PyAny>,
        function: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let py = inputs.py();
        let role = data::access::role(output)?;
        let mut children = Vec::new();
        let mut roots = Vec::new();
        for item in inputs.try_iter()?.take(4096) {
            let item = item?;
            let child = item.cast::<Self>()?.get();
            children.push(child.native.clone());
            roots.extend(callbacks::clone_live_roots(py, &child.roots)?);
        }
        let (native, mut owned) = callbacks::mapping_function(children, role, function)?;
        owned.extend(roots);
        Ok(Self {
            native,
            roots: owned,
        })
    }

    fn get_function(&self, py: Python<'_>) -> PyResult<Option<ReadFunction>> {
        let Some((inputs, output, handle)) = self.native.get_function() else {
            return Ok(None);
        };
        let index = ElementCallbacks::index(py, &self.roots)?;
        let callable = index.mapping_callable(py, handle)?;
        let children = inputs
            .iter()
            .map(|input| {
                let roots = index.mapping(py, input)?;
                Ok(Self {
                    native: input.clone(),
                    roots,
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        let target = data::enum_member(py, "lichtung_plot.data", "DataRole", output.as_str())?;
        Ok(Some((
            PyTuple::new(py, children)?.unbind(),
            target,
            callable,
        )))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 traversal requires an owned visitor"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let name = match &self.native {
            MappingExpression::Literal(_) => "literal",
            MappingExpression::Function { .. } => "function",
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
    Ok(PyMappingExpression::plain(after_stat(field_input(field)?)))
}

#[pyclass(name = "ElementMapping", module = "lichtung_plot.elements", frozen)]
pub(super) struct PyElementMapping {
    pub(super) native: ElementMapping,
    pub(super) roots: CallbackRoots,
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
    fn expression(&self, py: Python<'_>) -> PyResult<PyMappingExpression> {
        Ok(PyMappingExpression {
            native: self.native.expression().clone(),
            roots: callbacks::clone_live_roots(py, &self.roots)?,
        })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 traversal requires an owned visitor"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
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
pub(super) fn coordinate(
    value: &Bound<'_, PyAny>,
    roots: &mut CallbackRoots,
) -> PyResult<MappingExpression> {
    let expr = value
        .cast::<PyMappingExpression>()
        .map_err(|_| {
            PyTypeError::new_err("cannot combine inline coordinates with statistical mappings")
        })?
        .get();
    roots.extend(callbacks::clone_live_roots(value.py(), &expr.roots)?);
    Ok(expr.native.clone())
}

pub(super) fn template<const N: usize>(
    mut element: Element,
    values: [Option<&Bound<'_, PyAny>>; N],
) -> PyResult<Option<super::PyElement>> {
    if !values
        .iter()
        .flatten()
        .any(|v| v.is_instance_of::<PyMappingExpression>())
    {
        return Ok(None);
    }
    let mut roots = Vec::new();
    for (i, value) in values.into_iter().enumerate() {
        let Some(value) = value else { continue };
        let expr = coordinate(value, &mut roots)?;
        element = match (N, i) {
            (_, 0) => element.x(expr),
            (2, 1) => element.y(expr),
            (3, 1) => element.lower(expr),
            (3, 2) => element.upper(expr),
            _ => unreachable!("point, line or ribbon template"),
        };
    }
    Ok(Some(super::PyElement::from_parts(element, roots)))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(select_field, module)?)?;
    module.add_class::<PyMappingExpression>()?;
    module.add_class::<PyElementMapping>()
}
