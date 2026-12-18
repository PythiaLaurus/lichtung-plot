//! Regional acquisition is an edit of a complete Plot snapshot. Native draws
//! run without a Python owner borrow, including rebinds across all regions.
use std::sync::{Arc, OnceLock};

use lichtung_plot::{
    coordinates::AxisRef,
    data::PanelDrawKind,
    elements::ViewTarget,
    kind::{MappedMarginal, MarginalFamily},
    layout::{MarginalRegion, PanelPath},
    Plot,
};
use pyo3::{
    exceptions::{PyRuntimeError, PyTypeError},
    prelude::*,
    PyTraverseError, PyVisit,
};

use super::{native_snapshot, NativePlot, PlotRoots, PyPlotOwner};
use crate::{
    callbacks::{self, CallbackHolder, CallbackRoots},
    input::{self, Config, InputRoots},
    owner::{faceted, CallbackSlot, DrawnPanel, PlotInsetDeclaration, PlotScopeRoots},
};

pub(in crate::owner) struct RegionBinding {
    factory: Option<Py<CallbackHolder>>,
    inputs: InputRoots,
    declarations: Vec<PlotInsetDeclaration>,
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

    pub(super) fn install_host_axis(
        &mut self,
        py: Python<'_>,
        path: &PanelPath,
        axis: &AxisRef,
        extra: &CallbackRoots,
        projection: Option<&CallbackRoots>,
    ) -> PyResult<()> {
        let host = self
            .roots_at_mut_or_insert(path)?
            .host_axes
            .get_or_insert_with(Box::default);
        host.extra.extend(callbacks::clone_roots(py, extra)?);
        if let Some(scale) = projection {
            host.projection
                .insert(axis.clone(), callbacks::clone_roots(py, scale)?);
        }
        Ok(())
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
            for entry in &mut child.root.axis_scale_overrides {
                entry.axis = match entry.axis {
                    AxisRef::X => AxisRef::Y,
                    AxisRef::Y => AxisRef::X,
                    _ => continue,
                };
            }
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
            roots.root.extra.extend(axes.extra);
            for (axis, pins) in axes.projection {
                let retired = roots.prepare_axis_scale_override()?;
                roots.replace_axis_scale_override(axis, ViewTarget::Each, pins, retired);
            }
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

fn attach<K: MarginalFamily + Send>(
    py: Python<'_>,
    staged: &mut PyPlotOwner,
    plot: Plot<K>,
    side: MarginalRegion,
    request: &Bound<'_, PyAny>,
) -> PyResult<(Plot<MappedMarginal>, Vec<DrawnPanel>)> {
    let path = PanelPath::root().marginal(side);
    let parent = plot.marginal_inputs(side).map_err(crate::native_error)?;
    let declaration = faceted::mapping::Declaration::resolve(request)?;
    let (inputs, bound) = declaration.regional(&staged.inputs, &parent)?;
    staged.inputs = inputs;
    let (draw, pin, roots, child_inputs) = bound.into_region();
    let (plot, events) =
        callbacks::draw_batch(py, pin.into_iter().collect(), move || match side {
            MarginalRegion::Joint => plot.joint(draw),
            MarginalRegion::Top => plot.top(draw),
            MarginalRegion::Right => plot.right(draw),
            _ => unreachable!("validated side"),
        })?;
    // Python factories supply their own snapshot in the draw batch.
    let retained = matches!(staged.native.as_deref(), Some(NativePlot::MappedMarginal(c))
        if c.native.marginal_occurrence(&path) == plot.marginal_occurrence(&path));
    if !retained && events.is_empty() {
        staged.roots.reset_regions(py, |p| p == &path, |_| true)?;
        staged
            .roots
            .replace_marginal(&plot, path, roots, child_inputs, None)?;
    }
    Ok((plot, events))
}

pub(super) fn mount(
    slf: &Bound<'_, PyPlotOwner>,
    side: &str,
    request: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let side = match side {
        "joint" => MarginalRegion::Joint,
        "top" => MarginalRegion::Top,
        "right" => MarginalRegion::Right,
        _ => return Err(PyTypeError::new_err("expected joint, top or right")),
    };
    edit(slf, |native, staged| match native {
        NativePlot::Marginal(c) => attach(slf.py(), staged, c.native.clone(), side, request),
        NativePlot::MappedMarginal(c) => attach(slf.py(), staged, c.native.clone(), side, request),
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
        if staged.roots.declarations.is_empty() {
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
            _ => {
                return Err(crate::data_error(
                    "expected an explicitly mounted scientific child",
                ))
            }
        }
        .map_err(crate::native_error)?;
        let (roots, inputs) = owner.roots.region_snapshot(py, path)?;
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
        let scope = staged.roots.roots_at_mut_or_insert(&path)?;
        for &id in &slots[prior..] {
            let slot = CallbackSlot::LayerExtra(id);
            scope.prepare_slot(&slot, pins)?;
            scope.replace(slot, callbacks::clone_roots(slf.py(), pins)?);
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
        .any(|e| !e.roots.layer_extra.is_empty())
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
            if let Some(pins) = old.layer_extra.get(old_slot) {
                let scope = staged.roots.roots_at_mut_or_insert(&path)?;
                let slot = CallbackSlot::ReplaceLayerExtra(new_slot);
                scope.prepare_slot(&slot, pins)?;
                scope.replace(slot, callbacks::clone_roots(slf.py(), pins)?);
            }
        }
    }
    Ok(())
}
