//! Levels-only panel addresses. The receiving facet declaration owns the fields.

use std::sync::Arc;

use crate::{
    data::{
        source::{collect_source, copy_source_string, source_arc},
        ExactInteger, RawKey,
    },
    Error, Result,
};

/// The identity carried by one side of a facet address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FacetKeyKind {
    /// One complete original key, including a tuple-valued key.
    Raw,
    /// A subtotal or total over this field.
    Total,
    /// A sequence of two or more field levels.
    Nested,
}

/// One side of a facet cell, independent of display labels and panel order.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FacetKey(Level);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Level {
    Raw(RawKey),
    Total,
    // Keep the checked buffer in place and share it across address snapshots.
    Nested(Arc<Vec<FacetKey>>),
}

/// Constructors for aggregate facet levels.
pub struct FacetMargin;

impl FacetMargin {
    /// Select the total for a field. This is distinct from every literal key.
    #[must_use]
    pub const fn total() -> FacetKey {
        FacetKey(Level::Total)
    }
}

impl FacetKey {
    /// Keep a complete original key as a single field level.
    #[must_use]
    pub fn raw(key: impl Into<RawKey>) -> Self {
        Self(Level::Raw(key.into()))
    }

    /// Select ordered fields on one side. Each field must be raw or a total.
    pub fn nested(levels: impl IntoIterator<Item = Self>) -> Result<Self> {
        Self::try_nested(levels.into_iter().map(Ok))
    }

    pub(super) fn try_nested(levels: impl Iterator<Item = Result<Self>>) -> Result<Self> {
        let levels = collect_source(levels.enumerate().map(|(index, level)| {
            let level = level?;
            if level.get_nested().is_some() {
                return Err(Error::Data("nesting cannot recurse".into()));
            }
            if index.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            Ok(level)
        }))
        .map_err(|error| error.with_prefix("nested facet key"))?;
        if levels.len() < 2 {
            return Err(Error::Data(
                "nested facet key requires at least two raw or total levels".into(),
            ));
        }
        Ok(Self(Level::Nested(source_arc(levels)?)))
    }

    /// Actual kind of this side.
    pub const fn kind(&self) -> FacetKeyKind {
        match self.0 {
            Level::Raw(_) => FacetKeyKind::Raw,
            Level::Total => FacetKeyKind::Total,
            Level::Nested(_) => FacetKeyKind::Nested,
        }
    }

    /// Whether this field denotes a total.
    pub const fn is_total(&self) -> bool {
        matches!(self.0, Level::Total)
    }

    /// Complete original key of a raw level.
    pub const fn get_raw(&self) -> Option<&RawKey> {
        match &self.0 {
            Level::Raw(key) => Some(key),
            _ => None,
        }
    }

    /// Ordered field levels of a multi-field side.
    pub fn get_nested(&self) -> Option<&[Self]> {
        match &self.0 {
            Level::Nested(levels) => Some(levels),
            _ => None,
        }
    }

    fn try_copy(&self) -> Result<Self> {
        crate::operation::check()?;
        match &self.0 {
            Level::Raw(RawKey::String(level)) => copy_source_string(level).map(Self::raw),
            _ => Ok(self.clone()),
        }
    }
}

impl<T: Into<RawKey>> From<T> for FacetKey {
    fn from(key: T) -> Self {
        Self::raw(key)
    }
}

/// An exact panel address: one side, or a crossed row and column.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FacetCell {
    first: FacetKey,
    column: Option<FacetKey>,
}

impl FacetCell {
    /// Select one side, including a tuple-valued raw key.
    #[must_use]
    pub fn single(level: impl Into<FacetKey>) -> Self {
        Self {
            first: level.into(),
            column: None,
        }
    }

    /// Select the ordered sides of one crossed cell.
    #[must_use]
    pub fn grid(row: impl Into<FacetKey>, column: impl Into<FacetKey>) -> Self {
        Self {
            first: row.into(),
            column: Some(column.into()),
        }
    }

    /// The single side of a row, column or wrapped facet.
    pub fn single_level(&self) -> Option<&FacetKey> {
        self.column.is_none().then_some(&self.first)
    }

    /// The row and column of a crossed facet, in that order.
    pub fn grid_levels(&self) -> Option<(&FacetKey, &FacetKey)> {
        Some((&self.first, self.column.as_ref()?))
    }

    pub(crate) fn try_copy(&self) -> Result<Self> {
        Ok(Self {
            first: self.first.try_copy()?,
            column: self.column.as_ref().map(FacetKey::try_copy).transpose()?,
        })
    }

    pub(crate) const fn dimensions(&self) -> usize {
        if self.column.is_some() {
            2
        } else {
            1
        }
    }

    pub(crate) fn raw_keys(&self) -> impl Iterator<Item = &RawKey> {
        std::iter::once(&self.first)
            .chain(&self.column)
            .flat_map(|level| level.get_nested().unwrap_or(std::slice::from_ref(level)))
            .filter_map(FacetKey::get_raw)
    }

    // Current row/column/wrap declarations bind exactly one field per side.
    pub(crate) fn require_raw_levels(&self, context: &str) -> Result<()> {
        if self.first.get_raw().is_none()
            || self
                .column
                .as_ref()
                .is_some_and(|key| key.get_raw().is_none())
        {
            return Err(Error::Data(format!("{context}: this facet layout requires one raw key per side; Nested and Total are unsupported").into()));
        }
        Ok(())
    }

    pub(crate) fn raw_single(&self) -> Option<&RawKey> {
        self.single_level()?.get_raw()
    }

    pub(crate) fn raw_grid(&self) -> Option<(&RawKey, &RawKey)> {
        let (row, column) = self.grid_levels()?;
        Some((row.get_raw()?, column.get_raw()?))
    }

    // Only for renderer-prepared occurrences, never for authored identity.
    pub(crate) fn prepared_single(&self) -> Option<&str> {
        let RawKey::String(level) = self.raw_single()? else {
            return None;
        };
        Some(level)
    }

    pub(crate) fn prepared_grid(&self) -> Option<(&str, &str)> {
        let (RawKey::String(row), RawKey::String(column)) = self.raw_grid()? else {
            return None;
        };
        Some((row, column))
    }
}

macro_rules! single_cells {
    ($($ty:ty),+) => {$(
        impl From<$ty> for FacetCell {
            fn from(level: $ty) -> Self { Self::single(level) }
        }
    )+};
}
single_cells!(
    FacetKey,
    RawKey,
    String,
    &String,
    &str,
    ExactInteger,
    bool,
    f64,
    i8,
    i16,
    i32,
    i64,
    i128,
    isize,
    u8,
    u16,
    u32,
    u64,
    u128,
    usize
);

impl<R: Into<FacetKey>, C: Into<FacetKey>> From<(R, C)> for FacetCell {
    fn from((row, column): (R, C)) -> Self {
        Self::grid(row, column)
    }
}

/// The authored keys and their inverse permutation. Row partitions supply
/// dictionary levels; independent panels supply a level per acquisition.
#[derive(Clone, Debug)]
pub(crate) struct FacetOrder {
    pub(crate) keys: Vec<FacetKey>,
    pub(crate) ranks: Vec<usize>,
}

impl FacetOrder {
    pub(crate) fn resolve<'a>(
        name: &str,
        levels: impl Iterator<Item = &'a FacetKey> + Clone,
        keys: impl Iterator<Item = Result<FacetKey>>,
    ) -> Result<Self> {
        let mut ranks = std::collections::HashMap::new();
        crate::operation::check()?;
        ranks
            .try_reserve(levels.size_hint().0)
            .map_err(|error| Error::Render(format!("{name}: {error}").into()))?;
        for key in levels.clone() {
            crate::operation::check()?;
            ranks.insert(key, None);
        }
        let keys = collect_source(keys.enumerate().map(|(rank, key)| {
            let key = key?;
            let entry = ranks.get_mut(&key).ok_or_else(|| {
                use crate::errors::{Diagnostic, DiagnosticKind};
                Error::Data(Diagnostic::new(
                    DiagnosticKind::UnknownKey {
                        key: key.get_raw().cloned(),
                    },
                    format!("unknown facet key {key:?}"),
                ))
            })?;
            if entry.replace(rank).is_some() {
                return Err(Error::Data(format!("duplicate facet key {key:?}").into()));
            }
            Ok(key)
        }))
        .map_err(|e| e.with_prefix(name))?;
        let ranks = collect_source(levels.map(|key| {
            ranks[key]
                .ok_or_else(|| Error::Data(format!("{name}: missing facet key {key:?}").into()))
        }))?;
        Ok(Self { keys, ranks })
    }
}
