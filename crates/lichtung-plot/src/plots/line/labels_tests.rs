use crate::{
    data::{DataPayload, DataRole, SourceRows},
    elements::{ElementQuery, ElementRef, LayerSlot, PointLabels, PointLayer},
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
    assert!(plot.get_recipe().is_err());
    assert!(plot
        .get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)
        .is_err());

    let plan = CompositionPlan::new(Plot::drawing(), [Placement::at(snapshot, (0., 0.))?])?;
    assert!(plan
        .get_recipe()
        .unwrap_err()
        .to_string()
        .contains("labels_at"));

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
        .contains("aria-label=\"supplemental\""));
    Ok(())
}

#[test]
fn reattaching_a_layer_rebases_its_edits_without_converting_labels_to_authored_text() -> Result<()>
{
    use crate::elements::ElementEdit;
    let source = line().point_layer(
        layer()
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
    let new = host.element_ref(ElementQuery::root().slot(LayerSlot::Added(1)))?;
    assert_eq!(
        host.read_element(&new)?.category(DataRole::Labels)?.get(2),
        Some(Some("c"))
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
    let run = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("edited"))
        .unwrap();
    assert_eq!(run.attribute("fill-opacity"), Some("0.7"));
    assert_eq!(run.attribute("font-size"), Some("19"));
    Ok(())
}
