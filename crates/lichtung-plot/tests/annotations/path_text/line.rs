//! Scientific labels consume the panel's selected connector operands.
mod dash;
mod installed;
mod transfer;

use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, AxisScale, Transform2D},
    data::{Bounds, SourceRows},
    elements::{
        ElementEdit, ElementKind, ElementQuery, ElementRef, ElementRole, LayerOrder, LayerSlot,
        PathTextCarrier,
    },
    layout::{PanelPath, RectRef},
    output::Format,
    plots::LinePathStyle,
    scales::WidthScale,
    text::PathAlign,
    CategoryValues, Element, NumericValues, Plot, Result,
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
}

#[test]
fn sorted_line_uses_display_chords_across_width_changes() -> Result<()> {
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
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&leaf)?;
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
fn coincident_break_ends_do_not_join_out_and_back_runs() -> Result<()> {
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
    plot.render()?;
    let plain = calls.swap(0, Ordering::Relaxed);
    assert!(plain > 0);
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
    let metrics = out.text_metrics(gapped.element_ref("each")?.group("road"))?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!((metrics.path().unwrap().length() - area.width()).abs() < 0.003);
    assert_eq!(calls.load(Ordering::Relaxed), plain);
    assert_eq!(
        metrics,
        out.text_metrics(gapped.element_ref("early")?.group("road"))?
    );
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
    let error = changed.render().unwrap_err().to_string();
    assert!(
        error.contains("stale") && error.contains("group") && error.contains("\"v\""),
        "{error}"
    );
    Ok(())
}

#[test]
fn selected_group_requires_an_actual_segment_in_each_targeted_facet() -> Result<()> {
    use lichtung_plot::layout::FacetSpec;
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
    Ok(())
}

#[test]
fn gap_spans_sorted_strokes_with_round_original_ends_and_flat_cuts() -> Result<()> {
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
    Ok(())
}
