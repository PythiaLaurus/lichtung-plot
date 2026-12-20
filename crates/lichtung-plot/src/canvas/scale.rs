//! Canvas tree scale-group path resolution and transitive reconciliation.

mod measurements;
use super::{Canvas, CanvasNodeMeta};
use crate::layout::{fit, PanelPath};
use crate::scales::resolve::{
    resolve_plot_scale, resolve_plot_scale_in_panel, ReconciledScales, ResolvedPlotScale,
};
use crate::scales::{CategoricalColorScale, ScaleGroup, ScaleRef};
use crate::Error;

trait ScaleTopology {
    fn len(&self) -> usize;
    fn canvas(&self, node: usize) -> &Canvas;
    fn child(&self, node: usize, placement: usize) -> Option<usize>;
}

pub(super) struct RenderScaleTopology<'a, 'src> {
    nodes: &'a [CanvasNodeMeta<'src>],
}

impl<'a, 'src> RenderScaleTopology<'a, 'src> {
    pub(super) const fn new(nodes: &'a [CanvasNodeMeta<'src>]) -> Self {
        Self { nodes }
    }
}

impl ScaleTopology for RenderScaleTopology<'_, '_> {
    fn len(&self) -> usize {
        self.nodes.len()
    }

    fn canvas(&self, node: usize) -> &Canvas {
        self.nodes[node].canvas
    }

    fn child(&self, node: usize, placement: usize) -> Option<usize> {
        self.nodes[node].children.get(placement).copied().flatten()
    }
}

struct LightNode<'a> {
    canvas: &'a Canvas,
    links_start: usize,
    links_end: usize,
}

struct LightScaleTopology<'a> {
    nodes: Vec<LightNode<'a>>,
    links: Vec<(usize, usize)>,
}

impl<'a> LightScaleTopology<'a> {
    fn collect(root: &'a Canvas) -> Result<Self, Error> {
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        fit::reserve_growth(&mut nodes, 1, "Canvas scale topology nodes")?;
        nodes.push(LightNode {
            canvas: root,
            links_start: 0,
            links_end: 0,
        });
        let mut cursor = 0usize;
        while cursor < nodes.len() {
            crate::operation::check()?;
            let canvas = nodes[cursor].canvas;
            let start = links.len();
            for placement in 0..canvas.placements.len() {
                crate::operation::check()?;
                let Some(child) = canvas.placements.canvas(placement) else {
                    continue;
                };
                let id = nodes.len();
                fit::reserve_growth(&mut nodes, 1, "Canvas scale topology nodes")?;
                nodes.push(LightNode {
                    canvas: child,
                    links_start: 0,
                    links_end: 0,
                });
                fit::reserve_growth(&mut links, 1, "Canvas scale topology links")?;
                links.push((placement, id));
            }
            nodes[cursor].links_start = start;
            nodes[cursor].links_end = links.len();
            cursor += 1;
        }
        Ok(Self { nodes, links })
    }
}

impl ScaleTopology for LightScaleTopology<'_> {
    fn len(&self) -> usize {
        self.nodes.len()
    }

    fn canvas(&self, node: usize) -> &Canvas {
        self.nodes[node].canvas
    }

    fn child(&self, node: usize, placement: usize) -> Option<usize> {
        let node = &self.nodes[node];
        let links = &self.links[node.links_start..node.links_end];
        links
            .binary_search_by_key(&placement, |&(index, _)| index)
            .ok()
            .map(|position| links[position].1)
    }
}

pub(super) struct CanvasTreeScalePlan {
    reconciled: ReconciledScales,
    node_bases: Vec<usize>,
}

impl CanvasTreeScalePlan {
    fn prepare<T: ScaleTopology>(topology: &T) -> Result<Self, Error> {
        let node_bases = node_bases(topology)?;
        let reconciled = reconcile_tree_scale_groups(topology, &node_bases, None)?;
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
        let topology = RenderScaleTopology::new(nodes);
        if scale_groups_need_tree(&topology, None)? {
            return Ok(Self::Tree(CanvasTreeScalePlan::prepare(&topology)?));
        }
        let mut plans = Vec::new();
        fit::reserve(&mut plans, topology.len(), "Canvas local scale plans")?;
        for node in 0..topology.len() {
            crate::operation::check()?;
            let canvas = topology.canvas(node);
            plans.push(reconcile_local_scale_groups(canvas, &canvas.scale_groups)?);
        }
        Ok(Self::Local(plans))
    }

    pub(super) fn resolve_categorical_defaults(
        &mut self,
        appearances: &[Vec<Option<crate::theme::ResolvedTheme>>],
    ) -> Result<(), Error> {
        let default_scale = |theme: &crate::theme::ResolvedTheme| {
            CategoricalColorScale::from_palette(theme.color_scales().get_qualitative().clone())
        };
        match self {
            Self::Local(plans) => {
                for (node, reconciled) in plans.iter_mut().enumerate() {
                    let level = appearances.get(node);
                    reconciled.resolve_categorical_defaults(|representative| {
                        let theme = level?.get(representative)?.as_ref()?;
                        Some(default_scale(theme))
                    })?;
                }
            }
            Self::Tree(tree) => {
                let bases = &tree.node_bases;
                tree.reconciled
                    .resolve_categorical_defaults(|representative| {
                        let node = bases
                            .partition_point(|&base| base <= representative)
                            .checked_sub(1)?;
                        let base = *bases.get(node)?;
                        let local = representative.checked_sub(base)?;
                        let theme = appearances.get(node)?.get(local)?.as_ref()?;
                        Some(default_scale(theme))
                    })?;
            }
        }
        Ok(())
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

fn node_bases<T: ScaleTopology>(topology: &T) -> Result<Vec<usize>, Error> {
    let mut bases = Vec::new();
    fit::reserve(&mut bases, topology.len(), "Canvas scale node bases")?;
    let mut next = 0usize;
    for node in 0..topology.len() {
        crate::operation::check()?;
        bases.push(next);
        next = next
            .checked_add(topology.canvas(node).placements.len())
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

fn scale_groups_need_tree<T: ScaleTopology>(
    topology: &T,
    root_groups: Option<&[ScaleGroup]>,
) -> Result<bool, Error> {
    if topology.len() < 2 {
        return Ok(false);
    }
    for node in 0..topology.len() {
        crate::operation::check()?;
        let canvas = topology.canvas(node);
        let groups = if node == 0 {
            root_groups.unwrap_or(&canvas.scale_groups)
        } else {
            &canvas.scale_groups
        };
        if groups_cross_nested_canvas(canvas, groups) {
            return Ok(true);
        }
    }
    Ok(false)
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

struct CanvasPathHit<'a> {
    plot: &'a crate::builder::PlotDescription,
    owner_canvas: &'a Canvas,
    owner_index: usize,
    resolved: ResolvedPlotScale,
    has_cross_groups: bool,
}

fn drill_canvas_scale_ref<'a>(
    canvas: &'a Canvas,
    sref: &ScaleRef,
) -> Result<CanvasPathHit<'a>, Error> {
    let steps = sref.panel().steps();
    if steps.is_empty() {
        return Err(Error::Data(
            "Canvas ScaleRef requires a non-empty panel path".into(),
        ));
    }
    let mut current = canvas;
    let mut has_cross_groups = groups_cross_nested_canvas(current, &current.scale_groups);
    let mut step_index = 0usize;
    loop {
        crate::operation::check()?;
        let step = &steps[step_index];
        let index = current.placements.resolve_step(step)?;
        if current.placements.vacant(index) {
            return Err(Error::Data(
                format!("Canvas ScaleRef addresses vacant panel {:?}", sref.panel()).into(),
            ));
        }
        if let Some(plot) = current.placements.plot(index) {
            let rest = &steps[step_index + 1..];
            plot.check_panel(rest)?;
            let local_panel = PanelPath::from_steps(rest);
            let resolved = resolve_plot_scale_in_panel(plot, &local_panel, sref)?;
            return Ok(CanvasPathHit {
                plot,
                owner_canvas: current,
                owner_index: index,
                resolved,
                has_cross_groups,
            });
        }
        let Some(child) = current.placements.canvas(index) else {
            break;
        };
        if step_index + 1 == steps.len() {
            break;
        }
        current = child;
        has_cross_groups |= groups_cross_nested_canvas(current, &current.scale_groups);
        step_index += 1;
    }
    Err(Error::Data(
        format!(
            "Canvas ScaleRef addresses non-plot or unconfigured panel {:?}",
            sref.panel()
        )
        .into(),
    ))
}

/// Descend from the declaring mount and retain the actual child
/// level and placement rather than the identity of its captured source.
fn tree_endpoint<'p, T: ScaleTopology>(
    topology: &T,
    start: usize,
    path: &'p PanelPath,
) -> Result<(usize, usize, &'p [crate::layout::PanelStep]), Error> {
    let steps = path.steps();
    if steps.is_empty() {
        return Err(Error::Data(
            "Canvas panel path requires a non-empty panel path".into(),
        ));
    }
    let mut node = start;
    let mut step_index = 0usize;
    loop {
        crate::operation::check()?;
        let canvas = topology.canvas(node);
        let step = &steps[step_index];
        let index = canvas.placements.resolve_step(step)?;
        if canvas.placements.vacant(index) && step_index + 1 != steps.len() {
            return Err(Error::Data(
                format!("Canvas panel path addresses vacant panel {path:?}").into(),
            ));
        }
        if canvas.placements.plot(index).is_some() || canvas.placements.vacant(index) {
            let rest = &steps[step_index + 1..];
            return Ok((node, index, rest));
        }
        if canvas.placements.canvas(index).is_some() {
            if step_index + 1 == steps.len() {
                break;
            }
            node = topology.child(node, index).ok_or_else(|| {
                Error::Render("nested Canvas panel path is missing its child level".into())
            })?;
            step_index += 1;
            continue;
        }
        break;
    }
    Err(Error::Data(
        format!("Canvas panel path addresses non-plot or unconfigured panel {path:?}").into(),
    ))
}

pub(super) fn resolve_range_path<'p>(
    nodes: &[CanvasNodeMeta<'_>],
    start: usize,
    path: &'p PanelPath,
) -> Result<(usize, usize, &'p [crate::layout::PanelStep]), Error> {
    tree_endpoint(&RenderScaleTopology::new(nodes), start, path)
}

fn resolve_tree_canvas_scale_ref<T: ScaleTopology>(
    topology: &T,
    bases: &[usize],
    start: usize,
    sref: &ScaleRef,
) -> Result<ResolvedCanvasScaleRef, Error> {
    let (node, index, rest) = tree_endpoint(topology, start, sref.panel())?;
    let plot = topology
        .canvas(node)
        .placements
        .plot(index)
        .ok_or_else(|| {
            Error::Data(
                format!(
                    "Canvas panel path addresses vacant panel {:?}",
                    sref.panel()
                )
                .into(),
            )
        })?;
    plot.check_panel(rest)?;
    let local_panel = PanelPath::from_steps(rest);
    let resolved = resolve_plot_scale_in_panel(plot, &local_panel, sref)?;
    let occurrence = bases
        .get(node)
        .and_then(|base| base.checked_add(index))
        .ok_or_else(|| Error::Render("Canvas scale occurrence id overflowed".into()))?;
    Ok(ResolvedCanvasScaleRef {
        node,
        index,
        occurrence,
        resolved,
    })
}

fn push_resolved_groups<F>(
    combined: &mut Vec<crate::scales::resolve::ResolvedScaleGroup>,
    groups: &[ScaleGroup],
    mut resolve: F,
) -> Result<(), Error>
where
    F: FnMut(&ScaleRef) -> Result<(usize, ResolvedPlotScale), Error>,
{
    for group in groups {
        crate::operation::check()?;
        if group.members.len() < 2 {
            return Err(Error::Data(
                "scale_group requires at least two ScaleRef members".into(),
            ));
        }
        let mut members = Vec::new();
        fit::reserve_growth(&mut members, group.members.len(), "scale_group members")?;
        for member in &group.members {
            crate::operation::check()?;
            let resolved = resolve(member)?;
            members.push((member.clone(), resolved));
        }
        fit::reserve_growth(combined, 1, "scale_group collection")?;
        combined.push((group.share, members));
    }
    Ok(())
}

pub(crate) fn push_plot_groups(
    combined: &mut Vec<crate::scales::resolve::ResolvedScaleGroup>,
    plot: &crate::builder::PlotDescription,
    occurrence: usize,
) -> Result<(), Error> {
    push_resolved_groups(combined, plot.scale_groups_spec(), |member| {
        let resolved = resolve_plot_scale(plot, member)?;
        Ok((occurrence, resolved))
    })
}

pub(super) fn reconcile_local_scale_groups(
    canvas: &Canvas,
    canvas_groups: &[ScaleGroup],
) -> Result<ReconciledScales, Error> {
    let mut combined = Vec::new();
    for (index, plot) in canvas.placements.plots().enumerate() {
        crate::operation::check()?;
        let Some(plot) = plot else {
            continue;
        };
        push_plot_groups(&mut combined, plot, index)?;
    }
    push_resolved_groups(&mut combined, canvas_groups, |member| {
        resolve_local_canvas_scale_ref(canvas, member)
    })?;
    if combined.is_empty() {
        Ok(ReconciledScales::default())
    } else {
        crate::scales::resolve::reconcile_resolved_groups(combined)
    }
}

/// Give each native plot a unique scale occurrence across all frames while
/// preserving every explicit edge through nested canvas levels.
pub(crate) fn frame_sources(
    canvas: &Canvas,
    base: usize,
    groups: &mut Vec<crate::scales::resolve::ResolvedScaleGroup>,
    mut visit: impl FnMut(
        usize,
        PanelPath,
        &crate::builder::PlotDescription,
        &crate::theme::ResolvedTheme,
    ) -> Result<(), Error>,
) -> Result<usize, Error> {
    let nodes = super::collect_canvas_nodes(canvas)?;
    let topology = RenderScaleTopology::new(&nodes);
    let mut bases = node_bases(&topology)?;
    for offset in &mut bases {
        *offset = offset
            .checked_add(base)
            .ok_or_else(|| Error::Data("frame occurrence count overflowed".into()))?;
    }
    collect_tree_scale_groups(&topology, &bases, None, groups)?;
    for (node, start) in nodes.iter().zip(&bases) {
        let placements = &node.canvas.placements;
        let (_, appearances) = super::resolve_appearances(
            node.effective_theme,
            placements,
            &node.canvas.guide_text_layouts,
        )?;
        for (slot, plot) in placements.plots().enumerate() {
            if let Some(plot) = plot {
                visit(
                    *start + slot,
                    placements.owner_path_prefixed(&node.prefix_path, slot),
                    plot,
                    appearances[slot].as_ref().expect("mounted plot appearance"),
                )?;
            }
        }
    }
    Ok(bases.last().expect("root") + nodes.last().expect("root").canvas.placements.len())
}

fn reconcile_tree_scale_groups<T: ScaleTopology>(
    topology: &T,
    bases: &[usize],
    root_groups: Option<&[ScaleGroup]>,
) -> Result<ReconciledScales, Error> {
    let mut combined = Vec::new();
    collect_tree_scale_groups(topology, bases, root_groups, &mut combined)?;
    crate::scales::resolve::reconcile_resolved_groups(combined)
}

fn collect_tree_scale_groups<T: ScaleTopology>(
    topology: &T,
    bases: &[usize],
    root_groups: Option<&[ScaleGroup]>,
    combined: &mut Vec<crate::scales::resolve::ResolvedScaleGroup>,
) -> Result<(), Error> {
    let mut stack = Vec::new();
    fit::reserve(&mut stack, topology.len(), "Canvas scale traversal stack")?;
    stack.push((0usize, 0usize, false));
    while let Some(&mut (node, ref mut cursor, ref mut leaving)) = stack.last_mut() {
        crate::operation::check()?;
        let canvas = topology.canvas(node);
        let placement_count = canvas.placements.len();
        if *leaving {
            stack.pop();
            let groups = if node == 0 {
                root_groups.unwrap_or(&canvas.scale_groups)
            } else {
                &canvas.scale_groups
            };
            push_resolved_groups(combined, groups, |member| {
                let resolved = resolve_tree_canvas_scale_ref(topology, bases, node, member)?;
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
            push_plot_groups(combined, plot, occurrence)?;
        } else if let Some(child) = topology.child(node, index) {
            if stack.len() == stack.capacity() {
                let additional = stack.capacity().max(1).min(topology.len());
                fit::reserve_growth(&mut stack, additional, "Canvas scale traversal stack")?;
            }
            stack.push((child, 0usize, false));
        }
    }
    Ok(())
}

pub(super) fn validate_edited_scale_groups<'a>(
    canvas: &Canvas,
    plot_paths: impl IntoIterator<Item = &'a Vec<usize>>,
) -> Result<(), Error> {
    let mut has_groups = false;
    for path in plot_paths {
        crate::operation::check()?;
        let Some((&plot_index, owner_path)) = path.split_last() else {
            return Err(Error::Render("edited Canvas plot path is empty".into()));
        };
        let mut current = canvas;
        if !current.scale_groups.is_empty() {
            has_groups = true;
        }
        for &index in owner_path {
            current = current
                .placements
                .canvas(index)
                .ok_or_else(|| Error::Render("edited Canvas scale owner path is missing".into()))?;
            if !current.scale_groups.is_empty() {
                has_groups = true;
            }
        }
        let plot = current
            .placements
            .declaration_host(plot_index)
            .ok_or_else(|| Error::Render("edited Plot placement is missing".into()))?;
        if !plot.scale_groups_spec().is_empty() {
            has_groups = true;
        }
    }
    if !has_groups {
        return Ok(());
    }
    let measured = canvas.measured_scales()?;
    let topology = LightScaleTopology::collect(measured.as_deref().unwrap_or(canvas))?;
    let bases = node_bases(&topology)?;
    let _ = reconcile_tree_scale_groups(&topology, &bases, None)?;
    Ok(())
}

pub(super) fn validate_staged_scale_groups(
    canvas: &Canvas,
    groups: &[ScaleGroup],
) -> Result<(), Error> {
    if groups.is_empty()
        && canvas
            .placements
            .plots()
            .flatten()
            .all(|plot| plot.scale_groups_spec().is_empty())
    {
        return Ok(());
    }
    let mut staged = canvas.clone();
    staged.scale_groups = groups.to_vec();
    let measured = staged.measured_scales()?;
    let canvas = measured.as_deref().unwrap_or(&staged);
    if groups_cross_nested_canvas(canvas, groups) {
        let topology = LightScaleTopology::collect(canvas)?;
        let bases = node_bases(&topology)?;
        let _ = reconcile_tree_scale_groups(&topology, &bases, Some(groups))?;
    } else {
        let _ = reconcile_local_scale_groups(canvas, groups)?;
    }
    Ok(())
}

fn fallback_scale_domain(
    plot: &crate::builder::PlotDescription,
    reference: &ScaleRef,
    resolved: &ResolvedPlotScale,
) -> Option<(f64, f64)> {
    let local_ref = reference.relocated(resolved.scoped_key.0.clone(), reference.slot());
    plot.effective_scale_domain(&local_ref)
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
    let hit = drill_canvas_scale_ref(canvas, reference).ok()?;
    if hit.has_cross_groups {
        let topology = LightScaleTopology::collect(canvas).ok()?;
        let bases = node_bases(&topology).ok()?;
        let target = resolve_tree_canvas_scale_ref(&topology, &bases, 0, reference).ok()?;
        let reconciled = reconcile_tree_scale_groups(&topology, &bases, None).ok()?;
        if let Some(domain) = reconciled_domain(&reconciled, target.occurrence, &target.resolved) {
            return Some(domain);
        }
        let plot = topology.canvas(target.node).placements.plot(target.index)?;
        return fallback_scale_domain(plot, reference, &target.resolved);
    }
    if !hit.owner_canvas.scale_groups.is_empty() {
        let reconciled =
            reconcile_local_scale_groups(hit.owner_canvas, &hit.owner_canvas.scale_groups).ok()?;
        if let Some(domain) = reconciled_domain(&reconciled, hit.owner_index, &hit.resolved) {
            return Some(domain);
        }
    }
    if hit.owner_canvas.scale_groups.is_empty() && hit.plot.scale_groups_spec().is_empty() {
        return hit.resolved.descriptor.scalar_domain().map(|(d, _)| d);
    }
    fallback_scale_domain(hit.plot, reference, &hit.resolved)
}
