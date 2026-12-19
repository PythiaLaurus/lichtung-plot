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
        r#"recipe_version="0.6.0"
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
    assert!(mapped()?.get_recipe()?.style()?.bindings().is_empty());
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

#[test]
fn empty_notes_and_regional_controls_keep_target_content_and_follow_replacement() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetEmpty, MarginalRegion::Joint},
        recipe::PlotRecipeScope,
        text::{TextAlignment, TextPosition},
    };
    let v = N::new("x", [1., 2.]);
    let joint = Plot::marginal(v.clone(), v.clone()).joint(Plot::scatter(v.clone(), v))?;
    let root = Plot::facet_series(
        [(("N", 1), &joint), (("S", 2), &joint)],
        FacetLayout::grid(),
    )?
    .facet_empty(FacetEmpty::Keep)?;
    let facet = PanelPath::root().facet(("N", 1));
    let local = PanelPath::root().marginal(Joint);
    let panel = facet.prefixed(&local);
    let note = |text: Text| {
        Ok::<_, lichtung_plot::Error>(
            PlotTextAnnotation::at(TextPosition::axes(0.3, 0.6)?, text)?.facet(("S", 1)),
        )
    };
    let source = root
        .clone()
        .text_annotation(note(Text::new("old note").alignment(TextAlignment::End))?)?
        .theme_in(panel.clone(), Theme::nature())?
        .axis_in(
            panel.clone(),
            AxisRef::X,
            AxisOptions::new()
                .label(Text::new("source axis").alignment(TextAlignment::End))
                .limits(0., 5.)?,
        )?;
    let target = root
        .clone()
        .text_annotation(note(Text::new("target note"))?)?
        .axis_in(
            panel,
            AxisRef::X,
            AxisOptions::new().label("target axis").limits(0., 9.)?,
        )?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("edited.toml");
    for style in [
        source.get_recipe()?.style()?,
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
    ] {
        assert!(root.clone().apply_style(&style).is_err());
        let styled = target
            .clone()
            .apply_style(&style)?
            .replace_panel(&facet, &joint)?;
        let child = styled
            .get_panel(&facet)?
            .try_into_family::<kind::MappedMarginal>()?;
        assert_eq!(child.get_theme_in(&local)?, Some(&Theme::nature()));
        styled.recipe(&file)?;
        let text = std::fs::read_to_string(&file)?;
        assert!(text.contains("target note") && text.contains("target axis"));
        assert!(!text.contains("source axis") && !text.contains("old note"));
        assert!(text.matches("alignment = \"end\"").count() >= 2, "{text}");
    }
    Ok(())
}

#[test]
fn projected_draw_style_survives_rebinding_new_totals_and_full_rebuild() -> Result<()> {
    use lichtung_plot::recipe::PlotRecipeScope;
    let template = Plot::scatter(N::new("x", [0.]), N::new("y", [0.]))
        .theme(Theme::nature())
        .get_recipe()?;
    let b = PanelPath::root().facet("B");
    let source = Plot::facet_map(
        FacetSpec::column(C::new("site", ["B", "A"])?),
        PanelInputs::new()
            .numeric(DataRole::X, N::new("x", [9., 8.]))?
            .numeric(DataRole::Y, N::new("y", [5., 6.]))?,
        PanelDraw::recipe(&template)
            .bind("x", PanelRole::X)?
            .bind("y", PanelRole::Y)?,
    )?
    .theme_in(b.clone(), Theme::science())?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("map.toml");
    source.recipe(&file)?;
    for style in [
        Recipe::read(&file)?.style()?,
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
    ] {
        assert!(style.bindings().is_empty());
        let styled = mapped()?
            .default_theme(Theme::chi())
            .apply_style(&style)?
            .source_rows(SourceRows::new([31, 32])?)?
            .facet_margins(["site"])?;
        let total = PanelPath::root().facet(FacetMargin::total());
        assert_eq!(styled.get_default_theme(), Some(&Theme::chi()));
        assert_eq!(styled.get_theme(), Some(&Theme::publication()));
        assert_eq!(styled.get_panel(&b)?.get_theme(), Some(&Theme::science()));
        assert_eq!(
            styled.get_panel(&total)?.get_theme(),
            Some(&Theme::nature())
        );
        assert_eq!(
            projected_numbers(&styled.get_panel(&total)?.data(DataRole::Y)?.numeric()?),
            [3., 4.]
        );
        styled.recipe(&file)?;
        let full = Recipe::read(&file)?;
        assert!(full.style()?.bindings().is_empty());
        let inputs = Bindings::new()
            .bind("facet_columns_0", C::new("site", ["B", "C"])?)?
            .bind("x", N::new("x", [10., 20.]))?
            .bind("y", N::new("y", [12., 22.]))?
            .bind("source_rows", SourceRows::new([21, 22])?)?;
        let rebuilt = faceted(full.build_with(&inputs)?);
        assert_eq!(rebuilt.get_panel(&b)?.get_theme(), Some(&Theme::science()));
        assert_eq!(
            rebuilt
                .get_panel(&PanelPath::root().facet("C"))?
                .get_theme(),
            Some(&Theme::nature())
        );
        assert_eq!(
            rebuilt.get_panel(&total)?.get_theme(),
            Some(&Theme::nature())
        );
    }
    Ok(())
}

#[test]
fn mapped_draw_styles_match_real_margins_replacements_and_overlay_roles() -> Result<()> {
    use lichtung_plot::layout::{FacetMapMode, FacetMarginMode};
    let b = PanelPath::root().facet("B");
    let make = |v: f64, source: bool| -> Result<Faceted> {
        let points = |theme| {
            let p = Plot::scatter(N::new("x", [1.]), N::new("y", [v])).default_theme(if source {
                Theme::publication()
            } else {
                Theme::chi()
            });
            if source {
                p.theme(theme)
            } else {
                p
            }
        };
        mapped()?
            .map_facets(points(Theme::nature()), b.clone(), FacetMapMode::Replace)?
            .map_facets(points(Theme::chi()), b.clone(), FacetMapMode::Overlay)?
            .facet_margins_draw(["site"], FacetMarginMode::Nested, points(Theme::science()))
    };
    let source = make(1., true)?;
    let style = source.get_recipe()?.style()?;
    let target = make(8., false)?;
    let styled = target
        .clone()
        .apply_style(&style)?
        .source_rows(SourceRows::new([11, 12])?)?;
    for (key, theme) in [
        (&b, Theme::nature()),
        (
            &PanelPath::root().facet(FacetMargin::total()),
            Theme::science(),
        ),
    ] {
        let plot = styled.get_panel(key)?;
        assert_eq!(plot.get_theme(), Some(&theme));
        assert_eq!(plot.get_default_theme(), Some(&Theme::chi()));
        assert_eq!(projected_numbers(&plot.data(DataRole::Y)?.numeric()?), [8.]);
    }
    let (draw, _) = styled.mapped_active_overlay_draws(&b)?.next().unwrap();
    assert_eq!(draw.get_plot().unwrap().get_theme(), Some(&Theme::chi()));
    assert!(mapped()?
        .facet_margins(["site"])?
        .apply_style(&style)
        .is_err());
    assert_eq!(target.get_panel(&b)?.get_theme(), None);
    Ok(())
}

#[test]
fn mapped_canvas_slots_keep_independent_keyed_plots_and_reject_late_mismatch() -> Result<()> {
    let a = PanelPath::root().facet("A");
    let detached = |v, theme: Option<Theme>| {
        let line = Plot::line(N::new("x", [1., 2.]), N::new("y", [v, v])).theme(theme);
        mapped()?.replace_panel(&a, &line)
    };
    let page = |left: Faceted, right: Faceted| {
        Canvas::mosaic([["left", "right"]])?
            .panel_named("left", left)?
            .panel_named("right", right)
    };
    let source = page(
        detached(1., Some(Theme::nature()))?,
        detached(2., Some(Theme::science()))?,
    )?;
    let target = page(detached(7., None)?, detached(9., None)?)?;
    let bad = page(detached(7., None)?, mapped()?)?;
    for style in [
        source.get_recipe()?.style()?,
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
    ] {
        assert!(bad.clone().apply_style(&style).is_err());
        assert_eq!(
            bad.get_panel(&PanelPath::from("left").facet("A"))?
                .get_theme(),
            None
        );
        let result = target.clone().apply_style(&style)?;
        for (slot, theme, value) in [
            ("left", Theme::nature(), 7.),
            ("right", Theme::science(), 9.),
        ] {
            let path = PanelPath::from(slot).facet("A");
            let child = result.get_panel(&path)?;
            assert_eq!(child.get_theme(), Some(&theme));
            assert_eq!(
                projected_numbers(&child.data(DataRole::Y)?.numeric()?),
                [value, value]
            );
            assert_eq!(
                Plot::line(N::new("x", [1.]), N::new("y", [1.]))
                    .apply_style(&style.style_in(&path)?)?
                    .get_theme(),
                Some(&theme)
            );
        }
        assert_eq!(
            binding_roles(&result.get_recipe()?),
            binding_roles(&target.get_recipe()?)
        );
    }
    Ok(())
}

#[test]
fn projected_regional_snapshot_styles_follow_the_receiver_after_rebinding() -> Result<()> {
    use lichtung_plot::{data::IntoPanelDraw, layout::MarginalRegion};
    let make = |value, theme: Option<Theme>| -> Result<Faceted> {
        let child = Plot::scatter(N::new("x", [0.]), N::new("y", [value]))
            .theme(theme)
            .title("joint");
        let inner = Plot::marginal(N::new("x", [1., 2.]), N::new("y", [2., 3.])).get_recipe()?;
        let draw = PanelDraw::recipe(&inner)
            .bind("x", PanelRole::X)?
            .bind("y", PanelRole::Y)?
            .region_plot("joint", child.into_panel_draw())?;
        Plot::facet_map(
            FacetSpec::column(C::new("site", ["B", "B"])?),
            PanelInputs::new()
                .numeric(DataRole::X, N::new("x", [1., 2.]))?
                .numeric(DataRole::Y, N::new("y", [3., 4.]))?,
            draw,
        )
    };
    let style = make(1., Some(Theme::science()))?.get_recipe()?.style()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    style.write(&path)?;
    let mut doc = std::fs::read_to_string(&path)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let title = toml_edit::value(
        r#"{layout={frame={fill={kind="tile",size=[10,6],asset="tile.svg"}}}}"#
            .parse::<toml_edit::Value>()
            .unwrap(),
    );
    doc["faceted"]["map"]["draw"]["region_plots"]["joint"]["title"] = title.clone();
    std::fs::write(&path, doc.to_string())?;
    let style = Recipe::read(&path)?;
    let asset = dir.path().join("tile.svg");
    std::fs::write(
        &asset,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="6"><circle cx="3" cy="3" r="2"/></svg>"#,
    )?;
    let target = make(8., None)?.apply_style(&style)?;
    std::fs::remove_file(asset)?;
    // Only the independent regional snapshot can adopt a file. Neither
    // projected styles nor persisted Full appearances may introduce one.
    doc["faceted"]["map"]["draw"]["recipe"]["title"] = title.clone();
    std::fs::write(&path, doc.to_string())?;
    assert!(Recipe::read(&path)
        .unwrap_err()
        .to_string()
        .contains("local asset file"));
    target.recipe(&path)?;
    let mut full = std::fs::read_to_string(&path)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    full["faceted"]["map"]["draw"]["appearance"]["title"] = title;
    std::fs::write(&path, full.to_string())?;
    assert!(Recipe::read(&path)
        .unwrap_err()
        .to_string()
        .contains("local asset file"));
    let local = PanelPath::root().marginal(MarginalRegion::Joint);
    for owner in [
        target.clone(),
        target.source_rows(SourceRows::new([11, 12])?)?,
    ] {
        let host = owner
            .get_panel(&PanelPath::root().facet("B"))?
            .try_into_family::<kind::MappedMarginal>()?;
        let region = host.get_panel(&local)?;
        region
            .render()?
            .encode(lichtung_plot::output::Format::svg())?;
        assert_eq!(region.get_theme(), Some(&Theme::science()));
        assert_eq!(
            projected_numbers(&region.data(DataRole::Y)?.numeric()?),
            [8.]
        );
    }
    Ok(())
}

fn mapped_groups(draw: PanelDraw) -> Result<Faceted> {
    Plot::facet_map(
        FacetSpec::column(C::new("site", ["A", "B", "A"])?),
        PanelInputs::new()
            .numeric(DataRole::X, N::new("x", [1., 2., 3.]))?
            .numeric(DataRole::Y, N::new("y", [3., 4., 5.]))?,
        draw,
    )
}

#[test]
fn mapped_root_edits_follow_the_draw_and_original_facet_across_remounts() -> Result<()> {
    use lichtung_plot::{
        elements::{Element, LayerOrder, LayerSlot},
        layout::FacetMapMode,
    };
    let scatter = Plot::scatter(N::new("x", [0.]), N::new("y", [0.]))
        .add(Element::group([
            Element::text("old"),
            Element::text("drop"),
            Element::text("third"),
        ]))?
        .add(Element::text("remove layer"))?;
    let draw = PanelDraw::recipe(&scatter.get_recipe()?)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let a = PanelPath::root().facet("A");
    let b = PanelPath::root().facet("B");
    let layer = |panel: &PanelPath, slot| {
        ElementQuery::root()
            .panel(panel.clone())
            .slot(LayerSlot::Added(slot))
    };
    let children = |root: &Faceted, panel: &PanelPath| {
        let group =
            root.element_ref(ElementQuery::children(&root.element_ref(layer(panel, 0))?))?;
        root.elements(ElementQuery::children(&group))
    };
    let root = mapped_groups(draw.clone())?.column_order(["B", "A"])?;
    let refs = children(&root, &a)?;
    let drop = root.element_ref(layer(&a, 1))?;
    let root = root
        .move_elements([refs[2].clone()], LayerOrder::Below)?
        .remove_elements([refs[1].clone()])?
        .remove_elements([drop])?
        .replace_element(&refs[0], Element::text("edited"))?
        .edit_elements([refs[2].clone()], [ElementEdit::visible(false)])?
        .apply_style(&mapped_groups(draw.clone())?.get_recipe()?.style()?)?;
    let check = |root: &Faceted| -> Result<()> {
        let refs = children(root, &a)?;
        assert_eq!(refs.len(), 2);
        assert!(!root.element_info(&refs[0])?.visible());
        assert_eq!(
            root.element_properties(&refs[1])?.text()?,
            Some(Text::new("edited"))
        );
        assert!(root.element_ref(layer(&a, 1)).is_err());
        assert_eq!(children(root, &b)?.len(), 3);
        assert!(root.element_ref(layer(&b, 1)).is_ok());
        Ok(())
    };
    check(&root)?;
    assert!(root.get_recipe()?.style()?.bindings().is_empty());
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("edits.toml");
    root.recipe(&file)?;
    let bindings = Bindings::new()
        .bind("facet_columns_0", C::new("site", ["B", "A", "A"])?)?
        .bind("x", N::new("x", [6., 5., 4.]))?
        .bind("y", N::new("y", [9., 8., 7.]))?;
    let fresh = faceted(Recipe::read(file)?.build_with(&bindings)?);
    check(&fresh)?;
    assert_eq!(
        projected_numbers(&fresh.get_panel(&a)?.data(DataRole::Y)?.numeric()?),
        [8., 7.]
    );
    for root in [root, fresh] {
        let root = root.source_rows(SourceRows::new([10, 20, 30])?)?;
        check(&root)?;
        let reset = root.map_facets(draw.clone(), a.clone(), FacetMapMode::Replace)?;
        assert_eq!(children(&reset, &a)?.len(), 3);
        assert!(reset.element_ref(layer(&a, 1)).is_ok());
    }
    Ok(())
}

#[test]
fn mapped_root_channels_restore_before_members_and_retire_with_the_layer() -> Result<()> {
    use lichtung_plot::{
        elements::{Element, Layer, LayerSlot},
        scales::SizeScale,
    };
    let x = N::new("x", [0.]);
    let y = N::new("y", [0.]);
    let recipe = Plot::scatter(x.clone(), y.clone())
        .add(Element::text("replace"))?
        .add(Layer::new([Element::point()]).x(x)?.y(y)?)?
        .get_recipe()?;
    let mut draw = PanelDraw::recipe(&recipe);
    for binding in recipe.bindings() {
        let role = if binding.requirements()[0].role().rsplit('.').next() == Some("x") {
            PanelRole::X
        } else {
            PanelRole::Y
        };
        draw = draw.bind(binding.name(), role)?;
    }
    let a = PanelPath::root().facet("A");
    let root = mapped_groups(draw)?;
    let query = ElementQuery::root().panel(a);
    let points = query.clone().slot(LayerSlot::Primary);
    let added = query.clone().slot(LayerSlot::Added(0));
    let leaf = |root: &Faceted| {
        let layer = root.element_ref(query.clone().slot(LayerSlot::Added(1)))?;
        root.element_ref(ElementQuery::children(&layer))
    };
    let point = leaf(&root)?;
    let before = root.element_ref(points.clone())?;
    let replace = root.element_ref(added.clone())?;
    let sizes = |name: &'static str, values: [f64; 2]| {
        ElementEdit::point_size_mapped(N::new(name, values), SizeScale::default())
    };
    let root = root
        .edit_elements([point.clone()], [sizes("radius", [3., 5.])])?
        .replace_element(&point, Element::point())?
        .edit_elements([before.row_slot(2)], [ElementEdit::visible(false)])?
        .edit_elements([before], [sizes("r", [2., 4.])])?
        .replace_element(
            &replace,
            Layer::new([Element::point()])
                .x(N::new("u", [4.]))?
                .y(N::new("v", [5.]))?,
        )?;
    let current = root.element_ref(points.clone())?;
    let root = root.edit_elements([current.row_slot(1)], [ElementEdit::visible(false)])?;
    let recipe = root.get_recipe()?;
    let mut bindings = Bindings::new();
    for b in recipe.bindings() {
        let role = b.requirements()[0].role();
        bindings = if role == "faceted.map.columns[0].field" {
            bindings.bind(b.name(), C::new("site", ["B", "A", "A"])?)?
        } else if role.contains(".layer_channels[") {
            bindings.bind(b.name(), N::new("radius", [6., 7.]))?
        } else if role.contains(".channels[") {
            bindings.bind(b.name(), N::new("r", [8., 9.]))?
        } else if role.contains(".replacements[") {
            bindings.bind(b.name(), N::new("updated", [1., 2., 3., 4.]))?
        } else {
            bindings.bind(b.name(), N::new("xy", [7., 8., 9.]))?
        };
    }
    let fresh = faceted(recipe.build_with(&bindings)?);
    let updated = fresh.source_rows(SourceRows::new([30, 10, 20])?)?;
    let layer = updated.element_ref(points)?;
    assert_eq!(
        updated
            .element_properties(&layer)?
            .point_size_mapped()?
            .unwrap()
            .0
            .get(1),
        Some(Some(9.))
    );
    assert!(!updated.element_info(&layer.row_slot(1))?.visible());
    assert!(updated.element_info(&layer.row_slot(0))?.visible());
    let sizes = updated
        .element_properties(&leaf(&updated)?)?
        .point_size_mapped()?
        .unwrap();
    assert_eq!(sizes.0.get(1), Some(Some(7.)));
    let replaced = updated.element_ref(added.clone())?;
    assert!(updated.element_info(&replaced.row_slot(3)).is_ok());
    let removed = updated
        .remove_elements([replaced])?
        .source_rows(SourceRows::new([31, 11, 21])?)?;
    assert!(removed.element_ref(added).is_err());
    assert!(!binding_roles(&removed.get_recipe()?)
        .iter()
        .any(|(_, role)| role.contains(".replacements[")));
    Ok(())
}
