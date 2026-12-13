use lichtung_plot::{
    data::DataRole,
    recipe::{Bindings, Recipe, RecipeFigure},
    text::TextAlignment,
    NumericValues, Plot, Text,
};

#[test]
fn column_positions_rebind_to_actual_generated_keys_and_keep_original_supply() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("obs.csv"), "day,B,A\n1,3,2\n2,5,4\n").unwrap();
    std::fs::write(root.join("alpha.csv"), "position,quality\n1,0.25\n2,0.75\n").unwrap();
    let path = root.join("columns.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[bindings.obs]
path="obs.csv"
[bindings.alpha]
path="alpha.csv"
[plot]
kind="line"
input.wide={binding="obs",x={index=0},y={indices=[2,1]}}
line_alpha={kind="keyed",binding="alpha",values="quality",keys=[{field="Variable",values="position",column_key="position"}]}
"#,
    )
    .unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let RecipeFigure::Line(plot) = recipe.build().unwrap() else {
        panic!("Line")
    };
    let mut captured = plot.get_recipe().unwrap();
    captured
        .set_binding_source("obs", root.join("obs.csv"))
        .unwrap();
    captured
        .set_binding_source("alpha", root.join("alpha.csv"))
        .unwrap();
    let file = root.join("captured.toml");
    captured.write(&file).unwrap();

    // Change the headers only after recapture: the file must still request
    // integer positions, not the original resolved names B and A.
    std::fs::write(root.join("obs.csv"), "day,C,D\n1,3,2\n2,5,4\n").unwrap();
    let RecipeFigure::Line(actual) = Recipe::read(file).unwrap().build().unwrap() else {
        panic!("Line")
    };
    let (keys, values) = actual.get_line_alpha().get_keyed().unwrap();
    assert_eq!(
        keys.columns()[0]
            .values
            .get_strings()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some("C"), Some("D")]
    );
    assert_eq!(values.values(), &[0.25, 0.75]);
}

#[test]
fn an_authored_original_key_alias_resolves_only_its_actual_source_display() {
    use lichtung_plot::data::RawKey;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("aliases.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[bindings.first]
[bindings.second]
[plot]
kind="line"
input.xy={x={binding="first",key=7,verbatim_label=true},y={binding="second",key=7,verbatim_label=true}}
labels={mode="raw",key_aliases=[{key=7,source_label="First source",label="Only first"}]}
"#,
    )
    .unwrap();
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
    let captured = plot.get_recipe().unwrap();
    let RecipeFigure::Line(restored) = captured.build_with(&sources).unwrap() else {
        panic!("Line")
    };
    let rx = restored.data(DataRole::X).unwrap().numeric().unwrap();
    let ry = restored.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!((rx.name(), ry.name()), ("First source", "Second source"));
    assert_eq!(
        restored.get_labels().resolve(rx.raw_name()).unwrap(),
        "Only first"
    );
    assert_eq!(
        restored.get_labels().resolve(ry.raw_name()).unwrap(),
        "Second source"
    );
}

#[test]
fn path_text_remeasures_the_selected_part_of_the_rebound_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        elements::{ElementKind, ElementQuery, Layer, PathTextCarrier},
        text::PathStation,
        Element,
    };
    // The original track has no second part. Extraction must not measure it.
    let label = Element::pathtext(PathTextCarrier::LayerXY, "N")
        .bend(true)
        .transform(Transform2D::figure_px())
        .part(1)
        .at(PathStation::Fraction(0.25))?;
    let layer = Layer::new([label.into()])
        .x(NumericValues::new("east", [0., 10.]))?
        .y(NumericValues::new("north", [0., 10.]))?;
    let recipe = Plot::drawing().add_named(layer, "river")?.get_recipe()?;
    let x = NumericValues::new("east", [0., 40., 80., 100., 300.]);
    let y = NumericValues::nullable("north", [Some(20.), Some(20.), None, Some(90.), Some(90.)]);
    let RecipeFigure::Drawing(plot) = recipe.build_with([("layer_0_x", &x), ("layer_0_y", &y)])?
    else {
        panic!("expected drawing")
    };
    let river = plot.element_ref("river")?;
    let label = plot.element_ref(ElementQuery::children(&river))?;
    assert!(matches!(
        plot.read_element(&label)?.get_element().unwrap().kind(),
        ElementKind::PathText { guide, .. } if guide.bend
    ));
    let metrics = plot.render()?.text_metrics(river)?;
    // A quarter of the new 200 px part, not 0.25 px or a station on the first part.
    assert!((metrics.path().unwrap().interval().0 - 50.).abs() < 1e-7);
    Ok(())
}

#[test]
fn repeated_label_edits_follow_the_installed_lines_rebound_keys() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{KeyValues, RawKey, RawKeyValues},
        elements::{ElementEdit, ElementQuery, LayerOrder, Overlay},
        CategoryValues, Element,
    };
    let groups = |a: RawKey, b: RawKey| {
        CategoryValues::new("route", ["first", "first", "second", "second"])?.with_key_values(
            KeyValues::Raw(RawKeyValues::new("route", [a.clone(), a, b.clone(), b])?),
        )
    };
    let x = NumericValues::new("x", [0., 1., 0., 1.]);
    let y = NumericValues::new("y", [1., 1., 2., 2.]);
    let lines = Plot::line_path_grouped(x.clone(), y.clone(), groups(7.into(), "7".into())?);
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_limits(0., 1.)
        .y_limits(0., 3.)
        .overlay_with(lines, Overlay::default().name("routes"))?;
    let routes = plot.element_ref("routes")?;
    let plot = plot.add_with(
        Element::pathtext(&routes, "N")
            .repeat_groups(true)
            .gap(0.)?,
        Overlay::default().order(LayerOrder::Below).name("names"),
    )?;
    let names = plot.element_ref(ElementQuery::children(&plot.element_ref("names")?))?;
    let plot = plot.edit_elements(
        [names.group(RawKey::from(7))],
        [ElementEdit::visible(false)],
    )?;
    // Keep display labels in place and swap only the typed route keys.
    let inputs = Bindings::new()
        .bind("layer_0_x", x)?
        .bind("layer_0_y", y)?
        .bind("layer_0_group", groups("7".into(), 7.into())?)?;
    let RecipeFigure::Drawing(rebuilt) = plot.get_recipe()?.build_with(&inputs)? else {
        panic!("expected drawing")
    };
    assert!(rebuilt.read_element(&routes).is_err());
    let current = rebuilt.element_ref("names")?;
    let frame = rebuilt.render()?;
    assert!(frame
        .text_metrics(current.group(RawKey::from(7)))?
        .is_hidden());
    assert!(!frame.text_metrics(current.group("7"))?.is_hidden());
    Ok(())
}

#[test]
fn full_prose_rebuilds_current_trees_and_only_live_imports() -> lichtung_plot::Result<()> {
    use lichtung_plot::{TextRun, TextSyntax};
    let formula = TextRun::Math(r"\ratio{1}{2}".into())
        .math_macros([(r"\ratio", r"\frac{#1}{#2}")])?
        .alt_text("half");
    let scripts = TextRun::scripts("x").superscript(formula);
    let original = Text::from_markup("Rate\r\n$x$", TextSyntax::Mathtext)?.alt_text("original");
    let current = original.clone().replace_run([1], scripts)?;
    let plot = Plot::drawing().title(current).subtitle(original);
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("prose.toml");
    plot.recipe(&path)?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(&path)?.build()? else {
        panic!("expected drawing")
    };
    assert_eq!(rebuilt.get_title(), plot.get_title());
    assert_eq!(rebuilt.get_subtitle(), plot.get_subtitle());
    Ok(())
}

#[test]
fn full_text_distinguishes_pending_appearance_from_required_content() -> lichtung_plot::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("appearance.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[bindings.data]
[plot]
kind="line"
input.xy={binding="data",x="x",y="y"}
x_label={layout={alignment="end"}}
"#,
    )?;
    let data = vec![
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [3., 4.]),
    ];
    let bindings = Bindings::new().bind("data", data)?;
    let RecipeFigure::Line(plot) = Recipe::read(&path)?.build_with(&bindings)? else {
        panic!("expected line")
    };
    assert!(plot.get_x_label().is_none());
    assert_eq!(
        plot.x_label("X").get_x_label(),
        Some(&Text::new("X").alignment(TextAlignment::End))
    );

    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[plot]
kind="drawing"
input.blank={}
primary_present=false
added_layers=[{slot=0,elements=[{kind="text",text={layout={}}}]}]
"#,
    )?;
    assert!(Recipe::read(path)
        .unwrap_err()
        .to_string()
        .contains("requires text content"));
    Ok(())
}

#[test]
fn full_text_limits_nesting_before_publishing() -> lichtung_plot::Result<()> {
    use lichtung_plot::{Canvas, TextRun, TextRunStyle};

    let nested = |count, leaf| {
        Text::runs(vec![
            (0..count).fold(leaf, |child, _| TextRun::span(vec![child]))
        ])
    };
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("bounded.toml");
    // The runs array and 79 bare spans exactly fill toml_edit's 80 levels.
    std::fs::write(&path, format!(
        "recipe_version='0.5.0'\n[plot]\nkind='drawing'\ninput.blank={{}}\nprimary_present=false\nsubtitle.runs={}'x'{}\n",
        "[".repeat(80), "]".repeat(80)
    ))?;
    let RecipeFigure::Drawing(authored) = Recipe::read(&path)?.build()? else {
        panic!("expected drawing")
    };
    assert_eq!(authored.get_subtitle(), Some(&nested(79, "x".into())));
    authored.recipe(&path)?;
    let original = std::fs::read(&path)?;

    // Inside panels=[{plot={title={...}}}], four more containers are
    // active. The explicitly styled leaf uses a run table and a style table.
    let panel = |count| {
        let leaf = TextRun::from("x").style(TextRunStyle::default().underline(false));
        Canvas::grid(1, 1)?.panel(0, 0, Plot::drawing().title(nested(count, leaf)))
    };
    let canvas_path = directory.path().join("canvas.toml");
    panel(73)?.recipe(&canvas_path)?;
    Recipe::read(&canvas_path)?.build()?;
    assert!(panel(74)?
        .recipe(&path)
        .unwrap_err()
        .to_string()
        .contains("nesting"));
    // The same role path is a single flat Style key, regardless of tree depth.
    let deep = Plot::drawing().title(nested(
        10_000,
        TextRun::from("x").style(TextRunStyle::default().underline(true)),
    ));
    deep.recipe_with_scope(&canvas_path, lichtung_plot::recipe::PlotRecipeScope::Style)?;
    let target = Plot::drawing().title(nested(10_000, "y".into()));
    let applied = target.apply_style(&canvas_path)?;
    assert_eq!(
        applied.get_title(),
        Some(&nested(
            10_000,
            TextRun::from("y").style(TextRunStyle::default().underline(true))
        ))
    );
    let error = authored
        .title(nested(10_000, "x".into()))
        .recipe(&path)
        .unwrap_err();
    assert!(error.to_string().contains("plot title"));
    assert_eq!(std::fs::read(&path)?, original);
    Ok(())
}
