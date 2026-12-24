//! Lossless table materialization, after the ordinary binding selector has run.

use super::{
    invalid, BindingField, BindingInput, BindingObject, Column, Object, RawKey, Rc, Result,
    TextType,
};
use crate::{
    data::source::collect_source,
    plots::{CellValue, TableColumn},
};
use std::borrow::Borrow;

impl<'a> BindingObject<'a> {
    /// Add a lazy lossless table interpretation to an existing vector provider.
    /// Only roles consuming table cells invoke this conversion.
    #[doc(hidden)]
    #[must_use]
    pub fn with_table_column(
        self,
        len: usize,
        load: impl Fn() -> Result<TableColumn> + 'a,
    ) -> Self {
        Self(Rc::new(Object::TableColumn {
            len,
            load: Box::new(load),
            vector: Some(self),
        }))
    }

    /// Supply a native table column without coercing it into a plotting vector.
    #[doc(hidden)]
    pub fn table_column(column: TableColumn) -> Self {
        Self(Rc::new(Object::TableColumn {
            len: column.values.len(),
            load: Box::new(move || Ok(column.clone())),
            vector: None,
        }))
    }

    /// Supply the scalar for one edited body anchor.
    #[doc(hidden)]
    pub fn cell_value(value: CellValue) -> Self {
        Self(Rc::new(Object::TableColumn {
            len: 1,
            load: Box::new(move || TableColumn::unnamed(0, [value.clone()])),
            vector: None,
        }))
    }

    pub(in crate::recipe) fn materialize_column(
        &self,
        key: RawKey,
        name: Option<&str>,
    ) -> Result<TableColumn> {
        let mut column = match self.loaded_object()? {
            Object::Measured {
                input,
                selector,
                unit,
                resolved,
            } => {
                let read = || {
                    input
                        .materialize_column(key, name)?
                        .with_measurement_unit(unit.resolve(resolved)?.clone())
                };
                return read().map_err(|e| e.with_prefix(&format!("column_units {selector:?}")));
            }
            Object::TableColumn { len, load, .. } => {
                let column = load()?;
                if column.values.len() != *len {
                    return Err(invalid(format!(
                        "table column {key:?}: expected {len} rows, got {}",
                        column.values.len()
                    )));
                }
                column
            }
            Object::Sequence { vector, .. } => return vector.materialize_column(key, name),
            _ => {
                let source = self.column()?;
                let cells = TableColumn::new(key.clone(), source.cell_values()?)?;
                match source {
                    Column::Numeric(values) => match values.get_unit() {
                        Some(unit) => cells.with_measurement_unit(unit.clone())?,
                        None => cells,
                    },
                    Column::Instant(values) => match values.cf_reference() {
                        Some(reference) => cells.with_cf_reference(reference.clone())?,
                        None => cells,
                    },
                    _ => cells,
                }
            }
        };
        column.set_identity(key, name)?;
        Ok(column)
    }
}

impl Column {
    fn cell_values(&self) -> Result<Vec<CellValue>> {
        use CellValue as V;
        Ok(match self {
            Self::Numeric(values) => values.iter().map(V::from).collect(),
            Self::Boolean(values) => values.iter().map(V::from).collect(),
            Self::Integer(values) => values.iter().map(|v| V::from(v.cloned())).collect(),
            Self::Category(values) => values.iter().map(V::from).collect(),
            Self::Rows(values) => values.iter().map(V::from).collect(),
            Self::Date(values) => values.iter().map(V::from).collect(),
            Self::Instant(values) => values.iter().map(|v| V::from(v.cloned())).collect(),
            Self::Duration(values) => values.iter().map(V::from).collect(),
            Self::Keys {
                values,
                numeric_projections,
                ..
            } => collect_source(values.iter().enumerate().map(|(i, v)| {
                if let Some(&value) = numeric_projections.get(&i) {
                    return Ok(V::Float(value));
                }
                scalar(v.cloned())
            }))?,
            Self::Text {
                values,
                dtype,
                numeric,
            } => collect_source(values.iter().map(|v| {
                let Some(text) = v else { return Ok(V::Missing) };
                let token = text.trim();
                let key = if let Some(dtype) = dtype {
                    dtype.key(text)?
                } else if !numeric {
                    Some(RawKey::from(text))
                } else if token.is_empty() {
                    None
                } else if token
                    .trim_start_matches(['+', '-'])
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                {
                    Some(RawKey::Integer(crate::recipe::keys::decode_integer(token)?))
                } else {
                    TextType::F64.key(text)?
                };
                scalar(key)
            }))?,
            _ => return Err(invalid("expected a column of native table values")),
        })
    }
}

fn scalar(value: Option<RawKey>) -> Result<CellValue> {
    Ok(match value {
        None => CellValue::Missing,
        Some(RawKey::String(v)) => v.into(),
        Some(RawKey::Boolean(v)) => v.into(),
        Some(RawKey::Integer(v)) => v.into(),
        Some(RawKey::Float(v)) => v.into(),
        Some(RawKey::Date(v)) => v.into(),
        Some(RawKey::Duration(v)) => v.into(),
        Some(RawKey::Instant(v)) => v.into(),
        Some(RawKey::LocalTimestamp(v)) => v.into(),
        Some(RawKey::Unavailable(_)) => return Err(invalid("unavailable table value")),
        Some(v) => CellValue::Category(v),
    })
}

impl BindingInput for CellValue {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::cell_value(self.clone()))
    }
}
impl BindingInput for &CellValue {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::cell_value((*self).clone()))
    }
}
impl BindingInput for &TableColumn {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::table_column((*self).clone()))
    }
}

fn columns(columns: &[TableColumn]) -> Result<BindingObject<'_>> {
    let rows = columns.first().map_or(0, |column| column.values.len());
    let fields = collect_source(columns.iter().map(|column| {
        let field = &column.field;
        let numeric = numeric_values(column.values.iter())?;
        let vector =
            BindingObject::deferred(move || {
                // A field used as source_rows must be exact. A different
                // logical type is not a missing integer observation.
                let values = collect_source(column.values.iter().enumerate().map(
                    |(row, value)| match value {
                        CellValue::Integer(i) => Ok(Some(i.clone())),
                        CellValue::Missing => Ok(None),
                        _ => Err(invalid(format!(
                            "table field {:?}, row {row}: expected an exact integer",
                            field.key()
                        ))),
                    },
                ))?;
                let ids =
                    crate::data::IntegerValues::nullable(field.name().unwrap_or_default(), values)?;
                Ok(BindingObject(Rc::new(Object::Column(Column::Integer(ids)))))
            });
        Ok(BindingField::new(
            field.name().map(|_| field.key().clone()),
            field.name().unwrap_or_default(),
            numeric,
            vector.with_table_column(column.values.len(), move || Ok(column.clone())),
        ))
    }))?;
    Ok(BindingObject::table(rows, fields))
}

impl BindingInput for &[TableColumn] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        columns(self)
    }
}
impl BindingInput for &Vec<TableColumn> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        columns(self)
    }
}
impl<const N: usize> BindingInput for &[TableColumn; N] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        columns(self.as_slice())
    }
}

fn numeric_values(values: impl Iterator<Item = impl Borrow<CellValue>>) -> Result<bool> {
    let mut numeric = false;
    for value in values {
        crate::operation::check()?;
        match value.borrow() {
            CellValue::Missing => (),
            CellValue::Float(_) | CellValue::Integer(_) | CellValue::Decimal { .. } => {
                numeric = true;
            }
            _ => return Ok(false),
        }
    }
    Ok(numeric)
}

fn row_input<T: Clone + Into<CellValue>, R: AsRef<[T]>>(rows: &[R]) -> Result<BindingObject<'_>> {
    let width = rows.first().map_or(0, |r| r.as_ref().len());
    for (i, row) in rows.iter().enumerate() {
        if row.as_ref().len() != width {
            return Err(invalid(format!(
                "table row {i} has {} columns, expected {width}",
                row.as_ref().len()
            )));
        }
    }
    let fields = collect_source((0..width).map(|i| {
        let values = move || rows.iter().map(move |r| r.as_ref()[i].clone().into());
        Ok(BindingField::new(
            None,
            "",
            numeric_values(values())?,
            BindingObject::deferred(move || {
                TableColumn::unnamed(i, values()).map(BindingObject::table_column)
            }),
        ))
    }))?;
    Ok(BindingObject::table(rows.len(), fields))
}

impl<T: Clone + Into<CellValue>, const M: usize, const N: usize> BindingInput for &[[T; N]; M] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        row_input(self.as_slice())
    }
}
impl<T: Clone + Into<CellValue>> BindingInput for &Vec<Vec<T>> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        row_input(self.as_slice())
    }
}
impl<T: Clone + Into<CellValue>> BindingInput for &[Vec<T>] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        row_input(self)
    }
}
