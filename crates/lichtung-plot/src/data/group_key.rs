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
