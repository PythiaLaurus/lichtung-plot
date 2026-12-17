//! Explicit-stack teardown for nested native Plot/Canvas ownership.

use std::sync::Arc;

use crate::builder::description::SharedPayload;
use crate::canvas::Placements;

pub(crate) enum Pending {
    Plot(Arc<SharedPayload>),
    Canvas(Placements),
}

// Atomically consume each share with into_inner. Dropping an Err(Arc) from
// try_unwrap could restart recursive teardown during concurrent releases.
pub(crate) fn drain(mut pending: Vec<Pending>) {
    while let Some(node) = pending.pop() {
        match node {
            Pending::Plot(payload) => {
                if let Some(mut payload) = Arc::into_inner(payload) {
                    payload.take_recursive_contents(&mut pending);
                }
            }
            Pending::Canvas(mut placements) => placements.take_recursive_contents(&mut pending),
        }
    }
}
