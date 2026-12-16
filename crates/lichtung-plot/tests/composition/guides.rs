#[test]
fn direct_guides_preserve_native_geometry_text_and_fit() -> lichtung_plot::Result<()> {
    use lichtung_plot::composition::{compose, ObjectFit, Placement};
    use lichtung_plot::guides::{LegendEntry, LegendGroup, LegendSymbol};
    use lichtung_plot::layout::{LayoutRole, PanelPath};
    use lichtung_plot::output::Format;
    use lichtung_plot::text::TextTarget;
    use lichtung_plot::Color;

    let group = LegendGroup::entries([
        LegendEntry::new("alpha", LegendSymbol::fill(Color::rgb(10, 20, 30))),
        LegendEntry::new("beta", LegendSymbol::line(Color::rgb(40, 50, 60))),
    ])?
    .title("Keys");
    let composite = compose(&group, [])?;
    let out = composite.output();
    let report = out.layout_report()?;
    let guide = &report.nodes()[0].children()[0];
    assert_eq!(guide.role(), LayoutRole::Legend);
    assert_eq!(guide.owner(), &PanelPath::root());
    assert_eq!(
        (guide.allocated().left(), guide.allocated().top()),
        (0., 0.)
    );
    assert!(out
        .text_metrics(TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .is_some());

    let tiny = (0., 0., 5., 5.);
    let miss = compose(out, [Placement::boxed(&group, tiny)?]).unwrap_err();
    let diagnostic = miss.diagnostic().expect("guide fit conflict");
    assert!(matches!(
        diagnostic.kind(),
        lichtung_plot::errors::DiagnosticKind::LayoutConflict { reason }
            if reason.kind == lichtung_plot::errors::FitKind::LegendOrGuide
    ));
    let fitted = compose(
        out,
        [Placement::boxed(&group, tiny)?.fit(ObjectFit::Contain)],
    )?;
    let encoded = fitted.encode(Format::svg().preserve_text(true))?;
    let svg = String::from_utf8_lossy(&encoded);
    assert!(
        svg.contains(">Keys</text>") && svg.contains(">alpha</text>") && svg.contains("#0A141E")
    );
    Ok(())
}
