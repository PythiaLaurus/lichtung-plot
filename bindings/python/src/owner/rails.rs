//! Stage Python layout edges against the same Plot occurrence as the native
//! structural edit. Orders are temporary addresses in the *old* component
//! list, never identities. No layout callback runs during reconciliation.

use std::collections::{BTreeMap, HashMap, HashSet};

use lichtung_plot::{
    elements::{ElementAttachment, ElementInfo, ElementQuery, ElementRef, ElementSnapshot},
    layout::PanelPath,
    Canvas,
};
use pyo3::{
    exceptions::{PyMemoryError, PyRuntimeError},
    prelude::*,
};

use super::{CallbackRoots, ComponentRoots, NativePlot, PlotRoots};
use crate::callbacks::ElementCallbacks;

pub(super) trait Owner {
    fn info(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementInfo>;
    fn roots(&self, panel: &PanelPath) -> lichtung_plot::Result<Vec<ElementRef>>;
    fn snapshot(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementSnapshot>;
}

impl Owner for NativePlot {
    fn info(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementInfo> {
        all_families!(call_configs, self, config => config.native.element_info(reference))
    }

    fn roots(&self, panel: &PanelPath) -> lichtung_plot::Result<Vec<ElementRef>> {
        let query = ElementQuery::root().panel(panel.clone());
        all_families!(call_configs, self, config => config.native.elements(query))
    }

    fn snapshot(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementSnapshot> {
        all_families!(call_configs, self, config => config.native.read_element(reference))
    }
}

impl Owner for Canvas {
    fn info(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementInfo> {
        self.element_info(reference)
    }

    fn roots(&self, panel: &PanelPath) -> lichtung_plot::Result<Vec<ElementRef>> {
        self.elements(ElementQuery::root().panel(panel.clone()))
    }

    fn snapshot(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementSnapshot> {
        self.read_element(reference)
    }
}

#[derive(Default)]
pub(super) struct Changes {
    pub(super) scopes: HashMap<PanelPath, Scope>,
}

#[derive(Default)]
pub(super) struct Scope {
    pub(super) writes: BTreeMap<usize, CallbackRoots>,
    pub(super) removed: Vec<usize>,
    visited: HashSet<ElementRef>,
}

fn memory(error: &std::collections::TryReserveError) -> PyErr {
    PyMemoryError::new_err(error.to_string())
}

fn mismatch() -> PyErr {
    PyRuntimeError::new_err("Plot Element rail has no matching callback slot")
}

impl Changes {
    fn scope(&mut self, panel: &PanelPath) -> PyResult<&mut Scope> {
        self.scopes.try_reserve(1).map_err(|e| memory(&e))?;
        Ok(self.scopes.entry(panel.clone()).or_default())
    }

    /// Return false for a Canvas panel (also slotless). A root replacement
    /// takes the supplied pins. For child edits pin the surviving native
    /// tree once per affected rail, including repeated uses of one holder.
    pub(super) fn change(
        &mut self,
        py: Python<'_>,
        before: &impl Owner,
        after: &impl Owner,
        target: &ElementRef,
        replacement: Option<&mut CallbackRoots>,
    ) -> PyResult<bool> {
        let mut info = before.info(target).map_err(crate::native_error)?;
        if info.attachment() != ElementAttachment::Component {
            return Ok(false);
        }
        let scope = self.scope(target.panel())?;
        if info.parent().is_none() {
            if let Some(pins) = replacement {
                scope.writes.insert(info.order(), std::mem::take(pins));
            } else {
                scope.removed.try_reserve(1).map_err(|e| memory(&e))?;
                scope.removed.push(info.order());
            }
        } else {
            while let Some(parent) = info.parent() {
                // A previous descendant has already pinned this entire
                // candidate branch. Do not walk shared ancestors again.
                scope.visited.try_reserve(1).map_err(|e| memory(&e))?;
                if !scope.visited.insert(parent.clone()) {
                    return Ok(true);
                }
                info = before.info(parent).map_err(crate::native_error)?;
            }
            let snapshot = after
                .snapshot(info.reference())
                .map_err(crate::native_error)?;
            scope.writes.insert(
                info.order(),
                ElementCallbacks::default().direct(py, &snapshot)?,
            );
        }
        Ok(true)
    }

    /// Only a root movement permutes component slots. Resolve the same
    /// surviving births in both versions, once for the whole movement.
    pub(super) fn movement(
        before: &impl Owner,
        after: &impl Owner,
        first: Option<&ElementRef>,
        mut pins: impl FnMut(&PanelPath, usize) -> PyResult<CallbackRoots>,
    ) -> PyResult<Self> {
        let mut changes = Self::default();
        let Some(first) = first.filter(|r| r.layer_slot().is_none()) else {
            return Ok(changes);
        };
        let info = before.info(first).map_err(crate::native_error)?;
        if info.attachment() != ElementAttachment::Component || info.parent().is_some() {
            return Ok(changes);
        }
        let panel = first.panel();
        let scope = changes.scope(panel)?;
        for root in before.roots(panel).map_err(crate::native_error)? {
            if root.layer_slot().is_some() {
                continue;
            }
            let from = before.info(&root).map_err(crate::native_error)?.order();
            let to = after.info(&root).map_err(crate::native_error)?.order();
            if from != to {
                scope.writes.insert(to, pins(panel, from)?);
            }
        }
        Ok(changes)
    }

    /// Check all destinations and reserve retirement space before changing
    /// any edge. Drop returned groups only outside the mutable owner borrow.
    pub(super) fn apply_plot(&mut self, roots: &mut PlotRoots) -> PyResult<Vec<CallbackRoots>> {
        let mut retired = Vec::new();
        let mut count = 0;
        for (panel, changes) in &self.scopes {
            let scope = roots.roots_at(panel)?.ok_or_else(mismatch)?;
            for &order in changes.writes.keys().chain(&changes.removed) {
                if !matches!(
                    scope.components.get(order),
                    Some(ComponentRoots::Element(_))
                ) {
                    return Err(mismatch());
                }
            }
            count += changes.writes.len() + changes.removed.len();
        }
        retired.try_reserve(count).map_err(|e| memory(&e))?;
        for (panel, changes) in &mut self.scopes {
            let slots = &mut roots
                .roots_at_mut(panel)?
                .expect("validated Plot scope")
                .components;
            for (&order, incoming) in &mut changes.writes {
                let ComponentRoots::Element(pins) = &mut slots[order] else {
                    unreachable!()
                };
                retired.push(std::mem::replace(pins, std::mem::take(incoming)));
            }
            if !changes.removed.is_empty() {
                changes.removed.sort_unstable();
                let mut removed = changes.removed.iter().copied().peekable();
                let mut order = 0;
                slots.retain_mut(|slot| {
                    let keep = removed.next_if_eq(&order).is_none();
                    order += 1;
                    if !keep {
                        let ComponentRoots::Element(pins) = slot else {
                            unreachable!()
                        };
                        retired.push(std::mem::take(pins));
                    }
                    keep
                });
            }
        }
        Ok(retired)
    }
}

impl PlotRoots {
    pub(super) fn rail_pins(
        &self,
        py: Python<'_>,
        panel: &PanelPath,
        order: usize,
    ) -> PyResult<CallbackRoots> {
        let Some(ComponentRoots::Element(pins)) = self
            .roots_at(panel)?
            .and_then(|scope| scope.components.get(order))
        else {
            return Err(mismatch());
        };
        crate::callbacks::clone_live_roots(py, pins)
    }
}
