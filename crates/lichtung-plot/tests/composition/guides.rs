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
    for token in [
        ">Keys</text>",
        ">alpha</text>",
        ">beta</text>",
        "#0A141E",
        "#28323C",
    ] {
        assert_eq!(svg.matches(token).count(), 2, "{token}");
    }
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
        Ok(Element::segment_xy(0., 0., 8., 0.)?.stroke(Stroke::new(Color::rgb(20, 40, 80), 2.)?))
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
        .name_panel(0, 0, "profile")?
        .panel_at(
            Legend::from_panel("profile"),
            lichtung_plot::layout::BoxTarget::try_from((510., 30., 180., 340.))?,
        )?;
    let out = canvas.render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let svg = |out: &lichtung_plot::Output| -> lichtung_plot::Result<String> {
        Ok(
            String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec())
                .expect("UTF-8 SVG"),
        )
    };
    let original = svg(&out)?;
    assert!(!original.contains(">A</text>"));
    drop(canvas);
    assert!(
        weak.upgrade().is_none(),
        "frozen output retained the legend build callback"
    );
    let composite = out.compose([Placement::at(Legend::from_panel("profile"), (700., 60.))?])?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let copied = svg(composite.output())?;
    for part in [">Edited A</text>", ">Beta</text>", "#142850", "#090807"] {
        assert_eq!(original.matches(part).count(), 1, "{part}");
        assert_eq!(copied.matches(part).count(), 2, "{part}");
    }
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
    let out = outer.clone().panel(0, 1, &shared)?.render()?;
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let labels = String::from_utf8_lossy(&bytes);
    assert_eq!(labels.matches(">Inner</text>").count(), 1);
    assert_eq!(labels.matches(">Outer</text>").count(), 1);
    let level = lichtung_plot::layout::PanelPath::from((0, 1));
    let entry = lichtung_plot::TextTarget::guide_entry(0, 0);
    assert_eq!(
        out.text_metrics_in(&level, entry.clone())?,
        out.text_metrics_in(&level.panel(0, 0), entry)?
    );
    let conflict = shared
        .panel(0, 1, Legend::shared())?
        .name_panel(0, 1, "another")?;
    let error = outer
        .panel(0, 1, conflict)?
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("placement 0") && error.contains("another"),
        "{error}"
    );
    Ok(())
}

fn key_pixel(pixels: &lichtung_plot::output::PixelBuffer, left: f64, right: f64) -> (f64, f64) {
    (0_u32..)
        .zip(pixels.as_bytes().chunks_exact(pixels.stride()))
        .find_map(|(y, row)| {
            (0_u32..).zip(row.chunks_exact(4)).find_map(|(x, pixel)| {
                let x = f64::from(x) + 0.5;
                (left <= x && x < right && pixel == [17, 158, 77, 255])
                    .then_some((x, f64::from(y) + 0.5))
            })
        })
        .expect("custom key rendered in assigned frame")
}

#[test]
fn shared_placement_keeps_native_hits_and_text_through_a_stretched_viewport(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        guides::{
            CanvasLegendPolicy, GuideHit, Legend, LegendContent, LegendEntry, LegendGroup,
            LegendSymbol,
        },
        layout::{PaintRole, PanelPath, RectRef},
        Canvas, Color, Element, TextTarget,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let key = LegendSymbol::build(move || {
        seen.fetch_add(1, Relaxed);
        Ok(Element::rect(0., 0., 12., 8.)?
            .fill_paint(Color::rgb(17, 158, 77))
            .no_stroke())
    })
    .key_size((24., 16.))?;
    let keys = LegendGroup::entries([LegendEntry::new("Control", key)])?;
    let child = Canvas::grid(1, 2)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .legend_content(LegendContent::replace([keys])?)
        .reserve(0, 0, (210., 100.))?
        .panel_placement((
            "key",
            Placement::in_slot(Legend::shared(), 0, 0)?.fit(ObjectFit::Fill),
        ))?;
    let bad = child
        .clone()
        .panel(0, 1, Legend::shared())?
        .name_panel(0, 1, "other")?;
    let error = bad.render().unwrap_err().to_string();
    assert!(error.contains("key") && error.contains("other"), "{error}");
    assert_eq!(calls.load(Relaxed), 0);

    let page = Canvas::grid(1, 2)?
        .size(980, 240)
        .panel(0, 0, &child)?
        .panel(0, 1, child)?;
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let target = TextTarget::guide_entry(0, 0);
    assert!(out.text_metrics(target.clone()).is_err());
    assert_eq!(
        report
            .paint_order()
            .iter()
            .filter(|batch| batch.role() == PaintRole::SharedLegend)
            .count(),
        2
    );
    let pixels = out.pixels()?;
    for column in [0, 1] {
        let owner = PanelPath::from((0, column));
        let key = owner.clone().panel_named("key");
        let area = report.rect(&RectRef::panel(&key))?;
        let metrics = out.text_metrics_in(&owner, target.clone())?;
        assert_eq!(metrics, out.text_metrics_in(&key, target.clone())?);
        let label = metrics.visible_bounds().unwrap();
        assert!(
            label.left() > area.left()
                && label.left() + label.width() <= area.left() + area.width()
                && label.top() >= area.top()
                && label.top() + label.height() <= area.top() + area.height()
        );
        let outline = out.text_outline_in(&key, target.clone())?.bounds().unwrap();
        assert!((label.left() - outline.0).abs() < 0.01);
        assert!((label.top() - outline.1).abs() < 0.01);
        let point = key_pixel(&pixels, area.left(), label.left());
        assert!(frame.hit_test(point)?.iter().any(|hit| {
            matches!(hit.guide(), Some(GuideHit::Custom { .. }))
                && report.rect(&RectRef::panel(hit.panel())).ok() == Some(area)
        }));
    }
    assert_eq!(calls.load(Relaxed), 1);
    Ok(())
}

#[test]
fn projected_legend_placement_moves_only_the_selected_mount() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        guides::Legend,
        layout::{Anchor, LayoutRect, PanelPath, PlacePoint, RectRef},
        Canvas, CategoryValues, NumericValues, Plot, TextTarget,
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .hue(CategoryValues::new("group", ["Dry", "Wet"])?);
    let child = Canvas::grid(1, 1)?.panel(0, 0, plot)?;
    let a = PanelPath::from("a").panel(0, 0);
    let b = PanelPath::from("b").panel(0, 0);
    let page = Canvas::free()
        .size(1200, 500)
        .panel_at(&child, ("a", LayoutRect::fraction(0., 0., 0.5, 1.)?))?
        .panel_at(child, ("b", LayoutRect::fraction(0.5, 0., 0.5, 1.)?))?;
    let pin = PlacePoint::project((0.5, 0.5))?.panel(a.clone())?;
    let moved = page.panel_placement((
        "key",
        Placement::at(Legend::from_panel(&b), pin)?.anchor(Anchor::Center),
    ))?;
    for (panel, reason) in [
        ("a", "placement target reference"),
        ("b", "source reference"),
    ] {
        let Err(error) = moved.clone().remove_free_panels([panel]) else {
            panic!("removed legend dependency {panel}")
        };
        assert!(error.to_string().contains(reason));
    }
    let frame = moved.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let key = report.rect(&RectRef::panel("key"))?;
    let (x, y) = frame.project_in(&a, (0.5, 0.5))?.unwrap();
    assert!(
        (key.left() + key.width() / 2. - x).abs() < 0.001
            && (key.top() + key.height() / 2. - y).abs() < 0.001
    );
    let target = TextTarget::guide_entry(0, 0);
    assert_eq!(
        out.text_metrics_in(&b, target.clone())?,
        out.text_metrics_in(&PanelPath::from("key"), target)?
    );
    let original = report.rect(&RectRef::plot_area(&a))?.width();
    assert!(report.rect(&RectRef::plot_area(&b))?.width() > original);
    let retained = out
        .text_metrics_in(&a, TextTarget::guide_entry(0, 0))?
        .visible_bounds()
        .unwrap();
    assert!(retained.left() > key.left() + key.width());
    let restored = moved.remove_free_panels(["key"])?.render()?;
    let width = restored
        .layout_report()?
        .rect(&RectRef::plot_area(&b))?
        .width();
    assert!((width - original).abs() < 0.001);
    Ok(())
}

#[test]
fn floating_self_legend_follows_each_projected_host_and_freezes_once() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        composition::Placement,
        guides::{Legend, LegendContent, LegendEntry, LegendGroup, LegendSymbol},
        layout::{Anchor, LayoutRect, PaintRole, PanelPath, PlacePoint, RectRef},
        output::Format,
        Color, Element, NumericValues, Plot, TextTarget,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let symbol = LegendSymbol::build(move || {
        seen.fetch_add(1, Relaxed);
        Ok(Element::rect(0., 0., 10., 10.)?
            .fill_paint(Color::rgb(17, 158, 77))
            .no_stroke())
    })
    .key_size((18., 18.))?;
    let key = LegendGroup::entries([LegendEntry::new("Signal", symbol)])?;
    let root = PanelPath::root();
    let pin = Placement::at(Legend::from_panel(&root), PlacePoint::project((0.2, 0.5))?)?
        .anchor(Anchor::Center);
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .legend_content(LegendContent::append(key)?)
    .component(pin.clone())?;
    let error = plot
        .clone()
        .component(pin)?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("placement 0") && error.contains("placement 1"),
        "{error}"
    );
    assert_eq!(calls.load(Relaxed), 0);

    let frame = plot
        .clone()
        .size(1200, 600)
        .inset(plot, LayoutRect::fraction(0.5, 0.1, 0.48, 0.8)?)?
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let mut batches = report
        .paint_order()
        .iter()
        .filter(|b| b.role() == PaintRole::Legend);
    let target = TextTarget::guide_entry(0, 0);
    let inset = root.clone().inset(0);
    let pixels = out.pixels()?;
    for source in [&root, &inset] {
        let owner = batches.next().expect("one moved legend per Plot").owner();
        let rect = report.rect(&RectRef::panel(owner))?;
        let (x, y) = frame.project_in(source, (0.2, 0.5))?.unwrap();
        assert!((rect.left() + rect.width() / 2. - x).abs() < 0.001);
        assert!((rect.top() + rect.height() / 2. - y).abs() < 0.001);
        assert_eq!(
            out.text_outline_in(source, target.clone())?,
            out.text_outline_in(owner, target.clone())?
        );
        let bounds = out
            .text_metrics_in(source, target.clone())?
            .visible_bounds()
            .unwrap();
        let point = key_pixel(&pixels, rect.left(), bounds.left());
        assert!(frame
            .hit_test(point)?
            .iter()
            .any(|hit| hit.panel() == owner && hit.guide().is_some()));
    }
    assert!(batches.next().is_none());
    let original = out.encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        String::from_utf8_lossy(&original)
            .matches(">Signal</text>")
            .count(),
        2
    );
    let copied = out.compose([Placement::at(Legend::from_panel(inset), (5., 5.))?])?;
    let svg = copied.output().encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        String::from_utf8_lossy(&svg)
            .matches(">Signal</text>")
            .count(),
        3
    );
    assert_eq!(calls.load(Relaxed), 1);
    Ok(())
}

#[test]
fn standalone_component_hits_follow_frozen_ticks_keys_and_glyphs() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ComposeOptions, CompositionPlan, Placement},
        coordinates::{Axis, AxisRef, MajorTicks},
        elements::ElementRole,
        guides::{GuideHit, LegendEntry, LegendGroup, LegendSymbol},
        output::Format,
        Color, Text, TextTarget,
    };
    let axis = Axis::bottom((0., 2.))?.major(MajorTicks::exact([(1., Text::new("1"))]));
    let guide = LegendGroup::entries([LegendEntry::new(
        "key",
        LegendSymbol::fill(Color::rgb(17, 158, 77)),
    )])?;
    let plan = CompositionPlan::with_options(
        &axis,
        [
            Placement::at(&guide, (0., 60.))?,
            Placement::at(Text::new("note"), (0., 130.))?,
        ],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    let frame = plan.render_for_picking()?;
    let rect = frame
        .output()
        .text_metrics(TextTarget::tick_label(AxisRef::X, 0))?
        .page_ink_bounds()
        .unwrap();
    let ticks = frame.hit_test_with_radius(
        (
            rect.left() + rect.width() / 2.,
            rect.top() + rect.height() / 2.,
        ),
        4.,
    )?;
    assert!(
        ticks
            .iter()
            .any(|h| h.placement_index().is_none()
                && matches!(h.guide(), Some(GuideHit::AxisTick(_))))
    );
    let pt = key_pixel(&frame.output().pixels()?, 0., frame.output().width());
    let keys = frame.hit_test(pt)?;
    assert!(keys.iter().any(|h| h.placement_index() == Some(0)
        && matches!(h.guide(), Some(GuideHit::Swatch { index: 0, .. }))));
    let note = frame
        .elements()
        .iter()
        .find(|el| el.placement_index() == Some(1))
        .unwrap();
    assert_eq!(note.role(), ElementRole::Text);
    let ink = note.visible_bounds().unwrap();
    assert!(ink.top() >= 130. && note.source_rows().is_none());
    let hits = frame.hit_test_with_radius(
        (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.),
        4.,
    )?;
    assert!(hits.iter().any(|h| h.placement_index() == Some(1)
        && h.element().is_some_and(|e| e.role() == ElementRole::Text)));
    for output in [frame.output(), plan.compose()?.output()] {
        let bytes = output.encode(Format::svg().preserve_text(true))?;
        let svg = String::from_utf8_lossy(&bytes);
        for label in [">key</text>", ">note</text>", ">1</text>"] {
            assert_eq!(svg.matches(label).count(), 1, "{label}");
        }
    }
    Ok(())
}

#[test]
fn facet_legend_claims_follow_the_merged_or_cell_owner() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        guides::Legend,
        layout::{FacetSpec, PanelPath},
        Canvas, CategoryValues as C, NumericValues as N, Plot, TextTarget,
    };
    let split = FacetSpec::column(C::new("site", ["a", "a", "b", "b"])?);
    let a = PanelPath::from("data").facet("a");
    let b = PanelPath::from((0, 0)).facet("b");
    let page = Canvas::grid(1, 3)?
        .size(1800, 600)
        .panel(0, 1, Legend::from_panel(&a))?
        .panel(0, 2, Legend::from_panel(&b))?;
    let series = Plot::scatter(N::new("x", [0., 1., 2., 3.]), N::new("y", [1., 2., 3., 4.]))
        .hue(C::new("group", ["dry", "dry", "wet", "wet"])?)
        .facet(split.clone());
    let err = page
        .clone()
        .panel(0, 0, series)?
        .name_panel(0, 0, "data")?
        .render()
        .unwrap_err();
    assert!(err.to_string().contains("claimed by both"));
    let heat = Plot::heatmap(
        C::new("x", ["x", "y", "x", "y"])?,
        C::new("y", ["row"; 4])?,
        N::new("value", [1., 2., 30., 40.]),
    )
    .facet(split);
    let out = page.panel(0, 0, heat)?.name_panel(0, 0, "data")?.render()?;
    let label = |path: &PanelPath| out.text_metrics_in(path, TextTarget::guide_number(0, 0));
    assert_eq!(label(&a)?, label(&PanelPath::from((0, 1)))?);
    assert_eq!(label(&b)?, label(&PanelPath::from((0, 2)))?);
    assert!(
        label(&a)?.visible_bounds().unwrap().left() < label(&b)?.visible_bounds().unwrap().left()
    );
    Ok(())
}

#[test]
fn moving_an_inset_legend_leaves_the_merged_parent_guide_in_place() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        guides::Legend,
        layout::{FacetSpec, LayoutRect, PaintRole, PanelPath},
        Canvas, CategoryValues as C, InsetOptions, NumericValues as N, Plot, TextTarget,
    };
    let points = Plot::scatter(N::new("x", [0., 1., 2., 3.]), N::new("y", [3., 2., 0., 1.]))
        .hue(C::new("group", ["dry", "wet", "dry", "wet"])?);
    let host = points
        .clone()
        .facet(FacetSpec::column(C::new("site", ["a", "a", "b", "b"])?))
        .inset_with(
            points,
            LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?,
            InsetOptions::default().facet("b"),
        )?;
    let parent = PanelPath::from((0, 0));
    let child = parent.clone().facet("b").inset(0);
    let out = Canvas::grid(1, 2)?
        .size(2180, 800)
        .panel(0, 0, &host)?
        .panel(0, 1, Legend::from_panel(&child))?
        .render()?;
    let key = |path: &PanelPath| out.text_metrics_in(path, TextTarget::guide_entry(0, 0));
    assert_eq!(key(&child)?, key(&PanelPath::from((0, 1)))?);
    assert!(
        key(&parent)?.visible_bounds().unwrap().left()
            < key(&child)?.visible_bounds().unwrap().left()
    );

    let root = PanelPath::root();
    let inset = root.clone().facet("b").inset(0);
    let dest = root.clone().facet("a");
    let pin = Placement::at(Legend::from_panel(&inset), (25., 25.))?;
    let out = host
        .component_with(pin, dest.clone())?
        .size(1700, 780)
        .render()?;
    let owner = out
        .layout_report()?
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Legend)
        .unwrap()
        .owner();
    let key = |path: &PanelPath| out.text_metrics_in(path, TextTarget::guide_entry(0, 0));
    assert_eq!(key(&inset)?, key(owner)?);
    assert_eq!(key(&dest)?, key(&root)?);
    assert!(
        key(&inset)?.visible_bounds().unwrap().left()
            < key(&dest)?.visible_bounds().unwrap().left()
    );
    Ok(())
}

#[test]
fn floating_facet_legend_claims_one_merged_owner_before_callbacks() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        elements::ViewTarget,
        guides::{Legend, LegendContent, LegendEntry, LegendGroup, LegendSymbol},
        layout::{Anchor, FacetSpec, PaintRole, PanelPath, PlacePoint, RectRef},
        Canvas, CategoryValues as C, Element, NumericValues as N, Plot, TextTarget,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let key = LegendSymbol::build(move || {
        seen.fetch_add(1, Relaxed);
        Element::rect(0., 0., 8., 8.)
    })
    .key_size((12., 12.))?;
    let extra = LegendGroup::entries([LegendEntry::new("Extra", key)])?;
    let series = Plot::scatter(N::new("x", [0., 1., 2., 3.]), N::new("y", [1., 2., 3., 4.]))
        .hue(C::new("group", ["Dry", "Dry", "Wet", "Wet"])?)
        .legend_content(LegendContent::append(extra)?)
        .facet(FacetSpec::column(C::new("site", ["a", "a", "b", "b"])?));
    let root = PanelPath::root();
    let a = root.clone().facet("a");
    let b = root.clone().facet("b");
    let pin = Placement::at(Legend::from_panel(&a), PlacePoint::project((1.5, 2.5))?)?
        .anchor(Anchor::Center);
    let plot = series.component_with(pin, ViewTarget::members([b.clone(), b.clone()])?)?;
    let conflict = Canvas::grid(1, 2)?.panel(0, 0, &plot)?.panel(
        0,
        1,
        Legend::from_panel(PanelPath::from((0, 0)).facet("b")),
    )?;
    assert!(conflict
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("claimed by both"));
    assert_eq!(calls.load(Relaxed), 0);
    let frame = plot.size(1480, 700).render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let mut batches = report
        .paint_order()
        .iter()
        .filter(|b| matches!(b.role(), PaintRole::Legend | PaintRole::SharedLegend));
    let owner = batches.next().unwrap().owner();
    assert!(batches.next().is_none());
    let rect = report.rect(&RectRef::panel(owner))?;
    let (x, y) = frame.project_in(&b, (1.5, 2.5))?.unwrap();
    assert!((rect.left() + rect.width() / 2. - x).abs() < 0.001);
    assert!((rect.top() + rect.height() / 2. - y).abs() < 0.001);
    let label = TextTarget::guide_entry(0, 1);
    for path in [&root, &a, &b] {
        assert_eq!(
            out.text_outline_in(path, label.clone())?,
            out.text_outline_in(owner, label.clone())?
        );
    }
    // A frozen alias must still resolve the moved merged descriptor.
    let copied = out.compose([Placement::at(Legend::from_panel(b), (10., 10.))?])?;
    let svg = copied
        .output()
        .encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    for label in [">Dry</text>", ">Wet</text>", ">Extra</text>"] {
        assert_eq!(
            String::from_utf8_lossy(&svg).matches(label).count(),
            2,
            "{label}"
        );
    }
    assert_eq!(calls.load(Relaxed), 1);
    Ok(())
}

#[test]
fn native_floating_guides_follow_occupied_facets_per_mount() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        elements::ViewTarget,
        guides::Legend,
        layout::{FacetEmpty, FacetSpec, PaintRole, PanelPath},
        Canvas, CategoryValues as C, NumericValues as N, Plot, TextTarget,
    };
    let heat = Plot::heatmap(
        C::new("x", ["x", "y", "x", "y"])?,
        C::new("y", ["row"; 4])?,
        N::new("value", [1., 2., 30., 40.]),
    )
    .facet(
        FacetSpec::grid(
            C::new("site", ["a", "a", "b", "b"])?,
            C::new("day", ["x", "x", "y", "y"])?,
        )?
        .empty(FacetEmpty::Keep),
    );
    let root = PanelPath::root();
    let pin = |p| Placement::at(Legend::from_panel(p), (25., 25.));
    let hole = root.clone().facet(("a", "y"));
    let a = root.clone().facet(("a", "x"));
    let b = root.clone().facet(("b", "y"));
    assert!(heat
        .clone()
        .component_with(pin(hole.clone())?, a.clone())?
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("no occupied facet"));
    let child = heat.component_with(pin(root)?, ViewTarget::each())?;
    let out = Canvas::grid(1, 2)?
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?
        .size(2650, 1260)
        .render()?;
    let report = out.layout_report()?;
    let mut owners = report
        .paint_order()
        .iter()
        .filter(|batch| batch.role() == PaintRole::Legend)
        .map(|batch| out.text_metrics_in(batch.owner(), TextTarget::guide_number(0, 0)))
        .collect::<lichtung_plot::Result<Vec<_>>>()?;
    for col in 0..2 {
        let base = PanelPath::from((0, col));
        assert!(out
            .text_metrics_in(&base.prefixed(&hole), TextTarget::guide_number(0, 0))
            .is_err());
        for path in [&a, &b] {
            let label =
                out.text_metrics_in(&base.prefixed(path), TextTarget::guide_number(0, 0))?;
            let i = owners
                .iter()
                .position(|item| *item == label)
                .expect("one floating legend per occupied cell");
            owners.swap_remove(i);
        }
    }
    assert!(owners.is_empty());
    Ok(())
}
