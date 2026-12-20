//! Attachment is the point at which bare author coordinates acquire a
//! reference. Columns use the host source instead of the display policy.
use super::{PlotDescription, Result, Unit};
use crate::{
    builder::AddedLayerContent,
    elements::{measurements::Plan, AuthoredLayer},
    NumericValues,
};

impl PlotDescription {
    // A Drawing can acquire a unique scientific reference from its bound
    // layers before it has a host default. Never pick a mixed layer by order.
    fn anchor_reference(&self, side: usize) -> Option<&Unit> {
        if let Some(unit) = self.configuration_unit(side) {
            return Some(unit);
        }
        let mut unique: Option<&Unit> = None;
        let mut mixed = false;
        self.visit_measurements(side, None, self.source_unit(side), |unit, _| {
            if let Some(unit) = unit {
                mixed |= !unique.get_or_insert(unit).same_representation(unit);
            }
            Ok(())
        })
        .ok()?;
        unique.filter(|_| !mixed)
    }

    pub(super) fn train_authored(
        &self,
        side: usize,
        target: &Unit,
        domain: &mut (f64, f64),
    ) -> Result<()> {
        use crate::coordinates::AxisRef;
        if self.authored_layers().next().is_none() {
            return Ok(());
        }
        let mut targets = [None; 2];
        targets[side] = Some(target);
        let plan = Plan {
            relations: [0, 1].map(|i| self.axis_equivalency(i)),
            sources: [0, 1].map(|i| self.source_unit(i)),
            targets,
            training: Some(side),
        };
        let refs = [0, 1].map(|i| self.anchor_reference(i));
        let mut bounds = None;
        for layer in self.authored_layers() {
            if layer.visible && [layer.domain_use.includes_x(), layer.domain_use.includes_y()][side]
            {
                // Reuse the declared range policy, row mask, element extents
                // and guide inclusion rules in a common physical space.
                let mut layer = layer.try_snapshot()?;
                layer.capture_coordinates(refs, [None; 2]);
                plan.apply(&mut layer)?;
                layer.axis_numeric_bounds_for_axis(
                    side == 0,
                    Some(&[AxisRef::X, AxisRef::Y][side]),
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
    }

    pub(super) fn visit_authored_columns<'a>(
        &'a self,
        side: usize,
        mut visit: impl FnMut(&'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        use crate::coordinates::AxisRef;
        for layer in self.authored_layers() {
            layer.visit_axis_values(side == 0, &[AxisRef::X, AxisRef::Y][side], |column, _| {
                if let Some(v) = column.as_numeric() {
                    visit(v)?;
                }
                Ok(())
            })?;
            if side == 1 && layer.uses_primary_y() {
                for v in [&layer.lower, &layer.upper].into_iter().flatten() {
                    visit(v)?;
                }
            }
        }
        Ok(())
    }

    pub(in crate::builder) fn capture_layer_coordinates(&self, layer: &mut AuthoredLayer) {
        layer.capture_coordinates(
            [0, 1].map(|i| self.anchor_reference(i)),
            [0, 1].map(|i| self.axis_equivalency(i)),
        );
    }

    pub(in crate::builder) fn capture_new_sources(&mut self) {
        for side in 0..2 {
            if self.configuration_unit(side).is_none() {
                self.capture_attached_coordinates(side);
            }
        }
    }

    pub(super) fn capture_attached_coordinates(&mut self, side: usize) {
        let Some(unit) = self.anchor_reference(side).cloned() else {
            return;
        };
        let mut reference = [None; 2];
        reference[side] = Some(&unit);
        for entry in &mut self.payload_mut().added_layers {
            if let AddedLayerContent::Authored(layer) = &mut entry.content {
                layer.capture_coordinates(reference, [None; 2]);
            }
        }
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
        let reference = [0, 1].map(|i| self.anchor_reference(i).or(inherited[i]).cloned());
        let plan = Plan {
            relations: [0, 1].map(|i| self.axis_equivalency(i)),
            sources: source.each_ref().map(Option::as_ref),
            targets,
            training: None,
        };
        for entry in &mut self.payload_mut().added_layers {
            if let AddedLayerContent::Authored(layer) = &mut entry.content {
                layer.capture_coordinates(reference.each_ref().map(Option::as_ref), [None; 2]);
                plan.apply(layer)
                    .map_err(|e| e.with_prefix(&format!("added layer {}", entry.slot)))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
