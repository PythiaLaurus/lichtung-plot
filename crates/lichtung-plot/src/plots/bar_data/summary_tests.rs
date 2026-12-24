use crate::{plots::BarInput, stats::Summary, CategoryValues, NumericValues, Plot, Result};

#[test]
fn sum_bars_require_additive_units_like_stacked_bars() -> Result<()> {
    let plot = Plot::bar(
        CategoryValues::new("sample", ["A", "A"])?,
        BarInput::samples(NumericValues::new("temperature", [10., 20.])),
    )
    .y_unit("°C")?;
    plot.clone().statistic(Summary::Median)?.stat_result()?;
    assert!(plot.statistic(Summary::Sum)?.stat_result().is_err());
    Ok(())
}
