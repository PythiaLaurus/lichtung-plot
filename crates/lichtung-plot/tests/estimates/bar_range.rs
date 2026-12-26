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
    for (values, expected) in [
        ([0., 1., 2., 3., 94.], [20., 1., 3.]),
        ([-94., -3., -2., -1., 0.], [-20., -3., -1.]),
        ([-4., -3., 0., 3., 4.], [0., -3., 3.]),
    ] {
        let category = CategoryValues::new("category", ["a"; 5])?;
        let input = BarInput::samples(NumericValues::new("value", values))
            .error_bar(ErrorBar::percentile_interval().level(0.5)?);
        let seen = Arc::new(AtomicBool::new(false));
        let observed = seen.clone();
        let format = NumericFormat::default().set_function(move |context| {
            if context.purpose() == NumericPurpose::ActualSet {
                let (min, max) = context.domain().unwrap().data_limits().unwrap();
                for value in [0., expected[0], expected[1], expected[2]] {
                    assert!(min <= value && value <= max, "{value} outside {min}..{max}");
                }
                observed.store(true, Ordering::Relaxed);
            }
            context.format_builtin()
        });
        let vertical = Plot::bar(category.clone(), input.clone()).y_tick_format(format.clone());
        let result = vertical.stat_result()?;
        for (field, value) in [
            SummaryField::Estimate,
            SummaryField::Lower,
            SummaryField::Upper,
        ]
        .into_iter()
        .zip(expected)
        {
            let DataPayload::Numeric(column) = result.values(field)? else {
                panic!("expected numeric summary");
            };
            assert_eq!(column.get(0), Some(Some(value)));
        }
        vertical.render()?;
        assert!(seen.swap(false, Ordering::Relaxed));
        Plot::horizontal_bar(category, input)
            .x_tick_format(format)
            .render()?;
        assert!(seen.load(Ordering::Relaxed));
    }
    Ok(())
}

#[test]
fn supplied_bar_interval_round_trips_a_sample_summary_without_reduction() -> Result<()> {
    use lichtung_plot::recipe::{Bindings, Recipe, RecipeFigure};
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
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("estimates_with_intervals"));
    let bindings = Bindings::new()
        .bind("category", &category)?
        .bind("value", &estimate)?
        .bind("lower", &lower)?
        .bind("upper", &upper)?;
    let RecipeFigure::Bar(rebuilt) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected ordinary bar");
    };
    rebuilt.render()?;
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
