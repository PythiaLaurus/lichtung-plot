//! Report the accepted grid without reconstructing positions from painted SVG.

use super::placement::Payload;
use super::{Canvas, CanvasScope, OwnedCanvasPlan, OwnedCanvasPlot};
use crate::layout::{
    FrozenCanvasLevelInfo, GridCellReport, GridCellState, InkExtent, LayoutNode, LayoutRole,
    PanelPath, Rect, RectRef,
};
use crate::orchestrator::root::CanvasAnchor;
use crate::{Error, Result};

type CanvasReportLayout = (
    Option<LayoutNode>,
    Vec<LayoutNode>,
    Vec<GridCellReport>,
    Vec<FrozenCanvasLevelInfo>,
);

impl Canvas {
    #[expect(
        clippy::too_many_lines,
        reason = "one actual layout traversal retains all canonical grid cells and free panel owners"
    )]
    pub(crate) fn report_layout(
        &self,
        scope: CanvasScope<'_, '_>,
        plan: &OwnedCanvasPlan,
        root_height: f64,
        measured: &crate::orchestrator::plan::MeasuredOwnedPlan,
        captured_free_nodes: &[crate::layout::CapturedCanvasFreeNode],
    ) -> Result<CanvasReportLayout> {
        struct PendingReport<'a, 'src, 'p, 'm> {
            scope: CanvasScope<'a, 'src>,
            plan: &'p OwnedCanvasPlan,
            root_height: f64,
            measured: &'m crate::orchestrator::plan::MeasuredOwnedPlan,
            local: LocalCanvasReport,
            children: Vec<usize>,
            next: usize,
        }
        let root_local =
            self.report_layout_local(scope, plan, root_height, measured, captured_free_nodes)?;
        let children: Vec<usize> = plan
            .nested
            .iter()
            .enumerate()
            .filter_map(|(index, nested)| nested.as_ref().map(|_| index))
            .collect();
        let mut stack = Vec::new();
        stack.push(PendingReport {
            scope,
            plan,
            root_height,
            measured,
            local: root_local,
            children,
            next: 0,
        });
        loop {
            let frame = stack
                .pop()
                .ok_or_else(|| Error::Render("Canvas report stack ended unexpectedly".into()))?;
            if frame.next < frame.children.len() {
                let index = frame.children[frame.next];
                let child_scope = frame.scope.child_scope(index).ok_or_else(|| {
                    Error::Render("nested Canvas report owner has no prepared level".into())
                })?;
                let child_plan = &*frame
                    .plan
                    .nested
                    .get(index)
                    .and_then(Option::as_ref)
                    .ok_or_else(|| Error::Render("nested Canvas report plan missing".into()))?
                    .content;
                let child_local = child_scope.canvas().report_layout_local(
                    child_scope,
                    child_plan,
                    frame.root_height,
                    frame.measured,
                    captured_free_nodes,
                )?;
                let child_children: Vec<usize> = child_plan
                    .nested
                    .iter()
                    .enumerate()
                    .filter_map(|(child_index, nested)| nested.as_ref().map(|_| child_index))
                    .collect();
                let root_height = frame.root_height;
                let measured = frame.measured;
                stack.push(frame);
                stack.push(PendingReport {
                    scope: child_scope,
                    plan: child_plan,
                    root_height,
                    measured,
                    local: child_local,
                    children: child_children,
                    next: 0,
                });
                continue;
            }
            let local = frame.local;
            let Some(parent) = stack.last_mut() else {
                return Ok((local.grid, local.free_nodes, local.cells, local.levels));
            };
            let index = parent.children[parent.next];
            let owner = parent.scope.owner_path(index);
            let child_frame = &parent
                .plan
                .nested
                .get(index)
                .and_then(Option::as_ref)
                .ok_or_else(|| Error::Render("nested Canvas report plan missing".into()))?
                .frame;
            let node = parent
                .local
                .grid
                .as_mut()
                .and_then(|grid| find_report_node_mut(grid, &owner))
                .or_else(|| {
                    parent
                        .local
                        .free_nodes
                        .iter_mut()
                        .find_map(|node| find_report_node_mut(node, &owner))
                })
                .ok_or_else(|| {
                    Error::Render("nested Canvas report placeholder node missing".into())
                })?;
            node.children.extend(
                child_frame
                    .root_text
                    .report_nodes(&owner, parent.root_height)?,
            );
            if let Some(child_grid) = local.grid {
                node.children.push(child_grid);
            }
            node.children.extend(local.free_nodes);
            parent.local.levels.extend(local.levels);
            parent.next += 1;
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one actual layout traversal retains all canonical grid cells and free panel owners"
    )]
    fn report_layout_local(
        &self,
        scope: CanvasScope<'_, '_>,
        plan: &OwnedCanvasPlan,
        root_height: f64,
        measured: &crate::orchestrator::plan::MeasuredOwnedPlan,
        captured_free_nodes: &[crate::layout::CapturedCanvasFreeNode],
    ) -> Result<LocalCanvasReport> {
        let prefix = scope.prefix_path();
        let mut plots = plan.plots.iter();
        let mut rulers = plan.axes.iter();
        let mut text_panels = plan.text_panels.iter();
        let mut guide_panels = plan.guide_panels.iter().peekable();
        let mut element_panels = plan.element_panels.iter();
        let mut fixed_panels = plan.fixed_panels.iter();
        let grid_count = self.placements.grid_len();
        let mut cells = Vec::new();
        let mut levels = Vec::new();
        let grid = if let Some(tracks) = &plan.grid.tracks {
            let mut grid = LayoutNode::new(
                prefix.clone(),
                LayoutRole::Grid,
                Rect::from_panel(tracks.bounds(), root_height)?,
                None,
            );
            let reported = grid_count + plan.crossings.len();
            crate::data::source::reserve_source(&mut cells, reported)?;
            crate::data::source::reserve_source(
                &mut grid.children,
                self.placements.slots().count() + plan.crossings.len(),
            )?;
            let mut empty = plan.crossings.iter().peekable();
            let mut occupied = 0;
            for physical in 0..reported {
                if let Some(cell) = empty.next_if(|cell| cell.slot.0 == physical) {
                    crate::operation::check()?;
                    let node = cell.report(root_height)?;
                    cells.push(GridCellReport {
                        row: physical / self.columns,
                        column: physical % self.columns,
                        state: GridCellState::Empty,
                        anchor: None,
                        allocated: node.allocated,
                        slot: None,
                    });
                    grid.children.push(node);
                    continue;
                }
                let index = occupied;
                occupied += 1;
                let (row, column) = self.placements.grid_coord(index).expect("grid slot");
                let slot = self.placements.slot(index);
                let anchor = self
                    .placements
                    .anchor(row, column)
                    .and_then(|owner| self.placements.grid_coord(owner));
                let state = match &slot {
                    Some(slot) if slot.is_filled() => GridCellState::Filled,
                    Some(slot) if slot.reservation().is_some() => GridCellState::Reserved,
                    Some(_) => GridCellState::Vacant,
                    None if anchor.is_some() => GridCellState::Covered,
                    None => GridCellState::Empty,
                };
                cells.push(GridCellReport {
                    row,
                    column,
                    state,
                    anchor,
                    allocated: Rect::from_panel(tracks.cell(row, column), root_height)?,
                    slot,
                });
                let Some(allocation) = plan.grid.owners[index] else {
                    continue;
                };
                let owner = self.placements.owner_path_prefixed(&prefix, index);
                let allocated = Rect::from_panel(allocation, root_height)?;
                let mut node = match state {
                    GridCellState::Reserved | GridCellState::Vacant => {
                        let rect_ref = Some(RectRef::slot_in(prefix.clone(), row, column));
                        let mut node = LayoutNode::new(
                            owner,
                            if state == GridCellState::Reserved {
                                LayoutRole::ReservedSlot
                            } else {
                                LayoutRole::VacantSlot
                            },
                            allocated,
                            rect_ref,
                        );
                        node.ink = InkExtent::Empty;
                        node
                    }
                    GridCellState::Filled => self.report_filled_owner(
                        scope,
                        index,
                        owner,
                        allocated,
                        root_height,
                        measured,
                        plan,
                        &mut plots,
                        &mut rulers,
                        &mut text_panels,
                        &mut guide_panels,
                        &mut element_panels,
                        &mut fixed_panels,
                    )?,
                    _ => {
                        return Err(Error::Render(
                            "nonanchor Canvas cell has an allocated owner".into(),
                        ))
                    }
                };
                node.measured = plan.grid.owner_minima[index];
                grid.children.push(node);
            }
            append_grid_decorations(&mut grid, &prefix, plan, root_height)?;
            Some(grid)
        } else {
            None
        };
        let free_count = self.placements.free_count();
        let mut free_nodes = Vec::new();
        let extra = usize::from(grid.is_none() && plan.shared_guide.is_some());
        crate::data::source::reserve_source(
            &mut free_nodes,
            free_count
                .checked_add(extra)
                .ok_or_else(|| Error::Render("Canvas free report count overflowed".into()))?,
        )?;
        for order in 0..free_count {
            let index = grid_count + order;
            let owner = scope.owner_path(index);
            if self.placements.free_owners()[order].placement().is_some() {
                if let Ok(position) = captured_free_nodes
                    .binary_search_by_key(&(scope.level_id(), order), |node| {
                        (node.level_id, node.order)
                    })
                {
                    let captured = &captured_free_nodes[position];
                    let mut node = LayoutNode::new(
                        captured.owner.clone(),
                        captured.role,
                        captured.frame,
                        Some(RectRef::panel(captured.owner.clone())),
                    );
                    node.measured = Some((captured.frame.width(), captured.frame.height()));
                    if captured.role == LayoutRole::Panel {
                        if let Some(guide) = &captured.guide {
                            node.children.push(guide.clone());
                        }
                        free_nodes.push(node);
                        continue;
                    }
                    let mut object = LayoutNode::new(
                        captured.owner.clone(),
                        LayoutRole::ObjectFrame,
                        captured.frame,
                        Some(RectRef::decoration(
                            &captured.owner,
                            LayoutRole::ObjectFrame,
                            0,
                        )),
                    );
                    object.measured = Some((captured.frame.width(), captured.frame.height()));
                    node.children.push(object);
                    free_nodes.push(node);
                }
                continue;
            }
            let Some(panel_rect) = plan.grid.free_owners().get(order).copied().flatten() else {
                continue;
            };
            let Some(minimum) = plan.grid.free_owner_minima().get(order).copied().flatten() else {
                return Err(Error::Render(
                    "accepted Canvas free panel is missing its measured minimum".into(),
                ));
            };
            let allocated = Rect::from_panel(panel_rect, root_height)?;
            let mut node = self.report_filled_owner(
                scope,
                index,
                owner,
                allocated,
                root_height,
                measured,
                plan,
                &mut plots,
                &mut rulers,
                &mut text_panels,
                &mut guide_panels,
                &mut element_panels,
                &mut fixed_panels,
            )?;
            node.measured = Some(minimum);
            free_nodes.push(node);
        }
        if grid.is_none() {
            if let Some(guide) = &plan.shared_guide {
                free_nodes.push(guide.report_node(&prefix, root_height, true)?);
            }
        }
        if plots.next().is_some()
            || rulers.next().is_some()
            || text_panels.next().is_some()
            || guide_panels.next().is_some()
            || element_panels.next().is_some()
            || fixed_panels.next().is_some()
        {
            return Err(Error::Render(
                "accepted Canvas has unmatched report owners".into(),
            ));
        }
        levels.push(FrozenCanvasLevelInfo {
            prefix,
            cells: cells.clone(),
            named_free: self.named_free_panels()?,
        });
        Ok(LocalCanvasReport {
            grid,
            free_nodes,
            cells,
            levels,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "consumes the ordered per-kind plan iterators for one filled Canvas owner"
    )]
    fn report_filled_owner<'a>(
        &self,
        scope: CanvasScope<'_, '_>,
        index: usize,
        owner: PanelPath,
        allocated: Rect,
        root_height: f64,
        measured: &crate::orchestrator::plan::MeasuredOwnedPlan,
        plan: &OwnedCanvasPlan,
        plots: &mut std::slice::Iter<'a, OwnedCanvasPlot>,
        rulers: &mut std::slice::Iter<'a, super::axis::AxisPanel>,
        text_panels: &mut std::slice::Iter<'a, super::TextPanelPlan>,
        guide_panels: &mut std::iter::Peekable<
            std::slice::Iter<'a, super::guide_panel::GuidePanelPlan>,
        >,
        element_panels: &mut std::slice::Iter<'a, super::element_panel::ElementPanelPlan>,
        fixed_panels: &mut std::slice::Iter<'a, (usize, crate::composition::PlacedContent)>,
    ) -> Result<LayoutNode> {
        let panel = || panel_node(&owner, allocated);
        if self.placements.canvas(index).is_some() {
            return Ok(panel());
        }
        if let Ok(i) = plan
            .tables
            .binary_search_by_key(&index, |(anchor, _)| *anchor)
        {
            let mut node = panel();
            let title = &plan.tables[i].1.frame.root_text;
            node.children
                .extend(title.report_nodes(&owner, root_height)?);
            return Ok(node);
        }
        if let Some(facet) = plan.facet_plan(index) {
            return facet.report_node(&owner, allocated, root_height, scope.root, measured);
        }
        if let Some(source) = self.placements.plot(index) {
            let plot = plots
                .next()
                .filter(|panel| panel.anchor.0 == index)
                .ok_or_else(|| Error::Render("accepted Canvas Plot has no report owner".into()))?;
            report_plot(plot, source, allocated, root_height, scope.root, measured)
        } else if self.placements.axis(index).is_some() {
            let axis = rulers
                .next()
                .filter(|a| a.anchor == index)
                .ok_or_else(|| Error::Render("accepted Canvas axis has no report owner".into()))?;
            LayoutNode::axis_panel(&owner, allocated, root_height, axis.plan.as_ref())
        } else if let Some(payload @ (Payload::Legend(_) | Payload::Symbol(_))) =
            self.placements.payload(index)
        {
            let mut node = panel();
            if let Some(panel) = guide_panels.next_if(|panel| panel.anchor == index) {
                node.children.push(panel.report_node(&owner, root_height)?);
            } else {
                let dormant = matches!(
                    scope.canvas_topology().slots[index].as_ref(),
                    Some(CanvasAnchor::DormantLegend)
                ) && matches!(
                    payload,
                    Payload::Legend(legend)
                        if !matches!(legend.source(), crate::guides::LegendSource::Groups(_))
                );
                if !dormant {
                    return Err(Error::Render(
                        "accepted Canvas guide has no report owner".into(),
                    ));
                }
            }
            Ok(node)
        } else if self.placements.element(index).is_some() {
            element_panels
                .next()
                .filter(|panel| panel.anchor == index)
                .ok_or_else(|| {
                    Error::Render("accepted Canvas element has no report owner".into())
                })?;
            Ok(panel())
        } else if let Some(fixed) = self.placements.fixed(index) {
            let (_, panel) = fixed_panels
                .next()
                .filter(|(anchor, _)| *anchor == index)
                .ok_or_else(|| Error::Render("accepted Canvas image has no report owner".into()))?;
            let role = if fixed.is_frozen() {
                LayoutRole::FrozenPanel
            } else {
                LayoutRole::ImagePanel
            };
            let mut node = LayoutNode::new(
                owner.clone(),
                role,
                allocated,
                Some(RectRef::panel(owner.clone())),
            );
            node.children.push(LayoutNode::new(
                owner.clone(),
                LayoutRole::ObjectFrame,
                panel.frame,
                Some(RectRef::decoration(&owner, LayoutRole::ObjectFrame, 0)),
            ));
            Ok(node)
        } else {
            text_panels
                .next()
                .filter(|panel| panel.anchor == index)
                .ok_or_else(|| Error::Render("accepted Canvas prose has no report owner".into()))?;
            Ok(LayoutNode::new(
                owner.clone(),
                LayoutRole::TextPanel,
                allocated,
                Some(RectRef::panel(owner)),
            ))
        }
    }
}

fn panel_node(owner: &PanelPath, allocated: Rect) -> LayoutNode {
    LayoutNode::new(
        owner.clone(),
        LayoutRole::Panel,
        allocated,
        Some(RectRef::panel(owner.clone())),
    )
}

struct LocalCanvasReport {
    grid: Option<LayoutNode>,
    free_nodes: Vec<LayoutNode>,
    cells: Vec<GridCellReport>,
    levels: Vec<FrozenCanvasLevelInfo>,
}

fn find_report_node_mut<'a>(
    node: &'a mut LayoutNode,
    owner: &PanelPath,
) -> Option<&'a mut LayoutNode> {
    if node.owner == *owner {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(found) = find_report_node_mut(child, owner) {
            return Some(found);
        }
    }
    None
}

fn report_plot(
    plot: &OwnedCanvasPlot,
    source: &crate::builder::PlotDescription,
    allocated: Rect,
    height: f64,
    root: &crate::orchestrator::root::Root<'_>,
    measured: &crate::orchestrator::plan::MeasuredOwnedPlan,
) -> Result<LayoutNode> {
    let mut node =
        LayoutNode::from_plot(&plot.plot, &plot.borrowed_rails, source, allocated, height)?;
    let owner = &plot.plot.panel_path;
    if let Some(strip) = &plot.strip {
        node.children.push(LayoutNode::text_decoration(
            owner,
            LayoutRole::FacetStrip,
            0,
            strip.bounds,
            strip.text.placement,
            &strip.text.plan,
            height,
        )?);
    }
    if let Some((_, legend)) = &plot.legend {
        node.children
            .push(legend.report_node(owner, height, false)?);
    }
    node.children
        .extend(plot.prose.report_nodes(owner, height)?);
    crate::layout::append_inset_report_children(
        root,
        measured,
        &plot.plot.plot_id,
        &mut node,
        height,
    )?;
    Ok(node)
}

fn append_grid_decorations(
    grid: &mut LayoutNode,
    owner: &PanelPath,
    plan: &OwnedCanvasPlan,
    height: f64,
) -> Result<()> {
    let count = plan
        .grid
        .headers
        .len()
        .checked_add(plan.grid.row_titles.len())
        .and_then(|count| count.checked_add(usize::from(plan.shared_guide.is_some())))
        .ok_or_else(|| Error::Render("Canvas decoration report count overflowed".into()))?;
    crate::data::source::reserve_source(&mut grid.children, count)?;
    for header in plan.grid.headers.iter().chain(&plan.grid.row_titles) {
        grid.children.push(LayoutNode::text_decoration(
            owner,
            header.role,
            header.declaration,
            header.bounds,
            header.text.placement,
            &header.text.plan,
            height,
        )?);
    }
    if let Some(guide) = &plan.shared_guide {
        grid.children.push(guide.report_node(owner, height, true)?);
    }
    Ok(())
}
