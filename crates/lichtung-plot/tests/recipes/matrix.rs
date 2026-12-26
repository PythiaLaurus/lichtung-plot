use lichtung_plot::{
    data::{DataRole, PanelData, RawKey},
    elements::{ElementEdit, ElementQuery, LayerSlot},
    layout::PanelPath,
    plots::{MatrixMark, PlotKind},
    recipe::{Bindings, Recipe, RecipeFigure},
    NumericValues as N, Plot, Result,
};

#[test]
fn rediscovery_moves_an_edited_pair_across_the_corner_by_key() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("regions.toml");
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
bindings.data={}
[plot]
kind="matrix"
input.pairs={binding="data",x_vars={keys=["B","A"]},y_vars={numeric_only=true},corner=true}
matrix.diagonal.mark="pair"
matrix.lower.mark="blank"
[plot.matrix.off_diagonal.draw]
bind={u="x",v="y"}
recipe={recipe_version="0.7.0",bindings={u={},v={}},plot={kind="scatter",input.xy={x={binding="u"},y={binding="v"}}}}
"#,
    )?;
    let a = N::new("A", [1., 2.]);
    let b = N::new("B", [3., 4.]);
    let first = vec![a.clone(), b.clone()];
    let RecipeFigure::MappedMatrix(plot) = Recipe::read(&file)?.build_with([("data", &first)])?
    else {
        panic!()
    };
    let aa = PanelPath::root().matrix("A", "A");
    assert!(plot.get_panel(&aa).is_err());
    let bb = PanelPath::root().matrix("B", "B");
    let query = ElementQuery::root().panel(bb).slot(LayerSlot::Primary);
    let layer = plot.element_ref(query.clone())?;
    let mut recipe = plot
        .edit_elements([layer], ElementEdit::point_size(7.)?)?
        .get_recipe()?;
    for values in [
        vec![b.clone(), a.clone()],
        vec![N::new("C", [5., 6.]), b, a],
    ] {
        let RecipeFigure::MappedMatrix(plot) = recipe.build_with([("data", &values)])? else {
            panic!()
        };
        assert_eq!(
            plot.element_properties(&plot.element_ref(query.clone())?)?
                .point_size()?,
            Some(7.)
        );
        let other = plot.get_panel(&aa)?;
        assert_eq!(other.kind(), PlotKind::Scatter);
        let root = other.element_ref(LayerSlot::Primary)?;
        assert_ne!(other.element_properties(&root)?.point_size()?, Some(7.));
        assert_eq!(
            plot.get_panel(&PanelPath::root().matrix("B", "A"))?.kind(),
            PlotKind::Drawing
        );
        recipe = plot.get_recipe()?;
    }
    Ok(())
}

#[test]
fn typed_pair_has_an_independent_source_and_exposes_the_shadowed_rule() -> Result<()> {
    let a = N::new("a", [1., 2.]).with_field_key(RawKey::from(7), "a");
    let vars = vec![a, N::new("7", [3., 4.])];
    let x = N::new("p", [1., 2., 3.]);
    let plot = Plot::matrix(vars.clone())
        .lower(MatrixMark::Blank)?
        .pair_mark(7, "7", Plot::line(x.clone(), x.clone()))?;
    let recipe = plot.get_recipe()?;
    let mut bindings = Bindings::new().bind("variables", &vars)?;
    for b in recipe.bindings().iter().filter(|b| b.name() != "variables") {
        let field = b.requirements()[0].role().rsplit('.').next().unwrap();
        let numbers = match field {
            "x" => [10., 20., 30.],
            "y" => [9., 6., 3.],
            _ => panic!("unexpected {field}"),
        };
        bindings = bindings.bind(b.name(), N::new(field, numbers))?;
    }
    let figure = recipe.build_with(&bindings)?;
    assert_eq!(figure.kind(), Some(PlotKind::Matrix));
    let RecipeFigure::MappedMatrix(plot) = figure else {
        panic!()
    };
    let cell = PanelPath::root().matrix(7, "7");
    let pair = plot.get_panel(&cell)?;
    assert_eq!(pair.data(DataRole::X)?.numeric()?.get(2), Some(Some(30.)));
    assert_eq!(pair.data(DataRole::Y)?.numeric()?.get(2), Some(Some(3.)));
    let plot = plot.clear_pair_mark(7, "7")?;
    assert_eq!(plot.get_panel(&cell)?.kind(), PlotKind::Drawing);
    let opaque = plot.pair_mark(7, "7", |s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)))?;
    let err = opaque.get_recipe().err().unwrap().to_string();
    assert!(err.contains("plot.matrix.pairs[0].draw"), "{err}");
    Ok(())
}

#[test]
fn clearing_the_only_pair_restores_the_native_recipe() -> Result<()> {
    let vars = vec![N::new("u", [1., 3.]), N::new("v", [3., 5.])];
    let recipe = Plot::matrix(vars.clone())
        .pair_mark("u", "v", MatrixMark::Blank)?
        .clear_pair_mark("u", "v")?
        .get_recipe()?;
    assert!(matches!(
        recipe.build_with([("variables", &vars)])?,
        RecipeFigure::Matrix(_)
    ));
    Ok(())
}

#[test]
fn projected_properties_distinguish_producer_values_from_withdrawn_edits() -> Result<()> {
    use lichtung_plot::{
        data::{PanelDraw, PanelRole, SourceRows},
        elements::ElementEditField,
        scales::{AlphaEncoding, SizeScale},
    };
    let vars = vec![N::new("a", [1., 2.]), N::new("b", [3., 4.])];
    let scatter = Plot::scatter(vars[0].clone(), vars[1].clone()).point_alpha(0.5)?;
    let draw = PanelDraw::recipe(&scatter.get_recipe()?)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let plot = Plot::matrix(vars.clone()).off_diagonal(draw)?;
    let query = ElementQuery::root()
        .panel(PanelPath::root().matrix("a", "b"))
        .slot(LayerSlot::Primary);
    let layer = plot.element_ref(query.clone())?;
    let plot = plot
        .edit_elements([layer.row_slot(1)], ElementEdit::visible(false))?
        .edit_elements(
            [layer.row_slot(1)],
            ElementEdit::clear(ElementEditField::Visible),
        )?
        .edit_elements(
            [layer],
            [
                ElementEdit::point_alpha(Some(AlphaEncoding::theme())),
                ElementEdit::point_size_mapped(N::new("radius", [4., 3.]), SizeScale::default()),
            ],
        )?;
    // A withdrawn row request must not require the old member on rebuild.
    let vars = vec![N::new("a", [1.]), N::new("b", [3.])];
    let recipe = plot.get_recipe()?;
    let bindings = Bindings::new()
        .bind("variables", &vars)?
        .bind("cell_0_point_size", N::new("radius", [6.]))?;
    let RecipeFigure::MappedMatrix(plot) = recipe.build_with(&bindings)? else {
        panic!()
    };
    let plot = plot.source_rows(SourceRows::new([4])?)?;
    let layer = plot.element_ref(query.clone())?;
    let props = plot.element_properties(&layer)?;
    assert!(props.point_alpha()?.is_none());
    assert_eq!(props.point_size_mapped()?.unwrap().0.get(0), Some(Some(6.)));
    let other = plot.get_panel(&PanelPath::root().matrix("b", "a"))?;
    assert_eq!(
        other
            .element_properties(&other.element_ref(LayerSlot::Primary)?)?
            .point_alpha()?
            .unwrap()
            .get_fixed(),
        Some(0.5)
    );
    let plot = plot.edit_elements(
        [layer],
        [
            ElementEdit::point_alpha(Some(AlphaEncoding::fixed(0.75)?)),
            ElementEdit::point_size(7.)?,
        ],
    )?;
    let recipe = plot.get_recipe()?;
    let bindings = Bindings::new()
        .bind("variables", &vars)?
        .bind("source_rows", SourceRows::new([4])?)?;
    let RecipeFigure::MappedMatrix(plot) = recipe.build_with(&bindings)? else {
        panic!()
    };
    let props = plot.element_properties(&plot.element_ref(query)?)?;
    assert_eq!(props.point_alpha()?.unwrap().get_fixed(), Some(0.75));
    assert_eq!(props.point_size()?, Some(7.));
    assert!(props.point_size_mapped()?.is_none());
    Ok(())
}

#[test]
fn projected_children_keep_original_siblings_and_current_replacements() -> Result<()> {
    use lichtung_plot::{
        data::{PanelDraw, PanelRole, SourceRows},
        elements::{Element, Layer, LayerOrder},
    };
    let vars = vec![N::new("a", [1., 2.]), N::new("b", [3., 4.])];
    let scatter = Plot::scatter(vars[0].clone(), vars[1].clone())
        .add(Element::group([
            Element::text("old"),
            Element::text("drop"),
            Element::text("keep"),
        ]))?
        .add(Element::point_at(2., 3.)?)?;
    let draw = PanelDraw::recipe(&scatter.get_recipe()?)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let plot = Plot::matrix(vars.clone()).off_diagonal(draw)?;
    let panel = PanelPath::root().matrix("a", "b");
    let layer = |i| {
        ElementQuery::root()
            .panel(panel.clone())
            .slot(LayerSlot::Added(i))
    };
    let group = plot.element_ref(ElementQuery::children(&plot.element_ref(layer(0))?))?;
    let refs = plot.elements(ElementQuery::children(&group))?;
    let other = plot.element_ref(layer(1))?;
    let plot = plot
        .edit_elements(
            [refs[2].clone(), refs[1].clone()],
            ElementEdit::visible(false),
        )?
        .move_elements([refs[2].clone()], LayerOrder::Below)?
        .remove_elements([refs[1].clone()])?
        .replace_element(&refs[0], Element::text("new"))?
        .replace_element(
            &other,
            Layer::new([Element::point()])
                .x(vars[0].clone())?
                .y(vars[1].clone())?,
        )?;
    let recipe = plot.get_recipe()?;
    let mut bindings = Bindings::new().bind("variables", &vars)?;
    for binding in recipe.bindings().iter().filter(|b| b.name() != "variables") {
        bindings = bindings.bind(binding.name(), N::new("new", [8., 9., 10.]))?;
    }
    let RecipeFigure::MappedMatrix(plot) = recipe.build_with(&bindings)? else {
        unreachable!()
    };
    let plot = plot.source_rows(SourceRows::new([50, 60])?)?;
    let bindings = bindings.bind("source_rows", SourceRows::new([50, 60])?)?;
    let RecipeFigure::MappedMatrix(plot) = plot.get_recipe()?.build_with(&bindings)? else {
        unreachable!()
    };
    let group = plot.element_ref(ElementQuery::children(&plot.element_ref(layer(0))?))?;
    let children = plot.elements(ElementQuery::children(&group))?;
    assert_eq!(children.len(), 2);
    assert!(!plot.element_info(&children[0])?.visible());
    assert_eq!(
        plot.element_properties(&children[0])?
            .text()?
            .unwrap()
            .as_str(),
        "keep"
    );
    assert!(plot.element_info(&children[1])?.visible());
    assert_eq!(
        plot.element_properties(&children[1])?
            .text()?
            .unwrap()
            .as_str(),
        "new"
    );
    assert!(plot
        .element_info(&plot.element_ref(layer(1))?.row_slot(2))
        .is_ok());
    let sibling = plot.get_panel(&PanelPath::root().matrix("b", "a"))?;
    let group = sibling.element_ref(ElementQuery::children(
        &sibling.element_ref(LayerSlot::Added(0))?,
    ))?;
    let children = sibling.elements(ElementQuery::children(&group))?;
    assert_eq!(children.len(), 3);
    for (child, word) in children.iter().zip(["old", "drop", "keep"]) {
        assert!(sibling.element_info(child)?.visible());
        assert_eq!(
            sibling.element_properties(child)?.text()?.unwrap().as_str(),
            word
        );
    }
    Ok(())
}
