use lichtung_plot::{
    coordinates::AxisRef,
    layout::{FacetZoom, GridCellState, PanelPath, RectRef, ReservedSlot},
    recipe::{Bindings, CanvasRecipeScope, Recipe, RecipeFigure},
    Canvas, NumericValues, Plot, Result,
};

fn line() -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("day", [0., 1., 2.]),
        NumericValues::new("value", [3., 4., 2.]),
    )
}

fn canvas(figure: RecipeFigure) -> Canvas {
    let RecipeFigure::Canvas(page) = figure else {
        panic!("expected Canvas")
    };
    page
}

fn layout(page: &Canvas) -> Result<Canvas> {
    Ok(canvas(
        page.get_recipe_with_scope(CanvasRecipeScope::Layout)?
            .build()?,
    ))
}

#[test]
fn a_reserved_span_cannot_be_refilled_through_its_covered_cell() -> Result<()> {
    let page = Canvas::grid(2, 1)?.reserve(0, 0, ReservedSlot::at_least(100., 80.)?.span(2, 1)?)?;
    let blank = layout(&page)?;
    let report = blank.layout_report()?;
    let anchor = &report.grid_cells()[0];
    assert_eq!(anchor.state(), GridCellState::Reserved);
    assert_eq!(anchor.slot().unwrap().reservation(), Some((100., 80.)));
    assert_eq!(report.grid_cells()[1].anchor(), Some((0, 0)));
    assert!(blank.panel(1, 0, line()).is_err());
    Ok(())
}

#[test]
fn recapture_resolves_a_nested_range_member_on_the_replacement_owner() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("native.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.model]
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,native={binding="model"}}]
"#,
    )?;
    let child = Canvas::mosaic([["site"]])?.panel_named("site", line())?;
    let parent = canvas(Recipe::read(path)?.build_with([("model", &child)])?);
    let site = PanelPath::from((0, 0)).panel_named("site");
    let recipe = parent.range_group(AxisRef::X, [site])?.get_recipe()?;
    recipe.check_with([("model", &child)])?;
    assert!(recipe.build_with([("model", line())]).is_err());
    Ok(())
}

#[test]
fn a_range_group_cannot_move_to_the_facet_replacing_its_key() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetScales, FacetSpec},
        CategoryValues,
    };
    let series = line().facet(
        FacetSpec::column(CategoryValues::new("site", ["A", "B", "A"])?).scales(FacetScales::FreeX),
    );
    let selected = PanelPath::from("study").facet("B");
    let recipe = Canvas::mosaic([["study", "peer"]])?
        .panel_named("study", series)?
        .panel_named("peer", line())?
        .range_group(AxisRef::X, [PanelPath::from("peer"), selected])?
        .get_recipe()?;
    let x = NumericValues::new("day", [0., 1.]);
    let y = NumericValues::new("value", [2., 3.]);
    let bindings = Bindings::new()
        .bind("study_x", &x)?
        .bind("study_y", &y)?
        .bind("peer_x", &x)?
        .bind("peer_y", &y)?
        .bind(
            "study_facet_column",
            CategoryValues::new("site", ["A", "C"])?,
        )?;
    let err = recipe.build_with(&bindings).err().expect("B is absent");
    assert!(err.to_string().contains("canvas.range_groups"), "{err}");
    Ok(())
}

#[test]
fn a_rebound_connector_uses_both_new_projections() -> Result<()> {
    use lichtung_plot::{
        elements::{ElementQuery, ElementRole},
        layout::PlacePoint,
        Element,
    };
    let pin = |name| PlacePoint::project((1., 3.))?.panel(PanelPath::from(name));
    let recipe = Canvas::mosaic([["A", "B"]])?
        .panel_named("A", line())?
        .panel_named("B", line())?
        .add_connector(Element::connector(pin("A")?, pin("B")?)?)?
        .get_recipe()?;
    let data = Bindings::new()
        .bind("A_x", NumericValues::new("day", [0., 2.]))?
        .bind("B_x", NumericValues::new("day", [0., 10.]))?
        .bind("A_y", NumericValues::new("value", [2., 6.]))?
        .bind("B_y", NumericValues::new("value", [0., 4.]))?;
    let page = canvas(recipe.build_with(&data)?);
    let link = page.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root())
            .role(ElementRole::Connector),
    )?;
    let frame = page.render_for_picking()?;
    let (ax, ay) = frame.project_in(&PanelPath::from("A"), (1., 3.))?.unwrap();
    let (bx, by) = frame.project_in(&PanelPath::from("B"), (1., 3.))?.unwrap();
    for t in [0.25, 0.75] {
        let hits = frame.hit_test((ax + t * (bx - ax), ay + t * (by - ay)))?;
        assert!(hits.iter().any(|hit| hit
            .element()
            .is_some_and(|element| element.reference() == Some(&link))));
    }
    Ok(())
}

#[test]
fn a_nested_vacancy_keeps_its_range_group_after_partial_refill() -> Result<()> {
    let nested = PanelPath::from("branch").panel_named("peer");
    let source = Canvas::mosaic([["branch", "peer"]])?
        .panel_named(
            "branch",
            Canvas::mosaic([["peer"]])?.panel_named("peer", line())?,
        )?
        .panel_named("peer", line())?
        .range_group(AxisRef::Y, [PanelPath::from("peer"), nested.clone()])?;
    let recipe = layout(&source)?
        .panel_named("peer", line().y_limits(0., 20.))?
        .get_recipe()?;
    let data = [
        ("peer_x", NumericValues::new("day", [0., 1.])),
        ("peer_y", NumericValues::new("value", [3., 4.])),
    ];
    let page = canvas(recipe.build_with(data)?).panel_named(&nested, line())?;
    let frame = page.render_for_picking()?;
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(&nested))?;
    let (_, mid) = frame.project_in(&nested, (1., 10.))?.unwrap();
    assert!(((mid - area.top()) / area.height() - 0.5).abs() < 1e-6);
    Ok(())
}

#[test]
fn a_resized_template_recomputes_a_mixed_fraction_and_pixel_cut() -> Result<()> {
    use lichtung_plot::layout::PositionComponent;
    let source = Canvas::split([PositionComponent::new(0.25, 18.)?], [])?
        .size(730, 350)
        .panel(0, 0, line())?
        .panel(0, 1, line())?;
    let target = layout(&source)?
        .size(1130, 350)
        .panel(0, 0, line())?
        .panel(0, 1, line())?;
    assert_eq!(target.get_x_cuts(), source.get_x_cuts());
    let panel = RectRef::panel((0, 0));
    let before = source.layout_report()?.rect(&panel)?;
    let after = target.layout_report()?.rect(&panel)?;
    assert!((after.width() - before.width() - 100.).abs() < 1. / 1024.);
    Ok(())
}

#[test]
fn a_zoom_inherits_the_rebound_scale_including_an_offscreen_extreme() -> Result<()> {
    let recipe = Canvas::facet_zoom(line(), FacetZoom::x(0., 1.)?)?.get_recipe()?;
    assert_eq!(recipe.bindings().len(), 2);
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [0., 1., 100.]);
    let page = canvas(recipe.build_with(&bind_numeric(&recipe, &x, &y)?)?);
    let frame = page.render_for_picking()?;
    let fraction = |name: &str| -> Result<f64> {
        let area = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(name))?;
        let (_, v) = frame
            .project_in(&PanelPath::from(name), (0.5, 1.))?
            .unwrap();
        Ok((v - area.top()) / area.height())
    };
    let context = fraction("context")?;
    assert!(context > 0.8);
    assert!((fraction("zoom")? - context).abs() < 1e-6);
    Ok(())
}

#[test]
fn alignment_cannot_use_a_name_and_a_grid_address_for_the_same_member() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("alignment.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[canvas]
scope="layout"
rows=1
columns=1
panels=[{row=0,column=0,name="a"}]
alignments=[{axis="x",panels=["a",[0,0]]}]
"#,
    )?;
    let err = Recipe::read(path).unwrap_err();
    assert!(err.to_string().contains("repeats panel"), "{err}");
    Ok(())
}

#[test]
fn a_layout_template_must_not_describe_the_old_results() -> Result<()> {
    let original = Canvas::grid(1, 1)?.alt_text("Positive trend");
    assert!(layout(&original)?.get_alt_text().is_none());
    Ok(())
}
fn bind_numeric<'a>(
    recipe: &Recipe,
    x: &'a NumericValues,
    y: &'a NumericValues,
) -> lichtung_plot::Result<lichtung_plot::recipe::Bindings<'a>> {
    let mut inputs = lichtung_plot::recipe::Bindings::new();
    for binding in recipe.bindings() {
        let role = binding.requirements()[0].role();
        let axis = role.rsplit_once('.').map(|(_, field)| field);
        inputs = inputs.bind(binding.name(), if axis == Some("x") { x } else { y })?;
    }
    Ok(inputs)
}

#[test]
fn overlay_alt_text_round_trips_with_its_own_recipe_source() -> lichtung_plot::Result<()> {
    use lichtung_plot::{output::AccessibilityRole, Text};
    let plot = line()
        .alt_text("Host")
        .overlay(line().alt_text(Text::math(r"\frac{a}{b}").alt_text("Ratio")))?;
    let recipe = plot.get_recipe()?;
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [3., 4., 2.]);
    let out = recipe
        .build_with(&bind_numeric(&recipe, &x, &y)?)?
        .render()?;
    assert_eq!(out.accessibility().root().alt_text(), Some("Host"));
    let overlay = out
        .accessibility()
        .nodes()
        .iter()
        .find(|n| n.role() == AccessibilityRole::Overlay)
        .unwrap();
    assert_eq!(overlay.alt_text(), Some("Ratio"));
    Ok(())
}
