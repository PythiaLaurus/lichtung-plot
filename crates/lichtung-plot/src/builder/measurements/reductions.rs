//! A reduction on multiple source columns needs a single observation
//! coordinate before computing any summary, independent of the display.
use super::{Error, NumericValues, PlotDescription, PlotInput, Result, Unit};
use std::sync::Arc;

impl PlotDescription {
    pub(super) fn paired_observation(&self, column: &NumericValues, slot: usize) -> bool {
        let (PlotInput::Regression { x, y } | PlotInput::Marginal { x, y }) = self.input_ref()
        else {
            return true;
        };
        let other = if std::ptr::eq(column, x) {
            y
        } else if std::ptr::eq(column, y) {
            x
        } else {
            return true;
        };
        other.get(slot).flatten().is_some_and(f64::is_finite)
    }

    pub(crate) fn original_samples<'a>(
        &'a self,
        logical: usize,
        fallback: &'a NumericValues,
    ) -> &'a NumericValues {
        let side = self.payload.axis_order.pair([0, 1])[logical];
        self.payload.axes[side]
            .units
            .as_ref()
            .and_then(|u| u.original_samples.as_deref())
            .unwrap_or(fallback)
    }

    pub(crate) fn measured_strip(&self, side: usize) -> Result<Option<Box<Self>>> {
        if self
            .measurement(side)
            .and_then(NumericValues::variable_units)
            .is_none()
        {
            return Ok(None);
        }
        let mut copy = Box::new(self.clone());
        let target = Self::shared_axis_target(&[self], side)?;
        let mut targets = [None; 2];
        targets[side] = target.as_ref();
        copy.apply_targets([None; 2], targets)?;
        Ok(Some(copy))
    }

    pub(super) fn normalize_samples(
        &mut self,
        side: usize,
        source: Option<Unit>,
        distribution: bool,
    ) -> Result<Option<Unit>> {
        let Some(column) = self
            .measurement(side)
            .filter(|c| c.variable_units().is_some())
        else {
            return Ok(source);
        };
        let logical = self.payload.axis_order.pair([0, 1])[side];
        let mut input = self.input_ref().clone();
        let Some(samples) = input.reduction_samples(logical) else {
            if distribution {
                return Err(Error::Data("supplied geometry requires one position reference; convert its fields before binding".into()));
            }
            return Ok(source);
        };
        let unit = analysis_unit(column, source.as_ref())?;
        samples.restrict_measurements(self.payload.measurement_rows[side].as_deref())?;
        if matches!(
            self.input_ref(),
            PlotInput::Regression { .. } | PlotInput::Marginal { .. }
        ) {
            let paired = crate::data::source::collect_source(
                (0..column.len())
                    .filter(|&i| self.paired_observation(column, i))
                    .map(Ok),
            )?;
            samples.restrict_measurements(Some(&paired))?;
        }
        *samples = samples.convert_measurements(&unit, &unit)?;
        let original =
            matches!(input, PlotInput::Regression { .. }).then(|| Arc::new(column.clone()));
        let payload = self.payload_mut();
        payload.input = Arc::new(input);
        payload.axes[side].units_mut().original_samples = original;
        Ok(Some(unit))
    }
}

fn analysis_unit(column: &NumericValues, fallback: Option<&Unit>) -> Result<Unit> {
    let ambiguous = || {
        Error::Data(format!(
        "{}: mixed samples have no common unit family; convert the observations to one unit before fitting or summarizing",
        column.name()
    ).into())
    };
    let fields = column.variable_units().expect("mixed field directory");
    let mut first: Option<&Unit> = None;
    let mut family = None;
    for field in fields.columns() {
        crate::operation::check()?;
        let unit = field.get_unit().or(fallback).ok_or_else(ambiguous)?;
        let initial = *first.get_or_insert(unit);
        if !unit.same_representation(initial) {
            let base = family.get_or_insert(initial.family_reference().ok_or_else(ambiguous)?);
            if !unit
                .family_reference()
                .is_some_and(|u| u.same_representation(base))
                || !unit.converter_to(base)?.is_affine()
                || !initial.converter_to(base)?.is_affine()
            {
                return Err(ambiguous());
            }
        }
    }
    family.or_else(|| first.cloned()).ok_or_else(ambiguous)
}
