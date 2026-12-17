//! Draws run synchronously at attachment, with the current operation's
//! exception slot and Python pins. A nested edit owns a different batch.

use super::{gc, invoke, operation, CallbackHolder, CallbackKind, CallbackRoots, CallbackSite};
use crate::owner::DrawnPanel;
use lichtung_plot::{data::PanelDraw, operation::OperationOptions, Faceted};
use pyo3::{exceptions::PyTypeError, prelude::*};

pub(crate) fn panel_function(
    callable: &Bound<'_, PyAny>,
    overlay: bool,
) -> PyResult<(PanelDraw, Py<CallbackHolder>)> {
    if !callable.is_callable() {
        return Err(PyTypeError::new_err("panel draw must be callable"));
    }
    let (target, holder) = gc::recoverable_holder(callable.py(), callable)?;
    let draw = PanelDraw::function(move |panel| {
        let frame = operation::current_frame()?;
        let (plot, snapshot) = invoke(
            &target,
            CallbackKind::PanelDraw,
            CallbackSite::panel(panel.path()),
            |py, f| {
                let pin = gc::pin_holder(py, &target)?;
                DrawnPanel::call(py, f, panel, overlay, pin)
            },
        )?;
        let mut snapshots = frame
            .panels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        snapshots
            .try_reserve(1)
            .map_err(|e| lichtung_plot::Error::Data(format!("panel callback roots: {e}").into()))?;
        snapshots.push(snapshot);
        Ok(plot)
    });
    Ok((draw, holder))
}

pub(crate) fn draw_batch(
    py: Python<'_>,
    pins: CallbackRoots,
    build: impl FnOnce() -> lichtung_plot::Result<Faceted> + Send,
) -> PyResult<(Faceted, Vec<DrawnPanel>)> {
    super::with_operation(py, pins, None, OperationOptions::default(), move |_| {
        let frame = operation::current_frame()?;
        let root = build()?;
        let snapshots = std::mem::take(
            &mut *frame
                .panels
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        Ok((root, snapshots))
    })
}
