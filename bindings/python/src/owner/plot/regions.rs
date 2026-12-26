//! Regional acquisition is an edit of a complete Plot snapshot. Native draws
//! run without a Python owner borrow, including rebinds across all regions.
use std::sync::{Arc, OnceLock};

use lichtung_plot::{
    data::{PanelDraw, PanelDrawKind},
    elements::{LayerSlot, ViewTarget},
    kind::{MappedMarginal, MarginalFamily},
    layout::{MarginalRegion, PanelPath},
    Plot,
};
use pyo3::{
    exceptions::{PyRuntimeError, PyTypeError},
    prelude::*,
    types::PyTuple,
    PyTraverseError, PyVisit,
};

use super::{native_snapshot, NativePlot, PlotRoots, PyPlotOwner};
use crate::{
    callbacks::{self, CallbackHolder, CallbackRoots},
    input::{self, Config, InputRoots},
    owner::{
        components::{self, Owner as _},
        faceted, CallbackSlot, DrawnPanel, PlotInsetDeclaration, PlotScopeRoots,
    },
};

pub(in crate::owner) struct RegionBinding {
    factory: Option<Py<CallbackHolder>>,
    inputs: InputRoots,
    pub(in crate::owner) declarations: Vec<PlotInsetDeclaration>,
}

impl RegionBinding {
    pub(in crate::owner) fn copy(&self, py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            factory: self.factory.as_ref().map(|h| h.clone_ref(py)),
            inputs: self.inputs.clone_ref(py),
            declarations: crate::owner::clone_inset_declarations(py, &self.declarations)?,
        })
    }

    pub(in crate::owner) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        visit.call(&self.factory)?;
        self.inputs.traverse(visit)?;
        for declaration in &self.declarations {
            if let Some(template) = &declaration.template {
                template.traverse(visit)?;
            }
        }
        Ok(())
    }
}

impl PlotRoots {
    // Draw-local slots precede host slots. An unselected drawing does not
    // contribute to this batch's high-water mark.
    pub(super) fn next_inset_slot(&self, selected: &[PanelPath]) -> usize {
        selected
            .iter()
            .filter_map(|path| self.regions.get(path)?.declarations.last())
            .chain(self.declarations.last())
            .map(|d| d.slot + 1)
            .max()
            .unwrap_or_default()
    }

    // Reset changed subtrees in one pass, including native <-> mounted
    // transitions. The host replays axes and original inset declarations.
    pub(super) fn reset_regions(
        &mut self,
        py: Python<'_>,
        reset: impl Fn(&PanelPath) -> bool,
        replace: impl Fn(&PanelPath) -> bool,
    ) -> PyResult<()> {
        self.regions.retain(|path, _| !reset(path));
        self.insets.retain_mut(|entry| {
            let Some((root, local)) = entry.key.materialize().split_region() else {
                return true;
            };
            if !reset(&root) {
                return true;
            }
            if local.is_root() && replace(&root) && entry.roots.host_axes.is_some() {
                entry.roots = PlotScopeRoots {
                    host_axes: entry.roots.host_axes.take(),
                    ..PlotScopeRoots::default()
                };
                return true;
            }
            false
        });
        self.lookup = OnceLock::new();
        for declaration in &self.declarations {
            if let (Some(ViewTarget::Members(paths)), Some(template)) =
                (&declaration.target, &declaration.template)
            {
                for path in paths.iter().filter(|p| reset(p)) {
                    template.clone_prefixed_into(py, path, declaration.slot, &mut self.insets)?;
                }
            }
        }
        Ok(())
    }

    fn replace_marginal(
        &mut self,
        plot: &Plot<MappedMarginal>,
        path: PanelPath,
        child: Self,
        inputs: InputRoots,
        factory: Option<Py<CallbackHolder>>,
    ) -> PyResult<()> {
        let swapped = plot.marginal_axes_swapped(&path);
        self.replace_region(path, child, inputs, factory, swapped)
    }

    pub(super) fn replace_region(
        &mut self,
        path: PanelPath,
        mut child: Self,
        inputs: InputRoots,
        factory: Option<Py<CallbackHolder>>,
        axes_swapped: bool,
    ) -> PyResult<()> {
        // Follow the actual acquisition (including detached snapshots)
        // before merging the host's physical controls.
        if axes_swapped {
            use CallbackSlot as C;
            for (x, y) in [
                (C::XFormat, C::YFormat),
                (C::XTick, C::YTick),
                (C::XMinorFormat, C::YMinorFormat),
                (C::XScale, C::YScale),
            ] {
                child.root.slots.swap(x.index(), y.index());
            }
            child.root.local_axes.transpose();
        }
        if let Some(old) = self.roots_at_mut(&path)? {
            child.root.host_axes = old.host_axes.take();
        }
        if !child.root.is_empty() {
            *self.roots_at_mut_or_insert(&path)? = child.root;
        }
        for entry in child.insets {
            let key = path.prefixed(&entry.key.materialize());
            *self.roots_at_mut_or_insert(&key)? = entry.roots;
        }
        self.regions.insert(
            path,
            RegionBinding {
                factory,
                inputs,
                declarations: child.declarations,
            },
        );
        Ok(())
    }

    fn region_snapshot(&self, py: Python<'_>, path: &PanelPath) -> PyResult<(Self, InputRoots)> {
        let mut roots = Self::default();
        let mut inputs = InputRoots::default();
        if let Some(binding) = self.regions.get(path) {
            inputs = binding.inputs.clone_ref(py);
            roots.declarations = crate::owner::clone_inset_declarations(py, &binding.declarations)?;
        }
        // Installed host declarations are ordinary local insets on a
        // detached child. Keep their slots, but only its live callback roots.
        for declaration in &self.declarations {
            if matches!(&declaration.target, Some(ViewTarget::Members(paths)) if paths.contains(path))
            {
                roots.declarations.push(PlotInsetDeclaration {
                    slot: declaration.slot,
                    target: None,
                    template: None,
                });
            }
        }
        // Reading every cell in a Matrix should not scan every other
        // cell's callbacks. Only inset-bearing children need the subtree.
        if roots.declarations.is_empty() {
            if let Some(scope) = self.roots_at(path)? {
                scope.clone_into(py, &mut roots.root)?;
            }
        } else {
            for entry in &self.insets {
                let Some((root, local)) = entry.key.materialize().split_region() else {
                    continue;
                };
                if &root == path {
                    entry
                        .roots
                        .clone_into(py, roots.roots_at_mut_or_insert(&local)?)?;
                }
            }
        }
        // On a detached snapshot the host's overrides become local to its
        // physical axes, so a later local replacement retires those pins.
        if let Some(axes) = roots.root.host_axes.take() {
            roots.root.local_axes.detach(*axes);
        }
        Ok((roots, inputs))
    }
}

pub(super) fn mapped(slf: &Bound<'_, PyPlotOwner>) -> PyResult<bool> {
    Ok(matches!(
        slf.try_borrow()?.native.as_deref(),
        Some(NativePlot::MappedMarginal(_) | NativePlot::MappedMatrix(_))
    ))
}

fn edit(
    slf: &Bound<'_, PyPlotOwner>,
    prepare: impl FnOnce(
        &NativePlot,
        &mut PyPlotOwner,
    ) -> PyResult<(Plot<MappedMarginal>, Vec<DrawnPanel>)>,
) -> PyResult<()> {
    let mut staged = PyPlotOwner::copy(slf)?;
    let baseline = native_snapshot(staged.native.as_ref())?;
    let (plot, events) = prepare(&baseline, &mut staged)?;
    for event in events {
        let (path, roots, inputs, factory) = event.into_region();
        staged
            .roots
            .reset_regions(slf.py(), |p| p == &path, |_| true)?;
        staged
            .roots
            .replace_marginal(&plot, path, roots, inputs, factory)?;
    }
    let config = input::defaults(Config::restored(plot)?, &staged.inputs, vec![]);
    staged.native = Some(Arc::new(NativePlot::MappedMarginal(config)));
    commit_draw(slf, &baseline, staged)
}

pub(super) fn commit_draw(
    slf: &Bound<'_, PyPlotOwner>,
    baseline: &Arc<NativePlot>,
    mut staged: PyPlotOwner,
) -> PyResult<()> {
    slf.try_borrow()?.check_structure_version(baseline)?;
    replay_overlays(slf, baseline, &mut staged)?;
    commit(slf, baseline, staged)
}

pub(super) fn is_mounted(native: &NativePlot, path: &PanelPath) -> bool {
    match native {
        NativePlot::MappedMarginal(c) => c.native.get_panel(path).is_ok(),
        NativePlot::MappedMatrix(c) => c.native.get_panel(path).is_ok(),
        NativePlot::Upset(c) => c.native.get_panel(path).is_ok(),
        _ => false,
    }
}

pub(super) fn commit(
    slf: &Bound<'_, PyPlotOwner>,
    baseline: &Arc<NativePlot>,
    mut staged: PyPlotOwner,
) -> PyResult<()> {
    {
        let mut owner = slf.try_borrow_mut()?;
        if !Arc::ptr_eq(baseline, &native_snapshot(owner.native.as_ref())?) {
            return Err(PyRuntimeError::new_err(
                "plot changed during regional construction; the stale edit was not committed",
            ));
        }
        std::mem::swap(&mut *owner, &mut staged);
    }
    Ok(())
}

fn install<K: MarginalFamily>(
    plot: Plot<K>,
    (side, draw): (MarginalRegion, PanelDraw),
) -> lichtung_plot::Result<Plot<MappedMarginal>> {
    match side {
        MarginalRegion::Joint => plot.joint(draw),
        MarginalRegion::Top => plot.top(draw),
        MarginalRegion::Right => plot.right(draw),
        _ => unreachable!("validated side"),
    }
}

fn attach<K: MarginalFamily + Send>(
    staged: &mut PyPlotOwner,
    plot: Plot<K>,
    requests: &Bound<'_, PyTuple>,
) -> PyResult<(Plot<MappedMarginal>, Vec<DrawnPanel>)> {
    // Snapshot every field and independent Plot before a factory can
    // mutate the source table or a sibling declaration.
    let py = requests.py();
    let mut draws = Vec::new();
    let mut pins = Vec::new();
    let mut snapshots = Vec::new();
    for item in requests.iter() {
        let (name, request) = item.extract::<(&str, Bound<'_, PyAny>)>()?;
        let side = match name {
            "joint" => MarginalRegion::Joint,
            "top" => MarginalRegion::Top,
            "right" => MarginalRegion::Right,
            _ => return Err(PyTypeError::new_err("expected joint, top or right")),
        };
        if draws.iter().any(|(s, _)| *s == side) {
            return Err(PyTypeError::new_err("duplicate Marginal region"));
        }
        let parent = plot.marginal_inputs(side).map_err(crate::native_error)?;
        let declaration = faceted::mapping::Declaration::resolve(&request)?;
        let (inputs, bound) = declaration.regional(&staged.inputs, &parent)?;
        staged.inputs = inputs;
        let (draw, pin, roots, child_inputs) = bound.into_region();
        if let Some(pin) = pin {
            pins.push(pin);
        } else {
            snapshots.push((PanelPath::root().marginal(side), roots, child_inputs));
        }
        draws.push((side, draw));
    }
    // Finish validating native children first. Preserve the declaration
    // order among functions; their snapshots arrive with the batch events.
    draws.sort_by_key(|(_, draw)| draw.kind() == PanelDrawKind::Function);
    let mut draws = draws.into_iter();
    let first = draws
        .next()
        .ok_or_else(|| PyTypeError::new_err("expected a Marginal drawing"))?;
    let (plot, events) = callbacks::draw_batch(py, pins, move || {
        draws.try_fold(install(plot, first)?, install)
    })?;
    for (path, roots, child_inputs) in snapshots {
        let retained = matches!(staged.native.as_deref(), Some(NativePlot::MappedMarginal(c))
            if c.native.marginal_occurrence(&path) == plot.marginal_occurrence(&path));
        if !retained {
            staged.roots.reset_regions(py, |p| p == &path, |_| true)?;
            staged
                .roots
                .replace_marginal(&plot, path, roots, child_inputs, None)?;
        }
    }
    Ok((plot, events))
}

pub(super) fn mount_upset_attribute(
    slf: &Bound<'_, PyPlotOwner>,
    request: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = slf.py();
    let mut staged = PyPlotOwner::copy(slf)?;
    let baseline = native_snapshot(staged.native.as_ref())?;
    let NativePlot::Upset(config) = baseline.as_ref() else {
        return Err(PyTypeError::new_err(
            "attribute_panel requires an Upset plot",
        ));
    };
    let index = config.native.attribute_panels().len();
    let path = PanelPath::root().upset_attribute(index);
    let parent = match config.native.membership().observation_count() {
        Some(n) => lichtung_plot::data::PanelInputs::observations(n),
        None => lichtung_plot::data::PanelInputs::new(),
    };
    let declaration = faceted::mapping::Declaration::resolve(request)?;
    let (inputs, bound) = declaration.regional(&staged.inputs, &parent)?;
    staged.inputs = inputs;
    let (draw, pin, child_roots, child_inputs) = bound.into_region();
    let pins = pin.into_iter().collect();
    let plot = config.native.clone();
    let (plot, events) = callbacks::draw_batch(py, pins, move || plot.attribute_panel(draw))?;
    if events.is_empty() {
        staged
            .roots
            .replace_region(path, child_roots, child_inputs, None, false)?;
    } else {
        for event in events {
            let (ev_path, roots, ev_inputs, factory) = event.into_region();
            staged
                .roots
                .replace_region(ev_path, roots, ev_inputs, factory, false)?;
        }
    }
    let next_config = input::defaults(Config::restored(plot)?, &staged.inputs, vec![]);
    staged.native = Some(Arc::new(NativePlot::Upset(next_config)));
    commit_draw(slf, &baseline, staged)
}

pub(super) fn edit_upset(
    slf: &Bound<'_, PyPlotOwner>,
    edit: impl FnOnce(
            Plot<lichtung_plot::kind::Upset>,
        ) -> lichtung_plot::Result<Plot<lichtung_plot::kind::Upset>>
        + Send,
) -> PyResult<()> {
    let py = slf.py();
    let mut staged = PyPlotOwner::copy(slf)?;
    let baseline = native_snapshot(staged.native.as_ref())?;
    let NativePlot::Upset(config) = baseline.as_ref() else {
        return Err(PyTypeError::new_err("expected an Upset plot"));
    };
    let plot = config.native.clone();
    let (plot, events) = callbacks::draw_batch(py, vec![], move || edit(plot))?;
    for event in events {
        let (path, roots, ev_inputs, factory) = event.into_region();
        staged.roots.reset_regions(py, |p| p == &path, |_| true)?;
        staged
            .roots
            .replace_region(path, roots, ev_inputs, factory, false)?;
    }
    let next_config = input::defaults(Config::restored(plot)?, &staged.inputs, vec![]);
    staged.native = Some(Arc::new(NativePlot::Upset(next_config)));
    commit_draw(slf, &baseline, staged)
}

pub(super) fn edit_euler(
    slf: &Bound<'_, PyPlotOwner>,
    edit: impl FnOnce(
            Plot<lichtung_plot::kind::Euler>,
        ) -> lichtung_plot::Result<Plot<lichtung_plot::kind::Euler>>
        + Send,
) -> PyResult<()> {
    let py = slf.py();
    let mut staged = PyPlotOwner::copy(slf)?;
    let baseline = native_snapshot(staged.native.as_ref())?;
    let NativePlot::Euler(config) = baseline.as_ref() else {
        return Err(PyTypeError::new_err("expected an Euler plot"));
    };
    let plot = config.native.clone();
    let (plot, events) = callbacks::draw_batch(py, vec![], move || edit(plot))?;
    for event in events {
        let (path, roots, ev_inputs, factory) = event.into_region();
        staged.roots.reset_regions(py, |p| p == &path, |_| true)?;
        staged
            .roots
            .replace_region(path, roots, ev_inputs, factory, false)?;
    }
    let next_config = input::defaults(Config::restored(plot)?, &staged.inputs, vec![]);
    staged.native = Some(Arc::new(NativePlot::Euler(next_config)));
    commit_draw(slf, &baseline, staged)
}

pub(super) fn mount(slf: &Bound<'_, PyPlotOwner>, requests: &Bound<'_, PyTuple>) -> PyResult<()> {
    edit(slf, |native, staged| match native {
        NativePlot::Marginal(c) => attach(staged, c.native.clone(), requests),
        NativePlot::MappedMarginal(c) => attach(staged, c.native.clone(), requests),
        _ => Err(PyTypeError::new_err("expected Marginal")),
    })
}

#[derive(Clone, Copy)]
pub(super) enum Channel {
    SourceRows,
    Hue,
    Group,
}

pub(super) enum Binding {
    SourceRows(lichtung_plot::data::SourceRows),
    Hue(lichtung_plot::CategoryValues),
    Group(lichtung_plot::CategoryValues),
}

impl Channel {
    pub(super) fn capture(
        self,
        staged: &mut PyPlotOwner,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<Binding> {
        match self {
            Self::SourceRows => {
                let (inputs, ids) = input::panel::source_rows(&staged.inputs, value, None)?;
                staged.inputs = inputs;
                Ok(Binding::SourceRows(ids))
            }
            Self::Hue | Self::Group => {
                let hue = matches!(self, Self::Hue);
                let (inputs, values) = input::panel::regional_channel(
                    &staged.inputs,
                    value,
                    if hue { "hue" } else { "group" },
                )?;
                staged.inputs = inputs;
                Ok(if hue {
                    Binding::Hue(values)
                } else {
                    Binding::Group(values)
                })
            }
        }
    }
}

pub(super) fn rebind(
    slf: &Bound<'_, PyPlotOwner>,
    value: &Bound<'_, PyAny>,
    role: Channel,
) -> PyResult<()> {
    if matches!(
        slf.try_borrow()?.native.as_deref(),
        Some(NativePlot::MappedMatrix(_))
    ) {
        return super::matrix::rebind(slf, value, role);
    }
    edit(slf, |native, staged| {
        let NativePlot::MappedMarginal(config) = native else {
            return Err(PyTypeError::new_err("expected a mapped Marginal"));
        };
        let plot = config.native.clone();
        let channel = role.capture(staged, value)?;
        let (plot, events) = callbacks::draw_batch(slf.py(), vec![], move || match channel {
            Binding::SourceRows(ids) => plot.source_rows(ids),
            Binding::Hue(values) => plot.hue(values),
            Binding::Group(values) => plot.group(values),
        })?;
        // Native recipes emit no Python draw event. Only a new occurrence
        // retires its local inset edits and replays the host declarations.
        if staged.roots.declarations.is_empty() && staged.roots.insets.is_empty() {
            return Ok((plot, events));
        }
        for side in [
            MarginalRegion::Joint,
            MarginalRegion::Top,
            MarginalRegion::Right,
        ] {
            if !plot
                .panel_draw(side)
                .is_some_and(|draw| draw.kind() == PanelDrawKind::Recipe)
            {
                continue;
            }
            let path = PanelPath::root().marginal(side);
            if config.native.marginal_occurrence(&path) != plot.marginal_occurrence(&path) {
                staged
                    .roots
                    .reset_regions(slf.py(), |p| p == &path, |_| true)?;
            }
        }
        Ok((plot, events))
    })
}

pub(super) fn get(slf: &Bound<'_, PyPlotOwner>, path: &PanelPath) -> PyResult<Py<PyAny>> {
    let py = slf.py();
    let (plot, roots, inputs) = {
        let owner = slf.try_borrow()?;
        let native = native_snapshot(owner.native.as_ref())?;
        let plot = match native.as_ref() {
            NativePlot::MappedMarginal(c) => c.native.get_panel(path),
            NativePlot::MappedMatrix(c) => c.native.get_panel(path),
            NativePlot::Upset(c) => c.native.get_panel(path),
            _ => {
                return Err(crate::data_error(
                    "expected an explicitly mounted scientific child",
                ))
            }
        }
        .map_err(crate::native_error)?;
        let (mut roots, inputs) = owner.roots.region_snapshot(py, path)?;
        // Recipe panels have no Python factory or inset templates. Look up
        // their actual component scopes without scanning sibling regions.
        if roots.declarations.is_empty()
            && !owner.roots.regions.contains_key(path)
            && !owner.roots.insets.is_empty()
        {
            for (local, _) in plot.component_scopes().map_err(crate::native_error)? {
                if !local.is_root() {
                    if let Some(scope) = owner.roots.roots_at(&path.prefixed(&local))? {
                        scope.clone_into(py, roots.roots_at_mut_or_insert(&local)?)?;
                    }
                }
            }
        }
        (plot, roots, inputs)
    };
    faceted::restore_panel(py, plot, roots, inputs)
}

fn overlay_slots(
    native: &NativePlot,
) -> PyResult<std::collections::HashMap<PanelPath, Vec<usize>>> {
    all_families!(call_configs, native, c => c.native.regional_overlay_slots())
        .map_err(crate::native_error)
}

// A host overlay appends a group of contributions in each receiving child.
// Its callbacks must follow those slots even when the child later detaches.
pub(super) fn install_overlay(
    slf: &Bound<'_, PyPlotOwner>,
    expected: &Arc<NativePlot>,
    incoming: &Arc<NativePlot>,
    pins: &CallbackRoots,
) -> PyResult<bool> {
    let after = overlay_slots(incoming)?;
    if after.is_empty() {
        return Ok(false);
    }
    let before = overlay_slots(expected)?;
    let mut staged = PyPlotOwner::copy(slf)?;
    let mut changed = false;
    for (path, slots) in after {
        let prior = before.get(&path).map_or(0, Vec::len);
        if slots.len() <= prior {
            continue;
        }
        changed = true;
        // Each contribution can later be removed or replaced independently.
        // A surviving sibling must not pin the retired layer's callbacks.
        for root in incoming.roots(&path).map_err(crate::native_error)? {
            let Some(LayerSlot::Added(id)) = root.layer_slot() else {
                continue;
            };
            if !slots[prior..].contains(&id) {
                continue;
            }
            let snapshot = incoming.snapshot(&root).map_err(crate::native_error)?;
            let selected = components::select_pins(slf.py(), &snapshot, pins.iter())?;
            if selected.is_empty() {
                continue;
            }
            let scope = staged.roots.roots_at_mut_or_insert(&path)?;
            let slot = CallbackSlot::LayerExtra(id);
            scope.prepare_slot(&slot, &selected)?;
            scope.replace(slot, selected);
        }
    }
    if !changed {
        return Ok(false);
    }
    staged.native = Some(Arc::clone(incoming));
    commit(slf, expected, staged)?;
    Ok(true)
}

fn replay_overlays(
    slf: &Bound<'_, PyPlotOwner>,
    baseline: &NativePlot,
    staged: &mut PyPlotOwner,
) -> PyResult<()> {
    let owner = slf.try_borrow()?;
    if !owner
        .roots
        .insets
        .iter()
        .any(|e| !e.roots.layer_extra.is_empty() || !e.roots.layer_point_color.is_empty())
    {
        return Ok(());
    }
    let before = overlay_slots(baseline)?;
    if before.is_empty() {
        return Ok(());
    }
    let after = overlay_slots(staged.native.as_deref().expect("prepared plot"))?;
    for (path, old_slots) in before {
        let (Some(current), Some(old)) = (after.get(&path), owner.roots.roots_at(&path)?) else {
            continue;
        };
        if old_slots.len() != current.len() {
            return Err(crate::data_error(
                "regional overlay contribution count changed",
            ));
        }
        for (old_slot, &new_slot) in old_slots.iter().zip(current) {
            for (pins, slot) in [
                (
                    old.layer_extra.get(old_slot),
                    CallbackSlot::ReplaceLayerExtra(new_slot),
                ),
                (
                    old.layer_point_color.get(old_slot),
                    CallbackSlot::LayerPointColor(new_slot),
                ),
            ] {
                let Some(pins) = pins else { continue };
                let scope = staged.roots.roots_at_mut_or_insert(&path)?;
                scope.prepare_slot(&slot, pins)?;
                scope.replace(slot, callbacks::clone_roots(slf.py(), pins)?);
            }
        }
    }
    Ok(())
}
