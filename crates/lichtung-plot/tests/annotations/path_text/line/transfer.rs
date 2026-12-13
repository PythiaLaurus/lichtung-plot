//! Cross-owner references travel only as edges of the installed source tree.
use super::{check_carrier, line, numbers};
use lichtung_plot::{
    coordinates::{Affine2D, AxisSide, SecondaryAxis, Transform2D},
    elements::{ElementEdit, ElementQuery, ElementRole, LayerOrder, LayerSlot, Overlay, Path2D},
    layout::{FacetSpec, PanelPath, RectRef},
    text::PathAlign,
    Canvas, CategoryValues, Element, Plot, Result,
};

#[test]
fn native_edges_survive_holes_reordering_name_collisions_and_reinstallation() -> Result<()> {
    let path = || Path2D::from_points([(0., 0.4), (10., 0.4)], false);
    let src = Plot::drawing()
        .add_named(Element::text("removed"), "gone")?
        .add_named(Element::path(path()?), "road")?;
    let gone = src.element_ref("gone")?;
    let road = src.element_ref("road")?;
    let src = src.remove_elements([gone])?.add_with(
        Element::pathtext(&road, "I").align(PathAlign::Center),
        Overlay::default().order(LayerOrder::Below).name("name"),
    )?;
    let original = src.element_ref(ElementQuery::children(&src.element_ref("name")?))?;
    let host = Plot::line(numbers("x", [0., 1.]), numbers("y", [0., 1.]))
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .reversed(true)?,
        )?
        .add_named(Element::path(path()?), "road")?;
    assert!(host.clone().add(src.read_element(&original)?).is_err());
    let options = Overlay::default()
        .x_axis(AxisSide::Top)
        .order(LayerOrder::Below);
    let host = host
        .overlay_with(src.clone(), options.clone())?
        .overlay_with(src.clone(), options)?;
    let pair = |slot| -> Result<_> {
        let label = host.element_ref(LayerSlot::Added(slot))?;
        let carrier = host.element_ref(LayerSlot::Added(slot + 1))?;
        let leaf = host.element_ref(ElementQuery::children(&label))?;
        let route = host.element_ref(ElementQuery::children(&carrier).role(ElementRole::Path))?;
        check_carrier(host.read_element(&leaf)?.get_element().unwrap(), &route);
        Ok((label, carrier, route))
    };
    let (first, carrier, route) = pair(1)?;
    let (second, _, _) = pair(3)?;
    assert!(host.clone().remove_elements([carrier]).is_err());
    assert!(host.clone().pathtext(&road, "foreign").is_err());
    let host = host.edit_elements(
        [route],
        [ElementEdit::transform(
            Transform2D::data()
                .x_axis(AxisSide::Top.into())
                .after(Affine2D::translate(0., 17.)?),
        )],
    )?;
    let out = host.render()?;
    let a = out.text_metrics(&first)?;
    let b = out.text_metrics(&second)?;
    let pa = a.path().unwrap();
    let pb = b.path().unwrap();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!((pb.length() - area.width()).abs() < 0.003 && pb.tangent().0 < -0.99);
    assert!((pa.page_samples()[1].1 - pb.page_samples()[1].1 - 17.).abs() < 0.003);
    assert!(out.text_metrics(original).is_err());
    Ok(())
}

#[test]
fn primary_and_installed_lines_rebind_again_with_their_own_edits_on_canvas() -> Result<()> {
    let routes = || CategoryValues::new("route", ["a", "a", "b", "b"]);
    let src = Plot::line(
        numbers("x", [1., 0., 1., 0.]),
        numbers("y", [1., 1., 2., 2.]),
    )
    .group(routes()?)
    .overlay_with(
        Plot::line_path_grouped(
            numbers("x", [1., 0., 1., 0.]),
            numbers("y", [1., 1., 2., 2.]),
            routes()?,
        ),
        Overlay::default().name("branch"),
    )?;
    let main = src.element_ref(LayerSlot::Primary)?;
    let branch = src.element_ref("branch")?;
    let src = src
        .add_with(
            Element::pathtext(&main, "I").repeat_groups(true),
            Overlay::default().name("names").order(LayerOrder::Below),
        )?
        .add_named(Element::pathtext(branch.group("a"), "I"), "one")?;
    let names = src.element_ref("names")?;
    let src = src
        .edit_elements([names.group("b")], [ElementEdit::visible(false)])?
        .edit_elements(
            [names.group("a")],
            [ElementEdit::text("changed"), ElementEdit::font_size(23.)?],
        )?
        .edit_elements(
            [main.group("a")],
            [ElementEdit::transform(
                Transform2D::figure_px().after(Affine2D::translate(0., 15.)?),
            )],
        )?;
    let host = || {
        Plot::line(numbers("x", [0., 1.]), numbers("y", [3., 3.]))
            .x_limits(0., 1.)
            .y_limits(0., 4.)
    };
    let first = host().overlay_with(src, Overlay::default().name("main"))?;
    let one = first.element_ref("one")?;
    let second = host().overlay(first.clone())?;
    assert!(second.clone().add(first.read_element(&one)?).is_err());
    let canvas = Canvas::grid(1, 2)?
        .size(1200, 390)
        .panel(0, 0, &second)?
        .panel(0, 1, &second)?;
    let panel_query = ElementQuery::root().panel((0, 0).into());
    let leaf = |name: &str| {
        canvas.element_ref(ElementQuery::children(
            &canvas.element_ref(panel_query.clone().name(name))?,
        ))
    };
    let main = canvas.element_ref(line(&canvas.element_ref(panel_query.clone().name("main"))?))?;
    let branch = canvas.element_ref(line(
        &canvas.element_ref(panel_query.clone().name("branch"))?,
    ))?;
    let names = leaf("names")?;
    let one = leaf("one")?;
    check_carrier(canvas.read_element(&names)?.get_element().unwrap(), &main);
    check_carrier(
        canvas.read_element(&one)?.get_element().unwrap(),
        &branch.group("a"),
    );
    let frame = canvas.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(names.group("a"))?;
    let n = out.text_metrics(&one)?;
    assert!(out.text_metrics(names.group("b"))?.is_hidden());
    assert!((m.font_size() - 23.).abs() < 1e-6 && m.width() > 40.);
    let (a, b) = (m.path().unwrap(), n.path().unwrap());
    assert!(a.tangent().0 > 0.99 && b.tangent().0 < -0.99);
    assert!((a.page_samples()[1].1 - b.page_samples()[1].1 - 15.).abs() < 0.003);
    assert!(!out.drawn_element(&names.group("a"))?.is_empty());
    Ok(())
}

#[test]
fn source_view_consumes_old_splits_and_rejects_orphan_edges() -> Result<()> {
    let panels = || CategoryValues::new("panel", ["a", "a", "b", "b"]);
    let host = || {
        Plot::line(numbers("x", [0., 1.]), numbers("y", [0., 4.]))
            .x_limits(0., 1.)
            .y_limits(0., 4.)
    };
    let faceted = Plot::line(
        numbers("x", [0., 1., 0., 1.]),
        numbers("y", [0., 0., 1., 1.]),
    )
    .facet(FacetSpec::column(panels()?));
    let paths = Plot::line_path_grouped(
        numbers("x", [0., 1., 1., 0.]),
        numbers("y", [2., 2., 3., 3.]),
        panels()?,
    );
    let primary = paths.element_ref(LayerSlot::Primary)?;
    let selected = paths.clone().pathtext(primary.group("a"), "a")?;
    // A selected group cannot be reassigned to the only route in b.
    assert!(faceted
        .clone()
        .overlay_with(selected, Overlay::split(panels()?))
        .is_err());
    let repeated = paths
        .clone()
        .add_named(Element::pathtext(&primary, "R").repeat_groups(true), "each")?;
    let split = faceted
        .clone()
        .overlay_with(repeated, Overlay::split(panels()?))?;
    let each = split.element_ref("each")?;
    let out = split.render()?;
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("a"), each.group("a"))?
        .path()
        .is_some());
    assert!(out
        .text_metrics_in(&PanelPath::root().facet("b"), each.group("a"))
        .is_err());
    let targeted = faceted
        .clone()
        .overlay_with(paths.clone(), Overlay::facet("a").name("road"))?;
    let road = targeted.element_ref("road")?;
    let targeted =
        targeted.add_named(Element::pathtext(&road, "N").repeat_groups(true), "names")?;
    let err = host()
        .overlay_with(targeted, Overlay::default().source_view("b"))
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("pathtext") && err.contains("carrier"), "{err}");
    let src = faceted.overlay_with(paths, Overlay::split(panels()?).name("road"))?;
    let road = src.element_ref("road")?;
    let src = src.add_named(Element::pathtext(road, "N").repeat_groups(true), "names")?;
    let local = src.element_ref(
        ElementQuery::root()
            .name("names")
            .panel(PanelPath::root().facet("b")),
    )?;
    let src = src.edit_elements([local.group("b")], [ElementEdit::font_size(25.)?])?;
    let installed = host().overlay_with(src, Overlay::default().source_view("b"))?;
    let names = installed.element_ref("names")?;
    let out = installed.render()?;
    assert!(out.text_metrics(names.group("a")).is_err());
    let m = out.text_metrics(names.group("b"))?;
    assert!(m.path().unwrap().tangent().0 < -0.99 && (m.font_size() - 25.).abs() < 1e-6);
    Ok(())
}

#[test]
fn nested_carrier_reuses_or_inherits_its_independent_axis() -> Result<()> {
    let host = || {
        Plot::line(numbers("x", [0., 1.]), numbers("y", [0., 1.]))
            .x_limits(0., 1.)
            .y_limits(0., 1.)
    };
    let axis = || SecondaryAxis::independent(AxisSide::Top).limits(10., 20.);
    let source = host()
        .secondary_axis(axis()?.reversed(true)?)?
        .overlay_with(
            Plot::line_path(numbers("x", [10., 20.]), numbers("y", [0.5, 0.5])),
            Overlay::default().x_axis(AxisSide::Top).name("river"),
        )?;
    let river = source.element_ref("river")?;
    let source = source.add_named(
        Element::pathtext(&river, "I").align(PathAlign::Center),
        "name",
    )?;
    for (target, sign) in [(host(), -1.), (host().secondary_axis(axis()?)?, 1.)] {
        let plot = target.overlay(source.clone())?;
        let label = plot.element_ref("name")?;
        let road = plot.element_ref(line(&plot.element_ref("river")?))?;
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        let m = out.text_metrics(&label)?;
        let path = m.path().unwrap();
        let area = out
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?;
        assert!(
            (path.length() - area.width()).abs() < 0.003 && path.tangent().0 * sign > 0.99,
            "{path:?}"
        );
        assert!(frame
            .hit_test((area.left() + area.width() * 0.25, path.page_samples()[1].1))?
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&road)));
    }
    Ok(())
}

#[test]
fn selected_native_edit_follows_the_carrier_only_in_the_target_facet() -> Result<()> {
    let panels = || -> Result<_> {
        Ok(Plot::line(
            numbers("x", [0., 1., 0., 1.]),
            numbers("y", [0., 0., 1., 1.]),
        )
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .facet(FacetSpec::column(CategoryValues::new(
            "panel",
            ["a", "a", "b", "b"],
        )?)))
    };
    let source = panels()?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .reversed(true)?,
        )?
        .add_named(
            Element::path(Path2D::from_points([(0., 0.5), (10., 0.5)], false)?),
            "river",
        )?;
    let river = source.element_ref("river")?;
    let local = source.element_ref(
        ElementQuery::root()
            .name("river")
            .panel(PanelPath::root().facet("b")),
    )?;
    let local = source.element_ref(ElementQuery::children(&local))?;
    let source = source
        .edit_elements(
            [local],
            [ElementEdit::transform(Transform2D::blend(
                Transform2D::data().x_axis(AxisSide::Top.into()),
                Transform2D::data(),
            )?)],
        )?
        .add_named(Element::pathtext(river, "B"), "name")?;
    let plot = panels()?.overlay_with(source, Overlay::facet("a").source_view("b"))?;
    let label = plot.element_ref("name")?;
    let output = plot.render()?;
    let a = PanelPath::root().facet("a");
    let metrics = output.text_metrics_in(&a, &label)?;
    let path = metrics.path().unwrap();
    let width = output
        .layout_report()?
        .rect(&RectRef::plot_area(a))?
        .width();
    assert!((path.length() - width).abs() < 0.003 && path.tangent().0 < -0.99);
    assert!(output
        .text_metrics_in(&PanelPath::root().facet("b"), &label)
        .is_err());
    Ok(())
}
