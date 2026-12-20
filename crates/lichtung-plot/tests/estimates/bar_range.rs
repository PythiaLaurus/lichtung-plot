use lichtung_plot::{
    data::{Bounds, DataPayload},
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
fn supplied_error_bar_bounds_still_require_containment() -> Result<()> {
    let plot = Plot::bar(
        CategoryValues::new("category", ["a"])?,
        BarInput::estimates_with_error_bars(
            NumericValues::new("estimate", [20.]),
            Bounds::new(
                NumericValues::new("lower", [1.]),
                NumericValues::new("upper", [3.]),
            ),
        ),
    );
    assert!(plot
        .stat_result()
        .unwrap_err()
        .to_string()
        .contains("lower <= value <= upper"));
    Ok(())
}
