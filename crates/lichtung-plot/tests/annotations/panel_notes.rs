//! Panel notes retain a semantic anchor and a declaration slot across reuse and moves.
use lichtung_plot::{
    composition::{CompositionPlan, Placement},
    coordinates::{
        AxisOptions, AxisRef, AxisScale, AxisSide, DataAreaCorner, DataCoordinate, SecondaryAxis,
    },
    data::Timestamp,
    elements::{
        ElementEdit, ElementQuery, ElementRole, LayerOrder, LayerSlot, Overlay, PlotTextAnnotation,
    },
    layout::{PanelPath, RectRef},
    recipe::RecipeFigure,
    text::{TextCoordinate, TextPosition},
    Element, NumericValues, Plot, Result, Text, TextTarget,
};

fn chart() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .size(480, 320)
}

#[test]
fn panel_note_terminal_offset_moves_the_measured_and_picked_ink() -> Result<()> {
    let donor = chart().text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "note")?);
    let root = donor.element_ref(LayerSlot::Added(0))?;
    let leaf = donor.element_ref(ElementQuery::children(&root))?;
    let original = donor.render()?;
    let before = original.text_metrics(&leaf)?.visible_bounds().unwrap();
    let snapshot = donor.read_element(&leaf)?;
    let shifted = snapshot.get_element().unwrap().clone().offset(33., 12.)?;
    let frame = chart().add(shifted)?.render_for_picking()?;
    let picked = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::Text)
        .unwrap();
    let note = picked.reference().unwrap();
    let out = frame.output();
    let metrics = out.text_metrics(TextTarget::panel_annotation(0))?;
    let ink = metrics.visible_bounds().unwrap();
    assert!((ink.left() - before.left() - 33.).abs() < 0.002);
    assert!((ink.top() - before.top() - 12.).abs() < 0.002);
    assert_eq!(out.text_metrics(note)?, metrics);
    assert_eq!(picked.ink_bounds(), Some(ink));
    assert_eq!(out.drawn_element(note)?.ink_bounds(), Some(ink));
    Ok(())
}

#[test]
fn panel_note_preserves_nanoseconds_on_a_reversed_secondary_axis() -> Result<()> {
    let at = |i: i128| Timestamp::from_unix_ns(1_844_993_112_999_999_993 + i);
    let y = TextCoordinate::data_area_fraction(0.25)?;
    let pos = TextPosition::new(
        TextCoordinate::data(DataCoordinate::instant(at(4)?)),
        y.clone(),
    );
    let donor = chart().text_annotation(PlotTextAnnotation::at(pos, "A")?);
    let root = donor.element_ref(LayerSlot::Added(0))?;
    let leaf = donor.element_ref(ElementQuery::children(&root))?;
    let opts = AxisOptions::new()
        .axis_limits(at(0)?.into(), at(13)?.into())?
        .reversed(true);
    // A fractional control in the same panel cancels the glyph's bearing.
    let control = TextPosition::new(TextCoordinate::data_area_fraction(9. / 13.)?, y);
    let base = chart()
        .size(750, 480)
        .secondary_axis(SecondaryAxis::independent(AxisSide::Top).options(opts)?)?
        .text_annotation(PlotTextAnnotation::at(control, "A")?)
        .render()?;
    let expected = base
        .text_metrics(TextTarget::panel_annotation(0))?
        .visible_bounds()
        .unwrap();
    let area = RectRef::plot_area(PanelPath::root());
    let pin = Placement::boxed(donor.read_element(&leaf)?, area)?
        .x_axis(AxisRef::secondary(AxisSide::Top, 0))?;
    let frame = CompositionPlan::new(&base, [pin])?.render_for_picking()?;
    let placed = frame
        .elements()
        .iter()
        .find(|e| e.placement_index() == Some(0))
        .unwrap()
        .ink_bounds()
        .unwrap();
    assert!((placed.left() - expected.left()).abs() < 0.002);
    assert!((placed.top() - expected.top()).abs() < 0.002);
    Ok(())
}

#[test]
fn panel_note_uses_the_selected_live_and_external_axis_only() -> Result<()> {
    let position = TextPosition::new(
        TextCoordinate::data(DataCoordinate::numeric(16.)?),
        TextCoordinate::data_area_fraction(0.25)?,
    );
    let donor = chart().text_annotation(PlotTextAnnotation::at(position, "x")?);
    let layer = donor.element_ref(LayerSlot::Added(0))?;
    let leaf = donor.read_element(&donor.element_ref(ElementQuery::children(&layer))?)?;
    let scale = AxisScale::function(Ok, Ok);
    let selected = scale.transform_identity().unwrap().clone();
    let top = SecondaryAxis::independent(AxisSide::Top)
        .limits(0., 64.)?
        .scale(scale)?;
    let live = chart()
        .x_limits(1., 256.)
        .x_scale(AxisScale::Log10)
        .x_reversed(true)
        .y_scale(AxisScale::function(Ok, Ok))
        .secondary_axis(top)?
        .add_with(leaf, Overlay::default().x_axis(AxisSide::Top))?;
    let out = live.render()?;
    let root = live.element_ref(LayerSlot::Added(0))?;
    let panel = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let ink = out.text_metrics(&root)?.visible_bounds().unwrap();
    assert!((ink.left() + ink.width() / 2. - panel.left() - panel.width() / 4.).abs() < 2.);
    let pin = Placement::boxed(live.read_element(&root)?, panel)?
        .projection_from((&out, PanelPath::root()));
    assert_eq!(pin.external_projection_transform_ids()?, [selected]);
    Ok(())
}

#[test]
fn panel_note_style_slots_ignore_unrelated_layers_and_keep_legacy_positions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("notes.toml");
    std::fs::write(dir.path().join("points.csv"), "x,y\n1,2\n2,1\n")?;
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.points]
path="points.csv"
[plot]
kind="scatter"
binding="points"
input.xy={x="x", y="y"}
panel_text_annotations=[{position="bottom_right", text="receiver"}]
"#,
    )?;
    let RecipeFigure::Scatter(target) = lichtung_plot::recipe::Recipe::read(&path)?.build()? else {
        unreachable!()
    };
    let theme = lichtung_plot::Theme::publication();
    let title = theme.typography().get_root().get_title();
    let text = Text::new("donor").style(title.clone().font_size(28.)?);
    let donor = chart()
        .add(Element::line_xy([1., 2.], [2., 1.])?)?
        .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, text)?);
    let styled = target.apply_style(&super::annotation_style(&donor)?)?;
    let layer = styled.element_ref(LayerSlot::Added(0))?;
    let leaf = styled.element_ref(ElementQuery::children(&layer))?;
    let note = styled.read_element(&leaf)?;
    assert_eq!(
        note.get_element().unwrap().get_at().unwrap().as_corner(),
        Some(DataAreaCorner::BottomRight)
    );
    let out = styled.render()?;
    assert!((out.text_metrics(&leaf)?.font_size() - 28.).abs() < 1e-6);
    let svg = out.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("receiver") && !text.contains("donor"));
    Ok(())
}

#[test]
fn panel_note_has_one_owner_across_linked_marginal_regions() -> Result<()> {
    let plot = Plot::marginal(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 4., 3., 1.]),
    )
    .size(720, 600)
    .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "note")?);
    let frame = plot.render_for_picking()?;
    let mut notes = frame
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Text);
    let note = notes.next().unwrap();
    assert!(notes.next().is_none());
    let root = plot.element_ref(LayerSlot::Added(0))?;
    assert_eq!(
        note.ink_bounds(),
        frame.output().text_metrics(&root)?.visible_bounds()
    );
    Ok(())
}

#[test]
fn panel_note_hidden_slot_does_not_collide_or_renumber_the_next_note() -> Result<()> {
    let note = PlotTextAnnotation::new(DataAreaCorner::TopLeft, "i")?;
    let plot = chart().text_annotation(note.clone()).text_annotation(note);
    let error = plot.render().unwrap_err().to_string();
    assert!(error.contains("panel annotations overlap"), "{error}");
    let first = plot.element_ref(LayerSlot::Added(0))?;
    let second = plot.element_ref(LayerSlot::Added(1))?;
    let separated = plot.clone().edit_elements(
        [second.clone()],
        [ElementEdit::placement_offset((11., 13.))?],
    )?;
    let visible = separated.render()?;
    let a = visible.text_metrics(&first)?.visible_bounds().unwrap();
    let b = visible.text_metrics(&second)?.visible_bounds().unwrap();
    assert!((b.left() - a.left() - 11.).abs() < 0.002);
    assert!((b.top() - a.top() - 13.).abs() < 0.002);
    let hidden = plot.edit_elements([first], [ElementEdit::visible(false)])?;
    let moved = hidden.move_elements([second.clone()], LayerOrder::before(LayerSlot::Primary))?;
    let frame = moved.render_for_picking()?;
    let first_ink = &frame.elements()[0];
    assert_eq!(first_ink.role(), ElementRole::Text);
    let child = moved.element_ref(ElementQuery::children(&second))?;
    assert_eq!(first_ink.reference(), Some(&child));
    let out = frame.output();
    assert!(out
        .text_metrics(TextTarget::panel_annotation(0))?
        .is_hidden());
    assert_eq!(
        out.text_metrics(&second)?,
        out.text_metrics(TextTarget::panel_annotation(1))?
    );
    Ok(())
}

#[test]
fn panel_note_direction_uses_the_suppliers_axes_even_at_a_corner() -> Result<()> {
    use lichtung_plot::{
        coordinates::IntoDataPosition,
        text::{TextAnchor, TextLayout, TextOrientation},
    };
    let from = (1., 1.).into_data_position()?;
    let to = (1., 2.).into_data_position()?;
    let layout = TextLayout::default()
        .anchor(TextAnchor::top_left())
        .orientation(TextOrientation::data_direction(from, to));
    let donor = chart().text_annotation(PlotTextAnnotation::new(
        DataAreaCorner::BottomLeft,
        Text::new("vertical").layout(layout),
    )?);
    let layer = donor.element_ref(LayerSlot::Added(0))?;
    let snapshot = donor.read_element(&layer)?;
    let base = chart().render()?;
    let frame =
        CompositionPlan::new(&base, [Placement::at(snapshot, (0., 0.))?])?.render_for_picking()?;
    let placed = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::Text)
        .unwrap()
        .visible_bounds()
        .unwrap();
    assert!(placed.height() > placed.width());
    Ok(())
}

#[test]
fn disjoint_notes_keep_their_declaration_indices_and_targets_on_reuse() -> Result<()> {
    use lichtung_plot::{elements::ViewTarget, layout::FacetSpec, CategoryValues};
    let all = PanelPath::root().facet("all");
    let b = PanelPath::root().facet("B");
    let host = chart()
        .facet(FacetSpec::column(CategoryValues::new(
            "site",
            ["B", "all"],
        )?))
        .size(940, 420);
    let at = TextPosition::new(
        TextCoordinate::data(DataCoordinate::numeric(1.5)?),
        TextCoordinate::data_area_fraction(0.75)?,
    );
    let note = |s| PlotTextAnnotation::at(at.clone(), s);
    let plot = host
        .clone()
        .text_annotation(note("first")?.facet("all"))
        .text_annotation(note("second")?.target(ViewTarget::panel(b.clone())));
    let out = plot.render()?;
    assert!(out
        .text_metrics_in(&b, TextTarget::panel_annotation(0))
        .is_err());
    out.text_metrics_in(&b, TextTarget::panel_annotation(1))?;
    let root = plot.element_ref(
        ElementQuery::root()
            .slot(LayerSlot::Added(0))
            .panel(all.clone()),
    )?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    assert_eq!(
        out.text_metrics(&leaf)?,
        out.text_metrics_in(&all, TextTarget::panel_annotation(0))?
    );
    let snapshot = plot.read_element(&leaf)?;
    assert!(chart().add(snapshot.clone()).is_err());
    let rect = out
        .layout_report()?
        .rect(&RectRef::plot_area(all.clone()))?;
    let pin = Placement::boxed(snapshot.clone(), rect)?.projection_from((&out, b));
    assert!(pin.external_projection_transform_ids().is_err());
    let rebound = host.add(snapshot)?.render_for_picking()?;
    let owners = rebound
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Text)
        .map(lichtung_plot::elements::PickedElement::panel)
        .collect::<Vec<_>>();
    assert_eq!(owners, [&all]);
    Ok(())
}

#[test]
fn explicit_identifier_keeps_its_role_and_corner_after_edit_and_reuse() -> Result<()> {
    use lichtung_plot::elements::PanelTagOptions;
    let plot = chart()
        .text_annotation(PlotTextAnnotation::new(DataAreaCorner::TopLeft, "note")?)
        .panel_tag_with(
            "original",
            PanelTagOptions::default().corner(DataAreaCorner::BottomRight),
        )?;
    let root = plot.element_ref(LayerSlot::Added(1))?;
    let tag = plot.element_ref(ElementQuery::children(&root).role(ElementRole::PanelTag))?;
    let edited = plot.edit_elements([tag.clone()], [ElementEdit::text("B")])?;
    let snapshot = edited.read_element(&tag)?;
    let donor = snapshot.get_element().unwrap();
    assert_eq!(donor.role(), ElementRole::PanelTag);
    assert_eq!(
        donor.get_at().and_then(TextPosition::as_corner),
        Some(DataAreaCorner::BottomRight)
    );
    let before = edited.render()?;
    let note = before
        .text_metrics(TextTarget::panel_annotation(0))?
        .visible_bounds()
        .unwrap();
    let ink = before.text_metrics(&tag)?.visible_bounds().unwrap();
    assert!(ink.left() > note.left() + note.width() && ink.top() > note.top() + note.height());
    let frame = chart().add(donor.clone())?.render_for_picking()?;
    let item = frame
        .elements()
        .iter()
        .find(|el| el.role() == ElementRole::PanelTag)
        .unwrap();
    assert_eq!(item.ink_bounds(), Some(ink));
    Ok(())
}
