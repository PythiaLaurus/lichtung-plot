use lichtung_plot::{
    composition::{CompositionPlan, Placement},
    coordinates::Transform2D,
    elements::{
        CustomElementCallback, CustomElementScope, Element, ElementEdit, ElementQuery, ElementRole,
        Layer,
    },
    output::Format,
    scales::ColorChannel,
    text::{FontFamily, FontStack, TextLayout, TextVisibility},
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle,
};

fn ratio(alt: &str) -> Text {
    Text::runs(vec![
        "Ratio ".into(),
        TextRun::Math(r"\frac{11}{23}".into())
            .style(TextRunStyle::default().color(Color::rgb(17, 51, 85))),
    ])
    .alt_text(alt)
}

fn label(text: Text) -> Result<Element> {
    Element::text(text)
        .transform(Transform2D::figure_px())
        .offset(150., 90.)
}

fn svg(out: &Output) -> Result<String> {
    Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn assert_ratio(out: &Output, alt: &str) -> Result<()> {
    let display = svg(out)?;
    assert!(!display.contains(r"\frac"));
    let doc = roxmltree::Document::parse(&display).unwrap();
    let mut groups = doc
        .descendants()
        .filter(|n| n.attribute("aria-label") == Some(alt));
    let group = groups.next().expect(alt);
    assert!(groups.next().is_none());
    let visible: String = group
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(visible, "Ratio 1123");
    assert!(group
        .descendants()
        .any(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("#113355")));
    Ok(())
}

#[test]
fn native_rich_element_survives_edit_placement_and_reextraction() -> Result<()> {
    let fresh = label(ratio("original"))?;
    let drawing = Plot::drawing().size(320, 180).add(fresh.clone())?;
    let owner = drawing.element_ref(ElementQuery::root())?;
    let reference = drawing.element_ref(ElementQuery::children(&owner).role(ElementRole::Text))?;
    let original = drawing.render()?;
    assert_ratio(&original, "original")?;
    assert!(drawing.get_recipe().is_err());
    let panel = Canvas::grid(1, 1)?
        .size(320, 180)
        .panel(0, 0, fresh.clone())?;
    assert_ratio(&panel.render()?, "original")?;
    let base = Plot::drawing().size(320, 180).render()?;
    assert_ratio(
        base.compose([Placement::at(fresh, (0., 0.))?])?.output(),
        "original",
    )?;
    let plan = CompositionPlan::new(
        &base,
        [Placement::at(
            Element::group([label(ratio("nested"))?]),
            (0., 0.),
        )?],
    )?;
    assert!(plan.get_recipe().is_err());
    assert_ratio(plan.compose()?.output(), "nested")?;
    let mut piece = original.drawn_element(&reference)?;
    for _ in 0..2 {
        let replay = Plot::drawing().size(320, 180).add(Element::frozen(piece))?;
        let out = replay.render()?;
        assert_ratio(&out, "original")?;
        assert_eq!(
            original.encode(Format::png())?.as_ref(),
            out.encode(Format::png())?.as_ref()
        );
        piece = out.drawn_element(&replay.element_ref(ElementQuery::root())?)?;
    }
    assert!(drawing
        .clone()
        .edit_elements(
            [reference.clone()],
            [ElementEdit::text(Text::math(r"\unknown"))]
        )
        .is_err());
    let edited = drawing.edit_elements(
        [reference.clone()],
        [
            ElementEdit::text(ratio("replacement")),
            ElementEdit::text_color(Some(ColorChannel::fixed(Color::rgb(1, 2, 3)))),
        ],
    )?;
    let out = edited.render()?;
    assert_ratio(&out, "replacement")?;
    assert!(svg(&out)?.contains("#010203"));
    assert!(!svg(&out)?.contains("original"));
    let snapshot = edited.read_element(&reference)?;
    assert_ratio(
        base.compose([Placement::at(snapshot, (0., 0.))?])?.output(),
        "replacement",
    )?;
    assert_ratio(&original, "original")?;
    Ok(())
}

#[test]
fn callback_trees_are_validated_then_prepared_once_per_operation() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let layer = Layer::new([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |_| {
            let text = match counter.fetch_add(1, Ordering::Relaxed) {
                0 => Text::math(r"\bad")
                    .layout(TextLayout::default().visibility(TextVisibility::hidden())),
                1 => Text::runs(vec![TextRun::from("unavailable").style(
                    TextRunStyle::default().family(FontStack::new([FontFamily::named(
                        "Missing callback family",
                    )?])?),
                )]),
                _ => ratio("retry"),
            };
            Ok(vec![Element::group([label(text)?])])
        }),
    )])
    .x(NumericValues::new("x", [1.]))?
    .y(NumericValues::new("y", [1.]))?;
    let drawing = Plot::drawing().size(320, 180).add(layer)?;
    let err = drawing.render().unwrap_err().to_string();
    assert!(err.contains("text run [0]"), "{err}");
    assert!(drawing.render().is_err());
    let out = drawing.render()?;
    assert_ratio(&out, "retry")?;
    out.encode(Format::png())?;
    let frozen = out.drawn_element(&drawing.element_ref(ElementQuery::root())?)?;
    assert_ratio(
        &Plot::drawing().size(320, 180).add(frozen)?.render()?,
        "retry",
    )?;
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    Ok(())
}

#[test]
fn empty_projection_is_not_a_column_template() -> Result<()> {
    let layer = Layer::new([label(Text::runs(vec![]).alt_text("empty"))?])
        .x(NumericValues::new("x", [1.]))?
        .y(NumericValues::new("y", [1.]))?
        .text(CategoryValues::new("label", [r"\frac{1}{2}"])?)?;
    let display = svg(&Plot::drawing().size(320, 180).add(layer)?.render()?)?;
    assert!(display.contains("aria-label=\"empty\""));
    assert_eq!(display.matches(r"\frac{1}{2}").count(), 1);
    Ok(())
}

#[test]
fn template_row_edits_use_the_same_source_row_for_preparation_and_capture() -> Result<()> {
    use lichtung_plot::data::SourceRows;
    let layer = Layer::new([Element::text("")])
        .transform(Transform2D::figure_px())?
        .x(NumericValues::new("x", [90., 230.]))?
        .y(NumericValues::new("y", [60., 110.]))?
        .source_rows(SourceRows::new([23, 11])?)?
        .text(CategoryValues::new("label", ["old", "$x_2$"])?)?;
    let drawing = Plot::drawing().size(320, 180).add(layer)?;
    let root = drawing.element_ref(ElementQuery::root())?;
    let reference = drawing.element_ref(ElementQuery::children(&root).role(ElementRole::Text))?;
    let first = reference.row_id(23);
    let drawing = drawing.edit_elements([first.clone()], [ElementEdit::text(ratio("row"))])?;
    let frame = drawing.render_for_picking()?;
    let display = svg(frame.output())?;
    assert_ratio(frame.output(), "row")?;
    assert!(display.contains("$x_2$") && !display.contains("old"));
    let piece = frame.output().drawn_element(&first)?;
    let out = Plot::drawing().size(320, 180).add(piece)?.render()?;
    assert_ratio(&out, "row")?;
    assert!(!svg(&out)?.contains("$x_2$"));
    assert!(frame
        .elements()
        .iter()
        .any(|el| el.reference() == Some(&first)));
    Ok(())
}
