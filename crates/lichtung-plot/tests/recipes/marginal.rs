use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef},
    data::{DataRole, PanelData, PanelDraw, PanelRole, SourceRows},
    elements::{ElementEdit, ElementQuery, GuideSpec, LayerSlot, Overlay},
    kind::MappedMarginal,
    layout::{MarginalRegion, PanelPath},
    plots::PlotKind,
    recipe::{Bindings, Recipe, RecipeFigure},
    scales::{AlphaEncoding, AlphaValues, ColorChannel},
    CategoryValues, NumericValues as N, Plot, Result, Theme,
};

#[test]
fn right_projects_paired_y_and_extra_field_but_top_keeps_its_own_domain() -> Result<()> {
    let mut inner = Plot::scatter(N::new("v", [0.]), N::new("stat", [0.]))
        .x_limits(0., 8.)
        .get_recipe()?;
    inner.set_selector("plot.input.xy.y", "signal")?;
    let right = PanelDraw::recipe(&inner)
        .bind("x", PanelRole::Value)?
        .bind("y", PanelRole::Data)?
        .numeric("s", N::new("signal", [1., 2.]));
    let path = PanelPath::root().marginal(MarginalRegion::Right);
    let original = Plot::marginal(N::new("t", [1., 2.]), N::new("v", [3., 4.]))
        .source_rows(SourceRows::new([10, 11])?)
        .right(right)?
        .top(Plot::line(N::new("x", [0., 1.]), N::new("y", [1., 2.])))?
        .axis_in(
            path.clone().into(),
            AxisRef::X,
            AxisOptions::new().limits(0., 1.)?,
        )?
        .theme_in(path.clone(), Theme::science())?;
    let query = ElementQuery::root()
        .panel(path.clone())
        .slot(LayerSlot::Primary);
    let point = original.element_ref(query.clone())?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("paired.toml");
    original
        .edit_elements([point], ElementEdit::point_size(6.)?)?
        .recipe(&file)?;
    let recipe = Recipe::read(&file)?;
    for binding in recipe.bindings() {
        let req = &binding.requirements()[0];
        let expected = if req.role().starts_with("plot.marginal.top.draw.plot.") {
            "plot.marginal.top.draw.plot.rows"
        } else {
            "plot.rows"
        };
        assert_eq!(req.shape(), [expected]);
    }
    let bindings = Bindings::new()
        .bind("x", N::new("x", [0., f64::NAN, 2., 4.]))?
        .bind("y", N::new("y", [2., 99., 2., 2.]))?
        .bind("source_rows", SourceRows::new([5, 6, 7, 8])?)?
        .bind("s", N::new("new", [0.5, 9., 0.25, 0.75]))?
        .bind("top_x", N::new("x", [0., 4.]))?
        .bind("top_y", N::new("y", [1., 3.]))?;
    let figure = recipe.build_with(&bindings)?;
    assert_eq!(figure.kind(), Some(PlotKind::Marginal));
    let RecipeFigure::MappedMarginal(plot) = figure.get_recipe()?.build_with(&bindings)? else {
        panic!("expected editable mapped Marginal")
    };
    assert_eq!(plot.get_theme_in(&path)?, Some(&Theme::science()));
    let child = plot.get_panel(&path)?;
    assert_eq!(
        child
            .element_properties(&child.element_ref(LayerSlot::Primary)?)?
            .point_size()?,
        Some(6.)
    );
    assert_eq!(child.data(DataRole::Y)?.numeric()?.get(1), Some(Some(0.25)));
    let plot = plot.source_rows(SourceRows::new([21, 22, 23, 24])?)?;
    let frame = plot.render_for_picking()?;
    let q = frame.project_in(&path, (0.25, 2.))?.unwrap();
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    assert_eq!(
        q.1.to_bits(),
        frame.project_in(&joint, (2., 2.))?.unwrap().1.to_bits()
    );
    assert!(frame
        .hit_test(q)?
        .iter()
        .any(|hit| hit.panel() == &path
            && hit.source_rows().is_some_and(|ids| ids.as_slice() == [23])));

    check_rebound_rows(plot, query, bindings)
}

fn check_rebound_rows(
    plot: Plot<MappedMarginal>,
    query: ElementQuery,
    bindings: Bindings<'_>,
) -> Result<()> {
    // An independent channel changes the projected slots [0, 2, 3] to
    // dense slots [0, 1, 2]. Only the later selection belongs to that domain.
    let before = plot.element_ref(query.clone())?;
    let color = ColorChannel::numeric(N::new("strength", [2., 5., 9.]));
    let alpha = AlphaEncoding::observations(AlphaValues::new("a", [0.82, 0.26, 0.61])?);
    let plot = plot
        .edit_elements(
            [before.row_slot(2), before.row_slot(3)],
            ElementEdit::visible(false),
        )?
        .edit_elements(
            [before.clone()],
            [
                ElementEdit::point_color(color),
                ElementEdit::point_alpha(Some(alpha)),
            ],
        )?;
    assert!(plot.element_info(&before.row_slot(2)).is_err());
    let current = plot.element_ref(query.clone())?;
    let plot = plot
        .edit_elements([current.row_slot(1)], ElementEdit::visible(false))?
        .edit_elements([current.row_slot(2)], ElementEdit::point_size(4.)?)?;
    let recipe = plot.get_recipe()?;
    let bindings = bindings
        .bind("right_point_color", N::new("strength", [2., 7., 11.]))?
        .bind("right_point_alpha", N::new("a", [0.09, 0.72, 0.3]))?;
    recipe.check_with(&bindings)?;
    let RecipeFigure::MappedMarginal(rebuilt) = recipe.build_with(&bindings)? else {
        panic!()
    };
    let rebuilt = rebuilt.hue(CategoryValues::new("h", ["X"; 4])?)?;
    let layer = rebuilt.element_ref(query)?;
    let first = rebuilt.element_properties(&layer.row_slot(1))?;
    let next = rebuilt.element_properties(&layer.row_slot(2))?;
    assert_eq!(first.visible()?, Some(false));
    assert_eq!(next.visible()?, None);
    assert_eq!(next.point_size()?, Some(4.));
    Ok(())
}

#[test]
fn only_live_overlay_slots_return_and_opaque_errors_name_the_actual_draw() -> Result<()> {
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let x = N::new("x", [0., 1.]);
    let reference = Plot::scatter(x.clone(), x.clone()).guide(GuideSpec::horizontal(1.));
    let plot = Plot::marginal(x.clone(), x.clone())
        .top(Plot::line(x.clone(), x).guide(GuideSpec::horizontal(2.)))?
        .overlay_with(reference, Overlay::target(top.clone().into()).name("ref"))?;
    let layer = |i| {
        plot.element_ref(
            ElementQuery::root()
                .panel(top.clone())
                .slot(LayerSlot::Added(i)),
        )
    };
    let guides = [layer(0)?, layer(2)?];
    let recipe = plot.remove_elements(guides)?.get_recipe()?;
    let mut inputs = Bindings::new();
    for b in recipe.bindings() {
        inputs = inputs.bind(b.name(), N::new("other", [2., 3., 4.]))?;
    }
    let RecipeFigure::MappedMarginal(plot) = recipe.build_with(&inputs)? else {
        panic!("expected mapped Marginal")
    };
    let child = plot.get_panel(&top)?;
    assert!(child.element_ref("ref").is_ok());
    assert_eq!(child.active_added_layer_slots(), [1]);
    let opaque = plot.right(|p: &PanelData| Ok(Plot::scatter(p.value()?, p.value()?)))?;
    let err = opaque.get_recipe().err().unwrap().to_string();
    assert!(err.contains("plot.marginal.right.draw"), "{err}");
    Ok(())
}

#[test]
fn retired_overlay_keeps_its_axis_without_its_data() -> Result<()> {
    use lichtung_plot::coordinates::AxisSide::Right;
    let x = N::new("x", [0., 1.]);
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let draw = Plot::line(x.clone(), x.clone());
    let secondary = AxisRef::secondary(Right, 0);
    let attachment = || Overlay::target(top.clone().into()).y_axis(secondary.clone());
    let plot = Plot::marginal(x.clone(), x.clone())
        .top(draw.clone())?
        .overlay_with(draw.clone().y_limits(4., 9.), attachment())?;
    let deleted = plot.element_ref(
        ElementQuery::root()
            .panel(top.clone())
            .slot(LayerSlot::Added(0)),
    )?;
    let plot = plot
        .remove_elements([deleted])?
        .overlay_with(draw.clone(), attachment())?;
    let recipe = plot.get_recipe()?;
    let mut bindings = Bindings::new();
    for binding in recipe.bindings() {
        assert!(!binding.name().contains("overlay_0"));
        bindings = bindings.bind(binding.name(), x.clone())?;
    }
    let RecipeFigure::MappedMarginal(plot) = recipe.build_with(&bindings)? else {
        unreachable!()
    };
    let plot = plot.top(draw.guide(GuideSpec::horizontal(1.)))?;
    let RecipeFigure::MappedMarginal(plot) = plot.get_recipe()?.build_with(&bindings)? else {
        unreachable!()
    };
    let child = plot.get_panel(&top)?;
    assert_eq!(child.active_added_layer_slots(), [0, 1]);
    let axis = child.get_secondary_axis(&secondary).unwrap();
    assert_eq!(
        axis.get_options().get_axis_limits(),
        Some((4.0.into(), 9.0.into()))
    );
    Ok(())
}

#[test]
fn detached_right_cannot_reinterpret_compacted_values_as_original_rows() -> Result<()> {
    let y = N::new("y", [2., 99., 4.]);
    let plot = Plot::marginal(N::new("x", [1., f64::NAN, 3.]), y.clone())
        .right(|p: &PanelData| Ok(Plot::density(p.value()?)))?;
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let recipe = plot.get_panel(&right)?.get_recipe()?;
    let name = recipe.bindings()[0].name();
    let err = recipe
        .build_with([(name, N::new("y", [2., 4.]))])
        .err()
        .unwrap();
    assert!(err.to_string().contains("row_slots"), "{err}");
    let RecipeFigure::Density(child) = recipe.build_with([(name, y)])? else {
        panic!()
    };
    let data = child.data(DataRole::Value)?;
    assert_eq!(data.numeric()?.source_slot(1), Some(2));
    assert_eq!(data.numeric()?.row_slot(1), Some(2));
    Ok(())
}

#[test]
fn replacing_the_point_keeps_the_owning_layers_binding() -> Result<()> {
    use lichtung_plot::{
        elements::{Element, Layer},
        scales::SizeScale,
    };
    let x = N::new("x", [1., 2.]);
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let layer = ElementQuery::root().panel(top).slot(LayerSlot::Added(0));
    let draw = Plot::line(x.clone(), x.clone())
        .add(Layer::new([Element::point()]).x(x.clone())?.y(x.clone())?)?;
    let plot = Plot::marginal(x.clone(), x.clone()).top(draw)?;
    let point = plot.element_ref(ElementQuery::children(&plot.element_ref(layer.clone())?))?;
    let plot = plot
        .edit_elements(
            [point.clone()],
            ElementEdit::point_size_mapped(N::new("r", [3., 5.]), SizeScale::default()),
        )?
        .replace_element(&point, Element::point())?;
    let recipe = plot.get_recipe()?;
    let mut inputs = Bindings::new();
    for b in recipe.bindings() {
        let values = if b
            .requirements()
            .iter()
            .any(|r| r.role().ends_with(".point_size.values"))
        {
            N::new("r", [7., 11.])
        } else {
            x.clone()
        };
        inputs = inputs.bind(b.name(), values)?;
    }
    let RecipeFigure::MappedMarginal(plot) = recipe.build_with(&inputs)? else {
        panic!()
    };
    let fresh = plot.element_ref(ElementQuery::children(&plot.element_ref(layer)?))?;
    let mapped = plot
        .element_properties(&fresh)?
        .point_size_mapped()?
        .unwrap();
    assert_eq!(mapped.0.iter().collect::<Vec<_>>(), [Some(7.), Some(11.)]);
    let fixed = plot
        .edit_elements([fresh], ElementEdit::point_size(9.)?)?
        .get_recipe()?;
    assert_eq!(fixed.bindings().len() + 1, recipe.bindings().len());
    Ok(())
}
