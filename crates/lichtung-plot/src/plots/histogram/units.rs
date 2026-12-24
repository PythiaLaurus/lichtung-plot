//! Coordinate and rate units of a bin table, before or after display conversion.
use crate::{
    stats::{BinField as F, BinMeasure, HistogramStat as H},
    units::Unit,
    Result,
};

#[derive(Clone, Copy)]
pub(crate) struct BinUnits<'a> {
    pub(crate) position: Option<&'a Unit>,
    pub(crate) mass: Option<&'a Unit>,
    pub(crate) measure: BinMeasure,
    pub(crate) log: bool,
}

impl BinUnits<'_> {
    pub(crate) fn sample_mass(
        position: Option<&Unit>,
        weights: Option<&crate::NumericValues>,
        measure: BinMeasure,
    ) -> Result<Option<Unit>> {
        let Some(column) = weights else {
            return Ok(None);
        };
        if let Some(unit) = column.get_unit() {
            if unit.is_log_position() || unit.may_be_temperature_point() {
                return Err(crate::Error::Data(
                    "histogram: weights must have additive units".into(),
                ));
            }
            Ok(Some(unit.clone()))
        } else {
            (position.is_some() || measure == BinMeasure::Transformed)
                .then(|| Unit::parse("1"))
                .transpose()
        }
    }

    pub(crate) fn field(self, field: F) -> Result<Option<Unit>> {
        let decade = self.measure == BinMeasure::Transformed;
        if matches!(field, F::Lower | F::Upper | F::Center | F::Width) {
            let coordinate = if self.log {
                Some(Unit::parse("decade")?)
            } else {
                self.position.cloned()
            };
            return if field == F::Width {
                coordinate.as_ref().map(Unit::difference).transpose()
            } else {
                Ok(coordinate)
            };
        }
        if matches!(field, F::Count | F::Mass | F::CumulativeMass) {
            if field != F::Count && self.mass.is_some() {
                return Ok(self.mass.cloned());
            }
            return (self.position.is_some() || self.log)
                .then(|| Unit::parse("count"))
                .transpose();
        }
        let height = match field {
            F::Probability | F::CumulativeProbability => H::Probability,
            F::Percent | F::CumulativePercent => H::Percent,
            F::Frequency => H::Frequency,
            F::Density => H::Density,
            _ => return Ok(None),
        };
        let rate_position = decade.then(|| Unit::parse("decade")).transpose()?;
        rate_position
            .as_ref()
            .or(self.position)
            .map(|u| crate::plots::distribution_units::height_unit(height, u, self.mass))
            .transpose()
    }
}
