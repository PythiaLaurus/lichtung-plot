//! Estimators run in the declared observation space. On the working copy,
//! attach inherited units without turning a display choice into a refit.

use super::{Error, NumericValues, PlotDescription, PlotInput, Result, Unit};
use crate::units::{Converter, Equivalency};

impl PlotInput {
    pub(super) fn retain_addends(
        values: &mut NumericValues,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
    ) -> Result<()> {
        if source.log_kind().is_some() || target.log_kind().is_some() {
            return Err(Error::Data(
                "stacked bars require additive contributions; convert logarithmic inputs to the underlying linear quantity before summing".into(),
            ));
        }
        if source.kind() == crate::units::QuantityKind::Temperature {
            return Err(Error::Data(
                "stacked bars cannot sum temperature points; use temperature differences".into(),
            ));
        }
        Self::retain_observations(values, source, target, relation)
    }

    pub(super) fn retain_observations(
        values: &mut NumericValues,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
    ) -> Result<()> {
        if !source.converter_in(target, relation)?.is_affine() {
            return Err(Error::Data(
                "this estimator requires an affine unit conversion".into(),
            ));
        }
        Self::retain_samples(values, source)
    }

    pub(super) fn retain_samples(values: &mut NumericValues, source: &Unit) -> Result<()> {
        if values.variable_units().is_some() {
            return Err(Error::Data(
                format!(
                    "{}: a reduction over mixed columns requires a common observation unit",
                    values.name()
                )
                .into(),
            ));
        }
        *values = values.with_default_unit(source);
        Ok(())
    }
}

impl PlotDescription {
    /// Train from the positions a producer actually uses. Auxiliary columns
    /// have their own observation domain, even when mounted on the same axis.
    pub(super) fn observation_extent(
        &self,
        column: &NumericValues,
        source: &Unit,
        rows: Option<&[usize]>,
    ) -> Result<(f64, f64)> {
        let mut extent = (f64::INFINITY, f64::NEG_INFINITY);
        let paired = match self.input_ref() {
            PlotInput::Marginal { x, y } | PlotInput::Regression { x, y } => {
                if std::ptr::eq(column, x) {
                    Some(y)
                } else if std::ptr::eq(column, y) {
                    Some(x)
                } else {
                    None
                }
            }
            PlotInput::Waterfall { base, deltas, .. } if std::ptr::eq(column, deltas) => {
                let difference = source.difference()?;
                let convert = deltas
                    .get_unit()
                    .unwrap_or(&difference)
                    .converter_to(&difference)?;
                let mut position = *base;
                extent = (position, position);
                for row in super::prepare::observation_slots(deltas, rows) {
                    let value = deltas.get(row).flatten();
                    crate::operation::check()?;
                    let Some(value) = value.filter(|v| v.is_finite()) else {
                        return Err(Error::Data(
                            format!("waterfall: expected a finite contribution at row {row}")
                                .into(),
                        ));
                    };
                    position += convert.convert(value)?;
                    if !position.is_finite() {
                        return Err(Error::Data(
                            format!("waterfall: cumulative position overflows at row {row}").into(),
                        ));
                    }
                    extent.0 = extent.0.min(position);
                    extent.1 = extent.1.max(position);
                }
                return Ok(extent);
            }
            _ => None,
        };
        for slot in super::prepare::observation_slots(column, rows) {
            let value = column.get(slot).flatten();
            crate::operation::check()?;
            let Some(value) = value.filter(|v| v.is_finite()) else {
                continue;
            };
            if paired.is_some_and(|other| !other.get(slot).flatten().is_some_and(f64::is_finite)) {
                continue;
            }
            extent.0 = extent.0.min(value);
            extent.1 = extent.1.max(value);
        }
        Ok(extent)
    }

    pub(crate) fn estimate_unit(&self, logical: usize) -> Option<&Unit> {
        let side = self.payload.axis_order.pair([0, 1])[logical];
        self.payload.axes[side].effective_unit()
    }

    pub(crate) fn estimate_converter(&self, logical: usize) -> Result<Option<Converter>> {
        let side = self.payload.axis_order.pair([0, 1])[logical];
        match (self.source_unit(side), self.estimate_unit(logical)) {
            (Some(source), Some(target)) if !source.same_representation(target) => source
                .converter_in(target, self.axis_equivalency(side))
                .map(Some),
            _ => Ok(None),
        }
    }

    /// Only the numeric summary locations are on the measured axis. Cell
    /// keys and exact sample counts have independent types and domains.
    pub(crate) fn measure_summary(
        &self,
        logical: usize,
        columns: &mut [(crate::stats::StatField, crate::data::DataPayload)],
    ) {
        use crate::{
            data::DataPayload,
            stats::{StatField, SummaryField},
        };
        let Some(unit) = self.estimate_unit(logical) else {
            return;
        };
        for (field, payload) in columns {
            if let (
                StatField::Summary(
                    SummaryField::Estimate | SummaryField::Lower | SummaryField::Upper,
                ),
                DataPayload::Numeric(values),
            ) = (field, payload)
            {
                *values = values.with_default_unit(unit);
            }
        }
    }
}

impl PlotDescription {
    /// Additional supplied positions on the same axis as the central value.
    /// An endpoint can carry its own (compatible) source declaration.
    pub(super) fn estimate_positions(&self, side: usize) -> [Option<&NumericValues>; 2] {
        use PlotInput as P;
        let logical = self.payload.axis_order.pair([0, 1])[side];
        let bounds = match (self.input_ref(), logical) {
            (P::PointInterval { bounds, .. } | P::Forest { bounds, .. }, 0)
            | (P::Interaction { bounds, .. }, 1) => Some(bounds),
            (P::Coefficient { input, .. }, 0) => input.bounds(),
            (P::HorizontalBar { input, .. }, 0) | (P::Bar { input, .. }, 1) => input.bounds(),
            (P::Dumbbell { right, .. }, 0) => return [Some(right), None],
            (_, 1) => self.payload.line_band.as_ref(),
            _ => None,
        };
        [
            bounds.map(crate::data::Bounds::lower),
            bounds.map(crate::data::Bounds::upper),
        ]
    }

    pub(super) fn supplied_positions_have_units(&self, side: usize) -> bool {
        self.estimate_positions(side)
            .into_iter()
            .flatten()
            .any(|v| v.get_unit().is_some() || v.variable_units().is_some())
    }

    pub(in crate::builder) fn original_measurement_unit(
        &self,
        values: &NumericValues,
    ) -> Option<Unit> {
        (0..2).find_map(|side| {
            let primary = self
                .measurement(side)
                .is_some_and(|v| std::ptr::eq(v, values));
            if primary && matches!(self.input_ref(), PlotInput::Waterfall { .. }) {
                return self.source_unit(side)?.difference().ok();
            }
            if primary
                || self
                    .estimate_positions(side)
                    .into_iter()
                    .flatten()
                    .any(|v| std::ptr::eq(v, values))
            {
                self.source_unit(side).cloned()
            } else {
                None
            }
        })
    }
}

impl crate::data::Bounds {
    /// A supplied bound is a position, including when it has a different
    /// representation from the point estimate. Keep masks and source slots.
    pub(super) fn convert_estimate_positions(
        &mut self,
        source: &Unit,
        target: &Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> Result<()> {
        let lo = self.lower.get_unit().unwrap_or(source);
        let hi = self.upper.get_unit().unwrap_or(source);
        let decreasing = lo.converter_in(target, relation)?.is_decreasing();
        if hi.converter_in(target, relation)?.is_decreasing() != decreasing {
            return Err(Error::Data(
                "interval endpoints must have the same physical orientation".into(),
            ));
        }
        let lower = self.lower.convert_in(lo, target, relation)?;
        let upper = self.upper.convert_in(hi, target, relation)?;
        if lo.same_representation(hi)
            && !lo.same_representation(target)
            && self.lower.variable_units().is_none()
            && self.upper.variable_units().is_none()
        {
            let original = self.lower.iter().zip(self.upper.iter());
            let converted = lower.iter().zip(upper.iter());
            for (row, (before, after)) in original.zip(converted).enumerate() {
                crate::operation::check()?;
                if let ((Some(a), Some(b)), (Some(x), Some(y))) = (before, after) {
                    if a.is_finite()
                        && b.is_finite()
                        && a.partial_cmp(&b) != Some(std::cmp::Ordering::Equal)
                        && x.partial_cmp(&y) == Some(std::cmp::Ordering::Equal)
                    {
                        return Err(Error::Data(
                            format!(
                                "interval at row {row} collapses converting {} to {}",
                                lo.expression(),
                                target.expression()
                            )
                            .into(),
                        ));
                    }
                }
            }
        }
        (self.lower, self.upper) = if decreasing {
            (upper, lower)
        } else {
            (lower, upper)
        };
        Ok(())
    }
}
