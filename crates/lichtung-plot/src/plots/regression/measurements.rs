//! One fit, two coordinate systems. The solver, prediction grid and Student-t
//! calculation use the original observations. Only their finished geometry
//! and diagnostics are mapped to the effective axes.

use crate::{
    builder::PlotDescription,
    stats::regression::OlsFit,
    units::{Converter, Unit},
    NumericValues, Result,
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

    /// Predictions already use the final response coordinate. Only observed
    /// responses and the predictor grid still need conversion.
    pub(super) fn convert_geometry(
        &self,
        points: &mut [(f64, f64)],
        line: &mut [(f64, f64); 2],
        band: Option<&mut [(f64, f64, f64)]>,
        ranges: &mut [(f64, f64); 2],
    ) -> Result<()> {
        if let Some(map) = &self.predictor {
            ranges[0] = map.convert_interval(ranges[0])?;
            for (x, _) in points.iter_mut().chain(line) {
                crate::operation::check()?;
                *x = map.convert(*x)?;
            }
            for (x, _, _) in band.into_iter().flatten() {
                *x = map.convert(*x)?;
            }
        }
        if let Some(map) = &self.response {
            ranges[1] = map.convert_interval(ranges[1])?;
            for (_, y) in points {
                *y = map.convert(*y)?;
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

    pub(super) fn residual_field(&self, values: NumericValues) -> Result<NumericValues> {
        Ok(field(
            values,
            self.y.as_ref().map(Unit::difference).transpose()?.as_ref(),
        ))
    }

    pub(super) fn slope_unit(&self) -> Result<Option<Unit>> {
        self.x
            .as_ref()
            .zip(self.y.as_ref())
            .map(|(x, y)| y.difference()?.div(&x.difference()?))
            .transpose()
    }

    pub(super) fn fit(&self, x: &[f64], y: &[f64], capture: bool) -> Result<(OlsFit, (f64, f64))> {
        let fit = OlsFit::new(x, y)?;
        // Validate the requested coefficients before allocating any row
        // diagnostics, especially if the source line needs exact evaluation.
        let coefficients = self.coefficients(&fit)?;
        let mut fit = fit.with_response(self.response.clone());
        if capture {
            fit.capture_observations(x, y)?;
        }
        Ok((fit, coefficients))
    }

    fn coefficients(&self, fit: &OlsFit) -> Result<(f64, f64)> {
        if self.predictor.is_none() && self.response.is_none() {
            return fit.source_coefficients();
        }
        let (intercept, slope) = fit.exact_coefficients();
        Converter::affine_model_exact(
            self.predictor.as_ref(),
            self.response.as_ref(),
            &intercept,
            &slope,
        )
    }

    pub(super) fn rss_unit(&self) -> Result<Option<Unit>> {
        self.y.as_ref().map(|u| u.difference()?.pow(2)).transpose()
    }

    pub(super) fn rss(&self, fit: &OlsFit) -> Result<Option<f64>> {
        match &self.response {
            Some(map) => map
                .squared_difference(&fit.exact_residual_sum_squares())
                .map(Some),
            None => Ok(fit.residual_sum_squares()),
        }
    }
}

fn field(values: NumericValues, unit: Option<&Unit>) -> NumericValues {
    match unit {
        Some(unit) => values.with_default_unit(unit),
        None => values,
    }
}

#[cfg(test)]
mod tests {
    use crate::{stats::RegressionBand, NumericValues, Plot, Result};

    #[test]
    fn squared_residuals_round_once_in_the_display_unit() -> Result<()> {
        // By symmetry both coefficients vanish. The exact RSS is four
        // times the square of the input binary64 value times the scale².
        let rss = |a: f64, from: &str, to: &str| -> Result<Option<f64>> {
            let result = Plot::regression(
                NumericValues::new("x", [-1., 0., 1., 2.]),
                NumericValues::new("y", [a, -a, -a, a]).unit(from)?,
            )
            .y_target_unit(to)?
            .stat_result()?;
            Ok(result.groups()[0].diagnostics().residual_sum_squares())
        };
        assert_eq!(rss(1e-200, "m^4", "fm^4")?, Some(4e-280));
        assert_eq!(rss(1e200, "fm^4", "m^4")?, Some(4e280));
        // Rounding the original RSS first gives 676.0000000000001.
        assert_eq!(rss(0.13, "m", "cm")?, Some(676.));
        assert!(rss(1e-200, "m^2", "fm^2").is_err());
        assert!(rss(1e200, "fm^2", "m^2").is_err());

        // The first residual is 17/6 °C. Rounding it before changing scale
        // gives 5.1000000000000005 instead of the nearest value to 51/10.
        let rows = Plot::regression(
            NumericValues::new("x", [0., 1., 2.]),
            NumericValues::new("y", [17., 0., 0.]).unit("°C")?,
        )
        .y_target_unit("°F")?
        .stat_result()?;
        let group = &rows.groups()[0];
        assert_eq!(group.observations().residual().get(0), Some(Some(5.1)));
        assert_eq!(group.observations().fitted().get(0), Some(Some(57.5)));
        assert_eq!(group.predictions().fitted().get(0), Some(Some(57.5)));
        Ok(())
    }

    #[test]
    fn affine_coefficients_use_the_unrounded_line() -> Result<()> {
        // y = 16 + 9/10 x in Celsius gives y = x'/2 in Fahrenheit.
        let result = Plot::regression(
            NumericValues::new("x", [0., 10., 20.]).unit("°C")?,
            NumericValues::new("y", [16., 25., 34.]),
        )
        .x_target_unit("°F")?
        .stat_result()?;
        let values = result.groups()[0]
            .parameters()
            .get_coefficients()
            .unwrap()
            .values();
        assert_eq!(values.get(0), Some(Some(0.)));
        assert_eq!(values.get(1), Some(Some(0.5)));

        for (x, y, from, to, expected, rss) in [
            ([0., 3., 6.], [0., 1., 2.], "m", "cm", 100. / 3., 0.),
            // A source slope outside binary64 also disables the row fast
            // path. The non-collinear case must retain its residuals.
            (
                [0., 5e-161, 1e-160],
                [1e150, 1e150, -1e150],
                "fm",
                "m",
                -2e295,
                6.666_666_666_666_666e269,
            ),
            (
                [0., 5e199, 1e200],
                [0., 5e-131, 1e-130],
                "m",
                "fm",
                1e-315,
                0.,
            ),
        ] {
            let result = Plot::regression(
                NumericValues::new("x", x),
                NumericValues::new("y", y).unit(from)?,
            )
            .band(RegressionBand::Hidden)
            .y_target_unit(to)?
            .stat_result()?;
            let group = &result.groups()[0];
            let values = group.parameters().get_coefficients().unwrap().values();
            assert_eq!(values.get(1), Some(Some(expected)));
            assert_eq!(group.diagnostics().residual_sum_squares(), Some(rss));
        }
        Ok(())
    }
}
