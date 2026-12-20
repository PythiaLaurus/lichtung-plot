//! Scalar authored and readback data references preserving exact scientific types.

use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::{core, is_omitted, native_error, omitted};
use crate::values::data::{
    capture_axis_value, capture_key, date_object, key_object, PyDuration, PyTimestamp,
};

pub(in crate::values) fn data_coord_value_to_py(
    py: Python<'_>,
    coord: &core::coordinates::DataCoordinate,
) -> PyResult<Py<PyAny>> {
    if let Some(value) = coord.get_numeric_value() {
        Ok(value.into_pyobject(py)?.into_any().unbind())
    } else if let Some(value) = coord.get_date_value() {
        date_object(py, value)
    } else if let Some(value) = coord.get_instant_value() {
        Ok(Py::new(
            py,
            PyTimestamp {
                native: value.clone(),
            },
        )?
        .into_any())
    } else if let Some(value) = coord.get_duration_value() {
        Ok(Py::new(py, PyDuration { native: value })?.into_any())
    } else if let Some(value) = coord.get_category_value() {
        Ok(value.into_pyobject(py)?.into_any().unbind())
    } else if let Some(key) = coord.get_key_value() {
        key_object(py, key)
    } else if let Some((cat, ser)) = coord.get_key_series_value() {
        Ok(
            PyTuple::new(py, [key_object(py, cat)?, key_object(py, ser)?])?
                .into_any()
                .unbind(),
        )
    } else {
        unreachable!("a native DataCoordinate has one branch")
    }
}

#[pyclass(
    name = "DataCoordinate",
    module = "lichtung_plot.coordinates",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(in crate::values) struct PyDataCoordinate {
    pub(in crate::values) native: core::coordinates::DataCoordinate,
}

impl PyDataCoordinate {
    pub(in crate::values) fn capture(
        value: &Bound<'_, PyAny>,
    ) -> PyResult<core::coordinates::DataCoordinate> {
        if let Ok(coord) = value.cast::<Self>() {
            return Ok(coord.get().native.clone());
        }
        let quantity = value.cast::<crate::values::units::PyQuantity>()?;
        core::coordinates::DataCoordinate::numeric(quantity.get().0.clone()).map_err(native_error)
    }
}

#[pymethods]
impl PyDataCoordinate {
    #[staticmethod]
    fn numeric(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let value = crate::values::units::coordinate(value)?;
        Ok(Self {
            native: core::coordinates::DataCoordinate::numeric(value).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn category(raw: String) -> Self {
        Self {
            native: core::coordinates::DataCoordinate::category(raw),
        }
    }

    #[staticmethod]
    fn key(raw: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::coordinates::DataCoordinate::key(capture_key(raw)?),
        })
    }

    #[staticmethod]
    fn category_series(category: String, series: String) -> Self {
        Self {
            native: core::coordinates::DataCoordinate::category_series(category, series),
        }
    }

    #[staticmethod]
    fn key_series(category: &Bound<'_, PyAny>, series: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::coordinates::DataCoordinate::key_series(
                capture_key(category)?,
                capture_key(series)?,
            ),
        })
    }

    #[staticmethod]
    fn date(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        match capture_axis_value(value)? {
            core::coordinates::AxisValue::Date(d) => Ok(Self {
                native: core::coordinates::DataCoordinate::date(d),
            }),
            _ => Err(PyTypeError::new_err("expected datetime.date")),
        }
    }

    #[staticmethod]
    fn instant(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        match capture_axis_value(value)? {
            core::coordinates::AxisValue::Instant(ts) => Ok(Self {
                native: core::coordinates::DataCoordinate::instant(ts),
            }),
            _ => Err(PyTypeError::new_err(
                "expected Timestamp or timezone-aware datetime",
            )),
        }
    }

    #[staticmethod]
    fn duration(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        match capture_axis_value(value)? {
            core::coordinates::AxisValue::Duration(dur) => Ok(Self {
                native: core::coordinates::DataCoordinate::duration(dur),
            }),
            _ => Err(PyTypeError::new_err(
                "expected Duration or datetime.timedelta",
            )),
        }
    }

    #[getter]
    fn unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native
            .get_unit()
            .cloned()
            .map(crate::values::units::PyUnit)
    }

    #[getter]
    fn kind(&self) -> &'static str {
        if self.native.get_numeric_value().is_some() {
            "numeric"
        } else if self.native.get_date_value().is_some() {
            "date"
        } else if self.native.get_instant_value().is_some() {
            "instant"
        } else if self.native.get_duration_value().is_some() {
            "duration"
        } else if self.native.get_category_value().is_some() {
            "category"
        } else if self.native.get_key_value().is_some() {
            "key"
        } else if self.native.get_category_series_value().is_some() {
            "category_series"
        } else if self.native.get_key_series_value().is_some() {
            "key_series"
        } else {
            unreachable!("a native coordinate has one authored branch")
        }
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        data_coord_value_to_py(py, &self.native)
    }

    #[pyo3(signature = (*, value = omitted()),
        text_signature = "($self, *, value=...)")]
    fn copy_with(&self, py: Python<'_>, value: Py<PyAny>) -> PyResult<Self> {
        let value = &value.into_bound(py);
        if is_omitted(value) {
            return Ok(self.clone());
        }
        if self.native.get_numeric_value().is_some() {
            if let Some(unit) = self
                .native
                .get_unit()
                .filter(|_| !value.is_instance_of::<crate::values::units::PyQuantity>())
            {
                let magnitude = crate::input::numeric_argument::<f64>(value)?;
                let quantity = core::units::Quantity::new(magnitude, unit).map_err(native_error)?;
                return Ok(Self {
                    native: core::coordinates::DataCoordinate::numeric(quantity)
                        .map_err(native_error)?,
                });
            }
            Self::numeric(value)
        } else if self.native.get_date_value().is_some() {
            Self::date(value)
        } else if self.native.get_instant_value().is_some() {
            Self::instant(value)
        } else if self.native.get_duration_value().is_some() {
            Self::duration(value)
        } else if self.native.get_category_value().is_some() {
            Ok(Self::category(value.extract()?))
        } else if self.native.get_key_value().is_some() {
            Self::key(value)
        } else if self.native.get_category_series_value().is_some() {
            let (category, series) = value.cast::<PyTuple>()?.extract::<(String, String)>()?;
            Ok(Self::category_series(category, series))
        } else {
            let tuple = value.cast::<PyTuple>()?;
            if tuple.len() != 2 {
                return Err(PyTypeError::new_err(
                    "key_series value must be a 2-tuple (category, series)",
                ));
            }
            Self::key_series(&tuple.get_item(0)?, &tuple.get_item(1)?)
        }
    }
}

#[pyclass(
    name = "DataPosition",
    module = "lichtung_plot.coordinates",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(in crate::values) struct PyDataPosition {
    pub(in crate::values) native: core::coordinates::DataPosition,
}

#[pymethods]
impl PyDataPosition {
    #[new]
    #[pyo3(signature = (*, x, y))]
    fn new(x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::coordinates::DataPosition::new(
                PyDataCoordinate::capture(x)?,
                PyDataCoordinate::capture(y)?,
            ),
        })
    }

    #[getter]
    fn x(&self) -> PyDataCoordinate {
        PyDataCoordinate {
            native: self.native.get_x().clone(),
        }
    }

    #[getter]
    fn y(&self) -> PyDataCoordinate {
        PyDataCoordinate {
            native: self.native.get_y().clone(),
        }
    }

    #[pyo3(signature = (*, x = omitted(), y = omitted()),
        text_signature = "($self, *, x=..., y=...)")]
    fn copy_with(&self, py: Python<'_>, x: Py<PyAny>, y: Py<PyAny>) -> PyResult<Self> {
        let x = &x.into_bound(py);
        let y = &y.into_bound(py);
        let x = if is_omitted(x) {
            self.native.get_x().clone()
        } else {
            PyDataCoordinate::capture(x)?
        };
        let y = if is_omitted(y) {
            self.native.get_y().clone()
        } else {
            PyDataCoordinate::capture(y)?
        };
        Ok(Self {
            native: core::coordinates::DataPosition::new(x, y),
        })
    }
}
