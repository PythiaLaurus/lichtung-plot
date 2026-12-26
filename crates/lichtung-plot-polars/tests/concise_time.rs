use lichtung_plot_polars::{
    coordinates::TimeTicks,
    data::{AxisValues, DataRole, Duration, TimeZone},
    formatting::TimeFormat,
    output::Format,
    recipe::RecipeFigure,
    Line,
};
use polars_core::prelude::{Column, DataFrame, Int64Chunked, IntoColumn, NamedFrom, TimeUnit};

fn observations(ns: [i64; 2], zone: &str) -> DataFrame {
    let zone = polars_core::datatypes::TimeZone::opt_try_new(Some(zone)).unwrap();
    let ts = Int64Chunked::new("ts".into(), ns)
        .into_datetime(TimeUnit::Nanoseconds, zone)
        .into_column();
    DataFrame::new_infer_height(vec![ts, Column::new("y".into(), [1., 2.])]).unwrap()
}

#[test]
fn polars_datetime_distinguishes_the_folds_of_the_same_wall_clock() {
    let ns = [1_730_611_800_000_000_000, 1_730_615_400_000_000_000];
    let frame = observations(ns, "America/New_York");
    let line = Line::from_data(&frame, "ts", "y").unwrap();
    let AxisValues::Instant(bound) = line.data(DataRole::X).unwrap().axis().unwrap() else {
        panic!("expected instant axis");
    };
    assert_eq!(
        bound.default_display_zone(),
        TimeZone::iana("America/New_York").unwrap()
    );
    assert_eq!(bound.len(), ns.len());
    for (value, (raw, fold)) in bound.iter().zip(ns.into_iter().zip([0, 1])) {
        let ts = value.unwrap();
        assert_eq!(ts.unix_ns(), i128::from(raw));
        assert_eq!(ts.fold(), Some(fold));
    }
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
