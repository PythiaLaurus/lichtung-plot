//! Selected or direct-local columns with a complete, borrowed naming namespace.

use std::collections::HashSet;

use polars_core::prelude::{Column, DataFrame};

use crate::error::{binding, length, BindingResult};
use crate::input::{self, sealed, SeriesBinding};
use crate::{
    binding::{BooleanInput, ColumnsInput, NumericSeriesInput, SourceRowsInput},
    data::SourceRows,
    AdapterError, BooleanValues,
};

#[derive(Clone, Copy)]
enum ProjectionMode {
    Selected { rows: usize },
    Direct,
}

/// A short-lived column collection with a complete borrowed naming namespace.
///
/// `source_names` must contain the complete ordered raw names of the source
/// context, including unbound fields whose dtypes or values have not been imported.
/// [`Self::new`] retains selected raw identities; [`Self::from_direct`] retains
/// direct-local identities. Only bound `columns` are read by the role extractors.
/// The descriptor neither stores a schema nor installs a DataFrame lookup context.
/// Even one column remains a collection, not a scalar variable.
pub struct ColumnProjection<'columns> {
    mode: ProjectionMode,
    source_names: &'columns [&'columns str],
    columns: &'columns [Column],
    origin: Option<&'columns crate::data::DataSourceInfo>,
    units: std::collections::HashMap<String, crate::units::Unit>,
}

impl<'columns> ColumnProjection<'columns> {
    /// Declare units by exact field name. Each key must identify one projected column.
    /// Reordering the selection preserves the association. This reads no observations.
    pub fn with_units<S: Into<String>, U: crate::units::IntoUnit>(
        mut self,
        units: impl IntoIterator<Item = (S, U)>,
    ) -> BindingResult<Self> {
        for (key, unit) in units {
            let key = key.into();
            if self
                .columns
                .iter()
                .filter(|column| column.name().as_str() == key)
                .count()
                != 1
            {
                return Err(binding(
                    "column units",
                    format!("expected one projected column for {key:?}"),
                ));
            }
            let unit = unit
                .into_unit()
                .map_err(|error| binding("column units", format!("{key:?}: {error}")))?;
            if self.units.contains_key(&key) {
                return Err(binding(
                    "column units",
                    format!("duplicate declaration for {key:?}"),
                ));
            }
            self.units.insert(key, unit);
        }
        Ok(self)
    }

    /// Check selection structure without reading observations or admitting dtypes.
    ///
    /// Names in each namespace/selection must be unique, selected names must
    /// belong to the complete namespace, and column lengths must match
    /// `source_rows`. Empty raw names are legal and are not renamed.
    pub fn new(
        source_rows: usize,
        source_names: &'columns [&'columns str],
        columns: &'columns [Column],
    ) -> std::result::Result<Self, AdapterError> {
        if columns.is_empty() {
            return Err(binding("column projection", "select at least one variable"));
        }
        let mut namespace = HashSet::new();
        namespace
            .try_reserve(source_names.len())
            .map_err(|source| AdapterError::Allocation {
                name: "column projection".into(),
                channel: "source names",
                source,
            })?;
        for &name in source_names {
            if !namespace.insert(name) {
                return Err(binding(
                    "column projection",
                    format!("duplicate source field {name:?}"),
                ));
            }
        }
        let mut selected = HashSet::new();
        selected
            .try_reserve(columns.len())
            .map_err(|source| AdapterError::Allocation {
                name: "column projection".into(),
                channel: "selection identities",
                source,
            })?;
        for column in columns {
            let name = column.name().as_str();
            if !selected.insert(name) {
                return Err(binding(
                    "column projection",
                    format!("duplicate selected field {name:?}"),
                ));
            }
            if !namespace.contains(name) {
                return Err(binding(
                    "column projection",
                    format!("selected field {name:?} is absent from the source namespace"),
                ));
            }
            length("column projection", name, source_rows, column.len())?;
        }
        Ok(Self {
            mode: ProjectionMode::Selected { rows: source_rows },
            source_names,
            columns,
            origin: None,
            units: std::collections::HashMap::new(),
        })
    }

    /// Carry a complete naming namespace alongside direct-local columns.
    ///
    /// Only nonempty columns and unique namespace names are checked here. Empty
    /// namespaces, zero rows and duplicate/empty column names remain legal.
    /// Membership is not required; lengths, dtypes and cell shapes are checked
    /// by existing consumers. Named selections, including independent DataFrame
    /// collections, should use [`Self::new`] instead.
    pub fn from_direct(
        source_names: &'columns [&'columns str],
        columns: &'columns [Column],
    ) -> std::result::Result<Self, AdapterError> {
        if columns.is_empty() {
            return Err(binding("column projection", "select at least one variable"));
        }
        let mut namespace = HashSet::new();
        namespace
            .try_reserve(source_names.len())
            .map_err(|source| AdapterError::Allocation {
                name: "column projection".into(),
                channel: "source names",
                source,
            })?;
        for &name in source_names {
            if !namespace.insert(name) {
                return Err(binding(
                    "column projection",
                    format!("duplicate source field {name:?}"),
                ));
            }
        }
        Ok(Self {
            mode: ProjectionMode::Direct,
            source_names,
            columns,
            origin: None,
            units: std::collections::HashMap::new(),
        })
    }

    /// Preserve a real host source's captured selection rather than this
    /// temporary renderer naming namespace.
    #[doc(hidden)]
    pub fn with_origin(
        mut self,
        origin: &'columns crate::data::DataSourceInfo,
    ) -> Result<Self, AdapterError> {
        let shape = [self.columns[0].len(), self.columns.len()];
        if origin.selected_shape() != shape
            || self.columns.iter().any(|column| column.len() != shape[0])
            || origin
                .selected_indices()
                .is_some_and(|indices| indices.len() != shape[1])
        {
            return Err(binding(
                "column projection",
                "captured source selection does not match the projection",
            ));
        }
        self.origin = Some(origin);
        Ok(self)
    }

    /// Discover primitive numeric fields in source order using the same native
    /// predicate as the existing discovery constructors, without reading values.
    ///
    /// This does not import unrelated fields or check an external bridge's dtype
    /// fidelity. Explicit selections do not use this discovery filter.
    #[must_use]
    pub fn numeric_names(source: &DataFrame) -> Vec<&str> {
        crate::frontend::numeric_names(source)
    }
}

impl sealed::Sealed for &ColumnProjection<'_> {
    fn projected_units(&self) -> crate::unit_input::ColumnUnits {
        if self.units.is_empty() {
            return Vec::new();
        }
        self.columns
            .iter()
            .map(|column| self.units.get(column.name().as_str()).cloned())
            .collect()
    }

    fn direct_fields(&self) -> Option<Vec<crate::data::RawKey>> {
        Some(
            self.columns
                .iter()
                .map(|column| crate::data::RawKey::from(column.name().as_str()))
                .collect(),
        )
    }

    fn projected_origin(&self) -> Option<crate::data::DataSourceInfo> {
        use crate::data::{BindingSelector, DataSourceInfo, DataSourceRef, RawKey};
        if let Some(origin) = self.origin {
            return Some(origin.clone());
        }
        let ProjectionMode::Selected { rows } = self.mode else {
            return None;
        };
        let keys = self
            .columns
            .iter()
            .map(|column| RawKey::from(column.name().as_str()))
            .collect::<Vec<_>>();
        let indices = self
            .columns
            .iter()
            .map(|column| {
                self.source_names
                    .iter()
                    .position(|name| *name == column.name().as_str())
                    .expect("validated projection")
            })
            .collect::<Vec<_>>();
        Some(DataSourceInfo::selected(
            DataSourceRef::capture(),
            BindingSelector::Keys(keys.clone()),
            Some(keys),
            indices,
            vec![rows, self.source_names.len()],
            vec![rows, self.columns.len()],
        ))
    }

    fn source_names_snapshot(&self) -> Option<Vec<String>> {
        Some(
            self.source_names
                .iter()
                .map(|name| (*name).into())
                .collect(),
        )
    }

    fn cell_shape(&self, _: Option<&DataFrame>) -> BindingResult<Option<(usize, usize)>> {
        match self.mode {
            ProjectionMode::Selected { rows } => Ok(Some((rows, self.columns.len()))),
            ProjectionMode::Direct => input::columns_shape(self.columns),
        }
    }
}

impl ColumnsInput for &ColumnProjection<'_> {
    fn local_identities(&self) -> bool {
        matches!(self.mode, ProjectionMode::Direct)
    }

    fn bind_columns(self, _: Option<&DataFrame>) -> BindingResult<Vec<Column>> {
        let mut columns = crate::snapshot::allocate(self.columns.len(), "selected columns")?;
        columns.extend_from_slice(self.columns);
        Ok(columns)
    }
}

impl NumericSeriesInput for &ColumnProjection<'_> {
    fn bind_series(
        self,
        _: Option<&DataFrame>,
        role: &'static str,
    ) -> BindingResult<SeriesBinding> {
        input::multiple(self.columns, self.local_identities(), role)
    }
}

impl BooleanInput for &ColumnProjection<'_> {
    fn bind_boolean(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<BooleanValues> {
        input::boolean_cells(self.columns)
    }

    fn bind_boolean_repeated(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<BooleanValues> {
        self.bind_boolean(source, role)
    }
}

impl SourceRowsInput for &ColumnProjection<'_> {
    fn bind_source_rows(self, _: Option<&DataFrame>, _: &'static str) -> BindingResult<SourceRows> {
        input::source_cells(self.columns)
    }

    fn bind_source_rows_repeated(
        self,
        source: Option<&DataFrame>,
        role: &'static str,
        _: usize,
    ) -> BindingResult<SourceRows> {
        self.bind_source_rows(source, role)
    }
}

#[cfg(test)]
mod tests;
