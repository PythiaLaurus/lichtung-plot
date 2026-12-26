use lichtung_plot::{
    data::DataPayload,
    formatting::NumericPurpose,
    plots::BarInput,
    stats::{ErrorBar, SummaryField},
    CategoryValues, NumericFormat, NumericValues, Plot, Result,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[test]
fn automatic_range_includes_bar_end_and_both_percentiles() -> Result<()> {
    // Positive and negative means outside the interval, then both arms outside the bar.
    for (values, low, high, horizontal) in [
        ([0., 1., 2., 3., 94.], 0., 20., false),
        ([-94., -3., -2., -1., 0.], -20., 0., true),
        ([-4., -3., 0., 3., 4.], -3., 3., false),
    ] {
        let category = CategoryValues::new("category", ["a"; 5])?;
        let input = BarInput::samples(NumericValues::new("value", values))
            .error_bar(ErrorBar::percentile_interval().level(0.5)?);
        let seen = Arc::new(AtomicBool::new(false));
        let observed = seen.clone();
        let format = NumericFormat::default().set_function(move |context| {
            if context.purpose() == NumericPurpose::ActualSet {
                let (min, max) = context.domain().unwrap().data_limits().unwrap();
                assert!(
                    min <= low && high <= max,
                    "{low}..{high} outside {min}..{max}"
                );
                observed.store(true, Ordering::Relaxed);
            }
            context.format_builtin()
        });
        if horizontal {
            Plot::horizontal_bar(category, input)
                .x_tick_format(format)
                .render()?;
        } else {
            Plot::bar(category, input).y_tick_format(format).render()?;
        }
        assert!(seen.load(Ordering::Relaxed));
    }
    Ok(())
}

#[test]
fn supplied_bar_interval_round_trips_a_sample_summary_without_reduction() -> Result<()> {
    use lichtung_plot::{
        data::NdArray,
        plots::Baseline,
        recipe::{Bindings, Recipe, RecipeFigure},
    };
    let result = Plot::bar(
        CategoryValues::new("category", ["a"; 5])?,
        BarInput::samples(NumericValues::new("value", [0., 1., 2., 3., 94.]))
            .error_bar(ErrorBar::percentile_interval().level(0.5)?),
    )
    .stat_result()?;
    let [estimate, lower, upper] = [
        SummaryField::Estimate,
        SummaryField::Lower,
        SummaryField::Upper,
    ]
    .map(|field| {
        let DataPayload::Numeric(column) = result.values(field).unwrap() else {
            panic!("expected numeric summary");
        };
        column.clone()
    });
    let category = CategoryValues::new("category", ["a"])?;
    let plot = Plot::bar(
        category.clone(),
        BarInput::estimates_with_intervals(estimate.clone(), lower.clone(), upper.clone()),
    )
    .y_unit("m")?
    .y_target_unit("cm")?
    .size(960, 640);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("supplied.toml");
    plot.recipe(&path)?;
    let bindings = Bindings::new()
        .bind("category", &category)?
        .bind("value", &estimate)?
        .bind("lower", &lower)?
        .bind("upper", &upper)?;
    let RecipeFigure::Bar(rebuilt) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected ordinary bar");
    };
    let supplied = rebuilt.stat_result()?;
    for (field, expected) in [
        (SummaryField::Estimate, 2000.),
        (SummaryField::Lower, 100.),
        (SummaryField::Upper, 300.),
    ] {
        let DataPayload::Numeric(values) = supplied.values(field)? else {
            panic!("expected numeric summary");
        };
        assert_eq!(values.get(0), Some(Some(expected)));
    }
    assert!(supplied.values(SummaryField::N).is_err());

    // Rebind asymmetric distances to a different height. The recipe must
    // recompute the end and both arms, including their source-unit scaling.
    let series = CategoryValues::new("series", ["z", "a"])?;
    let minus = NdArray::new([1, 2], vec![1., 3.])?;
    let plus = NdArray::new([1, 2], vec![2., 4.])?;
    let matrix = Plot::bar_heights_matrix(
        category.clone(),
        series.clone(),
        NdArray::new([1, 2], vec![2., 5.])?,
    )
    .baseline(Baseline::constant(10.))
    .y_unit("m")?
    .y_target_unit("cm")?;
    assert!(matrix
        .clone()
        .matrix_offsets(NdArray::new([2, 1], vec![1., 3.])?, plus.clone())
        .is_err());
    matrix
        .matrix_offsets(minus.clone(), plus.clone())?
        .recipe(&path)?;
    let bindings = Bindings::new()
        .bind("category", &category)?
        .bind("series_keys", &series)?
        .bind("heights", NdArray::new([1, 2], vec![-3., 6.])?)?
        .bind("error_minus", minus)?
        .bind("error_plus", plus)?;
    let RecipeFigure::Bar(rebuilt) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected matrix bar");
    };
    let result = rebuilt.stat_result()?;
    for (field, expected) in [
        (SummaryField::Estimate, [700., 1600.]),
        (SummaryField::Lower, [600., 1300.]),
        (SummaryField::Upper, [900., 2000.]),
    ] {
        let DataPayload::Numeric(values) = result.values(field)? else {
            panic!("expected numeric matrix result");
        };
        assert_eq!(values.iter().collect::<Vec<_>>(), expected.map(Some));
    }
    Ok(())
}

#[test]
fn independent_intervals_require_finite_ordered_aligned_endpoints() -> Result<()> {
    let make = |lower: NumericValues, upper: NumericValues| {
        Plot::bar(
            CategoryValues::new("category", ["a"]).unwrap(),
            BarInput::estimates_with_intervals(NumericValues::new("estimate", [20.]), lower, upper),
        )
    };
    for lower in [
        NumericValues::new("lower", [4.]),
        NumericValues::new("lower", [f64::NAN]),
        NumericValues::new("lower", [1., 2.]),
        NumericValues::nullable("lower", [None]),
    ] {
        let invalid = make(lower, NumericValues::new("upper", [3.]));
        assert!(invalid.stat_result().is_err());
        assert!(invalid.render().is_err());
    }
    make(
        NumericValues::new("lower", [1.]),
        NumericValues::new("upper", [1.]),
    )
    .stat_result()?;
    let wrong = make(
        NumericValues::new("lower", [1.]).unit("s")?,
        NumericValues::new("upper", [3.]),
    )
    .y_unit("m")?;
    assert!(wrong.stat_result().is_err());
    Ok(())
}

#[test]
fn a_break_cuts_the_bar_and_arm_without_moving_the_cap() -> Result<()> {
    use lichtung_plot::{coordinates::AxisInterval, data::RawKey, elements::ElementRole};

    let frame = Plot::bar(
        CategoryValues::new("group", ["a"])?,
        BarInput::estimates_with_intervals(
            NumericValues::new("estimate", [5.]),
            NumericValues::new("low", [2.]),
            NumericValues::new("high", [8.]),
        ),
    )
    .y_limits(0., 10.)
    .y_breaks([AxisInterval::open(4., 6.)?])?
    .render_for_picking()?;

    let at = |y| frame.project((RawKey::from("a"), y)).unwrap().unwrap();
    let has = |point, role| {
        frame
            .hit_test(point)
            .unwrap()
            .iter()
            .any(|hit| hit.element().is_some_and(|element| element.role() == role))
    };
    let (x, low) = at(4.);
    let gap = (x, low.midpoint(at(6.).1));
    assert!(has(at(1.), ElementRole::Bar));
    assert!(has(at(7.), ElementRole::ErrorBar));
    assert!(!has(gap, ElementRole::Bar) && !has(gap, ElementRole::ErrorBar));
    assert!(has(at(8.), ElementRole::ErrorCap) && !has(at(6.), ElementRole::ErrorCap));
    Ok(())
}
