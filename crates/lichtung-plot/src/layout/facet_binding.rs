//! Actual independently supplied facet member variables.

use crate::data::KeyValues;

/// The original per-result facet variables, preserving their separate fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FacetBinding {
    /// One actual facet field.
    Wrap(KeyValues),
    /// Two actual crossed facet fields.
    Grid {
        /// Original row field.
        row: KeyValues,
        /// Original column field.
        column: KeyValues,
    },
}

impl FacetBinding {
    /// Original single-dimensional field, if supplied.
    pub fn get_wrap(&self) -> Option<&KeyValues> {
        match self {
            Self::Wrap(values) => Some(values),
            Self::Grid { .. } => None,
        }
    }

    /// Original crossed fields, if supplied.
    pub fn get_grid(&self) -> Option<(&KeyValues, &KeyValues)> {
        match self {
            Self::Grid { row, column } => Some((row, column)),
            Self::Wrap(_) => None,
        }
    }
}

impl From<crate::CategoryValues> for KeyValues {
    fn from(values: crate::CategoryValues) -> Self {
        values.key_values()
    }
}

impl From<crate::data::RawKeyValues> for KeyValues {
    fn from(values: crate::data::RawKeyValues) -> Self {
        Self::Raw(values)
    }
}

impl<T: Into<KeyValues>> From<T> for FacetBinding {
    fn from(values: T) -> Self {
        Self::Wrap(values.into())
    }
}

impl<R: Into<KeyValues>, C: Into<KeyValues>> From<(R, C)> for FacetBinding {
    fn from((row, column): (R, C)) -> Self {
        Self::Grid {
            row: row.into(),
            column: column.into(),
        }
    }
}
