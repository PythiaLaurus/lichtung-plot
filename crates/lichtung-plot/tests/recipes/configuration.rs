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
fn column_positions_rebind_to_actual_generated_keys_and_keep_original_supply() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("obs.csv"), "day,B,A\n1,3,2\n2,5,4\n").unwrap();
    std::fs::write(root.join("alpha.csv"), "position,quality\n1,0.25\n2,0.75\n").unwrap();
    let path = root.join("columns.toml");
    std::fs::write(&path,r#"
recipe_version="0.3.0"
[bindings.obs]
path="obs.csv"
[bindings.alpha]
path="alpha.csv"
[plot]
kind="line"
input.wide={binding="obs",x={index=0},y={indices=[2,1]}}
line_alpha={kind="keyed",binding="alpha",values="quality",keys=[{field="Variable",values="position",column_key="position"}]}
"#).unwrap();
    let recipe = Recipe::read(&path).unwrap();
    recipe.check().unwrap();
    let RecipeFigure::Line(plot) = recipe.build().unwrap() else {
        panic!("Line")
    };
    let (keys, values) = plot.get_line_alpha().get_keyed().unwrap();
    assert_eq!(
        keys.columns()[0]
            .values
            .get_strings()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some("B"), Some("A")]
    );
    assert_eq!(values.values(), &[0.25, 0.75]);
    // The same position rule follows the actual original keys of replacement columns.
    std::fs::write(root.join("obs.csv"), "day,C,D\n1,3,2\n2,5,4\n").unwrap();
    let RecipeFigure::Line(next) = recipe.build().unwrap() else {
        panic!("Line")
    };
    let (keys, _) = next.get_line_alpha().get_keyed().unwrap();
    assert_eq!(
        keys.columns()[0]
            .values
            .get_strings()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some("C"), Some("D")]
    );
    let captured = next.get_recipe().unwrap();
    let mut captured = captured;
    captured
        .set_binding_source("obs", root.join("obs.csv"))
        .unwrap();
    captured
        .set_binding_source("alpha", root.join("alpha.csv"))
        .unwrap();
    let file = root.join("captured.toml");
    captured.write(&file).unwrap();
    let rebuilt = Recipe::read(&file).unwrap();
    assert!(rebuilt
        .bindings()
        .iter()
        .flat_map(lichtung_plot::recipe::BindingInfo::requirements)
        .any(|r| r.value_type() == lichtung_plot::recipe::BindingValueType::ColumnIndex));
    let RecipeFigure::Line(actual) = rebuilt.build().unwrap() else {
        panic!("Line")
    };
    assert_eq!(actual.get_line_alpha(), next.get_line_alpha());
    let format = lichtung_plot::output::Format::svg();
    assert_eq!(
        actual.encode(format.clone()).unwrap(),
        next.encode(format).unwrap()
    );
}

#[test]
fn an_authored_original_key_alias_resolves_only_its_actual_source_display() {
    use lichtung_plot::data::RawKey;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("aliases.toml");
    std::fs::write(&path,r#"
recipe_version="0.3.0"
[bindings.first]
[bindings.second]
[plot]
kind="line"
input.xy={x={binding="first",key=7,verbatim_label=true},y={binding="second",key=7,verbatim_label=true}}
labels={mode="raw",key_aliases=[{key=7,source_label="First source",label="Only first"}]}
"#).unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let x =
        NumericValues::new("field_x", [0., 1., 2.]).with_field_key(RawKey::from(7), "First source");
    let y = NumericValues::new("field_y", [2., 3., 4.])
        .with_field_key(RawKey::from(7), "Second source");
    let sources = Bindings::new()
        .bind("first", vec![x])
        .unwrap()
        .bind("second", vec![y])
        .unwrap();
    let RecipeFigure::Line(plot) = recipe.build_with(&sources).unwrap() else {
        panic!("Line")
    };
    let x = plot.data(DataRole::X).unwrap().numeric().unwrap();
    let y = plot.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!(x.name(), "First source");
    assert_eq!(y.name(), "Second source");
    assert_eq!(
        plot.get_labels().resolve(x.raw_name()).unwrap(),
        "Only first"
    );
    assert_eq!(
        plot.get_labels().resolve(y.raw_name()).unwrap(),
        "Second source"
    );
    let captured = plot.get_recipe().unwrap();
    let RecipeFigure::Line(restored) = captured.build_with(&sources).unwrap() else {
        panic!("Line")
    };
    let format = lichtung_plot::output::Format::svg().preserve_text(true);
    assert_eq!(
        plot.encode(format.clone()).unwrap(),
        restored.encode(format).unwrap()
    );
}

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
