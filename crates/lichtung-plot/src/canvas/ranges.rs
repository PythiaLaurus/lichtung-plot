//! Scientific domains of registered Canvas occurrences. Explicit windows precede family preparation;
//! fully automatic groups combine the scale-aware seeds it produces.

use super::measurements;
use super::{
    row_facets::FacetCells, Canvas, CanvasAnchor, PlotOccurrenceId, ReconciledCanvasRanges,
};
use crate::coordinates::{AxisRef, SecondaryAxisKind};
use crate::layout::{fit, AuthoredAxisSpec, Axis, PanelPath, PanelStep, RangeProvenance};
use crate::orchestrator::registration::{CanvasAxisMember, DisplayExtent, PlotRegistrationBuild};
use crate::orchestrator::shared_ticks::{CanvasSharedTickGroup, SharedTickPolicy};
use crate::scales::RangeShare;
use crate::{Error, Result};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// The ordered declaration owns the canonical paths. Index entries share
/// that storage; a lookup can borrow any suffix of a newly resolved path.
#[derive(Clone)]
struct TreeDeclaration {
    axis: AxisRef,
    share: RangeShare,
    paths: Arc<Vec<CanonicalPath>>,
}

struct CanonicalPath {
    panel: PanelPath,
    fingerprint: u64,
}

// Hash from leaf to root so every ancestor can probe its own suffix in
// one reverse pass. Fingerprints only select buckets; equality always uses
// the canonical steps, including the mount relative to the declaring level.
enum TreeMember<'a> {
    Stored {
        paths: Arc<Vec<CanonicalPath>>,
        index: usize,
    },
    Probe {
        steps: &'a [PanelStep],
        fingerprint: u64,
    },
}

impl TreeMember<'_> {
    fn stored(paths: &Arc<Vec<CanonicalPath>>, index: usize) -> Self {
        Self::Stored {
            paths: Arc::clone(paths),
            index,
        }
    }

    fn key(&self) -> (u64, &[PanelStep]) {
        match self {
            Self::Stored { paths, index } => {
                let path = &paths[*index];
                (path.fingerprint, path.panel.steps())
            }
            Self::Probe { steps, fingerprint } => (*fingerprint, steps),
        }
    }
}

impl Hash for TreeMember<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().0.hash(state);
    }
}

impl PartialEq for TreeMember<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for TreeMember<'_> {}

/// Declarations descending into another Canvas or a row partition. Roots
/// identify the first dependent declaration for placement edits, across axes.
#[derive(Default)]
pub(super) struct TreeRanges {
    groups: Vec<TreeDeclaration>,
    members: HashMap<AxisRef, HashSet<TreeMember<'static>>>,
    roots: HashMap<PanelStep, usize>,
}

impl TreeRanges {
    pub(super) fn declarations(
        &self,
    ) -> impl Iterator<Item = (&AxisRef, RangeShare, impl Iterator<Item = &PanelPath>)> {
        self.groups.iter().map(|group| {
            (
                &group.axis,
                group.share,
                group.paths.iter().map(|path| &path.panel),
            )
        })
    }

    pub(super) fn has_axis(&self, axis: &AxisRef) -> bool {
        self.members.contains_key(axis)
    }

    fn copy_except(&self, omit: Option<&AxisRef>) -> Result<Self> {
        let mut copy = Self::default();
        for group in &self.groups {
            crate::operation::check()?;
            if Some(&group.axis) != omit {
                copy.push(group.clone())?;
            }
        }
        Ok(copy)
    }

    fn push(&mut self, group: TreeDeclaration) -> Result<()> {
        fit::reserve_growth(&mut self.groups, 1, "Canvas tree range groups")?;
        if !self.has_axis(&group.axis) {
            super::reserve_canvas_range_map(&mut self.members, 1, "Canvas tree range axes")?;
        }
        let members = self.members.entry(group.axis.clone()).or_default();
        let ordinal = self.groups.len();
        let mut inserted = 0;
        let result = (|| {
            members
                .try_reserve(group.paths.len())
                .map_err(|e| Error::Render(format!("Canvas range path index: {e}").into()))?;
            for (index, path) in group.paths.iter().enumerate() {
                crate::operation::check()?;
                let root = &path.panel.steps()[0];
                if !self.roots.contains_key(root) {
                    super::reserve_canvas_range_map(&mut self.roots, 1, "Canvas range roots")?;
                }
                if !members.insert(TreeMember::stored(&group.paths, index)) {
                    return Err(Error::Data(
                        format!("Canvas range group repeats panel {:?}", path.panel).into(),
                    ));
                }
                self.roots.entry(root.clone()).or_insert(ordinal);
                inserted += 1;
            }
            Ok(())
        })();
        if let Err(error) = result {
            // A late alias, cancellation or failed reservation must not leave
            // claims behind, including on a root used by an older group.
            for (index, path) in group.paths[..inserted].iter().enumerate() {
                members.remove(&TreeMember::stored(&group.paths, index));
                let root = &path.panel.steps()[0];
                if self.roots.get(root) == Some(&ordinal) {
                    self.roots.remove(root);
                }
            }
            if members.is_empty() {
                self.members.remove(&group.axis);
            }
            return Err(error);
        }
        self.groups.push(group);
        Ok(())
    }
}

impl super::CanvasRangeGroups {
    pub(super) fn tree_without(&self, axis: Option<&AxisRef>) -> Result<Option<Arc<TreeRanges>>> {
        let Some(tree) = &self.tree else {
            return Ok(None);
        };
        let Some(axis) = axis.filter(|axis| tree.has_axis(axis)) else {
            return Ok(Some(Arc::clone(tree)));
        };
        if tree.members.len() == 1 {
            return Ok(None);
        }
        crate::data::source::source_arc(tree.copy_except(Some(axis))?).map(Some)
    }
}

pub(super) fn facet_required(path: &PanelPath) -> Error {
    Error::Data(
        format!(
            "Canvas range group: a row-faceted Plot requires one terminal facet key at {path:?}"
        )
        .into(),
    )
}

impl Canvas {
    fn range_step(&self, index: usize) -> PanelStep {
        if let Some(cell) = self.placements.facet_cell(index) {
            return PanelStep::Facet(cell.clone());
        }
        match self.placements.owner_origin(index) {
            crate::numeric::context::CanvasPanelOrigin::Grid(row, column) => {
                PanelStep::Cell(row, column)
            }
            crate::numeric::context::CanvasPanelOrigin::Free(id) => PanelStep::Free(id),
        }
    }

    pub(super) fn tree_claims_direct(&self, axis: &AxisRef, index: usize) -> bool {
        self.range_groups
            .tree
            .as_ref()
            .and_then(|tree| tree.members.get(axis))
            .is_some_and(|members| {
                let step = self.range_step(index);
                let mut hasher = DefaultHasher::new();
                step.hash(&mut hasher);
                members.contains(&TreeMember::Probe {
                    fingerprint: hasher.finish(),
                    steps: std::slice::from_ref(&step),
                })
            })
    }

    pub(super) fn range_dependency(&self, index: usize) -> Option<&AxisRef> {
        let tree = self.range_groups.tree.as_ref()?;
        let group = *tree.roots.get(&self.range_step(index))?;
        Some(&tree.groups[group].axis)
    }

    pub(super) fn reject_tree_overwrite(
        &self,
        footprint: super::placement::Footprint,
    ) -> Result<()> {
        if self.range_groups.tree.is_none() {
            return Ok(());
        }
        let super::placement::Footprint {
            row,
            column,
            row_span,
            column_span,
        } = footprint;
        let (Some(end_row), Some(end_column)) =
            (row.checked_add(row_span), column.checked_add(column_span))
        else {
            return Ok(());
        };
        if end_row > self.rows || end_column > self.columns || column_span == 0 {
            return Ok(());
        }
        for r in row..end_row {
            for c in column..end_column {
                crate::operation::check()?;
                if self
                    .placements
                    .anchor(r, c)
                    .and_then(|index| self.range_dependency(index))
                    .is_some()
                {
                    return Err(Error::Data(
                        "cannot replace a panel required by a nested Canvas range group".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn canonical_range_path(
        &self,
        axis: &AxisRef,
        path: &PanelPath,
        cells: &mut FacetCells,
    ) -> Result<CanonicalPath> {
        let invalid = || {
            Error::Data(format!("Canvas range group requires a configured Plot at {path:?}").into())
        };
        let duplicate =
            || Error::Data(format!("Canvas range group repeats panel {path:?} on {axis:?}").into());
        let mut canvas = self;
        let mut steps = Vec::new();
        fit::reserve(&mut steps, path.steps().len(), "Canvas range path")?;
        let mut ancestors = Vec::new();
        for (depth, step) in path.steps().iter().enumerate() {
            crate::operation::check()?;
            let index = canvas.placements.resolve_step(step)?;
            let step = canvas.range_step(index);
            if let Some(tree) = &canvas.range_groups.tree {
                if let Some(members) = tree
                    .members
                    .get(axis)
                    .filter(|_| tree.roots.contains_key(&step))
                {
                    fit::reserve_growth(&mut ancestors, 1, "Canvas range path owners")?;
                    ancestors.push((depth, members));
                }
            }
            steps.push(step);
            if let Some(plot) = canvas.placements.plot(index) {
                validate_range_owner(plot)
                    .map_err(|e| e.with_prefix(&format!("{path:?} {axis:?}")))?;
                let tail = &path.steps()[depth + 1..];
                if let Some(spec) = plot.facet_spec() {
                    let [PanelStep::Facet(key)] = tail else {
                        return Err(facet_required(path));
                    };
                    let occupied = cells.occupied(spec)?;
                    if !occupied.contains(key) {
                        return Err(Error::Data(
                            format!(
                                "Canvas range group requires an occupied facet panel at {path:?}"
                            )
                            .into(),
                        ));
                    }
                    let side = match axis {
                        AxisRef::X => 0,
                        AxisRef::Y => 1,
                        AxisRef::Secondary { side, .. } => usize::from(!side.is_horizontal()),
                        AxisRef::Floating(_) => unreachable!("validated range axis"),
                    };
                    if occupied.len() > 1 && plot.facet_scales_spec().shared()[side] {
                        let free = ["FreeX", "FreeY"][side];
                        return Err(Error::Data(format!("Canvas range group at {path:?}: {axis:?} already shares a fixed facet domain; use FacetScales::{free} or FacetScales::Free to select an individual panel").into()));
                    }
                    steps.push(tail[0].try_clone()?);
                } else if !tail.is_empty() {
                    return Err(invalid());
                }
            } else if let Some(child) = canvas.placements.canvas(index) {
                canvas = child;
                continue;
            } else if !canvas.placements.vacant(index) || depth + 1 != path.steps().len() {
                return Err(invalid());
            }
            canvas.validate_zoom_range_member(axis, index)?;
            if canvas.range_group_member_exists(axis, index) {
                return Err(duplicate());
            }
            let mut hasher = DefaultHasher::new();
            for (start, step) in steps.iter().enumerate().rev() {
                crate::operation::check()?;
                step.hash(&mut hasher);
                if let Some((_, members)) = ancestors.pop_if(|(depth, _)| *depth == start) {
                    if members.contains(&TreeMember::Probe {
                        fingerprint: hasher.finish(),
                        steps: &steps[start..],
                    }) {
                        return Err(duplicate());
                    }
                }
            }
            return Ok(CanonicalPath {
                panel: PanelPath::from_steps_owned(steps),
                fingerprint: hasher.finish(),
            });
        }
        Err(invalid())
    }

    pub(super) fn declare_tree_range(
        &mut self,
        axis: AxisRef,
        share: RangeShare,
        paths: impl Iterator<Item = PanelPath>,
    ) -> Result<()> {
        let mut cells = FacetCells::default();
        let paths = crate::data::source::collect_source(
            paths.map(|path| self.canonical_range_path(&axis, &path, &mut cells)),
        )?;
        let paths = crate::data::source::source_arc(paths)?;
        let group = TreeDeclaration { axis, share, paths };
        let tree = &mut self.own_range_groups()?.tree;
        if let Some(unique) = tree.as_mut().and_then(Arc::get_mut) {
            return unique.push(group);
        }
        let mut copy = match tree {
            Some(shared) => shared.copy_except(None)?,
            None => TreeRanges::default(),
        };
        copy.push(group)?;
        *tree = Some(crate::data::source::source_arc(copy)?);
        Ok(())
    }
}

/// Resolve every declaration at this mount before preparing any marks or
/// invoking scale functions. Automatic seeds are only available afterwards.
pub(super) struct RangeGroup<'src> {
    pub(super) readers: Vec<PlotOccurrenceId>,
    secondary: Vec<Cow<'src, crate::coordinates::SecondaryAxis>>,
    pub(super) members: Vec<PlotOccurrenceId>,
    pub(super) axis: AxisRef,
    share: RangeShare,
    ordinal: usize,
    level: usize,
    explicit: Option<(f64, f64)>,
}

/// Do not copy an axis's tick text or breaks for unrelated panel edits.
fn primary_override(
    panel: &PlotRegistrationBuild<'_>,
    side: usize,
) -> Option<(AuthoredAxisSpec, bool)> {
    let edits = panel.source.local_axis_overrides_spec();
    if edits.is_empty() {
        return None;
    }
    let path = panel.scope.local_panel_path();
    let facet = panel.scope.numeric_owner.original_facet.as_ref();
    let axis = [AxisRef::X, AxisRef::Y][side].clone();
    if !edits
        .iter()
        .any(|(target, edited, _)| *edited == axis && target.matches_panel(facet, &path))
    {
        return None;
    }
    let (spec, _, visible, _) = panel.source.effective_primary_axis_spec(side, facet, &path);
    Some((spec, visible))
}

impl Canvas {
    pub(super) fn declare_windows<'src>(
        &self,
        panels: &mut [PlotRegistrationBuild<'src>],
        slots: &[Option<CanvasAnchor>],
        level: usize,
        groups: &mut Vec<RangeGroup<'src>>,
    ) -> Result<()> {
        let declarations = &self.range_groups;
        let x = declarations
            .x_groups
            .iter()
            .zip(&declarations.x_shares)
            .map(|(indices, &share)| (AxisRef::X, share, indices));
        let other = declarations
            .extra_groups
            .iter()
            .map(|(axis, share, indices)| (axis.clone(), *share, indices));
        for (axis, share, indices) in x.chain(other) {
            let members = self.range_members(slots, indices)?;
            if members.is_empty() {
                continue;
            }
            declare_group(panels, groups, level, axis, share, members)?;
        }
        Ok(())
    }

    fn range_members(
        &self,
        slots: &[Option<CanvasAnchor>],
        indices: &[usize],
    ) -> Result<Vec<PlotOccurrenceId>> {
        let mut members = Vec::new();
        fit::reserve(&mut members, indices.len(), "Canvas range group members")?;
        for &index in indices {
            crate::operation::check()?;
            if let Some((row, column)) = self.placements.grid_coord(index) {
                self.placements.anchor_index(row, column)?;
            }
            if self.placements.vacant(index) {
                continue;
            }
            let Some(CanvasAnchor::Plot(id)) = &slots[index] else {
                return Err(Error::Data(
                    format!(
                        "canvas range group requires a configured Plot at {}",
                        self.placements.owner_label(index)
                    )
                    .into(),
                ));
            };
            // Only implicit facet domains skip containers without a unique
            // pair. Explicit Canvas groups still require every named axis.
            if self.placements.facets.is_some()
                && self
                    .placements
                    .plot(index)
                    .is_some_and(|plot| !has_range_pair(plot))
            {
                continue;
            }
            members.push(id.clone());
        }
        Ok(members)
    }
}

pub(super) fn has_range_pair(plot: &crate::builder::PlotDescription) -> bool {
    use crate::plots::PlotKind;
    !matches!(
        plot.kind(),
        PlotKind::Matrix | PlotKind::Indicator | PlotKind::Waffle
    )
}

pub(super) fn validate_range_owner(plot: &crate::builder::PlotDescription) -> Result<()> {
    if !has_range_pair(plot) {
        let reason = if plot.kind() == crate::plots::PlotKind::Matrix {
            "Matrix owns variable axes".to_owned()
        } else {
            format!("{} has no scientific axes", plot.kind().name())
        };
        return Err(Error::Data(
            format!("Canvas range sharing requires a single axis pair; {reason}").into(),
        ));
    }
    Ok(())
}

pub(super) fn declare_group<'src>(
    panels: &mut [PlotRegistrationBuild<'src>],
    groups: &mut Vec<RangeGroup<'src>>,
    level: usize,
    axis: AxisRef,
    share: RangeShare,
    members: Vec<PlotOccurrenceId>,
) -> Result<()> {
    // Unique within this scientific batch, including repeated mounts.
    let ordinal = groups.len();
    let mut window = NumericWindow::default();
    let mut secondary = Vec::new();
    if matches!(axis, AxisRef::Secondary { .. }) {
        fit::reserve(
            &mut secondary,
            members.len(),
            "Canvas secondary declarations",
        )?;
    }
    let mut explicit_owner = None;
    let mut reference = None;
    for (member_index, id) in members.iter().enumerate() {
        crate::operation::check()?;
        let panel = &mut panels[id.slot];
        validate_range_owner(panel.source)?;
        match &axis {
            AxisRef::X | AxisRef::Y => {
                let side = usize::from(axis == AxisRef::Y);
                let local = primary_override(panel, side).map(Box::new);
                panel.canvas_axes[side] = Some(CanvasAxisMember {
                    level,
                    ordinal,
                    local,
                    ..Default::default()
                });
                let unit = panel.source.payload.axes[side].effective_unit();
                if member_index == 0 {
                    reference = unit.cloned();
                }
                let forest = side == 0 && panel.source.kind() == crate::plots::PlotKind::Forest;
                measurements::validate(unit, reference.as_ref(), share, forest)?;
                window.declare_primary(panel, side, &mut explicit_owner, reference.as_ref())?;
            }
            AxisRef::Secondary { index, .. } => {
                let sec = effective_secondary(panel, &axis, *index)?;
                let unit = sec.display_unit();
                if member_index == 0 {
                    reference = unit.cloned();
                }
                measurements::validate(unit, reference.as_ref(), share, false).map_err(|e| {
                    e.with_prefix(&format!("{axis:?} panel {:?}", panel.scope.panel_path()))
                })?;
                if let Some(raw) = sec.get_options().window {
                    window.configure(
                        measurements::translate(raw, unit, reference.as_ref())?,
                        "secondary",
                    )?;
                }
                secondary.push(sec);
            }
            AxisRef::Floating(_) => unreachable!("validated range group"),
        }
    }
    if let Some(range) = window.explicit {
        for (index, id) in members.iter().enumerate() {
            crate::operation::check()?;
            let panel = &mut panels[id.slot];
            if matches!(axis, AxisRef::Secondary { .. }) {
                let local = measurements::translate(
                    range,
                    reference.as_ref(),
                    secondary[index].display_unit(),
                )?;
                install_secondary(panel, &axis, Some(local), (level, ordinal))?;
            } else {
                let side = usize::from(axis == AxisRef::Y);
                panel.canvas_axes[side]
                    .as_mut()
                    .expect("declared member")
                    .window = Some(crate::layout::RawWindow::from_pair(
                    measurements::translate(
                        range,
                        reference.as_ref(),
                        panel.source.payload.axes[side].effective_unit(),
                    )?,
                ));
            }
        }
    }
    fit::reserve_growth(groups, 1, "Canvas range declarations")?;
    groups.push(RangeGroup {
        readers: Vec::new(),
        secondary,
        members,
        axis,
        share,
        ordinal,
        level,
        explicit: window.explicit,
    });
    Ok(())
}

pub(super) fn declare_tree<'src>(
    panels: &mut [PlotRegistrationBuild<'src>],
    nodes: &[super::CanvasNodeMeta<'_>],
    topologies: &[super::PreparedCanvasTopology],
) -> Result<Vec<RangeGroup<'src>>> {
    let mut groups = Vec::new();
    // A producer's compact registry slot is unrelated to its grid position.
    let mut mounts = HashMap::new();
    for (level, node) in nodes.iter().enumerate() {
        node.canvas
            .declare_windows(panels, &topologies[level].slots, level, &mut groups)?;
        let Some(tree) = &node.canvas.range_groups.tree else {
            continue;
        };
        for group in &tree.groups {
            let members = crate::data::source::collect_source(
                group
                    .paths
                    .iter()
                    .map(|member| {
                        let path = &member.panel;
                        let (owner, index, tail) =
                            super::scale::resolve_range_path(nodes, level, path)?;
                        if nodes[owner].canvas.placements.vacant(index) {
                            return Ok(None);
                        }
                        let anchor = topologies[owner].slots[index].as_ref();
                        if let (Some(CanvasAnchor::Plot(id)), []) = (anchor, tail) {
                            return Ok(Some(id.clone()));
                        }
                        if let (Some(topology), [PanelStep::Facet(key)]) =
                            (super::row_facets::topology(anchor), tail)
                        {
                            let mount = (owner, index);
                            if !mounts.contains_key(&mount) {
                                let mut producers = HashMap::new();
                                super::reserve_canvas_range_map(
                                    &mut producers,
                                    topology.producers.len(),
                                    "Canvas range producers",
                                )?;
                                for (_, id) in &topology.producers {
                                    crate::operation::check()?;
                                    let cell = panels[id.slot]
                                        .scope
                                        .numeric_owner
                                        .original_facet
                                        .as_ref()
                                        .expect("row partition key");
                                    producers.insert(cell.try_copy()?, id);
                                }
                                super::reserve_canvas_range_map(
                                    &mut mounts,
                                    1,
                                    "Canvas range mounts",
                                )?;
                                mounts.insert(mount, producers);
                            }
                            if let Some(id) = mounts[&mount].get(key) {
                                return Ok(Some((*id).clone()));
                            }
                        }
                        Err(Error::Data(
                            format!("Canvas range group requires a configured Plot at {path:?}")
                                .into(),
                        ))
                    })
                    .filter_map(std::result::Result::transpose),
            )?;
            if members.is_empty() {
                continue;
            }
            declare_group(
                panels,
                &mut groups,
                level,
                group.axis.clone(),
                group.share,
                members,
            )?;
        }
    }
    Ok(groups)
}

/// Reduce only the selected tree, after guide trials and aspect constraints.
/// Child trials never publish partial spans or alter another member's view.
pub(super) fn publish_tree_spans(
    root: super::CanvasScope<'_, '_>,
    plan: &super::OwnedCanvasPlan,
    round: &mut crate::layout::kernel::FeedbackRound,
) -> Result<()> {
    let groups = &root.canvas_topology().tree_ticks;
    if groups.is_empty() {
        return Ok(());
    }
    // If the initial assignment already requires new gutters or scientific
    // windows, measure those before issuing the first shared view.
    if groups[0].span()?.is_none()
        && !round.child_stable(&[crate::layout::ComponentAddress::root()])
    {
        return Ok(());
    }
    let mut boxes = HashMap::new();
    for group in groups {
        super::reserve_canvas_range_map(
            &mut boxes,
            group.members.len(),
            "Canvas tick projection boxes",
        )?;
        for member in &group.members {
            crate::operation::check()?;
            boxes.insert(member.slot, None);
        }
    }
    plan.visit_plots(&mut |_, plot| {
        crate::operation::check()?;
        if let Some(area) = boxes.get_mut(&plot.plot_id.slot) {
            *area = Some(plot.result.layout.projection.panel_box());
        }
        Ok(())
    })?;
    for (index, group) in groups.iter().enumerate() {
        let horizontal = match &group.axis {
            AxisRef::X => true,
            AxisRef::Secondary { side, .. } => side.is_horizontal(),
            _ => false,
        };
        let mut span = f64::INFINITY;
        for member in &group.members {
            crate::operation::check()?;
            let area = boxes[&member.slot]
                .ok_or_else(|| Error::Render("missing Canvas tick member projection".into()))?;
            span = span.min(if horizontal {
                area.width()
            } else {
                area.height()
            });
        }
        for member in &group.members {
            crate::operation::check()?;
            let owner = &root.plot(member)?.scope.address;
            round.request_tick_span(owner, index, span.max(1.0))?;
        }
    }
    Ok(())
}

pub(super) fn reconcile_ranges(
    registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
    groups: Vec<RangeGroup<'_>>,
    insets: &mut crate::orchestrator::insets::PreparedInsets,
    operation: &crate::font::canonical::OperationContext,
) -> Result<ReconciledCanvasRanges> {
    let mut resolved = ReconciledCanvasRanges::default();
    let first_child = registry.panels.len();
    // Secondaries with no observations can fall back to either primary.
    for group in &groups {
        if matches!(group.axis, AxisRef::X | AxisRef::Y) {
            // A strip contributes to its measurement group, but shares
            // Joint's allocation and tick span. Register both siblings once,
            // even when their respective groups resolve in opposite order.
            let side = usize::from(group.axis == AxisRef::Y);
            let mut contributors = Cow::Borrowed(group.members.as_slice());
            for id in &group.members {
                if !registry.panels[id.slot]
                    .source
                    .payload
                    .strips
                    .iter()
                    .flatten()
                    .any(|panel| panel.binding.strip.measurements().contains(&side))
                {
                    continue;
                }
                if insets.roots_for(id).is_empty() {
                    crate::orchestrator::insets::prepare_children(
                        id.slot, registry, operation, insets,
                    )?;
                }
                for child in insets.linked_children(id, side) {
                    let owner = "Canvas linked contributors";
                    if let Cow::Borrowed(members) = contributors {
                        contributors = Cow::Owned(super::copy_occurrence_members(members, owner)?);
                    }
                    fit::reserve_growth(contributors.to_mut(), 1, owner)?;
                    contributors.to_mut().push(child.clone());
                }
            }
            let panels = &mut registry.panels;
            reconcile_primary(panels, group, &contributors, &mut resolved.ticks)
                .map_err(|err| super::range_context(panels, &contributors, &group.axis, err))?;
            if !group.readers.is_empty() {
                let donor = group.members[0].slot;
                let seed = panels[donor]
                    .axes
                    .as_ref()
                    .expect("prepared donor")
                    .sources()[side]
                    .base_seed;
                let window = NumericWindow {
                    explicit: group.explicit,
                    automatic: seed.map(DisplayExtent::pair),
                };
                let physical = panels[donor].source.payload.axes[side]
                    .effective_unit()
                    .cloned();
                // Readers cannot request automatic expansion. Their assigned
                // extent still follows every consumed round of donor feedback.
                install_primary(
                    panels,
                    &group.readers,
                    side,
                    &window,
                    true,
                    ["zoom x-axis", "zoom y-axis"][side],
                    physical.as_ref(),
                )?;
                fit::reserve_growth(
                    &mut resolved.inherited[side],
                    group.readers.len(),
                    "zoom domain readers",
                )?;
                resolved.inherited[side].extend(group.readers.iter().map(|id| (donor, id.slot)));
            }
        }
    }
    // A child can participate in both primary groups. Finish it exactly
    // once, when both reconciled windows are available.
    for child in &mut registry.panels[first_child..] {
        if child.policy.linked_axes.iter().any(Option::is_some) && child.has_canvas_axis() {
            crate::plots::shared_x::finish_panel(child, operation)?;
        }
    }
    for group in groups {
        let target = match group.axis {
            AxisRef::X => &mut resolved.x_ranges,
            AxisRef::Y => &mut resolved.y_ranges,
            _ => {
                reconcile_secondary(&mut registry.panels, group, &mut resolved.ticks)?;
                continue;
            }
        };
        fit::reserve_growth(target, 1, "Canvas primary range groups")?;
        target.push(group.members);
    }
    Ok(resolved)
}

fn effective_secondary<'a>(
    panel: &PlotRegistrationBuild<'a>,
    axis: &AxisRef,
    index: usize,
) -> Result<Cow<'a, crate::coordinates::SecondaryAxis>> {
    let source = panel.source;
    let base = source.get_secondary_axis_spec(axis).ok_or_else(|| {
        Error::Data(
            format!(
                "canvas secondary range group for {axis:?}: panel {} has no such axis",
                panel.scope.id.slot
            )
            .into(),
        )
    })?;
    source.effective_secondary_axis_cow(
        base,
        index,
        panel.scope.numeric_owner.original_facet.as_ref(),
        &panel.scope.local_panel_path(),
    )
}

fn install_secondary(
    panel: &mut PlotRegistrationBuild<'_>,
    axis: &AxisRef,
    independent: Option<(f64, f64)>,
    group: (usize, usize),
) -> Result<()> {
    let entries = &mut panel.shared_secondary_ranges;
    super::reserve_canvas_range_map(entries, 1, "Canvas secondary range entries")?;
    entries.insert(
        axis.clone(),
        crate::orchestrator::assignment::SharedSecondaryRange {
            independent,
            canvas_group: Some(group),
            tick_span: None,
            tick_group: None,
        },
    );
    Ok(())
}

#[derive(Default)]
struct NumericWindow {
    explicit: Option<(f64, f64)>,
    automatic: Option<(f64, f64)>,
}

impl NumericWindow {
    fn declare_primary(
        &mut self,
        panel: &PlotRegistrationBuild<'_>,
        side: usize,
        owner: &mut Option<PanelPath>,
        reference: Option<&crate::units::Unit>,
    ) -> Result<()> {
        let source = panel.source;
        let mut declare =
            |raw: crate::layout::RawWindow, path: PanelPath, unit: Option<&crate::units::Unit>| {
                self.configure(
                    measurements::translate(raw.pair(), unit, reference)?,
                    ["x", "y"][side],
                )
                .map_err(|error| {
                    if let Some(previous) = &owner {
                        return error.with_prefix(&format!("{previous:?} and {path:?}"));
                    }
                    error
                })?;
                owner.get_or_insert(path);
                Ok::<_, Error>(())
            };
        let member = panel.canvas_axes[side].as_ref().expect("declared member");
        let spec = member.local.as_deref().map_or(
            [source.x_axis_spec(), source.y_axis_spec()][side],
            |local| &local.0,
        );
        if let Some(raw) = spec.window {
            if !crate::elements::overlay::plot_axis_domain_kinds(source)[side].is_categorical() {
                declare(raw, panel.scope.panel_path(), spec.effective_unit())?;
            }
        }
        for child in source
            .payload
            .strips
            .iter()
            .flatten()
            .filter(|panel| panel.binding.strip.measurements().contains(&side))
        {
            let (axis, ..) =
                child
                    .child
                    .effective_primary_axis_spec(side, None, &PanelPath::root());
            if let Some(raw) = axis.window {
                declare(
                    raw,
                    panel
                        .scope
                        .panel_path()
                        .marginal(child.binding.strip.region()),
                    axis.effective_unit(),
                )?;
            }
        }
        Ok(())
    }

    fn include(&mut self, range: (f64, f64)) {
        self.automatic = Some(
            self.automatic
                .map_or(range, |prev| (prev.0.min(range.0), prev.1.max(range.1))),
        );
    }

    fn configure(&mut self, window: (f64, f64), axis: &str) -> Result<()> {
        if let Some(previous) = self.explicit {
            if previous != window {
                return Err(Error::Data(format!("canvas {axis}-range group has conflicting explicit windows {previous:?} and {window:?}").into()));
            }
        }
        self.explicit = Some(window);
        Ok(())
    }
}

fn reconcile_primary(
    panels: &mut [PlotRegistrationBuild<'_>],
    group: &RangeGroup<'_>,
    members: &[PlotOccurrenceId],
    ticks: &mut Vec<Arc<CanvasSharedTickGroup>>,
) -> Result<()> {
    let side = usize::from(group.axis == AxisRef::Y);
    let share = group.share;
    let label = ["x", "y"][side];
    let name = ["x-axis", "y-axis"][side];
    let owner = &panels[members[0].slot];
    let first = owner.axes.as_ref().expect("prepared axes");
    let reference = &first.sources()[side];
    let physical = owner.source.payload.axes[side].effective_unit().cloned();
    let temporal = reference.temporal.is_some();
    let exponent = side == 0 && first.logarithmic();
    let mut configured = group.explicit.is_some();
    let mut mixed_space = false;
    let mut unit = crate::orchestrator::registration::SharedUnit::default();
    let mut window = NumericWindow {
        explicit: group.explicit,
        automatic: None,
    };
    for id in members {
        crate::operation::check()?;
        let panel = &panels[id.slot];
        if panel.source.kind() == crate::spec::PlotKind::Drawing
            && panel.policy.linked_axes[side].is_none()
            && !panel.source.drawing_axes_spec().contains(&group.axis)
        {
            return Err(Error::Data(
                format!("canvas {label}-range group requires a declared {name}").into(),
            ));
        }
        let axes = panel.axes.as_ref().expect("prepared axes");
        let spec = axes
            .axis(panel.source, side)
            .authored()
            .expect("primary axis");
        match (reference.categories.as_ref(), axes.categories(side)) {
            (Some(a), Some(b)) => {
                if a.keys != b.keys {
                    return Err(Error::Data(format!("canvas {label}-range group requires identical original categorical keys and order").into()));
                }
                if share == RangeShare::Ticks && a.ticks != b.ticks {
                    return Err(Error::Data(format!("canvas {label}-range group with mode='ticks' requires matching categorical ticks").into()));
                }
                continue;
            }
            (None, None) => {}
            _ => {
                return Err(Error::Data(
                    format!(
                        "canvas {label}-range group cannot mix categorical and continuous axes"
                    )
                    .into(),
                ))
            }
        }
        if temporal {
            // Exact bounds, origins and divisors were pooled before converting observations.
            configured |= spec.temporal_window.is_some();
            continue;
        }
        unit.include(
            spec.format.as_deref(),
            &panel.scope,
            ["shared x", "shared y"][side],
        )?;
        mixed_space |= exponent != (side == 0 && axes.logarithmic());
        if !configured {
            if let Some(seed) = axes.sources()[side].base_seed {
                window.include(measurements::translate(
                    seed.pair(),
                    spec.effective_unit(),
                    physical.as_ref(),
                )?);
            }
        }
    }
    if !configured && !temporal && reference.categories.is_none() && window.automatic.is_none() {
        return Err(Error::Data(format!(
            "canvas {label}-range group at {:?} needs Marginal measurement data or explicit {label}_limits",
            owner.scope.panel_path()
        ).into()));
    }
    // Forest automatic seeds are mathematical exponents; never invent raw
    // endpoints by inverting rounded logs. An authored raw Domain is lossless.
    if mixed_space && (share == RangeShare::Ticks || window.explicit.is_none()) {
        return Err(Error::Data("sharing Forest exponents with raw numeric axes requires an explicit domain and mode='domain'".into()));
    }
    if share == RangeShare::Ticks {
        share_primary_ticks(panels, group, members, side, ticks)?;
    }
    install_primary(
        panels,
        members,
        side,
        &window,
        configured,
        name,
        physical.as_ref(),
    )
}

fn share_primary_ticks(
    panels: &mut [PlotRegistrationBuild<'_>],
    group: &RangeGroup<'_>,
    members: &[PlotOccurrenceId],
    side: usize,
    ticks: &mut Vec<Arc<CanvasSharedTickGroup>>,
) -> Result<()> {
    let label = ["x", "y"][side];
    let context = format!("canvas {label}-range group with mode='ticks'");
    let policy = primary_policy(panels, members, side, &context)?;
    fit::reserve_growth(ticks, 1, "Canvas primary tick groups")?;
    let shared = CanvasSharedTickGroup::new(
        group.axis.clone(),
        super::copy_occurrence_members(&group.members, "Canvas tick group members")?,
        (group.level, group.ordinal),
        policy,
        panels,
    )?;
    for child in &members[group.members.len()..] {
        panels[child.slot]
            .axes
            .as_mut()
            .expect("prepared strip")
            .sources_mut()[side]
            .canvas
            .as_mut()
            .expect("linked measurement member")
            .ticks = Some(Arc::clone(&shared));
    }
    ticks.push(shared);
    Ok(())
}

fn install_primary(
    panels: &mut [PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    side: usize,
    window: &NumericWindow,
    configured: bool,
    name: &str,
    physical: Option<&crate::units::Unit>,
) -> Result<()> {
    for id in members {
        crate::operation::check()?;
        let panel = &mut panels[id.slot];
        let axes = panel.axes.as_mut().expect("prepared axes");
        if let Some(range) = window.explicit.or(window.automatic) {
            let mut range = measurements::translate(
                range,
                physical,
                panel.source.payload.axes[side].effective_unit(),
            )?;
            let base = axes.axis(panel.source, side);
            if side == 0 && axes.logarithmic() {
                if window.explicit.is_some() {
                    range = (
                        crate::numeric::log10(range.0)?,
                        crate::numeric::log10(range.1)?,
                    );
                    if range.0 >= range.1 {
                        return Err(Error::Data(
                            "Forest shared limits must remain distinguishable after transformation"
                                .into(),
                        ));
                    }
                }
            } else {
                base.authored()
                    .expect("primary axis")
                    .scale
                    .validate_range(range, name)?;
            }
            if let Some(exact) = base.exact_ticks() {
                Axis::validate_exact_ticks(&exact, range, name)?;
            }
            axes.sources_mut()[side].base_seed = Some(DisplayExtent {
                lower: range.0,
                upper: range.1,
            });
        }
        axes.sources_mut()[side].base_provenance = if configured {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Shared
        };
    }
    Ok(())
}

fn primary_policy(
    panels: &[PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    side: usize,
    context: &str,
) -> Result<SharedTickPolicy> {
    // A mounted Joint supplies both tick policies. The enclosing Marginal
    // remains the allocation owner, but has no additional axis to draw.
    let producers = || {
        members
            .iter()
            .filter(|id| panels[id.slot].source.payload.joint_panel().is_none())
    };
    let specs = crate::data::source::collect_source(producers().map(|id| {
        let panel = &panels[id.slot];
        Ok(panel
            .axes
            .as_ref()
            .expect("prepared axes")
            .axis(panel.source, side)
            .authored()
            .expect("primary axis"))
    }))?;
    let policy = SharedTickPolicy::resolve_primary(context, &specs)?;
    let zone = |id: &PlotOccurrenceId| {
        panels[id.slot]
            .axes
            .as_ref()
            .expect("prepared axes")
            .sources()[side]
            .temporal
            .as_ref()
            .and_then(|axis| axis.effective_zone(policy.primary().time_generation.as_ref()))
    };
    let first_zone = zone(producers().next().expect("primary tick producer"));
    for (spec, id) in specs.iter().zip(producers()).skip(1) {
        crate::scales::resolve::validate_primary_ticks_compatible(
            ["x", "y"][side],
            specs[0],
            spec,
            first_zone.as_ref(),
            zone(id).as_ref(),
        )?;
    }
    Ok(policy)
}

/// Equal automatic seeds alone are insufficient: independent feedback can
/// separate them on the next pass. Only a shared primary group ties them.
struct ConvertedPrimary<'a> {
    spec: Cow<'a, AuthoredAxisSpec>,
    range: (f64, f64),
    fixed: bool,
    group: Option<usize>,
    exponent: bool,
}

fn converted_primary<'a>(
    panel: &'a PlotRegistrationBuild<'_>,
    side: usize,
    context: &str,
) -> Result<ConvertedPrimary<'a>> {
    let axes = panel.axes.as_ref().expect("prepared axes");
    let base = axes.axis(panel.source, side);
    if base.source.temporal.is_some() || base.source.categories.is_some() {
        return Err(Error::Data(
            format!("{context}: converted sharing requires a numeric primary axis").into(),
        ));
    }
    let member = base.source.canvas.as_ref();
    let spec = match member {
        None => primary_override(panel, side).map(|(spec, _)| Cow::Owned(spec)),
        Some(_) => None,
    }
    .unwrap_or_else(|| Cow::Borrowed(base.authored().expect("primary axis")));
    let window = member.map_or(spec.window, |m| m.window);
    let exponent = side == 0 && axes.logarithmic();
    let range = match window {
        Some(raw) if exponent => (
            crate::numeric::log10(raw.lower)?,
            crate::numeric::log10(raw.upper)?,
        ),
        Some(raw) => raw.pair(),
        None => axes.ranges()[side],
    };
    Ok(ConvertedPrimary {
        spec,
        range,
        fixed: window.is_some(),
        group: member.map(|m| m.ordinal),
        exponent,
    })
}

fn converted_primary_range(
    panels: &[PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    side: usize,
    share: RangeShare,
    context: &str,
) -> Result<(f64, f64)> {
    let first = converted_primary(&panels[members[0].slot], side, context)?;
    let label = ["x", "y"][side];
    for id in &members[1..] {
        crate::operation::check()?;
        let other = converted_primary(&panels[id.slot], side, context)?;
        let common_group = first.group.is_some() && first.group == other.group;
        let other_range = measurements::translate(
            other.range,
            other.spec.effective_unit(),
            first.spec.effective_unit(),
        )?;
        if first.range != other_range || !(common_group || first.fixed && other.fixed) {
            return Err(Error::Data(format!(
                "{context}: converted axes require the same primary {label} window; share the primary {label} axis first or set identical explicit windows"
            ).into()));
        }
        if share == RangeShare::Ticks {
            if first.exponent != other.exponent {
                return Err(Error::Data(
                    format!("{context}: converted ticks require the same primary coordinate space")
                        .into(),
                ));
            }
            crate::scales::resolve::validate_primary_ticks_compatible(
                label,
                &first.spec,
                &other.spec,
                None,
                None,
            )?;
        }
    }
    Ok(first.range)
}

fn reconcile_secondary(
    panels: &mut [PlotRegistrationBuild<'_>],
    group: RangeGroup<'_>,
    ticks: &mut Vec<Arc<CanvasSharedTickGroup>>,
) -> Result<()> {
    let RangeGroup {
        members,
        ref axis,
        secondary: declarations,
        share,
        ordinal,
        level,
        explicit,
        ..
    } = group;
    let AxisRef::Secondary { side, .. } = axis else {
        unreachable!()
    };
    let primary = usize::from(!side.is_horizontal());
    let mut window = NumericWindow {
        explicit,
        automatic: None,
    };
    let context = format!("canvas secondary range group for {axis:?}");
    let first = &declarations[0];
    for (id, sec) in members.iter().zip(&declarations) {
        crate::operation::check()?;
        crate::scales::resolve::validate_secondary_axes_compatible(
            first,
            sec,
            share == RangeShare::Ticks,
        )?;
        if !sec.is_converted() {
            window.include_independent(
                &panels[id.slot],
                axis,
                primary,
                sec,
                first.display_unit(),
                &context,
            )?;
        }
    }
    let range = if let Some(transform) = first.mapping()? {
        let base = converted_primary_range(panels, &members, primary, share, &context)?;
        transform.validate_domain(base, &[])?;
        // Only for initial exact-tick validation. Never install this as an
        // independent range: the projected endpoints can change with feedback.
        transform.converted_range(base)?
    } else {
        window
            .explicit
            .or(window.automatic)
            .expect("nonempty independent group")
    };
    validate_secondary_range(range, &context)?;
    let policy = if share == RangeShare::Ticks {
        let policy = SharedTickPolicy::resolve_secondary(
            &context,
            declarations.iter().map(|sec| sec.get_options()),
        )?;
        validate_secondary_zones(panels, &members, axis, &policy, &context)?;
        Some(policy)
    } else {
        None
    };
    for (id, sec) in members.iter().zip(&declarations) {
        crate::operation::check()?;
        let range = measurements::translate(range, first.display_unit(), sec.display_unit())?;
        let opts = sec.get_options();
        if let Some(temporal) = panels[id.slot].secondary_temporal.get(axis) {
            if let Some(exact) = &opts.temporal_exact_ticks {
                temporal.check_exact_ticks(exact, temporal.exact_bounds(), &context)?;
            }
        } else {
            if matches!(sec.kind(), SecondaryAxisKind::Independent) {
                opts.scale.validate_range(range, "secondary axis")?;
            }
            sec.validate_numeric_ticks(range, &context)?;
        }
        if explicit.is_none() {
            install_secondary(
                &mut panels[id.slot],
                axis,
                (!first.is_converted()).then_some(range),
                (level, ordinal),
            )?;
        }
    }
    if let Some(policy) = policy {
        fit::reserve_growth(ticks, 1, "Canvas secondary tick groups")?;
        ticks.push(CanvasSharedTickGroup::new(
            axis.clone(),
            members,
            (level, ordinal),
            policy,
            panels,
        )?);
    }
    Ok(())
}

fn validate_secondary_zones(
    panels: &[PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    axis: &AxisRef,
    policy: &SharedTickPolicy,
    context: &str,
) -> Result<()> {
    let zone = |id: &PlotOccurrenceId| {
        panels[id.slot]
            .secondary_temporal
            .get(axis)
            .and_then(|temp| temp.effective_zone(policy.secondary().time_generation.as_ref()))
    };
    let reference = zone(&members[0]);
    if members.iter().skip(1).any(|id| zone(id) != reference) {
        return Err(Error::Data(
            format!("{context}: shared ticks require matching temporal display zones").into(),
        ));
    }
    Ok(())
}

fn validate_secondary_range(range: (f64, f64), context: &str) -> Result<()> {
    if !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
        return Err(Error::Data(
            format!("{context}: domain must be finite and strictly ascending").into(),
        ));
    }
    Ok(())
}

impl NumericWindow {
    fn include_independent(
        &mut self,
        panel: &PlotRegistrationBuild<'_>,
        axis: &AxisRef,
        primary: usize,
        sec: &crate::coordinates::SecondaryAxis,
        reference: Option<&crate::units::Unit>,
        context: &str,
    ) -> Result<()> {
        let opts = sec.get_options();
        let fallback = panel.axes.as_ref().expect("prepared axes").ranges()[primary];
        if let Some(temporal) = panel.secondary_temporal.get(axis) {
            if opts.window.is_some()
                || opts.exact_ticks.is_some()
                || opts.inherited_ticks.is_some()
                || opts.scale.is_nonlinear()
                || !opts.generation.is_automatic()
                || opts.format.is_some()
            {
                return Err(Error::Data(
                    format!("{context}: numeric options cannot be used on a temporal axis").into(),
                ));
            }
            self.include(temporal.display_extent()?);
        } else if self.explicit.is_none() {
            let local = panel
                .secondary_auto_ranges
                .get(axis)
                .copied()
                .unwrap_or(fallback);
            self.include(measurements::translate(
                local,
                sec.display_unit(),
                reference,
            )?);
        }
        Ok(())
    }
}
