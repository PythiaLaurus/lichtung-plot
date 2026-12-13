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
fn matrix_tick_formats_follow_original_keys_and_reconstruct_recipes() {
    use lichtung_plot::{
        data::RawKey, formatting::NumericTarget, output::Format, recipe::PlotRecipeScope,
    };
    let columns = vec![
        NumericValues::new("rain", [1., 4., 2., 6.]).with_field_key(RawKey::from(7), "Rain"),
        NumericValues::new("temperature", [1., 4., 2., 6.])
            .with_field_key(RawKey::from("7"), "Temperature"),
    ];
    let original = Plot::matrix(columns.clone()).size(1000, 850);
    let a = NumericFormat::default().prefix("I:").unwrap();
    let b = NumericFormat::default().prefix("S:").unwrap();
    let formatted = original
        .matrix_tick_format(7, a.clone())
        .unwrap()
        .numeric_format(&b, NumericTarget::matrix_tick("7"))
        .unwrap();
    assert!(formatted.clone().matrix_tick_format("Rain", None).is_err());
    let text =
        String::from_utf8_lossy(&formatted.encode(Format::svg().preserve_text(true)).unwrap())
            .into_owned();
    assert!(text.contains("I:") && text.contains("S:"));

    let recipe = formatted.get_recipe().unwrap();
    let bindings = Bindings::new().bind("variables", columns.clone()).unwrap();
    let RecipeFigure::Matrix(restored) = recipe.build_with(&bindings).unwrap() else {
        panic!("Matrix");
    };
    assert_eq!(
        restored
            .get_numeric_format(NumericTarget::matrix_tick(7))
            .unwrap(),
        Some(&a)
    );
    assert_eq!(
        restored
            .get_numeric_format(NumericTarget::matrix_tick("7"))
            .unwrap(),
        Some(&b)
    );

    let style = formatted
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let reversed = Plot::matrix(columns.iter().rev().cloned().collect())
        .size(1000, 850)
        .apply_style(&style)
        .unwrap();
    assert_eq!(
        reversed
            .get_numeric_format(NumericTarget::matrix_tick(7))
            .unwrap(),
        Some(&a)
    );
    assert_eq!(
        reversed
            .get_numeric_format(NumericTarget::matrix_tick("7"))
            .unwrap(),
        Some(&b)
    );
    let missing = Plot::matrix(vec![columns[0].clone()]);
    assert!(missing.apply_style(&style).is_err());
    let duplicate = Plot::matrix(vec![columns[0].clone(), columns[0].clone()]);
    assert!(duplicate.matrix_tick_format(7, None).is_err());
}

#[test]
fn numeric_targets_and_annotation_visibility_share_the_actual_format_slots() {
    use lichtung_plot::{
        formatting::NumericTarget, output::Format, recipe::PlotRecipeScope, CategoryValues,
    };
    let x = CategoryValues::new("column", ["a", "b"]).unwrap();
    let y = CategoryValues::new("row", ["one", "one"]).unwrap();
    let fill = NumericValues::new("value", [4., 12.]);
    let format = NumericFormat::default().prefix("cell:").unwrap();
    let hidden = Plot::heatmap(x.clone(), y.clone(), fill.clone())
        .size(850, 540)
        .numeric_format(&format, NumericTarget::CELL_VALUE)
        .unwrap();
    let svg = Format::svg().preserve_text(true);
    let hidden_svg = hidden.encode(svg.clone()).unwrap();
    assert!(!String::from_utf8_lossy(&hidden_svg).contains("cell:"));
    let shown = hidden.clone().annotations(true);
    assert!(String::from_utf8_lossy(&shown.encode(svg.clone()).unwrap()).contains("cell:4.00"));
    let default = shown.cell_value_format(None);
    assert!(default
        .get_numeric_format(NumericTarget::CELL_VALUE)
        .unwrap()
        .is_none());

    let bindings = Bindings::new()
        .bind("x", x)
        .unwrap()
        .bind("y", y)
        .unwrap()
        .bind("fill", fill)
        .unwrap();
    let RecipeFigure::Heatmap(restored) =
        hidden.get_recipe().unwrap().build_with(&bindings).unwrap()
    else {
        panic!("Heatmap")
    };
    assert_eq!(
        restored
            .get_numeric_format(NumericTarget::CELL_VALUE)
            .unwrap(),
        Some(&format)
    );
    let style = hidden
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let styled = default.apply_style(&style).unwrap();
    assert_eq!(
        styled
            .get_numeric_format(NumericTarget::CELL_VALUE)
            .unwrap(),
        Some(&format)
    );
    assert_eq!(styled.encode(svg).unwrap(), hidden_svg);
    assert!(styled.numeric_format(None, NumericTarget::X_TICK).is_err());
}

#[test]
fn alpha_guide_formats_retain_raw_values_opacity_and_portable_policies() {
    use lichtung_plot::{
        formatting::{NumericExplanation, NumericTarget},
        guides::{CanvasLegendPolicy, LegendPolicy, LegendPosition},
        output::Format,
        recipe::PlotRecipeScope,
        Canvas,
    };
    let x = NumericValues::new("x", [0., 1., 2.]);
    let y = NumericValues::new("y", [2., 4., 3.]);
    let mass = NumericValues::new("mass", [100., 200., 300.]);
    let alpha = AlphaValues::linear(mass.clone(), (100., 300.), (0.25, 0.75)).unwrap();
    let source = Plot::scatter(x.clone(), y.clone())
        .point_alpha(AlphaEncoding::observations(alpha))
        .unwrap()
        .legend(LegendPolicy::Visible(LegendPosition::Auto))
        .size(1000, 650);
    let format = NumericFormat::default()
        .prefix("mass:")
        .unwrap()
        .explanation(NumericExplanation::text("Input mass (kg)"));
    let formatted = source
        .clone()
        .numeric_format(&format, NumericTarget::POINT_ALPHA_LABEL)
        .unwrap();
    let rendered = formatted.encode(Format::svg().preserve_text(true)).unwrap();
    let text = String::from_utf8_lossy(&rendered);
    assert!(text.contains("mass:100.00") && text.contains("mass:300.00"));
    assert!(text.contains("Input mass (kg)"));
    assert_eq!(source.get_point_alpha(), formatted.get_point_alpha());
    let bindings = Bindings::new()
        .bind("x", x)
        .unwrap()
        .bind("y", y)
        .unwrap()
        .bind("point_alpha", mass)
        .unwrap();
    let RecipeFigure::Scatter(restored) = formatted
        .get_recipe()
        .unwrap()
        .build_with(&bindings)
        .unwrap()
    else {
        panic!("Scatter")
    };
    assert_eq!(
        restored
            .get_numeric_format(NumericTarget::POINT_ALPHA_LABEL)
            .unwrap(),
        Some(&format)
    );

    let style = formatted
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let styled = source.clone().apply_style(&style).unwrap();
    assert_eq!(styled.get_point_alpha(), source.get_point_alpha());
    assert_eq!(
        styled
            .get_numeric_format(NumericTarget::POINT_ALPHA_LABEL)
            .unwrap()
            .unwrap()
            .get_prefix(),
        Some("mass:")
    );
    let shared = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, formatted)
        .unwrap()
        .panel(0, 1, source)
        .unwrap()
        .legend_policy(CanvasLegendPolicy::Shared);
    assert!(shared.preflight().is_err());
}

#[test]
fn column_positions_rebind_to_actual_generated_keys_and_keep_original_supply() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("obs.csv"), "day,B,A\n1,3,2\n2,5,4\n").unwrap();
    std::fs::write(root.join("alpha.csv"), "position,quality\n1,0.25\n2,0.75\n").unwrap();
    let path = root.join("columns.toml");
    std::fs::write(&path,r#"
recipe_version="0.5.0"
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
}

#[test]
fn an_authored_original_key_alias_resolves_only_its_actual_source_display() {
    use lichtung_plot::data::RawKey;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("aliases.toml");
    std::fs::write(&path,r#"
recipe_version="0.5.0"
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
    let rx = restored.data(DataRole::X).unwrap().numeric().unwrap();
    let ry = restored.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!(
        restored.get_labels().resolve(rx.raw_name()).unwrap(),
        "Only first"
    );
    assert_eq!(
        restored.get_labels().resolve(ry.raw_name()).unwrap(),
        "Second source"
    );
}

fn assert_bent_label(plot: &lichtung_plot::Drawing, name: &str) -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementKind, ElementQuery};
    let label = plot.element_ref(ElementQuery::children(&plot.element_ref(name)?))?;
    let snapshot = plot.read_element(&label)?;
    let ElementKind::PathText { guide, .. } = snapshot.get_element().unwrap().kind() else {
        panic!("expected a path label")
    };
    assert!(guide.bend);
    Ok(())
}

#[test]
fn path_text_remeasures_the_selected_part_of_the_rebound_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        elements::{Layer, PathTextCarrier},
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
    assert_bent_label(&plot, "river")?;
    let metrics = plot.render()?.text_metrics(plot.element_ref("river")?)?;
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
            .bend(true)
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
    assert_bent_label(&rebuilt, "names")?;
    let current = rebuilt.element_ref("names")?;
    let frame = rebuilt.render()?;
    assert!(frame
        .text_metrics(current.group(RawKey::from(7)))?
        .is_hidden());
    assert!(!frame.text_metrics(current.group("7"))?.is_hidden());
    Ok(())
}

#[test]
fn full_text_reads_typed_children_and_rejects_competing_sources() -> lichtung_plot::Result<()> {
    use lichtung_plot::TextRun;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("title.toml");
    let read = |title: &str| -> lichtung_plot::Result<Recipe> {
        std::fs::write(&path, format!(
            "recipe_version='0.5.0'\n[plot]\nkind='drawing'\ninput.blank={{}}\nprimary_present=false\ntitle={title}\n"
        ))?;
        Recipe::read(&path)
    };
    let RecipeFigure::Drawing(plot) =
        read(r#"{runs=[{plain="H"},{subscript="2"},{superscript=["+","$x$"]}]}"#)?.build()?
    else {
        panic!("expected drawing")
    };
    assert_eq!(
        plot.get_title(),
        Some(&Text::runs(vec![
            "H".into(),
            TextRun::Subscript("2".into()),
            TextRun::Superscript(TextRun::span(vec!["+".into(), "$x$".into()]).into())
        ]))
    );
    for (bad, expected) in [
        (
            r#"{markup={syntax="mathtext",source="$a$"},runs=[]}"#,
            "expected exactly one",
        ),
        (
            r#"{runs=[{scripts={subscript="2"}}]}"#,
            "scripts require a base",
        ),
        (
            r#"{runs=[{plain="text",display=true}]}"#,
            "display requires a math body",
        ),
        (r#"{math='\bad',alt="hidden error"}"#, "text run [0]"),
    ] {
        let err = read(bad).unwrap_err().to_string();
        assert!(err.contains(expected), "{bad} -> {err}");
    }
    Ok(())
}

#[test]
fn full_prose_rebuilds_current_trees_and_only_live_imports() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        text::{
            FontFamily, FontStack, FontStyle, MathBreaks, MathDirection, MathStyle, TextWeight,
        },
        TextRun, TextRunStyle, TextSyntax, Theme,
    };
    let style = TextRunStyle::default()
        .family(FontStack::new([FontFamily::named("Body")?])?)
        .math_family(FontStack::new([FontFamily::named("Math")?])?)
        .font_style(FontStyle::Italic)
        .weight(TextWeight::Semibold)
        .relative_size(0.8)?
        .color(Color::rgba(1, 2, 3, 0.625)?)
        .offset(-1., 0.5)?
        .language("fr-CA")?
        .underline(false)
        .strikethrough(true)
        .features([("kern", 0), ("kern", 1)])?;
    let formula = TextRun::Math(r"\ratio{1}{2}".into())
        .math_macros([(r"\ratio", r"\frac{#1}{#2}")])?
        .math_style(MathStyle::ScriptScript)
        .math_direction(MathDirection::RightToLeft)
        .math_breaks(MathBreaks::RelationsAndBinary)
        .alt_text("half");
    let xml = Text::from_markup(
        r#"<math display="block"><mi>y</mi></math>"#,
        TextSyntax::Mathml,
    )?
    .math_style(MathStyle::Inline);
    let scripts = TextRun::scripts(TextRun::span(vec![formula, xml.parts()[0].clone()]))
        .left_subscript("a")
        .left_superscript("b")
        .subscript("c")
        .superscript("d")
        .style(style)
        .alt_text("");
    let original = Text::from_markup("Rate\r\n$x$", TextSyntax::Mathtext)?.alt_text("original");
    let current = original
        .clone()
        .replace_run([1], scripts)?
        .style(
            Theme::publication()
                .typography()
                .get_root()
                .get_title()
                .clone(),
        )
        .layout(TextLayout::default());
    let plot = Plot::drawing().title(current).subtitle(original).caption(
        Text::math("a+b")
            .math_style(MathStyle::Display)
            .alt_text("a\r\nb"),
    );
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("prose.toml");
    plot.recipe(&path)?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(&path)?.build()? else {
        panic!("expected drawing")
    };
    assert_eq!(rebuilt.get_title(), plot.get_title());
    assert_eq!(rebuilt.get_subtitle(), plot.get_subtitle());
    assert_eq!(rebuilt.get_caption(), plot.get_caption());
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
point_layers=[{binding="data",x="x",y="y",legend_label={layout={}}}]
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
    plot.recipe(&path)?;
    let output = std::fs::read_to_string(&path)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let legend = &output["plot"]["point_layers"][0]["legend_label"];
    assert!(legend["layout"].as_table_like().unwrap().is_empty());
    assert_eq!(legend.as_table_like().unwrap().len(), 1);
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
