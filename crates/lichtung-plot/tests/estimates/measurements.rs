use super::*;
use lichtung_plot::{
    data::DataPayload,
    stats::{FitField, FitResponse, ScientificResult, StatField, StatResult},
    units::Unit,
    Result,
};

fn column(result: &StatResult, field: impl Into<StatField>) -> &NumericValues {
    let DataPayload::Numeric(values) = result.values(field).unwrap() else {
        panic!("expected numeric field");
    };
    values
}

fn measured(values: &NumericValues, unit: &str) {
    assert!(values
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse(unit).unwrap()));
}

// For the three complete pairs (0, 10), (10, 28), (30, 70), the fitted
// line in °C is 64/7 + 141x/70, with RSS 18/7 and one residual degree of
// freedom. Test rounding in K without first rounding a prediction in °C.
fn kelvin_predictions(grid: &NumericValues, fields: &StatResult) {
    use num_rational::BigRational;
    use num_traits::ToPrimitive;
    use statrs::distribution::{ContinuousCDF, StudentsT};

    let q = |a: i64, b: i64| BigRational::new(a.into(), b.into());
    let binary = |v: f64| BigRational::from_float(v).unwrap();
    let critical = binary(StudentsT::new(0., 1., 1.).unwrap().inverse_cdf(0.975));
    for (i, x) in grid.iter().enumerate() {
        let x = binary(x.unwrap());
        let center = q(64, 7) + q(141, 70) * &x + q(27315, 100);
        let leverage = q(1, 3) + (&x - q(40, 3)).pow(2) * q(3, 1400);
        let square = critical.pow(2) * q(18, 7) * leverage;
        let at = |field| column(fields, field).get(i).flatten().unwrap();
        assert_eq!(
            at(FitField::Fitted).to_bits(),
            center.to_f64().unwrap().to_bits()
        );

        // The true endpoint must lie between the midpoints to its two
        // neighbours. Squaring these distances avoids rounding a square root.
        for (field, sign) in [(FitField::Lower, -1), (FitField::Upper, 1)] {
            let v = at(field);
            let distance =
                |adjacent| ((binary(v) + binary(adjacent)) * q(1, 2) - &center) * q(sign, 1);
            let (near, far) = if sign > 0 {
                (distance(v.next_down()), distance(v.next_up()))
            } else {
                (distance(v.next_up()), distance(v.next_down()))
            };
            assert!(near > q(0, 1) && near.pow(2) < square && square < far.pow(2));
        }
    }
}

#[test]
fn fit_maps_one_original_model_and_preserves_the_observation_domain() -> Result<()> {
    let x = NumericValues::new("x", [0., 10., 20., 30.]).unit("°C")?;
    let y = NumericValues::nullable("y", [Some(10.), Some(28.), None, Some(70.)]);
    let original = Plot::regression(x.clone(), y.clone()).y_unit("°C")?;
    let base = original.stat_result()?;
    let plot = original.x_target_unit("°F")?.y_target_unit("K")?;
    let converted = plot.stat_result()?;
    let rendered = plot.render_with_results()?;
    let ScientificResult::Fit(actual) = rendered.results()[0].value() else {
        panic!("missing prepared fit");
    };
    let raw = &base.groups()[0];
    for model in [&converted, actual] {
        let group = &model.groups()[0];
        let observations = group.observations();
        let lichtung_plot::data::AxisValues::Numeric(predictor) = observations.original_x() else {
            panic!("numeric predictor");
        };
        assert_eq!(predictor, &x);
        let FitResponse::Numeric(response) = observations.original_y() else {
            panic!("numeric response");
        };
        assert_eq!(response, &y.clone().unit("°C")?);
        assert_eq!(observations.fitted().get(2), Some(None));
        measured(observations.fitted(), "K");
        measured(observations.residual(), "ΔK");
        assert_eq!(
            observations.residual(),
            &raw.observations().residual().converted("ΔK")?
        );
        let params = group.parameters().get_coefficients().unwrap();
        let before = raw.parameters().get_coefficients().unwrap().values();
        let slope = before.get(1).flatten().unwrap() / 1.8;
        let intercept = before.get(0).flatten().unwrap() + 273.15 - slope * 32.;
        assert!((params.values().get(0).flatten().unwrap() - intercept).abs() < 1e-12);
        assert!((params.values().get(1).flatten().unwrap() - slope).abs() < 1e-12);
        assert!(params
            .slope_unit()
            .unwrap()
            .same_representation(&Unit::parse("ΔK/Δ°F")?));
        assert!(params
            .intercept_unit()
            .unwrap()
            .same_representation(&Unit::parse("K")?));
        assert!(group
            .diagnostics()
            .residual_sum_squares_unit()
            .unwrap()
            .same_representation(&Unit::parse("ΔK^2")?));
        assert_eq!(
            group.diagnostics().r_squared().unwrap().to_bits(),
            raw.diagnostics().r_squared().unwrap().to_bits()
        );
        for (field, unit) in [
            (FitField::X, "°F"),
            (FitField::Fitted, "K"),
            (FitField::Lower, "K"),
            (FitField::Upper, "K"),
        ] {
            let values = column(model.stat_fields(), field);
            measured(values, unit);
            assert_eq!(values.len(), column(base.stat_fields(), field).len());
        }
        let grid = column(base.stat_fields(), FitField::X);
        assert_eq!(
            column(model.stat_fields(), FitField::X),
            &grid.converted("°F")?
        );
        kelvin_predictions(grid, model.stat_fields());
    }
    Ok(())
}

#[test]
fn residuals_and_squared_residuals_have_no_temperature_offset() -> Result<()> {
    let regression = Plot::regression(
        NumericValues::new("time", [1., 2., 3.]),
        NumericValues::new("reading", [10., 18., 35.]),
    )
    .x_unit("s")?
    .y_unit("°C")?;
    let source = regression.stat_result()?;
    let target = regression.y_target_unit("°F")?.stat_result()?;
    let raw = &source.groups()[0];
    let group = &target.groups()[0];
    assert_eq!(
        group.observations().residual(),
        &raw.observations().residual().converted("Δ°F")?
    );
    let rss = raw.diagnostics().residual_sum_squares().unwrap();
    assert!((group.diagnostics().residual_sum_squares().unwrap() - rss * 3.24).abs() < 1e-12);
    assert!(group
        .parameters()
        .get_coefficients()
        .unwrap()
        .slope_unit()
        .unwrap()
        .same_representation(&Unit::parse("Δ°F/s")?));
    Ok(())
}

#[test]
fn hidden_band_converts_only_the_two_predictions_and_checks_grid_precision() -> Result<()> {
    use lichtung_plot::stats::RegressionBand;
    let plot = Plot::regression(
        NumericValues::new("temperature", [0., 10.]),
        NumericValues::new("length", [2., 4.]),
    )
    .band(RegressionBand::Hidden)
    .x_unit("°C")?
    .x_target_unit("°F")?;
    let result = plot.stat_result()?;
    let fields = result.stat_fields();
    assert_eq!(column(fields, FitField::X).get(0), Some(Some(32.)));
    assert_eq!(column(fields, FitField::X).get(1), Some(Some(50.)));
    assert!(column(fields, FitField::Fitted).get_unit().is_none());
    assert!(fields.values(FitField::Lower).is_err());
    let coefficients = result.groups()[0].parameters().get_coefficients().unwrap();
    assert!(coefficients.slope_unit().is_none());
    assert!((coefficients.values().get(1).flatten().unwrap() - 1. / 9.).abs() < 1e-14);

    let collapsed = Plot::regression(
        NumericValues::new("temperature", [0., 1e-18]),
        NumericValues::new("length", [2., 4.]),
    )
    .band(RegressionBand::Hidden)
    .x_unit("°C")?
    .x_target_unit("°F")?;
    assert!(collapsed
        .stat_result()
        .unwrap_err()
        .to_string()
        .contains("collaps"));
    Ok(())
}

#[test]
fn sample_bars_convert_the_finished_interval_without_changing_the_estimator() -> Result<()> {
    use lichtung_plot::{
        plots::BarInput,
        stats::{Bootstrap, ErrorBar, SummaryField as F},
    };
    let values = NumericValues::new("temperature", [10., 20., 27.]).unit("°C")?;
    let groups = CategoryValues::new("group", ["a", "a", "b"])?;
    let errors: [ErrorBar; 5] = [
        ErrorBar::standard_deviation().scale(2.)?.into(),
        ErrorBar::standard_error().into(),
        ErrorBar::percentile_interval().level(0.8)?.into(),
        ErrorBar::confidence_interval()
            .level(0.9)?
            .student_t()
            .into(),
        ErrorBar::confidence_interval()
            .bootstrap(Bootstrap::new().seed(147).resamples(100)?)
            .into(),
    ];
    for error in errors {
        let original = Plot::bar(
            groups.clone(),
            BarInput::samples(values.clone()).error_bar(error),
        );
        let source = original.stat_result()?;
        let converted = original.y_target_unit("°F")?.stat_result()?;
        assert_eq!(column(&converted, F::Estimate).get(0), Some(Some(59.)));
        for field in [F::Estimate, F::Lower, F::Upper] {
            assert_eq!(
                column(&converted, field),
                &column(&source, field).converted("°F")?
            );
        }
        assert_eq!(column(&converted, F::Lower).get(1), Some(None));
        assert!(matches!(converted.values(F::N)?, DataPayload::Integer(_)));
    }
    Ok(())
}

#[test]
fn supplied_bars_keep_their_own_endpoints_and_no_sample_count() -> Result<()> {
    use lichtung_plot::{data::DataRole, plots::BarInput, stats::SummaryField as F};
    let plot = Plot::horizontal_bar(
        CategoryValues::new("condition", ["a", "b"])?,
        BarInput::estimates_with_error_bars(
            NumericValues::new("estimate", [20., 21.]),
            Bounds::new(
                NumericValues::new("lo", [18., 19.]),
                NumericValues::new("hi", [73.4, 75.2]).unit("°F")?,
            ),
        ),
    )
    .x_unit("°C")?
    .x_target_unit("°F")?;
    let run = plot.render_with_results()?;
    let ScientificResult::Stat(result) = run.results()[0].value() else {
        panic!("missing bar summary");
    };
    for (field, value) in [(F::Estimate, 68.), (F::Lower, 64.4), (F::Upper, 73.4)] {
        measured(column(result, field), "°F");
        assert_eq!(column(result, field).get(0), Some(Some(value)));
    }
    assert!(result.values(F::N).is_err());
    assert_eq!(
        plot.data(DataRole::Estimate)?.numeric()?.get(0),
        Some(Some(20.))
    );
    Ok(())
}

#[test]
fn stacks_require_additive_contributions() -> Result<()> {
    use lichtung_plot::stats::SummaryField as F;
    let groups = CategoryValues::new("group", ["a", "a", "a"])?;
    let series = CategoryValues::new("series", ["p", "p", "q"])?;
    let values = NumericValues::new("amount", [10., 20., -5.]);
    for unit in ["K", "°C", "dBm", "dB_SPL_20uPa"] {
        let stack =
            Plot::stacked_bar(groups.clone(), values.clone(), series.clone()).y_unit(unit)?;
        assert!(stack.stat_result().is_err());
        assert!(stack.render().is_err());
    }
    // Independent powers add in linear coordinates. Two readings of
    // 0 dBm amount to 2 mW.
    let powers = NumericValues::new("power", [0., 0., 10.])
        .unit("dBm")?
        .converted("mW")?;
    let linear = Plot::stacked_bar(groups.clone(), powers, series.clone()).stat_result()?;
    let amounts = column(&linear, F::Estimate);
    measured(amounts, "mW");
    assert_eq!(amounts.get(0), Some(Some(2.)));
    assert_eq!(
        amounts.converted("dBm")?.get(0),
        Some(Some(3.010_299_956_639_812))
    );
    let stack = Plot::stacked_horizontal_bar(groups, values, series)
        .x_unit("Δ°C")?
        .x_target_unit("Δ°F")?
        .stat_result()?;
    let amounts = column(&stack, F::Estimate);
    measured(amounts, "Δ°F");
    assert_eq!(amounts.get(0), Some(Some(54.)));
    assert_eq!(amounts.get(1), Some(Some(-9.)));
    Ok(())
}

#[test]
fn waterfall_converts_positions_and_differences_in_their_own_spaces() -> Result<()> {
    use lichtung_plot::{data::DataRole, stats::WaterfallField as W};
    let labels = CategoryValues::new("stage", ["a", "b", "c"])?;
    let values = NumericValues::new("delta", [2., -3., 0.]);
    let plot = Plot::waterfall(labels.clone(), values.clone(), 20.)
        .x_unit("°C")?
        .x_target_unit("°F")?;
    let raw = plot.data(DataRole::Delta)?.numeric()?;
    measured(&raw, "Δ°C");
    assert_eq!(raw.get(0), Some(Some(2.)));
    let result = plot.stat_result()?;
    for (field, expected, unit) in [
        (W::Delta, [3.6, -5.4, 0.], "Δ°F"),
        (W::Start, [68., 71.6, 66.2], "°F"),
        (W::End, [71.6, 66.2, 66.2], "°F"),
    ] {
        let actual = column(&result, field);
        measured(actual, unit);
        assert_eq!(actual.iter().collect::<Vec<_>>(), expected.map(Some));
    }
    let typed = Plot::waterfall(labels.clone(), values.clone().unit("Δ°C")?, 68.)
        .x_unit("°F")?
        .stat_result()?;
    assert_eq!(column(&typed, W::Delta).get(0), Some(Some(3.6)));
    assert_eq!(column(&typed, W::End).get(0), Some(Some(71.6)));
    assert!(Plot::waterfall(labels, values.unit("°C")?, 20.)
        .stat_result()
        .is_err());
    Ok(())
}

#[test]
fn supplied_estimates_keep_absolute_endpoint_sources() -> Result<()> {
    use lichtung_plot::{data::DataRole, stats::SummaryField as F};
    let terms = CategoryValues::new("term", ["a", "b"])?;
    let estimates = NumericValues::new("estimate", [20., 21.]);
    let bounds = Bounds::new(
        NumericValues::new("lo", [18., 19.]),
        NumericValues::new("hi", [73.4, 75.2]).unit("°F")?,
    );
    let point = Plot::point_interval(terms.clone(), estimates.clone(), bounds.clone());
    assert!(point.stat_result().is_err());
    let point = point.x_unit("°C")?.x_target_unit("°F")?.interval_selection(
        lichtung_plot::elements::IntervalSelection::center(20., 20.)?,
    );
    let frame = point.render_for_picking()?;
    let selected = frame
        .elements()
        .iter()
        .filter(|e| e.role() == lichtung_plot::elements::ElementRole::ErrorBar);
    assert_eq!(selected.count(), 1);
    measured(&point.data(DataRole::Lower)?.numeric()?, "°C");
    measured(&point.data(DataRole::Upper)?.numeric()?, "°F");
    let results = [
        point.stat_result()?,
        Plot::coefficient(
            terms.clone(),
            CoefficientInput::estimates_with_intervals(estimates.clone(), bounds.clone()),
        )
        .x_unit("°C")?
        .x_target_unit("°F")?
        .stat_result()?,
        Plot::forest(terms.clone(), estimates.clone(), bounds.clone(), 10.)
            .x_unit("°C")?
            .x_target_unit("°F")?
            .stat_result()?,
        Plot::interaction(
            terms.clone(),
            estimates.clone(),
            CategoryValues::new("group", ["g", "g"])?,
            bounds,
        )
        .y_unit("°C")?
        .y_target_unit("°F")?
        .stat_result()?,
    ];
    for result in &results {
        for (field, expected) in [(F::Estimate, 68.), (F::Lower, 64.4), (F::Upper, 73.4)] {
            measured(column(result, field), "°F");
            assert_eq!(column(result, field).get(0), Some(Some(expected)));
        }
        assert!(result.values(F::N).is_err());
    }
    let invalid = Plot::point_interval(
        terms,
        estimates,
        Bounds::new(
            NumericValues::new("lo", [18., 19.]).unit("Δ°C")?,
            NumericValues::new("hi", [23., 24.]),
        ),
    )
    .x_unit("°C")?;
    assert!(invalid.stat_result().is_err());
    Ok(())
}

#[test]
fn qq_converts_observed_values_and_the_reference_without_moving_theoretical_quantiles() -> Result<()>
{
    use lichtung_plot::plots::QqLine;
    let raw = Plot::qq(NumericValues::new("temperature", [10., 20., 0.]))
        .reference_line(QqLine::Identity)
        .y_unit("°C")?;
    let original = raw.stat_result()?;
    let result = raw.clone().y_target_unit("°F")?.stat_result()?;
    assert_eq!(result.observed(), &original.observed().converted("°F")?);
    assert_eq!(result.theoretical(), original.theoretical());
    assert_eq!(result.plotting_positions(), original.plotting_positions());
    assert_eq!(result.reference_line(), Some((1.8, 32.)));
    assert!(raw.x_unit("m")?.stat_result().is_err());
    Ok(())
}

#[test]
fn supplied_interval_extent_trains_the_axis_and_rejects_loss_of_width() -> Result<()> {
    use lichtung_plot::{stats::SummaryField as F, units::UnitTarget};
    let categories = CategoryValues::new("category", ["a"])?;
    let supplied = Plot::point_interval(
        categories.clone(),
        NumericValues::new("estimate", [0.001]),
        Bounds::new(
            NumericValues::new("lower", [0.]),
            NumericValues::new("upper", [2.]).unit("km")?,
        ),
    )
    .x_unit("m")?
    .x_target_unit(UnitTarget::automatic())?
    .stat_result()?;
    measured(column(&supplied, F::Estimate), "km");
    assert_eq!(column(&supplied, F::Upper).get(0), Some(Some(2.)));
    let collapsed = Plot::point_interval(
        categories,
        NumericValues::new("estimate", [0.]),
        Bounds::new(
            NumericValues::new("lower", [0.]),
            NumericValues::new("upper", [1e-18]),
        ),
    )
    .x_unit("°C")?
    .x_target_unit("°F")?;
    assert!(collapsed
        .stat_result()
        .unwrap_err()
        .to_string()
        .contains("collaps"));
    Ok(())
}

#[test]
fn fitted_models_keep_the_selected_physical_relations_for_signed_derivatives() -> Result<()> {
    use lichtung_plot::{stats::RegressionBand, units::Equivalency};
    let plot = Plot::regression(
        NumericValues::new("drive", [1., 2., 3., 4.]).unit("Hz")?,
        NumericValues::new("response", [2., 3., 6., 7.]).unit("Hz")?,
    )
    .band(RegressionBand::Hidden);
    let raw = plot.stat_result()?;
    let display = plot
        .clone()
        .x_target_unit_with("rad/s", Equivalency::frequency_angular_frequency())?
        .y_target_unit_with("J", Equivalency::spectral())?;
    let result = display.stat_result()?;
    let h = 6.626_070_15e-34;
    let check = |a: f64, b: f64| assert!((a - b).abs() <= b.abs() * 5e-15, "{a} vs {b}");
    let original = &raw.groups()[0];
    let group = &result.groups()[0];
    let before = original.parameters().get_coefficients().unwrap().values();
    let params = group.parameters().get_coefficients().unwrap();
    check(
        params.values().get(1).flatten().unwrap(),
        before.get(1).flatten().unwrap() * h / std::f64::consts::TAU,
    );
    check(
        params.values().get(0).flatten().unwrap(),
        before.get(0).flatten().unwrap() * h,
    );
    let residual = group.observations().residual();
    measured(residual, "J");
    assert!(residual.iter().flatten().any(|v| v < 0.));
    for (a, b) in residual
        .iter()
        .zip(original.observations().residual().iter())
    {
        check(a.unwrap(), b.unwrap() * h);
    }
    check(
        group.diagnostics().residual_sum_squares().unwrap(),
        original.diagnostics().residual_sum_squares().unwrap() * h * h,
    );
    let frozen = display.render_with_results()?;
    let ScientificResult::Fit(fit) = frozen.results()[0].value() else {
        panic!("expected original fit")
    };
    assert_eq!(fit.groups()[0].observations().residual(), residual);
    assert!(plot
        .y_target_unit_with("s", Equivalency::period_frequency())?
        .stat_result()
        .is_err());
    Ok(())
}

#[test]
fn automatic_units_train_on_complete_fit_rows_and_cumulative_waterfall_positions() -> Result<()> {
    use lichtung_plot::{stats::WaterfallField as W, units::UnitTarget};
    let fit = Plot::regression(
        NumericValues::new("x", [0.001, 0.002, 0.003, 5000.]).unit("m")?,
        NumericValues::new("y", [1., 3., 4., f64::NAN]),
    )
    .x_target_unit(UnitTarget::automatic())?
    .stat_result()?;
    measured(column(fit.stat_fields(), FitField::X), "mm");
    let changes = Plot::waterfall(
        CategoryValues::new("stage", ["first", "second"])?,
        NumericValues::new("change", [500., -250.]).unit("mm")?,
        2000.,
    )
    .x_unit("m")?
    .x_target_unit(UnitTarget::automatic())?
    .stat_result()?;
    measured(column(&changes, W::End), "km");
    assert_eq!(column(&changes, W::End).get(1), Some(Some(2.00025)));
    Ok(())
}

#[test]
fn nonlinear_displays_keep_authored_bar_reductions_and_ordered_probability_pairs() -> Result<()> {
    use lichtung_plot::{
        plots::{BarInput, QqLine},
        stats::SummaryField as F,
        units::Equivalency,
    };
    // A mean of levels is a geometric mean of independent linear values.
    let chart = Plot::bar(
        CategoryValues::new("group", ["a", "a"])?,
        BarInput::samples(NumericValues::new("reading", [0., 20.]).unit("dBm")?),
    )
    .y_target_unit("mW")?;
    let result = chart.stat_result()?;
    assert_eq!(column(&result, F::Estimate).get(0), Some(Some(10.)));
    chart.render()?;
    let quantiles = Plot::qq(NumericValues::new("period", [1., 4., 2., 4.]).unit("s")?)
        .y_target_unit_with("Hz", Equivalency::period_frequency())?;
    assert!(quantiles.stat_result().is_err());
    let points = quantiles.reference_line(QqLine::Hidden);
    let result = points.stat_result()?;
    assert_eq!(
        result.observed().iter().collect::<Vec<_>>(),
        [0.25, 0.25, 0.5, 1.].map(Some)
    );
    assert_eq!(
        [0, 1, 2, 3].map(|i| result.observed().source_slot(i)),
        [1, 3, 2, 0].map(Some)
    );
    points.render()?;
    Ok(())
}

#[test]
fn mixed_fit_keeps_recorded_slots_and_trains_only_on_paired_measurements() -> Result<()> {
    use lichtung_plot::{
        data::{AxisValues, DataSourceInfo},
        units::UnitTarget,
    };
    let x = NumericValues::new("distance", [1., 0.2, 3., 500_000.])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mm")?), Some(Unit::parse("cm")?)])?
        .select(&[2, 1, 0, 3, 2])?;
    let plot = Plot::regression(
        x.clone(),
        NumericValues::new("response", [7., 5., 3., f64::NAN, 7.]),
    )
    .x_target_unit(UnitTarget::automatic())?;
    let result = plot.stat_result()?;
    let run = plot.render_with_results()?;
    let ScientificResult::Fit(frozen) = run.results()[0].value() else {
        panic!("missing fit")
    };
    for fit in [&result, frozen] {
        measured(column(fit.stat_fields(), FitField::X), "mm");
        let g = &fit.groups()[0];
        let AxisValues::Numeric(raw) = g.observations().original_x() else {
            panic!("numeric")
        };
        assert_eq!(raw, &x);
        assert_eq!(raw.source_slot(4), Some(2));
        assert_eq!(raw.converted("mm")?.get(3), Some(Some(5_000_000.)));
        let values = g.parameters().get_coefficients().unwrap().values();
        assert!((values.get(1).flatten().unwrap() - 2.).abs() < 1e-12);
        assert!((values.get(0).flatten().unwrap() - 1.).abs() < 1e-12);
    }
    Ok(())
}

#[test]
fn supplied_bar_intervals_keep_independent_positions_units_and_members() -> Result<()> {
    use lichtung_plot::{data::DataRole, plots::BarInput, stats::SummaryField as F};
    let plot = Plot::horizontal_bar(
        CategoryValues::new("category", ["a", "b"])?,
        BarInput::estimates_with_intervals(
            NumericValues::new("mean", [20., -20.]),
            NumericValues::new("lo", [1., -3.]),
            NumericValues::new("hi", [37.4, 30.2]).unit("°F")?,
        ),
    )
    .x_unit("°C")?
    .x_target_unit("°F")?;
    let standalone = plot.stat_result()?;
    let run = plot.render_with_results()?;
    let ScientificResult::Stat(rendered) = run.results()[0].value() else {
        panic!("missing bar summary");
    };
    for result in [&standalone, rendered] {
        for (field, expected) in [
            (F::Estimate, [68., -4.]),
            (F::Lower, [33.8, 26.6]),
            (F::Upper, [37.4, 30.2]),
        ] {
            let values = column(result, field);
            assert_eq!(values.iter().collect::<Vec<_>>(), expected.map(Some));
            measured(values, "°F");
            let info = result
                .fields()
                .iter()
                .find(|i| i.field() == field.into())
                .unwrap();
            assert_eq!(info.get_unit(), values.get_unit());
            let members = result.get_members(field)?;
            assert_eq!(members.len(), 2);
            for row in members.iter().flatten() {
                assert!(!row.entries().is_empty());
                assert!(row
                    .entries()
                    .iter()
                    .all(|entry| entry.members().unwrap().len() == 1));
            }
        }
        assert!(result.values(F::N).is_err());
    }
    for (role, unit, expected) in [
        (DataRole::Estimate, "°C", 20.),
        (DataRole::Lower, "°C", 1.),
        (DataRole::Upper, "°F", 37.4),
    ] {
        let original = plot.data(role)?.numeric()?;
        measured(&original, unit);
        assert_eq!(original.get(0), Some(Some(expected)));
    }
    Ok(())
}

#[test]
fn constant_response_keeps_coefficients_predictions_and_diagnostics_after_conversion() -> Result<()>
{
    let plot = Plot::regression(
        NumericValues::new("time", [0., 1., 2., 3.]),
        NumericValues::nullable("temperature", [Some(5.), None, Some(5.), Some(5.)]),
    )
    .y_unit("°C")?
    .y_target_unit("°F")?;
    let independent = plot.stat_result()?;
    let run = plot.render_with_results()?;
    let ScientificResult::Fit(rendered) = run.results()[0].value() else {
        panic!("missing prepared fit");
    };
    for fit in [&independent, rendered] {
        let group = &fit.groups()[0];
        let diagnostics = group.diagnostics();
        assert_eq!(diagnostics.r_squared(), None);
        assert_eq!(diagnostics.residual_sum_squares(), Some(0.));
        assert_eq!(diagnostics.rank(), Some(2));
        assert!(diagnostics.get_leverage().is_some());
        let parameters = group.parameters().get_coefficients().unwrap();
        assert_eq!(
            parameters.values().iter().collect::<Vec<_>>(),
            [Some(41.), Some(0.)]
        );
        assert_eq!(
            group.observations().fitted().iter().collect::<Vec<_>>(),
            [Some(41.), None, Some(41.), Some(41.)]
        );
        assert_eq!(
            group.observations().residual().iter().collect::<Vec<_>>(),
            [Some(0.), None, Some(0.), Some(0.)]
        );
        for field in [FitField::Fitted, FitField::Lower, FitField::Upper] {
            let values = column(fit.stat_fields(), field);
            measured(values, "°F");
            assert!(!values.is_empty());
            assert!(values.iter().all(|value| value == Some(41.)));
        }
    }
    Ok(())
}
