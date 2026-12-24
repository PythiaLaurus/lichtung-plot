use lichtung_plot::{
    coordinates::AxisRef,
    coordinates::{CalendarUnit, TimeTicks},
    data::DateValues,
    formatting::{TimeFormat, TimeGranularity},
    recipe::{Bindings, RecipeFigure},
    NumericValues, Plot, Result, TextTarget,
};

#[test]
fn rebinding_a_leap_year_cannot_reuse_the_non_leap_tick_count() -> Result<()> {
    let dates = |year| DateValues::ymd("day", [(year, 2, 28), (year, 3, 1)]);
    let values = NumericValues::new("rain", [1., 4.]);
    let format = TimeFormat::concise().formats([(TimeGranularity::Day, "day %d")])?;
    let recipe = Plot::line(dates(2023)?, values.clone())
        .x_tick_generation(TimeTicks::calendar(CalendarUnit::Day).format(format))
        .get_recipe()?;
    let inputs = Bindings::new().bind("x", dates(2024)?)?.bind("y", values)?;
    let RecipeFigure::Line(line) = recipe.build_with(&inputs)? else {
        panic!("expected line")
    };
    let out = line.render()?;
    out.text_metrics(TextTarget::tick_label(AxisRef::X, 2))?;
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::X, 3))
        .is_err());
    Ok(())
}
