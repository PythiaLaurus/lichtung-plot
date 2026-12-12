use lichtung_plot::{
    coordinates::{CalendarUnit, TimeTickPositions, TimeTicks},
    data::{AxisValues, DataRole, Date, DateValues, Duration, TimeValues, TimeZone},
    formatting::{TimeFormat, TimeGranularity},
    kind::Line,
    output::Format,
    recipe::{Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    NumericValues, Plot,
};

fn svg(plot: &Plot<Line>) -> String {
    let bytes = plot.encode(Format::svg().preserve_text(true)).unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn dates(year: i32) -> DateValues {
    DateValues::ymd("day", [(year, 2, 28), (year, 3, 2)]).unwrap()
}

fn values() -> NumericValues {
    NumericValues::new("rain", [1., 4.])
}

fn calendar_line() -> Plot<Line> {
    let format = TimeFormat::concise()
        .locale("fr")
        .unwrap()
        .formats([(TimeGranularity::Day, "j%d")])
        .unwrap()
        .zero_formats([(TimeGranularity::Day, "%d %b")])
        .unwrap()
        .context_formats([(TimeGranularity::Day, "An %Y")])
        .unwrap();
    Plot::line(dates(2024), values())
        .x_tick_generation(TimeTicks::calendar(CalendarUnit::Day).format(format))
}

#[test]
fn full_calendar_recipe_recomputes_the_tick_set_for_each_binding() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("calendar.toml");
    let source = calendar_line();
    let original = svg(&source);
    assert!(original.contains("An 2024") && original.contains("j29"));
    source.recipe(&path).unwrap();
    let document = std::fs::read_to_string(&path).unwrap();
    assert!(!document.contains("2024") && !document.contains("j29"));
    let recipe = Recipe::read(&path).unwrap();
    let build = |year| {
        let inputs = Bindings::new()
            .bind("x", dates(year))
            .unwrap()
            .bind("y", values())
            .unwrap();
        let RecipeFigure::Line(line) = recipe.build_with(&inputs).unwrap() else {
            panic!("expected line");
        };
        let AxisValues::Date(bound) = line.data(DataRole::X).unwrap().axis().unwrap() else {
            panic!("expected date axis");
        };
        assert_eq!(bound, dates(year));
        svg(&line)
    };
    let non_leap = build(2025);
    assert!(
        non_leap.contains("An 2025") && non_leap.contains("01 mars") && non_leap.contains("j02")
    );
    assert!(!non_leap.contains("An 2024") && !non_leap.contains("j29"));
    let leap = build(2028);
    assert!(leap.contains("An 2028") && leap.contains("28 févr.") && leap.contains("j29"));
    assert!(!leap.contains("An 2025"));
}

#[test]
fn direct_and_projected_calendar_styles_reformat_the_receiving_line() {
    let directory = tempfile::tempdir().unwrap();
    let source = calendar_line();
    let full_path = directory.path().join("full.toml");
    source.recipe(&full_path).unwrap();
    let full = Recipe::read(full_path).unwrap();
    // The receiver's locator deliberately skips March 1, unlike the source.
    let target = Plot::line(dates(2025), values()).x_tick_generation(
        TimeTicks::function(|_| {
            Ok(TimeTickPositions::Dates(vec![
                Date::new(2025, 2, 28)?,
                Date::new(2025, 3, 2)?,
            ]))
        })
        .format(TimeFormat::pattern("old-%m").unwrap()),
    );
    for style in [
        source
            .get_recipe_with_scope(PlotRecipeScope::Style)
            .unwrap(),
        full.style().unwrap(),
    ] {
        let path = directory.path().join("style.toml");
        style.write(&path).unwrap();
        let style = Recipe::read(&path).unwrap();
        assert!(style.bindings().is_empty());
        style.check().unwrap();
        let applied = target.clone().apply_style(&style).unwrap();
        let text = svg(&applied);
        assert!(text.contains("An 2025") && text.contains("28 févr.") && text.contains("02 mars"));
        assert!(!text.contains("01 mars") && !text.contains("old-"));
    }
}

#[test]
fn elapsed_recipe_preserves_display_zone_and_inline_context_on_new_instants() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("nanos.toml");
    let instants = |ns| TimeValues::unix_ns("ts", [Some(ns), Some(ns + 1)]).unwrap();
    let ticks = TimeTicks::elapsed(Duration::from_nanos(1))
        .unwrap()
        .zone(TimeZone::iana("Asia/Tokyo").unwrap())
        .unwrap()
        .format(TimeFormat::concise().show_context(false));
    let source = Plot::line(instants(0), values()).x_tick_generation(ticks);
    source.recipe(&path).unwrap();
    let recipe = Recipe::read(path).unwrap();
    let new = instants(1_730_611_800_123_456_789);
    let inputs = Bindings::new()
        .bind("x", &new)
        .unwrap()
        .bind("y", values())
        .unwrap();
    let RecipeFigure::Line(line) = recipe.build_with(&inputs).unwrap() else {
        panic!("expected line");
    };
    let AxisValues::Instant(bound) = line.data(DataRole::X).unwrap().axis().unwrap() else {
        panic!("expected instants");
    };
    assert_eq!(bound, new);
    let text = svg(&line);
    assert!(text.contains("2024-11-03") && text.contains("14:30:00.123456789 Asia/Tokyo"));
    assert!(text.contains(".123456790") && !text.contains("1970-01-01"));
}
