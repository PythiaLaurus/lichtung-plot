//! Attach units to the actual source fields before logical key mapping.
//! Numeric vectors and table fields interpret these declarations; keys do not.

use super::{
    invalid, table_indices, unique_key, BindingObject, BindingSelector, Bindings, HashSet,
    NumericValues, Object, OnceCell, RawKey, Rc, Result,
};
use crate::{
    recipe::{measurements::declared_columns, source::FileUnit},
    units::{IntoUnit, Unit},
};

#[derive(Clone)]
pub(super) enum FieldUnit {
    Memory(Unit),
    File { source: Rc<str>, value: FileUnit },
}

impl FieldUnit {
    pub(super) fn resolve<'a>(&'a self, resolved: &'a OnceCell<Unit>) -> Result<&'a Unit> {
        Ok(match self {
            FieldUnit::Memory(unit) => unit,
            FieldUnit::File { source, value } => {
                if resolved.get().is_none() {
                    let decoded = value
                        .decode()
                        .map_err(|e| e.with_prefix(&format!("bindings.{source}")))?;
                    let _ = resolved.set(decoded);
                }
                resolved.get().expect("decoded file unit")
            }
        })
    }
}

impl Bindings<'_> {
    /// Supply units for original columns of one registered memory source.
    /// String keys select names, and `BindingSelector::index` selects a
    /// logical position. These declarations apply only to this input.
    pub fn column_units<K: Into<BindingSelector>, U: IntoUnit>(
        mut self,
        name: impl Into<RawKey>,
        entries: impl IntoIterator<Item = (K, U)>,
    ) -> Result<Self> {
        let name = name.into();
        let input = self
            .inputs
            .iter_mut()
            .find(|input| input.key == name)
            .ok_or_else(|| invalid(format!("unknown memory binding {name:?}")))?;
        input.units = declared_columns(entries)?;
        Ok(self)
    }
}

impl BindingObject<'_> {
    /// Attach already resolved source metadata from a typed adapter.
    pub fn column_units<K: Into<BindingSelector>, U: IntoUnit>(
        self,
        entries: impl IntoIterator<Item = (K, U)>,
    ) -> Result<Self> {
        self.attach_units(&declared_columns(entries)?, |unit| {
            FieldUnit::Memory(unit.clone())
        })
    }

    /// Keep exact key storage until the selected field is used numerically.
    #[doc(hidden)]
    #[must_use]
    pub fn measured_field(self, name: &str, unit: Unit) -> Self {
        Self(Rc::new(Object::Measured {
            input: self,
            selector: BindingSelector::Key(RawKey::from(name)),
            unit: FieldUnit::Memory(unit),
            resolved: OnceCell::new(),
        }))
    }

    pub(in crate::recipe) fn file_units(
        self,
        source: &str,
        entries: &[(BindingSelector, FileUnit)],
    ) -> Result<Self> {
        if entries.is_empty() {
            return Ok(self);
        }
        let source = Rc::<str>::from(source);
        self.attach_units(entries, |unit| FieldUnit::File {
            source: source.clone(),
            value: unit.clone(),
        })
    }

    pub(super) fn attach_units<T>(
        self,
        entries: &[(BindingSelector, T)],
        unit: impl Fn(&T) -> FieldUnit,
    ) -> Result<Self> {
        if entries.is_empty() {
            return Ok(self);
        }
        let mut positions = HashSet::new();
        let mut attach = |input: &mut Self, position, selector: &BindingSelector, declaration| {
            if !positions.insert(position) {
                return Err(invalid(format!(
                    "column_units selects field {selector:?} twice"
                )));
            }
            *input = Self(Rc::new(Object::Measured {
                input: input.clone(),
                selector: selector.clone(),
                unit: unit(declaration),
                resolved: OnceCell::new(),
            }));
            Ok(())
        };
        match self.object()? {
            Object::Table { rows, fields } => {
                let mut result = fields.clone();
                for (selector, declaration) in entries {
                    let index = table_indices(fields, selector)?[0];
                    attach(&mut result[index].value, index, selector, declaration)?;
                }
                Ok(Self::table(*rows, result))
            }
            Object::Members(members) => {
                let mut result = members.clone();
                for (selector, declaration) in entries {
                    let BindingSelector::Key(key) = selector else {
                        return Err(invalid(
                            "named member column_units requires an original key",
                        ));
                    };
                    let index = unique_key(members.iter().map(|(key, _)| Some(key)), key)?;
                    attach(&mut result[index].1, index, selector, declaration)?;
                }
                Ok(Self::members(result))
            }
            Object::Sequence {
                rows,
                vector,
                rectangle,
                rgba8,
            } => Ok(Self(Rc::new(Object::Sequence {
                rows: *rows,
                vector: vector.clone(),
                rectangle: rectangle.clone().attach_units(entries, unit)?,
                rgba8: rgba8.clone(),
            }))),
            _ => Err(invalid("column_units requires a table or named members")),
        }
    }

    pub(in crate::recipe) fn has_declared_unit(&self) -> Result<bool> {
        match self.loaded_object()? {
            Object::Measured { .. } => Ok(true),
            Object::Sequence { vector, .. }
            | Object::TableColumn {
                vector: Some(vector),
                ..
            } => vector.has_declared_unit(),
            Object::Column(super::Column::Numeric(values)) => Ok(values.get_unit().is_some()),
            _ => Ok(false),
        }
    }

    pub(in crate::recipe) fn numeric_values(
        &self,
        name: &str,
        measured: bool,
    ) -> Result<NumericValues> {
        match self.loaded_object()? {
            Object::Measured {
                input,
                unit,
                selector,
                resolved,
            } => {
                let read = || {
                    let unit = unit.resolve(resolved)?;
                    let values = input.numeric_values(name, true)?;
                    if values
                        .get_unit()
                        .is_some_and(|u| u.same_representation(unit))
                    {
                        Ok(values)
                    } else {
                        values.unit(unit)
                    }
                };
                read().map_err(|e| e.with_prefix(&format!("column_units {selector:?}")))
            }
            Object::Sequence { vector, .. }
            | Object::TableColumn {
                vector: Some(vector),
                ..
            } => vector.numeric_values(name, measured),
            _ => self.column()?.numeric_values(name, measured),
        }
    }
}
