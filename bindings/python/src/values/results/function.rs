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
    types::{PyBool, PyDict, PyInt, PyTuple},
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

#[pymethods]
impl PyStat {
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
        let column = self
            .group
            .live(role.py())?
            .axis(selected)
            .map_err(native_error)?;
        axis_object(role.py(), &column)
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
