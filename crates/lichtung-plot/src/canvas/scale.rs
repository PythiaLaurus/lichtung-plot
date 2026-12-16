//! Canvas tree scale-group path resolution and transitive reconciliation.

use super::{collect_canvas_nodes, Canvas, CanvasNodeMeta};
use crate::layout::PanelPath;
use crate::scales::resolve::{
    reconcile_resolved_groups, resolve_plot_scale, resolve_plot_scale_in_panel, ReconciledScales,
    ResolvedPlotScale,
};
use crate::scales::{ScaleGroup, ScaleRef};
use crate::Error;

pub(super) struct CanvasTreeScalePlan {
    reconciled: ReconciledScales,
    node_bases: Vec<usize>,
}

impl CanvasTreeScalePlan {
    fn prepare(nodes: &[CanvasNodeMeta<'_>]) -> Result<Self, Error> {
        let node_bases = canvas_node_bases(nodes)?;
        let reconciled = reconcile_tree_scale_groups(nodes, &node_bases, None)?;
        Ok(Self {
            reconciled,
            node_bases,
        })
    }

    fn occurrence_id(&self, level: usize, local_index: usize) -> Result<usize, Error> {
        let base = *self
            .node_bases
            .get(level)
            .ok_or_else(|| Error::Render("nested Canvas scale level is missing".into()))?;
        base.checked_add(local_index)
            .ok_or_else(|| Error::Render("Canvas scale occurrence id overflowed".into()))
    }
}

pub(super) enum CanvasScalePlan {
    Local(Vec<ReconciledScales>),
    Tree(CanvasTreeScalePlan),
}

impl CanvasScalePlan {
    pub(super) fn prepare(nodes: &[CanvasNodeMeta<'_>]) -> Result<Self, Error> {
        if scale_groups_need_tree(nodes, None) {
            return Ok(Self::Tree(CanvasTreeScalePlan::prepare(nodes)?));
        }
        let mut plans = Vec::new();
        crate::layout::fit::reserve(&mut plans, nodes.len(), "Canvas local scale plans")?;
        for node in nodes {
            crate::operation::check()?;
            plans.push(reconcile_local_scale_groups(
                node.canvas,
                &node.canvas.scale_groups,
            )?);
        }
        Ok(Self::Local(plans))
    }

    pub(super) fn node_scales(
        &self,
        level: usize,
        local_index: usize,
    ) -> Result<(&ReconciledScales, usize), Error> {
        match self {
            Self::Local(plans) => {
                let reconciled = plans
                    .get(level)
                    .ok_or_else(|| Error::Render("Canvas scale level is missing".into()))?;
                Ok((reconciled, local_index))
            }
            Self::Tree(tree) => Ok((&tree.reconciled, tree.occurrence_id(level, local_index)?)),
        }
    }
}

struct ResolvedCanvasScaleRef {
    node: usize,
    index: usize,
    occurrence: usize,
    resolved: ResolvedPlotScale,
}

fn canvas_node_bases(nodes: &[CanvasNodeMeta<'_>]) -> Result<Vec<usize>, Error> {
    let mut bases = Vec::new();
    crate::layout::fit::reserve(&mut bases, nodes.len(), "Canvas scale node bases")?;
    let mut next = 0usize;
    for node in nodes {
        crate::operation::check()?;
        bases.push(next);
        next = next
            .checked_add(node.canvas.placements.len())
            .ok_or_else(|| Error::Data("Canvas scale occurrence count overflowed".into()))?;
    }
    Ok(bases)
}

fn groups_cross_nested_canvas(canvas: &Canvas, groups: &[ScaleGroup]) -> bool {
    for group in groups {
        for member in &group.members {
            let steps = member.panel().steps();
            if steps.len() < 2 {
                continue;
            }
            if let Ok(index) = canvas.placements.resolve_step(&steps[0]) {
                if canvas.placements.canvas(index).is_some() {
                    return true;
                }
            }
        }
    }
    false
}

fn path_crosses_nested_canvas(canvas: &Canvas, panel: &PanelPath) -> bool {
    let steps = panel.steps();
    if steps.len() < 2 {
        return false;
    }
    canvas
        .placements
        .resolve_step(&steps[0])
        .ok()
        .is_some_and(|index| canvas.placements.canvas(index).is_some())
}

pub(super) fn scale_groups_need_tree(
    nodes: &[CanvasNodeMeta<'_>],
    root_groups: Option<&[ScaleGroup]>,
) -> bool {
    if nodes.len() < 2 {
        return false;
    }
    nodes.iter().enumerate().any(|(index, node)| {
        let groups = if index == 0 {
            root_groups.unwrap_or(&node.canvas.scale_groups)
        } else {
            &node.canvas.scale_groups
        };
        groups_cross_nested_canvas(node.canvas, groups)
    })
}

fn resolve_local_canvas_scale_ref(
    canvas: &Canvas,
    sref: &ScaleRef,
) -> Result<(usize, ResolvedPlotScale), Error> {
    let steps = sref.panel().steps();
    let Some((first, rest)) = steps.split_first() else {
        return Err(Error::Data(
            "Canvas ScaleRef requires a non-empty panel path".into(),
        ));
    };
    let index = canvas.placements.resolve_step(first)?;
    if canvas.placements.vacant(index) {
        return Err(Error::Data(
            format!("Canvas ScaleRef addresses vacant panel {:?}", sref.panel()).into(),
        ));
    }
    let plot = canvas.placements.plot(index).ok_or_else(|| {
        Error::Data(
            format!(
                "Canvas ScaleRef addresses non-plot or unconfigured panel {:?}",
                sref.panel()
            )
            .into(),
        )
    })?;
    plot.check_panel(rest)?;
    let local_panel = PanelPath::from_steps(rest);
    let resolved = resolve_plot_scale_in_panel(plot, &local_panel, sref)?;
    Ok((index, resolved))
}

fn resolve_tree_canvas_scale_ref(
    nodes: &[CanvasNodeMeta<'_>],
    bases: &[usize],
    start: usize,
    sref: &ScaleRef,
) -> Result<ResolvedCanvasScaleRef, Error> {
    let steps = sref.panel().steps();
    if steps.is_empty() {
        return Err(Error::Data(
            "Canvas ScaleRef requires a non-empty panel path".into(),
        ));
    }
    let mut node = start;
    let mut step_index = 0usize;
    loop {
        crate::operation::check()?;
        let canvas = nodes.get(node).ok_or_else(|| {
            Error::Render("nested Canvas scale path references a missing level".into())
        })?;
        let step = &steps[step_index];
        let index = canvas.canvas.placements.resolve_step(step)?;
        if canvas.canvas.placements.vacant(index) {
            return Err(Error::Data(
                format!("Canvas ScaleRef addresses vacant panel {:?}", sref.panel()).into(),
            ));
        }
        if let Some(plot) = canvas.canvas.placements.plot(index) {
            let rest = &steps[step_index + 1..];
            plot.check_panel(rest)?;
            let local_panel = PanelPath::from_steps(rest);
            let resolved = resolve_plot_scale_in_panel(plot, &local_panel, sref)?;
            let occurrence = bases
                .get(node)
                .and_then(|base| base.checked_add(index))
                .ok_or_else(|| Error::Render("Canvas scale occurrence id overflowed".into()))?;
            return Ok(ResolvedCanvasScaleRef {
                node,
                index,
                occurrence,
                resolved,
            });
        }
        if canvas.canvas.placements.canvas(index).is_some() {
            if step_index + 1 == steps.len() {
                break;
            }
            node = canvas
                .children
                .get(index)
                .copied()
                .flatten()
                .ok_or_else(|| {
                    Error::Render("nested Canvas scale path is missing its child level".into())
                })?;
            step_index += 1;
            continue;
        }
        break;
    }
    Err(Error::Data(
        format!(
            "Canvas ScaleRef addresses non-plot or unconfigured panel {:?}",
            sref.panel()
        )
        .into(),
    ))
}

fn push_resolved_groups(
    combined: &mut Vec<crate::scales::resolve::ResolvedScaleGroup>,
    groups: &[ScaleGroup],
    mut resolve: impl FnMut(&ScaleRef) -> Result<(usize, ResolvedPlotScale), Error>,
) -> Result<(), Error> {
    for group in groups {
        if group.members.len() < 2 {
            return Err(Error::Data(
                "scale_group requires at least two ScaleRef members".into(),
            ));
        }
        let mut members = Vec::with_capacity(group.members.len());
        for member in &group.members {
            let resolved = resolve(member)?;
            members.push((member.clone(), resolved));
        }
        combined.push((group.share, members));
    }
    Ok(())
}

pub(super) fn reconcile_local_scale_groups(
    canvas: &Canvas,
    canvas_groups: &[ScaleGroup],
) -> Result<ReconciledScales, Error> {
    let mut combined = Vec::new();
    for (index, plot) in canvas.placements.plots().enumerate() {
        let Some(plot) = plot else {
            continue;
        };
        for group in plot.scale_groups_spec() {
            if group.members.len() < 2 {
                return Err(Error::Data(
                    "scale_group requires at least two ScaleRef members".into(),
                ));
            }
            let mut members = Vec::with_capacity(group.members.len());
            for member in &group.members {
                let resolved = resolve_plot_scale(plot, member, true)?;
                members.push((member.clone(), (index, resolved)));
            }
            combined.push((group.share, members));
        }
    }
    push_resolved_groups(&mut combined, canvas_groups, |member| {
        resolve_local_canvas_scale_ref(canvas, member)
    })?;
    if combined.is_empty() {
        Ok(ReconciledScales::default())
    } else {
        reconcile_resolved_groups(combined)
    }
}

fn reconcile_tree_scale_groups(
    nodes: &[CanvasNodeMeta<'_>],
    bases: &[usize],
    root_groups: Option<&[ScaleGroup]>,
) -> Result<ReconciledScales, Error> {
    let mut combined = Vec::new();
    let mut stack = Vec::new();
    crate::layout::fit::reserve(&mut stack, nodes.len(), "Canvas scale traversal stack")?;
    stack.push((0usize, 0usize, false));
    while let Some(&mut (node, ref mut cursor, ref mut leaving)) = stack.last_mut() {
        crate::operation::check()?;
        let canvas = nodes[node].canvas;
        let placement_count = canvas.placements.len();
        if *leaving {
            stack.pop();
            let groups = if node == 0 {
                root_groups.unwrap_or(&canvas.scale_groups)
            } else {
                &canvas.scale_groups
            };
            push_resolved_groups(&mut combined, groups, |member| {
                let resolved = resolve_tree_canvas_scale_ref(nodes, bases, node, member)?;
                Ok((resolved.occurrence, resolved.resolved))
            })?;
            continue;
        }
        if *cursor >= placement_count {
            *leaving = true;
            continue;
        }
        let index = *cursor;
        *cursor += 1;
        if let Some(plot) = canvas.placements.plot(index) {
            let occurrence = bases
                .get(node)
                .and_then(|base| base.checked_add(index))
                .ok_or_else(|| Error::Render("Canvas scale occurrence id overflowed".into()))?;
            for group in plot.scale_groups_spec() {
                if group.members.len() < 2 {
                    return Err(Error::Data(
                        "scale_group requires at least two ScaleRef members".into(),
                    ));
                }
                let mut members = Vec::with_capacity(group.members.len());
                for member in &group.members {
                    let resolved = resolve_plot_scale(plot, member, true)?;
                    members.push((member.clone(), (occurrence, resolved)));
                }
                combined.push((group.share, members));
            }
        } else if let Some(child) = nodes[node].children.get(index).copied().flatten() {
            stack.push((child, 0usize, false));
        }
    }
    if combined.is_empty() {
        Ok(ReconciledScales::default())
    } else {
        reconcile_resolved_groups(combined)
    }
}

pub(super) fn validate_staged_scale_groups(
    canvas: &Canvas,
    groups: &[ScaleGroup],
) -> Result<(), Error> {
    if groups_cross_nested_canvas(canvas, groups) {
        let nodes = collect_canvas_nodes(canvas)?;
        let bases = canvas_node_bases(&nodes)?;
        let _ = reconcile_tree_scale_groups(&nodes, &bases, Some(groups))?;
    } else {
        let _ = reconcile_local_scale_groups(canvas, groups)?;
    }
    Ok(())
}

pub(super) fn validate_canvas_scale_groups(canvas: &Canvas) -> Result<(), Error> {
    validate_staged_scale_groups(canvas, &canvas.scale_groups)
}

fn fallback_scale_domain(
    plot: &crate::builder::PlotDescription,
    reference: &ScaleRef,
    resolved: &ResolvedPlotScale,
) -> Option<(f64, f64)> {
    let local_panel = resolved.scoped_key.0.clone();
    let mut local_ref = ScaleRef::at(local_panel, reference.slot(), reference.channel());
    if let Some(component) = reference.component_index() {
        local_ref = local_ref.component(component);
    }
    plot.effective_scale_domain(&local_ref)
        .or_else(|| resolved.descriptor.scalar_domain().map(|(d, _)| d))
}

fn reconciled_domain(
    reconciled: &ReconciledScales,
    occurrence: usize,
    resolved: &ResolvedPlotScale,
) -> Option<(f64, f64)> {
    let root_key = (
        PanelPath::root(),
        resolved.key.0,
        resolved.key.1,
        resolved.key.2,
    );
    reconciled
        .numeric_domain(occurrence, &resolved.scoped_key)
        .or_else(|| reconciled.numeric_domain(occurrence, &root_key))
}

pub(super) fn get_canvas_scale(canvas: &Canvas, reference: &ScaleRef) -> Option<(f64, f64)> {
    if !path_crosses_nested_canvas(canvas, reference.panel())
        && !groups_cross_nested_canvas(canvas, &canvas.scale_groups)
    {
        let (index, resolved) = resolve_local_canvas_scale_ref(canvas, reference).ok()?;
        if let Ok(reconciled) = reconcile_local_scale_groups(canvas, &canvas.scale_groups) {
            if let Some(domain) = reconciled_domain(&reconciled, index, &resolved) {
                return Some(domain);
            }
        }
        return fallback_scale_domain(canvas.placements.plot(index)?, reference, &resolved);
    }
    let nodes = collect_canvas_nodes(canvas).ok()?;
    let bases = canvas_node_bases(&nodes).ok()?;
    let target = resolve_tree_canvas_scale_ref(&nodes, &bases, 0, reference).ok()?;
    if let Ok(reconciled) = reconcile_tree_scale_groups(&nodes, &bases, None) {
        if let Some(domain) = reconciled_domain(&reconciled, target.occurrence, &target.resolved) {
            return Some(domain);
        }
    }
    let plot = nodes[target.node].canvas.placements.plot(target.index)?;
    fallback_scale_domain(plot, reference, &target.resolved)
}

pub(super) fn validate_after_edit(canvas: &Canvas) -> Result<(), Error> {
    validate_canvas_scale_groups(canvas)
}
