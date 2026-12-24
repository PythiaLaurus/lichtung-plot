//! Independent heatmap channels retain original record order or matrix shape.
use super::{
    array::{Role, Scratch},
    binding::{self, Data, Direct, Source},
    channels::Booleans,
    families, Config, InputRoots, Origin, Prepared,
};
use crate::values::data::{PyBooleanValues, PyCategoryValues, PyNumericValues, PyTextValues};
use lichtung_plot::{data::DataSourceInfo, kind, AnnotationValues, CategoryValues, NumericValues};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyFloat, PyInt, PyString},
};

type Heatmap = Config<kind::Heatmap>;
type Aliases = Vec<(String, String)>;

fn shape(config: &Heatmap, role: &str, actual: (usize, usize)) -> PyResult<()> {
    let expected = match &config.origin {
        Origin::Core => None,
        Origin::Nd(meta) => meta.cell_shape(),
        Origin::Polars(meta) => meta.cell_shape(),
    };
    if expected != Some(actual) {
        return Err(crate::data_error(format!(
            "heatmap {role} requires cell shape {expected:?}, got {actual:?}"
        )));
    }
    Ok(())
}

pub(crate) fn display_mask(
    config: &Heatmap,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Heatmap>> {
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    if let Ok(table) = value.cast::<PyCellValues>() {
        let mut next = config.clone();
        next.native = next
            .native
            .display_mask(table.get().native.clone())
            .map_err(crate::native_error)?;
        return Ok(families::finish(next, staged, aliases));
    }
    let mask = if value.is_none() {
        None
    } else if let Ok(values) = value.cast::<PyBooleanValues>() {
        Some(values.get().native.clone())
    } else {
        let values = Booleans::prepare_for(
            &mut staged,
            value,
            false,
            "display_mask",
            "display_mask",
            &mut aliases,
        )?;
        if let Some(dim) = values.grid_shape() {
            shape(config, "display_mask", dim)?;
        }
        Some(values.native()?)
    };
    let mut next = config.clone();
    next.native = next
        .native
        .display_mask(mask)
        .map_err(crate::native_error)?;
    Ok(families::finish(next, staged, aliases))
}

pub(crate) fn annotation_values(
    config: &Heatmap,
    roots: &InputRoots,
    value: &Bound<'_, PyAny>,
) -> PyResult<Prepared<kind::Heatmap>> {
    let mut staged = roots.stage(value.py())?;
    let mut aliases = Vec::new();
    if let Ok(table) = value.cast::<PyCellValues>() {
        let mut next = config.clone();
        next.native = next
            .native
            .annotation_values(table.get().native.clone())
            .map_err(crate::native_error)?;
        return Ok(families::finish(next, staged, aliases));
    }
    let values: Option<AnnotationValues> = if value.is_none() {
        None
    } else if let Ok(values) = value.cast::<PyNumericValues>() {
        Some(values.get().native.clone().into())
    } else if let Ok(values) = value.cast::<PyCategoryValues>() {
        Some(literal(&values.get().native)?)
    } else if let Ok(values) = value.cast::<PyTextValues>() {
        Some(values.get().native.clone().into())
    } else if super::native_sequence(value) {
        Some(sequence(config, value)?)
    } else {
        Some(columns(config, value, &mut staged, &mut aliases)?)
    };
    let mut next = config.clone();
    next.native = next
        .native
        .annotation_values(values)
        .map_err(crate::native_error)?;
    Ok(families::finish(next, staged, aliases))
}

fn literal(values: &CategoryValues) -> PyResult<AnnotationValues> {
    lichtung_plot::data::TextValues::try_from(values)
        .map(AnnotationValues::Text)
        .map_err(crate::native_error)
}

const ROLE: &str = "annotation_values";
fn sequence(config: &Heatmap, value: &Bound<'_, PyAny>) -> PyResult<AnnotationValues> {
    let mut cells = super::entries(value, ROLE)?;
    let dims = if cells.first().is_some_and(super::native_sequence) {
        let rows = cells.len();
        let width = super::entries(&cells[0], ROLE)?.len();
        shape(config, ROLE, (rows, width))?;
        let mut flat = Vec::new();
        for row in cells {
            let entries = super::entries(&row, ROLE)?;
            if entries.len() != width {
                return Err(crate::data_error(
                    "annotation_values requires equal row widths",
                ));
            }
            flat.extend(entries);
        }
        cells = flat;
        vec![rows, width]
    } else {
        vec![cells.len()]
    };
    let source = DataSourceInfo::direct(dims);
    if cells
        .iter()
        .any(|v| v.is_instance_of::<PyString>() || v.is_instance_of::<crate::values::PyText>())
    {
        return super::labels::text_values(ROLE, &cells, None, None)?
            .with_source(source)
            .map(AnnotationValues::Text)
            .map_err(crate::native_error);
    }
    let values = cells
        .iter()
        .map(|v| {
            if !v.is_none()
                && (v.is_instance_of::<PyBool>()
                    || !(v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>()))
            {
                return Err(PyTypeError::new_err(
                    "annotation_values requires numbers or text",
                ));
            }
            let number = v.extract::<Option<f64>>()?;
            if v.is_instance_of::<PyInt>() && !v.eq(number)? {
                return Err(crate::data_error(
                    "annotation_values integer cannot be represented exactly in binary64",
                ));
            }
            Ok(number)
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(NumericValues::nullable(ROLE, values)
        .with_source(source)
        .map_err(crate::native_error)?
        .into())
}

fn columns(
    config: &Heatmap,
    value: &Bound<'_, PyAny>,
    roots: &mut InputRoots,
    aliases: &mut Aliases,
) -> PyResult<AnnotationValues> {
    let table = super::instance(value, "pandas", "DataFrame")?
        || super::instance(value, "polars", "DataFrame")?;
    let selected = if table {
        let source = Source::new(value)?;
        let fields = source.table_selection(None)?;
        Some((source, fields))
    } else {
        binding::fresh(roots, value)?
    };
    let (columns, grid, name, source) = if let Some((source, selected)) = selected {
        let values = selected
            .indices
            .iter()
            .map(|&i| source.numpy_column(i, Role::Category))
            .collect::<PyResult<Vec<_>>>()?;
        let (names, origin) = source.capture_selection(&selected, roots, aliases)?;
        source.verify()?;
        let name = if selected.collection {
            ROLE.to_owned()
        } else {
            names[0].clone()
        };
        let origin = if table {
            let keys = (0..names.len())
                .map(|index| {
                    origin.field(index).map_or_else(
                        || lichtung_plot::data::RawKey::from(names[index].as_str()),
                        |(key, _)| key,
                    )
                })
                .collect();
            DataSourceInfo::direct_fields(vec![source.shape().0, names.len()], Some(keys))
        } else {
            origin
        };
        (values, selected.collection, name, origin)
    } else {
        let role = if super::instance(value, "pandas", "Series")? {
            Role::Category
        } else {
            Role::Numeric
        };
        let mut direct = Direct::new(value, role, ROLE, roots, aliases)?;
        direct.bind_name(value.py(), roots, aliases)?;
        let origin = direct.origin(roots)?;
        let columns = match direct.data {
            Data::Nd(v) => vec![v],
            Data::NdColumns(v) => v,
            Data::Polars(v) => v
                .iter()
                .map(|c| super::array::from_polars(c, Role::Category))
                .collect::<PyResult<Vec<_>>>()?,
        };
        let name = if direct.rank == 1 {
            direct
                .names
                .first()
                .cloned()
                .unwrap_or_else(|| ROLE.to_owned())
        } else {
            ROLE.to_owned()
        };
        (columns, direct.rank == 2, name, origin)
    };
    if grid {
        let rows = columns.first().map_or(0, |col| col.shape().0);
        shape(
            config,
            ROLE,
            (rows, columns.iter().map(|col| col.shape().1).sum()),
        )?;
    }
    bind_columns(&columns, grid, name, source)
}

fn bind_columns(
    columns: &[Scratch],
    grid: bool,
    name: String,
    source: DataSourceInfo,
) -> PyResult<AnnotationValues> {
    let rows = columns
        .first()
        .ok_or_else(|| crate::data_error("annotation_values needs at least one column"))?
        .shape()
        .0;
    if columns.iter().any(|col| col.shape().0 != rows) {
        return Err(crate::data_error(
            "annotation_values requires equal column lengths",
        ));
    }
    let field = if grid { None } else { source.field(0) };
    if columns.iter().any(|v| matches!(v, Scratch::String(_))) {
        let mut labels = Vec::new();
        for row in 0..rows {
            for col in columns {
                let Scratch::String(values) = col else {
                    return Err(PyTypeError::new_err(
                        "all annotation columns must have the same kind",
                    ));
                };
                labels.extend(values.row(row).iter().cloned());
            }
        }
        let mut values = CategoryValues::nullable(name, labels)
            .and_then(|v| v.with_source(source))
            .map_err(crate::native_error)?;
        if let Some((key, name)) = field {
            values = values.with_field_key(key, name);
        }
        literal(&values)
    } else {
        let numbers = columns
            .iter()
            .map(|v| {
                v.ensure_precision()?;
                v.numeric()
            })
            .collect::<PyResult<Vec<_>>>()?;
        let mut flat = Vec::new();
        for row in 0..rows {
            for col in &numbers {
                flat.extend(col.row(row).iter().copied());
            }
        }
        let mut values = NumericValues::nullable(name, flat)
            .with_source(source)
            .map_err(crate::native_error)?;
        if let Some((key, name)) = field {
            values = values.with_field_key(key, name);
        }
        let unit = columns[0].unit();
        if columns.iter().any(|col| col.unit() != unit) {
            return Err(crate::data_error("annotation_values units must agree"));
        }
        if let Some(unit) = unit {
            values = values.unit(unit.clone()).map_err(crate::native_error)?;
        }
        Ok(values.into())
    }
}
/// A captured independent table, without references back to the mutable host.
#[pyclass(
    name = "CellValues",
    module = "lichtung_plot.data",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PyCellValues {
    pub(crate) native: lichtung_plot::CellValues,
}

fn single(source: &Source<'_>, value: &Bound<'_, PyAny>) -> PyResult<binding::Selected> {
    source
        .resolve(value)?
        .filter(|s| !s.collection)
        .ok_or_else(|| {
            PyTypeError::new_err("CellValues requires a single column selector in its own table")
        })
}

#[pymethods]
impl PyCellValues {
    #[staticmethod]
    #[pyo3(signature=(data, *,keys,values))]
    fn keyed<'py>(
        data: &Bound<'py, PyAny>,
        keys: &Bound<'py, PyAny>,
        values: &Bound<'py, PyAny>,
    ) -> PyResult<Self> {
        use lichtung_plot::data::{AxisValues, GroupDimensionRef, GroupKeys, KeyValues, RawKey};
        use lichtung_plot::{BooleanValues, CellValueData, CellValues};
        let source = Source::new(data)?;
        let mut roots = InputRoots::default();
        let mut aliases = Vec::new();
        let mut dimensions = Vec::new();
        let mut columns = Vec::new();
        for key in super::entries(keys, "cell keys")? {
            let selected = single(&source, &key)?;
            let index = selected.indices[0];
            let column = super::columns::key_values_with_source(
                &key,
                "cell keys",
                Some(selected),
                Some(&source),
                &mut roots,
                &mut aliases,
            )?;
            let (info, axis) = match column {
                KeyValues::Strings(v) => (v.get_source().clone(), AxisValues::Category(v)),
                KeyValues::Raw(v) => (v.get_source().clone(), AxisValues::Keys(v)),
                _ => return Err(PyTypeError::new_err("unsupported cell key column")),
            };
            let field = info
                .field(0)
                .map_or_else(|| RawKey::from(index), |(key, _)| key);
            dimensions.push(GroupDimensionRef::Named(field));
            columns.push(axis);
        }
        let keys = GroupKeys::new(dimensions, columns).map_err(crate::native_error)?;
        let selector = single(&source, values)?;
        let column = source.numpy_column(selector.indices[0], Role::Category)?;
        let (names, origin) = source.capture_selection(&selector, &mut roots, &mut aliases)?;
        source.verify()?;
        let field = origin.field(0);
        let name = field
            .as_ref()
            .map_or_else(|| names[0].clone(), |(_, name)| name.clone());
        let values = if let Scratch::Bool(v) = column {
            let mut flags = BooleanValues::nullable(name, v.iter().copied())
                .with_source(origin)
                .map_err(crate::native_error)?;
            if let Some((key, name)) = field {
                flags = flags.with_field_key(key, name);
            }
            CellValueData::Boolean(flags)
        } else {
            match bind_columns(&[column], false, name, origin)? {
                AnnotationValues::Text(v) => CellValueData::Text(v),
                AnnotationValues::Numeric(v) => CellValueData::Numeric(v),
                _ => return Err(PyTypeError::new_err("unsupported cell value source")),
            }
        };
        Ok(Self {
            native: CellValues::keyed(keys, values).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn keys(&self) -> crate::values::data::access::PyGroupKeys {
        crate::values::data::access::PyGroupKeys {
            native: self.native.keys().clone(),
        }
    }

    #[getter]
    fn values(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use lichtung_plot::CellValueData;
        match self.native.values() {
            CellValueData::Text(v) => {
                Ok(Py::new(py, PyTextValues { native: v.clone() })?.into_any())
            }
            CellValueData::Numeric(v) => {
                Ok(Py::new(py, PyNumericValues { native: v.clone() })?.into_any())
            }
            CellValueData::Boolean(v) => {
                Ok(Py::new(py, PyBooleanValues { native: v.clone() })?.into_any())
            }
            _ => Err(PyTypeError::new_err("unsupported cell value source")),
        }
    }
}
