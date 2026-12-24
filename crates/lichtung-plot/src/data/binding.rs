//! Native records of actual source captures and original selections.

use std::{
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};

use super::{AxisValues, ExactInteger, RawKey, TextValues};
use crate::{BooleanValues, CategoryValues, Error, NumericValues, Result};

/// An opaque logical source and a particular capture batch.
///
/// No foreign object or mutable data is retained. Cloning preserves both
/// identities; recapturing the same source preserves only its logical identity.
#[derive(Clone)]
pub struct DataSourceRef {
    logical: Arc<()>,
    capture: Arc<()>,
}

impl DataSourceRef {
    /// Allocate a source at the actual binding boundary.
    #[doc(hidden)]
    pub fn capture() -> Self {
        Self {
            logical: Arc::new(()),
            capture: Arc::new(()),
        }
    }

    /// Capture this same logical source in a subsequent binding operation.
    #[doc(hidden)]
    #[must_use]
    pub fn recapture(&self) -> Self {
        Self {
            logical: Arc::clone(&self.logical),
            capture: Arc::new(()),
        }
    }

    /// Whether two actual capture batches belong to the same logical source.
    pub fn same_source(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.logical, &other.logical)
    }
}

impl PartialEq for DataSourceRef {
    fn eq(&self, other: &Self) -> bool {
        self.same_source(other) && Arc::ptr_eq(&self.capture, &other.capture)
    }
}

impl Eq for DataSourceRef {}

impl Hash for DataSourceRef {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.logical).hash(state);
        Arc::as_ptr(&self.capture).hash(state);
    }
}

impl fmt::Debug for DataSourceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataSourceRef").finish_non_exhaustive()
    }
}

/// The original kind of an actual field or collection selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BindingSelectorKind {
    /// Single key.
    Key,
    /// Ordered key collection.
    Keys,
    /// Signed logical index.
    Index,
    /// Ordered signed positions.
    Indices,
    /// Positional slice.
    Slice,
    /// All fields.
    All,
    /// Numeric discovery rule.
    NumericOnly,
    /// Whole object.
    Whole,
}

/// Original signed endpoints, with omission distinct from a bound.
/// The exact step also supports foreign integers larger than machine indices.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BindingSlice {
    start: Option<isize>,
    stop: Option<isize>,
    step: ExactInteger,
}

impl BindingSlice {
    /// Capture the authored slice without normalizing its bounds or step.
    pub fn new(start: Option<isize>, end: Option<isize>, stride: ExactInteger) -> Result<Self> {
        if stride == ExactInteger::from(0) {
            return Err(Error::Data("binding slice step must not be zero".into()));
        }
        Ok(Self {
            start,
            stop: end,
            step: stride,
        })
    }

    /// Original start.
    pub const fn start(&self) -> Option<isize> {
        self.start
    }

    /// Original stop.
    pub const fn stop(&self) -> Option<isize> {
        self.stop
    }

    /// Exact signed step.
    pub const fn step(&self) -> &ExactInteger {
        &self.step
    }
}

/// A captured selection, distinct from its resolved field positions and keys.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BindingSelector {
    /// One complete original field key.
    Key(RawKey),
    /// Ordered complete field keys.
    Keys(Vec<RawKey>),
    /// One original signed index.
    Index(isize),
    /// Ordered original signed indices.
    Indices(Vec<isize>),
    /// Original slice.
    Slice(BindingSlice),
    /// Dynamic all-fields selection.
    All,
    /// Dynamic numerical-field discovery.
    NumericOnly,
    /// Entire object.
    Whole,
}

impl BindingSelector {
    /// Select one complete original key.
    pub fn key(value: impl Into<RawKey>) -> Self {
        Self::Key(value.into())
    }
    /// Select one signed position on the actual logical column axis.
    pub const fn index(value: isize) -> Self {
        Self::Index(value)
    }
    /// Select an ordered collection of original keys.
    pub fn keys(values: impl IntoIterator<Item = impl Into<RawKey>>) -> Self {
        Self::Keys(values.into_iter().map(Into::into).collect())
    }
    /// Select ordered signed logical positions.
    pub fn indices(values: impl IntoIterator<Item = isize>) -> Self {
        Self::Indices(values.into_iter().collect())
    }

    /// Discriminant of the actual selector.
    pub const fn kind(&self) -> BindingSelectorKind {
        match self {
            Self::Key(_) => BindingSelectorKind::Key,
            Self::Keys(_) => BindingSelectorKind::Keys,
            Self::Index(_) => BindingSelectorKind::Index,
            Self::Indices(_) => BindingSelectorKind::Indices,
            Self::Slice(_) => BindingSelectorKind::Slice,
            Self::All => BindingSelectorKind::All,
            Self::NumericOnly => BindingSelectorKind::NumericOnly,
            Self::Whole => BindingSelectorKind::Whole,
        }
    }

    /// Authored key, if selected by key.
    pub const fn get_key(&self) -> Option<&RawKey> {
        if let Self::Key(key) = self {
            Some(key)
        } else {
            None
        }
    }

    /// Authored ordered key collection.
    pub fn get_keys(&self) -> Option<&[RawKey]> {
        if let Self::Keys(keys) = self {
            Some(keys)
        } else {
            None
        }
    }

    /// Original signed index.
    pub const fn get_index(&self) -> Option<isize> {
        if let Self::Index(index) = self {
            Some(*index)
        } else {
            None
        }
    }

    /// Original ordered signed indices.
    pub fn get_indices(&self) -> Option<&[isize]> {
        if let Self::Indices(indices) = self {
            Some(indices)
        } else {
            None
        }
    }

    /// Original slice rule.
    pub const fn get_slice(&self) -> Option<&BindingSlice> {
        if let Self::Slice(slice) = self {
            Some(slice)
        } else {
            None
        }
    }
}

/// An explicit origin rule used to construct aligned input members.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BindingGeneration {
    /// Zero-based row position supplies the actual coordinate.
    RowPosition,
    /// Original selected columns supply categorical identities.
    ColumnNames,
    /// Logical grid positions supply coordinates.
    GridPosition,
    /// An ordered rectangular selection is expanded in row-major order.
    WideExpansion,
}

/// A real source capture, including the original selector and actual selected fields.
///
/// This metadata is immutable and has no connection to a foreign source's
/// subsequent values, names, dimensions or lifetime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSourceInfo(Arc<SourceInfo>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceInfo {
    reference: DataSourceRef,
    binding_name: Option<String>,
    generation: Option<BindingGeneration>,
    relation_shape: Option<Vec<usize>>,
    grid_axis: Option<usize>,
    generated_columns: Option<GeneratedColumns>,
    column_key_source: Option<ColumnKeySource>,
    selector: Option<BindingSelector>,
    selected_keys: Option<Vec<RawKey>>,
    selected_names: Option<Vec<String>>,
    selected_indices: Option<Vec<usize>>,
    source_shape: Vec<usize>,
    selected_shape: Vec<usize>,
}

/// Actual generated-column field and its native projection, for the adapter bridges.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedColumns {
    /// The actual generated field identity.
    pub field: String,
    /// Whether source identities are local column positions.
    pub local_positions: bool,
    /// Whether source display text is verbatim.
    pub verbatim_labels: bool,
    /// Current renderer identities in selected-column order.
    pub tokens: Vec<String>,
    /// Actual complete original identities in selected-column order.
    pub keys: Vec<RawKey>,
}

/// Namespace of a supplied integer selector for a generated column dimension.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnKeyLookup {
    /// Resolve positions in the actual primary collection.
    Selected,
    /// An explicitly supplied logical column-identity namespace.
    Named(Arc<[(usize, RawKey)]>),
}

impl ColumnKeyLookup {
    pub(crate) fn resolve(&self, primary: &DataSourceInfo, index: usize) -> Result<RawKey> {
        let policy = primary.column_generation().ok_or_else(|| {
            Error::Data("column selectors require a generated column dimension".into())
        })?;
        if let Self::Named(names) = self {
            return names
                .iter()
                .find(|(position, _)| *position == index)
                .map(|(_, key)| key.clone())
                .ok_or_else(|| {
                    Error::Data(format!("no original identity for logical column {index}").into())
                });
        }
        let position = if policy.local_positions {
            Some(index)
        } else {
            primary.selected_indices().map_or(Some(index), |indices| {
                indices.iter().position(|&selected| selected == index)
            })
        };
        if let Some(key) = position.and_then(|position| policy.keys.get(position)) {
            return Ok(key.clone());
        }
        let key = RawKey::from(index);
        if policy.keys.contains(&key) {
            return Err(Error::Data(
                format!("unselected column {index} conflicts with an actual original key").into(),
            ));
        }
        // Positional selectors may include pooled keys outside the actual
        // selection, without acquiring another selected variable's identity.
        Ok(key)
    }
}

/// The original integer supply and its actual interpretation at adoption.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnKeySource {
    /// Original supplied integer slots, independent of their resolved keys.
    pub indices: Arc<[usize]>,
    /// Actual generator lookup rule.
    pub lookup: ColumnKeyLookup,
}

impl DataSourceInfo {
    /// Capture a direct value with its actual shape.
    #[doc(hidden)]
    pub fn direct(shape: Vec<usize>) -> Self {
        Self(Arc::new(SourceInfo {
            reference: DataSourceRef::capture(),
            binding_name: None,
            generation: None,
            relation_shape: None,
            grid_axis: None,
            generated_columns: None,
            column_key_source: None,
            selector: None,
            selected_keys: None,
            selected_names: None,
            selected_indices: None,
            source_shape: shape.clone(),
            selected_shape: shape,
        }))
    }

    /// A separate, empty row domain for declaring a wide constructor.
    /// Keep the logical column namespace, without borrowing any observations.
    #[doc(hidden)]
    pub fn column_schema(&self) -> Result<Self> {
        let ([_, width], [_, selected]) = (self.source_shape(), self.selected_shape()) else {
            return Err(Error::Data("expected a rectangular column source".into()));
        };
        let mut schema = Self::direct(vec![0, *width]);
        let info = Arc::make_mut(&mut schema.0);
        info.selected_shape = vec![0, *selected];
        info.selected_indices.clone_from(&self.0.selected_indices);
        info.selected_keys.clone_from(&self.0.selected_keys);
        info.selected_names.clone_from(&self.0.selected_names);
        info.selector.clone_from(&self.0.selector);
        Ok(schema)
    }

    /// Record the actual matched fields and shapes of a selection.
    #[doc(hidden)]
    pub fn selected(
        reference: DataSourceRef,
        selector: BindingSelector,
        keys: Option<Vec<RawKey>>,
        indices: Vec<usize>,
        source_shape: Vec<usize>,
        selected_shape: Vec<usize>,
    ) -> Self {
        Self::selected_optional(
            reference,
            selector,
            keys,
            Some(indices),
            source_shape,
            selected_shape,
        )
    }

    pub(crate) fn selected_optional(
        reference: DataSourceRef,
        selector: BindingSelector,
        keys: Option<Vec<RawKey>>,
        indices: Option<Vec<usize>>,
        source_shape: Vec<usize>,
        selected_shape: Vec<usize>,
    ) -> Self {
        Self(Arc::new(SourceInfo {
            reference,
            binding_name: None,
            generation: None,
            relation_shape: None,
            grid_axis: None,
            generated_columns: None,
            column_key_source: None,
            selector: Some(selector),
            selected_keys: keys,
            selected_names: None,
            selected_indices: indices,
            source_shape,
            selected_shape,
        }))
    }

    pub(crate) fn named(mut self, name: String) -> Self {
        Arc::make_mut(&mut self.0).binding_name = Some(name);
        self
    }

    /// Capture the fields of an independently supplied rectangular object.
    #[doc(hidden)]
    pub fn direct_fields(shape: Vec<usize>, keys: Option<Vec<RawKey>>) -> Self {
        let mut info = Self::direct(shape);
        Arc::make_mut(&mut info.0).selected_keys = keys;
        info
    }

    /// Record the actual generation rule and the shape of its supply domain.
    #[doc(hidden)]
    #[must_use]
    pub fn generated(mut self, generation: BindingGeneration, shape: Vec<usize>) -> Self {
        let info = Arc::make_mut(&mut self.0);
        info.generation = Some(generation);
        info.relation_shape = Some(shape);
        self
    }

    /// Retain the actual selected-column identity and label policy of an expansion.
    #[doc(hidden)]
    #[must_use]
    pub fn generated_columns(
        mut self,
        field: &str,
        local_positions: bool,
        verbatim_labels: bool,
        tokens: Vec<String>,
        keys: Vec<RawKey>,
    ) -> Self {
        self = self.generated(BindingGeneration::ColumnNames, vec![tokens.len()]);
        Arc::make_mut(&mut self.0).generated_columns = Some(GeneratedColumns {
            field: field.to_owned(),
            local_positions,
            verbatim_labels,
            tokens,
            keys,
        });
        self
    }

    /// Inspect the actual generated-column declaration.
    #[doc(hidden)]
    pub fn column_generation(&self) -> Option<&GeneratedColumns> {
        self.0.generated_columns.as_ref()
    }

    /// Retain an integer selector's original supply and column lookup rule.
    #[doc(hidden)]
    pub fn with_column_key_source(
        mut self,
        indices: impl Into<Arc<[usize]>>,
        lookup: ColumnKeyLookup,
    ) -> Result<Self> {
        let indices = indices.into();
        if self.selected_shape() != [indices.len()] {
            return Err(Error::Data(
                "column selectors must be an exact supplied vector".into(),
            ));
        }
        Arc::make_mut(&mut self.0).column_key_source = Some(ColumnKeySource { indices, lookup });
        Ok(self)
    }

    /// Actual input relation of a projected integer column selector.
    #[doc(hidden)]
    pub fn column_key_source(&self) -> Option<&ColumnKeySource> {
        self.0.column_key_source.as_ref()
    }

    /// Restore the same actual column projection from the primary rectangular capture.
    #[doc(hidden)]
    pub fn generated_column_values(&self) -> Result<crate::CategoryValues> {
        let [rows, _] = self.selected_shape() else {
            return Err(Error::Data(
                "generated columns require an actual rectangle".into(),
            ));
        };
        self.column_values_for_rows(*rows)
    }

    pub(crate) fn column_values_for_rows(&self, rows: usize) -> Result<crate::CategoryValues> {
        let policy = self
            .column_generation()
            .ok_or_else(|| Error::Data("no generated column dimension".into()))?;
        let width = &self.selected_shape()[1];
        if policy.tokens.len() != *width || policy.keys.len() != *width {
            return Err(Error::Data(
                "generated identities must align on the column axis".into(),
            ));
        }
        let values = crate::CategoryValues::new(
            &policy.field,
            (0..rows).flat_map(|_| policy.tokens.iter().cloned()),
        )?;
        let values = if policy
            .keys
            .iter()
            .zip(&policy.tokens)
            .all(|(raw, token)| matches!(raw,RawKey::String(value) if value==token))
        {
            values
        } else {
            values.with_key_values(super::KeyValues::repeated_keys(
                &policy.field,
                &policy.keys,
                rows,
            )?)?
        };
        values.with_cycled_source(
            self.clone()
                .generated(BindingGeneration::ColumnNames, vec![*width]),
        )
    }

    /// Retain the generated-column policy alongside the actual primary collection.
    #[doc(hidden)]
    #[must_use]
    pub fn with_column_generation_from(mut self, source: &Self) -> Self {
        Arc::make_mut(&mut self.0)
            .generated_columns
            .clone_from(&source.0.generated_columns);
        self
    }

    pub(crate) fn with_column_generation(mut self, policy: GeneratedColumns) -> Self {
        Arc::make_mut(&mut self.0).generated_columns = Some(policy);
        self
    }

    /// Retain the actual row (0) or column (1) axis of generated grid positions.
    #[doc(hidden)]
    #[must_use]
    pub fn generated_grid_axis(mut self, axis: usize, extent: usize) -> Self {
        let info = Arc::make_mut(&mut self.0);
        info.generation = Some(BindingGeneration::GridPosition);
        info.grid_axis = Some(axis);
        info.relation_shape = Some(vec![extent]);
        self
    }

    // Grid labels follow local dimensions; members address the source.
    pub(crate) fn grid_rows(mut self, rows: usize, single_field: bool) -> Self {
        let info = Arc::make_mut(&mut self.0);
        if single_field {
            info.relation_shape = Some(vec![info.selected_shape[0]]);
        } else if info.relation_shape.is_none() {
            info.relation_shape = Some(info.selected_shape.clone());
        }
        info.selected_shape[0] = rows;
        self
    }

    pub(crate) fn grid_axis(&self) -> Option<usize> {
        self.0.grid_axis
    }

    /// The explicit logical binding name, when declared.
    pub fn binding_name(&self) -> Option<&str> {
        self.0.binding_name.as_deref()
    }

    /// The actual logical keys of this binding (before any display mapping).
    pub fn logical_keys(&self) -> Option<&[RawKey]> {
        self.selected_keys()
    }

    /// The actual generation rule, when this input was generated.
    pub fn generation(&self) -> Option<BindingGeneration> {
        self.0.generation
    }

    /// Opaque actual source capture.
    pub fn reference(&self) -> &DataSourceRef {
        &self.0.reference
    }

    /// Authored selector, absent for direct variables.
    pub fn selector(&self) -> Option<&BindingSelector> {
        self.0.selector.as_ref()
    }

    /// Retain the original author-visible names separately from exact field keys.
    #[doc(hidden)]
    pub fn with_selected_names(mut self, names: Vec<String>) -> Result<Self> {
        if self.0.selected_keys.as_ref().map(Vec::len) != Some(names.len()) {
            return Err(Error::Data(
                "captured field names must match their actual keys".into(),
            ));
        }
        Arc::make_mut(&mut self.0).selected_names = Some(names);
        Ok(self)
    }

    /// Exact display names retained by a captured host selection.
    #[doc(hidden)]
    pub fn selected_names(&self) -> Option<&[String]> {
        self.0.selected_names.as_deref()
    }

    /// Original field identity and its author-visible name.
    #[doc(hidden)]
    pub fn field(&self, position: usize) -> Option<(RawKey, String)> {
        let key = self.0.selected_keys.as_ref()?.get(position)?;
        let name = if let Some(names) = &self.0.selected_names {
            names.get(position)?.clone()
        } else if let RawKey::String(name) = key {
            name.clone()
        } else {
            return None;
        };
        Some((key.clone(), name))
    }

    /// Actual selected field keys, when the source has them.
    pub fn selected_keys(&self) -> Option<&[RawKey]> {
        self.0.selected_keys.as_deref()
    }

    /// Actual zero-based selected field positions.
    pub fn selected_indices(&self) -> Option<&[usize]> {
        self.0.selected_indices.as_deref()
    }

    /// A single logical column of an unnamed two-dimensional array.
    pub(crate) fn anonymous_column(&self) -> Option<usize> {
        let [column] = self.selected_indices()? else {
            return None;
        };
        (self.source_shape().len() == 2
            && self.selected_shape().len() == 1
            && self.selected_keys().is_none()
            && matches!(self.selector(), Some(BindingSelector::Index(_))))
        .then_some(*column)
    }

    /// Original logical source shape.
    pub fn source_shape(&self) -> &[usize] {
        &self.0.source_shape
    }

    /// Actual selected shape before any further projection.
    pub fn selected_shape(&self) -> &[usize] {
        &self.0.selected_shape
    }

    pub(crate) fn member_shape(&self) -> &[usize] {
        self.0
            .relation_shape
            .as_deref()
            .unwrap_or(&self.0.selected_shape)
    }

    pub(crate) fn has_explicit_relation_shape(&self) -> bool {
        self.0.relation_shape.is_some()
    }

    fn selected_count(&self) -> Option<usize> {
        self.member_shape()
            .iter()
            .try_fold(1usize, |n, &size| n.checked_mul(size))
    }
}

/// Original source and actual source-row relation of a native vector.
#[derive(Debug, Clone)]
pub(crate) struct VectorSource {
    info: DataSourceInfo,
    projection: Option<Arc<SourceProjection>>,
}

#[derive(Debug, Clone)]
enum SlotProjection {
    Identity,
    Repeated(usize),
    Cycled(usize),
    Gathered(Arc<[usize]>),
}

#[derive(Debug, Clone)]
struct SourceProjection {
    panel: Option<Arc<super::PanelRows>>,
    slots: SlotProjection,
    original_nulls: bool,
    field_nulls: Option<Arc<[bool]>>,
    distinct_rows: bool,
    ordered_rows: bool,
    field_axis_keys: Option<Arc<super::RawKeyValues>>,
}

impl Default for SourceProjection {
    fn default() -> Self {
        Self {
            panel: None,
            slots: SlotProjection::Identity,
            original_nulls: false,
            field_nulls: None,
            distinct_rows: true,
            ordered_rows: true,
            field_axis_keys: None,
        }
    }
}

impl VectorSource {
    pub(crate) fn direct(len: usize) -> Self {
        Self::new(DataSourceInfo::direct(vec![len]))
    }

    pub(crate) fn direct_nullable(len: usize, has_nulls: bool) -> Self {
        let mut source = Self::direct(len);
        if has_nulls {
            source.projection_mut().original_nulls = true;
        }
        source
    }

    pub(crate) fn new(info: DataSourceInfo) -> Self {
        Self {
            info,
            projection: None,
        }
    }

    fn projection_mut(&mut self) -> &mut SourceProjection {
        Arc::make_mut(
            self.projection
                .get_or_insert_with(|| Arc::new(SourceProjection::default())),
        )
    }

    pub(crate) fn repeated(info: DataSourceInfo, copies: usize, len: usize) -> Result<Self> {
        if copies == 0 || info.selected_count().and_then(|n| n.checked_mul(copies)) != Some(len) {
            return Err(Error::Data(
                "captured source shape and repetition must match the actual value count".into(),
            ));
        }
        let mut source = Self::new(info);
        if copies != 1 {
            let projection = source.projection_mut();
            projection.slots = SlotProjection::Repeated(copies);
            projection.distinct_rows = false;
            projection.ordered_rows = false;
        }
        Ok(source)
    }

    pub(crate) fn cycled(info: DataSourceInfo, len: usize) -> Result<Self> {
        let count = info.selected_count().unwrap_or(0);
        if count == 0 || !len.is_multiple_of(count) {
            return Err(Error::Data(
                "captured column identity count must divide the actual value count".into(),
            ));
        }
        let field_axis_keys = complete_field_axis(&info)?;
        Ok(Self {
            info,
            projection: Some(super::source::source_arc(SourceProjection {
                slots: SlotProjection::Cycled(count),
                distinct_rows: false,
                ordered_rows: false,
                field_axis_keys,
                ..SourceProjection::default()
            })?),
        })
    }

    pub(crate) fn gathered(info: DataSourceInfo, slots: Vec<usize>, len: usize) -> Result<Self> {
        if slots.len() != len
            || !info
                .selected_count()
                .is_some_and(|count| slots.iter().all(|&slot| slot < count))
        {
            return Err(Error::Data(
                "captured source slots must match the actual value domain".into(),
            ));
        }
        let (distinct_rows, ordered_rows) = gathered_row_order(&info, &slots)?;
        let field_axis_keys = complete_field_axis(&info)?;
        Ok(Self {
            info,
            projection: Some(super::source::source_arc(SourceProjection {
                slots: SlotProjection::Gathered(slots.into()),
                distinct_rows,
                ordered_rows,
                field_axis_keys,
                ..SourceProjection::default()
            })?),
        })
    }

    pub(crate) fn same_binding(&self, other: &Self) -> bool {
        self.info == other.info
            && match (&self.projection, &other.projection) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }

    pub(crate) fn info(&self) -> &DataSourceInfo {
        &self.info
    }

    pub(crate) fn panel(&self) -> Option<&Arc<super::PanelRows>> {
        self.projection.as_deref()?.panel.as_ref()
    }

    pub(crate) fn bind_panel(&mut self, rows: &Arc<super::PanelRows>) {
        self.projection_mut().panel = Some(Arc::clone(rows));
    }

    pub(crate) fn slot(&self, index: usize) -> usize {
        match self
            .projection
            .as_deref()
            .map(|projection| &projection.slots)
        {
            None | Some(SlotProjection::Identity) => index,
            Some(SlotProjection::Repeated(copies)) => index / copies,
            Some(SlotProjection::Cycled(count)) => index % count,
            Some(SlotProjection::Gathered(slots)) => slots[index],
        }
    }

    pub(crate) fn column_cycle(&self) -> Option<usize> {
        match &self.projection.as_deref()?.slots {
            SlotProjection::Cycled(columns) => Some(*columns),
            _ => None,
        }
    }

    pub(crate) fn row_repetition(&self) -> Option<usize> {
        match &self.projection.as_deref()?.slots {
            SlotProjection::Repeated(copies) => Some(*copies),
            _ => None,
        }
    }

    pub(crate) fn mark_rows(&mut self) {
        if self.is_identity() {
            self.projection_mut().slots = SlotProjection::Repeated(1);
        }
    }

    pub(crate) fn is_identity(&self) -> bool {
        self.projection
            .as_deref()
            .is_none_or(|entry| matches!(entry.slots, SlotProjection::Identity))
    }

    fn row_order(&self) -> (bool, bool) {
        // A rectangle itself contains cells. Only a checked gather of a
        // single column is eligible to carry the observations' row IDs.
        let Some(projection) = self.projection.as_deref() else {
            let rows = matches!(self.info.member_shape(), [_]);
            return (rows, rows);
        };
        if !matches!(self.info.member_shape(), [_])
            && !matches!(projection.slots, SlotProjection::Gathered(_))
        {
            return (false, false);
        }
        (projection.distinct_rows, projection.ordered_rows)
    }

    pub(crate) fn has_distinct_rows(&self) -> bool {
        self.row_order().0
    }

    pub(crate) fn preserves_original_row_order(&self) -> bool {
        self.row_order().1
    }

    pub(crate) fn field_axis_keys(&self) -> Option<&super::RawKeyValues> {
        self.projection.as_deref()?.field_axis_keys.as_deref()
    }

    /// Retain captured presence before selection or interleaving can hide
    /// which original field actually contained missing values.
    pub(crate) fn with_original_validity(
        mut self,
        length: usize,
        has_nulls: bool,
        is_valid: impl Fn(usize) -> bool,
    ) -> Result<Self> {
        if !has_nulls && self.projection.is_none() {
            return Ok(self);
        }
        let mut field_nulls = None;
        // Complete row-major captures have a physical column axis even
        // without field keys. A later gather may hide every missing cell.
        if has_nulls && (self.is_identity() || self.info.selected_keys().is_some()) {
            if let [_, width] = self.info.member_shape() {
                let mut fields = Vec::new();
                super::source::reserve_source(&mut fields, *width)?;
                fields.resize(*width, false);
                crate::operation::check()?;
                for slot in 0..length {
                    if !is_valid(slot) {
                        fields[self.slot(slot) % width] = true;
                    }
                }
                field_nulls = Some(fields.into());
            }
        }
        let projection = self.projection_mut();
        projection.original_nulls = has_nulls;
        projection.field_nulls = field_nulls;
        Ok(self)
    }

    pub(crate) fn original_has_nulls(&self, field: Option<usize>) -> bool {
        let Some(projection) = self.projection.as_deref() else {
            return false;
        };
        field
            .and_then(|field| projection.field_nulls.as_ref()?.get(field).copied())
            .unwrap_or(projection.original_nulls)
    }

    pub(crate) fn retain_column_validity(
        &mut self,
        columns: &[crate::NumericValues],
    ) -> Result<()> {
        let fields = super::source::collect_source(
            columns
                .iter()
                .enumerate()
                .map(|(i, v)| Ok(v.vector_source().original_has_nulls(Some(i)))),
        )?;
        let projection = self.projection_mut();
        projection.original_nulls = fields.contains(&true);
        projection.field_nulls = Some(fields.into());
        Ok(())
    }

    pub(crate) fn retain_original_validity(&mut self, source: &Self) {
        if let Some(original) = source.projection.as_deref() {
            let projection = self.projection_mut();
            projection.original_nulls = original.original_nulls;
            projection.field_nulls.clone_from(&original.field_nulls);
            projection.distinct_rows &= original.distinct_rows;
            projection.ordered_rows &= original.ordered_rows;
            projection
                .field_axis_keys
                .clone_from(&original.field_axis_keys);
        }
    }

    pub(crate) fn select(&self, indices: &[usize]) -> Result<Self> {
        let slots =
            super::source::collect_source(indices.iter().map(|&index| Ok(self.slot(index))))?;
        let (distinct_rows, ordered_rows) = if self.has_distinct_rows() {
            gathered_row_order(&self.info, &slots)?
        } else {
            (false, false)
        };
        let mut projection = self.projection.as_deref().cloned().unwrap_or_default();
        // A logical observation can have a repeated or cycling column source.
        // Compose panel membership on logical indices, never on source slots.
        if let Some(panel) = self.panel() {
            projection.panel = if distinct_slots(indices)? {
                Some(panel.select(indices)?)
            } else {
                None
            };
        }
        projection.slots = SlotProjection::Gathered(slots.into());
        projection.distinct_rows = distinct_rows;
        projection.ordered_rows = ordered_rows;
        Ok(Self {
            info: self.info.clone(),
            projection: Some(super::source::source_arc(projection)?),
        })
    }
}

/// Check the row mapping once, while the captured slots are available.
/// For one column, distinct row-major slots imply distinct source rows.
fn gathered_row_order(info: &DataSourceInfo, slots: &[usize]) -> Result<(bool, bool)> {
    let (rows, width) = match info.member_shape() {
        [rows] => (*rows, 1),
        [rows, width] if *width > 0 && !info.has_explicit_relation_shape() => (*rows, *width),
        _ => return Ok((false, false)),
    };
    let column = slots.first().map_or(0, |s| s % width);
    let mut ordered = slots.len() == rows;
    for (i, &slot) in slots.iter().enumerate() {
        crate::operation::check()?;
        if slot % width != column {
            return Ok((false, false));
        }
        ordered &= slot / width == i;
    }
    Ok((ordered || distinct_slots(slots)?, ordered))
}

fn complete_field_axis(info: &DataSourceInfo) -> Result<Option<Arc<super::RawKeyValues>>> {
    if info.generation() != Some(BindingGeneration::ColumnNames) && info.grid_axis() != Some(1) {
        return Ok(None);
    }
    let (Some(keys), Some(&width)) = (info.selected_keys(), info.source_shape().get(1)) else {
        return Ok(None);
    };
    if keys.len() != width {
        // Unselected fields have no captured keys.
        return Ok(None);
    }
    let mut ordered = Vec::new();
    super::source::reserve_source(&mut ordered, width)?;
    ordered.resize(width, None);
    for (slot, key) in keys.iter().enumerate() {
        let position = info
            .selected_indices()
            .and_then(|indices| indices.get(slot))
            .copied()
            .unwrap_or(slot);
        let Some(target) = ordered.get_mut(position) else {
            return Ok(None);
        };
        if target.replace(key.clone()).is_some() {
            return Ok(None);
        }
    }
    Ok(Some(Arc::new(super::RawKeyValues::nullable(
        "field", ordered,
    )?)))
}

pub(super) fn distinct_slots(slots: &[usize]) -> Result<bool> {
    crate::operation::check()?;
    if slots.windows(2).all(|pair| pair[0] < pair[1]) {
        return Ok(true);
    }
    let mut sorted = super::source::collect_source(slots.iter().copied().map(Ok))?;
    super::source::sort_source_by(&mut sorted, usize::cmp)?;
    Ok(sorted.windows(2).all(|pair| pair[0] != pair[1]))
}

/// Native value bridge for attaching a verified adapter source capture.
#[doc(hidden)]
pub trait CapturedValue: Sized {
    /// Length of the actual captured vector.
    fn len(&self) -> usize;
    /// Whether this vector is empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Retain an explicit row-scoped adoption, even when it currently has one column.
    #[must_use]
    fn row_scoped(self) -> Self;
    /// Attach the verified source selection and row relation.
    fn retain(
        self,
        source: DataSourceInfo,
        copies: usize,
        field: Option<(RawKey, String)>,
    ) -> Result<Self>;
    /// Repeat this captured row-scoped value while preserving its original
    /// source, keys and row-repetition metadata.
    fn repeat_rows(self, _copies: usize) -> Result<Self> {
        Err(Error::Data(
            "row-scoped repetition is not defined for this captured value".into(),
        ))
    }
}

// Expand stored codes, not their labels or an intermediate slot array.
pub(crate) fn repeat_source_values<T: Clone>(values: &[T], copies: usize) -> Result<Arc<[T]>> {
    if copies == 0 {
        return Err(Error::Data(
            "row repetition requires at least one copy".into(),
        ));
    }
    let len = values
        .len()
        .checked_mul(copies)
        .ok_or_else(|| Error::Data("repeated value count exceeds supported storage".into()))?;
    let mut repeated = Vec::new();
    super::source::reserve_source(&mut repeated, len)?;
    for value in values {
        for _ in 0..copies {
            crate::operation::check()?;
            repeated.push(value.clone());
        }
    }
    Ok(repeated.into())
}

macro_rules! captured_values {
    ($($ty:ident),+) => {$(
        impl CapturedValue for $ty {
            fn len(&self) -> usize { self.len() }

            fn row_scoped(self) -> Self {
                self.with_row_scope()
            }

            fn retain(
                self, source: DataSourceInfo, copies: usize, field: Option<(RawKey, String)>,
            ) -> Result<Self> {
                let value = self.with_repeated_source(source, copies)?;
                Ok(if let Some((key, name)) = field {
                    value.with_field_key(key, name)
                } else {
                    value
                })
            }

            fn repeat_rows(self, copies: usize) -> Result<Self> {
                if copies == 1 { return Ok(self.row_scoped()); }
                let source = self.get_source().clone();
                self.expand_rows(copies)?.with_repeated_source(source, copies)
            }
        }
    )+};
}
captured_values!(NumericValues, CategoryValues, BooleanValues, TextValues);

impl CapturedValue for super::SourceRows {
    fn len(&self) -> usize {
        self.len()
    }

    fn row_scoped(self) -> Self {
        self
    }

    fn retain(
        self,
        source: DataSourceInfo,
        copies: usize,
        _: Option<(RawKey, String)>,
    ) -> Result<Self> {
        if copies != 1 {
            return Err(Error::Data(
                "source row identities cannot be repeated".into(),
            ));
        }
        self.with_source(source)
    }
}

impl CapturedValue for super::RawKeyValues {
    fn len(&self) -> usize {
        self.len()
    }

    fn row_scoped(self) -> Self {
        let mut source = self.vector_source().clone();
        source.mark_rows();
        self.with_vector_source(source)
    }

    fn retain(
        self,
        source: DataSourceInfo,
        copies: usize,
        _: Option<(RawKey, String)>,
    ) -> Result<Self> {
        let len = self.len();
        let source = VectorSource::repeated(source, copies, len)?.with_original_validity(
            len,
            self.has_nulls(),
            |slot| self.is_valid(slot) == Some(true),
        )?;
        Ok(self.with_vector_source(source))
    }
}

impl AxisValues {
    /// Repeat every logical row `copies` times in row-major order for wide variable expansion.
    #[doc(hidden)]
    pub fn repeat_rows(self, copies: usize) -> Result<Self> {
        if copies <= 1 {
            return Ok(self);
        }
        Ok(match self {
            Self::Numeric(values) => {
                let mut out = Vec::with_capacity(values.len().saturating_mul(copies));
                for value in values.iter() {
                    out.extend(std::iter::repeat_n(value, copies));
                }
                Self::Numeric(NumericValues::nullable(values.name(), out))
            }
            Self::Category(values) => {
                let mut out = Vec::with_capacity(values.len().saturating_mul(copies));
                for row in 0..values.len() {
                    let key = values.get(row).flatten().map(str::to_owned);
                    out.extend(std::iter::repeat_n(key, copies));
                }
                Self::Category(CategoryValues::nullable(values.original_name(), out)?)
            }
            Self::Keys(values) => {
                let mut out = Vec::with_capacity(values.len().saturating_mul(copies));
                for row in 0..values.len() {
                    let key = values.get(row).flatten().cloned();
                    out.extend(std::iter::repeat_n(key, copies));
                }
                Self::Keys(super::RawKeyValues::nullable(values.name(), out)?)
            }
            Self::Date(values) => Self::Date(values.repeat_rows(copies)?),
            Self::Instant(values) => Self::Instant(values.repeat_rows(copies)?),
            Self::Duration(values) => Self::Duration(values.repeat_rows(copies)?),
        })
    }
}

impl CapturedValue for AxisValues {
    fn len(&self) -> usize {
        self.len()
    }

    fn row_scoped(self) -> Self {
        match self {
            Self::Numeric(values) => Self::Numeric(values.row_scoped()),
            Self::Category(values) => Self::Category(values.row_scoped()),
            Self::Keys(values) => Self::Keys(values.row_scoped()),
            Self::Date(values) => Self::Date(values.row_scoped()),
            Self::Instant(values) => Self::Instant(values.row_scoped()),
            Self::Duration(values) => Self::Duration(values.row_scoped()),
        }
    }

    fn retain(
        self,
        source: DataSourceInfo,
        copies: usize,
        field: Option<(RawKey, String)>,
    ) -> Result<Self> {
        Ok(match self {
            Self::Numeric(values) => Self::Numeric(values.retain(source, copies, field)?),
            Self::Category(values) => Self::Category(values.retain(source, copies, field)?),
            Self::Keys(values) => Self::Keys(values.retain(source, copies, field)?),
            Self::Date(values) => Self::Date(values.retain(source, copies, field)?),
            Self::Instant(values) => Self::Instant(values.retain(source, copies, field)?),
            Self::Duration(values) => Self::Duration(values.retain(source, copies, field)?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_column_projection_tracks_row_mapping() -> Result<()> {
        let info = DataSourceInfo::selected(
            DataSourceRef::capture(),
            BindingSelector::Indices(vec![0, 1]),
            Some(vec![RawKey::from("a"), RawKey::from("b")]),
            vec![0, 1],
            vec![3, 4],
            vec![3, 2],
        );
        let full = VectorSource::gathered(info.clone(), vec![1, 3, 5], 3)?;
        assert_eq!(full.row_order(), (true, true));
        let reordered = full.select(&[2, 0])?;
        assert_eq!(reordered.row_order(), (true, false));
        assert_eq!([reordered.slot(0), reordered.slot(1)], [5, 1]);
        assert_eq!(full.select(&[0, 2])?.row_order(), (true, false));
        assert_eq!(full.select(&[0, 0])?.row_order(), (false, false));
        assert_eq!(
            VectorSource::gathered(info.clone(), vec![0, 3], 2)?.row_order(),
            (false, false)
        );
        let wide = info
            .clone()
            .generated(BindingGeneration::WideExpansion, vec![3, 2]);
        assert_eq!(
            VectorSource::gathered(wide, vec![1, 3, 5], 3)?.row_order(),
            (false, false)
        );
        let grid = info.grid_rows(3, false);
        assert_eq!(
            VectorSource::gathered(grid, vec![1, 3, 5], 3)?.row_order(),
            (false, false)
        );
        Ok(())
    }
}
