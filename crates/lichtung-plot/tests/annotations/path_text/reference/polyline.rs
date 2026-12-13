//! Native lines connect ordered source vertices, not projected screen points.
use super::super::ink::{distance, stroke};
use super::{carrier, child};
use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisScale, AxisSide, SecondaryAxis, Transform2D, UnitTransform,
    },
    elements::{
        ElementEdit, ElementQuery, ElementRole, GuideRangeEffect, Layer, LayerOrder, Overlay,
    },
    layout::{FacetSpec, PanelPath, RectRef},
    text::PathAlign,
    Canvas, CategoryValues, Element, NumericValues, Plot, Result,
};

#[test]
fn inline_line_uses_the_source_log_curve_and_continuous_break_edges() -> Result<()> {
    let line = Element::line_xy([100., 1., f64::NAN, 1., 100.], [1., 0., 0., 0.8, 0.8])?;
    let base = Plot::drawing()
        .size(460, 300)
        .x_limits(1., 100.)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Log10)
        .add_named(line, "road")?;
    let road = base.element_ref("road")?;
    let leaf = base.element_ref(ElementQuery::children(&road))?;
    let label = Element::pathtext(&leaf, "I")
        .align(PathAlign::Center)
        .upright(false);
    let plot = base.clone().add_named(label.clone(), "label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let page = |x: f64| {
        (
            area.left() + area.width() * x.log10() / 2.,
            area.top() + area.height() * (100. - x) / 99.,
        )
    };
    let ink = stroke(out)?;
    assert_eq!(ink, stroke(&base.render()?)?);
    let m = out.text_metrics(plot.element_ref("label")?)?;
    let p = m.path().unwrap();
    let mid = p.page_samples()[1];
    assert!(p.tangent().0 < 0. && p.length() > area.width().hypot(area.height()) + 10.);
    assert!(distance(&ink, mid) <= 0.15 && distance(&ink, page(10.)) <= 0.15);
    assert!(frame
        .hit_test(page(10.))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)));

    let plot = base
        .x_breaks([AxisInterval::open(5., 20.)?])?
        .add_with(
            label.part(1).gap(6.)?,
            Overlay::default().name("early").order(LayerOrder::Below),
        )?
        .add_named(
            Element::pathtext(&road, "I")
                .part(3)
                .align(PathAlign::Center),
            "late",
        )?;
    let out = plot.render()?;
    let ink = stroke(&out)?;
    for (name, contour) in [("early", 0), ("late", 1)] {
        let m = out.text_metrics(plot.element_ref(name)?)?;
        let p = m.path().unwrap();
        assert_eq!(p.source_contour(), contour);
        let d = distance(&ink, p.page_samples()[1]);
        if name == "early" {
            assert!(d > 6.);
        } else {
            assert!(d <= 0.15);
        }
    }
    let left = area.left() + area.width() * 0.48;
    assert!(distance(&ink, (left, page(5.).1)) <= 0.15);
    assert!(distance(&ink, (left + area.width() * 0.02, page(10.).1)) > 1.);
    Ok(())
}

#[test]
fn bound_line_retains_row_order_missing_runs_and_live_group_ownership() -> Result<()> {
    let group = Element::group([Element::line()])
        .transform(Transform2D::data().x_axis(AxisSide::Top.into()));
    let layer = Layer::new([group])
        .x(NumericValues::new("x", [0., 30., 0., 90., 20., 40.]))?
        .y(NumericValues::nullable(
            "y",
            [Some(0.2), Some(0.2), None, Some(0.7), Some(0.7), Some(0.7)],
        ))?;
    let source = Plot::drawing()
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 100.)?
                .visible(false),
        )?
        .add_named(layer, "river")?;
    let river = source.element_ref("river")?;
    let group = source.element_ref(ElementQuery::children(&river))?;
    let leaf = source.element_ref(ElementQuery::children(&group))?;
    let source = source.add_with(
        Element::pathtext(&river, "I")
            .part(1)
            .align(PathAlign::Center)
            .upright(false),
        Overlay::default().name("name").order(LayerOrder::Below),
    )?;
    assert!(source.clone().remove_elements([group]).is_err());
    assert!(source
        .clone()
        .replace_element(&leaf, Element::line())
        .is_err());
    let host = Plot::drawing()
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .overlay(source)?;
    let canvas = Canvas::grid(1, 2)?
        .size(960, 360)
        .panel(0, 0, &host)?
        .panel(0, 1, &host)?;
    let label = child(&canvas, 0, "name")?;
    let road = canvas.element_ref(ElementQuery::children(&child(&canvas, 0, "river")?))?;
    assert_eq!(carrier(&canvas, &label)?, road);
    let other = child(&canvas, 1, "name")?;
    let before = canvas.render()?;
    let moved = canvas.edit_elements(
        [road.clone()],
        [ElementEdit::transform(
            Transform2D::data()
                .x_axis(AxisSide::Top.into())
                .after(Affine2D::translate(0., 19.)?),
        )],
    )?;
    let frame = moved.render_for_picking()?;
    let out = frame.output();
    assert_eq!(out.text_metrics(&other)?, before.text_metrics(&other)?);
    let m = out.text_metrics(&label)?;
    let p = m.path().unwrap();
    let area = out.layout_report()?.rect(&RectRef::plot_area((0, 0)))?;
    assert_eq!((p.part(), p.source_contour()), (1, 1));
    assert!((p.length() - area.width() * 0.9).abs() < 1e-6 && p.tangent().0 < 0.);
    let mid = p.page_samples()[1];
    assert!((mid.0 - area.left() - area.width() * 0.45).abs() < 1e-6);
    assert!(
        (mid.1 - before.text_metrics(&label)?.path().unwrap().page_samples()[1].1 - 19.).abs()
            < 1e-6
    );
    assert!(frame
        .hit_test(mid)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)));
    Ok(())
}

#[test]
fn leaf_binding_requires_coordinates_and_disambiguation() -> Result<()> {
    let incomplete = Plot::drawing().add_named(
        Layer::new([Element::line()]).x(NumericValues::new("x", [0., 1.]))?,
        "missing",
    )?;
    let missing = incomplete.element_ref("missing")?;
    assert!(incomplete.pathtext(missing, "bad").is_err());

    let pair = Layer::new([Element::line(), Element::line_xy([10., 170.], [100.; 2])?])
        .x(NumericValues::new("x", [20., 100.]))?
        .y(NumericValues::new("y", [50.; 2]))?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0., 200.)
        .y_limits(0., 150.)
        .add_named(pair, "pair")?;
    let layer = plot.element_ref("pair")?;
    let lines = plot.elements(ElementQuery::children(&layer).role(ElementRole::Line))?;
    assert!(plot.clone().pathtext(layer, "ambiguous").is_err());
    assert!(plot
        .clone()
        .add(Element::pathtext(&lines[0], "bad").repeat_groups(true))
        .is_err());
    let label = |i: usize| Element::pathtext(&lines[i], "I").align(PathAlign::Center);
    let plot = plot
        .add_named(label(0), "first")?
        .add_named(label(1), "second")?;
    let first = plot.element_ref("first")?;
    let second = plot.element_ref("second")?;
    let original = plot.render()?;
    assert_eq!(
        original
            .text_metrics(&first)?
            .path()
            .unwrap()
            .page_samples()[1],
        (60., 50.)
    );
    assert_eq!(
        original
            .text_metrics(&second)?
            .path()
            .unwrap()
            .page_samples()[1],
        (90., 100.)
    );
    let old = plot.element_ref(ElementQuery::children(&first))?;
    let snapshot = plot.read_element(&old)?;
    let rebound = plot
        .replace_element(&old, label(1))?
        .remove_elements([lines[0].clone()])?;
    assert!(rebound.clone().add(snapshot).is_err());
    assert_eq!(
        rebound.render()?.text_metrics(first)?,
        original.text_metrics(second)?
    );
    Ok(())
}

#[test]
fn log_pole_needs_visible_travel_and_unbounded_callbacks_remain_ink_only() -> Result<()> {
    let plot = Plot::drawing()
        .size(400, 250)
        .x_limits(1., 100.)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Log10)
        .add_named(
            Element::line_xy([-1., 100.], [0.5; 2])?.range_effect(GuideRangeEffect::Exclude),
            "line",
        )?;
    let line = plot.element_ref("line")?;
    let err = plot
        .clone()
        .pathtext(&line, "I")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("unbounded"), "{err}");
    let plot = plot.add_named(Element::pathtext(line, "I").visible_only(true), "visible")?;
    let out = plot.render()?;
    let m = out.text_metrics(plot.element_ref("visible")?)?;
    assert!((m.path().unwrap().length() - 400.).abs() < 1e-6);
    let plot = Plot::drawing()
        .x_limits(0., 1.)
        .y_limits(1., 4.)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::function(Ok, Ok))?
                .visible(false),
        )?
        .add_named(
            Element::line_xy([0., 1.], [1., 4.])?
                .transform(Transform2D::data().y_axis(AxisSide::Right.into())),
            "line",
        )?;
    let line = plot.element_ref("line")?;
    assert!(!plot.render()?.drawn_element(&line)?.is_empty());
    let err = plot
        .pathtext(line, "bad")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Function inverse has no derivative bounds"),
        "{err}"
    );
    Ok(())
}

#[test]
fn native_connection_groups_own_ink_and_edits_without_absorbing_row_marks() -> Result<()> {
    use lichtung_plot::data::{GroupDimension, GroupKey};
    let layer = Layer::new([Element::line()])
        .x(NumericValues::new(
            "x",
            [0., 20., 20., 20., 180., 180., 180.],
        ))?
        .y(NumericValues::nullable(
            "y",
            [
                None,
                Some(40.),
                Some(80.),
                Some(120.),
                Some(40.),
                Some(80.),
                Some(120.),
            ],
        ))?
        .group(CategoryValues::nullable(
            "road",
            [
                Some("b"),
                Some("a"),
                Some("b"),
                None,
                Some("a"),
                Some("b"),
                None,
            ],
        )?)?
        .hue(CategoryValues::new(
            "paint",
            ["blue", "red", "red", "red", "blue", "blue", "red"],
        )?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing()
        .size(200, 160)
        .x_limits(0., 200.)
        .y_limits(0., 160.)
        .add_named(layer, "road")?;
    let root = plot.element_ref("road")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let red = GroupKey::tuple(["red".into(), "a".into()]);
    for r in [&root, &leaf] {
        let info = plot.element_info(r)?;
        assert_eq!(info.group_dimensions(), &[GroupDimension::Group.into()]);
        assert_eq!(
            info.group_keys(),
            &[GroupKey::from("b"), GroupKey::from("a")]
        );
        assert!(plot.element_info(&r.group(red.clone())).is_err());
        assert!(plot.element_info(&r.row_slot(1)).is_err());
        assert!(plot
            .clone()
            .edit_elements([r.group("a")], [ElementEdit::opacity(0.5)?])
            .is_err());
    }
    let edited = plot
        .edit_elements([root.group("b")], [ElementEdit::line_width(10.)?])?
        .edit_elements([leaf.group("a")], [ElementEdit::visible(false)])?;
    let frame = edited.render_for_picking()?;
    let out = frame.output();
    for r in [&root, &leaf] {
        assert!(out.drawn_element(&r.group("a")).is_err());
        assert!((out.drawn_element(&r.group("b"))?.height() - 10.).abs() < 1e-6);
    }
    for (y, expected) in [(80., leaf.group("b")), (120., leaf.clone())] {
        assert!(frame
            .hit_test((100., y))?
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&expected)));
    }
    let mixed =
        edited.replace_element(&leaf, Element::group([Element::point(), Element::line()]))?;
    let group = mixed.element_ref(ElementQuery::children(&root))?;
    let get = |role| mixed.element_ref(ElementQuery::children(&group).role(role));
    let line = get(ElementRole::Line)?;
    let point = get(ElementRole::Point)?;
    assert!(mixed.element_info(&root.group("b")).is_err());
    assert!(mixed.element_info(&point.group("a")).is_err());
    assert!(mixed.element_info(&line.group(red.clone())).is_err());
    let selected = mixed.element_ref("road")?.group(red.clone());
    let before = mixed.render()?;
    assert!(before.drawn_element(&selected)?.width() < 20.);
    assert!(before.drawn_element(&line.group("b"))?.height() < 10.);
    let after = mixed
        .edit_elements([selected], [ElementEdit::visible(false)])?
        .render()?;
    assert!(after.drawn_element(&point.group(red)).is_err());
    assert!(after.drawn_element(&line.group("a"))?.width() >= 160.);
    Ok(())
}

fn interleaved_roads() -> Result<Layer> {
    Layer::new([Element::group([Element::line()])])
        .x(NumericValues::new(
            "x",
            [0., 0., 1., 1., 0., 0., 1., 0., 0., 1.],
        ))?
        .y(NumericValues::nullable(
            "y",
            [
                Some(1.),
                Some(2.),
                Some(1.),
                Some(2.),
                None,
                None,
                Some(3.),
                Some(4.),
                Some(3.),
                Some(4.),
            ],
        ))?
        .group(CategoryValues::new(
            "route",
            ["u", "v", "u", "v", "u", "v", "u", "v", "u", "v"],
        )?)?
        .hue(CategoryValues::new(
            "paint",
            [
                "red", "red", "blue", "blue", "blue", "blue", "red", "red", "blue", "blue",
            ],
        )?)
}

#[test]
fn original_groups_repeat_local_contours_through_overlay_and_canvas() -> Result<()> {
    use lichtung_plot::data::GroupKey;
    let layer = interleaved_roads()?;
    let base = || Plot::drawing().x_limits(0., 1.).y_limits(0., 5.);
    let plot = base().add_named(layer, "roads")?;
    let roads = plot.element_ref("roads")?;
    let branch = plot.element_ref(ElementQuery::children(&roads))?;
    let road = plot.element_ref(ElementQuery::children(&branch))?;
    for bad in [
        road.group("red"),
        roads.group(GroupKey::tuple(["blue".into(), "u".into()])),
        road.row_slot(0),
    ] {
        assert!(plot.clone().pathtext(bad, "bad").is_err());
    }
    assert!(plot
        .clone()
        .add(Element::pathtext(road.group("u"), "bad").repeat_groups(true))
        .is_err());
    let err = plot
        .clone()
        .pathtext(&roads, "amb")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("ambiguous") && err.contains("2 routes"),
        "{err}"
    );
    let label = |r| {
        Element::pathtext(r, "I")
            .part(1)
            .align(PathAlign::Center)
            .upright(false)
    };
    let plot = plot
        .add_with(
            Element::group([label(road.clone()).repeat_groups(true).into()]),
            Overlay::default().order(LayerOrder::Below).name("names"),
        )?
        .add_named(label(roads.group("u")), "one")?;
    let names = plot.element_ref("names")?;
    let plot = plot
        .edit_elements([names.group("u")], [ElementEdit::font_size(24.)?])?
        .edit_elements([road.group("u")], [ElementEdit::visible(false)])?;
    let canvas = Canvas::grid(1, 1)?
        .size(550, 360)
        .panel(0, 0, &base().overlay(plot)?)?;
    let name = canvas.element_ref(ElementQuery::children(&child(&canvas, 0, "names")?))?;
    let leaf = canvas.element_ref(ElementQuery::children(&child(&canvas, 0, "roads")?))?;
    let one = child(&canvas, 0, "one")?;
    assert_eq!(carrier(&canvas, &one)?, leaf.group("u"));
    assert_eq!(carrier(&canvas, &name)?, leaf);
    assert_eq!(
        canvas.element_info(&name)?.group_keys(),
        canvas.element_info(&leaf)?.group_keys()
    );
    let frame = canvas.render_for_picking()?;
    let out = frame.output();
    let u = out.text_metrics(name.group("u"))?;
    let v = out.text_metrics(name.group("v"))?;
    assert!((u.font_size() - 24.).abs() < 1e-6);
    let path = u.path().unwrap();
    assert_eq!(path.source_contour(), 1);
    assert!(path.tangent().0 < 0. && v.path().unwrap().tangent().0 > 0.);
    assert_eq!(
        path.page_samples()[1],
        out.text_metrics(&one)?.path().unwrap().page_samples()[1]
    );
    assert!(out.drawn_element(&leaf.group("u")).is_err());
    assert!(!out.drawn_element(&name.group("v"))?.is_empty());
    let bounds = v.visible_bounds().unwrap();
    let center = (
        bounds.left() + bounds.width() / 2.,
        bounds.top() + bounds.height() / 2.,
    );
    assert!(frame
        .hit_test(center)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&name.group("v"))));
    Ok(())
}

#[test]
fn inline_hue_routes_use_the_original_split_rows_for_ink_labels_and_hidden_keys() -> Result<()> {
    use lichtung_plot::data::GroupDimension;
    let cells = CategoryValues::new("site", ["a", "a", "b", "b"])?;
    let both = Some("both");
    let only = Some("only");
    let plot = Plot::line(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("y", [0.; 4]),
    )
    .size(900, 340)
    .x_limits(0., 1.)
    .y_limits(0., 4.)
    .facet(FacetSpec::column(cells))
    .add_with(
        Layer::new([Element::line_xy(
            [0., 1., 1., 0., 0., 1., 0., 1.],
            [1., 2., 1., 2., 3., 3., 3.5, 3.5],
        )?])
        .hue(CategoryValues::nullable(
            "key",
            [both, both, both, both, only, only, None, None],
        )?)?,
        Overlay::split(CategoryValues::new(
            "site",
            ["a", "b", "a", "b", "a", "a", "a", "a"],
        )?)
        .name("roads"),
    )?;
    let r = plot.element_ref("roads")?;
    assert_eq!(
        plot.element_info(&r)?.group_dimensions(),
        &[GroupDimension::Hue.into()]
    );
    let missing = plot
        .clone()
        .pathtext(r.group("only"), "bad")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        missing.contains("only") && missing.contains("panel") && missing.contains("no route"),
        "{missing}"
    );
    let label = Element::pathtext(&r, "I")
        .upright(false)
        .align(PathAlign::Center);
    let plot = plot
        .add_named(label.clone().repeat_groups(true).gap(5.)?, "names")?
        .add_with(label.gap(20.)?, Overlay::facet("b").name("b"))?;
    let names = plot.element_ref("names")?;
    let a = PanelPath::root().facet("a");
    let b = PanelPath::root().facet("b");
    let local = plot.element_ref(ElementQuery::root().panel(a.clone()).name("names"))?;
    let plot = plot.edit_elements([local.group("both")], [ElementEdit::font_size(25.)?])?;
    let out = plot.render()?;
    let left = out.text_metrics_in(&a, names.group("both"))?;
    let right = out.text_metrics_in(&b, names.group("both"))?;
    assert!((left.font_size() - 25.).abs() < 1e-6);
    assert!(left.path().unwrap().tangent().0 > 0. && right.path().unwrap().tangent().0 < 0.);
    assert_eq!(
        right.path(),
        out.text_metrics(plot.element_ref("b")?)?.path()
    );
    // In b the single-route shorthand and the repeated label address the
    // same key. Its larger reservation must not reach a.
    for (panel, m, pad) in [(&a, &left, 5.), (&b, &right, 20.)] {
        let path = m.path().unwrap();
        let (lo, hi) = path.interval();
        let frozen = out.drawn_element_in(panel, &r.group("both"))?;
        let ink = stroke(&Plot::drawing().size(900, 340).add(frozen)?.render()?)?;
        assert!(
            (distance(&ink, path.page_samples()[1]) - (hi - lo) / 2. - pad).abs() < 1e-5,
            "{panel:?} {ink:?}"
        );
    }
    assert!(out.text_metrics_in(&b, names.group("only")).is_err());
    assert!(out.drawn_element_in(&b, &r.group("only")).is_err());
    let local_road = plot.element_ref(ElementQuery::root().panel(a.clone()).name("roads"))?;
    assert!(out.drawn_element_in(&b, &local_road.group("both")).is_err());
    let installed = Plot::line(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 4.]),
    )
    .x_limits(0., 1.)
    .y_limits(0., 4.)
    .overlay_with(plot.clone(), Overlay::default().source_view("b"))?;
    let names_view = installed.element_ref("names")?;
    let view = installed.render()?;
    let retained = view.text_metrics(names_view.group("both"))?;
    assert!(retained.path().unwrap().tangent().0 < 0.);
    assert!(view.text_metrics(names_view.group("only")).is_err());
    assert!(view
        .drawn_element(&installed.element_ref("roads")?.group("only"))
        .is_err());
    let hidden = plot
        .edit_elements([names.clone()], [ElementEdit::visible(false)])?
        .render()?;
    assert!(hidden.text_metrics_in(&a, names.group("only"))?.is_hidden());
    assert!(hidden.text_metrics_in(&b, names.group("only")).is_err());
    Ok(())
}

#[test]
fn split_grid_diagnoses_a_present_short_group_and_a_missing_local_part() -> Result<()> {
    use lichtung_plot::layout::FacetCell;
    let rows = CategoryValues::new("row", ["a", "a", "b", "b"])?;
    let cols = CategoryValues::new("col", ["x", "y", "x", "y"])?;
    let plot = Plot::line(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("y", [0.; 4]),
    )
    .x_limits(0., 1.)
    .y_limits(0., 2.)
    .size(800, 620)
    .facet(FacetSpec::grid(rows, cols)?)
    .add_with(
        Layer::new([Element::line_xy([0., 1., 0., 1., 0., 1., 0.], [1.; 7])?])
            .group(CategoryValues::new("route", ["road"; 7])?)?,
        Overlay::split_grid(
            CategoryValues::new("row", ["a", "a", "a", "a", "b", "b", "b"])?,
            CategoryValues::new("col", ["x", "x", "y", "y", "x", "x", "y"])?,
        )
        .name("roads"),
    )?;
    let root = plot.element_ref("roads")?;
    let each = Element::pathtext(&root, "I").repeat_groups(true).gap(3.)?;
    for (label, cell, reason) in [
        (
            each.clone(),
            FacetCell::grid("b", "y"),
            "no retained segments",
        ),
        (each.clone().part(1), FacetCell::grid("a", "x"), "part 1"),
    ] {
        let err = plot
            .clone()
            .add_with(label, Overlay::facet(cell))?
            .render()
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("road") && err.contains("panel") && err.contains(reason),
            "{err}"
        );
    }
    let plot = plot.add_with(
        each,
        Overlay::facet(FacetCell::grid("a", "y")).name("names"),
    )?;
    let names = plot.element_ref("names")?;
    assert!(plot
        .render()?
        .text_metrics(names.group("road"))?
        .path()
        .is_some());
    Ok(())
}

#[test]
fn repeated_gaps_share_only_the_selected_connection_and_its_actual_advance() -> Result<()> {
    use lichtung_plot::scales::AlphaEncoding;
    let base = || {
        Plot::drawing()
            .size(500, 300)
            .x_limits(0., 1.)
            .y_limits(0., 5.)
    };
    let plot = base().add_named(interleaved_roads()?, "roads")?;
    let roads = plot.element_ref("roads")?;
    let branch = plot.element_ref(ElementQuery::children(&roads))?;
    let line = plot.element_ref(ElementQuery::children(&branch))?;
    let each = Element::pathtext(&line, "I")
        .part(1)
        .repeat_groups(true)
        .align(PathAlign::Center)
        .visible_only(true)
        .normal_offset(8.)?;
    let one = Element::pathtext(roads.group("u"), " ")
        .part(1)
        .at(100.)?
        .align(PathAlign::Center);
    let build = |one, each| -> Result<_> {
        let plot = plot.clone().add_named(one, "one")?.add_with(
            each,
            Overlay::default().order(LayerOrder::Below).name("names"),
        )?;
        let names = plot.element_ref("names")?;
        plot.edit_elements(
            [names.group("u")],
            [ElementEdit::text("W W"), ElementEdit::font_size(26.)?],
        )
    };
    let plain = build(one.clone(), each.clone())?;
    let original = plain.render()?;
    let plot = build(one.gap(12.)?, each.gap(5.)?)?;
    let names = plot.element_ref("names")?;
    let label = plot.element_ref(ElementQuery::children(&names))?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let frozen = |out: &lichtung_plot::Output, key: &str| -> Result<_> {
        stroke(&base().add(out.drawn_element(&line.group(key))?)?.render()?)
    };
    for (key, y, first) in [("u", 120., 240.), ("v", 60., 180.)] {
        let metrics = out.text_metrics(label.group(key))?;
        assert_eq!(
            metrics,
            original.text_metrics(plain.element_ref("names")?.group(key))?
        );
        let path = metrics.path().unwrap();
        let (a, b) = path.interval();
        assert_eq!(path.source_contour(), 1);
        let ink = frozen(out, key)?;
        assert!(
            (distance(&ink, (250., y)) - (b - a) / 2. - 5.).abs() < 1e-5,
            "{key}: {ink:?}"
        );
        assert!(distance(&ink, (250., first)) < 1e-6);
        assert_eq!(distance(&ink, (400., y)) > 12., key == "u");
        assert!(frame
            .hit_test((160., y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&line.group(key))));
    }
    assert!((out.text_metrics(names.group("u"))?.font_size() - 26.).abs() < 1e-6);
    let v = out.text_metrics(names.group("v"))?;
    let rect = v.visible_bounds().unwrap();
    let center = (
        rect.left() + rect.width() / 2.,
        rect.top() + rect.height() / 2.,
    );
    assert!(frame
        .hit_test(center)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&label.group("v"))));
    assert!(!out.drawn_element(&names.group("v"))?.is_empty());
    let edited = plot
        .edit_elements([label.group("u")], [ElementEdit::visible(false)])?
        .edit_elements(
            [names.group("v")],
            [ElementEdit::text_alpha(Some(AlphaEncoding::fixed(0.)?))],
        )?
        .render()?;
    assert!(edited.text_metrics(names.group("u"))?.is_hidden());
    assert_eq!(edited.text_metrics(names.group("v"))?.path(), v.path());
    assert!(distance(&frozen(&edited, "u")?, (250., 120.)) < 1e-6);
    assert!(distance(&frozen(&edited, "u")?, (400., 120.)) > 12.);
    assert_eq!(frozen(&edited, "v")?, frozen(&original, "v")?);
    Ok(())
}
