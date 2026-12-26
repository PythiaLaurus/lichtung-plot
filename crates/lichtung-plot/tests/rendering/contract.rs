use lichtung_plot::{output::Format, NumericValues, Plot};

#[test]
fn ellipse_subdivision_preserves_sub_ulp_displacements() -> lichtung_plot::Result<()> {
    // The circle's radius is not a multiple of the spacing at its center.
    let radius = 1.55;
    for center in [1e14, 1e15] {
        let frame =
            Plot::covariance_ellipse_from_covariance([center; 2], [[1., 0.], [0., 1.]], radius)
                .x_limits(center - 2., center + 2.)
                .y_limits(center - 2., center + 2.)
                .size(640, 480)
                .render_for_picking()?;
        let (x, y) = frame.project((center, center))?.unwrap();
        let unit = frame.project((center + 1., center))?.unwrap().0 - x;
        let edge = x + radius * unit;
        assert!(!frame.hit_test((edge - 1., y))?.is_empty());
        assert!(frame.hit_test((edge + 1., y))?.is_empty());
    }
    Ok(())
}

#[test]
fn reversed_axis_break_preserves_both_endpoint_ticks_and_grid_lines() -> lichtung_plot::Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, TickGeneration, TickRequirement, TickSpace};
    let chart = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("response", [40., 70.]),
    )
    .size(480, 900)
    .y_limits(0., 100.)
    .y_reversed(true)
    .y_breaks([AxisInterval::open(40., 70.)?])?
    .y_tick_generation(TickGeneration::interval(
        10.,
        0.,
        TickSpace::Data,
        TickRequirement::Fixed,
    )?);
    let bytes = chart.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(svg).unwrap();
    let horizontal = |id| {
        doc.descendants()
            .find(|n| n.attribute("id") == Some(id))
            .unwrap()
            .children()
            .filter_map(|node| {
                let (a, b) = node.attribute("points")?.split_once(' ')?;
                let y = a.split_once(',')?.1;
                (y == b.split_once(',')?.1).then_some((node, y.parse::<f64>().unwrap()))
            })
    };
    let marks = super::support::parse_circles(svg);
    assert_eq!(marks.len(), 2);
    assert!(marks[0].1 < marks[1].1);
    assert!(!horizontal("grid").any(|(_, y)| marks[0].1 < y && y < marks[1].1));
    for ((_, y), label) in marks.into_iter().zip(["40", "70"]) {
        assert!(
            horizontal("axes").any(|(tick, pos)| pos.to_bits() == y.to_bits()
                && tick.next_sibling_element().and_then(|n| n.text()) == Some(label))
        );
        assert!(horizontal("grid").any(|(_, pos)| pos.to_bits() == y.to_bits()));
    }
    assert!(!horizontal("axes").any(|(tick, _)| matches!(
        tick.next_sibling_element().and_then(|n| n.text()),
        Some("50" | "60")
    )));
    Ok(())
}

#[test]
fn skipping_corner_ticks_does_not_shift_marks_on_a_reversed_log_axis() -> lichtung_plot::Result<()>
{
    // The default margins put both outer decades less than one pixel from the frame.
    let chart = Plot::scatter(
        NumericValues::new("x", [1.36, 735.]),
        NumericValues::new("y", [20., 40.]),
    )
    .x_scale(lichtung_plot::coordinates::AxisScale::Log10)
    .x_reversed(true)
    .size(990, 630);
    let bytes = chart.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(svg).unwrap();
    let panel = super::parse_first_clip_rect(svg);
    let ticks = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("axes"))
        .unwrap();
    let has_tick = |s: &str| {
        ticks
            .children()
            .any(|n| n.has_tag_name("text") && n.text() == Some(s))
    };
    assert!(has_tick("10") && has_tick("100"));
    assert!(!has_tick("1") && !has_tick("1000") && !has_tick("1k"));
    let marks = super::support::parse_circles(svg);
    assert_eq!(marks.len(), 2);
    for ((x, _), fraction) in marks.into_iter().zip([10.5 / 11., 0.5 / 11.]) {
        assert!((x - (panel.x + panel.width * fraction)).abs() < 0.002);
    }
    Ok(())
}

#[test]
fn a_top_axis_reserves_room_for_descenders_between_title_and_ticks() {
    use lichtung_plot::coordinates::{
        AxisOptions, AxisRef, AxisSide, AxisTick, MajorTicks, SecondaryAxis,
    };
    use lichtung_plot::layout::{PanelPath, RectRef};
    use lichtung_plot::{theme::ReadingContext, TextTarget, Theme};
    let theme = Theme::publication()
        .for_reading(ReadingContext::Poster)
        .unwrap();
    let length = f64::from(theme.axes().get_ticks().unwrap().get_length());
    let axis = SecondaryAxis::independent(AxisSide::Top)
        .options(
            AxisOptions::new()
                .limits(0., 10.)
                .unwrap()
                .major(MajorTicks::exact(vec![AxisTick::new(5., "gyp")]))
                .unwrap(),
        )
        .unwrap()
        .label("Example");
    let output = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [1., 2.]),
    )
    .theme(theme)
    .secondary_axis(axis)
    .unwrap()
    .size(1600, 1000)
    .render()
    .unwrap();
    let panel = output
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area(PanelPath::root()))
        .unwrap();
    let ink = |target| {
        output
            .text_metrics(target)
            .unwrap()
            .page_text_ink_bounds()
            .unwrap()
    };
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let label = ink(TextTarget::tick_label(top.clone(), 0));
    let title = ink(TextTarget::axis_title(top));
    assert!(title.top() + title.height() < label.top());
    assert!(label.top() + label.height() < panel.top() - length);
}

#[test]
fn narrow_labels_rotate_with_their_longer_neighbours_across_an_si_prefix_change() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::formatting::{NumericUnit, NumericUnitPlacement};
    use lichtung_plot::text::{TextLayout, TextOrientation, TextRotation};
    use lichtung_plot::NumericFormat;
    use lichtung_plot::TextTarget;

    // Neighbouring metre and kilometre labels differ in width. Rotation
    // belongs to the complete group, even when one shorter label fits flat.
    let format = NumericFormat::from_specifier(".3s")
        .unwrap()
        .unit(Some(NumericUnit::new("m", NumericUnitPlacement::PerLabel)))
        .unwrap();
    let layout = TextLayout::default().orientation(TextOrientation::automatic_ticks(vec![
        TextRotation::horizontal(),
        TextRotation::vertical_up(),
    ]));
    let page = Plot::scatter(
        NumericValues::new("x", [900., 1300.]),
        NumericValues::new("y", [1., 2.]),
    )
    .size(355, 430)
    .x_limits(900., 1300.)
    .x_tick_generation(lichtung_plot::coordinates::TickGeneration::exact_count(
        5,
        lichtung_plot::coordinates::TickSpace::Data,
    ))
    .x_tick_text_layout(layout)
    .x_tick_format(format)
    .render()
    .unwrap();
    for i in 0..5 {
        let label = page
            .text_metrics(TextTarget::tick_label(AxisRef::X, i))
            .unwrap();
        let [start, end] = label.lines()[0].page_baseline().unwrap();
        assert!(
            (end.0 - start.0).abs() < 0.002 && end.1 < start.1,
            "{i} was not rotated upwards"
        );
    }
}
