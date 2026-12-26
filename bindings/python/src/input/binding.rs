//! Exact Scatter entry points and short-lived preparation over the four routes.

use std::sync::atomic::{AtomicU64, Ordering};

use lichtung_plot::{
    data::{AxisValues, BindingGeneration, BindingSelector, DataSourceInfo, RawKey, SourceRows},
    kind, CategoryValues, NumericValues, Plot,
};
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use ndarray::Array2;
use polars_core::prelude::{Column, DataFrame, DataType};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyInt, PyList, PyString, PyTuple};

use super::array::{self, Role, Scratch};
use super::selectors::{self, Selection};
use super::{arrow, external, pandas};
use super::{Config, InputRoots, Origin, Prepared};
use crate::values::data::reuse_unavailable;

type ScatterConfig = Config<kind::Scatter>;

// No Python objects, key equality or identity recycling in this allocator.
// A copy can independently bind different new keys without reusing a raw ID.
static NEXT_KEY: AtomicU64 = AtomicU64::new(0);

pub(super) struct Selected {
    pub(super) indices: Vec<usize>,
    pub(super) collection: bool,
    pub(super) selector: BindingSelector,
    discovered: Vec<(usize, DataType)>,
}

impl Selected {
    pub(super) fn collection(indices: Vec<usize>, selector: BindingSelector) -> Self {
        Self {
            indices,
            collection: true,
            selector,
            discovered: Vec::new(),
        }
    }

    pub(super) fn column(index: usize, selector: BindingSelector) -> Self {
        Self {
            indices: vec![index],
            collection: false,
            selector,
            discovered: Vec::new(),
        }
    }
}

/// This finite enum is call-local container dispatch, not a retained source model.
pub(super) enum Source<'py> {
    Numpy {
        object: Bound<'py, PyAny>,
        shape: (usize, usize),
    },
    Pandas(pandas::Table<'py>),
    External(external::Table<'py>),
    Polars {
        object: Bound<'py, PyAny>,
        shape: (usize, usize),
        names: Vec<String>,
    },
}

impl<'py> Source<'py> {
    pub(super) fn new(object: &Bound<'py, PyAny>) -> PyResult<Self> {
        if super::quantity::is_vector(object)? {
            return Err(PyTypeError::new_err(
                "use a one-dimensional quantity as a variable or supply a table with measured columns",
            ));
        }
        if super::instance(object, "numpy", "ndarray")? {
            let (rows, columns, rank) = array::shape(object)?;
            if rank != 2 {
                return Err(PyTypeError::new_err("data must be a two-dimensional table"));
            }
            Ok(Self::Numpy {
                object: object.clone(),
                shape: (rows, columns),
            })
        } else if super::instance(object, "pandas", "DataFrame")? {
            Ok(Self::Pandas(pandas::Table::new(object)?))
        } else if super::instance(object, "polars", "DataFrame")? {
            let shape = object.getattr("shape")?.extract::<(usize, usize)>()?;
            let names = object.getattr("columns")?.extract::<Vec<String>>()?;
            if shape.1 != names.len() {
                return Err(crate::data_error("Polars columns and shape disagree"));
            }
            Ok(Self::Polars {
                object: object.clone(),
                shape,
                names,
            })
        } else if external::is_table(object)? {
            Ok(Self::External(external::Table::new(object)?))
        } else {
            Err(PyTypeError::new_err(
                "data must be a NumPy, pandas, eager Polars, Astropy or Arrow table",
            ))
        }
    }

    pub(super) fn shape(&self) -> (usize, usize) {
        match self {
            Self::Numpy { shape, .. } | Self::Polars { shape, .. } => *shape,
            Self::Pandas(table) => table.shape,
            Self::External(table) => (table.rows, table.names.len()),
        }
    }

    pub(super) fn verify(&self) -> PyResult<()> {
        match self {
            Self::Numpy { object, shape } => {
                if array::shape(object)? != (shape.0, shape.1, 2) {
                    return Err(crate::data_error("NumPy shape changed during preparation"));
                }
            }
            Self::Pandas(table) => table.verify()?,
            Self::External(table) => table.verify()?,
            Self::Polars {
                object,
                shape,
                names,
            } => {
                if object.getattr("shape")?.extract::<(usize, usize)>()? != *shape
                    || object.getattr("columns")?.extract::<Vec<String>>()? != *names
                {
                    return Err(crate::data_error(
                        "Polars schema changed during preparation",
                    ));
                }
            }
        }
        Ok(())
    }

    fn selected_field(&self, key: &Bound<'_, PyAny>) -> PyResult<(usize, BindingSelector)> {
        if let Self::Numpy { shape, .. } = self {
            let (index, signed) = selectors::position(key, shape.1)?;
            return Ok((index, BindingSelector::Index(signed)));
        }
        let index = match self {
            Self::Pandas(table) => table.require(key)?,
            Self::Polars { names, .. } | Self::External(external::Table { names, .. }) => {
                let name = key
                    .extract::<String>()
                    .map_err(|_| PyTypeError::new_err("named column labels must be strings"))?;
                names
                    .iter()
                    .position(|candidate| *candidate == name)
                    .ok_or_else(|| {
                        crate::errors::key_error(
                            key,
                            lichtung_plot::errors::OperationPhase::Bind,
                            "no exact named column",
                        )
                    })?
            }
            Self::Numpy { .. } => unreachable!("positional source was handled above"),
        };
        Ok((
            index,
            BindingSelector::Key(crate::values::data::capture_key(key)?),
        ))
    }

    pub(super) fn resolve(&self, value: &Bound<'_, PyAny>) -> PyResult<Option<Selected>> {
        let description = selectors::description(value)?;
        let description = if let Some(description) = description {
            description
        } else if direct_container(value)? {
            return Ok(None);
        } else if value.is_instance_of::<PyString>()
            || value.is_instance_of::<PyInt>()
            || super::instance(value, "numpy", "integer")?
            || (matches!(self, Self::Numpy { .. }) && value.hasattr("__index__")?)
        {
            Selection::One(value.clone().unbind())
        } else {
            return Ok(None);
        };
        let py = value.py();
        let (indices, collection, selector) = match description {
            Selection::One(key) => {
                let (index, selector) = self.selected_field(key.bind(py))?;
                (vec![index], false, selector)
            }
            Selection::Keys(keys) => {
                let fields = keys
                    .iter()
                    .map(|key| self.selected_field(key.bind(py)))
                    .collect::<PyResult<Vec<_>>>()?;
                let (indices, selections): (Vec<_>, Vec<_>) = fields.into_iter().unzip();
                let selector = if matches!(self, Self::Numpy { .. }) {
                    BindingSelector::Indices(
                        selections
                            .into_iter()
                            .map(|selector| {
                                selector.get_index().expect("array selectors are positions")
                            })
                            .collect(),
                    )
                } else {
                    BindingSelector::Keys(
                        selections
                            .into_iter()
                            .map(|selector| {
                                selector
                                    .get_key()
                                    .expect("named selectors are keys")
                                    .clone()
                            })
                            .collect(),
                    )
                };
                (indices, true, selector)
            }
            Selection::Slice(slice) => {
                let (indices, selector) = selectors::slice(slice.bind(py), self.shape().1)?;
                if let Self::Pandas(table) = self {
                    for &index in &indices {
                        if table.require(&table.keys[index])? != index {
                            return Err(crate::data_error("pandas positional key is ambiguous"));
                        }
                    }
                }
                (indices, true, BindingSelector::Slice(selector))
            }
        };
        selectors::nonempty_unique(&indices)?;
        self.verify()?;
        Ok(Some(Selected {
            indices,
            collection,
            selector,
            discovered: Vec::new(),
        }))
    }

    pub(super) fn capture_selection(
        &self,
        selected: &Selected,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<(Vec<String>, DataSourceInfo)> {
        let mut names = Vec::with_capacity(selected.indices.len());
        let mut fields = Vec::new();
        let mut display = Vec::new();
        for &index in &selected.indices {
            match self {
                Self::Numpy { .. } => names.push(format!("Column {}", index + 1)),
                Self::Pandas(table) => {
                    let token = key_identity(table, index, roots, aliases)?;
                    let (key, name) = roots
                        .field_keys
                        .get(&token)
                        .expect("registered field metadata")
                        .as_ref();
                    names.push(token);
                    fields.push(key.clone());
                    display.push(name.clone());
                }
                Self::Polars { names: schema, .. }
                | Self::External(external::Table { names: schema, .. }) => {
                    names.push(schema[index].clone());
                    fields.push(RawKey::from(schema[index].as_str()));
                    display.push(schema[index].clone());
                }
            }
        }
        let mut selector = selected.selector.clone();
        // Only unavailable portions of an exact query need their source-local
        // identity reconciled. Portable queries retain their own exact type.
        match &mut selector {
            BindingSelector::Key(key) if !fields.is_empty() => reuse_unavailable(key, &fields[0]),
            BindingSelector::Keys(keys) => {
                for (query, actual) in keys.iter_mut().zip(&fields) {
                    reuse_unavailable(query, actual);
                }
            }
            _ => {}
        }
        let (rows, columns) = self.shape();
        let dimension = if selected.collection {
            vec![rows, selected.indices.len()]
        } else {
            vec![rows]
        };
        let has_fields = !matches!(self, Self::Numpy { .. });
        let mut origin = DataSourceInfo::selected(
            roots.capture_source(),
            selector,
            has_fields.then_some(fields),
            selected.indices.clone(),
            vec![rows, columns],
            dimension,
        );
        if has_fields {
            origin = origin
                .with_selected_names(display)
                .map_err(crate::native_error)?;
        }
        self.verify()?;
        Ok((names, origin))
    }

    pub(super) fn numpy_column(&self, index: usize, role: Role) -> PyResult<Scratch> {
        self.verify()?;
        let column = match self {
            Self::Numpy { object, .. } => array::numpy(&array::single_column(object, index)?)?.0,
            Self::Pandas(table) => table.import(index, role)?,
            Self::External(table) => table.column(index)?,
            Self::Polars { .. } => array::from_polars(&self.polars_column(index, role)?, role)?,
        };
        if column.shape() != (self.shape().0, 1) {
            return Err(crate::data_error(
                "selected column does not retain its original shape",
            ));
        }
        self.verify()?;
        Ok(column)
    }

    pub(super) fn polars_column(&self, index: usize, role: Role) -> PyResult<Column> {
        let Self::Polars {
            object,
            shape,
            names,
        } = self
        else {
            return Err(PyTypeError::new_err(
                "expected the retained eager Polars source",
            ));
        };
        self.verify()?;
        let series = object.call_method1("get_column", (&names[index],))?;
        let column = super::polars::import_series(&series, role_name(role))?;
        self.verify()?;
        if column.len() != shape.0 || column.name().as_str() != names[index] {
            return Err(crate::data_error(
                "Polars imported a different column or height",
            ));
        }
        Ok(column)
    }

    pub(super) fn table_selection(&self, columns: Option<&Bound<'_, PyAny>>) -> PyResult<Selected> {
        let mut selected = match columns {
            None => {
                let indices = (0..self.shape().1).collect::<Vec<_>>();
                selectors::nonempty_unique(&indices)?;
                Selected {
                    indices,
                    collection: true,
                    selector: BindingSelector::All,
                    discovered: Vec::new(),
                }
            }
            Some(value)
                if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() =>
            {
                let mut indices = Vec::new();
                let mut parts = Vec::new();
                for item in value.try_iter()? {
                    let item = item?;
                    let Some(part) = self.resolve(&item)? else {
                        return Err(PyTypeError::new_err(
                            "columns entries must select an original column",
                        ));
                    };
                    if part.collection {
                        return Err(PyTypeError::new_err(
                            "columns entries must select individual columns",
                        ));
                    }
                    indices.extend(part.indices);
                    parts.push(part.selector);
                }
                selectors::nonempty_unique(&indices)?;
                let selector = match self {
                    Self::Numpy { .. } => BindingSelector::Indices(
                        parts
                            .iter()
                            .map(|part| part.get_index().expect("array column selector"))
                            .collect(),
                    ),
                    _ => BindingSelector::Keys(
                        parts
                            .iter()
                            .map(|part| part.get_key().expect("named column selector").clone())
                            .collect(),
                    ),
                };
                Selected {
                    indices,
                    collection: true,
                    selector,
                    discovered: Vec::new(),
                }
            }
            Some(value) => {
                let Some(mut selected) = self.resolve(value)? else {
                    return Err(PyTypeError::new_err(
                        "columns must select actual original columns",
                    ));
                };
                selected.collection = true;
                selected
            }
        };
        selected.collection = true;
        self.verify()?;
        Ok(selected)
    }

    pub(super) fn polars_series_object(&self, index: usize) -> PyResult<Py<PyAny>> {
        let Self::Polars { object, names, .. } = self else {
            return Err(PyTypeError::new_err(
                "expected the retained eager Polars source",
            ));
        };
        Ok(object
            .call_method1("get_column", (names[index].as_str(),))?
            .unbind())
    }

    pub(super) fn numpy_dtype_string(&self) -> PyResult<String> {
        let Self::Numpy { object, .. } = self else {
            return Err(PyTypeError::new_err("expected the retained NumPy source"));
        };
        object.getattr("dtype")?.str()?.extract()
    }

    pub(super) fn discover(&self) -> PyResult<Selected> {
        let mut discovered = Vec::new();
        let indices = match self {
            Self::Numpy { object, shape } => {
                if array::dtype(&object.getattr("dtype")?)?.is_some_and(array::Dtype::numeric) {
                    (0..shape.1).collect()
                } else {
                    Vec::new()
                }
            }
            Self::Pandas(table) => table.numeric_indices()?,
            Self::External(table) => {
                let mut indices = Vec::new();
                for i in 0..table.names.len() {
                    if table.numeric(i)? {
                        indices.push(i);
                    }
                }
                indices
            }
            Self::Polars { object, names, .. } => {
                let schema = object.getattr("schema")?;
                let mut result = Vec::new();
                for (index, name) in names.iter().enumerate() {
                    let dtype = schema.get_item(name)?;
                    if let Some(dtype) = super::polars::primitive_dtype(&dtype)? {
                        if dtype.is_primitive_numeric() {
                            discovered.push((index, dtype));
                            result.push(index);
                        }
                    }
                }
                result
            }
        };
        selectors::nonempty_unique(&indices)?;
        self.verify()?;
        Ok(Selected {
            indices,
            collection: true,
            selector: BindingSelector::NumericOnly,
            discovered,
        })
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Numeric => "numeric",
        Role::Category | Role::DiscreteKey => "hue",
        Role::Ids => "source rows",
    }
}

pub(super) fn direct_container(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    use crate::values::data::{
        access::PyAxisValues, PyBooleanValues, PyCategoryValues, PyIntegerValues, PyNumericValues,
        PyRawKeyValues,
    };
    Ok(super::native_sequence(value)
        || value.is_instance_of::<PyNumericValues>()
        || value.is_instance_of::<PyCategoryValues>()
        || value.is_instance_of::<PyBooleanValues>()
        || value.is_instance_of::<PyIntegerValues>()
        || value.is_instance_of::<PyRawKeyValues>()
        || value.is_instance_of::<PyAxisValues>()
        || super::instance(value, "numpy", "ndarray")?
        || super::instance(value, "pandas", "Series")?
        || super::instance(value, "pandas", "DataFrame")?
        || super::instance(value, "polars", "Series")?
        || super::instance(value, "polars", "DataFrame")?
        || arrow::is_vector(value)?
        || super::quantity::is_vector(value)?)
}

pub(super) enum Data {
    Nd(Scratch),
    NdColumns(Vec<Scratch>),
    Polars(Vec<Column>),
}

pub(super) struct Direct {
    pub(super) data: Data,
    pub(super) rank: usize,
    pub(super) names: Vec<String>,
    // Call-local original key only; published edges belong to InputRoots.keys.
    pub(super) pandas_name: Option<Py<PyAny>>,
    // An actual independently named table keeps its fields on either route.
    // Other direct representations stay local after conversion to PL columns.
    named_frame_rows: Option<usize>,
    named_fields: Option<(Vec<RawKey>, Vec<String>)>,
}

impl Direct {
    pub(super) fn new(
        value: &Bound<'_, PyAny>,
        role: Role,
        name: &str,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let (data, rank, names) = if super::native_sequence(value) {
            let (data, rank) = Scratch::native(value, role, name)?;
            let names = local_names(data.shape().1, rank, name);
            (Data::Nd(data), rank, names)
        } else if let Some(values) = external::vector(value)? {
            if role == Role::Numeric {
                values.ensure_precision()?;
            }
            (Data::Nd(values), 1, vec![name.to_owned()])
        } else if super::instance(value, "numpy", "ndarray")? {
            let (data, rank) = array::numpy(value)?;
            let names = local_names(data.shape().1, rank, name);
            (Data::Nd(data), rank, names)
        } else if super::instance(value, "pandas", "Series")? {
            let data = pandas::series_values(value, role)?;
            let label = value.getattr("name")?;
            return Ok(Self {
                data: Data::Nd(data),
                rank: 1,
                names: vec![name.to_owned()],
                pandas_name: (!label.is_none()).then(|| label.unbind()),
                named_frame_rows: None,
                named_fields: None,
            });
        } else if super::instance(value, "pandas", "DataFrame")? {
            let mut frame = Self::pandas_frame(value, role, roots, aliases)?;
            if role != Role::Ids
                && !matches!(&frame.data,Data::NdColumns(cols) if cols.iter().any(|v|v.unit().is_some()))
            {
                frame.data = Data::Nd(Scratch::F64(frame.numeric()?));
            }
            return Ok(frame);
        } else if super::instance(value, "polars", "Series")? {
            let column = super::polars::import_series(value, role_name(role))?;
            let label = column.name().to_string();
            let names = vec![if label.is_empty() {
                name.to_owned()
            } else {
                label
            }];
            (Data::Polars(vec![column]), 1, names)
        } else if super::instance(value, "polars", "DataFrame")? {
            if matches!(role, Role::Category | Role::DiscreteKey) {
                return Err(PyTypeError::new_err(
                    "this role requires one direct variable",
                ));
            }
            let source = Source::new(value)?;
            let Source::Polars { names, shape, .. } = &source else {
                unreachable!()
            };
            let columns = (0..names.len())
                .map(|index| source.polars_column(index, role))
                .collect::<PyResult<Vec<_>>>()?;
            return Ok(Self {
                data: Data::Polars(columns),
                rank: 2,
                names: names.clone(),
                pandas_name: None,
                named_frame_rows: Some(shape.0),
                named_fields: Some((
                    names
                        .iter()
                        .map(|name| RawKey::from(name.as_str()))
                        .collect(),
                    names.clone(),
                )),
            });
        } else {
            if selectors::description(value)?.is_some() || value.is_instance_of::<PyString>() {
                return Err(PyTypeError::new_err(
                    "a column selector requires a data source",
                ));
            }
            return Err(PyTypeError::new_err(
                "expected native data, a NumPy array or a supported Series/rectangle",
            ));
        };
        if rank == 2 && matches!(role, Role::Category | Role::DiscreteKey) {
            return Err(PyTypeError::new_err(
                "this role requires a one-dimensional variable",
            ));
        }
        let named_fields = matches!(&data, Data::Polars(_)).then(|| {
            (
                names
                    .iter()
                    .map(|name| RawKey::from(name.as_str()))
                    .collect(),
                names.clone(),
            )
        });
        Ok(Self {
            data,
            rank,
            names,
            pandas_name: None,
            named_frame_rows: None,
            named_fields,
        })
    }

    fn pandas_frame(
        value: &Bound<'_, PyAny>,
        role: Role,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        if matches!(role, Role::Category | Role::DiscreteKey) {
            return Err(PyTypeError::new_err(
                "this role requires one direct variable",
            ));
        }
        let table = pandas::Table::new(value)?;
        let mut columns = Vec::new();
        let mut names = Vec::new();
        let mut raw_fields = Vec::new();
        let mut displays = Vec::new();
        for (index, key) in table.keys.iter().enumerate() {
            if table.require(key)? != index {
                return Err(crate::data_error("direct pandas column identity changed"));
            }
            columns.push(table.import(index, role)?);
            let token = key_identity(&table, index, roots, aliases)?;
            let original = roots
                .field_keys
                .get(&token)
                .expect("registered direct field");
            raw_fields.push(original.0.clone());
            displays.push(original.1.clone());
            names.push(token);
        }
        table.verify()?;
        Ok(Self {
            data: Data::NdColumns(columns),
            rank: 2,
            names,
            pandas_name: None,
            named_frame_rows: Some(table.shape.0),
            named_fields: Some((raw_fields, displays)),
        })
    }

    pub(super) fn bind_name(
        &mut self,
        py: Python<'_>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<()> {
        if let Some(name) = &self.pandas_name {
            let name = name.bind(py);
            name.hash()?;
            self.names[0] = registered_key(
                name,
                roots,
                aliases,
                |known| pandas::same_key(known, name),
                || Ok(()),
            )?;
        }
        Ok(())
    }

    pub(super) fn origin(&self, roots: &InputRoots) -> PyResult<DataSourceInfo> {
        let (rows, width) = match &self.data {
            Data::Nd(values) => values.shape(),
            Data::NdColumns(columns) => (
                columns.first().map_or(0, |values| values.shape().0),
                columns.len(),
            ),
            Data::Polars(columns) => (columns.first().map_or(0, Column::len), columns.len()),
        };
        let shape = if self.rank == 1 {
            vec![rows]
        } else {
            vec![rows, width]
        };
        let fields = if self.pandas_name.is_some() {
            let (key, display) = roots
                .field_keys
                .get(&self.names[0])
                .expect("registered direct field")
                .as_ref();
            Some((vec![key.clone()], vec![display.clone()]))
        } else {
            self.named_fields.clone()
        };
        match fields {
            Some((keys, names)) => DataSourceInfo::direct_fields(shape, Some(keys))
                .with_selected_names(names)
                .map_err(crate::native_error),
            None => Ok(DataSourceInfo::direct(shape)),
        }
    }

    pub(super) fn numeric(&self) -> PyResult<Array2<Option<f64>>> {
        match &self.data {
            Data::Nd(values) => values.numeric(),
            Data::NdColumns(columns) => {
                let rows = columns.first().map_or(0, |column| column.shape().0);
                let matrices = columns
                    .iter()
                    .map(Scratch::numeric)
                    .collect::<PyResult<Vec<_>>>()?;
                combine(&matrices, rows)
            }
            Data::Polars(columns) => {
                let rows = columns.first().map_or(0, Column::len);
                let matrices = columns
                    .iter()
                    .map(|column| array::from_polars(column, Role::Numeric)?.numeric())
                    .collect::<PyResult<Vec<_>>>()?;
                combine(&matrices, rows)
            }
        }
    }

    fn columns(&self) -> Vec<Column> {
        match &self.data {
            Data::Nd(values) => values.columns(&self.names),
            Data::NdColumns(columns) => columns
                .iter()
                .zip(&self.names)
                .flat_map(|(column, name)| column.columns(std::slice::from_ref(name)))
                .collect(),
            Data::Polars(columns) => columns.clone(),
        }
    }
}

fn local_names(width: usize, rank: usize, role: &str) -> Vec<String> {
    if rank == 1 {
        vec![role.to_owned()]
    } else {
        (1..=width).map(|index| format!("Column {index}")).collect()
    }
}

fn combine<T: Clone>(columns: &[Array2<T>], rows: usize) -> PyResult<Array2<T>> {
    let width = columns.iter().map(Array2::ncols).sum();
    if columns.iter().any(|column| column.nrows() != rows) {
        return Err(crate::data_error(
            "direct columns have different row counts",
        ));
    }
    let mut values = Vec::new();
    for row in 0..rows {
        for column in columns {
            values.extend(column.row(row).iter().cloned());
        }
    }
    Array2::from_shape_vec((rows, width), values)
        .map_err(|error| crate::data_error(error.to_string()))
}

pub(super) fn key_identity(
    table: &pandas::Table<'_>,
    index: usize,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<String> {
    registered_key(
        &table.keys[index],
        roots,
        aliases,
        |known| Ok(table.exact(known)? == Some(index)),
        || table.verify(),
    )
}

pub(super) fn registered_key(
    key: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
    matches: impl Fn(&Bound<'_, PyAny>) -> PyResult<bool>,
    verify: impl Fn() -> PyResult<()>,
) -> PyResult<String> {
    let py = key.py();
    if roots.keys.is_none() {
        roots.keys = Some(PyDict::new(py).unbind());
    }
    let registry = roots.keys.as_ref().expect("initialized above").bind(py);
    // Pin entries before running arbitrary hash/equality/str methods.
    let known = registry
        .iter()
        .map(|(raw, key)| Ok((raw.extract::<String>()?, key)))
        .collect::<PyResult<Vec<_>>>()?;
    let mut captured = None;
    for (raw, known) in known {
        if matches(&known)? && pandas::same_captured_key(&known, key, pandas::KeyMatch::Identity)? {
            let previous = roots.field_keys.get(&raw).expect("registered key metadata");
            let display = key.str()?.extract::<String>()?;
            verify()?;
            if previous.1 == display {
                return Ok(raw);
            }
            // A later capture may have a different authored display. Retain
            // its actual key, but give that declaration its own projection.
            captured = Some((previous.0.clone(), display));
        }
    }
    let (original, display) = if let Some(captured) = captured {
        captured
    } else {
        (
            crate::values::data::capture_key(key)?,
            key.str()?.extract::<String>()?,
        )
    };
    verify()?;
    retain_key(key, original, display, roots, aliases)
}

/// A native key is already captured, including unavailable identity. Its
/// projection must not be reconstructed through a foreign equality protocol.
pub(super) fn registered_native_key(
    key: &Bound<'_, PyAny>,
    original: &RawKey,
    display: String,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<String> {
    if let Some((token, _)) = roots
        .field_keys
        .iter()
        .find(|(_, known)| &known.0 == original && known.1 == display)
    {
        return Ok(token.clone());
    }
    retain_key(key, original.clone(), display, roots, aliases)
}

fn retain_key(
    key: &Bound<'_, PyAny>,
    original: RawKey,
    display: String,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<String> {
    let id = NEXT_KEY
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| crate::data_error("Python key identity space exhausted"))?;
    let raw = format!("__lichtung_python_key_{id}");
    let py = key.py();
    let registry = roots.keys.get_or_insert_with(|| PyDict::new(py).unbind());
    registry.bind(py).set_item(&raw, key)?;
    roots.field_keys.insert(
        raw.clone(),
        std::sync::Arc::new((original, display.clone())),
    );
    aliases.push((raw.clone(), display));
    Ok(raw)
}

pub(super) struct NdColumns {
    shape: (usize, usize),
    columns: Vec<(usize, Scratch)>,
    identities: Vec<(usize, String)>,
    pub(super) origin: DataSourceInfo,
}

impl NdColumns {
    pub(super) fn names(&self, indices: &[usize]) -> Vec<String> {
        indices
            .iter()
            .map(|index| {
                self.identities
                    .iter()
                    .find(|(known, _)| known == index)
                    .map_or_else(|| format!("Column {}", index + 1), |(_, name)| name.clone())
            })
            .collect()
    }

    pub(super) fn prepare(
        source: &Source<'_>,
        selected: &Selected,
        role: Role,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<Self> {
        let mut columns = Vec::new();
        for &index in &selected.indices {
            if columns.iter().any(|(known, _)| *known == index) {
                continue;
            }
            let data = source.numpy_column(index, role)?;
            if role == Role::Numeric
                && (data.unit().is_some() || matches!(source, Source::External(_)))
            {
                data.ensure_precision()?;
            }
            columns.push((index, data));
        }
        let (names, origin) = source.capture_selection(selected, roots, aliases)?;
        let identities = if matches!(source, Source::Pandas(_) | Source::External(_)) {
            selected.indices.iter().copied().zip(names).collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            shape: source.shape(),
            columns,
            identities,
            origin,
        })
    }

    pub(super) fn with_projection<R>(
        &self,
        apply: impl FnOnce(nd::binding::ColumnProjection<'_>) -> PyResult<R>,
    ) -> PyResult<R> {
        let views = self
            .columns
            .iter()
            .map(|(index, data)| (*index, data.view()))
            .collect::<Vec<_>>();
        let entries = views
            .iter()
            .map(|(index, data)| (*index, data.as_ref()))
            .collect::<Vec<_>>();
        let identities = self
            .identities
            .iter()
            .map(|(index, name)| (*index, name.as_str()))
            .collect::<Vec<_>>();
        let projection =
            nd::binding::ColumnProjection::new(self.shape, &entries).map_err(super::nd_error)?;
        let projection = if identities.is_empty() {
            projection
        } else {
            projection
                .with_identities(&identities)
                .map_err(super::nd_error)?
        };
        let projection = projection
            .with_units(
                self.columns
                    .iter()
                    .filter_map(|(i, v)| v.unit().cloned().map(|unit| (*i, unit))),
            )
            .map_err(super::nd_error)?;
        apply(
            projection
                .with_origin(&self.origin)
                .map_err(super::nd_error)?,
        )
    }
}

/// Owned call-local y transport, retaining its actual selected/direct origin.
pub(super) enum Y {
    Native {
        values: NumericValues,
        polars: bool,
    },
    NdSelected {
        selected: Selected,
        columns: NdColumns,
    },
    NdDirect {
        values: Array2<Option<f64>>,
        rank: usize,
        identity: Option<String>,
        origin: DataSourceInfo,
    },
    PlSelected {
        selected: Selected,
        columns: Vec<Column>,
        rows: usize,
        names: Vec<String>,
        origin: DataSourceInfo,
    },
    PlDirect {
        columns: Vec<Column>,
        rank: usize,
        names: Vec<String>,
        named_frame_rows: Option<usize>,
        origin: DataSourceInfo,
    },
}

impl Y {
    pub(super) fn origin(&self) -> &DataSourceInfo {
        match self {
            Self::Native { values, .. } => values.get_source(),
            Self::NdSelected { columns, .. } => &columns.origin,
            Self::NdDirect { origin, .. }
            | Self::PlSelected { origin, .. }
            | Self::PlDirect { origin, .. } => origin,
        }
    }

    /// Consume the typed selection column by column. Only the schema is
    /// needed by the ordinary constructor after this point.
    pub(super) fn take_columns(&mut self) -> PyResult<(DataSourceInfo, Vec<NumericValues>)> {
        let origin = self.origin().clone();
        let schema = origin.column_schema().map_err(crate::native_error)?;
        let values = match self {
            Self::NdSelected { columns, .. } => {
                columns.shape.0 = 0;
                columns.origin = schema;
                columns
                    .columns
                    .iter_mut()
                    .map(|(index, data)| {
                        let values = nd_column(data, 0, *index)?;
                        *data = Scratch::F64(Array2::default((0, 1)));
                        Ok(values)
                    })
                    .collect::<PyResult<_>>()?
            }
            Self::PlSelected {
                columns,
                rows,
                origin,
                ..
            } => {
                *rows = 0;
                *origin = schema;
                take_polars(columns)?
            }
            _ => {
                return Err(PyTypeError::new_err(
                    "expected a selected column collection",
                ))
            }
        };
        Ok((origin, values))
    }

    pub(super) fn native_numeric(&self, role: &'static str) -> PyResult<NumericValues> {
        if let Self::Native { values, .. } = self {
            return Ok(values.clone());
        }
        let matrix = self.numeric_matrix()?;
        let name = if self.collection() {
            role.to_owned()
        } else {
            match self {
                Self::Native { .. } => unreachable!("native variable returned directly"),
                Self::NdSelected { selected, columns } => {
                    columns.names(&selected.indices).remove(0)
                }
                Self::NdDirect { identity, .. } => {
                    identity.clone().unwrap_or_else(|| role.to_owned())
                }
                Self::PlSelected { columns, .. } | Self::PlDirect { columns, .. } => {
                    columns[0].name().to_string()
                }
            }
        };
        let mut origin = self.origin().clone();
        if self.collection() {
            let shape = origin.selected_shape().to_vec();
            origin = origin.generated(BindingGeneration::WideExpansion, shape);
        }
        let mut values = NumericValues::nullable(name, matrix.iter().copied())
            .with_source(origin)
            .map_err(crate::native_error)?;
        if let Self::NdSelected { columns, .. } = self {
            if self.collection() {
                values = values
                    .with_column_units(
                        columns
                            .columns
                            .iter()
                            .map(|(_, v)| v.unit().cloned())
                            .collect(),
                    )
                    .map_err(crate::native_error)?;
            } else if let Some(unit) = columns.columns[0].1.unit() {
                values = values.unit(unit.clone()).map_err(crate::native_error)?;
            }
        }
        if !self.collection() {
            if let Some((key, name)) = self.origin().field(0) {
                values = values.with_field_key(key, name);
            }
        }
        Ok(values)
    }

    pub(super) fn collection(&self) -> bool {
        match self {
            Self::Native { .. } => false,
            Self::NdSelected { selected, .. } | Self::PlSelected { selected, .. } => {
                selected.collection
            }
            Self::NdDirect { rank, .. } | Self::PlDirect { rank, .. } => *rank == 2,
        }
    }

    /// Run exactly the original pre-x binding protocol, not Expansion/preflight.
    /// A many-y input must also retain its typed columns for the real constructor;
    /// rebinding that immutable Rust scratch later incurs another payload copy,
    /// but never another foreign read or Python call.
    fn copies(&mut self) -> PyResult<usize> {
        self.copies_for("y")
    }

    pub(super) fn copies_for(&mut self, role: &'static str) -> PyResult<usize> {
        match self {
            Self::Native { .. } => Ok(1),
            Self::NdSelected { selected, columns } => columns.with_projection(|projection| {
                let (_, shape) = if selected.collection {
                    nd::binding::NumericSeriesInput::bind_series(
                        selected.indices.as_slice(),
                        Some(&projection),
                        role,
                    )
                } else {
                    nd::binding::NumericSeriesInput::bind_series(
                        selected.indices[0],
                        Some(&projection),
                        role,
                    )
                }
                .map_err(super::nd_error)?;
                Ok(shape.map_or(1, |(_, columns, _)| columns.len()))
            }),
            Self::NdDirect { values, rank, .. } => {
                let (_, shape) = if *rank == 1 {
                    nd::binding::NumericSeriesInput::bind_series(
                        array::column_values(values),
                        None,
                        role,
                    )
                } else {
                    nd::binding::NumericSeriesInput::bind_series(values.view(), None, role)
                }
                .map_err(super::nd_error)?;
                Ok(shape.map_or(1, |(_, columns, _)| columns.len()))
            }
            Self::PlSelected {
                selected,
                columns,
                rows,
                names,
                ..
            } => {
                let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                let projection = pl::binding::ColumnProjection::new(*rows, &names, columns)
                    .map_err(super::pl_error)?;
                let (_, shape) = if selected.collection {
                    pl::binding::NumericSeriesInput::bind_series(&projection, None, role)
                } else {
                    pl::binding::NumericSeriesInput::bind_series(&columns[0], None, role)
                }
                .map_err(super::pl_error)?;
                own_numeric_columns(columns)?;
                Ok(shape.map_or(1, |(_, columns, _)| columns.len()))
            }
            Self::PlDirect {
                columns,
                rank,
                names,
                named_frame_rows,
                ..
            } => {
                let (_, shape) = if *rank == 1 {
                    pl::binding::NumericSeriesInput::bind_series(&columns[0], None, role)
                } else {
                    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                    let projection = pl_direct_projection(*named_frame_rows, &names, columns)?;
                    pl::binding::NumericSeriesInput::bind_series(&projection, None, role)
                }
                .map_err(super::pl_error)?;
                own_numeric_columns(columns)?;
                Ok(shape.map_or(1, |(_, columns, _)| columns.len()))
            }
        }
    }

    fn construct(&self, x: Option<AxisValues>) -> PyResult<ScatterConfig> {
        super::wide::scatter_config(self, x)
    }

    pub(super) fn dependence_columns(&self) -> PyResult<Vec<NumericValues>> {
        let origin = self.origin();
        if !self.collection() || origin.selected_shape().len() != 2 {
            return Err(PyTypeError::new_err(
                "individual requires a rectangular [individual, grid] matrix",
            ));
        }
        let matrix = self.numeric_matrix()?;
        let (n, k) = matrix.dim();
        (0..k)
            .map(|j| {
                let (key, label) = origin
                    .field(j)
                    .unwrap_or_else(|| (j.into(), format!("ice_{j}")));
                let mut values =
                    NumericValues::nullable(label.clone(), matrix.column(j).iter().copied())
                        .with_source_slots(origin.clone(), (0..n).map(|i| i * k + j).collect())
                        .map_err(crate::native_error)?
                        .with_field_key(key, label);
                if let Self::NdSelected { selected, columns } = self {
                    if let Some(unit) = columns
                        .columns
                        .iter()
                        .find(|(i, _)| *i == selected.indices[j])
                        .and_then(|(_, v)| v.unit())
                    {
                        values = values.unit(unit.clone()).map_err(crate::native_error)?;
                    }
                }
                Ok(values)
            })
            .collect()
    }
    pub(super) fn numeric_matrix(&self) -> PyResult<Array2<Option<f64>>> {
        match self {
            Self::Native { values, .. } => {
                Array2::from_shape_vec((values.len(), 1), values.iter().collect())
                    .map_err(|error| crate::data_error(error.to_string()))
            }
            Self::NdDirect { values, .. } => Ok(values.clone()),
            Self::NdSelected { selected, columns } => {
                let values = selected
                    .indices
                    .iter()
                    .map(|index| {
                        columns
                            .columns
                            .iter()
                            .find(|(known, _)| known == index)
                            .expect("selected column was prepared")
                            .1
                            .numeric()
                    })
                    .collect::<PyResult<Vec<_>>>()?;
                combine(&values, columns.shape.0)
            }
            Self::PlSelected { columns, rows, .. } => {
                let values = columns
                    .iter()
                    .map(|column| array::from_polars(column, Role::Numeric)?.numeric())
                    .collect::<PyResult<Vec<_>>>()?;
                combine(&values, *rows)
            }
            Self::PlDirect { columns, .. } => {
                let rows = columns.first().map_or(0, Column::len);
                let values = columns
                    .iter()
                    .map(|column| array::from_polars(column, Role::Numeric)?.numeric())
                    .collect::<PyResult<Vec<_>>>()?;
                combine(&values, rows)
            }
        }
    }
}

pub(super) fn with_nd_identity<R>(
    values: &dyn nd::binding::ArraySource,
    name: &str,
    apply: impl FnOnce(nd::binding::ColumnProjection<'_>) -> PyResult<R>,
) -> PyResult<R> {
    let entries = [(0, values)];
    let identities = [(0, name)];
    let projection = nd::binding::ColumnProjection::new(values.shape(), &entries)
        .map_err(super::nd_error)?
        .with_identities(&identities)
        .map_err(super::nd_error)?;
    apply(projection)
}

pub(super) fn with_direct_projection<R>(
    values: &Array2<Option<f64>>,
    origin: &DataSourceInfo,
    apply: impl FnOnce(nd::binding::ColumnProjection<'_>) -> PyResult<R>,
) -> PyResult<R> {
    let views = (0..values.ncols())
        .map(|column| values.slice_axis(ndarray::Axis(1), ndarray::Slice::from(column..column + 1)))
        .collect::<Vec<_>>();
    let entries = views
        .iter()
        .enumerate()
        .map(|(index, view)| (index, view as &dyn nd::binding::ArraySource))
        .collect::<Vec<_>>();
    let projection = nd::binding::ColumnProjection::new(values.dim(), &entries)
        .map_err(super::nd_error)?
        .with_origin(origin)
        .map_err(super::nd_error)?;
    apply(projection)
}

pub(super) fn pl_direct_projection<'columns>(
    named_frame_rows: Option<usize>,
    names: &'columns [&'columns str],
    columns: &'columns [Column],
) -> PyResult<pl::binding::ColumnProjection<'columns>> {
    match named_frame_rows {
        Some(rows) => pl::binding::ColumnProjection::new(rows, names, columns),
        None => pl::binding::ColumnProjection::from_direct(names, columns),
    }
    .map_err(super::pl_error)
}

fn own_numeric_columns(columns: &mut Vec<Column>) -> PyResult<()> {
    // Numeric role admission already ran in the PL protocol above. Rehome its
    // ordinary f64 normalization/validity into Rust-owned buffers before x can
    // execute Python. An imported Arrow buffer alone is not a value snapshot.
    let owned = columns
        .iter()
        .map(|column| {
            let values = array::from_polars(column, Role::Numeric)?.numeric()?;
            let scratch = Scratch::F64(values);
            let names = [column.name().to_string()];
            Ok(scratch.columns(&names).remove(0))
        })
        .collect::<PyResult<Vec<_>>>()?;
    *columns = owned;
    Ok(())
}

fn prepare_y(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    discovery: bool,
    polars: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Y> {
    prepare_series(source, value, discovery, polars, roots, aliases, "y")
}

pub(super) fn prepare_series(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    discovery: bool,
    polars: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
    role: &'static str,
) -> PyResult<Y> {
    if !discovery {
        if let Ok(series) = value.cast::<super::panel::PreparedColumns>() {
            return series
                .try_borrow_mut()?
                .0
                .take()
                .ok_or_else(|| crate::data_error("panel columns were already consumed"));
        }
        if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::PyNumericValues>>() {
            roots.retain_field_label(
                values.native.raw_name(),
                values.native.field_key(),
                values.native.name(),
            );
            return Ok(Y::Native {
                values: values.native.clone(),
                polars,
            });
        }
        if let Ok(values) = value.extract::<PyRef<'_, crate::values::data::access::PyAxisValues>>()
        {
            if let Some(values) = values.native.get_numeric() {
                roots.retain_field_label(values.raw_name(), values.field_key(), values.name());
                return Ok(Y::Native {
                    values: values.clone(),
                    polars,
                });
            }
            return Err(PyTypeError::new_err(
                "numeric series requires numeric native values",
            ));
        }
    }
    let selected = if discovery {
        Some(source.expect("discovery requires data").discover()?)
    } else {
        source
            .map(|source| source.resolve(value))
            .transpose()?
            .flatten()
    };
    if let Some(selected) = selected {
        let source = source.expect("a selection was resolved against data");
        return selected_series(source, selected, discovery, roots, aliases);
    }
    let mut direct = Direct::new(value, Role::Numeric, role, roots, aliases)?;
    direct.bind_name(value.py(), roots, aliases)?;
    let origin = direct.origin(roots)?;
    if let Data::NdColumns(columns) = direct.data {
        for column in &columns {
            column.ensure_precision()?;
        }
        let width = columns.len();
        return Ok(Y::NdSelected {
            selected: Selected::collection((0..width).collect(), BindingSelector::All),
            columns: NdColumns {
                shape: (columns.first().map_or(0, |c| c.shape().0), width),
                columns: columns.into_iter().enumerate().collect(),
                identities: direct.names.into_iter().enumerate().collect(),
                origin,
            },
        });
    }
    direct_series(source, &direct, origin, polars, aliases, role)
}

fn direct_series(
    source: Option<&Source<'_>>,
    direct: &Direct,
    origin: DataSourceInfo,
    polars: bool,
    aliases: &mut Vec<(String, String)>,
    role: &'static str,
) -> PyResult<Y> {
    if let Data::Nd(values) = &direct.data {
        if values.unit().is_some() {
            let mut values = values.measurement(&direct.names[0])?;
            if let Some((key, name)) = origin.field(0) {
                values = values.with_field_key(key, name);
            }
            return Ok(Y::Native {
                values: values.with_source(origin).map_err(crate::native_error)?,
                polars,
            });
        }
    }
    if polars {
        // Namespace metadata only; unrelated main-source values stay unbound.
        let mut names = match source {
            Some(Source::Polars { names, .. }) => names.clone(),
            _ => Vec::new(),
        };
        if direct.named_frame_rows.is_some() {
            for name in &direct.names {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        Ok(Y::PlDirect {
            columns: direct.columns(),
            rank: direct.rank,
            names,
            named_frame_rows: direct.named_frame_rows,
            origin,
        })
    } else {
        if direct.pandas_name.is_none() && direct.rank == 1 && direct.names[0] != role {
            aliases.push((role.to_owned(), direct.names[0].clone()));
        }
        Ok(Y::NdDirect {
            values: direct.numeric()?,
            rank: direct.rank,
            identity: direct.pandas_name.as_ref().map(|_| direct.names[0].clone()),
            origin,
        })
    }
}

fn nd_column(scratch: &Scratch, column: usize, index: usize) -> PyResult<NumericValues> {
    if scratch.unit().is_some() {
        return scratch.measurement(&format!("Column {}", index + 1));
    }
    let values = scratch
        .view()
        .numeric_column(column, "selected columns")
        .map_err(super::nd_error)?;
    Ok(NumericValues::nullable(
        format!("Column {}", index + 1),
        values,
    ))
}

fn take_polars(columns: &mut [Column]) -> PyResult<Vec<NumericValues>> {
    columns
        .iter_mut()
        .map(|column| {
            let values =
                pl::binding::NumericInput::bind_numeric(&*column, None, "selected columns")
                    .map_err(super::pl_error)?;
            *column = column.clear();
            Ok(values)
        })
        .collect()
}

// Do not transpose direct frames through a dense row-major intermediate.
// The constructor only needs their original namespace and zero-row schema.
pub(super) fn direct_columns(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<(DataSourceInfo, Vec<NumericValues>, Y)> {
    let mut direct = if super::instance(value, "pandas", "DataFrame")? {
        Direct::pandas_frame(value, Role::Numeric, roots, aliases)?
    } else {
        Direct::new(value, Role::Numeric, "collection", roots, aliases)?
    };
    let origin = direct.origin(roots)?;
    let schema = origin.column_schema().map_err(crate::native_error)?;
    let columns = match &mut direct.data {
        Data::Nd(scratch) => (0..scratch.shape().1)
            .map(|i| nd_column(scratch, i, i))
            .collect::<PyResult<_>>()?,
        Data::NdColumns(columns) => columns
            .iter()
            .enumerate()
            .map(|(i, scratch)| nd_column(scratch, 0, i))
            .collect::<PyResult<_>>()?,
        Data::Polars(columns) => take_polars(columns)?,
    };
    direct.data = Data::Nd(Scratch::F64(Array2::default((0, columns.len()))));
    direct.named_frame_rows = direct.named_frame_rows.map(|_| 0);
    let polars = super::columns::polars_route(source, &[value])?;
    let series = direct_series(source, &direct, schema, polars, aliases, "collection")?;
    Ok((origin, columns, series))
}

pub(super) fn selected_series(
    source: &Source<'_>,
    selected: Selected,
    discovery: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<Y> {
    if let Source::Polars { names, shape, .. } = source {
        let columns = selected
            .indices
            .iter()
            .map(|index| {
                let column = source.polars_column(*index, Role::Numeric)?;
                if selected
                    .discovered
                    .iter()
                    .any(|(candidate, dtype)| *candidate == *index && dtype != column.dtype())
                {
                    return Err(crate::data_error(
                        "Polars discovery logical dtype changed during import",
                    ));
                }
                Ok(column)
            })
            .collect::<PyResult<Vec<_>>>()?;
        if discovery {
            let frame = DataFrame::new(shape.0, columns.clone())
                .map_err(|error| crate::data_error(error.to_string()))?;
            let expected = columns
                .iter()
                .map(|column| column.name().as_str())
                .collect::<Vec<_>>();
            if pl::binding::ColumnProjection::numeric_names(&frame) != expected {
                return Err(crate::data_error(
                    "Polars discovery dtype changed during import",
                ));
            }
        }
        let (_, origin) = source.capture_selection(&selected, roots, aliases)?;
        return Ok(Y::PlSelected {
            selected,
            columns,
            rows: shape.0,
            names: names.clone(),
            origin,
        });
    }
    let columns = NdColumns::prepare(source, &selected, Role::Numeric, roots, aliases)?;
    Ok(Y::NdSelected { selected, columns })
}

pub(super) fn fresh_series(
    roots: &mut InputRoots,
    value: &Bound<'_, PyAny>,
    polars: bool,
    aliases: &mut Vec<(String, String)>,
    role: &'static str,
) -> PyResult<Y> {
    if let Some((source, selected)) = fresh(roots, value)? {
        selected_series(&source, selected, false, roots, aliases)
    } else {
        prepare_series(None, value, false, polars, roots, aliases, role)
    }
}

fn prepare_x(
    source: Option<&Source<'_>>,
    value: &Bound<'_, PyAny>,
    polars: bool,
    copies: usize,
    expanded: bool,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<AxisValues> {
    if let Some(temporal) = super::columns::try_temporal_axis_scoped(
        source, value, "x", copies, expanded, roots, aliases,
    )? {
        return Ok(temporal);
    }
    let scalar =
        super::columns::Scalar::prepare(source, value, Role::Numeric, "x", roots, aliases)?;
    Ok(AxisValues::Numeric(scalar.adopt_rows(
        scalar.numeric_on_route("x", copies, polars)?,
        expanded,
    )))
}

pub(crate) fn defaults<K: kind::Marker>(
    config: Config<K>,
    roots: &InputRoots,
    aliases: Vec<(String, String)>,
) -> Config<K> {
    if aliases.is_empty() && roots.field_keys.is_empty() {
        return config;
    }
    let mut labels = config.native.get_labels().clone();
    for (raw, display) in aliases {
        let key = roots
            .field_keys
            .get(&raw)
            .map(|original| original.0.clone());
        labels = labels.capture_alias(raw, key, display);
    }
    config.labels(roots.capture_labels(labels))
}

impl InputRoots {
    // A later exact binding may reuse a token while retaining a newly captured
    // original key or display name. The older native snapshot keeps its own map.
    pub(super) fn capture_labels(
        &self,
        mut labels: lichtung_plot::formatting::Labels,
    ) -> lichtung_plot::formatting::Labels {
        for root in &self.auxiliary {
            labels = root.capture_labels(labels);
        }
        for (raw, original) in &self.field_keys {
            labels = labels.capture_alias(raw, Some(original.0.clone()), &original.1);
        }
        labels
    }
}

pub(super) fn flat_native(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    use crate::values::data::{
        access::PyAxisValues, PyCategoryValues, PyDateValues, PyDurationValues, PyNumericValues,
        PyRawKeyValues, PyTimeValues,
    };
    if value.is_instance_of::<PyNumericValues>()
        || value.is_instance_of::<PyCategoryValues>()
        || value.is_instance_of::<PyRawKeyValues>()
        || value.is_instance_of::<PyDateValues>()
        || value.is_instance_of::<PyTimeValues>()
        || value.is_instance_of::<PyDurationValues>()
        || value.is_instance_of::<PyAxisValues>()
    {
        return Ok(true);
    }
    if !super::native_sequence(value) {
        return Ok(false);
    }
    Ok(!super::entries(value, "input")?
        .first()
        .is_some_and(super::native_sequence))
}

#[expect(
    clippy::too_many_lines,
    reason = "preserves exact scatter mode validation and numeric/temporal fast paths"
)]
pub(crate) fn scatter(
    data: Option<&Bound<'_, PyAny>>,
    x: &Bound<'_, PyAny>,
    y: &Bound<'_, PyAny>,
    hue: Option<&Bound<'_, PyAny>>,
    by_row_position: bool,
    numeric_only: bool,
    unset: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Scatter>> {
    // Presence and scientific call form are decided before any source/value work.
    let data = data.filter(|data| !data.is_none());
    if by_row_position {
        if !x.is(unset) {
            return Err(PyTypeError::new_err("by_row_position excludes explicit x"));
        }
    } else if x.is(unset) {
        return Err(PyTypeError::new_err("ordinary scatter requires x"));
    }
    if numeric_only {
        if !by_row_position || data.is_none() || !y.is(unset) {
            return Err(PyTypeError::new_err(
                "numeric_only requires data, by_row_position and omitted y",
            ));
        }
    } else if y.is(unset) {
        return Err(PyTypeError::new_err("scatter requires y"));
    }
    if data.is_none() && !by_row_position && flat_native(x)? && flat_native(y)? {
        // P1's exact extraction order and delayed alignment remain unchanged.
        let mut roots = InputRoots::default();
        let mut aliases = Vec::new();
        let x = match super::columns::try_temporal_axis(None, x, "x", 1, &mut roots, &mut aliases)?
        {
            Some(axis) => axis,
            None => AxisValues::Numeric(core_numeric(x, "x", &mut roots, &mut aliases)?),
        };
        let y = match super::columns::try_temporal_axis(None, y, "y", 1, &mut roots, &mut aliases)?
        {
            Some(axis) => axis,
            None => AxisValues::Numeric(core_numeric(y, "y", &mut roots, &mut aliases)?),
        };
        let hue = hue
            .filter(|hue| !hue.is_none())
            .map(|value| core_category(value, &mut roots, &mut aliases))
            .transpose()?;
        let mut native = Plot::scatter(x, y);
        if let Some(hue) = hue {
            native = native.hue(hue);
        }
        return Ok(Prepared {
            config: defaults(
                Config {
                    native,
                    origin: Origin::Core,
                },
                &roots,
                aliases,
            ),
            roots,
        });
    }
    let source = data.map(Source::new).transpose()?;
    let mut roots = InputRoots {
        source: data.map(|data| data.clone().unbind()),
        source_ref: data.map(|_| lichtung_plot::data::DataSourceRef::capture()),
        ..InputRoots::default()
    };
    // This uses real container types only, never x key/dtype/value processing.
    let polars = matches!(source, Some(Source::Polars { .. }))
        || (source.is_none()
            && (super::instance(y, "polars", "Series")?
                || super::instance(y, "polars", "DataFrame")?
                || super::instance(x, "polars", "Series")?
                || super::instance(x, "polars", "DataFrame")?));
    let mut aliases = Vec::new();
    if !by_row_position && !numeric_only {
        if let Some(y_temporal) =
            super::columns::try_temporal_axis(source.as_ref(), y, "y", 1, &mut roots, &mut aliases)?
        {
            let x_val = prepare_x(
                source.as_ref(),
                x,
                polars,
                1,
                false,
                &mut roots,
                &mut aliases,
            )?;
            let config = Config {
                native: Plot::scatter(x_val, y_temporal),
                origin: Origin::Core,
            };
            let config = super::channels::initial_hue(
                config,
                source.as_ref(),
                &mut roots,
                &mut aliases,
                hue,
            )?;
            if let Some(source) = &source {
                source.verify()?;
            }
            return Ok(Prepared {
                config: defaults(config, &roots, aliases),
                roots,
            });
        }
    }
    let mut y = prepare_y(
        source.as_ref(),
        y,
        numeric_only,
        polars,
        &mut roots,
        &mut aliases,
    )?;
    if by_row_position && !y.collection() {
        return Err(PyTypeError::new_err(
            "by_row_position requires a column collection or direct rectangle",
        ));
    }
    // Original authority: y bind -> x bind/repeat -> length -> Expansion.
    // The native protocols, not a Python row-expansion loop, produce owned x.
    let copies = y.copies()?;
    let x = if by_row_position {
        None
    } else {
        Some(prepare_x(
            source.as_ref(),
            x,
            polars,
            copies,
            y.collection(),
            &mut roots,
            &mut aliases,
        )?)
    };
    let config = y.construct(x)?;
    let config =
        super::channels::initial_hue(config, source.as_ref(), &mut roots, &mut aliases, hue)?;
    if let Some(source) = &source {
        source.verify()?;
    }
    Ok(Prepared {
        config: defaults(config, &roots, aliases),
        roots,
    })
}

fn core_numeric(
    value: &Bound<'_, PyAny>,
    role: &'static str,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<NumericValues> {
    if super::native_sequence(value) {
        return super::numeric(value, role);
    }
    super::columns::Scalar::prepare(None, value, Role::Numeric, role, roots, aliases)?.numeric(role)
}

fn core_category(
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Vec<(String, String)>,
) -> PyResult<CategoryValues> {
    super::columns::Scalar::prepare(None, value, Role::DiscreteKey, "hue", roots, aliases)?
        .discrete_key("hue")
}

pub(super) fn fresh<'py>(
    roots: &InputRoots,
    value: &Bound<'py, PyAny>,
) -> PyResult<Option<(Source<'py>, Selected)>> {
    if direct_container(value)? {
        return Ok(None);
    }
    let source = roots
        .source
        .as_ref()
        .ok_or_else(|| PyTypeError::new_err("a column selector requires a retained data source"))?;
    let source = Source::new(source.bind(value.py()))?;
    source
        .resolve(value)?
        .map(|selected| (source, selected))
        .map_or_else(
            || {
                Err(PyTypeError::new_err(
                    "expected a direct variable or an exact column selector",
                ))
            },
            |selection| Ok(Some(selection)),
        )
}

pub(super) fn capture_ids_nd(columns: &[Scratch]) -> PyResult<SourceRows> {
    let mut vectors = Vec::new();
    let mut rows = None;
    for data in columns {
        let (height, width) = data.shape();
        if rows.is_some_and(|rows| rows != height) {
            return Err(crate::data_error(
                "source ID columns must have the same height",
            ));
        }
        rows = Some(height);
        let source = data.view();
        for index in 0..width {
            vectors.push(
                source
                    .id_column(index, "source rows")
                    .map_err(super::nd_error)?,
            );
        }
    }
    if vectors.is_empty() {
        return Err(crate::data_error("select at least one ID column"));
    }
    SourceRows::new(
        (0..rows.unwrap_or(0)).flat_map(|row| vectors.iter().map(move |column| column[row])),
    )
    .map_err(crate::native_error)
}

pub(super) fn capture_ids_pl(columns: &[Column], collection: bool) -> PyResult<SourceRows> {
    if collection {
        let refs = columns.iter().collect::<Vec<_>>();
        pl::binding::SourceRowsInput::bind_source_rows(refs.as_slice(), None, "source rows")
    } else {
        pl::binding::SourceRowsInput::bind_source_rows(&columns[0], None, "source rows")
    }
    .map_err(super::pl_error)
}

fn validate_id_scope<K: kind::SourceRows>(
    config: &Config<K>,
    origin: &DataSourceInfo,
    cells: bool,
) -> PyResult<()> {
    if let [rows, columns] = origin.selected_shape() {
        let expected = match &config.origin {
            Origin::Core => {
                return Err(PyTypeError::new_err(
                    "source rows requires one variable for this plot",
                ))
            }
            Origin::Nd(metadata) => metadata.cell_shape(),
            Origin::Polars(metadata) => metadata.cell_shape(),
        };
        if expected != Some((*rows, *columns)) {
            return Err(crate::data_error(format!(
                "source rows require cell shape {expected:?}, got ({rows}, {columns})"
            )));
        }
    } else if !cells && config.row_copies() != 1 {
        return Err(crate::data_error(
            "provide unique per-cell IDs, not repeated row IDs",
        ));
    }
    Ok(())
}

pub(crate) fn source_rows<K: kind::SourceRows>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    rows(config, roots, value, false)
}

pub(crate) fn source_rows_cells<K: kind::SourceRows>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<K>> {
    rows(config, roots, value, true)
}

fn rows<K: kind::SourceRows>(
    config: &Config<K>,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
    cells: bool,
) -> PyResult<Prepared<K>> {
    let mut roots = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    let ids = capture_rows(&mut roots, value, &mut aliases, |origin| {
        validate_id_scope(config, origin, cells)
    })?;
    let config = match &config.origin {
        Origin::Core => config.clone().map_native(|native| native.source_rows(ids)),
        Origin::Nd(metadata) => super::families::from_nd(
            nd::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .source_rows_cells(ids)
                .map_err(super::nd_error)?,
        ),
        Origin::Polars(metadata) => super::families::from_pl(
            pl::PlotAdapter::from_parts(config.native.clone(), metadata.clone())
                .source_rows_cells(ids)
                .map_err(super::pl_error)?,
        ),
    };
    Ok(Prepared {
        config: defaults(config, &roots, aliases),
        roots,
    })
}

/// Capture one real identity vector or cell rectangle; the receiver checks
/// the declared scope before reading the selected columns.
pub(super) fn capture_rows(
    roots: &mut InputRoots,
    value: &Bound<'_, PyAny>,
    aliases: &mut Vec<(String, String)>,
    validate: impl FnOnce(&DataSourceInfo) -> PyResult<()>,
) -> PyResult<SourceRows> {
    let (origin, ids) = if let Some((source, selected)) = fresh(roots, value)? {
        let (_, origin) = source.capture_selection(&selected, roots, aliases)?;
        validate(&origin)?;
        let ids = if matches!(&source, Source::Polars { .. }) {
            let columns = selected
                .indices
                .iter()
                .map(|&index| source.polars_column(index, Role::Ids))
                .collect::<PyResult<Vec<_>>>()?;
            capture_ids_pl(&columns, selected.collection)?
        } else {
            let columns = selected
                .indices
                .iter()
                .map(|&index| source.numpy_column(index, Role::Ids))
                .collect::<PyResult<Vec<_>>>()?;
            capture_ids_nd(&columns)?
        };
        source.verify()?;
        (origin, ids)
    } else {
        let mut direct = Direct::new(value, Role::Ids, "source rows", roots, aliases)?;
        direct.bind_name(value.py(), roots, aliases)?;
        let origin = direct.origin(roots)?;
        validate(&origin)?;
        let ids = match &direct.data {
            Data::Nd(values) => capture_ids_nd(std::slice::from_ref(values))?,
            Data::NdColumns(values) => capture_ids_nd(values)?,
            Data::Polars(columns) => capture_ids_pl(columns, direct.rank == 2)?,
        };
        (origin, ids)
    };
    ids.with_source(origin).map_err(crate::native_error)
}
