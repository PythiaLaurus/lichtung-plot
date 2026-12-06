//! Owning, opaque global monotonic birth identity of a declaration or binding instance.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

/// Opaque global monotonic declaration birth identity (`02`).
///
/// Unlike pointer addresses, identities are never reused after drop, are
/// inherited across `Clone` (pre-fork identity), and always yield fresh values
/// for post-fork additions, re-insertions, and structural replacements.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct InstanceId(u64);

impl InstanceId {
    pub(crate) fn new() -> Self {
        let id = NEXT_INSTANCE_ID.fetch_add(1, Ordering::Relaxed);
        assert!(id != 0, "global declaration birth identity overflow");
        Self(id)
    }
}

impl fmt::Debug for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InstanceId(..)")
    }
}
