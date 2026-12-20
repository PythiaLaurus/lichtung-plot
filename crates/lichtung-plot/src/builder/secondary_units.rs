//! Resolve each measurement against its actual owner. A secondary slot can
//! host several independent sources; a converted slot never owns data.
use super::{merge_axis_options, AddedLayerContent, PlotDescription};
use crate::{
    coordinates::{AxisOptions, AxisRef, SecondaryAxis},
    elements::ViewTarget,
    layout::AuthoredAxisSpec,
    units::Unit,
    Error, Result,
};

impl PlotDescription {
    pub(super) fn secondary_reference(&self, side: usize, manual: bool) -> Result<Option<Unit>> {
        let fixed = self
            .target_unit(side)
            .and_then(crate::units::UnitTarget::fixed_unit);
        if fixed.is_some() || !manual {
            return Ok(self.configuration_unit(side).cloned());
        }
        let mut reference = self.source_unit(side);
        self.visit_measurements(side, None, reference, |unit, _, _| {
            if let Some(unit) = unit {
                if let Some(first) = reference {
                    if !first.same_representation(unit) {
                        return Err(Error::Data(format!(
                            "{} axis mixes {} and {}; set a fixed target before installing a manual secondary transform",
                            ["x", "y"][side], first.expression(), unit.expression()).into()));
                    }
                } else {
                    reference = Some(unit);
                }
            }
            Ok(())
        })?;
        Ok(reference.cloned())
    }

    /// Also called on first source binding and on recipe rebind. An existing
    /// reference survives changes of the primary display policy.
    pub(super) fn capture_secondary_references(&mut self, side: usize) -> Result<()> {
        let parallel = |axis: &SecondaryAxis| axis.side().is_horizontal() == (side == 0);
        let pending = self.secondary_axes_spec().iter().any(|axis| {
            parallel(axis) && axis.get_transform().is_some() && axis.get_input_unit().is_none()
        });
        let reference = self.secondary_reference(side, pending)?;
        if let Some(unit) = &reference {
            let relation = self.axis_equivalency(side);
            let primary = [AxisRef::X, AxisRef::Y][side].clone();
            let payload = self.payload_mut();
            for axis in &mut payload.secondary_axes {
                if parallel(axis) && axis.is_converted() {
                    axis.capture_reference(Some(unit)).map_err(|err| {
                        err.with_prefix(&format!("secondary axis {:?}", axis.side()))
                    })?;
                }
            }
            for (_, axis, options) in &mut payload.local_axis_overrides {
                if *axis == primary {
                    options.capture_in(unit, relation);
                }
            }
        }
        self.capture_layer_sources(side);
        self.capture_independent_references(side)
    }

    /// Bind a bare layer to its actual owner once. Reading or moving the
    /// attachment must retain that source, even after a display edit.
    pub(super) fn capture_layer_sources(&mut self, side: usize) {
        for index in 0..self.added_layers_spec().len() {
            let AddedLayerContent::Scientific(layer) = &self.added_layers_spec()[index].content
            else {
                continue;
            };
            if layer.source.source_unit(side).is_some()
                || layer
                    .source
                    .measurement(side)
                    .is_none_or(|v| v.variable_units().is_some())
            {
                continue;
            }
            let axis = [layer.x_axis.as_ref(), layer.y_axis.as_ref()][side];
            let source = if let Some(key @ AxisRef::Secondary { .. }) = axis {
                self.local_axis_overrides_spec()
                    .iter()
                    .rev()
                    .find(|(selector, owner, edit)| {
                        owner == key
                            && matches!(selector, ViewTarget::Each)
                            && (edit.get_unit().is_some() || edit.patch.unit_clear)
                    })
                    .map_or_else(
                        || {
                            self.get_secondary_axis_spec(key)?
                                .get_independent()?
                                .get_unit()
                        },
                        |(_, _, edit)| edit.get_unit(),
                    )
            } else {
                self.source_unit(side)
            };
            if let Some(unit) = source.cloned() {
                let AddedLayerContent::Scientific(layer) =
                    &mut self.payload_mut().added_layers[index].content
                else {
                    unreachable!("scientific attachment")
                };
                layer.source.payload_mut().axes[side].units_mut().source = Some(unit);
            }
        }
    }

    /// A previously empty slot can acquire a single scientific reference
    /// from its first typed overlay. This does not give other layers a default.
    fn independent_reference(
        &self,
        side: usize,
        key: &AxisRef,
        options: &AxisOptions,
    ) -> Result<Option<Unit>> {
        if let Some(unit) = options.reference() {
            return Ok(Some(unit.clone()));
        }
        let mut reference: Option<&Unit> = None;
        self.visit_measurements(side, Some(key), None, |unit, _, _| {
            if let Some(unit) = unit {
                if reference.is_some_and(|first| !first.same_representation(unit)) {
                    return Err(Error::Data(format!("{key:?}: mixed sources require quantities or a fixed target for numeric positions").into()));
                }
                reference = Some(unit);
            }
            Ok(())
        })?;
        Ok(reference.cloned())
    }

    fn capture_independent_references(&mut self, direction: usize) -> Result<()> {
        let mut indices = std::collections::HashMap::new();
        for slot in 0..self.secondary_axes_spec().len() {
            let axis = &self.secondary_axes_spec()[slot];
            let side = axis.side();
            if side.is_horizontal() != (direction == 0) {
                continue;
            }
            let index = indices.entry(side).or_insert(0);
            let key = AxisRef::secondary(side, *index);
            *index += 1;
            let Some(options) = axis.get_independent() else {
                continue;
            };
            let relation = options.get_equivalency();
            if !options.has_pending_positions()
                && !self
                    .local_axis_overrides_spec()
                    .iter()
                    .any(|(_, owner, edit)| *owner == key && edit.has_pending_positions())
            {
                continue;
            }
            let Some(unit) = self.independent_reference(direction, &key, options)? else {
                continue;
            };
            let payload = self.payload_mut();
            payload.secondary_axes[slot]
                .options_mut()
                .capture_in(&unit, relation);
            for (_, owner, edit) in &mut payload.local_axis_overrides {
                if *owner == key {
                    edit.capture_in(&unit, relation);
                }
            }
        }
        Ok(())
    }

    /// A primary source/target change belongs to the scientific owner before
    /// training. Other edits remain in the ordered panel-local patch stream.
    pub(super) fn capture_local_units(
        &mut self,
        target: &ViewTarget,
        axis: &AxisRef,
        edit: &mut AxisOptions,
    ) -> Result<()> {
        let common = matches!(target, ViewTarget::Each) || self.is_single_scientific_area();
        let policy = edit.get_unit().is_some()
            || edit.patch.unit_clear
            || edit.get_target_unit().is_some()
            || edit.patch.target_unit_clear;
        match axis {
            AxisRef::X | AxisRef::Y => {
                self.capture_primary_edit(target, axis, edit, common, policy)?;
            }
            AxisRef::Secondary { .. } => {
                let base = self
                    .get_secondary_axis_spec(axis)
                    .ok_or_else(|| Error::Data(format!("{target:?}: missing {axis:?}").into()))?;
                if policy
                    && !common
                    && !base.is_converted()
                    && (!self.has_facets()
                        || self.facet_scales_spec().shared()
                            [usize::from(!base.side().is_horizontal())]
                        || edit.get_unit().is_some()
                        || edit.patch.unit_clear)
                {
                    return Err(local_target_error(target, axis));
                }
                let mut options = base.get_options().clone();
                for (selector, key, prior) in self.local_axis_overrides_spec() {
                    if key == axis
                        && (common || selector == target || matches!(selector, ViewTarget::Each))
                    {
                        merge_axis_options(&mut options, prior);
                    }
                }
                if let (Some(old), Some(new)) = (options.get_unit(), edit.get_unit()) {
                    if !old.same_representation(new) {
                        return Err(Error::Data(format!("{axis:?}: cannot reinterpret the independent source; use target_unit").into()));
                    }
                }
                merge_axis_options(&mut options, edit);
                let candidate = base
                    .with_effective_options(options)
                    .map_err(|e| e.with_prefix(&format!("{target:?} {axis:?}")))?;
                if let Some(unit) = candidate.get_unit() {
                    let side = usize::from(!candidate.side().is_horizontal());
                    if let Some(reference) = self.configuration_unit(side) {
                        candidate
                            .standard_converter(reference, unit)
                            .map_err(|err| err.with_prefix(&format!("{target:?} {axis:?}")))?;
                    }
                }
                let reference = if !candidate.is_converted() && edit.has_pending_positions() {
                    self.independent_reference(
                        usize::from(!candidate.side().is_horizontal()),
                        axis,
                        candidate.get_options(),
                    )?
                } else {
                    candidate
                        .get_unit()
                        .or_else(|| candidate.get_options().reference())
                        .cloned()
                };
                if let Some(unit) = &reference {
                    edit.capture_in(unit, candidate.get_equivalency());
                    if !base.is_converted() && common && policy {
                        let unit = unit.clone();
                        let slot = self
                            .secondary_axis_slot(axis)
                            .expect("validated secondary slot");
                        let payload = self.payload_mut();
                        payload.secondary_axes[slot]
                            .options_mut()
                            .capture_in(&unit, candidate.get_equivalency());
                        for (_, key, prior) in &mut payload.local_axis_overrides {
                            if key == axis {
                                prior.capture_in(&unit, candidate.get_equivalency());
                            }
                        }
                    }
                }
            }
            AxisRef::Floating(_) => {}
        }
        Ok(())
    }

    fn capture_primary_edit(
        &mut self,
        target: &ViewTarget,
        axis: &AxisRef,
        edit: &mut AxisOptions,
        common: bool,
        policy: bool,
    ) -> Result<()> {
        let side = usize::from(*axis == AxisRef::Y);
        let declares = edit.get_unit().is_some() || edit.patch.unit_clear;
        if let (Some(new), Some(old)) = (edit.get_unit(), self.source_unit(side)) {
            if !new.same_representation(old) {
                return Err(Error::Data(
                    format!("{axis:?}: cannot reinterpret the source; use target_unit").into(),
                ));
            }
        }
        if !common && (policy || self.has_facets()) {
            if policy && (declares || !self.has_facets() || self.facet_scales_spec().shared()[side])
            {
                return Err(local_target_error(target, axis));
            }
            let mut options = self.inherited_options(side)?;
            for (selector, key, prior) in self.local_axis_overrides_spec() {
                if key == axis && (selector == target || matches!(selector, ViewTarget::Each)) {
                    merge_axis_options(&mut options, prior);
                }
            }
            merge_axis_options(&mut options, edit);
            options.validate_units()?;
            if let Some(unit) = options.reference() {
                edit.capture_in(unit, options.get_equivalency());
            }
            return Ok(());
        }
        if policy {
            self.edit_units(side, |units| {
                if edit.get_unit().is_some() || edit.patch.unit_clear {
                    units.source = edit.get_unit().cloned();
                }
                if edit.get_target_unit().is_some() || edit.patch.target_unit_clear {
                    units.target = edit.get_target_unit().cloned();
                    units.equivalency = edit.get_equivalency();
                }
            })?;
            if let Some(units) = &mut edit.units {
                units.target = None;
                units.equivalency = None;
                units.source = None;
            }
            edit.patch.unit_clear = false;
            edit.patch.target_unit_clear = false;
        }
        if let Some(reference) = self.configuration_unit(side) {
            edit.capture_in(reference, self.axis_equivalency(side));
        }
        Ok(())
    }

    pub(super) fn has_secondary_measurements(&self) -> bool {
        self.secondary_axes_spec().iter().any(|axis| {
            axis.get_unit().is_some()
                || axis.get_input_unit().is_some()
                || axis.get_options().edits_units()
        }) || self
            .local_axis_overrides_spec()
            .iter()
            .any(|(_, _, edit)| edit.edits_units())
    }

    /// The working copy owns each resolved axis. Overlay preparation reads
    /// both source fallback and effective target from the same slot.
    pub(super) fn prepare_secondary_axes(&mut self, primary: [Option<&Unit>; 2]) -> Result<()> {
        let single = self.is_single_scientific_area();
        let mut indices = std::collections::HashMap::new();
        for slot in 0..self.secondary_axes_spec().len() {
            let base = &self.secondary_axes_spec()[slot];
            let side = base.side();
            let index = indices.entry(side).or_insert(0);
            let key = AxisRef::secondary(side, *index);
            *index += 1;
            let direction = usize::from(!side.is_horizontal());
            let mut options = base.get_options().clone();
            for (target, axis, edit) in self.local_axis_overrides_spec() {
                if *axis == key && (single || matches!(target, ViewTarget::Each)) {
                    merge_axis_options(&mut options, edit);
                }
            }
            let mut axis = base.with_effective_options(options)?;
            self.prepare_secondary(&key, &mut axis, direction, primary[direction])
                .map_err(|e| e.with_prefix(&format!("secondary axis {key:?}")))?;
            if axis.get_options().label.is_none() {
                if let Some(unit) = axis.display_unit() {
                    let name = if axis.is_converted() {
                        None
                    } else {
                        self.added_layers_spec()
                            .iter()
                            .find_map(|entry| {
                                let AddedLayerContent::Scientific(layer) = &entry.content else {
                                    return None;
                                };
                                if [layer.x_axis.as_ref(), layer.y_axis.as_ref()][direction]
                                    != Some(&key)
                                {
                                    return None;
                                }
                                let column = layer.source.measurement(direction)?;
                                Some(layer.source.payload.labels.resolve(column.name()))
                            })
                            .transpose()?
                    };
                    let symbol = unit.format(crate::units::UnitFormat::Unicode)?;
                    let title =
                        name.map_or_else(|| symbol.clone(), |name| format!("{name} ({symbol})"));
                    axis.options_mut().label = Some(crate::Text::new(title));
                }
            }
            self.payload_mut().secondary_axes[slot] = axis;
        }

        let relations = [0, 1].map(|side| self.axis_equivalency(side));
        let payload = self.payload_mut();
        payload.local_axis_overrides.retain(|(target, axis, _)| {
            !matches!(axis, AxisRef::Secondary { .. })
                || !(single || matches!(target, ViewTarget::Each))
        });
        for (_, axis, edit) in &mut payload.local_axis_overrides {
            let target = match axis {
                AxisRef::X => primary[0],
                AxisRef::Y => primary[1],
                AxisRef::Secondary { side, index } => payload
                    .secondary_axes
                    .iter()
                    .filter(|axis| axis.side() == *side)
                    .nth(*index)
                    .and_then(|sec| sec.get_independent()?.units.as_ref()?.effective.as_ref()),
                AxisRef::Floating(_) => None,
            };
            if let Some(target) = target {
                if matches!(axis, AxisRef::X | AxisRef::Y) && edit.units.is_some() {
                    edit.units_mut().equivalency = relations[usize::from(*axis == AxisRef::Y)];
                }
                edit.convert_positions(target)?;
            } else if edit.has_physical_window() {
                return Err(Error::Data(
                    format!("{axis:?}: physical window requires a measurement unit").into(),
                ));
            }
        }
        Ok(())
    }

    fn prepare_secondary(
        &self,
        key: &AxisRef,
        axis: &mut SecondaryAxis,
        side: usize,
        primary: Option<&Unit>,
    ) -> Result<()> {
        if axis.is_converted() {
            axis.prepare_mapping(primary)?;
            if let Some(target) = axis.get_unit().cloned() {
                axis.options_mut().convert_positions(&target)?;
            }
            return Ok(());
        }
        let options = axis.options_mut();
        let mut spec = AuthoredAxisSpec::default();
        options.apply_to_authored(&mut spec, &mut None, &mut true);
        let target = self.resolve_unit_for(side, key, &spec)?;
        if let Some(target) = target {
            if let Some(unit) = options.reference().cloned() {
                options.capture_positions(&unit);
            } else if options.get_target_unit().is_none() {
                options.capture_positions(&target);
            }
            options.convert_positions(&target)?;
        }
        Ok(())
    }

    pub(super) fn inherited_options(&self, side: usize) -> Result<AxisOptions> {
        let label = [self.x_label_text_provided(), self.y_label_text_provided()][side].cloned();
        let mut options = AxisOptions::from_authored_spec(&self.payload.axes[side], label)?;
        if let Some(source) = self.source_unit(side) {
            options.units_mut().source = Some(source.clone());
        }
        if let Some(reference) = options.reference().cloned() {
            options.capture_positions(&reference);
        }
        Ok(options)
    }
}

fn local_target_error(target: &ViewTarget, axis: &AxisRef) -> Error {
    Error::Data(format!("{target:?} {axis:?}: source declarations apply to the whole column; a local display target requires a free facet axis").into())
}
#[cfg(test)]
mod tests;
