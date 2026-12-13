//! A label references one installation, not the plot it was made from.
use super::{check_carrier, line, numbers};
use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, AxisSide, SecondaryAxis, Transform2D},
    elements::{ElementEdit, ElementQuery, LayerOrder, LayerSlot, Overlay},
    layout::{FacetSpec, PanelPath, RectRef},
    output::Format,
    text::PathAlign,
    Canvas, CategoryValues, Element, Plot, Result,
};

#[test]
fn installed_line_uses_its_effective_breaks_before_and_after_reordering() -> Result<()> {
    let src = Plot::line(numbers("x", [10., 0.]), numbers("y", [0.4, 0.4]))
        .group(CategoryValues::new("route", ["a", "a"])?);
    let original = src.element_ref(LayerSlot::Primary)?;
    let plot = Plot::line(numbers("x", [0., 1.]), numbers("y", [0.7, 0.7]))
        .group(CategoryValues::new("route", ["a", "a"])?)
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .reversed(true)?
                .breaks([AxisInterval::open(4., 6.)?])?,
        )?
        .overlay_with(src, Overlay::default().x_axis(AxisSide::Top).name("road"))?;
    let road = plot.element_ref("road")?;
    let selected = plot.element_ref(line(&road))?.group("a");
    assert!(plot
        .clone()
        .pathtext(original.group("a"), "foreign")
        .is_err());
    let snapshot = plot.read_element(&road)?;
    let fork = plot.clone().replace_element(&road, snapshot.clone())?;
    let base = plot.clone();
    let plot = plot.add_with(
        Element::pathtext(road.group("a"), "N")
            .part(1)
            .align(PathAlign::Center),
        Overlay::default().name("name").order(LayerOrder::Below),
    )?;
    let name = plot.element_ref("name")?;
    let leaf = plot.element_ref(ElementQuery::children(&name))?;
    let label = plot.read_element(&leaf)?;
    check_carrier(label.get_element().unwrap(), &selected);
    assert!(fork.add(label).is_err());
    assert!(plot.clone().replace_element(&road, snapshot).is_err());
    let err = plot
        .clone()
        .remove_elements([road.clone()])
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("road") && err.contains("pathtext"), "{err}");
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&name)?;
    let path = m.path().unwrap();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let retained = area.width() * 0.96 / 2.;
    assert!((path.length() - retained).abs() < 0.003, "{path:?}");
    assert!(path.tangent().0 < -0.999);
    let at = path.page_samples()[1];
    assert!((at.0 - area.left() - retained / 2.).abs() < 0.003);
    assert!(frame
        .hit_test(at)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&selected)));
    check_broken_gap(base, &road, &selected, at, area.width())?;
    let moved = plot
        .clone()
        .move_elements([road.clone()], LayerOrder::Below)?
        .move_elements([name.clone()], LayerOrder::Above)?;
    assert_eq!(m, moved.render()?.text_metrics(&name)?);
    let ink_hidden = moved
        .clone()
        .edit_elements([selected.clone()], [ElementEdit::visible(false)])?
        .render()?;
    assert_eq!(m, ink_hidden.text_metrics(&name)?);
    assert!(ink_hidden.drawn_element(&selected).is_err());
    let hidden = moved.edit_elements([road.clone()], [ElementEdit::visible(false)])?;
    let err = hidden.render().unwrap_err().to_string();
    assert!(
        err.contains("no prepared route") && err.contains("Added"),
        "{err}"
    );
    plot.remove_elements([name, road])?.render()?;
    Ok(())
}

fn check_broken_gap(
    plot: Plot<lichtung_plot::kind::Line>,
    road: &lichtung_plot::elements::ElementRef,
    selected: &lichtung_plot::elements::ElementRef,
    at: (f64, f64),
    width: f64,
) -> Result<()> {
    let retained = width * 0.96 / 2.;
    let reserving = plot
        .add_with(
            Element::pathtext(road, "N")
                .repeat_groups(true)
                .visible_only(true)
                .part(1)
                .align(PathAlign::Center)
                .gap(13.)?,
            Overlay::default().name("gap").order(LayerOrder::Below),
        )?
        .add(
            Element::pathtext(road.group("a"), "I")
                .align(PathAlign::Center)
                .part(1)
                .gap(1.)?,
        )?;
    let cut = reserving.render_for_picking()?;
    let label = reserving.element_ref("gap")?.group("a");
    let gap = cut.output().text_metrics(&label)?;
    assert_eq!(gap.path().unwrap().source_contour(), 0);
    for (dx, expected) in [(10., false), (30., true), (retained + width * 0.04, true)] {
        assert_eq!(
            cut.hit_test((at.0 + dx, at.1))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(selected)),
            expected
        );
    }
    assert!(!cut.output().drawn_element(selected)?.is_empty());
    // The second original stroke starts on the right after the break.
    // The label interrupts it without resetting its built-in 5/3 cycle.
    let dashed = reserving
        .edit_elements(
            [selected.clone()],
            [
                ElementEdit::line_width(2.)?,
                ElementEdit::line_pattern(Some(lichtung_plot::style::LinePattern::Dashed)),
            ],
        )?
        .render_for_picking()?;
    let tail = ((retained / 2. + 24.) / 8.).ceil() * 8.;
    for (station, expected) in [
        (tail + 2., true),
        (tail + 6.5, false),
        (retained / 2., false),
    ] {
        assert_eq!(
            dashed
                .hit_test((at.0 + retained / 2. - station, at.1))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(selected)),
            expected,
            "station {station}"
        );
    }
    Ok(())
}

#[test]
fn installed_line_path_uses_only_intersecting_source_and_panel_rows() -> Result<()> {
    let host = Plot::line(
        numbers("x", [0., 1., 0., 1.]),
        numbers("y", [1., 1., 1., 1.]),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "panel",
        ["a", "a", "b", "b"],
    )?))
    .size(960, 360)
    .x_limits(0., 1.)
    .y_limits(0., 4.);
    let src = Plot::line_path_grouped(
        numbers("x", [0., 1., 1., 0., 0., 1.]),
        numbers("y", [0.5, 0.5, 2., 2., 3., 3.]),
        CategoryValues::new("track", ["ignored", "ignored", "u", "u", "v", "v"])?,
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "view",
        ["no", "no", "yes", "yes", "yes", "yes"],
    )?));
    let opts = Overlay::split(CategoryValues::new(
        "panel",
        ["a", "a", "a", "a", "b", "b"],
    )?)
    .source_view("yes")
    .name("road");
    let plot = host.clone().overlay_with(src.clone(), opts.clone())?;
    let road = plot.element_ref("road")?;
    let plot = plot
        .add_named(Element::pathtext(&road, "N").repeat_groups(true), "names")?
        .add_named(Element::pathtext(&road, "N"), "one")?;
    let names = plot.element_ref("names")?;
    let one = plot.element_ref("one")?;
    let out = plot.render()?;
    for (panel, key, sign) in [("a", "u", -1.), ("b", "v", 1.)] {
        let path = PanelPath::root().facet(panel);
        let m = out.text_metrics_in(&path, &one)?;
        assert_eq!(m, out.text_metrics(names.group(key))?);
        assert!(m.path().unwrap().tangent().0 * sign > 0.999);
    }
    assert!(out.text_metrics(names.group("ignored")).is_err());
    let err = plot
        .pathtext(road.group("u"), "bad")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("no route") && err.contains("panel"), "{err}");
    // Panel b is either filtered empty or excluded by the carrier's target.
    for options in [
        opts.source_view("no"),
        Overlay::facet("a").source_view("no").name("road"),
    ] {
        let targeted = host.clone().overlay_with(src.clone(), options)?;
        let road = targeted.element_ref("road")?;
        let err = targeted
            .clone()
            .add(Element::pathtext(&road, "bad").repeat_groups(true))?
            .render()
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("no prepared route") && err.contains("panel"),
            "{err}"
        );
        targeted
            .add_with(Element::pathtext(&road, "N"), Overlay::facet("a"))?
            .render()?;
    }
    Ok(())
}

#[test]
fn repeated_labels_and_line_edits_stay_with_the_installed_leaf_and_placement() -> Result<()> {
    let src = Plot::line(
        numbers("x", [0., 1., 0., 1.]),
        numbers("y", [1., 1., 2., 2.]),
    )
    .group(CategoryValues::new("stream", ["a", "a", "b", "b"])?);
    let plot = Plot::line(numbers("x", [0., 1.]), numbers("y", [3., 3.]))
        .group(CategoryValues::new("route", ["a", "a"])?)
        .x_limits(0., 1.)
        .y_limits(0., 4.)
        .overlay(src.clone())?
        .overlay(src)?;
    let road = plot.element_ref(LayerSlot::Added(0))?;
    let other = plot.element_ref(LayerSlot::Added(1))?;
    let plot = plot
        .add_named(Element::pathtext(&road, "I").repeat_groups(true), "names")?
        .add_named(Element::pathtext(other.group("a"), "I"), "second")?;
    let names = plot.element_ref("names")?;
    assert_eq!(
        plot.element_info(&names)?.group_keys(),
        plot.element_info(&road)?.group_keys()
    );
    let plot = plot
        .edit_elements([names.group("b")], [ElementEdit::visible(false)])?
        .group(CategoryValues::new("changed", ["a", "a"])?);
    let canvas = Canvas::grid(1, 2)?
        .size(1200, 370)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let refs = |col| -> Result<_> {
        let q = ElementQuery::root().panel((0, col).into());
        let layer = canvas.element_ref(q.clone().slot(LayerSlot::Added(0)))?;
        let leaf = canvas.element_ref(line(&layer))?;
        let label = canvas.element_ref(ElementQuery::children(
            &canvas.element_ref(q.clone().name("names"))?,
        ))?;
        check_carrier(canvas.read_element(&label)?.get_element().unwrap(), &leaf);
        Ok((leaf, label, canvas.element_ref(q.name("second"))?))
    };
    let (left, label, second) = refs(0)?;
    let (right, neighbor, _) = refs(1)?;
    assert!(canvas
        .clone()
        .replace_element(&label, Element::pathtext(right, "bad"))
        .is_err());
    let selected = left.group("a");
    let target = label.group("a");
    let frame = canvas
        .edit_elements(
            [selected.clone()],
            [ElementEdit::transform(
                Transform2D::figure_px().after(Affine2D::translate(0., 19.)?),
            )],
        )?
        .render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&target)?;
    assert!(out.text_metrics(label.group("b"))?.is_hidden());
    let at = m.path().unwrap().page_samples()[1];
    for r in [second, neighbor.group("a")] {
        assert!(
            (at.1 - out.text_metrics(r)?.path().unwrap().page_samples()[1].1 - 19.).abs() < 1e-6
        );
    }
    assert!(frame
        .hit_test(at)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&selected)));
    let ink = m.visible_bounds().unwrap();
    let mid = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
    assert!(frame
        .hit_test(mid)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&target)));
    let frozen = out.drawn_element(&target)?;
    let svg = Plot::drawing()
        .size(1200, 370)
        .add(frozen)?
        .render()?
        .encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert_eq!(text.matches(">I</text>").count(), 1);
    assert!(!text.contains("<polyline "));
    Ok(())
}
