//! Read-only, owned scientific values and complete external keys.

use lichtung_plot::{
    coordinates::{AxisBound, AxisValue},
    data::{
        ArrayElementType, ArrayValueType, ArrayValues, Bounds, Date, DateValues, Duration,
        DurationUnit, DurationValues, ExactInteger, IntegerValues, IntervalClosed, IntervalKey,
        KeyColumns, KeyValues, LocalTimestamp, NamedKeyValues, NdArray, RawKey, RawKeyValues,
        TimeValues, TimeZone, Timestamp, UnavailableKey,
    },
    BooleanValues, CategoryValues, NumericValues,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyBytes, PyFloat, PyInt, PyString, PyTuple},
};

pub(crate) mod access;
mod cf_time;
pub(crate) use cf_time::PyCfTimeReference;
mod panel;
pub(crate) mod source;

pub(crate) use panel::PyPanelData;

pub(super) fn index(value: &Bound<'_, PyAny>, length: usize) -> PyResult<usize> {
    if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err("value index must be an integer"));
    }
    let original = value
        .extract::<isize>()
        .map_err(|_| crate::errors::index_error(value, vec![length]))?;
    let index = if original < 0 {
        length.checked_sub(original.unsigned_abs())
    } else {
        usize::try_from(original).ok()
    };
    index
        .filter(|&index| index < length)
        .ok_or_else(|| crate::errors::index_error(value, vec![length]))
}

macro_rules! column_value {
    ($class:ident, $name:literal, $native:ty, $element:ty, $read:expr $(, $extra:item)*) => {
        #[pyclass(name = $name, module = "lichtung_plot.data", frozen, eq, sequence, skip_from_py_object)]
        #[derive(Clone, PartialEq, Eq)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }

        column_value!(@methods $class, $element, $read $(, $extra)*);
    };
    (@methods $class:ident, $element:ty, $read:expr $(, $extra:item)*) => {
        #[pymethods]
        impl $class {
            #[getter]
            fn name(&self) -> &str { self.native.name() }

            fn __len__(&self) -> usize { self.native.len() }

            fn __getitem__(&self, value: &Bound<'_, PyAny>) -> PyResult<$element> {
                let at = index(value, self.native.len())?;
                let item = self.native.get(at).expect("checked value index");
                ($read)(value.py(), item)
            }

            fn is_valid(&self, index: &Bound<'_, PyAny>) -> PyResult<bool> {
                let at = self::index(index, self.native.len())?;
                Ok(self.native.is_valid(at).expect("checked value index"))
            }
            $($extra)*
        }
    };
}

#[pyclass(
    name = "TextValues",
    module = "lichtung_plot.data",
    frozen,
    sequence,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyTextValues {
    pub(crate) native: lichtung_plot::data::TextValues,
}

column_value!(
    @methods PyTextValues,
    Option<super::PyText>,
    |_, value: Option<&lichtung_plot::Text>| Ok(value.map(super::PyText::from)),
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);

column_value!(
    PyNumericValues,
    "NumericValues",
    NumericValues,
    Option<f64>,
    |_, value| Ok(value),
    /// Capture a measured input vector for reuse across numeric channels.
    #[staticmethod]
    #[pyo3(signature=(values,unit,*,name=""))]
    fn measured(values: &Bound<'_, PyAny>, unit: &Bound<'_, PyAny>, name: &str) -> PyResult<Self> {
        let unit = super::units::extract_unit(unit)?;
        let native = crate::input::direct_numeric(values, name, "measured input")?
            .unit(unit)
            .map_err(crate::native_error)?;
        Ok(Self { native })
    },
    #[getter]
    fn unit(&self) -> Option<super::units::PyUnit> {
        self.native.get_unit().map(Into::into)
    },
    #[pyo3(signature = (target, *, equivalency=None))]
    fn converted(
        &self,
        target: &Bound<'_, PyAny>,
        equivalency: Option<&super::units::PyEquivalency>,
    ) -> PyResult<Self> {
        let unit = super::units::extract_unit(target)?;
        let relation = equivalency.map(|eq| eq.0);
        let native = target
            .py()
            .detach(|| match relation {
                Some(relation) => self.native.converted_with(unit, relation),
                None => self.native.converted(unit),
            })
            .map_err(crate::native_error)?;
        Ok(Self { native })
    },
    #[getter]
    fn unit_declaration(&self) -> Option<&str> {
        self.native
            .get_unit()
            .map(lichtung_plot::units::Unit::expression)
    },
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);
#[pyclass(
    name = "CategoryValues",
    module = "lichtung_plot.data",
    frozen,
    eq,
    sequence,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyCategoryValues {
    pub(crate) native: CategoryValues,
}

#[pymethods]
impl PyCategoryValues {
    /// Capture a nullable column of literal strings, without display aliases.
    #[new]
    fn new(name: &str, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: crate::input::category(values, name)?,
        })
    }

    #[getter]
    fn name(&self) -> &str {
        self.native.original_name()
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    fn __getitem__(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
        let at = index(value, self.native.len())?;
        let item = self.native.get(at).expect("checked value index");
        Ok(item.map(str::to_owned))
    }

    fn is_valid(&self, index: &Bound<'_, PyAny>) -> PyResult<bool> {
        let at = self::index(index, self.native.len())?;
        Ok(self.native.is_valid(at).expect("checked value index"))
    }

    #[getter]
    fn levels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.levels())
    }

    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    }

    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }

    fn key_values(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_values_object(py, &self.native.key_values())
    }
}
column_value!(
    PyBooleanValues,
    "BooleanValues",
    BooleanValues,
    Option<bool>,
    |_, value| Ok(value),
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);
column_value!(
    PyIntegerValues,
    "IntegerValues",
    IntegerValues,
    Option<Py<PyAny>>,
    |py, value: Option<&ExactInteger>| value.map(|value| integer_object(py, value)).transpose(),
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);
column_value!(
    PyRawKeyValues,
    "RawKeyValues",
    RawKeyValues,
    Option<Py<PyAny>>,
    |py, value: Option<&RawKey>| value.map(|value| key_object(py, value)).transpose(),
    /// Capture typed category identities, even when the values are all numbers.
    #[new]
    fn new(name: &str, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        let values = super::ordered_sequence(values)?;
        let keys = nullable_values(values.as_any(), capture_key)?;
        Ok(Self {
            native: RawKeyValues::nullable(name, keys).map_err(crate::native_error)?,
        })
    },
    #[getter]
    fn levels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        key_tuple(py, self.native.levels())
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    },
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    }
);

#[pyclass(
    name = "Bounds",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyBounds {
    pub(crate) native: Bounds,
}

#[pymethods]
impl PyBounds {
    #[getter]
    fn lower(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.lower().clone(),
        }
    }
    #[getter]
    fn upper(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.upper().clone(),
        }
    }
}

#[pyclass(
    name = "NamedKeyValues",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
struct PyNamedKeyValues {
    native: NamedKeyValues,
}

#[pymethods]
impl PyNamedKeyValues {
    #[getter]
    fn key(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, &self.native.key)
    }
    #[getter]
    fn values(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_values_object(py, &self.native.values)
    }
}

#[pyclass(
    name = "KeyColumns",
    module = "lichtung_plot.data",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyKeyColumns {
    pub(crate) native: KeyColumns,
}

#[pymethods]
impl PyKeyColumns {
    #[getter]
    fn columns<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .columns()
                .iter()
                .cloned()
                .map(|native| PyNamedKeyValues { native }),
        )
    }
    fn __len__(&self) -> usize {
        self.native.len()
    }
    fn get(&self, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let key_value = capture_key(key)?;
        let value = self.native.get(&key_value).map_err(crate::native_error)?;
        key_values_object(key.py(), value)
    }
}

pub(super) fn key_values_object(py: Python<'_>, values: &KeyValues) -> PyResult<Py<PyAny>> {
    match values {
        KeyValues::Strings(native) => Ok(Py::new(
            py,
            PyCategoryValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        KeyValues::Raw(native) => Ok(Py::new(
            py,
            PyRawKeyValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        _ => Err(PyTypeError::new_err("unsupported native key column type")),
    }
}

#[pyclass(
    name = "Duration",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyDuration {
    pub(crate) native: Duration,
}

fn exact_count(value: &Bound<'_, PyAny>) -> PyResult<i128> {
    if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err("expected an exact integer count"));
    }
    value.extract()
}

#[pymethods]
impl PyDuration {
    #[new]
    fn new(nanoseconds: &Bound<'_, PyAny>) -> PyResult<Self> {
        if !nanoseconds.is_instance_of::<PyInt>() || nanoseconds.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "duration requires exact integer nanoseconds",
            ));
        }
        Ok(Self {
            native: Duration::from_nanos(nanoseconds.extract()?),
        })
    }
    #[staticmethod]
    fn from_units(count: &Bound<'_, PyAny>, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        if !count.is_instance_of::<PyInt>() || count.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "duration count must be an exact integer",
            ));
        }
        let unit = duration_unit(unit)?;
        Ok(Self {
            native: Duration::from_units(count.extract()?, unit).map_err(crate::native_error)?,
        })
    }
    #[staticmethod]
    fn from_unit(value: &Bound<'_, PyAny>, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: Duration::from_unit(exact_count(value)?, super::units::extract_unit(unit)?)
                .map_err(crate::native_error)?,
        })
    }
    #[staticmethod]
    fn from_ratio(
        numerator: &Bound<'_, PyAny>,
        denominator: &Bound<'_, PyAny>,
        unit: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: Duration::from_ratio(
                exact_count(numerator)?,
                exact_count(denominator)?,
                super::units::extract_unit(unit)?,
            )
            .map_err(crate::native_error)?,
        })
    }
    fn whole_units(&self, unit: &Bound<'_, PyAny>) -> PyResult<i128> {
        self.native
            .whole_units(super::units::extract_unit(unit)?)
            .map_err(crate::native_error)
    }
    fn to_quantity(&self, unit: &Bound<'_, PyAny>) -> PyResult<super::units::PyQuantity> {
        self.native
            .to_quantity(super::units::extract_unit(unit)?)
            .map(super::units::PyQuantity)
            .map_err(crate::native_error)
    }
    #[getter]
    fn nanoseconds(&self) -> i128 {
        self.native.nanoseconds()
    }
}

#[pyclass(
    name = "TimeZone",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyTimeZone {
    pub(crate) native: TimeZone,
}

#[pymethods]
impl PyTimeZone {
    #[staticmethod]
    fn utc() -> Self {
        Self {
            native: TimeZone::utc(),
        }
    }
    #[staticmethod]
    fn iana(name: &str) -> PyResult<Self> {
        Ok(Self {
            native: TimeZone::iana(name).map_err(crate::native_error)?,
        })
    }
    #[staticmethod]
    fn fixed_offset(seconds: i32) -> PyResult<Self> {
        Ok(Self {
            native: TimeZone::fixed_offset(seconds).map_err(crate::native_error)?,
        })
    }
    fn get_iana(&self) -> Option<&str> {
        match &self.native {
            TimeZone::Iana(name) => Some(name),
            _ => None,
        }
    }
    fn get_fixed_offset(&self) -> Option<i32> {
        match self.native {
            TimeZone::FixedOffset(offset) => Some(offset),
            _ => None,
        }
    }
    fn __str__(&self) -> String {
        self.native.to_string()
    }
}

/// A proleptic Gregorian date with a signed 32-bit year and no time or zone.
#[pyclass(
    name = "Date",
    module = "lichtung_plot.data",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyCalendarDate {
    native: Date,
}

#[pymethods]
impl PyCalendarDate {
    #[new]
    fn new(year: i32, month: u8, day: u8) -> PyResult<Self> {
        Ok(Self {
            native: Date::new(year, month, day).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn fromisoformat(text: &str) -> PyResult<Self> {
        let invalid = || pyo3::exceptions::PyValueError::new_err("expected ISO date YYYY-MM-DD");
        let (ym, day) = text.rsplit_once('-').ok_or_else(invalid)?;
        let (year, month) = ym.rsplit_once('-').ok_or_else(invalid)?;
        let date = Self::new(
            year.parse().map_err(|_| invalid())?,
            month.parse().map_err(|_| invalid())?,
            day.parse().map_err(|_| invalid())?,
        )?;
        if text.strip_prefix('+').unwrap_or(text) != date.isoformat() {
            return Err(invalid());
        }
        Ok(date)
    }

    #[getter]
    fn year(&self) -> i32 {
        self.native.year()
    }
    #[getter]
    fn month(&self) -> u8 {
        self.native.month()
    }
    #[getter]
    fn day(&self) -> u8 {
        self.native.day()
    }
    fn isoformat(&self) -> String {
        self.native.to_string()
    }
    fn __str__(&self) -> String {
        self.isoformat()
    }
    fn __repr__(&self) -> String {
        format!("Date({}, {}, {})", self.year(), self.month(), self.day())
    }
    fn __eq__(&self, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        if let Ok(date) = other.cast::<Self>() {
            return Ok(self.native == date.get().native);
        }
        let date = PyModule::import(other.py(), "datetime")?.getattr("date")?;
        Ok(other.get_type().is(&date) && self.native == date_fields(other)?)
    }
    fn __hash__(&self, py: Python<'_>) -> PyResult<isize> {
        if python_date_range(self.native) {
            return date_object(py, self.native)?.bind(py).hash();
        }
        self.native.days_since_epoch().into_pyobject(py)?.hash()
    }
}

fn python_date_range(date: Date) -> bool {
    (1..=9999).contains(&date.year())
}

#[pyclass(
    name = "Timestamp",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyTimestamp {
    pub(crate) native: Timestamp,
}

#[pymethods]
impl PyTimestamp {
    #[new]
    #[pyo3(signature = (seconds, nanos=0, *, zone=None, offset_seconds=None, fold=None))]
    fn new(
        seconds: i64,
        nanos: u32,
        zone: Option<PyRef<'_, PyTimeZone>>,
        offset_seconds: Option<i32>,
        fold: Option<u8>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: Timestamp::new(
                seconds,
                nanos,
                zone.map(|z| z.native.clone()),
                offset_seconds,
                fold,
            )
            .map_err(crate::native_error)?,
        })
    }
    #[staticmethod]
    #[pyo3(signature = (seconds, nanos=0))]
    fn from_unix(seconds: i64, nanos: u32) -> PyResult<Self> {
        Ok(Self {
            native: Timestamp::from_unix(seconds, nanos).map_err(crate::native_error)?,
        })
    }
    #[staticmethod]
    fn from_unix_ns(total_nanos: &Bound<'_, PyAny>) -> PyResult<Self> {
        if !total_nanos.is_instance_of::<PyInt>() || total_nanos.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "unix_ns timestamp requires an exact integer",
            ));
        }
        Ok(Self {
            native: Timestamp::from_unix_ns(total_nanos.extract()?).map_err(crate::native_error)?,
        })
    }
    fn with_zone(&self, zone: Option<PyRef<'_, PyTimeZone>>) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .clone()
                .with_zone(zone.map(|z| z.native.clone()))
                .map_err(crate::native_error)?,
        })
    }
    #[getter]
    fn seconds(&self) -> i64 {
        self.native.seconds()
    }
    #[getter]
    fn nanos(&self) -> u32 {
        self.native.nanos()
    }
    #[getter]
    fn unix_ns(&self) -> i128 {
        self.native.unix_ns()
    }
    #[getter]
    fn zone(&self) -> Option<PyTimeZone> {
        self.native
            .zone()
            .cloned()
            .map(|native| PyTimeZone { native })
    }
    #[getter]
    fn offset_seconds(&self) -> Option<i32> {
        self.native.offset_seconds()
    }
    #[getter]
    fn fold(&self) -> Option<u8> {
        self.native.fold()
    }
}

#[pyclass(
    name = "LocalTimestamp",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyLocalTimestamp {
    pub(crate) native: LocalTimestamp,
}

#[pymethods]
impl PyLocalTimestamp {
    #[new]
    #[pyo3(signature = (date, hour=0, minute=0, second=0, nanos=0))]
    fn new(
        date: &Bound<'_, PyAny>,
        hour: u8,
        minute: u8,
        second: u8,
        nanos: u32,
    ) -> PyResult<Self> {
        let date = temporal_date(date)?;
        Ok(Self {
            native: LocalTimestamp::new(date, hour, minute, second, nanos)
                .map_err(crate::native_error)?,
        })
    }
    #[getter]
    fn date(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        date_object(py, self.native.date())
    }
    #[getter]
    fn hour(&self) -> u8 {
        self.native.hour()
    }
    #[getter]
    fn minute(&self) -> u8 {
        self.native.minute()
    }
    #[getter]
    fn second(&self) -> u8 {
        self.native.second()
    }
    #[getter]
    fn nanos(&self) -> u32 {
        self.native.nanos()
    }
    fn __str__(&self) -> String {
        self.native.to_string()
    }
}

pub(super) fn interval_closed_name(closed: IntervalClosed) -> &'static str {
    match closed {
        IntervalClosed::Left => "left",
        IntervalClosed::Right => "right",
        IntervalClosed::Both => "both",
        IntervalClosed::Neither => "neither",
    }
}

#[pyclass(
    name = "IntervalKey",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
struct PyIntervalKey {
    native: IntervalKey,
}

#[pymethods]
impl PyIntervalKey {
    #[getter]
    fn left(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, self.native.left())
    }
    #[getter]
    fn right(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, self.native.right())
    }
    #[getter]
    fn closed(&self) -> &'static str {
        interval_closed_name(self.native.closed())
    }
}

#[pyclass(
    name = "UnavailableKey",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
struct PyUnavailableKey {
    native: UnavailableKey,
}

#[pymethods]
impl PyUnavailableKey {
    #[getter]
    fn reason(&self) -> &str {
        self.native.reason()
    }
}

pub(crate) fn integer_object(py: Python<'_>, integer: &ExactInteger) -> PyResult<Py<PyAny>> {
    let value = py.get_type::<PyInt>().call_method1(
        "from_bytes",
        (PyBytes::new(py, integer.magnitude_be()), "big"),
    )?;
    if integer.is_negative() {
        Ok(value.call_method0("__neg__")?.unbind())
    } else {
        Ok(value.unbind())
    }
}

pub(crate) fn date_object(py: Python<'_>, date: Date) -> PyResult<Py<PyAny>> {
    if !python_date_range(date) {
        return Ok(Py::new(py, PyCalendarDate { native: date })?.into_any());
    }
    Ok(PyModule::import(py, "datetime")?
        .getattr("date")?
        .call1((date.year(), date.month(), date.day()))?
        .unbind())
}

pub(crate) fn key_tuple<'py>(py: Python<'py>, keys: &[RawKey]) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        keys.iter()
            .map(|key| key_object(py, key))
            .collect::<PyResult<Vec<_>>>()?,
    )
}

pub(crate) fn key_object(py: Python<'_>, key: &RawKey) -> PyResult<Py<PyAny>> {
    Ok(match key {
        RawKey::String(value) => PyString::new(py, value).into_any().unbind(),
        RawKey::Integer(value) => return integer_object(py, value),
        RawKey::Boolean(value) => PyBool::new(py, *value).to_owned().into_any().unbind(),
        RawKey::Float(value) => PyFloat::new(py, *value).into_any().unbind(),
        RawKey::Tuple(values) => key_tuple(py, values)?.into_any().unbind(),
        RawKey::Date(value) => return date_object(py, *value),
        RawKey::Instant(value) => Py::new(
            py,
            PyTimestamp {
                native: value.clone(),
            },
        )?
        .into_any(),
        RawKey::Duration(value) => Py::new(py, PyDuration { native: *value })?.into_any(),
        RawKey::LocalTimestamp(value) => {
            Py::new(py, PyLocalTimestamp { native: *value })?.into_any()
        }
        RawKey::Interval(value) => Py::new(
            py,
            PyIntervalKey {
                native: value.clone(),
            },
        )?
        .into_any(),
        RawKey::Unavailable(value) => Py::new(
            py,
            PyUnavailableKey {
                native: value.clone(),
            },
        )?
        .into_any(),
        _ => return Err(PyTypeError::new_err("unsupported native key type")),
    })
}

/// Preserve a generated column's captured display, or format its owning native
/// key without exposing the address of a temporary Python wrapper.
pub(crate) fn key_display(
    py: Python<'_>,
    values: &RawKeyValues,
    slot: usize,
    key: &RawKey,
) -> PyResult<String> {
    let source = values.get_source();
    if source.generation() == Some(lichtung_plot::data::BindingGeneration::ColumnNames) {
        if let Some((actual, name)) = values.source_slot(slot).and_then(|slot| source.field(slot)) {
            if &actual == key {
                return Ok(name);
            }
        }
    }
    native_key_display(py, key)
}

fn native_key_display(py: Python<'_>, key: &RawKey) -> PyResult<String> {
    Ok(match key {
        RawKey::Instant(value) => {
            let zone = match value.zone() {
                Some(TimeZone::Iana(name)) => name.clone(),
                Some(TimeZone::FixedOffset(offset)) => format!("UTC offset {offset}s"),
                _ => "Unix epoch".to_owned(),
            };
            format!("{} ns ({zone})", value.unix_ns())
        }
        RawKey::LocalTimestamp(value) => {
            let date = value.date();
            format!(
                "{} {:02}:{:02}:{:02}.{:09}",
                date,
                value.hour(),
                value.minute(),
                value.second(),
                value.nanos()
            )
        }
        RawKey::Duration(value) => format!("{} ns", value.nanoseconds()),
        RawKey::Unavailable(value) => format!("Unavailable key ({})", value.reason()),
        RawKey::Interval(value) => {
            let closed = value.closed();
            let left = if matches!(closed, IntervalClosed::Left | IntervalClosed::Both) {
                '['
            } else {
                '('
            };
            let right = if matches!(closed, IntervalClosed::Right | IntervalClosed::Both) {
                ']'
            } else {
                ')'
            };
            format!(
                "{left}{}, {}{right}",
                native_key_display(py, value.left())?,
                native_key_display(py, value.right())?
            )
        }
        RawKey::Tuple(values) => {
            let parts = values
                .iter()
                .map(|key| {
                    if matches!(key, RawKey::String(_)) {
                        key_object(py, key)?.bind(py).repr()?.extract()
                    } else {
                        native_key_display(py, key)
                    }
                })
                .collect::<PyResult<Vec<String>>>()?;
            let comma = if parts.len() == 1 { "," } else { "" };
            format!("({}{comma})", parts.join(", "))
        }
        _ => key_object(py, key)?.bind(py).str()?.extract()?,
    })
}

pub(crate) fn exact_integer(value: &Bound<'_, PyAny>) -> PyResult<ExactInteger> {
    // Normalize admitted integer scalars to an exact Python int before
    // using its arbitrary-precision integer protocol.
    let value = value.py().get_type::<PyInt>().call1((value,))?;
    if let Ok(value) = value.extract::<i128>() {
        return Ok(value.into());
    }
    if let Ok(value) = value.extract::<u128>() {
        return Ok(value.into());
    }
    let negative = value.lt(0)?;
    let magnitude = value.call_method0("__abs__")?;
    let bits: usize = magnitude.call_method0("bit_length")?.extract()?;
    let bytes = magnitude.call_method1("to_bytes", (bits.div_ceil(8), "big"))?;
    ExactInteger::from_parts(negative, bytes.cast::<PyBytes>()?.as_bytes())
        .map_err(crate::native_error)
}

fn date_fields(value: &Bound<'_, PyAny>) -> PyResult<Date> {
    Date::new(
        value.getattr("year")?.extract()?,
        value.getattr("month")?.extract()?,
        value.getattr("day")?.extract()?,
    )
    .map_err(crate::native_error)
}

fn elapsed_nanos(value: &Bound<'_, PyAny>, pandas: bool) -> PyResult<i128> {
    let days: i128 = value.getattr("days")?.extract()?;
    let seconds: i128 = value.getattr("seconds")?.extract()?;
    let micros: i128 = value.getattr("microseconds")?.extract()?;
    let nanos = if pandas {
        value.getattr("nanoseconds")?.extract::<i128>()?
    } else {
        0
    };
    Ok((days * 86_400 + seconds) * 1_000_000_000 + micros * 1_000 + nanos)
}

fn timestamp_key(value: &Bound<'_, PyAny>, pandas: bool) -> PyResult<RawKey> {
    let date = date_fields(value)?;
    let hour: u8 = value.getattr("hour")?.extract()?;
    let minute: u8 = value.getattr("minute")?.extract()?;
    let second: u8 = value.getattr("second")?.extract()?;
    let micros: u32 = value.getattr("microsecond")?.extract()?;
    let nanos = micros * 1_000
        + if pandas {
            value.getattr("nanosecond")?.extract::<u32>()?
        } else {
            0
        };
    let tz = value.getattr("tzinfo")?;
    let offset = value.call_method0("utcoffset")?;
    if offset.is_none() {
        return LocalTimestamp::new(date, hour, minute, second, nanos)
            .map(RawKey::LocalTimestamp)
            .map_err(crate::native_error);
    }
    let offset_ns = elapsed_nanos(&offset, false)?;
    if offset_ns % 1_000_000_000 != 0 {
        return unavailable("non-integral-second timezone offset");
    }
    let offset: i32 = (offset_ns / 1_000_000_000)
        .try_into()
        .map_err(|_| PyTypeError::new_err("timezone offset outside supported range"))?;
    let zone = if let Ok(name) = tz
        .getattr("key")
        .and_then(|value| value.extract::<String>())
    {
        TimeZone::Iana(name)
    } else if let Ok(name) = tz
        .getattr("zone")
        .and_then(|value| value.extract::<String>())
    {
        TimeZone::Iana(name)
    } else if tz
        .get_type()
        .is(&PyModule::import(value.py(), "datetime")?.getattr("timezone")?)
    {
        TimeZone::FixedOffset(offset)
    } else {
        return unavailable("timezone does not expose a transferable zone identity");
    };
    // Use the local calendar fields and the actual retained offset, never a
    // floating timestamp conversion or the machine's local timezone.
    let seconds = unix_days(date) * 86_400
        + i64::from(hour) * 3600
        + i64::from(minute) * 60
        + i64::from(second)
        - i64::from(offset);
    Timestamp::new(
        seconds,
        nanos,
        Some(zone),
        Some(offset),
        Some(value.getattr("fold")?.extract()?),
    )
    .map(RawKey::Instant)
    .map_err(crate::native_error)
}

fn unix_days(date: Date) -> i64 {
    let month = i64::from(date.month());
    let year = i64::from(date.year()) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(date.day()) - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

fn unavailable(reason: &str) -> PyResult<RawKey> {
    UnavailableKey::new(reason)
        .map(RawKey::Unavailable)
        .map_err(crate::native_error)
}

/// Reuse unavailable identities only after the actual foreign key matcher has
/// established which logical key was selected.
pub(crate) fn reuse_unavailable(key: &mut RawKey, previous: &RawKey) {
    match (key, previous) {
        (RawKey::Unavailable(current), RawKey::Unavailable(previous))
            if current.reason() == previous.reason() =>
        {
            *current = previous.clone();
        }
        (RawKey::Tuple(current), RawKey::Tuple(previous)) if current.len() == previous.len() => {
            for (current, previous) in current.iter_mut().zip(previous) {
                reuse_unavailable(current, previous);
            }
        }
        _ => {}
    }
}

/// A callback result must already be a typed native value. Do not accept
/// generated unavailable identities for an unsupported object inside a tuple.
pub(crate) fn mapping_key(value: &Bound<'_, PyAny>) -> PyResult<RawKey> {
    if let Ok(parts) = value.cast::<PyTuple>() {
        return Ok(RawKey::Tuple(
            parts
                .iter()
                .map(|v| mapping_key(&v))
                .collect::<PyResult<_>>()?,
        ));
    }
    match capture_key(value)? {
        RawKey::Unavailable(_) if !value.is_instance_of::<PyUnavailableKey>() => {
            Err(PyTypeError::new_err("expected a native mapping value"))
        }
        key => Ok(key),
    }
}

/// Capture the exact portable identity of an actual admitted source key. A
/// foreign object without a portable representation receives an unavailable identity.
pub(crate) fn capture_key(value: &Bound<'_, PyAny>) -> PyResult<RawKey> {
    if let Ok(key) = value.extract::<PyRef<'_, PyUnavailableKey>>() {
        return Ok(RawKey::Unavailable(key.native.clone()));
    }
    if let Ok(date) = value.cast::<PyCalendarDate>() {
        return Ok(RawKey::Date(date.get().native));
    }
    if let Ok(key) = value.extract::<PyRef<'_, PyTimestamp>>() {
        return Ok(RawKey::Instant(key.native.clone()));
    }
    if let Ok(key) = value.extract::<PyRef<'_, PyLocalTimestamp>>() {
        return Ok(RawKey::LocalTimestamp(key.native));
    }
    if let Ok(key) = value.extract::<PyRef<'_, PyDuration>>() {
        return Ok(RawKey::Duration(key.native));
    }
    if let Ok(key) = value.extract::<PyRef<'_, PyIntervalKey>>() {
        return Ok(RawKey::Interval(key.native.clone()));
    }
    if value.is_instance_of::<PyString>() {
        return Ok(RawKey::String(value.extract()?));
    }
    if value.is_instance_of::<PyBool>() {
        return Ok(RawKey::Boolean(value.extract()?));
    }
    if crate::input::instance(value, "numpy", "bool_")? {
        return Ok(RawKey::Boolean(value.call_method0("item")?.extract()?));
    }
    if value.is_instance_of::<PyInt>() || crate::input::instance(value, "numpy", "integer")? {
        // timedelta64 is an integer subclass. A bare count would lose its unit
        // and could alias an unrelated integer key, including inside tuples.
        if !value.is_instance_of::<PyInt>()
            && crate::input::instance(value, "numpy", "timedelta64")?
        {
            return unavailable("use timedelta or Duration for an elapsed key");
        }
        return Ok(RawKey::Integer(exact_integer(value)?));
    }
    let numpy_float = crate::input::instance(value, "numpy", "floating")?;
    if numpy_float
        && value
            .getattr("dtype")?
            .getattr("itemsize")?
            .extract::<usize>()?
            > 8
    {
        return unavailable("floating key has a wider representation than binary64");
    }
    if value.is_instance_of::<PyFloat>() || numpy_float {
        let number: f64 = value.extract()?;
        if number.is_nan() {
            return unavailable("NaN key has source-dependent matching semantics");
        }
        return Ok(RawKey::Float(number));
    }
    if let Ok(tuple) = value.cast::<PyTuple>() {
        return Ok(RawKey::Tuple(
            tuple
                .iter()
                .map(|part| capture_key(&part))
                .collect::<PyResult<Vec<_>>>()?,
        ));
    }
    if crate::input::instance(value, "pandas", "Interval")? {
        let left = capture_key(&value.getattr("left")?)?;
        let right = capture_key(&value.getattr("right")?)?;
        let closed = match value.getattr("closed")?.extract::<String>()?.as_str() {
            "left" => IntervalClosed::Left,
            "right" => IntervalClosed::Right,
            "both" => IntervalClosed::Both,
            "neither" => IntervalClosed::Neither,
            _ => return unavailable("unknown interval closure"),
        };
        return match IntervalKey::new(left, right, closed) {
            Ok(key) => Ok(RawKey::Interval(key)),
            Err(_) => unavailable("interval endpoints do not have a transferable common type"),
        };
    }
    let pandas_timestamp = crate::input::instance(value, "pandas", "Timestamp")?;
    if pandas_timestamp {
        return timestamp_key(value, true);
    }
    if crate::input::instance(value, "pandas", "Timedelta")? {
        return Ok(RawKey::Duration(Duration::from_nanos(elapsed_nanos(
            value, true,
        )?)));
    }
    let datetime = PyModule::import(value.py(), "datetime")?;
    if value.get_type().is(&datetime.getattr("datetime")?) {
        return timestamp_key(value, false);
    }
    if value.get_type().is(&datetime.getattr("timedelta")?) {
        return Ok(RawKey::Duration(Duration::from_nanos(elapsed_nanos(
            value, false,
        )?)));
    }
    if value.get_type().is(&datetime.getattr("date")?) {
        return Ok(RawKey::Date(date_fields(value)?));
    }
    unavailable("external key has no portable native value")
}

pub(crate) fn enum_value(value: &Bound<'_, PyAny>, module: &str, name: &str) -> PyResult<String> {
    let class = PyModule::import(value.py(), module)?.getattr(name)?;
    if !value.is_instance(&class)? {
        return Err(PyTypeError::new_err(format!("expected {name}")));
    }
    value.getattr("value")?.extract()
}

pub(crate) fn enum_member(
    py: Python<'_>,
    module: &str,
    name: &str,
    value: &str,
) -> PyResult<Py<PyAny>> {
    Ok(PyModule::import(py, module)?
        .getattr(name)?
        .call1((value,))?
        .unbind())
}

pub(crate) fn temporal_date(value: &Bound<'_, PyAny>) -> PyResult<Date> {
    match capture_key(value)? {
        RawKey::Date(date) => Ok(date),
        _ => Err(PyTypeError::new_err("expected an exact Gregorian date")),
    }
}

pub(crate) fn temporal_instant(value: &Bound<'_, PyAny>) -> PyResult<Timestamp> {
    match capture_key(value)? {
        RawKey::Instant(instant) => Ok(instant),
        RawKey::LocalTimestamp(_) => Err(PyTypeError::new_err(
            "naive datetime without timezone cannot be interpreted as a UTC instant; supply an explicit timezone or TimeValues.local",
        )),
        _ => Err(PyTypeError::new_err(
            "expected an exact instant with timezone information",
        )),
    }
}

pub(crate) fn temporal_duration(value: &Bound<'_, PyAny>) -> PyResult<Duration> {
    match capture_key(value)? {
        RawKey::Duration(duration) => Ok(duration),
        _ => Err(PyTypeError::new_err("expected an exact elapsed duration")),
    }
}

pub(crate) fn temporal_local(value: &Bound<'_, PyAny>) -> PyResult<LocalTimestamp> {
    match capture_key(value)? {
        RawKey::LocalTimestamp(local) => Ok(local),
        _ => Err(PyTypeError::new_err(
            "expected a LocalTimestamp or naive datetime.datetime",
        )),
    }
}

pub(crate) fn capture_axis_window(window: &Bound<'_, PyTuple>) -> PyResult<(AxisValue, AxisValue)> {
    if window.len() != 2 {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "window must be a (min, max) tuple",
        ));
    }
    Ok((
        capture_axis_value(&window.get_item(0)?)?,
        capture_axis_value(&window.get_item(1)?)?,
    ))
}

pub(crate) fn is_temporal_like(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(value.is_instance_of::<PyCalendarDate>()
        || value.is_instance_of::<PyTimestamp>()
        || value.is_instance_of::<PyDuration>()
        || crate::input::instance(value, "datetime", "date")?
        || crate::input::instance(value, "datetime", "timedelta")?
        || crate::input::instance(value, "pandas", "Timestamp")?
        || crate::input::instance(value, "pandas", "Timedelta")?)
}

pub(crate) fn capture_axis_bound(value: &Bound<'_, PyAny>) -> PyResult<AxisBound> {
    if let Ok(quantity) = value.cast::<super::units::PyQuantity>() {
        return Ok(quantity.get().0.clone().into());
    }
    capture_axis_value(value).map(Into::into)
}

pub(crate) fn capture_axis_value(value: &Bound<'_, PyAny>) -> PyResult<AxisValue> {
    if value.is_instance_of::<PyBool>() || crate::input::instance(value, "numpy", "bool_")? {
        return Err(PyTypeError::new_err(
            "boolean values are not valid axis coordinates",
        ));
    }
    if value.is_instance_of::<PyLocalTimestamp>() {
        return Err(PyTypeError::new_err(
            "naive datetime without timezone is not a valid instant coordinate; attach a timezone or use Timestamp",
        ));
    }
    if crate::input::instance(value, "numpy", "timedelta64")? {
        return Err(PyTypeError::new_err(
            "use timedelta or Duration for an elapsed axis coordinate",
        ));
    }
    if crate::input::instance(value, "numpy", "datetime64")? {
        return Err(PyTypeError::new_err(
            "expected a finite number, datetime.date/Date, timezone-aware datetime/Timestamp, or timedelta/Duration",
        ));
    }
    if is_temporal_like(value)? {
        return match capture_key(value)? {
            RawKey::Date(date) => Ok(AxisValue::Date(date)),
            RawKey::Instant(ts) => Ok(AxisValue::Instant(ts)),
            RawKey::Duration(dur) => Ok(AxisValue::Duration(dur)),
            RawKey::LocalTimestamp(_) => Err(PyTypeError::new_err(
                "naive datetime without timezone is not a valid instant coordinate; attach a timezone or use Timestamp",
            )),
            _ => Err(PyTypeError::new_err(
                "expected a finite number, datetime.date/Date, timezone-aware datetime/Timestamp, or timedelta/Duration",
            )),
        };
    }
    Ok(AxisValue::Numeric(crate::input::numeric_argument(value)?))
}

pub(crate) fn axis_value_object(py: Python<'_>, value: &AxisValue) -> PyResult<Py<PyAny>> {
    match value {
        AxisValue::Numeric(n) => Ok(PyFloat::new(py, *n).into_any().unbind()),
        AxisValue::Date(d) => date_object(py, *d),
        AxisValue::Instant(ts) => Ok(Py::new(py, PyTimestamp { native: ts.clone() })?.into_any()),
        AxisValue::Duration(dur) => Ok(Py::new(py, PyDuration { native: *dur })?.into_any()),
        _ => Err(PyTypeError::new_err("unsupported native axis value")),
    }
}

fn nullable_values<T>(
    values: &Bound<'_, PyAny>,
    read: impl Fn(&Bound<'_, PyAny>) -> PyResult<T>,
) -> PyResult<Vec<Option<T>>> {
    values
        .try_iter()?
        .map(|value| {
            let value = value?;
            if value.is_none() {
                Ok(None)
            } else {
                read(&value).map(Some)
            }
        })
        .collect()
}

fn duration_unit(value: &Bound<'_, PyAny>) -> PyResult<DurationUnit> {
    Ok(
        match enum_value(value, "lichtung_plot.data", "DurationUnit")?.as_str() {
            "nanosecond" => DurationUnit::Nanosecond,
            "microsecond" => DurationUnit::Microsecond,
            "millisecond" => DurationUnit::Millisecond,
            "second" => DurationUnit::Second,
            "minute" => DurationUnit::Minute,
            "hour" => DurationUnit::Hour,
            "day" => DurationUnit::Day,
            "week" => DurationUnit::Week,
            _ => return Err(PyTypeError::new_err("unsupported elapsed duration unit")),
        },
    )
}

fn duration_unit_name(unit: DurationUnit) -> &'static str {
    match unit {
        DurationUnit::Nanosecond => "nanosecond",
        DurationUnit::Microsecond => "microsecond",
        DurationUnit::Millisecond => "millisecond",
        DurationUnit::Second => "second",
        DurationUnit::Minute => "minute",
        DurationUnit::Hour => "hour",
        DurationUnit::Day => "day",
        DurationUnit::Week => "week",
        _ => unreachable!("all current duration units"),
    }
}

column_value!(
    PyDateValues,
    "DateValues",
    DateValues,
    Option<Py<PyAny>>,
    |py, value: Option<Date>| value.map(|date| date_object(py, date)).transpose(),
    #[new]
    fn new(name: String, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: DateValues::nullable(name, nullable_values(values, temporal_date)?)
                .map_err(crate::native_error)?,
        })
    },
    #[staticmethod]
    fn ymd(name: String, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        let dates = nullable_values(values, |entry| {
            let (y, m, d) = entry.extract::<(i32, u8, u8)>()?;
            Date::new(y, m, d).map_err(crate::native_error)
        })?;
        Ok(Self {
            native: DateValues::nullable(name, dates).map_err(crate::native_error)?,
        })
    },
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);

column_value!(
    PyTimeValues,
    "TimeValues",
    TimeValues,
    Option<PyTimestamp>,
    |_, value: Option<&Timestamp>| Ok(value.cloned().map(|native| PyTimestamp { native })),
    #[new]
    fn new(name: String, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: TimeValues::nullable(name, nullable_values(values, temporal_instant)?)
                .map_err(crate::native_error)?,
        })
    },
    #[staticmethod]
    #[pyo3(signature = (name, offsets, units, *, calendar=None, time_scale=None))]
    fn from_cf(
        name: String,
        offsets: &Bound<'_, PyAny>,
        units: &Bound<'_, PyAny>,
        calendar: Option<&str>,
        time_scale: Option<&str>,
    ) -> PyResult<Self> {
        cf_time::column(name, offsets, units, calendar, time_scale).map(|native| Self { native })
    },
    #[getter]
    fn cf_reference(&self) -> Option<PyCfTimeReference> {
        self.native.cf_reference().cloned().map(PyCfTimeReference)
    },
    #[staticmethod]
    #[pyo3(signature = (name, seconds, nanos=None))]
    fn unix(
        name: String,
        seconds: &Bound<'_, PyAny>,
        nanos: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        if let Some(nanos) = nanos {
            let secs = nullable_values(seconds, |entry| {
                if !entry.is_instance_of::<PyInt>() || entry.is_instance_of::<PyBool>() {
                    return Err(PyTypeError::new_err(
                        "seconds entries must be exact integers",
                    ));
                }
                entry.extract::<i64>()
            })?;
            let ns = nullable_values(nanos, |entry| {
                if !entry.is_instance_of::<PyInt>() || entry.is_instance_of::<PyBool>() {
                    return Err(PyTypeError::new_err("nanos entries must be exact integers"));
                }
                entry.extract::<u32>()
            })?;
            if secs.len() != ns.len() {
                return Err(crate::data_error(format!(
                    "TimeValues.unix seconds length ({}) must match nanos length ({})",
                    secs.len(),
                    ns.len()
                )));
            }
            let out = secs
                .into_iter()
                .zip(ns)
                .map(|(s, n)| match (s, n) {
                    (None, None) => Ok(None),
                    (Some(s), Some(n)) => Timestamp::from_unix(s, n)
                        .map(Some)
                        .map_err(crate::native_error),
                    _ => Err(crate::data_error(
                        "TimeValues.unix null mask must match between seconds and nanos",
                    )),
                })
                .collect::<PyResult<Vec<_>>>()?;
            return Ok(Self {
                native: TimeValues::nullable(name, out).map_err(crate::native_error)?,
            });
        }
        let out = nullable_values(seconds, |entry| {
            let (s, n) = if entry.is_instance_of::<PyInt>() && !entry.is_instance_of::<PyBool>() {
                (entry.extract::<i64>()?, 0_u32)
            } else {
                entry.extract::<(i64, u32)>()?
            };
            Timestamp::from_unix(s, n).map_err(crate::native_error)
        })?;
        Ok(Self {
            native: TimeValues::nullable(name, out).map_err(crate::native_error)?,
        })
    },
    #[staticmethod]
    fn unix_ns(name: String, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        let nanos = nullable_values(values, |entry| {
            if !entry.is_instance_of::<PyInt>() || entry.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err(
                    "TimeValues.unix_ns entries must be exact integers or None",
                ));
            }
            entry.extract::<i128>()
        })?;
        Ok(Self {
            native: TimeValues::unix_ns(name, nanos).map_err(crate::native_error)?,
        })
    },
    #[staticmethod]
    fn local(name: String, times: &Bound<'_, PyAny>, zone: &PyTimeZone) -> PyResult<Self> {
        let locals = nullable_values(times, temporal_local)?;
        Ok(Self {
            native: TimeValues::local(name, locals, &zone.native).map_err(crate::native_error)?,
        })
    },
    #[staticmethod]
    fn local_with_folds(
        name: String,
        times: &Bound<'_, PyAny>,
        zone: &PyTimeZone,
        folds: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let locals = nullable_values(times, temporal_local)?;
        let fold_values = nullable_values(folds, |entry| {
            if !entry.is_instance_of::<PyInt>() || entry.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err("DST fold must be 0, 1, or None"));
            }
            entry.extract::<u8>()
        })?;
        Ok(Self {
            native: TimeValues::local_with_folds(name, locals, &zone.native, fold_values)
                .map_err(crate::native_error)?,
        })
    },
    #[getter]
    fn default_display_zone(&self) -> PyTimeZone {
        PyTimeZone {
            native: self.native.default_display_zone(),
        }
    },
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);

column_value!(
    PyDurationValues,
    "DurationValues",
    DurationValues,
    Option<PyDuration>,
    |_, value: Option<Duration>| Ok(value.map(|native| PyDuration { native })),
    #[new]
    #[pyo3(signature=(name, values, *, unit))]
    fn new(name: String, values: &Bound<'_, PyAny>, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let unit = duration_unit(unit)?;
        let values = nullable_values(values, |value| {
            if value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyBool>() {
                Duration::from_units(value.extract()?, unit).map_err(crate::native_error)
            } else {
                temporal_duration(value)
            }
        })?;
        Ok(Self {
            native: DurationValues::nullable(name, unit, values).map_err(crate::native_error)?,
        })
    },
    #[getter]
    fn unit(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.data",
            "DurationUnit",
            duration_unit_name(self.native.unit()),
        )
    },
    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.row_slot(at))
    },
    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.len())?;
        Ok(self.native.source_slot(at))
    }
);

fn array_element_name(element: ArrayElementType) -> &'static str {
    match element {
        ArrayElementType::F64 => "f64",
        ArrayElementType::U8 => "u8",
        ArrayElementType::Integer => "integer",
        ArrayElementType::Bool => "bool",
        ArrayElementType::RawKey => "raw_key",
        ArrayElementType::Color => "color",
        ArrayElementType::Text => "text",
        ArrayElementType::Date => "date",
        ArrayElementType::Instant => "instant",
        ArrayElementType::Duration => "duration",
        ArrayElementType::Index => "index",
        ArrayElementType::PointShape => "point_shape",
        ArrayElementType::LinePattern => "line_pattern",
        ArrayElementType::Paint => "paint",
        _ => unreachable!("all current array element types"),
    }
}

#[pyclass(
    name = "ArrayValueType",
    module = "lichtung_plot.data",
    frozen,
    eq,
    hash,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PyArrayValueType {
    native: ArrayValueType,
}

#[pymethods]
impl PyArrayValueType {
    #[getter]
    fn element(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.data",
            "ArrayElementType",
            array_element_name(self.native.element()),
        )
    }
    #[getter]
    fn rank(&self) -> usize {
        self.native.rank()
    }
}

fn array_shape(shape: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
    shape
        .try_iter()?
        .map(|value| {
            let value = value?;
            if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err("array extents must be integers"));
            }
            value.extract::<usize>().map_err(|_| {
                PyTypeError::new_err("array extents must be nonnegative and fit usize")
            })
        })
        .collect()
}

fn array_cells<T>(
    shape: &[usize],
    values: &Bound<'_, PyAny>,
    read: impl Fn(&Bound<'_, PyAny>) -> PyResult<T>,
) -> PyResult<Vec<Option<T>>> {
    let count = if shape.contains(&0) {
        Some(0)
    } else {
        shape
            .iter()
            .try_fold(1usize, |count, &extent| count.checked_mul(extent))
    }
    .ok_or_else(|| crate::data_error("array shape exceeds supported element count"))?;
    let mut captured = Vec::new();
    for value in values.try_iter()? {
        if captured.len() == count {
            return Err(crate::data_error(
                "too many values for the actual array shape",
            ));
        }
        let value = value?;
        captured.push(if value.is_none() {
            None
        } else {
            Some(read(&value)?)
        });
    }
    Ok(captured)
}

fn numeric_cell(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    if value.is_instance_of::<PyBool>()
        || !(value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
    {
        return Err(PyTypeError::new_err(
            "binary64 array values must be numeric",
        ));
    }
    value.extract()
}

fn integer_cell(value: &Bound<'_, PyAny>) -> PyResult<ExactInteger> {
    if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(
            "exact integer array values must be integers",
        ));
    }
    exact_integer(value)
}

fn byte_cell(value: &Bound<'_, PyAny>) -> PyResult<u8> {
    if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(
            "byte array values must be exact integers",
        ));
    }
    value.extract()
}

fn boolean_cell(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err("Boolean array values must be bool"));
    }
    value.extract()
}

fn color_cell(value: &Bound<'_, PyAny>) -> PyResult<lichtung_plot::Color> {
    Ok(value.extract::<PyRef<'_, super::PyColor>>()?.native)
}

fn text_cell(value: &Bound<'_, PyAny>) -> PyResult<lichtung_plot::Text> {
    Ok(value.extract::<PyRef<'_, super::PyText>>()?.native.clone())
}

#[pyclass(
    name = "NdArray",
    module = "lichtung_plot.data",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyNdArray {
    pub(crate) native: ArrayValues,
}

#[pymethods]
impl PyNdArray {
    #[new]
    #[pyo3(signature=(shape, values, *, element))]
    fn new(
        shape: &Bound<'_, PyAny>,
        values: &Bound<'_, PyAny>,
        element: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let shape = array_shape(shape)?;
        let element = enum_value(element, "lichtung_plot.data", "ArrayElementType")?;
        macro_rules! array {
            ($variant:ident, $read:ident) => {
                ArrayValues::$variant(
                    NdArray::nullable(
                        shape.as_slice().try_into().expect("checked array rank"),
                        array_cells(&shape, values, $read)?,
                    )
                    .map_err(crate::native_error)?,
                )
            };
        }
        let native = match (element.as_str(), shape.len()) {
            ("f64", 2) => array!(F64D2, numeric_cell),
            ("f64", 3) => array!(F64D3, numeric_cell),
            ("f64", 4) => array!(F64D4, numeric_cell),
            ("u8", 3) => array!(U8D3, byte_cell),
            ("u8", 4) => array!(U8D4, byte_cell),
            ("integer", 2) => array!(IntegerD2, integer_cell),
            ("integer", 3) => array!(IntegerD3, integer_cell),
            ("bool", 2) => array!(BoolD2, boolean_cell),
            ("bool", 3) => array!(BoolD3, boolean_cell),
            ("raw_key", 2) => array!(RawKeyD2, capture_key),
            ("raw_key", 3) => array!(RawKeyD3, capture_key),
            ("color", 1) => array!(ColorD1, color_cell),
            ("color", 2) => array!(ColorD2, color_cell),
            ("color", 3) => array!(ColorD3, color_cell),
            ("text", 2) => array!(TextD2, text_cell),
            ("date", 2) => array!(DateD2, temporal_date),
            ("instant", 2) => array!(InstantD2, temporal_instant),
            ("duration", 2) => array!(DurationD2, temporal_duration),
            _ => {
                return Err(PyTypeError::new_err(
                    "unsupported native array element type and rank",
                ))
            }
        };
        Ok(Self { native })
    }

    #[getter]
    fn shape(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(PyTuple::new(py, self.native.shape())?.into_any().unbind())
    }
    #[getter]
    fn array_type(&self) -> PyArrayValueType {
        PyArrayValueType {
            native: self.native.array_type(),
        }
    }
    fn __getitem__(&self, at: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let shape = self.native.shape();
        let indices = array_indices(&shape, at)?;
        let offset = indices
            .into_iter()
            .zip(shape)
            .fold(0, |offset, (at, extent)| offset * extent + at);
        array_item(&self.native, offset, at.py())
    }
    fn is_valid(&self, index: &Bound<'_, PyAny>) -> PyResult<bool> {
        let indices = array_indices(&self.native.shape(), index)?;
        Ok(self.native.is_valid(&indices).expect("checked array index"))
    }
    fn __iter__(&self) -> PyNdArrayIter {
        PyNdArrayIter {
            native: self.native.clone(),
            next: 0,
        }
    }
    #[classmethod]
    fn __class_getitem__(
        cls: &Bound<'_, pyo3::types::PyType>,
        item: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        Ok(PyModule::import(cls.py(), "types")?
            .getattr("GenericAlias")?
            .call1((cls, item))?
            .unbind())
    }
}

fn array_indices(shape: &[usize], at: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
    let tuple = at
        .cast::<PyTuple>()
        .map_err(|_| PyTypeError::new_err("array index must be a full-rank integer tuple"))?;
    let original = tuple
        .iter()
        .map(|part| {
            if !part.is_instance_of::<PyInt>() || part.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err("value index must be an integer"));
            }
            exact_integer(&part)
        })
        .collect::<PyResult<Vec<_>>>()?;
    let out_of_bounds = || {
        crate::errors::index_failure(
            original.clone(),
            Some(shape.to_vec()),
            lichtung_plot::errors::OperationPhase::Check,
            "array index is outside its actual rank or shape",
        )
    };
    if original.len() != shape.len() {
        return Err(out_of_bounds());
    }
    original
        .iter()
        .zip(shape)
        .map(|(index, &extent)| {
            let signed = index.to_i128().ok_or_else(&out_of_bounds)?;
            let extent = i128::try_from(extent).map_err(|_| out_of_bounds())?;
            let index = if signed < 0 { signed + extent } else { signed };
            if !(0..extent).contains(&index) {
                return Err(out_of_bounds());
            }
            usize::try_from(index).map_err(|_| out_of_bounds())
        })
        .collect()
}

#[pyclass(
    name = "_NdArrayIterator",
    module = "lichtung_plot._native",
    skip_from_py_object
)]
struct PyNdArrayIter {
    native: ArrayValues,
    next: usize,
}

#[pymethods]
impl PyNdArrayIter {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        if self.next == self.native.len() {
            return Ok(None);
        }
        let item = array_item(&self.native, self.next, py)?;
        self.next += 1;
        Ok(Some(item))
    }
}

fn array_item(array: &ArrayValues, offset: usize, py: Python<'_>) -> PyResult<Py<PyAny>> {
    macro_rules! item {
        ($array:expr, $convert:expr) => {{
            match $array.iter().nth(offset).expect("checked array slot") {
                Some(value) => ($convert)(value),
                None => Ok(py.None()),
            }
        }};
    }
    macro_rules! primitive {
        ($array:expr, $ty:ty) => {
            item!($array, |value: &$ty| Ok((*value)
                .into_pyobject(py)?
                .into_any()
                .unbind()))
        };
    }
    let color = |value: &lichtung_plot::Color| {
        Ok(Py::new(py, super::PyColor { native: *value })?.into_any())
    };
    let boolean = |value: &bool| Ok(PyBool::new(py, *value).to_owned().into_any().unbind());
    match array {
        ArrayValues::F64D2(array) => primitive!(array, f64),
        ArrayValues::F64D3(array) => primitive!(array, f64),
        ArrayValues::F64D4(array) => primitive!(array, f64),
        ArrayValues::U8D3(array) => primitive!(array, u8),
        ArrayValues::U8D4(array) => primitive!(array, u8),
        ArrayValues::IntegerD2(array) => item!(array, |value| integer_object(py, value)),
        ArrayValues::IntegerD3(array) => item!(array, |value| integer_object(py, value)),
        ArrayValues::BoolD2(array) => item!(array, boolean),
        ArrayValues::BoolD3(array) => item!(array, boolean),
        ArrayValues::RawKeyD2(array) => item!(array, |value| key_object(py, value)),
        ArrayValues::RawKeyD3(array) => item!(array, |value| key_object(py, value)),
        ArrayValues::ColorD1(array) => item!(array, color),
        ArrayValues::ColorD2(array) => item!(array, color),
        ArrayValues::ColorD3(array) => item!(array, color),
        ArrayValues::TextD2(array) => item!(array, |value: &lichtung_plot::Text| Ok(Py::new(
            py,
            super::PyText {
                native: value.clone()
            }
        )?
        .into_any())),
        ArrayValues::DateD2(array) => item!(array, |value: &Date| date_object(py, *value)),
        ArrayValues::InstantD2(array) => item!(array, |value: &Timestamp| Ok(Py::new(
            py,
            PyTimestamp {
                native: value.clone()
            }
        )?
        .into_any())),
        ArrayValues::DurationD2(array) => item!(array, |value: &Duration| Ok(Py::new(
            py,
            PyDuration { native: *value }
        )?
        .into_any())),
        _ => Err(PyTypeError::new_err("unsupported native array type")),
    }
}
pub(super) fn status_name(status: lichtung_plot::data::EstimateStatus) -> &'static str {
    match status {
        lichtung_plot::data::EstimateStatus::Estimated => "estimated",
        lichtung_plot::data::EstimateStatus::NotEstimable => "not_estimable",
    }
}

#[pyclass(
    name = "EstimateStatusBinding",
    module = "lichtung_plot.data",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyEstimateStatusBinding {
    pub(crate) native: lichtung_plot::data::EstimateStatusBinding,
}

#[pymethods]
impl PyEstimateStatusBinding {
    #[getter]
    fn statuses<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.statuses().iter().copied().map(status_name))
    }

    #[getter]
    fn source(&self) -> source::PyDataSourceInfo {
        source::PyDataSourceInfo {
            native: self.native.get_source().clone(),
        }
    }

    fn get_boolean(&self) -> Option<PyBooleanValues> {
        self.native
            .get_boolean()
            .cloned()
            .map(|native| PyBooleanValues { native })
    }

    fn row_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.statuses().len())?;
        Ok(self.native.row_slot(at))
    }

    fn source_slot(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        let at = index(value, self.native.statuses().len())?;
        Ok(self.native.source_slot(at))
    }

    fn get_categorical<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<(PyCategoryValues, Bound<'py, PyTuple>)>> {
        self.native
            .get_categorical()
            .map(|(values, mapping)| {
                Ok((
                    PyCategoryValues {
                        native: values.clone(),
                    },
                    PyTuple::new(
                        py,
                        mapping
                            .iter()
                            .map(|(key, status)| (key.as_str(), status_name(*status))),
                    )?,
                ))
            })
            .transpose()
    }
}
pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyNumericValues>()?;
    module.add_class::<PyCategoryValues>()?;
    module.add_class::<PyTextValues>()?;
    module.add_class::<PyBooleanValues>()?;
    module.add_class::<PyIntegerValues>()?;
    module.add_class::<PyRawKeyValues>()?;
    module.add_class::<PyBounds>()?;
    module.add_class::<PyNamedKeyValues>()?;
    module.add_class::<PyKeyColumns>()?;
    module.add_class::<PyDuration>()?;
    module.add_class::<PyTimeZone>()?;
    module.add_class::<PyCalendarDate>()?;
    module.add_class::<PyTimestamp>()?;
    module.add_class::<PyLocalTimestamp>()?;
    module.add_class::<PyIntervalKey>()?;
    module.add_class::<PyUnavailableKey>()?;
    module.add_class::<PyDateValues>()?;
    module.add_class::<PyCfTimeReference>()?;
    module.add_class::<PyTimeValues>()?;
    module.add_class::<PyDurationValues>()?;
    module.add_class::<PyArrayValueType>()?;
    module.add_class::<PyNdArray>()?;
    module.add_class::<PyEstimateStatusBinding>()?;
    module.add_class::<PyPanelData>()?;
    source::register(module)?;
    access::register(module)?;
    module.add_class::<PyNdArrayIter>()
}
