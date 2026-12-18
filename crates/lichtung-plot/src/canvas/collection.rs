//! Resolve collection against the winning occurrences. A domain or a common
//! locator alone says nothing about adjacency, visibility or the final span.

use super::{
    canvas_scope_for_level, measured_levels, reserve_canvas_range_map, Canvas, MeasuredOwnedPlan,
    MeasuredRootContent, OwnedCanvasPlan, Root,
};
use crate::coordinates::AxisRef;
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::{fit, panel::AxisOmissions, Axis, AxisSystemPlan, LayoutRole, PanelPath};
use crate::orchestrator::registration::{CanvasAxisMember, PlotRegistration};
use crate::{Error, Result};
use std::{collections::HashMap, sync::Arc};

/// Primary directions to collect in the Canvas's own range groups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollectAxes {
    /// Display each panel's own decorations.
    #[default]
    None,
    /// Collect the bottom axes.
    X,
    /// Collect the left axes.
    Y,
    /// Collect both primary directions independently.
    Both,
}

impl CollectAxes {
    fn includes(self, side: usize) -> bool {
        self == Self::Both || self == [Self::X, Self::Y][side]
    }
}

impl Canvas {
    /// Collect repeated primary ticks on adjacent shared axes. This does
    /// not collect titles, alter the shared domain or change grid lines.
    pub fn collect_axes(mut self, axes: CollectAxes) -> Result<Self> {
        crate::operation::check()?;
        self.collect_axes = axes;
        Ok(self)
    }

    /// Return the requested tick collection policy.
    pub const fn get_collect_axes(&self) -> CollectAxes {
        self.collect_axes
    }

    /// Collect repeated primary titles separately from ticks. An explicit
    /// Canvas title takes the place of a collected set of child titles.
    pub fn collect_axis_titles(mut self, axes: CollectAxes) -> Result<Self> {
        crate::operation::check()?;
        self.collect_axis_titles = axes;
        Ok(self)
    }

    /// Return the requested title collection policy.
    pub const fn get_collect_axis_titles(&self) -> CollectAxes {
        self.collect_axis_titles
    }

    pub(crate) fn collects_axes(&self) -> bool {
        self.collect_axes != CollectAxes::None || self.collect_axis_titles != CollectAxes::None
    }
}

/// The part of a primary axis represented once for a set of panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisCollectionKind {
    /// Major and minor ticks, labels, explanations and temporal context.
    Ticks,
    /// The axis title only.
    Title,
}

/// A connected group that actually omitted repeated display in the output.
#[derive(Debug, PartialEq, Eq)]
pub struct AxisCollection {
    axis: AxisRef,
    kind: AxisCollectionKind,
    owner: PanelPath,
    members: Vec<PanelPath>,
}

impl AxisCollection {
    /// The collected primary direction.
    pub const fn axis(&self) -> &AxisRef {
        &self.axis
    }

    /// Which decoration was collected.
    pub const fn kind(&self) -> AxisCollectionKind {
        self.kind
    }

    /// Canonical path of the surviving display, possibly the declaring Canvas.
    pub const fn owner(&self) -> &PanelPath {
        &self.owner
    }

    /// Canonical paths of the contributing Plot occurrences.
    pub fn members(&self) -> &[PanelPath] {
        &self.members
    }
}

pub(super) struct Collections {
    groups: Arc<Vec<AxisCollection>>,
    omit: HashMap<usize, [AxisOmissions; 2]>,
}

impl MeasuredOwnedPlan {
    pub(super) fn axis_omissions(&self, slot: usize) -> [AxisOmissions; 2] {
        let MeasuredRootContent::Canvas(plan) = &self.content else {
            unreachable!("Canvas painting")
        };
        plan.collections
            .as_ref()
            .and_then(|c| c.omit.get(&slot))
            .copied()
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
struct Link {
    peer: usize,
    ticks: bool,
    title: bool,
}

impl Link {
    fn includes(self, kind: AxisCollectionKind) -> bool {
        match kind {
            AxisCollectionKind::Ticks => self.ticks,
            AxisCollectionKind::Title => self.title,
        }
    }
}

struct Member<'a> {
    group: &'a CanvasAxisMember,
    plot: &'a MeasuredPlotPlan,
    axes: &'a AxisSystemPlan,
    axis: &'a Axis,
    neighbors: [Option<Link>; 4],
    ticks: bool,
    title: bool,
    visited: bool,
}

impl Member<'_> {
    fn conflict(&self, other: &Self, root: &Root<'_>, side: usize) -> Result<Option<&'static str>> {
        let a = root.plot(&self.plot.plot_id)?;
        let b = root.plot(&other.plot.plot_id)?;
        if let Some(reason) = policy_conflict(a, b, side) {
            return Ok(Some(reason));
        }
        if self.axis.ticks != other.axis.ticks
            || self.axis.minor_ticks != other.axis.minor_ticks
            || self.axis.temporal_context != other.axis.temporal_context
        {
            return Ok(Some("different tick positions, labels or temporal context"));
        }
        self.axes.display_conflict(other.axes, side)
    }
}

fn policy_conflict(
    a: &PlotRegistration<'_>,
    b: &PlotRegistration<'_>,
    side: usize,
) -> Option<&'static str> {
    let [left, right] = [a, b].map(|plot| {
        plot.axes
            .axis(plot.source, side)
            .authored()
            .expect("primary axis")
    });
    let [time, peer] = [(a, left), (b, right)].map(|(plot, spec)| {
        plot.axes.sources()[side].temporal.as_ref().map(|t| {
            (
                t.kind,
                t.exact_bounds(),
                t.duration_unit,
                t.effective_zone(spec.time_generation.as_ref()),
            )
        })
    });
    if time != peer {
        Some("different temporal windows, units or display zones")
    } else if side == 0 && a.axes.logarithmic() != b.axes.logarithmic() {
        Some("different scientific coordinate spaces")
    } else if left.format != right.format || left.minor_ticks.format != right.minor_ticks.format {
        Some("different numeric formats or units")
    } else if left.generation != right.generation
        || left.time_generation != right.time_generation
        || left.minor_ticks != right.minor_ticks
        || left.category_labels != right.category_labels
        || left.temporal_exact_ticks != right.temporal_exact_ticks
    {
        Some("different tick policies or temporal formats")
    } else {
        None
    }
}

// A boundary must match both in the grid and on the accepted projection.
// The normal edges of a stack require identical absolute endpoints. Parallel
// titles may also meet along equal-length, collinear outer axes.
#[derive(PartialEq, Eq, Hash)]
struct Edge {
    level: usize,
    cell: [usize; 2],
    normal: usize,
    geometry: [i64; 2],
}

type Anchor = (usize, usize);

#[derive(Default)]
struct Level {
    parent: Option<Anchor>,
    titles: [bool; 2],
}

fn connect(
    root: &Root<'_>,
    levels: &[Level],
    mut anchor: Anchor,
    side: usize,
    members: &mut [Member<'_>],
    open: &mut HashMap<Edge, (usize, usize)>,
) -> Result<()> {
    use crate::layout::kernel::nearest_spatial_quanta as q;
    let index = members.len() - 1;
    let plot = members[index].plot;
    let group = members[index].group;
    let area = plot.result.layout.projection.panel_box();
    let span = [[q(area.x0)?, q(area.x1)?], [q(area.y0)?, q(area.y1)?]];
    let member = &members[index];
    let mut exposed: [bool; 4] = std::array::from_fn(|d| member.title || d / 2 == side);
    loop {
        crate::operation::check()?;
        let (level, slot) = anchor;
        let canvas = canvas_scope_for_level(root, level)?.canvas();
        let Some(f) = canvas.placements.footprint(slot) else {
            break;
        };
        if f.row_span != 1 || f.column_span != 1 {
            break;
        }
        let cell = [f.row, f.column];
        for (direction, enabled) in exposed.iter_mut().enumerate() {
            if !*enabled {
                continue;
            }
            let normal = direction / 2;
            let mut boundary = cell;
            boundary[normal] += direction % 2;
            if boundary[normal] == 0 || boundary[normal] == [canvas.rows, canvas.columns][normal] {
                continue;
            }
            *enabled = false;
            let geometry = if normal == side {
                span[side]
            } else {
                [span[1 - side][0], span[side][1] - span[side][0]]
            };
            let key = Edge {
                level,
                cell: boundary,
                normal,
                geometry,
            };
            if let Some((peer, reverse)) = open.remove(&key) {
                let a = &members[index];
                let b = &members[peer];
                let explicit = levels[group.level].titles[side];
                let ticks = normal == side && a.ticks && b.ticks;
                let title = a.title && b.title && (explicit || a.axis.label == b.axis.label);
                if reverse != (direction ^ 1)
                    || group.level != b.group.level
                    || group.ordinal != b.group.ordinal
                    || !(ticks || title)
                {
                    continue;
                }
                if let Some(reason) = a.conflict(b, root, side)? {
                    if explicit && title {
                        return Err(Error::Data(format!(
                            "Canvas range group {} {:?} at {:?} and {:?}: cannot collect one title: {reason}",
                            group.ordinal, [AxisRef::X, AxisRef::Y][side], b.plot.panel_path, a.plot.panel_path,
                        ).into()));
                    }
                    continue;
                }
                members[index].neighbors[direction] = Some(Link { peer, ticks, title });
                members[peer].neighbors[reverse] = Some(Link {
                    peer: index,
                    ticks,
                    title,
                });
            } else {
                reserve_canvas_range_map(open, 1, "Canvas collection edges")?;
                open.insert(key, (index, direction));
            }
        }
        if level == group.level || !exposed.contains(&true) {
            break;
        }
        let Some(parent) = levels[level].parent else {
            break;
        };
        anchor = parent;
    }
    Ok(())
}

#[derive(Default)]
struct Selection {
    groups: Vec<AxisCollection>,
    omit: HashMap<usize, [AxisOmissions; 2]>,
}

impl Selection {
    fn resolve(
        &mut self,
        root: &Root<'_>,
        levels: &[Level],
        members: &mut [Member<'_>],
        side: usize,
        kind: AxisCollectionKind,
    ) -> Result<()> {
        let title = kind == AxisCollectionKind::Title;
        let mut component = Vec::new();
        for first in 0..members.len() {
            crate::operation::check()?;
            let member = &members[first];
            if member.visited
                || member
                    .neighbors
                    .iter()
                    .flatten()
                    .all(|link| !link.includes(kind))
            {
                continue;
            }
            let level = member.group.level;
            let explicit = title && levels[level].titles[side];
            component.clear();
            fit::reserve_growth(&mut component, 1, "Canvas collection members")?;
            component.push(first);
            members[first].visited = true;
            let mut next = 0;
            while next < component.len() {
                let index = component[next];
                next += 1;
                crate::operation::check()?;
                for link in members[index].neighbors.into_iter().flatten() {
                    let peer = link.peer;
                    if members[peer].visited || !link.includes(kind) {
                        continue;
                    }
                    fit::reserve_growth(&mut component, 1, "Canvas collection members")?;
                    component.push(peer);
                    members[peer].visited = true;
                }
            }
            debug_assert!(component.len() >= 2);
            let outer = *component
                .iter()
                .min_by(|&&a, &&b| {
                    let edge = |i: usize| {
                        let area = members[i].plot.result.layout.projection.panel_box();
                        [area.y0, area.x0][side]
                    };
                    edge(a).total_cmp(&edge(b))
                })
                .expect("nonempty collection");
            let owner = if explicit {
                canvas_scope_for_level(root, level)?.level.map_or_else(
                    || Ok(PanelPath::root()),
                    |level| level.prefix_path.try_clone(),
                )?
            } else {
                members[outer].plot.panel_path.try_clone()?
            };
            let paths = crate::data::source::collect_source(component.iter().map(|&index| {
                crate::operation::check()?;
                let plot = members[index].plot;
                if explicit || index != outer {
                    reserve_canvas_range_map(&mut self.omit, 1, "Canvas axis omissions")?;
                    let mask = &mut self.omit.entry(plot.plot_id.slot).or_default()[side];
                    match kind {
                        AxisCollectionKind::Ticks => mask.ticks = true,
                        AxisCollectionKind::Title => mask.title = true,
                    }
                }
                plot.panel_path.try_clone()
            }))?;
            fit::reserve_growth(&mut self.groups, 1, "Canvas axis collections")?;
            self.groups.push(AxisCollection {
                axis: [AxisRef::X, AxisRef::Y][side].clone(),
                kind,
                owner,
                members: paths,
            });
        }
        Ok(())
    }
}

impl OwnedCanvasPlan {
    pub(crate) fn axis_collections(&self) -> Option<Arc<Vec<AxisCollection>>> {
        self.collections.as_ref().map(|c| Arc::clone(&c.groups))
    }

    pub(crate) fn collect_selected_axes(&mut self, root: &Root<'_>) -> Result<()> {
        let levels = measured_levels(root, self)?;
        let mut meta = Vec::new();
        fit::reserve(&mut meta, levels.len(), "Canvas collection levels")?;
        meta.resize_with(levels.len(), Level::default);
        for level in levels.iter().flatten() {
            for header in &level.grid.headers {
                crate::operation::check()?;
                let side = match header.role {
                    LayoutRole::XLabel => 0,
                    LayoutRole::YLabel => 1,
                    _ => continue,
                };
                meta[level.level_id].titles[side] = !header.text.plan.lines.is_empty();
            }
            for (index, child) in level.nested.iter().enumerate() {
                crate::operation::check()?;
                if let Some(child) = child {
                    meta[child.content.level_id].parent = Some((level.level_id, index));
                }
            }
        }
        let mut selected = Selection::default();
        for side in 0..2 {
            let mut members = Vec::new();
            let mut open = HashMap::new();
            for level in levels.iter().flatten() {
                let scope = canvas_scope_for_level(root, level.level_id)?;
                let domains = scope.canvas_topology().domains();
                let index = [
                    &domains.x_group_index_by_slot,
                    &domains.y_group_index_by_slot,
                ][side];
                for panel in &level.plots {
                    crate::operation::check()?;
                    let plot = &panel.plot;
                    if !index.contains_key(&plot.plot_id.slot) {
                        continue;
                    }
                    let Some(axes) = plot.result.axes.as_ref() else {
                        continue;
                    };
                    let registered = root.plot(&plot.plot_id)?;
                    let group = registered.axes.sources()[side]
                        .canvas
                        .as_ref()
                        .expect("Canvas range member");
                    let owner = canvas_scope_for_level(root, group.level)?.canvas();
                    let ticks = owner.collect_axes.includes(side) && axes.has_display(side, false);
                    let title =
                        owner.collect_axis_titles.includes(side) && axes.has_display(side, true);
                    if !ticks && !title {
                        continue;
                    }
                    let layout = &plot.result.layout;
                    fit::reserve_growth(&mut members, 1, "Canvas collection candidates")?;
                    members.push(Member {
                        group,
                        plot,
                        axes,
                        axis: [&layout.x_axis, &layout.y_axis][side],
                        neighbors: [None; 4],
                        ticks,
                        title,
                        visited: false,
                    });
                    connect(
                        root,
                        &meta,
                        (level.level_id, panel.anchor.0),
                        side,
                        &mut members,
                        &mut open,
                    )?;
                }
            }
            selected.resolve(root, &meta, &mut members, side, AxisCollectionKind::Ticks)?;
            for member in &mut members {
                member.visited = false;
            }
            selected.resolve(root, &meta, &mut members, side, AxisCollectionKind::Title)?;
        }
        if !selected.groups.is_empty() {
            self.collections = Some(Box::new(Collections {
                groups: crate::data::source::source_arc(selected.groups)?,
                omit: selected.omit,
            }));
        }
        Ok(())
    }
}
