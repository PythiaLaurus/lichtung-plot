//! Scientific labels consume the panel's selected connector operands.
use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, AxisScale, Transform2D},
    data::{Bounds, DateValues, SourceRows},
    elements::{
        ElementEdit, ElementKind, ElementQuery, ElementRef, ElementRole, Layer, LayerOrder,
        LayerSlot, PathTextCarrier,
    },
    layout::{PanelPath, RectRef},
    output::Format,
    plots::LinePathStyle,
    scales::WidthScale,
    text::PathAlign,
    Canvas, CategoryValues, Element, NumericValues, Plot, Result,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn numbers(name: &str, values: impl IntoIterator<Item = f64>) -> NumericValues {
    NumericValues::new(name, values)
}

fn line(parent: &ElementRef) -> ElementQuery {
    ElementQuery::children(parent).role(ElementRole::Line)
}

fn check_carrier(label: &Element, expected: &ElementRef) {
    assert!(matches!(label.kind(), ElementKind::PathText { guide, .. }
        if guide.carrier == PathTextCarrier::Element(expected.clone())));
    assert!(label.get_path().is_none());
}

#[test]
fn sorted_line_uses_display_chords_across_width_changes_and_owns_no_band_or_points() -> Result<()> {
    let plot = Plot::line(
        numbers("x", [100., 1., 10.]),
        numbers("y", [0.75, 0.25, 0.25]),
    )
    .size(640, 360)
    .x_limits(1., 100.)
    .y_limits(0., 1.)
    .x_scale(AxisScale::Log10)
    .band(Bounds::new(
        numbers("lo", [0.6, 0.1, 0.1]),
        numbers("hi", [0.9, 0.4, 0.4]),
    ))
    .show_markers(true)
    .line_width(numbers("width", [2., 1., 3.]), WidthScale::linear(1., 5.)?)
    .line_width_legend(false);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    for role in [ElementRole::Point, ElementRole::Band] {
        let other = plot.element_ref(ElementQuery::children(&root).role(role))?;
        assert!(plot.clone().pathtext(other, "wrong").is_err());
    }
    let plot = plot.add_named(
        Element::pathtext(&root, "A").align(PathAlign::Center),
        "label",
    )?;
    let label = plot.element_ref("label")?;
    let leaf = plot.element_ref(ElementQuery::children(&label))?;
    check_carrier(plot.read_element(&leaf)?.get_element().unwrap(), &road);
    let plot = plot
        .source_rows(SourceRows::new([13, 8, 4])?)
        .move_elements([label.clone()], LayerOrder::Below)?;
    let road = plot.element_ref(line(&root))?;
    check_carrier(plot.read_element(&leaf)?.get_element().unwrap(), &road);
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&leaf)?;
    assert_eq!(metrics, out.text_metrics(&label)?);
    let path = metrics.path().unwrap();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let (dx, dy) = (area.width() / 2., area.height() / 2.);
    assert!(
        (path.length() - dx - dx.hypot(dy)).abs() < 0.003,
        "{path:?}"
    );
    assert!((path.tangent().0 - dx / dx.hypot(dy)).abs() < 1e-5);
    let hits = frame.hit_test(path.page_samples()[1])?;
    assert!(hits
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)));
    assert!(frame
        .elements()
        .iter()
        .any(|e| e.reference() == Some(&leaf)));
    assert!(out.text_metrics(&road).is_err());
    let frozen = out.drawn_element(&leaf)?;
    let replay = Plot::drawing().size(640, 360).add(frozen)?.render()?;
    let bytes = replay.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    assert!(svg.contains(">A</text>") && !svg.contains("<polyline "));
    let drawing = plot.into_drawing();
    let replacement = || Layer::new([Element::text("new")]);
    assert!(drawing
        .clone()
        .replace_element(&root, replacement())
        .is_err());
    assert!(drawing.clone().remove_elements([root.clone()]).is_err());
    let detached = drawing
        .clone()
        .replace_element(&leaf, Element::text("free"))?
        .replace_element(&root, replacement())?;
    assert!(detached.read_element(&road).is_err());
    assert!(detached.add(drawing.read_element(&leaf)?).is_err());
    drawing.remove_elements([root, label])?;
    Ok(())
}

#[test]
fn line_path_keeps_repeated_x_in_source_order_and_uses_actual_connection_groups() -> Result<()> {
    let hue = CategoryValues::new("hue", ["a", "b", "a", "b"])?;
    let plot = Plot::line_path(
        numbers("x", [1., 1., 0., 0.]),
        numbers("y", [0., 0.25, 0.25, 1.]),
    )
    .size(600, 350)
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .hue(hue);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    let plot = plot.add_named(Element::pathtext(&road, "R").reverse(true), "name")?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(plot.element_ref("name")?)?;
    let path = metrics.path().unwrap();
    assert!((path.length() - area.height() - area.width()).abs() < 0.003);
    assert!(path.tangent().1 > 0.999);
    let error = plot
        .style(LinePathStyle::Hue)
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("2 routes") && error.contains("pathtext"),
        "{error}"
    );
    let bad = Plot::line_path(
        numbers("x", [0., 1., 2.]),
        NumericValues::nullable("y", [Some(1.), None, Some(2.)]),
    );
    let primary = bad.element_ref(LayerSlot::Primary)?;
    let error = bad
        .pathtext(primary, "A")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(error.contains("null"), "{error}");
    Ok(())
}

#[test]
fn inward_rounding_at_open_break_edges_loses_neither_ink_nor_label_part() -> Result<()> {
    // Multiplying the rounded parameters by 39 puts *both* edges inside the gap.
    let plot = Plot::line(numbers("x", [0., 39.]), numbers("y", [0., 39.]))
        .size(740, 460)
        .x_limits(0., 39.)
        .y_limits(0., 39.)
        .x_breaks([AxisInterval::open(25., 31.)?])?
        .show_markers(false);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    let plain = plot.render_for_picking()?;
    let area = plain
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let unit = (area.width() * 0.96 / 33.).hypot(area.height() / 39.);
    let label = |part| {
        Element::pathtext(&root, "A")
            .part(part)
            .align(PathAlign::Center)
    };
    let labelled = plot
        .add_named(label(0), "first")?
        .add_named(label(1), "last")?;
    let out = labelled.render()?;
    for (name, length) in [("first", 25.), ("last", 8.)] {
        let metrics = out.text_metrics(labelled.element_ref(name)?)?;
        let path = metrics.path().unwrap();
        assert!((path.length() - length * unit).abs() < 0.003);
        assert!(plain
            .hit_test(path.page_samples()[1])?
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&road)));
    }
    Ok(())
}

#[test]
fn retained_runs_do_not_join_across_an_out_and_back_break_or_panel_clip() -> Result<()> {
    // The connector leaves and reenters at exactly the same CSS point.
    let plot = Plot::line_path(
        numbers("x", [0., 30., 31.5, 30., 0.]),
        numbers("y", [0.5; 5]),
    )
    .size(620, 330)
    .x_limits(0., 100.)
    .y_limits(0., 1.)
    .x_breaks([AxisInterval::open(31., 32.)?])?;
    let root = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot.add_named(Element::pathtext(&root, "R").part(1), "return")?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(plot.element_ref("return")?)?;
    let path = metrics.path().unwrap();
    assert_eq!((path.source_contour(), path.part()), (0, 1));
    assert!((path.length() - area.width() * 0.96 * 31. / 99.).abs() < 0.003);
    assert!(path.tangent().0 < 0.);
    let plot = Plot::line(numbers("x", [-1., 2.]), numbers("y", [0.5; 2]))
        .size(620, 330)
        .x_limits(0., 1.)
        .y_limits(0., 1.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot
        .add_named(
            Element::pathtext(&root, "F").align(PathAlign::Center),
            "full",
        )?
        .add_named(Element::pathtext(&root, "V").visible_only(true), "visible")?;
    let out = plot.render()?;
    let width = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?
        .width();
    for (name, k) in [("full", 3.), ("visible", 1.)] {
        let metrics = out.text_metrics(plot.element_ref(name)?)?;
        assert!((metrics.path().unwrap().length() - k * width).abs() < 0.003);
    }
    Ok(())
}

#[test]
fn placed_date_line_reuses_projected_vertices_and_tracks_only_its_own_edits() -> Result<()> {
    let plot = Plot::line(
        DateValues::ymd("date", [(2024, 3, 1), (2024, 2, 28), (2024, 2, 29)])?,
        numbers("y", [0.5; 3]),
    )
    .size(550, 300)
    .y_limits(0., 1.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let original = plot.element_ref(line(&root))?;
    let plot = plot.pathtext(&root, "river")?;
    let canvas = Canvas::grid(1, 2)?
        .size(1100, 350)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let refs = |col| -> Result<_> {
        let query = ElementQuery::root().panel((0, col).into());
        let root = canvas.element_ref(query.clone().slot(LayerSlot::Primary))?;
        let road = canvas.element_ref(line(&root))?;
        let layer = canvas.element_ref(query.slot(LayerSlot::Added(0)))?;
        let label = canvas.element_ref(ElementQuery::children(&layer))?;
        check_carrier(canvas.read_element(&label)?.get_element().unwrap(), &road);
        Ok((road, label))
    };
    let (left, name) = refs(0)?;
    let (right, other) = refs(1)?;
    for foreign in [original, right] {
        assert!(canvas
            .clone()
            .replace_element(&name, Element::pathtext(foreign, "bad"))
            .is_err());
    }
    let before = canvas.render()?;
    let changed = canvas.edit_elements(
        [left.clone()],
        [ElementEdit::transform(
            Transform2D::figure_px().after(Affine2D::translate(0., 19.)?),
        )],
    )?;
    let frame = changed.render_for_picking()?;
    let after = frame.output();
    let metrics = after.text_metrics(&name)?;
    let path = metrics.path().unwrap();
    let middle = path.page_samples()[1];
    assert!(path.tangent().0 > 0.999);
    assert!(
        (middle.1 - before.text_metrics(&name)?.path().unwrap().page_samples()[1].1 - 19.).abs()
            < 1e-6
    );
    assert!(frame
        .hit_test(middle)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&left)));
    assert_eq!(after.text_metrics(&other)?, before.text_metrics(&other)?);
    Ok(())
}

#[test]
fn projected_duplicate_is_not_a_gap_and_labels_never_reinvoke_the_callback() -> Result<()> {
    use lichtung_plot::coordinates::{Coordinates, Domain2D};
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let coords =
        Coordinates::curvilinear_forward_only(Domain2D::rect((1., 3.), (0., 1.))?, move |point| {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(point)
        })?;
    let plot = Plot::line_path(numbers("x", [1., 2., 2., 3.]), numbers("y", [0.5; 4]))
        .coordinates(coords)
        .size(560, 360)
        .x_limits(1., 3.)
        .y_limits(0., 1.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    plot.clone().render()?;
    let plain = calls.swap(0, Ordering::Relaxed);
    assert!(plain > 0);
    let labelled = plot.pathtext(root, "R")?;
    let out = labelled.render()?;
    let metrics = out.text_metrics(labelled.element_ref(LayerSlot::Added(0))?)?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(
        (metrics.path().unwrap().length() - area.width()).abs() < 0.003,
        "{metrics:?}, {area:?}"
    );
    out.encode(Format::svg())?;
    assert_eq!(calls.load(Ordering::Relaxed), plain);
    Ok(())
}
