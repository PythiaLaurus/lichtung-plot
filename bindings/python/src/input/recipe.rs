//! Adopt the core's actual selected recipe fields through the existing host
//! container bridges. No Python table or series survives a successful build.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use lichtung_plot::{
    data::{RawKey, RawKeyValues},
    plots::TableColumn,
    recipe::{BindingColumnType, BindingField, BindingInput, BindingObject},
    Error, Result,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt},
};

use super::{
    array::{self, Dtype, Role},
    binding::Source,
    pandas,
};
use crate::values::data::{
    capture_key, PyBooleanValues, PyCategoryValues, PyEstimateStatusBinding, PyNumericValues,
    PyRawKeyValues, PyTextValues,
};
use crate::values::{elements::PyPath2D, PyFormulaBox, PyRaincloudGeometry, PyText};

pub(crate) type Failures = Arc<Mutex<Option<PyErr>>>;

pub(crate) struct PythonBinding {
    value: Arc<Py<PyAny>>,
    failures: Failures,
}

impl PythonBinding {
    pub(crate) fn new(value: Py<PyAny>, failures: Failures) -> Self {
        Self {
            value: Arc::new(value),
            failures,
        }
    }
}

fn host<T>(
    failures: &Failures,
    call: impl for<'py> FnOnce(Python<'py>) -> PyResult<T>,
) -> Result<T> {
    match Python::attach(call) {
        Ok(value) => Ok(value),
        Err(error) => {
            let mut failure = failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if failure.is_none() {
                *failure = Some(error);
            }
            Err(Error::Data("Python recipe binding failed".into()))
        }
    }
}

impl BindingInput for PythonBinding {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        host(&self.failures, |py| {
            object(self.value.bind(py), &self.failures)
        })
    }
}

fn axis_binding_object<'a>(
    py: Python<'_>,
    axis: lichtung_plot::data::AxisValues,
) -> PyResult<BindingObject<'a>> {
    match axis {
        lichtung_plot::data::AxisValues::Numeric(values) => Ok(BindingObject::numeric(values)),
        lichtung_plot::data::AxisValues::Category(values) => {
            if let lichtung_plot::data::KeyValues::Raw(keys) = values.key_values() {
                return host_keys(py, keys, BindingColumnType::Keys);
            }
            Ok(BindingObject::category(values))
        }
        lichtung_plot::data::AxisValues::Keys(keys) => host_keys(py, keys, BindingColumnType::Keys),
        lichtung_plot::data::AxisValues::Date(values) => {
            let raw = RawKeyValues::nullable(
                values.name(),
                values.iter().map(|value| value.map(RawKey::Date)),
            )
            .map_err(crate::native_error)?;
            Ok(BindingObject::keys(raw, false))
        }
        lichtung_plot::data::AxisValues::Instant(values) => {
            BindingObject::instants(values).map_err(crate::native_error)
        }
        lichtung_plot::data::AxisValues::Duration(values) => {
            let raw = RawKeyValues::nullable(
                values.name(),
                values.iter().map(|value| value.map(RawKey::Duration)),
            )
            .map_err(crate::native_error)?;
            Ok(BindingObject::keys(raw, false))
        }
        _ => Err(PyTypeError::new_err(
            "unsupported axis value variant for recipe binding",
        )),
    }
}

fn native_value_object<'a>(value: &Bound<'_, PyAny>) -> PyResult<Option<BindingObject<'a>>> {
    use crate::values::data::{access::PyAxisValues, PyDateValues, PyDurationValues, PyTimeValues};
    if let Ok(geometry) = value.extract::<PyRef<'_, PyRaincloudGeometry>>() {
        let roots = super::geometry::raincloud_roots(value.py(), &geometry.native)?;
        return Ok(Some(BindingObject::raincloud_geometry(
            geometry.native.clone(),
            roots.capture_labels(lichtung_plot::formatting::Labels::default()),
        )));
    }
    if let Ok(value) = value.extract::<PyRef<'_, crate::values::data::PyIntegerValues>>() {
        return BindingObject::integer(&value.native)
            .map(Some)
            .map_err(crate::native_error);
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyNumericValues>>() {
        return Ok(Some(BindingObject::numeric(value.native.clone())));
    }
    if let Ok(captured) = value.extract::<PyRef<'_, PyCategoryValues>>() {
        if let lichtung_plot::data::KeyValues::Raw(keys) = captured.native.key_values() {
            return host_keys(value.py(), keys, BindingColumnType::Keys).map(Some);
        }
        return Ok(Some(BindingObject::category(captured.native.clone())));
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyTextValues>>() {
        return Ok(Some(BindingObject::text_values(value.native.clone())));
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyBooleanValues>>() {
        return Ok(Some(BindingObject::boolean(value.native.clone())));
    }
    if let Ok(captured) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
        return host_keys(value.py(), captured.native.clone(), BindingColumnType::Keys).map(Some);
    }
    if let Ok(captured) = value.extract::<PyRef<'_, PyDateValues>>() {
        return axis_binding_object(
            value.py(),
            lichtung_plot::data::AxisValues::Date(captured.native.clone()),
        )
        .map(Some);
    }
    if let Ok(captured) = value.extract::<PyRef<'_, PyTimeValues>>() {
        return axis_binding_object(
            value.py(),
            lichtung_plot::data::AxisValues::Instant(captured.native.clone()),
        )
        .map(Some);
    }
    if let Ok(captured) = value.extract::<PyRef<'_, PyDurationValues>>() {
        return axis_binding_object(
            value.py(),
            lichtung_plot::data::AxisValues::Duration(captured.native.clone()),
        )
        .map(Some);
    }
    if let Ok(captured) = value.extract::<PyRef<'_, PyAxisValues>>() {
        return axis_binding_object(value.py(), captured.native.clone()).map(Some);
    }
    if let Ok(arr) = value.extract::<PyRef<'_, crate::values::data::PyNdArray>>() {
        if let lichtung_plot::data::ArrayValues::F64D2(nd) = &arr.native {
            let [rows, cols] = nd.shape();
            let mut fields = Vec::with_capacity(cols);
            for c in 0..cols {
                let mut col_vals = Vec::with_capacity(rows);
                for r in 0..rows {
                    col_vals.push(nd.get([r, c]).flatten().copied());
                }
                let name = format!("Column {}", c + 1);
                fields.push(BindingField::new(
                    None,
                    name.clone(),
                    true,
                    BindingObject::numeric(lichtung_plot::NumericValues::nullable(name, col_vals)),
                ));
            }
            return Ok(Some(BindingObject::table(rows, fields)));
        }
    }
    Ok(None)
}

fn deferred_member<'a>(value: Bound<'_, PyAny>, failures: &Failures) -> BindingObject<'a> {
    let provider = PythonBinding::new(value.unbind(), failures.clone());
    BindingObject::deferred(move || {
        host(&provider.failures, |py| {
            object(provider.value.bind(py), &provider.failures)
        })
    })
}

fn object<'a>(value: &Bound<'_, PyAny>, failures: &Failures) -> PyResult<BindingObject<'a>> {
    if let Ok(path) = value.extract::<PyRef<'_, PyPath2D>>() {
        return Ok(BindingObject::path2d(path.native.clone()));
    }
    if let Ok(formula) = value.extract::<PyRef<'_, PyFormulaBox>>() {
        return Ok(BindingObject::formula_box(formula.native.clone()));
    }
    if let Some(content) = crate::owner::composition::recipe_binding_content(value)? {
        return Ok(BindingObject::content(content));
    }
    if let Ok(buf) = value.extract::<PyRef<'_, crate::output::pixels::PyPixelBuffer>>() {
        return BindingObject::pixel_buffer(&buf.native).map_err(crate::native_error);
    }
    if let Some(native) = native_value_object(value)? {
        return Ok(native);
    }
    if let Ok(value) = value.extract::<PyRef<'_, PyEstimateStatusBinding>>() {
        return BindingObject::estimate_status(value.native.clone()).map_err(crate::native_error);
    }
    if let Ok(mapping) = value.cast::<PyDict>() {
        let mut fields = Vec::new();
        for (key, value) in mapping.iter() {
            let key = capture_key(&key)?;
            fields.push((key, deferred_member(value, failures)));
        }
        return Ok(BindingObject::members(fields));
    }
    if super::quantity::is_vector(value)? {
        return Ok(vector(value, value.len()?, failures));
    }
    if super::instance(value, "numpy", "ndarray")? {
        let raw_shape = value.getattr("shape")?.extract::<Vec<usize>>()?;
        if raw_shape.len() == 3 {
            let (width, height, bytes) = array::numpy_rgba8(value)?;
            return BindingObject::rgba8(width, height, bytes).map_err(crate::native_error);
        }
        let (rows, columns, rank) = array::shape(value)?;
        if rank == 1 {
            return Ok(vector(value, rows, failures));
        }
        return table(value, rows, columns, failures);
    }
    if super::external::is_table(value)? {
        let source = Source::new(value)?;
        return table(value, source.shape().0, source.shape().1, failures);
    }
    if super::arrow::is_vector(value)? {
        return Ok(vector(value, value.len()?, failures));
    }
    if super::instance(value, "pandas", "DataFrame")?
        || super::instance(value, "polars", "DataFrame")?
    {
        let (rows, columns) = value.getattr("shape")?.extract()?;
        return table(value, rows, columns, failures);
    }
    if super::instance(value, "pandas", "Series")? || super::instance(value, "polars", "Series")? {
        return Ok(vector(value, value.len()?, failures));
    }
    if super::native_sequence(value) {
        return sequence(value, failures);
    }
    // Scalar inputs are consumed only by independent table edits. They
    // must not become general singleton scientific vectors.
    let scalar = super::table::recipe_value(value)?;
    Ok(BindingObject::cell_value(scalar))
}

// Defer both interpretations: plotting vectors have their own key and
// numeric contracts, which need not admit a lossless table value (or vice versa).
fn lazy_column<'a>(
    len: usize,
    failures: &Failures,
    vector: impl Fn(Python<'_>) -> PyResult<BindingObject<'a>> + 'a,
    exact: impl Fn(Python<'_>) -> PyResult<TableColumn> + 'a,
) -> BindingObject<'a> {
    let errors = failures.clone();
    let vector = BindingObject::deferred(move || host(&errors, &vector));
    let errors = failures.clone();
    vector.with_table_column(len, move || host(&errors, &exact))
}

fn vector<'a>(value: &Bound<'_, PyAny>, rows: usize, failures: &Failures) -> BindingObject<'a> {
    let original = value.clone().unbind();
    let exact = value.clone().unbind();
    lazy_column(
        rows,
        failures,
        move |py| plot_vector(original.bind(py)),
        move |py| super::table::vector(exact.bind(py)),
    )
}

fn plot_vector<'a>(value: &Bound<'_, PyAny>) -> PyResult<BindingObject<'a>> {
    if super::quantity::is_vector(value)? {
        return super::quantity::vector(value)?.recipe_vector("value", true);
    }
    if super::arrow::is_vector(value)? {
        if let Some(axis) = super::arrow::temporal_vector(value, "value")? {
            return axis_binding_object(value.py(), axis);
        }
        return super::arrow::vector(value)?.recipe_vector("value", true);
    }
    if super::instance(value, "numpy", "ndarray")? {
        let kind = value
            .getattr("dtype")?
            .getattr("kind")?
            .extract::<String>()?;
        if kind == "m" || kind == "M" {
            let mut roots = super::InputRoots::default();
            let mut aliases = Vec::new();
            if let Some(axis) = super::columns::try_temporal_axis(
                None,
                value,
                "value",
                1,
                &mut roots,
                &mut aliases,
            )? {
                return axis_binding_object(value.py(), axis);
            }
        }
        let (scratch, _) = array::numpy(value)?;
        return scratch.recipe_vector("value", false);
    }
    if super::instance(value, "pandas", "Series")? {
        let name = value.getattr("name")?;
        let name = if name.is_none() {
            "value".to_owned()
        } else {
            name.str()?.extract()?
        };
        let dtype = pandas::logical_dtype(&value.getattr("dtype")?)?;
        if dtype.is_some_and(Dtype::numeric) || dtype == Some(Dtype::Bool) {
            return pandas::series_values(value, Role::Numeric)?.recipe_vector(&name, false);
        }
        return raw_vector(&name, pandas::series_keys(value)?);
    }
    if let Some(axis) = super::columns::try_polars_temporal_series(value, "recipe values")? {
        return axis_binding_object(value.py(), axis);
    }
    let column = super::polars::import_series(value, "recipe values")?;
    lichtung_plot_polars::recipe_column(&column).map_err(crate::native_error)
}

fn scalar(
    value: &Bound<'_, PyAny>,
    row: usize,
    numbers: &mut BTreeMap<usize, f64>,
) -> PyResult<Option<RawKey>> {
    if value.is_none() {
        return Ok(None);
    }
    // A single binding can supply both numeric and key roles. Only numeric
    // consumption may use the binary64 approximation of a wider float.
    if value.is_instance_of::<PyFloat>() {
        return Ok(Some(RawKey::Float(value.extract()?)));
    }
    let key = capture_key(value)?;
    if matches!(key, RawKey::Unavailable(_)) && super::instance(value, "numpy", "floating")? {
        let number: f64 = value.extract()?;
        if number.is_nan() {
            // Preserve present scientific NaNs as before.
            return Ok(Some(RawKey::Float(number)));
        }
        numbers.insert(row, number);
    }
    Ok(Some(key))
}

fn host_keys<'a>(
    py: Python<'_>,
    values: RawKeyValues,
    dtype: BindingColumnType,
) -> PyResult<BindingObject<'a>> {
    let labels = host_labels(py, &values)?;
    Ok(BindingObject::display_keys(values, dtype, labels))
}

fn host_labels(py: Python<'_>, values: &RawKeyValues) -> PyResult<Vec<(RawKey, String)>> {
    let mut seen = std::collections::HashSet::new();
    let mut labels = Vec::new();
    for (slot, key) in values.iter().enumerate() {
        if let Some(key) = key {
            if seen.insert(key) {
                labels.push((
                    key.clone(),
                    crate::values::data::key_display(py, values, slot, key)?,
                ));
            }
        }
    }
    Ok(labels)
}

fn raw_vector<'a>(name: &str, values: Vec<Bound<'_, PyAny>>) -> PyResult<BindingObject<'a>> {
    if values.iter().any(Bound::is_instance_of::<PyText>) {
        // A binding supplies one typed column, potentially shared by several
        // roles. Only a category column is parsed under each role's syntax.
        return super::labels::text_values(name, &values, None, None)
            .map(BindingObject::text_values);
    }
    let py = values.first().map(Bound::py);
    let mut numbers = BTreeMap::new();
    let values = values
        .into_iter()
        .enumerate()
        .map(|(row, value)| scalar(&value, row, &mut numbers))
        .collect::<PyResult<Vec<_>>>()?;
    let present = values.iter().flatten();
    let dtype = if present.clone().next().is_none() {
        BindingColumnType::Null
    } else if values.iter().enumerate().all(|(row, key)| {
        matches!(key, None | Some(RawKey::Integer(_) | RawKey::Float(_)))
            || numbers.contains_key(&row)
    }) {
        BindingColumnType::Numeric
    } else if present.clone().all(|key| matches!(key, RawKey::String(_))) {
        BindingColumnType::Category
    } else if present.clone().all(|key| matches!(key, RawKey::Boolean(_))) {
        BindingColumnType::Boolean
    } else {
        BindingColumnType::Keys
    };
    let values = RawKeyValues::nullable(name, values).map_err(crate::native_error)?;
    let labels = (dtype == BindingColumnType::Keys)
        .then(|| host_labels(py.expect("nonempty raw key input"), &values))
        .transpose()?;
    Ok(BindingObject::projected_keys(
        values, dtype, numbers, labels,
    ))
}

fn sequence<'a>(value: &Bound<'_, PyAny>, failures: &Failures) -> PyResult<BindingObject<'a>> {
    use crate::values::{data::access::PyFacetCell, significance::PySignificanceTarget};
    let values = super::entries(value, "recipe input")?;
    if values.iter().any(|item| {
        item.is_instance_of::<PyFormulaBox>()
            || item.is_instance_of::<PyPath2D>()
            || item.is_instance_of::<PyRaincloudGeometry>()
    }) {
        return Ok(BindingObject::indexed(
            values
                .into_iter()
                .map(|item| deferred_member(item, failures))
                .collect(),
        ));
    }
    if values
        .first()
        .is_some_and(PyAnyMethods::is_instance_of::<PySignificanceTarget>)
    {
        let targets = values
            .iter()
            .map(|value| -> PyResult<_> {
                Ok(value
                    .extract::<PyRef<'_, PySignificanceTarget>>()?
                    .native
                    .clone())
            })
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(BindingObject::significance_targets(targets));
    }
    if values
        .first()
        .is_some_and(PyAnyMethods::is_instance_of::<PyFacetCell>)
    {
        let facets = values
            .iter()
            .map(|value| -> PyResult<_> {
                Ok(value.extract::<PyRef<'_, PyFacetCell>>()?.native.clone())
            })
            .collect::<PyResult<Vec<_>>>()?;
        return Ok(BindingObject::facet_cells(facets));
    }
    let nested = values.iter().any(super::native_sequence);
    let rows = values.len();
    let values = Arc::new(values.into_iter().map(Bound::unbind).collect::<Vec<_>>());
    let vector = sequence_column("value".to_owned(), values.clone(), failures);
    if !nested {
        return Ok(vector);
    }
    let rectangle = BindingObject::deferred({
        let values = values.clone();
        let failures = failures.clone();
        move || {
            host(&failures, |py| {
                sequence_rectangle(
                    values.iter().map(|value| value.bind(py).clone()).collect(),
                    &failures,
                )
            })
        }
    });
    let rgba8 = BindingObject::deferred({
        let failures = failures.clone();
        move || {
            host(&failures, |py| {
                sequence_rgba8(values.iter().map(|value| value.bind(py).clone()).collect())
            })
        }
    });
    Ok(BindingObject::sequence_with_rgba8(
        rows, vector, rectangle, rgba8,
    ))
}

fn sequence_rgba8<'a>(values: Vec<Bound<'_, PyAny>>) -> PyResult<BindingObject<'a>> {
    let height = values.len();
    if height == 0 {
        return Err(crate::data_error("rgba8 pixel grid must be non-empty"));
    }
    let mut width: Option<usize> = None;
    let mut bytes = Vec::new();
    for (row_idx, row) in values.into_iter().enumerate() {
        let cols = super::entries(&row, "rgba8 pixel row")?;
        if let Some(expected) = width.replace(cols.len()) {
            if expected != cols.len() {
                return Err(crate::data_error(format!(
                    "rgba8 pixel row {row_idx} expected width {expected}; got {}",
                    cols.len()
                )));
            }
        }
        if bytes.is_empty() && !cols.is_empty() {
            let total = height
                .checked_mul(cols.len())
                .and_then(|n| n.checked_mul(4))
                .ok_or_else(|| crate::data_error("rgba8 pixel grid size overflow"))?;
            bytes
                .try_reserve_exact(total)
                .map_err(|error| crate::data_error(format!("rgba8 pixel reservation: {error}")))?;
        }
        for (col_idx, px) in cols.into_iter().enumerate() {
            let channels = super::entries(&px, "rgba8 pixel")?;
            if channels.len() != 4 {
                return Err(crate::data_error(format!(
                    "rgba8 pixel at row {row_idx}, col {col_idx} must have 4 channels (R, G, B, A); got {}",
                    channels.len()
                )));
            }
            for ch in channels {
                if ch.is_instance_of::<pyo3::types::PyBool>() {
                    return Err(PyTypeError::new_err(
                        "rgba8 pixel channel must be an int in 0..=255, not bool",
                    ));
                }
                bytes.push(ch.extract::<u8>()?);
            }
        }
    }
    BindingObject::rgba8(width.unwrap_or(0), height, bytes).map_err(crate::native_error)
}

fn sequence_column<'a>(
    name: String,
    values: Arc<Vec<Py<PyAny>>>,
    failures: &Failures,
) -> BindingObject<'a> {
    let vector = values.clone();
    lazy_column(
        values.len(),
        failures,
        move |py| raw_vector(&name, vector.iter().map(|v| v.bind(py).clone()).collect()),
        move |py| {
            let cells = values
                .iter()
                .map(|value| super::table::recipe_value(value.bind(py)))
                .collect::<PyResult<Vec<_>>>()?;
            TableColumn::unnamed(0, cells).map_err(crate::native_error)
        },
    )
}

// Discovery needs only type evidence. Converting every field here would
// evaluate unselected objects and force Decimal and time through RawKey.
fn numeric_column(values: &[Bound<'_, PyAny>]) -> PyResult<bool> {
    let mut present = false;
    for value in values.iter().filter(|v| !v.is_none()) {
        if value.is_instance_of::<PyBool>()
            || !(value.is_instance_of::<PyInt>()
                || value.is_instance_of::<PyFloat>()
                || super::instance(value, "numpy", "floating")?
                || (super::instance(value, "numpy", "integer")?
                    && !super::instance(value, "numpy", "timedelta64")?))
        {
            return Ok(false);
        }
        present = true;
    }
    Ok(present)
}

fn sequence_rectangle<'a>(
    values: Vec<Bound<'_, PyAny>>,
    failures: &Failures,
) -> PyResult<BindingObject<'a>> {
    let rows = values.len();
    let values = values
        .into_iter()
        .map(|row| super::entries(&row, "recipe matrix row"))
        .collect::<PyResult<Vec<_>>>()?;
    let columns = values.first().map_or(0, Vec::len);
    for (index, row) in values.iter().enumerate() {
        if row.len() != columns {
            return Err(crate::data_error(format!(
                "recipe matrix row {index} has {} columns, expected {columns}",
                row.len()
            )));
        }
    }
    let fields = (0..columns)
        .map(|index| {
            let name = format!("Column {}", index + 1);
            let column = values
                .iter()
                .map(|row| row[index].clone())
                .collect::<Vec<_>>();
            let numeric = numeric_column(&column)?;
            let values = Arc::new(column.into_iter().map(Bound::unbind).collect());
            let object = sequence_column(name.clone(), values, failures);
            Ok(BindingField::new(None, name, numeric, object))
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(BindingObject::table(rows, fields))
}

#[derive(Clone)]
struct Field {
    key: Option<RawKey>,
    name: String,
    numeric: bool,
    // The original Python label is used only to verify the actual source slot
    // and never replaces the portable original-key selector.
    host_key: Option<Arc<Py<PyAny>>>,
    host_dtype: Arc<Py<PyAny>>,
}

impl Field {
    fn verify_dtype(&self, dtype: &Bound<'_, PyAny>) -> PyResult<()> {
        let previous = self.host_dtype.bind(dtype.py());
        if !previous.get_type().is(dtype.get_type()) || !previous.eq(dtype)? {
            return Err(crate::data_error(
                "recipe source dtype changed during input preparation",
            ));
        }
        Ok(())
    }

    fn source<'py>(
        &self,
        owner: &Bound<'py, PyAny>,
        index: usize,
        shape: (usize, usize),
    ) -> PyResult<Source<'py>> {
        let source = Source::new(owner)?;
        if source.shape() != shape {
            return Err(crate::data_error("recipe source shape changed"));
        }
        match &source {
            Source::Numpy { object, .. } => self.verify_dtype(&object.getattr("dtype")?)?,
            Source::Polars { object, names, .. } => {
                if names[index] != self.name {
                    return Err(crate::data_error("recipe source identity changed"));
                }
                self.verify_dtype(&object.getattr("schema")?.get_item(&self.name)?)?;
            }
            Source::External(table) => {
                if table.names[index] != self.name {
                    return Err(crate::data_error("recipe source identity changed"));
                }
                self.verify_dtype(&table.dtype(index)?)?;
            }
            Source::Pandas(table) => {
                let prior = self.host_key.as_ref().expect("pandas field");
                if !pandas::same_captured_key(
                    prior.bind(owner.py()),
                    &table.keys[index],
                    pandas::KeyMatch::OriginalSlot,
                )? {
                    return Err(crate::data_error("recipe source identity changed"));
                }
                self.verify_dtype(&table.dtypes()?[index])?;
            }
        }
        Ok(source)
    }

    fn plot_vector<'a>(&self, source: &Source<'_>, index: usize) -> PyResult<BindingObject<'a>> {
        match source {
            Source::External(table) => {
                if let Some(axis) = table.temporal(index)? {
                    return axis_binding_object(table.object.py(), axis);
                }
                table.column(index)?.recipe_vector(&self.name, true)
            }
            Source::Numpy { object, .. } => {
                if let Some(axis) = super::columns::numpy_date_column(object, index, &self.name)? {
                    return axis_binding_object(object.py(), axis);
                }
                source
                    .numpy_column(index, Role::Numeric)?
                    .recipe_vector(&self.name, false)
            }
            Source::Polars { object, .. } => {
                let series = object.call_method1("to_series", (index,))?;
                if let Some(axis) =
                    super::columns::try_polars_temporal_series(&series, "recipe values")?
                {
                    axis_binding_object(object.py(), axis)
                } else {
                    let column = source.polars_column(index, Role::Numeric)?;
                    lichtung_plot_polars::recipe_column(&column).map_err(crate::native_error)
                }
            }
            Source::Pandas(table) if self.numeric => table
                .import(index, Role::Numeric)?
                .recipe_vector(&self.name, false),
            Source::Pandas(table) => raw_vector(&self.name, table.raw_key_column(index)?),
        }
    }
}

fn table<'a>(
    value: &Bound<'_, PyAny>,
    rows: usize,
    columns: usize,
    failures: &Failures,
) -> PyResult<BindingObject<'a>> {
    let source = Source::new(value)?;
    let fields = describe(&source)?;
    if source.shape() != (rows, columns) || fields.len() != columns {
        return Err(crate::data_error("recipe source shape changed"));
    }
    source.verify()?;
    let owner = Arc::new(value.clone().unbind());
    let result = fields
        .into_iter()
        .enumerate()
        .map(|(index, field)| {
            let vector_owner = owner.clone();
            let vector_field = field.clone();
            let table_owner = owner.clone();
            let object = lazy_column(
                rows,
                failures,
                move |py| {
                    let source =
                        vector_field.source(vector_owner.bind(py), index, (rows, columns))?;
                    let result = vector_field.plot_vector(&source, index)?;
                    source.verify()?;
                    Ok(result)
                },
                {
                    let field = field.clone();
                    move |py| {
                        let source = field.source(table_owner.bind(py), index, (rows, columns))?;
                        let result = super::table::column(py, &source, index, field.key.as_ref())?;
                        source.verify()?;
                        Ok(result)
                    }
                },
            );
            BindingField::new(field.key, field.name, field.numeric, object)
        })
        .collect();
    Ok(BindingObject::table(rows, result))
}

fn describe(source: &Source<'_>) -> PyResult<Vec<Field>> {
    match source {
        Source::External(table) => table
            .names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                Ok(Field {
                    key: Some(RawKey::from(name)),
                    name: name.clone(),
                    numeric: table.numeric(index)?,
                    host_key: None,
                    host_dtype: Arc::new(table.dtype(index)?.unbind()),
                })
            })
            .collect(),
        Source::Numpy { object, shape } => {
            let dtype = object.getattr("dtype")?;
            let numeric = array::dtype(&dtype)?.is_some_and(Dtype::numeric);
            let host_dtype = Arc::new(dtype.unbind());
            Ok((0..shape.1)
                .map(|index| Field {
                    key: None,
                    name: format!("Column {}", index + 1),
                    numeric,
                    host_key: None,
                    host_dtype: host_dtype.clone(),
                })
                .collect())
        }
        Source::Polars { object, names, .. } => {
            let schema = object.getattr("schema")?;
            names
                .iter()
                .map(|name| {
                    let dtype = schema.get_item(name)?;
                    Ok(Field {
                        key: Some(RawKey::from(name)),
                        name: name.clone(),
                        numeric: super::polars::primitive_dtype(&dtype)?.is_some(),
                        host_key: None,
                        host_dtype: Arc::new(dtype.unbind()),
                    })
                })
                .collect()
        }
        Source::Pandas(table) => {
            let dtypes = table.dtypes()?;
            table
                .keys
                .iter()
                .zip(dtypes)
                .map(|(key, dtype)| {
                    Ok(Field {
                        key: Some(capture_key(key)?),
                        name: key.str()?.extract()?,
                        numeric: pandas::logical_dtype(&dtype)?.is_some_and(Dtype::numeric),
                        host_key: Some(Arc::new(key.clone().unbind())),
                        host_dtype: Arc::new(dtype.unbind()),
                    })
                })
                .collect()
        }
    }
}
