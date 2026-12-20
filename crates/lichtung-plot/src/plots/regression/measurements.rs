//! One fit, two coordinate systems. The solver, prediction grid and Student-t
//! calculation use the original observations. Only their finished geometry
//! and diagnostics are mapped to the effective axes.

use crate::{
    builder::PlotDescription,
    units::{Converter, Unit},
    Error, NumericValues, Result,
};

#[derive(Debug)]
pub(super) struct FitUnits {
    x: Option<Unit>,
    pub(super) y: Option<Unit>,
    predictor: Option<Converter>,
    response: Option<Converter>,
}

impl FitUnits {
    pub(super) fn new(chart: &PlotDescription) -> Result<Self> {
        Ok(Self {
            x: chart.estimate_unit(0).cloned(),
            y: chart.estimate_unit(1).cloned(),
            predictor: chart.estimate_converter(0)?,
            response: chart.estimate_converter(1)?,
        })
    }

    pub(super) fn convert_geometry(
        &self,
        points: &mut [(f64, f64)],
        line: &mut [(f64, f64); 2],
        band: Option<&mut [(f64, f64, f64)]>,
        predicted: &mut [f64],
        ranges: &mut [(f64, f64); 2],
    ) -> Result<()> {
        if self.predictor.is_none() && self.response.is_none() {
            return Ok(());
        }
        if let Some(map) = &self.predictor {
            ranges[0] = map.convert_interval(ranges[0])?;
        }
        if let Some(map) = &self.response {
            ranges[1] = map.convert_interval(ranges[1])?;
            for value in predicted {
                *value = map.convert(*value)?;
            }
        }
        for (x, y) in points.iter_mut().chain(line) {
            crate::operation::check()?;
            if let Some(map) = &self.predictor {
                *x = map.convert(*x)?;
            }
            if let Some(map) = &self.response {
                *y = map.convert(*y)?;
            }
        }
        for (x, lo, hi) in band.into_iter().flatten() {
            if let Some(map) = &self.predictor {
                *x = map.convert(*x)?;
            }
            if let Some(map) = &self.response {
                (*lo, *hi) = map.convert_interval((*lo, *hi))?;
            }
        }
        Ok(())
    }

    pub(super) fn predictor_field(&self, values: NumericValues) -> NumericValues {
        field(values, self.x.as_ref())
    }

    pub(super) fn response_field(&self, values: NumericValues) -> NumericValues {
        field(values, self.y.as_ref())
    }

    pub(super) fn response(&self, values: NumericValues) -> Result<NumericValues> {
        if let Some(map) = &self.response {
            values.convert_measurements(map.source(), map.target())
        } else {
            Ok(self.response_field(values))
        }
    }

    pub(super) fn residual(&self, values: NumericValues) -> Result<NumericValues> {
        if let Some(map) = &self.response {
            values.convert_measurements(&map.source().difference()?, &map.target().difference()?)
        } else {
            Ok(field(
                values,
                self.y.as_ref().map(Unit::difference).transpose()?.as_ref(),
            ))
        }
    }

    pub(super) fn slope_unit(&self) -> Result<Option<Unit>> {
        self.x
            .as_ref()
            .zip(self.y.as_ref())
            .map(|(x, y)| y.difference()?.div(&x.difference()?))
            .transpose()
    }

    pub(super) fn coefficients(&self, intercept: f64, slope: f64) -> Result<(f64, f64)> {
        // x' = ax + b, y' = cy + d. Convert the quotient in one operation,
        // then shift the intercept to the new predictor origin.
        let slope = match (&self.predictor, &self.response) {
            (Some(x), Some(y)) => {
                let source = y.source().difference()?.div(&x.source().difference()?)?;
                let target = y.target().difference()?.div(&x.target().difference()?)?;
                source.converter_to(&target)?.convert(slope)?
            }
            (Some(x), None) => x
                .target()
                .difference()?
                .converter_to(&x.source().difference()?)?
                .convert(slope)?,
            (None, Some(y)) => y
                .source()
                .difference()?
                .converter_to(&y.target().difference()?)?
                .convert(slope)?,
            (None, None) => return Ok((intercept, slope)),
        };
        let mut intercept = self
            .response
            .as_ref()
            .map_or(Ok(intercept), |y| y.convert(intercept))?;
        if let Some(x) = &self.predictor {
            intercept = (-slope).mul_add(x.convert(0.)?, intercept);
        }
        if !intercept.is_finite() {
            return Err(Error::Data(
                "regression: converted intercept is not representable".into(),
            ));
        }
        Ok((intercept, slope))
    }

    pub(super) fn rss_unit(&self) -> Result<Option<Unit>> {
        self.y.as_ref().map(|u| u.difference()?.pow(2)).transpose()
    }

    pub(super) fn rss(&self, value: Option<f64>) -> Result<Option<f64>> {
        if let (Some(map), Some(value)) = (&self.response, value) {
            let source = map.source().difference()?.pow(2)?;
            let target = map.target().difference()?.pow(2)?;
            return source.converter_to(&target)?.convert(value).map(Some);
        }
        Ok(value)
    }
}

fn field(values: NumericValues, unit: Option<&Unit>) -> NumericValues {
    match unit {
        Some(unit) => values.with_default_unit(unit),
        None => values,
    }
}
