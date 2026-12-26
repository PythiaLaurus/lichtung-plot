//! Native scientific plot-area inset preparation and measurement.

mod linked;
mod matrix;
mod regional;
pub(crate) mod source;

use std::fmt::Write as _;
use std::sync::Arc;

use self::regional::NativeRegion;
use super::facets::{FacetHost, OwnedFacetPlan};
use super::plan::MeasuredRootContent;
use super::root::PreparedFacetTopology;
use crate::builder::PlotDescription;
use crate::decorations::legend::discrete::scoped::GuideConsumption;
use crate::decorations::plan::{children::ChildPlans, MeasuredPlotPlan};
use crate::decorations::title_block::plan::{RootTitleBlockIntrinsics, RootTitleBlockPlan};
use crate::layout::fit::FitScope;
use crate::layout::kernel::{FeedbackRound, FitKind};
use crate::layout::{
    AddressRole, ComponentAddress, LayoutRect, PixelRect, RootFramePlan, RootSize,
};
use crate::orchestrator::assignment::{
    AssignmentFactory, GuideTrialAssignment, ParentInsets, PlotAllocationInputs,
    PlotMeasureAssignmentFactory, PlotMeasureDimensions,
};
use crate::orchestrator::registration::{
    MarginalStrip, PlotOccurrenceId, PlotRegistration, PlotRegistryBuilder, RowSelection, Scope,
};
use crate::orchestrator::root::{PreparedComposition, Root};
use crate::text::{TextRequestContext, TextService};
use crate::theme::ResolvedTheme;
use crate::Error;

#[derive(Clone, Copy)]
enum ChildArea {
    Inset {
        slot: usize,
        rect: LayoutRect,
        region: Option<NativeRegion>,
    },
    Strip {
        parent: usize,
        strip: MarginalStrip,
    },
    Matrix(matrix::Target),
    UpsetAttribute {
        index: usize,
    },
}

enum PreparedChild {
    Single(PlotOccurrenceId),
    Partition(Box<PreparedComposition>),
}

impl PreparedInsetLevel {
    pub(crate) fn single_id(&self) -> &PlotOccurrenceId {
        let PreparedChild::Single(id) = &self.content else {
            unreachable!("single scientific area")
        };
        id
    }

    pub(crate) fn partition(&self) -> &PreparedComposition {
        let PreparedChild::Partition(grid) = &self.content else {
            unreachable!("registered partition")
        };
        grid
    }

    pub(crate) fn facets(&self) -> Option<&PreparedFacetTopology> {
        match &self.content {
            PreparedChild::Single(_) => None,
            PreparedChild::Partition(grid) => {
                let PreparedComposition::Facets(grid) = grid.as_ref() else {
                    unreachable!("row partition")
                };
                Some(grid)
            }
        }
    }

    pub(crate) fn facets_mut(&mut self) -> Option<&mut PreparedFacetTopology> {
        let PreparedChild::Partition(composition) = &mut self.content else {
            return None;
        };
        let PreparedComposition::Facets(grid) = composition.as_mut() else {
            unreachable!("row partition")
        };
        Some(grid)
    }

    pub(crate) fn slots(&self) -> std::ops::Range<usize> {
        if let Some(grid) = self.facets() {
            grid.plot_slots().expect("occupied partition")
        } else {
            let slot = self.single_id().slot;
            slot..slot + 1
        }
    }
}

/// One prepared scientific child level. Levels live in a flat arena so arbitrarily
/// nested declarations are traversed without recursive ownership.
pub(crate) struct PreparedInsetLevel {
    area: ChildArea,
    content: PreparedChild,
    pub(crate) root_text: RootTitleBlockIntrinsics,
    pub(crate) source_window: Option<crate::coordinates::AxisWindow2D>,
    pub(crate) connectors: bool,
    /// Root trees referenced by a Canvas borrowed axis or GridLines declaration.
    pub(crate) required: bool,
}

/// Occurrence-indexed inset roots shared by prepared and measured roots.
#[derive(Default)]
pub(crate) struct InsetRootIndex {
    by_slot: Vec<Option<Vec<usize>>>,
}

impl InsetRootIndex {
    pub(crate) fn roots_for(&self, id: &PlotOccurrenceId) -> &[usize] {
        self.by_slot
            .get(id.slot)
            .and_then(Option::as_deref)
            .unwrap_or(&[])
    }

    fn insert(&mut self, id: &PlotOccurrenceId, roots: Vec<usize>) -> Result<(), Error> {
        if roots.is_empty() {
            return Ok(());
        }
        crate::operation::check()?;
        let required = id
            .slot
            .checked_add(1)
            .ok_or_else(|| Error::Render("inset occurrence index overflowed".into()))?;
        if required > self.by_slot.len() {
            let additional = required - self.by_slot.len();
            crate::layout::fit::reserve_growth(
                &mut self.by_slot,
                additional,
                "inset occurrence root index",
            )?;
            self.by_slot.resize_with(required, || None);
        }
        self.by_slot[id.slot] = Some(roots);
        Ok(())
    }
}

/// Operation-local prepared inset forest shared by Plot and Canvas roots.
#[derive(Default)]
pub(crate) struct PreparedInsets {
    pub(crate) levels: Vec<PreparedInsetLevel>,
    roots: InsetRootIndex,
}

impl PreparedInsets {
    pub(crate) fn is_empty(&self) -> bool {
        self.levels.is_empty()
    }

    pub(crate) fn roots_for(&self, id: &PlotOccurrenceId) -> &[usize] {
        self.roots.roots_for(id)
    }

    pub(crate) fn linked_children<'a>(
        &'a self,
        parent: &PlotOccurrenceId,
        side: usize,
    ) -> impl Iterator<Item = &'a PlotOccurrenceId> {
        self.roots_for(parent).iter().filter_map(move |&i| {
            let level = &self.levels[i];
            matches!(level.area, ChildArea::Strip { strip, .. } if strip.measurements().contains(&side))
                .then(|| level.single_id())
        })
    }

    // Targeted attachments leave gaps in the original declaration slots.
    pub(crate) fn root_level(&self, id: &PlotOccurrenceId, slot: usize) -> Option<usize> {
        let roots = self.roots_for(id);
        roots
            .binary_search_by_key(&Some(slot), |index| match self.levels[*index].area {
                ChildArea::Inset {
                    slot, region: None, ..
                } => Some(slot),
                ChildArea::Inset {
                    region: Some(_), ..
                }
                | ChildArea::Strip { .. }
                | ChildArea::Matrix(_)
                | ChildArea::UpsetAttribute { .. } => None,
            })
            .ok()
            .map(|i| roots[i])
    }

    // A native region goes directly to a targeted inset. A mounted draw
    // consumes its own level first (including its original local slots).
    pub(crate) fn region_level(
        &self,
        id: &PlotOccurrenceId,
        plots: &[PlotRegistration<'_>],
        region: &crate::layout::PanelStep,
        slot: usize,
    ) -> crate::Result<(usize, bool)> {
        use crate::layout::PanelStep;
        let suffix = [region.try_clone()?, PanelStep::Inset(slot)];
        for &index in self.roots_for(id) {
            crate::operation::check()?;
            let level = &self.levels[index];
            let native = matches!(
                level.area,
                ChildArea::Inset {
                    region: Some(_),
                    ..
                }
            );
            let owner = &plots[level.slots().start].scope.occurrence.declaring_panel;
            if owner
                .steps()
                .ends_with(if native { &suffix } else { &suffix[..1] })
            {
                return Ok((index, native));
            }
        }
        Err(Error::Data(
            format!("no actual inset at {region:?}, slot {slot}").into(),
        ))
    }

    pub(crate) fn require_inset_root(&mut self, root: usize) {
        if let Some(level) = self.levels.get_mut(root) {
            level.required = true;
        }
    }
}

/// One measured inset child root retained in the frozen root plan arena.
pub(crate) struct MeasuredInsetPlan {
    linked: bool,
    pub(crate) native_parent: Option<(crate::layout::PanelPath, PixelRect)>,
    pub(crate) outer: PixelRect,
    pub(crate) content: MeasuredRootContent,
    pub(crate) borrowed_rails: Box<[crate::canvas::plot_rail::PlotRailPlan]>,
    pub(crate) frame: Arc<RootFramePlan>,
    pub(crate) source_mark: Option<source::MeasuredSourceMark>,
    /// (occupied producer ordinal in this frame, measured arena index).
    pub(crate) children: Vec<(usize, usize)>,
}

impl MeasuredInsetPlan {
    fn plot_at(&self, index: usize) -> &Arc<MeasuredPlotPlan> {
        match &self.content {
            MeasuredRootContent::Single { plot, .. } => plot,
            MeasuredRootContent::Facets(grid) => grid.plot_at(index),
            MeasuredRootContent::Table(_) | MeasuredRootContent::Canvas(_) => {
                unreachable!("Plot inset")
            }
        }
    }

    pub(crate) fn plots(
        &self,
    ) -> impl ExactSizeIterator<Item = &Arc<MeasuredPlotPlan>> + DoubleEndedIterator {
        let count = match &self.content {
            MeasuredRootContent::Facets(grid) => grid.plots().len(),
            _ => 1,
        };
        (0..count).map(|index| self.plot_at(index))
    }
}

struct MeasuredInsetsLog {
    parent_slot: usize,
    levels_start: usize,
    previous_roots: Option<Vec<usize>>,
    previous_suppliers: Vec<(
        usize,
        Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>,
    )>,
}

/// Operation-round inset measurement cache shared by Canvas supplier borrowing
/// and the final frozen root plan. Early Canvas trials roll it back by mark.
#[derive(Default)]
pub(crate) struct MeasuredInsets {
    levels: Vec<MeasuredInsetPlan>,
    roots: InsetRootIndex,
    suppliers: Vec<Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>>,
    log: Vec<MeasuredInsetsLog>,
}

impl MeasuredInsets {
    pub(crate) fn mark(&self) -> usize {
        self.log.len()
    }

    pub(crate) fn rollback(&mut self, mark: usize) {
        while self.log.len() > mark {
            let entry = self.log.pop().expect("inset measurement log entry");
            self.levels.truncate(entry.levels_start);
            if entry.parent_slot < self.roots.by_slot.len() {
                self.roots.by_slot[entry.parent_slot] = entry.previous_roots;
            }
            for (slot, previous) in entry.previous_suppliers {
                self.suppliers[slot] = previous;
            }
        }
    }

    pub(crate) fn has_parent(&self, id: &PlotOccurrenceId) -> bool {
        self.roots
            .by_slot
            .get(id.slot)
            .and_then(Option::as_ref)
            .is_some()
    }

    /// A trial may read all captured suppliers, but only finish rails on
    /// the inset trees it added. Earlier levels may already be frozen.
    pub(crate) fn borrowed_trial(
        &mut self,
        mark: usize,
    ) -> (&mut [MeasuredInsetPlan], &[Option<Arc<MeasuredPlotPlan>>]) {
        let start = self
            .log
            .get(mark)
            .map_or(self.levels.len(), |entry| entry.levels_start);
        (&mut self.levels[start..], &self.suppliers)
    }

    pub(crate) fn measure_parent(
        &mut self,
        root: &Root<'_>,
        parent: &MeasuredPlotPlan,
        full_root_size: RootSize,
        round: &mut FeedbackRound,
        cache: &mut ChildPlans,
    ) -> Result<(), Error> {
        let parent_id = &parent.plot_id;
        if self.has_parent(parent_id) {
            return Ok(());
        }
        let prepared_roots = root.inset_roots(parent_id);
        if prepared_roots.is_empty() {
            return Ok(());
        }
        let store_suppliers = root
            .inset_roots(parent_id)
            .iter()
            .any(|&index| root.inset_level(index).required);
        let (mut tree, mut measured_roots) = measure_inset_forest(
            root,
            prepared_roots,
            parent,
            full_root_size,
            round,
            cache,
            store_suppliers,
        )?;
        if tree.is_empty() {
            return Ok(());
        }
        if store_suppliers && self.suppliers.len() < root.plots.len() {
            crate::layout::fit::reserve(
                &mut self.suppliers,
                root.plots.len(),
                "Canvas inset supplier slots",
            )?;
            self.suppliers.resize_with(root.plots.len(), || None);
        }
        let levels_start = self.levels.len();
        let previous_roots = self
            .roots
            .by_slot
            .get(parent_id.slot)
            .cloned()
            .unwrap_or(None);
        let mut previous_suppliers = Vec::new();
        if store_suppliers {
            for plot in tree.iter().flat_map(MeasuredInsetPlan::plots) {
                crate::operation::check()?;
                let slot = plot.plot_id.slot;
                crate::layout::fit::reserve_growth(
                    &mut previous_suppliers,
                    1,
                    "measured inset supplier rollback",
                )?;
                previous_suppliers.push((slot, self.suppliers[slot].clone()));
            }
        }
        for node in &mut tree {
            for (_, child) in &mut node.children {
                *child = child
                    .checked_add(levels_start)
                    .ok_or_else(|| Error::Render("measured inset index overflowed".into()))?;
            }
        }
        for index in &mut measured_roots {
            *index = index
                .checked_add(levels_start)
                .ok_or_else(|| Error::Render("measured inset root index overflowed".into()))?;
        }
        crate::layout::fit::reserve_growth(&mut self.levels, tree.len(), "measured inset levels")?;
        crate::layout::fit::reserve_growth(&mut self.log, 1, "measured inset rollback log")?;
        self.log.push(MeasuredInsetsLog {
            parent_slot: parent_id.slot,
            levels_start,
            previous_roots,
            previous_suppliers,
        });
        let result = {
            for node in tree {
                if store_suppliers {
                    for plot in node.plots() {
                        self.suppliers[plot.plot_id.slot] = Some(Arc::clone(plot));
                    }
                }
                self.levels.push(node);
            }
            self.roots.insert(parent_id, measured_roots)
        };
        if let Err(error) = result {
            self.rollback(self.log.len().saturating_sub(1));
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn into_parts(self) -> (Vec<MeasuredInsetPlan>, InsetRootIndex) {
        (self.levels, self.roots)
    }
}

fn child_render_name(parent: Option<&str>, slot: usize) -> Result<String, Error> {
    let capacity = parent
        .map_or(0, str::len)
        .checked_add(24)
        .ok_or_else(|| Error::Render("inset render scope length overflowed".into()))?;
    let mut name = String::new();
    crate::data::source::reserve_source_string(&mut name, capacity)?;
    if let Some(parent) = parent {
        name.push_str(parent);
        name.push_str("-inset-");
    } else {
        name.push_str("inset-");
    }
    write!(name, "{slot}").expect("admitted inset render scope");
    Ok(name)
}

fn child_appearance(
    source: &PlotDescription,
    parent: &ResolvedTheme,
) -> Result<ResolvedTheme, Error> {
    let mut theme = match source.theme_spec() {
        Some(theme) => {
            let mut resolved = theme.resolve()?;
            resolved.canvas_surface_override = Some(
                parent
                    .canvas_surface_override
                    .unwrap_or(parent.surfaces.canvas_root),
            );
            resolved
        }
        None => parent.clone(),
    };
    // The inset can cover parent marks as well as paper. Only its own
    // opaque panel establishes a background before it is placed.
    theme.panel_underlay = Some(crate::Color::TRANSPARENT);
    theme.text_layouts = source.text_layouts().clone();
    theme.apply_text_defaults(source.kind());
    Ok(theme)
}

fn prepare_child_registration<'src>(
    pending: &PendingInset<'src>,
    address: ComponentAddress,
    render_name: &str,
    appearance: &ResolvedTheme,
    registry: &mut PlotRegistryBuilder<'src>,
    resources: &crate::font::canonical::OperationContext,
) -> Result<PlotOccurrenceId, Error> {
    let source = pending.source;
    let occurrence = &pending.occurrence;
    crate::operation::checkpoint()?;
    source.sizing_request().validate()?;
    let scope = Scope::new(
        source,
        resources,
        0,
        address,
        RowSelection::Full,
        None,
        Some(crate::data::source::copy_source_string(render_name)?),
    )?;
    let policy = crate::orchestrator::registration::PlotScopePolicy::for_source(source, None);
    let id = registry.reserve(
        source,
        scope.address,
        scope.numeric_owner,
        scope.axis_numeric_owner,
        scope.rows,
        scope.render_name,
        policy,
        appearance.clone(),
        resources,
    )?;
    if let ChildArea::Strip { parent, strip } = pending.area {
        for &side in strip.measurements() {
            linked::inherit(registry, parent, id.slot, side)?;
        }
    }
    if let ChildArea::Matrix(target) = pending.area {
        target.configure(&mut registry.panels[id.slot])?;
    }
    let panel = &mut registry.panels[id.slot];
    panel.scope.panel_prefix = occurrence.declaring_panel.clone();
    panel.scope.occurrence = occurrence.clone();
    // The child owns its own registration occurrence (`Scope.id.slot`) rather
    // than borrowing the parent's Canvas cell, numeric owner or shared flag.
    // The per-occurrence key separates identical sibling and nested inset
    // mounts in numeric materialization and formatter caches.
    panel.scope.numeric_owner.canvas_occurrence = Some(id.slot);
    panel.scope.axis_numeric_owner.canvas_occurrence = Some(id.slot);
    let composition = PreparedComposition::Single {
        plot_id: id.clone(),
    };
    crate::orchestrator::scientific_overlay::unify_plot_temporal_axes(
        &mut registry.panels[id.slot..=id.slot],
        &composition,
        None,
    )?;
    {
        let panel = &mut registry.panels[id.slot];
        let local_panel = panel.scope.local_panel_path();
        // Only the child's own declarations participate; its axis links and
        // the enclosing frame's training belong to other scopes.
        let reconciled = crate::plots::shared_x::prepared::reconcile_independent_scales(
            source,
            &panel.appearance,
            id.slot,
        )?;
        panel.scope.scales =
            crate::orchestrator::registration::EffectiveScaleOverrides::from_reconciled(
                &reconciled,
                id.slot,
                &local_panel,
                source,
            );
        panel.scope.scales.install_local_continuous(
            source,
            &panel.appearance,
            Some(&panel.appearance),
        )?;
        crate::orchestrator::scientific_overlay::prepare_panel_scientific_overlays(
            panel, resources,
        )?;
        crate::orchestrator::scientific_overlay::populate_secondary_auto_ranges(
            std::slice::from_mut(panel),
        )?;
        if matches!(pending.area, ChildArea::Strip { .. } | ChildArea::Matrix(_)) {
            crate::plots::shared_x::prepared::prepare_single_plot_axes(panel, resources)?;
        } else {
            crate::plots::shared_x::prepare_single_plot_panel(panel, resources)?;
        }
    }
    crate::layout::interior::guide::prepare_discrete_guides(
        source,
        &mut registry.panels[id.slot..=id.slot],
        resources,
        None,
        None,
    )?;
    Ok(id)
}

struct PendingInset<'a> {
    area: ChildArea,
    source: &'a PlotDescription,
    source_window: Option<crate::coordinates::AxisWindow2D>,
    connectors: bool,
    occurrence: crate::elements::OccurrenceIdentity,
    parent_address: ComponentAddress,
    parent_appearance: ResolvedTheme,
    parent_render_name: Option<String>,
}

impl PendingInset<'_> {
    fn address(&self) -> Result<(ComponentAddress, String), Error> {
        Ok(match self.area {
            ChildArea::Inset { slot, .. } => {
                let ordinal = u32::try_from(slot)
                    .map_err(|_| Error::Render("inset declaration slot overflowed".into()))?;
                (
                    self.parent_address.child(AddressRole::Inset, ordinal)?,
                    child_render_name(self.parent_render_name.as_deref(), slot)?,
                )
            }
            ChildArea::Matrix(target) => target.address(self)?,
            ChildArea::Strip { strip, .. } => {
                let (role, suffix) = match strip {
                    MarginalStrip::Top => (AddressRole::MarginalTop, "marginal-top"),
                    MarginalStrip::Right => (AddressRole::MarginalRight, "marginal-right"),
                    MarginalStrip::Joint => (AddressRole::MarginalCentral, "marginal-joint"),
                };
                (
                    self.parent_address.child(role, 0)?,
                    self.parent_render_name
                        .as_deref()
                        .map_or_else(|| suffix.to_owned(), |name| format!("{name}-{suffix}")),
                )
            }
            ChildArea::UpsetAttribute { index, .. } => {
                let ordinal = u32::try_from(index)
                    .map_err(|_| Error::Render("upset attribute index overflowed".into()))?;
                let suffix = format!("upset-attribute-{index}");
                (
                    self.parent_address
                        .child(AddressRole::SpecializedInterior, ordinal)?,
                    self.parent_render_name
                        .as_deref()
                        .map_or(suffix.clone(), |name| format!("{name}-{suffix}")),
                )
            }
        })
    }
}

fn pending_children<'src>(
    parent_slot: usize,
    registry: &PlotRegistryBuilder<'src>,
) -> Result<Vec<PendingInset<'src>>, Error> {
    let parent = &registry.panels[parent_slot];
    if !parent.source.has_scientific_children() {
        return Ok(Vec::new());
    }
    let mut occurrence = parent.scope.occurrence.clone();
    let cell = parent
        .scope
        .numeric_owner
        .original_facet
        .as_ref()
        .filter(|_| parent.source.has_facets());
    if let Some(key) = cell {
        occurrence = occurrence.facet_parent(key, parent.source)?;
    }
    let mut stack = matrix::pending(parent_slot, registry, &occurrence)?;
    for panel in parent.source.payload.strips.iter().rev().flatten() {
        crate::layout::fit::reserve_growth(&mut stack, 1, "Marginal strip")?;
        stack.push(PendingInset {
            area: ChildArea::Strip {
                strip: panel.binding.strip,
                parent: parent_slot,
            },
            source: &panel.child,
            source_window: None,
            connectors: false,
            occurrence: occurrence.marginal_strip(panel)?,
            parent_address: parent.scope.address.clone(),
            parent_appearance: parent.appearance.clone(),
            parent_render_name: parent.scope.render_name.clone(),
        });
    }
    for panel in parent.source.payload.upset_attributes.iter().rev() {
        crate::layout::fit::reserve_growth(&mut stack, 1, "UpSet attribute panel")?;
        stack.push(PendingInset {
            area: ChildArea::UpsetAttribute {
                index: panel.binding.index,
            },
            source: &panel.child,
            source_window: None,
            connectors: false,
            occurrence: occurrence.upset_attribute(panel)?,
            parent_address: parent.scope.address.clone(),
            parent_appearance: parent.appearance.clone(),
            parent_render_name: parent.scope.render_name.clone(),
        });
    }
    regional::pending(parent_slot, registry, &occurrence, &mut stack)?;
    for inset in parent.source.insets_spec().iter().rev() {
        let slot = inset.slot;
        crate::operation::check()?;
        let Some(source) = inset.child_at(cell) else {
            continue;
        };
        crate::layout::fit::reserve_growth(&mut stack, 1, "targeted inset children")?;
        stack.push(PendingInset {
            area: ChildArea::Inset {
                slot,
                rect: inset.rect,
                region: None,
            },
            source,
            source_window: inset.source_window.clone(),
            connectors: inset.connectors,
            occurrence: occurrence.inset_child(slot, &inset.identity)?,
            parent_address: parent.scope.address.clone(),
            parent_appearance: parent.appearance.clone(),
            parent_render_name: parent.scope.render_name.clone(),
        });
    }
    Ok(stack)
}

fn prepare_partition<'src>(
    pending: &PendingInset<'src>,
    mount: FacetHost<'_>,
    appearance: &ResolvedTheme,
    registry: &mut PlotRegistryBuilder<'src>,
    resources: &crate::font::canonical::OperationContext,
) -> Result<PreparedChild, Error> {
    let source = pending.source;
    source.sizing_request().validate()?;
    source.configured_source_rows()?;
    let start = registry.panels.len();
    let mut composition = Box::new(PreparedComposition::Facets(super::prepare_facet_scopes(
        source, registry, appearance, resources, mount,
    )?));
    let panels = &mut registry.panels[start..];
    crate::plots::shared_x::prepared::prepare_independent(
        source,
        panels,
        &composition,
        resources,
        appearance,
    )?;
    let PreparedComposition::Facets(grid) = composition.as_mut() else {
        unreachable!("row partition")
    };
    grid.parent_guide = super::prepare_discrete_guide(source, appearance, panels, resources)?
        .descriptor
        .map(|descriptor| {
            crate::decorations::legend::discrete::GuideSlot::new(
                descriptor,
                &grid.address,
                source.legend_position_spec(),
            )
        })
        .transpose()?;
    Ok(PreparedChild::Partition(composition))
}

pub(crate) fn prepare_children(
    parent_slot: usize,
    registry: &mut PlotRegistryBuilder<'_>,
    resources: &crate::font::canonical::OperationContext,
    insets: &mut PreparedInsets,
) -> Result<(), Error> {
    // One stack frame per active owner. Register descendants in paint order
    // and finish each owner's shared measurements after its actual children.
    let mut stack = Vec::new();
    crate::data::source::reserve_source(&mut stack, 1)?;
    stack.push((
        parent_slot,
        pending_children(parent_slot, registry)?,
        Vec::new(),
    ));
    while let Some((parent, pending, roots)) = stack.last_mut() {
        crate::operation::check()?;
        let Some(pending) = pending.pop() else {
            let id = registry.panels[*parent].scope.id.clone();
            insets.roots.insert(&id, std::mem::take(roots))?;
            matrix::finish(registry, *parent, resources)?;
            if registry.panels[*parent].source.payload.has_mounted_strips() {
                linked::reconcile(registry, insets, &id, resources)?;
            }
            stack.pop();
            continue;
        };
        let appearance = child_appearance(pending.source, &pending.parent_appearance)?;
        let (address, render_name) = pending.address()?;
        let start = registry.panels.len();
        let content = if pending.source.has_facets() {
            prepare_partition(
                &pending,
                FacetHost::Inset {
                    level: insets.levels.len(),
                    address: &address,
                    occurrence: &pending.occurrence,
                    name: &render_name,
                },
                &appearance,
                registry,
                resources,
            )?
        } else {
            let id = prepare_child_registration(
                &pending,
                address,
                &render_name,
                &appearance,
                registry,
                resources,
            )
            .map_err(|error| match pending.area {
                ChildArea::Strip { strip, .. } => error.with_prefix(strip.name()),
                ChildArea::Matrix(_) => {
                    error.with_prefix(&format!("matrix {:?}", pending.occurrence.declaring_panel))
                }
                ChildArea::UpsetAttribute { index, .. } => {
                    error.with_prefix(&format!("upset.attribute_panel[{index}]"))
                }
                ChildArea::Inset { .. } => error,
            })?;
            if let ChildArea::Matrix(target) = pending.area {
                target.link(registry, id.slot)?;
            }
            PreparedChild::Single(id)
        };
        crate::layout::fit::reserve_growth(roots, 1, "prepared inset roots")?;
        roots.push(insets.levels.len());
        crate::layout::fit::reserve_growth(&mut insets.levels, 1, "prepared inset levels")?;
        insets.levels.push(PreparedInsetLevel {
            area: pending.area,
            content,
            root_text: RootTitleBlockIntrinsics::default(),
            source_window: pending.source_window,
            connectors: pending.connectors,
            required: false,
        });
        for slot in (start..registry.panels.len()).rev() {
            crate::operation::check()?;
            let children = pending_children(slot, registry)?;
            if !children.is_empty() {
                crate::layout::fit::reserve_growth(&mut stack, 1, "prepared inset stack")?;
                stack.push((slot, children, Vec::new()));
            }
        }
    }
    Ok(())
}

pub(crate) fn append_text_requirements(
    insets: &PreparedInsets,
    plots: &[PlotRegistration<'_>],
    plot_intrinsics: &[(PlotOccurrenceId, crate::orchestrator::root::PlotIntrinsics)],
    text: &TextService,
    requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
    stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> Result<(), Error> {
    for level in &insets.levels {
        crate::operation::checkpoint()?;
        if let Some(grid) = level.facets() {
            grid.append_mounted_requirements(plots, plot_intrinsics, text, requirements, stage)?;
            continue;
        }
        let slot = level.single_id().slot;
        let registered = plots
            .get(slot)
            .filter(|plot| plot.scope.id == *level.single_id())
            .ok_or_else(|| Error::Render("prepared inset occurrence missing".into()))?;
        let intrinsic = plot_intrinsics
            .get(slot)
            .filter(|(id, _)| id == level.single_id())
            .map(|(_, intrinsic)| intrinsic)
            .ok_or_else(|| Error::Render("prepared plot intrinsic scope missing".into()))?;
        let rails = intrinsic.rail_set().ok_or_else(|| {
            Error::Render("Plot component rail declarations were not prepared".into())
        })?;
        let request = TextRequestContext::new(&registered.appearance, text);
        let slice = std::slice::from_ref(registered);
        crate::layout::PreparedTextRequirement::append_plot(
            Some(slice),
            registered.guide.descriptor.as_ref(),
            requirements,
            registered.source,
            registered.kind(),
            &request,
            &registered.scope.address,
            true,
            true,
            true,
            Some(&mut *stage),
            Some((rails, plots)),
        )?;
        crate::layout::PreparedTextRequirement::append_preference_metrics(
            requirements,
            &request,
            &registered.scope.address,
            stage,
        )?;
    }
    Ok(())
}

pub(crate) fn prepare_root_text_intrinsics(
    insets: &mut PreparedInsets,
    plots: &[PlotRegistration<'_>],
    plot_intrinsics: &[(PlotOccurrenceId, crate::orchestrator::root::PlotIntrinsics)],
    text: &TextService,
    operation: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    for level in &mut insets.levels {
        if level.facets().is_some() {
            continue;
        }
        let slot = level.single_id().slot;
        let registered = plots
            .get(slot)
            .filter(|plot| plot.scope.id == *level.single_id())
            .ok_or_else(|| Error::Render("prepared inset occurrence missing".into()))?;
        let request = TextRequestContext::new(&registered.appearance, text);
        level.root_text = RootTitleBlockPlan::intrinsic_widths(
            &request,
            registered.source.prose(),
            registered.scope.render_name.as_deref(),
        )?;
        if let ChildArea::Strip { parent, strip } = level.area {
            linked::prepare_minimum(
                strip,
                &plots[parent],
                registered,
                &plot_intrinsics[slot].1,
                level.root_text,
                &request,
                operation,
            )?;
        }
    }
    matrix::prepare_intrinsics(insets, plots, plot_intrinsics, text, operation)
}

pub(crate) fn prepare_plot_intrinsics_for_insets(
    insets: &PreparedInsets,
    plots: &[PlotRegistration<'_>],
    plot_intrinsics: &[(PlotOccurrenceId, crate::orchestrator::root::PlotIntrinsics)],
    text: &TextService,
    operation: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    for slot in insets.levels.iter().flat_map(PreparedInsetLevel::slots) {
        crate::operation::check()?;
        let registered = &plots[slot];
        let intrinsic = &plot_intrinsics[slot].1;
        let request = TextRequestContext::new(&registered.appearance, text);
        let inputs = crate::orchestrator::root::PlotIntrinsicInputs {
            registered,
            request,
            operation,
            diagnostic_scope: registered.scope.render_name.as_deref(),
            y_visible: registered.policy.axis_text.tick_labels[1],
        };
        crate::orchestrator::root::prepare_plot_rail_intrinsics(intrinsic, plots, &inputs)?;
        if registered.axes.coordinate().is_none() {
            continue;
        }
        crate::orchestrator::root::prepare_plot_intrinsics(intrinsic, &inputs)?;
    }
    Ok(())
}

fn inset_target_outer(parent_area: PixelRect, rect: LayoutRect) -> Result<PixelRect, Error> {
    let (left, top, width, height) = if rect.is_fraction() {
        (
            rect.left() * parent_area.width(),
            rect.top() * parent_area.height(),
            rect.width() * parent_area.width(),
            rect.height() * parent_area.height(),
        )
    } else {
        (rect.left(), rect.top(), rect.width(), rect.height())
    };
    let x0 = parent_area.x0 + left;
    let x1 = x0 + width;
    let y1 = parent_area.y1 - top;
    let y0 = y1 - height;
    if ![x0, x1, y0, y1].into_iter().all(f64::is_finite)
        || width <= 0.0
        || height <= 0.0
        || x0 >= x1
        || y0 >= y1
    {
        return Err(Error::Data(
            "inset rectangle produces an invalid or empty target frame".into(),
        ));
    }
    let outer = PixelRect::new(x0, x1, y0, y1);
    if clip_for_inset(outer, parent_area).is_none() {
        return Err(Error::Data(
            "inset rectangle lies outside its parent plotting area".into(),
        ));
    }
    Ok(outer)
}

pub(crate) fn clip_for_inset(outer: PixelRect, parent_area: PixelRect) -> Option<PixelRect> {
    let clip = PixelRect::new(
        outer.x0.max(parent_area.x0),
        outer.x1.min(parent_area.x1),
        outer.y0.max(parent_area.y0),
        outer.y1.min(parent_area.y1),
    );
    (clip.x0 < clip.x1 && clip.y0 < clip.y1).then_some(clip)
}

struct InsetRenderWork {
    finish: bool,
    index: usize,
    clip: PixelRect,
    parent_id: PlotOccurrenceId,
    source_clip: Option<PixelRect>,
}

fn paint_source_mark(
    root: &Root<'_>,
    parent_id: &PlotOccurrenceId,
    mark: &source::MeasuredSourceMark,
    native: Option<&crate::layout::PanelPath>,
    clip: PixelRect,
    backend: &mut dyn crate::render::backend::Backend,
) -> Result<(), Error> {
    let parent = root.plot(parent_id)?;
    let owner = native.cloned().unwrap_or_else(|| parent.scope.panel_path());
    let strokes = parent.appearance.marks().get_strokes();
    let frame_style = strokes
        .get_references()
        .get_point_interval_reference()
        .backend_style();
    let connector_style = strokes
        .get_connectors()
        .get_dumbbell_connector()
        .backend_style();
    let mut clipped = crate::canvas::FreePanelBackend::new(backend, clip);
    crate::render::backend::with_paint(
        &mut clipped,
        &owner,
        crate::layout::PaintRole::Annotation,
        None,
        |backend| {
            for segment in &mark.frame {
                backend.draw_line(segment, &frame_style)?;
            }
            for segment in &mark.connectors {
                backend.draw_line(segment, &connector_style)?;
            }
            Ok(())
        },
    )
}

impl MeasuredInsetPlan {
    fn has_connectors(&self, root: &Root<'_>) -> Result<bool, Error> {
        let owner = root.plot(&self.plot_at(0).plot_id)?;
        Ok(owner
            .source
            .floating_components_spec()
            .iter()
            .any(|f| f.placement.get_connector().is_some()))
    }

    fn render(
        &self,
        root: &Root<'_>,
        clip: PixelRect,
        placements: &crate::canvas::CanvasPlacementContext<'_>,
        backend: &mut dyn crate::render::backend::Backend,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<(), Error> {
        use crate::render::backend::{with_paint, SurfaceRole};
        match &self.content {
            MeasuredRootContent::Single { plot, legend } => {
                let registered = root.plot(&plot.plot_id)?;
                let mut clipped =
                    crate::canvas::FreePanelBackend::scoped(backend, &plot.panel_path, clip)?;
                super::lifecycle::render_single_plot_owned(
                    registered.source,
                    registered.kind(),
                    plot,
                    &self.borrowed_rails,
                    legend.as_ref(),
                    &self.frame,
                    &plot.panel_path,
                    placements,
                    &mut clipped,
                    picking,
                )
            }
            MeasuredRootContent::Facets(grid) => {
                let topology = grid.inset_topology(root)?;
                let registered = root.plot(&topology.shared_titles_from)?;
                let owner = &topology.owner;
                let mut clipped = crate::canvas::FreePanelBackend::scoped(backend, owner, clip)?;
                clipped.layer_prefix = Some(format!("inset-{}-", topology.shared_titles_from.slot));
                with_paint(
                    &mut clipped,
                    owner,
                    crate::layout::PaintRole::PanelSurface,
                    None,
                    |backend| {
                        backend.draw_surface(
                            self.outer,
                            topology.appearance.surfaces.canvas_root,
                            SurfaceRole::InlinePanel,
                        )
                    },
                )?;
                grid.render_frame(registered.source, &self.frame, &mut clipped)?;
                for plot in grid.plots() {
                    crate::operation::check()?;
                    placements.defer_plot(registered.source, plot, &mut clipped)?;
                }
                Ok(())
            }
            MeasuredRootContent::Table(_) | MeasuredRootContent::Canvas(_) => {
                unreachable!("Plot inset")
            }
        }
    }
}

pub(crate) fn render_parent_insets(
    root: &Root<'_>,
    plan: &crate::orchestrator::plan::MeasuredOwnedPlan,
    parent_id: &PlotOccurrenceId,
    parent_plot_area: PixelRect,
    placement_context: &crate::canvas::CanvasPlacementContext<'_>,
    backend: &mut dyn crate::render::backend::Backend,
    picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
) -> Result<(), Error> {
    let roots = plan.inset_roots_for(parent_id);
    if roots.is_empty() {
        return Ok(());
    }
    let mut stack: Vec<InsetRenderWork> = Vec::new();
    crate::data::source::reserve_source(&mut stack, roots.len())?;
    for &index in roots.iter().rev() {
        crate::operation::check()?;
        let node = plan.inset_plan(index);
        let parent_plot_area = node
            .native_parent
            .as_ref()
            .map_or(parent_plot_area, |p| p.1);
        let clip = if node.linked {
            node.outer
        } else {
            clip_for_inset(node.outer, parent_plot_area).ok_or_else(|| {
                Error::Render("measured inset clip lies outside its parent plotting area".into())
            })?
        };
        stack.push(InsetRenderWork {
            finish: false,
            index,
            clip,
            parent_id: parent_id.clone(),
            source_clip: Some(parent_plot_area),
        });
    }
    while let Some(work) = stack.pop() {
        crate::operation::checkpoint()?;
        let node = plan.inset_plan(work.index);
        if work.finish {
            let mut clipped = crate::canvas::FreePanelBackend::new(backend, work.clip);
            placement_context.defer_plot_connectors(
                root,
                &node.plot_at(0).plot_id,
                node.frame.panel_box,
                &mut clipped,
            )?;
            continue;
        }
        if let Some(mark) = node.source_mark.as_ref() {
            if let Some(source_clip) = work.source_clip {
                paint_source_mark(
                    root,
                    &work.parent_id,
                    mark,
                    node.native_parent.as_ref().map(|p| &p.0),
                    source_clip,
                    backend,
                )?;
            }
        }
        node.render(root, work.clip, placement_context, backend, picking)?;
        // The layout owner paints its links after all descendants. Retain
        // the complete inherited clip through the iterative postorder pass.
        if node.has_connectors(root)? {
            crate::layout::fit::reserve_growth(&mut stack, 1, "inset connector traversal")?;
            stack.push(InsetRenderWork {
                finish: true,
                ..work
            });
        }
        if !node.children.is_empty() {
            crate::layout::fit::reserve_growth(
                &mut stack,
                node.children.len(),
                "inset render traversal stack",
            )?;
        }
        for &(producer, child) in node.children.iter().rev() {
            let plot = node.plot_at(producer);
            crate::operation::check()?;
            let child_node = plan.inset_plan(child);
            let source_area = child_node
                .native_parent
                .as_ref()
                .map_or_else(|| plot.result.layout.projection.panel_box(), |p| p.1);
            let child_source_clip = clip_for_inset(source_area, work.clip);
            // Linked tracks can extend outside the central plotting area.
            // Both kinds still inherit the complete ancestor clip.
            let bounds = if child_node.linked {
                Some(work.clip)
            } else {
                child_source_clip
            };
            let Some(clip) = bounds.and_then(|area| clip_for_inset(child_node.outer, area)) else {
                continue;
            };
            stack.push(InsetRenderWork {
                finish: false,
                index: child,
                clip,
                parent_id: plot.plot_id.clone(),
                source_clip: child_source_clip,
            });
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one inset root measurement preserves the full single-plot frame, guide and legend lifecycle"
)]
fn measure_child(
    root: &Root<'_>,
    prepared: &PreparedInsetLevel,
    parent: &MeasuredPlotPlan,
    full_root_size: RootSize,
    round: &mut FeedbackRound,
) -> Result<MeasuredInsetPlan, Error> {
    crate::operation::checkpoint()?;
    let plot_id = prepared.single_id();
    let root_text = prepared.root_text;
    let registered = root.plot(plot_id)?;
    let source = registered.source;
    let kind = source.kind();
    let outer = match prepared.area {
        ChildArea::Inset { rect, region, .. } => {
            inset_target_outer(regional::parent_area(parent, region)?, rect)?
        }
        ChildArea::Matrix(target) => target.outer(registered, parent, round)?,
        ChildArea::Strip { strip, .. } => linked::outer(strip, registered, parent, round)?,
        ChildArea::UpsetAttribute { index, .. } => *parent
            .result
            .upset_attribute_rects
            .get(index)
            .ok_or_else(|| {
                Error::Render(format!("missing measured UpSet attribute rect {index}").into())
            })?,
    };
    let target_size = RootSize::new(outer.width(), outer.height());
    target_size.dimensions()?;
    let intrinsic = root.plot_intrinsic(plot_id)?;
    let request = TextRequestContext::new(&registered.appearance, &root.text);
    let fit_scope = FitScope::new(
        &registered.scope.address,
        round.attempt_ordinal(&registered.scope.address),
    );
    root_text
        .check_width(
            registered.appearance.root_inner_width(outer.width())?,
            &fit_scope,
        )
        .map_err(crate::layout::fit::PlanError::into_error)?;
    let body_minimum = crate::layout::interior::intrinsic_body_minimum(
        registered,
        crate::builder::RootFrameDomainInput::Prepared,
        intrinsic,
        &root.operation,
        &request,
    )?;
    let minimum = crate::layout::rail::envelope(intrinsic.rail_set())?.hard(body_minimum);
    let alignments = crate::decorations::title_block::plan::RootAlignments::resolve(
        &request,
        source.prose_alignments(),
        [None; 2],
    );
    let mut frame = RootFramePlan::measure_in(
        outer,
        &request,
        source.prose(),
        alignments,
        minimum,
        &fit_scope,
    )
    .map_err(crate::layout::fit::PlanError::into_error)?;
    let issuer = AssignmentFactory {
        identity: &root.identity,
        next_candidate: &root.next_candidate,
        original_request: source.sizing_request(),
    };
    let root_assignment = issuer.assign(full_root_size);
    let composition = PreparedComposition::Single {
        plot_id: plot_id.clone(),
    };
    let factory = PlotMeasureAssignmentFactory {
        issuer,
        root: &root_assignment,
        registered,
        text: &root.text,
        canvas: None,
        operation: &root.operation,
        intrinsic,
        registrations: &root.plots,
        composition: &composition,
    };
    let cell = frame.panel_box;
    let dimensions = PlotMeasureDimensions {
        canvas: full_root_size,
        output_override: Some(full_root_size),
    };
    let mut entry = factory.assign(
        PlotAllocationInputs {
            dimensions,
            cell,
            frame: cell,
            body: cell,
            axis_label_width: cell.width(),
            content_height: false,
            fill_content_height: false,
            content_preference: None,
            insets: ParentInsets::consumed(round, &registered.scope.address),
            guide: GuideTrialAssignment {
                edge: source.legend_position_spec(),
                compact: false,
                allocation: None,
            },
        },
        round,
        None,
    )?;
    if let ChildArea::Strip { strip, .. } = prepared.area {
        linked::assign(strip, parent, &mut entry)?;
    } else if let ChildArea::Matrix(target) = prepared.area {
        target.assign(parent, &mut entry);
    }
    crate::orchestrator::validate_interior_preparation(registered)?;
    let discrete_guide = if registered.policy.discrete_guide_use
        != crate::decorations::legend::discrete::scoped::GuideUse::Local
        || kind == crate::spec::PlotKind::Matrix
    {
        None
    } else {
        crate::orchestrator::registration::guide_descriptor(Some(registered))?
            .map(|descriptor| {
                crate::decorations::legend::discrete::GuideSlot::new(
                    descriptor,
                    &registered.scope.address,
                    source.legend_position_spec(),
                )
            })
            .transpose()?
    };
    let guides = GuideConsumption {
        use_kind: crate::orchestrator::registration::discrete_guide_use(source, Some(registered)),
        local_guide: discrete_guide.as_ref(),
        dependencies: &[],
    };
    let panel_plan = match crate::decorations::plan::plan_plot(
        &factory,
        entry,
        crate::decorations::plan::LegendRole::Panel,
        guides,
        &fit_scope,
        round,
    )? {
        crate::layout::fit::FitOutcome::Measured(plan) => plan,
        crate::layout::fit::FitOutcome::Miss(failure) => return Err(failure.into_error()),
    };
    if panel_plan.result.axes.is_some()
        && !matches!(
            kind,
            crate::spec::PlotKind::Matrix | crate::spec::PlotKind::Marginal
        )
    {
        frame
            .root_text
            .center_on_axes(panel_plan.result.layout.projection.panel_box())?;
    }
    round.observe_canvas(&frame)?;
    let legend = panel_plan
        .legend
        .as_ref()
        .map(|resolved| {
            let draw = resolved.legend.select(resolved.bounds)?;
            let mut geometry = crate::render::geometry::GeometrySnapshot::new();
            draw.geometry(&mut geometry)?;
            geometry.observe_feedback(round)?;
            let role = crate::decorations::legend::address_role(source.legend_position_spec());
            let failure_scope = FitScope::new(&registered.scope.address, 0).child(role, 0)?;
            if geometry.bounds().iter().any(|ink| {
                ink.left < outer.x0
                    || ink.right > outer.x1
                    || ink.bottom < outer.y0
                    || ink.top > outer.y1
            }) {
                round.record_failure(failure_scope.failure(
                    FitKind::LegendOrGuide,
                    "selected inset legend ink exceeds its target frame",
                ))?;
            }
            let mut layer = String::new();
            let length = registered
                .scope
                .render_name
                .as_ref()
                .map_or(Some(6), |scope| scope.len().checked_add(7))
                .ok_or_else(|| Error::Render("inset legend layer length overflow".into()))?;
            crate::data::source::reserve_source_string(&mut layer, length)?;
            if let Some(scope) = &registered.scope.render_name {
                layer.push_str(scope);
                layer.push('-');
            }
            layer.push_str("legend");
            Ok::<_, Error>((layer, draw))
        })
        .transpose()?;
    if let ChildArea::Strip { strip, .. } = prepared.area {
        linked::align(strip, root, parent, registered, &panel_plan, outer, round)?;
    } else if let ChildArea::Matrix(target) = prepared.area {
        target.align(parent, registered, &panel_plan, outer, round)?;
    }
    Ok(MeasuredInsetPlan {
        linked: !matches!(prepared.area, ChildArea::Inset { .. }),
        outer,
        content: MeasuredRootContent::Single {
            plot: panel_plan,
            legend,
        },
        borrowed_rails: Box::default(),
        frame: frame.into_shared(),
        native_parent: None,
        source_mark: None,
        children: Vec::new(),
    })
}

fn measure_partition(
    root: &Root<'_>,
    grid: &PreparedFacetTopology,
    outer: PixelRect,
    full_root_size: RootSize,
    round: &mut FeedbackRound,
    cache: &mut ChildPlans,
    deferred: bool,
) -> Result<MeasuredInsetPlan, Error> {
    let source = root.plot(&grid.shared_titles_from)?.source;
    let request = TextRequestContext::new(&grid.appearance, &root.text);
    let assignment = root.assignment_factory().assign(full_root_size);
    let mut plan = OwnedFacetPlan::measure(
        source,
        root,
        grid,
        assignment,
        &request,
        round,
        cache,
        false,
        Some(outer),
    )
    .map_err(crate::layout::fit::PlanError::into_error)?;
    if !deferred {
        let MeasuredRootContent::Facets(grid) = &mut plan.content else {
            unreachable!("row partition")
        };
        grid.finish_local(root, round, false)
            .map_err(crate::layout::fit::PlanError::into_error)?;
    }
    Ok(MeasuredInsetPlan {
        linked: false,
        outer,
        content: plan.content,
        borrowed_rails: Box::default(),
        frame: plan.frame,
        native_parent: None,
        source_mark: None,
        children: Vec::new(),
    })
}

struct MeasuredInsetWork {
    index: usize,
    parent_measured: Option<(usize, usize)>,
}

fn measure_inset_forest(
    root: &Root<'_>,
    prepared_roots: &[usize],
    parent: &MeasuredPlotPlan,
    full_root_size: RootSize,
    round: &mut FeedbackRound,
    cache: &mut ChildPlans,
    deferred: bool,
) -> Result<(Vec<MeasuredInsetPlan>, Vec<usize>), Error> {
    let mut levels: Vec<MeasuredInsetPlan> = Vec::new();
    let mut measured_roots = Vec::new();
    crate::data::source::reserve_source(&mut measured_roots, prepared_roots.len())?;
    let mut stack: Vec<MeasuredInsetWork> = Vec::new();
    crate::data::source::reserve_source(&mut stack, prepared_roots.len())?;
    for &index in prepared_roots.iter().rev() {
        stack.push(MeasuredInsetWork {
            index,
            parent_measured: None,
        });
    }
    while let Some(work) = stack.pop() {
        crate::operation::check()?;
        let prepared = root.inset_level(work.index);
        let parent_plot = match work.parent_measured {
            Some((index, producer)) => levels[index].plot_at(producer).as_ref(),
            None => parent,
        };
        let mut node = if let Some(grid) = prepared.facets() {
            let ChildArea::Inset { rect, region, .. } = prepared.area else {
                unreachable!("partition mount")
            };
            let outer = inset_target_outer(regional::parent_area(parent_plot, region)?, rect)?;
            measure_partition(root, grid, outer, full_root_size, round, cache, deferred)?
        } else {
            measure_child(root, prepared, parent_plot, full_root_size, round)?
        };
        if let ChildArea::Inset { region, .. } = prepared.area {
            if region.is_some() {
                let owner = node
                    .plots()
                    .next()
                    .expect("occupied inset")
                    .panel_path
                    .steps();
                let path = crate::layout::PanelPath::from_steps(
                    &owner[..=parent_plot.panel_path.steps().len()],
                );
                node.native_parent = Some((path, regional::parent_area(parent_plot, region)?));
            }
            node.source_mark = source::measure_source_mark(
                root,
                parent_plot,
                region,
                prepared.source_window.as_ref(),
                prepared.connectors,
                match &node.content {
                    MeasuredRootContent::Single { plot, .. } => Some(plot),
                    _ => None,
                },
                node.outer,
            )?;
        }
        let index = levels.len();
        for (producer, plot) in node.plots().enumerate().rev() {
            crate::operation::check()?;
            let children = root.inset_roots(&plot.plot_id);
            crate::layout::fit::reserve_growth(
                &mut stack,
                children.len(),
                "measured inset traversal stack",
            )?;
            for &child_index in children.iter().rev() {
                crate::operation::check()?;
                stack.push(MeasuredInsetWork {
                    index: child_index,
                    parent_measured: Some((index, producer)),
                });
            }
        }
        crate::layout::fit::reserve_growth(&mut levels, 1, "measured inset levels")?;
        levels.push(node);
        if let Some((parent_measured, producer)) = work.parent_measured {
            let children = &mut levels[parent_measured].children;
            crate::layout::fit::reserve_growth(children, 1, "measured inset children")?;
            children.push((producer, index));
        } else {
            measured_roots.push(index);
        }
    }
    Ok((levels, measured_roots))
}

pub(crate) fn measure_plan_insets(
    mut measurements: MeasuredInsets,
    root: &Root<'_>,
    plan: &mut crate::orchestrator::plan::MeasuredOwnedPlan,
    round: &mut FeedbackRound,
    cache: &mut ChildPlans,
) -> Result<(), Error> {
    if root.insets.is_empty() {
        return Ok(());
    }
    let full_root_size = plan.size;
    let mut measure_parent = |parent: &MeasuredPlotPlan| {
        measurements.measure_parent(root, parent, full_root_size, round, cache)
    };
    match &plan.content {
        crate::orchestrator::plan::MeasuredRootContent::Single { plot, .. } => {
            measure_parent(plot.as_ref())?;
        }
        crate::orchestrator::plan::MeasuredRootContent::Facets(facets) => {
            for plot in facets.plots() {
                measure_parent(plot)?;
            }
        }
        crate::orchestrator::plan::MeasuredRootContent::Table(_) => {}
        crate::orchestrator::plan::MeasuredRootContent::Canvas(canvas) => {
            canvas.visit_plots(&mut |_level, plot| measure_parent(plot))?;
        }
    }
    let (levels, roots) = measurements.into_parts();
    plan.inset_levels = levels;
    plan.inset_roots = roots;
    Ok(())
}
