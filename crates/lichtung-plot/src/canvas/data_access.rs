//! Original inputs of actual placed plots.

use super::Canvas;
use crate::{
    builder::data_access::unique_element,
    data::{DataRoleInfo, DataSelector, DataValue},
    elements::{
        ElementEdit, ElementInfo, ElementProperties, ElementQuery, ElementRef, ElementSnapshot,
        LayerOrder, LayerSlot,
    },
    layout::PanelPath,
    Error, Result,
};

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
            .map(|idx| (idx / self.columns, idx % self.columns))
    }

    fn canonical_panel_paths(&self, index: usize, panel: &PanelPath) -> (PanelPath, PanelPath) {
        let declaring = PanelPath::root().panel(index / self.columns, index % self.columns);
        let mut steps = declaring.steps().to_vec();
        steps.extend_from_slice(&panel.steps()[1..]);
        (declaring, PanelPath::from_steps(&steps))
    }

    fn query_placed(
        &self,
        index: usize,
        panel: &PanelPath,
        query: &ElementQuery,
    ) -> Result<Vec<ElementRef>> {
        let plot = self.placements.plot(index).expect("actual plot owner");
        let identity = self
            .placements
            .plot_identity(index)
            .expect("actual plot placement identity");
        let (declaring, canonical) = self.canonical_panel_paths(index, panel);
        crate::elements::ops::query_elements(
            plot,
            &self.placements.root_id,
            identity,
            &declaring,
            &canonical,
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
            let index = self.panel_index(parent.panel())?;
            return self.query_placed(index, parent.panel(), &query);
        }
        if let Some(panel) = &query.panel {
            if panel.is_root() {
                return Ok(vec![]);
            }
            let index = self.panel_index(panel)?;
            return self.query_placed(index, panel, &query);
        }
        let mut references = Vec::new();
        for index in 0..self.placements.len() {
            if self.placements.plot(index).is_some() {
                let panel = PanelPath::root().panel(index / self.columns, index % self.columns);
                references.extend(self.query_placed(index, &panel, &query)?);
            }
        }
        Ok(references)
    }

    /// Select one actual declaration in the canvas (`02`).
    pub fn element_ref(&self, query: impl Into<ElementQuery>) -> Result<ElementRef> {
        let query = query.into();
        if query.panel.is_none()
            && query.parent.is_none()
            && self.placements.plots().flatten().count() > 1
        {
            return Err(Error::Data(
                "multiple independent plots; select an actual panel".into(),
            ));
        }
        unique_element(self.elements(query)?)
    }

    /// Read metadata for one live declaration or member-selected reference in the canvas (`02`).
    pub fn element_info(&self, reference: &ElementRef) -> Result<ElementInfo> {
        let index = self.panel_index(reference.panel())?;
        let plot = self.placements.plot(index).expect("actual placed plot");
        let identity = self
            .placements
            .plot_identity(index)
            .expect("actual plot identity");
        let (declaring, _) = self.canonical_panel_paths(index, reference.panel());
        crate::elements::ops::element_info(
            plot,
            &self.placements.root_id,
            identity,
            &declaring,
            reference,
        )
    }

    /// Read local property directives for one live declaration or member in the canvas (`02`).
    pub fn element_properties(&self, reference: &ElementRef) -> Result<ElementProperties> {
        let index = self.panel_index(reference.panel())?;
        let plot = self.placements.plot(index).expect("actual placed plot");
        let identity = self
            .placements
            .plot_identity(index)
            .expect("actual plot identity");
        let (declaring, _) = self.canonical_panel_paths(index, reference.panel());
        crate::elements::ops::element_properties(
            plot,
            &self.placements.root_id,
            identity,
            &declaring,
            reference,
        )
    }

    /// Read the owning declaration at its actual placed address (`02`).
    pub fn read_element(&self, reference: &ElementRef) -> Result<ElementSnapshot> {
        let index = self.panel_index(reference.panel())?;
        let plot = self.placements.plot(index).expect("actual placed plot");
        let identity = self
            .placements
            .plot_identity(index)
            .expect("actual plot identity");
        let (declaring, _) = self.canonical_panel_paths(index, reference.panel());
        crate::elements::ops::read_element(
            plot,
            &self.placements.root_id,
            identity,
            &declaring,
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
        let mut by_panel: std::collections::BTreeMap<usize, Vec<ElementRef>> =
            std::collections::BTreeMap::new();
        for r in refs {
            let idx = staged.panel_index(r.panel())?;
            by_panel.entry(idx).or_default().push(r);
        }
        let root_id = staged.placements.root_id.clone();
        let cols = staged.columns;
        for (idx, group) in by_panel {
            let id = staged.placements.plot_identity(idx).expect("id").clone();
            let declaring = PanelPath::root().panel(idx / cols, idx % cols);
            let plot = std::sync::Arc::make_mut(&mut staged.placements)
                .plot_mut(idx)
                .expect("plot");
            crate::elements::ops::edit_elements(
                plot, &root_id, &id, &declaring, &group, &edit_list,
            )?;
        }
        if touches_scale_channel && !staged.scale_groups.is_empty() {
            let reconciled = staged.reconcile_all_scale_groups(&staged.scale_groups)?;
            let placements = std::sync::Arc::make_mut(&mut staged.placements);
            Self::install_reconciled_scales(placements, &reconciled);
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
        let idx = self.panel_index(reference.panel())?;
        let id = self.placements.plot_identity(idx).expect("id").clone();
        let declaring = PanelPath::root().panel(idx / self.columns, idx % self.columns);
        let root_id = self.placements.root_id.clone();
        let plot = std::sync::Arc::make_mut(&mut self.placements)
            .plot_mut(idx)
            .expect("plot");
        let _ = crate::elements::ops::replace_element(
            plot,
            &root_id,
            &id,
            &declaring,
            reference,
            replacement.into(),
        )?;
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
            return Ok(self);
        };
        let idx = self.panel_index(first.panel())?;
        for r in &refs[1..] {
            if self.panel_index(r.panel())? != idx {
                return Err(Error::Data(
                    "move_elements() requires all targets to be siblings inside the same panel"
                        .into(),
                ));
            }
        }
        let id = self.placements.plot_identity(idx).expect("id").clone();
        let declaring = PanelPath::root().panel(idx / self.columns, idx % self.columns);
        let root_id = self.placements.root_id.clone();
        let plot = std::sync::Arc::make_mut(&mut self.placements)
            .plot_mut(idx)
            .expect("plot");
        crate::elements::ops::move_elements(plot, &root_id, &id, &declaring, &refs, &order)?;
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
        let mut by_panel: std::collections::BTreeMap<usize, Vec<ElementRef>> =
            std::collections::BTreeMap::new();
        for r in refs {
            let idx = staged.panel_index(r.panel())?;
            by_panel.entry(idx).or_default().push(r);
        }
        let root_id = staged.placements.root_id.clone();
        let cols = staged.columns;
        for (idx, group) in by_panel {
            let id = staged.placements.plot_identity(idx).expect("id").clone();
            let declaring = PanelPath::root().panel(idx / cols, idx % cols);
            let plot = std::sync::Arc::make_mut(&mut staged.placements)
                .plot_mut(idx)
                .expect("plot");
            crate::elements::ops::remove_elements(plot, &root_id, &id, &declaring, &group)?;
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
