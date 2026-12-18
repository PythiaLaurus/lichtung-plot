//! Rules own factories or independent prototypes even with zero occurrences.
//! A mounted cell owns only the Python edges of that particular acquisition.
use std::collections::{HashMap, HashSet};

use lichtung_plot::{
    data::{InstanceId, PanelDraw, PanelDrawKind},
    kind::MappedMatrix,
    Plot,
};
use pyo3::{prelude::*, PyTraverseError, PyVisit};

use crate::{
    callbacks::CallbackHolder,
    input::InputRoots,
    owner::{DrawnPanel, NativePlot, PlotRoots},
};

#[derive(Default)]
pub(in crate::owner) struct MatrixRoots {
    factories: HashMap<InstanceId, Py<CallbackHolder>>,
    prototypes: HashMap<InstanceId, (PlotRoots, InputRoots)>,
}

fn copy_plot(
    py: Python<'_>,
    snapshot: &(PlotRoots, InputRoots),
) -> PyResult<(PlotRoots, InputRoots)> {
    let mut roots = PlotRoots::default();
    snapshot.0.clone_into(py, &mut roots)?;
    Ok((roots, snapshot.1.clone_ref(py)))
}

impl MatrixRoots {
    pub(super) fn factory(&mut self, draw: &PanelDraw, holder: Py<CallbackHolder>) {
        self.factories.insert(draw.declaration_id().clone(), holder);
    }

    pub(super) fn prototype(&mut self, draw: &PanelDraw, roots: PlotRoots, inputs: InputRoots) {
        self.prototypes
            .insert(draw.declaration_id().clone(), (roots, inputs));
    }

    pub(in crate::owner) fn copy(&self, py: Python<'_>) -> PyResult<Self> {
        let mut copy = Self::default();
        for (id, holder) in &self.factories {
            copy.factories.insert(id.clone(), holder.clone_ref(py));
        }
        for (id, snapshot) in &self.prototypes {
            copy.prototypes.insert(id.clone(), copy_plot(py, snapshot)?);
        }
        Ok(copy)
    }

    pub(in crate::owner) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for holder in self.factories.values() {
            visit.call(holder)?;
        }
        for (roots, inputs) in self.prototypes.values() {
            roots.traverse(visit)?;
            inputs.traverse(visit)?;
        }
        Ok(())
    }

    fn retain_rules(&mut self, plot: &Plot<MappedMatrix>) {
        let ids: HashSet<_> = plot.matrix_draws().map(PanelDraw::declaration_id).collect();
        self.factories.retain(|id, _| ids.contains(id));
        self.prototypes.retain(|id, _| ids.contains(id));
    }
}

impl PlotRoots {
    pub(super) fn install_matrix(
        &mut self,
        py: Python<'_>,
        baseline: &NativePlot,
        plot: &Plot<MappedMatrix>,
        events: Vec<DrawnPanel>,
    ) -> PyResult<()> {
        self.matrix_draws.retain_rules(plot);
        let mut previous: HashMap<_, _> = match baseline {
            NativePlot::MappedMatrix(c) => c
                .native
                .matrix_occurrences()
                .map(|(path, id, ..)| (path, id))
                .collect(),
            _ => HashMap::new(),
        };
        let mut changed = HashMap::new();
        for (path, id, draw, swapped) in plot.matrix_occurrences() {
            if previous.remove(&path) != Some(id) {
                changed.insert(path, (draw, swapped));
            }
        }
        if !previous.is_empty() || !changed.is_empty() {
            self.reset_regions(
                py,
                |path| previous.contains_key(path) || changed.contains_key(path),
                |path| changed.contains_key(path),
            )?;
        }
        for event in events {
            let (path, roots, inputs, _) = event.into_region();
            let swapped = match changed.remove(&path) {
                Some((Some(draw), swapped)) if draw.kind() == PanelDrawKind::Function => swapped,
                _ => return Err(crate::data_error("unexpected Matrix draw event")),
            };
            self.replace_region(path, roots, inputs, None, swapped)?;
        }
        for (path, (draw, swapped)) in changed {
            let (roots, inputs) = self.matrix_draws.acquire(py, draw)?;
            self.replace_region(path, roots, inputs, None, swapped)?;
        }
        Ok(())
    }
}

impl MatrixRoots {
    fn acquire(
        &self,
        py: Python<'_>,
        draw: Option<&PanelDraw>,
    ) -> PyResult<(PlotRoots, InputRoots)> {
        let Some(draw) = draw else {
            return Ok(Default::default());
        };
        match draw.kind() {
            // Independent plots restored from a Full recipe have no Python
            // edges, even when a masked rule acquires its first occurrence.
            PanelDrawKind::Plot => self
                .prototypes
                .get(draw.declaration_id())
                .map(|snapshot| copy_plot(py, snapshot))
                .transpose()
                .map(Option::unwrap_or_default),
            PanelDrawKind::Recipe => Ok(Default::default()),
            PanelDrawKind::Function => Err(crate::data_error("missing Matrix draw event")),
        }
    }
}
