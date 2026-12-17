//! Independent heterogeneous faceted roots with per-panel Python GC roots.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use lichtung_plot::{
    self as core,
    coordinates::AxisRef,
    elements::{ElementRef, ElementRole, GuideSpec, LayerSlot, ViewTarget},
    layout::{FacetCell, FacetScales, PanelPath},
    operation::OperationOptions,
    Faceted, Plot, Theme,
};
use pyo3::{
    exceptions::{PyMemoryError, PyRuntimeError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyAny, PyList, PyTuple},
    PyTraverseError, PyVisit,
};

use super::{
    annotations,
    components::{self, Owner as _},
    native_snapshot, CallbackSlot, NativePlot, PlotRoots, PlotScopeRoots, PyPlotOwner, RootCapture,
};
use crate::{
    callbacks::{self, CallbackRoots},
    input,
    operation::{self, PyCancelToken},
    output::PyOutput,
    values::{
        self,
        data::access::{parse_facet_cell, PyElementRef, PyFacetLayout, PyPanelPath},
        layout_report::PyLayoutReport,
        object_model::{PyElementInfo, PyElementProperties, PyPickFrame},
        results::PyRenderWithResults,
        PyColor, PyTheme,
    },
};

#[derive(Default)]
struct FacetedPanelRoots {
    roots: PlotRoots,
    inputs: input::InputRoots,
}

#[derive(Default)]
struct FacetedPanelAxisRoots {
    extra: CallbackRoots,
    projection: HashMap<AxisRef, CallbackRoots>,
}

impl FacetedPanelAxisRoots {
    fn clone_refs(&self, py: Python<'_>) -> PyResult<Self> {
        let mut projection = HashMap::new();
        projection
            .try_reserve(self.projection.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (axis, roots) in &self.projection {
            projection.insert(axis.clone(), callbacks::clone_roots(py, roots)?);
        }
        Ok(Self {
            extra: callbacks::clone_roots(py, &self.extra)?,
            projection,
        })
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self
            .extra
            .iter()
            .chain(self.projection.values().flat_map(Vec::as_slice))
        {
            visit.call(root)?;
        }
        Ok(())
    }
}

struct FacetedAxisRootUpdate {
    path: PanelPath,
    extra: CallbackRoots,
    projection: Option<CallbackRoots>,
}

/// A native Faceted plus the per-panel roots reachable by original facet key.
#[pyclass(name = "_FacetedOwner", module = "lichtung_plot._native")]
pub(crate) struct PyFacetedOwner {
    native: Option<Arc<Faceted>>,
    panels: HashMap<PanelPath, FacetedPanelRoots>,
    axis_overrides: HashMap<PanelPath, FacetedPanelAxisRoots>,
    mapping: Option<mapping::Roots>,
}

struct FacetedRootsStore<'a> {
    owner: &'a PyFacetedOwner,
}

impl components::Store for FacetedRootsStore<'_> {
    fn retained(&self, panel: &PanelPath, order: usize) -> PyResult<components::Retained<'_>> {
        components::retained_in(self.owner.scope_ref(panel)?, order)
    }
}

struct FacetedRootsAccess<'a> {
    owner: &'a mut PyFacetedOwner,
}

impl components::RootAccess for FacetedRootsAccess<'_> {
    fn scope(&self, panel: &PanelPath) -> PyResult<Option<&PlotScopeRoots>> {
        self.owner.scope_ref(panel)
    }

    fn scope_mut(&mut self, panel: &PanelPath) -> PyResult<Option<&mut PlotScopeRoots>> {
        self.owner.scope_mut_optional(panel)
    }
}

macro_rules! erase_panel_plot {
    ([$($kind:ident),+] $native:expr) => {{
        match $native {
            $(NativePlot::$kind(config) => config.native.clone().erase(),)+
        }
    }};
}

macro_rules! restore_panel_plot {
    ([$($kind:ident),+] $plot:expr) => {{
        let plot = $plot;
        match plot.kind() {
            $(core::plots::PlotKind::$kind => {
                let family = plot
                    .try_into_family::<core::kind::$kind>()
                    .map_err(crate::native_error)?;
                let config = input::Config::<core::kind::$kind>::restored(family)?;
                (stringify!($kind), NativePlot::$kind(config))
            })+
            _ => return Err(crate::data_error("unsupported faceted panel plot family")),
        }
    }};
}

pub(super) mod mapping;
pub(super) use mapping::from_rows;
pub(crate) use mapping::DrawnPanel;

fn pair_parts<'py>(item: &Bound<'py, PyAny>) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    if let Ok(tuple) = item.cast::<PyTuple>() {
        if tuple.len() != 2 {
            return Err(PyTypeError::new_err(
                "facet_series requires (facet key, Plot) pairs",
            ));
        }
        return Ok((tuple.get_item(0)?, tuple.get_item(1)?));
    }
    if let Ok(list) = item.cast::<PyList>() {
        if list.len() != 2 {
            return Err(PyTypeError::new_err(
                "facet_series requires (facet key, Plot) pairs",
            ));
        }
        return Ok((list.get_item(0)?, list.get_item(1)?));
    }
    if item.is_instance_of::<pyo3::types::PyString>()
        || item.is_instance_of::<pyo3::types::PyBytes>()
        || item.is_instance_of::<pyo3::types::PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "facet_series requires (facet key, Plot) pairs",
        ));
    }
    let mut iter = item.try_iter()?;
    let first = match iter.next() {
        Some(value) => value?,
        None => {
            return Err(PyTypeError::new_err(
                "facet_series requires (facet key, Plot) pairs",
            ))
        }
    };
    let second = match iter.next() {
        Some(value) => value?,
        None => {
            return Err(PyTypeError::new_err(
                "facet_series requires (facet key, Plot) pairs",
            ))
        }
    };
    if iter.next().transpose()?.is_some() {
        return Err(PyTypeError::new_err(
            "facet_series requires (facet key, Plot) pairs",
        ));
    }
    Ok((first, second))
}

fn plot_owner<'py>(
    plot_class: &Bound<'py, PyAny>,
    value: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyPlotOwner>> {
    if !value.is_instance(plot_class)? {
        return Err(PyTypeError::new_err(
            "facet_series requires each panel value to be a Plot instance",
        ));
    }
    Ok(value.getattr("_owner")?.cast_into::<PyPlotOwner>()?)
}

fn optional_theme(value: &Bound<'_, PyAny>) -> PyResult<Option<Theme>> {
    if value.is_none() {
        return Ok(None);
    }
    Ok(Some(value.extract::<PyRef<'_, PyTheme>>()?.native.clone()))
}

fn prepare_panel<'py>(
    py: Python<'py>,
    plot_class: &Bound<'py, PyAny>,
    item: &Bound<'py, PyAny>,
    roots: &mut HashMap<PanelPath, FacetedPanelRoots>,
) -> PyResult<(FacetCell, Plot)> {
    let (key, plot) = pair_parts(item)?;
    let owner = plot_owner(plot_class, &plot)?;
    let (native, plot_roots, inputs) = {
        let owner = owner.try_borrow()?;
        owner.faceted_snapshot(py)?
    };
    let cell = parse_facet_cell(&key)?;
    roots
        .try_reserve(1)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    let path = PanelPath::root().facet(cell.clone());
    roots.insert(
        path,
        FacetedPanelRoots {
            roots: plot_roots,
            inputs,
        },
    );
    let erased = all_families!(erase_panel_plot, native.as_ref());
    Ok((cell, erased))
}

fn append_faceted_guide(mut native: Faceted, guide: GuideSpec) -> PyResult<Faceted> {
    native.install_guide(guide).map_err(crate::native_error)?;
    Ok(native)
}

fn selected_panel_paths(native: &Faceted, target: &ViewTarget) -> PyResult<Vec<PanelPath>> {
    match target {
        ViewTarget::Each => match native
            .select_panels(&core::layout::PanelSelection::new())
            .map_err(crate::native_error)?
        {
            ViewTarget::Members(paths) => Ok(paths),
            _ => Ok(Vec::new()),
        },
        ViewTarget::Facet(cell) => {
            let mut selected = Vec::new();
            selected
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            selected.push(PanelPath::root().facet(cell.clone()));
            Ok(selected)
        }
        ViewTarget::Members(paths) => {
            let mut seen = HashSet::new();
            seen.try_reserve(paths.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            let mut selected = Vec::new();
            selected
                .try_reserve(paths.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for path in paths {
                if seen.insert(path) {
                    selected.push(path.clone());
                }
            }
            Ok(selected)
        }
        _ => Err(crate::data_error("unsupported faceted axis target")),
    }
}

impl PyFacetedOwner {
    pub(crate) fn from_recipe(py: Python<'_>, native: Faceted) -> PyResult<Py<PyAny>> {
        // A Full map owns projected snapshots, with no external table or Python factory.
        let mapping = native.get_facet_shrink().map(|_| mapping::Roots::default());
        let owner = Self {
            native: Some(Arc::new(native)),
            panels: HashMap::new(),
            axis_overrides: HashMap::new(),
            mapping,
        };
        Ok(py
            .import("lichtung_plot._owners")?
            .getattr("Faceted")?
            .call_method1("_from_owner", (Py::new(py, owner)?,))?
            .unbind())
    }

    pub(super) fn current_native(&self) -> PyResult<Arc<Faceted>> {
        native_snapshot(self.native.as_ref())
    }

    fn scope_ref(&self, panel: &PanelPath) -> PyResult<Option<&PlotScopeRoots>> {
        let Some((prefix, relative)) = panel.split_facet() else {
            return Ok(None);
        };
        let Some(entry) = self.panels.get(&prefix) else {
            return Ok(None);
        };
        entry.roots.roots_at(&relative)
    }

    fn scope_mut_optional(&mut self, panel: &PanelPath) -> PyResult<Option<&mut PlotScopeRoots>> {
        let Some((prefix, relative)) = panel.split_facet() else {
            return Ok(None);
        };
        let Some(entry) = self.panels.get_mut(&prefix) else {
            return Ok(None);
        };
        entry.roots.roots_at_mut(&relative)
    }

    fn scope_mut_or_insert(&mut self, panel: &PanelPath) -> PyResult<&mut PlotScopeRoots> {
        let Some((prefix, relative)) = panel.split_facet() else {
            return Err(crate::data_error(
                "faceted callback roots require a panel path inside a facet",
            ));
        };
        if !self.panels.contains_key(&prefix) {
            self.panels
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            self.panels
                .insert(prefix.clone(), FacetedPanelRoots::default());
        }
        self.panels
            .get_mut(&prefix)
            .expect("prepared facet panel roots")
            .roots
            .roots_at_mut_or_insert(&relative)
    }

    fn update(
        slf: &Bound<'_, Self>,
        edit: impl FnOnce(Faceted) -> PyResult<Faceted>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let incoming = Arc::new(edit(expected.as_ref().clone())?);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = owner.current_native()?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "faceted changed during configuration preparation; the stale edit was not committed",
                ));
            }
            retired = owner.native.replace(incoming);
            Ok(())
        })();
        drop(retired);
        result
    }

    fn all_pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let mut pins = Vec::new();
        for entry in self.panels.values() {
            pins.extend(entry.roots.pins(py)?);
        }
        for entry in self.axis_overrides.values() {
            if !entry.extra.is_empty() {
                pins.extend(callbacks::clone_roots(py, &entry.extra)?);
            }
            for roots in entry.projection.values() {
                if !roots.is_empty() {
                    pins.extend(callbacks::clone_roots(py, roots)?);
                }
            }
        }
        Ok(pins)
    }

    pub(super) fn projection_pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let mut pins = Vec::new();
        for entry in self.panels.values() {
            pins.extend(entry.roots.projection_pins(py)?);
        }
        for entry in self.axis_overrides.values() {
            for roots in entry.projection.values() {
                if !roots.is_empty() {
                    pins.extend(callbacks::clone_roots(py, roots)?);
                }
            }
        }
        Ok(pins)
    }

    pub(super) fn snapshot(&self, py: Python<'_>) -> PyResult<(Arc<Faceted>, CallbackRoots)> {
        Ok((self.current_native()?, self.all_pins(py)?))
    }

    pub(super) fn snapshot_embed(&self, py: Python<'_>) -> PyResult<(Arc<Faceted>, RootCapture)> {
        let native = self.current_native()?;
        let mut capture = RootCapture::plain(Vec::new(), Vec::new());
        for (panel, entry) in &self.panels {
            let child = entry.roots.capture_for_canvas(py)?;
            capture
                .scoped
                .try_reserve(child.scoped.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for (relative, slot, roots) in child.scoped {
                capture
                    .scoped
                    .push((panel.prefixed(&relative), slot, roots));
            }
        }
        for entry in self.axis_overrides.values() {
            if !entry.extra.is_empty() {
                capture
                    .roots
                    .extend(callbacks::clone_roots(py, &entry.extra)?);
            }
            for roots in entry.projection.values() {
                if !roots.is_empty() {
                    capture
                        .projection_roots
                        .extend(callbacks::clone_roots(py, roots)?);
                }
            }
        }
        Ok((native, capture))
    }

    pub(super) fn snapshot_split(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Arc<Faceted>, CallbackRoots, CallbackRoots)> {
        let native = self.current_native()?;
        let mut non_projection = Vec::new();
        let mut projection = Vec::new();
        for entry in self.panels.values() {
            let pins = entry.roots.non_projection_pins(py)?;
            non_projection
                .try_reserve(pins.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            non_projection.extend(pins);
            let pins = entry.roots.projection_pins(py)?;
            projection
                .try_reserve(pins.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            projection.extend(pins);
        }
        for entry in self.axis_overrides.values() {
            if !entry.extra.is_empty() {
                non_projection
                    .try_reserve(entry.extra.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                non_projection.extend(callbacks::clone_roots(py, &entry.extra)?);
            }
            for roots in entry.projection.values() {
                if !roots.is_empty() {
                    projection
                        .try_reserve(roots.len())
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                    projection.extend(callbacks::clone_roots(py, roots)?);
                }
            }
        }
        Ok((native, non_projection, projection))
    }

    fn with_snapshot<T: Send>(
        slf: &Bound<'_, Self>,
        options: OperationOptions,
        operation: impl FnOnce(&Faceted, &OperationOptions) -> core::Result<T> + Send,
    ) -> PyResult<T> {
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let context = core::errors::ErrorContext::new().with_panel(PanelPath::root());
        callbacks::with_operation(
            slf.py(),
            pins,
            Some((slf.as_ptr() as usize, context)),
            options,
            move |options| operation(native.as_ref(), options),
        )
    }

    fn copy_impl(slf: &Bound<'_, Self>) -> PyResult<Self> {
        let py = slf.py();
        let (native, panels, axis_overrides, mapping) = {
            let owner = slf.try_borrow()?;
            let native = owner.current_native()?;
            let mut panels = HashMap::new();
            panels
                .try_reserve(owner.panels.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for (path, entry) in &owner.panels {
                let mut roots = PlotRoots::default();
                entry.roots.clone_into(py, &mut roots)?;
                panels.insert(
                    path.clone(),
                    FacetedPanelRoots {
                        roots,
                        inputs: entry.inputs.clone_ref(py),
                    },
                );
            }
            let mut axis_overrides = HashMap::new();
            axis_overrides
                .try_reserve(owner.axis_overrides.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for (path, entry) in &owner.axis_overrides {
                axis_overrides.insert(path.clone(), entry.clone_refs(py)?);
            }
            let mapping = owner.mapping.as_ref().map(|m| m.copy(py)).transpose()?;
            (native, panels, axis_overrides, mapping)
        };
        Ok(Self {
            native: Some(native),
            panels,
            axis_overrides,
            mapping,
        })
    }

    fn get_panel_impl(&self, py: Python<'_>, path: &PyPanelPath) -> PyResult<Py<PyAny>> {
        let faceted = self.current_native()?;
        let plot = faceted
            .get_panel(&path.native)
            .map_err(crate::native_error)?;
        let (roots, inputs) = match self.panels.get(&path.native) {
            Some(entry) => {
                let mut roots = PlotRoots::default();
                entry.roots.clone_into(py, &mut roots)?;
                (roots, entry.inputs.clone_ref(py))
            }
            None => (PlotRoots::default(), input::InputRoots::default()),
        };
        restore_panel(py, plot, roots, inputs)
    }

    fn replace_panel_impl(
        slf: &Bound<'_, Self>,
        path: &PyPanelPath,
        plot: &Bound<'_, PyPlotOwner>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let (native_plot, roots, inputs) = {
            let owner = plot.try_borrow()?;
            owner.faceted_snapshot(py)?
        };
        let erased = all_families!(erase_panel_plot, native_plot.as_ref());
        let candidate = expected
            .as_ref()
            .clone()
            .replace_panel(&path.native, erased)
            .map_err(crate::native_error)?;
        let candidate = Arc::new(candidate);
        let mut incoming = Some(FacetedPanelRoots { roots, inputs });
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "faceted changed during configuration preparation; the stale replacement was not committed",
                ));
            }
            let old_native = owner.native.replace(candidate);
            let old_panel = owner.panels.insert(
                path.native.clone(),
                incoming.take().expect("prepared panel roots"),
            );
            let draws = owner
                .mapping
                .as_mut()
                .and_then(|m| m.panels.remove(&path.native));
            retired = Some((old_native, old_panel, draws));
            Ok(())
        })();
        drop(retired);
        drop(incoming);
        result
    }

    fn component_changes(
        slf: &Bound<'_, Self>,
        expected: &Arc<Faceted>,
        candidate: &Faceted,
        refs: &[ElementRef],
        edit: components::Edit<'_>,
    ) -> PyResult<components::Changes> {
        let owner = slf.try_borrow()?;
        let store = FacetedRootsStore { owner: &owner };
        let mut changes = components::Changes::default();
        for reference in refs
            .iter()
            .filter(|reference| reference.layer_slot().is_none())
        {
            changes.change(
                slf.py(),
                expected.as_ref(),
                candidate,
                &store,
                reference,
                edit,
            )?;
        }
        Ok(changes)
    }

    fn commit_structure(
        slf: &Bound<'_, Self>,
        expected: &Arc<Faceted>,
        candidate: Faceted,
        components: components::Changes,
        removed: &[ElementRef],
    ) -> PyResult<()> {
        let mut layer_groups: HashMap<PanelPath, Vec<usize>> = HashMap::new();
        let mut root_layers: HashMap<PanelPath, Vec<usize>> = HashMap::new();
        for reference in removed {
            if reference.role() != ElementRole::Layer {
                continue;
            }
            let Some(slot) = reference.layer_slot() else {
                continue;
            };
            let panel = reference.panel().clone();
            let is_panel_root = panel
                .split_facet()
                .is_some_and(|(_, relative)| relative.is_root());
            if is_panel_root {
                if let std::collections::hash_map::Entry::Vacant(entry) = root_layers.entry(panel) {
                    let active = candidate
                        .get_panel(entry.key())
                        .map_err(crate::native_error)?
                        .active_added_layer_slots();
                    entry.insert(active);
                }
            } else if let LayerSlot::Added(id) = slot {
                let ids = layer_groups.entry(panel).or_default();
                ids.try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                ids.push(id);
            }
        }
        let mut candidate = Some(Arc::new(candidate));
        let mut components = Some(components);
        let mut retired_native = None;
        let mut retired: Vec<CallbackRoots> = Vec::new();
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = owner.current_native()?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "faceted changed during configuration preparation; the stale edit was not committed",
                ));
            }
            let applied = components
                .as_mut()
                .expect("prepared component changes")
                .apply(slf.py(), &mut FacetedRootsAccess { owner: &mut owner })?;
            retired.extend(applied);
            for (panel, active) in root_layers {
                if let Some(mapping) = owner.mapping.as_mut() {
                    mapping.retire(&panel, &active, &mut retired);
                }
                if let Some(scope) = owner.scope_mut_optional(&panel)? {
                    retired.extend(scope.retain_layers(&active));
                }
            }
            for (panel, ids) in layer_groups {
                if let Some(scope) = owner.scope_mut_optional(&panel)? {
                    retired.extend(scope.remove_layers(&ids));
                }
            }
            retired_native = owner
                .native
                .replace(candidate.take().expect("prepared faceted candidate"));
            Ok(())
        })();
        drop(retired_native);
        drop(retired);
        drop(components);
        drop(candidate);
        result
    }

    fn commit_element_edit(
        slf: &Bound<'_, Self>,
        expected: &Arc<Faceted>,
        candidate: Faceted,
        pc_targets: Vec<(PanelPath, CallbackSlot)>,
        payloads: Vec<CallbackRoots>,
        components: components::Changes,
    ) -> PyResult<()> {
        let mut candidate = Some(Arc::new(candidate));
        let mut pc_targets = Some(pc_targets);
        let mut payloads = Some(payloads);
        let mut components = Some(components);
        let mut retired_native = None;
        let mut retired: Vec<CallbackRoots> = Vec::new();
        retired
            .try_reserve(pc_targets.as_ref().map_or(0, Vec::len))
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = owner.current_native()?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "faceted changed during configuration preparation; the stale edit was not committed",
                ));
            }
            {
                let targets = pc_targets.as_ref().expect("prepared point-color targets");
                let incoming = payloads.as_ref().expect("prepared point-color payloads");
                for ((panel, slot), payload) in targets.iter().zip(incoming.iter()) {
                    if payload.is_empty() {
                        continue;
                    }
                    let scope = owner.scope_mut_or_insert(panel)?;
                    scope.prepare_slot(slot, payload)?;
                }
            }
            let applied = components
                .as_mut()
                .expect("prepared component changes")
                .apply(slf.py(), &mut FacetedRootsAccess { owner: &mut owner })?;
            retired.extend(applied);
            retired_native = owner
                .native
                .replace(candidate.take().expect("prepared faceted candidate"));
            let targets = pc_targets.take().expect("prepared point-color targets");
            let incoming = payloads.take().expect("prepared point-color payloads");
            for ((panel, slot), payload) in targets.into_iter().zip(incoming) {
                let old = if let Some(scope) = owner.scope_mut_optional(&panel)? {
                    scope.replace(slot, payload)
                } else {
                    debug_assert!(payload.is_empty());
                    Vec::new()
                };
                if !old.is_empty() {
                    retired.push(old);
                }
            }
            Ok(())
        })();
        drop(retired_native);
        drop(retired);
        drop(components);
        drop(payloads);
        drop(pc_targets);
        drop(candidate);
        result
    }

    fn commit_replace_layer(
        slf: &Bound<'_, Self>,
        expected: &Arc<Faceted>,
        candidate: Faceted,
        target_panel: &PanelPath,
        target_slot: CallbackSlot,
        clear_layer_pc: Option<usize>,
        roots: CallbackRoots,
    ) -> PyResult<()> {
        let mut candidate = Some(Arc::new(candidate));
        let mut roots = Some(roots);
        let mut retired_native = None;
        let mut retired: Vec<CallbackRoots> = Vec::new();
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = owner.current_native()?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "faceted changed during configuration preparation; the stale edit was not committed",
                ));
            }
            if roots.as_ref().is_some_and(|roots| !roots.is_empty()) {
                let scope = owner.scope_mut_or_insert(target_panel)?;
                scope.prepare_slot(
                    &target_slot,
                    roots.as_ref().expect("prepared callback roots"),
                )?;
            } else if let Some(scope) = owner.scope_mut_optional(target_panel)? {
                scope.prepare_slot(
                    &target_slot,
                    roots.as_ref().expect("prepared callback roots"),
                )?;
            }
            let old_native = owner
                .native
                .replace(candidate.take().expect("prepared faceted candidate"));
            let payload = roots.take().expect("prepared callback roots");
            let (old_roots, old_pc) = if let Some(scope) = owner.scope_mut_optional(target_panel)? {
                let old_roots = scope.replace(target_slot, payload);
                let old_pc = clear_layer_pc
                    .map(|id| scope.replace(CallbackSlot::LayerPointColor(id), Vec::new()))
                    .unwrap_or_default();
                (old_roots, old_pc)
            } else {
                debug_assert!(payload.is_empty());
                (Vec::new(), Vec::new())
            };
            retired_native = Some(old_native);
            if !old_roots.is_empty() {
                retired.push(old_roots);
            }
            if !old_pc.is_empty() {
                retired.push(old_pc);
            }
            Ok(())
        })();
        drop(retired_native);
        drop(retired);
        drop(roots);
        drop(candidate);
        result
    }

    fn prepare_axis_root_updates(
        py: Python<'_>,
        selected: Vec<PanelPath>,
        extra: &CallbackRoots,
        projection: &CallbackRoots,
        scale_present: bool,
    ) -> PyResult<Vec<FacetedAxisRootUpdate>> {
        let extra_present = !extra.is_empty();
        let mut updates = Vec::new();
        if !extra_present && !scale_present {
            return Ok(updates);
        }
        updates
            .try_reserve(selected.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for path in selected {
            let extra_roots = if extra_present {
                callbacks::clone_roots(py, extra)?
            } else {
                Vec::new()
            };
            let projection_roots = if scale_present {
                Some(callbacks::clone_roots(py, projection)?)
            } else {
                None
            };
            updates.push(FacetedAxisRootUpdate {
                path,
                extra: extra_roots,
                projection: projection_roots,
            });
        }
        Ok(updates)
    }

    fn commit_axis_in(
        slf: &Bound<'_, Self>,
        expected: &Arc<Faceted>,
        candidate: Faceted,
        axis_ref: &AxisRef,
        updates: Vec<FacetedAxisRootUpdate>,
    ) -> PyResult<()> {
        let mut candidate = Some(Arc::new(candidate));
        let mut updates = Some(updates);
        let mut old_native = None;
        let mut retired = Vec::new();
        retired
            .try_reserve(updates.as_ref().map_or(0, Vec::len))
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = owner.current_native()?;
            if !Arc::ptr_eq(&current, expected) {
                return Err(PyRuntimeError::new_err(
                    "faceted changed during configuration preparation; the stale edit was not committed",
                ));
            }
            {
                let prepared = updates.as_ref().expect("prepared axis root updates");
                let missing = prepared
                    .iter()
                    .filter(|update| !owner.axis_overrides.contains_key(&update.path))
                    .count();
                owner
                    .axis_overrides
                    .try_reserve(missing)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                let mut inserted = Vec::new();
                inserted
                    .try_reserve(prepared.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for update in prepared {
                    if !owner.axis_overrides.contains_key(&update.path) {
                        owner
                            .axis_overrides
                            .insert(update.path.clone(), FacetedPanelAxisRoots::default());
                        inserted.push(update.path.clone());
                    }
                }
                let prepared_roots = (|| -> PyResult<()> {
                    for update in prepared {
                        let entry = owner
                            .axis_overrides
                            .get_mut(&update.path)
                            .expect("prepared axis root entry");
                        if !update.extra.is_empty() {
                            entry
                                .extra
                                .try_reserve(update.extra.len())
                                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                        }
                        if update.projection.is_some() && !entry.projection.contains_key(axis_ref) {
                            entry
                                .projection
                                .try_reserve(1)
                                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                        }
                    }
                    Ok(())
                })();
                if let Err(error) = prepared_roots {
                    for path in inserted {
                        owner.axis_overrides.remove(&path);
                    }
                    return Err(error);
                }
            }
            old_native = owner
                .native
                .replace(candidate.take().expect("prepared faceted candidate"));
            let prepared = updates.take().expect("prepared axis root updates");
            for update in prepared {
                let entry = owner
                    .axis_overrides
                    .get_mut(&update.path)
                    .expect("prepared axis root entry");
                if !update.extra.is_empty() {
                    if entry.extra.is_empty() {
                        entry.extra = update.extra;
                    } else {
                        for root in update.extra {
                            entry.extra.push(root);
                        }
                    }
                }
                if let Some(roots) = update.projection {
                    if let Some(previous) = entry.projection.insert(axis_ref.clone(), roots) {
                        retired.push(previous);
                    }
                }
            }
            Ok(())
        })();
        drop(old_native);
        drop(retired);
        drop(updates);
        drop(candidate);
        result
    }
}

#[pymethods]
impl PyFacetedOwner {
    #[staticmethod]
    #[pyo3(signature = (panels, layout))]
    fn facet_series(
        py: Python<'_>,
        panels: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let layout = layout.extract::<PyRef<'_, PyFacetLayout>>()?.native;
        let owners = py.import("lichtung_plot._owners")?;
        let plot_class = owners.getattr("Plot")?;
        let mut source = panels.try_iter()?;
        let mut roots = HashMap::new();
        let mut failure: Option<PyErr> = None;
        let mut finished = false;
        let collected = {
            let panels = std::iter::from_fn(|| {
                if finished {
                    return None;
                }
                let next = match source.next() {
                    Some(Ok(item)) => prepare_panel(py, &plot_class, &item, &mut roots),
                    Some(Err(error)) => Err(error),
                    None => {
                        finished = true;
                        return None;
                    }
                };
                match next {
                    Ok(panel) => Some(panel),
                    Err(error) => {
                        failure = Some(error);
                        finished = true;
                        None
                    }
                }
            });
            Plot::facet_series(panels, layout)
        };
        if let Some(error) = failure {
            return Err(error);
        }
        let native = collected
            .map_err(crate::native_error)?
            .default_theme(default_theme);
        Ok(Self {
            native: Some(Arc::new(native)),
            panels: roots,
            axis_overrides: HashMap::new(),
            mapping: None,
        })
    }

    #[staticmethod]
    fn facet_map(
        data: &Bound<'_, PyAny>,
        rows: &Bound<'_, PyTuple>,
        columns: &Bound<'_, PyTuple>,
        request: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        mapping::create(data, rows, columns, request)
    }

    fn source_rows(slf: &Bound<'_, Self>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        mapping::source_rows(slf, value)
    }

    #[pyo3(signature = (over, mode, request=None))]
    fn facet_margins(
        slf: &Bound<'_, Self>,
        over: &Bound<'_, PyAny>,
        mode: &str,
        request: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        mapping::margins(slf, over, mode, request)
    }

    #[pyo3(signature = (request, mode, *, facet=None, target=None))]
    fn map_facets(
        slf: &Bound<'_, Self>,
        request: &Bound<'_, PyAny>,
        mode: &str,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        mapping::map(slf, request, facet, target, mode)
    }

    fn facet_shrink(slf: &Bound<'_, Self>, shrink: &Bound<'_, PyAny>) -> PyResult<()> {
        let shrink = input::facet_shrink_bool(shrink)?;
        Self::update(slf, |native| {
            native.facet_shrink(shrink).map_err(crate::native_error)
        })
    }

    fn get_facet_shrink(&self) -> PyResult<Option<bool>> {
        Ok(self.current_native()?.get_facet_shrink())
    }

    fn copy(slf: &Bound<'_, Self>) -> PyResult<Self> {
        Self::copy_impl(slf)
    }

    #[pyo3(signature=(*, slot=None, panel=None, parent=None, name=None, role=None, axis=None, side=None))]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete ElementQuery keyword filters"
    )]
    fn elements<'py>(
        &self,
        py: Python<'py>,
        slot: Option<&Bound<'_, PyAny>>,
        panel: Option<&PyPanelPath>,
        parent: Option<&PyElementRef>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        axis: Option<&values::numeric::coords::PyAxisRef>,
        side: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let query =
            values::object_model::extended_query(slot, panel, parent, name, role, axis, side)?;
        let native = self.current_native()?;
        let references = native.elements(query).map_err(crate::native_error)?;
        PyTuple::new(
            py,
            references.into_iter().map(|native| PyElementRef { native }),
        )
    }

    #[pyo3(signature=(target=None, /, *, panel=None, parent=None, name=None, role=None, axis=None, side=None))]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete ElementQuery keyword filters"
    )]
    fn element_ref(
        &self,
        target: Option<&Bound<'_, PyAny>>,
        panel: Option<&PyPanelPath>,
        parent: Option<&PyElementRef>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        axis: Option<&values::numeric::coords::PyAxisRef>,
        side: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyElementRef> {
        let query =
            values::object_model::extended_query(target, panel, parent, name, role, axis, side)?;
        let native = self.current_native()?;
        Ok(PyElementRef {
            native: native.element_ref(query).map_err(crate::native_error)?,
        })
    }

    fn element_info(&self, reference: &PyElementRef) -> PyResult<PyElementInfo> {
        let native = self.current_native()?;
        Ok(PyElementInfo {
            native: native
                .element_info(&reference.native)
                .map_err(crate::native_error)?,
        })
    }

    fn element_properties(
        &self,
        py: Python<'_>,
        reference: &PyElementRef,
    ) -> PyResult<PyElementProperties> {
        let native = self.current_native()?;
        let props = native
            .element_properties(&reference.native)
            .map_err(crate::native_error)?;
        let kept = callbacks::ElementCallbacks::properties(py, &props, || {
            let component = native.component_order(&reference.native)?;
            let declaration = reference.native.declaration();
            let scope = self.scope_ref(declaration.panel())?;
            Ok(scope
                .into_iter()
                .flat_map(move |scope| scope.declaration_groups(&reference.native, component))
                .flatten())
        })?;
        Ok(PyElementProperties::from_parts(props, kept))
    }

    fn read_element(&self, py: Python<'_>, reference: &PyElementRef) -> PyResult<Py<PyAny>> {
        let native = self.current_native()?;
        native.read_declaration(py, &reference.native, |component| {
            let declaration = reference.native.declaration();
            let scope = self.scope_ref(declaration.panel())?;
            Ok(scope
                .into_iter()
                .flat_map(move |scope| scope.declaration_groups(&reference.native, component))
                .flatten())
        })
    }

    #[pyo3(signature=(*, target=None, panel=None, role=None))]
    fn data_roles<'py>(
        &self,
        py: Python<'py>,
        target: Option<&PyElementRef>,
        panel: Option<&PyPanelPath>,
        role: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        if target.is_some() && panel.is_some() {
            return Err(PyTypeError::new_err(
                "target and panel are mutually exclusive",
            ));
        }
        let native = self.current_native()?;
        let roles = match (&target, &panel) {
            (Some(target), None) => native.data_roles_at(&target.native),
            (None, Some(panel)) => native.data_roles_in(&panel.native),
            _ => native.data_roles(),
        }
        .map_err(crate::native_error)?;
        values::data::access::roles_tuple(py, roles, role)
    }

    fn data(&self, value: &Bound<'_, PyAny>) -> PyResult<values::data::access::PyDataValue> {
        let selector = values::data::access::selector(value)?;
        let native = self.current_native()?;
        native
            .data(selector)
            .map(|native| values::data::access::PyDataValue { native })
            .map_err(crate::native_error)
    }

    fn edit_elements_dict(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        edits: &Bound<'_, pyo3::types::PyDict>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let refs = values::object_model::extract_target_refs(targets)?;
        let (edit_list, pc_roots) = values::object_model::extract_edits_dict(edits)?;
        let fields = components::Edit::fields(&edit_list, &pc_roots);
        let mut pc_targets: Vec<(PanelPath, CallbackSlot)> = Vec::new();
        if matches!(fields, Some(components::Edit::Fields { color: Some(_) })) {
            pc_targets
                .try_reserve(refs.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for reference in &refs {
                if reference.selection().is_some() || reference.is_occurrence_restricted() {
                    continue;
                }
                let panel = reference.declaration().panel().clone();
                let slot = match reference.layer_slot() {
                    Some(LayerSlot::Primary) => CallbackSlot::PointColor,
                    Some(LayerSlot::Added(slot_id)) => CallbackSlot::LayerPointColor(slot_id),
                    None => continue,
                    Some(_) => CallbackSlot::AppendExtra,
                };
                pc_targets.push((panel, slot));
            }
        }
        let mut payloads = Vec::new();
        payloads
            .try_reserve(pc_targets.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for _ in 0..pc_targets.len() {
            payloads.push(if pc_roots.is_empty() {
                Vec::new()
            } else {
                callbacks::clone_roots(slf.py(), &pc_roots)?
            });
        }
        let candidate = expected
            .as_ref()
            .clone()
            .edit_elements(refs.iter().cloned(), edit_list)
            .map_err(crate::native_error)?;
        let components = match fields {
            Some(edit) => Self::component_changes(slf, &expected, &candidate, &refs, edit)?,
            None => components::Changes::default(),
        };
        Self::commit_element_edit(slf, &expected, candidate, pc_targets, payloads, components)
    }

    fn replace_element(
        slf: &Bound<'_, Self>,
        reference: &PyElementRef,
        replacement: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let target = reference.native.clone();
        let target_panel = target.declaration().panel().clone();
        let is_root = target.role() == ElementRole::Layer;
        let slot_kind = target.layer_slot();
        let (snap, roots) = values::object_model::extract_replacement_snapshot(py, replacement)?;
        let candidate = expected
            .as_ref()
            .clone()
            .replace_element(&target, snap)
            .map_err(crate::native_error)?;
        if slot_kind.is_none() {
            let changes = Self::component_changes(
                slf,
                &expected,
                &candidate,
                std::slice::from_ref(&target),
                components::Edit::Replace(&roots),
            )?;
            return Self::commit_structure(slf, &expected, candidate, changes, &[]);
        }
        let target_slot = match (slot_kind, is_root) {
            (Some(LayerSlot::Added(slot_id)), true) => CallbackSlot::ReplaceLayerExtra(slot_id),
            (Some(LayerSlot::Added(slot_id)), false) => CallbackSlot::LayerExtra(slot_id),
            (Some(LayerSlot::Primary), true) => CallbackSlot::PointColor,
            _ => CallbackSlot::AppendExtra,
        };
        let clear_layer_pc = match (slot_kind, is_root) {
            (Some(LayerSlot::Added(slot_id)), true) => Some(slot_id),
            _ => None,
        };
        Self::commit_replace_layer(
            slf,
            &expected,
            candidate,
            &target_panel,
            target_slot,
            clear_layer_pc,
            roots,
        )
    }

    #[pyo3(signature=(targets, *, before=None, after=None, to=None))]
    fn move_elements(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        to: Option<&str>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let refs = values::object_model::extract_target_refs(targets)?;
        let order = values::object_model::extract_layer_order(before, after, to)?;
        let first = refs.first().cloned();
        let candidate = expected
            .as_ref()
            .clone()
            .move_elements(refs, order)
            .map_err(crate::native_error)?;
        let changes = components::Changes::movement(expected.as_ref(), &candidate, first.as_ref())?;
        Self::commit_structure(slf, &expected, candidate, changes, &[])
    }

    fn remove_elements(slf: &Bound<'_, Self>, targets: &Bound<'_, PyAny>) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let refs = values::object_model::extract_target_refs(targets)?;
        let candidate = expected
            .as_ref()
            .clone()
            .remove_elements(refs.iter().cloned())
            .map_err(crate::native_error)?;
        let changes =
            Self::component_changes(slf, &expected, &candidate, &refs, components::Edit::Remove)?;
        Self::commit_structure(slf, &expected, candidate, changes, &refs)
    }

    #[pyo3(signature = (width, height))]
    fn size(
        slf: &Bound<'_, Self>,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let width = crate::input::numeric_argument::<u32>(width)?;
            let height = crate::input::numeric_argument::<u32>(height)?;
            Ok(native.size(width, height))
        })
    }

    fn legend_policy(slf: &Bound<'_, Self>, policy: &str) -> PyResult<()> {
        let policy = super::policy::canvas_legend(policy)?;
        Self::update(slf, |root| Ok(root.legend_policy(policy)))
    }

    fn legend_composition(slf: &Bound<'_, Self>, composition: &str) -> PyResult<()> {
        let composition = super::policy::composition(composition)?;
        Self::update(slf, |root| Ok(root.legend_composition(composition)))
    }

    fn theme(slf: &Bound<'_, Self>, theme: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let theme = optional_theme(theme)?;
            Ok(native.theme(theme))
        })
    }

    fn default_theme(slf: &Bound<'_, Self>, theme: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let theme = optional_theme(theme)?;
            Ok(native.default_theme(theme))
        })
    }

    fn get_theme(&self) -> PyResult<Option<PyTheme>> {
        Ok(self
            .current_native()?
            .get_theme()
            .cloned()
            .map(|native| PyTheme { native }))
    }

    fn get_default_theme(&self) -> PyResult<Option<PyTheme>> {
        Ok(self
            .current_native()?
            .get_default_theme()
            .cloned()
            .map(|native| PyTheme { native }))
    }

    #[pyo3(signature = (theme, *, facet=None, target=None))]
    fn theme_in(
        slf: &Bound<'_, Self>,
        theme: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let theme = optional_theme(theme)?;
            let destination = values::object_model::extract_view_target_with_selection(
                facet,
                target,
                |selection| native.select_panels(selection).map_err(crate::native_error),
            )?
            .ok_or_else(|| crate::data_error("theme_in requires facet= or target="))?;
            native
                .theme_in(destination, theme)
                .map_err(crate::native_error)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "scientific guide geometry, styling and facet targeting"
    )]
    fn guide_horizontal(
        slf: &Bound<'_, Self>,
        y: &Bound<'_, PyAny>,
        color: Option<PyRef<'_, PyColor>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::horizontal(
                    y,
                    color,
                    width,
                    pattern,
                    alpha,
                    range_effect,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            append_faceted_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "scientific guide geometry, styling and facet targeting"
    )]
    fn guide_vertical(
        slf: &Bound<'_, Self>,
        x: &Bound<'_, PyAny>,
        color: Option<PyRef<'_, PyColor>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::vertical(
                    x,
                    color,
                    width,
                    pattern,
                    alpha,
                    range_effect,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            append_faceted_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "scientific endpoints and independent visual overrides"
    )]
    fn guide_segment(
        slf: &Bound<'_, Self>,
        x_start: &Bound<'_, PyAny>,
        y_start: &Bound<'_, PyAny>,
        x_end: &Bound<'_, PyAny>,
        y_end: &Bound<'_, PyAny>,
        color: Option<PyRef<'_, PyColor>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::segment(
                    x_start,
                    y_start,
                    x_end,
                    y_end,
                    color,
                    width,
                    pattern,
                    alpha,
                    range_effect,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            append_faceted_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "infinite reference line definition, space, styling and facet targeting"
    )]
    fn guide_line(
        slf: &Bound<'_, Self>,
        anchor: &Bound<'_, PyAny>,
        second: Option<&Bound<'_, PyAny>>,
        slope: Option<&Bound<'_, PyAny>>,
        direction: Option<&Bound<'_, PyAny>>,
        space: Option<&Bound<'_, PyAny>>,
        color: Option<PyRef<'_, PyColor>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::line(
                    anchor,
                    second,
                    slope,
                    direction,
                    space,
                    color,
                    width,
                    pattern,
                    alpha,
                    range_effect,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            append_faceted_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "shaded reference band geometry, styling and facet targeting"
    )]
    fn guide_x_band(
        slf: &Bound<'_, Self>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        fill: Option<PyRef<'_, PyColor>>,
        color: Option<PyRef<'_, PyColor>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::x_band(
                    lower,
                    upper,
                    fill,
                    color,
                    width,
                    pattern,
                    alpha,
                    range_effect,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            append_faceted_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "shaded reference band geometry, styling and facet targeting"
    )]
    fn guide_y_band(
        slf: &Bound<'_, Self>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        fill: Option<PyRef<'_, PyColor>>,
        color: Option<PyRef<'_, PyColor>>,
        width: Option<&Bound<'_, PyAny>>,
        pattern: Option<&Bound<'_, PyAny>>,
        alpha: Option<&Bound<'_, PyAny>>,
        range_effect: Option<&Bound<'_, PyAny>>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let guide = {
                let current = &native;
                annotations::y_band(
                    lower,
                    upper,
                    fill,
                    color,
                    width,
                    pattern,
                    alpha,
                    range_effect,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            append_faceted_guide(native, guide)
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "positional text instructions and independent facet targeting"
    )]
    fn text_annotation(
        slf: &Bound<'_, Self>,
        position: &Bound<'_, PyAny>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        Self::update(slf, |native| {
            let annotation = {
                let current = &native;
                annotations::annotation(
                    position,
                    text,
                    style,
                    layout,
                    unset,
                    facet,
                    target,
                    |selection| {
                        current
                            .select_panels(selection)
                            .map_err(crate::native_error)
                    },
                )?
            };
            native
                .text_annotation(annotation)
                .map_err(crate::native_error)
        })
    }

    fn facet_empty(slf: &Bound<'_, Self>, mode: &str) -> PyResult<()> {
        let mode = input::facet_empty_mode(mode)?;
        Self::update(slf, |native| {
            native.facet_empty(mode).map_err(crate::native_error)
        })
    }

    fn get_facet_empty(&self) -> PyResult<String> {
        let native = self.current_native()?;
        Ok(input::facet_empty_name(native.get_facet_empty()).to_owned())
    }

    fn facet_space(slf: &Bound<'_, Self>, space: &str) -> PyResult<()> {
        let space = input::facet_space_mode(space)?;
        Self::update(slf, |native| Ok(native.facet_space(space)))
    }

    fn get_facet_space(&self) -> PyResult<String> {
        let native = self.current_native()?;
        Ok(input::facet_space_name(native.get_facet_space()).to_owned())
    }

    #[pyo3(signature = (mode, labels = None))]
    fn facet_axes(slf: &Bound<'_, Self>, mode: &str, labels: Option<&str>) -> PyResult<()> {
        let axes = input::facet_axes_mode(mode, labels)?;
        Self::update(slf, |native| Ok(native.facet_axes(axes)))
    }

    #[pyo3(signature = (*, row = None, column = None, margins = true))]
    fn select_panels(
        &self,
        row: Option<&Bound<'_, PyAny>>,
        column: Option<&Bound<'_, PyAny>>,
        margins: bool,
    ) -> PyResult<values::data::access::PyPanelSelection> {
        let native = self.current_native()?;
        let selection = values::data::access::parse_panel_selection(row, column, margins)?;
        native
            .select_panels(&selection)
            .map_err(crate::native_error)?;
        Ok(values::data::access::PyPanelSelection { native: selection })
    }

    fn facet_scales(slf: &Bound<'_, Self>, scales: &Bound<'_, PyAny>) -> PyResult<()> {
        Self::update(slf, |native| {
            let scales = match scales.extract::<&str>()? {
                "fixed" => FacetScales::Fixed,
                "free_x" => FacetScales::FreeX,
                "free_y" => FacetScales::FreeY,
                "free" => FacetScales::Free,
                _ => return Err(PyValueError::new_err("invalid facet scales")),
            };
            native.facet_scales(scales).map_err(crate::native_error)
        })
    }

    #[pyo3(signature = (*, rows = None, columns = None))]
    fn facet_order(
        slf: &Bound<'_, Self>,
        rows: Option<&Bound<'_, PyAny>>,
        columns: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        if rows.is_none() && columns.is_none() {
            return Ok(());
        }
        Self::update(slf, |native| {
            let mut native = native;
            let mut failure = None;
            if let Some(rows) = rows {
                let result = {
                    let keys = input::facet_order_keys(rows, &mut failure);
                    native.row_order(keys)
                };
                if let Some(error) = failure {
                    return Err(error);
                }
                native = result.map_err(crate::native_error)?;
            }
            if let Some(columns) = columns {
                let result = {
                    let keys = input::facet_order_keys(columns, &mut failure);
                    native.column_order(keys)
                };
                if let Some(error) = failure {
                    return Err(error);
                }
                native = result.map_err(crate::native_error)?;
            }
            Ok(native)
        })
    }

    #[pyo3(signature = (
        axis,
        *,
        facet=None,
        target=None,
        window=None,
        scale=None,
        reversed=None,
        major=None,
        ticks=None,
        minor=None,
        minor_ticks=None,
        breaks=None,
        format=None,
        clear_format=false,
        minor_format=None,
        clear_minor_format=false,
        title=None,
        visible=None,
        result_unit=None,
        clear_result_unit=false,
    ))]
    #[expect(
        clippy::too_many_arguments,
        reason = "DF16 shared Plot.axis_in local axis override keywords"
    )]
    fn axis_in(
        slf: &Bound<'_, Self>,
        axis: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
        window: Option<&Bound<'_, PyAny>>,
        scale: Option<&Bound<'_, PyAny>>,
        reversed: Option<bool>,
        major: Option<&Bound<'_, PyAny>>,
        ticks: Option<&Bound<'_, PyAny>>,
        minor: Option<&Bound<'_, PyAny>>,
        minor_ticks: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
        clear_format: bool,
        minor_format: Option<&Bound<'_, PyAny>>,
        clear_minor_format: bool,
        title: Option<&Bound<'_, PyAny>>,
        visible: Option<bool>,
        result_unit: Option<String>,
        clear_result_unit: bool,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            owner.current_native()?
        };
        let axis_ref = values::object_model::extract_overlay_axis_ref(axis)?;
        let bare_side = axis
            .extract::<&str>()
            .ok()
            .and_then(|s| core::coordinates::AxisSide::parse(s).ok());
        let target =
            values::object_model::extract_view_target_with_selection(facet, target, |selection| {
                expected
                    .as_ref()
                    .select_panels(selection)
                    .map_err(crate::native_error)
            })?
            .unwrap_or_else(ViewTarget::each);
        let scale_present = scale.is_some();
        let (edit, roots) = values::object_model::extract_axis_options(
            window,
            scale,
            reversed,
            major,
            ticks,
            minor,
            minor_ticks,
            breaks,
            format,
            clear_format,
            minor_format,
            clear_minor_format,
            title,
            visible,
            result_unit,
            clear_result_unit,
        )?;
        let candidate = expected
            .as_ref()
            .clone()
            .axis_in(target.clone(), axis_ref.clone(), edit)
            .map_err(crate::native_error)?;
        let (extra, projection) = roots.into_split_roots();
        let extra_present = !extra.is_empty();
        let needs_selection = bare_side.is_some() || extra_present || scale_present;
        let selected = if needs_selection {
            Some(selected_panel_paths(expected.as_ref(), &target)?)
        } else {
            None
        };
        if let Some(side) = bare_side {
            for path in selected.as_deref().expect("selected panels for bare side") {
                let panel = expected
                    .as_ref()
                    .get_panel(path)
                    .map_err(crate::native_error)?;
                let count = panel
                    .secondary_axes()
                    .into_iter()
                    .filter(|(_, secondary)| secondary.side() == side)
                    .count();
                if count > 1 {
                    return Err(PyValueError::new_err(format!(
                        "ambiguous bare axis side {side:?} in axis_in: {count} secondary axes exist; specify AxisRef.secondary({:?}, index)",
                        side.as_str()
                    )));
                }
            }
        }
        let updates = if extra_present || scale_present {
            Self::prepare_axis_root_updates(
                slf.py(),
                selected.expect("selected panels for axis roots"),
                &extra,
                &projection,
                scale_present,
            )?
        } else {
            Vec::new()
        };
        Self::commit_axis_in(slf, &expected, candidate, &axis_ref, updates)
    }

    fn get_panel(&self, py: Python<'_>, path: &PyPanelPath) -> PyResult<Py<PyAny>> {
        self.get_panel_impl(py, path)
    }

    fn replace_panel(
        slf: &Bound<'_, Self>,
        path: &PyPanelPath,
        plot: &Bound<'_, PyPlotOwner>,
    ) -> PyResult<()> {
        Self::replace_panel_impl(slf, path, plot)
    }

    #[pyo3(signature = (*, cancel = None))]
    fn preflight(slf: &Bound<'_, Self>, cancel: Option<PyRef<'_, PyCancelToken>>) -> PyResult<()> {
        Self::with_snapshot(slf, operation::options(cancel), |native, options| {
            native.preflight_with_operation(options)
        })
    }

    #[pyo3(signature = (*, cancel = None))]
    fn layout_report(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyLayoutReport> {
        let native = Self::with_snapshot(slf, operation::options(cancel), |native, options| {
            native.layout_report_with_operation(options)
        })?;
        Ok(PyLayoutReport { native })
    }

    #[pyo3(signature = (*, cancel = None))]
    fn render(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        let py = slf.py();
        let out_roots = slf.try_borrow()?.projection_pins(py)?;
        let out = Self::with_snapshot(slf, operation::options(cancel), |native, options| {
            native.render_with_operation(options)
        })?;
        let out_roots = callbacks::retain_frozen_projection_roots(py, out_roots, &out)?;
        Ok(PyOutput::with_roots(out, out_roots))
    }

    #[pyo3(signature = (*, cancel = None))]
    fn render_for_picking(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyPickFrame> {
        let py = slf.py();
        let frame_roots = slf.try_borrow()?.projection_pins(py)?;
        let frame = Self::with_snapshot(slf, operation::options(cancel), |native, options| {
            native.render_for_picking_with_operation(options)
        })?;
        let frame_roots =
            callbacks::retain_frozen_projection_roots(py, frame_roots, frame.output())?;
        Ok(PyPickFrame::with_roots(frame, frame_roots))
    }

    #[pyo3(signature = (*, cancel = None))]
    fn render_with_results(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyRenderWithResults> {
        let py = slf.py();
        let out_roots = slf.try_borrow()?.projection_pins(py)?;
        let native = Self::with_snapshot(slf, operation::options(cancel), |native, options| {
            native.render_with_results_with_operation(options)
        })?;
        let out_roots = callbacks::retain_frozen_projection_roots(py, out_roots, native.output())?;
        Ok(PyRenderWithResults::with_roots(native, out_roots))
    }

    #[pyo3(signature = (*, scope = "full", cancel = None))]
    fn get_recipe(
        slf: &Bound<'_, Self>,
        scope: &str,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        if scope != "full" {
            return Err(PyValueError::new_err(
                "Faceted recipes support only scope='full'",
            ));
        }
        let declaration =
            Self::with_snapshot(slf, operation::options(cancel), |native, options| {
                native.get_recipe_with_operation(options)
            })?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature = (path, *, scope = "full", cancel = None))]
    fn recipe(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        scope: &str,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        if scope != "full" {
            return Err(PyValueError::new_err(
                "Faceted recipes support only scope='full'",
            ));
        }
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let path = path.extract::<std::path::PathBuf>()?;
        let operations = operation::options(cancel);
        let declaration = callbacks::with_operation(
            slf.py(),
            pins,
            Some((
                slf.as_ptr() as usize,
                core::errors::ErrorContext::new().with_panel(PanelPath::root()),
            )),
            operations,
            move |options| native.recipe_with_operation(path, options),
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature = (path, *, preserve_text = false, region = None, pad = None, transparent = false, matte = None, cancel = None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit publication keywords are public"
    )]
    fn svg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        preserve_text: bool,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                core::output::Format::svg().preserve_text(preserve_text),
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[pyo3(signature = (path, *, dpi = None, width = None, height = None, scale = None, compression = "balanced", region = None, pad = None, transparent = false, matte = None, cancel = None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit device and operation keywords are public"
    )]
    fn png(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] dpi: Option<f64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] scale: Option<f64>,
        compression: &str,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                crate::output::png_format(dpi, width, height, scale, compression)?,
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[pyo3(signature = (path, *, region = None, pad = None, transparent = false, matte = None, cancel = None))]
    fn png_preview(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                core::output::Format::png().sizing(core::output::PngSizing::Source),
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        if let Some(mapping) = &self.mapping {
            mapping.traverse(&visit)?;
        }
        for entry in self.panels.values() {
            entry.roots.traverse(&visit)?;
            entry.inputs.traverse(&visit)?;
        }
        for entry in self.axis_overrides.values() {
            entry.traverse(&visit)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            (
                owner.native.take(),
                std::mem::take(&mut owner.panels),
                std::mem::take(&mut owner.axis_overrides),
                owner.mapping.take(),
            )
        };
        drop(retired);
        Ok(())
    }
}

pub(super) fn restore_panel(
    py: Python<'_>,
    plot: Plot,
    roots: PlotRoots,
    inputs: input::InputRoots,
) -> PyResult<Py<PyAny>> {
    let (class, native) = ordinary_families!(restore_panel_plot, plot);
    let owner = PyPlotOwner::from_faceted_panel(native, roots, inputs);
    let owner = Py::new(py, owner)?;
    Ok(py
        .import("lichtung_plot._owners")?
        .getattr(class)?
        .call_method1("_from_owner", (owner,))?
        .unbind())
}
