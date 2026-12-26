//! Facet-local channel declarations use original keys, not display ranks.
//! A panel borrows its own prepared measurements for both marks and guides.
use super::{
    AddedLayerContent, FacetRowSlots, LayerSlot, PanelPath, PlotDescription, ScaleRef,
    TrainingSlots, UnitTarget,
};
use crate::{layout::PanelStep, scales::ScaleShare, Error, Result};
use std::sync::Arc;

fn restore_color_component(
    color: &mut super::ColorChannel,
    original: &super::ColorChannel,
    index: usize,
) -> Result<()> {
    let (
        super::ColorChannel::Components {
            values,
            units,
            scale,
        },
        super::ColorChannel::Components {
            values: original_values,
            units: original_units,
            scale: original_scale,
        },
    ) = (color, original)
    else {
        return Err(Error::Data(
            "component target requires a multi-component color channel".into(),
        ));
    };
    let column = values
        .get_mut(index)
        .ok_or_else(|| Error::Data(format!("component index {index} is out of bounds").into()))?;
    let original_column = original_values
        .get(index)
        .ok_or_else(|| Error::Data(format!("component index {index} is out of bounds").into()))?;
    column.clone_from(original_column);
    let unit = units
        .get_mut(index)
        .ok_or_else(|| Error::Data(format!("component index {index} is out of bounds").into()))?;
    let original_unit = original_units
        .get(index)
        .ok_or_else(|| Error::Data(format!("component index {index} is out of bounds").into()))?;
    unit.clone_from(original_unit);
    scale.restore_component_from(original_scale, index)
}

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

    fn facet_scale_cell(key: &ScaleRef) -> Option<&crate::layout::FacetCell> {
        match key.panel().steps() {
            [PanelStep::Facet(cell)] => Some(cell),
            _ => None,
        }
    }

    fn facet_scale_slots_from_mask(
        len: usize,
        mask: Vec<bool>,
        key: &ScaleRef,
    ) -> Result<Vec<usize>> {
        if mask.len() != len {
            return Err(Error::Data(format!("no observations at {key:?}").into()));
        }
        let mut slots = Vec::new();
        for (index, keep) in mask.into_iter().enumerate() {
            crate::operation::check()?;
            if keep {
                if slots.len() == slots.capacity() {
                    let additional = slots.len().max(1);
                    crate::data::source::reserve_source(&mut slots, additional)?;
                }
                slots.push(index);
            }
        }
        if slots.is_empty() {
            return Err(Error::Data(format!("no observations at {key:?}").into()));
        }
        Ok(slots)
    }

    fn facet_scale_slots_with_primary(
        &self,
        key: &ScaleRef,
        len: usize,
        primary: Option<&FacetRowSlots>,
    ) -> Result<Option<Vec<usize>>> {
        let Some(cell) = Self::facet_scale_cell(key) else {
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
        let slots = match self.layer_content(key.slot()) {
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
                let mut selected = Vec::new();
                crate::data::source::reserve_source(&mut selected, slots.len())?;
                for &slot in slots {
                    crate::operation::check()?;
                    if slot >= len {
                        return Err(Error::Data("facet scale row out of bounds".into()));
                    }
                    selected.push(slot);
                }
                if selected.is_empty() {
                    return Err(Error::Data(format!("no observations at {key:?}").into()));
                }
                selected
            }
            Some(AddedLayerContent::Authored(layer)) => {
                let Some(mask) = layer.row_mask(Some(cell)) else {
                    return Ok(None);
                };
                Self::facet_scale_slots_from_mask(len, mask, key)?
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
                if let Some(rows) = primary {
                    let Some((_, slots)) = rows.iter().find(|(other, _)| other == cell) else {
                        return Err(Error::Data(format!("no observations at {key:?}").into()));
                    };
                    let selected =
                        crate::data::source::collect_source(slots.iter().copied().map(Ok))?;
                    if selected.is_empty() {
                        return Err(Error::Data(format!("no observations at {key:?}").into()));
                    }
                    selected
                } else {
                    let mut selected = Vec::new();
                    for index in 0..len {
                        crate::operation::check()?;
                        if spec.original_cell_at(index).as_ref() == Some(cell) {
                            if selected.len() == selected.capacity() {
                                let additional = selected.len().max(1);
                                crate::data::source::reserve_source(&mut selected, additional)?;
                            }
                            selected.push(index);
                        }
                    }
                    if selected.is_empty() {
                        return Err(Error::Data(format!("no observations at {key:?}").into()));
                    }
                    selected
                }
            }
        };
        Ok(Some(slots))
    }

    pub(super) fn facet_scale_slots(
        &self,
        key: &ScaleRef,
        len: usize,
    ) -> Result<Option<Vec<usize>>> {
        self.facet_scale_slots_with_primary(key, len, None)
    }

    fn restrict_scale(&mut self, key: &ScaleRef, slots: &[usize]) -> Result<()> {
        use super::{Channel, ColorChannel, LineWidthDeclaration, PointSizeDeclaration};
        let selected = if key.channel() == Channel::LineColor && key.slot() == LayerSlot::Primary {
            self.path_color_rows(Some(slots))?
        } else {
            None
        };
        let slots = selected.as_deref().unwrap_or(slots);
        let payload = self.payload_mut();
        let color = match key.slot() {
            LayerSlot::Primary => match key.channel() {
                Channel::PointSize => {
                    if let Some(PointSizeDeclaration::Mapped(v, _)) = &mut payload.point_size {
                        return v.select_scale_rows(slots);
                    }
                    None
                }
                Channel::LineWidth => {
                    if let Some(LineWidthDeclaration::Mapped(v, _)) = &mut payload.line_width {
                        return v.select_scale_rows(slots);
                    }
                    None
                }
                Channel::PointColor if payload.point_color.is_none() => {
                    if let super::PlotInput::Beeswarm {
                        color: Some(super::ColorSource::Numeric(values)),
                        ..
                    } = std::sync::Arc::make_mut(&mut payload.input)
                    {
                        return values.select_scale_rows(slots);
                    }
                    None
                }
                Channel::LineColor => payload
                    .path_color
                    .as_mut()
                    .map(crate::scales::PathColor::channel_mut),
                Channel::PointColor => payload.point_color.as_mut(),
                channel => {
                    let Some((_, target)) =
                        super::ALPHAS.into_iter().find(|(ch, _)| *ch == channel)
                    else {
                        return Ok(());
                    };
                    let mut encoding = payload.alpha.get(target).clone();
                    encoding.select_scale_rows(slots)?;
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
                        return layer.source.restrict_scale(&super::primary(key), slots)
                    }
                    AddedLayerContent::Authored(layer) => match key.channel() {
                        Channel::PointSize => {
                            return layer
                                .point_size
                                .as_mut()
                                .expect("size")
                                .0
                                .select_scale_rows(slots)
                        }
                        Channel::LineWidth => {
                            return layer
                                .line_width
                                .as_mut()
                                .expect("width")
                                .0
                                .select_scale_rows(slots)
                        }
                        _ => layer.point_color.as_mut(),
                    },
                }
            }
        };
        match color {
            Some(ColorChannel::Numeric { values, .. }) => values.select_scale_rows(slots),
            Some(ColorChannel::Components { values, .. }) => {
                values[key.component_index().expect("component")].select_scale_rows(slots)
            }
            _ => Ok(()),
        }
    }

    fn restore_local_scale_input(&mut self, original: &Self, key: &ScaleRef) -> Result<()> {
        match key.slot() {
            LayerSlot::Primary => self.restore_primary_scale_input(original, key),
            LayerSlot::Added(id) => self.restore_added_scale_input(original, key, id),
        }
    }

    fn restore_primary_scale_input(&mut self, original: &Self, key: &ScaleRef) -> Result<()> {
        let payload = self.payload_mut();
        match key.channel() {
            super::Channel::PointSize => {
                if let Some(declaration) = original.payload.point_size.clone() {
                    payload.point_size = Some(declaration);
                }
            }
            super::Channel::LineWidth => {
                if let Some(declaration) = original.payload.line_width.clone() {
                    payload.line_width = Some(declaration);
                }
            }
            super::Channel::LineColor => {
                payload.path_color.clone_from(&original.payload.path_color);
                payload
                    .continuous_color_scale
                    .clone_from(&original.payload.continuous_color_scale);
            }
            super::Channel::PointColor | super::Channel::FillColor => {
                if let Some(index) = key.component_index() {
                    let color = payload.point_color.as_mut().ok_or_else(|| {
                        Error::Data(
                            "component target requires a multi-component color channel".into(),
                        )
                    })?;
                    let original_color =
                        original.payload.point_color.as_ref().ok_or_else(|| {
                            Error::Data(
                                "component target requires a multi-component color channel".into(),
                            )
                        })?;
                    restore_color_component(color, original_color, index)?;
                } else {
                    payload
                        .point_color
                        .clone_from(&original.payload.point_color);
                    payload
                        .continuous_color_scale
                        .clone_from(&original.payload.continuous_color_scale);
                    payload
                        .calendar_color_map
                        .clone_from(&original.payload.calendar_color_map);
                    match (original.input_ref(), Arc::make_mut(&mut payload.input)) {
                        (
                            super::PlotInput::Heatmap { fill: source, .. },
                            super::PlotInput::Heatmap { fill, .. },
                        ) => fill.clone_from(source),
                        (
                            super::PlotInput::Beeswarm { color: source, .. },
                            super::PlotInput::Beeswarm { color, .. },
                        ) => color.clone_from(source),
                        _ => {}
                    }
                }
            }
            channel => {
                if let Some((_, target)) = super::ALPHAS
                    .iter()
                    .find(|(candidate, _)| *candidate == channel)
                {
                    payload
                        .alpha
                        .set(*target, original.payload.alpha.get(*target).clone());
                }
            }
        }
        Ok(())
    }

    fn restore_added_scale_input(
        &mut self,
        original: &Self,
        key: &ScaleRef,
        id: usize,
    ) -> Result<()> {
        let Some(original_entry) = original
            .payload
            .added_layers
            .iter()
            .find(|entry| entry.slot == id)
        else {
            return Ok(());
        };
        let Some(entry) = self
            .payload_mut()
            .added_layers
            .iter_mut()
            .find(|entry| entry.slot == id)
        else {
            return Ok(());
        };
        match (&mut entry.content, &original_entry.content) {
            (AddedLayerContent::Authored(layer), AddedLayerContent::Authored(original_layer)) => {
                match key.channel() {
                    super::Channel::PointColor => {
                        if let Some(index) = key.component_index() {
                            let color = layer.point_color.as_mut().ok_or_else(|| {
                                Error::Data(
                                    "component target requires a multi-component color channel"
                                        .into(),
                                )
                            })?;
                            let original_color =
                                original_layer.point_color.as_ref().ok_or_else(|| {
                                    Error::Data(
                                        "component target requires a multi-component color channel"
                                            .into(),
                                    )
                                })?;
                            restore_color_component(color, original_color, index)?;
                        } else {
                            layer.point_color.clone_from(&original_layer.point_color);
                            layer
                                .continuous_color_scale
                                .clone_from(&original_layer.continuous_color_scale);
                        }
                    }
                    super::Channel::PointSize => {
                        layer.point_size.clone_from(&original_layer.point_size);
                    }
                    super::Channel::LineWidth => {
                        layer.line_width.clone_from(&original_layer.line_width);
                    }
                    _ => {}
                }
            }
            (AddedLayerContent::Scientific(layer), AddedLayerContent::Scientific(original)) => {
                layer
                    .source
                    .restore_local_scale_input(&original.source, &super::primary(key))?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn prepare_facet_scales(
        &self,
        copy: &mut Option<Box<Self>>,
        primary_rows: Option<&FacetRowSlots>,
    ) -> Result<()> {
        let mut panels: Vec<PanelPath> = Vec::new();
        for (key, _) in &self.payload.scale_targets {
            if !key.panel().steps().is_empty() && !panels.contains(key.panel()) {
                crate::data::source::reserve_source(&mut panels, 1)?;
                panels.push(key.panel().clone());
            }
        }
        if panels.is_empty() {
            return Ok(());
        }
        // One owner partition supplies every primary facet row selection. Local
        // views therefore never scan the complete table once per target.
        let needs_primary = panels.iter().any(|panel| {
            matches!(panel.steps(), [PanelStep::Facet(_)])
                && self.payload.scale_targets.iter().any(|(key, _)| {
                    key.panel() == panel && self.layer_content(key.slot()).is_none()
                })
        });
        let mut computed_primary: Vec<(crate::layout::FacetCell, Arc<[usize]>)> = Vec::new();
        let primary = match (needs_primary, primary_rows) {
            (false, _) => None,
            (true, Some(rows)) => Some(rows),
            (true, None) => {
                crate::orchestrator::facets::visit_frame_rows(self, |rows, cell| {
                    let needed = panels.iter().any(
                        |panel| matches!(panel.steps(), [PanelStep::Facet(key)] if key == cell),
                    );
                    if !needed {
                        return Ok(());
                    }
                    let Some((slots, _)) = rows.selected() else {
                        return Ok(());
                    };
                    let selected =
                        crate::data::source::collect_source(slots.iter().copied().map(Ok))?;
                    crate::data::source::reserve_source(&mut computed_primary, 1)?;
                    computed_primary.push((cell.clone(), selected.into()));
                    Ok(())
                })?;
                (!computed_primary.is_empty()).then_some(computed_primary.as_slice())
            }
        };
        let mut views = Vec::new();
        for panel in panels {
            crate::operation::check()?;
            // Start from the root-prepared copy so untouched root scale
            // columns and metadata are shared by value identity, not copied
            // once per local color view.
            let mut local = copy.as_deref().unwrap_or(self).clone();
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
                .filter(|(key, _)| key.panel() == &panel)
            {
                let (_, values) = self.scale_input(key)?;
                let slots = self.facet_scale_slots_with_primary(key, values.len(), primary)?;
                let preselected = match slots.as_deref() {
                    None => TrainingSlots::All,
                    Some(slots) => TrainingSlots::Selected(slots),
                };
                let unit = self
                    .effective_unit_for_with(key, values, preselected)?
                    .ok_or_else(|| Error::Data("facet scale requires a source unit".into()))?;
                let root = key.relocated(PanelPath::root(), key.slot());
                // A root target on the same channel is overridden by this
                // local target; restore its original source state before the
                // single conversion to the local physical unit.
                local.restore_local_scale_input(self, &root)?;
                if let Some(slots) = &slots {
                    local.restrict_scale(&root, slots)?;
                }
                local.edit_scale_relation(
                    &root,
                    Some(UnitTarget::Fixed(unit)),
                    self.inherited_relation(key),
                )?;
            }
            let view = local.prepare_scales()?;
            crate::data::source::reserve_source(&mut views, 1)?;
            views.push((panel, view.map_or(local, |v| *v)));
        }
        if !views.is_empty() {
            let root = copy.get_or_insert_with(|| Box::new(self.clone()));
            let views_slot = &mut root.payload_mut().facet_scale_views;
            crate::data::source::reserve_source(views_slot, views.len())?;
            views_slot.extend(views);
        }
        Ok(())
    }
}
