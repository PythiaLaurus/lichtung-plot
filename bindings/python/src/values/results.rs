//! Typed owning scientific results; all field values are the actual native payloads.

use lichtung_plot::{
    plots::HistogramResult,
    stats::{
        BinField, RenderWithResults, ScientificResult, ScientificResultEntry, StatField,
        StatFieldInfo, StatResult,
    },
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyTuple};

use super::{
    data::{
        access::{
            member_address, payload_object, PyDataDomainInfo, PyDataDomainRef, PyElementRef,
            PyGroupKey, PyPanelPath, PySourceMembers,
        },
        enum_member, enum_value, integer_object,
    },
    PyHistogramGeometry,
};
use crate::{native_error, output::PyOutput};

const STATS: &str = "lichtung_plot.stats";

macro_rules! record {
    ($class:ident, $name:literal, $module:literal, $native:ty) => {
        #[pyclass(name = $name, module = $module, frozen, skip_from_py_object)]
        #[derive(Clone)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

record!(
    PyRenderWithResults,
    "RenderWithResults",
    "lichtung_plot.stats",
    RenderWithResults
);
record!(
    PyScientificResultEntry,
    "ScientificResultEntry",
    "lichtung_plot.stats",
    ScientificResultEntry
);
record!(
    PyStatResult,
    "StatResult",
    "lichtung_plot.stats",
    StatResult
);
record!(
    PyStatFieldInfo,
    "StatFieldInfo",
    "lichtung_plot.stats",
    StatFieldInfo
);
record!(
    PyHistogramResult,
    "HistogramResult",
    "lichtung_plot.plots",
    HistogramResult
);

fn field_input(value: &Bound<'_, PyAny>) -> PyResult<StatField> {
    let name = enum_value(value, STATS, "BinField")?;
    BinField::from_name(&name)
        .map(Into::into)
        .ok_or_else(|| PyTypeError::new_err("unknown bin field"))
}

fn field_object(py: Python<'_>, field: StatField) -> PyResult<Py<PyAny>> {
    match field {
        StatField::Bin(field) => enum_member(py, STATS, "BinField", field.name()),
        _ => Err(PyTypeError::new_err("unsupported scientific field")),
    }
}

pub(crate) fn result_object(py: Python<'_>, value: &ScientificResult) -> PyResult<Py<PyAny>> {
    match value {
        ScientificResult::Histogram(native) => Ok(Py::new(
            py,
            PyHistogramResult {
                native: native.clone(),
            },
        )?
        .into_any()),
        _ => Err(PyTypeError::new_err("unsupported scientific result")),
    }
}

fn domains_object<'py>(
    py: Python<'py>,
    domains: &[lichtung_plot::data::DataDomainInfo],
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        domains
            .iter()
            .cloned()
            .map(|native| PyDataDomainInfo { native }),
    )
}

#[pymethods]
impl PyRenderWithResults {
    #[getter]
    fn output(&self) -> PyOutput {
        PyOutput::new(self.native.output().clone())
    }

    #[getter]
    fn results<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .results()
                .iter()
                .cloned()
                .map(|native| PyScientificResultEntry { native }),
        )
    }
}

#[pymethods]
impl PyScientificResultEntry {
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }

    #[getter]
    fn layers<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .layers()
                .iter()
                .cloned()
                .map(|native| PyElementRef { native }),
        )
    }

    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group()
            .cloned()
            .map(|native| PyGroupKey { native })
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        result_object(py, self.native.value())
    }
}

#[pymethods]
impl PyStatFieldInfo {
    #[getter]
    fn field(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        field_object(py, self.native.field())
    }

    #[getter]
    fn name(&self) -> &'static str {
        self.native.name()
    }

    #[getter]
    fn domain(&self) -> PyDataDomainRef {
        PyDataDomainRef {
            native: self.native.domain().clone(),
        }
    }

    #[getter]
    fn value_type(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.data",
            "DataValueType",
            self.native.value_type().as_str(),
        )
    }
}

#[pymethods]
impl PyStatResult {
    fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .fields()
                .iter()
                .cloned()
                .map(|native| PyStatFieldInfo { native }),
        )
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    fn values(&self, field: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        payload_object(
            field.py(),
            self.native
                .values(field_input(field)?)
                .map_err(native_error)?,
        )
    }

    fn members<'py>(&self, field: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyTuple>> {
        let members = self
            .native
            .get_members(field_input(field)?)
            .map_err(native_error)?;
        PyTuple::new(
            field.py(),
            members
                .iter()
                .cloned()
                .map(|relation| relation.map(|native| PySourceMembers { native })),
        )
    }
}

#[pymethods]
impl PyHistogramResult {
    #[getter]
    fn geometry(&self) -> PyHistogramGeometry {
        PyHistogramGeometry {
            native: self.native.geometry().clone(),
        }
    }

    #[getter]
    fn bins(&self) -> PyStatResult {
        PyStatResult {
            native: self.native.bins().clone(),
        }
    }

    #[getter]
    fn bin_stat(&self) -> &'static str {
        self.native.bin_stat().name()
    }

    #[getter]
    fn denominator(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .denominator()
            .map(|value| integer_object(py, value))
            .transpose()
    }

    #[getter]
    fn kde_bandwidth(&self) -> Option<f64> {
        self.native.kde_bandwidth()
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
        let address = member_address(at)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyRenderWithResults>()?;
    module.add_class::<PyScientificResultEntry>()?;
    module.add_class::<PyStatResult>()?;
    module.add_class::<PyStatFieldInfo>()?;
    module.add_class::<PyHistogramResult>()
}
