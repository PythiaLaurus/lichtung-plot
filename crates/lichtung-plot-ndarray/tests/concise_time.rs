use lichtung_plot_ndarray::{
    coordinates::{CalendarUnit, TimeTicks},
    data::{AxisValues, DataRole, DateValues, Duration, TimeValues, TimeZone},
    formatting::TimeFormat,
    layout::{PanelPath, RectRef},
    output::Format,
    Line,
};
use ndarray::array;

#[test]
fn bound_dates_localize_leap_day_and_measure_the_year_context() {
    let dates = DateValues::ymd("day", [(2024, 2, 28), (2024, 2, 29), (2024, 3, 2)]).unwrap();
    let values = array![2., 4., 3.];
    let line = Line::new(dates.clone(), values.view())
        .unwrap()
        .size(720, 400);
    let render = |show| {
        let format = TimeFormat::concise()
            .locale("fr")
            .unwrap()
            .show_context(show);
        let plot = line
            .clone()
            .x_tick_generation(TimeTicks::calendar(CalendarUnit::Day).format(format));
        let AxisValues::Date(bound) = plot.data(DataRole::X).unwrap().axis().unwrap() else {
            panic!("expected date axis");
        };
        assert_eq!(bound, dates);
        let output = plot.render().unwrap();
        let height = output
            .layout_report()
            .unwrap()
            .rect(&RectRef::plot_area(PanelPath::root()))
            .unwrap()
            .height();
        let svg = output.encode(Format::svg().preserve_text(true)).unwrap();
        (String::from_utf8(svg.to_vec()).unwrap(), height)
    };
    let (with, height) = render(true);
    assert!(with.contains("28 févr.") && with.contains(">29<") && with.contains("1 mars"));
    assert!(with.contains(">2024<"));
    let (without, expanded) = render(false);
    assert!(without.contains("28 févr. 2024") && !without.contains(">2024<"));
    assert!(expanded > height);
}

#[test]
fn display_zone_shifts_the_date_without_rounding_or_rebinding_instants() {
    // 2024-02-28 16:00 UTC is local midnight on leap day in Shanghai.
    let start = 1_709_136_000_123_456_789;
    let times = TimeValues::unix_ns("t", [Some(start), Some(start + 1)]).unwrap();
    let values = array![1., 2.];
    let line = Line::new(times.clone(), values.view())
        .unwrap()
        .x_tick_generation(
            TimeTicks::elapsed(Duration::from_nanos(1))
                .unwrap()
                .zone(TimeZone::iana("Asia/Shanghai").unwrap())
                .unwrap()
                .format(TimeFormat::concise()),
        );
    let AxisValues::Instant(bound) = line.data(DataRole::X).unwrap().axis().unwrap() else {
        panic!("expected instant axis");
    };
    assert_eq!(bound, times);
    let svg = line.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(
        text.contains("2024-02-29") && text.contains("00:00") && text.contains("Asia/Shanghai")
    );
    assert!(text.contains(".123456789") && text.contains(".123456790"));
}
