//! Explicit themes on derived panels. The plot owns the slots, not its split
//! controls or the (possibly many) occurrences that inherit from it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::elements::ViewTarget;
use crate::layout::{FacetCell, PanelPath, PanelStep};
use crate::{Error, Result, Theme};

use super::{Plot, PlotDescription};

#[derive(Clone, Default)]
pub(crate) struct PanelThemes(Vec<(PanelPath, Arc<Theme>)>);

impl PanelThemes {
    pub(crate) fn entries(&self) -> &[(PanelPath, Arc<Theme>)] {
        &self.0
    }

    pub(crate) fn get(&self, path: &PanelPath) -> Option<&Theme> {
        self.0
            .iter()
            .find(|(key, _)| key == path)
            .map(|(_, theme)| theme.as_ref())
    }

    pub(crate) fn facets(&self) -> Result<HashMap<&FacetCell, &Theme>> {
        let mut index = HashMap::new();
        index
            .try_reserve(self.0.len())
            .map_err(|e| Error::Data(format!("panel themes: {e}").into()))?;
        for (path, theme) in &self.0 {
            crate::operation::check()?;
            if let [PanelStep::Facet(cell)] = path.steps() {
                index.insert(cell, theme.as_ref());
            }
        }
        Ok(index)
    }

    pub(super) fn restore(
        plot: &PlotDescription,
        entries: Vec<(PanelPath, Arc<Theme>)>,
    ) -> Result<Self> {
        if !entries.is_empty() {
            let paths = ViewTarget::members(entries.iter().map(|(path, _)| path.clone()))?;
            selected(plot, paths)?;
        }
        Ok(Self(entries))
    }
}

fn selected(plot: &PlotDescription, target: ViewTarget) -> Result<Vec<PanelPath>> {
    let spec = plot
        .facet_spec()
        .ok_or_else(|| Error::Data("theme_in requires a faceted plot".into()))?;
    let mut paths = match target {
        ViewTarget::Each => {
            let mut seen = HashSet::new();
            let mut all = Vec::new();
            for slot in 0..plot.row_count() {
                crate::operation::check()?;
                let cell = spec.original_cell_at(slot).ok_or_else(|| {
                    Error::Data(format!("theme_in: missing facet key at slot {slot}").into())
                })?;
                seen.try_reserve(1)
                    .map_err(|e| Error::Data(format!("theme_in: {e}").into()))?;
                if seen.insert(cell.clone()) {
                    crate::data::source::reserve_source(&mut all, 1)?;
                    all.push(PanelPath::root().facet(cell));
                }
            }
            if all.is_empty() {
                return Err(Error::Data("theme_in requires at least one panel".into()));
            }
            return Ok(all);
        }
        ViewTarget::Facet(cell) => vec![PanelPath::root().facet(cell)],
        ViewTarget::Members(paths) => paths,
    };
    if paths.is_empty() {
        return Err(Error::Data("theme_in requires at least one panel".into()));
    }
    let mut seen = HashSet::new();
    seen.try_reserve(paths.len())
        .map_err(|e| Error::Data(format!("theme_in: {e}").into()))?;
    paths.retain(|path| seen.insert(path.clone()));
    for path in &paths {
        let [PanelStep::Facet(_)] = path.steps() else {
            return Err(Error::Data(
                format!("theme_in: expected a local facet path, got {path:?}").into(),
            ));
        };
    }
    // Resolve whole batches in one scan, including sparse grids.
    if paths.len() > 1 {
        for slot in 0..plot.row_count() {
            crate::operation::check()?;
            if let Some(cell) = spec.original_cell_at(slot) {
                seen.remove(&PanelPath::root().facet(cell));
                if seen.is_empty() {
                    return Ok(paths);
                }
            }
        }
    }
    for path in &paths {
        if seen.contains(path) {
            let [PanelStep::Facet(cell)] = path.steps() else {
                unreachable!()
            };
            if !spec.contains_panel(cell) {
                crate::elements::overlay::validate_facet_cell_exists(spec, cell, "theme_in")?;
            }
        }
    }
    Ok(paths)
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Replace the complete explicit theme on selected derived panels.
    /// `None` removes those slots, restoring inheritance from the owning plot.
    pub fn theme_in(
        mut self,
        target: impl Into<ViewTarget>,
        theme: impl Into<Option<Theme>>,
    ) -> Result<Self> {
        let paths = selected(&self.description, target.into())?;
        let mut updated = HashSet::new();
        updated
            .try_reserve(paths.len())
            .map_err(|e| Error::Data(format!("theme_in: {e}").into()))?;
        updated.extend(&paths);
        let entries = &mut self.description.payload_mut().panel_themes.0;
        entries.retain(|(path, _)| !updated.contains(path));
        if let Some(theme) = theme.into() {
            let theme = Arc::new(theme);
            crate::data::source::reserve_source(entries, paths.len())?;
            entries.extend(paths.into_iter().map(|path| (path, Arc::clone(&theme))));
        }
        Ok(self)
    }

    /// Read the panel's explicit slot, without resolving any parent theme.
    pub fn get_theme_in(&self, panel: &PanelPath) -> Result<Option<&Theme>> {
        selected(&self.description, ViewTarget::panel(panel.clone()))?;
        Ok(self.description.payload.panel_themes.get(panel))
    }
}
