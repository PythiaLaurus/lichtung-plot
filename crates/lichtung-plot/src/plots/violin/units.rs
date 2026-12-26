//! Project supplied measurements once, before looking them up by group.
//! Input columns, row IDs and probability keys are never replaced on the plot.
use super::result::DensityProfiles;
use crate::{
    data::Bounds,
    plots::{distribution_units::Measure, BoxSummary},
    units::Converter,
    Error, NumericValues, Result,
};

struct Position<'a>(Option<&'a Converter>);

impl Position<'_> {
    fn column(&self, values: &NumericValues) -> Result<NumericValues> {
        let Some(position) = self.0 else {
            if values.get_unit().is_some() {
                return Err(Error::Data(
                    format!(
                        "density profiles: measured {} requires a coordinate unit",
                        values.name()
                    )
                    .into(),
                ));
            }
            return Ok(values.clone());
        };
        let source = position.source();
        let target = position.target();
        let unit = values.get_unit().unwrap_or(source);
        if unit.same_representation(source) && source.same_representation(target) {
            return values.convert_measurements(source, target);
        }
        // Auxiliary columns use compatible representations of the original
        // coordinate. Apply the axis equivalency only after that conversion.
        let align = unit.converter_to(source)?;
        values.map_measurements(target, |_, x| position.convert(align.convert(x)?))
    }

    fn pair(
        &self,
        low: &NumericValues,
        high: &NumericValues,
    ) -> Result<(NumericValues, NumericValues)> {
        let mut pair = (self.column(low)?, self.column(high)?);
        if self.0.is_some_and(Converter::is_decreasing) {
            std::mem::swap(&mut pair.0, &mut pair.1);
        }
        Ok(pair)
    }

    fn bounds(&self, b: &Bounds) -> Result<(NumericValues, NumericValues)> {
        self.pair(b.lower(), b.upper())
    }

    fn summary(&self, s: &BoxSummary) -> Result<BoxSummary> {
        let (q1, q3) = self.pair(s.q1(), s.q3())?;
        let (low, high) = self.pair(s.low(), s.high())?;
        let mut summary = BoxSummary::from_groups(
            s.groups().clone(),
            q1,
            self.column(s.median())?,
            q3,
            low,
            high,
        )?;
        if let Some(values) = s.get_means() {
            summary = summary.means(self.column(values)?)?;
        }
        if let Some(bounds) = s.get_notches() {
            let (lo, hi) = self.bounds(bounds)?;
            summary = summary.notches(lo, hi)?;
        }
        if let Some(bounds) = s.get_fences() {
            let (lo, hi) = self.bounds(bounds)?;
            summary = summary.fences(lo, hi)?;
        }
        if let Some(obs) = s.get_outliers() {
            summary = summary.outliers_with_source_rows(
                obs.groups().clone(),
                self.column(obs.values())?,
                obs.source_rows().cloned(),
            )?;
        }
        Ok(summary)
    }
}

pub(super) fn project_auxiliaries(
    p: &DensityProfiles,
    measure: Option<&Measure>,
) -> Result<DensityProfiles> {
    let position = Position(measure.map(|u| &u.position));
    let mut result = p.clone();
    if let Some(s) = p.get_summaries() {
        result = result.summaries(position.summary(s)?)?;
    }
    if let Some(obs) = p.get_observations() {
        let values = position.column(obs.values())?;
        let groups = obs.groups().clone();
        result = if let Some(rows) = obs.source_rows() {
            result.observations_with_rows(groups, values, rows.clone())?
        } else {
            result.observations(groups, values)?
        };
    }
    if let Some(m) = p.get_means() {
        result = result.means(m.groups().clone(), position.column(m.means())?)?;
    }
    if let Some(e) = p.get_extrema() {
        let (lo, hi) = position.pair(e.low(), e.high())?;
        result = result.extrema(e.groups().clone(), lo, hi)?;
    }
    if let Some(q) = p.get_quantiles() {
        result = result.quantiles(
            q.groups().clone(),
            q.probabilities().clone(),
            position.column(q.values())?,
        )?;
    }
    Ok(result)
}
