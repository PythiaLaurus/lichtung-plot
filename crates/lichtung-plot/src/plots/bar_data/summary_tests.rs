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
            &[],
            None,
            || "a".to_owned(),
            "a",
            None,
            BarSummaryInput {
                callback_rows: None,
                capture: false,
                units: None,
                input: &input,
                facet_identity: &FacetIdentity(vec![]),
                dimensions: &[],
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
        callback_rows: None,
        capture: false,
        units: None,
        input: &input,
        facet_identity: &FacetIdentity(vec![]),
        dimensions: &[],
        category: &category,
        series: None,
    };
    assert_eq!(
        summarize(&values, &[], None, || "a".to_owned(), "a", None, summary)?,
        (6., Some((5., 7.)))
    );
    Ok(())
}

#[test]
fn recipe_round_trip_reads_and_encodes_summary_statistics() -> Result<(), Error> {
    use crate::recipe::{Bindings, Recipe, RecipeFigure};
    use crate::{data::IntegerValues, stats::WeightKind};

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

    // An exact frequency binding changes the quantile rule, and a new
    // column must be read again when the recipe is rebuilt.
    let n = (1_u64 << 53) + 1;
    let weights = IntegerValues::new("weights", [1_u64, 1, 1, 1].map(Into::into))?;
    let weighted = plot.weights(weights, WeightKind::Frequency)?;
    assert_eq!(estimate(&weighted)?, 1.);
    weighted.recipe(&path)?;
    let replacement_weights = IntegerValues::new("weights", [0, 0, n, 0].map(Into::into))?;
    let bindings = bindings.bind("weights", &replacement_weights)?;
    let RecipeFigure::Bar(rebuilt) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected weighted bar")
    };
    assert_eq!(estimate(&rebuilt)?, 10.);
    assert_eq!(
        rebuilt.get_weights().unwrap().get_frequency(),
        Some(&replacement_weights)
    );
    let r = rebuilt.stat_result()?;
    let DataPayload::Integer(total) = r.values(SummaryField::WeightSum)? else {
        panic!("expected exact frequency")
    };
    assert_eq!(total.get(0).flatten(), Some(&n.into()));
    assert!(rebuilt
        .error_bar(ErrorBar::confidence_interval())?
        .stat_result()
        .is_err());
    Ok(())
}

#[test]
fn custom_interval_reads_the_one_observed_center_and_preserves_zero_width() -> Result<(), Error> {
    let category = CategoryValues::new("arm", ["a", "b", "a"])?;
    let values = NumericValues::new("mass", [1., 5., 7.]).unit("g")?;
    let dimensions = [
        (GroupDimension::FacetRow, RawKey::from("north")),
        (GroupDimension::FacetColumn, RawKey::from("dry")),
    ];
    let input = BarInput::samples(values)
        .statistic(Summary::function(|g| {
            assert_eq!(g.estimate(), None);
            assert_eq!(g.get_unit().unwrap().expression(), "g");
            assert_eq!(g.category(), Some(&RawKey::from("a")));
            assert_eq!(
                g.dimension(GroupDimension::FacetRow),
                Some(&RawKey::from("north"))
            );
            assert_eq!(
                g.dimension(GroupDimension::FacetColumn),
                Some(&RawKey::from("dry"))
            );
            assert_eq!(g.dimension(GroupDimension::Hue), None);
            assert_eq!(g.slots(), &[11, 18]);
            assert_eq!(g.row_ids(), Some([90, 7].as_slice()));
            assert_eq!(g.values(), [1., 7.]);
            Ok(6.)
        }))
        .error_bar(ErrorBar::function(|g| {
            assert_eq!(g.estimate(), Some(6.));
            assert_eq!(
                g.dimension(GroupDimension::FacetRow),
                Some(&RawKey::from("north"))
            );
            assert_eq!(
                g.dimension(GroupDimension::FacetColumn),
                Some(&RawKey::from("dry"))
            );
            assert_eq!(g.dimension(GroupDimension::Hue), None);
            Ok(Some((4., 4.)))
        }))
        .into();
    let rows = SampleRows {
        weights: None,
        slots: vec![11, 16, 18],
        ids: Some(vec![90, 50, 7]),
        units: None,
    };
    let summary = BarSummaryInput {
        callback_rows: Some(&rows),
        capture: false,
        units: None,
        input: &input,
        facet_identity: &FacetIdentity(vec![]),
        dimensions: &dimensions,
        category: &category,
        series: None,
    };
    assert_eq!(
        summarize(
            &[1., 7.],
            &[0, 2],
            None,
            || "a".to_owned(),
            "a",
            None,
            summary
        )?,
        (6., Some((4., 4.)))
    );
    Ok(())
}
