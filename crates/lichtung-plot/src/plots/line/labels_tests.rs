use crate::{
    data::{DataRole, SourceRows},
    elements::{ElementQuery, ElementRef, LayerSlot, PointLabels, PointLayer},
    recipe::{Bindings, RecipeFigure},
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
fn right_label_clearance_uses_the_physical_point() -> Result<()> {
    use crate::layout::{MarginalRegion, PanelPath};
    use NumericValues as N;
    let x = N::new("measurement", [101., 102., 103.]);
    let y = N::new("statistic", [1., 2., 3.]);
    let point = PointLayer::new(N::new("x", [103.]), N::new("y", [3.]))
        .labels_at(["end-label"], PointLabels::default())?;
    let plot = Plot::marginal(y.clone(), x.clone()).right(Plot::line(x, y).point_layer(point))?;
    let child = plot.get_panel(&PanelPath::root().marginal(MarginalRegion::Right))?;
    let frame = child.size(800, 600).render_for_picking()?;
    let label = frame
        .elements()
        .iter()
        .find(|e| e.role() == crate::elements::ElementRole::DataLabel)
        .unwrap();
    assert_eq!(
        label.data_position().unwrap().as_numeric(),
        Some([3., 103.])
    );
    Ok(())
}

#[test]
fn removing_the_line_keeps_the_supplemental_row_and_its_label_pickable() -> Result<()> {
    let plot = line()
        .point_layer(layer().labels_at([None, Some("middle"), None], PointLabels::default())?)
        .into_drawing();
    let primary = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot.remove_elements([primary])?;
    let layer = plot.element_ref(LayerSlot::Added(0))?;
    let frame = plot.render_for_picking()?;
    let hits = frame.hit_test(frame.project((5., 5.))?.unwrap())?;
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].element().unwrap().reference(),
        Some(&layer.row_slot(1))
    );
    assert!(hits[0].source_rows().is_none());
    frame.output().text_metrics(layer.row_slot(1))?;
    Ok(())
}

#[test]
fn repel_threshold_counts_unlabelled_points_only_while_painted() -> Result<()> {
    use crate::{elements::ElementEdit, layout::LabelHideReason, text::LabelRepel};
    let points = PointLayer::new(
        NumericValues::new("x", [5.; 2]),
        NumericValues::new("y", [5.; 2]),
    )
    .labels_at(
        [None, Some("middle")],
        PointLabels::default().repel(LabelRepel::default().max_overlaps(1)),
    )?;
    let plot = line().point_layer(points);
    let root = reference(&plot)?;
    let out = plot.render()?;
    let suppressed = &out.layout_report()?.label_repels()[0];
    assert_eq!(
        suppressed.hide_reason(),
        Some(LabelHideReason::OverlapLimit)
    );
    assert_eq!(
        suppressed.conflicts()[0].reference(),
        Some(&root.row_slot(0))
    );
    let edited = plot.edit_elements([root.row_slot(0)], [ElementEdit::visible(false)])?;
    let out = edited.render()?;
    let shown = &out.layout_report()?.label_repels()[0];
    assert_eq!(shown.reference(), &root.row_slot(1));
    assert!(!shown.hidden() && !out.text_metrics(shown.reference())?.is_hidden());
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
fn broadcast_literal_labels_and_points_share_the_original_slot_visibility() -> Result<()> {
    use crate::{
        elements::{ElementEdit, ElementRole, ElementSelection, ViewTarget},
        layout::{FacetSpec, PanelPath},
    };
    let plot = Plot::line(
        NumericValues::new("x", [0., 10., 0., 10.]),
        NumericValues::new("y", [0., 10., 0., 10.]),
    )
    .source_rows(SourceRows::new([92, 17, 301, 904])?)
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["left", "left", "right", "right"],
    )?))
    .point_layer(
        layer()
            .labels(CategoryValues::new("note", ["near", "middle", "far"])?)
            .target(ViewTarget::each()),
    )
    .size(1200, 500);
    let left = PanelPath::root().facet("left");
    let slot = LayerSlot::Added(0);
    let selected = plot
        .element_ref(ElementQuery::root().slot(slot).panel(left.clone()))?
        .row_slot(2);
    let plot = plot.edit_elements([selected.clone()], [ElementEdit::visible(false)])?;
    assert!(!plot.element_info(&selected)?.visible());
    let frame = plot.render_for_picking()?;
    let mut roles = Vec::new();
    for mark in frame
        .elements()
        .iter()
        .filter(|m| m.layer_slot() == Some(slot))
    {
        assert!(mark.source_rows().is_none());
        if mark.reference().unwrap().selection() == Some(&ElementSelection::RowSlot(2)) {
            assert_eq!(mark.panel(), &PanelPath::root().facet("right"));
            roles.push(mark.role());
        }
    }
    assert_eq!(roles, [ElementRole::Point, ElementRole::DataLabel]);
    Ok(())
}

#[test]
fn split_point_labels_follow_independent_slots_across_rebinding() -> Result<()> {
    use crate::{
        elements::ElementEdit,
        layout::{FacetSpec, PanelPath},
    };
    let x = NumericValues::new("t", [0., 10., 0., 10.]);
    let y = NumericValues::new("v", [0., 10., 0., 10.]);
    let sites = CategoryValues::new("site", ["A", "A", "B", "B"])?;
    let plot = Plot::line(x.clone(), y.clone())
        .facet(FacetSpec::column(sites.clone()))
        .size(1100, 480)
        .point_layer(
            layer()
                .split(CategoryValues::new("site", ["A", "B", "A"])?)
                .labels_at(["first", "second", "third"], PointLabels::default())?,
        );
    let at = |site| {
        ElementQuery::root()
            .slot(LayerSlot::Added(0))
            .panel(PanelPath::root().facet(site))
    };
    let last = plot.element_ref(at("A"))?.row_slot(2);
    // A declaration edit moves with the independent slot, but a more
    // specific occurrence edit must not cross the panel boundary.
    let plot = plot
        .edit_elements(
            [last.declaration().row_slot(2)],
            [ElementEdit::text("edited")],
        )?
        .edit_elements([last.clone()], [ElementEdit::text("local")])?;
    let before = plot.render()?;
    before.text_metrics(&last)?;
    let format = crate::output::Format::svg().preserve_text(true);
    assert!(std::str::from_utf8(&before.encode(format.clone())?)
        .unwrap()
        .contains(">local<"));
    let bindings = Bindings::new()
        .bind("x", x)?
        .bind("y", y)?
        .bind("facet_column", sites)?
        .bind("points_x", NumericValues::new("x", [2., 5., 8.]))?
        .bind("points_y", NumericValues::new("y", [4., 5., 6.]))?
        .bind(
            "points_split",
            CategoryValues::new("site", ["A", "A", "B"])?,
        )?
        .bind(
            "points_labels_at",
            CategoryValues::new("labels", ["a", "b", "c"])?,
        )?;
    let RecipeFigure::Line(rebound) = plot.get_recipe()?.build_with(&bindings)? else {
        panic!("expected line")
    };
    let out = rebound.render()?;
    out.text_metrics(rebound.element_ref(at("B"))?.row_slot(2))?;
    assert!(out
        .text_metrics(rebound.element_ref(at("A"))?.row_slot(2))
        .is_err());
    let svg = out.encode(format)?;
    assert!(std::str::from_utf8(&svg).unwrap().contains(">edited<"));
    Ok(())
}

#[test]
fn overlaid_line_keeps_supplemental_labels_in_the_shared_frame_and_frozen_layer() -> Result<()> {
    use crate::{
        coordinates::AxisRef,
        elements::{ElementEdit, LayerOrder},
        layout::PanelPath,
        Canvas,
    };
    let source = line()
        .x_limits(0., 4.)
        .point_layer(layer())
        .point_layer(layer().labels_at([None, None, Some("original")], PointLabels::default())?);
    let first = reference(&source)?;
    let labeled = source.element_ref(LayerSlot::Added(1))?;
    let source = source
        .remove_elements([first])?
        .move_elements([labeled.clone()], LayerOrder::Below)?
        .edit_elements(
            [labeled.row_slot(2)],
            [ElementEdit::text(
                Text::math("x_2").alt_text("supplemental"),
            )],
        )?;
    let host = line().overlay(source)?;
    let overlay = host.description().added_layers_spec()[0]
        .as_scientific()
        .unwrap();
    assert_eq!(
        overlay.source.layer_draw_order_spec(),
        [LayerSlot::Added(1), LayerSlot::Primary]
    );
    let canvas = Canvas::grid(1, 2)?
        .size(1000, 400)
        .panel(0, 0, host)?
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

fn styled_formula(value: &str) -> Text {
    Text::runs(vec![
        crate::TextRun::Math(value.into()).style(crate::TextRunStyle::default().underline(true))
    ])
    .alignment(crate::text::TextAlignment::End)
}

#[test]
fn label_style_keeps_data_directions_at_each_layout_owner() -> Result<()> {
    use crate::{
        coordinates::{DataCoordinate, DataPosition},
        elements::{ElementEdit, ElementEditField},
        recipe::{PlotRecipeScope, Recipe},
        text::{TextAlignment, TextLayout, TextOrientation},
        Color,
    };
    let point = |x, y| -> Result<_> {
        Ok(DataPosition::new(
            DataCoordinate::numeric(x)?,
            DataCoordinate::numeric(y)?,
        ))
    };
    let layout = |x, y| -> Result<_> {
        Ok(
            TextLayout::default().orientation(TextOrientation::data_direction(
                point(1., 1.)?,
                point(x, y)?,
            )),
        )
    };
    let rows = ["a", "b", "c"];
    let donor = layout(9876., 1.)?.alignment(TextAlignment::End);
    let ink = PointLabels::default().color(Color::rgb(53, 37, 77));
    let source = line()
        .x_tick_text_layout(donor.clone())
        .point_layer(
            layer()
                .label_text_layout(donor.clone())
                .labels_at(rows, ink.clone().layout(donor.clone()))?,
        )
        .point_layer(layer().labels_at(rows, ink.clone())?);
    let first = reference(&source)?;
    let source = source.edit_elements(
        [first],
        [ElementEdit::text_layout(
            donor.alignment(TextAlignment::Start),
        )],
    )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read_to_string(&path)?;
    assert!(!bytes.contains("9876"));
    source.get_recipe()?.style()?.write(&path)?;
    assert_eq!(std::fs::read_to_string(&path)?, bytes);
    let lower = layout(1., 3.)?;
    let upper = layout(2., 4.)?;
    let receiver = line()
        .x_tick_text_layout(upper.clone())
        .y_tick_text_layout(lower.clone())
        .point_layer(
            layer()
                .label_text_layout(lower.clone())
                .labels_at(rows, PointLabels::default())?,
        )
        .point_layer(
            layer()
                .label_text_layout(lower.clone())
                .labels_at(rows, PointLabels::default().layout(upper.clone()))?,
        );
    let first = reference(&receiver)?;
    let applied = receiver.apply_style(&Recipe::read(&path)?)?;
    let expected = lower.clone().alignment(TextAlignment::End);
    assert_eq!(
        applied.element_properties(&first)?.text_layout()?,
        Some(lower.clone().alignment(TextAlignment::Start))
    );
    let cleared =
        applied.edit_elements([first], [ElementEdit::clear(ElementEditField::TextLayout)])?;
    let plot = cleared.description();
    let points = plot.point_layers();
    assert_eq!(points[0].label_layout.as_ref(), Some(&expected));
    assert_eq!(
        points[0].get_point_labels(),
        Some(&ink.clone().layout(expected))
    );
    assert_eq!(
        points[1].get_point_labels(),
        Some(&ink.layout(upper.clone()))
    );
    assert_eq!(points[1].label_layout.as_ref(), Some(&lower));
    assert_eq!(
        plot.text_layouts().ticks,
        [Some(upper.alignment(TextAlignment::End)), Some(lower)]
    );
    Ok(())
}

#[test]
fn named_attachments_style_only_the_effective_key_and_keep_receiver_policy() -> Result<()> {
    use crate::{
        elements::{Element, Layer, LayerKey, Overlay},
        recipe::{PlotRecipeScope, Recipe},
        TextSyntax,
    };
    let named = |name| Overlay::default().name(name);
    let keyed = |text| line().series_key(LayerKey::Label(text));
    let rect = || Ok::<_, crate::Error>(Layer::new(vec![Element::rect(0., 0., 1., 1.)?]));
    let outer = |text: Text| text.alignment(crate::text::TextAlignment::Start);
    let source = line()
        .overlay_with(keyed(styled_formula("a")), named("first"))?
        .overlay_with(
            keyed(styled_formula("b")),
            named("second").key(LayerKey::Label(outer(Text::new("former")))),
        )?
        .add_with(
            rect()?,
            named("shade").key(LayerKey::Label(styled_formula("c"))),
        )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read_to_string(&path)?;
    assert!(!bytes.contains("former"));
    source.get_recipe()?.style()?.write(&path)?;
    assert_eq!(bytes, std::fs::read_to_string(&path)?);
    let xml = "<math><mi>v</mi></math>";
    let imported = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("own key");
    let target = line()
        .add_with(
            rect()?,
            named("shade").key(LayerKey::Label(Text::math("t"))),
        )?
        .overlay_with(keyed(imported.clone()), named("second"))?
        .overlay_with(
            line(),
            named("first").key(LayerKey::Label(imported.clone())),
        )?;
    let style = Recipe::read(&path)?;
    let applied = target.apply_style(&style)?;
    let layers = applied.description().added_layers_spec();
    assert_eq!(
        layers[0].content.layer_key(),
        &LayerKey::Label(styled_formula("t"))
    );
    let second = layers[1].as_scientific().unwrap();
    assert!(!second.key_from_overlay);
    assert_eq!(
        second.source.payload.series_key,
        LayerKey::Label(outer(imported.clone()))
    );
    let first = layers[2].as_scientific().unwrap();
    assert!(first.key_from_overlay);
    let LayerKey::Label(key) = first.attachment_key() else {
        panic!("lost attachment key")
    };
    assert_eq!(key.get_alt_text(), Some("own key"));
    assert_eq!(key.get_markup_source(), None);
    assert_eq!(key.parts()[0].get_source(), Some(xml));
    assert_eq!(
        key.parts()[0].get_style(),
        styled_formula("v").parts()[0].get_style()
    );
    let wrong = line().overlay_with(keyed(imported), named("other"))?;
    let error = wrong.apply_style(&style).err().unwrap();
    assert!(error.to_string().contains("added_layers[0]"), "{error}");
    Ok(())
}
