//! Exact group keys, independent of display labels and renderer tokens.

use super::RawKey;
use crate::CategoryValues;
use std::sync::Arc;

/// Original fields of a primary line's Hue and Group roles, respectively.
/// A role absent from the connection domain has no field.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct LineGroupDomain {
    pub(crate) fields: [Option<RawKey>; 2],
    // A layer shorthand for a repeated label also depends on that leaf's birth.
    pub(crate) label: Option<super::InstanceId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum GroupKeyRepr {
    Single(RawKey),
    Tuple(Arc<[RawKey]>),
}

/// An ordered key for an actual scientific group.
///
/// A tuple used as a single original key (`GroupKey::single`) remains distinct
/// from a combination of multiple original group dimensions (`GroupKey::tuple`).
#[derive(Debug, Clone)]
pub struct GroupKey(GroupKeyRepr);

impl PartialEq for GroupKey {
    fn eq(&self, other: &Self) -> bool {
        self.keys() == other.keys()
    }
}

impl Eq for GroupKey {}

impl std::hash::Hash for GroupKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.keys().hash(state);
    }
}

impl GroupKey {
    /// One complete original key (even when that single original key is itself a tuple).
    pub fn single(key: impl Into<RawKey>) -> Self {
        Self(GroupKeyRepr::Single(key.into()))
    }

    /// Ordered keys of the actual group dimensions.
    pub fn tuple(keys: impl IntoIterator<Item = RawKey>) -> Self {
        Self(GroupKeyRepr::Tuple(keys.into_iter().collect()))
    }

    /// Return the single original key when constructed via [`Self::single`].
    #[must_use]
    pub const fn get_single(&self) -> Option<&RawKey> {
        match &self.0 {
            GroupKeyRepr::Single(key) => Some(key),
            GroupKeyRepr::Tuple(_) => None,
        }
    }

    /// Return the ordered dimension keys when constructed via [`Self::tuple`].
    #[must_use]
    pub fn get_tuple(&self) -> Option<&[RawKey]> {
        match &self.0 {
            GroupKeyRepr::Single(_) => None,
            GroupKeyRepr::Tuple(keys) => Some(keys),
        }
    }

    /// Original key components, in their dimension order.
    #[must_use]
    pub fn keys(&self) -> &[RawKey] {
        match &self.0 {
            GroupKeyRepr::Single(key) => std::slice::from_ref(key),
            GroupKeyRepr::Tuple(keys) => keys,
        }
    }
}

impl From<RawKey> for GroupKey {
    fn from(key: RawKey) -> Self {
        Self::single(key)
    }
}

impl From<&str> for GroupKey {
    fn from(key: &str) -> Self {
        Self::single(key)
    }
}

impl From<String> for GroupKey {
    fn from(key: String) -> Self {
        Self::single(key)
    }
}

/// Ordered statistical partition shared by authored statistics and distribution
/// plots. Ordinary line connection keys have a separate channel order.
#[derive(Clone, Copy)]
pub(crate) struct StatisticalGroups<'a> {
    group: Option<&'a CategoryValues>,
    hue: Option<&'a CategoryValues>,
    collapsed: bool,
}

impl<'a> StatisticalGroups<'a> {
    pub(crate) fn new(group: Option<&'a CategoryValues>, hue: Option<&'a CategoryValues>) -> Self {
        let collapsed = group
            .zip(hue)
            .is_some_and(|(g, h)| g.original_field() == h.original_field());
        Self {
            group,
            hue,
            collapsed,
        }
    }

    pub(crate) const fn collapsed(self) -> bool {
        self.collapsed
    }

    pub(crate) fn validate_alias(
        self,
        mask: Option<&[bool]>,
        ids: Option<&super::SourceRows>,
    ) -> crate::Result<()> {
        if let Some((group, hue)) = self.group.zip(self.hue).filter(|_| self.collapsed) {
            for slot in 0..group.len() {
                crate::operation::check()?;
                if mask.is_none_or(|m| m.get(slot) == Some(&true))
                    && group.key_at(slot) != hue.key_at(slot)
                {
                    let row = ids.and_then(|ids| ids.get(slot)).unwrap_or(slot);
                    return Err(crate::Error::Data(
                        format!(
                            "group and hue share field {:?} but differ at source row {row}",
                            group.original_name()
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn columns(self) -> Vec<(GroupDimensionRef, &'a CategoryValues)> {
        let mut columns = Vec::new();
        if let Some(g) = self.group {
            columns.push((GroupDimension::Group.into(), g));
        }
        if let Some(h) = self.hue.filter(|_| !self.collapsed) {
            columns.push((GroupDimension::Hue.into(), h));
        }
        columns
    }

    /// Keep the original values of both roles even when they share a key.
    pub(crate) fn collective_at(self, slot: usize) -> crate::Result<CollectiveKeys> {
        let get = |column: &CategoryValues| -> crate::Result<_> {
            let key = column.key_at(slot).ok_or_else(|| {
                crate::Error::Data(format!("missing group key at slot {slot}").into())
            })?;
            Level::new(column, key)
        };
        Ok(CollectiveKeys {
            group: self.group.map(get).transpose()?,
            hue: self.hue.map(get).transpose()?,
            collapsed: self.collapsed,
        })
    }

    pub(crate) fn key_at(self, slot: usize) -> Option<GroupKey> {
        match (self.group, self.hue.filter(|_| !self.collapsed)) {
            (Some(g), Some(h)) => Some(GroupKey::tuple([g.key_at(slot)?, h.key_at(slot)?])),
            (Some(v), None) | (None, Some(v)) => v.key_at(slot).map(GroupKey::single),
            (None, None) => None,
        }
    }
}

/// Even a string level may come from a mixed raw-key column. Its storage
/// type is determined by the source column, independently of this group.
pub(crate) struct Level {
    name: String,
    key: RawKey,
    raw: bool,
}
impl Level {
    fn new(values: &CategoryValues, key: RawKey) -> crate::Result<Self> {
        Ok(Self {
            name: super::source::copy_source_string(values.original_name())?,
            raw: matches!(values.key_values(), super::KeyValues::Raw(_)),
            key,
        })
    }

    pub(crate) fn column(&self, len: usize) -> crate::Result<super::DataPayload> {
        let values = std::iter::repeat_n(self.key.clone(), len);
        if self.raw {
            let keys = super::source::collect_source(values.map(Ok))?;
            Ok(super::DataPayload::RawKeys(super::RawKeyValues::new(
                &self.name, keys,
            )?))
        } else {
            key_column(&self.name, values)
        }
    }
}

/// Resolved original keys for the two actual collective channels.
pub(crate) struct CollectiveKeys {
    pub(crate) group: Option<Level>,
    pub(crate) hue: Option<Level>,
    collapsed: bool,
}

impl CollectiveKeys {
    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        identity: &super::CollectivePair,
    ) -> crate::Result<Self> {
        let resolve = |values: Option<&crate::CategoryValues>, level: Option<&str>| {
            values
                .zip(level)
                .map(|(values, level)| {
                    let key = values.key_for_level(level).ok_or_else(|| {
                        crate::Error::Render("collective has no original group key".into())
                    })?;
                    Level::new(values, key)
                })
                .transpose()
        };
        Ok(Self {
            group: resolve(chart.legend_group_values(), identity.group.as_deref())?,
            hue: resolve(chart.legend_hue_values(), identity.hue.as_deref())?,
            collapsed: chart.same_group_hue_field(),
        })
    }

    pub(crate) fn key(&self) -> Option<GroupKey> {
        let group = self.group.as_ref().map(|v| &v.key);
        let hue = self
            .hue
            .as_ref()
            .map(|v| &v.key)
            .filter(|_| !self.collapsed || group.is_none());
        let keys = group.into_iter().chain(hue).cloned().collect::<Vec<_>>();
        (!keys.is_empty()).then(|| GroupKey::tuple(keys))
    }
}

/// Keep real string categories and non-string original keys in their native payloads.
pub(crate) fn key_column(
    name: &str,
    keys: impl Iterator<Item = RawKey>,
) -> crate::Result<super::DataPayload> {
    let keys = super::source::collect_source(keys.map(Ok))?;
    if keys.iter().all(|key| matches!(key, RawKey::String(_))) {
        let values = crate::CategoryValues::new(
            name,
            keys.into_iter().map(|key| {
                let RawKey::String(value) = key else {
                    unreachable!("actual string category")
                };
                value
            }),
        )?;
        Ok(super::DataPayload::Category(values))
    } else {
        Ok(super::DataPayload::RawKeys(super::RawKeyValues::new(
            name, keys,
        )?))
    }
}

/// Fixed semantic grouping dimensions, independent of author-supplied names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GroupDimension {
    /// Actual row-facet dimension.
    FacetRow,
    /// Actual column-facet dimension.
    FacetColumn,
    /// Actual color grouping dimension.
    Hue,
    /// Actual graphical grouping dimension.
    Group,
    /// Actual positioned series dimension.
    Series,
}

impl GroupDimension {
    /// Canonical binding spelling.
    #[doc(hidden)]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FacetRow => "facet_row",
            Self::FacetColumn => "facet_column",
            Self::Hue => "hue",
            Self::Group => "group",
            Self::Series => "series",
        }
    }
}

/// One actual grouping role or complete original variable key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GroupDimensionRef {
    /// A fixed group role.
    Role(GroupDimension),
    /// An original named grouping variable.
    Named(RawKey),
}

impl From<&str> for GroupDimensionRef {
    fn from(value: &str) -> Self {
        Self::Named(value.into())
    }
}
impl From<String> for GroupDimensionRef {
    fn from(value: String) -> Self {
        Self::Named(value.into())
    }
}

impl From<GroupDimension> for GroupDimensionRef {
    fn from(value: GroupDimension) -> Self {
        Self::Role(value)
    }
}

/// Original ordered key columns and complete group keys in one actual domain.
#[derive(Debug, Clone)]
pub struct GroupKeys {
    dimensions: Arc<[GroupDimensionRef]>,
    columns: Arc<[super::AxisValues]>,
    keys: Arc<[GroupKey]>,
}

impl PartialEq for GroupKeys {
    fn eq(&self, other: &Self) -> bool {
        self.dimensions == other.dimensions
            && self.columns == other.columns
            && self.keys == other.keys
    }
}

impl GroupKeys {
    /// Capture actual aligned group dimensions and their native columns.
    pub fn new(
        dimensions: Vec<GroupDimensionRef>,
        columns: Vec<super::AxisValues>,
    ) -> crate::Result<Self> {
        use super::{AxisValues, KeyValues};
        if dimensions.len() != columns.len() || columns.is_empty() {
            return Err(crate::Error::Data(
                "group keys require one actual column per dimension".into(),
            ));
        }
        if dimensions
            .iter()
            .enumerate()
            .any(|(index, dimension)| dimensions[..index].contains(dimension))
        {
            return Err(crate::Error::Data(
                "group dimensions must be distinct".into(),
            ));
        }
        let columns = super::source::collect_source(columns.into_iter().map(|column| {
            Ok(match column {
                AxisValues::Category(values) => match values.key_values() {
                    KeyValues::Strings(values) => AxisValues::Category(values),
                    KeyValues::Raw(values) => AxisValues::Keys(values),
                },
                column => column,
            })
        }))?;
        let length = columns[0].len();
        if columns.iter().any(|column| column.len() != length) {
            return Err(crate::Error::Data(
                "group key columns must have equal lengths".into(),
            ));
        }
        let keys = super::source::collect_source((0..length).map(|row| {
            let mut fields = super::source::collect_source(columns.iter().map(|column| {
                column.position_key(row).ok_or_else(|| {
                    crate::Error::Data(
                        format!(
                            "group key column {:?} is missing at row {row}",
                            column.name()
                        )
                        .into(),
                    )
                })
            }))?;
            if fields.len() == 1 {
                Ok(GroupKey::single(fields.pop().expect("single key")))
            } else {
                Ok(GroupKey::tuple(fields))
            }
        }))?;
        Ok(Self {
            dimensions: dimensions.into(),
            columns: columns.into(),
            keys: keys.into(),
        })
    }

    /// Actual ordered grouping dimensions.
    pub fn dimensions(&self) -> &[GroupDimensionRef] {
        &self.dimensions
    }
    /// Original key columns in dimension order.
    pub fn columns(&self) -> &[super::AxisValues] {
        &self.columns
    }
    /// Complete group keys in the actual domain order.
    pub fn keys(&self) -> &[GroupKey] {
        &self.keys
    }
    /// Number of actual group rows.
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    /// Whether the domain has no rows.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    /// Read a complete group key by its original logical slot.
    pub fn get(&self, index: usize) -> Option<&GroupKey> {
        self.keys.get(index)
    }

    pub(crate) fn components_at<'a>(
        &'a self,
        prefix: &'a [&'a str],
    ) -> impl Iterator<Item = super::DataComponentInfo> + 'a {
        self.columns.iter().enumerate().map(move |(index, column)| {
            let mut path: Vec<_> = prefix.iter().copied().map(Into::into).collect();
            path.extend([
                "groups".into(),
                "columns".into(),
                super::ComponentPathPart::Index(index),
            ]);
            super::DataComponentInfo::group_column(path, column)
        })
    }

    pub(crate) fn components(&self) -> crate::Result<Vec<super::DataComponentInfo>> {
        super::source::collect_source(self.components_at(&[]).map(Ok))
    }

    pub(crate) fn member_keys(&self) -> crate::Result<super::RawKeyValues> {
        super::RawKeyValues::new(
            "group",
            self.keys.iter().map(|key| match key.keys() {
                [key] => key.clone(),
                keys => RawKey::Tuple(keys.to_vec()),
            }),
        )
    }
}

/// Resolve an explicit original group from observed panel collectives.
pub(crate) fn resolve_group(
    chart: &crate::builder::PlotDescription,
    owner: &crate::elements::ElementRef,
    identities: &[super::CollectivePair],
    selected: Option<&GroupKey>,
) -> crate::Result<usize> {
    use crate::errors::{
        Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase,
    };
    use crate::Error;
    let family = chart.kind().name();
    if let Some(key) = selected {
        for (index, identity) in identities.iter().enumerate() {
            crate::operation::check()?;
            if CollectiveKeys::new(chart, identity)?.key().as_ref() == Some(key) {
                return Ok(index);
            }
        }
    } else if identities.len() == 1 {
        return Ok(0);
    } else if !identities.is_empty() {
        let candidates = crate::data::source::collect_source(identities.iter().map(|identity| {
            let key = CollectiveKeys::new(chart, identity)?.key().ok_or_else(|| {
                Error::Render(format!("grouped {family} has an unkeyed group").into())
            })?;
            Ok(DiagnosticReference::Element(owner.group(key)))
        }))?;
        return Err(Error::Data(
            Diagnostic::new(
                DiagnosticKind::Ambiguous { candidates },
                format!("{family} has several scientific groups; select an actual group"),
            )
            .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
        ));
    }
    Err(Error::Data(
        Diagnostic::new(
            DiagnosticKind::UnknownKey {
                key: selected.map(|group| crate::data::RawKey::Tuple(group.keys().to_vec())),
            },
            format!("{family} has no result for the selected group"),
        )
        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
    ))
}
