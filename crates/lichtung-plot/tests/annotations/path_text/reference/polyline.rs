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
            label.part(1),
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
        assert!(distance(&ink, p.page_samples()[1]) <= 0.15);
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
fn only_an_unkeyed_leaf_can_bind_and_rebind_within_an_ambiguous_layer() -> Result<()> {
    let route = Element::line_xy([0., 1.], [0., 1.])?;
    let keys = CategoryValues::new("group", ["a", "a"])?;
    for layer in [
        Layer::new([route.clone()]).group(keys.clone())?,
        Layer::new([route.clone()]).hue(keys)?,
    ] {
        let plot = Plot::drawing().add_named(layer, "roads")?;
        let root = plot.element_ref("roads")?;
        for r in [
            root.clone(),
            plot.element_ref(ElementQuery::children(&root))?,
            root.group("a"),
        ] {
            assert!(plot.clone().pathtext(r, "bad").is_err());
        }
    }
    let panels = CategoryValues::new("site", ["a", "b"])?;
    let x = NumericValues::new("x", [0., 1.]);
    let y = NumericValues::new("y", [0., 1.]);
    let split = Plot::line(x.clone(), y.clone())
        .facet(FacetSpec::column(panels.clone()))
        .add_with(
            Layer::new([Element::line()]).x(x)?.y(y)?,
            Overlay::split(panels).name("split"),
        )?;
    let line = split.element_ref("split")?;
    assert!(split.pathtext(line, "bad").is_err());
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
