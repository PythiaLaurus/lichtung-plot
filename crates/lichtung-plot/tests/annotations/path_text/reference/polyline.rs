//! Native lines connect ordered source vertices, not projected screen points.
use super::super::ink::{distance, stroke};
use lichtung_plot::{
    coordinates::{AxisScale, Transform2D},
    elements::{ElementEdit, ElementQuery, ElementRole, Layer, LayerOrder, Overlay},
    layout::{FacetSpec, PanelPath, RectRef},
    text::PathAlign,
    CategoryValues, Element, NumericValues, Plot, Result,
};

#[test]
fn inline_line_follows_the_source_log_curve_instead_of_a_screen_chord() -> Result<()> {
    let line = Element::line_xy([100., 1.], [1., 0.])?;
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
    let plot = base.add_named(label, "label")?;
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
    let m = out.text_metrics(plot.element_ref("label")?)?;
    let p = m.path().unwrap();
    let mid = p.page_samples()[1];
    assert!(p.tangent().0 < 0. && p.length() > area.width().hypot(area.height()) + 10.);
    assert!(distance(&ink, mid) <= 0.15 && distance(&ink, page(10.)) <= 0.15);
    assert!(frame
        .hit_test(page(10.))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)));

    Ok(())
}

#[test]
fn native_connection_groups_own_ink_and_edits_without_absorbing_row_marks() -> Result<()> {
    use lichtung_plot::data::GroupKey;
    let layer = Layer::new([Element::line()])
        .x(NumericValues::new("x", [20., 20., 20., 180., 180., 180.]))?
        .y(NumericValues::new("y", [40., 80., 120., 40., 80., 120.]))?
        .group(CategoryValues::nullable(
            "road",
            [Some("a"), Some("b"), None, Some("a"), Some("b"), None],
        )?)?
        .hue(CategoryValues::new(
            "paint",
            ["red", "red", "red", "blue", "blue", "red"],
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
    let edited = plot
        .edit_elements([root.group("b")], [ElementEdit::line_width(10.)?])?
        .edit_elements([leaf.group("a")], [ElementEdit::visible(false)])?;
    let frame = edited.render_for_picking()?;
    let out = frame.output();
    assert!(out.drawn_element(&leaf.group("a")).is_err());
    assert!((out.drawn_element(&root.group("b"))?.height() - 10.).abs() < 1e-6);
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
    let selected = mixed.element_ref("road")?.group(red.clone());
    let after = mixed
        .edit_elements([selected], [ElementEdit::visible(false)])?
        .render()?;
    assert!(after.drawn_element(&point.group(red)).is_err());
    assert!(after.drawn_element(&line.group("a"))?.width() >= 160.);
    Ok(())
}

#[test]
fn split_hue_routes_share_reservations_only_within_their_own_panel() -> Result<()> {
    use lichtung_plot::{
        text::{TextFit, TextFitGrouping, TextLayout},
        Text,
    };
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
    let fit = TextFit::shrink_to(5.)?.grouping(TextFitGrouping::Uniform);
    let label = Element::pathtext(&r, Text::new("I").layout(TextLayout::default().fit(fit)))
        .upright(false)
        .align(PathAlign::Center);
    let plot = plot
        .add_named(label.clone().repeat_groups(true).gap(5.)?, "names")?
        .add_with(label.gap(20.)?, Overlay::facet("b").name("b"))?;
    let names = plot.element_ref("names")?;
    let a = PanelPath::root().facet("a");
    let b = PanelPath::root().facet("b");
    let local = plot.element_ref(ElementQuery::root().panel(a.clone()).name("names"))?;
    let plot = plot
        .edit_elements([local.group("both")], [ElementEdit::font_size(25.)?])?
        .edit_elements([names.group("only")], [ElementEdit::font_size(19.)?])?;
    let out = plot.render()?;
    let left = out.text_metrics_in(&a, names.group("both"))?;
    let right = out.text_metrics_in(&b, names.group("both"))?;
    // Only a has a second eligible member. The singleton in b keeps
    // its original size, even though both panels have the same leaf.
    assert!((left.font_size() - 19.).abs() < 1e-6);
    assert!(right.font_size() < left.font_size());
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
    Ok(())
}

#[test]
fn repeated_gaps_share_only_the_selected_connection_and_its_actual_advance() -> Result<()> {
    // The break in each interleaved route starts its own second contour.
    let roads = Layer::new([Element::line()])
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
        )?)?;
    let plot = Plot::drawing()
        .size(500, 300)
        .x_limits(0., 1.)
        .y_limits(0., 5.)
        .add_named(roads, "roads")?;
    let roads = plot.element_ref("roads")?;
    let line = plot.element_ref(ElementQuery::children(&roads))?;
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
    let plot = plot.add_named(one.gap(12.)?, "one")?.add_with(
        each.gap(5.)?,
        Overlay::default().order(LayerOrder::Below).name("names"),
    )?;
    let names = plot.element_ref("names")?;
    let plot = plot.edit_elements(
        [names.group("u")],
        [ElementEdit::text("W W"), ElementEdit::font_size(26.)?],
    )?;
    let frame = plot.render_for_picking()?;
    for (key, y, first) in [("u", 120., 240.), ("v", 60., 180.)] {
        let metrics = frame.output().text_metrics(names.group(key))?;
        let path = metrics.path().unwrap();
        assert_eq!(path.source_contour(), 1);
        let (a, b) = path.interval();
        let cut_end = 250. + (b - a) / 2. + 5.;
        let hit = |x, y| -> Result<_> {
            Ok(frame
                .hit_test((x, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&line.group(key))))
        };
        assert!(hit(250., first)?);
        assert!(!hit(cut_end - 1., y)? && hit(cut_end + 1., y)?);
        assert_eq!(hit(400., y)?, key == "v");
    }
    Ok(())
}
