use lichtung_plot::{
    data::{DataRole, PanelDraw, PanelInputs, PanelRole, SourceRows},
    elements::{ElementQuery, GuideSpec},
    layout::{FacetEmpty, FacetLayout, FacetMargin, FacetSpec, PanelPath},
    recipe::{Bindings, Recipe, RecipeFigure},
    CategoryValues as C, Faceted, NumericValues as N, Plot, Result, Theme,
};

fn faceted(figure: RecipeFigure) -> Faceted {
    let RecipeFigure::Faceted(root) = figure else {
        panic!("expected native Faceted")
    };
    root
}

#[test]
fn selector_edit_follows_acquisition_order_after_display_reversal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("panels.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.obs]
[faceted]
layout="column"
column_order=["1",1]
[[faceted.panels]]
facet=1
plot={kind="scatter",binding="obs",input={xy={x="x",y="y"}}}
[[faceted.panels]]
facet="1"
plot={kind="scatter",binding="obs",input={xy={x="x",y="y"}}}
"#,
    )?;
    let mut recipe = Recipe::read(path)?;
    recipe.set_selector("faceted.panels[1].plot.input.xy.y", "alt")?;
    let columns = vec![N::new("x", [1.]), N::new("y", [2.]), N::new("alt", [13.])];
    let root = faceted(recipe.build_with([("obs", columns)])?);
    let y = |panel| root.get_panel(&panel)?.data(DataRole::Y)?.numeric();
    assert_eq!(y(PanelPath::root().facet("1"))?.get(0), Some(Some(13.)));
    assert_eq!(y(PanelPath::root().facet(1))?.get(0), Some(Some(2.)));
    Ok(())
}

#[test]
fn a_nonportable_facet_leaves_the_existing_recipe_untouched() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("series.toml");
    std::fs::write(&file, "original")?;
    let child = Plot::scatter(N::new("x", [1.]), N::new("y", [2.])).y_tick_format(
        lichtung_plot::NumericFormat::default()
            .value_function(|_| panic!("capture ran a callback")),
    );
    let root = Plot::facet_series([("A", child)], FacetLayout::row())?;
    let error = root.recipe(&file).unwrap_err().to_string();
    assert!(error.contains("faceted.panels[0]"), "{error}");
    assert_eq!(std::fs::read_to_string(file)?, "original");
    Ok(())
}

#[test]
fn a_parent_guide_does_not_retire_with_the_styled_child() -> Result<()> {
    let plot = Plot::scatter(N::new("x", [0.]), N::new("y", [1.]));
    let root = Plot::facet_series([("A", &plot)], FacetLayout::row())?;
    let style = root
        .clone()
        .guide(GuideSpec::horizontal(1.).width(4.)?.facet("A"))
        .get_recipe()?
        .style()?;
    let target = root
        .guide(GuideSpec::horizontal(2.).facet("A"))
        .apply_style(&style)?;
    let key = PanelPath::root().facet("A");
    let replaced = target.replace_panel(&key, plot)?;
    let layers = replaced.elements(ElementQuery::root().panel(key))?;
    let guide = replaced.element_ref(ElementQuery::children(&layers[1]))?;
    assert_eq!(replaced.element_properties(&guide)?.line_width()?, Some(4.));
    Ok(())
}

#[test]
fn a_style_targeting_a_retained_hole_cannot_move_to_an_occupied_cell() -> Result<()> {
    let plot = Plot::scatter(N::new("x", [0.]), N::new("y", [1.]));
    let root = Plot::facet_series([(("N", 1), &plot), (("S", 2), &plot)], FacetLayout::grid())?;
    let kept = root.clone().facet_empty(FacetEmpty::Keep)?;
    let hole = PanelPath::root().facet(("N", 2));
    let style = kept
        .clone()
        .theme_in(hole, Theme::nature())?
        .get_recipe()?
        .style()?;
    kept.apply_style(&style)?;
    assert!(root.apply_style(&style).is_err());
    Ok(())
}

#[test]
fn a_reserved_facet_inherits_the_slot_owners_theme() -> Result<()> {
    use lichtung_plot::{
        composition::Placement,
        layout::{PanelPlacement, ReservedSlot},
        Canvas,
    };

    let line = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let root = Plot::facet_series([("A", &line)], FacetLayout::row())?;
    let holder = Canvas::grid(1, 1)?.theme(Theme::nature()).reserve(
        0,
        0,
        ReservedSlot::at_least(300., 200.)?,
    )?;
    let page = Canvas::mosaic([["site"]])?
        .theme(Theme::chi())
        .panel_named("site", holder)?
        .panel_placement(PanelPlacement::named(
            "series",
            Placement::in_slot(root, 0, 0)?.slot_owner("site")?,
        )?)?;
    let leaf = page.free_panels()[0].path().clone().facet("A");
    let style = page.get_recipe()?.style_in(leaf)?;
    assert_eq!(
        line.apply_style(&style)?.get_theme(),
        Some(&Theme::nature())
    );
    Ok(())
}

#[test]
fn repartitioning_distinguishes_the_all_key_from_the_total() -> Result<()> {
    let child = Plot::scatter(N::new("x", [0.]), N::new("y", [0.])).get_recipe()?;
    let draw = PanelDraw::recipe(&child)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let root = Plot::facet_map(
        FacetSpec::row(C::new("site", ["all"])?),
        PanelInputs::new()
            .numeric(DataRole::X, N::new("x", [1.]))?
            .numeric(DataRole::Y, N::new("y", [2.]))?
            .source_rows(SourceRows::new([10])?)?,
        draw,
    )?
    .facet_margins(["site"])?;
    let fresh = Bindings::new()
        .bind("facet_rows_0", C::new("site", ["B", "all"])?)?
        .bind("x", N::new("x", [2., 1.]))?
        .bind("y", N::new("y", [4., 3.]))?
        .bind("source_rows", SourceRows::new([20, 10])?)?;
    let rebuilt = faceted(root.get_recipe()?.build_with(&fresh)?);
    let ids = |path| -> Result<_> {
        Ok(rebuilt
            .get_panel(&path)?
            .data(DataRole::Y)?
            .source_rows()
            .unwrap()
            .as_slice()
            .to_vec())
    };
    assert_eq!(ids(PanelPath::root().facet("all"))?, [10]);
    assert_eq!(
        ids(PanelPath::root().facet(FacetMargin::total()))?,
        [20, 10]
    );
    Ok(())
}

fn indexed_scatter() -> Result<Faceted> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("wide.toml");
    std::fs::write(
        &file,
        r#"recipe_version="0.7.0"
[bindings.obs]
[plot]
kind="scatter"
input.indexed={binding="obs",y={numeric_only=true}}
facet.column={generated="columns"}
"#,
    )?;
    let column = N::new("display", [8.]).with_field_key(7.into(), "display");
    let RecipeFigure::Scatter(parent) = Recipe::read(file)?.build_with([("obs", vec![column])])?
    else {
        panic!("expected scatter")
    };
    let child = Plot::scatter(N::new("x", [0.]), N::new("y", [0.])).get_recipe()?;
    parent.map_facets(
        PanelDraw::recipe(&child)
            .bind("x", PanelRole::X)?
            .bind("y", PanelRole::Y)?,
    )
}

#[test]
fn a_string_column_cannot_inherit_the_missing_integer_columns_edit() -> Result<()> {
    let root = indexed_scatter()?.theme_in(PanelPath::root().facet(7), Theme::science())?;
    let stale = Bindings::new().bind("obs", vec![N::new("7", [1.])])?;
    let error = root
        .get_recipe()?
        .build_with(&stale)
        .err()
        .expect("missing edited key");
    assert!(
        error.to_string().contains("faceted.map.edits[0]"),
        "{error}"
    );
    Ok(())
}

#[test]
fn new_generated_columns_repeat_estimate_status_by_source_row() -> Result<()> {
    use lichtung_plot::{
        data::{
            CapturedValue,
            EstimateStatus::{Estimated, NotEstimable},
            EstimateStatusBinding, PanelDraw, PanelInputs, PanelRole,
        },
        layout::{FacetMargin, FacetMarginMode},
        plots::CoefficientInput,
        CategoryValues,
    };
    let root = indexed_scatter()?;
    let attached = PanelInputs::new()
        .category("term", CategoryValues::new("term", ["A"])?)?
        .numeric("beta", N::new("beta", [5.]))?
        .estimate_status(
            "state",
            EstimateStatusBinding::new([Estimated]).repeat_rows(1)?,
        )?;
    let data = attached.constructor_data(root.mapped_inputs(), false)?;
    let recipe = Plot::coefficient(
        data.category("term")?,
        CoefficientInput::estimates(data.numeric("beta")?),
    )
    .with_estimate_status(data.estimate_status("state")?)
    .get_recipe()?;
    let draw = attached.attach_to(PanelDraw::recipe(&recipe).bind("data", PanelRole::Data)?)?;
    let root = root.facet_margins_draw(["Variable"], FacetMarginMode::Nested, draw)?;
    let statuses = [NotEstimable, Estimated];
    let changed = Bindings::new()
        .bind("obs", vec![N::new("a", [1., 2.]), N::new("b", [3., 4.])])?
        .bind("term", CategoryValues::new("term", ["A", "B", "C", "D"])?)?
        .bind(
            "beta",
            N::nullable("beta", [None, None, Some(2.), Some(3.)]),
        )?
        .bind("estimate_status", &statuses[..])?;
    let rebuilt = faceted(root.get_recipe()?.build_with(&changed)?);
    let total = rebuilt.get_panel(&PanelPath::root().facet(FacetMargin::total()))?;
    let actual = total.get_estimate_status().unwrap();
    assert_eq!(
        actual.statuses(),
        [NotEstimable, NotEstimable, Estimated, Estimated]
    );
    assert_eq!(
        (actual.source_slot(3), actual.row_slot(3)),
        (Some(1), Some(3))
    );
    Ok(())
}
