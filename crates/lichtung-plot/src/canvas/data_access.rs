//! Original inputs of actual placed plots.

use super::Canvas;
use crate::{
    builder::{data_access::unique_element, PlotDescription},
    data::{DataRoleInfo, DataSelector, DataValue, InstanceId},
    elements::{
        AncestorChain, ElementEdit, ElementInfo, ElementProperties, ElementQuery, ElementRef,
        ElementSnapshot, LayerAnchor, LayerOrder, LayerSlot,
    },
    layout::{PanelPath, PanelStep},
    Error, Result,
};

struct ResolvedPlot<'a> {
    indices: Vec<usize>,
    ancestors: AncestorChain,
    plot: &'a PlotDescription,
    placement: &'a InstanceId,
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
            let Some(step) = steps.get(cursor) else {
                return Err(Error::Data(
                    format!("no actual plot anchor at {panel:?}").into(),
                ));
            };
            let idx = current.placements.resolve_step(step)?;
            indices.push(idx);
            declaring_steps.extend_from_slice(current.placements.owner_path(idx).steps());
            cursor += 1;
            if let Some(child) = current.placements.canvas(idx) {
                let owner_id = current
                    .placements
                    .owner_identity(idx)
                    .expect("configured nested Canvas owner identity");
                ancestor_ids.push(owner_id.clone());
                current = child;
                continue;
            }
            let plot = current
                .placements
                .plot(idx)
                .ok_or_else(|| Error::Data(format!("no actual plot anchor at {panel:?}").into()))?;
            let tail = &steps[cursor..];
            plot.check_panel(tail)?;
            let placement = current
                .placements
                .plot_identity(idx)
                .expect("actual plot placement identity");
            let declaring_panel = PanelPath::from_steps(&declaring_steps);
            let mut canonical_steps = declaring_steps;
            canonical_steps.extend_from_slice(tail);
            let canonical_panel = PanelPath::from_steps(&canonical_steps);
            return Ok(ResolvedPlot {
                indices,
                ancestors: AncestorChain::from_slice(&ancestor_ids),
                plot,
                placement,
                declaring_panel,
                canonical_panel,
            });
        }
    }

    pub(super) fn verify_local_element_ref(&self, reference: &ElementRef) -> Result<()> {
        self.resolve_plot_for_ref(reference).map(|_| ())
    }

    fn resolve_plot_for_ref(&self, reference: &ElementRef) -> Result<ResolvedPlot<'_>> {
        if reference.root_id() != &self.placements.root_id {
            return Err(crate::elements::ops::stale_ref_error(reference));
        }
        let resolved = self
            .resolve_plot_path(reference.panel())
            .map_err(|_| crate::elements::ops::stale_ref_error(reference))?;
        if resolved.ancestors != *reference.ancestors()
            || resolved.placement != reference.placement_id()
            || resolved.declaring_panel != *reference.declaring_panel()
        {
            return Err(crate::elements::ops::stale_ref_error(reference));
        }
        Ok(resolved)
    }

    fn plot_identity_at(&self, indices: &[usize]) -> (AncestorChain, InstanceId, PanelPath) {
        let mut current = self;
        let (&leaf, parents) = indices.split_last().expect("non-empty plot index chain");
        let mut ancestor_ids = Vec::with_capacity(parents.len());
        let mut declaring_steps = Vec::with_capacity(indices.len());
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
        let id = current
            .placements
            .plot_identity(leaf)
            .expect("resolved Plot placement identity")
            .clone();
        declaring_steps.extend_from_slice(current.placements.owner_path(leaf).steps());
        (
            AncestorChain::from_slice(&ancestor_ids),
            id,
            PanelPath::from_steps(&declaring_steps),
        )
    }

    fn plot_mut_at(&mut self, indices: &[usize]) -> &mut PlotDescription {
        let mut current = self;
        let (&leaf, parents) = indices.split_last().expect("non-empty plot index chain");
        for &idx in parents {
            current = std::sync::Arc::make_mut(&mut current.placements)
                .canvas_mut(idx)
                .expect("resolved nested Canvas container");
        }
        std::sync::Arc::make_mut(&mut current.placements)
            .plot_mut(leaf)
            .expect("resolved Plot placement")
    }

    fn reconcile_scale_groups_at(&mut self, path: &[usize]) -> Result<()> {
        let mut current = self;
        for &idx in path {
            current = std::sync::Arc::make_mut(&mut current.placements)
                .canvas_mut(idx)
                .expect("resolved nested Canvas container");
        }
        let has_groups = !current.scale_groups.is_empty()
            || current
                .placements
                .plots()
                .flatten()
                .any(|plot| !plot.scale_groups_spec().is_empty());
        if !has_groups {
            return Ok(());
        }
        let reconciled = current.reconcile_all_scale_groups(&current.scale_groups)?;
        let placements = std::sync::Arc::make_mut(&mut current.placements);
        Self::install_reconciled_scales(placements, &reconciled);
        Ok(())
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
            let ancestors = AncestorChain::from_slice(ancestor_ids);
            let declaring = PanelPath::from_steps(declaring_steps);
            let found = crate::elements::ops::query_elements(
                plot, root_id, &ancestors, identity, &declaring, &declaring, query,
            )?;
            reserve_growth(out, found.len(), "Canvas element query output")?;
            out.extend(found);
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
            resolved.placement,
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
            resolved.placement,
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
            resolved.placement,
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
            resolved.placement,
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
        let mut by_panel: std::collections::BTreeMap<Vec<usize>, Vec<ElementRef>> =
            std::collections::BTreeMap::new();
        let mut scale_canvases = std::collections::BTreeSet::new();
        for r in refs {
            let resolved = staged.resolve_plot_for_ref(&r)?;
            if touches_scale_channel {
                let owners = resolved.indices.len() - 1;
                scale_canvases.insert(resolved.indices[..owners].to_vec());
            }
            by_panel.entry(resolved.indices).or_default().push(r);
        }
        let root_id = staged.placements.root_id.clone();
        for (indices, group) in by_panel {
            let (ancestors, id, declaring) = staged.plot_identity_at(&indices);
            let plot = staged.plot_mut_at(&indices);
            crate::elements::ops::edit_elements(
                plot, &root_id, &ancestors, &id, &declaring, &group, &edit_list,
            )?;
        }
        if touches_scale_channel {
            for path in scale_canvases {
                staged.reconcile_scale_groups_at(&path)?;
            }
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
        let indices = staged.resolve_plot_for_ref(reference)?.indices;
        let owners = indices.len() - 1;
        let owner_path = indices[..owners].to_vec();
        let (ancestors, id, declaring) = staged.plot_identity_at(&indices);
        let root_id = staged.placements.root_id.clone();
        let plot = staged.plot_mut_at(&indices);
        let _ = crate::elements::ops::replace_element(
            plot,
            &root_id,
            &ancestors,
            &id,
            &declaring,
            reference,
            replacement.into(),
        )?;
        staged.reconcile_scale_groups_at(&owner_path)?;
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
                    resolved.placement,
                    &resolved.declaring_panel,
                    anchor,
                )?;
            }
            return Ok(self);
        };
        let indices = self.resolve_plot_for_ref(first)?.indices;
        for r in &refs[1..] {
            if self.resolve_plot_for_ref(r)?.indices != indices {
                return Err(Error::Data(
                    "move_elements() requires all targets to be siblings inside the same panel"
                        .into(),
                ));
            }
        }
        let mut staged = self.clone();
        let (ancestors, id, declaring) = staged.plot_identity_at(&indices);
        let root_id = staged.placements.root_id.clone();
        let plot = staged.plot_mut_at(&indices);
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
        let mut by_panel: std::collections::BTreeMap<Vec<usize>, Vec<ElementRef>> =
            std::collections::BTreeMap::new();
        let mut scale_canvases = std::collections::BTreeSet::new();
        for r in refs {
            let indices = staged.resolve_plot_for_ref(&r)?.indices;
            let owners = indices.len() - 1;
            scale_canvases.insert(indices[..owners].to_vec());
            by_panel.entry(indices).or_default().push(r);
        }
        let root_id = staged.placements.root_id.clone();
        for (indices, group) in by_panel {
            let (ancestors, id, declaring) = staged.plot_identity_at(&indices);
            let plot = staged.plot_mut_at(&indices);
            crate::elements::ops::remove_elements(
                plot, &root_id, &ancestors, &id, &declaring, &group,
            )?;
        }
        for path in scale_canvases {
            staged.reconcile_scale_groups_at(&path)?;
        }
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
