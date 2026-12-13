use lichtung_plot::{
    composition::{ComposeOptions, CompositionPlan, ImageAsset, Placement},
    layout::{Anchor, BoxTarget, PaintRole, PanelPath, PlacePoint, RectRef, ReservedSlot},
    output::{Format, PngSizing},
    recipe::{Bindings, Recipe, RecipeDocument, RecipeFigure},
    Canvas, NumericValues, Plot,
};

fn rectangle(width: u32, height: u32, color: &str) -> ImageAsset {
    ImageAsset::from_svg_bytes(format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'><rect width='{width}' height='{height}' fill='{color}'/></svg>"
    ).as_bytes()).unwrap()
}

#[test]
fn native_placement_bindings_accept_rich_panel_and_canvas_text() -> lichtung_plot::Result<()> {
    use lichtung_plot::{layout::TextPanel, Text};

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("placement.toml");
    std::fs::write(
        &path,
        r#"recipe_version="0.5.0"
[bindings.item]
[[placements]]
native={binding="item"}
box={role="plot_area"}
"#,
    )?;
    let recipe = Recipe::read(&path)?;
    let panel = TextPanel::new("Title", Text::new("Body").alt_text("details"))?;
    assert_eq!(recipe.placements_with([("item", &panel)])?.len(), 1);
    let canvas = Canvas::grid(1, 1)?
        .panel(0, 0, panel)?
        .row_title(0, Text::math("1"))?;
    assert_eq!(recipe.placements_with([("item", &canvas)])?.len(), 1);
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compare the actual native base, semantic paint cut and independent placement dependencies"
)]
fn native_composition_plan_round_trips_actual_boundary_and_borrowed_slot() {
    let day = NumericValues::new("day", [0., 1., 2.]);
    let rain = NumericValues::new("rain", [2., 4., 3.]);
    let plot = Plot::line(day.clone(), rain.clone())
        .size(700, 500)
        .series_key(lichtung_plot::elements::LayerKey::Label(
            lichtung_plot::Text::math("r_1").alt_text("rainfall"),
        ));
    let base = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, &plot)
        .unwrap()
        .name_panel(0, 0, "overview")
        .unwrap()
        .reserve(0, 1, ReservedSlot::at_least(240., 240.).unwrap())
        .unwrap()
        .size(1200, 700);
    let report = base.layout_report().unwrap();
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
        .offset(4., -3.)
        .unwrap(),
    )
    .unwrap()
    .anchor(Anchor::local(5., 3.).unwrap())
    .at_boundary(gap);
    let inset = Placement::boxed(
        &plot,
        BoxTarget::corners(
            PlacePoint::on(RectRef::slot(0, 1), Anchor::TopLeft),
            PlacePoint::axes(
                RectRef::slot(0, 1).x(1.).unwrap(),
                RectRef::slot(0, 1).y(1.).unwrap(),
            )
            .unwrap(),
        ),
    )
    .unwrap()
    .fit(lichtung_plot::composition::ObjectFit::Contain);
    let plan = CompositionPlan::new(&base, [mark, inset]).unwrap();
    let expected = plan.compose().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.toml");
    let recipe = plan.recipe(&path).unwrap();
    let names = recipe
        .bindings()
        .iter()
        .map(lichtung_plot::recipe::BindingInfo::name)
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "base_overview_x",
            "base_overview_y",
            "placement_0_asset",
            "placement_1_x",
            "placement_1_y"
        ]
    );
    let bindings = Bindings::new()
        .bind("base_overview_x", &day)
        .unwrap()
        .bind("base_overview_y", &rain)
        .unwrap()
        .bind("placement_0_asset", &photo)
        .unwrap()
        .bind("placement_1_x", &day)
        .unwrap()
        .bind("placement_1_y", &rain)
        .unwrap();
    let restored = Recipe::read(path).unwrap();
    restored.check_with(&bindings).unwrap();
    assert!(restored.build_with(&bindings).is_err());
    let RecipeDocument::Composition(built) = restored.build_document_with(&bindings).unwrap()
    else {
        panic!("composition")
    };
    let output = built.compose().unwrap();
    let svg = output.encode(Format::svg().preserve_text(true)).unwrap();
    assert_eq!(
        std::str::from_utf8(&svg)
            .unwrap()
            .matches("aria-label=\"rainfall\"")
            .count(),
        2
    );
    assert_eq!(
        output.layout_report().unwrap(),
        expected.layout_report().unwrap()
    );
    assert_eq!(
        output.default_png_sizing(),
        lichtung_plot::output::PngOptions::default().sizing
    );
    assert_eq!(
        output.encode(Format::svg()).unwrap(),
        expected.encode(Format::svg()).unwrap()
    );
    let just_items = Bindings::new()
        .bind("placement_0_asset", &photo)
        .unwrap()
        .bind("placement_1_x", &day)
        .unwrap()
        .bind("placement_1_y", &rain)
        .unwrap();
    assert_eq!(restored.placements_with(&just_items).unwrap().len(), 2);
}

#[test]
fn chained_composition_recipe_preserves_first_origin_and_previous_clip() {
    let base = rectangle(100, 60, "white");
    let red = rectangle(20, 10, "red");
    let green = rectangle(8, 8, "green");
    let expand = ComposeOptions {
        expand_canvas: true,
    };
    let first = Placement::at(&red, (-10., 0.)).unwrap();
    let second = Placement::boxed(&red, (-20., -10., 20., 10.)).unwrap();
    let last = Placement::at(&green, (0., 0.)).unwrap();
    let expected = base
        .compose([first.clone()])
        .unwrap()
        .compose_with_options([second.clone()], expand)
        .unwrap()
        .compose([last.clone()])
        .unwrap();
    let plan = CompositionPlan::new(&base, [first])
        .unwrap()
        .then_with_options([second], expand)
        .unwrap()
        .then([last])
        .unwrap();
    let recipe = plan.get_recipe().unwrap();
    let bindings = Bindings::new()
        .bind("base_asset", &base)
        .unwrap()
        .bind("step_0_placement_0_asset", &red)
        .unwrap()
        .bind("step_1_placement_0_asset", &red)
        .unwrap()
        .bind("step_2_placement_0_asset", &green)
        .unwrap();
    assert!(recipe.placements_with(&bindings).is_err());
    let actual = recipe
        .composition_with(&bindings)
        .unwrap()
        .compose()
        .unwrap();
    assert_eq!((actual.width(), actual.height()), (120., 70.));
    assert_eq!(actual.base_origin_in_output(), (20., 10.));
    assert_eq!(actual.default_png_sizing(), PngSizing::Source);
    assert!(actual.layout_report().is_err());
    assert_eq!(
        actual.encode(Format::png()).unwrap(),
        expected.encode(Format::png()).unwrap()
    );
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
    recipe.check_with(&supplied).unwrap();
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
fn placement_only_and_relative_plan_assets_keep_declared_local_path_bases() {
    let directory = tempfile::tempdir().unwrap();
    let paper = directory.path().join("paper");
    let other = directory.path().join("other");
    std::fs::create_dir_all(&paper).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let path = paper.join("plan.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[base]
asset="base.svg"
[composition]
steps=[
  {placements=[{asset="stamp.svg",at=[4,6]}]},
  {expand_canvas=true,placements=[{asset="stamp.svg",at=[-20,-10]}]},
]
"#,
    )
    .unwrap();
    let recipe = Recipe::read(path).unwrap();
    let copy = other.join("plan.toml");
    recipe.write(&copy).unwrap();
    let svg = |w, h| {
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='red'/></svg>")
    };
    std::fs::write(paper.join("base.svg"), svg(100, 60)).unwrap();
    std::fs::write(paper.join("stamp.svg"), svg(20, 10)).unwrap();
    let restored = Recipe::read(copy).unwrap();
    let output = restored.composition().unwrap().compose().unwrap();
    assert_eq!(output.base_origin_in_output(), (20., 10.));

    let item = Placement::at(paper.join("stamp.svg"), (4., 6.)).unwrap();
    let recipe = item.get_recipe().unwrap();
    assert!(recipe.bindings().is_empty());
    let items = recipe.placements().unwrap();
    let base = ImageAsset::from_path(paper.join("base.svg")).unwrap();
    assert_eq!(
        base.compose(items).unwrap().encode(Format::svg()).unwrap(),
        base.compose([item]).unwrap().encode(Format::svg()).unwrap()
    );
}

#[test]
fn composition_recipe_admits_the_actual_frozen_base_type_and_rejects_conflicting_steps() {
    let frozen = Plot::line(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 4., 3.]),
    )
    .size(600, 400)
    .render()
    .unwrap();
    let marker = rectangle(10, 10, "red");
    let plan = CompositionPlan::new(&frozen, [Placement::at(&marker, (4., 6.)).unwrap()]).unwrap();
    let recipe = plan.get_recipe().unwrap();
    let supplied = Bindings::new()
        .bind("base_frozen", &frozen)
        .unwrap()
        .bind("placement_0_asset", &marker)
        .unwrap();
    let rebuilt = recipe
        .composition_with(&supplied)
        .unwrap()
        .compose()
        .unwrap();
    assert_eq!(
        rebuilt.encode(Format::svg()).unwrap(),
        plan.compose().unwrap().encode(Format::svg()).unwrap()
    );
    let wrong = Bindings::new()
        .bind("base_frozen", &marker)
        .unwrap()
        .bind("placement_0_asset", &marker)
        .unwrap();
    assert!(recipe.composition_with(&wrong).is_err());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("bad.toml");
    for text in [
        r#"recipe_version="0.5.0"
[base]
native=true
"#,
        r#"recipe_version="0.5.0"
placements=[]
[base]
asset="missing.svg"
[composition]
steps=[{placements=[]}]
"#,
    ] {
        std::fs::write(&path, text).unwrap();
        assert!(Recipe::read(&path).is_err());
    }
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
        Error, Text, TextTarget,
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
    assert!(!page.text_outline(TextTarget::title())?.is_empty());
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
