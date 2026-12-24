use lichtung_plot::{
    coordinates::{AxisRef, DataAreaCorner},
    elements::{ElementRole, ScaleBarOptions},
    layout::PanelPath,
    output::Format,
    recipe::{Recipe, RecipeFigure},
    units::{Quantity, UnitTarget},
    NumericValues, Output, Plot, Result,
};

fn svg(output: &Output) -> Result<String> {
    Ok(String::from_utf8(output.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn distance() -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("distance", [0., 5., 10.]),
        NumericValues::new("elevation", [1., 4., 2.]),
    )
    .x_limits(0., 10.)
    .size(600, 360)
}

#[test]
fn scale_bar_capture_order_explicit_lengths_and_recipe_replay() -> Result<()> {
    let options = ScaleBarOptions::default()
        .unit("m")?
        .anchor(DataAreaCorner::TopRight);
    let plot = Plot::drawing()
        .axes([AxisRef::X])?
        .scale_bar(5.)?
        .x_unit("km")?
        .x_limits(0., 10.)
        .y_limits(0., 1.)
        .x_target_unit("m")?
        .scale_bar(5.)?
        .scale_bar_with(500., options)?
        .scale_bar(Quantity::new(1., "km")?)?
        .clear_x_target_unit()?
        .x_target_unit("cm")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("scale.toml");
    plot.recipe(&path)?;
    let recipe = Recipe::read(&path)?;
    let RecipeFigure::Drawing(rebuilt) = recipe.build()? else {
        panic!("drawing")
    };
    assert_eq!(
        rebuilt.get_guides().collect::<Vec<_>>(),
        plot.get_guides().collect::<Vec<_>>()
    );
    assert_eq!(
        rebuilt
            .get_guides()
            .map(|g| g.get_scale_bar_unit().unwrap().expression())
            .collect::<Vec<_>>(),
        ["km", "m", "m", "km"]
    );
    let rendered = svg(&rebuilt.render()?)?;
    for label in ["5 km", "5 m", "500 m", "1 km"] {
        assert!(rendered.contains(label), "{label}");
    }
    Ok(())
}

#[test]
fn scale_bar_on_a_mixed_automatic_axis_requires_an_explicit_unit() -> Result<()> {
    let plot = distance().x_unit("km")?;
    let mixed = plot
        .x_target_unit(UnitTarget::automatic())?
        .overlay(distance().x_unit("m")?)?;
    assert!(mixed.clone().scale_bar(1.).is_err());
    mixed.scale_bar(Quantity::new(1., "km")?)?.render()?;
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

#[test]
fn scale_bar_captures_first_target_and_retains_it_when_source_changes() -> Result<()> {
    let pending = Plot::drawing().axes([AxisRef::X])?.scale_bar(5.)?;
    let drawing = pending
        .x_target_unit("cm")?
        .x_unit("mm")?
        .x_limits(0., 20.)
        .clear_x_target_unit()?;
    let receiver = drawing.clear_x_unit()?.x_unit("m")?.y_limits(0., 1.);
    assert!(svg(&receiver.render()?)?.contains("5 cm"));

    Ok(())
}
