//! Explicit themes on derived panels. The plot owns the slots, not its split
//! controls or the (possibly many) occurrences that inherit from it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::elements::ViewTarget;
use crate::layout::{FacetCell, PanelPath, PanelStep};
use crate::{Error, Result, Theme};

use super::{panel_selection::PanelEdit, Plot, PlotDescription};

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
            let paths = crate::data::source::collect_source(
                entries.iter().map(|(path, _)| Ok(path.clone())),
            )?;
            plot.validate_panel_paths(&paths, PanelEdit::Theme)?;
        }
        Ok(Self(entries))
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Replace the complete explicit theme on selected derived panels.
    /// `None` removes those slots, restoring inheritance from the owning plot.
    pub fn theme_in(
        mut self,
        target: impl Into<ViewTarget>,
        theme: impl Into<Option<Theme>>,
    ) -> Result<Self> {
        let target = target.into();
        if self.description.payload.marginal_top.is_some()
            && crate::plots::marginal::TopPanel::targeted(&target)
        {
            let top = self
                .description
                .payload_mut()
                .marginal_top
                .as_mut()
                .expect("mounted Top");
            top.child.payload_mut().theme = theme.into().map(Arc::new);
            top.theme_edited = true;
            return Ok(self);
        }
        let mut paths = match target {
            ViewTarget::Each => self
                .description
                .select_panels(&crate::layout::PanelSelection::new())?,
            ViewTarget::Facet(cell) => {
                let path = PanelPath::root().facet(cell);
                self.description
                    .validate_panel_paths(std::slice::from_ref(&path), PanelEdit::Theme)?;
                vec![path]
            }
            ViewTarget::Members(paths) => {
                self.description
                    .validate_panel_paths(&paths, PanelEdit::Theme)?;
                paths
            }
        };
        let mut updated = HashSet::new();
        updated
            .try_reserve(paths.len())
            .map_err(|e| Error::Data(format!("theme_in: {e}").into()))?;
        paths.retain(|path| updated.insert(path.clone()));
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
        if let Some(top) = &self.description.payload.marginal_top {
            if crate::plots::marginal::TopPanel::is_top(panel) {
                return Ok(top.child.theme_spec());
            }
        }
        self.description
            .validate_panel_paths(std::slice::from_ref(panel), PanelEdit::Theme)?;
        Ok(self.description.payload.panel_themes.get(panel))
    }
}
