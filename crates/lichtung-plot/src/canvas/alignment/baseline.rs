//! Measured first-line anchors are distances from CSS tops. Keep the
//! selected plans so solving changes placement, never their line breaks.

use super::{
    alignment_add, alignment_filled, alignment_sub, alignment_vec, AlignmentMemberMetrics,
    CanvasScope, PreparedAlignmentConstraints,
};
use crate::canvas::{tracks::CanvasGridAssignment, PanelIntrinsics, TextPanelPlan};
use crate::layout::fit::{self, FitScope};
use crate::layout::kernel::{nearest_spatial_quanta, required_length};
use crate::layout::{ComponentPlan, PixelRect};
use crate::Error;

enum Selected {
    Text(Box<TextPanelPlan>),
    Component(ComponentPlan),
}

struct Entry {
    index: usize,
    offset: i64,
    height: i64,
    selected: Option<Selected>,
}

#[derive(Default)]
pub(in crate::canvas) struct BaselinePlans(Vec<Entry>);

impl BaselinePlans {
    pub(in crate::canvas) fn measure(
        root: CanvasScope<'_, '_>,
        grid: &CanvasGridAssignment,
        scope: &FitScope,
    ) -> Result<Self, fit::PlanError> {
        let Some(axis) = root.canvas_topology().alignment_groups.baseline_axis() else {
            return Ok(Self::default());
        };
        let request = root.request();
        let placements = &root.canvas().placements;
        let mut entries = alignment_vec(axis.panels.len(), "Canvas baseline plans")?;
        for group in &axis.baselines {
            for &position in group {
                if entries.len().is_multiple_of(128) {
                    crate::operation::checkpoint()?;
                }
                crate::operation::check()?;
                let index = axis.panels[position].index;
                let cell = grid.owner_rect(index).expect("baseline owner");
                let missing = || {
                    let label = placements.owner_label_prefixed(&root.prefix_path(), index);
                    Error::Render(format!("Canvas Y allocated-box baseline alignment requires a real horizontal text baseline inside {label}").into())
                };
                let (offset, height, selected) = match &root.canvas_panels()[index] {
                    Some(PanelIntrinsics::Text(intrinsic)) => {
                        let source = placements.text(index).expect("text owner");
                        let plan = TextPanelPlan::measure(
                            source.as_ref(),
                            index,
                            cell,
                            &request,
                            *intrinsic,
                            scope,
                        )?;
                        let (offset, height) = plan.baseline()?.ok_or_else(missing)?;
                        (offset, height, Some(Selected::Text(Box::new(plan))))
                    }
                    Some(PanelIntrinsics::Element(intrinsic)) => {
                        let source = placements.element(index).expect("element owner");
                        let owner =
                            FitScope::new(&root.owner_container_address(index)?, scope.ordinal);
                        let (offset, height, plan) = intrinsic
                            .baseline(
                                source,
                                cell,
                                root.canvas().root_size.automatic_height(),
                                &request,
                                &owner,
                            )?
                            .ok_or_else(missing)?;
                        (offset, height, plan.map(Selected::Component))
                    }
                    _ => return Err(missing().into()),
                };
                if !offset.is_finite() || offset < 0. || offset > height || height > cell.height() {
                    return Err(missing().into());
                }
                entries.push(Entry {
                    index,
                    offset: nearest_spatial_quanta(offset)?,
                    height: nearest_spatial_quanta(required_length(height)?)?,
                    selected,
                });
            }
        }
        entries.sort_unstable_by_key(|entry| entry.index);
        Ok(Self(entries))
    }

    pub(in crate::canvas) fn bounds(&self, index: usize) -> Option<(i64, i64)> {
        let position = self
            .0
            .binary_search_by_key(&index, |entry| entry.index)
            .ok()?;
        let entry = &self.0[position];
        Some((entry.offset, entry.height))
    }

    fn take(&mut self, index: usize) -> Option<Selected> {
        let position = self
            .0
            .binary_search_by_key(&index, |entry| entry.index)
            .ok()?;
        self.0[position].selected.take()
    }

    pub(in crate::canvas) fn text(
        &mut self,
        index: usize,
        cell: PixelRect,
    ) -> Option<TextPanelPlan> {
        match self.take(index)? {
            Selected::Text(plan) => Some(plan.move_into(cell)),
            Selected::Component(_) => unreachable!("baseline text owner"),
        }
    }

    pub(in crate::canvas) fn component(&mut self, index: usize) -> Option<ComponentPlan> {
        match self.take(index)? {
            Selected::Component(plan) => Some(plan),
            Selected::Text(_) => unreachable!("baseline component owner"),
        }
    }
}

impl PreparedAlignmentConstraints {
    /// In bottom-up coordinates, top[i] - offset[i] = top[j] - offset[j].
    /// Start-edge classes have already merged equal tops. Assign relative
    /// potentials once per connected component, then take its largest
    /// common translation inside all original top bounds.
    pub(super) fn bind_baselines(
        &self,
        root: CanvasScope<'_, '_>,
        metrics: &[AlignmentMemberMetrics],
        tops: &mut [i64],
    ) -> Result<(), Error> {
        if self.baselines.is_empty() {
            return Ok(());
        }
        let mut graph = alignment_vec(tops.len(), "Canvas baseline graph")?;
        graph.resize_with(tops.len(), Vec::new);
        let mut link = |a: usize, b: usize, delta: i64| -> Result<(), Error> {
            let edges = &mut graph[self.panels[a].right];
            fit::reserve_growth(edges, 1, "Canvas baseline links")?;
            edges.push((self.panels[b].right, delta, a, b));
            Ok(())
        };
        for group in &self.baselines {
            let a = group[0];
            for &b in &group[1..] {
                crate::operation::check()?;
                let delta = metrics[b].baseline.expect("measured baseline")
                    - metrics[a].baseline.expect("measured baseline");
                link(a, b, delta)?;
                link(b, a, -delta)?;
            }
        }
        let mut offsets = alignment_filled(tops.len(), None, "Canvas baseline offsets")?;
        let mut queue = alignment_vec(tops.len(), "Canvas baseline traversal")?;
        for start in 0..tops.len() {
            if graph[start].is_empty() || offsets[start].is_some() {
                continue;
            }
            queue.clear();
            queue.push(start);
            offsets[start] = Some(0);
            let mut cap = tops[start];
            let mut next = 0;
            while next < queue.len() {
                crate::operation::check()?;
                let node = queue[next];
                next += 1;
                let offset = offsets[node].expect("visited baseline node");
                cap = cap.min(alignment_sub(
                    tops[node],
                    offset,
                    "Canvas baseline cap overflowed",
                )?);
                for &(other, delta, a, b) in &graph[node] {
                    crate::operation::check()?;
                    let value = alignment_add(offset, delta, "Canvas baseline offset overflowed")?;
                    if let Some(previous) = offsets[other] {
                        if previous != value {
                            let label = |p: usize| {
                                root.canvas()
                                    .placements
                                    .owner_label_prefixed(&root.prefix_path(), self.panels[p].index)
                            };
                            return Err(Error::Render(format!("Canvas Y allocated-box baseline and top edge constraints conflict for {} and {}", label(a), label(b)).into()));
                        }
                    } else {
                        offsets[other] = Some(value);
                        queue.push(other);
                    }
                }
            }
            for &node in &queue {
                crate::operation::check()?;
                tops[node] = alignment_add(
                    cap,
                    offsets[node].expect("baseline offset"),
                    "Canvas baseline endpoint overflowed",
                )?;
            }
        }
        Ok(())
    }
}
