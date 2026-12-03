//! Original ordered matrix variables.

use std::sync::Arc;

use super::RawKey;
use crate::{Error, NumericValues, Result};

/// One actual variable and its original scientific identity.
#[derive(Debug, Clone)]
pub struct NamedNumericValues {
    /// Complete original variable key.
    pub key: RawKey,
    /// Original numeric column.
    pub values: NumericValues,
}

/// The actual ordered variable declarations of a matrix.
#[derive(Debug, Clone)]
pub struct VariableValues(Arc<[NamedNumericValues]>);

impl VariableValues {
    pub(crate) fn from_columns(values: Vec<NumericValues>) -> Self {
        Self(
            values
                .into_iter()
                .map(|values| {
                    let key = values
                        .field_key()
                        .cloned()
                        .unwrap_or_else(|| RawKey::from(values.name()));
                    NamedNumericValues { key, values }
                })
                .collect(),
        )
    }

    /// The actual ordered variables.
    pub fn variables(&self) -> &[NamedNumericValues] {
        &self.0
    }

    /// Read a variable by original key, rejecting duplicate declarations.
    pub fn get(&self, key: &RawKey) -> Result<&NumericValues> {
        let mut matches = self.0.iter().filter(|variable| &variable.key == key);
        let value = matches
            .next()
            .ok_or_else(|| Error::Data(format!("no matrix variable {key:?}")))?;
        if matches.next().is_some() {
            return Err(Error::Data(format!("ambiguous matrix variable {key:?}")));
        }
        Ok(&value.values)
    }

    /// Read a variable by its actual declaration position.
    pub fn get_at(&self, index: usize) -> Option<&NamedNumericValues> {
        self.0.get(index)
    }

    /// Number of variables, independent of observation count.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the declared variable collection is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn columns(&self) -> impl ExactSizeIterator<Item = &NumericValues> {
        self.0.iter().map(|variable| &variable.values)
    }
}
