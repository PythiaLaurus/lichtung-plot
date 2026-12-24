use super::*;
use lichtung_plot::{
    data::DataPayload,
    plots::{BarInput, QqLine},
    stats::{FitField, RegressionBand, StatField, StatResult, SummaryField, WaterfallField},
    units::{Equivalency, Unit, UnitTarget},
    Result,
};

fn column(result: &StatResult, field: impl Into<StatField>) -> &NumericValues {
    let DataPayload::Numeric(values) = result.values(field).unwrap() else {
        panic!("expected numeric field");
    };
    values
}

#[test]
fn a_temperature_residual_is_a_difference_even_when_the_fit_has_an_offset() -> Result<()> {
    let result = Plot::regression(
        NumericValues::new("time", [1., 2., 3.]),
        NumericValues::new("reading", [10., 18., 35.]).unit("°C")?,
    )
    .band(RegressionBand::Hidden)
    .y_target_unit("°F")?
    .stat_result()?;
    // The middle observation is 3 °C below the fitted line.
    let residual = result.groups()[0].observations().residual();
    assert_eq!(residual.get(1), Some(Some(-5.4)));
    assert!(residual
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse("Δ°F")?));
    Ok(())
}

#[test]
fn a_missing_response_excludes_the_distant_predictor_from_unit_selection() -> Result<()> {
    let result = Plot::regression(
        NumericValues::new("distance", [0.001, 0.002, 5000.]).unit("m")?,
        NumericValues::nullable("response", [Some(1.), Some(3.), None]),
    )
    .band(RegressionBand::Hidden)
    .x_target_unit(UnitTarget::automatic())?
    .stat_result()?;
    let grid = column(result.stat_fields(), FitField::X);
    assert!(grid
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse("mm")?));
    Ok(())
}

#[test]
fn supplied_bar_endpoints_use_their_own_temperature_units() -> Result<()> {
    let result = Plot::horizontal_bar(
        CategoryValues::new("category", ["a"])?,
        BarInput::estimates_with_intervals(
            NumericValues::new("mean", [20.]),
            NumericValues::new("lo", [18.]),
            NumericValues::new("hi", [73.4]).unit("°F")?,
        ),
    )
    .x_unit("°C")?
    .x_target_unit("°F")?
    .stat_result()?;
    // Only the lower endpoint inherits °C. Neither endpoint is a difference.
    assert_eq!(
        column(&result, SummaryField::Lower).get(0),
        Some(Some(64.4))
    );
    assert_eq!(
        column(&result, SummaryField::Upper).get(0),
        Some(Some(73.4))
    );
    Ok(())
}

#[test]
fn a_mean_of_levels_is_calculated_before_conversion_to_power() -> Result<()> {
    let result = Plot::bar(
        CategoryValues::new("group", ["a", "a"])?,
        BarInput::samples(NumericValues::new("level", [0., 20.]).unit("dBm")?),
    )
    .y_target_unit("mW")?
    .stat_result()?;
    // 10 dBm gives 10 mW. Converting the two readings first would give 50.5 mW.
    assert_eq!(
        column(&result, SummaryField::Estimate).get(0),
        Some(Some(10.))
    );
    Ok(())
}

#[test]
fn a_stack_cannot_add_logarithmic_power_levels() -> Result<()> {
    let stack = Plot::stacked_bar(
        CategoryValues::new("group", ["a", "a"])?,
        NumericValues::new("power", [0., 0.]).unit("dBm")?,
        CategoryValues::new("source", ["p", "q"])?,
    );
    assert!(stack.stat_result().is_err());
    Ok(())
}

#[test]
fn waterfall_applies_the_temperature_origin_only_to_positions() -> Result<()> {
    let result = Plot::waterfall(
        CategoryValues::new("stage", ["cooling"])?,
        NumericValues::new("change", [-3.]),
        20.,
    )
    .x_unit("°C")?
    .x_target_unit("°F")?
    .stat_result()?;
    assert_eq!(
        column(&result, WaterfallField::Delta).get(0),
        Some(Some(-5.4))
    );
    assert_eq!(
        column(&result, WaterfallField::End).get(0),
        Some(Some(62.6))
    );
    Ok(())
}

#[test]
fn interval_conversion_cannot_silently_erase_a_positive_width() -> Result<()> {
    let plot = Plot::point_interval(
        CategoryValues::new("category", ["a"])?,
        NumericValues::new("estimate", [0.]),
        Bounds::new(
            NumericValues::new("lower", [0.]),
            NumericValues::new("upper", [1e-18]),
        ),
    )
    .x_unit("°C")?
    .x_target_unit("°F")?;
    let error = plot.stat_result().unwrap_err().to_string();
    assert!(error.contains("collaps"), "{error}");
    Ok(())
}

#[test]
fn reciprocal_qq_observations_keep_tied_rows_in_original_order() -> Result<()> {
    let result = Plot::qq(NumericValues::new("period", [1., 4., 4.]).unit("s")?)
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .reference_line(QqLine::Hidden)
        .stat_result()?;
    assert_eq!(
        [0, 1, 2].map(|i| result.observed().source_slot(i)),
        [Some(1), Some(2), Some(0)]
    );
    Ok(())
}
