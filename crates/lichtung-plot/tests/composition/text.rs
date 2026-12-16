use super::assets::sample;
use lichtung_plot::{
    composition::{compose, Composite, ImageAsset, ObjectFit, Placement},
    layout::InkExtent,
    output::Format,
    text::TextTarget,
    Text,
};

#[test]
fn direct_text_keeps_prose_viewport_ink_and_constraints() -> lichtung_plot::Result<()> {
    let natural = compose(Text::new("alpha beta gamma"), [])?;
    let out = natural.output();
    let report = out.layout_report()?;
    let InkExtent::Bounds(ink) = report.nodes()[0].ink() else {
        panic!()
    };
    assert!(ink.width() < report.viewport().width());
    assert_eq!(sample(&out.pixels()?, 0., 0.), [0, 0, 0, 0]);
    assert!(out.text_metrics(TextTarget::text_panel_title()).is_err());
    let base = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="white"/></svg>"#)?;
    let text = Text::new("one two three");
    let count = |c: &Composite| {
        String::from_utf8_lossy(&c.encode(Format::svg().preserve_text(true)).unwrap())
            .matches("<text ")
            .count()
    };
    let reflow = base.compose([Placement::boxed(&text, (10., 10., 120., 90.))?])?;
    let fit =
        base.compose([Placement::boxed(&text, (10., 10., 40., 20.))?.fit(ObjectFit::Contain)])?;
    assert!(count(&reflow) > 1 && count(&fit) == 1);
    let miss = base.compose([Placement::boxed(
        Text::new("unbreakable"),
        (10., 10., 30., 40.),
    )?]);
    assert!(miss.unwrap_err().to_string().contains("hard unbroken text"));
    Ok(())
}
