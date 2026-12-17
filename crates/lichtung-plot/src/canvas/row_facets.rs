//! A single Canvas declaration owns a native row partition. Its producers
//! share the root operation, registry, font census and layout feedback.
use super::{CanvasAnchor, CanvasScope, PreparedComposition};
use crate::layout::kernel::FeedbackRound;
use crate::layout::{PixelRect, RootFramePlan, RootRequest};
use crate::orchestrator::facets::{self, OwnedFacetPlan};
use crate::orchestrator::root::PreparedFacetTopology;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};

/// One scan per source in a declaration batch, independent of grid area.
/// This cache validates keys only; it never identifies mounted occurrences.
#[derive(Default)]
pub(super) struct FacetCells(
    HashMap<*const crate::layout::FacetSpec, HashSet<crate::layout::FacetCell>>,
);

impl FacetCells {
    pub(super) fn occupied(
        &mut self,
        spec: &crate::layout::FacetSpec,
    ) -> Result<&HashSet<crate::layout::FacetCell>> {
        let id = std::ptr::from_ref(spec);
        if !self.0.contains_key(&id) {
            let mut cells = HashSet::new();
            for row in 0..spec.values().next().expect("facet values").len() {
                crate::operation::check()?;
                if let Some(cell) = spec.original_cell_at(row) {
                    cells
                        .try_reserve(1)
                        .map_err(|e| Error::Render(format!("Canvas facet keys: {e}").into()))?;
                    cells.insert(cell);
                }
            }
            super::reserve_canvas_range_map(&mut self.0, 1, "Canvas facet partitions")?;
            self.0.insert(id, cells);
        }
        Ok(&self.0[&id])
    }
}

pub(super) fn topology(anchor: Option<&CanvasAnchor>) -> Option<&PreparedFacetTopology> {
    let Some(CanvasAnchor::Facets(content)) = anchor else {
        return None;
    };
    let PreparedComposition::Facets(topology) = content.as_ref() else {
        unreachable!("row partition")
    };
    Some(topology)
}

impl<'a> CanvasScope<'a, '_> {
    pub(super) fn row_facets(self, index: usize) -> Option<&'a PreparedFacetTopology> {
        topology(self.canvas_topology().slots[index].as_ref())
    }

    pub(super) fn facet_size(
        self,
        topology: &PreparedFacetTopology,
        width: Option<f64>,
        round: &FeedbackRound,
    ) -> Result<(f64, f64)> {
        let first = self.plot(&topology.shared_titles_from)?;
        let theme = crate::text::TextRequestContext::new(&topology.appearance, &self.root.text);
        facets::natural_size(
            first.source,
            self.root,
            topology,
            &theme,
            width.map_or(RootRequest::Natural, RootRequest::width),
            round,
        )?
        .layout_dimensions()
    }

    pub(super) fn facet_minimum(self, topology: &PreparedFacetTopology) -> Result<(f64, f64)> {
        let theme = crate::text::TextRequestContext::new(&topology.appearance, &self.root.text);
        let minima = topology.body_minima(self.root, &theme)?;
        let (width, height) = topology.grid_minimum(&minima, &theme)?;
        Ok((
            theme.root_outer_width(width)?,
            theme.root_outer_height(&crate::theme::spacing::ExactLength::pixels(height)?)?,
        ))
    }
}

pub(super) struct MountedPlan {
    pub(super) slot: usize,
    pub(super) outer: PixelRect,
    pub(super) frame: std::sync::Arc<RootFramePlan>,
    pub(super) paint: crate::Color,
    pub(super) grid: OwnedFacetPlan,
}

impl super::OwnedCanvasPlan {
    pub(super) fn facet_plan(&self, index: usize) -> Option<&MountedPlan> {
        self.facets
            .binary_search_by_key(&index, |plan| plan.slot)
            .ok()
            .map(|i| &self.facets[i])
    }
}

impl MountedPlan {
    pub(super) fn report_node(
        &self,
        owner: &crate::layout::PanelPath,
        allocated: crate::layout::Rect,
        root_height: f64,
        root: &crate::orchestrator::root::Root<'_>,
        measured: &crate::orchestrator::plan::MeasuredOwnedPlan,
    ) -> Result<crate::layout::LayoutNode> {
        use crate::layout::{LayoutNode, LayoutRole, RectRef};
        let mut node = LayoutNode::new(
            owner.clone(),
            LayoutRole::Panel,
            allocated,
            Some(RectRef::panel(owner.clone())),
        );
        node.children
            .push(self.grid.report_grid(root, measured, root_height)?);
        node.children
            .extend(self.frame.root_text.report_nodes(owner, root_height)?);
        Ok(node)
    }

    pub(super) fn render(
        &self,
        scope: CanvasScope<'_, '_>,
        backend: &mut dyn crate::render::backend::Backend,
        scene: &facets::FacetScene<'_, '_>,
    ) -> Result<()> {
        use crate::render::backend::{with_paint, SurfaceRole};
        let owner = scope.owner_path(self.slot);
        let mut clipped = super::FreePanelBackend::scoped(backend, &owner, self.outer)?;
        // Native strip and shared-title layers are local to the facet frame.
        // Qualify every layer at the mount, independently of displayed keys.
        clipped.layer_prefix = Some(format!("canvas-{}-panel-{}-", scope.level_id(), self.slot));
        with_paint(
            &mut clipped,
            &owner,
            crate::layout::PaintRole::PanelSurface,
            None,
            |backend| backend.draw_surface(self.outer, self.paint, SurfaceRole::InlinePanel),
        )?;
        let source = scope
            .canvas()
            .placements
            .plot(self.slot)
            .expect("facet declaration");
        self.grid.render(source, &self.frame, &mut clipped, scene)
    }
}
