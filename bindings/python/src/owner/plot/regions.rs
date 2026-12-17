//! Regional acquisition is an edit of a complete Plot snapshot. Native draws
//! run without a Python owner borrow, including when a row edit invokes both.
use std::sync::{Arc, OnceLock};

use lichtung_plot::{
    coordinates::AxisRef,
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
    owner::{faceted, CallbackSlot, DrawnPanel},
};

pub(in crate::owner) struct RegionBinding {
    factory: Option<Py<CallbackHolder>>,
    inputs: InputRoots,
    declarations: Vec<crate::owner::PlotInsetDeclaration>,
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

    fn replace_region(
        &mut self,
        path: PanelPath,
        mut child: Self,
        inputs: InputRoots,
        factory: Option<Py<CallbackHolder>>,
    ) -> PyResult<()> {
        if let Some(old) = self.roots_at_mut(&path)? {
            child.root.host_axes = old.host_axes.take();
        }
        self.insets.retain(|entry| {
            !entry
                .key
                .materialize()
                .split_region()
                .is_some_and(|(root, _)| root == path)
        });
        self.lookup = OnceLock::new();
        if path == PanelPath::root().marginal(MarginalRegion::Right) {
            use CallbackSlot as C;
            for (x, y) in [
                (C::XFormat, C::YFormat),
                (C::XTick, C::YTick),
                (C::XMinorFormat, C::YMinorFormat),
                (C::XScale, C::YScale),
            ] {
                child.root.slots.swap(x.index(), y.index());
            }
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
        for entry in &self.insets {
            if let Some((root, local)) = entry.key.materialize().split_region() {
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
                roots.replace_axis_scale_override(
                    axis,
                    lichtung_plot::elements::ViewTarget::Each,
                    pins,
                    retired,
                );
            }
        }
        Ok((roots, inputs))
    }
}

pub(super) fn mapped(slf: &Bound<'_, PyPlotOwner>) -> PyResult<bool> {
    Ok(matches!(
        slf.try_borrow()?.native.as_deref(),
        Some(NativePlot::MappedMarginal(_))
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
        staged.roots.replace_region(path, roots, inputs, factory)?;
    }
    let config = input::defaults(Config::restored(plot)?, &staged.inputs, vec![]);
    staged.native = Some(Arc::new(NativePlot::MappedMarginal(config)));
    slf.try_borrow()?.check_structure_version(&baseline)?;
    replay_overlays(slf, &baseline, &mut staged)?;
    commit(slf, &baseline, staged)
}

pub(super) fn is_mounted(native: &NativePlot, path: &PanelPath) -> bool {
    match native {
        NativePlot::MappedMarginal(c) => c.native.get_panel(path).is_ok(),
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
    let (draw, pins) = if let Ok(owner) = request.cast::<PyPlotOwner>() {
        use lichtung_plot::data::IntoPanelDraw;
        let (native, roots, inputs) = owner.try_borrow()?.faceted_snapshot(py)?;
        let plot = all_families!(call_configs, native.as_ref(), cfg => cfg.native.clone().erase());
        staged.roots.replace_region(path, roots, inputs, None)?;
        (plot.into_panel_draw(), vec![])
    } else {
        let declaration = faceted::mapping::Declaration::resolve(request)?;
        let (inputs, draw, holder) = declaration.regional(&staged.inputs, &parent)?;
        staged.inputs = inputs;
        staged
            .roots
            .replace_region(path, PlotRoots::default(), InputRoots::default(), None)?;
        (draw, holder.into_iter().collect())
    };
    callbacks::draw_batch(py, pins, move || match side {
        MarginalRegion::Joint => plot.joint(draw),
        MarginalRegion::Top => plot.top(draw),
        MarginalRegion::Right => plot.right(draw),
        _ => unreachable!("validated side"),
    })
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

pub(super) fn rebind(
    slf: &Bound<'_, PyPlotOwner>,
    value: &Bound<'_, PyAny>,
    role: Channel,
) -> PyResult<()> {
    edit(slf, |native, staged| {
        let NativePlot::MappedMarginal(config) = native else {
            return Err(PyTypeError::new_err("expected a mapped Marginal"));
        };
        let plot = config.native.clone();
        let py = slf.py();
        match role {
            Channel::SourceRows => {
                let (inputs, ids) = input::panel::source_rows(&staged.inputs, value, None)?;
                staged.inputs = inputs;
                callbacks::draw_batch(py, vec![], move || plot.source_rows(ids))
            }
            Channel::Hue | Channel::Group => {
                let hue = matches!(role, Channel::Hue);
                let (inputs, values) = input::panel::regional_channel(
                    &staged.inputs,
                    value,
                    if hue { "hue" } else { "group" },
                )?;
                staged.inputs = inputs;
                callbacks::draw_batch(py, vec![], move || {
                    if hue {
                        plot.hue(values)
                    } else {
                        plot.group(values)
                    }
                })
            }
        }
    })
}

pub(super) fn get(slf: &Bound<'_, PyPlotOwner>, path: &PanelPath) -> PyResult<Py<PyAny>> {
    let py = slf.py();
    let (plot, roots, inputs) = {
        let owner = slf.try_borrow()?;
        let native = native_snapshot(owner.native.as_ref())?;
        let NativePlot::MappedMarginal(c) = native.as_ref() else {
            return Err(crate::data_error(
                "expected an explicitly mounted scientific child",
            ));
        };
        let plot = c.native.get_panel(path).map_err(crate::native_error)?;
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
