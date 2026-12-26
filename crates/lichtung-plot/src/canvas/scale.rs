//! Canvas tree scale-group path resolution and transitive reconciliation.

mod measurements;
use super::{Canvas, CanvasNodeMeta};
use crate::layout::{fit, PanelPath};
use crate::scales::resolve::{
    reconcile_mounted_groups, resolve_mounted_continuous, resolve_plot_scale,
    resolve_plot_scale_in_panel, ReconciledScales, ResolvedPlotScale, ResolvedScaleGroup,
};
use crate::scales::{ScaleGroup, ScaleRef};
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
    Tree(Box<CanvasTreeScalePlan>),
}

impl CanvasScalePlan {
    pub(super) fn prepare(
        nodes: &[CanvasNodeMeta<'_>],
        appearances: &[Vec<Option<crate::theme::ResolvedTheme>>],
        trained: bool,
    ) -> Result<Self, Error> {
        let topology = RenderScaleTopology::new(nodes);
        if scale_groups_need_tree(&topology, None)? {
            let node_bases = node_bases(&topology)?;
            let mut groups = Vec::new();
            collect_tree_scale_groups(&topology, &node_bases, None, &mut groups)?;
            let reconciled = if trained {
                crate::scales::resolve::reconcile_resolved_groups(groups)?
            } else {
                let mut guides = Vec::new();
                for ((node, &base), themes) in nodes.iter().zip(&node_bases).zip(appearances) {
                    collect_shared_colorbars(node.canvas, base, themes, &mut guides)?;
                }
                resolve_tree_mappings(&mut groups, nodes, &node_bases, appearances)?;
                reconcile_mounted_groups(groups, guides)?
            };
            return Ok(Self::Tree(Box::new(CanvasTreeScalePlan {
                reconciled,
                node_bases,
            })));
        }
        let mut plans = Vec::new();
        fit::reserve(&mut plans, topology.len(), "Canvas local scale plans")?;
        for (node, themes) in nodes.iter().zip(appearances) {
            crate::operation::check()?;
            let canvas = node.canvas;
            let mut groups = local_scale_groups(canvas, &canvas.scale_groups)?;
            let reconciled = if trained {
                crate::scales::resolve::reconcile_resolved_groups(groups)?
            } else {
                let mut guides = Vec::new();
                collect_shared_colorbars(canvas, 0, themes, &mut guides)?;
                resolve_group_mappings(&mut groups, |index| {
                    (
                        canvas.placements.plot(index).expect("local scale mount"),
                        themes[index].as_ref().expect("local scale appearance"),
                    )
                })?;
                reconcile_mounted_groups(groups, guides)?
            };
            plans.push(reconciled);
        }
        Ok(Self::Local(plans))
    }

    pub(super) fn resolve_categorical_defaults(
        &mut self,
        nodes: &[CanvasNodeMeta<'_>],
        root_themes: &[crate::theme::ResolvedTheme],
        appearances: &[Vec<Option<crate::theme::ResolvedTheme>>],
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<(), Error> {
        use crate::scales::resolve::CategoricalMount;
        let mount_at = |node: usize, local: usize| -> Option<CategoricalMount<'_>> {
            let canvas = nodes.get(node)?.canvas;
            let plot = canvas.placements.plot(local)?;
            let theme = appearances.get(node)?.get(local)?.as_ref()?;
            let shared_guide_theme = (canvas.legend_policy == super::CanvasLegendPolicy::Shared)
                .then(|| root_themes.get(node))
                .flatten();
            let guide_hidden = canvas.legend_policy == super::CanvasLegendPolicy::Hidden;
            Some(CategoricalMount {
                plot,
                theme,
                shared_guide_theme,
                guide_hidden,
            })
        };
        match self {
            Self::Local(plans) => {
                for (node, reconciled) in plans.iter_mut().enumerate() {
                    reconciled
                        .resolve_categorical_defaults(|local| mount_at(node, local), operation)?;
                }
            }
            Self::Tree(tree) => {
                let bases = &tree.node_bases;
                tree.reconciled.resolve_categorical_defaults(
                    |occurrence| {
                        let node = bases
                            .partition_point(|&base| base <= occurrence)
                            .checked_sub(1)?;
                        let base = *bases.get(node)?;
                        let local = occurrence.checked_sub(base)?;
                        mount_at(node, local)
                    },
                    operation,
                )?;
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
    let combined = local_scale_groups(canvas, canvas_groups)?;
    crate::scales::resolve::reconcile_resolved_groups(combined)
}

fn local_scale_groups(
    canvas: &Canvas,
    canvas_groups: &[ScaleGroup],
) -> Result<Vec<ResolvedScaleGroup>, Error> {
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
    Ok(combined)
}

fn resolve_group_mappings<'a>(
    groups: &mut [ResolvedScaleGroup],
    mount: impl Fn(
        usize,
    ) -> (
        &'a crate::builder::PlotDescription,
        &'a crate::theme::ResolvedTheme,
    ),
) -> Result<(), Error> {
    for (_, members) in groups {
        for (_, (occurrence, member)) in members {
            crate::operation::check()?;
            let (source, theme) = mount(*occurrence);
            resolve_mounted_continuous(member, source, theme)?;
        }
    }
    Ok(())
}

fn resolve_tree_mappings(
    groups: &mut [ResolvedScaleGroup],
    nodes: &[CanvasNodeMeta<'_>],
    bases: &[usize],
    appearances: &[Vec<Option<crate::theme::ResolvedTheme>>],
) -> Result<(), Error> {
    resolve_group_mappings(groups, |occurrence| {
        let node = bases.partition_point(|&base| base <= occurrence) - 1;
        let index = occurrence - bases[node];
        (
            nodes[node]
                .canvas
                .placements
                .plot(index)
                .expect("tree scale mount"),
            appearances[node][index]
                .as_ref()
                .expect("tree scale appearance"),
        )
    })
}

fn collect_shared_colorbars(
    canvas: &Canvas,
    base: usize,
    themes: &[Option<crate::theme::ResolvedTheme>],
    guides: &mut Vec<ResolvedScaleGroup>,
) -> Result<(), Error> {
    if !canvas.has_shared_continuous_guide() {
        return Ok(());
    }
    let mut members = Vec::new();
    let mut identity = None;
    for (index, plot) in canvas.placements.plots().enumerate() {
        crate::operation::check()?;
        let Some(plot) = plot.filter(|plot| Canvas::contributes_continuous_guide(plot)) else {
            continue;
        };
        let theme = themes[index].as_ref().expect("continuous guide mount");
        let channel = plot.primary_color_channel();
        let mut include = |facet: Option<&crate::layout::FacetCell>,
                           rows: Option<&[usize]>|
         -> Result<(), Error> {
            let path = facet.map_or_else(PanelPath::root, |cell| {
                PanelPath::root().facet(cell.clone())
            });
            let local =
                crate::orchestrator::facets::measured_facet_source(plot, facet).scale_view(&path);
            let mut member =
                crate::scales::resolve::native_colorbar_member(local, &path, rows, channel)?;
            let reference = ScaleRef::at(path, crate::elements::LayerSlot::Primary, channel);
            resolve_mounted_continuous(&mut member, plot, theme)?;
            include_colorbar_identity(canvas, local, theme, &member, rows, &mut identity)?;
            fit::reserve_growth(&mut members, 1, "shared colorbar mounts")?;
            members.push((reference, (base + index, member)));
            Ok(())
        };
        if plot.has_facets() {
            crate::orchestrator::facets::visit_frame_rows(plot, |rows, cell| {
                include(Some(cell), rows.selected().map(|(slots, _)| slots))
            })?;
        } else {
            include(None, None)?;
        }
    }
    if !members.is_empty() {
        fit::reserve_growth(guides, 1, "shared colorbars")?;
        guides.push((crate::scales::ScaleShare::Full, members));
    }
    Ok(())
}

#[derive(PartialEq)]
struct ContinuousGuideIdentity {
    field: crate::data::category::RawField,
    title: crate::Text,
    format: Option<std::sync::Arc<crate::NumericFormat>>,
    missing: Option<crate::decorations::legend::descriptor::MissingKey>,
}

fn include_colorbar_identity(
    canvas: &Canvas,
    source: &crate::builder::PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    member: &ResolvedPlotScale,
    rows: Option<&[usize]>,
    identity: &mut Option<ContinuousGuideIdentity>,
) -> Result<(), Error> {
    use crate::decorations::legend::descriptor::incompatible_continuous_guide;
    use crate::scales::resolve::ScaleDescriptor;
    let ScaleDescriptor::ContinuousColor {
        scale,
        observations,
        ..
    } = &member.descriptor
    else {
        return Err(incompatible_continuous_guide());
    };
    let field = source
        .color_guide_field()
        .ok_or_else(incompatible_continuous_guide)?;
    let mut policy = crate::orchestrator::registration::PlotScopePolicy::for_source(source, None);
    canvas.configure_mounted_guides(source, &mut policy);
    let title = source.prepare_color_label(canvas.labels.as_ref().map(|_| &policy.labels))?;
    let mut formats = std::collections::HashMap::new();
    let root = PanelPath::root();
    source.collect_normalized_color_formats_for_panel(&root, &mut formats);
    if member.scoped_key.0 != root {
        source.collect_normalized_color_formats_for_panel(&member.scoped_key.0, &mut formats);
    }
    let missing = if matches!(
        source.kind(),
        crate::spec::PlotKind::Heatmap
            | crate::spec::PlotKind::ConfusionMatrix
            | crate::spec::PlotKind::CalendarHeatmap
    ) {
        let local = source
            .payload
            .panel_themes
            .get(&member.scoped_key.0)
            .map(|explicit| {
                crate::orchestrator::facets::panel_appearance(source, theme, Some(explicit))
            })
            .transpose()?;
        let theme = local.as_ref().unwrap_or(theme);
        if source.kind() == crate::spec::PlotKind::CalendarHeatmap {
            observations
                .iter()
                .any(|v| v.is_none())
                .then(|| {
                    crate::plots::calendar_heatmap::missing_key(
                        scale
                            .get_extremes()
                            .missing
                            .unwrap_or_else(|| theme.marks.get_cells().get_missing_fill()),
                        theme,
                    )
                })
                .transpose()?
        } else {
            crate::plots::heatmap::shared_missing_key(source, rows, scale, theme)?
        }
    } else {
        None
    };
    let current = ContinuousGuideIdentity {
        field,
        title,
        format: formats.remove(&member.key),
        missing,
    };
    if identity
        .as_ref()
        .is_some_and(|previous| previous != &current)
    {
        return Err(incompatible_continuous_guide());
    }
    identity.get_or_insert(current);
    Ok(())
}

/// Give each native plot a unique scale occurrence across all frames while
/// preserving every explicit edge through nested canvas levels.
pub(crate) fn frame_sources(
    canvas: &Canvas,
    base: usize,
    groups: &mut Vec<ResolvedScaleGroup>,
    guides: &mut Vec<ResolvedScaleGroup>,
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
    let start = groups.len();
    collect_tree_scale_groups(&topology, &bases, None, groups)?;
    let appearances = crate::data::source::collect_source(nodes.iter().map(|node| {
        super::resolve_appearances(
            node.effective_theme,
            &node.canvas.placements,
            &node.canvas.guide_text_layouts,
        )
        .map(|(_, plots)| plots)
    }))?;
    resolve_tree_mappings(&mut groups[start..], &nodes, &bases, &appearances)?;
    for ((node, start), themes) in nodes.iter().zip(&bases).zip(&appearances) {
        let placements = &node.canvas.placements;
        collect_shared_colorbars(node.canvas, *start, themes, guides)?;
        for (slot, plot) in placements.plots().enumerate() {
            if let Some(plot) = plot {
                visit(
                    *start + slot,
                    placements.owner_path_prefixed(&node.prefix_path, slot),
                    plot,
                    themes[slot].as_ref().expect("mounted plot appearance"),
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
        return hit.resolved.descriptor.local_domain().ok().flatten();
    }
    fallback_scale_domain(hit.plot, reference, &hit.resolved)
}
