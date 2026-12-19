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
        self.visit_measurements(side, None, reference, |unit, _| {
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
                    options.capture_positions(unit);
                }
            }
        }
        self.capture_independent_references(side)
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
        self.visit_measurements(side, Some(key), None, |unit, _| {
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
                .capture_positions(&unit);
            for (_, owner, edit) in &mut payload.local_axis_overrides {
                if *owner == key {
                    edit.capture_positions(&unit);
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
                let side = usize::from(*axis == AxisRef::Y);
                if policy {
                    if !common {
                        return Err(local_target_error(target, axis));
                    }
                    self.edit_units(side, |units| {
                        if edit.get_unit().is_some() || edit.patch.unit_clear {
                            units.source = edit.get_unit().cloned();
                        }
                        if edit.get_target_unit().is_some() || edit.patch.target_unit_clear {
                            units.target = edit.get_target_unit().cloned();
                        }
                    })?;
                    if let Some(units) = &mut edit.units {
                        units.target = None;
                        units.source = None;
                    }
                    edit.patch.unit_clear = false;
                    edit.patch.target_unit_clear = false;
                }
                if let Some(reference) = self.configuration_unit(side) {
                    edit.capture_positions(reference);
                }
            }
            AxisRef::Secondary { .. } => {
                let base = self
                    .get_secondary_axis_spec(axis)
                    .ok_or_else(|| Error::Data(format!("{target:?}: missing {axis:?}").into()))?;
                if policy && !common && !base.is_converted() {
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
                merge_axis_options(&mut options, edit);
                let candidate = base
                    .with_effective_options(options)
                    .map_err(|e| e.with_prefix(&format!("{target:?} {axis:?}")))?;
                if let Some(unit) = candidate.get_unit() {
                    let side = usize::from(!candidate.side().is_horizontal());
                    if let Some(reference) = self.configuration_unit(side) {
                        reference
                            .converter_to(unit)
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
                    edit.capture_positions(unit);
                    if !base.is_converted() && common && policy {
                        let unit = unit.clone();
                        let slot = self
                            .secondary_axis_slot(axis)
                            .expect("validated secondary slot");
                        let payload = self.payload_mut();
                        payload.secondary_axes[slot]
                            .options_mut()
                            .capture_positions(&unit);
                        for (_, key, prior) in &mut payload.local_axis_overrides {
                            if key == axis {
                                prior.capture_positions(&unit);
                            }
                        }
                    }
                }
            }
            AxisRef::Floating(_) => {}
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
    Error::Data(format!("{target:?} {axis:?}: this plot trains one shared measurement column; set its unit on all panels or use separate panel sources").into())
}
#[cfg(test)]
mod tests;
