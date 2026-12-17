//! Panel notes have a declaration, but no observation or synthetic row.
use lichtung_plot::{
    composition::{CompositionPlan, Placement},
    coordinates::{DataAreaCorner, DataCoordinate},
    elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot, PlotTextAnnotation},
    output::Format,
    recipe::{Bindings, RecipeFigure},
    text::{TextCoordinate, TextPosition},
    Canvas, Element, NumericValues, Plot, Result, Text, TextRun, TextTarget,
};

fn chart() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .size(480, 320)
}

#[test]
fn panel_note_owns_the_selected_text_and_retires_on_replacement() -> Result<()> {
    let plot = chart().text_annotation(PlotTextAnnotation::new(
        DataAreaCorner::TopLeft,
        "source Ω",
    )?);
    let layer = plot.element_ref(LayerSlot::Added(0))?;
    let note = plot.element_ref(ElementQuery::children(&layer).role(ElementRole::Text))?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(TextTarget::panel_annotation(0))?;
    assert_eq!(metrics, out.text_metrics(&note)?);
    assert_eq!(metrics, out.text_metrics(&layer)?);
    let piece = out.drawn_element(&note)?;
    assert_eq!(piece.ink_bounds(), metrics.visible_bounds());
    let picked = frame
        .elements()
        .iter()
        .find(|e| e.reference() == Some(&note))
        .unwrap();
    assert_eq!(picked.declaration(), Some(&note));
    assert_eq!(picked.layer_slot(), Some(LayerSlot::Added(0)));
    assert!(picked.source_rows().is_none() && picked.member_key().is_none());
    let b = metrics.visible_bounds().unwrap();
    let mut hit = false;
    for x in 0..32 {
        let point = (b.left() + f64::from(x) + 0.5, b.top() + b.height() / 2.);
        if frame.hit_test(point)?.iter().any(|h| {
            h.element().and_then(|e| e.reference()) == Some(&note) && h.source_rows().is_none()
        }) {
            hit = true;
            break;
        }
    }
    assert!(hit);
    let edited = plot.edit_elements([note.clone()], [ElementEdit::text("new")])?;
    let changed = edited.render()?;
    assert!(
        changed
            .text_metrics(&note)?
            .visible_bounds()
            .unwrap()
            .width()
            < b.width()
    );
    let hidden = edited
        .clone()
        .edit_elements([note.clone()], [ElementEdit::visible(false)])?
        .render_for_picking()?;
    assert!(hidden.output().text_metrics(&note)?.is_hidden());
    assert!(hidden
        .output()
        .text_metrics(TextTarget::panel_annotation(0))?
        .is_hidden());
    assert!(!hidden
        .elements()
        .iter()
        .any(|e| e.reference() == Some(&note)));
    let other = edited.replace_element(&note, Element::text("other"))?;
    assert!(other.read_element(&note).is_err());
    assert_eq!(out.text_metrics(&note)?, metrics);
    let replay = Plot::drawing().size(480, 320).add(piece)?.render()?;
    assert!(
        String::from_utf8_lossy(&replay.encode(Format::svg().preserve_text(true))?)
            .contains("source Ω")
    );
    Ok(())
}

#[test]
fn panel_note_reuses_the_corner_in_its_assigned_box_and_recipe() -> Result<()> {
    let content =
        Text::runs(vec!["Label ".into(), TextRun::Math(r"\frac{1}{2}".into())]).alt_text("ratio");
    let position = TextPosition::corner(DataAreaCorner::BottomRight);
    let donor = chart().text_annotation(PlotTextAnnotation::at(position.clone(), content.clone())?);
    let root = donor.element_ref(LayerSlot::Added(0))?;
    let snapshot = donor.read_element(&donor.element_ref(ElementQuery::children(&root))?)?;
    assert_eq!(snapshot.get_element().unwrap().get_at(), Some(&position));
    let target = chart().size(720, 420).add(snapshot.clone())?;
    let expected = chart()
        .size(720, 420)
        .text_annotation(PlotTextAnnotation::at(position, content)?);
    let slot = || TextTarget::panel_annotation(0);
    let expected = expected.render()?.text_metrics(slot())?;
    assert_eq!(target.render()?.text_metrics(slot())?, expected);
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [2., 1.]))?;
    let RecipeFigure::Scatter(reloaded) = target.get_recipe()?.build_with(&bindings)? else {
        unreachable!()
    };
    assert_eq!(reloaded.render()?.text_metrics(slot())?, expected);
    let page = Canvas::grid(1, 1)?
        .size(360, 240)
        .panel(0, 0, snapshot.clone())?
        .render_for_picking()?;
    let note = page
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::Text)
        .unwrap();
    let bounds = note.visible_bounds().unwrap();
    assert!(bounds.left() > 180. && bounds.top() > 120.);
    let base = Canvas::grid(1, 2)?
        .size(720, 320)
        .panel(0, 0, chart())?
        .panel(0, 1, chart())?
        .render()?;
    let plan = CompositionPlan::new(&base, [Placement::boxed(snapshot, (10., 10., 200., 150.))?])?;
    let frame = plan.render_for_picking()?;
    let note = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::Text && e.placement_index() == Some(0))
        .unwrap();
    let bounds = note.visible_bounds().unwrap();
    assert!(
        bounds.left() > 100. && bounds.left() < 210. && bounds.top() > 80. && bounds.top() < 160.,
        "{bounds:?}"
    );
    Ok(())
}

#[test]
fn panel_note_mixed_reference_borrows_only_real_axes() -> Result<()> {
    let position = TextPosition::new(
        TextCoordinate::data(DataCoordinate::numeric(1.5)?),
        TextCoordinate::data_area_fraction(0.75)?,
    );
    let donor = chart().text_annotation(PlotTextAnnotation::at(position, "mixed")?);
    let layer = donor.element_ref(LayerSlot::Added(0))?;
    let snapshot = donor.read_element(&donor.element_ref(ElementQuery::children(&layer))?)?;
    assert!(Plot::drawing().add(snapshot.clone())?.render().is_err());
    Plot::drawing()
        .size(480, 320)
        .x_limits(0., 2.)
        .add(snapshot.clone())?
        .render()?;
    let host = chart().x_limits(0., 2.);
    let live = host.clone().add(snapshot.clone())?.render_for_picking()?;
    let point = live.project((1.5, 1.5))?.unwrap();
    let ink = live
        .output()
        .text_metrics(TextTarget::panel_annotation(0))?
        .visible_bounds()
        .unwrap();
    assert!((ink.left() + ink.width() / 2. - point.0).abs() < 3.);
    let base = host.render()?;
    let area = base
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(
            lichtung_plot::layout::PanelPath::root(),
        ))?;
    let pin = Placement::at(snapshot, (area.left(), area.top()))?;
    assert!(Plot::drawing()
        .size(480, 320)
        .render()?
        .compose([pin.clone()])
        .is_err());
    let frame = CompositionPlan::new(&base, [pin])?.render_for_picking()?;
    let note = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::Text)
        .unwrap();
    assert_eq!(note.placement_index(), Some(0));
    let placed = note.visible_bounds().unwrap();
    assert!(
        (placed.left() - ink.left()).abs() < 1. && (placed.top() - ink.top()).abs() < 1.,
        "{placed:?} {ink:?}"
    );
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
recipe_version="0.5.0"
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
    let donor = chart()
        .add(Element::line_xy([1., 2.], [2., 1.])?)?
        .text_annotation(PlotTextAnnotation::new(
            DataAreaCorner::TopLeft,
            Text::new("donor").style(
                lichtung_plot::Theme::publication()
                    .typography()
                    .get_root()
                    .get_title()
                    .clone()
                    .font_size(28.)?,
            ),
        )?);
    let styled = target.apply_style(&super::annotation_style(&donor)?)?;
    let layer = styled.element_ref(LayerSlot::Added(0))?;
    let leaf = styled.element_ref(ElementQuery::children(&layer))?;
    let note = styled.read_element(&leaf)?;
    assert_eq!(
        note.get_element().unwrap().get_at().unwrap().as_corner(),
        Some(DataAreaCorner::BottomRight)
    );
    let out = styled.render()?;
    let svg = out.encode(Format::svg().preserve_text(true))?;
    assert!(String::from_utf8_lossy(&svg).contains("receiver"));
    assert!(out.text_metrics(&leaf)?.visible_bounds().unwrap().height() > 15.);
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
    let layer = plot.element_ref(LayerSlot::Added(0))?;
    let note = plot.element_ref(ElementQuery::children(&layer))?;
    let frame = plot.render_for_picking()?;
    assert_eq!(
        frame
            .elements()
            .iter()
            .filter(|e| e.role() == ElementRole::Text)
            .count(),
        1
    );
    assert_eq!(
        frame.output().text_metrics(&note)?,
        frame
            .output()
            .text_metrics(TextTarget::panel_annotation(0))?
    );
    Ok(())
}

#[test]
fn panel_note_hidden_slot_does_not_collide_or_renumber_the_next_note() -> Result<()> {
    let note = PlotTextAnnotation::new(DataAreaCorner::TopLeft, "same corner")?;
    let plot = chart().text_annotation(note.clone()).text_annotation(note);
    assert!(plot.render().is_err());
    let first = plot.element_ref(LayerSlot::Added(0))?;
    let second = plot.element_ref(LayerSlot::Added(1))?;
    let hidden = plot.edit_elements([first], [ElementEdit::visible(false)])?;
    let moved = hidden.move_elements(
        [second.clone()],
        lichtung_plot::elements::LayerOrder::before(LayerSlot::Primary),
    )?;
    let frame = moved.render_for_picking()?;
    assert_eq!(frame.elements()[0].role(), ElementRole::Text);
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
        coordinates::DataPosition,
        text::{TextAnchor, TextLayout, TextOrientation},
    };
    let point = |y| -> Result<_> {
        Ok(DataPosition::new(
            DataCoordinate::numeric(1.)?,
            DataCoordinate::numeric(y)?,
        ))
    };
    let layout = TextLayout::default()
        .anchor(TextAnchor::top_left())
        .orientation(TextOrientation::data_direction(point(1.)?, point(2.)?));
    let donor = chart().text_annotation(PlotTextAnnotation::new(
        DataAreaCorner::BottomLeft,
        Text::new("vertical").layout(layout),
    )?);
    let layer = donor.element_ref(LayerSlot::Added(0))?;
    let snapshot = donor.read_element(&layer)?;
    assert!(Plot::drawing()
        .x_limits(0., 2.)
        .add(snapshot.clone())?
        .render()
        .is_err());
    let original = donor
        .render()?
        .text_metrics(&layer)?
        .visible_bounds()
        .unwrap();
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
    assert!((placed.height() - original.height()).abs() < 1.);
    Ok(())
}
