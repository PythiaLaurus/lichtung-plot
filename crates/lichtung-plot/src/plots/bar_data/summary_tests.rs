#![allow(clippy::float_cmp)]

use super::*;
use crate::data::DataPayload;
use crate::plots::BarInput;
use crate::stats::{ErrorBar, SummaryField};
use crate::{CategoryValues, NumericValues, Plot};

fn estimate(plot: &Plot<crate::kind::Bar>) -> Result<f64, Error> {
    let result = plot.stat_result()?;
    let DataPayload::Numeric(values) = result.values(SummaryField::Estimate)? else {
        panic!("expected numeric estimate");
    };
    values
        .get(0)
        .flatten()
        .ok_or_else(|| Error::Data("missing estimate".into()))
}

#[test]
fn sum_bars_require_additive_units_like_stacked_bars() -> Result<(), Error> {
    let category = CategoryValues::new("category", ["a", "a"])?;
    let sum = |values| {
        BarInput::samples(values)
            .statistic(Summary::Sum)
            .error_bar(ErrorBar::hidden())
    };
    let differences = NumericValues::new("value", [10., 20.]).unit("Δ°C")?;
    let converted = Plot::bar(category.clone(), sum(differences)).y_target_unit("Δ°F")?;
    assert_eq!(estimate(&converted)?, 54.);

    // An axis-only declaration must protect absolute temperatures too.
    let values = NumericValues::new("value", [10., 20.]);
    let temperature =
        Plot::horizontal_bar(category.clone(), BarInput::samples(values)).x_unit("°C")?;
    temperature
        .clone()
        .statistic(Summary::Median)?
        .stat_result()?;
    assert!(temperature.statistic(Summary::Sum)?.stat_result().is_err());
    let levels = NumericValues::new("level", [0., 20.]).unit("dBm")?;
    let sum = Plot::bar(category, sum(levels)).y_target_unit("mW")?;
    assert!(sum.stat_result().is_err());
    Ok(())
}

#[test]
fn interval_policy_rejects_mean_only_errors_before_singleton_handling() -> Result<(), Error> {
    let cell = |values: &[f64], statistic, error: ErrorBar| {
        let category = CategoryValues::new("group", ["a"])?;
        let input = BarInput::samples(NumericValues::new("value", values.iter().copied()))
            .statistic(statistic)
            .error_bar(error)
            .into();
        summarize(
            values,
            None,
            || "a".to_owned(),
            "a",
            None,
            BarSummaryInput {
                capture: false,
                units: None,
                input: &input,
                facet_identity: &FacetIdentity(vec![]),
                category: &category,
                series: None,
            },
        )
    };
    let err = cell(&[2.], Summary::Median, ErrorBar::standard_error().into()).unwrap_err();
    assert!(err.to_string().contains("mean"));
    let t = ErrorBar::confidence_interval().student_t();
    assert!(cell(&[1., 2.], Summary::Sum, t.into())
        .unwrap_err()
        .to_string()
        .contains("mean"));
    assert_eq!(
        cell(&[2.], Summary::Median, ErrorBar::default())?,
        (2., None)
    );
    Ok(())
}

#[test]
fn observation_intervals_retain_the_sample_spread_for_non_mean_estimates() -> Result<(), Error> {
    let category = CategoryValues::new("group", ["a"; 3])?;
    let values = [1., 2., 3.];
    let input = BarInput::samples(NumericValues::new("value", values))
        .statistic(Summary::Sum)
        .error_bar(ErrorBar::standard_deviation().scale(1.)?)
        .into();
    let summary = BarSummaryInput {
        capture: false,
        units: None,
        input: &input,
        facet_identity: &FacetIdentity(vec![]),
        category: &category,
        series: None,
    };
    assert_eq!(
        summarize(&values, None, || "a".to_owned(), "a", None, summary)?,
        (6., Some((5., 7.)))
    );
    Ok(())
}

#[test]
fn bootstrap_recomputes_selected_statistic_in_both_sampling_paths() -> Result<(), Error> {
    let values = [0., 0., 0., 0., 100.];
    let mean = percentile_bootstrap(&values, None, 0.9, 200, 7, Summary::Mean)?;
    let sum = percentile_bootstrap(&values, None, 0.9, 200, 7, Summary::Sum)?;
    assert!((sum.0 - 5. * mean.0).abs() < 1e-9);
    assert!((sum.1 - 5. * mean.1).abs() < 1e-9);
    let median = percentile_bootstrap(&values, None, 0.9, 200, 7, Summary::Median)?;
    let quantile = percentile_bootstrap(&values, None, 0.9, 200, 7, Summary::Quantile(0.5))?;
    assert_eq!(median, quantile);
    assert_ne!(median, mean);

    let units: &[&[u8]] = &[b"a", b"b", b"c", b"d", b"e"];
    let unit_mean = percentile_bootstrap(&values, Some(units), 0.9, 200, 7, Summary::Mean)?;
    let unit_sum = percentile_bootstrap(&values, Some(units), 0.9, 200, 7, Summary::Sum)?;
    assert!((unit_sum.0 - 5. * unit_mean.0).abs() < 1e-9);
    assert!((unit_sum.1 - 5. * unit_mean.1).abs() < 1e-9);
    let unit_median = percentile_bootstrap(&values, Some(units), 0.9, 200, 7, Summary::Median)?;
    assert_ne!(unit_median, unit_mean);

    // Sampling the larger unit twice can produce more rows than the input.
    let unequal: &[&[u8]] = &[b"a", b"a", b"a", b"a", b"b"];
    assert_eq!(
        percentile_bootstrap(&[1.; 5], Some(unequal), 0.9, 200, 7, Summary::Sum)?,
        (2., 8.)
    );
    Ok(())
}

#[test]
fn recipe_round_trip_reads_and_encodes_summary_statistics() -> Result<(), Error> {
    use crate::recipe::{Bindings, Recipe, RecipeFigure};

    let category = CategoryValues::new("category", ["a", "a", "a", "a"])?;
    let values = NumericValues::new("value", [1., 2., 10., 20.]);
    let plot = Plot::bar(
        category.clone(),
        BarInput::samples(values.clone()).error_bar(ErrorBar::hidden()),
    )
    .statistic(Summary::Quantile(0.25))?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("bar.toml");
    plot.recipe(&path)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(text.contains("[plot.input.samples.statistic]"), "{text}");
    assert!(text.contains("quantile = 0.25"), "{text}");
    assert_eq!(estimate(&plot)?, 1.75);
    let replacement = NumericValues::new("value", [2., 4., 10., 20.]);
    let bindings = Bindings::new()
        .bind("category", &category)?
        .bind("value", &replacement)?;
    let RecipeFigure::Bar(rebuilt) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected ordinary bar");
    };
    assert_eq!(rebuilt.get_statistic(), Some(&Summary::Quantile(0.25)));
    assert_eq!(estimate(&rebuilt)?, 3.5);
    Ok(())
}
