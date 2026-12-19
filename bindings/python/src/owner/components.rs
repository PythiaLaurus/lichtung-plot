//! Stage Python callback edges against the same Plot occurrence as the native
//! edit. Orders are temporary addresses in the *old* component
//! list, never identities. No layout callback runs during reconciliation.

use std::collections::{BTreeMap, HashMap, HashSet};

use lichtung_plot::{
    composition::{Composite, Placement},
    elements::{
        ElementAttachment, ElementEdit, ElementEditField, ElementInfo, ElementQuery, ElementRef,
        ElementSnapshot, LayerSlot,
    },
    layout::{PanelPath, PlotComponents},
    Canvas, Faceted,
};
use pyo3::{
    exceptions::{PyMemoryError, PyRuntimeError},
    prelude::*,
};

use super::{
    CallbackRoots, ComponentRoots, NativePlot, PlacementRoots, PlotRoots, PlotScopeRoots,
    TableRoots,
};
use crate::callbacks::{self, CallbackHolder, ElementCallbacks};
use crate::values::object_model::snapshot_to_py_with_roots;

mod style;

pub(super) trait Owner {
    fn info(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementInfo>;
    fn roots(&self, panel: &PanelPath) -> lichtung_plot::Result<Vec<ElementRef>>;
    fn snapshot(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementSnapshot>;
    fn placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> lichtung_plot::Result<Option<&Placement>>;

    /// A child edit keeps the authored layer's bindings and siblings. Select
    /// their actual producers from the candidate, including any new subtree.
    fn added_layer_pins(
        &self,
        py: Python<'_>,
        panel: &PanelPath,
        id: usize,
        previous: Pins<'_>,
        incoming: Pins<'_>,
    ) -> PyResult<CallbackRoots> {
        if previous.is_empty() && incoming.is_empty() {
            return Ok(Vec::new());
        }
        let Some(layer) = self
            .roots(panel)
            .map_err(crate::native_error)?
            .into_iter()
            .find(|r| r.layer_slot() == Some(LayerSlot::Added(id)))
        else {
            // A batch can remove the entire layer.
            return Ok(Vec::new());
        };
        let snapshot = self.snapshot(&layer).map_err(crate::native_error)?;
        ElementCallbacks::index(py, previous.iter().chain(incoming))?.direct(py, &snapshot)
    }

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
        snapshot_to_py_with_roots(py, snapshot, || sources(self.component_order(reference)?))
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

    fn placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> lichtung_plot::Result<Option<&Placement>> {
        all_families!(call_configs, self, config => config.native.component_placement(panel, order))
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

    fn placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> lichtung_plot::Result<Option<&Placement>> {
        self.component_placement(panel, order)
    }
}

impl Owner for Faceted {
    fn info(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementInfo> {
        self.element_info(reference)
    }

    fn roots(&self, panel: &PanelPath) -> lichtung_plot::Result<Vec<ElementRef>> {
        self.elements(ElementQuery::root().panel(panel.clone()))
    }

    fn snapshot(&self, reference: &ElementRef) -> lichtung_plot::Result<ElementSnapshot> {
        self.read_element(reference)
    }

    fn placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> lichtung_plot::Result<Option<&Placement>> {
        self.component_placement(panel, order)
    }
}

type Pins<'a> = &'a [Py<CallbackHolder>];

pub(super) struct Retained<'a> {
    pub(super) content: Pins<'a>,
    pub(super) supplier: Pins<'a>,
}

pub(super) trait Store {
    fn retained(&self, panel: &PanelPath, order: usize) -> PyResult<Retained<'_>>;
}

pub(super) fn retained_in(scope: Option<&PlotScopeRoots>, order: usize) -> PyResult<Retained<'_>> {
    let slot = scope
        .and_then(|scope| scope.components.get(order))
        .ok_or_else(mismatch)?;
    Ok(Retained {
        content: slot.content().ok_or_else(mismatch)?,
        supplier: match slot {
            ComponentRoots::Placement(pins) => &pins.supplier_projection_roots,
            _ => &[],
        },
    })
}

impl PlotRoots {
    /// Restore the same occurrence-local slots used by live Plot edits and detach.
    pub(super) fn restore_projections(
        &mut self,
        py: Python<'_>,
        scopes: Vec<(PanelPath, PlotComponents<'_>)>,
        retained: &crate::recipe::RetainedRoots,
    ) -> PyResult<()> {
        for (path, views) in scopes {
            let mut restored = PlotRoots::default();
            restored.restore_components(views)?;
            for (slot, view) in restored.root.components.iter_mut().zip(views) {
                match slot {
                    ComponentRoots::Placement(pins) => {
                        *pins = retained
                            .placement(py, view.get_placement().expect("placement slot"))?;
                    }
                    ComponentRoots::Fixed(pins) => {
                        if let Some(output) = view
                            .get_output()
                            .or_else(|| view.get_composite().map(Composite::output))
                        {
                            *pins = retained.fixed(py, output)?;
                        }
                    }
                    _ => {}
                }
            }
            self.roots_at_mut_or_insert(&path)?.components = restored.root.components;
        }
        Ok(())
    }

    /// Initialize the component slots before installing any recipe callbacks. A
    /// detached Python-authored panel already owns its slots and their pins.
    pub(super) fn restore_components(&mut self, views: PlotComponents<'_>) -> PyResult<()> {
        let slots = &mut self.root.components;
        if !slots.is_empty() {
            return Ok(());
        }
        slots.try_reserve(views.len()).map_err(|e| memory(&e))?;
        for view in views {
            let slot = if view.get_grid_lines().is_some() {
                ComponentRoots::GridLines(super::AxisRoots::default())
            } else if view.get_axis().is_some() {
                ComponentRoots::Axis(super::AxisRoots::default())
            } else if view.get_ticks().is_some() {
                ComponentRoots::Ticks(super::AxisRoots::default())
            } else if let Some(legend) = view.get_legend() {
                let lichtung_plot::guides::LegendSource::Groups(groups) = legend.source() else {
                    return Err(mismatch());
                };
                let mut roots = Vec::new();
                roots.try_reserve(groups.len()).map_err(|e| memory(&e))?;
                roots.resize_with(groups.len(), Vec::new);
                ComponentRoots::Legend(roots)
            } else if view.get_legend_group().is_some() {
                ComponentRoots::LegendGroup(Vec::new())
            } else if view.get_legend_entry().is_some() {
                ComponentRoots::LegendEntry(Vec::new())
            } else if view.get_legend_symbol().is_some() {
                ComponentRoots::LegendSymbol(Vec::new())
            } else if view.get_table().is_some() {
                ComponentRoots::Table(Box::new(TableRoots::empty()))
            } else if view.get_text().is_some() {
                ComponentRoots::Text
            } else if view.get_text_panel().is_some() {
                ComponentRoots::TextPanel
            } else if view.get_output().is_some()
                || view.get_composite().is_some()
                || view.get_drawn_element().is_some()
                || view.get_image_asset().is_some()
            {
                ComponentRoots::Fixed(Vec::new())
            } else if view.get_element().is_some() {
                ComponentRoots::Element(vec![])
            } else if view.get_placement().is_some() {
                ComponentRoots::Placement(PlacementRoots::new(vec![], vec![], vec![]))
            } else {
                return Err(PyRuntimeError::new_err(
                    "cannot restore a non-recipe Plot component without its callback roots",
                ));
            };
            slots.push(slot);
        }
        Ok(())
    }
}

impl Store for PlotRoots {
    fn retained(&self, panel: &PanelPath, order: usize) -> PyResult<Retained<'_>> {
        retained_in(self.roots_at(panel)?, order)
    }
}

pub(super) trait RootAccess {
    fn scope(&self, panel: &PanelPath) -> PyResult<Option<&PlotScopeRoots>>;
    fn scope_mut(&mut self, panel: &PanelPath) -> PyResult<Option<&mut PlotScopeRoots>>;
}

impl RootAccess for PlotRoots {
    fn scope(&self, panel: &PanelPath) -> PyResult<Option<&PlotScopeRoots>> {
        self.roots_at(panel)
    }

    fn scope_mut(&mut self, panel: &PanelPath) -> PyResult<Option<&mut PlotScopeRoots>> {
        self.roots_at_mut(panel)
    }
}

/// Only this installation's previously retained external transforms are
/// available. Never use content transforms or a sibling's supplier.
pub(super) fn supplier_pins(
    py: Python<'_>,
    placement: &Placement,
    retained: Pins<'_>,
) -> PyResult<CallbackRoots> {
    let required = placement
        .external_projection_transform_ids()
        .map_err(crate::native_error)?;
    if required.is_empty() {
        return Ok(Vec::new());
    }
    let available = callbacks::projection_root_identities(py, retained)?;
    if required.iter().any(|id| !available.contains(id)) {
        return Err(crate::data_error(
            "editing placement content requires an external projection supplier callback that is no longer retained; supply a complete Placement with the required supplier transforms",
        ));
    }
    callbacks::retain_projection_roots(py, callbacks::clone_live_roots(py, retained)?, required)
}

#[derive(Clone, Copy)]
pub(super) enum Edit<'a> {
    Remove,
    Replace(Pins<'a>),
    Fields { color: Option<Pins<'a>> },
}

impl<'a> Edit<'a> {
    pub(super) fn fields(edits: &[ElementEdit], pins: Pins<'a>) -> Option<Self> {
        use ElementEditField as Field;
        let color = edits
            .iter()
            .any(|edit| edit.field() == Field::PointColor)
            .then_some(pins);
        let projection = edits.iter().any(|edit| {
            matches!(
                edit.field(),
                Field::Transform | Field::Clip | Field::Visible
            )
        });
        (color.is_some() || projection).then_some(Self::Fields { color })
    }
}

/// Select the surviving declaration's bindings, transforms and mark
/// formatters, without retaining the donor's sibling declarations.
pub(super) fn select_pins<'a>(
    py: Python<'_>,
    snapshot: &ElementSnapshot,
    sources: impl Iterator<Item = &'a Py<CallbackHolder>> + Clone,
) -> PyResult<CallbackRoots> {
    let mut pins = ElementCallbacks::index(py, sources.clone())?.direct(py, snapshot)?;
    if let ElementSnapshot::Layer(layer) = snapshot {
        let projection = ElementCallbacks::panel_dependencies(py, sources, layer, &mut pins)?;
        pins.try_reserve(projection.len()).map_err(|e| memory(&e))?;
        pins.extend(projection);
    }
    Ok(pins)
}

#[derive(Default)]
pub(super) struct Changes {
    pub(super) scopes: HashMap<PanelPath, Scope>,
}

#[derive(Default)]
pub(super) struct Scope {
    // Whole attachments move. Content and supplier changes stage independently.
    pub(super) moves: BTreeMap<usize, usize>,
    pub(super) writes: BTreeMap<usize, CallbackRoots>,
    pub(super) suppliers: BTreeMap<usize, CallbackRoots>,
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

    /// Resolve old births first. Staging uses the original order for the pin
    /// store, but the post-removal order for the candidate placement.
    pub(super) fn change(
        &mut self,
        py: Python<'_>,
        before: &impl Owner,
        after: &impl Owner,
        store: &impl Store,
        target: &ElementRef,
        edit: Edit<'_>,
    ) -> PyResult<bool> {
        let mut info = before.info(target).map_err(crate::native_error)?;
        if info.attachment() != ElementAttachment::Component {
            return Ok(false);
        }
        let panel = target.panel();
        let scope = self.scope(panel)?;
        let root = info.parent().is_none();
        if root && matches!(edit, Edit::Remove) {
            scope.removed.try_reserve(1).map_err(|e| memory(&e))?;
            scope.removed.push(info.order());
            return Ok(true);
        }
        // Mark parents before resolving their metadata. A wide batch of
        // siblings must not inspect the whole Layer once per child.
        while let Some(parent) = info.parent() {
            scope.visited.try_reserve(1).map_err(|e| memory(&e))?;
            if !scope.visited.insert(parent.clone()) {
                return Ok(true);
            }
            info = before.info(parent).map_err(crate::native_error)?;
        }
        if root {
            scope.visited.try_reserve(1).map_err(|e| memory(&e))?;
            if !scope.visited.insert(info.reference().declaration()) {
                return Ok(true);
            }
        }
        let order = info.order();
        let declaration = info.reference().declaration();
        let retained = store.retained(panel, order)?;
        let candidate_order = if matches!(edit, Edit::Remove) {
            after
                .info(&declaration)
                .map_err(crate::native_error)?
                .order()
        } else {
            order
        };
        if let Some(placement) = after
            .placement(panel, candidate_order)
            .map_err(crate::native_error)?
        {
            scope
                .suppliers
                .insert(order, supplier_pins(py, placement, retained.supplier)?);
        }
        let incoming = match edit {
            Edit::Remove => &[][..],
            Edit::Replace(pins) | Edit::Fields { color: Some(pins) } => pins,
            Edit::Fields { color: None } => return Ok(true),
        };
        // A new birth owns its own domain. Do not read the stale root.
        let content = if root && matches!(edit, Edit::Replace(_)) {
            callbacks::clone_live_roots(py, incoming)?
        } else {
            let snapshot = after.snapshot(&declaration).map_err(crate::native_error)?;
            select_pins(py, &snapshot, retained.content.iter().chain(incoming))?
        };
        scope.writes.insert(order, content);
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

    /// Canvas keeps the editable pins in its declaration index. Replay only
    /// the structural changes on the slot types needed for Plot readback.
    pub(super) fn structure_at(&self, mount: &PanelPath, roots: &PlotRoots) -> PyResult<Self> {
        let mut local = Self::default();
        let mut include = |relative: PanelPath| -> PyResult<()> {
            if let Some(scope) = self.scopes.get(&mount.prefixed(&relative)) {
                if !scope.moves.is_empty() || !scope.removed.is_empty() {
                    let target = local.scope(&relative)?;
                    target.moves.clone_from(&scope.moves);
                    target.removed.clone_from(&scope.removed);
                }
            }
            Ok(())
        };
        include(PanelPath::root())?;
        for entry in &roots.insets {
            if !entry.roots.components.is_empty() {
                include(entry.key.materialize())?;
            }
        }
        Ok(local)
    }

    /// Check all destinations and reserve retirement space before changing
    /// any edge. Drop returned groups only outside the mutable owner borrow.
    pub(super) fn apply(
        &mut self,
        py: Python<'_>,
        roots: &mut impl RootAccess,
    ) -> PyResult<Vec<CallbackRoots>> {
        let mut retired = Vec::new();
        let mut count = 0;
        for (panel, changes) in &self.scopes {
            let scope = roots.scope(panel)?.ok_or_else(mismatch)?;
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
            for order in changes.suppliers.keys() {
                if !matches!(slot(order)?, ComponentRoots::Placement(_)) {
                    return Err(mismatch());
                }
            }
            // A removed Placement may own both kinds of projection pins.
            count += changes.writes.len() + changes.suppliers.len() + 3 * changes.removed.len();
        }
        retired.try_reserve(count).map_err(|e| memory(&e))?;
        for (panel, changes) in &mut self.scopes {
            let slots = &mut roots
                .scope_mut(panel)?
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
            for (&order, supplier) in &mut changes.suppliers {
                let ComponentRoots::Placement(pins) = &mut slots[order] else {
                    unreachable!("validated placement")
                };
                retired.push(std::mem::replace(
                    &mut pins.supplier_projection_roots,
                    std::mem::take(supplier),
                ));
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
