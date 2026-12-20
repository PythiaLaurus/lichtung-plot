//! Oracles use exact rational values of the original binary64 observations.
//! Compare rounded results directly, including when two displayed positions
//! coincide but their unrounded difference is nonzero.
#![allow(clippy::float_cmp, reason = "rounded binary64 reference results")]

use super::{ols, ols_with_operation, OlsFit};

fn captured(x: &[f64], y: &[f64]) -> crate::Result<OlsFit> {
    let mut fit = OlsFit::new(x, y)?;
    fit.capture_observations(x, y)?;
    Ok(fit)
}

#[test]
fn adjacent_responses_keep_their_centered_variation_and_residuals() {
    let x = [1., 2., 3., 4.];
    let high = 1_f64.next_up();
    let y = [1., high, high, high];
    let fit = captured(&x, &y).unwrap();
    // In ulps above 1 the responses are [0, 1, 1, 1], with mean 3/4,
    // Sxx = 5, Sxy = 3/2, Syy = 3/4 and RSS = 3/10.
    let ulp = f64::EPSILON;
    assert_eq!(fit.source_coefficients().unwrap(), (1., 0.3 * ulp));
    assert_eq!(fit.r_squared, Some(0.6));
    assert_eq!(fit.residual_sum_squares(), Some(0.3 * ulp * ulp));
    let rows = fit.observations().unwrap();
    for (i, residual) in [-0.3, 0.4, 0.1, -0.2].into_iter().enumerate() {
        assert_eq!(rows[i].fitted, y[i]);
        assert_eq!(fit.predict(x[i]).unwrap(), y[i]);
        assert_eq!(rows[i].residual, residual * ulp);
    }
    // Interchanging predictor and response preserves R².
    assert_eq!(ols(&y, &x).unwrap(), (1. - 2. / ulp, 2. / ulp, Some(0.6)));
}

#[test]
fn exact_line_preserves_adjacent_inputs_in_both_directions() {
    let high = 1_f64.next_up();
    let x = [0., 0., 1., 1.];
    let y = [1., 1., high, high];
    let inverse = f64::EPSILON.recip();
    assert_eq!(ols(&x, &y).unwrap(), (1., f64::EPSILON, Some(1.)));
    assert_eq!(ols(&y, &x).unwrap(), (-inverse, inverse, Some(1.)));
    assert_eq!(ols(&y, &y).unwrap(), (0., 1., Some(1.)));
    let fit = captured(&y, &x).unwrap();
    for row in fit.observations().unwrap() {
        assert_eq!(row.leverage, 0.5);
        assert_eq!(row.residual, 0.);
    }
}

#[test]
fn prediction_uses_the_line_before_coefficient_rounding() {
    let x = [1e16, 1e16 + 2., 1e16 + 4., 1e16 + 6.];
    let fit = captured(&x, &[1., 2., 3., 5.]).unwrap();
    // At x = 10^16 the fitted value is 4/5. Rounding the intercept
    // and slope separately before evaluating the line loses this offset.
    assert_eq!(fit.predict(x[0]).unwrap(), 0.8);
    assert_eq!(fit.residual_sum_squares(), Some(0.3));
    for (i, (value, residual)) in [(0.8, 0.2), (2.1, -0.1), (3.4, -0.4), (4.7, 0.3)]
        .into_iter()
        .enumerate()
    {
        let row = fit.observations().unwrap()[i];
        assert_eq!((row.fitted, row.residual), (value, residual));
        assert_eq!(
            fit.pointwise_mean_response_95(x[i]).unwrap().estimate,
            value
        );
    }
}

#[test]
fn extreme_scales_only_reject_unrepresentable_final_coefficients() {
    let y = [1e308, 1e308, -1e308, -1e308];
    let x = [0., 0., 1e308, 1e308];
    let fit = captured(&x, &y).unwrap();
    assert_eq!(fit.source_coefficients().unwrap(), (1e308, -2.));
    assert_eq!(fit.r_squared, Some(1.));
    assert_eq!(fit.residual_sum_squares(), Some(0.));
    assert_eq!(fit.predict(5e307).unwrap(), 0.);
    assert_eq!(fit.predict(1e308).unwrap(), -1e308);
    assert!(fit.predict(-1e308).is_err());
    let band = fit.pointwise_mean_response_95(1e308).unwrap();
    assert_eq!((band.lower, band.upper), (-1e308, -1e308));
    assert!(ols(&[0., 0., 1., 1.], &y).is_err());
    let extremes = [-f64::MAX, f64::MAX];
    assert_eq!(ols(&extremes, &extremes).unwrap(), (0., 1., Some(1.)));

    let tiny = f64::from_bits(1);
    assert_eq!(ols(&[0., tiny], &[0., tiny]).unwrap(), (0., 1., Some(1.)));
    assert_eq!(ols(&[0., 1.], &[0., tiny]).unwrap(), (0., tiny, Some(1.)));
    assert!(ols(&[0., 2.], &[0., tiny]).is_err());
    assert!(ols(&[0., tiny], &[0., 1.]).is_err());
}

#[test]
fn band_width_survives_unrepresentable_squared_residuals() {
    let x = [-1., 0., 1., 2.];
    for scale in [1e-200, 1e200] {
        let y = [scale, -scale, -scale, scale];
        let fit = OlsFit::new(&x, &y).unwrap();
        assert_eq!(fit.source_coefficients().unwrap(), (0., 0.));
        assert_eq!(fit.r_squared, Some(0.));
        assert_eq!(fit.residual_sum_squares(), None);
        let band = fit.pointwise_mean_response_95(0.5).unwrap();
        let width = crate::stats::student_t_critical_975(2).unwrap() / 2_f64.sqrt();
        assert!((band.upper / scale - width).abs() < 1e-14);
        assert_eq!(band.lower, -band.upper);
    }
}

#[test]
fn long_accumulation_remains_interruptible() {
    use crate::{errors::OperationPhase, operation::OperationOptions, Error};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let checks = AtomicUsize::new(0);
    let options = OperationOptions::default().with_interrupt_check(move |phase| {
        if phase == OperationPhase::Prepare && checks.fetch_add(1, Ordering::Relaxed) == 3 {
            return Err(Error::Cancelled);
        }
        Ok(())
    });
    let inputs = vec![1.; 8192];
    assert!(matches!(
        ols_with_operation(&inputs, &inputs, &options),
        Err(Error::Cancelled)
    ));
}

#[test]
fn repeated_metre_positions_have_a_flat_band_only_for_an_exact_line() -> crate::Result<()> {
    let x = [0.003, 0.002, 0.001, 0.003];
    let y = [7., 5., 3., 7.];
    let fit = captured(&x, &y)?;
    assert_eq!(fit.source_coefficients()?, (1., 2000.));
    assert_eq!(fit.r_squared, Some(1.));
    assert_eq!(fit.residual_sum_squares(), Some(0.));
    for (row, value) in fit.observations().unwrap().iter().zip(y) {
        assert_eq!((row.fitted, row.residual), (value, 0.));
    }

    // Check every actual prediction used for the default band, including
    // interpolated positions where the prediction itself requires rounding.
    let plot = crate::Plot::regression(
        crate::NumericValues::new("position", x).unit("m")?,
        crate::NumericValues::new("response", y),
    );
    let rendered = plot.render_with_results()?;
    let crate::stats::ScientificResult::Fit(result) = rendered.results()[0].value() else {
        panic!("expected the rendered fit");
    };
    let predictions = result.groups()[0].predictions();
    let bounds = predictions.bounds().unwrap();
    assert!(predictions.fitted().iter().eq(bounds.lower().iter()));
    assert!(predictions.fitted().iter().eq(bounds.upper().iter()));

    // R² still rounds to one after a one-ULP perturbation. The residual
    // on the last row is 6/11 of that change and RSS is 6/11 of its square.
    let mut perturbed = y;
    perturbed[3] = 7_f64.next_up();
    let step = perturbed[3] - y[3];
    let near = captured(&x, &perturbed)?;
    assert_eq!(near.r_squared, Some(1.));
    assert_eq!(near.observations().unwrap()[3].residual, 6. / 11. * step);
    assert_eq!(near.residual_sum_squares(), Some(6. / 11. * step * step));
    let band = near.pointwise_mean_response_95(x[3])?;
    assert!(band.lower < band.estimate && band.estimate < band.upper);
    Ok(())
}
