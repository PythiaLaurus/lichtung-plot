//! Python declarations and scoped access to native statistical groups.

use std::sync::Arc;

use lichtung_plot::{
    data::{AxisValues, DataRole, DataValueType, IntegerValues},
    stats::{Stat, StatField, StatFieldInfo, StatGroup, StatResultBuilder},
    BooleanValues,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyBytes, PyDict, PyInt, PyString, PyTuple},
};

use super::{PyStatFieldInfo, PyStatResult};
use crate::{
    callbacks::{self, CallbackRoots},
    input, native_error,
    operation::{self, PyCancelToken},
    values::{
        data::{
            self,
            access::{axis_object, PyGroupKey, PyLayer, PySourceMembers},
            PyBooleanValues, PyCategoryValues, PyIntegerValues, PyNumericValues, PyRawKeyValues,
        },
        distribution,
        units::extract_unit,
    },
};

#[pyclass(
    name = "StatField",
    module = "lichtung_plot.stats",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct PyStatField {
    pub(super) native: StatField,
}

#[pymethods]
impl PyStatField {
    #[staticmethod]
    #[pyo3(signature=(name, *,unit=None))]
    fn numeric(name: String, unit: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let mut native = StatField::numeric(name).map_err(native_error)?;
        if let Some(unit) = unit {
            native = native.unit(extract_unit(unit)?).map_err(native_error)?;
        }
        Ok(Self { native })
    }
    #[staticmethod]
    fn category(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::category(name).map_err(native_error)?,
        })
    }
    #[staticmethod]
    fn integer(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::integer(name).map_err(native_error)?,
        })
    }
    #[staticmethod]
    fn boolean(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::boolean(name).map_err(native_error)?,
        })
    }
    #[staticmethod]
    fn raw_keys(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::raw_keys(name).map_err(native_error)?,
        })
    }
    #[staticmethod]
    fn date(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::date(name).map_err(native_error)?,
        })
    }
    #[staticmethod]
    fn instant(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::instant(name).map_err(native_error)?,
        })
    }
    #[staticmethod]
    fn duration(name: String) -> PyResult<Self> {
        Ok(Self {
            native: StatField::duration(name).map_err(native_error)?,
        })
    }
    #[getter]
    fn name(&self) -> &str {
        self.native.name()
    }
}

#[pyclass(name = "Stat", module = "lichtung_plot.stats", weakref)]
pub(crate) struct PyStat {
    pub(crate) native: Stat,
    pub(crate) roots: CallbackRoots,
}

impl PyStat {
    fn bin_config(&self) -> PyResult<lichtung_plot::stats::BinStat> {
        self.native
            .as_bin()
            .ok_or_else(|| PyTypeError::new_err("requires a bin statistic"))
    }
    fn with_bin(&self, py: Python<'_>, spec: lichtung_plot::stats::BinStat) -> PyResult<Self> {
        let native = Stat::from(spec);
        let roots = callbacks::ElementCallbacks::index(py, &self.roots)?.stat(py, &native)?;
        Ok(Self { native, roots })
    }
    fn rank_config(&self) -> PyResult<lichtung_plot::stats::RankStat> {
        self.native
            .as_rank()
            .ok_or_else(|| PyTypeError::new_err("requires a rank statistic"))
    }
    fn density_config(&self) -> PyResult<lichtung_plot::stats::DensityStat> {
        self.native
            .as_density()
            .ok_or_else(|| PyTypeError::new_err("requires a density statistic"))
    }
    fn with_density(
        &self,
        py: Python<'_>,
        spec: lichtung_plot::stats::DensityStat,
        extra: &[Py<callbacks::CallbackHolder>],
    ) -> PyResult<Self> {
        let native = Stat::from(spec);
        let roots = callbacks::ElementCallbacks::index(py, self.roots.iter().chain(extra))?
            .stat(py, &native)?;
        Ok(Self { native, roots })
    }
    fn kernel_start(&self) -> PyResult<usize> {
        use lichtung_plot::stats::Bandwidth;
        Ok(usize::from(matches!(
            self.density_config()?.get_bandwidth(),
            Bandwidth::Function(_) | Bandwidth::FactorFunction(_)
        )))
    }
}

#[pymethods]
impl PyStat {
    #[staticmethod]
    #[pyo3(signature=(bins=None,*,width=None,edges=None,center=None,boundary=None))]
    fn bin(
        bins: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        edges: Option<&Bound<'_, PyAny>>,
        center: Option<&Bound<'_, PyAny>>,
        boundary: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (rule, roots) = crate::values::bins::Rules {
            width,
            edges,
            center,
            boundary,
            ..Default::default()
        }
        .with_bins(bins)?;
        Ok(Self {
            native: Stat::bin(rule).into(),
            roots,
        })
    }

    #[pyo3(signature=(bins=None,*,width=None,edges=None,center=None,boundary=None))]
    fn bins(
        &self,
        bins: Option<&Bound<'_, PyAny>>,
        width: Option<&Bound<'_, PyAny>>,
        edges: Option<&Bound<'_, PyAny>>,
        center: Option<&Bound<'_, PyAny>>,
        boundary: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let spec = self.bin_config()?;
        let (rule, roots) = crate::values::bins::Rules {
            width,
            edges,
            center,
            boundary,
            ..Default::default()
        }
        .with_bins(bins)?;
        Ok(Self {
            native: spec.bins(rule).into(),
            roots,
        })
    }

    fn get_bins(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        crate::values::bins::read(py, self.bin_config()?.get_bins(), &self.roots)
    }

    #[pyo3(signature=(scope=None,*,by=None))]
    fn bin_scope(
        &self,
        py: Python<'_>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        self.with_bin(
            py,
            self.bin_config()?
                .bin_scope(distribution::scope(scope, by)?),
        )
    }
    fn get_bin_scope(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        distribution::get_scope(py, self.bin_config()?.get_bin_scope())
    }
    #[pyo3(signature=(space,*,reference=None))]
    fn bin_space(
        &self,
        py: Python<'_>,
        space: &str,
        reference: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let reference = reference.map(input::numeric_argument).transpose()?;
        self.with_bin(
            py,
            self.bin_config()?
                .bin_space(crate::values::bins::space(space, reference)?),
        )
    }
    fn get_bin_space(&self) -> PyResult<(&'static str, Option<f64>)> {
        Ok(crate::values::bins::get_space(
            self.bin_config()?.get_bin_space(),
        ))
    }
    fn bin_measure(&self, py: Python<'_>, measure: &str) -> PyResult<Self> {
        self.with_bin(
            py,
            self.bin_config()?
                .bin_measure(crate::values::bins::measure(measure)?),
        )
    }
    fn get_bin_measure(&self) -> PyResult<&'static str> {
        Ok(crate::values::bins::get_measure(
            self.bin_config()?.get_bin_measure(),
        ))
    }
    fn bin_closure(&self, py: Python<'_>, closed: &str) -> PyResult<Self> {
        self.with_bin(
            py,
            self.bin_config()?
                .bin_closure(crate::values::bins::closure(closed)?),
        )
    }
    fn get_bin_closure(&self) -> PyResult<&'static str> {
        Ok(crate::values::bins::get_closure(
            self.bin_config()?.get_bin_closure(),
        ))
    }
    #[staticmethod]
    fn density(bandwidth: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (width, roots) = crate::values::bandwidth(bandwidth)?;
        Ok(Self {
            native: Stat::density(width).into(),
            roots,
        })
    }
    fn bandwidth(&self, bandwidth: &Bound<'_, PyAny>) -> PyResult<Self> {
        let spec = self.density_config()?;
        let (width, extra) = crate::values::bandwidth(bandwidth)?;
        self.with_density(bandwidth.py(), spec.bandwidth(width), &extra)
    }
    fn kernel(&self, kernel: &Bound<'_, PyAny>) -> PyResult<Self> {
        let spec = self.density_config()?;
        let (k, extra) = distribution::kernel(kernel)?;
        self.with_density(kernel.py(), spec.kernel(k), &extra)
    }
    fn adjust(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] factor: f64,
    ) -> PyResult<Self> {
        self.with_density(py, self.density_config()?.adjust(factor), &[])
    }
    fn support(&self, support: &Bound<'_, PyAny>) -> PyResult<Self> {
        let spec = self.density_config()?;
        let new = match distribution::support(support)? {
            Some((a, b)) => spec.support(a, b),
            None => spec.clear_support(),
        };
        self.with_density(support.py(), new, &[])
    }
    fn boundary(&self, py: Python<'_>, boundary: &str) -> PyResult<Self> {
        self.with_density(
            py,
            self.density_config()?
                .boundary(distribution::boundary(boundary)?),
            &[],
        )
    }
    fn support_norm(&self, py: Python<'_>, norm: &str) -> PyResult<Self> {
        self.with_density(
            py,
            self.density_config()?
                .support_norm(distribution::support_norm(norm)?),
            &[],
        )
    }
    fn cumulative(&self, enabled: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = enabled.py();
        if let Some(spec) = self.native.as_bin() {
            let name = if enabled.is_instance_of::<PyBool>() {
                if enabled.is_truthy()? {
                    "forward"
                } else {
                    "off"
                }
            } else {
                enabled.extract::<&str>()?
            };
            self.with_bin(py, spec.cumulative(crate::values::bins::cumulative(name)?))
        } else {
            self.with_density(
                py,
                self.density_config()?.cumulative(enabled.extract()?),
                &[],
            )
        }
    }
    fn grid(&self, points: &Bound<'_, PyAny>) -> PyResult<Self> {
        let spec = self.density_config()?;
        let new = if points.is_none() {
            spec.clear_grid()
        } else {
            spec.grid(distribution::grid(points)?)
                .map_err(native_error)?
        };
        self.with_density(points.py(), new, &[])
    }
    #[pyo3(signature=(scope=None,*,by=None))]
    fn grid_scope(
        &self,
        py: Python<'_>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        self.with_density(
            py,
            self.density_config()?
                .grid_scope(distribution::scope(scope, by)?),
            &[],
        )
    }
    #[pyo3(signature=(scope=None,*,by=None))]
    fn normalization(
        &self,
        py: Python<'_>,
        scope: Option<&str>,
        by: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let norm = distribution::normalization(scope, by)?;
        if let Some(spec) = self.native.as_bin() {
            self.with_bin(py, spec.normalization(norm))
        } else {
            self.with_density(py, self.density_config()?.normalization(norm), &[])
        }
    }
    fn get_bandwidth(&self, py: Python<'_>) -> PyResult<crate::values::PyBandwidth> {
        crate::values::PyBandwidth::from_native(
            py,
            self.density_config()?.get_bandwidth(),
            self.roots
                .get(..self.kernel_start()?)
                .ok_or_else(|| PyTypeError::new_err("cleared bandwidth"))?,
        )
    }
    fn get_kernel(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        crate::values::kernel_config(
            py,
            self.density_config()?.get_kernel(),
            self.roots
                .get(self.kernel_start()?..)
                .ok_or_else(|| PyTypeError::new_err("cleared density"))?,
        )
    }
    fn get_adjust(&self) -> PyResult<f64> {
        Ok(self.density_config()?.get_adjust())
    }
    fn get_support(&self) -> PyResult<Option<(f64, f64)>> {
        Ok(self.density_config()?.get_support())
    }
    fn get_boundary(&self) -> PyResult<&'static str> {
        distribution::get_boundary(self.density_config()?.get_boundary())
    }
    fn get_support_norm(&self) -> PyResult<&'static str> {
        distribution::get_support_norm(self.density_config()?.get_support_norm())
    }
    fn get_cumulative(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use pyo3::IntoPyObjectExt;
        if let Some(spec) = self.native.as_bin() {
            spec.get_cumulative().name().into_py_any(py)
        } else {
            self.density_config()?.get_cumulative().into_py_any(py)
        }
    }
    fn get_grid(&self) -> PyResult<Option<data::access::PyEvaluationGrid>> {
        Ok(self
            .density_config()?
            .get_grid()
            .cloned()
            .map(|native| data::access::PyEvaluationGrid { native }))
    }
    fn get_grid_scope(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        distribution::get_scope(py, self.density_config()?.get_grid_scope())
    }
    fn get_normalization(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if let Some(spec) = self.native.as_bin() {
            distribution::get_normalization(py, spec.get_normalization())
        } else {
            distribution::get_normalization(py, self.density_config()?.get_normalization())
        }
    }
    #[staticmethod]
    #[pyo3(signature=(statistic=None,*,interval=None,missing="error",output_unit=None))]
    fn summary(
        statistic: Option<&Bound<'_, PyAny>>,
        interval: Option<&Bound<'_, PyAny>>,
        missing: &str,
        output_unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        super::interval::summary(statistic, interval, missing, output_unit)
    }
    fn get_statistic(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_statistic()
            .map(|s| {
                crate::values::summary_value(
                    py,
                    s,
                    self.roots
                        .first_chunk::<1>()
                        .map_or(&[][..], |v| v.as_slice()),
                )
            })
            .transpose()
    }
    fn get_interval(&self, py: Python<'_>) -> PyResult<Option<super::interval::PyDisplayInterval>> {
        super::interval::interval_snapshot(py, self)
    }

    #[staticmethod]
    #[pyo3(signature=(at=None, *, count=None))]
    fn percentiles(
        at: Option<&Bound<'_, PyAny>>,
        count: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let native = match (at, count) {
            (Some(_), Some(_)) => {
                return Err(crate::data_error(
                    "percentiles accepts exactly one of at or count",
                ))
            }
            (None, None) => return Err(crate::data_error("percentiles requires at or count")),
            (Some(at), None) => {
                if at.is_instance_of::<PyString>() || at.is_instance_of::<PyBytes>() {
                    return Err(PyTypeError::new_err(
                        "percentiles at must be an iterable of numbers, not str or bytes",
                    ));
                }
                // Validate as the iterator advances. The core applies the same
                // capacity and duplicate checks as for a Rust declaration.
                let mut failure = None;
                let values = at.try_iter()?.map_while(|item| {
                    match item.and_then(|value| crate::input::numeric_argument(&value)) {
                        Ok(value) => Some(value),
                        Err(error) => {
                            failure = Some(error);
                            None
                        }
                    }
                });
                let result = Stat::percentiles(values);
                if let Some(error) = failure {
                    return Err(error);
                }
                result.map_err(native_error)?
            }
            (None, Some(count)) => {
                if count.is_instance_of::<PyBool>()
                    || crate::input::instance(count, "numpy", "bool_")?
                {
                    return Err(PyTypeError::new_err(
                        "Boolean values are not numeric arguments",
                    ));
                }
                let count: usize = count.extract().map_err(|_| {
                    crate::data_error("percentile count must be a nonnegative integer")
                })?;
                Stat::percentiles_count(count).map_err(native_error)?
            }
        };
        Ok(Self {
            native,
            roots: Vec::new(),
        })
    }

    fn get_at<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .get_at()
            .map(|at| PyTuple::new(py, at.iter().copied()))
            .transpose()
    }

    fn get_count(&self) -> Option<usize> {
        self.native.get_count()
    }

    #[staticmethod]
    #[pyo3(signature=(*,ties="min",descending=true,missing="error"))]
    fn rank(ties: &str, descending: bool, missing: &str) -> PyResult<Self> {
        use pyo3::exceptions::PyValueError;
        let ties = lichtung_plot::stats::RankTies::from_name(ties)
            .ok_or_else(|| PyValueError::new_err("ties must be min, dense, average or ordinal"))?;
        let rule = Stat::rank(ties).descending(descending);
        let rule = match missing {
            "error" => rule,
            "omit_null" => rule.omit_null(),
            _ => {
                return Err(PyValueError::new_err(
                    "missing must be 'error' or 'omit_null'",
                ))
            }
        };
        Ok(Self {
            native: rule.into(),
            roots: Vec::new(),
        })
    }
    fn get_ties(&self) -> PyResult<&'static str> {
        Ok(self.rank_config()?.get_ties().name())
    }
    fn get_descending(&self) -> PyResult<bool> {
        Ok(self.rank_config()?.get_descending())
    }
    fn get_omit_null(&self) -> PyResult<bool> {
        Ok(self.rank_config()?.get_omit_null())
    }

    #[staticmethod]
    #[pyo3(signature=(*,missing="error"))]
    fn count_points(missing: &str) -> PyResult<Self> {
        let native = match missing {
            "error" => Stat::count_points(),
            "omit_null" => Stat::count_points().omit_null().map_err(native_error)?,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "missing must be 'error' or 'omit_null'",
                ))
            }
        };
        Ok(Self {
            native,
            roots: Vec::new(),
        })
    }

    #[staticmethod]
    fn unique_rows() -> Self {
        Self {
            native: Stat::unique_rows(),
            roots: Vec::new(),
        }
    }

    #[staticmethod]
    fn function(
        outputs: Vec<PyRef<'_, PyStatField>>,
        function: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let fields = outputs.into_iter().map(|f| f.native.clone());
        let (native, roots) = callbacks::stat_function(fields, function)?;
        Ok(Self { native, roots })
    }
    fn outputs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native.outputs().iter().map(PyStatFieldInfo::declared),
        )
    }
    #[pyo3(signature=(layer, /, *, cancel=None))]
    fn compute<'py>(
        slf: &Bound<'py, Self>,
        py: Python<'py>,
        layer: &Bound<'py, PyLayer>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let (native, mut roots) = layer.try_borrow()?.snapshot_parts(py)?;
        let stat = {
            let this = slf.try_borrow()?;
            roots.extend(callbacks::clone_live_roots(py, &this.roots)?);
            this.native.clone()
        };
        let values =
            callbacks::with_operation(py, roots, None, operation::options(cancel), |options| {
                stat.compute_with_operation(&native, options)
            })?;
        PyTuple::new(py, values.into_iter().map(|native| PyStatResult { native }))
    }
    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = slf
            .try_borrow_mut()
            .ok()
            .map(|mut inner| std::mem::take(&mut inner.roots));
        drop(dropped);
    }
}

#[pyclass(name = "StatGroup", module = "lichtung_plot.stats", frozen)]
struct PyStatGroup {
    group: callbacks::ScopedView<StatGroup>,
}

pub(crate) fn call(
    callable: &Bound<'_, PyAny>,
    group: &StatGroup,
) -> PyResult<lichtung_plot::stats::StatResult> {
    let live = Arc::new(group.clone());
    let view = PyStatGroup {
        group: callbacks::ScopedView::new(&live, "statistical group")?,
    };
    let result = callable.call1((view,))?;
    Ok(result.cast::<PyStatResult>()?.get().native.clone())
}

#[pymethods]
impl PyStatGroup {
    #[getter]
    fn slots<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.group.live(py)?.slots().iter().copied())
    }
    #[getter]
    fn key(&self, py: Python<'_>) -> PyResult<Option<PyGroupKey>> {
        Ok(self
            .group
            .live(py)?
            .key()
            .cloned()
            .map(|native| PyGroupKey { native }))
    }
    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.group
            .live(py)?
            .source_rows()
            .map_err(native_error)?
            .map(|rows| PyTuple::new(py, rows.iter()))
            .transpose()
    }
    fn values(&self, role: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let role_name = data::enum_value(role, "lichtung_plot.data", "DataRole")?;
        let selected = DataRole::from_name(&role_name)
            .ok_or_else(|| PyTypeError::new_err("unsupported statistical role"))?;
        let py = role.py();
        let group = self.group.live(py)?;
        match group.axis(selected) {
            Ok(column) => axis_object(py, &column),
            Err(axis_error) => match group.integer(selected) {
                Ok(native) => Ok(Py::new(py, PyIntegerValues { native })?.into_any()),
                Err(_) => Err(native_error(axis_error)),
            },
        }
    }
    fn take(&self, indices: &Bound<'_, PyAny>) -> PyResult<PySourceMembers> {
        let group = self.group.live(indices.py())?;
        let slots = indices
            .try_iter()?
            .map(|index| input::numeric_argument::<usize>(&index?))
            .collect::<PyResult<Vec<_>>>()?;
        let native = group.take(slots).map_err(native_error)?;
        Ok(PySourceMembers { native })
    }
    #[pyo3(signature=(columns, /, *,members))]
    fn result(
        &self,
        columns: &Bound<'_, PyDict>,
        members: Vec<Option<PyRef<'_, PySourceMembers>>>,
    ) -> PyResult<PyStatResult> {
        let group = self.group.live(columns.py())?;
        let mut builder = group.result();
        // Converting a user scalar may run Python and mutate the input mapping.
        let entries = columns.iter().collect::<Vec<_>>();
        for (key, value) in entries {
            let field = &key.cast::<PyStatField>()?.get().native;
            let output = group
                .outputs()
                .iter()
                .find(|info| &info.field() == field)
                .ok_or_else(|| {
                    PyTypeError::new_err(format!("undeclared statistical field {}", field.name()))
                })?;
            builder = bind(builder, output, &value)?;
        }
        let native = builder
            .members(
                members
                    .into_iter()
                    .map(|item| item.map(|m| m.native.clone())),
            )
            .map_err(native_error)?;
        Ok(PyStatResult { native })
    }
}

fn bind<'a>(
    builder: StatResultBuilder<'a>,
    info: &StatFieldInfo<()>,
    values: &Bound<'_, PyAny>,
) -> PyResult<StatResultBuilder<'a>> {
    let field = info.field();
    let name = field.name();
    match info.value_type() {
        DataValueType::Numeric => {
            let column = if let Ok(col) = values.cast::<PyNumericValues>() {
                col.get().native.clone()
            } else {
                input::numeric(values, name)?
            };
            builder.numeric(field, column)
        }
        DataValueType::Category => {
            let column = if let Ok(col) = values.cast::<PyCategoryValues>() {
                col.get().native.clone()
            } else {
                input::category(values, name)?
            };
            builder.category(field, column)
        }
        DataValueType::Integer => {
            let column = if let Ok(col) = values.cast::<PyIntegerValues>() {
                col.get().native.clone()
            } else {
                let entries = input::entries(values, name)?
                    .iter()
                    .map(|entry| {
                        if entry.is_none() {
                            Ok(None)
                        } else if entry.is_instance_of::<PyInt>()
                            && !entry.is_instance_of::<PyBool>()
                        {
                            data::exact_integer(entry).map(Some)
                        } else {
                            Err(PyTypeError::new_err(
                                "integer output requires exact integers or None",
                            ))
                        }
                    })
                    .collect::<PyResult<Vec<_>>>()?;
                IntegerValues::nullable(name, entries).map_err(native_error)?
            };
            builder.integer(field, column)
        }
        DataValueType::Boolean => {
            let column = if let Ok(col) = values.cast::<PyBooleanValues>() {
                col.get().native.clone()
            } else {
                BooleanValues::nullable(name, values.extract::<Vec<Option<bool>>>()?)
            };
            builder.boolean(field, column)
        }
        DataValueType::Date | DataValueType::Instant | DataValueType::Duration => {
            match input::try_direct_temporal_axis(values, "statistical output")? {
                Some(AxisValues::Date(v)) => builder.date(field, v),
                Some(AxisValues::Instant(v)) => builder.instant(field, v),
                Some(AxisValues::Duration(v)) => builder.duration(field, v),
                _ => {
                    return Err(PyTypeError::new_err(format!(
                        "statistical field {name} requires temporal values"
                    )))
                }
            }
        }
        DataValueType::RawKeys => {
            builder.raw_keys(field, values.cast::<PyRawKeyValues>()?.get().native.clone())
        }
        _ => return Err(PyTypeError::new_err("unsupported statistical output type")),
    }
    .map_err(native_error)
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<super::interval::PyDisplayInterval>()?;
    module.add_class::<PyStatField>()?;
    module.add_class::<PyStatGroup>()?;
    module.add_class::<PyStat>()
}
