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
recipe_version="0.7.0"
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
    let spec = lichtung_plot::output::PublicationSpec::custom(89.)
        .unwrap()
        .without_sampling();
    let options = lichtung_plot::operation::OperationOptions::default();
    assert!(recipe
        .publication_reports(spec, [("badge", &photo)], &options)
        .is_err());
    let plan = recipe.composition_with(&supplied).unwrap();
    assert_eq!(
        recipe
            .publication_reports(spec, &supplied, &options)
            .unwrap()[0]
            .1,
        plan.compose()
            .unwrap()
            .output()
            .publication_report(spec)
            .unwrap()
    );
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
    let content = std::fs::read_to_string(&path).unwrap();
    let independent = content.split("[[placements]]").next().unwrap();
    std::fs::write(&path, independent).unwrap();
    let recipe = Recipe::read(&path).unwrap();
    assert!(recipe.check_with([("badge", &photo)]).is_err());
    let reports = recipe
        .publication_reports(spec, [("badge", &photo)], &options)
        .unwrap();
    assert!((reports[0].1.final_height_mm() - 44.5).abs() < 1e-10);
}

#[test]
fn a_drawn_base_depends_only_on_its_own_predecessors() -> lichtung_plot::Result<()> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("directed.toml");
    let declaration = r##"recipe_version="0.7.0"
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
        r#"recipe_version="0.7.0"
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
    let declaration = r#"recipe_version="0.7.0"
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

#[test]
fn nested_slot_owner_and_free_panel_recipe_round_trip() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::LayoutRect;
    let sub = Canvas::grid(2, 2)?.reserve(0, 1, ReservedSlot::at_least(80., 120.)?.span(2, 1)?)?;
    let base = Canvas::grid(1, 2)?
        .subgrid(0, 0, &sub)?
        .name_panel(0, 0, "results")?
        .reserve(0, 1, ReservedSlot::at_least(80., 60.)?)?
        .panel_at(&sub, LayoutRect::fraction(0.55, 0.05, 0.4, 0.9)?)?
        .size(640, 320);
    let free = base.free_panels()[0].path().clone();
    let out = base.render()?;
    let badge = rectangle(12, 12, "#228833");
    let dir = tempfile::tempdir()?;

    // Canonical PanelStep::Free round-trips via Placement::get_recipe without losing owner.
    let free_item = Placement::in_slot(&badge, 0, 1)?.slot_owner(&free)?;
    let one = Bindings::new().bind("placement_0_asset", &badge)?;
    let restored_free = free_item.get_recipe()?.placements_with(&one)?.remove(0);

    // The frozen base exposes the root, named and free-panel reservations.
    let plan = dir.path().join("slots.toml");
    std::fs::write(
        &plan,
        "recipe_version=\"0.7.0\"\n[bindings.b]\n[bindings.a]\n[base]\nfrozen={binding=\"b\"}\n\
         [[placements]]\nslot=[0,1]\nasset={binding=\"a\"}\n\
         [[placements]]\nslot={role=\"slot\",row=0,column=1,owner=\"results\"}\nasset={binding=\"a\"}\n\
         [[placements]]\nslot={role=\"slot\",row=0,column=1,owner=[{free_panel=0}]}\nasset={binding=\"a\"}\n",
    )?;
    let bind = Bindings::new().bind("b", &out)?.bind("a", &badge)?;
    let rt = Recipe::read(&plan)?.composition_with(&bind)?.get_recipe()?;
    let got = rt.composition_with(&bind)?.compose()?;
    let direct = out.compose([
        Placement::in_slot(&badge, 0, 1)?,
        Placement::in_slot(&badge, 0, 1)?.slot_owner("results")?,
        restored_free,
    ])?;
    assert_eq!(got.encode(Format::svg())?, direct.encode(Format::svg())?);

    // In an editable Canvas the nested slot belongs to a child blueprint.
    // The same cell in the parent is an ordinary hole.
    let nested = Canvas::grid(1, 2)?
        .size(800, 440)
        .subgrid(0, 0, &sub)?
        .name_panel(0, 0, "results")?
        .panel_placement(
            Placement::in_slot(lichtung_plot::Text::new("child"), 0, 1)?.slot_owner("results")?,
        )?;
    let RecipeFigure::Canvas(copy) = nested.get_recipe()?.build()? else {
        panic!("expected Canvas")
    };
    assert_eq!(
        nested.render()?.encode(Format::svg())?,
        copy.render()?.encode(Format::svg())?
    );

    let bad = dir.path().join("bad.toml");
    std::fs::write(
        &bad,
        "recipe_version=\"0.7.0\"\n[canvas]\nrows=1\ncolumns=2\n\
         panels=[{row=0,column=1,reserve={min_width=80,min_height=60}},\
         {slot={role=\"slot\",row=0,column=1,owner=\"results\"},text={body=\"No\"}}]\n",
    )?;
    assert!(Recipe::read(&bad).is_err());
    Ok(())
}

#[test]
fn connector_placement_owns_both_targets_and_only_borrows_the_paint_gap(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::CurveShape,
        style::{ArrowEnds, ArrowHead, ArrowStyle, LineCap, LinePattern, Stroke},
        Color, Element,
    };
    let base = Plot::line(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    )
    .render()?;
    let gap = base
        .layout_report()?
        .boundaries()
        .iter()
        .find(|gap| {
            gap.ahead()
                .is_some_and(|next| matches!(next.role(), PaintRole::Primary | PaintRole::Body))
        })
        .unwrap()
        .clone();
    let link = Element::connector(
        PlacePoint::project((0.2, 0.8))?.offset(2., -3.)?,
        PlacePoint::on(RectRef::plot_area(PanelPath::root()), Anchor::Center),
    )?
    .name("slope")?
    .shrink_px(3., 7.)?
    .with_curve(CurveShape::new(-0.3, 60., 3)?.inflect(true))?
    .stroke(
        Stroke::new(Color::rgb(35, 82, 177), 2.)?
            .cap(LineCap::Round)
            .pattern(LinePattern::Dashed),
    )
    .arrow(ArrowStyle::new(ArrowHead::Open, ArrowEnds::Both, 9., 4.)?);
    let mark = Placement::connector(link.clone())?.at_boundary(gap);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("link.toml");
    mark.recipe(&file)?;
    let recipe = Recipe::read(file)?;
    assert!(recipe.bindings().is_empty());
    let placements = recipe.placements()?;
    let restored = placements[0].get_connector().unwrap();
    assert_eq!(restored.get_name(), Some("slope"));
    assert_eq!(restored.get_connector(), link.get_connector());
    assert_eq!(restored.get_stroke(), link.get_stroke());
    assert_eq!(restored.get_arrow(), link.get_arrow());
    assert_eq!(
        base.compose(placements)?.encode(Format::svg())?,
        base.compose([mark])?.encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn connector_placement_refuses_a_second_source_or_target_even_when_disabled(
) -> lichtung_plot::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("link.toml");
    let declaration = r#"recipe_version="0.7.0"
[[placements]]
connector={start=[10,20],end={project=[1,2],panel="B"}}
"#;
    std::fs::write(&file, declaration)?;
    let link = Recipe::read(&file)?.placements()?.remove(0);
    assert_eq!(
        link.get_connector().unwrap().get_connector().unwrap().end,
        PlacePoint::project((1., 2.))?.panel(PanelPath::from("B"))?
    );
    for extra in ["asset=\"badge.svg\"", "at=[0,0]", "fit=false"] {
        std::fs::write(&file, format!("{declaration}{extra}"))?;
        let error = Recipe::read(&file).err().unwrap().to_string();
        assert!(
            error.contains("connector") && error.contains(extra.split('=').next().unwrap()),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn free_canvas_replays_named_placements_in_paint_order_with_sparse_addresses(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{PanelOrder, PanelPlacement},
        Text,
    };
    let note =
        |name: &str, x: f64| PanelPlacement::named(name, Placement::at(Text::new(name), (x, 40.))?);
    let mut source = Canvas::free()
        .size(500, 350)
        .panel_placement(note("kept", 20.)?)?
        .panel_placement(note("gone", 50.)?)?
        .panel_placement(note("front", 80.)?)?
        .remove_free_panels(["gone"])?
        .move_free_panels(["front"], PanelOrder::Below)?;
    let RecipeFigure::Canvas(mut copy) = source.get_recipe()?.build()? else {
        panic!("expected Canvas")
    };
    assert_eq!(copy.free_panels(), source.free_panels());
    assert_eq!(
        copy.free_panel_path("front"),
        source.free_panel_path("front")
    );
    assert_eq!(
        copy.render()?.encode(Format::svg())?,
        source.render()?.encode(Format::svg())?
    );
    assert_eq!(
        copy.place_panel_placement(note("new", 140.)?)?,
        source.place_panel_placement(note("new", 140.)?)?
    );
    Ok(())
}

#[test]
fn local_element_definition_rebuilds_grid_and_placement_without_native_inputs(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::ElementQuery, Element};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("arrow.toml");
    std::fs::write(
        &path,
        r##"
recipe_version="0.7.0"
[definitions.arrow.element]
kind="group"
space="local_css_px"
viewport=[0,0,20,10]
children=[
 {kind="rect",box=[0,4,12,2],fill="#17324D"},
 {kind="path",points=[[12,0],[20,5],[12,10]],closed=true,fill="#17324D"},
]
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,use="arrow"}]
[base]
native=true
[[placements]]
use="arrow"
at=[80,50]
anchor={local=[20,5]}
"##,
    )?;
    let recipe = Recipe::read(&path)?;
    let RecipeFigure::Canvas(grid) = recipe.build()? else {
        panic!("expected canvas")
    };
    let root = grid.element_ref(ElementQuery::root())?;
    assert!(root.layer_slot().is_none());
    let arrow = grid.read_element(&root)?;
    let group = arrow.get_element().unwrap();
    assert_eq!(
        group.get_viewport(),
        Some(lichtung_plot::layout::Rect::new(0., 0., 20., 10.)?)
    );
    assert!(group.get_elements().unwrap()[1]
        .get_path()
        .unwrap()
        .has_closed_contour());
    let expected = grid
        .render()?
        .compose([Placement::at(&arrow, (80., 50.))?.anchor(Anchor::local(20., 5.)?)])?;
    let recaptured = recipe.composition()?.recipe(&path)?;
    assert!(recaptured.bindings().is_empty());
    let plan = Recipe::read(&path)?.composition()?;
    assert_eq!(
        plan.compose()?.encode(Format::svg())?,
        expected.encode(Format::svg())?
    );

    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.model]
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,native={binding="model"}}]
[base]
native=true
[[placements]]
native={binding="model"}
at=[80,50]
"#,
    )?;
    let bound = Recipe::read(path)?
        .composition_with([("model", group)])?
        .get_recipe()?;
    assert_eq!(bound.bindings().len(), 1);
    assert_eq!(bound.bindings()[0].name(), "model");
    assert_eq!(bound.bindings()[0].requirements().len(), 2);
    assert!(bound.composition().is_err());
    bound
        .composition_with([("model", Element::text("new label"))])?
        .compose()?;
    Ok(())
}

#[test]
fn local_element_callbacks_report_the_actual_child_without_running() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{CustomElementCallback, CustomElementScope},
        Element,
    };
    let callback = Element::custom(
        CustomElementScope::Group,
        CustomElementCallback::new(|_| panic!("capture invoked callback")),
    );
    let group = Element::group([Element::text("key"), callback]);
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, &group)?;
    let error = canvas.get_recipe().unwrap_err().to_string();
    assert!(
        error.contains("canvas.panels[0].element.children[1]") && error.contains("callback"),
        "{error}"
    );
    let layer = lichtung_plot::Layer::new([group.clone()]);
    let error = Canvas::grid(1, 1)?
        .panel(0, 0, layer)?
        .get_recipe()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("canvas.panels[0].layer.elements[0].children[1]"),
        "{error}"
    );
    let item = Placement::at(group, (0., 0.))?;
    let error = item.get_recipe().unwrap_err().to_string();
    assert!(
        error.contains("placements[0].element.children[1]") && error.contains("callback"),
        "{error}"
    );
    Ok(())
}

#[test]
fn local_element_layout_round_trips_nested_flow_and_rejects_programs() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        layout::{
            BadgeLayout, ComponentIntrinsicContext, ComponentLayout, ComponentMeasureContext,
            ComponentOutcome, Constraints, Requirements,
        },
        Element,
    };
    struct Callback;
    impl ComponentLayout for Callback {
        fn intrinsic(
            &self,
            _: &mut ComponentIntrinsicContext<'_>,
        ) -> lichtung_plot::Result<Requirements> {
            panic!("capture measured the group")
        }
        fn measure(
            &self,
            _: &mut ComponentMeasureContext<'_>,
            _: Constraints,
        ) -> lichtung_plot::Result<ComponentOutcome> {
            panic!("capture measured the group")
        }
    }

    let badge = Element::group([Element::text("key"), Element::rect(0., 0., 18., 8.)?]);
    let nest = |child| Element::group([Element::text("Title"), child]).layout(BadgeLayout);
    let custom = nest(badge.clone().layout(Callback)?)?;
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, &custom)?;
    let error = canvas.get_recipe().unwrap_err().to_string();
    assert!(
        error.contains("canvas.panels[0].element.children[1].layout") && error.contains("callback"),
        "{error}"
    );

    let responsive = nest(badge.layout(BadgeLayout)?)?;
    let plan = CompositionPlan::new(&responsive, [Placement::at(&responsive, (8., 6.))?])?;
    let recipe = plan.get_recipe()?;
    assert!(recipe.bindings().is_empty());
    assert_eq!(
        recipe.composition()?.compose()?.encode(Format::svg())?,
        plan.compose()?.encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn layer_definition_maps_inputs_for_grid_and_plan() -> lichtung_plot::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("layer.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.a]
[bindings.b]
[definitions.track.layer]
elements=[{kind="point",fill={kind="tile",size=[8,8],asset="dot.svg"}}]
x={binding="a"}
y={binding="b"}
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,use="track"}]
[base]
native=true
[[placements]]
use="track"
binding_map={a="b",b="a"}
box=[40,50,260,200]
"#,
    )?;
    let a = NumericValues::new("a", [0., 1., 2.]);
    let b = NumericValues::new("b", [1., 3., 1.]);
    let declaration = Recipe::read(&path)?;
    std::fs::write(dir.path().join("dot.svg"),br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><circle cx="4" cy="4" r="3"/></svg>"#)?;
    let plan = declaration.composition_with([("a", &a), ("b", &b)])?;
    let full = plan.recipe(&path)?;
    let mut inputs = Bindings::new();
    for binding in full.bindings() {
        let role = binding.requirements()[0].role();
        assert!(role.contains(".layer."), "{role}");
        let first = (role.rsplit('.').next() == Some("x")) != role.contains("placements[0]");
        inputs = inputs.bind(binding.name(), if first { &a } else { &b })?;
    }
    let replay = Recipe::read(&path)?.composition_with(&inputs)?;
    assert_eq!(
        plan.compose()?.encode(Format::svg())?,
        replay.compose()?.encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn plot_component_definitions_keep_rail_and_float_roles_across_connectors(
) -> lichtung_plot::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("components.toml");
    std::fs::write(
        &path,
        r##"
recipe_version="0.7.0"
[definitions.dot.element]
kind="rect"
box=[0,0,9,8]
fill="#993344"
[plot]
kind="drawing"
input.blank={}
primary_present=false
components=[
  {side="left",gap=7,use="dot"},
  {placement={use="dot",at=[100,120]}},
]
"##,
    )?;
    let RecipeFigure::Drawing(plot) = Recipe::read(path)?.build()? else {
        panic!()
    };
    let plot = plot
        .add_connector(lichtung_plot::Element::connector(
            PlacePoint::xy(3., 4.)?,
            PlacePoint::xy(30., 40.)?,
        )?)?
        .component(Placement::at(
            lichtung_plot::Text::math("d_1"),
            (100., 40.),
        )?)?;
    let full = plot.get_recipe()?;
    assert!(full.bindings().is_empty());
    let RecipeFigure::Drawing(other) = full.build()? else {
        panic!()
    };
    let slots = other.get_components();
    assert_eq!(slots.len(), 4);
    assert!(slots.get(0).unwrap().get_element().is_some());
    assert!(slots
        .get(1)
        .unwrap()
        .get_placement()
        .unwrap()
        .get_connector()
        .is_none());
    assert!(slots
        .get(2)
        .unwrap()
        .get_placement()
        .unwrap()
        .get_connector()
        .is_some());
    let style = full.style()?;
    let other = other.apply_style(&style)?;
    assert_eq!(
        other.render()?.encode(Format::svg())?,
        plot.render()?.encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn fixed_rail_rebinding_preserves_media_type_and_selector() -> lichtung_plot::Result<()> {
    use lichtung_plot::composition::Composite;
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("rails.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.media]
[plot]
kind="drawing"
input.blank={}
primary_present=false
components=[
  {side="left",asset={binding="media",key="logo"}},
  {side="right",frozen={binding="media",key="strip"}},
]
"#,
    )?;
    let recipe = Recipe::read(path)?;
    let logo = rectangle(20, 10, "#198264");
    let strip = Composite::new(&logo, [Placement::at(&logo, (0., 0.))?])?;
    let media = Bindings::new().bind("logo", &logo)?.bind("strip", &strip)?;
    let inputs = Bindings::new().bind("media", &media)?;
    let RecipeFigure::Drawing(chart) = recipe.build_with(&inputs)? else {
        panic!()
    };
    assert!(chart
        .get_components()
        .get(0)
        .unwrap()
        .get_image_asset()
        .is_some());
    assert!(chart
        .get_components()
        .get(1)
        .unwrap()
        .get_composite()
        .is_some());
    let full = chart.get_recipe()?;
    let substitute = Bindings::new()
        .bind("logo", &logo)?
        .bind("strip", strip.output())?;
    let RecipeFigure::Drawing(rebound) = full.build_with([("media", &substitute)])? else {
        panic!()
    };
    assert!(rebound
        .get_components()
        .get(1)
        .unwrap()
        .get_output()
        .is_some());
    assert_eq!(
        rebound
            .apply_style(&full.style()?)?
            .render()?
            .encode(Format::svg())?,
        chart.render()?.encode(Format::svg())?
    );
    Ok(())
}
