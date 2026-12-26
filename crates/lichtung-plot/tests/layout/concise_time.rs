use lichtung_plot::{
    coordinates::{
        AxisOptions, AxisRef, AxisSide, CalendarUnit, SecondaryAxis, TimeFormat, TimeTickPositions,
        TimeTicks,
    },
    data::{Date, DateValues, TimeValues, Timestamp},
    elements::Overlay,
    layout::{PanelPath, RectRef},
    NumericValues, Plot, Result, TextTarget,
};

#[test]
fn an_independent_time_note_is_picked_on_its_own_axis() -> Result<()> {
    let top = Plot::line(
        DateValues::ymd("day", [(2024, 2, 28), (2024, 3, 2)])?,
        NumericValues::new("y", [1., 2.]),
    );
    let ticks = TimeTicks::calendar(CalendarUnit::Day).format(TimeFormat::concise());
    let frame = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .options(AxisOptions::default().time_generation(ticks))?,
    )?
    .overlay_with(top, Overlay::default().x_axis(AxisSide::Top))?
    .render_for_picking()?;
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let ink = frame
        .output()
        .text_metrics(TextTarget::time_context(axis.clone()))?
        .page_text_ink_bounds()
        .unwrap();
    let center = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
    let hits = frame.hit_test_with_radius(center, ink.height() / 2.)?;
    assert!(hits
        .iter()
        .filter_map(|hit| hit.element())
        .any(|e| e.role() == lichtung_plot::elements::ElementRole::Text
            && e.ink_bounds() == Some(ink)
            && e.parts().iter().any(|part| part.axis() == Some(&axis))));
    Ok(())
}

#[test]
fn reversed_month_ticks_use_elapsed_days_instead_of_equal_slots() -> Result<()> {
    let jan = Date::new(2024, 1, 1)?;
    let feb = Date::new(2024, 2, 1)?;
    let mar = Date::new(2024, 3, 1)?;
    let out = Plot::line(
        NumericValues::new("x", [0., 1.]),
        DateValues::new("date", [jan, mar])?,
    )
    .y_limits(jan, mar)
    .y_reversed(true)
    .y_tick_generation(
        TimeTicks::function(move |_| Ok(TimeTickPositions::Dates(vec![jan, feb, mar])))
            .format(TimeFormat::pattern("%m")?),
    )
    .size(480, 640)
    .render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let baseline = |i| -> Result<_> {
        Ok(out
            .text_metrics(TextTarget::tick_label(AxisRef::Y, i))?
            .lines()[0]
            .page_baseline()
            .unwrap()[0]
            .1)
    };
    for (index, days) in [(1, 31.), (2, 60.)] {
        assert!((baseline(index)? - baseline(0)? - area.height() * days / 60.).abs() < 1.);
    }
    let display = out.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&display).unwrap()).unwrap();
    for (index, label) in ["01", "02", "03"].into_iter().enumerate() {
        let node = doc
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(label))
            .unwrap();
        let y = node.attribute("y").unwrap().parse::<f64>().unwrap();
        assert_eq!(baseline(index)?.to_bits(), y.to_bits());
    }
    Ok(())
}

#[test]
fn an_explicit_daily_step_cannot_silently_drop_a_wide_label() -> Result<()> {
    let first = Date::new(2024, 1, 1)?;
    let last = Date::new(2024, 1, 4)?;
    let plot = Plot::line(
        DateValues::new("day", [first, last])?,
        NumericValues::new("n", [1., 2.]),
    )
    .x_limits(first, last)
    .size(470, 320);
    let format = TimeFormat::pattern("Reading%Y%m%d")?;
    let automatic = plot
        .clone()
        .x_tick_generation(TimeTicks::automatic().format(format.clone()))
        .render()?;
    let svg = automatic.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let days = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .filter(|t| t.starts_with("Reading"))
        .collect::<Vec<_>>();
    assert!((2..4).contains(&days.len()));
    assert!(days.iter().all(|t| matches!(
        *t,
        "Reading20240101" | "Reading20240102" | "Reading20240103" | "Reading20240104"
    )));
    assert!(days.windows(2).all(|w| w[0] < w[1]));
    let err = plot
        .x_tick_generation(TimeTicks::calendar(CalendarUnit::Day).format(format))
        .preflight()
        .unwrap_err();
    assert!(err.to_string().contains("tick label"), "{err}");
    Ok(())
}

#[test]
fn a_five_nanosecond_tick_agrees_with_the_final_padded_projection() -> Result<()> {
    let start = 1_800_000_000_000_000_000;
    let frame = Plot::scatter(
        TimeValues::unix_ns("t", [Some(start), Some(start + 10)])?,
        NumericValues::new("y", [1., 2.]),
    )
    .x_tick_generation(TimeTicks::automatic().format(TimeFormat::concise()))
    .size(680, 360)
    .render_for_picking()?;
    let mid = frame
        .project((Timestamp::from_unix_ns(start + 5)?, 1.5))?
        .unwrap()
        .0;
    let ink = frame
        .output()
        .text_metrics(TextTarget::tick_label(AxisRef::X, 1))?
        .page_text_ink_bounds()
        .unwrap();
    assert!((ink.left() + ink.width() / 2. - mid).abs() < 1.);
    Ok(())
}
