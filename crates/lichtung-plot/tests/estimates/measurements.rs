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
            assert_eq!(values, &column(base.stat_fields(), field).converted(unit)?);
        }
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
    for unit in ["K", "°C"] {
        let stack =
            Plot::stacked_bar(groups.clone(), values.clone(), series.clone()).y_unit(unit)?;
        assert!(stack.stat_result().is_err());
        assert!(stack.render().is_err());
    }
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
    let point = point.x_unit("°C")?.x_target_unit("°F")?;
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
