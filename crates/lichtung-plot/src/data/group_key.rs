//! Exact group keys, independent of display labels and renderer tokens.

use super::RawKey;
use std::sync::Arc;

/// An ordered key for an actual scientific group.
///
/// A tuple used as a single original key remains distinct from a combination
/// of multiple original group dimensions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GroupKey(Arc<[RawKey]>);

impl GroupKey {
    /// One complete original key.
    pub fn single(key: impl Into<RawKey>) -> Self {
        Self(Arc::from([key.into()]))
    }

    /// Ordered keys of the actual group dimensions.
    pub fn tuple(keys: impl IntoIterator<Item = RawKey>) -> Self {
        Self(keys.into_iter().collect())
    }

    /// Original key components, in their dimension order.
    pub fn keys(&self) -> &[RawKey] {
        &self.0
    }
}

/// Resolved original keys for the two actual collective channels.
pub(crate) struct CollectiveKeys {
    pub(crate) group: Option<(String, RawKey)>,
    pub(crate) hue: Option<(String, RawKey)>,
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
                    Ok::<_, crate::Error>((
                        super::source::copy_source_string(values.original_name())?,
                        values.key_for_level(level).ok_or_else(|| {
                            crate::Error::Render("collective has no original group key".into())
                        })?,
                    ))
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
        let group = self.group.as_ref().map(|(_, key)| key);
        let hue = self
            .hue
            .as_ref()
            .map(|(_, key)| key)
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
