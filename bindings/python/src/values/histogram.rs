//! Owned readback of supplied histogram components.

use super::data::{
    access::{member_address, PyDataDomainRef, PySourceMembers},
    key_values_object, PyNumericValues,
};
use super::results::{domains_object, PyDensityProfiles};
use lichtung_plot::plots::{
    HistogramBinsData, HistogramGeometry, HistogramKde, HistogramRugData, RaincloudGeometry,
};
use pyo3::prelude::*;
use pyo3::types::PyTuple;

#[pyclass(
    name = "HistogramBinsData",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyHistogramBinsData {
    native: HistogramBinsData,
}

#[pymethods]
impl PyHistogramBinsData {
    #[getter]
    fn bin_lower(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bin_lower().clone(),
        }
    }

    #[getter]
    fn bin_upper(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bin_upper().clone(),
        }
    }

    #[getter]
    fn bin_height(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bin_height().clone(),
        }
    }

    #[getter]
    fn decade_widths(&self) -> Option<PyNumericValues> {
        self.native.decade_widths().map(|native| PyNumericValues {
            native: native.clone(),
        })
    }
    #[getter]
    fn bin_stat(&self) -> &'static str {
        self.native.bin_stat().name()
    }
}

#[pyclass(
    name = "HistogramKde",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyHistogramKde {
    pub(crate) native: HistogramKde,
}

#[pymethods]
impl PyHistogramKde {
    fn get_precomputed(&self) -> Option<(PyNumericValues, PyNumericValues)> {
        self.native.get_precomputed().map(|(x, y)| {
            (
                PyNumericValues { native: x.clone() },
                PyNumericValues { native: y.clone() },
            )
        })
    }
}

#[pyclass(
    name = "HistogramRugData",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyHistogramRugData {
    native: HistogramRugData,
}

#[pymethods]
impl PyHistogramRugData {
    #[getter]
    fn rug_x(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rug_x().clone(),
        }
    }

    #[getter]
    fn rug_baseline(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rug_baseline().clone(),
        }
    }

    #[getter]
    fn rug_top(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rug_top().clone(),
        }
    }
}

#[pyclass(
    name = "HistogramGeometry",
    module = "lichtung_plot.plots",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyHistogramGeometry {
    pub(crate) native: HistogramGeometry,
}

#[pymethods]
impl PyHistogramGeometry {
    #[getter]
    fn value_dimension(&self) -> &str {
        self.native.get_value_dimension()
    }

    #[getter]
    fn height_dimension(&self) -> &str {
        self.native.get_height_dimension()
    }

    fn get_bins(&self) -> PyHistogramBinsData {
        PyHistogramBinsData {
            native: self.native.get_bins().clone(),
        }
    }

    fn get_kde(&self) -> Option<PyHistogramKde> {
        self.native
            .get_kde()
            .cloned()
            .map(|native| PyHistogramKde { native })
    }

    fn get_rug(&self) -> Option<PyHistogramRugData> {
        self.native
            .get_rug()
            .cloned()
            .map(|native| PyHistogramRugData { native })
    }
}

/// Read the actual three original supplied raincloud components.
#[pyclass(
    name = "RaincloudGeometry",
    module = "lichtung_plot.plots",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyRaincloudGeometry {
    pub(crate) native: RaincloudGeometry,
}

#[pymethods]
impl PyRaincloudGeometry {
    #[getter]
    fn category_dimension(&self) -> &str {
        self.native.category_dimension()
    }

    #[getter]
    fn value_dimension(&self) -> &str {
        self.native.value_dimension()
    }

    #[getter]
    fn hue_dimension(&self) -> Option<&str> {
        self.native.hue_dimension()
    }

    #[getter]
    fn category(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.category() {
            lichtung_plot::data::AxisValues::Category(c) => key_values_object(py, &c.key_values()),
            values => crate::values::data::access::axis_object(py, values),
        }
    }

    #[getter]
    fn density_category(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.density_category() {
            lichtung_plot::data::AxisValues::Category(c) => key_values_object(py, &c.key_values()),
            values => crate::values::data::access::axis_object(py, values),
        }
    }

    #[getter]
    fn point_category(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.point_category() {
            lichtung_plot::data::AxisValues::Category(c) => key_values_object(py, &c.key_values()),
            values => crate::values::data::access::axis_object(py, values),
        }
    }

    #[getter]
    fn hue(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .hue()
            .map(|keys| key_values_object(py, &keys))
            .transpose()
    }

    #[getter]
    fn density_hue(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .density_hue()
            .map(|keys| key_values_object(py, &keys))
            .transpose()
    }

    #[getter]
    fn point_hue(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .point_hue()
            .map(|keys| key_values_object(py, &keys))
            .transpose()
    }

    #[getter]
    fn q1(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.q1().clone(),
        }
    }

    #[getter]
    fn median(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.median().clone(),
        }
    }

    #[getter]
    fn q3(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.q3().clone(),
        }
    }

    #[getter]
    fn density_y(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.density_y().clone(),
        }
    }

    #[getter]
    fn normalized_width(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.normalized_width().clone(),
        }
    }

    #[getter]
    fn point_y(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.point_y().clone(),
        }
    }

    #[getter]
    fn normalized_strip(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.normalized_strip().clone(),
        }
    }

    fn get_profiles(&self) -> Option<PyDensityProfiles> {
        self.native
            .get_profiles()
            .cloned()
            .map(|native| PyDensityProfiles { native })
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
            .map_err(crate::native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyHistogramBinsData>()?;
    module.add_class::<PyHistogramKde>()?;
    module.add_class::<PyHistogramRugData>()?;
    module.add_class::<PyRaincloudGeometry>()?;
    module.add_class::<PyHistogramGeometry>()
}
