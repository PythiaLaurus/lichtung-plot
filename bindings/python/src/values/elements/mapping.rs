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
    after_scale, after_stat, AestheticProperty, Element, ElementMapping, MappingExpression,
    MappingInput, MappingOp, MappingTarget, MappingValue,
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

type StageBranches = (
    Option<PyMappingExpression>,
    Option<PyMappingExpression>,
    Option<PyMappingExpression>,
);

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
    fn plain_roots(native: MappingExpression, roots: CallbackRoots) -> Self {
        Self { native, roots }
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

fn property_object(py: Python<'_>, property: AestheticProperty) -> PyResult<Py<PyAny>> {
    data::enum_member(
        py,
        "lichtung_plot.elements",
        "AestheticProperty",
        property.as_str(),
    )
}

fn property_input(value: &Bound<'_, PyAny>) -> PyResult<AestheticProperty> {
    let name =
        crate::values::data::enum_value(value, "lichtung_plot.elements", "AestheticProperty")?;
    AestheticProperty::from_name(&name)
        .ok_or_else(|| PyTypeError::new_err(format!("unsupported AestheticProperty {name:?}")))
}

fn input_object(py: Python<'_>, input: &MappingInput) -> PyResult<Py<PyAny>> {
    match input {
        MappingInput::Bound(reference) => Ok(Py::new(
            py,
            crate::values::data::access::PyDataRoleRef {
                native: reference.clone(),
            },
        )?
        .into_any()),
        MappingInput::Role(role) => {
            data::enum_member(py, "lichtung_plot.data", "DataRole", role.as_str())
        }
        MappingInput::Named(name) => Ok(pyo3::types::PyString::new(py, name).into_any().unbind()),
        MappingInput::Selector(selector) => Ok(Py::new(
            py,
            crate::values::data::source::PyBindingSelector {
                native: selector.clone(),
            },
        )?
        .into_any()),
        _ => Err(PyTypeError::new_err("unsupported mapping input")),
    }
}

fn expression_input(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<(MappingExpression, CallbackRoots)> {
    if let Ok(expression) = value.extract::<PyRef<'_, PyMappingExpression>>() {
        let roots = callbacks::clone_live_roots(py, &expression.roots)?;
        return Ok((expression.native.clone(), roots));
    }
    if let Some(input) = crate::input::mapping_start(value)? {
        return Ok((MappingExpression::Input(input), Vec::new()));
    }
    if let Ok(name) = value.extract::<String>() {
        return Ok((
            MappingExpression::Input(MappingInput::Named(name)),
            Vec::new(),
        ));
    }
    if let Ok(reference) = value.extract::<PyRef<'_, crate::values::data::access::PyDataRoleRef>>()
    {
        return Ok((
            MappingExpression::Input(MappingInput::Bound(reference.native.clone())),
            Vec::new(),
        ));
    }
    if let Ok(name) = crate::values::data::enum_value(value, "lichtung_plot.data", "DataRole") {
        let role = lichtung_plot::data::DataRole::from_name(&name)
            .ok_or_else(|| PyTypeError::new_err(format!("unsupported DataRole {name:?}")))?;
        return Ok((
            MappingExpression::Input(MappingInput::Role(role)),
            Vec::new(),
        ));
    }
    if let Ok(selector) =
        value.extract::<PyRef<'_, crate::values::data::source::PyBindingSelector>>()
    {
        return Ok((
            MappingExpression::input(selector.native.clone()),
            Vec::new(),
        ));
    }
    if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::access::PyAxisValues>>() {
        return Ok((MappingExpression::input(&values.native), Vec::new()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyCategoryValues>>() {
        return Ok((MappingExpression::input(&values.native), Vec::new()));
    }
    if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyNumericValues>>() {
        return Ok((MappingExpression::input(&values.native), Vec::new()));
    }
    Err(PyTypeError::new_err(
        "mapping expression or stage start requires a typed mapping, role, column selector, or bound column",
    ))
}

fn expression_object(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
    label: &str,
) -> PyResult<(MappingExpression, CallbackRoots)> {
    let expression = value
        .extract::<PyRef<'_, PyMappingExpression>>()
        .map_err(|_| PyTypeError::new_err(format!("{label} must be a MappingExpression")))?;
    let roots = callbacks::clone_live_roots(py, &expression.roots)?;
    Ok((expression.native.clone(), roots))
}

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
        Ok(Self::plain_roots(native, roots))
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
        let roots = callbacks::clone_live_roots(py, &self.roots)?;
        Ok(Self::plain_roots(native, roots))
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
        let target = if let Ok(role) = data::access::role(output) {
            MappingTarget::Data(role)
        } else {
            MappingTarget::Property(property_input(output)?)
        };
        let mut children = Vec::new();
        let mut roots = Vec::new();
        for item in inputs.try_iter()?.take(4096) {
            let item = item?;
            let child = item.cast::<Self>()?.get();
            children.push(child.native.clone());
            roots.extend(callbacks::clone_live_roots(py, &child.roots)?);
        }
        let (native, mut owned) = callbacks::mapping_function(children, target, function)?;
        owned.extend(roots);
        Ok(Self::plain_roots(native, owned))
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
        let target = match output {
            MappingTarget::Data(role) => {
                data::enum_member(py, "lichtung_plot.data", "DataRole", role.as_str())?
            }
            MappingTarget::Property(property) => property_object(py, property)?,
            _ => return Err(PyTypeError::new_err("unsupported mapping target")),
        };
        Ok(Some((
            PyTuple::new(py, children)?.unbind(),
            target,
            callable,
        )))
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        data::enum_member(
            py,
            "lichtung_plot.elements",
            "MappingExpressionKind",
            self.native.kind().as_str(),
        )
    }

    fn get_input(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_input()
            .map(|input| input_object(py, input))
            .transpose()
    }

    fn get_stat(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_stat()
            .map(|field| field_object(py, field))
            .transpose()
    }

    fn get_property(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_property()
            .map(|property| property_object(py, property))
            .transpose()
    }

    fn get_with_alpha(&self, py: Python<'_>) -> PyResult<Option<(Self, f64)>> {
        self.native
            .get_with_alpha()
            .map(|(value, alpha)| Ok((self.child(py, value)?, alpha)))
            .transpose()
    }

    fn get_mix(&self, py: Python<'_>) -> PyResult<Option<(Self, Self, f64)>> {
        self.native
            .get_mix()
            .map(|(left, right, fraction)| {
                Ok((self.child(py, left)?, self.child(py, right)?, fraction))
            })
            .transpose()
    }

    fn get_stage(&self, py: Python<'_>) -> PyResult<Option<StageBranches>> {
        self.native
            .get_stage()
            .map(|(start, after_stat, after_scale)| {
                Ok((
                    start.map(|value| self.child(py, value)).transpose()?,
                    after_stat.map(|value| self.child(py, value)).transpose()?,
                    after_scale.map(|value| self.child(py, value)).transpose()?,
                ))
            })
            .transpose()
    }

    #[pyo3(signature=(alpha, /))]
    fn with_alpha(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] alpha: f64,
    ) -> PyResult<Self> {
        let native = self
            .native
            .clone()
            .with_alpha(alpha)
            .map_err(crate::native_error)?;
        let roots = callbacks::clone_live_roots(py, &self.roots)?;
        Ok(Self::plain_roots(native, roots))
    }

    #[pyo3(signature=(other, fraction, /))]
    fn mix(
        &self,
        py: Python<'_>,
        other: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] fraction: f64,
    ) -> PyResult<Self> {
        let (other_expr, other_roots) = expression_object(py, other, "mix operand")?;
        let native = self
            .native
            .clone()
            .mix(other_expr, fraction)
            .map_err(crate::native_error)?;
        let mut roots = callbacks::clone_live_roots(py, &self.roots)?;
        roots.extend(other_roots);
        Ok(Self::plain_roots(native, roots))
    }

    #[pyo3(signature=(branch, /))]
    fn after_stat(&self, py: Python<'_>, branch: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (branch_expr, branch_roots) = expression_object(py, branch, "after_stat branch")?;
        let native = self.native.clone().after_stat(branch_expr);
        let mut roots = callbacks::clone_live_roots(py, &self.roots)?;
        roots.extend(branch_roots);
        Ok(Self::plain_roots(native, roots))
    }

    #[pyo3(signature=(branch, /))]
    fn after_scale(&self, py: Python<'_>, branch: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (branch_expr, branch_roots) = expression_object(py, branch, "after_scale branch")?;
        let native = self.native.clone().after_scale(branch_expr);
        let mut roots = callbacks::clone_live_roots(py, &self.roots)?;
        roots.extend(branch_roots);
        Ok(Self::plain_roots(native, roots))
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
}

#[pyfunction(name="after_stat",signature=(field,/))]
fn select_field(field: &Bound<'_, PyAny>) -> PyResult<PyMappingExpression> {
    Ok(PyMappingExpression::plain(after_stat(field_input(field)?)))
}

#[pyfunction(name="after_scale",signature=(property,/))]
fn select_property(property: &Bound<'_, PyAny>) -> PyResult<PyMappingExpression> {
    Ok(PyMappingExpression::plain(after_scale(property_input(
        property,
    )?)))
}

#[pyfunction(name="stage",signature=(start=None, *, after_stat=None, after_scale=None))]
fn staged_expression(
    start: Option<&Bound<'_, PyAny>>,
    after_stat: Option<&Bound<'_, PyAny>>,
    after_scale: Option<&Bound<'_, PyAny>>,
) -> PyResult<PyMappingExpression> {
    let py = start
        .or(after_stat)
        .or(after_scale)
        .map_or_else(|| unreachable!("one branch present"), Bound::py);
    let mut roots = Vec::new();
    let start = match start {
        Some(value) => {
            let (value, branch_roots) = expression_input(py, value)?;
            roots.extend(branch_roots);
            Some(value)
        }
        None => None,
    };
    let after_stat = match after_stat {
        Some(branch) => {
            let (value, branch_roots) = expression_object(py, branch, "stage after_stat")?;
            roots.extend(branch_roots);
            Some(value)
        }
        None => None,
    };
    let after_scale = match after_scale {
        Some(branch) => {
            let (value, branch_roots) = expression_object(py, branch, "stage after_scale")?;
            roots.extend(branch_roots);
            Some(value)
        }
        None => None,
    };
    if start.is_none() && after_stat.is_none() && after_scale.is_none() {
        return Err(PyTypeError::new_err(
            "stage requires at least one of start, after_stat, or after_scale",
        ));
    }
    Ok(PyMappingExpression::plain_roots(
        MappingExpression::staged(start, after_stat, after_scale),
        roots,
    ))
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
        match self.native.target() {
            MappingTarget::Data(role) => {
                data::enum_member(py, "lichtung_plot.data", "DataRole", role.as_str())
            }
            MappingTarget::Property(property) => property_object(py, property),
            _ => Err(PyTypeError::new_err("unsupported mapping target")),
        }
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
    fn inherited(&self) -> bool {
        self.native.inherited()
    }

    #[getter]
    fn start(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .start()
            .map(|input| input_object(py, input))
            .transpose()
    }

    #[getter]
    fn stat_field(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .stat_field()
            .map(|field| field_object(py, field))
            .transpose()
    }

    #[getter]
    fn scale_property(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .scale_property()
            .map(|property| property_object(py, property))
            .transpose()
    }

    #[getter]
    fn scale_alpha(&self) -> Option<f64> {
        self.native.scale_alpha()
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

pub(super) fn template_crossbar(
    mut element: Element,
    values: [Option<&Bound<'_, PyAny>>; 6],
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
        element = match i {
            0 => element.x(expr),
            1 => element.lower(expr),
            2 => element.middle(expr),
            3 => element.upper(expr),
            4 => element.notch_lower(expr),
            5 => element.notch_upper(expr),
            _ => unreachable!("crossbar template"),
        };
    }
    Ok(Some(super::PyElement::from_parts(element, roots)))
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(select_field, module)?)?;
    module.add_function(wrap_pyfunction!(select_property, module)?)?;
    module.add_function(wrap_pyfunction!(staged_expression, module)?)?;
    module.add_class::<PyMappingExpression>()?;
    module.add_class::<PyElementMapping>()
}
