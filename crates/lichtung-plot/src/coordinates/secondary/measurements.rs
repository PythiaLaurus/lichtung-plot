//! Authoring references and preparation for real axis owners.
use super::{AxisOptions, SecondaryAxis, SecondaryAxisKind, UnitTransform};
use crate::{
    builder::measurements::AxisUnits,
    layout::AuthoredAxisSpec,
    units::{Converter, IntoUnit, IntoUnitTarget, Unit, UnitTarget},
    Error, Result,
};
use std::sync::Arc;

impl AxisOptions {
    pub(crate) fn units_mut(&mut self) -> &mut AxisUnits {
        self.units.get_or_insert_with(Box::default)
    }

    /// Declare the source of bare measurements on a primary or independent axis.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        self.units_mut().source = Some(unit.into_unit()?);
        self.patch.unit_clear = false;
        self.validate_units()?;
        Ok(self)
    }

    /// Set a display target. Bare limits and ticks in this same edit use its
    /// fixed target regardless of setter order. Earlier edits retain their units.
    pub fn target_unit(mut self, target: impl IntoUnitTarget) -> Result<Self> {
        self.units_mut().target = Some(target.into_unit_target()?);
        self.patch.target_unit_clear = false;
        self.validate_units()?;
        Ok(self)
    }

    /// Remove the source declaration, preserving column metadata.
    #[must_use]
    pub fn clear_unit(mut self) -> Self {
        if let Some(units) = &mut self.units {
            units.source = None;
        }
        self.patch.unit_clear = true;
        self
    }

    /// Infer the target from the actual sources again.
    #[must_use]
    pub fn clear_target_unit(mut self) -> Self {
        if let Some(units) = &mut self.units {
            units.target = None;
        }
        self.patch.target_unit_clear = true;
        self
    }

    /// Source declaration before training.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        self.units.as_ref()?.source.as_ref()
    }

    /// Original spelling of the source unit.
    #[must_use]
    pub fn get_unit_declaration(&self) -> Option<&str> {
        self.get_unit().map(Unit::expression)
    }

    /// Fixed or automatic display policy as authored.
    #[must_use]
    pub fn get_target_unit(&self) -> Option<&UnitTarget> {
        self.units.as_ref()?.target.as_ref()
    }

    /// Declared output of a manual transform.
    #[must_use]
    pub fn get_result_unit(&self) -> Option<&Unit> {
        self.result_unit.as_ref()
    }

    /// Original numeric endpoints and their captured physical references.
    #[must_use]
    pub fn get_physical_limits(&self) -> Option<[(f64, Option<&Unit>); 2]> {
        let (lo, hi) = self.window?;
        Some([0, 1].map(|i| {
            (
                [lo, hi][i],
                self.units.as_ref().and_then(|u| u.window[i].as_ref()),
            )
        }))
    }

    pub(crate) fn has_physical_window(&self) -> bool {
        self.units
            .as_ref()
            .is_some_and(|units| units.window.iter().any(Option::is_some))
    }

    pub(crate) fn edits_units(&self) -> bool {
        self.units.is_some()
            || self.patch.unit_clear
            || self.patch.target_unit_clear
            || self.result_unit.is_some()
            || self.patch.result_unit_clear
    }

    pub(crate) fn validate_units(&self) -> Result<()> {
        if let (Some(source), Some(target)) = (self.get_unit(), self.fixed_target()) {
            source.converter_to(target)?;
        }
        if let Some([(lo, Some(lower)), (hi, Some(upper))]) = self.get_physical_limits() {
            crate::coordinates::AxisWindow::numeric(lo, upper.converter_to(lower)?.convert(hi)?)?;
        }
        if let Some(units) = &self.units {
            if let Some(reference) = self.reference() {
                for unit in units.window.iter().flatten() {
                    unit.converter_to(reference)?;
                }
            }
        }
        if self.edits_units() && self.has_temporal_fields() {
            return Err(Error::Data("physical units require a numeric axis".into()));
        }
        Ok(())
    }

    pub(crate) fn fixed_target(&self) -> Option<&Unit> {
        self.get_target_unit()?.fixed_unit()
    }

    pub(crate) fn reference(&self) -> Option<&Unit> {
        self.fixed_target().or_else(|| self.get_unit())
    }

    pub(crate) fn merge_unit_edit(&self, dst: &mut Self) {
        self.merge_units(&mut dst.units);
        if self.patch.unit_clear || self.get_unit().is_some() {
            dst.patch.unit_clear = self.patch.unit_clear;
        }
        if self.patch.target_unit_clear || self.get_target_unit().is_some() {
            dst.patch.target_unit_clear = self.patch.target_unit_clear;
        }
        if self.patch.result_unit_clear {
            dst.result_unit = None;
            dst.patch.result_unit_clear = true;
        } else if self.result_unit.is_some() {
            dst.result_unit.clone_from(&self.result_unit);
            dst.patch.result_unit_clear = false;
        }
    }

    pub(crate) fn merge_units(&self, dst: &mut Option<Box<AxisUnits>>) {
        if self.units.is_none() && dst.is_none() {
            return;
        }
        let units = dst.get_or_insert_with(Box::default);
        let source = self.units.as_deref();
        if let Some(effective) = source.and_then(|units| units.effective.as_ref()) {
            units.effective = Some(effective.clone());
        }
        if self.patch.unit_clear || self.get_unit().is_some() {
            units.source = self.get_unit().cloned();
        }
        if self.patch.target_unit_clear || self.get_target_unit().is_some() {
            units.target = self.get_target_unit().cloned();
        }
        if self.window.is_some() || self.temporal_window.is_some() || self.patch.window_auto {
            units.window = source.map(|u| u.window.clone()).unwrap_or_default();
        }
        if self.exact_ticks.is_some() || self.has_display_ticks() || self.patch.exact_ticks_clear {
            units.ticks = source.and_then(|u| u.ticks.clone());
        }
        if self.patch.minor_ticks || self.minor_ticks != crate::coordinates::MinorTicks::none() {
            units.minor_ticks = source.and_then(|u| u.minor_ticks.clone());
        }
        if self.patch.breaks || !self.breaks.is_empty() {
            units.breaks = source.and_then(|u| u.breaks.clone());
        }
        if self.patch.generation || !self.generation.is_automatic() {
            units.generation = source.and_then(|u| u.generation.clone());
        }
    }

    pub(crate) fn has_pending_positions(&self) -> bool {
        let units = self.units.as_deref();
        (self.window.is_some() && units.is_none_or(|u| u.window.iter().any(Option::is_none)))
            || ((self.exact_ticks.is_some() || self.inherited_ticks.is_some())
                && units.is_none_or(|u| u.ticks.is_none()))
            || (matches!(
                self.minor_ticks.kind,
                crate::coordinates::scale::MinorTickKind::Positions(_)
            ) && units.is_none_or(|u| u.minor_ticks.is_none()))
            || (!self.breaks.is_empty() && units.is_none_or(|u| u.breaks.is_none()))
            || (self.generation.has_data_positions()
                && units.is_none_or(|u| u.generation.is_none()))
    }

    pub(crate) fn capture_positions(&mut self, unit: &Unit) {
        if self.window.is_some() {
            for slot in &mut self.units_mut().window {
                slot.get_or_insert_with(|| unit.clone());
            }
        }
        if self.exact_ticks.is_some() || self.inherited_ticks.is_some() {
            self.units_mut().ticks.get_or_insert_with(|| unit.clone());
        }
        if matches!(
            self.minor_ticks.kind,
            crate::coordinates::scale::MinorTickKind::Positions(_)
        ) {
            self.units_mut()
                .minor_ticks
                .get_or_insert_with(|| unit.clone());
        }
        if !self.breaks.is_empty() {
            self.units_mut().breaks.get_or_insert_with(|| unit.clone());
        }
        if self.generation.has_data_positions() {
            self.units_mut()
                .generation
                .get_or_insert_with(|| unit.clone());
        }
    }

    /// Use the same checked position conversions as the primary axis. Copy
    /// only the converted positions back, preserving the original patch flags.
    pub(crate) fn convert_positions(&mut self, target: &Unit) -> Result<()> {
        let mut spec = AuthoredAxisSpec::default();
        self.apply_to_authored(&mut spec, &mut None, &mut true);
        spec.convert_axis(target)?;
        // A later panel-local target edit starts from these converted positions.
        self.units = spec.units;
        if let Some(units) = &mut self.units {
            for unit in units
                .window
                .iter_mut()
                .chain([
                    &mut units.ticks,
                    &mut units.minor_ticks,
                    &mut units.breaks,
                    &mut units.generation,
                ])
                .flatten()
            {
                unit.clone_from(target);
            }
        }
        self.window = spec.window.map(|w| (w.lower, w.upper));
        if let Some((lo, hi)) = self.window {
            crate::coordinates::AxisWindow::numeric(lo, hi)?;
        }
        self.minor_ticks = spec.minor_ticks;
        self.breaks = spec.breaks;
        self.generation = spec.generation;
        if let Some(exact) = &mut self.exact_ticks {
            for (tick, converted) in exact.iter_mut().zip(spec.exact_ticks.into_iter().flatten()) {
                tick.position = converted.position;
            }
        } else {
            self.inherited_ticks = spec.exact_ticks;
        }
        Ok(())
    }
}

impl SecondaryAxis {
    /// Standard conversion target, distinct from a manual result declaration.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        match &self.kind {
            SecondaryAxisKind::ConvertedUnit(unit) => Some(unit),
            _ => None,
        }
    }

    /// Input reference captured for the authored manual relation.
    #[must_use]
    pub fn get_input_unit(&self) -> Option<&Unit> {
        self.input_unit.as_ref()
    }

    /// Output metadata for a manual relation, if supplied.
    #[must_use]
    pub fn get_result_unit(&self) -> Option<&Unit> {
        self.options.get_result_unit()
    }

    /// Full options of an independent measurement axis.
    #[must_use]
    pub fn get_independent(&self) -> Option<&AxisOptions> {
        (!self.is_converted()).then_some(&self.options)
    }

    pub(crate) fn display_unit(&self) -> Option<&Unit> {
        self.get_unit()
            .or_else(|| self.get_result_unit())
            .or_else(|| self.options.units.as_ref()?.effective.as_ref())
            .or_else(|| self.options.reference())
    }

    pub(crate) fn check_unit_edit(&self, edit: &AxisOptions) -> Result<()> {
        edit.validate_units()?;
        let source = edit.get_unit().is_some() || edit.patch.unit_clear;
        let target = edit.get_target_unit().is_some() || edit.patch.target_unit_clear;
        let result = edit.get_result_unit().is_some() || edit.patch.result_unit_clear;
        let reason = match self.kind {
            SecondaryAxisKind::Converted(_) if source || target =>
                "manual transforms accept only result_unit",
            SecondaryAxisKind::ConvertedUnit(_) if source || result || (target && edit.fixed_target().is_none()) =>
                "standard conversions require a fixed target_unit and do not accept unit or result_unit edits",
            SecondaryAxisKind::Independent if result =>
                "independent axes use unit and target_unit, not result_unit",
            _ => return Ok(()),
        };
        Err(Error::Data(reason.into()))
    }

    pub(crate) fn capture_reference(&mut self, primary: Option<&Unit>) -> Result<()> {
        match &self.kind {
            SecondaryAxisKind::Converted(_) => {
                if let Some(primary) = primary {
                    let reference = self.input_unit.get_or_insert_with(|| primary.clone());
                    primary.converter_to(reference)?;
                }
            }
            SecondaryAxisKind::ConvertedUnit(target) => {
                if let Some(primary) = primary {
                    primary.converter_to(target)?;
                }
                self.options.capture_positions(target);
            }
            SecondaryAxisKind::Independent => {
                if let Some(reference) = self.options.reference().cloned() {
                    self.options.capture_positions(&reference);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn prepare_mapping(&mut self, primary: Option<&Unit>) -> Result<()> {
        let Some(reference) = self.get_unit().or_else(|| self.get_input_unit()) else {
            return Ok(());
        };
        let primary = primary.ok_or_else(|| {
            Error::Data("secondary conversion requires a primary measurement unit".into())
        })?;
        let manual = self.get_transform().cloned();
        if manual.is_some() && primary.same_representation(reference) {
            return Ok(());
        }
        let forward = primary.converter_to(reference)?;
        let inverse = forward.inverse()?;
        self.resolved = Some(UnitTransform::Measured(Arc::new(MeasuredTransform {
            forward,
            inverse,
            manual,
        })));
        Ok(())
    }

    pub(crate) fn mapping(&self) -> Result<Option<&UnitTransform>> {
        let mapping = self.resolved.as_ref().or_else(|| self.get_transform());
        if mapping.is_none() && self.is_converted() {
            return Err(Error::Data(
                "standard secondary conversion requires a resolved primary unit".into(),
            ));
        }
        Ok(mapping)
    }
}

/// Exact physical conversion followed, where applicable, by the original
/// author-supplied transform. Inversion applies them in reverse order.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredTransform {
    forward: Converter,
    inverse: Converter,
    pub(super) manual: Option<UnitTransform>,
}

impl MeasuredTransform {
    pub(super) fn primary(&self) -> &Unit {
        self.forward.source()
    }

    pub(super) fn forward(&self, value: f64) -> Result<f64> {
        let x = self.forward.convert(value)?;
        self.manual.as_ref().map_or(Ok(x), |t| t.forward(x))
    }

    pub(super) fn inverse(&self, value: f64) -> Result<f64> {
        let x = self
            .manual
            .as_ref()
            .map_or(Ok(value), |t| t.inverse(value))?;
        self.inverse.convert(x)
    }

    pub(super) fn validate_domain(&self, range: (f64, f64), extra: &[f64]) -> Result<()> {
        let a = self.forward.convert(range.0)?;
        let b = self.forward.convert(range.1)?;
        if range.0 < range.1 && a >= b {
            return Err(Error::Data(
                "secondary conversion collapses distinct domain endpoints".into(),
            ));
        }
        if let Some(manual) = &self.manual {
            let values = extra
                .iter()
                .copied()
                .filter(|x| x.is_finite())
                .map(|x| self.forward.convert(x))
                .collect::<Result<Vec<_>>>()?;
            manual.validate_domain((a, b), &values)?;
        }
        self.inverse.convert(a)?;
        self.inverse.convert(b)?;
        Ok(())
    }
}
