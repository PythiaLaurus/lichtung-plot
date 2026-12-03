//! Read-only, owned scientific values and complete external keys.

use lichtung_plot::{
    data::{
        Bounds, Date, Duration, ExactInteger, IntegerValues, IntervalClosed, IntervalKey,
        KeyColumns, KeyValues, LocalTimestamp, NamedKeyValues, RawKey, RawKeyValues, TimeZone,
        Timestamp, UnavailableKey,
    },
    BooleanValues, CategoryValues, NumericValues,
};
use pyo3::{
    exceptions::{PyIndexError, PyTypeError},
    prelude::*,
    types::{PyBool, PyBytes, PyFloat, PyInt, PyString, PyTuple},
};

fn index(value: &Bound<'_, PyAny>, length: usize) -> PyResult<usize> {
    if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err("value index must be an integer"));
    }
    let index = value
        .extract::<isize>()
        .map_err(|_| PyIndexError::new_err("value index out of bounds"))?;
    let index = if index < 0 {
        length.checked_sub(index.unsigned_abs())
    } else {
        usize::try_from(index).ok()
    };
    index
        .filter(|&index| index < length)
        .ok_or_else(|| PyIndexError::new_err("value index out of bounds"))
}

macro_rules! column_value {
    ($class:ident, $name:literal, $native:ty, $element:ty, $read:expr $(, $extra:item)*) => {
        #[pyclass(name = $name, module = "lichtung_plot.data", frozen, eq, sequence, skip_from_py_object)]
        #[derive(Clone, PartialEq, Eq)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }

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

            fn is_valid(&self, value: &Bound<'_, PyAny>) -> PyResult<bool> {
                let at = index(value, self.native.len())?;
                Ok(self.native.is_valid(at).expect("checked value index"))
            }
            $($extra)*
        }
    };
}

column_value!(
    PyNumericValues,
    "NumericValues",
    NumericValues,
    Option<f64>,
    |_, value| Ok(value)
);
column_value!(
    PyCategoryValues,
    "CategoryValues",
    CategoryValues,
    Option<String>,
    |_, value: Option<&str>| Ok(value.map(str::to_owned)),
    #[getter]
    fn levels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.levels())
    }
);
column_value!(
    PyBooleanValues,
    "BooleanValues",
    BooleanValues,
    Option<bool>,
    |_, value| Ok(value)
);
column_value!(
    PyIntegerValues,
    "IntegerValues",
    IntegerValues,
    Option<Py<PyAny>>,
    |py, value: Option<&ExactInteger>| value.map(|value| integer_object(py, value)).transpose()
);
column_value!(
    PyRawKeyValues,
    "RawKeyValues",
    RawKeyValues,
    Option<Py<PyAny>>,
    |py, value: Option<&RawKey>| value.map(|value| key_object(py, value)).transpose(),
    #[getter]
    fn levels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .levels()
                .iter()
                .map(|key| key_object(py, key))
                .collect::<PyResult<Vec<_>>>()?,
        )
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
        let value = self
            .native
            .get(&key_value)
            .map_err(|_| pyo3::exceptions::PyKeyError::new_err("no such key column"))?;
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
struct PyDuration {
    native: Duration,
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
struct PyTimeZone {
    native: TimeZone,
}

#[pymethods]
impl PyTimeZone {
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
struct PyTimestamp {
    native: Timestamp,
}

#[pymethods]
impl PyTimestamp {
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
struct PyLocalTimestamp {
    native: LocalTimestamp,
}

#[pymethods]
impl PyLocalTimestamp {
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
        match self.native.closed() {
            IntervalClosed::Left => "left",
            IntervalClosed::Right => "right",
            IntervalClosed::Both => "both",
            IntervalClosed::Neither => "neither",
        }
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

fn integer_object(py: Python<'_>, integer: &ExactInteger) -> PyResult<Py<PyAny>> {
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

fn date_object(py: Python<'_>, date: Date) -> PyResult<Py<PyAny>> {
    Ok(PyModule::import(py, "datetime")?
        .getattr("date")?
        .call1((date.year(), date.month(), date.day()))?
        .unbind())
}

pub(super) fn key_object(py: Python<'_>, key: &RawKey) -> PyResult<Py<PyAny>> {
    Ok(match key {
        RawKey::String(value) => PyString::new(py, value).into_any().unbind(),
        RawKey::Integer(value) => return integer_object(py, value),
        RawKey::Boolean(value) => PyBool::new(py, *value).to_owned().into_any().unbind(),
        RawKey::Float(value) => PyFloat::new(py, *value).into_any().unbind(),
        RawKey::Tuple(values) => PyTuple::new(
            py,
            values
                .iter()
                .map(|key| key_object(py, key))
                .collect::<PyResult<Vec<_>>>()?,
        )?
        .into_any()
        .unbind(),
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

/// Capture the exact portable identity of an actual admitted source key. A
/// foreign object without a portable representation receives an unavailable identity.
pub(crate) fn capture_key(value: &Bound<'_, PyAny>) -> PyResult<RawKey> {
    if let Ok(key) = value.extract::<PyRef<'_, PyUnavailableKey>>() {
        return Ok(RawKey::Unavailable(key.native.clone()));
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

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyNumericValues>()?;
    module.add_class::<PyCategoryValues>()?;
    module.add_class::<PyBooleanValues>()?;
    module.add_class::<PyIntegerValues>()?;
    module.add_class::<PyRawKeyValues>()?;
    module.add_class::<PyBounds>()?;
    module.add_class::<PyNamedKeyValues>()?;
    module.add_class::<PyKeyColumns>()?;
    module.add_class::<PyDuration>()?;
    module.add_class::<PyTimeZone>()?;
    module.add_class::<PyTimestamp>()?;
    module.add_class::<PyLocalTimestamp>()?;
    module.add_class::<PyIntervalKey>()?;
    module.add_class::<PyUnavailableKey>()
}
