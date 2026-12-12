use lichtung_plot_polars::{
    coordinates::{CalendarUnit, TimeTicks},
    data::{AxisValues, DataRole, Date, Duration, TimeZone, Timestamp},
    formatting::TimeFormat,
    output::Format,
    recipe::RecipeFigure,
    Line, Scatter, Text,
};
use polars_core::prelude::{
    Column, DataFrame, Int32Chunked, Int64Chunked, IntoColumn, NamedFrom, TimeUnit,
};

#[test]
fn polars_date_column_supplies_real_days_to_calendar_ticks() {
    let days = Int32Chunked::new("day".into(), [19_781, 19_782, 19_784])
        .into_date()
        .into_column();
    let values = Column::new("y".into(), [1., 3., 2.]);
    let line = Line::new(&days, &values).unwrap().x_tick_generation(
        TimeTicks::calendar(CalendarUnit::Day).format(TimeFormat::concise().locale("fr").unwrap()),
    );
    let AxisValues::Date(bound) = line.data(DataRole::X).unwrap().axis().unwrap() else {
        panic!("expected date axis");
    };
    assert_eq!(
        bound.iter().nth(1),
        Some(Some(Date::new(2024, 2, 29).unwrap()))
    );
    let svg = line.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("28 févr.") && text.contains(">29<") && text.contains("1 mars"));
    assert!(text.contains(">2024<"));
}

fn observations(ns: [i64; 2], zone: &str) -> DataFrame {
    let zone = polars_core::datatypes::TimeZone::opt_try_new(Some(zone)).unwrap();
    let ts = Int64Chunked::new("ts".into(), ns)
        .into_datetime(TimeUnit::Nanoseconds, zone)
        .into_column();
    DataFrame::new_infer_height(vec![ts, Column::new("y".into(), [1., 2.])]).unwrap()
}

#[test]
fn exact_ticks_keep_adjacent_nanoseconds_and_nullable_rows() {
    let start = 1_730_611_800_123_456_789_i64;
    let ts = Int64Chunked::new("ts".into(), [0, start, start + 1, start + 2])
        .into_datetime(
            TimeUnit::Nanoseconds,
            Some(polars_core::datatypes::TimeZone::UTC),
        )
        .into_column();
    let y = Column::new("y".into(), [Some(0.), Some(1.), None, Some(2.)]);
    let frame = DataFrame::new_infer_height(vec![ts, y])
        .unwrap()
        .slice(1, 3);
    let at = |ns: i64| Timestamp::from_unix_ns(ns.into()).unwrap();
    let plot = Scatter::from_data(&frame, "ts", "y")
        .unwrap()
        .x_ticks(vec![
            (at(start), Text::new("start")),
            (at(start + 1), Text::math("t_1").alt_text("one nanosecond")),
        ])
        .y_ticks(vec![(2., Text::math("v_2").alt_text("second value"))]);
    let values = plot.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!(
        values.iter().collect::<Vec<_>>(),
        [Some(1.), None, Some(2.)]
    );
    let svg = plot.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains(">start<") && text.contains(r#"aria-label="one nanosecond""#));
    assert!(text.contains(r#"aria-label="second value""#));
}

#[test]
fn polars_datetime_distinguishes_the_folds_of_the_same_wall_clock() {
    let ns = [1_730_611_800_000_000_000, 1_730_615_400_000_000_000];
    let frame = observations(ns, "America/New_York");
    let line = Line::from_data(&frame, "ts", "y")
        .unwrap()
        .x_tick_generation(
            TimeTicks::elapsed(Duration::from_secs(1800))
                .unwrap()
                .format(TimeFormat::concise()),
        );
    let AxisValues::Instant(bound) = line.data(DataRole::X).unwrap().axis().unwrap() else {
        panic!("expected instant axis");
    };
    assert_eq!(
        bound.default_display_zone(),
        TimeZone::iana("America/New_York").unwrap()
    );
    for (value, (raw, fold)) in bound.iter().zip(ns.into_iter().zip([0, 1])) {
        let ts = value.unwrap();
        assert_eq!(ts.unix_ns(), i128::from(raw));
        assert_eq!(ts.fold(), Some(fold));
    }
    let svg = line.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("01:30-04:00") && text.contains("01:30-05:00"));
    assert!(text.contains("America/New_York"));
}

#[test]
fn rebinding_a_frame_recomputes_nanoseconds_and_inherited_zone() {
    let start = 1_730_611_800_123_456_789;
    let original = observations([start, start + 1], "America/New_York");
    let line = Line::from_data(&original, "ts", "y")
        .unwrap()
        .x_tick_generation(
            TimeTicks::elapsed(Duration::from_nanos(1))
                .unwrap()
                .format(TimeFormat::concise()),
        );
    let svg = line.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains(".123456789") && text.contains(".123456790"));
    assert!(text.contains("01:30") && text.contains("America/New_York"));

    let recipe = line.get_recipe().unwrap();
    let new = observations([start + 10, start + 11], "Asia/Tokyo");
    let RecipeFigure::Line(rebuilt) = recipe.build_with([("data", &new)]).unwrap() else {
        panic!("expected line");
    };
    let svg = rebuilt.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains(".123456799") && text.contains(".123456800"));
    assert!(
        text.contains("14:30") && text.contains("Asia/Tokyo") && !text.contains("America/New_York")
    );
}
