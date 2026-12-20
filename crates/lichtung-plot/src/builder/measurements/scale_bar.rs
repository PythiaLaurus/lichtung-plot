//! Resolve lengths before axis edits, independently of the temporary display copy.
use super::{Plot, PlotDescription, Unit, UnitTarget};
use crate::{
    builder::AddedLayerEntry,
    coordinates::AxisBound,
    elements::{ElementKind, GuideSpec, ScaleBarOptions},
    Error, Result,
};

impl<K: crate::kind::NumericX> Plot<K> {
    /// Add a horizontal scale bar at bottom left. A bare length uses the
    /// current fixed x target, otherwise the unique x source. For example,
    /// `x_unit("mm")?.scale_bar(5.)?.x_target_unit("cm")?` still marks 5 mm.
    pub fn scale_bar(self, length: impl Into<AxisBound>) -> Result<Self> {
        self.scale_bar_with(length, ScaleBarOptions::default())
    }

    /// Add an x difference with an explicit unit, corner or panel selection.
    pub fn scale_bar_with(
        mut self,
        length: impl Into<AxisBound>,
        options: ScaleBarOptions,
    ) -> Result<Self> {
        let mut guide = GuideSpec::scale_bar(length, options)?;
        guide.validate_target(&self)?;
        self.description.bind_scale_bar(&mut guide)?;
        self.description.push_guide(guide);
        Ok(self)
    }
}

impl PlotDescription {
    pub(in crate::builder) fn scale_bar_reference(&self) -> Result<Option<Unit>> {
        if let Some(unit) = self.target_unit(0).and_then(UnitTarget::fixed_unit) {
            return Ok(Some(unit.clone()));
        }
        if let Some(derived) = self.distribution_axis_unit(0)? {
            return Ok(Some(derived));
        }
        let mut reference = self.source_unit(0).cloned();
        self.visit_measurements(0, None, self.source_unit(0), |unit, _| {
            if let Some(unit) = unit {
                if let Some(first) = &reference {
                    if !first.same_representation(unit) {
                        return Err(Error::Data(format!(
                            "scale_bar: x axis mixes {} and {} without a fixed target; give a Quantity or set x_target_unit",
                            first.expression(), unit.expression()
                        ).into()));
                    }
                } else {
                    reference = Some(unit.clone());
                }
            }
            Ok(())
        })?;
        Ok(reference)
    }

    pub(crate) fn bind_scale_bar(&self, guide: &mut GuideSpec) -> Result<()> {
        if !guide.is_scale_bar() {
            return Ok(());
        }
        if guide.get_scale_bar_unit().is_none() {
            guide.scale_bar_unit = self.scale_bar_reference()?;
        } else if let Some(axis) = self.configuration_unit(0) {
            guide.scale_bar_delta(axis)?;
        }
        Ok(())
    }

    pub(crate) fn capture_scale_bars(&mut self) -> Result<()> {
        use crate::elements::ops::{authored_declarations, visit_authored_mut};
        let pending = self
            .added_layers_spec()
            .iter()
            .filter_map(AddedLayerEntry::as_authored)
            .flat_map(|layer| authored_declarations(&layer.elements))
            .filter_map(crate::Element::get_guide)
            .any(|g| g.is_scale_bar() && g.get_scale_bar_unit().is_none());
        if !pending {
            return Ok(());
        }
        let Some(reference) = self.scale_bar_reference()? else {
            return Ok(());
        };
        for layer in self
            .added_layers_mut()
            .iter_mut()
            .filter_map(AddedLayerEntry::as_authored_mut)
        {
            visit_authored_mut(&mut layer.elements, |element| {
                if let ElementKind::Guide { guide } = &mut element.kind {
                    if guide.is_scale_bar() {
                        guide
                            .scale_bar_unit
                            .get_or_insert_with(|| reference.clone());
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
