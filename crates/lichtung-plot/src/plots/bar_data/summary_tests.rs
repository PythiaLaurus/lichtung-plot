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

fn bounds(plot: &Plot<crate::kind::Bar>) -> Result<Option<(f64, f64)>, Error> {
    let result = plot.stat_result()?;
    let DataPayload::Numeric(lower) = result.values(SummaryField::Lower)? else {
        panic!("expected numeric lower");
    };
    let DataPayload::Numeric(upper) = result.values(SummaryField::Upper)? else {
        panic!("expected numeric upper");
    };
    Ok(lower.get(0).flatten().zip(upper.get(0).flatten()))
}

#[test]
fn bar_statistics_cover_built_ins_readback_copy_and_supplied_rejection() -> Result<(), Error> {
    let category = CategoryValues::new("category", ["a", "a", "a", "a"])?;
    let values = NumericValues::new("value", [1., 2., 10., 20.]);
    let input = BarInput::samples(values.clone()).error_bar(ErrorBar::hidden());
    let base = Plot::bar(category.clone(), input);
    assert_eq!(base.get_statistic(), Some(&Summary::Mean));
    assert_eq!(estimate(&base)?, 8.25);

    for (statistic, expected) in [
        (Summary::Mean, 8.25),
        (Summary::Median, 6.),
        (Summary::Quantile(0.25), 1.75),
        (Summary::Quantile(0.75), 12.5),
        (Summary::Sum, 33.),
    ] {
        let plot = base.clone().statistic(statistic)?;
        assert_eq!(plot.get_statistic(), Some(&statistic));
        assert_eq!(estimate(&plot)?, expected);
        assert_eq!(base.get_statistic(), Some(&Summary::Mean));
    }

    let horizontal = Plot::horizontal_bar(
        category.clone(),
        BarInput::samples(values.clone())
            .statistic(Summary::Median)
            .error_bar(ErrorBar::hidden()),
    );
    assert_eq!(horizontal.get_statistic(), Some(&Summary::Median));

    let supplied = Plot::bar(
        category.clone(),
        BarInput::estimates(NumericValues::new("estimate", [4.])),
    );
    assert_eq!(supplied.get_statistic(), None);
    assert!(supplied.clone().statistic(Summary::Median).is_err());
    let intervals = Plot::bar(
        category.clone(),
        BarInput::estimates_with_intervals(
            NumericValues::new("estimate", [4.]),
            NumericValues::new("lower", [1.]),
            NumericValues::new("upper", [7.]),
        ),
    );
    assert_eq!(intervals.get_statistic(), None);
    assert!(intervals.clone().statistic(Summary::Median).is_err());

    for invalid in [
        Summary::Quantile(f64::NAN),
        Summary::Quantile(-0.1),
        Summary::Quantile(1.1),
    ] {
        assert!(base.clone().statistic(invalid).is_err());
        let raw = Plot::bar(
            category.clone(),
            BarInput::samples(values.clone())
                .statistic(invalid)
                .error_bar(ErrorBar::hidden()),
        );
        assert!(raw.stat_result().is_err());
    }
    Ok(())
}

#[test]
fn sum_bars_require_additive_units_like_stacked_bars() -> Result<(), Error> {
    let category = CategoryValues::new("category", ["a", "a"])?;
    let values = NumericValues::new("value", [10., 20.]).unit("Δ°C")?;
    let sum = Plot::bar(
        category.clone(),
        BarInput::samples(values)
            .statistic(Summary::Sum)
            .error_bar(ErrorBar::hidden()),
    )
    .y_unit("Δ°C")?
    .y_target_unit("Δ°F")?;
    assert_eq!(estimate(&sum)?, 54.);

    for unit in ["K", "°C", "dBm"] {
        for typed in [true, false] {
            let raw = NumericValues::new("value", [10., 20.]);
            let values = if typed { raw.clone().unit(unit)? } else { raw };
            for summary in [Summary::Mean, Summary::Median, Summary::Sum] {
                let plot = Plot::bar(
                    category.clone(),
                    BarInput::samples(values.clone())
                        .statistic(summary)
                        .error_bar(ErrorBar::hidden()),
                )
                .y_unit(unit)?;
                if summary == Summary::Sum {
                    assert!(plot.stat_result().is_err(), "{unit} sum must reject");
                } else {
                    plot.stat_result()?;
                }
            }
        }
    }

    let levels = NumericValues::new("level", [0., 20.]).unit("dBm")?;
    let sum = Plot::bar(
        category,
        BarInput::samples(levels)
            .statistic(Summary::Sum)
            .error_bar(ErrorBar::hidden()),
    )
    .y_target_unit("mW")?;
    assert!(sum.stat_result().is_err());
    Ok(())
}

#[test]
fn standard_error_and_student_t_reject_non_mean_stats_including_singletons() -> Result<(), Error> {
    let category = CategoryValues::new("category", ["a", "a", "a"])?;
    let values = NumericValues::new("value", [1., 2., 3.]);
    let singleton = CategoryValues::new("category", ["a"])?;
    let one = NumericValues::new("value", [2.]);
    let errors: [ErrorBar; 2] = [
        ErrorBar::standard_error().into(),
        ErrorBar::confidence_interval().student_t().into(),
    ];
    for error in errors {
        for summary in [Summary::Median, Summary::Quantile(0.25), Summary::Sum] {
            for (category, values) in [(&category, &values), (&singleton, &one)] {
                let plot = Plot::bar(
                    category.clone(),
                    BarInput::samples(values.clone())
                        .statistic(summary)
                        .error_bar(error.clone()),
                );
                let message = plot.stat_result().unwrap_err().to_string();
                assert!(message.contains("mean"), "{message}");
            }
        }
    }

    let median = Plot::bar(
        category.clone(),
        BarInput::samples(values.clone())
            .statistic(Summary::Median)
            .error_bar(ErrorBar::standard_deviation().scale(1.)?),
    );
    assert_eq!(estimate(&median)?, 2.);
    assert_eq!(bounds(&median)?, Some((1., 3.)));

    let category_five = CategoryValues::new("category", ["a"; 5])?;
    let sum = Plot::bar(
        category_five,
        BarInput::samples(NumericValues::new("value", [1., 2., 3., 4., 100.]))
            .statistic(Summary::Sum)
            .error_bar(ErrorBar::percentile_interval().level(0.5)?),
    );
    assert_eq!(estimate(&sum)?, 110.);
    assert_eq!(bounds(&sum)?, Some((2., 4.)));

    let singleton_median = Plot::bar(
        singleton,
        BarInput::samples(one)
            .statistic(Summary::Median)
            .error_bar(ErrorBar::standard_error()),
    );
    assert!(singleton_median.stat_result().is_err());
    let bootstrap = Plot::bar(
        CategoryValues::new("category", ["a"])?,
        BarInput::samples(NumericValues::new("value", [2.])).statistic(Summary::Median),
    );
    assert_eq!(estimate(&bootstrap)?, 2.);
    assert_eq!(bounds(&bootstrap)?, None);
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

    let category = CategoryValues::new("category", ["a"; 5])?;
    let values = NumericValues::new("value", values);
    let bootstrap = crate::stats::Bootstrap::new().resamples(200)?.seed(7);
    let mean_plot = Plot::bar(
        category.clone(),
        BarInput::samples(values.clone())
            .error_bar(ErrorBar::confidence_interval().bootstrap(bootstrap.clone())),
    );
    let median_plot = Plot::bar(
        category,
        BarInput::samples(values)
            .statistic(Summary::Median)
            .error_bar(ErrorBar::confidence_interval().bootstrap(bootstrap)),
    );
    assert_ne!(bounds(&mean_plot)?, bounds(&median_plot)?);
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
    let bindings = Bindings::new()
        .bind("category", &category)?
        .bind("value", &values)?;
    let RecipeFigure::Bar(rebuilt) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected ordinary bar");
    };
    assert_eq!(rebuilt.get_statistic(), Some(&Summary::Quantile(0.25)));
    assert_eq!(estimate(&rebuilt)?, 1.75);
    Ok(())
}
