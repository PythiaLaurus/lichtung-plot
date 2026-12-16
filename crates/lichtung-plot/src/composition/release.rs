//! Explicit-stack teardown for nested native Plot/Canvas ownership.

use std::sync::Arc;

use crate::builder::description::SharedPayload;
use crate::Canvas;

pub(crate) enum Pending {
    Plot(Arc<SharedPayload>),
    Canvas(Box<Canvas>),
    CanvasArc(Arc<Canvas>),
}

pub(crate) fn drain(mut pending: Vec<Pending>) {
    while let Some(node) = pending.pop() {
        match node {
            Pending::Plot(payload) => {
                if let Ok(mut payload) = Arc::try_unwrap(payload) {
                    payload.take_recursive_contents(&mut pending);
                }
            }
            Pending::Canvas(canvas) => (*canvas).take_recursive_contents(&mut pending),
            Pending::CanvasArc(canvas) => {
                if let Ok(canvas) = Arc::try_unwrap(canvas) {
                    canvas.take_recursive_contents(&mut pending);
                }
            }
        }
    }
}
