use lichtung_plot::{
    composition::{CompositionPlan, ImageAsset, Placement},
    layout::{Anchor, PaintRole, PanelPath, PlacePoint, RectRef, ReservedSlot},
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
    Canvas, NumericValues, Plot,
};

fn rectangle(width: u32, height: u32, color: &str) -> ImageAsset {
    ImageAsset::from_svg_bytes(format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'><rect width='{width}' height='{height}' fill='{color}'/></svg>"
    ).as_bytes()).unwrap()
}

#[test]
fn native_composition_plan_round_trips_actual_boundary_and_borrowed_slot(
) -> lichtung_plot::Result<()> {
    let day = NumericValues::new("day", [0., 1., 2.]);
    let rain = NumericValues::new("rain", [2., 4., 3.]);
    let plot = Plot::line(day.clone(), rain.clone())
        .size(700, 500)
        .series_key(lichtung_plot::elements::LayerKey::Label(
            lichtung_plot::Text::math("r_1").alt_text("rainfall"),
        ));
    let base = Canvas::grid(1, 2)?
        .panel(0, 0, &plot)?
        .name_panel(0, 0, "overview")?
        .reserve(0, 1, ReservedSlot::at_least(240., 240.)?)?
        .size(1200, 700);
    let original = base.render()?;
    let report = original.layout_report()?;
    let gap = report
        .boundaries()
        .iter()
        .find(|gap| {
            gap.ahead()
                .is_some_and(|next| matches!(next.role(), PaintRole::Primary | PaintRole::Body))
        })
        .unwrap()
        .clone();
    let photo = rectangle(16, 12, "#198264");
    let mark = Placement::at(
        &photo,
        PlacePoint::on(
            RectRef::plot_area(PanelPath::from("overview")),
            Anchor::Center,
        )
        .offset(4., -3.)?,
    )?
    .anchor(Anchor::local(5., 3.)?)
    .at_boundary(gap);
    let inset =
        Placement::in_slot(&plot, 0, 1)?.fit(lichtung_plot::composition::ObjectFit::Contain);
    let plan = CompositionPlan::new(&base, [mark.clone(), inset.clone()])?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("plan.toml");
    plan.recipe(&path)?;
    let bindings = Bindings::new()
        .bind("base_overview_x", &day)?
        .bind("base_overview_y", &rain)?
        .bind("placement_0_asset", &photo)?
        .bind("placement_1_x", &day)?
        .bind("placement_1_y", &rain)?;
    let output = Recipe::read(path)?.composition_with(&bindings)?.compose()?;
    assert_eq!(output.layout_report()?, report);
    let format = Format::svg().preserve_text(true);
    let svg = output.encode(format.clone())?;
    assert_eq!(
        std::str::from_utf8(&svg)
            .unwrap()
            .matches("aria-label=\"rainfall\"")
            .count(),
        2
    );
    assert_eq!(svg, original.compose([mark, inset])?.encode(format)?);
    Ok(())
}

#[test]
fn mixed_documents_adopt_only_the_requested_base_or_placement_dependencies() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mixed.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[bindings.obs]
path="missing.csv"
[bindings.badge]
path="${UNDEFINED_LICHTUNG_PLAN_ASSET}/missing.svg"
[plot]
kind="line"
input.xy={binding="obs",x="day",y="rain"}
[base]
native=true
[[placements]]
asset={binding="badge"}
box={role="plot_area"}
fit="contain"
"#,
    )
    .unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let data = Bindings::new()
        .bind("day", NumericValues::new("day", [0., 1., 2.]))
        .unwrap()
        .bind("rain", NumericValues::new("rain", [2., 3., 4.]))
        .unwrap();
    let photo = rectangle(20, 10, "red");
    let native = recipe.build_with([("obs", &data)]).unwrap();
    assert!(matches!(native, RecipeFigure::Line(_)));
    assert!(recipe.composition_with([("obs", &data)]).is_err());
    assert_eq!(
        recipe.placements_with([("badge", &photo)]).unwrap().len(),
        1
    );
    let supplied = Bindings::new()
        .bind("obs", &data)
        .unwrap()
        .bind("badge", &photo)
        .unwrap();
    let plan = recipe.composition_with(&supplied).unwrap();
    assert!(plan.compose().unwrap().layout_report().is_ok());
    let content = std::fs::read_to_string(&path)
        .unwrap()
        .replace("native=true", "asset={binding=\"badge\"}");
    std::fs::write(&path, content).unwrap();
    let flat = Recipe::read(&path).unwrap();
    assert!(flat
        .composition_with([("badge", &photo)])
        .unwrap()
        .compose()
        .is_err());
    assert!(flat.build_with([("obs", &data)]).is_ok());
}

#[test]
fn a_drawn_base_depends_only_on_its_own_predecessors() -> lichtung_plot::Result<()> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("directed.toml");
    let declaration = r##"recipe_version="0.5.0"
[base.drawn]
source="ink"
selector.name="mark"
[sources.after.drawn]
source="base"
selector.name="unused"
[sources.ink.plot]
kind="drawing"
input.blank={}
primary_present=false
[[sources.ink.plot.added_layers]]
slot=0
name="mark"
elements=[{kind="rect",x=20,y=30,width=50,height=40,transform="figure_px",fill="#008866"}]
"##;
    std::fs::write(&file, declaration)?;
    let recipe = Recipe::read(&file)?;
    recipe.check()?;
    recipe.composition()?.compose()?;

    let cycle = declaration.replace("source=\"ink\"", "source=\"after\"");
    std::fs::write(&file, cycle)?;
    let error = Recipe::read(&file).unwrap_err().to_string();
    assert!(
        error.contains("cycle")
            && error.contains("base.drawn.source")
            && error.contains("sources.after.drawn.source"),
        "{error}"
    );
    Ok(())
}

#[test]
fn cancellation_reaches_composite_sources_and_their_outlines() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        errors::OperationPhase,
        operation::{CancelToken, OperationOptions},
        Error, Text,
    };

    let directory = tempfile::tempdir()?;
    let file = directory.path().join("outline.toml");
    std::fs::write(
        &file,
        r#"recipe_version="0.5.0"
bindings.page={}
sources.formula.base.frozen={binding="page"}
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="path",path={text_outline={source="formula",target="title"}}}]
"#,
    )?;
    let recipe = Recipe::read(&file)?;
    let page = Plot::drawing().title(Text::math(r"\frac{a}{b}")).render()?;
    let inputs = Bindings::new().bind("page", &page)?;
    for at in [OperationPhase::Freeze, OperationPhase::Write] {
        let token = CancelToken::new();
        let options = OperationOptions::default()
            .cancellation(token.clone())
            .with_interrupt_check(move |phase| {
                if phase == at {
                    token.cancel();
                }
                Ok(())
            });
        let result = recipe.build_with_operation(&inputs, &options);
        assert!(matches!(result, Err(Error::Cancelled)), "{at:?}");
    }
    let rebuilt = recipe.build_with(&inputs)?;
    assert!(rebuilt.get_recipe()?.bindings().is_empty());
    Ok(())
}

#[test]
fn nested_outline_links_are_checked_before_opening_inputs() -> lichtung_plot::Result<()> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("nested.toml");
    let declaration = r#"recipe_version="0.5.0"
[bindings.xy]
path="missing.csv"
[canvas]
rows=1
columns=1
[[canvas.panels]]
row=0
column=0
[canvas.panels.plot]
kind="scatter"
input.xy={binding="xy",x="x",y="y"}
point_shape_override={path={text_outline={source="symbol",target="subtitle"}}}
[base]
native=true
[sources.symbol.plot]
kind="drawing"
input.blank={}
primary_present=false
subtitle="S"
[[sources.symbol.plot.added_layers]]
slot=0
elements=[{kind="path",transform="figure_px",path={text_outline={source="guide",target="title"}}}]
[sources.guide.plot]
kind="drawing"
input.blank={}
primary_present=false
title="G"
"#;
    std::fs::write(&file, declaration)?;
    let mut recipe = Recipe::read(&file)?;
    recipe.rename_binding("xy", "values")?;
    recipe.write(&file)?;
    let recipe = Recipe::read(&file)?;
    let error = recipe.style().unwrap_err().to_string();
    assert!(
        error.contains("point_shape_override.path") && error.contains("symbol"),
        "{error}"
    );
    let data = Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [1., 2.]))?;
    let RecipeFigure::Canvas(canvas) = recipe.build_with([("values", &data)])? else {
        panic!()
    };
    canvas.render()?;

    let path = "sources.symbol.plot.added_layers[0].elements[0].path.text_outline.source";
    let (prefix, _) = declaration.split_once("[sources.guide.plot]").unwrap();
    std::fs::write(&file, prefix)?;
    let error = Recipe::read(&file).unwrap_err().to_string();
    assert!(error.contains("guide") && error.contains(path), "{error}");
    std::fs::write(
        &file,
        format!("{prefix}[sources.guide.drawn]\nsource='base'\nselector.name='ink'\n"),
    )?;
    let error = Recipe::read(&file).unwrap_err().to_string();
    for site in [
        "cycle",
        path,
        "sources.guide.drawn.source",
        "canvas.panels[0].plot.point_shape_override.path.text_outline.source",
    ] {
        assert!(error.contains(site), "{error}");
    }
    Ok(())
}

fn svg_box_attr(rect: lichtung_plot::layout::Rect) -> String {
    format!(
        "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
        rect.left(),
        rect.top(),
        rect.width(),
        rect.height()
    )
}

fn assert_free_slot_recipe_round_trips(
    directory: &std::path::Path,
    base_output: &lichtung_plot::Output,
    gold: &ImageAsset,
    root_rect: lichtung_plot::layout::Rect,
    named: (&PanelPath, lichtung_plot::layout::Rect),
    unnamed: (&PanelPath, lichtung_plot::layout::Rect),
) -> lichtung_plot::Result<()> {
    for (idx, (free_owner, expected_rect)) in [named, unnamed].into_iter().enumerate() {
        let single_path = directory.join(format!("free_slot_{idx}.toml"));
        Placement::in_slot(gold, 0, 1)?
            .slot_owner(free_owner)?
            .fit(lichtung_plot::composition::ObjectFit::Fill)
            .recipe(&single_path)?;
        let single_bindings = Bindings::new().bind("placement_0_asset", gold)?;
        let restored = Recipe::read(&single_path)?.placements_with(&single_bindings)?;
        let single_bytes = base_output
            .compose(restored)?
            .encode(Format::svg().preserve_text(true))?;
        let single_svg = std::str::from_utf8(&single_bytes).unwrap();
        assert!(single_svg.contains(&svg_box_attr(expected_rect)));
        assert!(!single_svg.contains(&svg_box_attr(root_rect)));
    }
    let bad_free_path = directory.join("bad_free_slot.toml");
    std::fs::write(
        &bad_free_path,
        "recipe_version = \"0.5.0\"\n[bindings.gold]\n[[placements]]\nslot = { role = \"slot\", row = 0, column = 1, owner = [{ free_panel = 99 }] }\nasset = { binding = \"gold\" }\n",
    )?;
    let bad_bindings = Bindings::new().bind("gold", gold)?;
    let bad_items = Recipe::read(&bad_free_path)?.placements_with(&bad_bindings)?;
    assert!(base_output.compose(bad_items).is_err());

    for (idx, owner_toml) in ["\"results\"", "[{ free_panel = 0 }]"]
        .into_iter()
        .enumerate()
    {
        let canvas_file = directory.join(format!("canvas_nested_slot_{idx}.toml"));
        std::fs::write(
            &canvas_file,
            format!(
                "recipe_version = \"0.5.0\"\n[canvas]\nrows = 1\ncolumns = 2\n[[canvas.panels]]\nrow = 0\ncolumn = 1\nreserve = {{ min_width = 100, min_height = 80 }}\n[[canvas.panels]]\nslot = {{ role = \"slot\", row = 0, column = 1, owner = {owner_toml} }}\ntext = {{ title = \"Bad\", body = \"Must reject\" }}\n"
            ),
        )?;
        assert!(Recipe::read(&canvas_file).is_err());
    }
    Ok(())
}

fn build_nested_slot_recipe_base(
) -> lichtung_plot::Result<(lichtung_plot::Output, PanelPath, PanelPath)> {
    use lichtung_plot::layout::LayoutRect;

    let plot = Plot::line(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [1., 3., 2.]),
    );
    let results = Canvas::grid(2, 2)?.panel(0, 0, &plot)?.reserve(
        0,
        1,
        ReservedSlot::at_least(120., 160.)?.span(2, 1)?,
    )?;
    let left_branch = Canvas::grid(1, 1)?
        .subgrid(0, 0, &results)?
        .name_panel(0, 0, "results")?;
    let base_canvas = Canvas::grid(2, 2)?
        .subgrid(0, 0, &results)?
        .name_panel(0, 0, "results")?
        .reserve(0, 1, ReservedSlot::at_least(120., 80.)?)?
        .subgrid(1, 0, left_branch)?
        .name_panel(1, 0, "left")?
        .panel_at(
            &results,
            ("named_free", LayoutRect::fraction(0.52, 0.04, 0.44, 0.44)?),
        )?
        .panel_at(&results, LayoutRect::fraction(0.52, 0.52, 0.44, 0.44)?)?
        .size(960, 720);
    let named_free = base_canvas.free_panels()[0].path().clone();
    let unnamed_free = base_canvas.free_panels()[1].path().clone();
    Ok((base_canvas.render()?, named_free, unnamed_free))
}

#[test]
fn nested_slot_owner_recipes_round_trip_and_never_fall_back_to_root() -> lichtung_plot::Result<()> {
    let (base_output, named_free_path, unnamed_free_path) = build_nested_slot_recipe_base()?;
    let report = base_output.layout_report()?;
    let root_rect = report.rect(&RectRef::slot(0, 1))?;
    let results_rect = report.rect(&RectRef::slot(0, 1).slot_owner("results")?)?;
    let nested_owner = PanelPath::from("left").panel_named("results");
    let nested_rect = report.rect(&RectRef::slot(0, 1).slot_owner(&nested_owner)?)?;
    let named_free_rect = report.rect(&RectRef::slot(0, 1).slot_owner(&named_free_path)?)?;
    let unnamed_free_rect = report.rect(&RectRef::slot(0, 1).slot_owner(&unnamed_free_path)?)?;
    assert_ne!(results_rect, root_rect);
    assert_ne!(nested_rect, results_rect);
    assert_ne!(named_free_rect, unnamed_free_rect);

    let (red, green, blue, gold) = (
        rectangle(16, 12, "#CC2222"),
        rectangle(16, 12, "#228833"),
        rectangle(16, 12, "#2244CC"),
        rectangle(16, 12, "#CC9900"),
    );
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("nested_slots.toml");
    std::fs::write(
        &file,
        "recipe_version = \"0.5.0\"\n\
         [bindings.base_out]\n[bindings.red]\n[bindings.green]\n[bindings.blue]\n[bindings.gold]\n\
         [base]\nfrozen = { binding = \"base_out\" }\n\
         [[placements]]\nslot = [0, 1]\nasset = { binding = \"red\" }\nfit = \"fill\"\n\
         [[placements]]\nslot = { role = \"slot\", row = 0, column = 1, owner = \"results\" }\nasset = { binding = \"green\" }\nfit = \"fill\"\n\
         [[placements]]\nslot = { role = \"slot\", row = 0, column = 1, owner = [{ panel = \"left\" }, { panel = \"results\" }] }\nasset = { binding = \"blue\" }\nfit = \"fill\"\n\
         [[placements]]\nslot = { role = \"slot\", row = 0, column = 1, owner = [{ free_panel = 1 }] }\nasset = { binding = \"gold\" }\nfit = \"fill\"\n",
    )?;
    let bindings = Bindings::new()
        .bind("base_out", &base_output)?
        .bind("red", &red)?
        .bind("green", &green)?
        .bind("blue", &blue)?
        .bind("gold", &gold)?;
    let captured_path = directory.path().join("roundtrip.toml");
    Recipe::read(&file)?
        .composition_with(&bindings)?
        .recipe(&captured_path)?;
    let doc: toml_edit::DocumentMut = std::fs::read_to_string(&captured_path)?
        .parse()
        .expect("captured TOML");
    assert!(doc["placements"][0]["box"].get("owner").is_none());
    assert_eq!(
        doc["placements"][1]["box"]["owner"].as_str(),
        Some("results")
    );
    assert_eq!(
        doc["placements"][2]["box"]["owner"]
            .as_array()
            .map(toml_edit::Array::len),
        Some(2)
    );
    assert_eq!(
        doc["placements"][3]["box"]["owner"][0]["free_panel"].as_integer(),
        Some(1)
    );

    assert_free_slot_recipe_round_trips(
        directory.path(),
        &base_output,
        &gold,
        root_rect,
        (&named_free_path, named_free_rect),
        (&unnamed_free_path, unnamed_free_rect),
    )?;

    let fit_fill = lichtung_plot::composition::ObjectFit::Fill;
    let direct = base_output.compose([
        Placement::in_slot(&red, 0, 1)?.fit(fit_fill),
        Placement::in_slot(&green, 0, 1)?
            .slot_owner("results")?
            .fit(fit_fill),
        Placement::in_slot(&blue, 0, 1)?
            .slot_owner(&nested_owner)?
            .fit(fit_fill),
        Placement::in_slot(&gold, 0, 1)?
            .slot_owner(&unnamed_free_path)?
            .fit(fit_fill),
    ])?;
    let format = Format::svg().preserve_text(true);
    let direct_svg = direct.encode(format.clone())?;
    let rebuilt = Recipe::read(&captured_path)?
        .composition_with(&bindings)?
        .compose()?;
    assert_eq!(rebuilt.encode(format)?, direct_svg);
    let direct_text = std::str::from_utf8(&direct_svg).unwrap();
    for rect in [root_rect, results_rect, nested_rect, unnamed_free_rect] {
        assert!(direct_text.contains(&svg_box_attr(rect)));
    }
    Ok(())
}
