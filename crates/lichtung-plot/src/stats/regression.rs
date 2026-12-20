//! Stable display-only simple OLS and mean-response interval geometry.

use crate::Error;

#[derive(Debug, Clone, Copy)]
pub(crate) struct MeanResponseInterval {
    pub(crate) estimate: f64,
    pub(crate) lower: f64,
    pub(crate) upper: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct OlsFit {
    n: usize,
    x_scale: f64,
    y_scale: f64,
    x_mean_scaled: f64,
    y_mean_scaled: f64,
    slope_scaled: f64,
    sxx_scaled: f64,
    residual_sum_squares_scaled: f64,
    intercept: f64,
    slope: f64,
    r_squared: Option<f64>,
    observations: Option<Vec<OlsObservation>>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct OlsObservation {
    pub(crate) fitted: f64,
    pub(crate) residual: f64,
    pub(crate) leverage: f64,
}

#[cfg(test)]
thread_local! {
    static OLS_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl OlsFit {
    pub(crate) fn new(x: &[f64], y: &[f64]) -> Result<Self, Error> {
        Self::with_observations(x, y, false)
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "an in-memory sample cannot approach the first usize not exactly representable as f64"
    )]
    pub(crate) fn with_observations(x: &[f64], y: &[f64], capture: bool) -> Result<Self, Error> {
        #[cfg(test)]
        OLS_CALLS.with(|count| count.set(count.get() + 1));
        if x.len() != y.len() {
            return Err(Error::Data(
                format!("ols: x.len() ({}) != y.len() ({})", x.len(), y.len()).into(),
            ));
        }
        if x.len() < 2 {
            return Err(Error::Data(
                format!("ols: need at least 2 points, got {}", x.len()).into(),
            ));
        }
        if x.iter().chain(y).any(|value| !value.is_finite()) {
            return Err(Error::Data(
                "ols: x and y must contain only finite values".into(),
            ));
        }

        let x_scale = nonzero_scale(x);
        let y_scale = nonzero_scale(y);
        let n = x.len();
        let n_f = n as f64;
        let x_mean_scaled = compensated_sum(x.iter().map(|value| value / x_scale))? / n_f;
        let y_mean_scaled = compensated_sum(y.iter().map(|value| value / y_scale))? / n_f;
        let mut predictor_variation = CompensatedSum::default();
        let mut cross_product = CompensatedSum::default();
        let mut response_variation = CompensatedSum::default();
        let mut constant_response = true;
        for (index, (&x_value, &y_value)) in x.iter().zip(y).enumerate() {
            if index.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let dx = x_value / x_scale - x_mean_scaled;
            // Decide constancy on the finite observations themselves. Squaring
            // unscaled deviations can underflow even for distinct responses.
            constant_response &= y_value.partial_cmp(&y[0]) == Some(std::cmp::Ordering::Equal);
            let dy = y_value / y_scale - y_mean_scaled;
            predictor_variation.add(dx * dx)?;
            cross_product.add(dx * dy)?;
            response_variation.add(dy * dy)?;
        }
        let denominator = predictor_variation.finish()?;
        if denominator == 0.0 {
            return Err(Error::Data(
                "ols: x has zero variance; slope is undefined".into(),
            ));
        }
        let covariance_numerator = cross_product.finish()?;
        let total_variation = response_variation.finish()?;
        let slope_scaled = covariance_numerator / denominator;
        let normalized_intercept = y_mean_scaled - slope_scaled * x_mean_scaled;
        let intercept = normalized_intercept * y_scale;
        let slope = (slope_scaled * y_scale) / x_scale;
        if !intercept.is_finite() || !slope.is_finite() {
            return Err(Error::Data(
                "ols: fitted coefficients are not numerically representable".into(),
            ));
        }
        let r_squared = (!constant_response).then(|| {
            // Normalize before forming the sums of squares. At least one
            // response has magnitude one, so distinct values have positive
            // variation even when their unscaled squares round to zero.
            let correlation = (covariance_numerator / denominator.sqrt()) / total_variation.sqrt();
            correlation.mul_add(correlation, 0.0).clamp(0.0, 1.0)
        });

        let mut residual_sum_squares_scaled = CompensatedSum::default();
        let mut observations = capture.then(Vec::new);
        if let Some(values) = &mut observations {
            crate::data::source::reserve_source(values, n)?;
        }
        for (index, (&x_value, &y_value)) in x.iter().zip(y).enumerate() {
            if index.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let estimate_scaled =
                y_mean_scaled + slope_scaled * (x_value / x_scale - x_mean_scaled);
            let residual_scaled = y_value / y_scale - estimate_scaled;
            residual_sum_squares_scaled.add(residual_scaled * residual_scaled)?;
            if let Some(values) = &mut observations {
                values.push(OlsObservation {
                    fitted: estimate_scaled * y_scale,
                    residual: residual_scaled * y_scale,
                    leverage: 1.0 / n_f + (x_value / x_scale - x_mean_scaled).powi(2) / denominator,
                });
            }
        }

        Ok(Self {
            n,
            x_scale,
            y_scale,
            x_mean_scaled,
            y_mean_scaled,
            slope_scaled,
            sxx_scaled: denominator,
            residual_sum_squares_scaled: residual_sum_squares_scaled.finish()?,
            intercept,
            slope,
            r_squared,
            observations,
        })
    }

    pub(crate) fn observations(&self) -> Option<&[OlsObservation]> {
        self.observations.as_deref()
    }

    pub(crate) fn residual_sum_squares(&self) -> Option<f64> {
        let value = (self.residual_sum_squares_scaled.sqrt() * self.y_scale).powi(2);
        value.is_finite().then_some(value)
    }

    pub(crate) const fn coefficients(&self) -> (f64, f64, Option<f64>) {
        (self.intercept, self.slope, self.r_squared)
    }

    pub(crate) fn predict(&self, x: f64) -> Result<f64, Error> {
        if !x.is_finite() {
            return Err(Error::Data(
                "ols: prediction coordinate must be finite".into(),
            ));
        }
        let estimate = self.prediction_scaled(x) * self.y_scale;
        if estimate.is_finite() {
            Ok(estimate)
        } else {
            Err(Error::Data(
                "ols: fitted value is not numerically representable".into(),
            ))
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "an in-memory sample cannot approach the first usize not exactly representable as f64"
    )]
    pub(crate) fn pointwise_mean_response_95(&self, x: f64) -> Result<MeanResponseInterval, Error> {
        if self.n < 3 {
            return Err(Error::Data(format!(
                "regression: a pointwise mean-response Student-t band requires at least 3 points, got {}",
                self.n
            ).into()));
        }
        if !x.is_finite() {
            return Err(Error::Data(
                "regression: band coordinate must be finite".into(),
            ));
        }
        let residual_df = self.n - 2;
        let critical = super::student_t_critical_975(residual_df)
            .map_err(|reason| Error::Data(format!("regression: {reason}").into()))?;
        let x_scaled = x / self.x_scale;
        let leverage =
            1.0 / self.n as f64 + (x_scaled - self.x_mean_scaled).powi(2) / self.sxx_scaled;
        let mse_scaled = self.residual_sum_squares_scaled / residual_df as f64;
        let half_width_scaled = critical * (mse_scaled * leverage).sqrt();
        let estimate_scaled = self.prediction_scaled(x);
        let interval = MeanResponseInterval {
            estimate: estimate_scaled * self.y_scale,
            lower: (estimate_scaled - half_width_scaled) * self.y_scale,
            upper: (estimate_scaled + half_width_scaled) * self.y_scale,
        };
        if [interval.estimate, interval.lower, interval.upper]
            .into_iter()
            .all(f64::is_finite)
            && interval.lower <= interval.estimate
            && interval.estimate <= interval.upper
        {
            Ok(interval)
        } else {
            Err(Error::Data(
                "regression: confidence-band geometry is not numerically representable".into(),
            ))
        }
    }

    fn prediction_scaled(&self, x: f64) -> f64 {
        self.y_mean_scaled + self.slope_scaled * (x / self.x_scale - self.x_mean_scaled)
    }
}

/// Fit simple OLS and return `(intercept, slope, r_squared)`.
///
/// A constant response has zero total variation, so its R² is `None`.
/// The intercept and slope remain available. Callers needing a finite score
/// can choose an explicit convention for this case:
///
/// ```
/// use lichtung_plot::stats::regression::ols;
/// let (intercept, slope, r_squared) = ols(&[0., 1., 2.], &[5., 5., 5.])?;
/// assert_eq!((intercept, slope, r_squared), (5., 0., None));
/// let score = r_squared.unwrap_or(1.0); // count an exact constant fit as 1
/// assert_eq!(score, 1.0);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// # Errors
///
/// Returns an error for unequal lengths, fewer than two points, non-finite
/// values, zero x variance, or unrepresentable fitted coefficients.
pub fn ols(x: &[f64], y: &[f64]) -> Result<(f64, f64, Option<f64>), Error> {
    ols_with_operation(x, y, &crate::operation::OperationOptions::default())
}

/// Fit simple OLS with per-call cancellation. As in [`ols`], R² is `None`
/// for a constant response.
pub fn ols_with_operation(
    x: &[f64],
    y: &[f64],
    options: &crate::operation::OperationOptions,
) -> Result<(f64, f64, Option<f64>), Error> {
    crate::operation::run(options, || {
        crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
        let coefficients = OlsFit::new(x, y)?.coefficients();
        crate::operation::checkpoint()?;
        Ok(coefficients)
    })
}

fn nonzero_scale(values: &[f64]) -> f64 {
    let scale = values.iter().map(|value| value.abs()).fold(0.0, f64::max);
    if scale == 0.0 {
        1.0
    } else {
        scale
    }
}

fn compensated_sum(values: impl IntoIterator<Item = f64>) -> Result<f64, Error> {
    let mut sum = CompensatedSum::default();
    for (index, value) in values.into_iter().enumerate() {
        if index.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        sum.add(value)?;
    }
    sum.finish()
}

#[derive(Debug, Default)]
struct CompensatedSum {
    sum: f64,
    correction: f64,
}

impl CompensatedSum {
    fn add(&mut self, value: f64) -> Result<(), Error> {
        let next = self.sum + value;
        if !next.is_finite() {
            return Err(Error::Data(
                "ols: centered/scaled accumulation is not numerically representable".into(),
            ));
        }
        self.correction += if self.sum.abs() >= value.abs() {
            (self.sum - next) + value
        } else {
            (value - next) + self.sum
        };
        if !self.correction.is_finite() {
            return Err(Error::Data(
                "ols: centered/scaled accumulation is not numerically representable".into(),
            ));
        }
        self.sum = next;
        Ok(())
    }

    fn finish(self) -> Result<f64, Error> {
        let value = self.sum + self.correction;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(Error::Data(
                "ols: centered/scaled accumulation is not numerically representable".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::OlsFit;

    fn assert_close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} != {expected} within {tolerance}"
        );
    }

    #[test]
    fn constant_response_has_no_r_squared_but_retains_the_fit() {
        let x = [0., 1., 2.];
        let options = crate::operation::OperationOptions::default();
        for y in [[5.; 3], [-5.; 3], [-0., 0., -0.], [f64::from_bits(1); 3]] {
            assert_eq!(super::ols(&x, &y).unwrap(), (y[0], 0., None));
            assert_eq!(
                super::ols_with_operation(&x, &y, &options).unwrap(),
                (y[0], 0., None)
            );
        }
        assert!(super::ols(&[1.; 3], &[5.; 3]).is_err());
    }

    #[test]
    fn nonzero_response_variation_survives_underflow_and_small_relative_spread() {
        let x = [-1., 0., 1.];
        for scale in [1e-200, f64::from_bits(1)] {
            // Squaring either endpoint in the original units rounds to zero.
            let (_, _, r2) = super::ols(&x, &[-scale, 0., scale]).unwrap();
            assert_close(r2.unwrap(), 1., 1e-14);
            let (_, _, r2) = super::ols(&x, &[scale, 0., scale]).unwrap();
            assert_close(r2.unwrap(), 0., 1e-14);
        }
        let y = [1., 1.0_f64.next_up(), 1.];
        let (_, _, r2) = super::ols(&x, &y).unwrap();
        assert_close(r2.unwrap(), 0., 1e-14);
    }

    #[test]
    fn same_preparation_fit_does_not_train_twice() {
        use super::OLS_CALLS;
        let plot = crate::Plot::regression(
            crate::NumericValues::new("x", [1., 2., 3.]),
            crate::NumericValues::new("y", [1., 2., 4.]),
        )
        .x_unit("°C")
        .unwrap()
        .x_target_unit("°F")
        .unwrap()
        .y_unit("mm")
        .unwrap()
        .y_target_unit("cm")
        .unwrap();
        OLS_CALLS.with(|count| count.set(0));
        plot.stat_result().unwrap();
        assert_eq!(OLS_CALLS.with(std::cell::Cell::get), 1);
        let run = plot.render_with_results().unwrap();
        assert_eq!(OLS_CALLS.with(std::cell::Cell::get), 2);
        assert!(run.output().width() > 0.0);
        assert!(OlsFit::new(&[1., 2.], &[2., 3.])
            .unwrap()
            .observations()
            .is_none());
    }

    #[test]
    fn pointwise_band_matches_hard_coded_student_t_oracle() {
        let fit = OlsFit::new(&[1.0, 2.0, 3.0], &[1.0, 2.0, 4.0]).unwrap();
        let interval = fit.pointwise_mean_response_95(2.0).unwrap();

        assert_close(interval.estimate, 2.333_333_333_333_333_5, 1e-14);
        assert_close(interval.lower, -0.661_547_844_031_249_9, 1e-12);
        assert_close(interval.upper, 5.328_214_510_697_917, 1e-12);
    }

    #[test]
    fn fit_and_band_are_affine_and_scale_invariant() {
        let x = [1.0, 2.0, 4.0, 7.0, 11.0];
        let y = [2.0, 2.5, 5.0, 6.5, 10.0];
        let transformed_x = x.map(|value| 1_073_741_824.0 + 1_024.0 * value);
        let transformed_y = y.map(|value| -268_435_456.0 + 4_096.0 * value);
        let original = OlsFit::new(&x, &y).unwrap();
        let transformed = OlsFit::new(&transformed_x, &transformed_y).unwrap();
        let original_interval = original.pointwise_mean_response_95(4.0).unwrap();
        let transformed_interval = transformed
            .pointwise_mean_response_95(1_073_741_824.0 + 4_096.0)
            .unwrap();

        assert_close(
            transformed_interval.estimate,
            -268_435_456.0 + 4_096.0 * original_interval.estimate,
            1e-7,
        );
        assert_close(
            transformed_interval.lower,
            -268_435_456.0 + 4_096.0 * original_interval.lower,
            1e-7,
        );
        assert_close(
            transformed_interval.upper,
            -268_435_456.0 + 4_096.0 * original_interval.upper,
            1e-7,
        );
    }

    #[test]
    fn pointwise_band_rejects_two_points() {
        let fit = OlsFit::new(&[2.0, 4.0], &[5.0, 9.0]).unwrap();

        assert!(fit
            .pointwise_mean_response_95(3.0)
            .unwrap_err()
            .to_string()
            .contains("at least 3 points"));
    }
}
