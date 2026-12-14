use lichtung_plot::{
    coordinates::{CalendarUnit, TimeTicks},
    data::{AxisValues, DataRole, DateValues},
    formatting::{TimeFormat, TimeGranularity},
    kind::Line,
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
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
