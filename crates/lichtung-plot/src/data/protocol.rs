//! Owning role, domain and original-member queries.

use std::sync::Arc;

use super::{
    binding::VectorSource, ArrayValueType, AxisValues, BindingGeneration, BindingSelector,
    DataPayload, DataRole, DataSourceInfo, DataSourceRef, DataValueType, EstimateStatusBinding,
    InstanceId, KeyValues, RawKey, RawKeyValues, SourceRows,
};
use crate::{
    elements::ElementRef,
    errors::{Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase},
    plots::PlotKind,
    BooleanValues, CategoryValues, Error, NumericValues, Result,
};

/// Select a fixed role, an explicitly named input, or an actual bound reference.
#[derive(Debug, Clone)]
#[allow(
    clippy::large_enum_variant,
    reason = "DataSelector is a short-lived lookup selector passed into data readback methods"
)]
pub enum DataSelector {
    /// A fixed native role.
    Role(DataRole),
    /// An explicitly declared open input name.
    Named(String),
    /// The actual declaration and binding identity.
    Reference(DataRoleRef),
}

impl From<DataRole> for DataSelector {
    fn from(role: DataRole) -> Self {
        Self::Role(role)
    }
}
impl From<DataRoleRef> for DataSelector {
    fn from(reference: DataRoleRef) -> Self {
        Self::Reference(reference)
    }
}
impl From<&DataRoleRef> for DataSelector {
    fn from(reference: &DataRoleRef) -> Self {
        Self::Reference(reference.clone())
    }
}
impl From<&str> for DataSelector {
    fn from(name: &str) -> Self {
        Self::Named(name.to_owned())
    }
}
impl From<String> for DataSelector {
    fn from(name: String) -> Self {
        Self::Named(name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DomainSlot {
    Observations,
    Segments,
    DependenceGrid,
    DependenceRows,
    DependenceAverage,
    DependenceRug,
    HistogramBins,
    EvaluationGrid,
    HistogramKde,
    HistogramRug,
    RaincloudSummary,
    RaincloudDensity,
    RaincloudPoints,
    IntervalLevels,
    IntervalCells,
    IntervalWide,
    IntervalRecords,
    BoundaryKeys,
    SetKeys,
    SetEntries,
    BoxSummary,
    BoxSummaryOutliers,
    LetterValueCenters,
    LetterValueLayers,
    LetterValueOutliers,
    ProfileCurves,
    ProfileSummaries,
    ProfileOutliers,
    ProfileObservations,
    ProfileCounts,
    ProfileMeans,
    ProfileExtrema,
    ProfileQuantiles,
    Cells(DataRole),
    Alpha(DataRole),
    Variable(DataRole, usize),
    IndicatorValue,
    IndicatorReference,
    IndicatorDelta,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum DomainIdentity {
    Panel {
        path: crate::layout::PanelPath,
        identity: InstanceId,
    },
    Bound {
        owner: ElementRef,
        slot: DomainSlot,
        group: Option<Arc<super::GroupKey>>,
        revision: InstanceId,
    },
    Scientific {
        owner: ElementRef,
        group: Option<super::GroupKey>,
        identity: InstanceId,
    },
    Source {
        capture: DataSourceRef,
        coordinate: SourceCoordinate,
        row_identity: Option<InstanceId>,
    },
    Standalone(InstanceId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SourceCoordinate {
    Rows,
    Fields,
    Array,
}

/// The actual identity of a member domain; independent of its length and role.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DataDomainRef(DomainIdentity);

impl DataDomainRef {
    pub(super) fn panel(path: &crate::layout::PanelPath) -> Self {
        Self(DomainIdentity::Panel {
            path: path.clone(),
            identity: InstanceId::new(),
        })
    }

    pub(crate) fn bound(owner: &ElementRef, slot: DomainSlot, revision: &InstanceId) -> Self {
        Self(DomainIdentity::Bound {
            owner: owner.clone(),
            slot,
            group: None,
            revision: revision.clone(),
        })
    }

    pub(crate) fn scientific(owner: &ElementRef, group: Option<&super::GroupKey>) -> Self {
        Self(DomainIdentity::Scientific {
            owner: owner.clone(),
            group: group.cloned(),
            identity: InstanceId::new(),
        })
    }

    pub(crate) fn in_group(mut self, key: &super::RawKey) -> Self {
        if let DomainIdentity::Bound { group, .. } = &mut self.0 {
            *group = Some(Arc::new(super::GroupKey::single(key.clone())));
        }
        self
    }

    pub(crate) fn standalone(identity: InstanceId) -> Self {
        Self(DomainIdentity::Standalone(identity))
    }

    /// Actual group associated with an independent input or result domain.
    pub fn group_key(&self) -> Option<&super::GroupKey> {
        match &self.0 {
            DomainIdentity::Bound { group, .. } => group.as_deref(),
            DomainIdentity::Scientific { group, .. } => group.as_ref(),
            _ => None,
        }
    }

    fn same_position(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (
                DomainIdentity::Bound { owner, slot, .. },
                DomainIdentity::Bound {
                    owner: other_owner,
                    slot: other_slot,
                    ..
                },
            ) => {
                owner == other_owner && slot == other_slot && self.group_key() == other.group_key()
            }
            _ => self == other,
        }
    }

    /// The actual declaring layer, absent for an independent original source.
    pub fn owner(&self) -> Option<&ElementRef> {
        match &self.0 {
            DomainIdentity::Bound { owner, .. } | DomainIdentity::Scientific { owner, .. } => {
                Some(owner)
            }
            DomainIdentity::Source { .. }
            | DomainIdentity::Panel { .. }
            | DomainIdentity::Standalone(_) => None,
        }
    }
}

// A standalone vector has no enclosing layer that can retain its data.
// Its identity, like a role binding's, is the revision, never the samples.
#[derive(Debug, Clone)]
struct RoleBinding {
    revision: InstanceId,
    direct: Option<Arc<AxisValues>>,
}

impl PartialEq for RoleBinding {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
    }
}
impl Eq for RoleBinding {}
impl std::hash::Hash for RoleBinding {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.revision.hash(state);
    }
}

/// A reference to the actual bound instance of an input role.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DataRoleRef {
    role: Option<DataRole>,
    owner: Option<ElementRef>,
    binding: RoleBinding,
    domain: Option<DataDomainRef>,
}

impl DataRoleRef {
    pub(crate) fn same_binding(&self, other: &Self) -> bool {
        self.binding == other.binding
            && self.role == other.role
            && self.group_key() == other.group_key()
            && self.owner().map(ElementRef::instance) == other.owner().map(ElementRef::instance)
    }

    pub(crate) fn direct(values: AxisValues) -> Self {
        let revision = InstanceId::new();
        let component = DataComponentInfo::position(Vec::new(), &values);
        let domain = component.sources().first().map(|source| {
            DataDomainRef(DomainIdentity::Source {
                capture: source.reference().clone(),
                coordinate: SourceCoordinate::Rows,
                row_identity: Some(revision.clone()),
            })
        });
        Self {
            role: None,
            owner: None,
            binding: RoleBinding {
                revision,
                direct: Some(Arc::new(values)),
            },
            domain,
        }
    }

    pub(crate) fn direct_axis(&self) -> Option<&AxisValues> {
        self.binding.direct.as_deref()
    }

    pub(crate) fn direct_value(&self) -> Option<DataValue> {
        let values = self.direct_axis()?;
        let payload = match values {
            AxisValues::Category(v) => match v.key_values() {
                KeyValues::Strings(v) => DataPayload::Category(v),
                KeyValues::Raw(v) => DataPayload::RawKeys(v),
            },
            AxisValues::Numeric(v) => DataPayload::Numeric(v.clone()),
            AxisValues::Keys(v) => DataPayload::RawKeys(v.clone()),
            AxisValues::Date(v) => DataPayload::Date(v.clone()),
            AxisValues::Instant(v) => DataPayload::Instant(v.clone()),
            AxisValues::Duration(v) => DataPayload::Duration(v.clone()),
        };
        let domains = self
            .domain
            .iter()
            .map(|domain| {
                DataDomainInfo::bound(
                    domain.clone(),
                    values.len(),
                    None,
                    vec![DataComponentInfo::position(vec![], values)],
                )
            })
            .collect();
        let mut value = DataValue::bound(
            None,
            None,
            &self.binding.revision,
            None,
            payload,
            Some(vec![values.len()]),
            Some(values.name()),
            domains,
        );
        value.info.reference = self.clone();
        Some(value)
    }

    /// The fixed role of this declaration.
    pub fn role(&self) -> Option<DataRole> {
        self.role
    }

    /// Its actual owning layer.
    pub fn owner(&self) -> Option<&ElementRef> {
        self.owner.as_ref()
    }

    fn context(&self) -> ErrorContext {
        let mut context = ErrorContext::new().with_operation(OperationPhase::Check);
        if let Some(owner) = self.owner() {
            context = context.with_element(owner.clone());
        }
        if let Some(role) = self.role {
            context = context.with_role(role);
        }
        if let Some(DataDomainRef(DomainIdentity::Panel { path, .. })) = self.domain() {
            context = context.with_panel(path.clone());
        }
        context
    }

    /// Original group key of a role bound in an independent series.
    pub fn group_key(&self) -> Option<&super::GroupKey> {
        self.domain()?.group_key()
    }

    /// Its unique domain, if there is one.
    pub fn domain(&self) -> Option<&DataDomainRef> {
        self.domain.as_ref()
    }
}

/// The actual native axis-value type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisValueType {
    /// Numeric input.
    Numeric,
    /// String categories.
    Category,
    /// Complete raw category keys.
    Keys,
    /// Exact dates.
    Date,
    /// Exact instants.
    Instant,
    /// Exact elapsed durations.
    Duration,
}

impl DataPayload {
    pub(crate) fn as_axis(&self) -> Option<AxisValues> {
        match self {
            DataPayload::Axis(values) => Some(values.clone()),
            DataPayload::Numeric(values) => Some(AxisValues::Numeric(values.clone())),
            DataPayload::Category(values) => Some(AxisValues::Category(values.clone())),
            DataPayload::RawKeys(values) => Some(AxisValues::Keys(values.clone())),
            DataPayload::Date(values) => Some(AxisValues::Date(values.clone())),
            DataPayload::Instant(values) => Some(AxisValues::Instant(values.clone())),
            DataPayload::Duration(values) => Some(AxisValues::Duration(values.clone())),
            _ => None,
        }
    }
}

fn payload_axis_type(value: &DataPayload) -> Option<AxisValueType> {
    match value {
        DataPayload::Axis(AxisValues::Numeric(_)) => Some(AxisValueType::Numeric),
        DataPayload::Axis(AxisValues::Category(_)) => Some(AxisValueType::Category),
        DataPayload::Axis(AxisValues::Keys(_)) => Some(AxisValueType::Keys),
        DataPayload::Axis(AxisValues::Date(_)) | DataPayload::Date(_) => Some(AxisValueType::Date),
        DataPayload::Axis(AxisValues::Instant(_)) | DataPayload::Instant(_) => {
            Some(AxisValueType::Instant)
        }
        DataPayload::Axis(AxisValues::Duration(_)) | DataPayload::Duration(_) => {
            Some(AxisValueType::Duration)
        }
        _ => None,
    }
}

/// A step through a real native composite field.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ComponentPathPart {
    /// A native field.
    Field(String),
    /// A collection position.
    Index(usize),
    /// A complete native key.
    Key(RawKey),
}

impl From<&str> for ComponentPathPart {
    fn from(field: &str) -> Self {
        Self::Field(field.to_owned())
    }
}

#[derive(Debug, Clone)]
struct SourceRelation {
    source: VectorSource,
    field: Option<RawKey>,
    length: usize,
}

/// Description of an actual native component and its captured relation.
#[derive(Debug, Clone)]
pub struct DataComponentInfo {
    path: Arc<[ComponentPathPart]>,
    name: Option<String>,
    value_type: DataValueType,
    array_type: Option<ArrayValueType>,
    axis_type: Option<AxisValueType>,
    cf_reference: Option<super::CfTimeReference>,
    shape: Arc<[usize]>,
    nullable: bool,
    has_nulls: bool,
    relation: Option<SourceRelation>,
    unit: Option<Arc<crate::units::Unit>>,
}

impl DataComponentInfo {
    #[expect(
        clippy::too_many_arguments,
        reason = "construct one complete actual column description and relation"
    )]
    fn vector(
        path: Vec<ComponentPathPart>,
        name: Option<&str>,
        value_type: DataValueType,
        source: &VectorSource,
        field: Option<&RawKey>,
        length: usize,
        nullable: bool,
        has_nulls: bool,
    ) -> Self {
        Self {
            path: path.into(),
            name: name.map(str::to_owned),
            value_type,
            array_type: None,
            axis_type: None,
            cf_reference: None,
            shape: Arc::from([length]),
            nullable,
            has_nulls,
            unit: None,
            relation: Some(SourceRelation {
                source: source.clone(),
                field: field.cloned(),
                length,
            }),
        }
    }

    /// Original scientific unit of this field, if supplied.
    pub fn unit(&self) -> Option<&crate::units::Unit> {
        self.unit.as_deref()
    }

    pub(crate) fn with_unit(mut self, unit: Option<crate::units::Unit>) -> Self {
        self.unit = unit.map(Arc::new);
        self
    }

    pub(crate) fn axis_scalar(
        path: Vec<ComponentPathPart>,
        value: &crate::coordinates::AxisValue,
        unit: Option<&crate::units::Unit>,
    ) -> Self {
        let (value_type, axis_type) = match value {
            crate::coordinates::AxisValue::Numeric(_) => {
                (DataValueType::Numeric, Some(AxisValueType::Numeric))
            }
            crate::coordinates::AxisValue::Date(_) => {
                (DataValueType::Date, Some(AxisValueType::Date))
            }
            crate::coordinates::AxisValue::Instant(_) => {
                (DataValueType::Instant, Some(AxisValueType::Instant))
            }
            crate::coordinates::AxisValue::Duration(_) => {
                (DataValueType::Duration, Some(AxisValueType::Duration))
            }
        };
        Self {
            path: path.into(),
            name: None,
            value_type,
            array_type: None,
            axis_type,
            cf_reference: None,
            shape: Arc::from([]),
            nullable: false,
            has_nulls: false,
            relation: None,
            unit: unit.cloned().map(Arc::new),
        }
    }

    pub(crate) fn numeric_scalar(
        path: Vec<ComponentPathPart>,
        unit: Option<&crate::units::Unit>,
    ) -> Self {
        Self {
            path: path.into(),
            name: None,
            value_type: DataValueType::NumericScalar,
            array_type: None,
            axis_type: None,
            cf_reference: None,
            shape: Arc::from([]),
            nullable: false,
            has_nulls: false,
            relation: None,
            unit: unit.cloned().map(Arc::new),
        }
    }

    pub(crate) fn integer_scalar(
        path: Vec<ComponentPathPart>,
        unit: Option<&crate::units::Unit>,
    ) -> Self {
        Self {
            path: path.into(),
            name: None,
            value_type: DataValueType::IntegerScalar,
            array_type: None,
            axis_type: None,
            cf_reference: None,
            shape: Arc::from([]),
            nullable: false,
            has_nulls: false,
            relation: None,
            unit: unit.cloned().map(Arc::new),
        }
    }

    pub(crate) fn boolean_scalar(path: Vec<ComponentPathPart>) -> Self {
        Self {
            path: path.into(),
            name: None,
            value_type: DataValueType::Boolean,
            array_type: None,
            axis_type: None,
            cf_reference: None,
            shape: Arc::from([]),
            nullable: false,
            has_nulls: false,
            relation: None,
            unit: None,
        }
    }

    pub(super) fn group_column(path: Vec<ComponentPathPart>, values: &AxisValues) -> Self {
        let mut info = Self::position(path, values);
        info.value_type = DataValueType::Axis;
        info.axis_type = payload_axis_type(&DataPayload::Axis(values.clone()));
        info
    }

    pub(crate) fn position(path: Vec<ComponentPathPart>, values: &AxisValues) -> Self {
        match values {
            AxisValues::Numeric(values) => Self::numeric(path, values),
            AxisValues::Category(values) => match values.key_values() {
                KeyValues::Strings(_) => Self::category(path, values),
                KeyValues::Raw(keys) => Self::raw_keys(path, &keys, values.field_key()),
            },
            AxisValues::Keys(values) => Self::raw_keys(path, values, None),
            AxisValues::Date(values) => Self::date(path, values),
            AxisValues::Instant(values) => Self::instant(path, values),
            AxisValues::Duration(values) => Self::duration(path, values),
        }
    }

    pub(crate) fn numeric(path: Vec<ComponentPathPart>, values: &NumericValues) -> Self {
        let mut info = Self::vector(
            path,
            Some(values.name()),
            DataValueType::Numeric,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.has_nulls(),
        );
        info.unit = values.get_unit().cloned().map(Arc::new);
        info
    }

    pub(crate) fn wide_bound(
        path: Vec<ComponentPathPart>,
        name: &str,
        field: Option<&RawKey>,
        source: &VectorSource,
        length: usize,
        has_nulls: bool,
        unit: Option<&crate::units::Unit>,
    ) -> Self {
        let mut info = Self::vector(
            path,
            Some(name),
            DataValueType::Numeric,
            source,
            field,
            length,
            true,
            has_nulls,
        );
        info.unit = unit.cloned().map(Arc::new);
        info
    }

    pub(crate) fn ndarray_2d(
        path: Vec<ComponentPathPart>,
        name: Option<&str>,
        array: &super::NdArray<f64, 2>,
        source: &VectorSource,
        unit: Option<&crate::units::Unit>,
    ) -> Self {
        let shape = array.shape();
        let has_nulls = array.has_nulls();
        let source = source.clone();
        Self {
            path: path.into(),
            name: name.map(str::to_owned),
            value_type: DataValueType::Array,
            array_type: Some(array.array_type()),
            axis_type: None,
            cf_reference: None,
            shape: Arc::from(shape),
            nullable: true,
            has_nulls,
            unit: unit.cloned().map(Arc::new),
            relation: Some(SourceRelation {
                source,
                field: None,
                length: array.len(),
            }),
        }
    }

    pub(crate) fn text_values(values: &super::TextValues) -> Self {
        Self::vector(
            vec![],
            Some(values.name()),
            DataValueType::TextValues,
            &values.source,
            values.field_key(),
            values.len(),
            true,
            values.iter().any(|v| v.is_none()),
        )
    }

    pub(crate) fn category(path: Vec<ComponentPathPart>, values: &CategoryValues) -> Self {
        let field = values.field_key();
        match values.key_values() {
            KeyValues::Strings(values) => Self::vector(
                path,
                Some(values.original_name()),
                DataValueType::Category,
                values.vector_source(),
                field,
                values.len(),
                true,
                values.has_nulls(),
            ),
            KeyValues::Raw(values) => Self::raw_keys(path, &values, field),
        }
    }

    pub(crate) fn raw_keys(
        path: Vec<ComponentPathPart>,
        values: &RawKeyValues,
        field: Option<&RawKey>,
    ) -> Self {
        Self::vector(
            path,
            Some(values.name()),
            DataValueType::RawKeys,
            values.vector_source(),
            field,
            values.len(),
            true,
            values.has_nulls(),
        )
    }

    pub(crate) fn date(path: Vec<ComponentPathPart>, values: &super::DateValues) -> Self {
        let mut info = Self::vector(
            path,
            Some(values.name()),
            DataValueType::Date,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.has_nulls(),
        );
        info.axis_type = Some(AxisValueType::Date);
        info
    }

    pub(crate) fn instant(path: Vec<ComponentPathPart>, values: &super::TimeValues) -> Self {
        let mut info = Self::vector(
            path,
            Some(values.name()),
            DataValueType::Instant,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.has_nulls(),
        );
        info.axis_type = Some(AxisValueType::Instant);
        info.cf_reference = values.cf_reference().cloned();
        info
    }

    pub(crate) fn duration(path: Vec<ComponentPathPart>, values: &super::DurationValues) -> Self {
        let mut info = Self::vector(
            path,
            Some(values.name()),
            DataValueType::Duration,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.has_nulls(),
        );
        info.axis_type = Some(AxisValueType::Duration);
        info
    }

    pub(crate) fn integer(path: Vec<ComponentPathPart>, values: &super::IntegerValues) -> Self {
        Self::vector(
            path,
            Some(values.name()),
            DataValueType::Integer,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.iter().any(|value| value.is_none()),
        )
    }
    pub(crate) fn boolean(path: Vec<ComponentPathPart>, values: &BooleanValues) -> Self {
        Self::vector(
            path,
            Some(values.name()),
            DataValueType::Boolean,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.has_nulls(),
        )
    }

    pub(crate) fn observation_matrix(
        path: Vec<ComponentPathPart>,
        flags: &super::NdArray<bool, 2>,
    ) -> Self {
        let [n, cols] = flags.shape();
        let has_nulls = (0..n).any(|r| (0..cols).any(|c| flags.get([r, c]) == Some(None)));
        Self {
            path: path.into(),
            name: Some("indicators".to_owned()),
            value_type: DataValueType::Array,
            array_type: Some(super::ArrayValues::BoolD2(flags.clone()).array_type()),
            axis_type: None,
            cf_reference: None,
            shape: Arc::from([n, cols]),
            nullable: true,
            has_nulls,
            unit: None,
            relation: Some(SourceRelation {
                source: VectorSource::direct(n),
                field: None,
                length: n,
            }),
        }
    }

    pub(crate) fn statuses(binding: &EstimateStatusBinding) -> Self {
        if let Some(values) = binding.get_boolean() {
            return Self::boolean(vec!["get_boolean".into()], values);
        }
        if let Some((values, _)) = binding.get_categorical() {
            return Self::category(
                vec!["get_categorical".into(), ComponentPathPart::Index(0)],
                values,
            );
        }
        Self::vector(
            vec![],
            None,
            DataValueType::EstimateStatuses,
            binding.vector_source(),
            binding.field().0,
            binding.statuses().len(),
            false,
            false,
        )
    }

    pub(crate) fn with_source_from(mut self, other: Self) -> Self {
        self.name = other.name;
        self.relation = other.relation;
        self
    }

    pub(crate) fn scientific(name: &str, value: &DataPayload) -> Result<Self> {
        Self::scientific_at(
            vec![ComponentPathPart::Field(super::source::copy_source_string(
                name,
            )?)],
            value,
        )
    }

    pub(crate) fn scientific_at(path: Vec<ComponentPathPart>, value: &DataPayload) -> Result<Self> {
        let mut component = Self::captured_at(path, value)?;
        // Newly computed results are not independently supplied native columns.
        component.relation = None;
        Ok(component)
    }

    /// Describe an actual original input column retained in a scientific result.
    pub(crate) fn captured(name: &str, value: &DataPayload) -> Result<Self> {
        Self::captured_at(
            vec![ComponentPathPart::Field(super::source::copy_source_string(
                name,
            )?)],
            value,
        )
    }

    fn unbound(
        path: Vec<ComponentPathPart>,
        value_type: DataValueType,
        shape: Arc<[usize]>,
    ) -> Self {
        Self {
            path: path.into(),
            name: None,
            value_type,
            array_type: None,
            axis_type: None,
            cf_reference: None,
            shape,
            nullable: false,
            has_nulls: false,
            relation: None,
            unit: None,
        }
    }

    pub(crate) fn captured_at(path: Vec<ComponentPathPart>, value: &DataPayload) -> Result<Self> {
        let mut component = match value {
            DataPayload::NumericScalar(_) => Self::numeric_scalar(path, None),
            DataPayload::IntegerScalar(_) => Self::integer_scalar(path, None),
            DataPayload::Numeric(values) => Self::numeric(path, values),
            DataPayload::Date(values) => Self::date(path, values),
            DataPayload::Instant(values) => Self::instant(path, values),
            DataPayload::Duration(values) => Self::duration(path, values),
            DataPayload::Category(values) => Self::category(path, values),
            DataPayload::RawKeys(values) => Self::raw_keys(path, values, None),
            DataPayload::Boolean(values) => Self::boolean(path, values),
            DataPayload::Integer(values) => Self::integer(path, values),
            DataPayload::Axis(values) => match values {
                AxisValues::Numeric(values) => Self::numeric(path, values),
                AxisValues::Category(values) => Self::category(path, values),
                AxisValues::Keys(values) => Self::raw_keys(path, values, None),
                AxisValues::Date(values) => Self::date(path, values),
                AxisValues::Instant(values) => Self::instant(path, values),
                AxisValues::Duration(values) => Self::duration(path, values),
            },
            DataPayload::Array(array) => Self {
                array_type: Some(array.array_type()),
                nullable: true,
                ..Self::unbound(path, value.value_type(), array.shape().into())
            },
            DataPayload::EstimateStatuses(statuses) => {
                Self::unbound(path, value.value_type(), Arc::from([statuses.len()]))
            }
            DataPayload::Colors(colors) => {
                Self::unbound(path, value.value_type(), Arc::from([colors.len()]))
            }
            DataPayload::Measures(measures) => {
                Self::unbound(path, value.value_type(), Arc::from([measures.len()]))
            }
            DataPayload::IntervalBands(bands) => Self {
                nullable: true,
                has_nulls: bands.has_nulls(),
                unit: bands.get_unit().cloned().map(Arc::new),
                ..Self::unbound(
                    path,
                    value.value_type(),
                    Arc::from([bands.level_count(), bands.len()]),
                )
            },
            DataPayload::Geometry2D(geometry) => Self {
                path: path.into(),
                name: None,
                value_type: DataValueType::Geometry2D,
                array_type: None,
                axis_type: None,
                cf_reference: None,
                shape: Arc::from([geometry.len()]),
                nullable: false,
                has_nulls: false,
                relation: None,
                unit: geometry.get_unit().cloned().map(Arc::new),
            },
            DataPayload::SetMembership(membership) => Self {
                path: path.into(),
                name: None,
                value_type: DataValueType::SetMembership,
                array_type: None,
                axis_type: None,
                cf_reference: None,
                shape: membership.get_indicators().map_or_else(
                    || Arc::from([membership.entry_count().unwrap_or(0)]),
                    |f| Arc::from(f.shape()),
                ),
                nullable: membership.get_indicators().is_some(),
                has_nulls: membership
                    .get_indicators()
                    .is_some_and(super::NdArray::has_nulls),
                relation: None,
                unit: membership.get_unit().cloned().map(Arc::new),
            },
            DataPayload::ErrorArms(arms) => Self {
                path: path.into(),
                name: None,
                value_type: DataValueType::ErrorArms,
                array_type: None,
                axis_type: None,
                cf_reference: None,
                shape: arms
                    .first_vector_len()
                    .map_or_else(|| Arc::from([]), |len| Arc::from([len])),
                nullable: true,
                has_nulls: false,
                relation: None,
                unit: arms.unique_unit().cloned().map(Arc::new),
            },
            _ => return Err(Error::Render("unsupported scientific field payload".into())),
        };
        component.value_type = value.value_type();
        component.axis_type = payload_axis_type(value);
        Ok(component)
    }

    /// Proven direct supply is identified by its actual original source
    /// selection appearing in the result relation, never by vector length.
    pub(crate) fn scientific_with_members(
        name: &str,
        value: &DataPayload,
        members: &[Option<SourceMembers>],
    ) -> Result<Self> {
        let mut component = Self::captured(name, value)?;
        if let Some(source) = component
            .relation
            .as_ref()
            .map(|relation| relation.source.info())
        {
            let mut supplied = false;
            for entries in members.iter().flatten() {
                crate::operation::check()?;
                if entries
                    .entries()
                    .iter()
                    .any(|entry| entry.source() == source)
                {
                    supplied = true;
                    break;
                }
            }
            if !supplied {
                component.relation = None;
            }
        }
        Ok(component)
    }

    /// The actual native getter path.
    pub fn path(&self) -> &[ComponentPathPart] {
        &self.path
    }
    /// Original native column name, if present.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    /// The actual native value type.
    pub fn value_type(&self) -> Option<DataValueType> {
        Some(self.value_type)
    }
    /// Array type, when the component itself is an array.
    pub fn array_type(&self) -> Option<ArrayValueType> {
        self.array_type
    }
    /// Axis type, when the component itself is an axis.
    pub fn axis_type(&self) -> Option<AxisValueType> {
        self.axis_type
    }
    /// Validated CF reference of this instant column, if present.
    pub fn cf_reference(&self) -> Option<&super::CfTimeReference> {
        self.cf_reference.as_ref()
    }
    /// Actual value shape.
    pub fn shape(&self) -> Option<&[usize]> {
        Some(&self.shape)
    }
    /// Whether this value representation supports missing slots.
    pub fn nullable(&self) -> bool {
        self.nullable
    }
    /// Whether actual slots are missing.
    pub fn has_nulls(&self) -> bool {
        self.has_nulls
    }
    /// Actual captured source selections of this component.
    pub fn sources(&self) -> &[DataSourceInfo] {
        self.relation
            .as_ref()
            .map_or(&[], |relation| std::slice::from_ref(relation.source.info()))
    }
}

/// An actual original alignment domain and the role's components in it.
#[derive(Debug, Clone)]
pub struct DataDomainInfo {
    reference: DataDomainRef,
    shape: Arc<[usize]>,
    keys: Option<RawKeyValues>,
    source_rows: Option<SourceRows>,
    components: Arc<[DataComponentInfo]>,
}

impl DataDomainInfo {
    pub(crate) fn scalar(reference: DataDomainRef, component: DataComponentInfo) -> Self {
        Self {
            reference,
            shape: Arc::from([]),
            keys: None,
            source_rows: None,
            components: Arc::from([component]),
        }
    }

    pub(crate) fn bound(
        reference: DataDomainRef,
        length: usize,
        rows: Option<&SourceRows>,
        components: Vec<DataComponentInfo>,
    ) -> Self {
        Self {
            reference,
            shape: Arc::from([length]),
            keys: None,
            source_rows: rows.filter(|rows| rows.len() == length).cloned(),
            components: components.into(),
        }
    }

    pub(crate) fn standalone(
        identity: InstanceId,
        shape: Vec<usize>,
        components: Vec<DataComponentInfo>,
    ) -> Self {
        Self {
            reference: DataDomainRef::standalone(identity),
            shape: shape.into(),
            keys: None,
            source_rows: None,
            components: components.into(),
        }
    }

    /// Preserve a captured rectangular role's logical address space.
    pub(crate) fn rectangular(mut self, shape: [usize; 2]) -> Self {
        debug_assert_eq!(self.shape[0], shape[0] * shape[1]);
        self.shape = shape.into();
        self
    }

    pub(crate) fn with_source_rows(mut self, rows: Option<&SourceRows>) -> Self {
        self.source_rows = rows
            .filter(|rows| self.shape.as_ref() == [rows.len()])
            .cloned();
        self
    }

    pub(crate) fn with_keys(mut self, keys: &RawKeyValues) -> Self {
        self.keys = Some(keys.clone());
        self
    }

    pub(crate) fn with_component(mut self, component: DataComponentInfo) -> Result<Self> {
        if component.shape() != Some(self.shape()) {
            return Err(Error::Render(
                "result component does not align with its domain".into(),
            ));
        }
        let mut components =
            super::source::collect_source(self.components.iter().cloned().map(Ok))?;
        super::source::reserve_source(&mut components, 1)?;
        components.push(component);
        self.components = components.into();
        Ok(self)
    }

    /// The actual alignment identity.
    pub fn reference(&self) -> &DataDomainRef {
        &self.reference
    }
    /// Shape of actual members, independent of value components.
    pub fn shape(&self) -> &[usize] {
        &self.shape
    }
    /// Explicit unique original member keys, when supplied.
    pub fn keys(&self) -> Option<&RawKeyValues> {
        self.keys.as_ref()
    }
    /// Explicit original per-axis keys, when supplied.
    pub fn axis_keys(&self) -> Option<&[RawKeyValues]> {
        // Current keyed domains are one-dimensional. Their actual ordered
        // member keys also describe that axis. Unkeyed array domains have
        // only their original positional index space.
        self.keys.as_ref().map(std::slice::from_ref)
    }
    /// Explicit unique original source IDs in this domain.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.source_rows.as_ref()
    }
    /// Actual components of this role in this domain.
    pub fn components(&self) -> &[DataComponentInfo] {
        &self.components
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the original member address resolves once with its exact typed failure"
    )]
    pub(crate) fn resolve(&self, address: &MemberAddress) -> Result<usize> {
        let mut context = ErrorContext::new()
            .with_operation(OperationPhase::Check)
            .with_member(address.clone());
        if let Some(owner) = self.reference.owner() {
            context = context.with_element(owner.clone());
        } else if let DomainIdentity::Panel { path, .. } = &self.reference.0 {
            context = context.with_panel(path.clone());
        }
        let invalid_index = |index: Vec<super::ExactInteger>| {
            Error::Data(
                Diagnostic::new(
                    DiagnosticKind::IndexOutOfBounds {
                        index,
                        shape: Some(self.shape.to_vec()),
                    },
                    format!(
                        "invalid member address {address:?} for domain {:?}",
                        self.shape
                    ),
                )
                .with_context(context.clone()),
            )
        };
        let unknown_key = |key: RawKey| {
            Error::Data(
                Diagnostic::new(
                    DiagnosticKind::UnknownKey { key: Some(key) },
                    format!(
                        "unknown member address {address:?} for domain {:?}",
                        self.shape
                    ),
                )
                .with_context(context.clone()),
            )
        };
        let absent_keys = |constraint: &str| {
            Error::Data(
                Diagnostic::new(
                    DiagnosticKind::InvalidValue {
                        value: None,
                        constraint: constraint.to_owned(),
                    },
                    constraint,
                )
                .with_context(context.clone()),
            )
        };
        match address {
            MemberAddress::Slot(slot) => {
                if self.shape.len() == 1 && *slot < self.shape[0] {
                    Ok(*slot)
                } else {
                    Err(invalid_index(vec![(*slot).into()]))
                }
            }
            MemberAddress::Index(indices) => {
                if indices.len() != self.shape.len()
                    || indices
                        .iter()
                        .zip(self.shape.iter())
                        .any(|(index, extent)| index >= extent)
                {
                    return Err(invalid_index(
                        indices.iter().copied().map(Into::into).collect(),
                    ));
                }
                indices
                    .iter()
                    .zip(self.shape.iter())
                    .try_fold(0usize, |slot, (index, extent)| {
                        slot.checked_mul(*extent)?.checked_add(*index)
                    })
                    .ok_or_else(|| invalid_index(indices.iter().copied().map(Into::into).collect()))
            }
            MemberAddress::RowId(id) => {
                let rows = self
                    .source_rows
                    .as_ref()
                    .ok_or_else(|| absent_keys("member domain has no explicit row IDs"))?;
                rows.iter()
                    .position(|row| row == *id)
                    .ok_or_else(|| unknown_key(RawKey::Integer((*id).into())))
            }
            MemberAddress::Key(key) => {
                let keys = self
                    .keys
                    .as_ref()
                    .ok_or_else(|| absent_keys("member domain has no explicit member keys"))?;
                let slots: Vec<_> = keys
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, value)| (value == Some(key)).then_some(slot))
                    .collect();
                match slots.as_slice() {
                    [] => Err(unknown_key(key.clone())),
                    [slot] => Ok(*slot),
                    _ => Err(Error::Data(
                        Diagnostic::new(
                            DiagnosticKind::Ambiguous {
                                candidates: slots
                                    .into_iter()
                                    .map(|slot| DiagnosticReference::Member {
                                        domain: Some(self.reference.clone()),
                                        address: MemberAddress::Slot(slot),
                                    })
                                    .collect(),
                            },
                            "ambiguous original member key",
                        )
                        .with_context(context),
                    )),
                }
            }
        }
    }

    fn members(&self, slot: usize) -> Option<SourceMembers> {
        let entries: Vec<_> = self
            .components
            .iter()
            .filter_map(|component| component.origin(self, slot))
            .collect();
        (!entries.is_empty()).then(|| SourceMembers {
            stat_call: None,
            entries: entries.into(),
        })
    }
}

/// Metadata of one actually bound role.
#[derive(Debug, Clone)]
pub struct DataRoleInfo {
    reference: DataRoleRef,
    plot_kind: Option<PlotKind>,
    value_type: DataValueType,
    array_type: Option<ArrayValueType>,
    axis_type: Option<AxisValueType>,
    shape: Option<Arc<[usize]>>,
    name: Option<String>,
    domains: Arc<[DataDomainInfo]>,
    source: Option<DataSourceRef>,
    selector: Option<BindingSelector>,
}

impl DataRoleInfo {
    /// Original unit of a single numeric vector. A composite role exposes
    /// its individual units through its domains and variables.
    pub fn unit(&self) -> Option<&crate::units::Unit> {
        if let [domain] = self.domains.as_ref() {
            if let [field] = domain.components() {
                return field.unit();
            }
        }
        None
    }

    /// Actual role and binding identity.
    pub fn reference(&self) -> &DataRoleRef {
        &self.reference
    }
    /// The fixed role, when this is a fixed input.
    pub fn role(&self) -> Option<DataRole> {
        self.reference.role()
    }
    /// The actual declaring plot family, when one exists.
    pub fn plot_kind(&self) -> Option<PlotKind> {
        self.plot_kind
    }
    /// Actual native payload type.
    pub fn value_type(&self) -> DataValueType {
        self.value_type
    }
    /// Actual native array type, if an array.
    pub fn array_type(&self) -> Option<ArrayValueType> {
        self.array_type
    }
    /// Actual native axis type, if an axis.
    pub fn axis_type(&self) -> Option<AxisValueType> {
        self.axis_type
    }
    /// Validated CF reference of a single instant column.
    pub fn cf_reference(&self) -> Option<&super::CfTimeReference> {
        let [domain] = self.domains() else {
            return None;
        };
        let [component] = domain.components.as_ref() else {
            return None;
        };
        component.cf_reference()
    }
    /// Actual payload shape, if it has one shape.
    pub fn shape(&self) -> Option<&[usize]> {
        self.shape.as_deref()
    }
    /// The actual unique alignment domain.
    pub fn domain(&self) -> Option<&DataDomainRef> {
        self.reference.domain()
    }
    /// All actual component domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        &self.domains
    }
    pub(crate) fn bound_domain(&self, slot: DomainSlot) -> Result<&DataDomainInfo> {
        let mut matches = self.domains.iter().filter(|domain| {
            matches!(&domain.reference.0, DomainIdentity::Bound { slot: actual, .. } if *actual==slot)
        });
        match (matches.next(), matches.next()) {
            (Some(domain), None) => Ok(domain),
            _ => Err(Error::Render(
                format!("expected a unique input domain for {slot:?}").into(),
            )),
        }
    }
    /// Declared alias for a named input, otherwise the native value name.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    /// Unique actual capture, when it exists.
    pub fn source(&self) -> Option<&DataSourceRef> {
        self.source.as_ref()
    }
    /// Unique authored selection, when it exists.
    pub fn selector(&self) -> Option<&BindingSelector> {
        self.selector.as_ref()
    }
}

/// An immutable, independently owning original value with its actual binding.
#[derive(Debug, Clone)]
pub struct DataValue {
    info: DataRoleInfo,
    value: Arc<DataPayload>,
}

impl DataValue {
    #[expect(
        clippy::too_many_arguments,
        reason = "construct a single owning value with its actual declaration and domain metadata"
    )]
    pub(crate) fn bound(
        role: Option<DataRole>,
        owner: Option<&ElementRef>,
        revision: &InstanceId,
        plot_kind: Option<PlotKind>,
        value: DataPayload,
        shape: Option<Vec<usize>>,
        name: Option<&str>,
        domains: Vec<DataDomainInfo>,
    ) -> Self {
        let domain = (domains.len() == 1).then(|| domains[0].reference.clone());
        let mut sources = domains
            .iter()
            .flat_map(|domain| domain.components.iter())
            .flat_map(DataComponentInfo::sources);
        let first = sources.next();
        let mut source = first.map(|source| source.reference().clone());
        let mut selector = first.and_then(|source| source.selector().cloned());
        for item in sources {
            if source.as_ref() != Some(item.reference()) {
                source = None;
                selector = None;
            }
            if selector.as_ref() != item.selector() {
                selector = None;
            }
        }
        let axis_type = payload_axis_type(&value);
        let array_type = match &value {
            DataPayload::Array(array) => Some(array.array_type()),
            _ => None,
        };
        Self {
            info: DataRoleInfo {
                reference: DataRoleRef {
                    role,
                    owner: owner.cloned(),
                    binding: RoleBinding {
                        revision: revision.clone(),
                        direct: None,
                    },
                    domain,
                },
                plot_kind,
                value_type: value.value_type(),
                array_type,
                axis_type,
                shape: shape.map(Arc::from),
                name: name.map(str::to_owned),
                domains: domains.into(),
                source,
                selector,
            },
            value: Arc::new(value),
        }
    }

    /// Actual description of this original value.
    pub fn info(&self) -> &DataRoleInfo {
        &self.info
    }
    /// The actual immutable native payload.
    pub fn value(&self) -> &DataPayload {
        &self.value
    }

    /// Read a true rank-0 numeric scalar payload.
    pub fn numeric_scalar(&self) -> Result<f64> {
        match self.value() {
            DataPayload::NumericScalar(value) => Ok(*value),
            _ => Err(self.incompatible(DataValueType::NumericScalar)),
        }
    }

    /// Read a true rank-0 exact integer scalar payload.
    pub fn integer_scalar(&self) -> Result<super::ExactInteger> {
        match self.value() {
            DataPayload::IntegerScalar(value) => Ok(value.clone()),
            _ => Err(self.incompatible(DataValueType::IntegerScalar)),
        }
    }

    /// Read an actual unique numeric vector.
    pub fn numeric(&self) -> Result<NumericValues> {
        match self.value() {
            DataPayload::Numeric(values) | DataPayload::Axis(AxisValues::Numeric(values)) => {
                Ok(values.clone())
            }
            DataPayload::AlphaEncoding(encoding)
                if encoding.get_keyed().is_none() && encoding.get_bins().is_none() =>
            {
                encoding
                    .values()
                    .and_then(crate::scales::AlphaValues::get_numeric_source)
                    .cloned()
                    .ok_or_else(|| self.incompatible(DataValueType::Numeric))
            }
            _ => Err(self.incompatible(DataValueType::Numeric)),
        }
    }

    /// Read an exact integer vector, preserving arbitrary precision.
    pub fn integer(&self) -> Result<super::IntegerValues> {
        match self.value() {
            DataPayload::Integer(values) => Ok(values.clone()),
            _ => Err(self.incompatible(DataValueType::Integer)),
        }
    }

    /// Read an actual unique string category vector.
    pub fn category(&self) -> Result<CategoryValues> {
        match self.value() {
            DataPayload::Category(values) | DataPayload::Axis(AxisValues::Category(values)) => {
                Ok(values.clone())
            }
            DataPayload::AlphaEncoding(encoding)
                if encoding.get_keyed().is_none() && encoding.get_bins().is_none() =>
            {
                encoding
                    .values()
                    .and_then(crate::scales::AlphaValues::get_category_source)
                    .and_then(KeyValues::get_strings)
                    .cloned()
                    .ok_or_else(|| self.incompatible(DataValueType::Category))
            }
            _ => Err(self.incompatible(DataValueType::Category)),
        }
    }

    /// Read the actual Boolean vector.
    pub fn boolean(&self) -> Result<BooleanValues> {
        match self.value() {
            DataPayload::Boolean(values) => Ok(values.clone()),
            _ => Err(self.incompatible(DataValueType::Boolean)),
        }
    }

    /// Read the actual waterfall stage measures.
    pub fn measures(&self) -> Result<&[super::WaterfallMeasure]> {
        match self.value() {
            DataPayload::Measures(values) => Ok(values),
            _ => Err(self.incompatible(DataValueType::Measures)),
        }
    }

    /// Read a unique actual native axis.
    pub fn axis(&self) -> Result<AxisValues> {
        self.value()
            .as_axis()
            .ok_or_else(|| self.incompatible(DataValueType::Axis))
    }

    /// Read a caller-supplied [`crate::plots::BoxSummary`] payload.
    pub fn box_summary(&self) -> Result<&crate::plots::BoxSummary> {
        match self.value() {
            DataPayload::BoxSummary(summary) => Ok(summary),
            _ => Err(self.incompatible(DataValueType::BoxSummary)),
        }
    }

    /// Read a caller-supplied [`crate::plots::LetterValues`] payload.
    pub fn letter_values(&self) -> Result<&crate::plots::LetterValues> {
        match self.value() {
            DataPayload::LetterValues(summary) => Ok(summary),
            _ => Err(self.incompatible(DataValueType::LetterValues)),
        }
    }

    /// Read a caller-supplied [`crate::plots::DensityProfiles`] payload.
    pub fn density_profiles(&self) -> Result<&crate::plots::DensityProfiles> {
        match self.value() {
            DataPayload::DensityProfiles(profiles) => Ok(profiles),
            _ => Err(self.incompatible(DataValueType::DensityProfiles)),
        }
    }

    fn context(&self) -> ErrorContext {
        self.info.reference.context()
    }

    pub(super) fn incompatible(&self, expected: DataValueType) -> Error {
        Error::Data(
            Diagnostic::new(
                DiagnosticKind::WrongType {
                    expected,
                    actual: self.info.value_type,
                },
                format!(
                    "role {:?} ({:?}) at {:?} contains {:?}, not a unique {} value",
                    self.info.role(),
                    self.info.name(),
                    self.info.reference.owner(),
                    self.info.value_type,
                    expected.as_str()
                ),
            )
            .with_context(self.context()),
        )
    }

    /// Explicit unique row IDs of the value's unique alignment domain.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.info.domain()?;
        self.info.domains[0].source_rows()
    }

    /// Read actual original members in this role's unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        let domain = self.info.domain().ok_or_else(|| {
            Error::Data(
                Diagnostic::new(
                    DiagnosticKind::Ambiguous {
                        candidates: self
                            .info
                            .domains
                            .iter()
                            .map(|domain| DiagnosticReference::Domain(domain.reference.clone()))
                            .collect(),
                    },
                    "role has no unique member domain; select an actual domain",
                )
                .with_context(self.context()),
            )
        })?;
        self.members_in(domain, address)
    }

    /// Read actual original members in a specified domain of this value.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        let domain = self
            .info
            .domains
            .iter()
            .find(|info| info.reference() == domain)
            .ok_or_else(|| {
                let current = self
                    .info
                    .domains
                    .iter()
                    .find(|info| info.reference.same_position(domain))
                    .map(|info| Box::new(DiagnosticReference::Domain(info.reference.clone())));
                Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::StaleReference {
                            reference: Box::new(DiagnosticReference::Domain(domain.clone())),
                            current,
                        },
                        "member domain is foreign or no longer bound",
                    )
                    .with_context(self.context()),
                )
            })?;
        let slot = domain.resolve(&address.into())?;
        Ok(domain.members(slot))
    }
}

/// Address of an original logical member in a known domain.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MemberAddress {
    /// One actual one-dimensional slot.
    Slot(usize),
    /// Full-rank logical array index.
    Index(Vec<usize>),
    /// An explicitly bound unique record ID.
    RowId(usize),
    /// A complete original member key.
    Key(RawKey),
}

impl From<usize> for MemberAddress {
    fn from(slot: usize) -> Self {
        Self::Slot(slot)
    }
}

/// One actual original source member.
#[derive(Debug, Clone)]
pub struct SourceMember {
    address: MemberAddress,
    key: Option<RawKey>,
    row_id: Option<usize>,
}

impl SourceMember {
    /// Actual original position or key.
    pub fn address(&self) -> &MemberAddress {
        &self.address
    }
    /// Its actual original key, when present.
    pub fn key(&self) -> Option<&RawKey> {
        self.key.as_ref()
    }
    /// Explicit original record ID, when supplied.
    pub fn row_id(&self) -> Option<usize> {
        self.row_id
    }
}

#[derive(Debug, Clone)]
enum MemberStorage {
    Slice {
        members: Arc<[SourceMember]>,
        limit: Option<usize>,
    },
    Appended {
        prefix: Arc<[SourceMember]>,
        prefix_limit: usize,
        suffix: Arc<[SourceMember]>,
        suffix_limit: usize,
        materialized: Arc<std::sync::OnceLock<Arc<[SourceMember]>>>,
    },
}

impl MemberStorage {
    fn as_slice(&self) -> &[SourceMember] {
        match self {
            Self::Slice { members, limit } => &members[..limit.unwrap_or(members.len())],
            Self::Appended {
                prefix,
                prefix_limit,
                suffix,
                suffix_limit,
                materialized,
            } => materialized
                .get_or_init(|| {
                    let mut out = Vec::with_capacity(prefix_limit + suffix_limit);
                    out.extend_from_slice(&prefix[..*prefix_limit]);
                    out.extend_from_slice(&suffix[..*suffix_limit]);
                    Arc::from(out)
                })
                .as_ref(),
        }
    }

    fn last_member(&self) -> Option<&SourceMember> {
        match self {
            Self::Slice { members, limit } => {
                let len = limit.unwrap_or(members.len());
                members[..len].last()
            }
            Self::Appended {
                prefix,
                prefix_limit,
                suffix,
                suffix_limit,
                ..
            } => suffix[..*suffix_limit]
                .last()
                .or_else(|| prefix[..*prefix_limit].last()),
        }
    }

    fn single_member(&self) -> Option<&SourceMember> {
        match self {
            Self::Slice { members, limit } => {
                let len = limit.unwrap_or(members.len());
                if len == 1 {
                    Some(&members[0])
                } else {
                    None
                }
            }
            Self::Appended {
                prefix,
                prefix_limit,
                suffix,
                suffix_limit,
                ..
            } => match (*prefix_limit, *suffix_limit) {
                (1, 0) => Some(&prefix[0]),
                (0, 1) => Some(&suffix[0]),
                _ => None,
            },
        }
    }

    fn slice_parts(&self) -> Option<(&Arc<[SourceMember]>, usize)> {
        match self {
            Self::Slice { members, limit } => Some((members, limit.unwrap_or(members.len()))),
            Self::Appended { .. } => None,
        }
    }
}

/// One actual source/domain relation in an owning member set.
#[derive(Debug, Clone)]
pub struct SourceMembersEntry {
    source: DataSourceInfo,
    domain: DataDomainInfo,
    field_key: Option<RawKey>,
    storage: Option<MemberStorage>,
}

impl SourceMembersEntry {
    /// Actual original capture.
    pub fn source(&self) -> &DataSourceInfo {
        &self.source
    }
    /// Original source alignment domain.
    pub fn domain(&self) -> &DataDomainInfo {
        &self.domain
    }
    /// Actual selected field key when this member comes from a field.
    pub fn field_key(&self) -> Option<&RawKey> {
        self.field_key.as_ref()
    }
    /// Original related members, distinct from unavailable relation.
    pub fn members(&self) -> Option<&[SourceMember]> {
        self.storage.as_ref().map(MemberStorage::as_slice)
    }

    fn has_members(&self) -> bool {
        self.storage.is_some()
    }

    fn same_origin(&self, other: &Self) -> bool {
        self.source == other.source
            && self.domain.reference == other.domain.reference
            && self.field_key == other.field_key
    }
}

/// An owned relation to original members across actual sources and domains.
#[derive(Debug, Clone)]
pub struct SourceMembers {
    // A pending callback selection may be submitted only to its own invocation.
    pub(crate) stat_call: Option<InstanceId>,
    entries: Arc<[SourceMembersEntry]>,
}

/// The actual center-key and interval domains of one installed declaration.
/// A projected face may be cut into many pieces, all sharing this relation.
pub(crate) struct IntervalSources<'a> {
    observations: Vec<DataDomainInfo>,
    levels: DataDomainInfo,
    bounds: DataDomainInfo,
    bands: &'a super::IntervalBands,
}

impl<'a> IntervalSources<'a> {
    pub(crate) fn new(inputs: &[DataValue], bands: &'a super::IntervalBands) -> Result<Self> {
        let mut observations = Vec::new();
        let mut intervals = None;
        for value in inputs {
            let info = value.info();
            match info.role() {
                Some(DataRole::Intervals) => intervals = Some(info.domains()),
                Some(
                    DataRole::X
                    | DataRole::Category
                    | DataRole::Series
                    | DataRole::Group
                    | DataRole::Hue
                    | DataRole::FacetRow
                    | DataRole::FacetColumn
                    | DataRole::FacetWrap,
                ) => {
                    let [domain] = info.domains() else {
                        return Err(Error::Render(
                            "expected a single interval key domain".into(),
                        ));
                    };
                    super::source::push_source(&mut observations, domain.clone())?;
                }
                _ => {}
            }
        }
        let Some([levels, bounds]) = intervals else {
            return Err(Error::Render(
                "missing interval probability or bounds domain".into(),
            ));
        };
        Ok(Self {
            observations,
            levels: levels.clone(),
            bounds: bounds.clone(),
            bands,
        })
    }

    pub(crate) fn members(&self, level: usize, slots: &[usize]) -> Result<SourceMembers> {
        use super::interval_bands::IntervalBandsProvenance;
        let mut out = MemberAccumulator::default();
        let provenance = self.bands.provenance();
        for (i, &slot) in slots.iter().enumerate() {
            crate::operation::check()?;
            out.begin_observation();
            for domain in &self.observations {
                out.append(domain, slot)?;
            }
            if i == 0 && !matches!(provenance, IntervalBandsProvenance::Long(_)) {
                out.append(&self.levels, level)?;
            }
            match provenance {
                IntervalBandsProvenance::Matrix(_) => {
                    out.append_address(&self.bounds, &MemberAddress::Index(vec![level, slot]))?;
                }
                IntervalBandsProvenance::Wide(_) => {
                    let columns = self
                        .bounds
                        .components()
                        .get(2 * level..2 * level + 2)
                        .ok_or_else(|| Error::Render("missing wide interval bounds".into()))?;
                    out.append_components(&self.bounds, slot, columns.iter())?;
                }
                IntervalBandsProvenance::Long(table) => {
                    let row = table
                        .row_map
                        .get([level, slot])
                        .flatten()
                        .copied()
                        .ok_or_else(|| Error::Render("missing original interval row".into()))?;
                    out.append(&self.bounds, row)?;
                }
            }
        }
        out.finish()
    }

    pub(crate) fn shared(&self, level: usize, slots: &[usize]) -> Result<Arc<SourceMembers>> {
        super::source::source_arc(self.members(level, slots)?)
    }
}

struct PendingMembers {
    entry: SourceMembersEntry,
    members: Vec<SourceMember>,
    observation_start: usize,
}

#[derive(Default)]
struct MemberAccumulator {
    entries: Vec<PendingMembers>,
}

impl MemberAccumulator {
    // Two roles can read the same field of the same record. Collapse only
    // within this occurrence: a subsequent take of the same slot is genuine.
    fn begin_observation(&mut self) {
        for pending in &mut self.entries {
            pending.observation_start = pending.members.len();
        }
    }

    fn append(&mut self, domain: &DataDomainInfo, slot: usize) -> Result<()> {
        self.append_components(domain, slot, domain.components().iter())
    }

    fn append_address(&mut self, domain: &DataDomainInfo, address: &MemberAddress) -> Result<()> {
        let slot = domain.resolve(address)?;
        for component in domain.components() {
            crate::operation::check()?;
            let Some(entry) = component.origin(domain, slot) else {
                continue;
            };
            self.append_entry(&entry)?;
        }
        Ok(())
    }

    fn append_components<'a>(
        &mut self,
        domain: &DataDomainInfo,
        slot: usize,
        components: impl Iterator<Item = &'a DataComponentInfo>,
    ) -> Result<()> {
        domain.resolve(&MemberAddress::Slot(slot))?;
        for component in components {
            crate::operation::check()?;
            let Some(entry) = component.origin(domain, slot) else {
                continue;
            };
            self.append_entry(&entry)?;
        }
        Ok(())
    }

    fn append_entry(&mut self, entry: &SourceMembersEntry) -> Result<()> {
        // A column may also be selected through a different rectangle. Compare
        // the actual captured domain, field and address within this observation;
        // keep separate projection metadata for distinct contributions.
        if let Some(member) = entry
            .storage
            .as_ref()
            .and_then(MemberStorage::single_member)
        {
            if self.entries.iter().any(|pending| {
                pending.entry.domain.reference == entry.domain.reference
                    && pending.entry.field_key == entry.field_key
                    && pending.members[pending.observation_start..]
                        .iter()
                        .any(|prior| {
                            prior.address == member.address
                                && prior.key == member.key
                                && prior.row_id == member.row_id
                        })
            }) {
                return Ok(());
            }
        }
        let index = self
            .entries
            .iter()
            .position(|pending| pending.entry.same_origin(entry));
        let index = if let Some(index) = index {
            index
        } else {
            super::source::reserve_source(&mut self.entries, 1)?;
            let index = self.entries.len();
            self.entries.push(PendingMembers {
                entry: entry.clone(),
                members: Vec::new(),
                observation_start: 0,
            });
            index
        };
        if let Some(members) = entry.members() {
            let pending = &mut self.entries[index];
            let retained = &mut pending.members;
            if retained.capacity() - retained.len() < members.len() {
                super::source::reserve_source(retained, retained.len().max(members.len()))?;
            }
            retained.extend_from_slice(members);
        }
        Ok(())
    }

    fn finish(self) -> Result<SourceMembers> {
        let entries =
            super::source::collect_source(self.entries.into_iter().map(|mut pending| {
                pending.entry.storage = Some(MemberStorage::Slice {
                    members: pending.members.into(),
                    limit: None,
                });
                Ok(pending.entry)
            }))?;
        Ok(SourceMembers {
            stat_call: None,
            entries: entries.into(),
        })
    }
}

impl SourceMembers {
    pub(crate) fn empty() -> Self {
        Self {
            stat_call: None,
            entries: Arc::from([]),
        }
    }

    /// True when `other` is non-empty, has the exact same `(source, domain, field_key)`
    /// entry set as `self`, and each entry in `other` is a single member equal to the
    /// trailing member of the matching entry in `self`.
    pub(crate) fn matches_trailing_observation(&self, other: &Self) -> bool {
        if other.entries.is_empty() || self.entries.len() != other.entries.len() {
            return false;
        }
        other.entries().iter().all(|obs| {
            let Some(obs_member) = obs.storage.as_ref().and_then(MemberStorage::single_member)
            else {
                return false;
            };
            self.entries().iter().any(|prior| {
                prior.same_origin(obs)
                    && prior
                        .storage
                        .as_ref()
                        .and_then(MemberStorage::last_member)
                        .is_some_and(|last| {
                            last.address == obs_member.address
                                && last.key == obs_member.key
                                && last.row_id == obs_member.row_id
                        })
            })
        })
    }

    /// Generic 2-cell lazy append when overlapping entries are both contiguous slices:
    /// avoids copying shared prefix slices at freeze time, materializing only on read.
    fn try_lazy_append_pair(left: &Self, right: &Self) -> Result<Option<Self>> {
        let can_lazy_append = right.entries().iter().all(|r| {
            let Some(l) = left.entries().iter().find(|l| l.same_origin(r)) else {
                return true;
            };
            l.storage
                .as_ref()
                .and_then(MemberStorage::slice_parts)
                .is_some()
                && r.storage
                    .as_ref()
                    .and_then(MemberStorage::slice_parts)
                    .is_some()
        });
        if !can_lazy_append {
            return Ok(None);
        }
        let mut entries = Vec::new();
        super::source::reserve_source(&mut entries, left.entries.len() + right.entries.len())?;
        for l in left.entries() {
            crate::operation::check()?;
            if let Some(r) = right.entries().iter().find(|r| l.same_origin(r)) {
                let (prefix, prefix_limit) = l
                    .storage
                    .as_ref()
                    .and_then(MemberStorage::slice_parts)
                    .expect("checked slice");
                let (suffix, suffix_limit) = r
                    .storage
                    .as_ref()
                    .and_then(MemberStorage::slice_parts)
                    .expect("checked slice");
                let materialized = super::source::source_arc(std::sync::OnceLock::new())?;
                entries.push(SourceMembersEntry {
                    source: l.source.clone(),
                    domain: l.domain.clone(),
                    field_key: l.field_key.clone(),
                    storage: Some(MemberStorage::Appended {
                        prefix: Arc::clone(prefix),
                        prefix_limit,
                        suffix: Arc::clone(suffix),
                        suffix_limit,
                        materialized,
                    }),
                });
            } else {
                entries.push(l.clone());
            }
        }
        for r in right.entries() {
            crate::operation::check()?;
            if !left.entries().iter().any(|l| l.same_origin(r)) {
                entries.push(r.clone());
            }
        }
        Ok(Some(Self {
            stat_call: None,
            entries: entries.into(),
        }))
    }

    /// Concatenate the relations of disjoint cells in their scientific order.
    /// A missing relation makes the combined membership unknown.
    pub(crate) fn concatenate(cells: &[Option<Self>]) -> Result<Option<Self>> {
        let mut total_entries = 0usize;
        let mut disjoint = true;
        for (cell_index, cell) in cells.iter().enumerate() {
            crate::operation::check()?;
            let Some(cell) = cell else {
                return Ok(None);
            };
            for entry in cell.entries() {
                if !entry.has_members() {
                    return Ok(None);
                }
                if disjoint {
                    for prior_cell in &cells[..cell_index] {
                        let Some(prior_cell) = prior_cell else {
                            continue;
                        };
                        if prior_cell
                            .entries()
                            .iter()
                            .any(|prior| prior.same_origin(entry))
                        {
                            disjoint = false;
                            break;
                        }
                    }
                }
                total_entries += 1;
            }
        }
        if disjoint {
            let mut entries = Vec::new();
            super::source::reserve_source(&mut entries, total_entries)?;
            for cell in cells {
                crate::operation::check()?;
                let Some(cell) = cell else {
                    return Ok(None);
                };
                for entry in cell.entries() {
                    entries.push(entry.clone());
                }
            }
            return Ok(Some(Self {
                stat_call: None,
                entries: entries.into(),
            }));
        }
        if let [Some(left), Some(right)] = cells {
            if let Some(combined) = Self::try_lazy_append_pair(left, right)? {
                return Ok(Some(combined));
            }
        }
        let mut accumulator = MemberAccumulator::default();
        for cell in cells {
            crate::operation::check()?;
            let Some(cell) = cell else {
                return Ok(None);
            };
            accumulator.begin_observation();
            for entry in cell.entries() {
                if !entry.has_members() {
                    return Ok(None);
                }
                accumulator.append_entry(entry)?;
            }
        }
        accumulator.finish().map(Some)
    }

    /// Each vector row contributes its actual cells alongside the scalar
    /// observation fields. Deduplicate only within one endpoint.
    pub(crate) fn from_vector_rows(
        observations: &[&DataValue],
        vectors: &DataValue,
        slots: [usize; 2],
    ) -> Result<Self> {
        let [cells] = vectors.info.domains() else {
            return Err(Error::Render("expected one vector domain".into()));
        };
        let [_, width] = cells.shape() else {
            return Err(Error::Render("expected a rectangular vector domain".into()));
        };
        let mut accumulator = MemberAccumulator::default();
        for slot in slots {
            accumulator.begin_observation();
            for value in observations {
                let [domain] = value.info.domains() else {
                    return Err(Error::Render("expected one observation domain".into()));
                };
                accumulator.append(domain, slot)?;
            }
            let rows = observations
                .first()
                .and_then(|v| v.info.domains().first())
                .ok_or_else(|| Error::Render("missing vector observation domain".into()))?;
            for column in 0..*width {
                let cell = cells.resolve(&MemberAddress::Index(vec![slot, column]))?;
                for component in cells.components() {
                    if let Some(entry) = component.origin_at(rows, cell, Some(slot)) {
                        accumulator.append_entry(&entry)?;
                    }
                }
            }
        }
        accumulator.finish()
    }

    pub(crate) fn from_addresses<'a>(
        inputs: impl IntoIterator<Item = (&'a DataValue, MemberAddress)>,
    ) -> Result<Self> {
        let mut accumulator = MemberAccumulator::default();
        for (value, address) in inputs {
            let [domain] = value.info.domains() else {
                return Err(Error::Render(
                    "scientific input has no unique member domain".into(),
                ));
            };
            accumulator.append_address(domain, &address)?;
        }
        accumulator.finish()
    }

    pub(crate) fn from_slots(
        values: &[&DataValue],
        slots: impl IntoIterator<Item = usize>,
    ) -> Result<Self> {
        let domains = super::source::collect_source(values.iter().map(|value| {
            let [domain] = value.info.domains.as_ref() else {
                return Err(Error::Render(
                    "scientific input has no unique member domain".into(),
                ));
            };
            Ok(domain)
        }))?;
        Self::from_domains(&domains, slots)
    }

    pub(crate) fn from_domains(
        domains: &[&DataDomainInfo],
        slots: impl IntoIterator<Item = usize>,
    ) -> Result<Self> {
        let mut accumulator = MemberAccumulator::default();
        for (index, slot) in slots.into_iter().enumerate() {
            if index.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            accumulator.begin_observation();
            for domain in domains {
                accumulator.append(domain, slot)?;
            }
        }
        accumulator.finish()
    }

    pub(crate) fn from_component_slots(
        domain: &DataDomainInfo,
        component: &DataComponentInfo,
        slots: impl IntoIterator<Item = usize>,
    ) -> Result<Self> {
        let mut accumulator = MemberAccumulator::default();
        for (index, slot) in slots.into_iter().enumerate() {
            if index.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            accumulator.begin_observation();
            accumulator.append_components(domain, slot, std::iter::once(component))?;
        }
        accumulator.finish()
    }

    pub(crate) fn prefixes(value: &DataValue, slots: &[usize]) -> Result<Vec<Self>> {
        let [domain] = value.info.domains.as_ref() else {
            return Err(Error::Render(
                "cumulative input has no unique member domain".into(),
            ));
        };
        let mut accumulator = MemberAccumulator::default();
        let mut counts = Vec::new();
        super::source::reserve_source(
            &mut counts,
            slots
                .len()
                .checked_add(1)
                .ok_or_else(|| Error::Render("cumulative member length overflow".into()))?,
        )?;
        counts.push(Vec::new());
        for (index, &slot) in slots.iter().enumerate() {
            if index.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            accumulator.begin_observation();
            accumulator.append(domain, slot)?;
            counts.push(super::source::collect_source(
                accumulator
                    .entries
                    .iter()
                    .map(|pending| Ok(pending.members.len())),
            )?);
        }
        let all = accumulator.finish()?;
        super::source::collect_source(counts.into_iter().map(|counts| {
            let entries = super::source::collect_source(
                all.entries
                    .iter()
                    .zip(counts)
                    .filter(|(_, count)| *count != 0)
                    .map(|(entry, count)| {
                        let mut entry = entry.clone();
                        if let Some(MemberStorage::Slice { limit, .. }) = &mut entry.storage {
                            *limit = Some(count);
                        }
                        Ok(entry)
                    }),
            )?;
            Ok(Self {
                stat_call: None,
                entries: entries.into(),
            })
        }))
    }

    /// A pick can expose a unique ID list only for a shared observation
    /// domain. Repeated selections retain their full relation instead.
    pub(crate) fn aligned_row_ids(&self) -> Result<Option<SourceRows>> {
        use crate::values::RowIndex;

        let mut aligned: Option<(&InstanceId, &[SourceMember])> = None;
        for entry in self.entries() {
            crate::operation::check()?;
            let DomainIdentity::Source {
                row_identity: Some(identity),
                ..
            } = &entry.domain.reference.0
            else {
                return Ok(None);
            };
            let Some(members) = entry.members().filter(|members| !members.is_empty()) else {
                return Ok(None);
            };
            if let Some((previous, rows)) = aligned {
                if previous != identity || members.len() != rows.len() {
                    return Ok(None);
                }
                for (member, row) in members.iter().zip(rows) {
                    crate::operation::check()?;
                    if member.row_id() != row.row_id() {
                        return Ok(None);
                    }
                }
            } else {
                aligned = Some((identity, members));
            }
        }
        let Some((_, members)) = aligned else {
            return Ok(None);
        };
        let mut ids = Vec::new();
        super::source::reserve_source(&mut ids, members.len())?;
        for member in members {
            crate::operation::check()?;
            let Some(id) = member.row_id() else {
                return Ok(None);
            };
            ids.push(id);
        }
        match SourceRows::index(ids)? {
            RowIndex::Unique(rows) => Ok(Some(rows)),
            RowIndex::Duplicate(_) => Ok(None),
        }
    }

    /// Ordered actual source and domain relations.
    pub fn entries(&self) -> &[SourceMembersEntry] {
        &self.entries
    }
}

impl SourceRelation {
    fn original_address(&self, member: usize) -> Option<OriginalAddress> {
        let relation = self;
        if member >= relation.length {
            return None;
        }
        let slot = relation.source.slot(member);
        let info = relation.source.info();
        let member_shape = info.member_shape();
        let mut field_key = relation.field.clone();
        let mut field_position = None;
        let mut key = None;
        let field_axis = info.generation() == Some(BindingGeneration::ColumnNames)
            || info.grid_axis() == Some(1);
        let (coordinate, shape, address) = if field_axis {
            let position = info
                .selected_indices()
                .and_then(|indices| indices.get(slot))
                .copied()
                .unwrap_or(slot);
            key = info
                .selected_keys()
                .and_then(|keys| keys.get(slot))
                .cloned();
            (
                SourceCoordinate::Fields,
                vec![*info.source_shape().get(1)?],
                MemberAddress::Slot(position),
            )
        } else if let [_, width] = member_shape {
            if *width == 0 {
                return None;
            }
            let row = slot / width;
            let selected_column = slot % width;
            let key = info
                .selected_keys()
                .and_then(|keys| keys.get(selected_column))
                .cloned();
            // Anonymous arrays still have a physical column for validity;
            // keep their two-dimensional member address.
            field_position = Some(selected_column);
            if let Some(key) = key {
                field_key = Some(key);
                (
                    SourceCoordinate::Rows,
                    vec![info.source_shape()[0]],
                    MemberAddress::Slot(row),
                )
            } else {
                let column = info
                    .selected_indices()
                    .and_then(|indices| indices.get(selected_column))
                    .copied()
                    .unwrap_or(selected_column);
                (
                    SourceCoordinate::Array,
                    info.source_shape().to_vec(),
                    MemberAddress::Index(vec![row, column]),
                )
            }
        } else if let Some(column) = info
            .anonymous_column()
            .filter(|&column| field_key == Some(column.into()))
        {
            // A projected single column has row slots, but an anonymous array
            // still addresses each original member by its full logical index.
            (
                SourceCoordinate::Array,
                info.source_shape().to_vec(),
                MemberAddress::Index(vec![slot, column]),
            )
        } else {
            if info.generation() == Some(BindingGeneration::RowPosition)
                || info.grid_axis() == Some(0)
            {
                field_key = None;
            } else if field_key.is_none()
                && info.selected_keys().is_some_and(|keys| keys.len() == 1)
            {
                field_key = info.selected_keys().and_then(|keys| keys.first()).cloned();
            }
            if field_key.is_some() {
                field_position = Some(0);
            }
            (
                SourceCoordinate::Rows,
                vec![*info.source_shape().first()?],
                MemberAddress::Slot(slot),
            )
        };
        Some(OriginalAddress {
            coordinate,
            shape,
            address,
            key,
            field_key,
            field_position,
        })
    }
}

struct OriginalAddress {
    coordinate: SourceCoordinate,
    shape: Vec<usize>,
    address: MemberAddress,
    key: Option<RawKey>,
    field_key: Option<RawKey>,
    field_position: Option<usize>,
}

impl DataComponentInfo {
    fn origin(&self, bound: &DataDomainInfo, member: usize) -> Option<SourceMembersEntry> {
        self.origin_at(bound, member, None)
    }

    // A matrix cell and its owning observation have different logical slots.
    fn origin_at(
        &self,
        bound: &DataDomainInfo,
        member: usize,
        vector_row: Option<usize>,
    ) -> Option<SourceMembersEntry> {
        let relation = self.relation.as_ref()?;
        let OriginalAddress {
            coordinate,
            shape,
            address,
            key,
            field_key,
            field_position,
        } = relation.original_address(member)?;
        // One original boundary record owns both coordinates of each pair.
        // Its source address remains positional; expose the authored key too.
        let key = if matches!(
            &bound.reference.0,
            DomainIdentity::Bound {
                slot: DomainSlot::BoundaryKeys,
                ..
            }
        ) {
            bound.keys()?.get(member).flatten().cloned()
        } else {
            key
        };
        let info = relation.source.info();
        let mut row_id = None;
        let mut rows = None;
        let mut row_identity = None;
        let row_member = matches!(coordinate, SourceCoordinate::Rows | SourceCoordinate::Array);
        if row_member
            && (vector_row.is_some() || relation.source.has_distinct_rows())
            && info.generation().is_none()
            && info.grid_axis().is_none()
        {
            row_id = bound
                .source_rows()
                .and_then(|rows| rows.get(vector_row.unwrap_or(member)));
            if coordinate == SourceCoordinate::Rows
                && (vector_row.is_some()
                    || (relation.source.preserves_original_row_order()
                        && info.member_shape().first() == Some(&relation.length)
                        && shape.as_slice() == [relation.length]))
                && bound.shape() == shape.as_slice()
            {
                rows = bound.source_rows().cloned();
            }
            if row_id.is_some() {
                if let DomainIdentity::Bound { revision, .. }
                | DomainIdentity::Panel {
                    identity: revision, ..
                } = &bound.reference.0
                {
                    row_identity = Some(revision.clone());
                }
            }
        }
        let reference = DataDomainRef(DomainIdentity::Source {
            capture: info.reference().clone(),
            coordinate,
            row_identity,
        });
        let mut component = self.clone();
        component.shape = match coordinate {
            SourceCoordinate::Rows => Arc::from(shape.as_slice()),
            SourceCoordinate::Fields | SourceCoordinate::Array => Arc::from(info.member_shape()),
        };
        component.has_nulls = relation.source.original_has_nulls(field_position);
        if let Some(field) = &field_key {
            component.path = Arc::from([ComponentPathPart::Key(field.clone())]);
            if let Some((_, name)) = field_position.and_then(|position| info.field(position)) {
                component.name = Some(name);
            }
        }
        // The capture describes the selected field, not unselected foreign fields.
        Some(SourceMembersEntry {
            source: info.clone(),
            field_key,
            domain: DataDomainInfo {
                reference,
                shape: shape.into(),
                source_rows: rows,
                keys: if coordinate == SourceCoordinate::Fields {
                    relation.source.field_axis_keys().cloned()
                } else {
                    None
                },
                components: Arc::from([component]),
            },
            storage: Some(MemberStorage::Slice {
                members: Arc::from([SourceMember {
                    address,
                    key,
                    row_id,
                }]),
                limit: None,
            }),
        })
    }
}

pub(crate) fn select_value(values: &[DataValue], selector: DataSelector) -> Result<DataValue> {
    match selector {
        DataSelector::Role(role) => {
            let mut context = ErrorContext::new()
                .with_operation(OperationPhase::Check)
                .with_role(role);
            if let Some(owner) = values
                .first()
                .and_then(|value| value.info.reference.owner())
            {
                context = context.with_element(owner.clone());
            }
            let matches: Vec<_> = values
                .iter()
                .filter(|value| value.info.role() == Some(role))
                .collect();
            match matches.as_slice() {
                [] => Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::UnknownKey { key: None },
                        format!("role {role:?} is not bound"),
                    )
                    .with_context(context),
                )),
                [found] => Ok((*found).clone()),
                _ => Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::Ambiguous {
                            candidates: matches
                                .into_iter()
                                .map(|value| {
                                    DiagnosticReference::Role(value.info.reference.clone())
                                })
                                .collect(),
                        },
                        format!("role {role:?} is ambiguous; use its actual reference"),
                    )
                    .with_context(context),
                )),
            }
        }
        DataSelector::Reference(reference) => {
            if let Some(value) = values
                .iter()
                .find(|value| value.info.reference == reference)
            {
                return Ok(value.clone());
            }
            let current = values
                .iter()
                .find(|value| {
                    reference.owner.is_some()
                        && value.info.reference.owner == reference.owner
                        && value.info.reference.role == reference.role
                })
                .map(|value| Box::new(DiagnosticReference::Role(value.info.reference.clone())));
            let context = reference.context();
            Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::StaleReference {
                        reference: Box::new(DiagnosticReference::Role(reference)),
                        current,
                    },
                    "data role reference is foreign or no longer bound",
                )
                .with_context(context),
            ))
        }
        DataSelector::Named(name) => {
            if let Some(value) = values.iter().find(|value| {
                value.info.role().is_none() && value.info.name() == Some(name.as_str())
            }) {
                return Ok(value.clone());
            }
            let message = format!("no explicitly declared named input {name:?}");
            Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::UnknownKey {
                        key: Some(name.clone().into()),
                    },
                    message,
                )
                .with_context(
                    ErrorContext::new()
                        .with_operation(OperationPhase::Check)
                        .with_binding(name.into()),
                ),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NumericValues;

    fn bound_domain(
        length: usize,
        rows: Option<&SourceRows>,
        component: &DataComponentInfo,
    ) -> DataDomainInfo {
        DataDomainInfo::bound(
            DataDomainRef::panel(&crate::layout::PanelPath::root()),
            length,
            rows,
            vec![component.clone()],
        )
    }

    fn keyed_info() -> DataSourceInfo {
        DataSourceInfo::selected(
            DataSourceRef::capture(),
            BindingSelector::Indices(vec![2, 1]),
            Some(vec![RawKey::from("z"), RawKey::from("x")]),
            vec![2, 1],
            vec![3, 4],
            vec![3, 2],
        )
    }

    #[test]
    fn rectangle_column_origin_preserves_bound_row_ids_and_scope() -> Result<()> {
        let info = keyed_info();
        let values = NumericValues::new("x", [10., 20., 30.])
            .with_source_slots(info, vec![1, 3, 5])?
            .with_field_key(RawKey::from("x"), "x");
        let reordered = values.select(&[2, 0])?;
        let component = DataComponentInfo::numeric(vec![], &reordered);
        let rows = SourceRows::new([102, 100])?;
        let bound = bound_domain(2, Some(&rows), &component);
        for (member, address, row_id) in [
            (0, MemberAddress::Slot(2), 102),
            (1, MemberAddress::Slot(0), 100),
        ] {
            let entry = component.origin(&bound, member).expect("reordered origin");
            assert_eq!(entry.members().unwrap()[0].address(), &address);
            assert_eq!(entry.members().unwrap()[0].row_id(), Some(row_id));
            assert!(entry.domain().source_rows().is_none());
        }

        Ok(())
    }
}
