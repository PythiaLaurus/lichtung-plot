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
fn frozen_output_legend_copy_preserves_edits_without_callbacks() -> lichtung_plot::Result<()> {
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
        LegendEntry::new("Alpha", LegendSymbol::fill(Color::rgb(9, 8, 7))),
        LegendEntry::new("Beta", key),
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
        .size(1000, 480)
        .panel(0, 0, plot)?
        .name_panel(0, 0, "profile")?;
    let out = canvas.render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let svg = |out: &lichtung_plot::Output| -> lichtung_plot::Result<String> {
        Ok(
            String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec())
                .expect("UTF-8 SVG"),
        )
    };
    let original = svg(&out)?;
    assert!(original.contains(">Edited A</text>") && original.contains(">Beta</text>"));
    assert!(original.contains("#142850"));
    drop(canvas);
    assert!(
        weak.upgrade().is_none(),
        "frozen output retained the legend build callback"
    );
    let composite = out.compose([Placement::at(Legend::from_panel("profile"), (700., 60.))?])?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let copied = svg(composite.output())?;
    assert_eq!(copied.matches(">Edited A</text>").count(), 2);
    assert_eq!(svg(&out)?, original);
    Ok(())
}

#[test]
fn plot_floating_legend_uses_only_the_mounted_shared_route() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        guides::{CanvasLegendPolicy, Legend},
        output::Format,
        Canvas, CategoryValues, NumericValues, Plot,
    };
    let series = |label| -> lichtung_plot::Result<_> {
        Ok(Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [3., 4.]),
        )
        .hue(CategoryValues::new("group", [label, "B"])?))
    };
    let inner = series("Inner")?.component(Placement::at(Legend::shared(), (10., 10.))?)?;
    let local = Canvas::grid(1, 2)?.panel(0, 0, inner)?;
    let outer = Canvas::grid(1, 2)?
        .size(1600, 540)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, series("Outer")?)?;
    let missing = outer.clone().panel(0, 1, &local)?;
    assert!(missing
        .preflight()
        .err()
        .unwrap()
        .to_string()
        .contains("Legend::shared"));
    let shared = local.legend_policy(CanvasLegendPolicy::Shared);
    for mount in [shared.clone(), shared.panel(0, 1, Legend::shared())?] {
        let out = outer.clone().panel(0, 1, mount)?.render()?;
        let bytes = out.encode(Format::svg().preserve_text(true))?;
        let labels = String::from_utf8_lossy(&bytes);
        assert_eq!(labels.matches(">Inner</text>").count(), 2);
        assert_eq!(labels.matches(">Outer</text>").count(), 1);
    }
    Ok(())
}
