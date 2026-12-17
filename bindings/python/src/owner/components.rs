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
use crate::callbacks::{self, CallbackHolder, ElementCallbacks};
use crate::values::{elements::PyElement, object_model::snapshot_to_py_with_roots};

pub(super) trait Owner {
    fn info(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementInfo>;
    fn roots(&self, panel: &PanelPath) -> lichtung_plot::Result<Vec<ElementRef>>;
    fn snapshot(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementSnapshot>;

    /// Local layouts pin their own weak cells, so reading a leaf needs
    /// neither the whole component's pins nor its ancestors' snapshots.
    fn read_declaration<'a, I>(
        &self,
        py: Python<'_>,
        reference: &ElementRef,
        sources: impl FnOnce(Option<usize>) -> PyResult<I>,
    ) -> PyResult<Py<PyAny>>
    where
        I: IntoIterator<Item = &'a Py<CallbackHolder>>,
    {
        let snapshot = self.snapshot(reference).map_err(crate::native_error)?;
        let (snapshot, component) = match snapshot {
            ElementSnapshot::Element(element) if reference.layer_slot().is_none() => {
                if self
                    .info(reference)
                    .map_err(crate::native_error)?
                    .attachment()
                    == ElementAttachment::Component
                {
                    let selected = PyElement::local_snapshot(py, element)?;
                    return Ok(Py::new(py, selected)?.into_any());
                }
                (ElementSnapshot::Element(element), None)
            }
            other => (other, self.component_order(reference)?),
        };
        snapshot_to_py_with_roots(py, snapshot, sources(component)?)
    }

    /// A child's order is relative to its parent, never the mixed component
    /// list. Resolve just its ancestry, not the other roots on this panel.
    fn component_order(&self, reference: &ElementRef) -> PyResult<Option<usize>> {
        if reference.layer_slot().is_some() {
            return Ok(None);
        }
        let mut info = self.info(reference).map_err(crate::native_error)?;
        if info.attachment() != ElementAttachment::Component {
            return Ok(None);
        }
        while let Some(parent) = info.parent() {
            info = self.info(parent).map_err(crate::native_error)?;
        }
        Ok(Some(info.order()))
    }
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
    // Whole attachments move. A content edit only changes the layout pins.
    pub(super) moves: BTreeMap<usize, usize>,
    pub(super) writes: BTreeMap<usize, CallbackRoots>,
    pub(super) removed: Vec<usize>,
    visited: HashSet<ElementRef>,
}

fn memory(error: &std::collections::TryReserveError) -> PyErr {
    PyMemoryError::new_err(error.to_string())
}

fn mismatch() -> PyErr {
    PyRuntimeError::new_err("Plot Element component has no matching callback slot")
}

impl Changes {
    fn scope(&mut self, panel: &PanelPath) -> PyResult<&mut Scope> {
        self.scopes.try_reserve(1).map_err(|e| memory(&e))?;
        Ok(self.scopes.entry(panel.clone()).or_default())
    }

    /// Return false for a Canvas panel (also slotless). A root replacement
    /// takes the supplied pins. For child edits pin the surviving native
    /// tree once per affected component, including repeated uses of one holder.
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
                scope.moves.insert(from, to);
            }
        }
        Ok(changes)
    }

    /// Check all destinations and reserve retirement space before changing
    /// any edge. Drop returned groups only outside the mutable owner borrow.
    pub(super) fn apply_plot(
        &mut self,
        py: Python<'_>,
        roots: &mut PlotRoots,
    ) -> PyResult<Vec<CallbackRoots>> {
        let mut retired = Vec::new();
        let mut count = 0;
        for (panel, changes) in &self.scopes {
            let scope = roots.roots_at(panel)?.ok_or_else(mismatch)?;
            let slot = |order: &usize| {
                scope
                    .components
                    .get(*order)
                    .filter(|slot| slot.content().is_some())
                    .ok_or_else(mismatch)
            };
            for order in changes.moves.keys() {
                for group in slot(order)?.root_groups() {
                    callbacks::ensure_live(py, group)?;
                }
            }
            for order in changes.writes.keys().chain(&changes.removed) {
                slot(order)?;
            }
            // A removed Placement may own both kinds of projection pins.
            count += changes.writes.len() + 3 * changes.removed.len();
        }
        retired.try_reserve(count).map_err(|e| memory(&e))?;
        for (panel, changes) in &mut self.scopes {
            let slots = &mut roots
                .roots_at_mut(panel)?
                .expect("validated Plot scope")
                .components;
            // The native permutation is a union of cycles. Rotate whole
            // attachments, including both projection groups, without cloning.
            while let Some((start, mut next)) = changes.moves.pop_first() {
                while next != start {
                    slots.swap(start, next);
                    next = changes
                        .moves
                        .remove(&next)
                        .expect("complete movement cycle");
                }
            }
            for (&order, incoming) in &mut changes.writes {
                let pins = slots[order].content_mut();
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
                        retired.push(std::mem::take(slot.content_mut()));
                        if let ComponentRoots::Placement(pins) = slot {
                            retired.push(std::mem::take(&mut pins.projection_roots));
                            retired.push(std::mem::take(&mut pins.supplier_projection_roots));
                        }
                    }
                    keep
                });
            }
        }
        Ok(retired)
    }
}

impl ComponentRoots {
    pub(super) fn content(&self) -> Option<&CallbackRoots> {
        match self {
            Self::Element(pins) => Some(pins),
            Self::Placement(pins) => Some(&pins.roots),
            _ => None,
        }
    }

    fn content_mut(&mut self) -> &mut CallbackRoots {
        match self {
            Self::Element(pins) => pins,
            Self::Placement(pins) => &mut pins.roots,
            _ => unreachable!("validated component content"),
        }
    }
}
