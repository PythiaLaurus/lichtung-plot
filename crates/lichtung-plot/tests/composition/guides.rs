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

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one semantic regression follows edited callback-backed copy, original preservation and box reflow together"
)]
fn frozen_output_legend_copy_preserves_edits_without_callbacks_and_reflows(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::composition::Placement;
    use lichtung_plot::guides::{
        Legend, LegendContent, LegendEdit, LegendEntry, LegendGroup, LegendGroupKind, LegendRef,
        LegendSymbol,
    };
    use lichtung_plot::output::Format;
    use lichtung_plot::style::Stroke;
    use lichtung_plot::{Canvas, CategoryValues, Color, Element, NumericValues, Plot};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let marker = Arc::new(());
    let weak = Arc::downgrade(&marker);
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let key = LegendSymbol::build(move || {
        std::hint::black_box(&marker);
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(Element::segment(0., 0., 8., 0.)?.stroke(Stroke::new(Color::rgb(20, 40, 80), 2.)?))
    });
    let group = LegendGroup::entries([
        LegendEntry::new(
            "A very long legend label alpha",
            LegendSymbol::fill(Color::rgb(9, 8, 7)),
        ),
        LegendEntry::new(
            "A very long legend label beta",
            LegendSymbol::line(Color::rgb(70, 60, 50)),
        ),
        LegendEntry::new("A very long legend label gamma", key),
    ])?;
    let reference = LegendRef::group(LegendGroupKind::Entries)
        .field("group")
        .entry("A");
    let content = LegendContent::extend_with_edits(
        [group],
        [],
        [LegendEdit::update(reference).label("Edited A")],
    )?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [0., 1., 0., 1.]),
    )
    .hue(CategoryValues::new("group", ["A", "A", "B", "B"])?)
    .legend_content(content);
    let canvas = Canvas::grid(1, 2)?
        .size(1200, 600)
        .panel(0, 0, plot)?
        .name_panel(0, 0, "profile")?;
    let out = canvas.render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let original = String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec())
        .expect("UTF-8 SVG");
    assert!(original.contains(">Edited A</text>"));
    drop(canvas);
    assert!(
        weak.upgrade().is_none(),
        "frozen output retained the legend build callback"
    );

    let composite = out.compose([Placement::at(Legend::from_panel("profile"), (900., 60.))?])?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec())
            .expect("UTF-8 SVG"),
        original
    );
    let copied = String::from_utf8(
        composite
            .output()
            .encode(Format::svg().preserve_text(true))?
            .to_vec(),
    )
    .expect("UTF-8 SVG");
    assert_eq!(copied.matches(">Edited A</text>").count(), 2);

    let miss = out
        .compose([Placement::boxed(
            Legend::from_panel("profile"),
            (580., 10., 5., 5.),
        )?])
        .unwrap_err();
    let diagnostic = miss.diagnostic().expect("guide fit conflict");
    assert!(matches!(
        diagnostic.kind(),
        lichtung_plot::errors::DiagnosticKind::LayoutConflict { reason }
            if reason.kind == lichtung_plot::errors::FitKind::LegendOrGuide
    ));
    let svg = |frame: (f64, f64, f64, f64)| -> lichtung_plot::Result<String> {
        let composite = out.compose([Placement::boxed(Legend::from_panel("profile"), frame)?])?;
        Ok(String::from_utf8(
            composite
                .output()
                .encode(Format::svg().preserve_text(true))?
                .to_vec(),
        )
        .expect("UTF-8 SVG"))
    };
    let label_positions = |svg: &str| -> Vec<(String, String)> {
        let document = roxmltree::Document::parse(svg).unwrap();
        document
            .descendants()
            .filter(|node| {
                node.has_tag_name("text")
                    && node
                        .text()
                        .is_some_and(|text| text.starts_with("A very long legend label"))
            })
            .map(|node| {
                (
                    node.attribute("x").unwrap_or_default().to_owned(),
                    node.attribute("y").unwrap_or_default().to_owned(),
                )
            })
            .collect()
    };
    let wide = svg((580., 10., 420., 500.))?;
    let narrow = svg((580., 10., 120., 540.))?;
    assert_eq!(wide.matches(">Edited A</text>").count(), 2);
    assert_eq!(narrow.matches(">Edited A</text>").count(), 2);
    assert_ne!(label_positions(&wide), label_positions(&narrow));
    Ok(())
}
