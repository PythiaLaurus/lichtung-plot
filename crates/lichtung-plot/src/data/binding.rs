//! Native records of actual source captures and original selections.

use std::{
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};

use super::{AxisValues, ExactInteger, RawKey};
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
    selector: Option<BindingSelector>,
    selected_keys: Option<Vec<RawKey>>,
    selected_names: Option<Vec<String>>,
    selected_indices: Option<Vec<usize>>,
    source_shape: Vec<usize>,
    selected_shape: Vec<usize>,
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
            selector: None,
            selected_keys: None,
            selected_names: None,
            selected_indices: None,
            source_shape: shape.clone(),
            selected_shape: shape,
        }))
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
        Self(Arc::new(SourceInfo {
            reference,
            binding_name: None,
            generation: None,
            relation_shape: None,
            grid_axis: None,
            selector: Some(selector),
            selected_keys: keys,
            selected_names: None,
            selected_indices: Some(indices),
            source_shape,
            selected_shape,
        }))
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
    slots: SlotProjection,
}

#[derive(Debug, Clone)]
enum SlotProjection {
    Identity,
    Repeated(usize),
    Cycled(usize),
    Gathered(Arc<[usize]>),
}

impl VectorSource {
    pub(crate) fn direct(len: usize) -> Self {
        Self::new(DataSourceInfo::direct(vec![len]))
    }

    pub(crate) fn new(info: DataSourceInfo) -> Self {
        Self {
            info,
            slots: SlotProjection::Identity,
        }
    }

    pub(crate) fn repeated(info: DataSourceInfo, copies: usize, len: usize) -> Result<Self> {
        if copies == 0 || info.selected_count().and_then(|n| n.checked_mul(copies)) != Some(len) {
            return Err(Error::Data(
                "captured source shape and repetition must match the actual value count".into(),
            ));
        }
        Ok(Self {
            info,
            slots: if copies == 1 {
                SlotProjection::Identity
            } else {
                SlotProjection::Repeated(copies)
            },
        })
    }

    pub(crate) fn cycled(info: DataSourceInfo, len: usize) -> Result<Self> {
        let count = info.selected_count().unwrap_or(0);
        if count == 0 || !len.is_multiple_of(count) {
            return Err(Error::Data(
                "captured column identity count must divide the actual value count".into(),
            ));
        }
        Ok(Self {
            info,
            slots: SlotProjection::Cycled(count),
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
        Ok(Self {
            info,
            slots: SlotProjection::Gathered(slots.into()),
        })
    }

    pub(crate) fn info(&self) -> &DataSourceInfo {
        &self.info
    }

    pub(crate) fn slot(&self, index: usize) -> usize {
        match &self.slots {
            SlotProjection::Identity => index,
            SlotProjection::Repeated(copies) => index / copies,
            SlotProjection::Cycled(count) => index % count,
            SlotProjection::Gathered(slots) => slots[index],
        }
    }

    pub(crate) fn is_identity(&self) -> bool {
        matches!(self.slots, SlotProjection::Identity)
    }

    pub(crate) fn select(&self, indices: &[usize]) -> Self {
        Self {
            info: self.info.clone(),
            slots: SlotProjection::Gathered(
                indices.iter().map(|&index| self.slot(index)).collect(),
            ),
        }
    }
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
    /// Attach the verified source selection and row relation.
    fn retain(
        self,
        source: DataSourceInfo,
        copies: usize,
        field: Option<(RawKey, String)>,
    ) -> Result<Self>;
}

macro_rules! captured_values {
    ($($ty:ident),+) => {$(
        impl CapturedValue for $ty {
            fn len(&self) -> usize { self.len() }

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
        }
    )+};
}
captured_values!(NumericValues, CategoryValues, BooleanValues);

impl CapturedValue for super::SourceRows {
    fn len(&self) -> usize {
        self.len()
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

impl CapturedValue for AxisValues {
    fn len(&self) -> usize {
        self.len()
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
            Self::Keys(values) => {
                let len = values.len();
                Self::Keys(values.with_vector_source(VectorSource::repeated(source, copies, len)?))
            }
        })
    }
}
