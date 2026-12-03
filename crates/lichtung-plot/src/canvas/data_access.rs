//! Original inputs of actual placed plots.

use super::Canvas;
use crate::{
    builder::data_access::{check_element_reference, unique_element},
    data::{DataRoleInfo, DataSelector, DataValue},
    elements::{ElementQuery, ElementRef, ElementSnapshot, LayerSlot},
    layout::{PanelPath, PanelStep},
    Error, Result,
};

impl Canvas {
    fn panel_index(&self, panel: &PanelPath) -> Result<usize> {
        if let Some(PanelStep::Cell(row, column)) = panel.steps().first() {
            if self.contains_plot_anchor(*row, *column) {
                let index = row * self.columns + column;
                self.placements
                    .plot(index)
                    .expect("actual plot anchor")
                    .check_panel(&panel.steps()[1..])?;
                return Ok(index);
            }
        }
        Err(Error::Data(
            format!("no actual plot anchor at {panel:?}").into(),
        ))
    }

    fn placed_layers(
        &self,
        index: usize,
        panel: &PanelPath,
        slot: Option<LayerSlot>,
    ) -> Vec<ElementRef> {
        let plot = self.placements.plot(index).expect("actual plot owner");
        let identity = self
            .placements
            .plot_identity(index)
            .expect("actual plot placement identity");
        let declaring = PanelPath::root().panel(index / self.columns, index % self.columns);
        plot.layer_refs(&self.identity, identity, &declaring, panel, slot)
    }

    /// Discover real scientific layers in the canvas or in an actual panel.
    pub fn elements(&self, query: ElementQuery) -> Result<Vec<ElementRef>> {
        if let Some(panel) = query.panel {
            if panel.is_root() {
                return Ok(vec![]);
            }
            let index = self.panel_index(&panel)?;
            return Ok(self.placed_layers(index, &panel, query.slot));
        }
        let mut references = Vec::new();
        for index in 0..self.placements.len() {
            if self.placements.plot(index).is_some() {
                let panel = PanelPath::root().panel(index / self.columns, index % self.columns);
                references.extend(self.placed_layers(index, &panel, query.slot));
            }
        }
        Ok(references)
    }

    /// Select one actual layer in the canvas.
    pub fn element_ref(&self, query: impl Into<ElementQuery>) -> Result<ElementRef> {
        let query = query.into();
        if query.panel.is_none() && self.placements.plots().flatten().count() > 1 {
            return Err(Error::Data(
                "multiple independent plots; select an actual panel".into(),
            ));
        }
        unique_element(self.elements(query)?)
    }

    /// Read the owning declaration at its actual placed address.
    pub fn read_element(&self, reference: &ElementRef) -> Result<ElementSnapshot> {
        let index = self.panel_index(reference.panel()).ok();
        let current = index.and_then(|index| {
            self.placed_layers(index, reference.panel(), Some(reference.layer_slot()))
                .into_iter()
                .next()
        });
        check_element_reference(reference, current)?;
        let index = index.expect("current placed layer");
        Ok(self
            .placements
            .plot(index)
            .expect("actual placed plot")
            .layer_snapshot(reference))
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
