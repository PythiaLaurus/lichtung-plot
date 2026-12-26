//! Closed, ordered projections of explicitly aligned native columns.

use std::{collections::BTreeMap, sync::Arc};

use super::{
    binding::distinct_slots,
    select_value,
    source::{collect_source, source_arc},
    AxisValues, CapturedValue, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload,
    DataRole, DataRoleInfo, DataSelector, DataSourceRef, DataValue, DataValueType, DateValues,
    DurationValues, EstimateStatusBinding, InstanceId, IntegerValues, KeyValues, RawKey,
    SourceRows, TextValues, TimeValues, VectorSource,
};
use crate::{
    errors::{Diagnostic, DiagnosticKind, OperationPhase},
    layout::PanelPath,
    BooleanValues, CategoryValues, Error, NumericValues, Result,
};

// A repeated field keeps its own source slots, but aligns to the new cells.
// Unique SourceRows are deliberately not fields.
pub(crate) trait CellProjection: CapturedValue {
    fn project_cells(&self, indices: &[usize], cells: &Arc<PanelRows>) -> Result<Self>;
}

macro_rules! panel_fields {
    ($($ty:ty),+) => {$(
        impl CellProjection for $ty {
            fn project_cells(&self, indices: &[usize], cells: &Arc<PanelRows>) -> Result<Self> {
                self.project(indices, cells)
            }
        }
    )+};
}

panel_fields!(
    NumericValues,
    CategoryValues,
    BooleanValues,
    TextValues,
    IntegerValues,
    EstimateStatusBinding
);

/// Logical observation identity is independent of each column's source map.
/// The capture identifies the explicit alignment decision, not a field or a
/// particular call. Two independent gathers can prove the same ordered relation.
#[derive(Debug)]
pub(crate) struct PanelRows {
    alignment: DataSourceRef,
    pub(crate) slots: Arc<[usize]>,
    /// Complete observation space, when known, for declarations addressed
    /// before projection. A standalone list of slots proves no upper bound.
    pub(crate) original_len: Option<usize>,
    pub(crate) original_ids: Option<SourceRows>,
    pub(crate) ids: Option<SourceRows>,
}

impl PanelRows {
    // A wide draw creates a new observation domain. Only a one-column
    // expansion has the same unique observations as its parent.
    pub(crate) fn cells(self: &Arc<Self>, width: usize) -> Result<Arc<Self>> {
        if width == 1 {
            return Ok(Arc::clone(self));
        }
        let slots = collect_source(self.slots.iter().flat_map(|&row| {
            (0..width).map(move |column| {
                row.checked_mul(width)
                    .and_then(|i| i.checked_add(column))
                    .ok_or_else(|| Error::Data("panel cell index overflow".into()))
            })
        }))?;
        Self::from_slots(slots)
    }

    /// A standalone declaration establishes a new alignment, with no parent
    /// object. Explicit record IDs are attached once all roles have resolved.
    pub(crate) fn from_slots(slots: Vec<usize>) -> Result<Arc<Self>> {
        if !distinct_slots(&slots)? {
            return Err(Error::Data("duplicate panel observation slot".into()));
        }
        Self::from_slots_unchecked(slots)
    }

    /// Inclusive set-intersection projections may associate one observation
    /// with multiple displayed intersections without duplicating source columns.
    pub(crate) fn from_slots_allowing_repeats(slots: Vec<usize>) -> Result<Arc<Self>> {
        Self::from_slots_unchecked(slots)
    }

    fn from_slots_unchecked(slots: Vec<usize>) -> Result<Arc<Self>> {
        source_arc(Self {
            alignment: DataSourceRef::capture(),
            original_len: None,
            original_ids: None,
            slots: slots.into(),
            ids: None,
        })
    }

    pub(crate) fn with_ids(&self, ids: &SourceRows) -> Arc<Self> {
        Arc::new(Self {
            alignment: DataSourceRef::capture(),
            original_len: self.original_len,
            original_ids: (self.ids.as_ref() == Some(ids))
                .then(|| self.original_ids.clone())
                .flatten(),
            slots: Arc::clone(&self.slots),
            ids: (ids.len() == self.slots.len()).then(|| ids.clone()),
        })
    }

    pub(super) fn select(&self, indices: &[usize]) -> Result<Arc<Self>> {
        source_arc(Self {
            alignment: self.alignment.clone(),
            original_len: self.original_len,
            original_ids: self.original_ids.clone(),
            slots: collect_source(indices.iter().map(|&i| Ok(self.slots[i])))?.into(),
            ids: self
                .ids
                .as_ref()
                .map(|rows| rows.select(indices))
                .transpose()?,
        })
    }

    pub(crate) fn common<'a>(
        mut inputs: impl Iterator<Item = Option<&'a Arc<Self>>>,
    ) -> Option<&'a Arc<Self>> {
        let first = inputs.next()??;
        inputs
            .all(|rows| {
                rows.is_some_and(|rows| {
                    Arc::ptr_eq(rows, first)
                        || (first.alignment == rows.alignment && first.slots == rows.slots)
                })
            })
            .then_some(first)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Column {
    Numeric(NumericValues),
    Date(DateValues),
    Instant(TimeValues),
    Duration(DurationValues),
    Category(CategoryValues),
    TextValues(TextValues),
    EstimateStatus(Arc<EstimateStatusBinding>),
    Measures(Arc<[super::WaterfallMeasure]>, VectorSource),
    Boolean(BooleanValues),
    Id(IntegerValues),
}

/// Native scalar projection kinds supported by panel inputs and recipes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelColumnKind {
    Numeric,
    Date,
    Instant,
    Duration,
    Category,
    TextValues,
    EstimateStatus,
    Measures,
    Boolean,
    Id,
}

const AXIS_KINDS: &[PanelColumnKind] = &[
    PanelColumnKind::Numeric,
    PanelColumnKind::Category,
    PanelColumnKind::Date,
    PanelColumnKind::Instant,
    PanelColumnKind::Duration,
];

/// Unique admission list for original plot roles projected into a panel.
/// Roles outside this table (facet keys, independent geometry and
/// unrelated plot configuration) are not panel observation columns.
pub(crate) const ORIGINAL_PANEL_ROLES: &[(DataRole, &[PanelColumnKind])] = &[
    (DataRole::X, AXIS_KINDS),
    (DataRole::Y, AXIS_KINDS),
    (DataRole::Value, &[PanelColumnKind::Numeric]),
    (DataRole::Samples, &[PanelColumnKind::Numeric]),
    (DataRole::Estimate, &[PanelColumnKind::Numeric]),
    (DataRole::EstimateStatus, &[PanelColumnKind::EstimateStatus]),
    (DataRole::Lower, &[PanelColumnKind::Numeric]),
    (DataRole::Upper, &[PanelColumnKind::Numeric]),
    (DataRole::Left, &[PanelColumnKind::Numeric]),
    (DataRole::Right, &[PanelColumnKind::Numeric]),
    (DataRole::Delta, &[PanelColumnKind::Numeric]),
    (DataRole::Baseline, &[PanelColumnKind::Numeric]),
    (DataRole::Measure, &[PanelColumnKind::Measures]),
    (DataRole::Fill, &[PanelColumnKind::Numeric]),
    (DataRole::Color, &[PanelColumnKind::Numeric]),
    (DataRole::PointSize, &[PanelColumnKind::Numeric]),
    (DataRole::LineWidth, &[PanelColumnKind::Numeric]),
    (DataRole::Category, &[PanelColumnKind::Category]),
    (DataRole::Condition, &[PanelColumnKind::Category]),
    (DataRole::Term, &[PanelColumnKind::Category]),
    (DataRole::Group, &[PanelColumnKind::Category]),
    (DataRole::Hue, &[PanelColumnKind::Category]),
    (DataRole::Series, &[PanelColumnKind::Category]),
    (DataRole::SamplingUnits, &[PanelColumnKind::Category]),
    (
        DataRole::Labels,
        &[PanelColumnKind::Category, PanelColumnKind::TextValues],
    ),
    (
        DataRole::Weights,
        &[PanelColumnKind::Numeric, PanelColumnKind::Id],
    ),
    (DataRole::HighlightCells, &[PanelColumnKind::Boolean]),
    (DataRole::DisplayMask, &[PanelColumnKind::Boolean]),
    (
        DataRole::AnnotationValues,
        &[PanelColumnKind::Numeric, PanelColumnKind::TextValues],
    ),
    (
        DataRole::LineColor,
        &[PanelColumnKind::Numeric, PanelColumnKind::Category],
    ),
    (
        DataRole::PointColor,
        &[PanelColumnKind::Numeric, PanelColumnKind::Category],
    ),
    (
        DataRole::PointAlpha,
        &[PanelColumnKind::Numeric, PanelColumnKind::Category],
    ),
    (
        DataRole::LineAlpha,
        &[PanelColumnKind::Numeric, PanelColumnKind::Category],
    ),
    (
        DataRole::FillAlpha,
        &[PanelColumnKind::Numeric, PanelColumnKind::Category],
    ),
];

pub(crate) fn original_role_accepts(role: DataRole, kind: PanelColumnKind) -> bool {
    ORIGINAL_PANEL_ROLES
        .iter()
        .any(|(original, kinds)| *original == role && kinds.contains(&kind))
}

/// One independent named field declared by a draw attachment.
#[derive(Debug, Clone)]
pub(crate) struct PanelField {
    pub(super) key: DataSelector,
    pub(super) column: Column,
}

impl PanelField {
    pub(crate) fn numeric(key: impl Into<DataSelector>, values: NumericValues) -> Self {
        Self {
            key: key.into(),
            column: Column::Numeric(values),
        }
    }

    pub(crate) fn category(key: impl Into<DataSelector>, values: CategoryValues) -> Self {
        Self {
            key: key.into(),
            column: Column::Category(values),
        }
    }

    pub(crate) fn boolean(key: impl Into<DataSelector>, values: BooleanValues) -> Self {
        Self {
            key: key.into(),
            column: Column::Boolean(values),
        }
    }

    pub(crate) fn id(key: impl Into<DataSelector>, values: IntegerValues) -> Self {
        Self {
            key: key.into(),
            column: Column::Id(values),
        }
    }
}

impl Column {
    pub(crate) fn axis(values: AxisValues) -> Result<Self> {
        Ok(match values {
            AxisValues::Numeric(v) => Self::Numeric(v),
            AxisValues::Category(v) => Self::Category(v),
            AxisValues::Date(v) => Self::Date(v),
            AxisValues::Instant(v) => Self::Instant(v),
            AxisValues::Duration(v) => Self::Duration(v),
            AxisValues::Keys(_) => {
                return Err(Error::Data(
                    "panel axis requires numeric, categorical or temporal values".into(),
                ))
            }
        })
    }

    fn source(&self) -> &VectorSource {
        match self {
            Self::Numeric(v) => v.vector_source(),
            Self::Date(v) => v.vector_source(),
            Self::Instant(v) => v.vector_source(),
            Self::Duration(v) => v.vector_source(),
            Self::Category(v) => v.vector_source(),
            Self::TextValues(v) => &v.source,
            Self::EstimateStatus(v) => v.vector_source(),
            Self::Measures(_, source) => source,
            Self::Boolean(v) => v.vector_source(),
            Self::Id(v) => v.vector_source(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Numeric(v) => v.len(),
            Self::Date(v) => v.len(),
            Self::Instant(v) => v.len(),
            Self::Duration(v) => v.len(),
            Self::Category(v) => v.len(),
            Self::TextValues(v) => v.len(),
            Self::EstimateStatus(v) => v.statuses().len(),
            Self::Measures(v, _) => v.len(),
            Self::Boolean(v) => v.len(),
            Self::Id(v) => v.len(),
        }
    }

    pub(crate) const fn kind(&self) -> PanelColumnKind {
        match self {
            Self::Numeric(_) => PanelColumnKind::Numeric,
            Self::Date(_) => PanelColumnKind::Date,
            Self::Instant(_) => PanelColumnKind::Instant,
            Self::Duration(_) => PanelColumnKind::Duration,
            Self::Category(_) => PanelColumnKind::Category,
            Self::TextValues(_) => PanelColumnKind::TextValues,
            Self::EstimateStatus(_) => PanelColumnKind::EstimateStatus,
            Self::Measures(_, _) => PanelColumnKind::Measures,
            Self::Boolean(_) => PanelColumnKind::Boolean,
            Self::Id(_) => PanelColumnKind::Id,
        }
    }

    pub(crate) fn key(&self) -> RawKey {
        let (field, name) = match self {
            Self::Numeric(v) => (v.field_key(), v.name()),
            Self::Date(v) => (v.field_key(), v.name()),
            Self::Instant(v) => (v.field_key(), v.name()),
            Self::Duration(v) => (v.field_key(), v.name()),
            Self::Category(v) => (v.field_key(), v.original_name()),
            Self::TextValues(v) => (v.field_key(), v.name()),
            Self::EstimateStatus(v) => v.field(),
            Self::Measures(_, _) => (None, "measure"),
            Self::Boolean(v) => (v.field_key(), v.name()),
            Self::Id(v) => (v.field_key(), v.name()),
        };
        self.source().panel_key(field, name)
    }

    pub(crate) fn project(&self, indices: &[usize], rows: &Arc<PanelRows>) -> Result<Column> {
        Ok(match self {
            Self::Numeric(v) => Self::Numeric(v.project(indices, rows)?),
            Self::Category(v) => Self::Category(v.project(indices, rows)?),
            Self::Boolean(v) => Self::Boolean(v.project(indices, rows)?),
            Self::Date(v) => Self::Date(v.project(indices, rows)?),
            Self::TextValues(v) => Self::TextValues(v.project(indices, rows)?),
            Self::EstimateStatus(v) => Self::EstimateStatus(source_arc(v.project(indices, rows)?)?),
            Self::Measures(v, _) => {
                let projected: Vec<super::WaterfallMeasure> = indices
                    .iter()
                    .map(|&i| {
                        v.get(i).copied().ok_or_else(|| {
                            Error::Render("panel measure projection index out of range".into())
                        })
                    })
                    .collect::<Result<_>>()?;
                let len = projected.len();
                Self::Measures(Arc::from(projected), VectorSource::direct(len))
            }
            Self::Instant(v) => Self::Instant(v.project(indices, rows)?),
            Self::Duration(v) => Self::Duration(v.project(indices, rows)?),
            Self::Id(v) => Self::Id(v.project(indices, rows)?),
        })
    }
}

impl VectorSource {
    // Whole-vector adoption after a reference selection must identify the
    // same original field as direct lookup on the panel.
    pub(crate) fn panel_key(&self, field: Option<&RawKey>, name: &str) -> RawKey {
        field
            .or_else(|| match self.info().selected_keys()? {
                // A one-column rectangle still supplies a whole dimension, not
                // the current column's key as the flattened field identity.
                [key] if self.info().selected_shape().len() == 1 => Some(key),
                _ => None,
            })
            .cloned()
            .or_else(|| {
                // A single anonymous array column has a positional key. Its
                // display name and signed lookup are not field identities.
                let info = self.info();
                match (
                    info.selector(),
                    info.selected_indices(),
                    info.selected_shape(),
                ) {
                    (Some(super::BindingSelector::Index(_)), Some([index]), [_]) => {
                        Some((*index).into())
                    }
                    _ => None,
                }
            })
            .unwrap_or_else(|| name.into())
    }
}

#[derive(Debug, Clone)]
struct Binding {
    role: Option<DataRole>,
    alias: Option<String>,
    column: Column,
}

// Intermediate binding steps travel with the selected axis. Its final
// selector is relative to the last step, even after another projection.
#[derive(Debug, Clone, Default)]
pub(crate) struct PanelCollection {
    pub(crate) columns: Arc<[NumericValues]>,
    pub(crate) path: Arc<[(String, super::BindingSelector)]>,
}

impl PanelCollection {
    pub(crate) fn with_collection_path(
        columns: Vec<NumericValues>,
        req: Option<&crate::recipe::BindingRequirement>,
    ) -> Self {
        let path = req.map_or_else(Vec::new, |req| {
            let steps = req
                .selectors()
                .filter(|s| !matches!(s, super::BindingSelector::Whole))
                .count();
            req.binding_path()
                .skip(1)
                .zip(req.selectors())
                .filter(|(_, selector)| !matches!(selector, super::BindingSelector::Whole))
                .take(steps.saturating_sub(1))
                .map(|(name, selector)| (name.to_owned(), selector.clone()))
                .collect()
        });
        Self {
            columns: columns.into(),
            path: path.into(),
        }
    }
}

// A Matrix and its regional drawings may each have their own column
// selection. Only the observation axis is common to all of them.
#[derive(Debug, Clone, Default)]
pub(crate) struct PanelCollections {
    pub(crate) primary: PanelCollection,
    // A paired X rectangle follows the same row selection as Y, but owns
    // its own column keys, validity, measurements and source relation.
    pub(crate) paired_x: PanelCollection,
    // Per region: primary collection, then the optional paired X axis.
    pub(crate) regions: BTreeMap<String, [PanelCollection; 2]>,
}

impl PanelCollections {
    pub(crate) fn regional_axes(
        &self,
        paired_x: bool,
    ) -> impl Iterator<Item = (&str, &PanelCollection)> {
        self.regions
            .iter()
            .map(move |(name, axes)| (name.as_str(), &axes[usize::from(paired_x)]))
            .filter(|(_, axis)| !axis.columns.is_empty())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.primary.columns.is_empty()
            && self.paired_x.columns.is_empty()
            && self.regions.is_empty()
    }

    fn project(
        &mut self,
        slots: &[usize],
        rows: Option<&Arc<PanelRows>>,
        copies: usize,
    ) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let source_rows;
        let indices = if copies == 1 {
            slots
        } else {
            source_rows = collect_source(slots.iter().map(|i| Ok(i / copies)))?;
            &source_rows
        };
        for axis in [&mut self.primary, &mut self.paired_x]
            .into_iter()
            .chain(self.regions.values_mut().flatten())
        {
            axis.columns = collect_source(axis.columns.iter().map(|v| match rows {
                Some(rows) => v.project(indices, rows),
                None => v.select(indices),
            }))?
            .into();
        }
        Ok(())
    }
}

/// A stable set of declared, aligned columns. Names are local aliases; they
/// never rename fields or imply built-in roles. Bind roles explicitly, e.g.
/// `inputs.numeric(DataRole::X, time)?.category(DataRole::Hue, treatment)?`.
#[derive(Debug, Clone)]
pub struct PanelInputs {
    alignment: DataSourceRef,
    columns: Vec<Binding>,
    // A draw's selected column axis is independent of the scalar directory.
    pub(crate) collections: PanelCollections,
    // None leaves a complete external grid on its own domain.
    pub(crate) collection_copies: Option<usize>,
    // Only the original scientific input declares the primary collection.
    pub(crate) primary_role: Option<DataRole>,
    count: Option<usize>,
    ids: Option<SourceRows>,
}

impl Default for PanelInputs {
    fn default() -> Self {
        Self {
            alignment: DataSourceRef::capture(),
            columns: Vec::new(),
            collections: PanelCollections::default(),
            collection_copies: Some(1),
            primary_role: None,
            count: None,
            ids: None,
        }
    }
}

impl PanelInputs {
    /// Begin an independent observation domain.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Establish a parent observation domain without exposing any columns.
    /// Draw-specific input fields can then be attached independently.
    #[must_use]
    pub fn observations(count: usize) -> Self {
        Self {
            count: Some(count),
            ..Self::new()
        }
    }

    pub(crate) fn with_default_count(mut self, count: usize) -> Self {
        self.count.get_or_insert(count);
        self
    }

    fn align(&mut self, len: usize, field: &str, rebind: bool) -> Result<()> {
        if let Some(expected) = self.count {
            check_length(expected, len, field)?;
        }
        if rebind || self.count.is_none() {
            self.alignment = DataSourceRef::capture();
        }
        self.count = Some(len);
        Ok(())
    }

    /// Bind a numeric alias or an original numeric plot role.
    pub fn numeric(self, key: impl Into<DataSelector>, values: NumericValues) -> Result<Self> {
        self.bind(key.into(), Column::Numeric(values))
    }

    /// Adopt a native axis field selected by a panel constructor.
    #[doc(hidden)]
    pub fn axis(self, key: impl Into<DataSelector>, values: AxisValues) -> Result<Self> {
        self.bind(key.into(), Column::axis(values)?)
    }

    /// Bind a categorical alias or an original categorical plot role.
    pub fn category(self, key: impl Into<DataSelector>, values: CategoryValues) -> Result<Self> {
        self.bind(key.into(), Column::Category(values))
    }

    /// Adopt native text declarations for a panel label field.
    #[doc(hidden)]
    pub fn text_values(self, key: impl Into<DataSelector>, values: TextValues) -> Result<Self> {
        self.bind(key.into(), Column::TextValues(values))
    }

    /// Adopt an explicit estimate availability declaration.
    #[doc(hidden)]
    pub fn estimate_status(
        self,
        key: impl Into<DataSelector>,
        values: EstimateStatusBinding,
    ) -> Result<Self> {
        self.bind(key.into(), Column::EstimateStatus(source_arc(values)?))
    }

    /// Bind a nullable Boolean field by alias.
    pub fn boolean(self, alias: impl Into<String>, values: BooleanValues) -> Result<Self> {
        self.bind(DataSelector::Named(alias.into()), Column::Boolean(values))
    }

    /// Bind exact integer data without treating it as a unique observation map.
    pub fn id(self, alias: impl Into<String>, values: IntegerValues) -> Result<Self> {
        self.bind(DataSelector::Named(alias.into()), Column::Id(values))
    }

    /// Explicit identities on this parent input, before gathering.
    pub fn get_source_rows(&self) -> Option<&SourceRows> {
        self.ids.as_ref()
    }

    /// Set or replace the unique observation IDs before projecting.
    pub fn source_rows(mut self, rows: SourceRows) -> Result<Self> {
        self.align(rows.len(), "source_rows", true)?;
        self.ids = Some(rows);
        Ok(self)
    }

    /// Bind draw-attached named fields on a copy of this base input, preserving
    /// the base alignment and observation IDs.
    pub(crate) fn bind_fields(&self, fields: &[PanelField]) -> Result<Self> {
        let mut inputs = self.clone();
        inputs.count = Some(self.len());
        for field in fields {
            if !matches!(field.key, DataSelector::Named(_)) {
                return Err(Error::Data(
                    format!("panel draw requires a named field, got {:?}", field.key).into(),
                ));
            }
            inputs = inputs.bind(field.key.clone(), field.column.clone())?;
        }
        Ok(inputs)
    }

    pub(crate) fn bind(mut self, key: DataSelector, column: Column) -> Result<Self> {
        let (role, alias) = match key {
            DataSelector::Named(name) if !name.trim().is_empty() => (None, Some(name)),
            DataSelector::Role(role) if original_role_accepts(role, column.kind()) => {
                (Some(role), None)
            }
            _ => {
                return Err(Error::Data(
                    format!("invalid panel input {key:?} for {:?}", column.key()).into(),
                ))
            }
        };
        if self
            .columns
            .iter()
            .any(|b| b.role == role && b.alias == alias)
        {
            return Err(Error::Data(
                format!(
                    "duplicate panel input {:?}",
                    alias.as_deref().or_else(|| role.map(DataRole::as_str))
                )
                .into(),
            ));
        }
        self.align(
            column.len(),
            alias
                .as_deref()
                .unwrap_or_else(|| role.expect("fixed role").as_str()),
            false,
        )?;
        self.columns.push(Binding {
            role,
            alias,
            column,
        });
        Ok(self)
    }

    pub(crate) fn fields(&self) -> impl Iterator<Item = (DataSelector, &Column)> {
        self.columns.iter().map(|binding| {
            let key = match binding.role {
                Some(role) => DataSelector::Role(role),
                None => DataSelector::Named(binding.alias.clone().expect("named input")),
            };
            (key, &binding.column)
        })
    }

    pub(crate) fn columns(&self) -> impl Iterator<Item = (Option<DataRole>, &Column)> {
        self.columns
            .iter()
            .map(|binding| (binding.role, &binding.column))
    }

    /// Original rectangular selection for resolving additional row-scoped inputs.
    #[doc(hidden)]
    pub fn rectangle_source(&self) -> Option<&super::DataSourceInfo> {
        self.primary_values().map(NumericValues::get_source)
    }

    pub(crate) fn primary_values(&self) -> Option<&NumericValues> {
        let role = self.primary_role?;
        self.columns().find_map(|(key, column)| match column {
            Column::Numeric(values) if key == Some(role) => Some(values),
            _ => None,
        })
    }

    /// Number of aligned parent observations.
    pub fn len(&self) -> usize {
        self.count.unwrap_or(0)
    }

    /// Whether there are no observations.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Attach a constructor's independent X collection, on the common row domain.
    #[doc(hidden)]
    pub fn with_x_collection(
        self,
        origin: super::DataSourceInfo,
        columns: Vec<NumericValues>,
    ) -> Result<Self> {
        self.attach_collection(None, None, origin, columns, true)
    }

    /// Attach a complete, ordered capture for the host or one of its regions.
    #[doc(hidden)]
    pub fn with_collection(
        self,
        region: Option<&str>,
        requirement: Option<&crate::recipe::BindingRequirement>,
        origin: super::DataSourceInfo,
        columns: Vec<NumericValues>,
    ) -> Result<Self> {
        self.attach_collection(
            region,
            requirement,
            origin,
            columns,
            requirement.is_some_and(crate::recipe::BindingRequirement::paired_x),
        )
    }

    fn attach_collection(
        mut self,
        region: Option<&str>,
        requirement: Option<&crate::recipe::BindingRequirement>,
        origin: super::DataSourceInfo,
        columns: Vec<NumericValues>,
        paired_x: bool,
    ) -> Result<Self> {
        let [rows, width] = origin.selected_shape() else {
            return Err(Error::Data(
                "expected a rectangular panel collection".into(),
            ));
        };
        if *width != columns.len()
            || origin
                .selected_keys()
                .is_some_and(|keys| keys.len() != *width)
            || origin
                .selected_indices()
                .is_some_and(|indices| indices.len() != *width)
        {
            return Err(Error::Data(
                "panel collection width differs from its source".into(),
            ));
        }
        // Alignment is checked by PanelDraw::bind_inputs, once the actual
        // parent domain and the inner collection role are both known.
        self.count.get_or_insert(*rows);
        let columns = PanelCollection::with_collection_path(
            crate::recipe::collection::panel_columns(origin, columns)?,
            requirement,
        );
        let slot = match (region, paired_x) {
            (Some(name), x) => {
                &mut self.collections.regions.entry(name.to_owned()).or_default()[usize::from(x)]
            }
            (None, true) => &mut self.collections.paired_x,
            (None, false) => &mut self.collections.primary,
        };
        if !slot.columns.is_empty() {
            return Err(Error::Data(
                format!(
                    "duplicate collection for {}",
                    region.unwrap_or("panel draw")
                )
                .into(),
            ));
        }
        *slot = columns;
        Ok(self)
    }

    /// Move selected fields onto a single draw, leaving other draws unable
    /// to read them. Bindings here must all be named, without their own IDs.
    #[doc(hidden)]
    pub fn attach_to(self, mut draw: super::PanelDraw) -> Result<super::PanelDraw> {
        if self.ids.is_some() {
            return Err(Error::Data(
                "draw fields cannot replace the parent row IDs".into(),
            ));
        }
        if !self.collections.is_empty() {
            draw.collections = self.collections;
        }
        for binding in self.columns {
            let alias = binding
                .alias
                .ok_or_else(|| Error::Data("draw field requires a name".into()))?;
            draw.attach(DataSelector::Named(alias), binding.column);
        }
        Ok(draw)
    }

    /// Gather the specified logical slots once each, in the supplied order.
    /// Already projected columns retain their shared original row relation.
    pub fn project(&self, path: PanelPath, slots: &[usize]) -> Result<PanelData> {
        self.project_on(self, path, slots)
    }

    // Draw-specific fields are aligned *to* the parent. Derive row identity
    // from that parent only, including when it is itself a projection.
    pub(crate) fn project_on(
        &self,
        base: &Self,
        path: PanelPath,
        slots: &[usize],
    ) -> Result<PanelData> {
        let length = self.len();
        if let Some(&index) = slots.iter().find(|&&i| i >= length) {
            return Err(at_panel(
                Error::Data(Diagnostic::new(
                    DiagnosticKind::IndexOutOfBounds {
                        index: vec![index.into()],
                        shape: Some(vec![length]),
                    },
                    format!("observation slot {index} is outside {length} rows"),
                )),
                &path,
            ));
        }
        if !distinct_slots(slots)? {
            return Err(at_panel(
                Error::Data("duplicate panel observation slot".into()),
                &path,
            ));
        }
        let parent = PanelRows::common(base.columns.iter().map(|b| b.column.source().panel()));
        let rows = match (parent, &base.ids) {
            (Some(parent), None) => parent.select(slots)?,
            _ => source_arc(PanelRows {
                original_len: parent.map_or(Some(length), |p| p.original_len),
                original_ids: base.ids.clone(),
                alignment: base.alignment.clone(),
                slots: collect_source(slots.iter().map(|&i| Ok(parent.map_or(i, |p| p.slots[i]))))?
                    .into(),
                ids: base.ids.as_ref().map(|ids| ids.select(slots)).transpose()?,
            })?,
        };
        let mut panel =
            self.assemble(path, rows.clone(), |_, column| column.project(slots, &rows))?;
        if let Some(copies) = self.collection_copies {
            panel.collections.project(slots, Some(&rows), copies)?;
        }
        Ok(panel)
    }

    /// Source selections in the same order as the panel's binding table.
    /// Different interpretations of a column occupy separate positions.
    #[doc(hidden)]
    pub fn field_sources(
        &self,
    ) -> impl Iterator<Item = (&super::DataSourceInfo, crate::recipe::BindingValueType)> {
        use crate::recipe::BindingValueType as Type;
        self.columns().map(|(_, column)| {
            let kind = match column {
                Column::Numeric(_) => Type::Numeric,
                Column::Date(_) | Column::Instant(_) | Column::Duration(_) => Type::Key,
                Column::Category(_) | Column::Measures(_, _) => Type::Category,
                Column::TextValues(_) => Type::TextValues,
                Column::EstimateStatus(v) => v.binding_type(),
                Column::Boolean(_) => Type::Boolean,
                Column::Id(_) => Type::RecordId,
            };
            (column.source().info(), kind)
        })
    }

    /// Recover a frozen numeric field on its original row axis. The index
    /// is the position in field_sources, not a table column number.
    #[doc(hidden)]
    pub fn numeric_field(&self, index: usize) -> Result<NumericValues> {
        let Some(Column::Numeric(v)) = self.columns.get(index).map(|b| &b.column) else {
            return Err(Error::Data("expected a captured numeric field".into()));
        };
        if let Some(copies) = v.vector_source().row_repetition().filter(|&n| n > 1) {
            return v.select(&collect_source((0..v.len()).step_by(copies).map(Ok))?);
        }
        Ok(v.clone())
    }

    /// Actual field identities for each input column in binding order,
    /// without projecting any observations.
    #[doc(hidden)]
    pub fn field_keys(&self) -> impl ExactSizeIterator<Item = RawKey> + '_ {
        self.columns.iter().map(|binding| binding.column.key())
    }

    /// Projected fields for capturing a native constructor's declaration.
    /// The original fields stay on the draw. The inner recipe addresses this
    /// suffix of the panel table, regardless of the number of parent roles.
    #[doc(hidden)]
    pub fn constructor_data(&self, parent: Option<&Self>, schema_only: bool) -> Result<PanelData> {
        let Some(parent) = parent.filter(|p| !p.columns.is_empty()) else {
            return self.declaration_fields(0, schema_only);
        };
        let mut fields = parent.clone();
        for (key, column) in self.fields() {
            fields = fields.bind(key, column.clone())?;
        }
        fields.collections.clone_from(&self.collections);
        let mut data = fields.declaration_fields(parent.columns.len(), schema_only)?;
        // A composite constructor runs once on the declaration domain before
        // its recipe runs on each facet. Gather source rows without marking
        // the declaration itself as a mounted panel with fixed row slots.
        let copies = parent
            .rectangle_source()
            .map_or(1, |s| s.selected_shape()[1]);
        if !schema_only && copies > 1 {
            data.collections.project(&data.rows.slots, None, copies)?;
        }
        Ok(data)
    }

    fn declaration_fields(&self, inherited: usize, schema_only: bool) -> Result<PanelData> {
        let width = self.columns.len();
        let length = if schema_only { 0 } else { self.len() };
        let rows = source_arc(PanelRows {
            alignment: self.alignment.clone(),
            original_len: Some(length),
            original_ids: None,
            slots: collect_source((0..length).map(Ok))?.into(),
            ids: None,
        })?;
        let table = DataSourceRef::capture();
        self.assemble(PanelPath::root(), rows.clone(), |index, column| {
            let empty;
            let column = if schema_only {
                empty = column.project(&[], &rows)?;
                &empty
            } else {
                column
            };
            // Parent roles occupy the prefix; attached fields keep a stable
            // distance from the end if optional parent channels are added later.
            let offset = if index < inherited {
                isize::try_from(index)
            } else {
                isize::try_from(width - index).map(|n| -n)
            }
            .map_err(|_| Error::Data("panel field offset overflow".into()))?;
            let source = super::DataSourceInfo::selected(
                table.clone(),
                super::BindingSelector::index(offset),
                None,
                vec![index],
                vec![length, width],
                vec![length],
            );
            Ok(match column {
                Column::Numeric(v) => Column::Numeric(v.clone().with_source(source)?),
                Column::Date(v) => Column::Date(v.clone().retain(source, 1, None)?),
                Column::Instant(v) => Column::Instant(v.clone().retain(source, 1, None)?),
                Column::Duration(v) => Column::Duration(v.clone().retain(source, 1, None)?),
                Column::Category(v) => Column::Category(v.clone().with_source(source)?),
                Column::TextValues(v) => Column::TextValues(v.clone().with_source(source)?),
                Column::EstimateStatus(v) => {
                    Column::EstimateStatus(source_arc((**v).clone().retain(source, 1, None)?)?)
                }
                Column::Measures(v, _) => {
                    Column::Measures(Arc::clone(v), VectorSource::new(source))
                }
                Column::Boolean(v) => Column::Boolean(v.clone().with_source(source)?),
                Column::Id(v) => Column::Id(v.clone().with_source(source)?),
            })
        })
    }

    fn assemble(
        &self,
        path: PanelPath,
        rows: Arc<PanelRows>,
        mut project: impl FnMut(usize, &Column) -> Result<Column>,
    ) -> Result<PanelData> {
        let domain = DataDomainRef::panel(&path);
        let columns = collect_source(self.columns.iter().enumerate().map(|(index, b)| {
            let column = project(index, &b.column)?;
            let payload = match &column {
                Column::Numeric(v) => DataPayload::Numeric(v.clone()),
                Column::Date(v) => DataPayload::Date(v.clone()),
                Column::Instant(v) => DataPayload::Instant(v.clone()),
                Column::Duration(v) => DataPayload::Duration(v.clone()),
                Column::Category(v) => match v.key_values() {
                    KeyValues::Strings(values) => DataPayload::Category(values),
                    KeyValues::Raw(values) => DataPayload::RawKeys(values),
                },
                Column::Boolean(v) => DataPayload::Boolean(v.clone()),
                Column::TextValues(v) => DataPayload::TextValues(v.clone()),
                Column::EstimateStatus(v) => DataPayload::EstimateStatuses(v.shared_statuses()),
                Column::Measures(v, _) => DataPayload::Measures(Arc::clone(v)),
                Column::Id(v) => DataPayload::Integer(v.clone()),
            };
            let component = match &column {
                Column::Category(v) => DataComponentInfo::category(vec![], v),
                Column::TextValues(v) => DataComponentInfo::text_values(v),
                Column::EstimateStatus(v) => DataComponentInfo::statuses(v),
                _ => DataComponentInfo::captured_at(vec![], &payload)?,
            };
            let name = b
                .alias
                .as_deref()
                .or_else(|| component.name())
                .map(str::to_owned);
            let value = DataValue::bound(
                b.role,
                None,
                &InstanceId::new(),
                None,
                payload,
                Some(vec![rows.slots.len()]),
                name.as_deref(),
                vec![DataDomainInfo::bound(
                    domain.clone(),
                    rows.slots.len(),
                    rows.ids.as_ref(),
                    vec![component],
                )],
            );
            Ok((column, value))
        }))?;
        let (columns, values) = columns.into_iter().unzip();
        Ok(PanelData {
            collections: self.collections.clone(),
            path,
            rows,
            columns,
            values,
        })
    }
}

fn check_length(expected: usize, actual: usize, field: &str) -> Result<()> {
    if expected != actual {
        return Err(Error::Data(
            format!("panel input {field:?} has {actual} rows, expected {expected}").into(),
        ));
    }
    Ok(())
}

fn at_panel(error: Error, path: &PanelPath) -> Error {
    if let Error::Data(diagnostic) = error {
        let context = diagnostic
            .context()
            .clone()
            .with_operation(OperationPhase::Check)
            .with_panel(path.clone());
        Error::Data(
            diagnostic
                .with_context(context)
                .with_prefix(&format!("panel {path:?}")),
        )
    } else {
        error
    }
}

/// An immutable subprojection. Owned columns remain usable after the panel
/// and its parent inputs have gone away. No lookup accesses an external table.
#[derive(Debug, Clone)]
pub struct PanelData {
    path: PanelPath,
    rows: Arc<PanelRows>,
    columns: Vec<Column>,
    collections: PanelCollections,
    values: Vec<DataValue>,
}

impl PanelData {
    /// The constructor's ordered variables, separate from scalar fields.
    #[doc(hidden)]
    pub fn collection(&self) -> &[NumericValues] {
        &self.collections.primary.columns
    }

    pub(crate) fn paired_x(&self) -> &[NumericValues] {
        &self.collections.paired_x.columns
    }

    pub(crate) fn region_collection(&self, name: &str, paired_x: bool) -> Option<&PanelCollection> {
        let axis = &self.collections.regions.get(name)?[usize::from(paired_x)];
        (!axis.columns.is_empty()).then_some(axis)
    }

    /// Supply a composite constructor's region with its own projected columns.
    #[doc(hidden)]
    pub fn regional_draw(&self, name: &str, mut draw: super::PanelDraw) -> super::PanelDraw {
        if let Some(columns) = self.region_collection(name, true) {
            draw.collections.paired_x.clone_from(columns);
        }
        if let Some(columns) = self.region_collection(name, false) {
            draw.collections.primary.clone_from(columns);
        }
        draw
    }

    pub(crate) fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Actual target of this projection.
    pub fn path(&self) -> &PanelPath {
        &self.path
    }

    /// Original aligned observation slots in projection order.
    pub fn slots(&self) -> &[usize] {
        &self.rows.slots
    }

    /// Projected unique row IDs, when bound.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.rows.ids.as_ref()
    }

    /// Number of selected observations, including unavailable values.
    pub fn len(&self) -> usize {
        self.rows.slots.len()
    }

    /// Whether this projection is empty.
    pub fn is_empty(&self) -> bool {
        self.rows.slots.is_empty()
    }

    /// Discover the declared roles and aliases in binding order.
    pub fn data_roles(&self) -> impl ExactSizeIterator<Item = &DataRoleInfo> {
        self.values.iter().map(DataValue::info)
    }

    /// Read a declared role, alias or actual binding reference.
    pub fn values(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        select_value(&self.values, selector.into()).map_err(|e| at_panel(e, &self.path))
    }

    pub(crate) fn column(&self, selector: DataSelector) -> Result<(&Column, &DataValue)> {
        let value = self.values(selector)?;
        let index = self
            .values
            .iter()
            .position(|v| v.info().reference() == value.info().reference())
            .expect("selected binding");
        Ok((&self.columns[index], &self.values[index]))
    }

    /// Original field identity, independent of the local alias.
    pub fn key(&self, selector: impl Into<DataSelector>) -> Result<RawKey> {
        Ok(self.column(selector.into())?.0.key())
    }

    /// Read a numeric field or positional role.
    pub fn numeric(&self, selector: impl Into<DataSelector>) -> Result<NumericValues> {
        self.values(selector)?
            .numeric()
            .map_err(|e| at_panel(e, &self.path))
    }

    /// Read a categorical field or role, retaining its original key dictionary.
    pub fn category(&self, selector: impl Into<DataSelector>) -> Result<CategoryValues> {
        let (column, value) = self.column(selector.into())?;
        match column {
            Column::Category(v) => Ok(v.clone()),
            _ => value.category().map_err(|e| at_panel(e, &self.path)),
        }
    }

    /// Reuse an explicit estimate status with its original input and mapping.
    pub fn estimate_status(
        &self,
        selector: impl Into<DataSelector>,
    ) -> Result<EstimateStatusBinding> {
        let (column, value) = self.column(selector.into())?;
        match column {
            Column::EstimateStatus(v) => Ok((**v).clone()),
            _ => Err(at_panel(
                value.incompatible(DataValueType::EstimateStatuses),
                &self.path,
            )),
        }
    }

    /// Read a nullable Boolean field.
    pub fn boolean(&self, selector: impl Into<DataSelector>) -> Result<BooleanValues> {
        self.values(selector)?
            .boolean()
            .map_err(|e| at_panel(e, &self.path))
    }

    /// Read waterfall stage measures.
    pub fn measures(
        &self,
        selector: impl Into<DataSelector>,
    ) -> Result<Vec<super::WaterfallMeasure>> {
        self.values(selector)?
            .measures()
            .map(<[super::WaterfallMeasure]>::to_vec)
            .map_err(|e| at_panel(e, &self.path))
    }

    /// Read an exact integer field.
    pub fn id(&self, selector: impl Into<DataSelector>) -> Result<IntegerValues> {
        let value = self.values(selector)?;
        match value.value() {
            DataPayload::Integer(v) => Ok(v.clone()),
            _ => Err(at_panel(
                value.incompatible(DataValueType::Integer),
                &self.path,
            )),
        }
    }

    /// Read a numeric horizontal variable. For temporal axes use `values(DataRole::X)?.axis()?`.
    pub fn x(&self) -> Result<NumericValues> {
        self.numeric(DataRole::X)
    }
    /// Read a numeric vertical variable. For temporal axes use `values(DataRole::Y)?.axis()?`.
    pub fn y(&self) -> Result<NumericValues> {
        self.numeric(DataRole::Y)
    }
    /// Read the bound univariate variable.
    pub fn value(&self) -> Result<NumericValues> {
        self.numeric(DataRole::Value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_slots_are_not_repeated_rows_or_cycled_fields() -> Result<()> {
        use super::super::DataSourceInfo;
        let path = PanelPath::root().facet("north");
        let inputs = PanelInputs::new()
            .numeric(
                DataRole::X,
                NumericValues::new("day", [1., 1., 2., 2.])
                    .with_repeated_source(DataSourceInfo::direct(vec![2]), 2)?,
            )?
            .category(
                "x",
                CategoryValues::new("site", ["a", "b", "a", "b"])?
                    .with_cycled_source(DataSourceInfo::direct(vec![2]))?,
            )?
            .boolean(
                "ok",
                BooleanValues::nullable("checked", [None, Some(true), None, Some(false)]),
            )?
            .source_rows(SourceRows::new([10, 11, 12, usize::MAX])?)?;
        let panel = inputs.project(path.clone(), &[3, 0, 2])?;
        assert_eq!(panel.slots(), &[3, 0, 2]);
        assert_eq!(
            panel.source_rows().unwrap().as_slice(),
            &[usize::MAX, 10, 12]
        );
        assert_eq!(panel.x()?.source_slot(2), Some(1));
        assert_eq!(panel.category("x")?.source_slot(2), Some(0));
        assert_eq!(panel.key("x")?, RawKey::from("site"));
        assert_eq!(
            panel.boolean("ok")?.iter().collect::<Vec<_>>(),
            [Some(false), None, None]
        );
        let Error::Data(missing) = panel.category("site").unwrap_err() else {
            panic!()
        };
        assert_eq!(missing.context().panel(), Some(&path));
        assert_eq!(missing.context().binding(), Some(&RawKey::from("site")));
        Ok(())
    }
}
