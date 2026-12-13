//! Scientific labels consume the panel's selected connector operands.
mod dash;
mod installed;
mod transfer;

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
        .add_named(label(1).gap(f64::MAX)?, "last")?;
    let frame = labelled.render_for_picking()?;
    let out = frame.output();
    for (name, length) in [("first", 25.), ("last", 8.)] {
        let metrics = out.text_metrics(labelled.element_ref(name)?)?;
        let path = metrics.path().unwrap();
        assert!((path.length() - length * unit).abs() < 0.003);
        assert_eq!(
            frame
                .hit_test(path.page_samples()[1])?
                .iter()
                .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&road)),
            name == "first"
        );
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
    let source = Plot::line_path(
        numbers("x", [1., 2., 2., 3., 1., 2.]),
        numbers("y", [0.5, 0.5, 0.5, 0.5, 0.8, 0.8]),
    )
    .hue(CategoryValues::new(
        "color",
        ["road", "road", "road", "road", "other", "other"],
    )?)
    .style(LinePathStyle::Hue);
    let plot = source
        .clone()
        .coordinates(coords)
        .size(560, 360)
        .x_limits(1., 3.)
        .y_limits(0., 1.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot.overlay(source)?;
    let installed = plot.element_ref(LayerSlot::Added(0))?;
    let strokes = |out: &lichtung_plot::Output| -> Result<_> {
        let svg = out.encode(Format::svg())?;
        Ok(std::str::from_utf8(&svg)
            .unwrap()
            .matches("<polyline ")
            .count())
    };
    let plain_strokes = strokes(&plot.render()?)?;
    assert!(plain_strokes > 0);
    let plain = calls.swap(0, Ordering::Relaxed);
    assert!(plain > 0);
    let labelled = plot
        .clone()
        .pathtext(root.group("road"), "R")?
        .add_named(Element::pathtext(&root, "R").repeat_groups(true), "each")?
        .add_with(
            Element::pathtext(&installed, "R").repeat_groups(true),
            lichtung_plot::elements::Overlay::default()
                .name("early")
                .order(LayerOrder::Below),
        )?
        .pathtext(installed.group("road"), "R")?;
    let out = labelled.render()?;
    let metrics = out.text_metrics(labelled.element_ref(LayerSlot::Added(1))?)?;
    assert_eq!(
        metrics,
        out.text_metrics(labelled.element_ref("early")?.group("road"))?
    );
    let each = labelled.element_ref("each")?;
    assert_eq!(metrics, out.text_metrics(each.group("road"))?);
    let other = out.text_metrics(each.group("other"))?;
    assert!((other.path().unwrap().length() * 2. - metrics.path().unwrap().length()).abs() < 0.003);
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(
        (metrics.path().unwrap().length() - area.width()).abs() < 0.003,
        "{metrics:?}, {area:?}"
    );
    assert_eq!(strokes(&out)?, plain_strokes);
    assert_eq!(calls.swap(0, Ordering::Relaxed), plain);
    let gapped = plot
        .add_named(
            Element::pathtext(&root, "R").repeat_groups(true).gap(5.)?,
            "each",
        )?
        .add_with(
            Element::pathtext(&installed, "R")
                .repeat_groups(true)
                .gap(6.)?,
            lichtung_plot::elements::Overlay::default()
                .name("early")
                .order(LayerOrder::Below),
        )?;
    let out = gapped.render()?;
    assert_eq!(calls.load(Ordering::Relaxed), plain);
    assert_eq!(
        metrics,
        out.text_metrics(gapped.element_ref("early")?.group("road"))?
    );
    assert!(strokes(&out)? < plain_strokes);
    Ok(())
}

fn three_routes() -> Result<Plot<lichtung_plot::kind::Line>> {
    Ok(Plot::line(
        numbers("x", [1., 0., 1., 0., 1., 0.]),
        numbers("y", [2., 2., 4., 4., 6., 6.]),
    )
    .group(CategoryValues::new(
        "route",
        ["east", "east", "west", "west", "west", "west"],
    )?)
    .hue(CategoryValues::new(
        "stream",
        ["a", "a", "a", "a", "b", "b"],
    )?)
    .x_limits(0., 1.)
    .y_limits(0., 8.))
}

#[test]
fn selected_collective_is_a_live_leaf_in_each_placement() -> Result<()> {
    use lichtung_plot::data::GroupKey;
    let plot = three_routes()?;
    let root = plot.element_ref(LayerSlot::Primary)?;
    let leaf = plot.element_ref(line(&root))?;
    let key = |h: &str, g: &str| GroupKey::tuple([h.into(), g.into()]);
    let west = key("a", "west");
    let east = key("a", "east");
    for bad in [
        root.group("west"),
        leaf.group("a"),
        root.group(key("b", "east")),
        leaf.row_slot(1),
    ] {
        assert!(plot.clone().pathtext(bad, "bad").is_err());
    }
    let plot = plot.pathtext(root.group(west.clone()), "W")?.add_named(
        Element::pathtext(leaf.group(east.clone()), "E"),
        "east_label",
    )?;
    let label = plot.element_ref(LayerSlot::Added(0))?;
    check_carrier(
        plot.read_element(&plot.element_ref(ElementQuery::children(&label))?)?
            .get_element()
            .unwrap(),
        &leaf.group(west.clone()),
    );
    assert!(plot.clone().into_drawing().remove_elements([root]).is_err());
    // The same values on a different connection field must not capture
    // the old selection, even though the declaration itself is live.
    let rebound = plot.clone().hue(CategoryValues::new(
        "replacement",
        ["a", "a", "a", "a", "b", "b"],
    )?);
    assert!(rebound.element_info(&leaf.group(west.clone())).is_err());
    assert!(rebound.read_element(&label).is_err());
    let canvas = Canvas::grid(1, 2)?
        .size(1200, 370)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let refs = |col| -> Result<_> {
        let q = ElementQuery::root().panel((0, col).into());
        let root = canvas.element_ref(q.clone().slot(LayerSlot::Primary))?;
        let road = canvas.element_ref(line(&root))?;
        let layer = canvas.element_ref(q.clone().slot(LayerSlot::Added(0)))?;
        let label = canvas.element_ref(ElementQuery::children(&layer))?;
        check_carrier(
            canvas.read_element(&label)?.get_element().unwrap(),
            &road.group(west.clone()),
        );
        Ok((road, label, canvas.element_ref(q.name("east_label"))?))
    };
    let (left, name, neighbor) = refs(0)?;
    let (right, other, _) = refs(1)?;
    let selected = left.group(west.clone());
    let before = canvas.render()?;
    let shifted = canvas.edit_elements(
        [selected.clone()],
        [ElementEdit::transform(
            Transform2D::figure_px().after(Affine2D::translate(0., 19.)?),
        )],
    )?;
    let frame = shifted.render_for_picking()?;
    let after = frame.output();
    let mid = |out: &lichtung_plot::Output, r: &ElementRef| -> Result<_> {
        Ok(out.text_metrics(r)?.path().unwrap().page_samples()[1])
    };
    let at = mid(after, &name)?;
    assert!((at.1 - mid(&before, &name)?.1 - 19.).abs() < 1e-6);
    assert_eq!(
        after.text_metrics(&neighbor)?,
        before.text_metrics(&neighbor)?
    );
    assert_eq!(after.text_metrics(&other)?, before.text_metrics(&other)?);
    assert!(frame
        .hit_test(at)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&selected)));
    let frozen = after.drawn_element(&name)?;
    assert!(shifted
        .clone()
        .replace_element(&name, Element::pathtext(right.group(west), "bad"))
        .is_err());
    let changed =
        shifted.replace_element(&name, Element::pathtext(left.group(east.clone()), "W"))?;
    assert!(changed.read_element(&name).is_err());
    let layer = changed.element_ref(
        ElementQuery::root()
            .panel((0, 0).into())
            .slot(LayerSlot::Added(0)),
    )?;
    let name = changed.element_ref(ElementQuery::children(&layer))?;
    check_carrier(
        changed.read_element(&name)?.get_element().unwrap(),
        &left.group(east),
    );
    assert!((mid(&changed.render()?, &name)?.1 - mid(after, &neighbor)?.1).abs() < 1e-6);
    let replay = Plot::drawing().size(1200, 370).add(frozen)?.render()?;
    let bytes = replay.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    assert!(svg.contains(">W</text>") && !svg.contains("<polyline "));
    Ok(())
}

#[test]
fn neutral_paths_ignore_vertex_hue_and_recheck_the_actual_route_domain() -> Result<()> {
    let plot = Plot::line_path_grouped(
        numbers("x", [0., 1., 0., 1., 1., 0., 1., 0.]),
        numbers("y", [1., 2., 1.5, 2.5, 1.5, 2.5, 1., 2.]),
        CategoryValues::new("track", ["u", "v", "u", "v", "u", "v", "u", "v"])?,
    )
    .hue(CategoryValues::new(
        "paint",
        ["a", "a", "b", "b", "b", "b", "a", "a"],
    )?)
    .size(630, 360)
    .x_limits(0., 1.)
    .y_limits(0., 3.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    assert!(plot.clone().pathtext(road.group("a"), "wrong").is_err());
    let plot = plot.add_named(Element::pathtext(road.group("v"), "V"), "label")?;
    let label = plot.element_ref("label")?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let metrics = out.text_metrics(&label)?;
    let path = metrics.path().unwrap();
    assert!((path.length() - area.width() - area.height() / 3.).abs() < 0.003);
    assert!(path.tangent().1 < -0.999);
    let changed = plot.style(LinePathStyle::Hue);
    assert!(changed.read_element(&label).is_err());
    assert!(changed.clone().pathtext(root.group("v"), "bad").is_err());
    let key = lichtung_plot::data::GroupKey::tuple(["b".into(), "v".into()]);
    let current = changed.element_ref(LayerSlot::Primary)?;
    let old = changed.element_ref(ElementQuery::children(&label))?;
    let rebound = changed
        .clone()
        .replace_element(&old, Element::pathtext(current.group(key), "new"))?;
    let out = rebound.render()?;
    let label = rebound.element_ref("label")?;
    let metrics = out.text_metrics(label)?;
    assert!(metrics.path().unwrap().tangent().0 < -0.999);
    let error = changed.render().unwrap_err().to_string();
    assert!(
        error.contains("stale") && error.contains("group") && error.contains("\"v\""),
        "{error}"
    );
    Ok(())
}

#[test]
fn selected_group_requires_an_actual_segment_in_each_targeted_facet() -> Result<()> {
    use lichtung_plot::{elements::Overlay, layout::FacetSpec};
    let plot = Plot::line(
        numbers("x", [0., 1., 0., 1., 0., 1., 0.]),
        numbers("y", [1., 1., 2., 2., 3., 3., 4.]),
    )
    .group(CategoryValues::new(
        "route",
        ["common", "common", "u", "u", "common", "common", "short"],
    )?)
    .facet(FacetSpec::column(CategoryValues::new(
        "panel",
        ["a", "a", "a", "a", "b", "b", "b"],
    )?))
    .size(940, 370)
    .x_limits(0., 1.)
    .y_limits(0., 5.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let occurrence = plot.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root().facet("a"))
            .slot(LayerSlot::Primary),
    )?;
    assert!(plot
        .clone()
        .pathtext(occurrence.group("u"), "invalid")
        .is_err());
    let missing = plot
        .clone()
        .pathtext(root.group("u"), "U")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        missing.contains("no route") && missing.contains("panel"),
        "{missing}"
    );
    let short = plot
        .clone()
        .add_with(
            Element::pathtext(root.group("short"), "S"),
            Overlay::facet("b"),
        )?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        short.contains("no retained segments") && short.contains("short"),
        "{short}"
    );
    let err = plot
        .clone()
        .add(Element::pathtext(&root, "each").repeat_groups(true))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("short") && err.contains("no retained segments") && err.contains("panel"),
        "{err}"
    );
    let targeted = plot.add_with(
        Element::pathtext(root.group("u"), "U"),
        Overlay::facet("a").name("target"),
    )?;
    let out = targeted.render()?;
    let label = targeted.element_ref("target")?;
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("a"), &label)?
        .path()
        .is_some());
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("b"), &label)
        .is_err());
    Ok(())
}

#[test]
fn repeated_label_owns_each_collective_across_edits_and_rebinding() -> Result<()> {
    use lichtung_plot::data::GroupKey;
    let plot = three_routes()?;
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    let key = |h: &str, g: &str| GroupKey::tuple([h.into(), g.into()]);
    let west = key("a", "west");
    let east = key("a", "east");
    let other = key("b", "west");
    let item = |r| {
        Element::pathtext(r, "I")
            .repeat_groups(true)
            .align(PathAlign::Center)
    };
    assert!(plot.clone().add(item(root.group(west.clone()))).is_err());
    let plot = plot.add_named(item(root.clone()), "names")?;
    let layer = plot.element_ref("names")?;
    let label = plot.element_ref(ElementQuery::children(&layer))?;
    assert!(
        matches!(plot.read_element(&label)?.get_element().unwrap().kind(),
        ElementKind::PathText { guide, .. } if guide.repeat_groups && guide.carrier == PathTextCarrier::Element(road.clone()))
    );
    for r in [&layer, &label] {
        let info = plot.element_info(r)?;
        assert_eq!(
            info.group_dimensions(),
            plot.element_info(&road)?.group_dimensions()
        );
        assert_eq!(
            info.group_keys(),
            &[east.clone(), west.clone(), other.clone()]
        );
        assert!(info.member_kinds().is_empty());
        assert!(plot.element_info(&r.group("west")).is_err());
        assert!(plot.element_info(&r.row_slot(0)).is_err());
    }
    let target = label.group(west.clone());
    let hidden = layer.group(other.clone());
    let before = plot.render()?;
    let err = before.text_metrics(&layer).unwrap_err().to_string();
    assert!(err.contains("east") && err.contains("west"), "{err}");
    let plot = plot
        .edit_elements(
            [road.group(west.clone())],
            [ElementEdit::transform(
                Transform2D::figure_px().after(Affine2D::translate(0., 17.)?),
            )],
        )?
        .edit_elements([target.clone()], [ElementEdit::font_size(26.)?])?
        .edit_elements([hidden.clone()], [ElementEdit::visible(false)])?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&target)?;
    assert!((metrics.font_size() - 26.).abs() < 1e-6);
    assert_eq!(metrics, out.text_metrics(layer.group(west.clone()))?);
    assert_eq!(
        before.text_metrics(label.group(east.clone()))?,
        out.text_metrics(label.group(east))?
    );
    let (_, y) = metrics.path().unwrap().page_samples()[1];
    assert!(
        (y - before.text_metrics(&target)?.path().unwrap().page_samples()[1].1 - 17.).abs() < 1e-6
    );
    let ink = metrics.visible_bounds().unwrap();
    let middle = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
    assert!(frame
        .hit_test(middle)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&target)));
    assert!(out.text_metrics(label.group(other.clone()))?.is_hidden());
    assert!(out.drawn_element(&hidden).is_err());
    let piece = out.drawn_element(&layer.group(west.clone()))?;
    let bytes = Plot::drawing()
        .add(piece)?
        .render()?
        .encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .matches(">I</text>")
            .count(),
        1
    );
    let replaced = plot.clone().replace_element(&label, item(root.clone()))?;
    let fresh = replaced.element_ref("names")?.group(other);
    let after = replaced.render()?;
    assert!(after.text_metrics(&hidden).is_err() && after.drawn_element(&hidden).is_err());
    assert!(!after.text_metrics(&fresh)?.is_hidden());
    assert!(out.text_metrics(&fresh).is_err());
    let changed = plot.hue(CategoryValues::new(
        "another",
        ["a", "a", "a", "a", "b", "b"],
    )?);
    assert!(changed.element_info(&target).is_err());
    let after = changed.render()?;
    assert!(after.text_metrics(&target).is_err() && after.drawn_element(&target).is_err());
    let fresh = changed.element_ref("names")?.group(west);
    let original_size = before.text_metrics(&target)?.font_size();
    assert!((after.text_metrics(fresh)?.font_size() - original_size).abs() < 1e-6);
    assert_eq!(out.text_metrics(&target)?, metrics);
    Ok(())
}

#[test]
fn repeated_neutral_routes_select_parts_within_the_group() -> Result<()> {
    use lichtung_plot::elements::Path2D;
    let plot = Plot::line_path(numbers("x", [0., 1.]), numbers("y", [1., 2.]))
        .hue(CategoryValues::new("vertex", ["a", "b"])?);
    let item = |r| Element::pathtext(r, "I").repeat_groups(true).part(1);
    assert!(plot
        .clone()
        .add(item(plot.element_ref(LayerSlot::Primary)?))
        .is_err());
    let path = Path2D::from_points([(0., 1.), (1., 2.)], false)?;
    let plot = plot.add_named(Element::path(path.clone()), "native")?;
    assert!(plot.clone().add(item(plot.element_ref("native")?)).is_err());
    assert!(plot
        .add(Element::pathtext(path, "bad").repeat_groups(true))
        .is_err());

    let plot = Plot::line_path_grouped(
        numbers("x", [0., 1., 1., 0., 0., 1.]),
        numbers("y", [0.2, 0.6, 0.2, 0.6, 0.2, 0.6]),
        CategoryValues::new("track", ["u", "v", "u", "v", "u", "v"])?,
    )
    .hue(CategoryValues::new(
        "paint",
        ["a", "a", "b", "b", "a", "a"],
    )?)
    .x_breaks([AxisInterval::open(0.4, 0.6)?])?;
    let road = plot.element_ref(line(&plot.element_ref(LayerSlot::Primary)?))?;
    let plot = plot.add_named(item(road).gap(4.)?, "names")?;
    let original = plot.element_ref("names")?.group("v");
    let canvas = Canvas::grid(1, 2)?
        .size(1000, 330)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let names = canvas.element_ref(ElementQuery::root().panel((0, 0).into()).name("names"))?;
    let right = canvas.element_ref(ElementQuery::root().panel((0, 1).into()).name("names"))?;
    let out = canvas
        .edit_elements([right.group("v")], [ElementEdit::visible(false)])?
        .render()?;
    assert!(out.text_metrics(original).is_err());
    assert!(out.text_metrics(right.group("v"))?.is_hidden());
    for (group, sign) in [("u", 1.), ("v", -1.)] {
        let m = out.text_metrics(names.group(group))?;
        let path = m.path().unwrap();
        assert_eq!((path.source_contour(), path.part()), (0, 1));
        assert!(path.tangent().0 * sign > 0.999);
    }
    Ok(())
}

#[test]
fn repeated_members_are_local_to_their_panel_even_when_hidden_or_clipped() -> Result<()> {
    use lichtung_plot::layout::FacetSpec;
    let plot = Plot::line(
        numbers("x", [0., 1., 0., 1., 0., 1.]),
        numbers("y", [1., 1., 2., 2., 3., 3.]),
    )
    .group(CategoryValues::new(
        "route",
        ["both", "both", "only", "only", "both", "both"],
    )?)
    .facet(FacetSpec::column(CategoryValues::new(
        "cell",
        ["a", "a", "a", "a", "b", "b"],
    )?))
    .size(920, 360)
    .x_limits(0., 1.)
    .y_limits(0., 4.);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot.add_named(Element::pathtext(&root, "I").repeat_groups(true), "names")?;
    let names = plot.element_ref("names")?;
    let a = PanelPath::root().facet("a");
    let b = PanelPath::root().facet("b");
    let local = plot.element_ref(ElementQuery::root().panel(a.clone()).name("names"))?;
    let plot = plot
        .edit_elements([local.group("both")], [ElementEdit::visible(false)])?
        .edit_elements(
            [root.group("only")],
            [ElementEdit::transform(
                Transform2D::figure_px().after(Affine2D::translate(0., 900.)?),
            )],
        )?;
    let out = plot.render()?;
    let common = names.group("both");
    let err = out.text_metrics(&common).unwrap_err().to_string();
    assert!(err.contains("PanelPath"), "{err}");
    assert!(out.text_metrics_in(&a, &common)?.is_hidden());
    assert!(out.text_metrics_in(&b, &common)?.visible_bounds().is_some());
    assert!(out.text_metrics_in(&b, local.group("both")).is_err());
    assert!(out.drawn_element_in(&b, &local.group("both")).is_err());
    assert!(out.text_metrics_in(&b, names.group("only")).is_err());
    let clipped = out.text_metrics(names.group("only"))?;
    assert!(clipped.path().is_some() && clipped.visible_bounds().is_none());
    assert!(out.drawn_element(&names.group("only"))?.is_empty());
    let hidden = plot
        .edit_elements([names.clone()], [ElementEdit::visible(false)])?
        .render()?;
    assert!(hidden.text_metrics_in(&b, &common)?.is_hidden());
    assert!(hidden.text_metrics(names.group("only"))?.is_hidden());
    Ok(())
}

#[test]
fn gap_spans_sorted_strokes_with_round_original_ends_and_flat_cuts() -> Result<()> {
    use kurbo::{BezPath, Shape};
    use lichtung_plot::style::LinePattern;
    let plot = Plot::line(numbers("x", [50., 2., 10.]), numbers("y", [0.57; 3]))
        .size(643, 360)
        .x_scale(AxisScale::Log10)
        .x_limits(1., 100.)
        .y_limits(0., 1.)
        .source_rows(SourceRows::new([23, 2, 18])?)
        .show_markers(false)
        .line_width(numbers("width", [2., 1., 3.]), WidthScale::linear(4., 12.)?)
        .line_width_legend(false);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    let label = Element::pathtext(&root, "I")
        .align(PathAlign::Center)
        .reverse(true)
        .upright(true)
        .normal_offset(17.)?;
    let plain = plot.clone().add_named(label.clone(), "name")?;
    let reference = plain.render()?;
    let bytes = reference.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let original = doc
        .descendants()
        .filter(|n| {
            n.has_tag_name("polyline") && matches!(n.attribute("stroke-width"), Some("4" | "12"))
        })
        .flat_map(|n| n.attribute("points").unwrap().split_whitespace())
        .map(|p| {
            let (x, y) = p.split_once(',').unwrap();
            (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
        })
        .collect::<Vec<_>>();
    let [(left, y), (x, _), _, (right, _)] = original[..] else {
        panic!("{original:?}")
    };
    let plot = plot.add_named(label.gap(10.)?, "name")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(plot.element_ref("name")?)?;
    assert_eq!(m, reference.text_metrics(plain.element_ref("name")?)?);
    let (start, end) = m.path().unwrap().interval();
    let half = (end - start) / 2. + 10.;
    let picks = |frame: &lichtung_plot::elements::PickFrame, dx, dy| -> Result<_> {
        Ok(frame
            .hit_test((x + dx, y + dy))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)))
    };
    let hit = |dx, dy| picks(&frame, dx, dy);
    for (sign, r) in [(-1., 2.), (1., 6.)] {
        assert!(!hit(sign * (half - 0.2), 0.)?);
        assert!(hit(sign * (half + 0.2), r - 0.2)?);
        assert!(!hit(sign * (half + 0.2), r + 0.2)?);
    }
    assert!(hit(left - x - 1.8, 0.)? && hit(right - x + 5.8, 0.)?);
    assert!(!hit(right - x + 5., 5.)?);
    for target in [&road, &root] {
        let replay = Plot::drawing()
            .size(643, 360)
            .add(out.drawn_element(target)?)?
            .render()?;
        let bytes = replay.encode(Format::svg())?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let boxes = doc
            .descendants()
            .filter(|n| n.has_tag_name("path") && n.attribute("fill").is_some_and(|s| s != "none"))
            .map(|n| {
                BezPath::from_svg(n.attribute("d").unwrap())
                    .unwrap()
                    .bounding_box()
            })
            .collect::<Vec<_>>();
        let [first, last] = boxes[..] else {
            panic!("{boxes:?}")
        };
        assert!(
            (first.x0 - left + 2.).abs() < 2e-6 && (last.x1 - right - 6.).abs() < 2e-6,
            "{boxes:?}"
        );
        assert!((first.x1 - x + half).abs() < 0.002 && (last.x0 - x - half).abs() < 0.002);
    }
    // Each width starts its own cycle: the right operation has
    // on [0,24], [72,108] even though the hole crosses the change.
    let pattern =
        LinePattern::dashes([3., 4.], 1.)?.dash_unit(lichtung_plot::style::DashUnit::LineWidth);
    let dashed = plot
        .edit_elements([road.clone()], [ElementEdit::line_pattern(Some(pattern))])?
        .render_for_picking()?;
    for (dx, expected) in [
        (-half + 0.5, false),
        (half - 0.5, false),
        (17., true),
        (45., false),
        (76., true),
    ] {
        assert_eq!(picks(&dashed, dx, 0.)?, expected, "dx {dx}");
    }
    Ok(())
}

#[test]
fn line_path_merges_visible_and_full_cuts_on_the_edited_member_only() -> Result<()> {
    use lichtung_plot::{coordinates::DataClip, elements::Path2D};
    let plot = Plot::line_path_grouped(
        numbers("x", [-1., 0., 0.5, 1., 0.5, 0.9]),
        numbers("y", [0.2, 0.5, 0.2, 0.5, 0.8, 0.8]),
        CategoryValues::new("route", ["u", "v", "u", "v", "u", "u"])?,
    )
    .size(640, 360)
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .show_markers(false);
    let root = plot.element_ref(LayerSlot::Primary)?;
    let road = plot.element_ref(line(&root))?;
    let member = road.group("u");
    let plot = plot
        .add_named(
            Element::pathtext(&root, "I")
                .repeat_groups(true)
                .visible_only(true)
                .at(70.)?
                .align(PathAlign::Center)
                .gap(8.)?,
            "names",
        )?
        .add(
            Element::pathtext(&member, "I")
                .at(55.)?
                .align(PathAlign::Center)
                .reverse(true)
                .upright(true)
                .gap(14.)?,
        )?;
    let names = plot.element_ref("names")?;
    let plot = plot
        .edit_elements(
            [names.clone()],
            [ElementEdit::clip(
                DataClip::path(Path2D::rect(0., 0., 10., 10.)?)?
                    .transform(Transform2D::figure_px())?,
            )],
        )?
        .edit_elements([names.group("v")], [ElementEdit::visible(false)])?
        .edit_elements(
            [names.group("u")],
            [ElementEdit::text(" WW "), ElementEdit::font_size(24.)?],
        )?
        .edit_elements(
            [member.clone()],
            [
                ElementEdit::line_width(12.)?,
                ElementEdit::transform(
                    Transform2D::figure_px().after(Affine2D::translate(0., 7.)?),
                ),
            ],
        )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let hit = |r: &ElementRef, x, y| -> Result<_> {
        Ok(frame
            .hit_test((area.left() + x, area.top() + y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(r)))
    };
    let (w, h) = (area.width(), area.height());
    let (lo, hi) = (0.8 * h + 7., 0.2 * h + 7.);
    let m = out.text_metrics(names.group("u"))?;
    // The label clip misses the edited member. Its visible-only station
    // still starts from the panel edge, and both spaces reserve travel.
    assert!(!m.is_hidden() && m.page_ink_bounds().is_some() && m.visible_bounds().is_none());
    assert!(out.drawn_element(&names.group("u"))?.is_empty());
    assert!((m.path().unwrap().page_samples()[1].0 - area.left() - 70.).abs() < 1e-6);
    let (_, b) = m.path().unwrap().interval();
    assert!(b > 80. && !hit(&member, b + 7., lo)? && hit(&member, b + 9., lo)?);
    assert!(!hit(&member, 0.9 * w - 55., hi)? && hit(&member, 0.9 * w - 10., hi)?);
    assert!(hit(&member, 0.5 * w + 4., lo + 4.)? && !hit(&member, 0.5 * w + 5., lo + 5.)?);
    assert!(hit(&road.group("v"), 70., h / 2.)?);
    assert!(out.text_metrics(names.group("v"))?.is_hidden());
    let replay = Plot::drawing()
        .size(640, 360)
        .add(out.drawn_element(&member)?)?
        .render()?;
    let bytes = replay.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    assert!(!svg.contains("<polyline ") && !svg.contains("<text "));
    let image = resvg::tiny_skia::Pixmap::decode_png(
        &replay.encode(Format::png().sizing(lichtung_plot::output::PngSizing::Width(640)))?,
    )
    .unwrap();
    let index = |p: f64| (0..640).find(|i| f64::from(*i) >= p).unwrap();
    let pixel = |dx| image.pixel(index(area.left() + dx), index(area.top() + lo));
    assert_eq!(pixel(70.), image.pixel(0, 0));
    assert_ne!(pixel(b + 12.), image.pixel(0, 0));
    Ok(())
}
