mod content;

use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef, DataAreaCorner},
    data::DataRole,
    elements::{ElementEdit, ElementQuery, GuideSpec, PlotTextAnnotation, ViewTarget},
    kind,
    layout::{FacetCell, FacetLayout, FacetPlotSource, FacetScales, PanelPath},
    recipe::{Bindings, Recipe, RecipeFigure},
    Faceted, NumericValues as N, Plot, Result, Text, Theme,
};

fn faceted(figure: RecipeFigure) -> Faceted {
    let RecipeFigure::Faceted(root) = figure else {
        panic!("expected native Faceted")
    };
    root
}

fn binding_roles(recipe: &Recipe) -> Vec<(String, String)> {
    recipe
        .bindings()
        .iter()
        .flat_map(|b| {
            b.requirements()
                .iter()
                .map(|req| (b.name().to_owned(), req.role().to_owned()))
        })
        .collect()
}

fn inputs(recipe: &Recipe, second: &[f64]) -> Result<Bindings<'static>> {
    let mut bindings = Bindings::new();
    for info in recipe.bindings() {
        let [req] = info.requirements() else {
            panic!("independent vectors")
        };
        let role = req.role();
        let panel = role
            .strip_prefix("faceted.panels[")
            .unwrap()
            .split_once(']')
            .unwrap()
            .0;
        assert_eq!(req.shape(), [format!("faceted.panels[{panel}].plot.rows")]);
        let values = if role.ends_with(".xy.x") {
            N::new("x", [1., 2.])
        } else {
            assert!(role.ends_with(".xy.y"), "{role}");
            N::new(
                "y",
                if panel == "1" {
                    second.to_vec()
                } else {
                    vec![1., 2.]
                },
            )
        };
        bindings = bindings.bind(info.name(), values)?;
    }
    Ok(bindings)
}

#[test]
fn acquisition_order_survives_sparse_physical_sort_and_rebinding() -> Result<()> {
    let a = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let b = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 4.]));
    let entries: [((_, _), &dyn FacetPlotSource); 3] =
        [(("S", 2), &a), (("N", 1), &b), (("S", 3), &a)];
    let source = Plot::facet_series(entries, FacetLayout::grid())?.size(1480, 820);
    let path = PanelPath::root().facet(("N", 1));
    let other = PanelPath::root().facet(("S", 2));
    let old = source.get_panel(&path)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("series.toml");
    let memory = source.get_recipe()?;
    source.recipe(&file)?;
    for mut recipe in [memory, Recipe::read(&file)?] {
        assert_eq!(recipe.bindings().len(), 6);
        let name = recipe
            .bindings()
            .iter()
            .find(|b| b.requirements()[0].role() == "faceted.panels[1].plot.input.xy.y")
            .unwrap()
            .name()
            .to_owned();
        recipe.rename_binding(&name, "new_y")?;
        let first = faceted(recipe.build_with(&inputs(&recipe, &[3., 4.])?)?);
        let frozen = first.render_for_picking()?;
        assert!(
            frozen.project_in(&other, (1., 30.))?.unwrap().1
                < frozen.output().layout_report()?.grid_cells()[0]
                    .allocated()
                    .top()
        );
        let values = inputs(&recipe, &[30., 40.])?;
        recipe.check_with(&values)?;
        let root = faceted(recipe.build_with(&values)?);
        root.get_panel(&path)?.try_into_family::<kind::Scatter>()?;
        assert!(root.get_panel(&PanelPath::root().facet(("N", 3))).is_err());
        assert!(root
            .get_panel(&PanelPath::root().facet(FacetCell::single(("N", 1))))
            .is_err());
        let y = root
            .data_roles_in(&path)?
            .into_iter()
            .find(|role| role.role() == Some(DataRole::Y))
            .unwrap();
        assert_eq!(root.data(y.reference())?.numeric()?.get(0), Some(Some(30.)));
        assert_eq!(
            root.get_panel(&other)?.data(DataRole::Y)?.numeric()?.get(0),
            Some(Some(1.))
        );
        let frame = root.render_for_picking()?;
        let cells = frame.output().layout_report()?.grid_cells();
        assert_eq!(
            cells
                .iter()
                .map(|c| (c.row(), c.column()))
                .collect::<Vec<_>>(),
            [(0, 0), (0, 2), (1, 1)]
        );
        let actual = frame.project_in(&other, (1., 30.))?.unwrap().1;
        let rect = cells[0].allocated();
        assert!((rect.top()..rect.top() + rect.height()).contains(&actual));
        assert!(
            frozen.project_in(&other, (1., 30.))?.unwrap().1
                < frozen.output().layout_report()?.grid_cells()[0]
                    .allocated()
                    .top()
        );
        let xy = frame.project_in(&path, (1., 30.))?.unwrap();
        assert_eq!(frame.hit_test(xy)?[0].element().unwrap().panel(), &path);
        let recaptured = root.get_recipe()?;
        assert!(recaptured.bindings().iter().any(|b| b.name() == "new_y"
            && b.requirements()[0].role() == "faceted.panels[1].plot.input.xy.y"));
    }
    assert_eq!(old.data(DataRole::Y)?.numeric()?.get(0), Some(Some(3.)));
    Ok(())
}

fn check_edits(root: &Faceted, path: &PanelPath) -> Result<()> {
    let layers = root.elements(ElementQuery::root().panel(path.clone()))?;
    let guide = root.element_ref(ElementQuery::children(&layers[layers.len() - 2]))?;
    let note = root.element_ref(ElementQuery::children(layers.last().unwrap()))?;
    assert_eq!(root.element_properties(&guide)?.line_width()?, Some(3.5));
    assert_eq!(
        root.element_properties(&note)?.text()?,
        Some(Text::new("edited"))
    );
    let frame = root.render_for_picking()?;
    let x = frame.project_in(path, (8., 1.))?.unwrap().0;
    let rect = frame.output().layout_report()?.grid_cells()[0].allocated();
    assert!((rect.left()..rect.left() + rect.width()).contains(&x));
    Ok(())
}

#[test]
fn mounted_edits_do_not_leak_into_snapshots_or_disappear_on_replacement() -> Result<()> {
    let child = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]))
        .default_theme(Theme::publication())
        .guide(GuideSpec::horizontal(1.));
    let cell = FacetCell::single(("N", 1));
    let path = PanelPath::root().facet(cell.clone());
    let root = Plot::facet_series([(cell.clone(), &child)], FacetLayout::wrap(usize::MAX)?)?
        .facet_scales(FacetScales::FreeY)?
        .size(870, 520)
        .theme(Theme::nature())
        .default_theme(Theme::science())
        .theme_in(path.clone(), Theme::chi())?
        .axis_in(
            ViewTarget::facet(cell.clone()),
            AxisRef::X,
            AxisOptions::new().limits(0., 10.)?,
        )?
        .guide(GuideSpec::vertical(5.).facet(cell.clone()))
        .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "old")?.facet(cell))?;
    let layers = root.elements(ElementQuery::root().panel(path.clone()))?;
    let guide = root.element_ref(ElementQuery::children(&layers[2]))?;
    let note = root.element_ref(ElementQuery::children(&layers[3]))?;
    let root = root
        .edit_elements([guide], [ElementEdit::line_width(3.5)?])?
        .edit_elements([note], [ElementEdit::text("edited")])?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("wrap.toml");
    let recipe = root.recipe(&file)?;
    for recipe in [recipe, Recipe::read(&file)?] {
        let values = inputs(&recipe, &[])?;
        let figure = Theme::chi().with_context(|| recipe.build_with(&values))?;
        let again = dir.path().join("again.toml");
        figure.recipe(&again)?;
        let text = std::fs::read_to_string(again)?;
        assert!(text.contains(&usize::MAX.to_string()) && text.contains("free_y"));
        let restored = faceted(figure);
        assert_eq!(restored.get_theme(), Some(&Theme::nature()));
        assert_eq!(restored.get_default_theme(), Some(&Theme::science()));
        let snapshot = restored.get_panel(&path)?;
        assert_eq!(snapshot.get_theme(), Some(&Theme::chi()));
        assert_eq!(snapshot.get_default_theme(), Some(&Theme::publication()));
        assert_eq!(snapshot.elements(ElementQuery::root())?.len(), 2);
        snapshot.render()?;
        check_edits(&restored, &path)?;
        let new = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.])).theme(Theme::science());
        let replaced = restored.replace_panel(&path, new)?;
        check_edits(&replaced, &path)?;
        let fresh = replaced.get_panel(&path)?;
        assert_eq!(fresh.get_theme(), Some(&Theme::chi()));
        assert_eq!(fresh.elements(ElementQuery::root())?.len(), 1);
    }
    Ok(())
}

#[test]
fn one_explicit_table_stays_shared_while_selector_edits_are_local() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.toml");
    std::fs::write(
        dir.path().join("data.csv"),
        "x,y,other,id\n1,2,13,908\n2,3,11,27\n",
    )?;
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.obs]
path="data.csv"
[faceted]
layout="column"
size={width=1200,height=560}
[[faceted.panels]]
facet=1
plot={kind="line",binding="obs",input={xy={x="x",y="y"}}}
[[faceted.panels]]
facet="1"
plot={kind="scatter",binding="obs",input={xy={x="x",y="y"}},source_rows="id"}
"#,
    )?;
    let mut recipe = Recipe::read(&path)?;
    recipe.set_selector("faceted.panels[1].plot.input.xy.y", "other")?;
    let figure = recipe.build()?;
    let captured = figure.get_recipe()?;
    let [binding] = captured.bindings() else {
        panic!("one explicit table")
    };
    assert_eq!(binding.name(), "obs");
    assert_eq!(binding.requirements().len(), 5);
    let root = faceted(figure);
    let a = PanelPath::root().facet(1);
    let b = PanelPath::root().facet("1");
    assert_eq!(
        root.get_panel(&a)?.data(DataRole::Y)?.numeric()?.get(0),
        Some(Some(2.))
    );
    let frame = root.render_for_picking()?;
    let xy = frame.project_in(&b, (1., 13.))?.unwrap();
    assert_eq!(
        frame.hit_test(xy)?[0].source_rows().unwrap().as_slice(),
        [908]
    );
    Ok(())
}

#[test]
fn invalid_ownership_and_nonportable_children_cannot_silently_publish() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("valid.toml");
    let child = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let plain = Plot::facet_series([("B", &child)], FacetLayout::row())?;
    let root = plain.clone().guide(GuideSpec::horizontal(1.).facet("B"));
    root.recipe(&path)?;
    let original = std::fs::read_to_string(&path)?;
    let invalid = plain
        .clone()
        .guide(GuideSpec::vertical(1.).facet("missing"));
    assert!(invalid.recipe(&path).is_err());
    let callback = child.y_tick_format(
        lichtung_plot::NumericFormat::default()
            .value_function(|_| panic!("capture never executes callbacks")),
    );
    let failure = plain
        .replace_panel(&PanelPath::root().facet("B"), callback)?
        .recipe(&path)
        .err()
        .unwrap()
        .to_string();
    assert!(failure.contains("faceted.panels[0]"), "{failure}");
    assert_eq!(std::fs::read_to_string(&path)?, original);

    let mut document = original.parse::<toml_edit::DocumentMut>().unwrap();
    let panel = &mut document["faceted"]["panels"][0];
    panel["parent_annotations"] = toml_edit::value(toml_edit::Array::new());
    std::fs::write(&path, document.to_string())?;
    let forged = Recipe::read(&path)?;
    let error = forged
        .build_with(&inputs(&forged, &[])?)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("parent_annotations"), "{error}");

    let site = PanelPath::root().facet("B");
    let guide = root.elements(ElementQuery::root().panel(site.clone()))?[1].clone();
    let retired = root.remove_elements([guide])?.get_recipe()?;
    let rebuilt = faceted(retired.build_with(&inputs(&retired, &[])?)?);
    let snapshot = rebuilt.get_panel(&site)?;
    let replaced = rebuilt.replace_panel(&site, snapshot)?;
    assert_eq!(
        replaced.elements(ElementQuery::root().panel(site))?.len(),
        1
    );
    Ok(())
}

#[test]
fn sparse_display_orders_leave_recipe_roles_and_parent_notes_on_acquisition_keys() -> Result<()> {
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let path = PanelPath::root().facet(("N", 1));
    let source = Plot::facet_series(
        [(("S", 2), &plot), (("N", 1), &plot), (("S", 3), &plot)],
        FacetLayout::grid(),
    )?
    .size(1560, 810)
    .text_annotation(
        PlotTextAnnotation::new(DataAreaCorner::TopRight, "initial")?.facet(("N", 1)),
    )?;
    let layer = source.elements(ElementQuery::root().panel(path.clone()))?[1].clone();
    let leaf = source.element_ref(ElementQuery::children(&layer))?;
    let source = source.edit_elements([leaf.clone()], [ElementEdit::text("north")])?;
    let original = binding_roles(&source.get_recipe()?);
    let reordered = source
        .column_order([3, 2, 1])?
        .row_order(["N", "S"])?
        .column_order([1, 3, 2])?;
    assert_eq!(
        reordered.element_properties(&leaf)?.text()?,
        Some(Text::new("north"))
    );
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("sparse.toml");
    let memory = reordered.recipe(&file)?;
    for recipe in [memory, Recipe::read(&file)?] {
        assert_eq!(binding_roles(&recipe), original);
        let root = faceted(recipe.build_with(&inputs(&recipe, &[8., 11.])?)?);
        assert_eq!(
            root.get_panel(&path)?.data(DataRole::Y)?.numeric()?.get(1),
            Some(Some(11.))
        );
        assert_eq!(
            root.get_panel(&path)?.elements(ElementQuery::root())?.len(),
            1
        );
        let report = root.layout_report()?;
        assert_eq!(
            report
                .grid_cells()
                .iter()
                .map(|cell| (cell.row(), cell.column()))
                .collect::<Vec<_>>(),
            [(0, 0), (1, 1), (1, 2)]
        );
        assert!(root.get_panel(&PanelPath::root().facet(("N", 2))).is_err());
        let again = dir.path().join("again.toml");
        assert_eq!(binding_roles(&root.recipe(&again)?), original);
        let toml = std::fs::read_to_string(again)?
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert_eq!(toml["faceted"]["row_order"][0].as_str(), Some("N"));
        assert_eq!(toml["faceted"]["column_order"][1].as_integer(), Some(3));
        let next = root.replace_panel(&path, &plot)?;
        let layer = next.elements(ElementQuery::root().panel(path.clone()))?[1].clone();
        let note = next.element_ref(ElementQuery::children(&layer))?;
        assert_eq!(
            next.element_properties(&note)?.text()?,
            Some(Text::new("north"))
        );
    }
    let mut doc = std::fs::read_to_string(&file)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    doc["faceted"]["column_order"][1] = toml_edit::value(1);
    std::fs::write(&file, doc.to_string())?;
    let err = Recipe::read(file).err().unwrap().to_string();
    assert!(
        err.contains("column_order") && err.contains("duplicate"),
        "{err}"
    );
    Ok(())
}

#[test]
fn native_composition_recaptures_the_ordered_base_and_picks_rebound_points() -> Result<()> {
    use lichtung_plot::{
        composition::{CompositionPlan, Placement},
        layout::{Anchor, PlacePoint, RectRef},
    };
    let child = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("plan.toml");
    for (root, first, other, sparse) in [
        (
            Plot::facet_series([("N", &child), ("S", &child)], FacetLayout::column())?
                .column_order(["S", "N"])?,
            PanelPath::root().facet("S"),
            PanelPath::root().facet("N"),
            false,
        ),
        (
            Plot::facet_series(
                [(("N", "all"), &child), (("S", "b"), &child)],
                FacetLayout::grid(),
            )?
            .row_order(["S", "N"])?
            .column_order(["b", "all"])?,
            PanelPath::root().facet(("S", "b")),
            PanelPath::root().facet(("N", "all")),
            true,
        ),
    ] {
        let root = root.size(1040, 720).facet_scales(FacetScales::Free)?;
        let original = root.get_recipe()?;
        let plan = CompositionPlan::new(&RecipeFigure::Faceted(root), [])?;
        plan.recipe(&file)?;
        let recipe = Recipe::read(&file)?;
        assert_eq!(binding_roles(&recipe), binding_roles(&original));
        let values = inputs(&recipe, &[30., 40.])?;
        recipe.check_with(&values)?;
        let editable = faceted(recipe.build_with(&values)?);
        assert_eq!(
            editable
                .get_panel(&first)?
                .data(DataRole::Y)?
                .numeric()?
                .get(1),
            Some(Some(40.))
        );
        let plan = recipe.composition_with(&values)?;
        let check_point = |plan: &CompositionPlan, y| -> Result<()> {
            let frame = plan.render_for_picking()?;
            let point = frame.project_in(&first, (2., y))?.unwrap();
            let neighbor = frame.project_in(&other, (2., 2.))?.unwrap();
            assert!(point.0 < neighbor.0);
            if sparse {
                assert!(point.1 < neighbor.1);
            }
            assert!(frame
                .hit_test(point)?
                .iter()
                .any(|hit| hit.element().is_some_and(|mark| mark.panel() == &first)));
            Ok(())
        };
        check_point(&plan, 40.)?;
        let label = Placement::at(
            Text::new("local"),
            PlacePoint::on(RectRef::plot_area(first.clone()), Anchor::Center),
        )?;
        let again = plan.then([label])?.get_recipe()?;
        assert_eq!(binding_roles(&again), binding_roles(&original));
        let next = again.composition_with(&inputs(&again, &[70., 80.])?)?;
        check_point(&next, 80.)?;
    }
    Ok(())
}

#[test]
fn faceted_placement_accepts_style_while_the_composition_restricts_base_reads() -> Result<()> {
    use lichtung_plot::{
        composition::{CompositionPlan, Placement},
        recipe::PlotRecipeScope,
    };
    let plot = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let root = Plot::facet_series([(("N", 1), &plot), (("S", 2), &plot)], FacetLayout::grid())?;
    let item = Placement::at(&RecipeFigure::Faceted(root.clone()), (0., 0.))?;
    let placed = item.get_recipe()?;
    assert_eq!(placed.bindings().len(), 4);
    assert!(binding_roles(&placed)
        .iter()
        .all(|(_, role)| role.starts_with("placements[0].faceted.panels[")));
    let bindings = Bindings::new()
        .bind("placement_0_facet_0_x", N::new("x", [1.]))?
        .bind("placement_0_facet_0_y", N::new("y", [10.]))?
        .bind("placement_0_facet_1_x", N::new("x", [2.]))?
        .bind("placement_0_facet_1_y", N::new("y", [90.]))?;
    let frame =
        CompositionPlan::new(&plot, placed.placements_with(&bindings)?)?.render_for_picking()?;
    let key = PanelPath::root().facet(("S", 2));
    let point = lichtung_plot::coordinates::IntoDataPosition::into_data_position((2., 90.))?;
    assert!(frame
        .elements()
        .iter()
        .any(|e| e.placement_index() == Some(0)
            && e.panel() == &key
            && e.data_position() == Some(&point)));
    let host = plot.component(item)?;
    let full = host.get_recipe()?;
    for style in [
        host.get_recipe_with_scope(PlotRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let styled = host.clone().apply_style(&style)?;
        assert_eq!(binding_roles(&styled.get_recipe()?), binding_roles(&full));
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("source.toml");
    let recipe = CompositionPlan::new(&root, [])?.recipe(&file)?;
    assert!(recipe.style().unwrap_err().to_string().contains("Faceted"));
    let mut doc = std::fs::read_to_string(&file)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    doc["placements"] = toml_edit::value(
        r#"[{drawn={source="base",selector={name="ink"}},at=[0,0]}]"#
            .parse::<toml_edit::Value>()
            .unwrap(),
    );
    std::fs::write(&file, doc.to_string())?;
    let err = Recipe::read(&file).unwrap_err().to_string();
    assert!(
        err.contains("Faceted") && err.contains("drawn.source"),
        "{err}"
    );
    Ok(())
}

#[test]
fn rebound_faceted_space_sizes_natural_plot_areas_from_current_inputs() -> Result<()> {
    use lichtung_plot::layout::{FacetSpace, RectRef};
    let plot = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let root = Plot::facet_series([("a", &plot), ("b", &plot)], FacetLayout::row())?
        .facet_space(FacetSpace::ByYSpan)
        .facet_scales(FacetScales::FreeY)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("space.toml");
    root.recipe(&file)?;
    let recipe = Recipe::read(file)?;
    for k in [1., 3.] {
        let rebuilt = faceted(recipe.build_with(&inputs(&recipe, &[10., 10. + k])?)?);
        assert_eq!(rebuilt.get_facet_space(), FacetSpace::ByYSpan);
        let report = rebuilt.layout_report()?;
        let height = |key: &str| {
            report
                .rect(&RectRef::plot_area(PanelPath::root().facet(key)))
                .map(lichtung_plot::layout::Rect::height)
        };
        assert!((height("b")? - k * height("a")?).abs() <= (k + 1.) / 1024.);
    }
    Ok(())
}

#[test]
fn kept_cross_rebinds_local_text_without_a_plot_at_either_mount() -> Result<()> {
    use lichtung_plot::{
        layout::{FacetEmpty, PaintRole, RectRef},
        text::TextPosition,
        Canvas, TextTarget,
    };
    let plot = Plot::line(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let root = Plot::facet_series([(("N", 1), &plot), (("S", 2), &plot)], FacetLayout::grid())?;
    let hole = PanelPath::root().facet(("N", 2));
    assert_eq!(root.get_facet_empty(), FacetEmpty::Drop);
    let root = root.facet_empty(FacetEmpty::Keep)?;
    assert!(root
        .clone()
        .text_annotation(
            PlotTextAnnotation::new(DataAreaCorner::TopLeft, "corner")?.target(hole.clone())
        )
        .is_err());
    let theme = Theme::science();
    let role = theme.typography().get_composition();
    let header = role.get_facet_header().clone().font_size(34.)?;
    let typography = theme
        .typography()
        .clone()
        .composition(role.clone().facet_header(header)?)?;
    let root = root
        .theme_in(
            hole.clone(),
            theme.customize().typography(typography).build()?,
        )?
        .text_annotation(
            PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "no sample")?.target(
                ViewTarget::Members(vec![
                    hole.clone(),
                    hole.clone(),
                    PanelPath::root().facet(("S", 2)),
                ]),
            ),
        )?
        .column_order([2, 1])?
        .row_order(["S", "N"])?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("keep.toml");
    root.recipe(&file)?;
    let recipe = Recipe::read(file)?;
    assert_eq!(recipe.bindings().len(), 4);
    let root = faceted(recipe.build_with(&inputs(&recipe, &[3., 4.])?)?);
    assert!(root.get_panel(&hole).is_err());
    assert!(root.clone().facet_empty(FacetEmpty::Drop).is_err());
    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, &root)?
        .panel(0, 1, &root)?
        .size(2600, 1020)
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    for col in 0..2 {
        let owner = PanelPath::from((0, col));
        let path = owner.clone().facet(("N", 2));
        let panel = report.rect(&RectRef::panel(&path))?;
        let other = report.rect(&RectRef::panel(owner.facet(("S", 1))))?;
        assert!(panel.top() > other.top() && panel.left() < other.left());
        assert!(report.rect(&RectRef::plot_area(&path)).is_err());
        assert!(frame.project_in(&path, (1., 1.)).is_err());
        assert!(report
            .paint_order()
            .iter()
            .any(|p| p.owner() == &path && p.role() == PaintRole::PanelSurface));
        let strip = out.text_metrics_in(&path, TextTarget::facet_strip(0))?;
        assert!((strip.font_size() - 34.).abs() < f64::EPSILON);
        let metrics = out.text_metrics_in(&path, TextTarget::panel_annotation(0))?;
        let mut hits = frame.elements().iter().filter(|e| e.panel() == &path);
        let note = hits.next().unwrap();
        assert!(hits.next().is_none());
        assert!(note.source_rows().is_none() && note.data_position().is_none());
        assert_eq!(metrics, out.text_metrics(note.reference().unwrap())?);
    }
    Ok(())
}

#[test]
fn mapped_plot_draws_rebind_their_own_inputs_once_per_declaration() -> Result<()> {
    use lichtung_plot::{
        data::{PanelData, PanelDrawKind, SourceRows},
        layout::{FacetMapMode, FacetMargin, FacetMarginMode, FacetSpec},
        CategoryValues as C,
    };
    let fit = Plot::line(N::new("x", [0., 4.]), N::new("fit", [2., 5.]))
        .source_rows(SourceRows::new([70, 71])?);
    let points = Plot::scatter(N::new("x", [1.]), N::new("y", [2.]));
    let b = PanelPath::root().facet("B");
    let root = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [3., 4.]))
        .facet(FacetSpec::row(C::new("site", ["A", "B"])?))
        .source_rows(SourceRows::new([10, 11])?)
        .map_facets(fit.erase())?
        .map_facets(&points, b.clone(), FacetMapMode::Replace)?
        .map_facets(&points, b.clone(), FacetMapMode::Overlay)?
        .facet_margins_draw(["site"], FacetMarginMode::Nested, points)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("mapped.toml");
    root.recipe(&file)?;
    for recipe in [root.get_recipe()?, Recipe::read(file)?] {
        let mut inputs = Bindings::new();
        for binding in recipe.bindings() {
            let [req] = binding.requirements() else {
                panic!("expected direct vector")
            };
            let name = binding.name();
            let role = req.role();
            if let Some((owner, field)) = role.split_once(".plot.") {
                assert_eq!(req.shape(), [format!("{owner}.plot.rows")]);
                let value = match owner {
                    "faceted.map.draw" => 40.,
                    "faceted.map.edits[0].replace" => 50.,
                    "faceted.map.edits[0].overlay[0]" => 60.,
                    "faceted.map.margins[0].draw" => 70.,
                    _ => panic!("{role}"),
                };
                inputs = if field == "source_rows" {
                    inputs.bind(name, SourceRows::new([91, 92])?)?
                } else {
                    inputs.bind(name, N::new("updated", [value, value + 1.]))?
                };
            } else if role == "faceted.map.rows[0].field" {
                inputs = inputs.bind(name, C::new("site", ["B", "C", "A"])?)?;
            } else if role == "faceted.map.inputs.source_rows" {
                inputs = inputs.bind(name, SourceRows::new([22, 23, 24])?)?;
            } else {
                inputs = inputs.bind(name, N::new("obs", [1., 2., 3.]))?;
            }
        }
        let rebuilt = faceted(recipe.build_with(&inputs)?);
        for (path, value, ids) in [
            (PanelPath::root().facet("C"), 40., Some(&[91, 92][..])),
            (b.clone(), 50., None),
            (PanelPath::root().facet(FacetMargin::total()), 70., None),
        ] {
            assert_eq!(
                rebuilt.mapped_primary_draw(&path)?.unwrap().kind(),
                PanelDrawKind::Plot
            );
            let y = rebuilt.get_panel(&path)?.data(DataRole::Y)?;
            assert_eq!(y.numeric()?.get(0), Some(Some(value)));
            assert_eq!(y.source_rows().map(SourceRows::as_slice), ids);
        }
        let (overlay, _) = rebuilt.mapped_active_overlay_draws(&b)?.next().unwrap();
        assert_eq!(
            overlay
                .get_plot()
                .unwrap()
                .data(DataRole::Y)?
                .numeric()?
                .get(0),
            Some(Some(60.))
        );
        assert_eq!(
            binding_roles(&recipe),
            binding_roles(&rebuilt.get_recipe()?)
        );
    }
    let opaque = root.map_facets(
        |s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)),
        b,
        FacetMapMode::Overlay,
    )?;
    let error = opaque.get_recipe().err().unwrap().to_string();
    assert!(error.contains("faceted.map.edits[0].overlay[1]"), "{error}");
    Ok(())
}

#[test]
fn mapped_recipe_repartitions_before_original_key_edits_and_totals() -> Result<()> {
    use lichtung_plot::{
        data::{PanelDraw, PanelInputs, PanelRole, SourceRows},
        elements::LayerSlot,
        layout::{FacetMapMode, FacetMargin, FacetSpec},
        CategoryValues as C,
    };

    let scatter = Plot::scatter(N::new("x", [0.]), N::new("y", [0.]));
    let inner = scatter.get_recipe()?;
    let draw = PanelDraw::recipe(&inner)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let overlay = PanelDraw::recipe(&scatter.guide(GuideSpec::horizontal(2.)).get_recipe()?)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let inputs = PanelInputs::new()
        .numeric(DataRole::X, N::new("x", [1., 2.]))?
        .numeric(DataRole::Y, N::new("y", [3., 4.]))?
        .source_rows(SourceRows::new([10, 20])?)?;
    let spec = FacetSpec::row(C::new("site", ["all", "B"])?);
    let path = PanelPath::root().facet("all");
    let root = Plot::facet_map(spec, inputs, draw)?
        .facet_shrink(false)?
        .facet_margins(["site"])?
        .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "old")?.facet("all"))?
        .map_facets(overlay, path.clone(), FacetMapMode::Overlay)?;
    let layer = |slot| {
        ElementQuery::root()
            .panel(path.clone())
            .slot(LayerSlot::Added(slot))
    };
    let note =
        |root: &Faceted| root.element_ref(ElementQuery::children(&root.element_ref(layer(0))?));
    let guide = root.element_ref(layer(2))?;
    let target = note(&root)?;
    let scatter = root.element_ref(layer(1))?;
    let primary = ElementQuery::root()
        .panel(path.clone())
        .slot(LayerSlot::Primary);
    let row = root.element_ref(primary.clone())?.row_id(10);
    let root = root
        .edit_elements([row], [ElementEdit::visible(false)])?
        .edit_elements([scatter], [ElementEdit::point_size(7.)?])?
        .edit_elements([target], [ElementEdit::text("rebound")])?
        .remove_elements([guide])?;
    let style = root.get_recipe()?.style()?;
    let root = root.apply_style(&style)?;
    assert!(root.element_ref(layer(2)).is_err());
    let bindings = Bindings::new()
        .bind("facet_rows_0", C::new("other", ["B", "all", "all"])?)?
        .bind("x", N::new("x", [2., 1., 8.]))?
        .bind("y", N::new("y", [4., 3., 9.]))?
        .bind("source_rows", SourceRows::new([20, 10, 30])?)?;
    let rebuilt = faceted(root.get_recipe()?.build_with(&bindings)?);
    assert_eq!(rebuilt.get_facet_shrink(), Some(false));
    assert_eq!(
        rebuilt.element_properties(&note(&rebuilt)?)?.text()?,
        Some(Text::new("rebound"))
    );
    let selected = rebuilt.element_ref(primary.clone())?.row_id(10);
    assert!(!rebuilt.element_info(&selected)?.visible());
    // Keep the scatter from the two-layer overlay, never its deleted guide.
    assert!(rebuilt.element_ref(layer(1)).is_ok());
    assert!(rebuilt.element_ref(layer(2)).is_err());
    let updated = rebuilt.clone().source_rows(SourceRows::new([2, 1, 3])?)?;
    assert!(updated
        .element_info(&updated.element_ref(primary)?.row_id(1))?
        .visible());
    for root in [&rebuilt, &updated] {
        assert_eq!(
            root.element_properties(&root.element_ref(layer(1))?)?
                .point_size()?,
            Some(7.)
        );
        assert!(root.element_ref(layer(2)).is_err());
    }
    assert_eq!(
        updated
            .elements(ElementQuery::root().panel(path.clone()))?
            .len(),
        3
    );
    let ids = |path| -> Result<Vec<_>> {
        Ok(rebuilt
            .get_panel(&path)?
            .data(DataRole::Y)?
            .source_rows()
            .unwrap()
            .as_slice()
            .to_vec())
    };
    assert_eq!(ids(path)?, [10, 30]);
    assert_eq!(
        ids(PanelPath::root().facet(FacetMargin::total()))?,
        [20, 10, 30]
    );
    Ok(())
}

fn projected_numbers(values: &N) -> Vec<f64> {
    values.iter().map(Option::unwrap).collect()
}

fn map_wide_scatter(input: &str, bindings: &Bindings<'_>) -> Result<Faceted> {
    use lichtung_plot::data::{PanelDraw, PanelRole};
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("wide.toml");
    std::fs::write(
        &file,
        format!(
            r#"
recipe_version="0.7.0"
[bindings.obs]
[plot]
kind="scatter"
input.{input}
facet.column={{generated="columns"}}
"#
        ),
    )?;
    let RecipeFigure::Scatter(parent) = Recipe::read(file)?.build_with(bindings)? else {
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
fn mapped_wide_totals_follow_the_selected_columns_and_current_source_slots() -> Result<()> {
    use lichtung_plot::layout::FacetMargin;
    let original = Bindings::new().bind(
        "obs",
        vec![N::new("x", [1.]), N::new("v", [2.]), N::new("w", [3.])],
    )?;
    let mapped = map_wide_scatter(
        r#"wide={binding="obs",x="x",y={keys=["v","w"]}}
point_size={values={binding="obs",keys=["w","v"],scope="cells"}}"#,
        &original,
    )?
    .facet_margins(["Variable"])?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("mapped.toml");
    mapped.recipe(&file)?;
    let changed = Bindings::new().bind(
        "obs",
        vec![
            N::new("w", [8., 9.]),
            N::new("x", [4., 5.]),
            N::new("extra", [90., 91.]),
            N::new("v", [6., 7.]),
        ],
    )?;
    let rebuilt = faceted(Recipe::read(file)?.build_with(&changed)?);
    let total = rebuilt.get_panel(&PanelPath::root().facet(FacetMargin::total()))?;
    let x = total.data(DataRole::X)?.numeric()?;
    assert_eq!(projected_numbers(&x), [4., 4., 5., 5.]);
    assert_eq!((x.source_slot(3), x.row_slot(3)), (Some(1), Some(3)));
    let columns = rebuilt
        .mapped_inputs()
        .unwrap()
        .project(PanelPath::root(), &[1, 3])?;
    assert_eq!(
        projected_numbers(&columns.numeric(DataRole::PointSize)?),
        [6., 7.]
    );
    assert_eq!(
        projected_numbers(&total.data(DataRole::Y)?.numeric()?),
        [6., 8., 7., 9.]
    );
    let w = rebuilt
        .get_panel(&PanelPath::root().facet("w"))?
        .data(DataRole::Y)?
        .numeric()?;
    assert_eq!([w.source_slot(0), w.source_slot(1)], [Some(1), Some(3)]);
    Ok(())
}

#[test]
fn mapped_indexed_discovery_repeats_draw_rows_and_replays_typed_key_edits() -> Result<()> {
    use lichtung_plot::{
        data::{CapturedValue, PanelDraw, PanelRole},
        layout::{FacetMargin, FacetMarginMode},
    };
    let variable = |values| N::new("display", values).with_field_key(7.into(), "display");
    let mapped = map_wide_scatter(
        r#"indexed={binding="obs",y={numeric_only=true}}"#,
        &Bindings::new().bind("obs", vec![variable(vec![8.])])?,
    )?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("measurement.toml");
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
[bindings.data]
[plot]
kind="scatter"
input.xy={binding="data",x="time",y="y"}
"#,
    )?;
    let draw = PanelDraw::recipe(&Recipe::read(file)?)
        .bind("data", PanelRole::Data)?
        .numeric("time", N::new("time", [0.]).row_scoped());
    let path = PanelPath::root().facet(7);
    let root = mapped
        .theme_in(path.clone(), Theme::science())?
        .facet_margins_draw(["Variable"], FacetMarginMode::Nested, draw)?;
    let changed = Bindings::new()
        .bind("obs", vec![N::new("7", [1., 2.]), variable(vec![3., 4.])])?
        .bind("time", N::new("time", [2., 5.]))?;
    let actual = faceted(root.get_recipe()?.build_with(&changed)?);
    assert!(actual.get_panel(&path)?.get_theme().is_some());
    let other = actual.get_panel(&PanelPath::root().facet("7"))?;
    assert!(other.get_theme().is_none());
    assert_eq!(
        projected_numbers(&other.data(DataRole::X)?.numeric()?),
        [0., 1.]
    );
    let total = actual.get_panel(&PanelPath::root().facet(FacetMargin::total()))?;
    assert_eq!(
        projected_numbers(&total.data(DataRole::X)?.numeric()?),
        [2., 2., 5., 5.]
    );
    assert_eq!(
        projected_numbers(&total.data(DataRole::Y)?.numeric()?),
        [1., 3., 2., 4.]
    );
    // The integer panel was edited. Its string namesake cannot adopt that edit.
    let stale = Bindings::new()
        .bind("obs", vec![N::new("7", [1., 2.])])?
        .bind("time", N::new("time", [2., 5.]))?;
    let error = actual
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
fn joint_controls_follow_the_facet_but_properties_retire_with_the_occurrence() -> Result<()> {
    use lichtung_plot::{
        data::PanelInputs,
        elements::{Element, LayerSlot},
        layout::{FacetSpec, MarginalRegion::Joint},
        scales::{AlphaEncoding, AlphaValues},
        CategoryValues as C,
    };
    let x = N::new("x", [1., 2.]);
    let child = Plot::marginal(x.clone(), x.clone()).joint(
        Plot::scatter(x.clone(), x.clone())
            .point_alpha(0.6)?
            .add(Element::text("producer"))?,
    )?;
    let facet = PanelPath::root().facet("A");
    let local = PanelPath::root().marginal(Joint);
    let path = facet.prefixed(&local);
    let root = Plot::facet_map(
        FacetSpec::column(C::new("site", ["A", "B"])?),
        PanelInputs::new(),
        &child,
    )?
    .theme_in(path.clone(), Theme::nature())?;
    let query = ElementQuery::root().panel(path).slot(LayerSlot::Primary);
    let note = query.clone().slot(LayerSlot::Added(0));
    let label = root.element_ref(ElementQuery::children(&root.element_ref(note.clone())?))?;
    let original = root.element_ref(query.clone())?;
    let recipe = root
        .replace_element(&label, Element::text("A"))?
        .edit_elements(
            [original.clone()],
            [
                ElementEdit::point_size(8.)?,
                ElementEdit::point_alpha(Some(AlphaEncoding::single(AlphaValues::new(
                    "opacity",
                    [0.2],
                )?)?)),
            ],
        )?
        .get_recipe()?;
    let mut bindings = Bindings::new();
    for b in recipe.bindings() {
        let role = b.requirements()[0].role();
        bindings = if role == "faceted.map.columns[0].field" {
            bindings.bind(b.name(), C::new("site", ["B", "A"])?)?
        } else if role.ends_with(".channels[0].point_alpha.values") {
            bindings.bind(b.name(), N::new("opacity", [0.8]))?
        } else {
            bindings.bind(b.name(), x.clone())?
        };
    }
    let rebuilt = faceted(recipe.build_with(&bindings)?);
    assert!(rebuilt.element_info(&original).is_err());
    let layer = rebuilt.element_ref(query)?;
    assert_eq!(rebuilt.element_properties(&layer)?.point_size()?, Some(8.));
    let alpha = rebuilt.element_properties(&layer)?.point_alpha()?.unwrap();
    assert_eq!(alpha.get_single().unwrap().get(0), Some(0.8));
    let label = rebuilt.element_ref(ElementQuery::children(&rebuilt.element_ref(note)?))?;
    assert_eq!(
        rebuilt
            .element_properties(&label)?
            .text()?
            .unwrap()
            .as_str(),
        "A"
    );
    let other = rebuilt.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root().facet("B").prefixed(&local))
            .slot(LayerSlot::Primary),
    )?;
    assert_eq!(
        rebuilt
            .element_properties(&other)?
            .point_alpha()?
            .unwrap()
            .get_fixed(),
        Some(0.6)
    );
    let replaced = rebuilt.replace_panel(&facet, child)?;
    assert!(replaced.element_info(&layer).is_err());
    let child = replaced
        .get_panel(&facet)?
        .try_into_family::<kind::MappedMarginal>()?;
    assert_eq!(child.get_theme_in(&local)?, Some(&Theme::nature()));
    Ok(())
}

#[test]
fn mapped_status_retains_original_rows_when_one_column_becomes_two() -> Result<()> {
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
    let root = map_wide_scatter(
        r#"indexed={binding="obs",y={numeric_only=true}}"#,
        &Bindings::new().bind("obs", vec![N::new("a", [1.])])?,
    )?;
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

#[test]
fn faceted_page_requests_survive_rebinding() -> Result<()> {
    use lichtung_plot::layout::SizeUnit;
    let child = Plot::scatter(N::new("x", [1., 2.]), N::new("y", [1., 2.]));
    let page = Plot::facet_series([("B", &child)], FacetLayout::row())?.size_with_unit(
        8.5,
        11.,
        SizeUnit::Inch,
    )?;
    for root in [
        page.clone(),
        page.clone().height(800),
        page.clone().width(700),
        page.clone().max_width(900),
        page.clear_size(),
    ] {
        let recipe = root.get_recipe()?;
        let rebuilt = faceted(recipe.build_with(&inputs(&recipe, &[])?)?);
        assert_eq!(rebuilt.get_size(), root.get_size());
        let expected = root.render()?;
        let output = rebuilt.render()?;
        assert_eq!(
            (output.width(), output.height(), output.physical_size()),
            (
                expected.width(),
                expected.height(),
                expected.physical_size()
            )
        );
    }
    Ok(())
}
