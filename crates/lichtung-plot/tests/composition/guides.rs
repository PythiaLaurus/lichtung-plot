#[test]
fn direct_guides_preserve_native_geometry_text_and_theme() -> lichtung_plot::Result<()> {
    use lichtung_plot::composition::{compose, Placement};
    use lichtung_plot::guides::{Legend, LegendEntry, LegendGroup, LegendSymbol};
    use lichtung_plot::layout::{LayoutRole, PanelPath};
    use lichtung_plot::output::Format;
    use lichtung_plot::text::TextTarget;
    use lichtung_plot::{Color, Error};
    let group = LegendGroup::entries([
        LegendEntry::new("alpha", LegendSymbol::fill(Color::rgb(10, 20, 30))),
        LegendEntry::new("beta", LegendSymbol::line(Color::rgb(40, 50, 60))),
    ])?
    .title("Keys");
    let composite = compose(&group, [])?;
    let out = composite.output();
    let report = out.layout_report()?;
    let root = &report.nodes()[0];
    assert_eq!(root.role(), LayoutRole::Viewport);
    let guide = &root.children()[0];
    assert_eq!(guide.role(), LayoutRole::Legend);
    assert_eq!(guide.owner(), &PanelPath::root());
    let bounds = guide.allocated();
    assert_eq!((bounds.left(), bounds.top()), (0., 0.));
    assert!(bounds.width() <= out.width() && bounds.height() <= out.height());
    assert!(out
        .text_metrics(TextTarget::guide_title(0))?
        .visible_bounds()
        .is_some());
    assert!(out
        .text_metrics(TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .is_some());
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let svg = String::from_utf8_lossy(&svg);
    assert!(svg.contains(">Keys</text>") && svg.contains(">alpha</text>"));
    assert!(matches!(compose(Legend::shared(), []), Err(Error::Data(_))));
    assert!(matches!(
        compose(Legend::from_panel((0, 0)), []),
        Err(Error::Data(_))
    ));
    let projected = Placement::at(&group, (4., 4.))?.projection_from(PanelPath::root());
    let error = compose(out, [projected]).unwrap_err();
    assert!(matches!(error, Error::Data(_)) && error.to_string().contains("projection_from"));
    let frame = (0., 0., 80., 100.);
    let reflowed = compose(out, [Placement::boxed(&group, frame)?])?;
    let scaled = compose(
        out,
        [Placement::boxed(&group, frame)?.fit(lichtung_plot::composition::ObjectFit::Contain)],
    )?;
    assert_ne!(
        reflowed.encode(Format::svg().preserve_text(true))?,
        scaled.encode(Format::svg().preserve_text(true))?
    );
    let miss = compose(out, [Placement::boxed(&group, (0., 0., 5., 5.))?]).unwrap_err();
    let diagnostic = miss.diagnostic().expect("guide fit conflict");
    assert!(matches!(
        diagnostic.kind(),
        lichtung_plot::errors::DiagnosticKind::LayoutConflict { reason }
            if reason.kind == lichtung_plot::errors::FitKind::LegendOrGuide
    ));
    let bare = compose(LegendSymbol::fill(Color::rgb(1, 2, 3)), [])?;
    assert_eq!(
        bare.output().layout_report()?.nodes()[0].children()[0].role(),
        LayoutRole::Legend
    );
    Ok(())
}
