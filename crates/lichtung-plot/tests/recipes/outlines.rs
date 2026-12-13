use lichtung_plot::{
    coordinates::AxisRef,
    elements::{ElementQuery, LayerSlot, Path2D},
    layout::PanelPath,
    recipe::{Recipe, RecipeFigure},
    scales::{ScaleChannel, ScaleRef, SizeScale},
    Canvas, NumericValues, Output, Plot, Result, Text, TextTarget,
};

fn selected(page: &Output, selection: &str) -> Result<Path2D> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("ink.toml");
    let recipe = r#"recipe_version="0.5.0"
bindings.page={}
sources.sheet.frozen={binding="page"}
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
name="ink"
elements=[{kind="path",path={text_outline={source="sheet",SELECTION}}}]
"#;
    std::fs::write(&file, recipe.replace("SELECTION", selection))?;
    let recipe = Recipe::read(&file)?;
    let RecipeFigure::Drawing(plot) = recipe.build_with([("page", page)])? else {
        panic!("expected drawing")
    };
    let leaf = plot.element_ref(ElementQuery::children(&plot.element_ref("ink")?))?;
    let read = plot.read_element(&leaf)?;
    Ok(read.get_element().unwrap().get_path().unwrap().clone())
}

#[test]
fn canvas_text_uses_track_anchors_and_exact_panel_owners() -> Result<()> {
    let child = Plot::drawing().title("Same");
    let page = Canvas::grid(1, 3)?
        .size(1200, 400)
        .column_header(2, 1, "Same")?
        .column_header(0, 2, "Same")?
        .panel(0, 0, &child)?
        .panel(0, 2, &child)?
        .name_panel(0, 2, "right")?
        .render()?;
    let header = selected(&page, r#"target={kind="column_header",column=2}"#)?;
    assert_eq!(header, page.text_outline(TextTarget::column_header(2))?);
    assert_ne!(header, page.text_outline(TextTarget::column_header(0))?);
    let right = selected(&page, r#"panel="right",target="title""#)?;
    assert_eq!(
        right,
        page.text_outline_in(&PanelPath::root().panel(0, 2), TextTarget::title())?
    );
    assert_ne!(right, selected(&page, r#"panel=[0,0],target="title""#)?);
    for absent in [
        r#"target="title""#,
        r#"target={kind="column_header",column=1}"#,
    ] {
        let error = selected(&page, absent).unwrap_err().to_string();
        assert!(
            error.contains("sheet") && error.contains("not found"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn reversed_ticks_keep_the_original_slot_on_the_requested_axis() -> Result<()> {
    let page = Plot::scatter(
        NumericValues::new("x", [0., 3.]),
        NumericValues::new("y", [0., 3.]),
    )
    .x_reversed(true)
    .x_ticks(vec![
        (0., Text::new("")),
        (1., Text::new("A")),
        (2., Text::new("A")),
    ])
    .y_ticks(vec![(0., Text::new("B")), (1., Text::new("A"))])
    .render()?;
    let ink = selected(&page, r#"target={kind="tick_label",axis="x",index=1}"#)?;
    assert_eq!(
        ink,
        page.text_outline(TextTarget::tick_label(AxisRef::X, 1))?
    );
    assert_ne!(
        ink,
        page.text_outline(TextTarget::tick_label(AxisRef::Y, 1))?
    );
    let other = page.text_outline(TextTarget::tick_label(AxisRef::X, 2))?;
    assert!(ink.bounds().unwrap().0 > other.bounds().unwrap().0);
    assert!(selected(&page, r#"target={kind="tick_label",axis="x",index=0}"#).is_err());
    Ok(())
}

#[test]
fn scale_owner_and_explicit_panel_must_resolve_to_the_same_cell() -> Result<()> {
    let points = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 1., 3.]),
    )
    .point_size(
        NumericValues::new("area", [1., 4., 9.]),
        SizeScale::area(2., 5.)?,
    );
    let page = Canvas::grid(1, 2)?
        .size(1300, 550)
        .panel(0, 0, &points)?
        .panel(0, 1, &points)?
        .name_panel(0, 1, "points")?
        .render()?;
    let address =
        r#"target={kind="scale",scale={panel="points",channel="point_size"},role="title",index=0}"#;
    let scale = ScaleRef::at(
        PanelPath::root().panel(0, 1),
        LayerSlot::Primary,
        ScaleChannel::PointSize,
    );
    let actual = page.text_outline(TextTarget::scale_title(scale))?;
    assert!(!actual.is_empty());
    assert_eq!(selected(&page, address)?, actual);
    assert_eq!(selected(&page, &format!("panel=[0,1],{address}"))?, actual);
    let err = selected(&page, &format!("panel=[0,0],{address}"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("does not belong"), "{err}");
    Ok(())
}
