use lichtung_plot::{
    composition::{ImageAsset, Placement},
    coordinates::AxisRef,
    layout::{GridCellState, ReservedSlot, SizeUnit, TextPanel},
    recipe::{CanvasRecipeScope, Recipe, RecipeFigure},
    Canvas, NumericValues, Plot, Theme,
};

fn line() -> lichtung_plot::Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("day", [0., 1., 2.]),
        NumericValues::new("value", [3., 4., 2.]),
    )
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
fn layout_keeps_named_spans_reservations_and_both_themes_without_inputs(
) -> lichtung_plot::Result<()> {
    let asset = ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12' fill='red'/></svg>")?;
    let original = Canvas::grid(2, 3)?
        .default_theme(Theme::nature())
        .theme(Theme::science())
        .size_with_unit(400., 220., SizeUnit::Millimeter)?
        .panel_span(0, 0, 2, 1, line())?
        .name_panel(0, 0, "overview")?
        .panel(0, 1, line())?
        .name_panel(0, 1, "detail")?
        .panel(1, 1, TextPanel::new("Notes", "Independent content")?)?
        .reserve(0, 2, ReservedSlot::at_least(100., 80.)?.span(2, 1)?)?
        .panel_placement(Placement::in_slot(&asset, 0, 2)?)?
        .range_group(AxisRef::X, ["overview", "detail"])?;
    let layout = original.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = Theme::publication().with_context(|| layout.build())?
    else {
        panic!("Canvas")
    };
    assert_eq!(template.get_theme(), Some(&Theme::science()));
    assert_eq!(template.get_default_theme(), Some(&Theme::nature()));
    assert!(template.slots().iter().all(|slot| !slot.is_filled()));
    assert_eq!(
        template.layout_report()?.grid_cells()[0].state(),
        GridCellState::Vacant
    );

    let partial = template.panel_named("overview", line())?;
    let report = partial.layout_report()?;
    let cells = report.grid_cells();
    assert_eq!(cells[0].state(), GridCellState::Filled);
    assert_eq!(cells[1].state(), GridCellState::Vacant);
    assert_eq!(cells[2].state(), GridCellState::Reserved);
    assert_eq!(cells[2].slot().unwrap().reservation(), Some((100., 80.)));
    assert_eq!(cells[3].state(), GridCellState::Covered);
    assert_eq!(cells[3].anchor(), Some((0, 0)));
    Ok(())
}

#[test]
fn shared_axes_and_borrowed_slots_require_the_right_owner_before_loading_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plate.toml");
    let prefix = r#"
recipe_version="0.7.0"
[bindings.trend]
path="missing.csv"
[canvas]
rows=1
columns=2
"#;
    for (panels, message) in [
        (
            r#"panels=[{row=0,column=0,name="overview",plot={kind="line",input.xy={binding="trend",x="x",y="y"}}},{row=0,column=1,name="notes",text={title="A",body="B"}}]
range_groups=[{panels=["overview","notes"]}]"#,
            "shared scientific axes",
        ),
        (
            r#"panels=[{row=0,column=0,plot={kind="line",input.xy={binding="trend",x="x",y="y"}}},{slot=[0,1],asset="missing.svg"}]"#,
            "reserved anchor",
        ),
    ] {
        std::fs::write(&path, format!("{prefix}{panels}")).unwrap();
        let error = Recipe::read(&path).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
    }
}

#[test]
fn native_content_binding_checks_portability_in_the_core() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("native.toml");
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
    )
    .unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let plot = line();
    recipe.build_with([("model", &plot)]).unwrap();
    let child = Canvas::mosaic([["site"]])
        .unwrap()
        .panel_named("site", &plot)
        .unwrap();
    let RecipeFigure::Canvas(parent) = recipe.build_with([("model", &child)]).unwrap() else {
        panic!("Canvas")
    };
    let site = lichtung_plot::layout::PanelPath::from((0, 0)).panel_named("site");
    let captured = parent
        .range_group(AxisRef::X, [site])
        .unwrap()
        .get_recipe()
        .unwrap();
    captured.check_with([("model", &child)]).unwrap();
    // The rebound object, not a copied subtree, must still supply the site.
    assert!(captured.build_with([("model", &plot)]).is_err());
    let bad = plot.x_tick_format(
        lichtung_plot::NumericFormat::default().value_function(|_| Ok("custom".into())),
    );
    let error = recipe
        .build_with([("model", &bad)])
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("formatting callback"), "{error}");
}

#[test]
fn mixed_range_rebinds_the_selected_facet_instead_of_its_grid_slot() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{FacetScales, FacetSpec, PanelPath},
        recipe::Bindings,
        CategoryValues,
    };
    let site = CategoryValues::new("site", ["A", "B", "A"])?;
    let selected = PanelPath::from("branch").panel_named("study").facet("B");
    let child = Canvas::grid(1, 1)?
        .panel(
            0,
            0,
            line().facet(FacetSpec::column(site).scales(FacetScales::FreeX)),
        )?
        .name_panel(0, 0, "study")?;
    let source = Canvas::grid(1, 2)?
        .panel(0, 0, child)?
        .name_panel(0, 0, "branch")?
        .panel(0, 1, line())?
        .name_panel(0, 1, "peer")?
        .range_group(AxisRef::X, [PanelPath::from("peer"), selected.clone()])?;
    // Removing B removes the whole relationship, including the direct peer.
    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(empty) = layout.build()? else {
        panic!("Canvas")
    };
    empty.range_group(AxisRef::X, ["peer"])?;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("nested.toml");
    source.recipe(&path)?;
    let recipe = Recipe::read(path)?;
    let rebuild = |keys: [&str; 3]| {
        let site = CategoryValues::new("site", keys)?;
        let x = NumericValues::new("day", [0., 1., 2.]);
        let y = NumericValues::new("value", [3., 4., 2.]);
        let mut inputs = Bindings::new().bind("branch_study_facet_column", &site)?;
        for name in ["branch_study", "peer"] {
            inputs = inputs
                .bind(format!("{name}_x"), &x)?
                .bind(format!("{name}_y"), &y)?;
        }
        recipe.build_with(&inputs)
    };
    let RecipeFigure::Canvas(page) = rebuild(["B", "A", "A"])? else {
        panic!("Canvas")
    };
    assert!(page.clone().range_group(AxisRef::X, [selected]).is_err());
    page.range_group(
        AxisRef::X,
        [PanelPath::from("branch").panel_named("study").facet("A")],
    )?;
    let err = rebuild(["C", "A", "A"]).err().expect("B is absent");
    assert!(err.to_string().contains("canvas.range_groups"), "{err}");
    Ok(())
}

#[test]
fn canvas_connectors_follow_rebound_panels_in_declaration_order() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery, ElementRole},
        layout::{PanelPath, PlacePoint},
        recipe::Bindings,
        style::Stroke,
        Color, Element,
    };
    let pin = |panel| PlacePoint::project((1., 3.))?.panel(PanelPath::from(panel));
    let link =
        Element::connector(pin("A")?, pin("B")?)?.stroke(Stroke::new(Color::rgb(20, 60, 100), 2.)?);
    let page = Canvas::grid(1, 2)?
        .panel(0, 0, line())?
        .name_panel(0, 0, "A")?
        .panel(0, 1, line())?
        .name_panel(0, 1, "B")?
        .add_connector(link.clone().name("under")?)?
        .add_connector(link.name("over")?)?
        .size(920, 400);
    let query = || {
        ElementQuery::root()
            .panel(PanelPath::root())
            .role(ElementRole::Connector)
    };
    let old = page.element_ref(query().name("over"))?;
    let page = page.edit_elements([old.clone()], ElementEdit::line_width(7.)?)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("canvas.toml");
    page.recipe(&file)?;
    let inputs = Bindings::new()
        .bind("A_x", NumericValues::new("day", [0., 1., 2.]))?
        .bind("B_x", NumericValues::new("day", [0., 1., 10.]))?
        .bind("A_y", NumericValues::new("value", [1., 3., 5.]))?
        .bind("B_y", NumericValues::new("value", [0., 3., 4.]))?;
    let RecipeFigure::Canvas(restored) = Recipe::read(file)?.build_with(&inputs)? else {
        panic!("Canvas")
    };
    let top = restored.element_ref(query().name("over"))?;
    assert!(restored.read_element(&old).is_err());
    assert_eq!(restored.element_properties(&top)?.line_width()?, Some(7.));
    let frame = restored.render_for_picking()?;
    let (ax, ay) = frame.project_in(&PanelPath::from("A"), (1., 3.))?.unwrap();
    let (bx, by) = frame.project_in(&PanelPath::from("B"), (1., 3.))?.unwrap();
    let hits = frame.hit_test((ax.midpoint(bx), ay.midpoint(by)))?;
    assert_eq!(hits[0].element().unwrap().reference(), Some(&top));
    let remaining = restored.remove_elements([top])?;
    assert_eq!(
        remaining.elements(query())?,
        [remaining.element_ref(query().name("under"))?]
    );
    let layout = page.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(empty) = layout.build()? else {
        panic!("layout")
    };
    assert!(empty.elements(query())?.is_empty());
    Ok(())
}

#[test]
fn nested_layout_retrains_vacant_slots_on_the_new_axes() -> lichtung_plot::Result<()> {
    use lichtung_plot::{layout::PanelPath, scales::RangeShare, Text};

    let leaf = PanelPath::from("branch").panel_named("peer");
    let peers = [PanelPath::from("peer"), leaf.clone()];
    let source = Canvas::mosaic([["branch", "peer"]])?
        .size(1000, 520)
        .panel_named(
            "branch",
            Canvas::mosaic([["peer", "peer"]])?.panel_named("peer", line())?,
        )?
        .panel_named("peer", line())?
        .range_group(AxisRef::Y, peers.clone())?
        .range_group_with(AxisRef::X, RangeShare::Ticks, peers)?;
    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    layout.check()?;
    let RecipeFigure::Canvas(empty) = layout.build()? else {
        panic!("Canvas")
    };
    empty.layout_report()?;
    assert!(empty
        .clone()
        .panel_named(PanelPath::from("branch").panel(0, 1), line())
        .is_err());
    let partial = empty.panel_named(
        "peer",
        line()
            .y_limits(0., 20.)
            .x_ticks(vec![(0., Text::new("start")), (1., Text::new("middle"))]),
    )?;
    partial.layout_report()?;
    // A Full recipe must preserve the still-empty member and both claims.
    let partial = partial.get_recipe()?;
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [3., 4., 2.]);
    let RecipeFigure::Canvas(rebound) = partial.build_with([("peer_x", &x), ("peer_y", &y)])?
    else {
        panic!("Canvas")
    };
    let bad_domain = rebound
        .clone()
        .panel_named(&leaf, line().y_limits(0., 10.))?;
    let err = bad_domain
        .get_recipe()?
        .check_with([
            ("peer_x", &x),
            ("peer_y", &y),
            ("branch_peer_x", &x),
            ("branch_peer_y", &y),
        ])
        .unwrap_err()
        .to_string();
    assert!(err.contains("conflicting explicit windows"), "{err}");
    let bad_ticks = rebound
        .clone()
        .panel_named(&leaf, line().x_ticks(vec![(1., Text::new("other"))]))?;
    let err = bad_ticks.layout_report().unwrap_err().to_string();
    assert!(err.contains("tick"), "{err}");
    let filled = rebound.panel_named(&leaf, line())?;
    let frame = filled.render_for_picking()?;
    // The direct peer's new [0,20] window must reach the nested panel.
    let area = frame
        .output()
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(&leaf))?;
    let (_, mid) = frame.project_in(&leaf, (1., 10.))?.unwrap();
    assert!(((mid - area.top()) / area.height() - 0.5).abs() < 1e-6);
    Ok(())
}

#[test]
fn layout_refill_recomputes_split_positions_instead_of_reusing_old_pixel_widths(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::{PositionComponent, RectRef, TrackSize};

    let cut = PositionComponent::new(0.25, 18.)?;
    let source = Canvas::split([cut], [])?
        .size(730, 350)
        .row_track(0, TrackSize::fixed(150.)?)?
        .panel(0, 0, line())?
        .name_panel(0, 0, "context")?
        .panel(0, 1, line())?
        .name_panel(0, 1, "zoom")?;
    let panel = RectRef::panel("context");
    let before = source.layout_report()?.rect(&panel)?;
    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(blank) = layout.build()? else {
        panic!("expected Canvas template")
    };
    let page = blank
        .size(1130, 400)
        .panel_named("context", line())?
        .panel_named("zoom", line())?;
    let after = page.layout_report()?.rect(&panel)?;
    assert_eq!(page.get_x_cuts(), &[cut]);
    assert!((after.width() - before.width() - 100.).abs() < 1. / 1024.);
    assert!((after.height() - 150.).abs() < 1. / 1024.);
    Ok(())
}

#[test]
fn canvas_collection_policies_survive_full_and_layout_recipes() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{CollectAxes, PanelTagSequence, TagNesting},
        recipe::Bindings,
    };
    let chart = || line().y_label("Value");
    let sequence = PanelTagSequence::lower_alpha()
        .prefix("(")
        .suffix(")")
        .nested(TagNesting::Restart);
    let source = Canvas::grid(1, 2)?
        .size(760, 320)
        .panel(0, 0, chart())?
        .name_panel(0, 0, "left")?
        .panel(0, 1, chart())?
        .name_panel(0, 1, "right")?
        .auto_panel_tags(sequence.clone())
        .collect_axes(CollectAxes::Y)?
        .collect_axis_titles(CollectAxes::Both)?
        .range_group(AxisRef::Y, ["left", "right"])?;
    let directory = tempfile::tempdir()?;
    let full_path = directory.path().join("full.toml");
    source.recipe(&full_path)?;
    let text = std::fs::read_to_string(&full_path)?;
    assert!(text.contains("auto_panel_tags"), "{text}");
    assert!(text.contains("collect_axes = \"y\""), "{text}");
    assert!(text.contains("collect_axis_titles = \"both\""), "{text}");
    let inputs = Bindings::new()
        .bind("left_x", NumericValues::new("day", [0., 1., 2.]))?
        .bind("left_y", NumericValues::new("value", [3., 4., 2.]))?
        .bind("right_x", NumericValues::new("day", [0., 1., 2.]))?
        .bind("right_y", NumericValues::new("value", [3., 4., 2.]))?;
    let RecipeFigure::Canvas(rebuilt) = Recipe::read(&full_path)?.build_with(&inputs)? else {
        panic!("full Canvas")
    };
    assert_eq!(rebuilt.get_auto_panel_tags(), Some(&sequence));
    assert_eq!(rebuilt.get_collect_axes(), CollectAxes::Y);
    assert_eq!(rebuilt.get_collect_axis_titles(), CollectAxes::Both);
    assert_eq!(rebuilt.layout_report()?.axis_collections().len(), 2);

    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    let RecipeFigure::Canvas(empty) = layout.build()? else {
        panic!("layout Canvas")
    };
    assert!(empty.slots().iter().all(|slot| !slot.is_filled()));
    assert_eq!(empty.get_auto_panel_tags(), Some(&sequence));
    assert_eq!(empty.get_collect_axes(), CollectAxes::Y);
    assert_eq!(empty.get_collect_axis_titles(), CollectAxes::Both);
    let filled = empty
        .panel_named("left", chart())?
        .panel_named("right", chart())?;
    assert_eq!(filled.layout_report()?.axis_collections().len(), 2);
    Ok(())
}

#[test]
fn canvas_style_does_not_replace_panel_tags_or_collection_policies() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::{CollectAxes, PanelTagSequence};
    let chart = || line().y_label("Value");
    let source = Canvas::grid(1, 2)?
        .size(760, 320)
        .panel(0, 0, chart())?
        .name_panel(0, 0, "left")?
        .panel(0, 1, chart())?
        .name_panel(0, 1, "right")?
        .auto_panel_tags(PanelTagSequence::lower_alpha().prefix("(").suffix(")"))
        .collect_axes(CollectAxes::Y)?
        .collect_axis_titles(CollectAxes::Both)?;
    let receiver = Canvas::grid(1, 2)?
        .size(760, 320)
        .panel(0, 0, chart())?
        .name_panel(0, 0, "left")?
        .panel(0, 1, chart())?
        .name_panel(0, 1, "right")?
        .auto_panel_tags(PanelTagSequence::decimal())
        .collect_axes(CollectAxes::X)?
        .collect_axis_titles(CollectAxes::None)?;
    let directory = tempfile::tempdir()?;
    for (name, style) in [
        (
            "captured",
            source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        ),
        ("projected", source.get_recipe()?.style()?),
    ] {
        let path = directory.path().join(format!("{name}.toml"));
        style.write(&path)?;
        let text = std::fs::read_to_string(&path)?;
        for field in ["auto_panel_tags", "collect_axes", "collect_axis_titles"] {
            assert!(!text.contains(field), "{name}: {field} in {text}");
        }
        let applied = receiver.clone().apply_style(&style)?;
        assert_eq!(
            applied.get_auto_panel_tags(),
            receiver.get_auto_panel_tags()
        );
        assert_eq!(applied.get_collect_axes(), CollectAxes::X);
        assert_eq!(applied.get_collect_axis_titles(), CollectAxes::None);
    }
    Ok(())
}

fn zoom_plot(max: f64) -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("time", [1., 12., 13., 14.5, 30.]),
        NumericValues::new("value", [0., 1., 2., 3., max]),
    )
    .x_limits(0., 30.)
}

fn bind_zoom<'a>(
    recipe: &Recipe,
    x: &'a NumericValues,
    y: &'a NumericValues,
) -> lichtung_plot::Result<lichtung_plot::recipe::Bindings<'a>> {
    let mut inputs = lichtung_plot::recipe::Bindings::new();
    for info in recipe.bindings() {
        let role = info.requirements()[0].role();
        let values = if role.ends_with(".xy.x") { x } else { y };
        inputs = inputs.bind(info.name(), values)?;
    }
    Ok(inputs)
}

fn normalized_y(canvas: &Canvas, panel: &str, value: f64) -> lichtung_plot::Result<f64> {
    use lichtung_plot::layout::{PanelPath, RectRef};
    let frame = canvas.render_for_picking()?;
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(panel))?;
    let (_, y) = frame
        .project_in(&PanelPath::from(panel), (13., value))?
        .unwrap();
    Ok((y - area.top()) / area.height())
}

#[test]
fn zoom_full_recipe_shares_source_and_rebuilds_live_inheritance() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        elements::{ElementQuery, ElementRole},
        layout::{FacetZoom, PanelPath},
    };

    let source = zoom_plot(4.);
    let page = Canvas::facet_zoom(&source, FacetZoom::x(12., 14.5)?.zoom_ratio(2.)?)?;
    let composite = Canvas::grid(1, 3)?
        .panel(0, 0, &source)?
        .panel(0, 1, &page)?
        .panel(0, 2, &page)?;
    let grouped = composite.get_recipe()?;
    assert_eq!(
        grouped.bindings().len(),
        6,
        "independent mounts must retain separate bindings"
    );
    let recipe = page.get_recipe()?;
    assert_eq!(recipe.bindings().len(), 2);
    for info in recipe.bindings() {
        assert_eq!(
            info.requirements().len(),
            2,
            "context and zoom install each shared source binding once"
        );
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("zoom.toml");
    recipe.write(&file)?;
    let toml = std::fs::read_to_string(&file)?;
    assert!(toml.contains("zoom_regions"), "{toml}");
    assert!(!toml.contains("source_window"), "{toml}");
    assert!(!toml.contains("connectors = ["), "{toml}");

    let x = NumericValues::new("time", [1., 12., 13., 14.5, 30.]);
    let old_y = NumericValues::new("value", [0., 1., 2., 3., 4.]);
    let inputs = bind_zoom(&recipe, &x, &old_y)?;
    let RecipeFigure::Canvas(rebuilt) = Recipe::read(&file)?.build_with(&inputs)? else {
        panic!("Canvas")
    };
    let regions = rebuilt.get_zoom_regions();
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].get_inherit_axes(), [AxisRef::Y]);
    assert!(regions[0].get_source_window().is_none());
    assert!(regions[0].get_show_region() && regions[0].get_connectors());
    assert_eq!(rebuilt.get_column_track(1), page.get_column_track(1));
    let links = || {
        ElementQuery::root()
            .panel(PanelPath::root())
            .role(ElementRole::Connector)
    };
    assert_eq!(rebuilt.elements(links())?.len(), 2);
    assert_eq!(rebuilt.get_recipe()?.bindings().len(), 2);

    let old_context = normalized_y(&rebuilt, "context", 2.)?;
    let old_zoom = normalized_y(&rebuilt, "zoom", 2.)?;
    assert!((old_context - old_zoom).abs() < 1e-6);

    let new_y = NumericValues::new("value", [0., 1., 2., 3., 20.]);
    let new_inputs = bind_zoom(&recipe, &x, &new_y)?;
    let RecipeFigure::Canvas(changed) = Recipe::read(&file)?.build_with(&new_inputs)? else {
        panic!("Canvas")
    };
    let new_context = normalized_y(&changed, "context", 2.)?;
    let new_zoom = normalized_y(&changed, "zoom", 2.)?;
    assert!((new_context - new_zoom).abs() < 1e-6);
    assert!((new_context - old_context).abs() > 1e-3);
    assert_eq!(changed.elements(links())?.len(), 2);
    let recaptured = changed.get_recipe()?;
    assert_eq!(recaptured.bindings().len(), 2);
    let recaptured_text = {
        let path = dir.path().join("again.toml");
        recaptured.write(&path)?;
        std::fs::read_to_string(path)?
    };
    assert!(recaptured_text.contains("zoom_regions"));
    assert!(!recaptured_text.contains("source_window"));

    let layout = page.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = layout.build()? else {
        panic!("Canvas")
    };
    assert!(template.get_zoom_regions().is_empty());
    assert_eq!(template.get_column_track(1), page.get_column_track(1));

    let style = page.get_recipe_with_scope(CanvasRecipeScope::Style)?;
    assert!(style.bindings().is_empty());
    let style_path = dir.path().join("style.toml");
    style.write(&style_path)?;
    let style_text = std::fs::read_to_string(style_path)?;
    assert!(!style_text.contains("zoom_regions"));
    assert!(!style_text.contains("source_window"));
    let receiver = Canvas::facet_zoom(zoom_plot(9.), FacetZoom::x(2., 16.)?)?;
    let receiver_regions = receiver.get_zoom_regions().to_vec();
    let receiver_track = receiver.get_column_track(1);
    let styled = receiver.apply_style(&style)?;
    assert_eq!(styled.get_zoom_regions(), receiver_regions.as_slice());
    assert_eq!(styled.get_column_track(1), receiver_track);
    Ok(())
}

#[test]
fn zoom_recipe_preserves_explicit_window_and_rejects_conflicting_relations(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisRef, AxisWindow2D},
        elements::{ElementQuery, ElementRole},
        layout::{FacetZoom, PanelPath, ZoomRegion},
        recipe::Recipe,
    };

    let source = zoom_plot(4.);
    let window = AxisWindow2D::new((2., 30.), (1., 3.))?;
    let page = Canvas::facet_zoom(&source, FacetZoom::x(12., 14.5)?)?.set_zoom_region(
        ZoomRegion::new("context", "zoom")
            .inherit_axes([AxisRef::Y])?
            .source_window(window.clone())
            .show_region(false)
            .connectors(false),
    )?;
    let recipe = page.get_recipe()?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("explicit.toml");
    recipe.write(&file)?;
    let x = NumericValues::new("time", [1., 12., 13., 14.5, 30.]);
    let y = NumericValues::new("value", [0., 1., 2., 3., 4.]);
    let inputs = bind_zoom(&recipe, &x, &y)?;
    let RecipeFigure::Canvas(rebuilt) = Recipe::read(&file)?.build_with(&inputs)? else {
        panic!("Canvas")
    };
    let region = &rebuilt.get_zoom_regions()[0];
    assert_eq!(region.get_source_window(), Some(&window));
    assert_eq!(region.get_inherit_axes(), [AxisRef::Y]);
    assert!(!region.get_show_region() && !region.get_connectors());
    let mark = |role| ElementQuery::root().panel(PanelPath::root()).role(role);
    assert!(rebuilt
        .elements(mark(ElementRole::ReferenceBand))?
        .is_empty());
    assert!(rebuilt.elements(mark(ElementRole::Connector))?.is_empty());

    let prefix = r#"recipe_version = "0.7.0"
[bindings.xy]
[canvas]
rows = 1
columns = 2
"#;
    let panels = r#"[[canvas.panels]]
row = 0
column = 0
name = "context"
plot = { kind = "line", input = { xy = { binding = "xy", x = "time", y = "value" } } }
[[canvas.panels]]
row = 0
column = 1
name = "zoom"
plot = { kind = "line", input = { xy = { binding = "xy", x = "time", y = "value" } } }
"#;
    let table = lichtung_plot::recipe::Bindings::new()
        .bind("time", &x)?
        .bind("value", &y)?;
    let build = |tail: &str| -> lichtung_plot::Result<Result<RecipeFigure, String>> {
        let path = dir.path().join("case.toml");
        std::fs::write(&path, format!("{prefix}{tail}"))?;
        let recipe = Recipe::read(&path)?;
        let inputs = lichtung_plot::recipe::Bindings::new().bind("xy", &table)?;
        Ok(recipe
            .build_with(&inputs)
            .map_err(|error| error.to_string()))
    };
    let error = build(&format!(
        "range_groups = [{{ axis = \"y\", panels = [\"context\", \"zoom\"] }}]\n{panels}[[canvas.zoom_regions]]\ncontext = \"context\"\nzoom = \"zoom\"\ninherit_axes = [\"y\"]\n"
    ))?
    .err()
    .expect("conflicting range group must fail");
    assert!(error.contains("inherited zoom Y axis"), "{error}");
    let duplicate = match build(&format!(
        "{panels}[[canvas.zoom_regions]]\ncontext = \"context\"\nzoom = \"zoom\"\n[[canvas.zoom_regions]]\ncontext = \"context\"\nzoom = \"zoom\"\n"
    )) {
        Err(error) => error.to_string(),
        Ok(Ok(_)) => panic!("duplicate relation unexpectedly built"),
        Ok(Err(error)) => error,
    };
    assert!(duplicate.contains("duplicate"), "{duplicate}");
    let layout_path = dir.path().join("layout.toml");
    std::fs::write(
        &layout_path,
        "recipe_version = \"0.7.0\"\n[canvas]\nscope = \"layout\"\nrows = 1\ncolumns = 2\n[[canvas.zoom_regions]]\ncontext = \"context\"\nzoom = \"zoom\"\n",
    )?;
    let error = Recipe::read(&layout_path).unwrap_err().to_string();
    assert!(error.contains("zoom_regions"), "{error}");
    Ok(())
}

#[test]
fn canvas_alignments_round_trip_full_and_nested_groups_in_order() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{PanelPath, RectRef},
        AlignmentEdges, AlignmentOptions, Text,
    };

    let nested = Canvas::grid(2, 1)?
        .panel(0, 0, line())?
        .panel(1, 0, line().y_label("a much longer y title"))?
        .align_with(AxisRef::X, [(0, 0), (1, 0)], AlignmentOptions::both())?;
    let source = Canvas::grid(2, 2)?
        .size(1000, 800)
        .panel(0, 0, line())?
        .name_panel(0, 0, "upper")?
        .panel(1, 0, line())?
        .name_panel(1, 0, "lower")?
        .panel(0, 1, nested)?
        .name_panel(0, 1, "inset")?
        .panel(1, 1, Text::new("caption"))?
        .name_panel(1, 1, "caption")?
        .align_with(AxisRef::X, ["upper", "lower"], AlignmentOptions::both())?
        .align_with(
            AxisRef::X,
            ["inset", "caption"],
            AlignmentOptions::allocated(AlignmentEdges::End),
        )?;
    let recipe = source.get_recipe()?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("align.toml");
    recipe.write(&file)?;
    let recipe = Recipe::read(&file)?;
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [3., 4., 2.]);
    let inputs = bind_numeric(&recipe, &x, &y)?;
    let RecipeFigure::Canvas(restored) = recipe.build_with(&inputs)? else {
        panic!("expected Canvas");
    };
    assert_eq!(restored.alignments(), source.alignments());
    let nested_path = PanelPath::from("inset").panel(0, 0);
    assert_eq!(
        restored
            .layout_report()?
            .rect(&RectRef::plot_area(&nested_path))?,
        source
            .layout_report()?
            .rect(&RectRef::plot_area(&nested_path))?
    );
    Ok(())
}

#[test]
fn layout_alignments_persist_before_refill_and_enforce_members_and_removal(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{PanelPath, RectRef},
        AlignmentOptions, Text,
    };

    let source = Canvas::grid(2, 3)?
        .size(960, 600)
        .panel(0, 0, line())?
        .name_panel(0, 0, "upper")?
        .panel(1, 0, line())?
        .name_panel(1, 0, "lower")?
        .panel(0, 1, Text::new("left"))?
        .name_panel(0, 1, "label")?
        .panel(0, 2, Text::new("right"))?
        .name_panel(0, 2, "unit")?
        .align_with(AxisRef::X, ["upper", "lower"], AlignmentOptions::both())?
        .align_with(AxisRef::Y, ["label", "unit"], AlignmentOptions::baseline())?;
    let layout = source.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = layout.build()? else {
        panic!("expected Canvas template");
    };
    assert_eq!(template.alignments(), source.alignments());
    assert!(template.slots().iter().all(|slot| !slot.is_filled()));
    template.layout_report()?;
    let error = template
        .clone()
        .set_panel(0, 0, line())
        .err()
        .expect("aligned slot replacement must fail")
        .to_string();
    assert!(
        error.contains("alignment") && error.contains("required by"),
        "{error}"
    );
    let wrong = template
        .clone()
        .panel_named("upper", Text::new("not a plot"))?
        .panel_named("lower", line())?;
    let error = wrong.layout_report().unwrap_err().to_string();
    assert!(error.contains("not an actual Plot"), "{error}");
    let partial = template.clone().panel_named("upper", line())?;
    let full = partial.get_recipe()?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("partial.toml");
    full.write(&file)?;
    let loaded = Recipe::read(&file)?;
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [3., 4., 2.]);
    let inputs = bind_numeric(&loaded, &x, &y)?;
    let RecipeFigure::Canvas(partial) = loaded.build_with(&inputs)? else {
        panic!("expected partially refilled Canvas");
    };
    assert_eq!(partial.alignments(), source.alignments());
    let filled = partial
        .panel_named("lower", line())?
        .panel_named("label", Text::new("left"))?
        .panel_named("unit", Text::new("right"))?;
    assert_eq!(filled.alignments(), source.alignments());
    let source_report = source.layout_report()?;
    let report = filled.layout_report()?;
    for name in ["upper", "lower"] {
        let path = PanelPath::from(name);
        assert_eq!(
            report.rect(&RectRef::plot_area(&path))?,
            source_report.rect(&RectRef::plot_area(&path))?
        );
    }
    let error = filled
        .clone()
        .set_panel(0, 0, line())
        .err()
        .expect("aligned panel replacement must fail")
        .to_string();
    assert!(
        error.contains("alignment") && error.contains("required by"),
        "{error}"
    );
    Ok(())
}

#[test]
fn style_preserves_receiver_alignments_without_writing_recipe_alignments(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{AlignmentEdges, AlignmentOptions, Text};

    let source = Canvas::grid(1, 2)?
        .size(500, 240)
        .theme(Theme::chi())
        .panel(0, 0, line())?
        .panel(0, 1, Text::new("note"))?
        .align_with(
            AxisRef::Y,
            [(0, 0), (0, 1)],
            AlignmentOptions::allocated(AlignmentEdges::End),
        )?;
    let receiver = Canvas::grid(1, 2)?
        .size(500, 240)
        .panel(0, 0, line())?
        .panel(0, 1, Text::new("note"))?
        .align_with(
            AxisRef::Y,
            [(0, 0), (0, 1)],
            AlignmentOptions::allocated(AlignmentEdges::Center),
        )?;
    let style_recipes = [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ];
    let dir = tempfile::tempdir()?;
    for (index, style) in style_recipes.into_iter().enumerate() {
        let file = dir.path().join(format!("style-{index}.toml"));
        style.write(&file)?;
        let text = std::fs::read_to_string(&file)?;
        assert!(!text.contains("alignments"), "{text}");
        let applied = receiver.clone().apply_style(&style)?;
        assert_eq!(applied.alignments(), receiver.alignments());
    }
    Ok(())
}

#[test]
fn alignment_recipes_reject_invalid_axes_options_aliases_and_members() -> lichtung_plot::Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bad.toml");
    let prefix = r#"recipe_version = "0.7.0"
[canvas]
scope = "layout"
rows = 1
columns = 2
panels = [{ row = 0, column = 0, name = "a" }, { row = 0, column = 1, name = "b" }]
"#;
    for (tail, expected) in [
        (
            "alignments = [{ axis = { side = \"top\", index = 0 }, panels = [\"a\", \"b\"] }]",
            "primary x and y",
        ),
        (
            "alignments = [{ axis = \"y\", panels = [\"a\", \"b\"], edges = \"baseline\" }]",
            "baseline alignment requires primary Y and the allocated box",
        ),
        (
            "alignments = [{ axis = \"x\", panels = [\"a\", [0, 0]] }]",
            "repeats panel",
        ),
        (
            "alignments = [{ axis = \"x\", panels = [[0, 0], [0, 2]] }]",
            "no declared slot",
        ),
        (
            "alignments = [{ axis = \"x\", panels = [\"a\"] }]",
            "at least two panels",
        ),
    ] {
        std::fs::write(&path, format!("{prefix}{tail}\n"))?;
        let error = Recipe::read(&path).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
    std::fs::write(
        &path,
        r#"recipe_version = "0.7.0"
[canvas]
rows = 1
columns = 2
panels = [
  { row = 0, column = 0, name = "a", text = { body = "A" } },
  { row = 0, column = 1, name = "b", text = { body = "B" } },
]
alignments = [{ axis = "x", panels = ["a", "b"] }]
"#,
    )?;
    let error = Recipe::read(&path)?
        .build()
        .err()
        .expect("non-Plot plot-area member must fail")
        .to_string();
    assert!(error.contains("not an actual Plot"), "{error}");
    Ok(())
}

#[test]
fn mixed_free_panels_rebind_nested_owners_and_keep_receiver_geometry() -> lichtung_plot::Result<()>
{
    use lichtung_plot::layout::{LayoutRect, PanelOrder, PanelPath, PanelPlacement};
    use lichtung_plot::output::Format;
    let page = |name: &str, rect, theme| -> lichtung_plot::Result<Canvas> {
        let child = Canvas::grid(1, 1)?
            .theme(theme)
            .reserve(0, 0, ReservedSlot::at_least(120., 90.)?)?
            .panel_at(line(), ("trace", LayoutRect::pixels(10., 10., 320., 250.)?))?;
        Canvas::free()
            .theme(Theme::chi())
            .size(800, 600)
            .panel_at(child, (name, rect))?
            .panel_placement(PanelPlacement::named(
                "borrower",
                Placement::in_slot(line(), 0, 0)?.slot_owner(name)?,
            )?)?
            .move_free_panels(["borrower"], PanelOrder::Below)
    };
    let source = page(
        "holder",
        LayoutRect::fraction(0., 0., 0.9, 0.9)?,
        Theme::science(),
    )?;
    let full = source.get_recipe()?;
    let trace = source
        .free_panel_path("holder")
        .unwrap()
        .panel_named("trace");
    for path in [trace, PanelPath::from("borrower")] {
        assert_eq!(
            line().apply_style(&full.style_in(path)?)?.get_theme(),
            Some(&Theme::science())
        );
    }
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [3., 4., 2.]);
    let RecipeFigure::Canvas(rebuilt) = full.build_with(&bind_numeric(&full, &x, &y)?)? else {
        panic!("Canvas")
    };
    assert_eq!(rebuilt.free_panels(), source.free_panels());
    assert_eq!(
        rebuilt.encode(Format::svg())?,
        source.encode(Format::svg())?
    );
    let receiver = page(
        "target",
        LayoutRect::pixels(40., 30., 600., 400.)?,
        Theme::nature(),
    )?;
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let styled = receiver.clone().apply_style(&style)?;
        assert_eq!(styled.free_panels(), receiver.free_panels());
        let selected = styled
            .get_recipe()?
            .style_in(PanelPath::from("target").panel_named("trace"))?;
        assert_eq!(
            line().apply_style(&selected)?.get_theme(),
            Some(&Theme::science())
        );
        assert_eq!(
            styled.layout_report()?,
            page(
                "target",
                LayoutRect::pixels(40., 30., 600., 400.)?,
                Theme::science()
            )?
            .layout_report()?
        );
    }
    Ok(())
}

#[test]
fn rect_uses_one_target_and_retains_the_native_binding_after_edits() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::PanelOrder;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rect.toml");
    let write = |extra: &str| {
        std::fs::write(
            &path,
            format!(
                r#"
recipe_version="0.7.0"
[bindings.model]
[canvas]
rows=1
columns=1
panels=[
  {{row=0,column=0,reserve={{min_width=80,min_height=60}}}},
  {{at=[10,20],name="note",text={{body="keep"}}}},
  {{box=[1,2,30,40],name="gone",text={{body="remove"}}}},
  {{rect={{fraction=[0.1,0.1,0.8,0.8]}},name="plot",native={{binding="model"}},{extra}}}
]
"#
            ),
        )
    };
    for extra in [
        "at=[1,2]",
        "box=[0,0,3,4]",
        "slot=[0,0]",
        "row=0,column=0",
        "free_panel=0",
        "anchor=\"center\"",
    ] {
        write(extra)?;
        assert!(Recipe::read(&path).is_err(), "{extra}");
    }
    write("free_panel=1000000")?;
    let model = line();
    let RecipeFigure::Canvas(source) = Recipe::read(&path)?.build_with([("model", &model)])? else {
        panic!("Canvas")
    };
    let edited = source
        .remove_free_panels(["gone"])?
        .move_free_panels(["plot"], PanelOrder::Below)?
        .range_group(AxisRef::X, ["plot"])?;
    let full = edited.get_recipe()?;
    assert_eq!(full.bindings().len(), 1);
    let RecipeFigure::Canvas(mut restored) = full.build_with([("model", &model)])? else {
        panic!("Canvas")
    };
    assert_eq!(restored.free_panels(), edited.free_panels());
    let layout = restored.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = layout.build()? else {
        panic!("Canvas")
    };
    assert!(template.free_panels().is_empty());
    assert_eq!(template.slots(), edited.slots());
    restored.place_panel_at(line(), ("new", (0., 0., 0.5, 0.5)))?;
    restored.get_recipe()?.write(&path)?;
    assert!(std::fs::read_to_string(&path)?.contains("1000001"));
    Ok(())
}

#[test]
fn scientific_roots_rebind_and_style_without_changing_receiver_rows() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::ElementQuery, layout::LayoutRect, output::Format, Element, Layer,
    };
    let x = NumericValues::new("day", [0., 1., 2.]);
    let y = NumericValues::new("value", [3., 4., 2.]);
    let make =
        |x: &NumericValues, y: &NumericValues, opacity: f64| -> lichtung_plot::Result<Canvas> {
            let layer = Layer::new([Element::point().opacity(opacity)?.name("dot")?])
                .x(x.clone())?
                .y(y.clone())?;
            let grid = Canvas::grid(1, 1)?.panel(0, 0, &layer)?;
            let snap = grid.read_element(&grid.element_ref(ElementQuery::children(
                &grid.element_ref(ElementQuery::root())?,
            ))?)?;
            grid.panel_at(snap, ("copy", LayoutRect::pixels(20., 30., 180., 160.)?))?
                .panel_placement(Placement::boxed(layer, (210., 30., 180., 160.))?)
        };
    let original = make(&x, &y, 0.4)?;
    let full = original.get_recipe()?;
    let xx = NumericValues::new("day", [2., 7., 9., 11.]);
    let yy = NumericValues::new("value", [3., 4., 1., 2.]);
    let expected = make(&xx, &yy, 0.4)?;
    let RecipeFigure::Canvas(rebuilt) = full.build_with(&bind_numeric(&full, &xx, &yy)?)? else {
        panic!("Canvas")
    };
    assert_eq!(
        rebuilt.encode(Format::svg())?,
        expected.encode(Format::svg())?
    );
    let root = rebuilt.element_ref(ElementQuery::root().panel((0, 0).into()))?;
    assert!(rebuilt.read_element(&root)?.get_layer().is_some());
    let element = rebuilt
        .element_ref(ElementQuery::root().panel(rebuilt.free_panel_path("copy").unwrap()))?;
    assert!(rebuilt.read_element(&element)?.get_element().is_some());
    rebuilt.element_info(&element.row_slot(3))?;
    assert_eq!(
        rebuilt.get_recipe()?.bindings().len(),
        full.bindings().len()
    );
    for style in [
        original.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let styled = make(&xx, &yy, 0.9)?.apply_style(&style)?;
        assert_eq!(
            styled.encode(Format::svg())?,
            expected.encode(Format::svg())?
        );
    }
    Ok(())
}

#[test]
fn primary_and_point_snapshots_rebind_only_the_selected_declarations() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        data::SourceRows,
        elements::{ElementQuery, ElementRole, LayerSlot, PointLayer},
        output::Format,
        recipe::Bindings,
    };
    let make = |x: &NumericValues,
                y: &NumericValues,
                ids: SourceRows,
                radius: u32|
     -> lichtung_plot::Result<Canvas> {
        let plot = Plot::line(x.clone(), y.clone())
            .x_scale(lichtung_plot::coordinates::AxisScale::Log10)
            .source_rows(ids)
            .point_layer(PointLayer::new(x.clone(), y.clone()).radius(radius)?);
        let primary = plot.read_element(&plot.element_ref(LayerSlot::Primary)?)?;
        let points = plot.read_element(&plot.element_ref(LayerSlot::Added(0))?)?;
        Canvas::grid(1, 1)?.panel(0, 0, primary)?.panel_placement((
            "points",
            Placement::boxed(points, (10., 10., 300., 200.))?
                .projection_from(lichtung_plot::layout::PanelPath::from((0, 0))),
        ))
    };
    let x = NumericValues::new("x", [1., 2., 3.]);
    let y = NumericValues::new("y", [2., 4., 3.]);
    let original = make(&x, &y, SourceRows::new([11, 21, 31])?, 7)?;
    let full = original.get_recipe()?;
    let xx = NumericValues::new("x", [1., 10., 100., 1000.]);
    let yy = NumericValues::new("y", [4., 2., 8., 9.]);
    let rows = SourceRows::new([1, 99, 8, 10])?;
    let mut inputs = Bindings::new();
    for binding in full.bindings() {
        let role = binding.requirements()[0].role();
        inputs = match role.rsplit('.').next().unwrap() {
            "x" => inputs.bind(binding.name(), &xx)?,
            "y" => inputs.bind(binding.name(), &yy)?,
            "source_rows" => inputs.bind(binding.name(), rows.clone())?,
            _ => panic!("unexpected binding {role}"),
        };
    }
    let RecipeFigure::Canvas(rebuilt) = full.build_with(&inputs)? else {
        panic!("Canvas")
    };
    let root = rebuilt.element_ref(ElementQuery::root().panel((0, 0).into()))?;
    let line = rebuilt.element_ref(ElementQuery::children(&root).role(ElementRole::Line))?;
    rebuilt.element_info(&line.row_id(99))?;
    let expected = make(&xx, &yy, rows.clone(), 7)?.encode(Format::svg())?;
    assert_eq!(rebuilt.encode(Format::svg())?, expected);
    let points = rebuilt.element_ref(ElementQuery::root().panel("points".into()))?;
    let point = rebuilt.element_ref(ElementQuery::children(&points))?;
    let changed = rebuilt.edit_elements(
        [point.row_slot(2)],
        lichtung_plot::elements::ElementEdit::point_size(14.)?,
    )?;
    let RecipeFigure::Canvas(recaptured) = changed.get_recipe()?.build_with(&inputs)? else {
        panic!("Canvas")
    };
    let edited = changed.encode(Format::svg())?;
    assert_ne!(edited, expected);
    assert_eq!(recaptured.encode(Format::svg())?, edited);
    for style in [
        original.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let styled = make(&xx, &yy, rows.clone(), 2)?.apply_style(&style)?;
        assert_eq!(styled.encode(Format::svg())?, expected);
    }
    Ok(())
}

#[test]
fn alt_text_is_full_recipe_content_and_preserves_the_declaration() -> lichtung_plot::Result<()> {
    use lichtung_plot::Text;
    let alt = Text::math(r"\frac{x}{y}").alt_text("ratio");
    let drawing = Plot::drawing().title("Shown").alt_text(alt.clone());
    let RecipeFigure::Drawing(copy) = drawing.get_recipe()?.build()? else {
        panic!("drawing")
    };
    assert_eq!(copy.get_alt_text(), Some(&alt));
    assert_eq!(copy.get_title().unwrap().as_str(), "Shown");
    let canvas = Canvas::grid(1, 1)?
        .panel(0, 0, drawing)?
        .alt_text("Composite");
    let RecipeFigure::Canvas(copy) = canvas.get_recipe()?.build()? else {
        panic!("canvas")
    };
    assert_eq!(copy.get_alt_text().unwrap().as_str(), "Composite");
    let RecipeFigure::Canvas(layout) = canvas
        .get_recipe_with_scope(CanvasRecipeScope::Layout)?
        .build()?
    else {
        panic!("layout")
    };
    assert!(layout.get_alt_text().is_none());
    Ok(())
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
