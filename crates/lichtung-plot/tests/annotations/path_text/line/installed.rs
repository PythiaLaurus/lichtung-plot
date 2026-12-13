//! A label references one installation, not the plot it was made from.
use super::{line, numbers};
use lichtung_plot::{
    coordinates::{AxisInterval, AxisSide, SecondaryAxis},
    elements::{ElementEdit, LayerOrder, Overlay},
    layout::{PanelPath, RectRef},
    text::PathAlign,
    CategoryValues, Element, Plot, Result,
};

#[test]
fn early_label_cuts_the_reversed_installed_stroke_from_its_own_break_edge() -> Result<()> {
    let src = Plot::line(numbers("x", [10., 0.]), numbers("y", [0.4, 0.4]))
        .group(CategoryValues::new("route", ["a", "a"])?);
    let plot = Plot::line(numbers("x", [0., 1.]), numbers("y", [0.7, 0.7]))
        .group(CategoryValues::new("route", ["a", "a"])?)
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .reversed(true)?
                .breaks([AxisInterval::open(4., 6.)?])?,
        )?
        .overlay_with(src, Overlay::default().x_axis(AxisSide::Top).name("road"))?;
    let road = plot.element_ref("road")?;
    let selected = plot.element_ref(line(&road))?.group("a");
    let reserving = plot.add_with(
        Element::pathtext(road.group("a"), "N")
            .part(1)
            .align(PathAlign::Center)
            .gap(13.)?,
        Overlay::default().name("gap").order(LayerOrder::Below),
    )?;
    // The second original stroke starts on the right after the break.
    // The label interrupts it without resetting its built-in 5/3 cycle.
    let dashed = reserving
        .clone()
        .edit_elements(
            [selected.clone()],
            [
                ElementEdit::line_width(2.)?,
                ElementEdit::line_pattern(Some(lichtung_plot::style::LinePattern::Dashed)),
            ],
        )?
        .render_for_picking()?;
    let out = dashed.output();
    let m = out.text_metrics(reserving.element_ref("gap")?)?;
    let path = m.path().unwrap();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let retained = area.width() * 0.96 / 2.;
    let at = path.page_samples()[1];
    assert!((at.0 - area.left() - retained / 2.).abs() < 0.003);
    assert!(path.tangent().0 < -0.999);
    let tail = ((retained / 2. + 24.) / 8.).ceil() * 8.;
    for (station, expected) in [
        (tail + 2., true),
        (tail + 6.5, false),
        (retained / 2., false),
    ] {
        assert_eq!(
            dashed
                .hit_test((at.0 + retained / 2. - station, at.1))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&selected)),
            expected,
            "station {station}"
        );
    }
    Ok(())
}
