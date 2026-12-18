//! Callback ownership for local axis patches. A broadcast is one declaration,
//! not the set of panels occupied when it was authored.
use std::collections::HashSet;

use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef},
    elements::ViewTarget,
    layout::PanelPath,
};
use pyo3::{exceptions::PyMemoryError, prelude::*};

use crate::{
    callbacks::{clone_roots, CallbackRoots},
    values::numeric::{AxisRoots, PyTickGeneration, PyTimeTicks},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum AxisCallback {
    Scale,
    Generation,
    TimeGeneration,
    Format,
    MinorFormat,
}

pub(super) type Changes<'a> = [(AxisCallback, Option<&'a CallbackRoots>); 5];

impl AxisRoots {
    // Exact ticks and "auto" change only the exact-tick override. Minor
    // geometry without a formatter inherits the previous one.
    pub(super) fn changes(
        &self,
        edit: &AxisOptions,
        scale: bool,
        policy: Option<&Bound<'_, PyAny>>,
        clear_format: bool,
        clear_minor_format: bool,
    ) -> Changes<'_> {
        use AxisCallback as Field;
        [
            (Field::Scale, scale.then_some(&self.scale)),
            (
                Field::Generation,
                policy
                    .filter(|p| p.is_instance_of::<PyTickGeneration>())
                    .map(|_| &self.generation),
            ),
            (
                Field::TimeGeneration,
                policy
                    .filter(|p| p.is_instance_of::<PyTimeTicks>())
                    .map(|_| &self.generation),
            ),
            (
                Field::Format,
                (clear_format || edit.format.is_some()).then_some(&self.format),
            ),
            (
                Field::MinorFormat,
                (clear_minor_format || edit.minor_ticks.get_format().is_some())
                    .then_some(&self.minor),
            ),
        ]
    }
}

struct Pin {
    axis: AxisRef,
    field: AxisCallback,
    target: ViewTarget,
    roots: CallbackRoots,
}

#[derive(Default)]
pub(super) struct AxisPins(Vec<Pin>);

impl AxisPins {
    pub(super) fn clone_refs(&self, py: Python<'_>) -> PyResult<Self> {
        let mut pins = Vec::new();
        pins.try_reserve(self.0.len())
            .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
        for pin in &self.0 {
            pins.push(Pin {
                axis: pin.axis.clone(),
                field: pin.field,
                target: pin.target.clone(),
                roots: clone_roots(py, &pin.roots)?,
            });
        }
        Ok(Self(pins))
    }

    pub(super) fn groups(&self, projection: bool) -> impl Iterator<Item = &CallbackRoots> {
        self.0
            .iter()
            .filter(move |pin| (pin.field == AxisCallback::Scale) == projection)
            .map(|pin| &pin.roots)
    }

    pub(super) fn transpose(&mut self) {
        for pin in &mut self.0 {
            pin.axis = match pin.axis {
                AxisRef::X => AxisRef::Y,
                AxisRef::Y => AxisRef::X,
                _ => continue,
            };
        }
    }

    // Called only on a staged copy. Keep explicit members that still use the
    // previous field, even when a later request used the facet shorthand.
    pub(super) fn apply(
        &mut self,
        py: Python<'_>,
        axis: &AxisRef,
        target: &ViewTarget,
        changes: &Changes<'_>,
    ) -> PyResult<()> {
        let mut paths = HashSet::new();
        if let ViewTarget::Members(members) = target {
            paths
                .try_reserve(members.len())
                .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
            paths.extend(members);
        }
        let selected = |path: &PanelPath| match target {
            ViewTarget::Facet(key) => path == &PanelPath::root().facet(key.clone()),
            _ => paths.contains(path),
        };
        self.0.retain_mut(|pin| {
            if pin.axis != *axis
                || !changes
                    .iter()
                    .any(|(field, roots)| pin.field == *field && roots.is_some())
            {
                return true;
            }
            if matches!(target, ViewTarget::Each) {
                return false;
            }
            match &mut pin.target {
                ViewTarget::Facet(key) => !selected(&PanelPath::root().facet(key.clone())),
                ViewTarget::Members(members) => {
                    members.retain(|path| !selected(path));
                    !members.is_empty()
                }
                _ => true,
            }
        });
        self.0
            .try_reserve(changes.len())
            .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
        for &(field, roots) in changes {
            if let Some(roots) = roots.filter(|r| !r.is_empty()) {
                self.0.push(Pin {
                    axis: axis.clone(),
                    field,
                    target: target.clone(),
                    roots: clone_roots(py, roots)?,
                });
            }
        }
        Ok(())
    }

    pub(super) fn detach(&mut self, host: Self) {
        self.0.extend(host.0);
    }
}
