//! Attachment is the point at which bare author coordinates acquire a
//! reference. Columns use the host source instead of the display policy.
use super::{PlotDescription, Result, Unit};
use crate::{
    builder::AddedLayerContent,
    coordinates::AxisRef,
    elements::{
        measurements::{AxisMeasurement, Plan},
        AuthoredLayer, ViewTarget,
    },
    NumericValues,
};

impl PlotDescription {
    // A Drawing can acquire a unique scientific reference from its bound
    // layers before it has a host default. Never pick a mixed layer by order.
    fn anchor_reference(&self, side: usize, key: Option<&AxisRef>) -> Option<Unit> {
        if key.is_none() {
            if let Some(unit) = self.configuration_unit(side) {
                return Some(unit.clone());
            }
        }
        let mut unique: Option<Unit> = None;
        let mut mixed = false;
        self.visit_measurements(side, key, None, |unit, _| {
            if let Some(unit) = unit {
                mixed |= !unique
                    .get_or_insert_with(|| unit.clone())
                    .same_representation(unit);
            }
            Ok(())
        })
        .ok()?;
        unique.filter(|_| !mixed)
    }

    pub(super) fn train_authored(
        &self,
        side: usize,
        key: Option<&AxisRef>,
        host: Option<&Unit>,
        target: &Unit,
        domain: &mut (f64, f64),
    ) -> Result<()> {
        if self.authored_layers().next().is_none() {
            return Ok(());
        }
        let mut targets = [None; 2];
        let mut sources = [None; 2];
        let mut secondary = Vec::new();
        if let Some(key) = key {
            secondary.push((
                key.clone(),
                AxisMeasurement {
                    source: host.cloned(),
                    target: Some(target.clone()),
                    ..Default::default()
                },
            ));
        } else {
            sources[side] = host;
            targets[side] = Some(target);
        }
        let plan = Plan::new(sources, targets, [None; 2])
            .with_secondary(&secondary)
            .training(side, key);
        let owner = key
            .cloned()
            .unwrap_or_else(|| [AxisRef::X, AxisRef::Y][side].clone());
        let references = self.secondary_measurements(false);
        let primary = [0, 1].map(|i| self.anchor_reference(i, None));
        let capture = self.coordinate_plan(&primary, &references);
        let mut bounds = None;
        let facet = self
            .payload
            .measurement_facet
            .as_ref()
            .filter(|_| self.payload.measurement_rows[side].is_some());
        for entry in self.added_layers_spec() {
            let Some(layer) = entry.as_authored().filter(|layer| layer.stat.is_none()) else {
                continue;
            };
            if let Some(cell) = facet {
                if layer
                    .facet_target
                    .as_ref()
                    .is_some_and(|target| !target.matches_plot_panel(Some(cell)))
                    || entry
                        .guide()
                        .is_some_and(|guide| !guide.matches_destination(self, Some(cell)))
                {
                    continue;
                }
            }
            if layer.visible && [layer.domain_use.includes_x(), layer.domain_use.includes_y()][side]
            {
                // Reuse the declared range policy, row mask, element extents
                // and guide inclusion rules in a common physical space.
                let mask = layer.row_mask(facet);
                if mask
                    .as_ref()
                    .is_some_and(|m| !m.iter().any(|&include| include))
                {
                    continue;
                }
                let mut layer = layer.try_snapshot()?;
                layer.capture_pending_coordinates(&capture);
                plan.apply(&mut layer)?;
                layer.axis_numeric_bounds_for_axis(
                    side == 0,
                    Some(&owner),
                    mask.as_deref(),
                    None,
                    &mut bounds,
                )?;
            }
        }
        if let Some((a, b)) = bounds {
            domain.0 = domain.0.min(a);
            domain.1 = domain.1.max(b);
        }
        Ok(())
    }

    pub(super) fn authored_layers(&self) -> impl Iterator<Item = &AuthoredLayer> {
        self.payload
            .added_layers
            .iter()
            .filter_map(|entry| entry.as_authored())
            .filter(|layer| layer.stat.is_none())
    }

    pub(super) fn visit_authored_columns<'a>(
        &'a self,
        side: usize,
        key: Option<&AxisRef>,
        mut visit: impl FnMut(&'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        let primary = [AxisRef::X, AxisRef::Y];
        let owner = key.unwrap_or(&primary[side]);
        for layer in self.authored_layers() {
            layer.visit_axis_values(side == 0, owner, |column, _| {
                if let Some(v) = column.as_numeric() {
                    visit(v)?;
                }
                Ok(())
            })?;
            if side == 1 && layer.uses_axis(side, owner)? {
                for v in [&layer.lower, &layer.upper].into_iter().flatten() {
                    visit(v)?;
                }
            }
        }
        Ok(())
    }

    /// Save the actual observation default, never the resolved display unit.
    pub(crate) fn authored_secondary_source(&self, key: &AxisRef) -> Option<&Unit> {
        let base = self.get_secondary_axis_spec(key)?.get_independent()?;
        self.local_axis_overrides_spec()
            .iter()
            .rev()
            .find(|(selector, axis, edit)| {
                axis == key
                    && (matches!(selector, ViewTarget::Each) || self.is_single_scientific_area())
                    && (edit.patch.unit_clear || edit.get_unit().is_some())
            })
            .map_or_else(|| base.get_unit(), |(_, _, edit)| edit.get_unit())
    }

    fn secondary_measurements(&self, display: bool) -> Vec<(AxisRef, AxisMeasurement)> {
        let mut indices = std::collections::HashMap::new();
        self.secondary_axes_spec()
            .iter()
            .map(|axis| {
                let side = axis.side();
                let index = indices.entry(side).or_insert(0);
                let key = AxisRef::secondary(side, *index);
                *index += 1;
                let mut options = axis.get_options().clone();
                for (selector, owner, edit) in self.local_axis_overrides_spec() {
                    if *owner == key
                        && (matches!(selector, ViewTarget::Each)
                            || self.is_single_scientific_area())
                    {
                        crate::builder::merge_axis_options(&mut options, edit);
                    }
                }
                let converted = axis.is_converted();
                let source = options.get_unit().cloned();
                let target = if display {
                    axis.display_unit().cloned()
                } else if converted {
                    if axis.get_transform().is_some() {
                        options.get_result_unit().cloned()
                    } else {
                        options.fixed_target().or_else(|| axis.get_unit()).cloned()
                    }
                } else {
                    options.reference().cloned().or_else(|| {
                        self.anchor_reference(usize::from(!side.is_horizontal()), Some(&key))
                    })
                };
                (
                    key,
                    AxisMeasurement {
                        source,
                        target,
                        converted,
                        relation: options.get_equivalency(),
                    },
                )
            })
            .collect()
    }

    fn coordinate_plan<'a>(
        &self,
        primary: &'a [Option<Unit>; 2],
        secondary: &'a [(AxisRef, AxisMeasurement)],
    ) -> Plan<'a> {
        Plan::new(
            [None; 2],
            primary.each_ref().map(Option::as_ref),
            [0, 1].map(|i| self.axis_equivalency(i)),
        )
        .with_secondary(secondary)
    }

    pub(in crate::builder) fn capture_layer_coordinates(&self, layer: &mut AuthoredLayer) {
        let primary = [0, 1].map(|i| self.anchor_reference(i, None));
        layer.capture_coordinates(
            &self.coordinate_plan(&primary, &self.secondary_measurements(false)),
        );
    }

    pub(crate) fn capture_edited_coordinates(&mut self) {
        let reference = [0, 1].map(|i| self.anchor_reference(i, None));
        let secondary = self.secondary_measurements(false);
        let plan = Plan::new(
            [None; 2],
            reference.each_ref().map(Option::as_ref),
            [0, 1].map(|i| self.axis_equivalency(i)),
        )
        .with_secondary(&secondary);
        self.capture_attached(&plan);
    }

    pub(in crate::builder) fn capture_new_sources(&mut self) {
        for side in 0..2 {
            if self.configuration_unit(side).is_none() {
                self.capture_attached_coordinates(side);
            }
        }
        self.capture_secondary_coordinates();
    }

    pub(in crate::builder) fn capture_secondary_coordinates(&mut self) {
        if self.secondary_axes_spec().is_empty() || self.authored_layers().next().is_none() {
            return;
        }
        let secondary = self.secondary_measurements(false);
        let plan = Plan::new([None; 2], [None; 2], [None; 2]).with_secondary(&secondary);
        self.capture_attached(&plan);
    }

    pub(super) fn capture_attached_coordinates(&mut self, side: usize) {
        let Some(unit) = self.anchor_reference(side, None) else {
            return;
        };
        let mut reference = [None; 2];
        reference[side] = Some(&unit);
        self.capture_attached(&Plan::new([None; 2], reference, [None; 2]));
    }

    fn capture_attached(&mut self, plan: &Plan<'_>) {
        for entry in &mut self.payload_mut().added_layers {
            if let AddedLayerContent::Authored(layer) = &mut entry.content {
                layer.capture_pending_coordinates(plan);
            }
        }
    }

    /// Display conversion follows statistical preparation. Never convert the
    /// original callback inputs in the host's coordinate space.
    pub(crate) fn convert_stat_coordinates(&self, layer: &mut AuthoredLayer) -> Result<()> {
        let secondary = self.secondary_measurements(true);
        let sources = [0, 1].map(|side| self.source_unit(side));
        let targets = [self.x_axis_spec(), self.y_axis_spec()]
            .map(crate::layout::AuthoredAxisSpec::effective_unit);
        Plan::new(sources, targets, [0, 1].map(|i| self.axis_equivalency(i)))
            .with_secondary(&secondary)
            .apply(layer)
    }

    pub(super) fn prepare_authored(
        &mut self,
        inherited: [Option<&Unit>; 2],
        targets: [Option<&Unit>; 2],
    ) -> Result<()> {
        if self.authored_layers().next().is_none() {
            return Ok(());
        }
        let source = [0, 1].map(|i| self.source_unit(i).or(inherited[i]).cloned());
        let reference = [0, 1].map(|i| {
            self.anchor_reference(i, None)
                .or_else(|| inherited[i].cloned())
        });
        let secondary = self.secondary_measurements(true);
        let refs = self.secondary_measurements(false);
        let capture = Plan::new(
            [None; 2],
            reference.each_ref().map(Option::as_ref),
            [None; 2],
        )
        .with_secondary(&refs);
        let plan = Plan::new(
            source.each_ref().map(Option::as_ref),
            targets,
            [0, 1].map(|i| self.axis_equivalency(i)),
        )
        .with_secondary(&secondary);
        for entry in &mut self.payload_mut().added_layers {
            if let AddedLayerContent::Authored(layer) = &mut entry.content {
                if layer.stat.is_some() {
                    continue;
                }
                layer.capture_pending_coordinates(&capture);
                plan.apply(layer)
                    .map_err(|e| e.with_prefix(&format!("added layer {}", entry.slot)))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
