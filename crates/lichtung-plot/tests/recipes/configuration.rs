use lichtung_plot::{
    coordinates::{TickGeneration, TickSpace},
    data::DataRole,
    elements::{GuideSpec, PointLayer},
    formatting::{NumericNotation, NumericPrecision, NumericUnit, NumericUnitPlacement},
    recipe::{Bindings, Recipe, RecipeFigure},
    scales::{AlphaEncoding, AlphaMapping, AlphaValues},
    text::{TextAlignment, TextFit, TextLayout, TextWrapping},
    Color, NumericFormat, NumericValues, Plot, Text,
};

#[test]
fn line_recipe_preserves_native_text_locator_and_supplementary_domains() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("complete-line.toml");
    let x = NumericValues::new("time", [0., 1., 2., 3.]);
    let y = NumericValues::new("reading", [2., 3., 2.5, 4.]);
    let confidence = NumericValues::new("confidence", [0., 0.25, 0.5, 1.]);
    let point_x = NumericValues::new("special_time", [1., 2.]);
    let point_y = NumericValues::new("special_value", [3.2, 2.8]);
    let alpha =
        AlphaValues::continuous(confidence.clone(), (0., 1.), |value| 0.2 + 0.8 * value).unwrap();
    let point_layer = PointLayer::new(point_x.clone(), point_y.clone())
        .color(Color::rgba(25, 130, 100, 0.5).unwrap())
        .radius(5)
        .unwrap()
        .alpha(0.6)
        .unwrap()
        .legend_label(Text::new("Selected observations").alignment(TextAlignment::End));
    let format = NumericFormat::new(NumericNotation::Decimal, NumericPrecision::Fractional(1))
        .unwrap()
        .unit(Some(NumericUnit::new("s", NumericUnitPlacement::PerLabel)))
        .unwrap();
    let plot = Plot::line(x.clone(), y.clone())
        .size(1000, 720)
        .title(
            Text::new("Observed curve").layout(
                TextLayout::default()
                    .alignment(TextAlignment::Start)
                    .fit(TextFit::shrink_to(12.).unwrap()),
            ),
        )
        .x_tick_generation(TickGeneration::exact_count(4, TickSpace::Data))
        .x_tick_format(format)
        .y_tick_text_layout(TextLayout::default().wrapping(TextWrapping::NoSoftWrap))
        .guide(GuideSpec::horizontal(2.5).color(Color::rgba(25, 130, 100, 0.5).unwrap()))
        .point_layer(point_layer)
        .point_alpha(AlphaEncoding::observations(alpha))
        .unwrap()
        .line_alpha(0.5)
        .unwrap();
    let recipe = plot.recipe(&path).unwrap();
    let bindings = Bindings::new()
        .bind("x", &x)
        .unwrap()
        .bind("y", &y)
        .unwrap()
        .bind("point_alpha", &confidence)
        .unwrap()
        .bind("points_x", &point_x)
        .unwrap()
        .bind("points_y", &point_y)
        .unwrap();
    let loaded = Recipe::read(&path).unwrap();
    loaded.check_with(&bindings).unwrap();
    let RecipeFigure::Line(built) = loaded.build_with(&bindings).unwrap() else {
        panic!("Line")
    };
    assert_eq!(built.get_line_alpha().get_fixed(), Some(0.5));
    assert!(matches!(
        built.get_point_alpha().values().unwrap().get_mapping(),
        AlphaMapping::Continuous { .. }
    ));
    assert_eq!(plot.get_point_alpha(), built.get_point_alpha());
    let format = lichtung_plot::output::Format::svg();
    assert_eq!(
        plot.encode(format.clone()).unwrap(),
        built.encode(format).unwrap()
    );
    assert!(recipe.bindings().iter().any(|binding| binding
        .requirements()
        .iter()
        .any(|role| role.role() == "plot.point_layers[0].x"
            && role.shape() == ["plot.point_layers[0].rows"])));

    let mut edited = loaded.clone();
    edited.rename_binding("points_x", "marker_x").unwrap();
    assert!(edited.bindings().iter().any(|b| b.name() == "marker_x"));
    edited
        .set_selector(
            "plot.point_layers[0].x",
            lichtung_plot::recipe::BindingSelector::Whole,
        )
        .unwrap();
}

#[test]
fn recipe_rejects_effective_formatting_callbacks_before_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("protected.toml");
    std::fs::write(&path, b"previous").unwrap();
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 3.]),
    )
    .x_tick_format(NumericFormat::default().value_function(|_| Ok("custom".into())));
    assert!(plot.recipe(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"previous");
}

#[test]
fn fixed_single_and_keyed_opacity_are_distinct_declarations() {
    use lichtung_plot::CategoryValues;
    let x = NumericValues::new("time", [0., 1., 0., 1.]);
    let y = NumericValues::new("value", [1., 2., 3., 4.]);
    let group = CategoryValues::new("group", ["a", "a", "b", "b"]).unwrap();
    let keys = CategoryValues::new("group", ["a", "b"]).unwrap();
    let coefficients = NumericValues::new("weights", [0.5, 128.0 / 255.0]);
    let single = NumericValues::new("alpha", [0.75]);
    let plot = Plot::line(x.clone(), y.clone())
        .group(group.clone())
        .line_alpha(
            AlphaEncoding::keyed(
                [keys.clone()],
                AlphaValues::try_from(coefficients.clone()).unwrap(),
            )
            .unwrap(),
        )
        .unwrap()
        .point_alpha(AlphaEncoding::single(AlphaValues::try_from(single.clone()).unwrap()).unwrap())
        .unwrap();
    let recipe = plot.get_recipe().unwrap();
    let key_binding = recipe
        .bindings()
        .iter()
        .find(|binding| {
            binding
                .requirements()
                .iter()
                .any(|q| q.role() == "plot.line_alpha.keys[0].values")
        })
        .unwrap()
        .name();
    let bindings = Bindings::new()
        .bind("x", &x)
        .unwrap()
        .bind("y", &y)
        .unwrap()
        .bind("group", &group)
        .unwrap()
        .bind(key_binding, &keys)
        .unwrap()
        .bind("line_alpha", &coefficients)
        .unwrap()
        .bind("point_alpha", &single)
        .unwrap();
    let RecipeFigure::Line(built) = recipe.build_with(&bindings).unwrap() else {
        panic!("Line")
    };
    let (_, values) = built.get_line_alpha().get_keyed().unwrap();
    assert_eq!(values.values(), [0.5, 128.0 / 255.0]);
    assert_eq!(
        built.get_point_alpha().get_single().unwrap().values(),
        [0.75]
    );
    assert!(built.data(DataRole::LineAlpha).is_ok());

    drop(bindings);
    let fixed = Plot::line(x, y)
        .line_alpha(0.5)
        .unwrap()
        .get_recipe()
        .unwrap();
    assert_eq!(fixed.bindings().len(), 2);
}
