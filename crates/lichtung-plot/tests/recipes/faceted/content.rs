use super::*;
use lichtung_plot::{
    composition::{CompositionPlan, Placement},
    coordinates::IntoDataPosition,
    data::{PanelData, PanelDraw, PanelInputs, PanelRole, SourceRows},
    layout::{FacetMargin, FacetSpec},
    recipe::CanvasRecipeScope,
    Canvas, CategoryValues as C,
};

fn canvas(figure: RecipeFigure) -> Canvas {
    let RecipeFigure::Canvas(canvas) = figure else {
        panic!("expected native Canvas")
    };
    canvas
}

fn mapped() -> Result<Faceted> {
    let child = Plot::scatter(N::new("x", [0.]), N::new("y", [0.])).get_recipe()?;
    Plot::facet_map(
        FacetSpec::column(C::new("site", ["A", "B"])?),
        PanelInputs::new()
            .numeric(DataRole::X, N::new("x", [1., 2.]))?
            .numeric(DataRole::Y, N::new("y", [3., 4.]))?
            .source_rows(SourceRows::new([10, 20])?)?,
        PanelDraw::recipe(&child)
            .bind("x", PanelRole::X)?
            .bind("y", PanelRole::Y)?,
    )
}

#[test]
fn nested_series_uses_acquisition_ordinals_and_keeps_mounted_edits() -> Result<()> {
    let child = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 4.]))
        .default_theme(Theme::publication());
    let root = Plot::facet_series(
        [(("N", 1), &child), (("S", 2), &child), (("N", 2), &child)],
        FacetLayout::grid(),
    )?
    .row_order(["S", "N"])?
    .column_order([2, 1])?
    .facet_scales(FacetScales::Free)?
    .theme(Theme::nature())
    .default_theme(Theme::science())
    .theme_in(PanelPath::root().facet(("S", 2)), Theme::chi())?
    .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "before")?.facet(("S", 2)))?;
    let branch = Canvas::mosaic([["survey"]])?.panel_named("survey", root)?;
    let path = PanelPath::from("branch")
        .panel_named("survey")
        .facet(("S", 2));
    let page = Canvas::mosaic([["branch"]])?
        .panel_named("branch", branch)?
        .size(1280, 900);
    let note = |page: &Canvas| {
        let layers = page.elements(ElementQuery::root().panel(path.clone()))?;
        page.element_ref(ElementQuery::children(layers.last().unwrap()))
    };
    let target = note(&page)?;
    let edited = page.edit_elements([target], [ElementEdit::text("after")])?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("page.toml");
    edited.recipe(&file)?;
    let recipe = Recipe::read(&file)?;
    let mut bindings = Bindings::new();
    for i in 0..3 {
        let name = format!("branch_survey_facet_{i}");
        bindings = bindings
            .bind(format!("{name}_x"), N::new("x", [1., 2.]))?
            .bind(
                format!("{name}_y"),
                N::new("y", [10. * f64::from(i), 20. * f64::from(i)]),
            )?;
    }
    assert_eq!(recipe.bindings().len(), 6);
    assert!(binding_roles(&recipe).contains(&(
        "branch_survey_facet_1_y".into(),
        "canvas.panels[0].canvas.panels[0].faceted.panels[1].plot.input.xy.y".into()
    )));
    let rebuilt = canvas(recipe.build_with(&bindings)?);
    let again = rebuilt.get_recipe()?;
    assert_eq!(binding_roles(&recipe), binding_roles(&again));
    let rebuilt = canvas(again.build_with(&bindings)?);
    let panel = rebuilt.get_panel(&path)?;
    assert_eq!(
        projected_numbers(&panel.data(DataRole::Y)?.numeric()?),
        [10., 20.]
    );
    assert_eq!(panel.get_theme(), Some(&Theme::chi()));
    assert_eq!(panel.get_default_theme(), Some(&Theme::publication()));
    assert_eq!(
        rebuilt.element_properties(&note(&rebuilt)?)?.text()?,
        Some(Text::new("after"))
    );
    let frame = rebuilt.render_for_picking()?;
    let first = frame.project_in(&path, (2., 20.))?.unwrap();
    let last = frame
        .project_in(
            &PanelPath::from("branch")
                .panel_named("survey")
                .facet(("N", 1)),
            (1., 0.),
        )?
        .unwrap();
    assert!(first.0 < last.0 && first.1 < last.1);
    Ok(())
}

#[test]
fn mapped_mounts_and_placement_repartition_independently() -> Result<()> {
    let root = mapped()?
        .facet_margins(["site"])?
        .theme_in(PanelPath::root().facet("B"), Theme::nature())?;
    let page = Canvas::mosaic([["left", "right"]])?
        .panel_named("left", &root)?
        .panel_named("right", &root)?
        .size(2800, 700);
    let plan = CompositionPlan::new(page, [Placement::at(&root, (0., 0.))?])?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("plan.toml");
    plan.recipe(&file)?;
    let recipe = Recipe::read(file)?;
    let mut bindings = Bindings::new();
    for (prefix, path, keys, y) in [
        ("base_left", "base.canvas.panels[0]", ["B", "A", "B"], 30.),
        ("base_right", "base.canvas.panels[1]", ["A", "B", "A"], 50.),
        ("placement_0", "placements[0]", ["B", "B", "A"], 70.),
    ] {
        let owner = format!("{path}.faceted");
        for suffix in ["facet_columns_0", "x", "y", "source_rows"] {
            let key = format!("{prefix}_{suffix}");
            let info = recipe.bindings().iter().find(|b| b.name() == key).unwrap();
            let [req] = info.requirements() else {
                panic!("independent roles")
            };
            assert!(req.role().starts_with(&format!("{owner}.map.")));
            assert_eq!(req.shape(), [format!("{owner}.rows")]);
        }
        bindings = bindings
            .bind(format!("{prefix}_facet_columns_0"), C::new("site", keys)?)?
            .bind(format!("{prefix}_x"), N::new("x", [1., 2., 3.]))?
            .bind(format!("{prefix}_y"), N::new("y", [y, y + 1., y + 2.]))?
            .bind(
                format!("{prefix}_source_rows"),
                SourceRows::new([101, 202, 303])?,
            )?;
    }
    let plan = recipe.composition_with(&bindings)?;
    let again = plan.get_recipe()?;
    assert_eq!(binding_roles(&recipe), binding_roles(&again));
    let frame = again.composition_with(&bindings)?.render_for_picking()?;
    for (panel, placement, id, x, y) in [
        (PanelPath::from((0, 0)).facet("B"), None, 303, 3., 32.),
        (PanelPath::from((0, 1)).facet("B"), None, 202, 2., 51.),
        (PanelPath::root().facet("B"), Some(0), 202, 2., 71.),
        (
            PanelPath::root().facet(FacetMargin::total()),
            Some(0),
            303,
            3.,
            72.,
        ),
    ] {
        let mark = frame
            .elements()
            .iter()
            .find(|m| {
                m.panel() == &panel
                    && m.placement_index() == placement
                    && m.source_rows().is_some_and(|s| s.as_slice() == [id])
            })
            .unwrap();
        assert_eq!(mark.data_position(), Some(&(x, y).into_data_position()?));
    }
    Ok(())
}

#[test]
fn native_mount_keeps_its_binding_and_layout_skips_opaque_draws() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("native.toml");
    std::fs::write(
        &file,
        r#"recipe_version="0.5.0"
[bindings.model]
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,name="study",native={binding="model"}}]
[base]
native={binding="model"}
[[placements]]
native={binding="model"}
at=[0,0]
"#,
    )?;
    let recipe = Recipe::read(file)?;
    let plan = recipe
        .composition_with([("model", mapped()?)])?
        .get_recipe()?;
    assert_eq!(
        binding_roles(&plan),
        [
            ("model".into(), "base.native".into()),
            ("model".into(), "placements[0].native".into()),
        ]
    );
    let page = canvas(recipe.build_with([("model", mapped()?)])?);
    let again = page.get_recipe()?;
    assert_eq!(
        binding_roles(&again),
        [("model".into(), "canvas.panels[0].native".into())]
    );
    let edited = page.axis_in(
        PanelPath::from("study").facet("B"),
        AxisRef::X,
        AxisOptions::new().limits(0., 10.)?,
    )?;
    let detached = edited.get_recipe()?;
    assert!(detached.bindings().iter().all(|b| b.name() != "model"));
    let child = Plot::line(N::new("x", [1., 2.]), N::new("y", [90., 80.]));
    let series = Plot::facet_series([("C", &child)], FacetLayout::row())?;
    let page = canvas(again.build_with([("model", &series)])?);
    let key = PanelPath::from("study").facet("C");
    assert_eq!(
        projected_numbers(&page.get_panel(&key)?.data(DataRole::Y)?.numeric()?),
        [90., 80.]
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let opaque = child
        .facet(FacetSpec::row(C::new("site", ["C", "D"])?))
        .map_facets(move |s: &PanelData| {
            count.fetch_add(1, Relaxed);
            Ok(Plot::scatter(s.x()?, s.y()?))
        })?;
    let page = Canvas::mosaic([["study"]])?.panel_named("study", &opaque)?;
    assert!(opaque
        .get_recipe_with_scope(lichtung_plot::recipe::PlotRecipeScope::Style)
        .is_err());
    assert!(page
        .get_recipe_with_scope(CanvasRecipeScope::Style)
        .is_err());
    assert!(mapped()?.get_recipe()?.style().is_err());
    let err = page.get_recipe().unwrap_err().to_string();
    assert!(err.contains("canvas.panels[0].faceted.map.draw"), "{err}");
    assert!(again.build_with([("model", &opaque)]).is_err());
    let layout = page.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let filled = canvas(layout.build()?).panel_named("study", series)?;
    assert_eq!(
        projected_numbers(&filled.get_panel(&key)?.data(DataRole::Y)?.numeric()?),
        [90., 80.]
    );
    assert_eq!(calls.load(Relaxed), 2);
    Ok(())
}

#[test]
fn wide_mount_scopes_cell_dimensions_and_retrains_subtotals() -> Result<()> {
    let root = map_wide_scatter(
        r#"wide={binding="obs",x="x",y={keys=["v","w"]}}"#,
        &Bindings::new().bind(
            "obs",
            vec![N::new("x", [1.]), N::new("v", [2.]), N::new("w", [3.])],
        )?,
    )?
    .facet_margins(["Variable"])?
    .facet_scales(FacetScales::Free)?;
    let key = PanelPath::from("wide").facet(FacetMargin::total());
    let recipe = Canvas::mosaic([["wide"]])?
        .panel_named("wide", root)?
        .axis_in(key.clone(), AxisRef::Y, AxisOptions::new().limits(0., 20.)?)?
        .range_group(
            AxisRef::X,
            [key.clone(), PanelPath::from("wide").facet("v")],
        )?
        .get_recipe()?;
    let [obs] = recipe.bindings() else {
        panic!("expected one table")
    };
    let owner = "canvas.panels[0].faceted";
    assert!(obs
        .requirements()
        .iter()
        .any(|r| r.shape() == [format!("{owner}.rows"), format!("{owner}.columns")]));
    assert!(obs
        .requirements()
        .iter()
        .all(|r| r.shape().iter().all(|s| s.starts_with(owner))));
    let values = Bindings::new().bind(
        "obs",
        vec![
            N::new("w", [8., 9.]),
            N::new("x", [4., 5.]),
            N::new("v", [6., 7.]),
        ],
    )?;
    let page = canvas(recipe.build_with(&values)?);
    let total = page.get_panel(&key)?;
    let frame = page.render_for_picking()?;
    let bounds = frame
        .output()
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(&key))?;
    let point = frame.project_in(&key, (4., 15.))?.unwrap();
    assert!((bounds.top()..bounds.top() + bounds.height()).contains(&point.1));
    assert_eq!(
        projected_numbers(&total.data(DataRole::Y)?.numeric()?),
        [6., 8., 7., 9.]
    );
    assert_eq!(
        projected_numbers(&total.data(DataRole::X)?.numeric()?),
        [4., 4., 5., 5.]
    );
    Ok(())
}

#[test]
fn replaced_mapped_draw_releases_its_last_nested_mount_on_a_small_stack() -> Result<()> {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| -> Result<()> {
            let base = Plot::scatter(N::new("x", [1.]), N::new("y", [2.]));
            let mut tree = base.clone();
            for _ in 0..1000 {
                let root = Plot::facet_map(
                    FacetSpec::row(C::new("site", ["A"])?),
                    [N::new("value", [1.])],
                    tree,
                )?
                .replace_panel(&PanelPath::root().facet("A"), &base)?;
                let page = Canvas::grid(1, 1)?.panel(0, 0, root)?;
                tree = base.clone().component(Placement::at(page, (0., 0.))?)?;
            }
            drop(tree);
            Ok(())
        })?
        .join()
        .unwrap()
}

#[test]
fn series_style_matches_original_keys_and_resolves_selected_theme_through_canvas() -> Result<()> {
    use lichtung_plot::recipe::PlotRecipeScope;
    let line = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]))
        .default_theme(Theme::chi())
        .title("January");
    let marked = line.clone().theme(Theme::science());
    let source = Plot::facet_series([("A", &line), ("B", &marked)], FacetLayout::row())?
        .default_theme(Theme::nature());
    let receiver = Plot::line(N::new("x", [1., 2.]), N::new("y", [15., 22.]))
        .theme(Theme::nature())
        .default_theme(Theme::science())
        .title("February");
    let target = Plot::facet_series([("B", &receiver), ("A", &receiver)], FacetLayout::column())?
        .default_theme(Theme::chi())
        .facet_scales(FacetScales::Free)?;
    let a = PanelPath::root().facet("A");
    let b = PanelPath::root().facet("B");
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert!(style.bindings().is_empty() && style.build().is_err());
        let result = target.clone().apply_style(&style)?;
        assert_eq!(result.get_theme(), Some(&Theme::nature()));
        assert_eq!(result.get_default_theme(), Some(&Theme::chi()));
        assert_eq!(result.get_panel(&b)?.get_theme(), Some(&Theme::science()));
        let child = result.get_panel(&a)?;
        assert_eq!(child.get_theme(), None);
        assert_eq!(child.get_default_theme(), Some(&Theme::science()));
        assert_eq!(child.get_title(), Some(&Text::new("February")));
        assert_eq!(
            projected_numbers(&child.data(DataRole::Y)?.numeric()?),
            [15., 22.]
        );
        assert_eq!(
            receiver
                .clone()
                .apply_style(&style.style_in(&a)?)?
                .get_theme(),
            Some(&Theme::nature())
        );
        assert!(style.style_in((0, 0)).is_err());
    }
    let page = |root: Faceted| {
        Canvas::mosaic([["outer"]])?.panel_named(
            "outer",
            Canvas::mosaic([["study"]])?
                .theme(Theme::publication())
                .panel_named("study", root)?,
        )
    };
    let original = page(source)?.theme(Theme::science());
    let branch = PanelPath::from("outer").panel_named("study");
    let leaf = branch.clone().facet("A");
    for recipe in [
        original.get_recipe()?,
        original.get_recipe_with_scope(CanvasRecipeScope::Style)?,
    ] {
        let selected = target.clone().apply_style(&recipe.style_in(&branch)?)?;
        assert_eq!(selected.get_theme(), Some(&Theme::publication()));
        assert_eq!(selected.get_panel(&a)?.get_theme(), None);
        assert_eq!(
            receiver
                .clone()
                .apply_style(&recipe.style_in(&leaf)?)?
                .get_theme(),
            Some(&Theme::publication())
        );
        let changed = page(target.clone().theme(Theme::chi()))?.apply_style(&recipe.style()?)?;
        assert_eq!(changed.get_panel(&leaf)?.get_theme(), None);
        assert_eq!(
            receiver
                .clone()
                .apply_style(&changed.get_recipe()?.style_in(&leaf)?)?
                .get_theme(),
            Some(&Theme::publication())
        );
    }
    Ok(())
}

#[test]
fn faceted_template_and_slot_style_require_matching_roles_and_inherit_the_slot_owner() -> Result<()>
{
    use lichtung_plot::layout::{PanelPlacement, ReservedSlot};
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("style.toml");
    let template = Recipe::template("faceted_style")?;
    std::fs::write(&file, &template)?;
    let line = Plot::line(N::new("x", [1., 2.]), N::new("y", [2., 4.]));
    let points = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [2., 4.]));
    let panels: [(&str, &dyn FacetPlotSource); 2] = [("observations", &points), ("trend", &line)];
    let root = Plot::facet_series(panels, FacetLayout::row())?;
    root.clone().apply_style(&file)?;
    for invalid in [
        template.replace("observations", "trend"),
        template.replace("theme =", "default_theme ="),
    ] {
        std::fs::write(&file, invalid)?;
        assert!(Recipe::read(&file).is_err());
    }
    let page = |root: Faceted| {
        let holder = Canvas::grid(1, 1)?.theme(Theme::nature()).reserve(
            0,
            0,
            ReservedSlot::at_least(500., 400.)?,
        )?;
        Canvas::mosaic([["region"]])?
            .theme(Theme::chi())
            .panel_named("region", holder)?
            .panel_placement(PanelPlacement::named(
                "series",
                Placement::in_slot(root, 0, 0)?.slot_owner("region")?,
            )?)
    };
    let source = page(root.clone().default_theme(Theme::science()))?;
    let leaf = source.free_panels()[0].path().clone().facet("trend");
    let target = page(root.theme(Theme::publication()))?;
    for style in [
        source.get_recipe()?.style()?,
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
    ] {
        let styled = target.clone().apply_style(&style)?;
        let selected = styled.get_recipe()?.style_in(&leaf)?;
        assert_eq!(
            line.clone().apply_style(&selected)?.get_theme(),
            Some(&Theme::nature())
        );
    }
    Ok(())
}

#[test]
fn sparse_style_keeps_parent_guide_ownership_and_requires_the_empty_crossing() -> Result<()> {
    use lichtung_plot::{layout::FacetEmpty, recipe::PlotRecipeScope};
    let plot = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let root = Plot::facet_series([(("N", 1), &plot), (("S", 2), &plot)], FacetLayout::grid())?;
    let key = PanelPath::root().facet(("S", 2));
    let hole = PanelPath::root().facet(("N", 2));
    let source = root
        .clone()
        .facet_empty(FacetEmpty::Keep)?
        .theme_in(hole, Theme::nature())?
        .guide(GuideSpec::horizontal(1.).width(4.)?.facet(("S", 2)));
    let target = root.guide(GuideSpec::horizontal(2.).facet(("S", 2)));
    for style in [
        source.get_recipe()?.style()?,
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
    ] {
        assert!(target.clone().apply_style(&style).is_err());
        let applied = target
            .clone()
            .facet_empty(FacetEmpty::Keep)?
            .apply_style(&style)?;
        assert!(applied.clone().facet_empty(FacetEmpty::Drop).is_err());
        let replaced = applied.replace_panel(&key, &plot)?;
        let layers = replaced.elements(ElementQuery::root().panel(key.clone()))?;
        let guide = replaced.element_ref(ElementQuery::children(&layers[1]))?;
        assert_eq!(replaced.element_properties(&guide)?.line_width()?, Some(4.));
    }
    Ok(())
}
