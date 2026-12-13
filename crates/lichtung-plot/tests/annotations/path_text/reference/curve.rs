//! A connector is an open spline, not a set of observations or fitted chords.
use super::super::ink::{distance, stroke};
use lichtung_plot::{
    coordinates::{
        Affine2D, AxisInterval, AxisScale, AxisSide, SecondaryAxis, Transform2D, UnitTransform,
    },
    data::SourceRows,
    elements::{
        CurveShape, ElementEdit, ElementQuery, Layer, LayerOrder, LineSpace, Overlay, Path2D,
    },
    layout::{PanelPath, RectRef},
    output::Format,
    style::{ArrowEnds, ArrowHead, ArrowStyle},
    text::PathAlign,
    Canvas, Element, NumericValues, Plot, Result,
};

#[test]
fn projected_quadratic_crosses_its_middle_without_a_corner_or_extra_callbacks() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let unit = UnitTransform::function(Ok, move |y| {
        if y.to_bits() == 0.375_f64.to_bits() {
            counter.fetch_add(1, Ordering::Relaxed);
        }
        Ok(y)
    });
    let base = Plot::drawing()
        .size(320, 240)
        .x_limits(1., 100.)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Log10)
        .x_breaks([AxisInterval::open(5., 20.)?])?
        .secondary_axis(SecondaryAxis::converted(AxisSide::Right, unit)?.visible(false))?;
    let add = |space| {
        Element::curve(
            (1., 0.375),
            (100., 0.375),
            CurveShape::new(0.75, 90., 1)?.space(space),
        )
        .map(|el| el.transform(Transform2D::data().y_axis(AxisSide::Right.into())))
    };
    let group = Element::group([add(LineSpace::Projected)?]).at(
        (1., 0.375),
        Transform2D::data().y_axis(AxisSide::Right.into()),
    )?;
    let plot = base.clone().add_named(group, "link")?;
    let connector = plot.element_ref("link")?;
    calls.store(0, Ordering::Relaxed);
    let plain = plot.render()?;
    let count = calls.swap(0, Ordering::Relaxed);
    assert!(count >= 2);
    let plot = plot
        .add_with(
            Element::pathtext(&connector, "I").align(PathAlign::Center),
            Overlay::default().order(LayerOrder::Below).name("centre"),
        )?
        .add_named(
            Element::pathtext(connector.row_slot(0), "I")
                .align(PathAlign::Center)
                .normal_offset(4.)?,
            "offset",
        )?;
    let out = plot.render()?;
    assert_eq!(calls.load(Ordering::Relaxed), count);
    let ink = stroke(&out)?;
    assert_eq!(ink, stroke(&plain)?);
    // With a projected chord of width w the peak is 0.75*w/4 above it.
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let peak = area.top() + 0.625 * area.height() - 0.75 * area.width() / 4.;
    let m = out.text_metrics(plot.element_ref("centre")?)?;
    let p = m.path().unwrap();
    assert!(
        (p.length() - area.width() * 0.5 * (1.25 + 0.75_f64.asinh() / 0.75)).abs() < 1e-6,
        "{p:?} {ink:?}"
    );
    assert!(p.tangent().0 > 0.999_999 && p.tangent().1.abs() < 1e-7);
    let (x, y) = p.page_samples()[1];
    assert!(
        (x - area.left() - 0.5 * area.width()).hypot(y - peak) < 1e-6
            && distance(&ink, (x, y)) < 0.01
    );
    let shifted = out.text_metrics(plot.element_ref("offset")?)?;
    assert!((shifted.path().unwrap().page_samples()[1].1 - peak + 4.).abs() < 1e-6);
    // The group anchor and projected endpoints are shared with both
    // ordinary labels, even when the gap prepass runs before paint.
    calls.store(0, Ordering::Relaxed);
    let cut = plot.add_named(
        Element::pathtext(connector.row_slot(0), "I")
            .align(PathAlign::Center)
            .normal_offset(4.)?
            .gap(9.)?,
        "gap",
    )?;
    let reserved = cut.render()?;
    assert_eq!(calls.load(Ordering::Relaxed), count);
    assert_eq!(reserved.text_metrics(cut.element_ref("gap")?)?, shifted);
    assert!(distance(&stroke(&reserved)?, (x, y)) > 9.);
    // A point callback suffices for Projected, not for bounding a Data spline.
    let data = base.add_named(add(LineSpace::Data)?, "raw")?;
    let raw = data.element_ref("raw")?;
    assert!(!data.render()?.drawn_element(&raw)?.is_empty());
    assert!(data
        .pathtext(raw, "I")?
        .render()
        .unwrap_err()
        .to_string()
        .contains("derivative bounds"));
    Ok(())
}

#[test]
fn ordinary_data_curve_projects_points_even_on_a_linear_primary_axis() -> Result<()> {
    // The middle of the spline has y=2. Squaring the control first
    // would put the middle at (1+9)/2 = 5 instead of 4.
    let unit = UnitTransform::function(|y| Ok(y.sqrt()), |y| Ok(y * y));
    let plot = Plot::drawing()
        .size(320, 240)
        .x_limits(0., 2.)
        .y_limits(1., 9.)
        .secondary_axis(SecondaryAxis::converted(AxisSide::Right, unit)?.visible(false))?
        .add(
            Element::curve(
                (0., 1.),
                (2., 1.),
                CurveShape::new(2., 90., 1)?
                    .square(true)
                    .space(LineSpace::Data),
            )?
            .transform(Transform2D::data().y_axis(AxisSide::Right.into())),
        )?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let middle = (
        area.left() + area.width() / 2.,
        area.top() + area.height() * 5. / 8.,
    );
    assert!(distance(&stroke(&out)?, middle) < 0.15);
    Ok(())
}

#[test]
fn data_spline_cuts_in_source_space_and_arrows_use_actual_terminal_derivatives() -> Result<()> {
    use kurbo::{BezPath, PathEl};
    let shape = CurveShape::new(1., 90., 1)?
        .square(true)
        .space(LineSpace::Data);
    let link = |start| -> Result<Element> {
        Ok(
            Element::curve((start, 0.), (100., 0.), shape)?.arrow(ArrowStyle::new(
                ArrowHead::Filled,
                ArrowEnds::Both,
                20.,
                10.,
            )?),
        )
    };
    let base = Plot::drawing()
        .size(460, 300)
        .x_limits(1., 100.)
        .y_limits(-10., 50.)
        .x_scale(AxisScale::Log10)
        .x_reversed(true)
        .x_breaks([AxisInterval::open(5., 20.)?])?;
    let plot = base.clone().add_named(link(1.)?, "raw")?;
    let raw = plot.element_ref("raw")?;
    let plain = plot.render()?;
    let tips = |out: &lichtung_plot::Output| -> Result<Vec<_>> {
        let bytes = out.encode(Format::svg())?;
        let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        Ok(svg
            .descendants()
            .filter(|n| n.has_tag_name("path"))
            .filter_map(|n| BezPath::from_svg(n.attribute("d")?).ok())
            .filter_map(|p| match *p.elements() {
                [PathEl::MoveTo(a), PathEl::LineTo(t), PathEl::LineTo(b), PathEl::ClosePath] => {
                    Some((t, (t - a.midpoint(b)).normalize()))
                }
                _ => None,
            })
            .collect())
    };
    let arrows = tips(&plain)?;
    assert_eq!(arrows.len(), 2);
    let cut = plot
        .clone()
        .add(
            Element::pathtext(raw.row_slot(0), " ")
                .part(1)
                .gap(f64::MAX)?,
        )?
        .render()?;
    // Even the completely suppressed terminal arm retains its true
    // arrow. Its final chord, and the last retained tip, both differ.
    assert_eq!(tips(&cut)?, arrows);
    let original = stroke(&plain)?;
    let split = original
        .elements()
        .iter()
        .rposition(|el| matches!(el, PathEl::MoveTo(_)))
        .unwrap();
    assert_eq!(stroke(&cut)?.elements(), &original.elements()[..split]);
    for (point, dir) in arrows {
        let (x, sign) = if point.x < 1. { (100., -1.) } else { (1., 1.) };
        let expected = kurbo::Vec2::new(sign * 0.96 * 460. / 25_f64.ln() / x, 5.).normalize();
        assert!(
            (point.y - 250.).abs() < 1e-6 && (expected - dir).hypot() < 1e-5,
            "{point:?} {dir:?} {expected:?}"
        );
    }
    // A start lost in the gap cannot acquire an arrow at the re-entry.
    assert_eq!(tips(&base.add(link(10.)?)?.render()?)?.len(), 1);
    let plot = plot
        .add_named(
            Element::pathtext(raw, "I").part(1).align(PathAlign::Center),
            "label",
        )?
        .add_named(
            Element::pathtext(
                Path2D::new()
                    .move_to(1., 0.)?
                    .quad_to(50.5, 49.5, 100., 0.)?,
                "I",
            )
            .part(1)
            .align(PathAlign::Center),
            "control",
        )?;
    let out = plot.render()?;
    let m = out.text_metrics(plot.element_ref("label")?)?;
    assert_eq!(
        m.path(),
        out.text_metrics(plot.element_ref("control")?)?.path()
    );
    assert!(distance(&stroke(&plain)?, m.path().unwrap().page_samples()[1]) < 0.15);
    Ok(())
}

#[test]
fn bound_lobes_keep_source_identity_and_row_transform_through_installation() -> Result<()> {
    use super::{carrier, child};
    let shape = CurveShape::new(0.5, 45., 3)?.square(true).inflect(true);
    let layer = Layer::new([Element::group([Element::curve_template(shape)])])
        .endpoints(
            NumericValues::new("x0", [20.; 3]),
            NumericValues::nullable("y0", [None, Some(80.), Some(80.)]),
            NumericValues::new("x1", [180., 20., 180.]),
            NumericValues::new("y1", [80.; 3]),
        )?
        .source_rows(SourceRows::new([2, 10, 0])?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(200, 180).add_named(layer, "links")?;
    let root = plot.element_ref("links")?;
    let group = plot.element_ref(ElementQuery::children(&root))?;
    let leaf = plot.element_ref(ElementQuery::children(&group))?;
    assert!(plot.clone().pathtext(&root, "ambiguous").is_err());
    let err = plot.render().unwrap_err().to_string();
    assert!(
        err.contains("coincident") && err.contains("row_slot(1)"),
        "{err}"
    );
    let plot = plot
        .edit_elements([root.row_id(10)], [ElementEdit::visible(false)])?
        .edit_elements(
            [leaf.row_slot(2)],
            [ElementEdit::transform(
                Transform2D::figure_px().after(Affine2D::translate(0., 20.)?),
            )],
        )?;
    let err = plot
        .clone()
        .pathtext(leaf.row_id(2), "missing")?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("missing endpoints") && err.contains("row_slot(0)"),
        "{err}"
    );
    let plot = plot.add_named(Element::pathtext(root.row_id(0), "I").at(15.)?, "name")?;
    assert!(plot.clone().remove_elements([group]).is_err());
    let canvas = Canvas::grid(1, 1)?
        .size(200, 180)
        .panel(0, 0, &Plot::drawing().overlay(plot)?)?;
    let name = child(&canvas, 0, "name")?;
    let leaf = canvas.element_ref(ElementQuery::children(&child(&canvas, 0, "links")?))?;
    assert_eq!(carrier(&canvas, &name)?, leaf.row_id(0));
    let frame = canvas.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&name)?;
    let path = m.path().unwrap();
    let (x, y) = path.page_samples()[1];
    assert!(x < 60. && y < 100.);
    let ink = stroke(out)?;
    assert!(distance(&ink, (x, y)) < 0.01);
    assert!(frame
        .hit_test((100., 100.))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf.row_id(0))));
    assert!(!out.drawn_element(&leaf.row_slot(2))?.is_empty());
    assert!(out.drawn_element(&leaf.row_slot(1)).is_err());
    Ok(())
}
