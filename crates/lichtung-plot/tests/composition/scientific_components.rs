//! Scientific components bind their own observations to the host's geometry.
use lichtung_plot::{
    composition::Placement,
    coordinates::{AxisRef, AxisSide, SecondaryAxis},
    data::SourceRows,
    elements::{ElementEdit, ElementQuery as Q, LayerSlot},
    layout::{PanelPath, RectRef},
    Color, Element, Layer, NumericValues, Plot, Result,
};

fn host() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(NumericValues::new("x", [1.]), NumericValues::new("y", [1.]))
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .size(400, 300)
}

#[test]
fn mounted_primary_picks_its_own_row_on_the_selected_host_axis() -> Result<()> {
    let source = Plot::scatter(
        NumericValues::new("x", [30.]),
        NumericValues::new("y", [6.]),
    )
    .source_rows(SourceRows::new([904])?);
    let marks = source.read_element(&source.element_ref(LayerSlot::Primary)?)?;
    let placement = Placement::boxed(marks, RectRef::plot_area(PanelPath::root()))?
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))?;
    let frame = host()
        .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 100.)?)?
        .component(placement)?
        .render_for_picking()?;
    // The same position means 3 on the host's primary axis and 30 on its top axis.
    let hits = frame.hit_test(frame.project((3., 6.))?.unwrap())?;
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), &[904]);
    assert_eq!(
        hits[0].data_position().unwrap().as_numeric(),
        Some([30., 6.])
    );
    assert!(hits[0].layer_slot().is_none());
    Ok(())
}

#[test]
fn composing_an_installed_placement_replays_paint_only_for_the_edited_row() -> Result<()> {
    let layer = Layer::new([Element::point().point_radius(5.)?])
        .name("observations")?
        .x(NumericValues::new("x", [3., 7.]))?
        .y(NumericValues::new("y", [5., 5.]))?
        .source_rows(SourceRows::new([904, 17])?)?;
    let pin = Placement::boxed(layer, RectRef::plot_area(PanelPath::root()))?
        .projection_from(PanelPath::root());
    let page = host().component(pin)?;
    let point = page.element_ref(Q::children(&page.element_ref("observations")?))?;
    let before = page.render()?;
    let page = page.edit_elements(
        [point.row_id(17)],
        ElementEdit::point_color_fixed(Color::rgb(10, 194, 217)),
    )?;
    let pin = page
        .get_components()
        .get(0)
        .unwrap()
        .get_placement()
        .unwrap()
        .clone();
    let base = host().render_for_picking()?;
    let pixels = base.output().compose([pin])?.pixels()?;
    let sample = |x| -> Result<_> {
        let (x, y) = base.project((x, 5.))?.unwrap();
        Ok(super::assets::sample(&pixels, x, y))
    };
    assert_eq!(sample(7.)?, [10, 194, 217, 255]);
    let (x, y) = base.project((3., 5.))?.unwrap();
    let original = super::assets::sample(&before.pixels()?, x, y);
    assert_ne!(
        original,
        super::assets::sample(&base.output().pixels()?, x, y)
    );
    assert_eq!(sample(3.)?, original);
    Ok(())
}
