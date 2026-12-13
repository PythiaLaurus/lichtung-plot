//! Directed source arcs, not their chords or painted outlines.
use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, Transform2D},
    data::SourceRows,
    elements::{AngleUnit, ElementEdit, ElementQuery, Layer, Overlay},
    layout::{FacetCell, FacetSpec, PanelPath, RectRef},
    style::{ArrowEnds, ArrowHead, ArrowStyle, Paint, PathEffect},
    text::PathAlign,
    Canvas, CategoryValues, Color, Element, NumericValues, Plot, Result,
};
use std::f64::consts::{PI, TAU};

#[test]
fn stop_keeps_negative_turns_through_an_elliptical_map() -> Result<()> {
    let empty = Plot::drawing().add_named(Element::arc(), "unbound")?;
    let unbound = empty.element_ref("unbound")?;
    assert!(empty.pathtext(unbound, "I").is_err());
    let color = Color::rgb(24, 64, 96);
    let arc = Element::arc()
        .fill(Paint::Solid(color))
        .arrow(ArrowStyle::new(
            ArrowHead::Filled,
            ArrowEnds::Both,
            12.,
            8.,
        )?)
        .path_effects([PathEffect::Normal, PathEffect::shadow(color, (0., 12.))?]);
    let layer =
        Layer::new([Element::group([arc])
            .transform(Transform2D::figure_px().after(Affine2D::scale(2., 1.)?))])
        .arc_stop(
            NumericValues::new("cx", [80.]),
            NumericValues::new("cy", [90.]),
            NumericValues::new("r", [45.]),
            NumericValues::new("start", [90.]),
            NumericValues::new("stop", [-810.]),
            AngleUnit::Degree,
        )?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "orbit")?;
    let root = plot.element_ref("orbit")?;
    let branch = plot.element_ref(ElementQuery::children(&root))?;
    let leaf = plot.element_ref(ElementQuery::children(&branch))?;
    let plot = plot.edit_elements([root.row_slot(0)], [ElementEdit::line_width(6.)?])?;
    assert!(plot.clone().pathtext(leaf.row_id(0), "bad").is_err());
    let plot = plot.add_named(
        Element::pathtext(root, "I")
            .align(PathAlign::Center)
            .upright(false),
        "label",
    )?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let p = metrics.path().unwrap();
    // 2.5 negative turns, semi-axes 90 and 45. Halfway is angle -360°.
    assert!(!p.is_closed());
    assert!((p.length() - 2.5 * 435.980_169_924_645_45).abs() < 1e-6);
    let (x, y) = p.page_samples()[1];
    assert!((x - 250.).hypot(y - 90.) < 1e-6 && p.tangent().1 < -0.999);
    assert!(!out.drawn_element(&leaf.row_slot(0))?.is_empty());
    Ok(())
}

#[test]
fn mixed_records_require_the_actual_leaf_even_with_matching_slots_and_roles() -> Result<()> {
    use super::{carrier, child};
    let flat = lichtung_plot::elements::CurveShape::new(0., 60., 3)?;
    let pair = Element::curves([20., 40.], [40., 70.], [60., 80.], [40., 70.], flat)?;
    for sibling in [Element::arc(), pair, Element::segment(20., 30., 140., 30.)?] {
        let curves = matches!(
            sibling.kind(),
            lichtung_plot::elements::ElementKind::Curve { .. }
        );
        let layer = Layer::new([Element::group([
            Element::arc().name("live")?,
            sibling.name("other")?,
        ])
        .transform(Transform2D::figure_px())])
        .arc_sweep(
            NumericValues::new("cx", [80.]),
            NumericValues::new("cy", [70.]),
            NumericValues::new("r", [40.]),
            NumericValues::new("start", [PI]),
            NumericValues::new("sweep", [-PI]),
            AngleUnit::Radian,
        )?
        .source_rows(SourceRows::new([42])?)?;
        let plot = Plot::drawing().size(240, 180).add_named(layer, "marks")?;
        let marks = plot.element_ref("marks")?;
        let branch = plot.element_ref(ElementQuery::children(&marks))?;
        let live = plot.element_ref(ElementQuery::children(&branch).name("live"))?;
        let other = plot.element_ref(ElementQuery::children(&branch).name("other"))?;
        assert!(plot
            .clone()
            .pathtext(marks.row_slot(0), "ambiguous")
            .is_err());
        assert!(plot
            .clone()
            .edit_elements([marks.row_id(42)], [ElementEdit::visible(false)])
            .is_err());
        let plot = plot
            .edit_elements([other.row_slot(0)], [ElementEdit::visible(false)])?
            .edit_elements(
                [live.row_id(42)],
                [
                    ElementEdit::line_width(8.)?,
                    ElementEdit::fill(Paint::Solid(Color::rgb(80, 40, 10))),
                    ElementEdit::transform(
                        Transform2D::figure_px().after(Affine2D::translate(40., 0.)?),
                    ),
                ],
            )?;
        if curves {
            // Only the curve leaf owns slot 1; the arc columns have length 1.
            assert!(plot.clone().pathtext(&other, "ambiguous").is_err());
            assert!(plot.element_info(&live.row_slot(1)).is_err());
            let labelled = plot.clone().add_named(
                Element::pathtext(other.row_slot(1), "I").align(PathAlign::Center),
                "chord",
            )?;
            let m = labelled
                .render()?
                .text_metrics(labelled.element_ref("chord")?)?;
            let p = m.path().unwrap();
            assert_eq!(p.page_samples()[1], (60., 70.));
            assert!((p.length() - 40.).abs() < 1e-7);
        }
        let frame = plot.render_for_picking()?;
        let out = frame.output();
        assert!(out.drawn_element(&marks.row_id(42)).is_err());
        assert!(out.drawn_element(&other.row_id(42)).is_err());
        assert!(out.drawn_element(&live.row_slot(0))?.height() > 43.);
        // The fill belongs to this record as well as its stroke.
        for point in [(120., 90.), (120., 112.)] {
            assert!(frame
                .hit_test(point)?
                .iter()
                .filter_map(|h| h.element())
                .any(|e| e.reference() == Some(&live.row_id(42))
                    && e.source_rows().unwrap().as_slice() == [42]));
        }
        let plot = plot.add_named(
            Element::pathtext(live.row_slot(0), "I").align(PathAlign::Center),
            "name",
        )?;
        assert!(plot.clone().replace_element(&live, Element::arc()).is_err());
        let canvas =
            Canvas::grid(1, 1)?
                .size(240, 180)
                .panel(0, 0, &Plot::drawing().overlay(plot)?)?;
        let label = child(&canvas, 0, "name")?;
        let leaf = canvas
            .element_ref(ElementQuery::children(&child(&canvas, 0, "marks")?).name("live"))?;
        assert_eq!(carrier(&canvas, &label)?, leaf.row_slot(0));
        let metrics = canvas.render()?.text_metrics(&label)?;
        let p = metrics.path().unwrap();
        let (x, y) = p.page_samples()[1];
        assert!((x - 120.).hypot(y - 110.) < 1e-6 && (p.length() - 40. * PI).abs() < 1e-6);
    }
    Ok(())
}

#[test]
fn split_sweep_retains_original_slots_and_only_counts_real_cuts() -> Result<()> {
    use super::super::ink::{distance, stroke};
    let host = || {
        Plot::line(
            NumericValues::new("x", [0., 1., 9., 10.]),
            NumericValues::new("y", [0.; 4]),
        )
        .size(800, 480)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
    };
    let layer = Layer::new([Element::arc()])
        .arc_sweep(
            NumericValues::new("cx", [5.; 4]),
            NumericValues::new("cy", [5.; 4]),
            NumericValues::nullable("radius", [None, Some(0.), Some(2.), Some(2.)]),
            NumericValues::new("start", [0.; 4]),
            NumericValues::new("sweep", [TAU, TAU, 0., -2. * TAU]),
            AngleUnit::Radian,
        )?
        .source_rows(SourceRows::new([3, 7, 8, 0])?)?;
    let plot = host()
        .facet(FacetSpec::column(CategoryValues::new(
            "site",
            ["a", "a", "b", "b"],
        )?))
        .add_with(
            layer,
            Overlay::split(CategoryValues::new("site", ["a", "a", "a", "b"])?).name("arcs"),
        )?;
    let root = plot.element_ref("arcs")?;
    let a = FacetCell::single("a");
    let b = FacetCell::single("b");
    for (r, why) in [
        (root.row_id(3), "missing arc"),
        (root.row_slot(1), "no unique pathtext tangent"),
        (root.row_id(8), "no unique pathtext tangent"),
        (root.row_id(0), "not retained"),
    ] {
        let err = plot
            .clone()
            .add_with(Element::pathtext(r, "I"), Overlay::facet(a.clone()))?
            .render()
            .unwrap_err()
            .to_string();
        assert!(err.contains(why) && err.contains("panel"), "{err}");
    }
    let source = plot.render()?;
    for slot in 0..3 {
        assert!(source
            .drawn_element_in(&PanelPath::root().facet(a.clone()), &root.row_slot(slot))
            .is_err());
    }
    let installed = host()
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .overlay_with(plot, Overlay::default().source_view(b))?;
    let arcs = installed.element_ref("arcs")?;
    assert!(installed.clone().pathtext(&arcs, "ambiguous").is_err());
    assert!(installed
        .clone()
        .pathtext(arcs.row_slot(0), "lost")
        .is_err());
    let frame = installed.render_for_picking()?;

    let leaf = installed.element_ref(ElementQuery::children(&arcs))?;
    let label = Element::pathtext(arcs.row_id(0), "I")
        .align(PathAlign::Center)
        .part(3);
    let labelled = installed.add_named(label, "name")?;
    let out = labelled.render()?;
    let m = out.text_metrics(labelled.element_ref("name")?)?;
    let p = m.path().unwrap();
    assert_eq!((p.source_contour(), p.part()), (0, 3));
    // Part three crosses the leftmost point on the second turn.
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let mid = p.page_samples()[1];
    assert!(
        (mid.0 - area.left() - 0.36 * area.width()).hypot(mid.1 - area.top() - 0.5 * area.height())
            < 1e-5
    );
    let replay = Plot::drawing()
        .size(800, 480)
        .add(out.drawn_element(&arcs.row_slot(3))?)?
        .render()?;
    let ink = stroke(&replay)?;
    assert_eq!(
        ink.elements()
            .iter()
            .filter(|e| matches!(e, kurbo::PathEl::MoveTo(_)))
            .count(),
        5
    );
    assert!(distance(&ink, mid) < 0.15);
    assert!(frame
        .hit_test(mid)?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf.row_id(0))));

    Ok(())
}
