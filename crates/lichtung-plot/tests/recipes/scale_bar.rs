use lichtung_plot::{
    coordinates::AxisRef,
    elements::{ElementRole, ScaleBarOptions},
    layout::PanelPath,
    recipe::{Recipe, RecipeFigure},
    NumericValues, Plot, Result,
};

fn distance() -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("distance", [0., 5., 10.]),
        NumericValues::new("elevation", [1., 4., 2.]),
    )
    .x_limits(0., 10.)
    .size(600, 360)
}

#[test]
fn pending_and_new_scale_bars_replay_using_their_own_capture_times() -> Result<()> {
    let plot = Plot::drawing()
        .axes([AxisRef::X])?
        .scale_bar(5.)?
        .x_target_unit("cm")?
        .x_unit("mm")?
        .clear_x_target_unit()?
        .scale_bar(5.)?
        .clear_x_unit()?
        .x_unit("m")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("scale.toml");
    plot.recipe(&path)?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(&path)?.build()? else {
        panic!("drawing")
    };
    assert_eq!(
        rebuilt
            .get_guides()
            .map(|g| g.get_scale_bar_unit().unwrap().expression())
            .collect::<Vec<_>>(),
        ["cm", "mm"]
    );
    Ok(())
}

#[test]
fn scale_bar_inherited_source_converts_temperature_intervals_without_offset() -> Result<()> {
    let line = Plot::line(
        NumericValues::new("temperature", [0., 100.]).unit("degC")?,
        NumericValues::new("y", [0., 1.]),
    )
    .x_limits(0., 100.)
    .scale_bar(50.)?
    .x_target_unit("degF")?;
    let frame = line.render_for_picking()?;
    let width = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::ScaleBar)
        .unwrap()
        .visible_bounds()
        .unwrap()
        .width();
    let half = (frame.project((122., 0.))?.unwrap().0 - frame.project((32., 0.))?.unwrap().0).abs();
    assert!((width - half).abs() < 3.);
    Ok(())
}

#[test]
fn scale_bar_targets_only_the_selected_facet() -> Result<()> {
    use lichtung_plot::layout::FacetLayout;
    let km = distance().x_unit("km")?;
    let series = Plot::facet_series([("A", &km), ("B", &km)], FacetLayout::row())?
        .scale_bar_with(2., ScaleBarOptions::default().facet("B"))?;
    let frame = series.render_for_picking()?;
    let owners = frame
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::ScaleBar)
        .map(lichtung_plot::elements::PickedElement::panel)
        .collect::<Vec<_>>();
    assert_eq!(owners, [&PanelPath::root().facet("B")]);
    Ok(())
}
