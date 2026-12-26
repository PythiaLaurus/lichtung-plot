use lichtung_plot::{
    coordinates::AxisWindow2D,
    elements::{Element, ElementEdit, ElementQuery, GuideSpec, LayerSlot, ViewTarget},
    layout::{FacetSpec, LayoutRect, MarginalRegion, PanelPath, RectRef},
    recipe::{Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    CategoryValues, InsetOptions, NumericValues as N, Plot, Result, Theme,
};

fn primary(path: PanelPath) -> ElementQuery {
    ElementQuery::root().panel(path).slot(LayerSlot::Primary)
}

#[test]
fn nested_insets_rebind_independent_rows_and_inherit_the_actual_parent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("nested.toml");
    let data = N::new("obs", [0., 1., 2.]);
    let original = Plot::line(data.clone(), data.clone())
        .size(1200, 950)
        .theme(Theme::science())
        .inset_with(
            Plot::scatter(data.clone(), data.clone())
                .default_theme(Theme::chi())
                .inset(
                    Plot::line(data.clone(), data.clone()).theme(Theme::publication()),
                    LayoutRect::pixels(15., 15., 300., 230.)?,
                )?,
            LayoutRect::fraction(0.24, 0.1, 0.7, 0.8)?,
            InsetOptions::default()
                .source_window(AxisWindow2D::new((0.1, 0.5), (0.3, 1.1))?)
                .connectors(true),
        )?;
    original.recipe(&path)?;
    let mut recipe = Recipe::read(&path)?;
    recipe.rename_binding("inset_0_inset_0_y", "detail")?;
    let detail = recipe
        .bindings()
        .iter()
        .find(|b| b.name() == "detail")
        .unwrap();
    assert_eq!(
        detail.requirements()[0].shape(),
        ["plot.insets[0].plot.insets[0].plot.rows"]
    );
    let x = N::new("obs", [0., 1.]);
    let y = N::new("obs", [2., 1.]);
    let bindings = [
        ("x", &data),
        ("y", &data),
        ("inset_0_x", &data),
        ("inset_0_y", &data),
        ("inset_0_inset_0_x", &x),
        ("detail", &y),
    ];
    recipe.check_with(bindings)?;
    // Declaration binding alone succeeds. Science checks must visit the
    // grandchild, where no finite segment can be prepared.
    let missing = N::new("obs", [f64::NAN; 2]);
    let mut invalid = bindings;
    invalid[5] = ("detail", &missing);
    assert!(recipe.check_with(invalid).is_err());
    let RecipeFigure::Line(plot) = recipe.build_with(bindings)? else {
        panic!()
    };
    let parent = Theme::nature();
    let points = parent.marks().get_points();
    let marks = parent.marks().clone().points(
        points
            .clone()
            .radii(points.get_radii().clone().scatter(19)?)?,
    )?;
    let plot = plot.theme(parent.customize().marks(marks).build()?);
    let frame = plot.render_for_picking()?;
    let child = PanelPath::root().inset(0);
    let detail = child.clone().inset(0);
    // The parent changed after the recipe was loaded. Only the receiving
    // theme paints the middle point this far from its center.
    let (x, y) = frame.project_in(&child, (1., 1.))?.unwrap();
    let hits = frame.hit_test((x + 14., y))?;
    assert_eq!(hits[0].panel(), &child);
    let layer = plot.element_ref(primary(child.clone()))?;
    let middle = plot
        .element_ref(ElementQuery::children(&layer))?
        .row_slot(1);
    assert_eq!(hits[0].element().unwrap().reference(), Some(&middle));
    let rebound = frame.project_in(&detail, (0.25, 1.75))?.unwrap();
    let hits = frame.hit_test_with_radius(rebound, 1.)?;
    assert_eq!(hits[0].panel(), &detail);
    assert_eq!(hits[0].layer_slot(), Some(LayerSlot::Primary));
    plot.recipe(&path)?;
    let document: toml_edit::DocumentMut = std::fs::read_to_string(&path)?.parse().unwrap();
    let child = &document["plot"]["insets"][0]["plot"];
    assert_eq!(
        child["insets"][0]["plot"]["theme"]["preset"].as_str(),
        Some("publication")
    );
    assert!(child.get("theme").is_none());
    assert_eq!(child["default_theme"]["preset"].as_str(), Some("chi"));
    Ok(())
}

#[test]
fn broadcast_edits_follow_the_original_facet_and_style_keeps_receiver_geometry() -> Result<()> {
    let values = N::new("v", [0., 1., 2., 3.]);
    let base = Plot::line(values.clone(), values.clone()).facet(FacetSpec::column(
        CategoryValues::new("key", ["A", "A", "B", "B"])?,
    ));
    let child = Plot::scatter(values.clone(), values.clone());
    let source = base.clone().inset_with(
        &child,
        LayoutRect::fraction(0., 0., 0.5, 0.5)?,
        InsetOptions::default()
            .target(ViewTarget::Each)
            .connectors(true),
    )?;
    let layer = |key| primary(PanelPath::root().facet(key).inset(0));
    let b = source.element_ref(layer("B"))?;
    let source = source.edit_elements([b], ElementEdit::point_size(8.)?)?;
    let recipe = source.get_recipe()?;
    let bindings = Bindings::new()
        .bind("x", &values)?
        .bind("y", &values)?
        .bind(
            "facet_column",
            CategoryValues::new("key", ["B", "A", "B", "A"])?,
        )?
        .bind("inset_0_x", &values)?
        .bind("inset_0_y", &values)?;
    let RecipeFigure::Line(rebuilt) = recipe.build_with(&bindings)? else {
        panic!()
    };
    for (key, size) in [("B", Some(8.)), ("A", None)] {
        let child = rebuilt.element_ref(layer(key))?;
        assert_eq!(rebuilt.element_properties(&child)?.point_size()?, size);
    }
    let rect = LayoutRect::pixels(10., 20., 310., 270.)?;
    let receiver = base.size(1300, 800).inset_with(
        child.theme(Theme::chi()),
        rect,
        InsetOptions::default().target(ViewTarget::Each),
    )?;
    let a = receiver.element_ref(layer("A"))?;
    let receiver = receiver.edit_elements([a], ElementEdit::point_size(5.)?)?;
    for style in [
        rebuilt.get_recipe_with_scope(PlotRecipeScope::Style)?,
        recipe.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let applied = receiver.clone().apply_style(&style)?;
        let drawing = applied.render()?;
        let report = drawing.layout_report()?;
        for (key, size) in [("A", Some(5.)), ("B", Some(8.))] {
            let panel = PanelPath::root().facet(key);
            let parent = report.rect(&RectRef::plot_area(panel.clone()))?;
            let rect = report.rect(&RectRef::panel(panel.inset(0)))?;
            assert_eq!(
                (
                    rect.left() - parent.left(),
                    rect.top() - parent.top(),
                    rect.width(),
                    rect.height()
                ),
                (10., 20., 310., 270.)
            );
            let layer = applied.element_ref(layer(key))?;
            assert_eq!(applied.element_properties(&layer)?.point_size()?, size);
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("styled.toml");
        applied.recipe(&path)?;
        let doc: toml_edit::DocumentMut = std::fs::read_to_string(path)?.parse().unwrap();
        let inset = &doc["plot"]["insets"][0];
        assert!(inset.get("connectors").is_none());
        assert!(inset["plot"].get("theme").is_none());
    }
    let lost = Bindings::new()
        .bind("x", &values)?
        .bind("y", &values)?
        .bind("facet_column", CategoryValues::new("key", ["A"; 4])?)?
        .bind("inset_0_x", &values)?
        .bind("inset_0_y", &values)?;
    let err = recipe.build_with(&lost).err().unwrap().to_string();
    assert!(err.contains("inset_edits"), "{err}");
    Ok(())
}

// A shared slot cannot replace a local inset declared on the joint draw.
fn reject_collision(recipe: &Recipe, bindings: Vec<(&str, &N)>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("collision.toml");
    recipe.write(&path)?;
    let mut doc: toml_edit::DocumentMut = std::fs::read_to_string(&path)?.parse().unwrap();
    doc["plot"]["insets"][0]["slot"] = toml_edit::value(0);
    std::fs::write(&path, doc.to_string())?;
    let err = Recipe::read(&path)?
        .build_with(bindings)
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("insets[0]") && err.contains("slot 0"), "{err}");
    Ok(())
}

#[test]
fn regional_insets_share_a_sparse_slot_without_duplicating_drawings() -> Result<()> {
    let v = N::new("v", [1., 2., 3.]);
    let rect = LayoutRect::fraction(0., 0., 1., 1.)?;
    let scatter = || Plot::scatter(v.clone(), v.clone());
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let host = |local| {
        Plot::marginal(v.clone(), v.clone())
            .joint(scatter().inset(local, rect)?)?
            .inset_with(
                scatter(),
                rect,
                InsetOptions::default().target(ViewTarget::members([joint.clone(), top.clone()])?),
            )
    };
    let plot = host(scatter().guide(GuideSpec::vertical(2.)))?;
    let guide = || {
        ElementQuery::root()
            .panel(joint.clone().inset(0))
            .slot(LayerSlot::Added(0))
    };
    let layer = plot.element_ref(guide())?;
    let leaf = plot.element_ref(ElementQuery::children(&layer))?;
    let mut edited = plot
        .clone()
        .edit_elements([leaf], ElementEdit::line_width(3.1)?)?;
    for (panel, size) in [
        (joint.clone().inset(0), 4.),
        (joint.clone().inset(1), 7.),
        (top.clone().inset(1), 9.),
    ] {
        let layer = edited.element_ref(primary(panel))?;
        edited = edited.edit_elements([layer], ElementEdit::point_size(size)?)?;
    }
    let recipe = edited.get_recipe()?;
    let local = N::new("local", [4., 5.]);
    let shared = N::new("shared", [3., 4., 5., 6.]);
    let bindings = recipe
        .bindings()
        .iter()
        .map(|b| {
            (
                b.name(),
                match b.name() {
                    "joint_inset_0_x" | "joint_inset_0_y" => &local,
                    "inset_1_x" | "inset_1_y" => &shared,
                    _ => &v,
                },
            )
        })
        .collect::<Vec<_>>();
    reject_collision(&recipe, bindings.clone())?;
    let RecipeFigure::MappedMarginal(rebuilt) = recipe.build_with(bindings)? else {
        panic!()
    };
    for (panel, x) in [
        (joint.clone().inset(0), 4.),
        (joint.clone().inset(1), 3.),
        (top.clone().inset(1), 3.),
    ] {
        let role = rebuilt
            .data_roles_in(&panel)?
            .into_iter()
            .find(|r| r.role() == Some(lichtung_plot::data::DataRole::X))
            .unwrap();
        assert_eq!(
            rebuilt.data(role.reference())?.numeric()?.get(0),
            Some(Some(x))
        );
    }
    // A matching index alone cannot redirect the guide edit to a segment.
    let other = host(scatter().add(Element::segment_xy(1., 1., 2., 2.)?)?)?;
    let style = recipe.style()?;
    assert!(other.apply_style(&style).is_err());
    for actual in [
        rebuilt,
        plot.clone().apply_style(&style)?,
        plot.apply_style(&edited.get_recipe_with_scope(PlotRecipeScope::Style)?)?,
    ] {
        let layer = actual.element_ref(guide())?;
        let leaf = actual.element_ref(ElementQuery::children(&layer))?;
        assert_eq!(actual.element_properties(&leaf)?.line_width()?, Some(3.1));
        assert!(actual.element_ref(primary(top.clone().inset(0))).is_err());
        for (panel, size) in [
            (joint.clone().inset(0), 4.),
            (joint.clone().inset(1), 7.),
            (top.clone().inset(1), 9.),
        ] {
            let layer = actual.element_ref(primary(panel))?;
            assert_eq!(actual.element_properties(&layer)?.point_size()?, Some(size));
        }
        assert_eq!(actual.get_recipe()?.bindings().len(), 8);
    }
    Ok(())
}

#[test]
fn matrix_reordering_keeps_the_keyed_edit_until_the_drawing_is_replaced() -> Result<()> {
    use lichtung_plot::scales::ColorChannel;
    let a = N::new("a", [1., 2., 4.]);
    let b = N::new("b", [3., 4., 5.]);
    let cell = PanelPath::root().matrix("a", "b");
    let native = PanelPath::root().matrix("b", "a");
    let plot = Plot::matrix(vec![a.clone(), b.clone()])
        .pair_mark("a", "b", Plot::line(a.clone(), b.clone()))?
        .inset_with(
            Plot::scatter(a.clone(), b.clone()).add(Element::text("producer"))?,
            LayoutRect::fraction(0., 0., 1., 1.)?,
            InsetOptions::default().target(ViewTarget::members([cell.clone(), native.clone()])?),
        )?;
    let query = primary(cell.clone().inset(0));
    let layer = plot.element_ref(query.clone())?;
    let note = ElementQuery::root()
        .panel(cell.clone().inset(0))
        .slot(LayerSlot::Added(0));
    let label = plot.element_ref(ElementQuery::children(&plot.element_ref(note.clone())?))?;
    let plot = plot
        .replace_element(&label, Element::text("keyed"))?
        .edit_elements(
            [layer],
            [
                ElementEdit::point_size(11.)?,
                ElementEdit::point_color(ColorChannel::numeric(N::new("hue", [0., 1., 2.]))),
            ],
        )?;
    assert!(plot
        .get_recipe_with_scope(PlotRecipeScope::Style)?
        .bindings()
        .is_empty());
    let recipe = plot.get_recipe()?;
    assert!(recipe.style()?.bindings().is_empty());
    let vars = vec![b.clone(), a.clone()];
    let hue = N::new("fresh", [60., 20., 40.]);
    let mut bindings = Bindings::new().bind("variables", &vars)?;
    for binding in recipe.bindings().iter().filter(|b| b.name() != "variables") {
        let values = if binding.name() == "inset_edit_0_point_color" {
            &hue
        } else {
            &b
        };
        bindings = bindings.bind(binding.name(), values)?;
    }
    let RecipeFigure::MappedMatrix(rebuilt) = recipe.build_with(&bindings)? else {
        panic!()
    };
    let RecipeFigure::MappedMatrix(rebuilt) = rebuilt.get_recipe()?.build_with(&bindings)? else {
        panic!()
    };
    let label = rebuilt.element_ref(ElementQuery::children(&rebuilt.element_ref(note)?))?;
    assert_eq!(
        rebuilt
            .element_properties(&label)?
            .text()?
            .unwrap()
            .as_str(),
        "keyed"
    );
    let edited = rebuilt.element_ref(query.clone())?;
    let props = rebuilt.element_properties(&edited)?;
    assert_eq!(props.point_size()?, Some(11.));
    let Some(ColorChannel::Numeric { values, .. }) = props.point_color()? else {
        panic!()
    };
    assert_eq!(values.get(0), Some(Some(60.)));
    let other = rebuilt.element_ref(primary(native.inset(0)))?;
    let other = rebuilt.element_properties(&other)?;
    assert_eq!(other.point_size()?, None);
    assert!(other.point_color()?.is_none());
    let replaced = rebuilt.clear_pair_mark("a", "b")?;
    assert!(replaced.element_properties(&edited).is_err());
    assert_eq!(
        replaced
            .element_properties(&replaced.element_ref(query)?)?
            .point_size()?,
        None
    );
    let inputs = Bindings::new()
        .bind("variables", &vars)?
        .bind("inset_0_x", &a)?
        .bind("inset_0_y", &b)?;
    let RecipeFigure::Matrix(reset) = replaced.get_recipe()?.build_with(&inputs)? else {
        panic!()
    };
    let note = reset.element_ref(
        ElementQuery::root()
            .panel(cell.inset(0))
            .slot(LayerSlot::Added(0)),
    )?;
    let label = reset.element_ref(ElementQuery::children(&note))?;
    assert_eq!(
        reset.element_properties(&label)?.text()?.unwrap().as_str(),
        "producer"
    );
    Ok(())
}
