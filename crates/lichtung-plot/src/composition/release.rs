//! Explicit-stack teardown for nested native Plot/Canvas ownership.

use std::sync::Arc;

use crate::builder::PlotDescription;
use crate::Canvas;

pub(crate) enum Pending {
    Plot(Box<PlotDescription>),
    Canvas(Box<Canvas>),
}

pub(crate) fn drain(mut pending: Vec<Pending>) {
    while let Some(node) = pending.pop() {
        match node {
            Pending::Plot(plot) => {
                let payload = (*plot).into_payload();
                if let Ok(mut payload) = Arc::try_unwrap(payload) {
                    payload.take_recursive_contents(&mut pending);
                }
            }
            Pending::Canvas(mut canvas) => {
                canvas.take_recursive_contents(&mut pending);
            }
        }
    }
}
