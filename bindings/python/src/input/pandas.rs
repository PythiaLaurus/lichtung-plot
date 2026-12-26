//! Public pandas interfaces, exact complete keys, and bound-only value imports.

use std::cell::Cell;

use pyo3::exceptions::{PyKeyError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PySlice, PyString, PyTuple};

use super::array::{self, Dtype, Role, Scratch};

pub(super) struct Table<'py> {
    object: Bound<'py, PyAny>,
    columns: Bound<'py, PyAny>,
    pub(super) keys: Vec<Bound<'py, PyAny>>,
    pub(super) shape: (usize, usize),
    bound: Vec<Cell<bool>>,
}

impl<'py> Table<'py> {
    pub(super) fn new(object: &Bound<'py, PyAny>) -> PyResult<Self> {
        let shape = object.getattr("shape")?.extract::<(usize, usize)>()?;
        let kwargs = PyDict::new(object.py());
        kwargs.set_item("deep", true)?;
        let columns = object
            .getattr("columns")?
            .call_method("copy", (), Some(&kwargs))?;
        let keys = columns
            .call_method0("to_list")?
            .cast_into::<PyList>()?
            .iter()
            .collect::<Vec<_>>();
        if keys.len() != shape.1 {
            return Err(crate::data_error("pandas columns and shape disagree"));
        }
        Ok(Self {
            object: object.clone(),
            columns,
            bound: keys.iter().map(|_| Cell::new(false)).collect(),
            keys,
            shape,
        })
    }

    pub(super) fn verify(&self) -> PyResult<()> {
        let columns = self.object.getattr("columns")?;
        if self.object.getattr("shape")?.extract::<(usize, usize)>()? != self.shape
            || !columns
                .call_method1("equals", (&self.columns,))?
                .extract::<bool>()?
        {
            return Err(crate::data_error(
                "pandas schema changed during input preparation",
            ));
        }
        if self.bound.iter().any(Cell::get) {
            let keys = columns.call_method0("to_list")?.cast_into::<PyList>()?;
            if keys.len() != self.keys.len() {
                return Err(crate::data_error(
                    "pandas schema changed during input preparation",
                ));
            }
            // Canonical Index equality does not prove the original declaration
            // still has the same type, or the same unavailable object identity.
            // Check every selected slot, including ones imported before a later
            // field's hash/equality/display callback reentered the host table.
            for (index, (original, bound)) in self.keys.iter().zip(&self.bound).enumerate() {
                if bound.get()
                    && !same_captured_key(original, &keys.get_item(index)?, KeyMatch::OriginalSlot)?
                {
                    return Err(crate::data_error(
                        "pandas bound column identity changed during input preparation",
                    ));
                }
            }
        }
        if !self.object.getattr("columns")?.is(&columns)
            || self.object.getattr("shape")?.extract::<(usize, usize)>()? != self.shape
        {
            return Err(crate::data_error(
                "pandas schema changed during input preparation",
            ));
        }
        Ok(())
    }

    /// Registry probes require a unique complete locator, without selecting data.
    pub(super) fn exact(&self, query: &Bound<'_, PyAny>) -> PyResult<Option<usize>> {
        self.locate(query, true)
    }

    fn locate(&self, query: &Bound<'_, PyAny>, missing_ok: bool) -> PyResult<Option<usize>> {
        query.hash()?;
        let pd = PyModule::import(query.py(), "pandas")?;
        if self.columns.is_instance(&pd.getattr("MultiIndex")?)? {
            let Ok(tuple) = query.cast::<PyTuple>() else {
                return Ok(None);
            };
            if tuple.len() != self.columns.getattr("nlevels")?.extract::<usize>()? {
                return Ok(None);
            }
        }
        let mut complete = false;
        for actual in &self.keys {
            if complete_equal(actual, query)? {
                complete = true;
                break;
            }
        }
        if !complete {
            return Ok(None);
        }
        // A unique integer locator alone would admit partial date/Interval queries.
        let loc = match self.columns.call_method1("get_loc", (query,)) {
            Ok(loc) => loc,
            Err(error) if missing_ok && error.is_instance_of::<PyKeyError>(query.py()) => {
                return Ok(None)
            }
            Err(error) => return Err(error),
        };
        let candidates = self.locator_slots(&loc)?;
        let mut complete = Vec::new();
        for index in candidates {
            let canonical = self.keys.get(index).ok_or_else(|| {
                crate::data_error("pandas returned an out-of-bounds column locator")
            })?;
            if complete_equal(canonical, query)? {
                complete.push(index);
            }
        }
        match complete.as_slice() {
            [] => Ok(None),
            [index] => Ok(Some(*index)),
            _ if missing_ok => Ok(None),
            _ => {
                use lichtung_plot::{
                    data::MemberAddress,
                    errors::{
                        Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext,
                        OperationPhase,
                    },
                    Error,
                };
                let key = crate::values::data::capture_key(query)?;
                Err(crate::native_error(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::Ambiguous {
                            candidates: complete
                                .into_iter()
                                .map(|slot| DiagnosticReference::Member {
                                    domain: None,
                                    address: MemberAddress::Slot(slot),
                                })
                                .collect(),
                        },
                        "pandas column selection matches multiple complete labels",
                    )
                    .with_context(
                        ErrorContext::new()
                            .with_operation(OperationPhase::Bind)
                            .with_binding(key),
                    ),
                )))
            }
        }
    }

    fn locator_slots(&self, loc: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
        if !loc.is_instance_of::<PyBool>()
            && (loc.is_instance_of::<PyInt>() || super::instance(loc, "numpy", "integer")?)
        {
            return Ok(vec![loc.extract()?]);
        }
        if let Ok(slice) = loc.cast::<PySlice>() {
            let length = isize::try_from(self.shape.1).map_err(|_| {
                crate::data_error("pandas column count exceeds Python indexing range")
            })?;
            let indices = slice.indices(length)?;
            let mut result = Vec::with_capacity(indices.slicelength);
            let mut index = indices.start;
            for position in 0..indices.slicelength {
                result.push(
                    usize::try_from(index).map_err(|_| {
                        crate::data_error("pandas returned a negative column locator")
                    })?,
                );
                if position + 1 < indices.slicelength {
                    index = index
                        .checked_add(indices.step)
                        .ok_or_else(|| crate::data_error("pandas locator step overflowed"))?;
                }
            }
            return Ok(result);
        }
        if super::instance(loc, "numpy", "ndarray")? {
            let values = loc.call_method0("tolist")?.cast_into::<PyList>()?;
            if values.len() != self.shape.1
                || values.iter().any(|value| !value.is_instance_of::<PyBool>())
            {
                return Err(crate::data_error(
                    "pandas Boolean column locator does not align with the schema",
                ));
            }
            let mut result = Vec::new();
            for (index, value) in values.iter().enumerate() {
                if value.extract::<bool>()? {
                    result.push(index);
                }
            }
            return Ok(result);
        }
        Err(crate::data_error(
            "pandas returned an unsupported column locator",
        ))
    }

    pub(super) fn require(&self, query: &Bound<'_, PyAny>) -> PyResult<usize> {
        // Preserve pandas/user exception context on the actual requested key.
        // Registry probes alone interpret get_loc's missing-key protocol.
        let index = self.locate(query, false)?.ok_or_else(|| {
            crate::errors::key_error(
                query,
                lichtung_plot::errors::OperationPhase::Bind,
                "expected one exact complete pandas column label",
            )
        })?;
        self.bound[index].set(true);
        Ok(index)
    }

    fn verify_column(&self, index: usize) -> PyResult<()> {
        self.bound[index].set(true);
        self.verify()?;
        // Index.equals alone can equate missing labels which the actual locator
        // distinguishes. Reprove this bound slot against current original keys
        // before/after iloc; unused duplicate labels remain metadata-only.
        let current = Self::new(&self.object)?;
        if current.exact(&self.keys[index])? != Some(index)
            || !same_captured_key(
                &self.keys[index],
                &current.keys[index],
                KeyMatch::OriginalSlot,
            )?
        {
            return Err(crate::data_error(
                "pandas bound column identity changed during input preparation",
            ));
        }
        current.verify()?;
        self.verify()
    }

    pub(super) fn selected_series(&self, index: usize) -> PyResult<Bound<'py, PyAny>> {
        self.verify_column(index)?;
        let series = self
            .object
            .getattr("iloc")?
            .get_item((PySlice::full(self.object.py()), index))?;
        let name = series.getattr("name")?;
        if !complete_equal(&name, &self.keys[index])?
            || !same_captured_key(&self.keys[index], &name, KeyMatch::SelectedName)?
        {
            return Err(crate::data_error(
                "pandas selected a different column during preparation",
            ));
        }
        Ok(series)
    }

    pub(super) fn import(&self, index: usize, role: Role) -> PyResult<Scratch> {
        let series = self.selected_series(index)?;
        let data = series_values(&series, role)?;
        self.verify_column(index)?;
        if data.shape() != (self.shape.0, 1) {
            return Err(crate::data_error(
                "pandas selected column has changed shape",
            ));
        }
        Ok(data)
    }

    /// Snapshot actual external keys, without coercing them into string
    /// categories or interpreting the source's positions as host-column keys.
    pub(super) fn raw_key_column(&self, index: usize) -> PyResult<Vec<Bound<'py, PyAny>>> {
        let series = self.selected_series(index)?;
        let keys = series_keys(&series)?;
        self.verify_column(index)?;
        if keys.len() != self.shape.0 {
            return Err(crate::data_error("selected key column changed length"));
        }
        Ok(keys)
    }

    pub(super) fn dtypes(&self) -> PyResult<Vec<Bound<'py, PyAny>>> {
        // dtypes is schema metadata, not a whole-table observation conversion.
        let dtypes = self.object.getattr("dtypes")?.call_method0("to_list")?;
        let dtypes = dtypes.cast::<PyList>()?;
        if dtypes.len() != self.shape.1 {
            return Err(crate::data_error(
                "pandas dtype metadata changed during preparation",
            ));
        }
        Ok(dtypes.iter().collect())
    }

    pub(super) fn numeric_indices(&self) -> PyResult<Vec<usize>> {
        let mut result = Vec::new();
        for (index, dtype) in self.dtypes()?.iter().enumerate() {
            if logical_dtype(dtype)?.is_some_and(Dtype::numeric) {
                self.require(&self.keys[index])?;
                result.push(index);
            }
        }
        self.verify()?;
        Ok(result)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyMatch {
    OriginalSlot,
    SelectedName,
    Identity,
}

/// A locator may compare different original types as equal. Snapshot keys
/// must retain their original type. The selected Series name may use pandas'
/// equivalent scalar boxing (e.g. a NumPy integer instead of a Python int).
pub(super) fn same_captured_key(
    original: &Bound<'_, PyAny>,
    current: &Bound<'_, PyAny>,
    mode: KeyMatch,
) -> PyResult<bool> {
    use crate::values::data::capture_key;
    use lichtung_plot::data::RawKey;
    if original.is(current) {
        return Ok(true);
    }
    if mode == KeyMatch::OriginalSlot && !original.get_type().is(current.get_type()) {
        return Ok(false);
    }
    if let (Ok(left), Ok(right)) = (original.cast::<PyTuple>(), current.cast::<PyTuple>()) {
        if left.len() != right.len() {
            return Ok(false);
        }
        for (left, right) in left.iter().zip(right.iter()) {
            if !same_captured_key(&left, &right, mode)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    let original_key = capture_key(original)?;
    let current_key = capture_key(current)?;
    if original_key == current_key {
        return Ok(true);
    }
    // Pandas can box a missing floating key afresh without changing its
    // complete identity. Only actual NaN scalars with identical binary64 bits
    // qualify here, and only when checking the same pinned source slot.
    // An independent key join has no such evidence of source identity.
    if mode != KeyMatch::Identity
        && matches!(
            (&original_key, &current_key),
            (RawKey::Unavailable(_), RawKey::Unavailable(_))
        )
        && (original.is_instance_of::<PyFloat>() || super::instance(original, "numpy", "floating")?)
        && (current.is_instance_of::<PyFloat>() || super::instance(current, "numpy", "floating")?)
    {
        let original: f64 = original.extract()?;
        let current: f64 = current.extract()?;
        return Ok(original.is_nan() && original.to_bits() == current.to_bits());
    }
    Ok(false)
}

/// Object singleton equality proves complete values without invoking a query API.
/// Original get_loc remains the uniqueness/missing-equivalence authority.
pub(super) fn complete_equal(
    actual: &Bound<'_, PyAny>,
    query: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    match (actual.cast::<PyTuple>(), query.cast::<PyTuple>()) {
        (Ok(left), Ok(right)) => {
            if left.len() != right.len() {
                return Ok(false);
            }
            for (left, right) in left.iter().zip(right.iter()) {
                if !complete_equal(&left, &right)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        (Ok(_), Err(_)) | (Err(_), Ok(_)) => return Ok(false),
        (Err(_), Err(_)) => {}
    }
    let left = singleton_index(actual)?;
    let right = singleton_index(query)?;
    left.call_method1("equals", (right,))?.extract()
}

fn singleton_index<'py>(key: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    let pd = PyModule::import(key.py(), "pandas")?;
    let kwargs = PyDict::new(key.py());
    kwargs.set_item("dtype", "object")?;
    kwargs.set_item("tupleize_cols", false)?;
    pd.getattr("Index")?
        .call((PyList::new(key.py(), [key])?,), Some(&kwargs))
}

/// A direct Series name has no parent Index. Use an actual singleton object
/// Index's complete-key and locator semantics, including distinct missing keys.
pub(super) fn same_key(actual: &Bound<'_, PyAny>, query: &Bound<'_, PyAny>) -> PyResult<bool> {
    query.hash()?;
    if !complete_equal(actual, query)? {
        return Ok(false);
    }
    let index = singleton_index(actual)?;
    let loc = match index.call_method1("get_loc", (query,)) {
        Ok(loc) => loc,
        Err(error) if error.is_instance_of::<PyKeyError>(query.py()) => return Ok(false),
        Err(error) => return Err(error),
    };
    Ok(!loc.is_instance_of::<PyBool>()
        && (loc.is_instance_of::<PyInt>() || super::instance(&loc, "numpy", "integer")?)
        && loc.extract::<usize>()? == 0)
}

pub(super) fn logical_dtype(dtype: &Bound<'_, PyAny>) -> PyResult<Option<Dtype>> {
    let py = dtype.py();
    let pd = PyModule::import(py, "pandas")?;
    let np = PyModule::import(py, "numpy")?;
    if super::instance(dtype, "pint_pandas", "PintType")? {
        let storage = dtype.getattr("subdtype")?;
        if super::instance(&storage, "pint_pandas", "PintType")? {
            return Err(PyTypeError::new_err("nested Pint storage"));
        }
        return logical_dtype(&storage);
    }
    if dtype.is_instance(&np.getattr("dtype")?)? {
        return array::dtype(dtype);
    }
    for (name, kind) in [
        ("Int8Dtype", Dtype::I8),
        ("Int16Dtype", Dtype::I16),
        ("Int32Dtype", Dtype::I32),
        ("Int64Dtype", Dtype::I64),
        ("UInt8Dtype", Dtype::U8),
        ("UInt16Dtype", Dtype::U16),
        ("UInt32Dtype", Dtype::U32),
        ("UInt64Dtype", Dtype::U64),
        ("Float32Dtype", Dtype::F32),
        ("Float64Dtype", Dtype::F64),
        ("BooleanDtype", Dtype::Bool),
        ("StringDtype", Dtype::String),
        ("CategoricalDtype", Dtype::String),
    ] {
        // A custom EA cannot be admitted by claiming a primitive kind/storage.
        if dtype.get_type().is(pd.getattr(name)?) {
            return Ok(Some(kind));
        }
    }
    if dtype.get_type().is(pd.getattr("ArrowDtype")?) {
        let arrow = dtype.getattr("pyarrow_dtype")?;
        return arrow_dtype(&arrow);
    }
    Ok(None)
}

pub(super) fn arrow_dtype(arrow: &Bound<'_, PyAny>) -> PyResult<Option<Dtype>> {
    let types = PyModule::import(arrow.py(), "pyarrow.types")?;
    for (predicate, kind) in [
        ("is_int8", Dtype::I8),
        ("is_int16", Dtype::I16),
        ("is_int32", Dtype::I32),
        ("is_int64", Dtype::I64),
        ("is_uint8", Dtype::U8),
        ("is_uint16", Dtype::U16),
        ("is_uint32", Dtype::U32),
        ("is_uint64", Dtype::U64),
        ("is_float32", Dtype::F32),
        ("is_float64", Dtype::F64),
        ("is_boolean", Dtype::Bool),
        ("is_string", Dtype::String),
        ("is_large_string", Dtype::String),
    ] {
        if types
            .getattr(predicate)?
            .call1((arrow,))?
            .extract::<bool>()?
        {
            return Ok(Some(kind));
        }
    }
    Ok(None)
}

pub(super) fn series_keys<'py>(series: &Bound<'py, PyAny>) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let rows = series.len()?;
    let dtype = series.getattr("dtype")?;
    let keys = series.call_method0("to_list")?.cast_into::<PyList>()?;
    let missing = series.getattr("array")?.call_method0("isna")?;
    let missing = array::missing(&missing, &[rows])?;
    if keys.len() != rows || series.len()? != rows || !series.getattr("dtype")?.eq(&dtype)? {
        return Err(crate::data_error(
            "pandas key variable changed during preparation",
        ));
    }
    Ok(keys
        .iter()
        .zip(missing)
        .map(|(key, missing)| {
            if missing {
                series.py().None().into_bound(series.py())
            } else {
                key
            }
        })
        .collect())
}

pub(super) fn series_values(series: &Bound<'_, PyAny>, role: Role) -> PyResult<Scratch> {
    let py = series.py();
    let pd = PyModule::import(py, "pandas")?;
    let np = PyModule::import(py, "numpy")?;
    let rows = series.len()?;
    let dtype = series.getattr("dtype")?;
    if super::instance(&dtype, "pint_pandas", "PintType")? {
        let array = series.getattr("array")?;
        if !array.getattr("dtype")?.eq(&dtype)? {
            return Err(crate::data_error("PintArray and Series dtype disagree"));
        }
        return super::quantity::pint_array(&array);
    }
    let numpy_dtype = dtype.is_instance(&np.getattr("dtype")?)?;
    let object_category = numpy_dtype
        && dtype.getattr("kind")?.extract::<String>()? == "O"
        && matches!(role, Role::Category | Role::DiscreteKey);
    let mut kind = if object_category {
        Dtype::String
    } else {
        logical_dtype(&dtype)?
            .ok_or_else(|| PyTypeError::new_err("unsupported pandas logical dtype"))?
    };
    if numpy_dtype && !object_category {
        // Ordinary NumPy floats have no independent null bitmap. Never isna→null.
        let kwargs = PyDict::new(py);
        kwargs.set_item("copy", true)?;
        let carrier = series.call_method("to_numpy", (), Some(&kwargs))?;
        let values = array::numpy_series(&carrier, rows, &dtype)?;
        if series.len()? != rows {
            return Err(crate::data_error(
                "pandas Series length changed during input preparation",
            ));
        }
        if !series.getattr("dtype")?.eq(&dtype)? {
            return Err(PyTypeError::new_err(
                "pandas Series logical dtype changed during input preparation",
            ));
        }
        return Ok(values);
    }
    if dtype.get_type().is(pd.getattr("CategoricalDtype")?) {
        let categories = dtype.getattr("categories")?;
        let category_dtype = categories.getattr("dtype")?;
        let numpy_categories = category_dtype.is_instance(&np.getattr("dtype")?)?;
        let mut string_domain = true;
        if role == Role::DiscreteKey {
            if let Some(cat_kind) = logical_dtype(&category_dtype)? {
                if cat_kind != Dtype::String {
                    kind = cat_kind;
                    string_domain = false;
                }
            }
        }
        if string_domain {
            if numpy_categories {
                let kind = category_dtype.getattr("kind")?.extract::<String>()?;
                if kind != "O" && kind != "U" {
                    return Err(PyTypeError::new_err(
                        "categorical observations must have a string domain",
                    ));
                }
            } else if logical_dtype(&category_dtype)? != Some(Dtype::String) {
                return Err(PyTypeError::new_err(
                    "categorical observations must have a string domain",
                ));
            }
            for category in categories.call_method0("to_list")?.cast::<PyList>()?.iter() {
                if !category.is_instance_of::<PyString>() {
                    return Err(PyTypeError::new_err(
                        "categorical observations must have a string domain",
                    ));
                }
            }
        }
    }
    let array = series.getattr("array")?;
    // Both Python calls complete before borrowing the bitmap or extracting cells.
    let mask = array.call_method0("isna")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("dtype", np.getattr("object_")?)?;
    kwargs.set_item("copy", true)?;
    kwargs.set_item("na_value", pd.getattr("NA")?)?;
    let payload = array.call_method("to_numpy", (), Some(&kwargs))?;
    let payload = array::list_payload(&payload)?;
    let missing = array::missing(&mask, &[rows])?;
    if series.len()? != rows {
        return Err(crate::data_error(
            "pandas Series length changed during input preparation",
        ));
    }
    if !series.getattr("dtype")?.eq(&dtype)? {
        return Err(PyTypeError::new_err(
            "pandas Series logical dtype changed during input preparation",
        ));
    }
    if object_category && role == Role::DiscreteKey {
        return array::discrete_key_boxed(&payload, &missing, (rows, 1), "discrete key");
    }
    array::boxed(&payload, &missing, (rows, 1), kind)
}
