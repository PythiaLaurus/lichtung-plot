use lichtung_plot::{
    composition::Placement,
    coordinates::{AxisInterval, AxisRef, AxisScale, DataAreaCorner},
    elements::{ElementEdit, ElementQuery, ElementRole, GuideGeometry, LayerSlot, ScaleBarOptions},
    layout::{PanelPath, RectRef},
    output::Format,
    recipe::{Recipe, RecipeFigure},
    style::LinePattern,
    theme::{FrameTheme, StrokeTheme},
    units::{Quantity, UnitTarget},
    Color, NumericValues, Output, Plot, Result, Theme,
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
fn scale_bar_is_one_real_guide_and_keeps_the_captured_difference() -> Result<()> {
    let plot = distance().x_unit("km")?.y_unit("m")?;
    assert_eq!(plot.get_guides().count(), 0);
    let original = plot.render()?;
    assert!(svg(&original)?.contains("Distance (km)"));
    assert!(!svg(&original)?.contains("5 km"));
    let plot = plot.scale_bar(5.)?;
    let root = plot.element_ref(LayerSlot::Added(0))?;
    let leaf = plot.element_ref(ElementQuery::children(&root).role(ElementRole::ScaleBar))?;
    let snapshot = plot.read_element(&leaf)?;
    let guide = snapshot.get_element().unwrap().get_guide().unwrap();
    assert!(matches!(
        guide.geometry(),
        GuideGeometry::ScaleBar {
            length: 5.,
            anchor: DataAreaCorner::BottomLeft
        }
    ));
    assert_eq!(guide.get_scale_bar_unit().unwrap().expression(), "km");
    let edited = plot.edit_elements([leaf.clone()], [ElementEdit::line_width(3.)?])?;
    let frame = edited.render_for_picking()?;
    let bar = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::ScaleBar)
        .unwrap();
    assert_eq!(bar.reference(), Some(&leaf));
    let width = (frame.project((5., 1.))?.unwrap().0 - frame.project((0., 1.))?.unwrap().0).abs();
    let bounds = bar.visible_bounds().unwrap();
    assert!((bounds.width() - width).abs() < 4.);
    let middle = bounds.left() + bounds.width() / 2.;
    let bottom = bounds.top() + bounds.height();
    for y in [bottom - 1.5, bounds.top() + 5.] {
        let hits = frame.hit_test_with_radius((middle, y), 2.)?;
        assert!(hits.iter().any(|hit| hit
            .element()
            .and_then(lichtung_plot::elements::PickedElement::reference)
            == Some(&leaf)));
    }
    let out = edited.render()?;
    assert!(svg(&out)?.contains("5 km"));
    let metres = edited.x_target_unit("m")?;
    assert!(svg(&metres.render()?)?.contains("Distance (m)"));
    let metric_frame = metres.render_for_picking()?;
    let metric_bounds = metric_frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::ScaleBar)
        .unwrap()
        .visible_bounds()
        .unwrap();
    let physical =
        metric_frame.project((5000., 1.))?.unwrap().0 - metric_frame.project((0., 1.))?.unwrap().0;
    assert!((metric_bounds.width() - physical).abs() < 4.);
    let retargeted = metres.x_label("Along river");
    let changed = svg(&retargeted.render()?)?;
    assert!(changed.contains("Along river") && changed.contains("5 km"));
    assert!(svg(&out)?.contains("Distance (km)"));
    let invisible = retargeted.edit_elements([leaf], [ElementEdit::visible(false)])?;
    assert!(!svg(&invisible.render()?)?.contains("5 km"));
    let receiver = Plot::drawing()
        .axes([AxisRef::X])?
        .x_unit("m")?
        .x_limits(0., 20000.)
        .y_limits(0., 1.);
    assert!(svg(&receiver.clone().add(snapshot.clone())?.render()?)?.contains("5 km"));
    let frozen = receiver.render()?;
    let area = frozen
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let pin = Placement::boxed(snapshot, area)?.projection_from((&frozen, PanelPath::root()));
    assert!(svg(frozen.compose([pin])?.output())?.contains("5 km"));

    let top_right = ScaleBarOptions::default()
        .unit("m")?
        .anchor(DataAreaCorner::TopRight);
    let short = distance()
        .x_unit("km")?
        .scale_bar_with(500., top_right.clone())?;
    let picking = short.render_for_picking()?;
    let rendered = picking.output();
    assert!(svg(rendered)?.contains("500 m"));
    let panel = rendered
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let bar = picking
        .elements()
        .iter()
        .find(|element| element.role() == ElementRole::ScaleBar)
        .unwrap();
    let footprint = bar.ink_bounds().unwrap();
    let panel_right = panel.left() + panel.width();
    let panel_bottom = panel.top() + panel.height();
    assert!(footprint.width() > 30.0);
    assert!(footprint.height() > 5.0);

    let base = Theme::publication();
    let frame_half = f64::from(base.axes().get_frame().unwrap().get_stroke().get_width()) / 2.0;
    assert!(footprint.left() >= panel.left() + frame_half + 2.0 - 0.01);
    assert!(footprint.left() + footprint.width() <= panel_right - frame_half - 2.0 + 0.01);
    assert!(footprint.top() >= panel.top() + frame_half + 2.0 - 0.01);
    assert!(footprint.top() + footprint.height() <= panel_bottom - frame_half - 2.0 + 0.01);
    let thick = FrameTheme::new(
        base.axes().get_frame().unwrap().get_sides().clone(),
        StrokeTheme::new(Color::rgb(0, 0, 0), 30.0, LinePattern::Solid)?,
    )?;
    let theme = base
        .customize()
        .axes(base.axes().clone().frame(Some(thick))?)
        .build()?;
    let thick_plot = distance()
        .x_unit("km")?
        .theme(theme)
        .scale_bar_with(500., top_right)?;
    let thick_picking = thick_plot.render_for_picking()?;
    let thick_rendered = thick_picking.output();
    let thick_panel = thick_rendered
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let thick_bar = thick_picking
        .elements()
        .iter()
        .find(|element| element.role() == ElementRole::ScaleBar)
        .unwrap();
    let thick_footprint = thick_bar.ink_bounds().unwrap();
    let thick_right = thick_panel.left() + thick_panel.width();
    let thick_bottom = thick_panel.top() + thick_panel.height();
    assert!(thick_footprint.width() > 30.0);
    assert!(thick_footprint.height() > 5.0);
    assert!(thick_footprint.left() >= thick_panel.left() + 17.0 - 0.01);
    assert!(thick_footprint.left() + thick_footprint.width() <= thick_right - 17.0 + 0.01);
    assert!(thick_footprint.top() >= thick_panel.top() + 17.0 - 0.01);
    assert!(thick_footprint.top() + thick_footprint.height() <= thick_bottom - 17.0 + 0.01);
    Ok(())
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
    let root = plot.element_ref(LayerSlot::Added(0))?;
    let bar = plot.element_ref(ElementQuery::children(&root).role(ElementRole::ScaleBar))?;
    let styled = plot.edit_elements([bar], [ElementEdit::line_width(4.)?])?;
    let style = styled.get_recipe()?.style()?;
    style.write(&path)?;
    assert!(!std::fs::read_to_string(&path)?.contains("length = 500"));
    let receiver = Plot::drawing()
        .axes([AxisRef::X])?
        .x_unit("m")?
        .x_limits(0., 100.)
        .y_limits(0., 1.)
        .scale_bar(20.)?
        .scale_bar(30.)?
        .scale_bar(40.)?
        .scale_bar(50.)?
        .apply_style(&path)?;
    let root = receiver.element_ref(LayerSlot::Added(0))?;
    let bar = receiver.element_ref(ElementQuery::children(&root).role(ElementRole::ScaleBar))?;
    assert_eq!(receiver.element_properties(&bar)?.line_width()?, Some(4.));
    assert!(svg(&receiver.render()?)?.contains("20 m"));
    Ok(())
}

#[test]
fn scale_bar_rejects_missing_incompatible_ambiguous_and_unplaceable_lengths() -> Result<()> {
    assert!(Plot::drawing()
        .axes([AxisRef::X])?
        .x_unit("km")?
        .scale_bar(1.)?
        .render()
        .is_err());
    for bad in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(distance().scale_bar(bad).is_err());
    }
    assert!(distance()
        .x_label("Distance (km)")
        .scale_bar(1.)?
        .render()
        .is_err());
    assert!(distance()
        .scale_bar(Quantity::new(1., "km")?)?
        .render()
        .is_err());
    let plot = distance().x_unit("km")?;
    assert!(plot.clone().scale_bar(Quantity::new(1., "s")?).is_err());
    assert!(plot
        .clone()
        .scale_bar_with(
            Quantity::new(1., "km")?,
            ScaleBarOptions::default().unit("km")?
        )
        .is_err());
    assert!(plot.clone().scale_bar(20.)?.render().is_err());
    assert!(plot
        .clone()
        .x_breaks([AxisInterval::open(2., 4.)?])?
        .scale_bar(5.)?
        .render()
        .is_err());
    assert!(plot
        .clone()
        .x_scale(AxisScale::function(Ok, Ok))
        .scale_bar(1.)?
        .render()
        .is_err());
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
fn scale_bar_targets_only_the_selected_facet_and_rebinds_on_replay() -> Result<()> {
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

    let x = NumericValues::new("distance", [0., 5., 10.]).unit("km")?;
    let y = NumericValues::new("height", [3., 2., 1.]);
    let original = Plot::line(x, y.clone()).scale_bar(5.)?.x_target_unit("m")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bar.toml");
    original.recipe(&path)?;
    let replacement = NumericValues::new("distance", [0., 5000., 10000.]).unit("m")?;
    let rebuilt = Recipe::read(path)?.build_with([("x", &replacement), ("y", &y)])?;
    assert!(svg(&rebuilt.render()?)?.contains("5 km"));
    Ok(())
}

#[test]
fn scale_bar_captures_first_target_and_retains_it_when_source_changes() -> Result<()> {
    let pending = Plot::drawing().axes([AxisRef::X])?.scale_bar(5.)?;
    let guide = pending.get_guides().next().unwrap().clone();
    let attached = distance().x_unit("km")?.guide(guide);
    assert!(svg(&attached.render()?)?.contains("5 km"));
    let drawing = pending
        .x_target_unit("cm")?
        .x_unit("mm")?
        .x_limits(0., 20.)
        .clear_x_target_unit()?;
    assert_eq!(
        drawing
            .get_guides()
            .next()
            .unwrap()
            .get_scale_bar_unit()
            .unwrap()
            .expression(),
        "cm"
    );
    drawing.clone().y_limits(0., 1.).render()?;
    let receiver = drawing.clear_x_unit()?.x_unit("m")?.y_limits(0., 1.);
    assert!(svg(&receiver.render()?)?.contains("5 cm"));

    let line = distance()
        .x_unit("km")?
        .x_target_unit("m")?
        .overlay(distance().x_unit("m")?)?
        .scale_bar(500.)?;
    assert_eq!(
        line.get_guides()
            .next()
            .unwrap()
            .get_scale_bar_unit()
            .unwrap()
            .expression(),
        "m"
    );
    assert!(svg(&line.render()?)?.contains("500 m"));
    Ok(())
}
