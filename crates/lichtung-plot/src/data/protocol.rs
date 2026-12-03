//! Owning role, domain and original-member queries.

use std::sync::Arc;

use super::{
    binding::VectorSource, ArrayValueType, AxisValues, BindingGeneration, BindingSelector,
    DataPayload, DataRole, DataSourceInfo, DataSourceRef, DataValueType, EstimateStatusBinding,
    InstanceId, KeyValues, RawKey, RawKeyValues, SourceRows,
};
use crate::{
    elements::ElementRef, plots::PlotKind, BooleanValues, CategoryValues, Error, NumericValues,
    Result,
};

/// Select a fixed role, an explicitly named input, or an actual bound reference.
#[derive(Debug, Clone)]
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
    HistogramBins,
    HistogramKde,
    HistogramRug,
    RaincloudSummary,
    RaincloudDensity,
    RaincloudPoints,
    Alpha(DataRole),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum DomainIdentity {
    Bound {
        owner: ElementRef,
        slot: DomainSlot,
        revision: InstanceId,
    },
    Source {
        capture: DataSourceRef,
        coordinate: SourceCoordinate,
        row_identity: Option<InstanceId>,
    },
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
    pub(crate) fn bound(owner: &ElementRef, slot: DomainSlot, revision: &InstanceId) -> Self {
        Self(DomainIdentity::Bound {
            owner: owner.clone(),
            slot,
            revision: revision.clone(),
        })
    }

    /// The actual declaring layer, absent for an independent original source.
    pub fn owner(&self) -> Option<&ElementRef> {
        match &self.0 {
            DomainIdentity::Bound { owner, .. } => Some(owner),
            DomainIdentity::Source { .. } => None,
        }
    }
}

/// A reference to the actual bound instance of an input role.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DataRoleRef {
    role: DataRole,
    owner: ElementRef,
    binding: InstanceId,
    domain: Option<DataDomainRef>,
}

impl DataRoleRef {
    /// The fixed role of this declaration.
    pub fn role(&self) -> Option<DataRole> {
        Some(self.role)
    }

    /// Its actual owning layer.
    pub fn owner(&self) -> Option<&ElementRef> {
        Some(&self.owner)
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
    shape: Arc<[usize]>,
    nullable: bool,
    has_nulls: bool,
    relation: SourceRelation,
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
            shape: Arc::from([length]),
            nullable,
            has_nulls,
            relation: SourceRelation {
                source: source.clone(),
                field: field.cloned(),
                length,
            },
        }
    }

    pub(crate) fn numeric(path: Vec<ComponentPathPart>, values: &NumericValues) -> Self {
        Self::vector(
            path,
            Some(values.name()),
            DataValueType::Numeric,
            values.vector_source(),
            values.field_key(),
            values.len(),
            true,
            values.has_nulls(),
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
            None,
            binding.statuses().len(),
            false,
            false,
        )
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
        None
    }
    /// Axis type, when the component itself is an axis.
    pub fn axis_type(&self) -> Option<AxisValueType> {
        None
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
        std::slice::from_ref(self.relation.source.info())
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

    pub(crate) fn with_keys(mut self, keys: &RawKeyValues) -> Self {
        self.keys = Some(keys.clone());
        self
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
        None
    }
    /// Explicit unique original source IDs in this domain.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.source_rows.as_ref()
    }
    /// Actual components of this role in this domain.
    pub fn components(&self) -> &[DataComponentInfo] {
        &self.components
    }

    fn resolve(&self, address: &MemberAddress) -> Result<usize> {
        let slot = match address {
            MemberAddress::Slot(slot) if self.shape.len() == 1 => Some(*slot),
            MemberAddress::Index(indices) if indices.len() == self.shape.len() => {
                if indices
                    .iter()
                    .zip(self.shape.iter())
                    .any(|(index, extent)| index >= extent)
                {
                    None
                } else {
                    indices
                        .iter()
                        .zip(self.shape.iter())
                        .try_fold(0usize, |slot, (index, extent)| {
                            slot.checked_mul(*extent)?.checked_add(*index)
                        })
                }
            }
            MemberAddress::RowId(id) => self
                .source_rows
                .as_ref()
                .and_then(|rows| rows.iter().position(|row| row == *id)),
            MemberAddress::Key(key) => self.keys.as_ref().and_then(|keys| {
                let mut matches = keys
                    .iter()
                    .enumerate()
                    .filter(|(_, value)| *value == Some(key));
                let index = matches.next()?.0;
                matches.next().is_none().then_some(index)
            }),
            _ => None,
        };
        let size = self
            .shape
            .iter()
            .try_fold(1usize, |n, extent| n.checked_mul(*extent));
        slot.filter(|slot| size.is_some_and(|size| *slot < size))
            .ok_or_else(|| {
                Error::Data(format!(
                    "invalid member address {address:?} for domain {:?}",
                    self.shape
                ))
            })
    }

    fn members(&self, slot: usize) -> Option<SourceMembers> {
        let entries: Vec<_> = self
            .components
            .iter()
            .filter_map(|component| component.origin(self, slot))
            .collect();
        (!entries.is_empty()).then(|| SourceMembers {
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
    /// Original native value name.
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
        role: DataRole,
        owner: &ElementRef,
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
        let axis_type = match &value {
            DataPayload::Axis(AxisValues::Numeric(_)) => Some(AxisValueType::Numeric),
            DataPayload::Axis(AxisValues::Category(_)) => Some(AxisValueType::Category),
            DataPayload::Axis(AxisValues::Keys(_)) => Some(AxisValueType::Keys),
            _ => None,
        };
        let array_type = match &value {
            DataPayload::Array(array) => Some(array.array_type()),
            _ => None,
        };
        Self {
            info: DataRoleInfo {
                reference: DataRoleRef {
                    role,
                    owner: owner.clone(),
                    binding: revision.clone(),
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
                    .ok_or_else(|| self.incompatible("numeric"))
            }
            _ => Err(self.incompatible("numeric")),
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
                    .ok_or_else(|| self.incompatible("category"))
            }
            _ => Err(self.incompatible("category")),
        }
    }

    /// Read the actual Boolean vector.
    pub fn boolean(&self) -> Result<BooleanValues> {
        match self.value() {
            DataPayload::Boolean(values) => Ok(values.clone()),
            _ => Err(self.incompatible("boolean")),
        }
    }

    /// Read a unique actual native axis.
    pub fn axis(&self) -> Result<AxisValues> {
        match self.value() {
            DataPayload::Axis(values) => Ok(values.clone()),
            DataPayload::Numeric(values) => Ok(AxisValues::Numeric(values.clone())),
            DataPayload::Category(values) => Ok(AxisValues::Category(values.clone())),
            DataPayload::RawKeys(values) => Ok(AxisValues::Keys(values.clone())),
            _ => Err(self.incompatible("axis")),
        }
    }

    fn incompatible(&self, expected: &str) -> Error {
        Error::Data(format!(
            "role {:?} at {:?} contains {:?}, not a unique {expected} value",
            self.info.role(),
            self.info.reference.owner(),
            self.info.value_type
        ))
    }

    /// Explicit unique row IDs of the value's unique alignment domain.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.info.domain()?;
        self.info.domains[0].source_rows()
    }

    /// Read actual original members in this role's unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        let domain = self.info.domain().ok_or_else(|| {
            Error::Data("role has no unique member domain; select an actual domain".into())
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
            .ok_or_else(|| Error::Data("member domain is foreign or no longer bound".into()))?;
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

/// One actual source/domain relation in an owning member set.
#[derive(Debug, Clone)]
pub struct SourceMembersEntry {
    source: DataSourceInfo,
    domain: DataDomainInfo,
    field_key: Option<RawKey>,
    members: Option<Arc<[SourceMember]>>,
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
        self.members.as_deref()
    }
}

/// An owned relation to original members across actual sources and domains.
#[derive(Debug, Clone)]
pub struct SourceMembers {
    entries: Arc<[SourceMembersEntry]>,
}

impl SourceMembers {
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
        })
    }
}

struct OriginalAddress {
    coordinate: SourceCoordinate,
    shape: Vec<usize>,
    address: MemberAddress,
    key: Option<RawKey>,
    field_key: Option<RawKey>,
}

impl DataComponentInfo {
    fn origin(&self, bound: &DataDomainInfo, member: usize) -> Option<SourceMembersEntry> {
        let relation = &self.relation;
        let OriginalAddress {
            coordinate,
            shape,
            address,
            key,
            field_key,
        } = relation.original_address(member)?;
        let info = relation.source.info();
        let mut row_id = None;
        let mut rows = None;
        let mut row_identity = None;
        if coordinate == SourceCoordinate::Rows
            && relation.source.is_identity()
            && info.generation().is_none()
            && info.member_shape().len() == 1
            && relation.length == info.member_shape()[0]
            && bound.shape() == info.member_shape()
        {
            row_id = bound.source_rows().and_then(|rows| rows.get(member));
            rows = bound.source_rows().cloned();
            if rows.is_some() {
                if let DomainIdentity::Bound { revision, .. } = &bound.reference.0 {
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
        if let Some(field) = &field_key {
            component.path = Arc::from([ComponentPathPart::Key(field.clone())]);
        }
        // The capture describes the selected field, not unselected foreign fields.
        Some(SourceMembersEntry {
            source: info.clone(),
            field_key,
            domain: DataDomainInfo {
                reference,
                shape: shape.into(),
                source_rows: rows,
                keys: None,
                components: Arc::from([component]),
            },
            members: Some(Arc::from([SourceMember {
                address,
                key,
                row_id,
            }])),
        })
    }
}

pub(crate) fn select_value(values: Vec<DataValue>, selector: DataSelector) -> Result<DataValue> {
    match selector {
        DataSelector::Role(role) => {
            let mut matches = values
                .iter()
                .filter(|value| value.info.role() == Some(role));
            let found = matches
                .next()
                .ok_or_else(|| Error::Data(format!("role {role:?} is not bound")))?;
            if matches.next().is_some() {
                return Err(Error::Data(format!(
                    "role {role:?} is ambiguous; use its actual reference"
                )));
            }
            Ok(found.clone())
        }
        DataSelector::Reference(reference) => values
            .into_iter()
            .find(|value| value.info.reference == reference)
            .ok_or_else(|| Error::Data("data role reference is foreign or no longer bound".into())),
        DataSelector::Named(name) => Err(Error::Data(format!(
            "no explicitly declared named input {name:?}"
        ))),
    }
}
