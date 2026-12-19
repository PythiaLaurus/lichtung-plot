//! Supplement the accepted paint batches only where a single batch has
//! more than one logical owner. No visible layer or writer state is added.
use super::AccessibilityRole;
use crate::{
    elements::{LayerKey, LayerSlot},
    layout::PanelPath,
    orchestrator::root::{Root, RootSource},
    Result, Text,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Debug)]
pub(crate) enum Owner {
    Overlay {
        layer: Option<LayerSlot>,
        name: Option<Arc<str>>,
        alt: Option<Arc<str>>,
    },
    Table {
        alt: Option<Arc<str>>,
    },
    Cell {
        role: AccessibilityRole,
        row: Option<usize>,
        column: Option<usize>,
        span: [usize; 2],
    },
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(super) alt: HashMap<PanelPath, Arc<str>>,
    pub(super) directions: HashMap<PanelPath, crate::layout::ReadingDirection>,
    pub(super) results: Arc<[crate::stats::ScientificResultEntry]>,
    pub(super) keys: HashMap<PanelPath, Arc<str>>,
    // Positions in the ordinary body buffer, shared with native paint cuts.
    pub(super) events: Vec<(usize, Option<Owner>)>,
}

pub(crate) fn description(text: Option<&Text>) -> Result<Option<Arc<str>>> {
    text.map(|text| {
        let alt = text
            .semantic_text()
            .map_err(|err| err.with_prefix("alt_text"))?;
        Text::validate_plain_content(&alt, "alt_text")?;
        Ok(Arc::from(alt))
    })
    .transpose()
}

impl Plan {
    pub(crate) fn event(&mut self, offset: usize, owner: Option<&Owner>) -> Result<()> {
        crate::data::source::reserve_source(&mut self.events, 1)?;
        self.events.push((offset, owner.cloned()));
        Ok(())
    }

    pub(crate) fn declarations(&mut self, root: &Root<'_>) -> Result<()> {
        self.results = Arc::clone(&root.scientific_results);
        let top = match root.source {
            RootSource::Canvas(canvas) => {
                if let Some(tags) = canvas.get_auto_panel_tags() {
                    self.directions
                        .insert(PanelPath::root(), tags.get_direction());
                }
                canvas.get_alt_text()
            }
            RootSource::Plot(plot) => plot.alt_text.provided(),
        };
        if let Some(alt) = description(top)? {
            self.alt.insert(PanelPath::root(), alt);
        }
        for level in &root.nested_canvases {
            if let Some(tags) = level.canvas.get_auto_panel_tags() {
                self.directions
                    .insert(level.prefix_path.clone(), tags.get_direction());
            }
            if let Some(alt) = description(level.canvas.get_alt_text())? {
                self.alt.insert(level.prefix_path.clone(), alt);
            }
        }
        for plot in &root.plots {
            crate::operation::check()?;
            let path = plot.scope.panel_path();
            if let LayerKey::Label(key) = &plot.source.payload.series_key {
                let reading = key.reading()?;
                if !reading.missing {
                    self.keys.insert(path.clone(), reading.text.into());
                }
            }
            // A faceted plot has a single declaration above its individual cells.
            let owner = if plot.scope.numeric_owner.original_facet.is_some() && !path.is_root() {
                PanelPath::from_steps(&path.steps()[..path.steps().len() - 1])
            } else {
                path
            };
            if !owner.is_root() && !self.alt.contains_key(&owner) {
                if let Some(alt) = description(plot.source.alt_text.provided())? {
                    self.alt.insert(owner, alt);
                }
            }
        }
        Ok(())
    }
}
