use lichtung_plot::{
    elements::{ElementQuery, LayerSlot, Path2D},
    layout::PanelPath,
    recipe::{Recipe, RecipeFigure},
    scales::{ScaleChannel, ScaleRef, SizeScale},
    Canvas, NumericValues, Output, Plot, Result, TextTarget,
};

fn selected(page: &Output, selection: &str) -> Result<Path2D> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("ink.toml");
    let recipe = r#"recipe_version="0.7.0"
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
fn element_selector_keeps_hidden_installations_in_the_address_space() -> Result<()> {
    use lichtung_plot::{coordinates::Transform2D, elements::ElementEdit, Element};

    let label = Element::text("A").at((60., 40.), Transform2D::panel_px())?;
    let plot = Plot::drawing().add_named(Element::group([label]), "notes")?;
    let layer = plot.element_ref("notes")?;
    let hidden = plot
        .clone()
        .edit_elements([layer], [ElementEdit::visible(false)])?;
    let page = Canvas::grid(1, 2)?
        .panel(0, 0, plot)?
        .name_panel(0, 0, "shown")?
        .panel(0, 1, hidden)?
        .name_panel(0, 1, "other")?
        .render()?;
    let target =
        r#"target={kind="element",selector={name="notes",role="text",element_path=[0,0]}}"#;
    let error = selected(&page, target).unwrap_err().to_string();
    assert!(
        error.contains("ambiguous") && error.contains("notes"),
        "{error}"
    );
    assert!(!selected(&page, &format!(r#"panel="shown",{target}"#))?.is_empty());
    assert!(selected(&page, &format!(r#"panel="other",{target}"#))?.is_empty());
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
    assert_eq!(selected(&page, &format!("panel=[0,1],{address}"))?, actual);
    let err = selected(&page, &format!("panel=[0,0],{address}"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("does not belong"), "{err}");
    Ok(())
}
