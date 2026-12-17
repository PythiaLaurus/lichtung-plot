//! Original inputs of actual placed plots.

use super::Canvas;
use crate::{
    builder::{data_access::unique_element, PlotDescription},
    data::{DataRoleInfo, DataSelector, DataValue, InstanceId},
    elements::{
        AncestorChain, ElementEdit, ElementInfo, ElementProperties, ElementQuery, ElementRef,
        ElementSnapshot, LayerAnchor, LayerOrder, LayerSlot, OccurrenceIdentity,
    },
    layout::{PanelPath, PanelStep},
    Error, Result,
};

struct ResolvedPlot<'a> {
    indices: Vec<usize>,
    inset_slots: Vec<usize>,
    ancestors: AncestorChain,
    plot: &'a PlotDescription,
    placement: InstanceId,
    declaring_panel: PanelPath,
    canonical_panel: PanelPath,
}

struct PlotTreeFrame<'a> {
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
        let mut unique = None;
        self.walk_plots_in_tree(|plot, _, _, declaring_steps| {
            use crate::plots::PlotKind;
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
                    || desc.kind() != PlotKind::Drawing
                    || crate::plots::drawing::declares_projection(desc, &path)?;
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
                for (slot, inset) in insets.iter().enumerate().rev() {
                    pending.push((&inset.child, path.clone().inset(slot)));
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

    /// Resolve the top-level grid anchor owning the actual placed plot at `panel`
    /// (including through nested canvases). Host callback owners use this to attach
    /// element-edit callback roots to the enclosing top-level slot.
    #[doc(hidden)]
    #[must_use]
    pub fn top_level_grid_anchor(&self, panel: &PanelPath) -> Option<(usize, usize)> {
        let resolved = self.resolve_plot_path(panel).ok()?;
        self.placements.grid_coord(resolved.indices[0])
    }

    /// Resolve the top-level free-panel path owning the actual placed plot at `panel`
    /// (including through nested canvases). Host callback owners use this to attach
    /// element-edit callback roots to the enclosing top-level free panel.
    #[doc(hidden)]
    #[must_use]
    pub fn top_level_free_path(&self, panel: &PanelPath) -> Option<PanelPath> {
        let resolved = self.resolve_plot_path(panel).ok()?;
        let index = resolved.indices[0];
        self.placements
            .free_order(index)
            .map(|_| self.placements.owner_path(index))
    }

    fn resolve_plot_path(&self, panel: &PanelPath) -> Result<ResolvedPlot<'_>> {
        let steps = panel.steps();
        if steps.is_empty() {
            return Err(Error::Data(
                format!("no actual plot anchor at {panel:?}").into(),
            ));
        }
        let mut current = self;
        let mut indices = Vec::new();
        let mut ancestor_ids = Vec::new();
        let mut declaring_steps: Vec<PanelStep> = Vec::new();
        let mut cursor = 0usize;
        loop {
            crate::operation::check()?;
            let Some(step) = steps.get(cursor) else {
                return Err(Error::Data(
                    format!("no actual plot anchor at {panel:?}").into(),
                ));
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
            let plot = current
                .placements
                .plot(idx)
                .ok_or_else(|| Error::Data(format!("no actual plot anchor at {panel:?}").into()))?;
            let tail = &steps[cursor..];
            let base = OccurrenceIdentity {
                root: self.placements.root_id.clone(),
                ancestors: AncestorChain::from_slice(&ancestor_ids),
                placement: current
                    .placements
                    .plot_identity(idx)
                    .expect("actual plot placement identity")
                    .clone(),
                declaring_panel: PanelPath::from_steps(&declaring_steps),
            };
            let resolved = plot.resolve_inset_path(&base, tail)?;
            return Ok(ResolvedPlot {
                indices,
                inset_slots: resolved.inset_slots,
                ancestors: resolved.occurrence.ancestors,
                plot: resolved.plot,
                placement: resolved.occurrence.placement,
                declaring_panel: resolved.occurrence.declaring_panel,
                canonical_panel: resolved.canonical_panel,
            });
        }
    }

    fn resolve_plot_for_ref(&self, reference: &ElementRef) -> Result<ResolvedPlot<'_>> {
        if reference.root_id() != &self.placements.root_id {
            return Err(crate::elements::ops::stale_ref_error(reference));
        }
        let resolved = self
            .resolve_plot_path(reference.panel())
            .map_err(|_| crate::elements::ops::stale_ref_error(reference))?;
        if resolved.ancestors != *reference.ancestors()
            || resolved.placement != *reference.placement_id()
            || resolved.declaring_panel != *reference.declaring_panel()
        {
            return Err(crate::elements::ops::stale_ref_error(reference));
        }
        Ok(resolved)
    }

    fn plot_identity_at(
        &self,
        indices: &[usize],
        inset_slots: &[usize],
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
        let mut placement = current
            .placements
            .plot_identity(leaf)
            .expect("resolved Plot placement identity")
            .clone();
        let mut plot = current
            .placements
            .plot(leaf)
            .ok_or_else(|| Error::Render("edited Plot placement is missing".into()))?;
        declaring_steps.extend_from_slice(current.placements.owner_path(leaf).steps());
        for &slot in inset_slots {
            crate::operation::check()?;
            let inset = plot.insets_spec().get(slot).ok_or_else(|| {
                Error::Render("edited inset child is missing from its parent plot".into())
            })?;
            if !declaring_steps.is_empty() {
                reserve_growth(&mut ancestor_ids, 1, "Canvas plot identity ancestor chain")?;
                ancestor_ids.push(placement);
            }
            reserve_growth(
                &mut declaring_steps,
                1,
                "Canvas plot identity declaring path",
            )?;
            declaring_steps.push(PanelStep::Inset(slot));
            placement = inset.identity.clone();
            plot = &inset.child;
        }
        Ok((
            AncestorChain::from_slice(&ancestor_ids),
            placement,
            PanelPath::from_steps(&declaring_steps),
        ))
    }

    fn plot_mut_at(
        &mut self,
        indices: &[usize],
        inset_slots: &[usize],
    ) -> Result<&mut PlotDescription> {
        let mut current = self;
        let (&leaf, parents) = indices.split_last().expect("non-empty plot index chain");
        for &idx in parents {
            current = std::sync::Arc::make_mut(&mut current.placements)
                .canvas_mut(idx)
                .expect("resolved nested Canvas container");
        }
        let plot = std::sync::Arc::make_mut(&mut current.placements)
            .plot_mut(leaf)
            .expect("resolved Plot placement");
        plot.inset_child_mut(inset_slots)
    }

    fn walk_plots_in_tree(
        &self,
        mut visit: impl FnMut(
            &PlotDescription,
            &InstanceId,
            &[InstanceId],
            &[PanelStep],
        ) -> Result<bool>,
    ) -> Result<()> {
        let mut stack = Vec::new();
        reserve_growth(&mut stack, 1, "Canvas plot traversal stack")?;
        let mut ancestor_ids: Vec<InstanceId> = Vec::new();
        let mut prefix_steps: Vec<PanelStep> = Vec::new();
        stack.push(PlotTreeFrame {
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
            if let Some(plot) = canvas.placements.plot(index) {
                let identity = canvas
                    .placements
                    .plot_identity(index)
                    .expect("actual plot placement identity");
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
                stack.push(PlotTreeFrame {
                    canvas: child,
                    next: 0,
                    ancestor_len,
                    prefix_len,
                });
            }
        }
    }

    fn has_multiple_plots(&self) -> Result<bool> {
        let mut count = 0usize;
        self.walk_plots_in_tree(|_, _, _, _| {
            count += 1;
            Ok(count < 2)
        })?;
        Ok(count > 1)
    }

    fn collect_elements_in_tree(
        &self,
        root_id: &InstanceId,
        query: &ElementQuery,
        out: &mut Vec<ElementRef>,
    ) -> Result<()> {
        self.walk_plots_in_tree(|plot, identity, ancestor_ids, declaring_steps| {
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
                    query,
                )?;
                reserve_growth(out, found.len(), "Canvas element query output")?;
                out.extend(found);
                for (slot, inset) in desc.insets_spec().iter().enumerate().rev() {
                    let child = occurrence.inset_child(slot, &inset.identity)?;
                    reserve_growth(&mut stack, 1, "Canvas inset element traversal stack")?;
                    stack.push((&inset.child, child));
                }
            }
            Ok(true)
        })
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

    /// Discover real scientific declarations in the canvas, in an actual panel, or under a parent (`02`).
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
        if let Some(parent) = &query.parent {
            let resolved = self.resolve_plot_for_ref(parent)?;
            return self.query_resolved(&resolved, &query);
        }
        if let Some(panel) = &query.panel {
            if panel.is_root() {
                return Ok(vec![]);
            }
            let resolved = self.resolve_plot_path(panel)?;
            return self.query_resolved(&resolved, &query);
        }
        let mut references = Vec::new();
        self.collect_elements_in_tree(&self.placements.root_id, &query, &mut references)?;
        Ok(references)
    }

    /// Select one actual declaration in the canvas (`02`).
    pub fn element_ref(&self, query: impl Into<ElementQuery>) -> Result<ElementRef> {
        let query = query.into();
        if query.panel.is_none() && query.parent.is_none() && self.has_multiple_plots()? {
            return Err(Error::Data(
                "multiple independent plots; select an actual panel".into(),
            ));
        }
        unique_element(self.elements(query)?)
    }

    /// Read metadata for one live declaration or member-selected reference in the canvas (`02`).
    pub fn element_info(&self, reference: &ElementRef) -> Result<ElementInfo> {
        let resolved = self.resolve_plot_for_ref(reference)?;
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
        let resolved = self.resolve_plot_for_ref(reference)?;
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
        let resolved = self.resolve_plot_for_ref(reference)?;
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
        let mut by_panel: std::collections::BTreeMap<(Vec<usize>, Vec<usize>), Vec<ElementRef>> =
            std::collections::BTreeMap::new();
        let mut scale_plots = std::collections::BTreeSet::new();
        for r in refs {
            let resolved = staged.resolve_plot_for_ref(&r)?;
            if touches_scale_channel {
                scale_plots.insert(resolved.indices.clone());
            }
            by_panel
                .entry((resolved.indices, resolved.inset_slots))
                .or_default()
                .push(r);
        }
        let root_id = staged.placements.root_id.clone();
        for ((indices, inset_slots), group) in by_panel {
            let (ancestors, id, declaring) = staged.plot_identity_at(&indices, &inset_slots)?;
            let plot = staged.plot_mut_at(&indices, &inset_slots)?;
            crate::elements::ops::edit_elements(
                plot, &root_id, &ancestors, &id, &declaring, &group, &edit_list,
            )?;
        }
        if touches_scale_channel {
            super::scale::validate_edited_scale_groups(&staged, scale_plots.iter())?;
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
        let (indices, inset_slots) = {
            let resolved = staged.resolve_plot_for_ref(reference)?;
            (resolved.indices, resolved.inset_slots)
        };
        let (ancestors, id, declaring) = staged.plot_identity_at(&indices, &inset_slots)?;
        let root_id = staged.placements.root_id.clone();
        let plot = staged.plot_mut_at(&indices, &inset_slots)?;
        let _ = crate::elements::ops::replace_element(
            plot,
            &root_id,
            &ancestors,
            &id,
            &declaring,
            reference,
            replacement.into(),
        )?;
        super::scale::validate_edited_scale_groups(&staged, std::iter::once(&indices))?;
        self = staged;
        Ok(self)
    }

    /// Atomically reorder sibling declarations within one placed panel (`02`).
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
                let resolved = self.resolve_plot_for_ref(anchor)?;
                let _ = crate::elements::ops::resolve_ref(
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
        let resolved = self.resolve_plot_for_ref(first)?;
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
        let plot = staged.plot_mut_at(&indices, &inset_slots)?;
        crate::elements::ops::move_elements(
            plot, &root_id, &ancestors, &id, &declaring, &refs, &order,
        )?;
        self = staged;
        Ok(self)
    }

    /// Atomically remove one or more declaration-level layers or child elements (`02`).
    pub fn remove_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        if refs.is_empty() {
            return Ok(self);
        }
        let mut staged = self.clone();
        let mut by_panel: std::collections::BTreeMap<(Vec<usize>, Vec<usize>), Vec<ElementRef>> =
            std::collections::BTreeMap::new();
        let mut scale_plots = std::collections::BTreeSet::new();
        for r in refs {
            let resolved = staged.resolve_plot_for_ref(&r)?;
            scale_plots.insert(resolved.indices.clone());
            by_panel
                .entry((resolved.indices, resolved.inset_slots))
                .or_default()
                .push(r);
        }
        let root_id = staged.placements.root_id.clone();
        for ((indices, inset_slots), group) in by_panel {
            let (ancestors, id, declaring) = staged.plot_identity_at(&indices, &inset_slots)?;
            let plot = staged.plot_mut_at(&indices, &inset_slots)?;
            crate::elements::ops::remove_elements(
                plot, &root_id, &ancestors, &id, &declaring, &group,
            )?;
        }
        super::scale::validate_edited_scale_groups(&staged, scale_plots.iter())?;
        self = staged;
        Ok(self)
    }

    /// Discover all original input roles of the actual independent placements.
    pub fn data_roles(&self) -> Result<Vec<DataRoleInfo>> {
        self.roles_for(self.elements(ElementQuery::root())?)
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
            roles.extend(self.data_roles_at(&reference)?);
        }
        Ok(roles)
    }

    /// Read an original role in the unique primary layer, or use its actual reference.
    pub fn data(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        let selector = selector.into();
        let reference = match &selector {
            DataSelector::Reference(reference) => {
                reference.owner().expect("bound role owner").clone()
            }
            _ => self.element_ref(LayerSlot::Primary)?,
        };
        self.read_element(&reference)?.values(selector)
    }
}
