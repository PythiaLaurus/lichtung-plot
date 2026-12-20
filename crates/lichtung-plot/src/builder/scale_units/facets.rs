//! Facet-local channel declarations use original keys, not display ranks.
//! A panel borrows its own prepared measurements for both marks and guides.
use super::{AddedLayerContent, LayerSlot, PanelPath, PlotDescription, ScaleRef, Unit, UnitTarget};
use crate::{layout::PanelStep, scales::ScaleShare, Error, Result};

impl PlotDescription {
    pub(crate) fn scale_view(&self, panel: &PanelPath) -> &Self {
        self.payload
            .facet_scale_views
            .iter()
            .find(|(p, _)| p == panel)
            .map_or(self, |(_, plot)| plot)
    }

    pub(super) fn inherited_scale_policy(&self, key: &ScaleRef) -> Option<&UnitTarget> {
        self.scale_policy(key)
            .or_else(|| self.scale_policy(&key.relocated(PanelPath::root(), key.slot())))
    }

    pub(crate) fn shares_scale(&self, key: &ScaleRef, member: &ScaleRef) -> bool {
        let member = self.normalize_color_scale_ref(member);
        key.slot() == member.slot()
            && key.channel() == member.channel()
            && (member.component_index().is_none()
                || key.component_index() == member.component_index())
            && (key.panel() == member.panel()
                || key.panel().steps().is_empty()
                || member.panel().steps().is_empty())
    }

    pub(crate) fn independent_scale(&self, key: &ScaleRef) -> Result<ScaleRef> {
        let (key, _) = self.scale_input(key)?;
        if self
            .scale_groups_spec()
            .iter()
            .filter(|g| g.share == ScaleShare::Full)
            .flat_map(|g| &g.members)
            .any(|m| self.shares_scale(&key, m))
        {
            return Err(Error::Data(
                format!(
                    "{key:?} belongs to a full scale_group; set a common target before sharing"
                )
                .into(),
            ));
        }
        Ok(key)
    }

    pub(super) fn facet_scale_rows(&self, key: &ScaleRef, len: usize) -> Result<Option<Vec<bool>>> {
        let [PanelStep::Facet(cell)] = key.panel().steps() else {
            return Ok(None);
        };
        if let Some((_, target)) = super::ALPHAS
            .iter()
            .find(|(channel, _)| *channel == key.channel())
        {
            let owner = match self.layer_content(key.slot()) {
                Some(AddedLayerContent::Scientific(layer)) => &layer.source,
                _ => self,
            };
            if owner
                .payload
                .alpha
                .get(*target)
                .get_observations()
                .is_none()
            {
                return Err(Error::Data(
                    "facet-local alpha requires observation values".into(),
                ));
            }
        }
        let rows = match self.layer_content(key.slot()) {
            Some(AddedLayerContent::Scientific(layer)) => {
                let selection = crate::orchestrator::scientific_overlay::build_row_selection(
                    layer,
                    Some(cell),
                    None,
                )?
                .ok_or_else(|| Error::Data(format!("no observations at {key:?}").into()))?;
                let Some((slots, _)) = selection.selected() else {
                    return Ok(None);
                };
                let mut rows = vec![false; len];
                for &slot in slots {
                    *rows
                        .get_mut(slot)
                        .ok_or_else(|| Error::Data("facet scale row out of bounds".into()))? = true;
                }
                rows
            }
            Some(AddedLayerContent::Authored(layer)) => {
                let Some(mask) = layer.row_mask(Some(cell)) else {
                    return Ok(None);
                };
                mask
            }
            None => {
                let spec = self
                    .facet_spec()
                    .ok_or_else(|| Error::Data("scale requires a facet".into()))?;
                if key.slot() != LayerSlot::Primary || len != self.row_count() {
                    return Err(Error::Data(
                        "local targets require an observation scale in this facet".into(),
                    ));
                }
                crate::data::source::collect_source((0..len).map(|i| {
                    crate::operation::check()?;
                    Ok(spec.original_cell_at(i).as_ref() == Some(cell))
                }))?
            }
        };
        if rows.len() != len || !rows.iter().any(|&v| v) {
            return Err(Error::Data(format!("no observations at {key:?}").into()));
        }
        Ok(Some(rows))
    }

    fn restrict_scale(&mut self, key: &ScaleRef, rows: Vec<bool>) -> Result<()> {
        use super::{Channel, ColorChannel, LineWidthDeclaration, PointSizeDeclaration};
        let payload = self.payload_mut();
        let color = match key.slot() {
            LayerSlot::Primary => match key.channel() {
                Channel::PointSize => {
                    if let Some(PointSizeDeclaration::Mapped(v, _)) = &mut payload.point_size {
                        return v.select_scale_rows(rows);
                    } else {
                        None
                    }
                }
                Channel::LineWidth => {
                    if let Some(LineWidthDeclaration::Mapped(v, _)) = &mut payload.line_width {
                        return v.select_scale_rows(rows);
                    } else {
                        None
                    }
                }
                Channel::PointColor if payload.point_color.is_none() => {
                    if let super::PlotInput::Beeswarm {
                        color: Some(super::ColorSource::Numeric(values)),
                        ..
                    } = std::sync::Arc::make_mut(&mut payload.input)
                    {
                        return values.select_scale_rows(rows);
                    }
                    None
                }
                Channel::PointColor => payload.point_color.as_mut(),
                channel => {
                    let Some((_, target)) =
                        super::ALPHAS.into_iter().find(|(ch, _)| *ch == channel)
                    else {
                        return Ok(());
                    };
                    let mut encoding = payload.alpha.get(target).clone();
                    encoding.select_scale_rows(rows)?;
                    payload.alpha.set(target, encoding);
                    return Ok(());
                }
            },
            LayerSlot::Added(id) => {
                let layer = &mut payload
                    .added_layers
                    .iter_mut()
                    .find(|e| e.slot == id)
                    .expect("validated scale slot")
                    .content;
                match layer {
                    AddedLayerContent::Scientific(layer) => {
                        return layer.source.restrict_scale(&super::primary(key), rows)
                    }
                    AddedLayerContent::Authored(layer) => match key.channel() {
                        Channel::PointSize => {
                            return layer
                                .point_size
                                .as_mut()
                                .expect("size")
                                .0
                                .select_scale_rows(rows)
                        }
                        Channel::LineWidth => {
                            return layer
                                .line_width
                                .as_mut()
                                .expect("width")
                                .0
                                .select_scale_rows(rows)
                        }
                        _ => layer.point_color.as_mut(),
                    },
                }
            }
        };
        match color {
            Some(ColorChannel::Numeric { values, .. }) => values.select_scale_rows(rows),
            Some(ColorChannel::Components { values, .. }) => {
                values[key.component_index().expect("component")].select_scale_rows(rows)
            }
            _ => Ok(()),
        }
    }

    pub(super) fn prepare_facet_scales(
        &self,
        copy: &mut Option<Box<Self>>,
        axes: Option<[Option<&Unit>; 2]>,
    ) -> Result<()> {
        let mut panels = Vec::new();
        for (key, _) in &self.payload.scale_targets {
            if !key.panel().steps().is_empty() && !panels.contains(&key.panel()) {
                panels.push(key.panel());
            }
        }
        for panel in panels {
            crate::operation::check()?;
            let mut local = self.clone();
            let payload = local.payload_mut();
            payload
                .scale_targets
                .retain(|(key, _)| key.panel().steps().is_empty());
            payload.scale_groups.clear();
            payload.facet_scale_views.clear();
            for (key, _) in self
                .payload
                .scale_targets
                .iter()
                .filter(|(key, _)| key.panel() == panel)
            {
                let (_, values) = self.scale_input(key)?;
                let unit = self
                    .effective_unit_for(key, values)?
                    .ok_or_else(|| Error::Data("facet scale requires a source unit".into()))?;
                let root = key.relocated(PanelPath::root(), key.slot());
                if let Some(rows) = self.facet_scale_rows(key, values.len())? {
                    local.restrict_scale(&root, rows)?;
                }
                local.edit_scale_relation(
                    &root,
                    Some(UnitTarget::Fixed(unit)),
                    self.inherited_relation(key),
                )?;
            }
            let view = match axes {
                Some(shared) => local.measured_copy_with(shared)?,
                None => local.prepare_scales()?,
            };
            copy.get_or_insert_with(|| Box::new(self.clone()))
                .payload_mut()
                .facet_scale_views
                .push((panel.clone(), view.map_or(local, |v| *v)));
        }
        Ok(())
    }
}
