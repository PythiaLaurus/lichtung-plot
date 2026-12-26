//! Declaration access for mounted plots and native layout content.

mod dependencies;
mod local;

use super::Canvas;
use crate::elements::ops::{local::LocalTree, stale_ref_error};
use crate::{
    builder::mount::MountEdit,
    builder::{
        data_access::{unique_element, EditBatches},
        PlotDescription,
    },
    data::{DataRoleInfo, DataSelector, DataValue, InstanceId},
    elements::{
        AncestorChain, ElementAttachment, ElementEdit, ElementInfo, ElementProperties,
        ElementQuery, ElementRef, ElementSnapshot, LayerAnchor, LayerOrder, LayerSlot,
        OccurrenceIdentity,
    },
    layout::{PanelPath, PanelStep},
    Error, Result,
};

struct ResolvedPlot<'a> {
    layout_panel: bool,
    indices: Vec<usize>,
    inset_slots: PanelPath,
    ancestors: AncestorChain,
    plot: &'a PlotDescription,
    placement: InstanceId,
    declaring_panel: PanelPath,
    canonical_panel: PanelPath,
}

struct LayoutOwner<'a> {
    canvas: &'a Canvas,
    owner: OccurrenceIdentity,
    indices: Vec<usize>,
}

impl LayoutOwner<'_> {
    fn trees(&self) -> impl Iterator<Item = LocalTree<'_>> {
        self.canvas
            .connectors
            .iter()
            .enumerate()
            .map(|(order, placement)| {
                placement
                    .local_source()
                    .expect("installed connector")
                    .tree(self.owner.clone(), order)
            })
    }
}

enum ResolvedPanel<'a> {
    Layout(LayoutOwner<'a>),
    Plot(ResolvedPlot<'a>),
    Element(LocalTree<'a>, Vec<usize>),
    Empty,
}

struct PanelTreeFrame<'a> {
    canvas: &'a Canvas,
    next: usize,
    ancestor_len: usize,
    prefix_len: usize,
}

fn reserve_growth<T>(values: &mut Vec<T>, additional: usize, owner: &str) -> Result<()> {
    let needed = values
        .len()
        .checked_add(additional)
        .ok_or_else(|| Error::Render(format!("{owner} length overflow").into()))?;
    if needed <= values.capacity() {
        return Ok(());
    }
    let grown = values.capacity().saturating_mul(2).max(needed).max(4);
    crate::layout::fit::reserve(values, grown - values.len(), owner)
}

impl Canvas {
    // Content providers include all captured panels. Projected targets use
    // only scientific panels, including eligible insets of a Drawing.
    pub(super) fn unique_plot_panel_path(
        &self,
        scientific_only: bool,
    ) -> Result<Option<PanelPath>> {
        use crate::plots::PlotKind;
        let mut unique = None;
        self.walk_owners(false, |payload, _, _, declaring_steps| {
            let Some(plot) = payload else {
                return Ok(true);
            };
            let mut pending = Vec::new();
            let mut current = Some((plot, PanelPath::from_steps(declaring_steps)));
            while let Some((desc, path)) = current {
                crate::operation::check()?;
                if desc.has_facets() || matches!(desc.kind(), PlotKind::Matrix | PlotKind::Marginal)
                {
                    unique = None;
                    return Ok(false);
                }
                let scientific = !scientific_only
                    || (desc.kind() != PlotKind::Indicator
                        && (desc.kind() != PlotKind::Drawing
                            || crate::plots::drawing::declares_projection(desc, &path)?));
                if scientific && unique.is_some() {
                    unique = None;
                    return Ok(false);
                }
                let insets = desc.insets_spec();
                reserve_growth(
                    &mut pending,
                    insets.len(),
                    "Canvas projection dependency stack",
                )?;
                for inset in insets.iter().rev() {
                    pending.push((&inset.child, path.clone().inset(inset.slot)));
                }
                if scientific {
                    unique = Some(path);
                }
                current = pending.pop();
            }
            Ok(true)
        })?;
        Ok(unique)
    }

    pub(super) fn panel_index(&self, panel: &PanelPath) -> Result<usize> {
        let index = match panel.steps().first() {
            Some(step) => self.placements.resolve_step(step)?,
            None => {
                return Err(Error::Data(
                    format!("no actual plot anchor at {panel:?}").into(),
                ));
            }
        };
        if self.placements.canvas(index).is_some() {
            return Err(Error::Data(
                format!("nested Canvas at {panel:?} is not a direct root plot anchor").into(),
            ));
        }
        let plot = self
            .placements
            .plot(index)
            .filter(|plot| plot.panel_root.is_none())
            .ok_or_else(|| Error::Data(format!("no actual plot anchor at {panel:?}").into()))?;
        plot.check_panel(&panel.steps()[1..])?;
        Ok(index)
    }

    /// Return the zero-based `(row, column)` anchor of the placed plot addressed by `panel`, if any.
    #[must_use]
    pub fn plot_anchor(&self, panel: &PanelPath) -> Option<(usize, usize)> {
        self.panel_index(panel)
            .ok()
            .and_then(|idx| self.placements.grid_coord(idx))
    }

    /// Resolve the top-level grid anchor owning the declaration at `panel`
    /// (including through nested canvases). Host callback owners use this to attach
    /// element-edit callback roots to the enclosing top-level slot.
    #[doc(hidden)]
    #[must_use]
    pub fn top_level_grid_anchor(&self, panel: &PanelPath) -> Option<(usize, usize)> {
        self.placements.grid_coord(self.declaration_anchor(panel)?)
    }

    /// Resolve the top-level free-panel path owning the declaration at `panel`
    /// (including through nested canvases). Host callback owners use this to attach
    /// element-edit callback roots to the enclosing top-level free panel.
    #[doc(hidden)]
    #[must_use]
    pub fn top_level_free_path(&self, panel: &PanelPath) -> Option<PanelPath> {
        let index = self.declaration_anchor(panel)?;
        self.placements
            .free_order(index)
            .map(|_| self.placements.owner_path(index))
    }

    fn declaration_anchor(&self, panel: &PanelPath) -> Option<usize> {
        match self.resolve_panel_path(panel).ok()? {
            ResolvedPanel::Plot(plot) => plot.indices.first().copied(),
            ResolvedPanel::Element(_, indices) => indices.first().copied(),
            ResolvedPanel::Layout(layout) => layout.indices.first().copied(),
            ResolvedPanel::Empty => None,
        }
    }

    fn resolve_panel_path(&self, panel: &PanelPath) -> Result<ResolvedPanel<'_>> {
        let steps = panel.steps();
        let mut current = self;
        let mut indices = Vec::new();
        let mut ancestor_ids = Vec::new();
        let mut declaring_steps: Vec<PanelStep> = Vec::new();
        let mut cursor = 0usize;
        loop {
            crate::operation::check()?;
            let Some(step) = steps.get(cursor) else {
                return Ok(ResolvedPanel::Layout(LayoutOwner {
                    canvas: current,
                    indices,
                    owner: OccurrenceIdentity {
                        root: self.placements.root_id.clone(),
                        ancestors: AncestorChain::from_slice(&ancestor_ids),
                        placement: current.placements.root_id.clone(),
                        declaring_panel: PanelPath::from_steps_owned(declaring_steps),
                    },
                }));
            };
            let idx = current.placements.resolve_step(step)?;
            reserve_growth(&mut indices, 1, "Canvas plot index path")?;
            indices.push(idx);
            let owner_path = current.placements.owner_path(idx);
            reserve_growth(
                &mut declaring_steps,
                owner_path.steps().len(),
                "Canvas plot declaring path",
            )?;
            declaring_steps.extend_from_slice(owner_path.steps());
            cursor += 1;
            if let Some(child) = current.placements.canvas(idx) {
                let owner_id = current
                    .placements
                    .owner_identity(idx)
                    .expect("configured nested Canvas owner identity");
                reserve_growth(&mut ancestor_ids, 1, "Canvas plot ancestor chain")?;
                ancestor_ids.push(owner_id.clone());
                current = child;
                continue;
            }
            let tail = &steps[cursor..];
            let base = OccurrenceIdentity {
                root: self.placements.root_id.clone(),
                ancestors: AncestorChain::from_slice(&ancestor_ids),
                placement: current
                    .placements
                    .owner_identity(idx)
                    .expect("resolved panel identity")
                    .clone(),
                declaring_panel: PanelPath::from_steps_owned(declaring_steps),
            };
            if tail.is_empty() {
                if let Some(source) = current.placements.local_element(idx) {
                    return Ok(ResolvedPanel::Element(source.tree(base, 0), indices));
                }
            }
            let Some(plot) = current.placements.declaration_host(idx) else {
                if tail.is_empty() {
                    return Ok(ResolvedPanel::Empty);
                }
                return Err(Error::Data(format!("no child panel at {panel:?}").into()));
            };
            let resolved = plot.resolve_inset_path(&base, tail)?;
            return Ok(ResolvedPanel::Plot(ResolvedPlot {
                layout_panel: current.placements.plot(idx).is_some(),
                indices,
                inset_slots: resolved.inset_slots,
                ancestors: resolved.occurrence.ancestors,
                plot: resolved.plot,
                placement: resolved.occurrence.placement,
                declaring_panel: resolved.occurrence.declaring_panel,
                canonical_panel: resolved.canonical_panel,
            }));
        }
    }

    pub(super) fn validate_connector_targets(&self, link: &crate::Element) -> Result<()> {
        link.validate_connector()?.check_paths(|path, projected| {
            let resolved = self.resolve_panel_path(path)?;
            if projected && !matches!(resolved, ResolvedPanel::Plot(p) if p.layout_panel) {
                return Err(Error::Data(
                    format!("no scientific panel at {path:?}").into(),
                ));
            }
            Ok(())
        })
    }

    fn resolve_ref_panel(&self, reference: &ElementRef) -> Result<ResolvedPanel<'_>> {
        if reference.root_id() != &self.placements.root_id {
            return Err(stale_ref_error(reference));
        }
        match self.resolve_panel_path(reference.panel()) {
            Ok(ResolvedPanel::Layout(layout))
                if layout.owner.ancestors == *reference.ancestors()
                    && layout.owner.placement == *reference.placement_id()
                    && layout.owner.declaring_panel == *reference.declaring_panel() =>
            {
                if layout
                    .canvas
                    .zoom_mark_info(&layout.owner, reference)
                    .is_some()
                {
                    return Err(Error::Data("derived zoom marks are controlled by set_zoom_region; use Output::drawn_element for frozen ink".into()));
                }
                let (order, source) = layout
                    .canvas
                    .connectors
                    .iter()
                    .enumerate()
                    .find_map(|(order, placement)| {
                        let source = placement.local_source()?;
                        (Some(&source.root().id) == reference.component_root())
                            .then_some((order, source))
                    })
                    .ok_or_else(|| stale_ref_error(reference))?;
                Ok(ResolvedPanel::Element(
                    source.tree(layout.owner, order),
                    layout.indices,
                ))
            }
            Ok(ResolvedPanel::Plot(plot))
                if plot.ancestors == *reference.ancestors()
                    && plot.placement == *reference.placement_id()
                    && plot.declaring_panel == *reference.declaring_panel() =>
            {
                Ok(ResolvedPanel::Plot(plot))
            }
            Ok(ResolvedPanel::Element(tree, indices))
                if tree.owner.ancestors == *reference.ancestors()
                    && tree.owner.placement == *reference.placement_id()
                    && tree.owner.declaring_panel == *reference.declaring_panel() =>
            {
                Ok(ResolvedPanel::Element(tree, indices))
            }
            Ok(_) | Err(Error::Data(_)) => Err(stale_ref_error(reference)),
            Err(error) => Err(error),
        }
    }

    fn resolve_plot_for_ref(&self, reference: &ElementRef) -> Result<ResolvedPlot<'_>> {
        match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => Ok(plot),
            _ => Err(stale_ref_error(reference)),
        }
    }

    fn plot_identity_at(
        &self,
        indices: &[usize],
        inset_slots: &PanelPath,
    ) -> Result<(AncestorChain, InstanceId, PanelPath)> {
        let mut current = self;
        let (&leaf, parents) = indices.split_last().expect("non-empty plot index chain");
        let mut ancestor_ids = Vec::new();
        let mut declaring_steps = Vec::new();
        reserve_growth(
            &mut ancestor_ids,
            parents.len(),
            "Canvas plot identity ancestor chain",
        )?;
        reserve_growth(
            &mut declaring_steps,
            indices.len(),
            "Canvas plot identity declaring path",
        )?;
        for &idx in parents {
            let owner_id = current
                .placements
                .owner_identity(idx)
                .expect("resolved nested Canvas owner identity");
            ancestor_ids.push(owner_id.clone());
            declaring_steps.extend_from_slice(current.placements.owner_path(idx).steps());
            current = current
                .placements
                .canvas(idx)
                .expect("resolved nested Canvas container");
        }
        let placement = current
            .placements
            .owner_identity(leaf)
            .ok_or_else(|| Error::Render("edited panel owner is missing".into()))?
            .clone();
        let plot = current
            .placements
            .declaration_host(leaf)
            .ok_or_else(|| Error::Render("edited Plot placement is missing".into()))?;
        declaring_steps.extend_from_slice(current.placements.owner_path(leaf).steps());
        let base = OccurrenceIdentity {
            root: self.placements.root_id.clone(),
            ancestors: AncestorChain::from_slice(&ancestor_ids),
            placement,
            declaring_panel: PanelPath::from_steps_owned(declaring_steps),
        };
        let owner = plot
            .resolve_inset_path(&base, inset_slots.steps())?
            .occurrence;
        Ok((owner.ancestors, owner.placement, owner.declaring_panel))
    }

    fn edit_plot_at<T>(
        &mut self,
        indices: &[usize],
        inset_slots: &PanelPath,
        mount_edit: MountEdit<'_>,
        edit: impl FnOnce(&mut PlotDescription) -> Result<T>,
    ) -> Result<T> {
        let mut current = self;
        let (&leaf, parents) = indices.split_last().expect("non-empty plot index chain");
        for &idx in parents {
            current = std::sync::Arc::make_mut(&mut current.placements)
                .canvas_mut(idx)
                .expect("resolved nested Canvas container");
        }
        let placements = std::sync::Arc::make_mut(&mut current.placements);
        // An edited native declaration no longer matches a recipe binding.
        if placements
            .declaration_host(leaf)
            .is_some_and(|plot| plot.panel_root.is_some())
        {
            placements.set_content_origin(leaf, None);
        }
        if let Some(order) = placements.free_order(leaf) {
            if let Some(placement) = placements.free_owners_mut()[order].placement_mut() {
                return placement.edit_scientific(edit);
            }
        }
        if placements.facets.as_ref().is_some_and(|facets| {
            (inset_slots.is_root() && facets.has_mapping())
                || matches!(
                    inset_slots.steps(),
                    [
                        PanelStep::Matrix(..)
                            | PanelStep::Marginal(_)
                            | PanelStep::UpsetAttribute(_)
                    ]
                )
        }) {
            let (plot, owner) = placements.facet_edit(leaf);
            let child = plot.inset_child_mut(inset_slots, mount_edit)?;
            owner.record_elements(inset_slots.clone(), child, mount_edit)?;
            return edit(child);
        }
        let plot = placements
            .plot_mut(leaf)
            .ok_or_else(|| Error::Render("edited panel declaration is missing".into()))?;
        edit(plot.inset_child_mut(inset_slots, mount_edit)?)
    }

    fn walk_owners(
        &self,
        include_placements: bool,
        mut visit: impl FnMut(
            Option<&PlotDescription>,
            &InstanceId,
            &[InstanceId],
            &[PanelStep],
        ) -> Result<bool>,
    ) -> Result<()> {
        let mut stack = Vec::new();
        reserve_growth(&mut stack, 1, "Canvas plot traversal stack")?;
        let mut ancestor_ids: Vec<InstanceId> = Vec::new();
        let mut prefix_steps: Vec<PanelStep> = Vec::new();
        stack.push(PanelTreeFrame {
            canvas: self,
            next: 0,
            ancestor_len: 0,
            prefix_len: 0,
        });
        loop {
            crate::operation::check()?;
            let Some(frame) = stack.last_mut() else {
                return Ok(());
            };
            let canvas = frame.canvas;
            if frame.next >= canvas.placements.len() {
                let frame = stack.pop().expect("plot traversal frame");
                ancestor_ids.truncate(frame.ancestor_len);
                prefix_steps.truncate(frame.prefix_len);
                continue;
            }
            let index = frame.next;
            frame.next += 1;
            let plot = if include_placements {
                canvas.placements.declaration_host(index).filter(|plot| {
                    plot.panel_root.is_none() || !plot.added_layers_spec().is_empty()
                })
            } else {
                canvas.placements.plot(index)
            };
            if plot.is_some() || canvas.placements.local_element(index).is_some() {
                let identity = canvas
                    .placements
                    .owner_identity(index)
                    .expect("actual panel identity");
                let owner_path = canvas.placements.owner_path(index);
                let prefix_len = prefix_steps.len();
                reserve_growth(
                    &mut prefix_steps,
                    owner_path.steps().len(),
                    "Canvas plot traversal panel path",
                )?;
                prefix_steps.extend_from_slice(owner_path.steps());
                let keep_going = visit(plot, identity, &ancestor_ids, &prefix_steps)?;
                prefix_steps.truncate(prefix_len);
                if !keep_going {
                    return Ok(());
                }
            } else if let Some(child) = canvas.placements.canvas(index) {
                let owner_id = canvas
                    .placements
                    .owner_identity(index)
                    .expect("configured nested Canvas owner identity");
                let owner_path = canvas.placements.owner_path(index);
                let ancestor_len = ancestor_ids.len();
                let prefix_len = prefix_steps.len();
                reserve_growth(&mut ancestor_ids, 1, "Canvas plot traversal ancestor chain")?;
                reserve_growth(
                    &mut prefix_steps,
                    owner_path.steps().len(),
                    "Canvas plot traversal panel path",
                )?;
                reserve_growth(&mut stack, 1, "Canvas plot traversal stack")?;
                ancestor_ids.push(owner_id.clone());
                prefix_steps.extend_from_slice(owner_path.steps());
                stack.push(PanelTreeFrame {
                    canvas: child,
                    next: 0,
                    ancestor_len,
                    prefix_len,
                });
            }
        }
    }

    fn unique_element_panel(&self) -> Result<Option<PanelPath>> {
        let mut panel = None;
        self.walk_owners(true, |_, _, _, steps| {
            if panel.is_some() {
                return Err(Error::Data(
                    "multiple independent panels; select an actual PanelPath".into(),
                ));
            }
            panel = Some(PanelPath::from_steps(steps));
            Ok(true)
        })?;
        Ok(panel)
    }

    fn bound_roots(&self, query: &ElementQuery) -> Result<Vec<ElementRef>> {
        let mut out = Vec::new();
        let root_id = &self.placements.root_id;
        // Direct Element roots can own inputs. Ordinary Plot rails cannot.
        let layers = query.clone().role(crate::elements::ElementRole::Layer);
        self.walk_owners(true, |payload, identity, ancestor_ids, declaring_steps| {
            let Some(plot) = payload else {
                return Ok(true);
            };
            let base = OccurrenceIdentity {
                root: root_id.clone(),
                ancestors: AncestorChain::from_slice(ancestor_ids),
                placement: identity.clone(),
                declaring_panel: PanelPath::from_steps(declaring_steps),
            };
            let mut stack = Vec::new();
            reserve_growth(&mut stack, 1, "Canvas inset element traversal stack")?;
            stack.push((plot, base));
            while let Some((desc, occurrence)) = stack.pop() {
                crate::operation::check()?;
                let found = crate::elements::ops::query_elements(
                    desc,
                    root_id,
                    &occurrence.ancestors,
                    &occurrence.placement,
                    &occurrence.declaring_panel,
                    &occurrence.declaring_panel,
                    if desc.has_element_root() {
                        query
                    } else {
                        &layers
                    },
                )?;
                reserve_growth(&mut out, found.len(), "Canvas element query output")?;
                out.extend(found);
                desc.visit_children_rev(|local, source| {
                    let owner = desc
                        .resolve_inset_path(&occurrence, local.steps())?
                        .occurrence;
                    reserve_growth(&mut stack, 1, "Canvas inset element traversal stack")?;
                    stack.push((source, owner));
                    Ok(())
                })?;
            }
            Ok(true)
        })?;
        Ok(out)
    }

    fn query_resolved(
        &self,
        resolved: &ResolvedPlot<'_>,
        query: &ElementQuery,
    ) -> Result<Vec<ElementRef>> {
        crate::elements::ops::query_elements(
            resolved.plot,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            &resolved.canonical_panel,
            query,
        )
    }

    /// Discover direct declarations in one panel or under a parent (`02`).
    /// Omit the panel only when at most one Plot, Layer or Element is mounted.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "stable public builder query signature accepts ElementQuery by value"
    )]
    pub fn elements(&self, query: ElementQuery) -> Result<Vec<ElementRef>> {
        if query.panel.is_some() && query.parent.is_some() {
            return Err(Error::Data(
                "ElementQuery cannot specify both panel and parent".into(),
            ));
        }
        let resolved = if let Some(parent) = &query.parent {
            self.resolve_ref_panel(parent)?
        } else if let Some(panel) = &query.panel {
            self.resolve_panel_path(panel)?
        } else if let Some(panel) = self.unique_element_panel()? {
            self.resolve_panel_path(&panel)?
        } else {
            return Ok(Vec::new());
        };
        match resolved {
            ResolvedPanel::Plot(plot) => self.query_resolved(&plot, &query),
            ResolvedPanel::Element(tree, _) => tree.query(&query),
            ResolvedPanel::Layout(layout) => {
                let mut out = Vec::new();
                layout
                    .canvas
                    .query_zoom_marks(&layout.owner, &query, &mut out)?;
                for tree in layout.trees() {
                    let matches = tree.query(&query)?;
                    reserve_growth(&mut out, matches.len(), "Canvas connector query")?;
                    out.extend(matches);
                }
                Ok(out)
            }
            ResolvedPanel::Empty => Ok(Vec::new()),
        }
    }

    /// Borrow a floating placement by its declaring Plot and mixed component
    /// order. Host callback owners use this after staging a nested edit.
    #[doc(hidden)]
    pub fn component_placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> Result<Option<&crate::composition::Placement>> {
        let ResolvedPanel::Plot(resolved) = self.resolve_panel_path(panel)? else {
            return Ok(None);
        };
        if resolved.canonical_panel != resolved.declaring_panel {
            return Ok(None);
        }
        Ok(resolved.plot.component_placement(order))
    }

    /// Select one actual declaration in the canvas (`02`).
    pub fn element_ref(&self, query: impl Into<ElementQuery>) -> Result<ElementRef> {
        unique_element(self.elements(query.into())?)
    }

    /// Read metadata for one live declaration or member-selected reference in the canvas (`02`).
    pub fn element_info(&self, reference: &ElementRef) -> Result<ElementInfo> {
        if reference.component_root().is_some() {
            if let Ok(ResolvedPanel::Layout(layout)) = self.resolve_panel_path(reference.panel()) {
                if let Some(info) = layout.canvas.zoom_mark_info(&layout.owner, reference) {
                    return Ok(info);
                }
            }
        }
        let resolved = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, _) => {
                return Ok(tree.resolve(reference)?.info(reference));
            }
            ResolvedPanel::Layout(_) | ResolvedPanel::Empty => {
                return Err(stale_ref_error(reference))
            }
        };
        crate::elements::ops::element_info(
            resolved.plot,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )
    }

    /// Read local property directives for one live declaration or member in the canvas (`02`).
    pub fn element_properties(&self, reference: &ElementRef) -> Result<ElementProperties> {
        let resolved = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, _) => {
                return Ok(tree.resolve(reference)?.properties(reference));
            }
            ResolvedPanel::Layout(_) | ResolvedPanel::Empty => {
                return Err(stale_ref_error(reference))
            }
        };
        crate::elements::ops::element_properties(
            resolved.plot,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )
    }

    /// Read the owning declaration at its actual placed address (`02`).
    pub fn read_element(&self, reference: &ElementRef) -> Result<ElementSnapshot> {
        let resolved = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, _) => {
                let node = tree.resolve(reference)?;
                if reference.selection().is_some() {
                    return Err(Error::Data(
                        "read_element() requires a declaration; call .declaration() first".into(),
                    ));
                }
                return Ok(ElementSnapshot::Element(node.element.try_snapshot()?));
            }
            ResolvedPanel::Layout(_) | ResolvedPanel::Empty => {
                return Err(stale_ref_error(reference))
            }
        };
        crate::elements::ops::read_element(
            resolved.plot,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )
    }

    /// Atomically apply typed edits to one or more references across placed panels (`02`).
    pub fn edit_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
        edits: impl IntoIterator<Item = ElementEdit>,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        let edit_list: Vec<ElementEdit> = edits.into_iter().collect();
        crate::elements::ops::validate_edit_batch_shape(&edit_list)?;
        if refs.len() > 1 && edit_list.iter().any(crate::elements::ops::edit_is_mapped) {
            return Err(Error::Data(
                "mapped channel edits must target a single owning declaration".into(),
            ));
        }
        if refs.is_empty() {
            return Ok(self);
        }
        let touches_scale_channel = refs
            .iter()
            .any(|r| r.selection().is_none() && !r.is_occurrence_restricted())
            && edit_list.iter().any(|e| {
                matches!(
                    e.field,
                    crate::elements::ElementEditField::PointColor
                        | crate::elements::ElementEditField::PointSize
                        | crate::elements::ElementEditField::LineWidth
                        | crate::elements::ElementEditField::PointAlpha
                        | crate::elements::ElementEditField::LineAlpha
                        | crate::elements::ElementEditField::FillAlpha
                )
            });
        let mut staged = self.clone();
        let mut by_panel = EditBatches::new();
        let mut scientific = std::collections::BTreeSet::new();
        let mut scale_plots = std::collections::BTreeSet::new();
        let mut local = local::Batch::default();
        for r in refs {
            let resolved = match staged.resolve_ref_panel(&r)? {
                ResolvedPanel::Plot(plot) => plot,
                ResolvedPanel::Element(tree, indices) => {
                    local.push(&tree, indices, &r, Some(&edit_list))?;
                    continue;
                }
                ResolvedPanel::Layout(_) | ResolvedPanel::Empty => return Err(stale_ref_error(&r)),
            };
            if !resolved.layout_panel
                || r.component_root()
                    .is_some_and(|id| resolved.plot.scientific_component(id).is_some())
            {
                scientific.insert(resolved.indices.clone());
            }
            if touches_scale_channel && r.component_root().is_none() {
                scale_plots.insert(resolved.indices.clone());
            }
            by_panel.push((resolved.indices, resolved.inset_slots), (), r)?;
        }
        let root_id = staged.placements.root_id.clone();
        for ((indices, inset_slots), (), group) in &by_panel.entries {
            let (ancestors, id, declaring) = staged.plot_identity_at(indices, inset_slots)?;
            staged.edit_plot_at(
                indices,
                inset_slots,
                MountEdit::Properties(group, &edit_list),
                |plot| {
                    crate::elements::ops::edit_elements(
                        plot, &root_id, &ancestors, &id, &declaring, group, &edit_list,
                    )
                },
            )?;
        }
        local.edit(&mut staged, &edit_list)?;
        if !scale_plots.is_empty() {
            super::scale::validate_edited_scale_groups(&staged, scale_plots.iter())?;
        }
        if !scientific.is_empty() {
            staged.validate_edited_floats(by_panel.references())?;
            self.validate_element_dependencies(&staged, &scientific)?;
        }
        self = staged;
        Ok(self)
    }

    /// Atomically replace one placed declaration root or child element (`02`).
    pub fn replace_element(
        mut self,
        reference: &ElementRef,
        replacement: impl Into<ElementSnapshot>,
    ) -> Result<Self> {
        let mut staged = self.clone();
        let indices = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Element(tree, indices) => {
                let target = tree.declaration(reference)?;
                let replacement = replacement.into();
                if tree.root.get_connector().is_some() {
                    let canvas = staged.canvas_mut_at(&indices);
                    if let ElementSnapshot::Element(link) = &replacement {
                        canvas.validate_connector_targets(link)?;
                    }
                    canvas
                        .connector_mut(tree.order)
                        .replace(&target, replacement)?;
                } else {
                    staged
                        .local_mut_at(&indices)
                        .replace(&target, replacement)?;
                }
                indices
            }
            ResolvedPanel::Plot(resolved) => {
                let indices = resolved.indices;
                let inset_slots = resolved.inset_slots;
                let (ancestors, id, declaring) = staged.plot_identity_at(&indices, &inset_slots)?;
                let root_id = staged.placements.root_id.clone();
                let replacement_edit = MountEdit::Replace(reference);
                let fresh =
                    staged.edit_plot_at(&indices, &inset_slots, replacement_edit, |plot| {
                        if plot.panel_root.is_some() && reference.parent_id().is_none() {
                            crate::elements::ops::replace_placement_root(
                                plot,
                                crate::elements::ops::path_text::Scope {
                                    root: &root_id,
                                    ancestors: &ancestors,
                                    placement: &id,
                                    declaring_panel: &declaring,
                                },
                                reference,
                                replacement.into(),
                                resolved.layout_panel,
                            )?;
                            Ok(None)
                        } else {
                            crate::elements::ops::replace_element(
                                plot,
                                &root_id,
                                &ancestors,
                                &id,
                                &declaring,
                                reference,
                                replacement.into(),
                            )
                            .map(Some)
                        }
                    })?;
                staged.validate_edited_floats(&fresh)?;
                if reference.component_root().is_none() {
                    super::scale::validate_edited_scale_groups(&staged, std::iter::once(&indices))?;
                }
                indices
            }
            ResolvedPanel::Layout(_) | ResolvedPanel::Empty => {
                return Err(stale_ref_error(reference))
            }
        };
        self.validate_element_dependencies(&staged, std::iter::once(&indices))?;
        self = staged;
        Ok(self)
    }

    /// Atomically reorder sibling declarations within one placed panel (`02`).
    /// Component siblings share a group, the Element rails or the floating declarations of one Plot.
    /// Panel roots use grid or free-panel operations.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "ergonomic public builder signature accepts LayerOrder by value"
    )]
    pub fn move_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
        order: LayerOrder,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        let Some(first) = refs.first() else {
            if let LayerOrder::Before(LayerAnchor::Ref(anchor))
            | LayerOrder::After(LayerAnchor::Ref(anchor)) = &order
            {
                let resolved = match self.resolve_ref_panel(anchor)? {
                    ResolvedPanel::Plot(plot) => plot,
                    ResolvedPanel::Element(tree, _) => {
                        tree.declaration(anchor)?;
                        return Ok(self);
                    }
                    ResolvedPanel::Layout(_) | ResolvedPanel::Empty => {
                        return Err(stale_ref_error(anchor))
                    }
                };
                crate::elements::ops::validate_move_anchor(
                    resolved.plot,
                    &self.placements.root_id,
                    &resolved.ancestors,
                    &resolved.placement,
                    &resolved.declaring_panel,
                    anchor,
                )?;
            }
            return Ok(self);
        };
        let resolved = match self.resolve_ref_panel(first)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, indices) => {
                if tree.root.get_connector().is_some() {
                    tree.declaration(first)?;
                    let siblings = crate::elements::ops::local::Siblings::new(
                        tree.order,
                        &refs[1..],
                        &order,
                        |r| {
                            if let ResolvedPanel::Element(other, parents) =
                                self.resolve_ref_panel(r)?
                            {
                                if parents == indices && other.root.get_connector().is_some() {
                                    other.declaration(r)?;
                                    return Ok(other.order);
                                }
                            }
                            Err(Error::Data(
                                "move_elements requires connectors on the same Canvas".into(),
                            ))
                        },
                    )?;
                    siblings.apply(
                        std::sync::Arc::make_mut(&mut self.canvas_mut_at(&indices).connectors)
                            .as_mut_slice(),
                    );
                    return Ok(self);
                }
                let movement = tree.movement(&refs, &order)?;
                let source = self.local_mut_at(&indices);
                if movement.apply(&mut source.layer.elements[0]) {
                    source.index = crate::elements::ops::local::LocalIndex::default();
                }
                return Ok(self);
            }
            ResolvedPanel::Layout(_) | ResolvedPanel::Empty => return Err(stale_ref_error(first)),
        };
        let indices = resolved.indices;
        let inset_slots = resolved.inset_slots;
        for r in &refs[1..] {
            let candidate = self.resolve_plot_for_ref(r)?;
            if candidate.indices != indices || candidate.inset_slots != inset_slots {
                return Err(Error::Data(
                    "move_elements() requires all targets to be siblings inside the same panel"
                        .into(),
                ));
            }
        }
        let mut staged = self.clone();
        let (ancestors, id, declaring) = staged.plot_identity_at(&indices, &inset_slots)?;
        let root_id = staged.placements.root_id.clone();
        staged.edit_plot_at(&indices, &inset_slots, MountEdit::Move(&refs), |plot| {
            crate::elements::ops::move_elements(
                plot, &root_id, &ancestors, &id, &declaring, &refs, &order,
            )
        })?;
        self = staged;
        Ok(self)
    }

    /// Atomically remove scientific layers, Element component roots or child declarations (`02`).
    /// Removing a whole local panel requires the grid or free-panel address.
    pub fn remove_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        if refs.is_empty() {
            return Ok(self);
        }
        let mut staged = self.clone();
        let mut by_panel = EditBatches::new();
        let mut scale_plots = std::collections::BTreeSet::new();
        let mut local = local::Batch::default();
        for r in refs {
            let resolved = match staged.resolve_ref_panel(&r)? {
                ResolvedPanel::Plot(plot) => plot,
                ResolvedPanel::Element(tree, indices) => {
                    local.push(&tree, indices, &r, None)?;
                    continue;
                }
                ResolvedPanel::Layout(_) | ResolvedPanel::Empty => return Err(stale_ref_error(&r)),
            };
            scale_plots.insert(resolved.indices.clone());
            by_panel.push((resolved.indices, resolved.inset_slots), (), r)?;
        }
        let root_id = staged.placements.root_id.clone();
        for ((indices, inset_slots), (), group) in &by_panel.entries {
            let (ancestors, id, declaring) = staged.plot_identity_at(indices, inset_slots)?;
            staged.edit_plot_at(indices, inset_slots, MountEdit::Remove(group), |plot| {
                crate::elements::ops::remove_elements(
                    plot, &root_id, &ancestors, &id, &declaring, group,
                )
            })?;
        }
        if !scale_plots.is_empty() {
            super::scale::validate_edited_scale_groups(&staged, scale_plots.iter())?;
        }
        staged.validate_edited_floats(by_panel.references())?;
        let mut changed = scale_plots;
        local.remove(&mut staged, &mut changed)?;
        self.validate_element_dependencies(&staged, &changed)?;
        self = staged;
        Ok(self)
    }

    /// Discover all original input roles of the actual independent placements.
    pub fn data_roles(&self) -> Result<Vec<DataRoleInfo>> {
        self.roles_for(self.bound_roots(&ElementQuery::root())?)
    }

    /// Discover original inputs of one actual layer.
    pub fn data_roles_at(&self, target: &ElementRef) -> Result<Vec<DataRoleInfo>> {
        Ok(self.read_element(target)?.data_roles())
    }

    /// Discover original inputs of the actual layers in a panel.
    pub fn data_roles_in(&self, panel: &PanelPath) -> Result<Vec<DataRoleInfo>> {
        self.roles_for(self.elements(ElementQuery::root().panel(panel.clone()))?)
    }

    fn roles_for(&self, references: Vec<ElementRef>) -> Result<Vec<DataRoleInfo>> {
        let mut roles = Vec::new();
        for reference in references {
            if reference.attachment() != ElementAttachment::Component {
                roles.extend(self.data_roles_at(&reference)?);
            }
        }
        Ok(roles)
    }

    /// Read an original role in the unique primary layer, or use its actual reference.
    pub fn data(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        let selector = selector.into();
        let reference = match &selector {
            DataSelector::Reference(reference) => match reference.owner() {
                Some(owner) => owner.clone(),
                None => return crate::data::select_value(&[], selector),
            },
            _ => unique_element(self.bound_roots(&LayerSlot::Primary.into())?)?,
        };
        self.read_element(&reference)?.values(selector)
    }
}
