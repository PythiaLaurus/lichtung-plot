//! Immutable Rust-native values accepted by plot constructors.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::Error;

/// Original source-row identities attached once to a plot's aligned values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRows(Arc<[usize]>);

impl SourceRows {
    /// Construct unique source-row identities.
    pub fn new(rows: impl IntoIterator<Item = usize>) -> Result<Self, Error> {
        let rows = rows.into_iter().collect::<Vec<_>>();
        let mut seen = HashSet::with_capacity(rows.len());
        if let Some(duplicate) = rows.iter().copied().find(|row| !seen.insert(*row)) {
            return Err(Error::Data(format!(
                "source-row identities must be unique; found duplicate {duplicate}"
            )));
        }
        Ok(Self(rows.into()))
    }

    /// Number of represented rows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no rows are represented.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Borrow the original source identifiers in their supplied order.
    #[must_use]
    pub fn as_slice(&self) -> &[usize] {
        &self.0
    }

    /// Read one source identifier by its logical slot.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<usize> {
        self.0.get(index).copied()
    }

    /// Iterate the actual source identifiers, without substituting row positions.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.0.iter().copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Validity {
    All,
    Bitmap(Arc<[u64]>),
}

impl Validity {
    fn from_flags(flags: &[bool]) -> Self {
        if flags.iter().all(|valid| *valid) {
            return Self::All;
        }
        let mut words = vec![0_u64; flags.len().div_ceil(64)];
        for (index, valid) in flags.iter().copied().enumerate() {
            if valid {
                words[index / 64] |= 1_u64 << (index % 64);
            }
        }
        Self::Bitmap(words.into())
    }

    fn is_valid(&self, index: usize) -> bool {
        match self {
            Self::All => true,
            Self::Bitmap(words) => words
                .get(index / 64)
                .is_some_and(|word| word & (1_u64 << (index % 64)) != 0),
        }
    }
}

/// Named nullable numeric values stored as immutable native `f64` data.
#[derive(Debug, Clone)]
pub struct NumericValues {
    name: Arc<str>,
    values: Arc<[f64]>,
    validity: Validity,
}

impl NumericValues {
    /// Construct complete numeric values.
    #[must_use]
    pub fn new(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            values: values.into(),
            validity: Validity::All,
        }
    }

    /// Construct nullable numeric values without conflating nulls with `NaN`.
    #[must_use]
    pub fn nullable(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<f64>>,
    ) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        let validity =
            Validity::from_flags(&values.iter().map(Option::is_some).collect::<Vec<_>>());
        let values = values
            .into_iter()
            .map(|value| value.unwrap_or(0.0))
            .collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            values: values.into(),
            validity,
        }
    }

    /// Semantic value name used for inferred labels and diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Retain a bound numeric field's scientific name without copying its slots.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_name(mut self, name: &str) -> Self {
        if self.name() != name {
            self.name = Arc::from(name);
        }
        self
    }

    /// Number of values, including nulls.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether no values are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Read one original numeric slot; outer None is out of bounds, and inner
    /// None is missing. Present NaN, infinity and signed zero are retained.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<Option<f64>> {
        self.values
            .get(row)
            .map(|value| self.validity.is_valid(row).then_some(*value))
    }

    /// Iterate the original slots, including missing entries.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<f64>> + '_ {
        (0..self.len()).map(|row| self.get(row).expect("in-bounds source slot"))
    }

    /// Query the actual validity bit independently of numerical finiteness.
    #[must_use]
    pub fn is_valid(&self, row: usize) -> Option<bool> {
        (row < self.len()).then(|| self.validity.is_valid(row))
    }
}

impl PartialEq for NumericValues {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.len() == other.len()
            && self
                .iter()
                .map(|value| value.map(f64::to_bits))
                .eq(other.iter().map(|value| value.map(f64::to_bits)))
    }
}

impl Eq for NumericValues {}

/// Named nullable categorical values stored with stable dictionary encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryValues {
    name: Arc<str>,
    levels: Arc<[String]>,
    codes: Arc<[u32]>,
    validity: Validity,
    original_keys: Option<Arc<crate::data::KeyValues>>,
    field_key: Option<(crate::data::RawKey, Arc<str>)>,
}

impl CategoryValues {
    /// Construct complete categorical values in first-observed level order.
    pub fn new<S>(
        name: impl Into<String>,
        values: impl IntoIterator<Item = S>,
    ) -> Result<Self, Error>
    where
        S: Into<String>,
    {
        Self::from_optional(
            name.into(),
            values.into_iter().map(|value| Some(value.into())),
        )
    }

    /// Construct nullable categorical values in first-observed level order.
    pub fn nullable<S>(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<S>>,
    ) -> Result<Self, Error>
    where
        S: Into<String>,
    {
        Self::from_optional(
            name.into(),
            values.into_iter().map(|value| value.map(Into::into)),
        )
    }

    fn from_optional(
        name: String,
        values: impl IntoIterator<Item = Option<String>>,
    ) -> Result<Self, Error> {
        let values = values.into_iter().collect::<Vec<_>>();
        let mut levels = Vec::new();
        let mut indices = HashMap::new();
        let mut codes = Vec::with_capacity(values.len());
        let mut valid = Vec::with_capacity(values.len());
        for value in values {
            let Some(value) = value else {
                valid.push(false);
                codes.push(0);
                continue;
            };
            valid.push(true);
            let code = if let Some(code) = indices.get(&value).copied() {
                code
            } else {
                let code = u32::try_from(levels.len()).map_err(|_| {
                    Error::Data(format!(
                        "categorical values {name:?} exceed the supported distinct-level count"
                    ))
                })?;
                indices.insert(value.clone(), code);
                levels.push(value);
                code
            };
            codes.push(code);
        }
        Ok(Self {
            name: Arc::from(name),
            levels: levels.into(),
            codes: codes.into(),
            validity: Validity::from_flags(&valid),
            original_keys: None,
            field_key: None,
        })
    }

    /// Semantic value name used for inferred labels and diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Number of values, including nulls.
    #[must_use]
    pub fn len(&self) -> usize {
        self.codes.len()
    }

    /// Whether no values are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }

    /// Read one original categorical slot, distinguishing missing values from
    /// an out-of-bounds slot and from a present empty string.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<Option<&str>> {
        self.codes.get(row).map(|code| {
            if !self.validity.is_valid(row) {
                return None;
            }
            usize::try_from(*code)
                .ok()
                .and_then(|index| self.levels.get(index))
                .map(String::as_str)
        })
    }

    /// Iterate the original categorical slots, not internal dictionary codes.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<&str>> + '_ {
        (0..self.len()).map(|row| self.get(row).expect("in-bounds source slot"))
    }

    /// Query the original validity bit.
    #[must_use]
    pub fn is_valid(&self, row: usize) -> Option<bool> {
        (row < self.len()).then(|| self.validity.is_valid(row))
    }

    /// Distinct present categories in first-observed order.
    #[must_use]
    pub fn levels(&self) -> &[String] {
        &self.levels
    }

    /// Retain the complete non-string source identities for a generated
    /// categorical binding. The string projection remains the renderer's
    /// matching identity, not the raw value returned to a caller.
    #[doc(hidden)]
    pub fn with_key_values(mut self, keys: crate::data::KeyValues) -> Result<Self, Error> {
        if self.len() != keys.len()
            || (0..self.len()).any(|index| self.is_valid(index) != keys.is_valid(index))
        {
            return Err(Error::Data(
                "raw keys must align with their category projection".into(),
            ));
        }
        self.original_keys = Some(Arc::new(keys));
        Ok(self)
    }

    /// Retain the original field key and its author-visible name when the
    /// adapter uses an internal matching identity.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_key(mut self, key: crate::data::RawKey, name: impl Into<String>) -> Self {
        self.field_key = Some((key, Arc::from(name.into())));
        self
    }

    pub(crate) fn original_field(&self) -> crate::data::RawKey {
        self.field_key.as_ref().map_or_else(
            || crate::data::RawKey::from(self.name()),
            |(key, _)| key.clone(),
        )
    }

    /// Assign the semantic field name while retaining its actual key values.
    #[doc(hidden)]
    #[must_use]
    pub fn with_field_name(mut self, name: &str) -> Self {
        if self.name() != name {
            self.name = Arc::from(name);
            self.field_key = None;
        }
        self
    }

    /// Read the actual original category binding. Generated non-string fields
    /// expose their original keys rather than private category projections.
    #[must_use]
    pub fn key_values(&self) -> crate::data::KeyValues {
        if let Some(keys) = &self.original_keys {
            return keys.as_ref().clone();
        }
        let mut values = self.clone();
        if let Some((_, name)) = &values.field_key {
            values.name = Arc::clone(name);
        }
        crate::data::KeyValues::Strings(values)
    }

    pub(crate) fn raw_field(&self) -> crate::data::category::RawField {
        crate::data::category::RawField::from_shared(Arc::clone(&self.name))
    }
}

/// Named nullable Boolean values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BooleanValues {
    name: Arc<str>,
    values: Arc<[bool]>,
    validity: Validity,
}

impl BooleanValues {
    /// Construct complete Boolean values.
    #[must_use]
    pub fn new(name: impl Into<String>, values: impl IntoIterator<Item = bool>) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            values: values.into(),
            validity: Validity::All,
        }
    }

    /// Construct nullable Boolean values.
    #[must_use]
    pub fn nullable(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<bool>>,
    ) -> Self {
        let values = values.into_iter().collect::<Vec<_>>();
        let validity =
            Validity::from_flags(&values.iter().map(Option::is_some).collect::<Vec<_>>());
        let values = values
            .into_iter()
            .map(|value| value.unwrap_or(false))
            .collect::<Vec<_>>();
        Self {
            name: Arc::from(name.into()),
            values: values.into(),
            validity,
        }
    }

    /// Semantic value name used for diagnostics.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Number of values, including nulls.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether no values are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Read one original Boolean slot; missing is distinct from false.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<Option<bool>> {
        self.values
            .get(row)
            .map(|value| self.validity.is_valid(row).then_some(*value))
    }

    /// Iterate the original Boolean slots.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<bool>> + '_ {
        (0..self.len()).map(|row| self.get(row).expect("in-bounds source slot"))
    }

    /// Query the original validity bit.
    #[must_use]
    pub fn is_valid(&self, row: usize) -> Option<bool> {
        (row < self.len()).then(|| self.validity.is_valid(row))
    }
}
