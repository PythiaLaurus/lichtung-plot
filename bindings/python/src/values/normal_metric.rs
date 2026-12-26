//! Python wrapper and extractor for [`lichtung_plot::plots::NormalMetric`].

use lichtung_plot::plots::NormalMetric;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyString;

use crate::native_error;

/// Metric used to define tangents, unit normals, and normal-band offsets on a `LinePath`.
#[pyclass(
    name = "NormalMetric",
    frozen,
    from_py_object,
    module = "lichtung_plot.plots"
)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PyNormalMetric {
    pub(crate) native: NormalMetric,
}

#[pymethods]
impl PyNormalMetric {
    /// Euclidean metric in bare coordinates or commensurable physical difference units.
    #[staticmethod]
    fn isotropic() -> Self {
        Self {
            native: NormalMetric::isotropic(),
        }
    }

    /// Explicit positive finite coordinate scales `(x, y)` per unit normal distance.
    #[staticmethod]
    fn scaled(x: f64, y: f64) -> PyResult<Self> {
        Ok(Self {
            native: NormalMetric::scaled(x, y).map_err(native_error)?,
        })
    }

    /// Whether this metric is the default isotropic Euclidean metric.
    #[getter]
    fn is_isotropic(&self) -> bool {
        self.native.is_isotropic()
    }

    /// Explicit `(x, y)` coordinate scales, or `None` for the isotropic metric.
    #[getter]
    fn scales(&self) -> Option<(f64, f64)> {
        self.native.scales()
    }

    fn __repr__(&self) -> String {
        match self.native.scales() {
            Some((x, y)) => format!("NormalMetric.scaled({x:?}, {y:?})"),
            None => "NormalMetric.isotropic()".to_owned(),
        }
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|other| self.native == other.native)
    }
}

pub(crate) fn extract(value: Option<&Bound<'_, PyAny>>) -> PyResult<NormalMetric> {
    let Some(value) = value else {
        return Ok(NormalMetric::isotropic());
    };
    if value.is_none() {
        return Ok(NormalMetric::isotropic());
    }
    if let Ok(metric) = value.extract::<PyRef<'_, PyNormalMetric>>() {
        return Ok(metric.native);
    }
    if let Ok(name) = value.cast::<PyString>() {
        let text = name.to_str()?;
        return match text {
            "isotropic" => Ok(NormalMetric::isotropic()),
            _ => Err(native_error(lichtung_plot::Error::Data(
                format!(
                    "line path normal_band: unknown metric {text:?}; expected \"isotropic\", NormalMetric.isotropic(), NormalMetric.scaled(x, y), or (x_scale, y_scale)"
                )
                .into(),
            ))),
        };
    }
    if let Ok((x, y)) = value.extract::<(f64, f64)>() {
        return NormalMetric::scaled(x, y).map_err(native_error);
    }
    Err(PyTypeError::new_err(
        "metric must be None, \"isotropic\", NormalMetric, or a (x_scale, y_scale) pair",
    ))
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyNormalMetric>()
}
