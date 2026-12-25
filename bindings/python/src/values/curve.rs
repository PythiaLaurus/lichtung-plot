//! Python wrappers for univariate/parametric curve functions, domains, sampling, and results (`§19`).

use lichtung_plot::stats::{
    CurveDomain, CurveSampling, Function, ParametricFunction, SampleResult, SampleSegment,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use super::data::access::{member_address, PyDataDomainRef, PySourceMembers};
use super::data::{PyBooleanValues, PyNumericValues};
use super::elements::PyGeometry2D;
use super::results::domains_object;
use super::units::{extract_unit, PyQuantity, PyUnit};
use super::{map_ordered_sequence, ordered_sequence};
use crate::callbacks::{self, CallbackRoots};
use crate::input::{bound_numeric, numeric_argument};
use crate::native_error;

#[pyclass(
    name = "Function",
    module = "lichtung_plot.stats",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyFunction {
    pub(crate) native: Function,
}

#[pymethods]
impl PyFunction {
    #[classmethod]
    fn polynomial(
        _cls: &Bound<'_, pyo3::types::PyType>,
        coefficients: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let coeffs = map_ordered_sequence(coefficients, |item| numeric_argument::<f64>(item))?;
        let native = Function::polynomial(coeffs).map_err(native_error)?;
        Ok(Self { native })
    }

    #[classmethod]
    fn constant(
        _cls: &Bound<'_, pyo3::types::PyType>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] value: f64,
    ) -> PyResult<Self> {
        let native = Function::constant(value).map_err(native_error)?;
        Ok(Self { native })
    }

    #[classmethod]
    fn bspline(
        _cls: &Bound<'_, pyo3::types::PyType>,
        knots: &Bound<'_, PyAny>,
        coefficients: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] degree: usize,
    ) -> PyResult<Self> {
        let knots = map_ordered_sequence(knots, |item| numeric_argument::<f64>(item))?;
        let coefficients =
            map_ordered_sequence(coefficients, |item| numeric_argument::<f64>(item))?;
        let native = Function::bspline(knots, coefficients, degree).map_err(native_error)?;
        Ok(Self { native })
    }

    #[classmethod]
    #[pyo3(signature = (*, amplitude=1.0, frequency=1.0, phase=0.0, offset=0.0))]
    fn sin(
        _cls: &Bound<'_, pyo3::types::PyType>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] amplitude: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] frequency: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] phase: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] offset: f64,
    ) -> PyResult<Self> {
        let native = Function::sine(amplitude, frequency, phase, offset).map_err(native_error)?;
        Ok(Self { native })
    }

    #[classmethod]
    #[pyo3(signature = (*, amplitude=1.0, frequency=1.0, phase=0.0, offset=0.0))]
    fn cos(
        _cls: &Bound<'_, pyo3::types::PyType>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] amplitude: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] frequency: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] phase: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] offset: f64,
    ) -> PyResult<Self> {
        let native = Function::cosine(amplitude, frequency, phase, offset).map_err(native_error)?;
        Ok(Self { native })
    }

    #[classmethod]
    fn parametric(
        _cls: &Bound<'_, pyo3::types::PyType>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
    ) -> PyResult<PyParametricFunction> {
        let (x_fn, mut roots) = extract_scalar_function(x)?;
        let (y_fn, y_roots) = extract_scalar_function(y)?;
        roots.extend(y_roots);
        Ok(PyParametricFunction {
            native: ParametricFunction::components(x_fn, y_fn),
            roots,
        })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        self.native.kind()
    }

    #[getter]
    fn is_portable(&self) -> bool {
        self.native.is_portable()
    }

    #[getter]
    fn coefficients<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .coefficients()
            .map(|c| PyTuple::new(py, c))
            .transpose()
    }

    #[getter]
    fn knots<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native.knots().map(|k| PyTuple::new(py, k)).transpose()
    }

    #[getter]
    fn degree(&self) -> Option<usize> {
        self.native.degree()
    }

    #[getter]
    fn amplitude(&self) -> Option<f64> {
        self.native.trig_parameters().map(|p| p.amplitude)
    }

    #[getter]
    fn frequency(&self) -> Option<f64> {
        self.native.trig_parameters().map(|p| p.frequency)
    }

    #[getter]
    fn phase(&self) -> Option<f64> {
        self.native.trig_parameters().map(|p| p.phase)
    }

    #[getter]
    fn offset(&self) -> Option<f64> {
        self.native.trig_parameters().map(|p| p.offset)
    }

    fn __call__(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] x: f64,
    ) -> PyResult<Option<f64>> {
        self.native.eval(x).map_err(native_error)
    }

    fn __repr__(&self) -> String {
        format!("Function(kind={:?})", self.native.kind())
    }
}

#[pyclass(
    name = "ParametricFunction",
    module = "lichtung_plot.stats",
    weakref,
    skip_from_py_object
)]
pub(crate) struct PyParametricFunction {
    pub(crate) native: ParametricFunction,
    pub(crate) roots: CallbackRoots,
}

#[pymethods]
impl PyParametricFunction {
    #[classmethod]
    fn components(
        _cls: &Bound<'_, pyo3::types::PyType>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let (x_fn, mut roots) = extract_scalar_function(x)?;
        let (y_fn, y_roots) = extract_scalar_function(y)?;
        roots.extend(y_roots);
        Ok(Self {
            native: ParametricFunction::components(x_fn, y_fn),
            roots,
        })
    }

    #[getter]
    fn is_portable(&self) -> bool {
        self.native.is_portable()
    }

    #[getter]
    fn x(&self) -> Option<PyFunction> {
        self.native
            .x_component()
            .filter(|f| f.is_portable())
            .cloned()
            .map(|native| PyFunction { native })
    }

    #[getter]
    fn y(&self) -> Option<PyFunction> {
        self.native
            .y_component()
            .filter(|f| f.is_portable())
            .cloned()
            .map(|native| PyFunction { native })
    }

    fn __call__(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] t: f64,
    ) -> PyResult<Option<(f64, f64)>> {
        if self.roots.is_empty() {
            return Ok(self
                .native
                .eval(t)
                .map_err(native_error)?
                .map(|[x, y]| (x, y)));
        }
        let pins = callbacks::clone_live_roots(py, &self.roots)?;
        let native = self.native.clone();
        let value = callbacks::with_operation(
            py,
            pins,
            None,
            lichtung_plot::operation::OperationOptions::default(),
            move |_| native.eval(t),
        )?;
        Ok(value.map(|[x, y]| (x, y)))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(&mut self) {
        let retired = std::mem::take(&mut self.roots);
        drop(retired);
    }

    fn __repr__(&self) -> String {
        format!(
            "ParametricFunction(is_portable={})",
            self.native.is_portable()
        )
    }
}

#[pyclass(
    name = "CurveDomain",
    module = "lichtung_plot.stats",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyCurveDomain {
    pub(crate) native: CurveDomain,
}

#[pymethods]
impl PyCurveDomain {
    #[classmethod]
    #[pyo3(signature = (start, end, *, periodic=false, unit=None))]
    fn interval(
        _cls: &Bound<'_, pyo3::types::PyType>,
        start: &Bound<'_, PyAny>,
        end: &Bound<'_, PyAny>,
        periodic: bool,
        unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let domain = build_interval_domain(start, end, periodic, unit)?;
        Ok(Self { native: domain })
    }

    #[classmethod]
    #[pyo3(signature = (values, *, data=None, periodic=false))]
    fn nodes(
        _cls: &Bound<'_, pyo3::types::PyType>,
        values: &Bound<'_, PyAny>,
        data: Option<&Bound<'_, PyAny>>,
        periodic: bool,
    ) -> PyResult<Self> {
        let nv = bound_numeric(data, values, "nodes", "nodes")?;
        Ok(Self {
            native: CurveDomain::nodes(nv).periodic(periodic),
        })
    }

    #[classmethod]
    fn host_axis(_cls: &Bound<'_, pyo3::types::PyType>) -> Self {
        Self {
            native: CurveDomain::host_axis(),
        }
    }

    fn with_unit(&self, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let parsed = extract_unit(unit)?;
        let native = self
            .native
            .clone()
            .with_unit(parsed)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    fn with_periodic(&self, periodic: bool) -> Self {
        Self {
            native: self.native.clone().periodic(periodic),
        }
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match &self.native {
            CurveDomain::Interval { .. } => "interval",
            CurveDomain::Nodes { .. } => "nodes",
            CurveDomain::HostAxis => "host_axis",
        }
    }

    #[getter]
    fn start(&self) -> Option<f64> {
        self.native.interval_bounds().map(|(s, _)| s)
    }

    #[getter]
    fn end(&self) -> Option<f64> {
        self.native.interval_bounds().map(|(_, e)| e)
    }

    #[getter]
    fn periodic(&self) -> bool {
        self.native.is_periodic()
    }

    #[getter]
    fn unit(&self) -> Option<PyUnit> {
        self.native.get_unit().cloned().map(PyUnit)
    }

    #[getter]
    fn values(&self) -> Option<PyNumericValues> {
        self.native
            .get_nodes()
            .cloned()
            .map(|native| PyNumericValues { native })
    }

    fn __repr__(&self) -> String {
        match &self.native {
            CurveDomain::Interval {
                start,
                end,
                periodic,
                ..
            } => format!("CurveDomain.interval({start}, {end}, periodic={periodic})"),
            CurveDomain::Nodes { values, periodic } => {
                format!(
                    "CurveDomain.nodes(len={}, periodic={periodic})",
                    values.len()
                )
            }
            CurveDomain::HostAxis => "CurveDomain.host_axis()".to_owned(),
        }
    }
}

fn extract_scalar_or_pair(value: &Bound<'_, PyAny>, role: &str) -> PyResult<[f64; 2]> {
    if let Ok(v) = numeric_argument::<f64>(value) {
        return Ok([v, v]);
    }
    let seq = ordered_sequence(value)?;
    if seq.len()? != 2 {
        return Err(PyValueError::new_err(format!(
            "{role} must be a float or a 2-element (x, y) sequence"
        )));
    }
    let a = numeric_argument::<f64>(&seq.get_item(0)?)?;
    let b = numeric_argument::<f64>(&seq.get_item(1)?)?;
    Ok([a, b])
}

#[pyclass(
    name = "CurveSampling",
    module = "lichtung_plot.stats",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyCurveSampling {
    pub(crate) native: CurveSampling,
}

#[pymethods]
impl PyCurveSampling {
    #[classmethod]
    #[pyo3(signature = (samples, *, max_evals=None))]
    fn fixed(
        _cls: &Bound<'_, pyo3::types::PyType>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] samples: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] max_evals: Option<usize>,
    ) -> PyResult<Self> {
        let mut sampling = CurveSampling::fixed(samples).map_err(native_error)?;
        if let Some(limit) = max_evals {
            sampling = sampling.max_evals(limit);
        }
        Ok(Self { native: sampling })
    }

    #[classmethod]
    #[pyo3(signature = (*, atol=None, rtol=1e-4, initial_segments=16, max_depth=12, max_evals=4096, second_derivative_bound=None))]
    fn adaptive(
        _cls: &Bound<'_, pyo3::types::PyType>,
        atol: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] rtol: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] initial_segments: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] max_depth: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] max_evals: usize,
        second_derivative_bound: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let atol_pair = match atol {
            Some(v) => extract_scalar_or_pair(v, "atol")?,
            None => [1e-4, 1e-4],
        };
        let mut sampling = CurveSampling::adaptive(atol_pair[0], rtol)
            .map_err(native_error)?
            .atol_components(atol_pair[0], atol_pair[1])
            .map_err(native_error)?
            .initial_segments(initial_segments)
            .map_err(native_error)?
            .max_depth(max_depth)
            .map_err(native_error)?
            .max_evals(max_evals);
        if let Some(bound) = second_derivative_bound {
            let [mx, my] = extract_scalar_or_pair(bound, "second_derivative_bound")?;
            sampling = sampling
                .second_derivative_bounds(mx, my)
                .map_err(native_error)?;
        }
        Ok(Self { native: sampling })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        if self.native.get_samples().is_some() {
            "fixed"
        } else {
            "adaptive"
        }
    }

    #[getter]
    fn samples(&self) -> Option<usize> {
        self.native.get_samples()
    }

    #[getter]
    fn atol(&self) -> Option<(f64, f64)> {
        self.native.get_atol().map(|[a, b]| (a, b))
    }

    #[getter]
    fn rtol(&self) -> Option<f64> {
        self.native.get_rtol()
    }

    #[getter]
    fn initial_segments(&self) -> Option<usize> {
        self.native.get_initial_segments()
    }

    #[getter]
    fn max_depth(&self) -> Option<usize> {
        self.native.get_max_depth()
    }

    #[getter]
    fn max_evals(&self) -> Option<usize> {
        self.native.get_max_evals()
    }

    #[getter]
    fn second_derivative_bound(&self) -> Option<(f64, f64)> {
        self.native
            .get_second_derivative_bound()
            .map(|[a, b]| (a, b))
    }

    fn __repr__(&self) -> String {
        if let Some(n) = self.native.get_samples() {
            format!("CurveSampling.fixed({n})")
        } else {
            format!(
                "CurveSampling.adaptive(atol={:?}, rtol={:?}, initial_segments={:?}, max_depth={:?}, max_evals={:?})",
                self.native.get_atol(),
                self.native.get_rtol(),
                self.native.get_initial_segments(),
                self.native.get_max_depth(),
                self.native.get_max_evals(),
            )
        }
    }
}

#[pyclass(
    name = "SampleSegment",
    module = "lichtung_plot.stats",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PySampleSegment {
    pub(crate) native: SampleSegment,
}

#[pymethods]
impl PySampleSegment {
    #[getter]
    fn start(&self) -> usize {
        self.native.start()
    }

    #[getter]
    fn end(&self) -> usize {
        self.native.end()
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    fn __repr__(&self) -> String {
        format!(
            "SampleSegment(start={}, len={})",
            self.native.start(),
            self.native.len()
        )
    }
}

#[pyclass(
    name = "SampleResult",
    module = "lichtung_plot.stats",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PySampleResult {
    pub(crate) native: SampleResult,
}

#[pymethods]
impl PySampleResult {
    #[getter]
    fn parameters(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.parameters().clone(),
        }
    }

    #[getter]
    fn x(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.x().clone(),
        }
    }

    #[getter]
    fn y(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.y().clone(),
        }
    }

    #[getter]
    fn defined(&self) -> PyBooleanValues {
        PyBooleanValues {
            native: self.native.defined().clone(),
        }
    }

    #[getter]
    fn geometry(&self) -> PyGeometry2D {
        PyGeometry2D {
            native: self.native.geometry().clone(),
        }
    }

    #[getter]
    fn segments<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .segments()
                .iter()
                .copied()
                .map(|native| PySampleSegment { native }),
        )
    }

    #[getter]
    fn periodic(&self) -> bool {
        self.native.periodic()
    }

    #[getter]
    fn closed(&self) -> bool {
        self.native.closed()
    }

    #[getter]
    fn evaluations(&self) -> usize {
        self.native.evaluations()
    }

    #[getter]
    fn max_depth_reached(&self) -> usize {
        self.native.max_depth_reached()
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }

    fn __len__(&self) -> usize {
        self.native.parameters().len()
    }

    fn __repr__(&self) -> String {
        format!(
            "SampleResult(len={}, segments={}, evaluations={}, periodic={}, closed={})",
            self.native.parameters().len(),
            self.native.segments().len(),
            self.native.evaluations(),
            self.native.periodic(),
            self.native.closed(),
        )
    }
}

pub(crate) fn extract_scalar_function(
    value: &Bound<'_, PyAny>,
) -> PyResult<(Function, CallbackRoots)> {
    if let Ok(func) = value.extract::<PyRef<'_, PyFunction>>() {
        return Ok((func.native.clone(), Vec::new()));
    }
    callbacks::curve::scalar_function(value)
}

pub(crate) fn extract_parametric_function(
    value: &Bound<'_, PyAny>,
) -> PyResult<(ParametricFunction, CallbackRoots)> {
    if let Ok(func) = value.extract::<PyRef<'_, PyParametricFunction>>() {
        let roots = callbacks::clone_live_roots(value.py(), &func.roots)?;
        return Ok((func.native.clone(), roots));
    }
    if !value.is_callable() {
        if let Ok(seq) = ordered_sequence(value) {
            if seq.len()? == 2 {
                let (x_fn, mut roots) = extract_scalar_function(&seq.get_item(0)?)?;
                let (y_fn, y_roots) = extract_scalar_function(&seq.get_item(1)?)?;
                roots.extend(y_roots);
                return Ok((ParametricFunction::components(x_fn, y_fn), roots));
            }
        }
    }
    callbacks::curve::parametric_function(value)
}

fn build_interval_domain(
    start: &Bound<'_, PyAny>,
    end: &Bound<'_, PyAny>,
    periodic: bool,
    unit: Option<&Bound<'_, PyAny>>,
) -> PyResult<CurveDomain> {
    let start_q = start.extract::<PyRef<'_, PyQuantity>>().ok();
    let end_q = end.extract::<PyRef<'_, PyQuantity>>().ok();
    let mut domain = match (start_q, end_q) {
        (Some(s), Some(e)) => {
            if unit.is_some() {
                return Err(PyValueError::new_err(
                    "unit cannot be passed separately when start and end are Quantity values",
                ));
            }
            CurveDomain::quantities(&s.0, &e.0).map_err(native_error)?
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(PyTypeError::new_err(
                "domain endpoints must either both be Quantity values or both be numbers",
            ));
        }
        (None, None) => {
            let s = numeric_argument::<f64>(start)?;
            let e = numeric_argument::<f64>(end)?;
            let mut d = CurveDomain::interval(s, e).map_err(native_error)?;
            if let Some(u) = unit {
                d = d.with_unit(extract_unit(u)?).map_err(native_error)?;
            }
            d
        }
    };
    if periodic {
        domain = domain.periodic(true);
    }
    Ok(domain)
}

pub(crate) fn extract_line_domain(
    data: Option<&Bound<'_, PyAny>>,
    domain: Option<&Bound<'_, PyAny>>,
    nodes: Option<&Bound<'_, PyAny>>,
) -> PyResult<CurveDomain> {
    if domain.is_some() && nodes.is_some() {
        return Err(PyValueError::new_err(
            "line function: domain and nodes are mutually exclusive",
        ));
    }
    if let Some(nodes_arg) = nodes {
        let nv = bound_numeric(data, nodes_arg, "nodes", "nodes")?;
        return Ok(CurveDomain::nodes(nv));
    }
    if data.is_some() {
        return Err(PyValueError::new_err(
            "line function: data is only used with nodes=",
        ));
    }
    let Some(domain_arg) = domain else {
        return Err(PyValueError::new_err(
            "line function: specify either domain= or nodes=",
        ));
    };
    if let Ok(d) = domain_arg.extract::<PyRef<'_, PyCurveDomain>>() {
        return Ok(d.native.clone());
    }
    if let Ok(s) = domain_arg.cast::<PyString>() {
        if s.to_str()? == "host_axis" {
            return Ok(CurveDomain::host_axis());
        }
        return Err(PyValueError::new_err(format!(
            "line function: unsupported domain string {:?}; expected \"host_axis\"",
            s.to_str()?
        )));
    }
    let seq = ordered_sequence(domain_arg)?;
    if seq.len()? != 2 {
        return Err(PyValueError::new_err(
            "line function: domain must be a 2-element (start, end) pair, CurveDomain, or \"host_axis\"",
        ));
    }
    build_interval_domain(&seq.get_item(0)?, &seq.get_item(1)?, false, None)
}

pub(crate) fn extract_parametric_domain(
    data: Option<&Bound<'_, PyAny>>,
    parameter: Option<&Bound<'_, PyAny>>,
    nodes: Option<&Bound<'_, PyAny>>,
    periodic: bool,
    parameter_unit: Option<&Bound<'_, PyAny>>,
) -> PyResult<CurveDomain> {
    if parameter.is_some() && nodes.is_some() {
        return Err(PyValueError::new_err(
            "line_path function: parameter and nodes are mutually exclusive",
        ));
    }
    let mut domain = if let Some(nodes_arg) = nodes {
        let nv = bound_numeric(data, nodes_arg, "nodes", "nodes")?;
        CurveDomain::nodes(nv)
    } else {
        if data.is_some() {
            return Err(PyValueError::new_err(
                "line_path function: data is only used with nodes=",
            ));
        }
        let Some(param_arg) = parameter else {
            return Err(PyValueError::new_err(
                "line_path function: specify either parameter= or nodes=",
            ));
        };
        if let Ok(d) = param_arg.extract::<PyRef<'_, PyCurveDomain>>() {
            d.native.clone()
        } else {
            let seq = ordered_sequence(param_arg)?;
            if seq.len()? != 2 {
                return Err(PyValueError::new_err(
                    "line_path function: parameter must be a 2-element (start, end) pair or CurveDomain",
                ));
            }
            build_interval_domain(&seq.get_item(0)?, &seq.get_item(1)?, false, None)?
        }
    };
    if periodic {
        domain = domain.periodic(true);
    }
    if let Some(u) = parameter_unit {
        domain = domain.with_unit(extract_unit(u)?).map_err(native_error)?;
    }
    Ok(domain)
}

pub(crate) fn extract_sampling(
    samples: Option<&Bound<'_, PyAny>>,
    sampling: Option<&Bound<'_, PyAny>>,
    has_nodes: bool,
) -> PyResult<Option<CurveSampling>> {
    if samples.is_some() && sampling.is_some() {
        return Err(PyValueError::new_err(
            "samples and sampling are mutually exclusive",
        ));
    }
    if let Some(n_arg) = samples {
        if has_nodes {
            return Err(PyValueError::new_err(
                "samples cannot be combined with explicit nodes",
            ));
        }
        let n = numeric_argument::<usize>(n_arg)?;
        return Ok(Some(CurveSampling::fixed(n).map_err(native_error)?));
    }
    if let Some(s_arg) = sampling {
        let s = s_arg.extract::<PyRef<'_, PyCurveSampling>>()?;
        return Ok(Some(s.native.clone()));
    }
    Ok(None)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyFunction>()?;
    m.add_class::<PyParametricFunction>()?;
    m.add_class::<PyCurveDomain>()?;
    m.add_class::<PyCurveSampling>()?;
    m.add_class::<PySampleSegment>()?;
    m.add_class::<PySampleResult>()?;
    Ok(())
}
