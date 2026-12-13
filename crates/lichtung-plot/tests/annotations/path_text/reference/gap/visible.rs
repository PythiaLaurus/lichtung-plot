//! Panel runs, full placement parts and real pen-downs have separate ordinals.
use super::{dash, distance, stroke};
use kurbo::{PathEl, Point};
use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, AxisRef, AxisScale, DataClip, Transform2D},
    elements::{GuideRangeEffect, Path2D},
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn visible_logit_break_cuts_the_original_mesh_and_can_hide_infinite_ends() -> Result<()> {
    let path = Path2D::from_points([(0., 0.), (1., 1.)], false)?;
    let plot = Plot::drawing()
        .size(400, 300)
        .axes([AxisRef::Y])?
        .x_limits(0.2, 0.8)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Logit)
        .x_breaks([AxisInterval::open(0.4, 0.6)?])?
        .add_named(
            Element::path(path)
                .clip(DataClip::Visible)
                .range_effect(GuideRangeEffect::Exclude),
            "road",
        )?;
    let road = plot.element_ref("road")?;
    let extract = |out: &lichtung_plot::Output| {
        stroke(
            &Plot::drawing()
                .size(400, 300)
                .add(out.drawn_element(&road)?)?
                .render()?,
        )
    };
    let original = extract(&plot.render()?)?;
    let label = Element::pathtext(&road, "    ")
        .part(0)
        .align(PathAlign::Center);
    assert!(plot
        .clone()
        .add(label.clone().gap(1.)?)?
        .render()
        .unwrap_err()
        .to_string()
        .contains("unbounded"));
    let label = label.visible_only(true);
    let wide = plot.clone().add(label.clone().gap(f64::MAX)?)?.render()?;
    let shortened = extract(&wide)?;
    let area = wide
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(
            lichtung_plot::layout::PanelPath::root(),
        ))?;
    assert!(area.left() > 10.);
    assert!(shortened.elements()[0].end_point().unwrap().x.abs() < 2e-6);
    let next = shortened.elements()[1..]
        .iter()
        .position(|e| matches!(e, PathEl::MoveTo(_)))
        .unwrap();
    assert!((shortened.elements()[next].end_point().unwrap().x - area.left()).abs() < 2e-6);
    let plot = plot.add_named(label.gap(0.)?, "label")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(plot.element_ref("label")?)?;
    let [a, mid, b] = metrics.path().unwrap().page_samples().map(Point::from);
    let cut = extract(out)?;
    let i = cut
        .elements()
        .iter()
        .enumerate()
        .find_map(|(i, e)| (i > 0 && matches!(e, PathEl::MoveTo(_))).then_some(i))
        .unwrap();
    assert!(cut.elements()[i - 1].end_point().unwrap().distance(a) < 2e-6);
    assert!(cut.elements()[i].end_point().unwrap().distance(b) < 2e-6);
    assert_eq!(&cut.elements()[..i - 1], &original.elements()[..i - 1]);
    assert!(original.elements().ends_with(&cut.elements()[i + 1..]));
    assert!(frame.hit_test((mid.x, mid.y))?.is_empty());
    Ok(())
}

#[test]
fn local_selection_does_not_ask_a_hidden_stationary_prefix_for_a_tangent() -> Result<()> {
    // Repeated start control has zero projected velocity at the start
    // of this same command. Its panel restriction is regular.
    let path = Path2D::new()
        .move_to(1., 1.)?
        .cubic_to(1., 1., 2., 4., 4., 5.)?
        .line_to(8., 5.)?;
    let tf = Transform2D::data().after(Affine2D::translate(-100., 0.)?);
    let plot = Plot::drawing()
        .size(400, 200)
        .x_limits(1., 8.)
        .y_limits(0., 6.)
        .x_scale(AxisScale::Log10)
        .add_named(Element::path(path).transform(tf), "road")?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, "  ")
        .visible_only(true)
        .align(PathAlign::Center)
        .at(60.)?;
    let plot = plot.add_named(label.gap(10.)?, "label")?;
    let out = plot.render()?;
    let ink = stroke(&out)?;
    let samples = out
        .text_metrics(plot.element_ref("label")?)?
        .path()
        .unwrap()
        .page_samples();
    assert!(distance(&ink, samples[1]) > 10.);
    Ok(())
}

#[test]
fn one_offset_key_cannot_alias_full_and_clipped_travel() -> Result<()> {
    let path = Path2D::from_points([(-40., 70.), (360., 70.)], false)?;
    let plot = Plot::drawing().size(320, 160).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 3.)?.pattern(LinePattern::dashes([15., 5.], 0.)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let label = Element::pathtext(&road, " ")
        .normal_offset(6.)?
        .align(PathAlign::End);
    let plot = plot
        .add_named(label.clone().at(84.)?.gap(3.)?, "full")?
        .add_named(label.visible_only(true).at(48.)?.gap(4.)?, "visible")?;
    let out = plot.render()?;
    for (name, length) in [("full", 400.), ("visible", 320.)] {
        let m = out.text_metrics(plot.element_ref(name)?)?;
        assert!((m.path().unwrap().length() - length).abs() < 1e-7);
    }
    let (_, array, phase) = dash::pattern(&out)?;
    let mut cursor = -phase;
    let mut windows = Vec::new();
    for pair in array.chunks_exact(2) {
        if pair[0] > 0. {
            windows.push((cursor, cursor + pair[0]));
        }
        cursor += pair[0] + pair[1];
    }
    // Both cuts overlap. The visible end is at pen station 40+48+4.
    assert!(
        windows.contains(&(92., 95.)) && windows.contains(&(100., 115.)),
        "{windows:?}"
    );
    assert!(!windows.iter().any(|&(a, b)| a < 92. && b > 80.));
    Ok(())
}
