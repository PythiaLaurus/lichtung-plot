//! Stable display-only simple OLS and mean-response interval geometry.

use crate::{
    numeric::binary::{signed_ratio, units},
    Error,
};
use num_bigint::{BigInt, BigUint};
use num_rational::BigRational;

use moments::Moments;

mod moments;
mod observations;
#[cfg(test)]
mod precision_tests;

#[derive(Debug, Clone, Copy)]
pub(crate) struct MeanResponseInterval {
    pub(crate) estimate: f64,
    pub(crate) lower: f64,
    pub(crate) upper: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct OlsFit {
    n: usize,
    moments: Moments,
    determinant: BigUint,
    // The source approximation also accelerates row capture. Its range is
    // only a requirement when the caller requests source coefficients.
    source: Result<(f64, f64), &'static str>,
    pub(crate) r_squared: Option<f64>,
    observations: Option<Vec<OlsObservation>>,
    // The source moments stay exact. Map only evaluated response coordinates.
    response: Option<crate::units::Converter>,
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

fn check_row(index: usize) -> crate::Result<()> {
    if index.is_multiple_of(1024) {
        crate::operation::checkpoint()?;
    }
    crate::operation::check()
}

fn coefficient(numerator: &BigInt, denominator: BigUint) -> Result<f64, &'static str> {
    let value = signed_ratio(numerator.clone(), denominator)
        .map_err(|_| "ols: fitted coefficients are not numerically representable")?;
    if value == 0. && numerator != &BigInt::ZERO {
        return Err("ols: nonzero fitted coefficient underflows binary64");
    }
    Ok(value)
}

impl OlsFit {
    pub(crate) fn new(x: &[f64], y: &[f64]) -> Result<Self, Error> {
        #[cfg(test)]
        OLS_CALLS.with(|count| count.set(count.get() + 1));
        if x.len() != y.len() {
            return Err(Error::Data(
                format!("ols: x.len() ({}) != y.len() ({})", x.len(), y.len()).into(),
            ));
        }
        let n = x.len();
        if n < 2 {
            return Err(Error::Data(
                format!("ols: need at least 2 points, got {n}").into(),
            ));
        }

        let moments = Moments::collect(x, y)?;
        let source = coefficient(
            &moments.intercept_numerator,
            moments.xx.magnitude() << 1074_usize,
        )
        .and_then(|intercept| {
            let slope = coefficient(&moments.xy, moments.xx.magnitude().clone())?;
            Ok((intercept, slope))
        });
        let product = &moments.xx * &moments.yy;
        let square = &moments.xy * &moments.xy;
        // The exact centered sum is zero iff all original responses are equal.
        let r_squared = if moments.yy == BigInt::ZERO {
            None
        } else {
            Some(signed_ratio(square.clone(), product.magnitude().clone())?)
        };
        let determinant = (product - square).into_parts().1;
        Ok(Self {
            n,
            moments,
            determinant,
            source,
            r_squared,
            observations: None,
            response: None,
        })
    }

    pub(crate) fn with_response(mut self, response: Option<crate::units::Converter>) -> Self {
        self.response = response;
        self
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "sample count used only for leverage"
    )]
    pub(crate) fn capture_observations(&mut self, x: &[f64], y: &[f64]) -> crate::Result<()> {
        debug_assert_eq!((x.len(), y.len()), (self.n, self.n));
        let mut rows = Vec::new();
        crate::data::source::reserve_source(&mut rows, self.n)?;
        let m = &self.moments;
        // Shift before scaling so the normalized spread stays of order one,
        // including for adjacent predictors or opposite finite extremes.
        let (min, max) = m.x_range;
        let origin = min.midpoint(max);
        let scale = (max - origin).max(origin - min);
        let radius = units(scale)?.into_parts().1;
        let mean = signed_ratio(&m.sum_x - units(origin)? * self.n, &radius * self.n)?;
        let sxx = signed_ratio(m.xx.clone(), &radius * &radius * self.n)?;
        let tails = self
            .source
            .ok()
            .filter(|_| self.response.is_none())
            .map(|pair| observations::Tails::new(self, pair))
            .transpose()?;
        for (index, (&a, &b)) in x.iter().zip(y).enumerate() {
            check_row(index)?;
            let (fitted, residual) = if self.determinant == BigUint::ZERO {
                (
                    self.response.as_ref().map_or(Ok(b), |map| map.convert(b))?,
                    0.,
                )
            } else if let Some(pair) = tails.as_ref().and_then(|t| t.evaluate(a, b)) {
                pair
            } else {
                let predicted = self.numerator(a)?;
                let difference = units(b)? * &m.xx - &predicted;
                (
                    self.position(predicted, false)?,
                    self.position(difference, true)?,
                )
            };
            let dx = (a - origin) / scale - mean;
            rows.push(OlsObservation {
                fitted,
                residual,
                leverage: 1. / self.n as f64 + dx * dx / sxx,
            });
        }
        self.observations = Some(rows);
        Ok(())
    }

    pub(crate) fn observations(&self) -> Option<&[OlsObservation]> {
        self.observations.as_deref()
    }

    fn rss_denominator(&self) -> BigUint {
        // RSS = (xx*yy - xy²)/(n*xx), still in squared subnormal units.
        (self.moments.xx.magnitude() * self.n) << 2148_usize
    }

    pub(crate) fn exact_residual_sum_squares(&self) -> BigRational {
        BigRational::new(
            self.determinant.clone().into(),
            self.rss_denominator().into(),
        )
    }

    pub(crate) fn residual_sum_squares(&self) -> Option<f64> {
        let denominator = self.rss_denominator();
        let value = signed_ratio(self.determinant.clone().into(), denominator).ok()?;
        (value != 0. || self.determinant == BigUint::ZERO).then_some(value)
    }

    pub(crate) fn source_coefficients(&self) -> crate::Result<(f64, f64)> {
        self.source.map_err(|reason| Error::Data(reason.into()))
    }

    pub(crate) fn exact_coefficients(&self) -> (BigRational, BigRational) {
        let m = &self.moments;
        (
            BigRational::new(m.intercept_numerator.clone(), &m.xx << 1074_usize),
            BigRational::new(m.xy.clone(), m.xx.clone()),
        )
    }

    fn numerator(&self, x: f64) -> crate::Result<BigInt> {
        if !x.is_finite() {
            return Err(Error::Data(
                "ols: prediction coordinate must be finite".into(),
            ));
        }
        Ok(&self.moments.intercept_numerator + &self.moments.xy * units(x)?)
    }

    fn position(&self, numerator: BigInt, difference: bool) -> crate::Result<f64> {
        let denominator = self.moments.xx.magnitude() << 1074_usize;
        if let Some(map) = &self.response {
            return map.model_value(numerator, &denominator, difference);
        }
        signed_ratio(numerator, denominator).map_err(|_| {
            Error::Data("ols: fitted value or residual is not numerically representable".into())
        })
    }

    pub(crate) fn predict(&self, x: f64) -> Result<f64, Error> {
        self.position(self.numerator(x)?, false)
    }

    pub(crate) fn pointwise_mean_response_95(&self, x: f64) -> Result<MeanResponseInterval, Error> {
        if self.n < 3 {
            return Err(Error::Data(format!(
                "regression: a pointwise mean-response Student-t band requires at least 3 points, got {}",
                self.n
            ).into()));
        }
        let center = self.numerator(x)?;
        let estimate = self.position(center.clone(), false)?;
        if self.determinant == BigUint::ZERO {
            return Ok(MeanResponseInterval {
                estimate,
                lower: estimate,
                upper: estimate,
            });
        }
        let df = self.n - 2;
        let critical = super::student_t_critical_975(df)
            .map_err(|reason| Error::Data(format!("regression: {reason}").into()))?;
        // Leverage is (xx + (n*x - sum_x)²) / (n*xx). Combine it with
        // RSS/df before taking the root: even unrepresentable RSS can give
        // finite endpoints. Keep the same denominator as the prediction.
        let dx = (units(x)? * self.n - &self.moments.sum_x).into_parts().1;
        let xx = self.moments.xx.magnitude();
        let t = units(critical)?.into_parts().1;
        let square = &self.determinant * (xx + &dx * &dx) * &t * t;
        let divisor = (BigUint::from(self.n) * self.n * df) << 2148_usize;
        if let Some(map) = &self.response {
            let denominator = xx << 1074_usize;
            let variance = BigRational::new(
                square.into(),
                (divisor * &denominator * &denominator).into(),
            );
            let center = BigRational::new(center, denominator.into());
            let (lower, upper) = map.model_band(&center, &variance)?;
            return Ok(MeanResponseInterval {
                estimate,
                lower,
                upper,
            });
        }
        let width = rounded_width(square, &divisor);
        let endpoint = |value| {
            signed_ratio(value, xx << 1076_usize).map_err(|_| {
                Error::Data(
                    "regression: confidence-band geometry is not numerically representable".into(),
                )
            })
        };
        let center = center << 2_usize;
        Ok(MeanResponseInterval {
            estimate,
            lower: endpoint(&center - &width)?,
            upper: endpoint(center + width)?,
        })
    }
}

// In units of the smallest subnormal, all binary64 rounding boundaries
// are multiples of 1/2. After multiplying by the integer line denominator
// this remains true. Keep exact half steps and distinguish a strict interior
// point with one extra bit, so adding/subtracting the width preserves ties.
fn rounded_width(square: BigUint, divisor: &BigUint) -> BigInt {
    let four_square = square << 2_usize;
    let twice = (&four_square / divisor).sqrt();
    let between = &twice * &twice * divisor != four_square;
    BigInt::from((twice << 1_usize) + u8::from(between))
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
        let fit = OlsFit::new(x, y)?;
        let (intercept, slope) = fit.source_coefficients()?;
        crate::operation::checkpoint()?;
        Ok((intercept, slope, fit.r_squared))
    })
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
