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

    fn captured_analysis(&self, side: usize) -> Option<&Unit> {
        self.payload.axes[side].units.as_ref()?.analysis.as_ref()
    }

    /// Keep the computation behind a recipe stable across compatible replacements.
    /// An observation requirement still checks the physical identity of each input.
    pub(in crate::builder) fn reduction_unit(&self, side: usize) -> Result<Option<Unit>> {
        let captured = self.captured_analysis(side);
        let source = self.source_unit(side);
        let mixed = self
            .measurement(side)
            .filter(|v| v.variable_units().is_some());
        if captured.is_none() && mixed.is_none() && source.is_none() {
            return Ok(None);
        }
        let logical = self.payload.axis_order.pair([0, 1])[side];
        let samples = self.measurement(side).is_some()
            && self
                .input_ref()
                .clone()
                .reduction_samples(logical)
                .is_some();
        if !samples {
            if captured.is_some() {
                return Err(Error::Data(
                    "analysis_unit requires a sample reduction on this axis".into(),
                ));
            }
            return Ok(None);
        }
        if let Some(unit) = captured {
            if let Some(values) = mixed {
                for field in values.variable_units().expect("mixed columns").columns() {
                    crate::operation::check()?;
                    field
                        .get_unit()
                        .or(source)
                        .ok_or_else(missing_source)?
                        .converter_to(unit)?;
                }
            } else {
                source.ok_or_else(missing_source)?.converter_to(unit)?;
            }
            return Ok(Some(unit.clone()));
        }
        mixed.map_or_else(
            || Ok(source.cloned()),
            |column| analysis_unit(column, source).map(Some),
        )
    }

    fn needs_normalization(&self, side: usize) -> bool {
        self.measurement(side)
            .is_some_and(|v| v.variable_units().is_some())
            || self
                .captured_analysis(side)
                .zip(self.source_unit(side))
                .is_some_and(|(to, from)| !from.same_representation(to))
    }

    pub(crate) fn measured_strip(&self, side: usize) -> Result<Option<Box<Self>>> {
        if !self.needs_normalization(side) {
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
        if !self.needs_normalization(side) {
            return Ok(source);
        }
        let column = self.measurement(side).ok_or_else(missing_source)?;
        let logical = self.payload.axis_order.pair([0, 1])[side];
        let mut input = self.input_ref().clone();
        let Some(samples) = input.reduction_samples(logical) else {
            if distribution {
                return Err(Error::Data("supplied geometry requires one position reference; convert its fields before binding".into()));
            }
            return Ok(source);
        };
        let unit = match self.captured_analysis(side) {
            Some(unit) => unit.clone(),
            None => analysis_unit(column, source.as_ref())?,
        };
        let rows = self.payload.measurement_rows[side].as_deref();
        if matches!(
            self.input_ref(),
            PlotInput::Regression { .. } | PlotInput::Marginal { .. }
        ) {
            samples.retain_measurements(super::prepare::observation_slots(column, rows), |i| {
                self.paired_observation(column, i)
            })?;
        } else {
            samples.restrict_measurements(rows)?;
        }
        *samples = samples.convert_measurements(source.as_ref().unwrap_or(&unit), &unit)?;
        let original =
            matches!(input, PlotInput::Regression { .. }).then(|| Arc::new(column.clone()));
        let payload = self.payload_mut();
        payload.input = Arc::new(input);
        let units = payload.axes[side].units_mut();
        units.original_samples = original;
        units.source = Some(unit.clone());
        Ok(Some(unit))
    }
}

fn missing_source() -> Error {
    Error::Data("analysis_unit requires a measured sample source".into())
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
