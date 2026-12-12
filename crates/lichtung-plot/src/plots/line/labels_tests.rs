use crate::{
    data::{DataPayload, DataRole, SourceRows},
    elements::{ElementQuery, ElementRef, LayerSlot, PointLabels, PointLayer},
    recipe::{BindingValueType, Bindings, RecipeFigure},
    CategoryValues, NumericValues, Plot, Result, Text,
};

fn line() -> Plot<crate::kind::Line> {
    Plot::line(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .source_rows(SourceRows::new([92, 17]).unwrap())
    .size(600, 400)
}
fn layer() -> PointLayer {
    PointLayer::new(
        NumericValues::new("x", [2., 5., 8.]),
        NumericValues::new("y", [4., 5., 6.]),
    )
}
fn reference(plot: &Plot<crate::kind::Line>) -> Result<ElementRef> {
    plot.element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))
}

#[test]
fn label_binding_belongs_to_the_supplemental_layer_and_replaces_literals() -> Result<()> {
    use crate::composition::{CompositionPlan, Placement};
    let old = CategoryValues::new("x", ["one", "two", "three"])?;
    let values = [
        Some(Text::new("first")),
        None,
        Some(Text::math("a_1").alt_text("last")),
    ];
    let rich = layer()
        .labels(old.clone())
        .labels_at(values.as_slice(), PointLabels::default())?;
    let plot = line().point_layer(rich.clone());
    let snapshot = plot.read_element(&reference(&plot)?)?;
    let value = snapshot.values(DataRole::Labels)?;
    assert!(value.source_rows().is_none());
    let DataPayload::TextValues(actual) = value.value() else {
        panic!("native source lost")
    };
    assert_eq!(actual.get(2), Some(values[2].as_ref()));
    assert_eq!(actual.is_valid(1), Some(false));
    let recipe = plot.get_recipe()?;
    assert!(recipe.style().is_err());
    let input = recipe
        .bindings()
        .iter()
        .find(|b| b.name() == "points_labels_at")
        .unwrap();
    assert_eq!(
        input.requirements()[0].value_type(),
        BindingValueType::TextValues
    );
    assert_eq!(
        input.requirements()[0].shape(),
        ["plot.point_layers[0].rows"]
    );
    assert!(plot
        .get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)
        .is_err());

    let plan = CompositionPlan::new(Plot::drawing(), [Placement::at(&snapshot, (0., 0.))?])?;
    let plan = plan.get_recipe()?;
    assert_eq!(plan.bindings().len(), 1);
    assert_eq!(
        plan.bindings()[0].requirements()[0].value_type(),
        BindingValueType::Native
    );

    plan.check_with([(plan.bindings()[0].name(), &snapshot)])?;

    let literal = line().point_layer(rich.labels(old.clone()));
    literal.get_recipe()?;
    let restored = literal.read_element(&reference(&literal)?)?;
    assert_eq!(restored.category(DataRole::Labels)?, old);
    Ok(())
}

#[test]
fn bound_labels_use_line_positions_and_only_their_own_visible_slots() -> Result<()> {
    use crate::elements::ElementRole;
    let plot = line()
        .x_limits(3., 10.)
        .point_layer(layer().radius(7)?.labels_at(
            [Some("\u{10ffff}"), None, Some("same")],
            PointLabels::default(),
        )?)
        .point_layer(
            layer()
                .radius(7)?
                .labels(CategoryValues::new("x", ["outside", "other", "same"])?),
        );
    let root = reference(&plot)?;
    let frame = plot.render_for_picking()?;
    let visible = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::DataLabel && e.reference() == Some(&root.row_slot(2)))
        .unwrap();
    assert!(visible.source_rows().is_none());
    let last = frame.output().text_metrics(root.row_slot(2))?;
    assert_eq!(last, frame.output().text_metrics(&root)?);
    assert!(frame.output().text_metrics(root.row_slot(1)).is_err());
    assert!(frame.output().text_metrics(root.row_id(92)).is_err());
    assert!(!frame.output().drawn_element(&root.row_slot(1))?.is_empty());
    let bytes = frame
        .output()
        .encode(crate::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let positions: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text") && n.text() == Some("same"))
        .map(|n| (n.attribute("x").unwrap(), n.attribute("y").unwrap()))
        .collect();
    assert_eq!(positions.len(), 2);
    assert_eq!(positions[0], positions[1]);
    let literal = plot.element_ref(LayerSlot::Added(1))?;
    assert_eq!(last, frame.output().text_metrics(literal.row_slot(2))?);
    assert!(frame.output().text_metrics(literal.row_slot(0)).is_err());
    Ok(())
}

#[test]
fn overlaid_line_keeps_supplemental_labels_in_the_shared_frame_and_frozen_layer() -> Result<()> {
    use crate::{coordinates::AxisRef, layout::PanelPath, Canvas};
    let source = line().x_limits(0., 4.).point_layer(layer().labels_at(
        [None, None, Some(Text::math("x_2").alt_text("supplemental"))],
        PointLabels::default(),
    )?);
    let canvas = Canvas::grid(1, 2)?
        .size(1000, 400)
        .panel(0, 0, line().overlay(source)?)?
        .panel(0, 1, line())?
        .range_group(AxisRef::X, [(0, 0), (0, 1)])?;
    let recipe = canvas.get_recipe()?;
    assert!(recipe.style_in(PanelPath::root().panel(0, 0)).is_err());
    recipe.style_in(PanelPath::root().panel(0, 1))?;
    let x = NumericValues::new("x", [0., 10.]);
    let rows = SourceRows::new([92, 17])?;
    let mut bindings = Bindings::new();
    for owner in ["panel_0_0", "panel_0_0_layer_0", "panel_0_1"] {
        bindings = bindings
            .bind(format!("{owner}_x"), &x)?
            .bind(format!("{owner}_y"), &x)?
            .bind(format!("{owner}_source_rows"), &rows)?;
    }
    let bindings = bindings
        .bind(
            "panel_0_0_layer_0_points_x",
            NumericValues::new("x", [2., 5., 8.]),
        )?
        .bind(
            "panel_0_0_layer_0_points_y",
            NumericValues::new("y", [4., 5., 6.]),
        )?
        .bind(
            "panel_0_0_layer_0_points_labels_at",
            crate::data::TextValues::nullable(
                "t",
                [None, None, Some(Text::math("y_3").alt_text("rebound"))],
            )?,
        )?;
    let RecipeFigure::Canvas(canvas) = recipe.build_with(&bindings)? else {
        panic!("expected canvas")
    };
    let overlay = canvas.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root().panel(0, 0))
            .slot(LayerSlot::Added(0)),
    )?;
    let out = canvas.render()?;
    let piece = out.drawn_element(&overlay)?;
    let replay = Plot::drawing().size(1000, 400).add(piece)?.render()?;
    let bytes = replay.encode(crate::output::Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&bytes)
        .unwrap()
        .contains("aria-label=\"rebound\""));
    Ok(())
}

#[test]
fn reattaching_a_layer_rebases_its_edits_without_converting_labels_to_authored_text() -> Result<()>
{
    use crate::elements::ElementEdit;
    let source = line().point_layer(
        layer()
            .legend_label(Text::math("s_0").alt_text("whole layer"))
            .alpha(0.4)?
            .labels_at(["a", "b", "c"], PointLabels::default().alpha(0.7)?)?,
    );
    let root = reference(&source)?;
    let source = source.edit_elements(
        [root.row_slot(2)],
        [ElementEdit::text("edited"), ElementEdit::font_size(19.)?],
    )?;
    let host = line()
        .point_layer(layer())
        .add(source.read_element(&root)?)?;
    let coords = NumericValues::new("x", [2., 5., 8.]);
    let values = NumericValues::new("y", [4., 5., 6.]);
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [0., 10.]))?
        .bind("y", NumericValues::new("y", [0., 10.]))?
        .bind("source_rows", SourceRows::new([92, 17])?)?
        .bind("points_x", &coords)?
        .bind("points_y", &values)?
        .bind("points_x_2", &coords)?
        .bind("points_y_2", &values)?
        .bind(
            "points_labels_at",
            CategoryValues::new("labels", ["one", "two", "rebound"])?,
        )?;
    let RecipeFigure::Line(host) = host.get_recipe()?.build_with(&bindings)? else {
        panic!("expected line")
    };
    let new = host.element_ref(ElementQuery::root().slot(LayerSlot::Added(1)))?;
    assert_eq!(
        host.read_element(&new)?.category(DataRole::Labels)?.get(2),
        Some(Some("rebound"))
    );
    let out = host.render()?;
    assert!(out.text_metrics(&new).is_err());
    assert!(out.text_metrics(root.row_slot(2)).is_err());
    assert_eq!(
        out.text_metrics(new.row_slot(2))?.font_size().to_bits(),
        19_f64.to_bits()
    );
    let bytes = out.encode(crate::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.attribute("aria-label") == Some("whole layer")));
    let run = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("edited"))
        .unwrap();
    assert_eq!(run.attribute("fill-opacity"), Some("0.7"));
    assert_eq!(run.attribute("font-size"), Some("19"));
    Ok(())
}
