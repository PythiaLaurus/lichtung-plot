use super::assets::sample;
use lichtung_plot::{
    composition::{compose, Composite, ImageAsset, ObjectFit, Placement},
    errors::{DiagnosticKind, FitKind},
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
    let count = |c: &Composite| -> lichtung_plot::Result<_> {
        let bytes = c.encode(Format::svg().preserve_text(true))?;
        let svg = String::from_utf8_lossy(&bytes);
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let lines = doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .map(|n| n.text().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            lines.join(" ").split_whitespace().collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        Ok(lines.len())
    };
    let reflow = base.compose([Placement::boxed(&text, (10., 10., 120., 90.))?])?;
    let fit =
        base.compose([Placement::boxed(&text, (10., 10., 120., 90.))?.fit(ObjectFit::Contain)])?;
    assert!(count(&reflow)? > 1 && count(&fit)? == 1);
    let miss = base.compose([Placement::boxed(
        Text::new("unbreakable"),
        (10., 10., 30., 40.),
    )?]);
    let error = miss.unwrap_err();
    let diagnostic = error.diagnostic().expect("layout conflict");
    let DiagnosticKind::LayoutConflict { reason } = diagnostic.kind() else {
        panic!("expected layout conflict");
    };
    assert_eq!(reason.kind, FitKind::Text);
    Ok(())
}
