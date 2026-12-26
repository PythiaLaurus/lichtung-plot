//! Sparse callback ownership by canonical declaration path. The index contains
//! positions only; traversal and clearing see each stored Python edge once.

use std::collections::{HashMap, HashSet, TryReserveError};

use super::{
    callbacks, clone_roots, element_root_key, CallbackRoots, Canvas, ElementRef, ElementRole,
    ElementRootKey, ElementRootSlot, ElementSnapshot, LayerSlot, PanelPath, PanelRoots,
    PyCanvasOwner, PyMemoryError, PyResult, PyRuntimeError, Python, RootCapture,
};
use crate::owner::components::{self, Owner as _};
use lichtung_plot::elements::ElementQuery;

#[derive(Default)]
pub(super) struct PanelStore {
    entries: Vec<PanelRoots>,
    pub(super) by_panel: HashMap<PanelPath, HashMap<ElementRootSlot, usize>>,
}

impl PanelStore {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn iter(&self) -> std::slice::Iter<'_, PanelRoots> {
        self.entries.iter()
    }

    pub(super) fn try_reserve(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.entries.try_reserve(additional)?;
        self.by_panel.try_reserve(additional)
    }

    pub(super) fn push(&mut self, entry: PanelRoots) {
        if let Some(key) = &entry.key {
            let previous = self
                .by_panel
                .entry(key.panel.clone())
                .or_default()
                .insert(key.slot, self.entries.len());
            debug_assert!(previous.is_none());
        }
        self.entries.push(entry);
    }

    pub(super) fn swap_remove(&mut self, index: usize) -> PanelRoots {
        let old = self.entries.swap_remove(index);
        if let Some(key) = &old.key {
            let slots = self.by_panel.get_mut(&key.panel).expect("indexed panel");
            slots.remove(&key.slot);
            if slots.is_empty() {
                self.by_panel.remove(&key.panel);
            }
        }
        if let Some(key) = self.entries.get(index).and_then(|entry| entry.key.as_ref()) {
            *self
                .by_panel
                .get_mut(&key.panel)
                .expect("indexed panel")
                .get_mut(&key.slot)
                .expect("indexed slot") = index;
        }
        old
    }

    fn position(&self, key: &ElementRootKey) -> Option<usize> {
        self.by_panel.get(&key.panel)?.get(&key.slot).copied()
    }

    pub(super) fn retire_styled_guides(
        &mut self,
        before: &Canvas,
        after: &Canvas,
        retired: &mut Vec<crate::values::LegendContentRoots>,
    ) -> Vec<CallbackRoots> {
        let views = |path: &PanelPath| before.mounted_guides(path).zip(after.mounted_guides(path));
        let mut callbacks = Vec::new();
        for entry in &mut self.entries {
            let Some(key) = &entry.key else { continue };
            if let Some(binding) = &mut entry.binding {
                binding.roots.retire_styled_guides(
                    &key.panel,
                    &|path| {
                        let ((a, old), (b, new)) = views(path)?;
                        Some(((a, old?), (b, new?)))
                    },
                    retired,
                    &mut callbacks,
                );
            } else if let ElementRootSlot::PrimaryMark(index) = key.slot {
                if !entry.roots.is_empty()
                    && after.mounted_guides(&key.panel).is_some_and(|(_, style)| {
                        style.is_some_and(|s| {
                            crate::owner::CallbackSlot::replaced_by_style(index, s)
                        })
                    })
                {
                    callbacks.push(std::mem::take(&mut entry.roots));
                }
            } else if key.slot == ElementRootSlot::CanvasLegend
                && !entry.roots.is_empty()
                && views(&key.panel).is_some_and(|((a, _), (b, _))| a != b)
            {
                callbacks.push(std::mem::take(&mut entry.roots));
            }
        }
        callbacks
    }

    /// The supplier belongs to this placement, not to the content snapshot.
    /// Keep the key scoped through nested mounts, even when a sibling borrows
    /// the very same Output.
    pub(super) fn supplier_pins(
        &self,
        py: Python<'_>,
        panel: &PanelPath,
        placement: &lichtung_plot::composition::Placement,
    ) -> PyResult<CallbackRoots> {
        let pins = self
            .by_panel
            .get(panel)
            .and_then(|slots| slots.get(&ElementRootSlot::PlacementSupplier))
            .map_or(&[][..], |&index| self.entries[index].roots.as_slice());
        components::supplier_pins(py, placement, pins)
    }

    pub(super) fn declaration<'a>(
        &'a self,
        reference: &ElementRef,
        component: Option<usize>,
    ) -> impl Iterator<Item = &'a pyo3::Py<callbacks::CallbackHolder>> {
        use ElementRootSlot as Key;
        // Resolve only the keys this declaration can own. Scanning every
        // callback-bearing sibling here makes reading a whole plot quadratic.
        let slots = self.by_panel.get(reference.declaration().panel());
        let slot = reference.layer_slot();
        let primary = slot == Some(LayerSlot::Primary) && reference.role() == ElementRole::Layer;
        let keys = match slot {
            None => match component {
                Some(order) => [Some(Key::Component(order)), None, None],
                None => [Some(Key::Direct), Some(Key::Projection), None],
            },
            Some(_) if primary => [None; 3],
            Some(slot) => [
                Some(Key::PointColor(slot)),
                Some(Key::Extra(slot)),
                match slot {
                    LayerSlot::Added(id) => Some(Key::LayerExtra(id)),
                    _ => None,
                },
            ],
        };
        keys.into_iter()
            .flatten()
            .chain(primary.then_some(Key::PRIMARY).into_iter().flatten())
            .filter_map(move |key| slots?.get(&key))
            .flat_map(|index| &self.entries[*index].roots)
    }
}

impl components::Store for PanelStore {
    fn retained(&self, panel: &PanelPath, order: usize) -> PyResult<components::Retained<'_>> {
        let slots = self.by_panel.get(panel);
        let pins = |slot| {
            slots
                .and_then(|slots| slots.get(&slot))
                .map_or(&[][..], |&index| self.entries[index].roots.as_slice())
        };
        Ok(components::Retained {
            content: pins(ElementRootSlot::Component(order)),
            supplier: pins(ElementRootSlot::ComponentSupplier(order)),
        })
    }
}

impl std::ops::Index<usize> for PanelStore {
    type Output = PanelRoots;
    fn index(&self, index: usize) -> &Self::Output {
        &self.entries[index]
    }
}

fn memory(error: &TryReserveError) -> pyo3::PyErr {
    PyMemoryError::new_err(error.to_string())
}

/// Layout producers are resolved from their weak cells. For scientific
/// content the index selects only bindings and children of this declaration.
pub(super) fn direct_capture<'a>(
    py: Python<'_>,
    snapshot: &ElementSnapshot,
    sources: impl Iterator<Item = &'a pyo3::Py<callbacks::CallbackHolder>> + Clone,
) -> PyResult<RootCapture> {
    let mut capture = RootCapture::plain(Vec::new(), Vec::new());
    if sources.clone().next().is_none() {
        return Ok(capture);
    }
    let mut pins = callbacks::ElementCallbacks::index(py, sources.clone())?.direct(py, snapshot)?;
    if let ElementSnapshot::Layer(layer) = snapshot {
        let projection =
            callbacks::ElementCallbacks::panel_dependencies(py, sources, layer, &mut pins)?;
        capture
            .scoped
            .push((PanelPath::root(), ElementRootSlot::Projection, projection));
    }
    capture
        .scoped
        .push((PanelPath::root(), ElementRootSlot::Direct, pins));
    Ok(capture)
}

#[derive(Default)]
pub(super) struct Changes {
    retire: HashSet<ElementRootKey>,
    new: Vec<PanelRoots>,
}

impl Changes {
    pub(super) fn binding(
        canvas: &Canvas,
        panel: PanelPath,
        binding: Box<super::PanelBinding>,
    ) -> PyResult<Self> {
        let anchor = PyCanvasOwner::panel_anchor(canvas, &panel)
            .ok_or_else(|| PyRuntimeError::new_err("missing callback panel anchor"))?;
        let entry = PanelRoots::binding(anchor, panel, binding);
        Ok(Self {
            retire: HashSet::from([entry.key.clone().expect("panel binding")]),
            new: vec![entry],
        })
    }
    fn set(&mut self, canvas: &Canvas, key: ElementRootKey, roots: CallbackRoots) -> PyResult<()> {
        self.retire.try_reserve(1).map_err(|e| memory(&e))?;
        self.retire.insert(key.clone());
        if !roots.is_empty() {
            let anchor = PyCanvasOwner::panel_anchor(canvas, &key.panel)
                .ok_or_else(|| PyRuntimeError::new_err("missing callback panel anchor"))?;
            self.new.try_reserve(1).map_err(|e| memory(&e))?;
            self.new.push(PanelRoots {
                binding: None,
                anchor,
                key: Some(key),
                roots,
                projection_roots: Vec::new(),
            });
        }
        Ok(())
    }

    /// Reconcile only callback-bearing direct panels touched by this batch.
    /// A child replacement consumes its new template but keeps the host's
    /// bindings. A root replacement instead owns the incoming closed domain.
    fn direct(
        &mut self,
        py: Python<'_>,
        canvas: &Canvas,
        store: Option<&PanelStore>,
        reference: &ElementRef,
        incoming: &[pyo3::Py<callbacks::CallbackHolder>],
    ) -> PyResult<()> {
        let data = element_root_key(reference, ElementRootSlot::Direct);
        let projection = element_root_key(reference, ElementRootSlot::Projection);
        if self.retire.contains(&data) {
            return Ok(());
        }
        let sources = [&data, &projection]
            .into_iter()
            .filter_map(|key| {
                store.and_then(|entries| entries.position(key).map(|index| &entries[index].roots))
            })
            .flatten()
            .chain(incoming);
        self.retire.try_reserve(2).map_err(|e| memory(&e))?;
        self.retire.insert(data.clone());
        self.retire.insert(projection.clone());
        if sources.clone().next().is_none() {
            return Ok(());
        }
        let roots = canvas
            .elements(ElementQuery::root().panel(data.panel.clone()))
            .map_err(crate::native_error)?;
        if let Some(root) = roots.first() {
            let snapshot = canvas.read_element(root).map_err(crate::native_error)?;
            for (_, slot, pins) in direct_capture(py, &snapshot, sources)?.scoped {
                self.set(canvas, element_root_key(root, slot), pins)?;
            }
        }
        Ok(())
    }

    /// Reconcile each external supplier once against the *whole* candidate,
    /// even when neither the old nor the new mark has any Python producers.
    fn supplier(
        &mut self,
        py: Python<'_>,
        canvas: &Canvas,
        store: &PanelStore,
        reference: &ElementRef,
    ) -> PyResult<()> {
        let key = element_root_key(reference, ElementRootSlot::PlacementSupplier);
        if !self.retire.contains(&key) {
            if let Some(placement) = canvas.free_panel_placement(&key.panel) {
                let pins = store.supplier_pins(py, &key.panel, placement)?;
                self.set(canvas, key, pins)?;
            }
        }
        Ok(())
    }

    pub(super) fn fields(
        py: Python<'_>,
        before: &Canvas,
        canvas: &Canvas,
        store: &PanelStore,
        refs: &[ElementRef],
        edit: Option<components::Edit<'_>>,
    ) -> PyResult<Self> {
        let mut changes = Self::default();
        let Some(edit @ components::Edit::Fields { color }) = edit else {
            return Ok(changes);
        };
        let mut components = components::Changes::default();
        for reference in refs {
            if reference.layer_slot().is_none() {
                if components.change(py, before, canvas, store, reference, edit)? {
                    continue;
                }
                changes.supplier(py, canvas, store, reference)?;
            }
            let Some(incoming) = color else {
                continue;
            };
            if reference.selection().is_some() || reference.is_occurrence_restricted() {
                continue;
            }
            if let Some(slot) = reference.layer_slot() {
                let key = element_root_key(reference, ElementRootSlot::PointColor(slot));
                if !changes.retire.contains(&key) {
                    changes.set(canvas, key, clone_roots(py, incoming)?)?;
                }
            } else {
                changes.direct(py, canvas, Some(store), reference, incoming)?;
            }
        }
        changes.components(py, canvas, store, components)?;
        Ok(changes)
    }

    fn retire_layer(&mut self, reference: &ElementRef, slot: LayerSlot) -> PyResult<()> {
        self.retire.try_reserve(3).map_err(|e| memory(&e))?;
        self.retire.insert(element_root_key(
            reference,
            ElementRootSlot::PointColor(slot),
        ));
        self.retire
            .insert(element_root_key(reference, ElementRootSlot::Extra(slot)));
        if let LayerSlot::Added(id) = slot {
            self.retire
                .insert(element_root_key(reference, ElementRootSlot::LayerExtra(id)));
        }
        Ok(())
    }

    pub(super) fn remove(
        py: Python<'_>,
        before: &Canvas,
        canvas: &Canvas,
        store: &PanelStore,
        refs: &[ElementRef],
    ) -> PyResult<Self> {
        let mut changes = Self::default();
        let mut components = components::Changes::default();
        for reference in refs {
            if let Some(slot) = reference.layer_slot() {
                if reference.role() == ElementRole::Layer {
                    changes.retire_layer(reference, slot)?;
                } else if let LayerSlot::Added(id) = slot {
                    let key = element_root_key(reference, ElementRootSlot::LayerExtra(id));
                    if !changes.retire.contains(&key) {
                        if let Some(index) = store.position(&key) {
                            let pins = canvas.added_layer_pins(
                                py,
                                &key.panel,
                                id,
                                &store[index].roots,
                                &[],
                            )?;
                            changes.set(canvas, key, pins)?;
                        }
                    }
                }
            } else if !components.change(
                py,
                before,
                canvas,
                store,
                reference,
                components::Edit::Remove,
            )? {
                changes.direct(py, canvas, Some(store), reference, &[])?;
                changes.supplier(py, canvas, store, reference)?;
            }
        }
        changes.components(py, canvas, store, components)?;
        Ok(changes)
    }

    pub(super) fn replace(
        py: Python<'_>,
        before: &Canvas,
        canvas: &Canvas,
        store: &PanelStore,
        target: &ElementRef,
        mut incoming: CallbackRoots,
    ) -> PyResult<Self> {
        let mut changes = Self::default();
        let Some(slot) = target.layer_slot() else {
            let mut components = components::Changes::default();
            if components.change(
                py,
                before,
                canvas,
                store,
                target,
                components::Edit::Replace(&incoming),
            )? {
                changes.components(py, canvas, store, components)?;
                return Ok(changes);
            }
            let previous = (target.role() != ElementRole::Layer).then_some(store);
            changes.direct(py, canvas, previous, target, &incoming)?;
            changes.supplier(py, canvas, store, target)?;
            return Ok(changes);
        };
        let root = target.role() == ElementRole::Layer;
        let destination = match slot {
            LayerSlot::Added(id) => ElementRootSlot::LayerExtra(id),
            _ if root => ElementRootSlot::PointColor(slot),
            _ => ElementRootSlot::Extra(slot),
        };
        let key = element_root_key(target, destination);
        if root {
            changes.retire_layer(target, slot)?;
        } else if let LayerSlot::Added(id) = slot {
            let previous = store
                .position(&key)
                .map_or(&[][..], |i| store[i].roots.as_slice());
            incoming = canvas.added_layer_pins(py, &key.panel, id, previous, &incoming)?;
        } else if let Some(index) = store.position(&key) {
            incoming.extend(clone_roots(py, &store[index].roots)?);
        }
        changes.set(canvas, key, incoming)?;
        Ok(changes)
    }

    pub(super) fn movement(
        py: Python<'_>,
        before: &Canvas,
        canvas: &Canvas,
        store: &PanelStore,
        first: Option<&ElementRef>,
    ) -> PyResult<Self> {
        let components = components::Changes::movement(before, canvas, first)?;
        let mut changes = Self::default();
        changes.components(py, canvas, store, components)?;
        Ok(changes)
    }

    /// Content and projection pins have separate freeze lifetimes but
    /// follow the same mixed component order, including non-local floats.
    fn components(
        &mut self,
        py: Python<'_>,
        canvas: &Canvas,
        store: &PanelStore,
        components: components::Changes,
    ) -> PyResult<()> {
        use ElementRootSlot::{Component, ComponentProjection, ComponentSupplier};
        if components
            .scopes
            .values()
            .any(|s| !s.moves.is_empty() || !s.removed.is_empty())
        {
            for entry in store.iter() {
                let (Some(binding), Some(key)) = (&entry.binding, &entry.key) else {
                    continue;
                };
                let mut local = components.structure_at(&key.panel, &binding.roots)?;
                if !local.scopes.is_empty() {
                    let mut staged = binding.copy(py)?;
                    local.apply(py, &mut staged.roots)?;
                    self.retire.try_reserve(1).map_err(|e| memory(&e))?;
                    self.new.try_reserve(1).map_err(|e| memory(&e))?;
                    self.retire.insert(key.clone());
                    self.new.push(PanelRoots::binding(
                        entry.anchor.clone(),
                        key.panel.clone(),
                        staged,
                    ));
                }
            }
        }
        for (panel, mut scope) in components.scopes {
            let key = |slot| ElementRootKey {
                panel: panel.clone(),
                slot,
            };
            scope.removed.sort_unstable();
            let compact = |order: usize| order - scope.removed.partition_point(|&i| i < order);
            if let Some(slots) = store.by_panel.get(&panel) {
                // Every moved destination is also a source in the permutation,
                // even if its own group of callbacks is empty.
                for (from, to) in scope.moves {
                    for slot in [Component, ComponentProjection, ComponentSupplier] {
                        if let Some(&index) = slots.get(&slot(from)) {
                            self.retire.try_reserve(1).map_err(|e| memory(&e))?;
                            self.retire.insert(key(slot(from)));
                            self.set(
                                canvas,
                                key(slot(to)),
                                callbacks::clone_live_roots(py, &store[index].roots)?,
                            )?;
                        }
                    }
                }
                if let Some(&first) = scope.removed.first() {
                    for (&slot, &index) in slots {
                        let (order, destination) = match slot {
                            Component(i) => (i, Component(compact(i))),
                            ComponentProjection(i) => (i, ComponentProjection(compact(i))),
                            ComponentSupplier(i) => (i, ComponentSupplier(compact(i))),
                            _ => continue,
                        };
                        if order < first {
                            continue;
                        }
                        self.retire.try_reserve(1).map_err(|e| memory(&e))?;
                        self.retire.insert(key(slot));
                        let updated = match slot {
                            Component(_) => scope.writes.contains_key(&order),
                            ComponentSupplier(_) => scope.suppliers.contains_key(&order),
                            _ => false,
                        };
                        if !updated && scope.removed.binary_search(&order).is_err() {
                            self.set(
                                canvas,
                                key(destination),
                                clone_roots(py, &store[index].roots)?,
                            )?;
                        }
                    }
                }
            }
            for (order, pins) in scope.suppliers {
                self.set(canvas, key(ComponentSupplier(compact(order))), pins)?;
            }
            for (order, pins) in scope.writes {
                self.set(canvas, key(Component(compact(order))), pins)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply(
        &mut self,
        store: &mut PanelStore,
        retired: &mut Vec<PanelRoots>,
    ) -> PyResult<()> {
        store.try_reserve(self.new.len()).map_err(|e| memory(&e))?;
        retired
            .try_reserve(self.retire.len())
            .map_err(|e| memory(&e))?;
        for key in &self.retire {
            if let Some(index) = store.position(key) {
                retired.push(store.swap_remove(index));
            }
        }
        for entry in self.new.drain(..) {
            store.push(entry);
        }
        Ok(())
    }
}
