//! The original operation, not a retained piece, owns dash travel.
use super::{line, numbers};
use lichtung_plot::{
    elements::{ElementEdit, LayerSlot},
    layout::{PanelPath, RectRef},
    output::{PixelOptions, PngSizing},
    style::{DashUnit, LineCap, LineJoin, LinePattern, PathEffect, Stroke},
    text::PathAlign,
    Color, Element, Plot, Result,
};

#[test]
fn exact_dash_edges_lose_caps_without_restarting_the_remaining_pattern() -> Result<()> {
    // Keep the probe row clear of horizontal grid lines.
    let height = 5.436;
    let base = Plot::line_path(numbers("x", [1., 3., 9.]), numbers("y", [height; 3]))
        .size(640, 300)
        .x_limits(1., 9.)
        .y_limits(0., 10.)
        .show_markers(false);
    let root = base.element_ref(LayerSlot::Primary)?;
    let road = base.element_ref(line(&root))?;
    let two_color = [
        ElementEdit::stroke(
            Stroke::new(Color::rgba(130, 0, 0, 0.5)?, 4.)?
                .cap(LineCap::Round)
                .pattern(
                    LinePattern::dashes([3., 2.25, 1.75, 2.], 0.875)?
                        .dash_unit(DashUnit::LineWidth)
                        .gap_paint(Color::rgba(0, 0, 190, 0.75)?),
                ),
        ),
        ElementEdit::opacity(0.75)?,
    ];
    let base = base.edit_elements([road.clone()], two_color)?;
    let original = base.render()?;
    // The overlapping reservations end exactly at an on-start.
    let case = base
        .add(Element::pathtext(&root, " ").at(210.5)?.gap(25.)?)?
        .add(
            Element::pathtext(&road, " ")
                .align(PathAlign::End)
                .at(244.5)?
                .gap(25.)?,
        )?
        .add(Element::pathtext(&road, " ").at(11.)?.gap(0.)?)?;
    let area = original
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let y = area.top() + (1. - height / 10.) * area.height();
    let x = area.left();

    let frame = case.render_for_picking()?;
    let hit = |station| -> Result<bool> {
        Ok(frame
            .hit_test((x + station, y))?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)))
    };
    // Within a natural space the cut removes the second paint. The
    // untouched round cap at 17.5 still projects back to 15.5.
    assert!(!hit(12.)? && hit(15.75)?);
    assert!(!hit(269.)? && hit(270.)?);
    let opts = PixelOptions::default()
        .sizing(PngSizing::Width(1280))
        .transparent(true);
    let before = original.pixels_with_options(opts.clone())?;
    let after = frame.output().pixels_with_options(opts)?;
    let row = (0..600).find(|&i| f64::from(i) >= 2. * y).unwrap();
    let pixel = |station: f64| {
        let col = (0..1280)
            .find(|&i| f64::from(i) >= 2. * (x + station))
            .unwrap();
        (row as usize * after.stride()) + col as usize * 4
    };
    for station in [190., 202., 268.] {
        assert_eq!(after.as_bytes()[pixel(station) + 3], 0);
    }
    for station in [274., 286., 291.] {
        let i = pixel(station);
        assert_ne!(before.as_bytes()[i + 3], 0);
        assert_eq!(&after.as_bytes()[i..i + 4], &before.as_bytes()[i..i + 4]);
    }
    Ok(())
}

#[test]
fn a_cut_before_a_dashed_corner_preserves_the_join_limit_and_the_natural_cap() -> Result<()> {
    let plot = Plot::line_path(numbers("x", [0., 0.5, 0.5]), numbers("y", [0.5, 0.5, 0.9]))
        .show_markers(false)
        .size(640, 360)
        .x_limits(0., 1.)
        .y_limits(0., 1.);
    let road = plot.element_ref(line(&plot.element_ref(LayerSlot::Primary)?))?;
    let area = plot
        .render()?
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let corner = area.width() / 2.;
    let plot = plot
        .edit_elements(
            [road.clone()],
            [
                ElementEdit::line_width(10.)?,
                ElementEdit::line_pattern(Some(LinePattern::dashes([corner + 15., 25.], 5.)?)),
                ElementEdit::line_cap(LineCap::Square),
                ElementEdit::line_join(LineJoin::Miter),
            ],
        )?
        .add(Element::pathtext(&road, " ").at(44.)?.gap(6.)?)?;
    for (limit, miter) in [(2., true), (1.2, false)] {
        let frame = plot
            .clone()
            .edit_elements([road.clone()], [ElementEdit::miter_limit(limit)?])?
            .render_for_picking()?;
        let hit = |x, dy| -> Result<_> {
            Ok(frame
                .hit_test((area.left() + x, area.top() + area.height() / 2. + dy))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)))
        };
        assert_eq!(hit(corner + 3., 3.)?, miter);
        assert!(hit(corner + 4., -14.)?);
        assert!(hit(37.8, 0.)? && !hit(38.2, 0.)?);
    }
    Ok(())
}

#[test]
fn theme_hatch_survives_simple_connectors_with_and_without_label_cuts() -> Result<()> {
    use lichtung_plot::{style::Paint, Theme};
    let hatch = Paint::hatch(45., 13., 6., Color::rgb(20, 218, 54))?
        .background(Color::rgb(82, 40, 181))?
        .origin((7., 11.))?;
    let theme = Theme::publication();
    let lines = theme.marks().get_data_lines();
    let path = lines
        .get_path_line()
        .clone()
        .width(6.)?
        .pattern(LinePattern::dashes([20., 17.], 3.)?.gap_paint(hatch.clone()))?;
    // The installed line inherits its paint but gets its final width
    // from an edit. Both connectors then have the same clock.
    let series = lines.get_series_line().clone().pattern(
        LinePattern::dashes([5., 4.25], 0.75)?
            .dash_unit(DashUnit::LineWidth)
            .gap_paint(hatch),
    )?;
    let marks = theme
        .marks()
        .clone()
        .data_lines(lines.clone().path_line(path)?.series_line(series)?)?;
    let x = || numbers("x", [1., 4., 9.]);
    let base = Plot::line_path(x(), numbers("y", [5.436; 3]))
        .theme(theme.customize().marks(marks).build()?)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .size(840, 380)
        .show_markers(false)
        .overlay(Plot::line(x(), numbers("y", [2.4; 3])).show_markers(false))?;
    let road = |slot| base.element_ref(line(&base.element_ref(slot)?));
    let path = road(LayerSlot::Primary)?;
    let series = road(LayerSlot::Added(0))?;
    let base = base.edit_elements([series.clone()], [ElementEdit::line_width(4.0002)?])?;
    // Exercise the simple, uncut connector and a reservation on the
    // width-edited one in the same frame.
    let label = |road| {
        Element::pathtext(road, "    ")
            .align(PathAlign::Center)
            .at(180.)
    };
    let plot = base
        .add_named(label(&path)?, "path")?
        .add_named(label(&series)?.gap(29.828_125)?, "series")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let opts = PixelOptions::default()
        .sizing(PngSizing::Width(1680))
        .transparent(true);
    let full = out.pixels_with_options(opts.clone())?;
    let frozen = Plot::drawing()
        .size(840, 380)
        .add(out.drawn_element(&path)?)?
        .add(out.drawn_element(&series)?)?
        .render()?
        .pixels_with_options(opts)?;
    for (road, name, cut) in [(&path, "path", false), (&series, "series", true)] {
        let metrics = out.text_metrics(plot.element_ref(name)?)?;
        let (mid, y) = metrics.path().unwrap().page_samples()[1];
        let mut colors = [false; 2];
        // One period advances the diagonal hatch by almost two
        // stripes. Sample across each space, clear of the round caps.
        for s in [21., 25., 30., 169., 210., 243., 247., 252.] {
            let x = mid - 180. + s;
            let visible = !cut || !(140. ..220.).contains(&s);
            let picked = frame
                .hit_test((x, y))?
                .iter()
                .any(|h| h.element().and_then(|e| e.reference()) == Some(road));
            assert_eq!(picked, visible, "{name} at {s}");
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "interior samples on a 2x canvas"
            )]
            let i = (2. * y) as usize * full.stride() + (2. * x) as usize * 4;
            let sample = &full.as_bytes()[i..i + 4];
            assert_eq!(sample, &frozen.as_bytes()[i..i + 4], "{name} at {s}");
            assert_eq!(sample[3], if visible { 255 } else { 0 }, "{name} at {s}");
            if visible {
                colors[usize::from(sample[1] > sample[2])] = true;
            }
        }
        assert_eq!(
            colors,
            [true, true],
            "{name} needs both hatch and background"
        );
    }
    Ok(())
}

fn spatial_pen() -> Result<Stroke> {
    use lichtung_plot::{
        coordinates::Affine2D,
        style::{ColorStop, Paint},
    };
    // The first 3/8 of the original path box is transparent.
    let clear = Color::rgba(0, 0, 0, 0.)?;
    let main = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0., clear)?,
            ColorStop::new(0.25, clear)?,
            ColorStop::new(0.5, Color::rgba(230, 0, 0, 0.75)?)?,
            ColorStop::new(1., Color::rgba(0, 0, 210, 0.5)?)?,
        ],
    )?
    .transform(Affine2D::translate(0.125, 0.)?)?;
    let space = Paint::hatch(0., 8., 4., Color::rgb(0, 160, 30))?
        .background(Color::rgba(0, 35, 80, 0.5)?)?
        .origin((2., 3.))?;
    Ok(Stroke::new(main, 8.)?.pattern(LinePattern::dashes([20., 12.], 3.)?.gap_paint(space)))
}

#[test]
fn only_reserved_scientific_connectors_require_an_effect_stroke() -> Result<()> {
    use lichtung_plot::style::Paint;
    let fill = PathEffect::paint(Some(Paint::Solid(Color::rgb(30, 140, 70))), None)?;
    let base = Plot::line_path(numbers("x", [1., 4., 9.]), numbers("y", [6., 8., 6.]))
        .show_markers(false)
        .primary_path_effects([fill.clone()]);
    let road = base.element_ref(line(&base.element_ref(LayerSlot::Primary)?))?;
    let plot = base.add_named(Element::pathtext(&road, " ").gap(5000.)?, "label")?;
    assert!(plot
        .render()
        .is_err_and(|e| e.to_string().contains("gap requires a carrier stroke")));
    let label = plot.element_ref("label")?;
    plot.clone()
        .edit_elements([label], [ElementEdit::opacity(0.)?])?
        .render()?;
    let disabled = ElementEdit::stroke(lichtung_plot::style::StyleOverride::Disabled);
    assert!(plot
        .clone()
        .edit_elements([road.clone()], [disabled])?
        .render()
        .is_err_and(|e| e.to_string().contains("gap requires a carrier stroke")));
    let pen = PathEffect::stroke(Stroke::new(Color::rgb(80, 120, 140), 4.)?);
    plot.edit_elements([road], [ElementEdit::path_effects([pen, fill])])?
        .render()?;
    Ok(())
}

#[test]
fn scientific_effects_cut_the_same_stations_in_each_offset_operand() -> Result<()> {
    use lichtung_plot::style::Paint;
    let shadow = PathEffect::shadow(Color::rgba(0, 0, 0, 0.5)?, (-30., -22.))?;
    let base = Plot::line_path(numbers("x", [1., 1., 9.]), numbers("y", [9., 7., 7.]))
        .show_markers(false)
        .primary_path_effects([
            shadow,
            PathEffect::paint(
                Some(Paint::Solid(Color::rgb(60, 160, 40))),
                Some(spatial_pen()?),
            )?
            .offset((29., 48.))?,
        ])
        .size(720, 400)
        .x_limits(0., 10.)
        .y_limits(0., 10.);
    let path = base.element_ref(line(&base.element_ref(LayerSlot::Primary)?))?;
    let base = base.edit_elements([path.clone()], [ElementEdit::line_width(6.)?])?;
    let plain = base.render()?;
    let plot = base.add_named(
        Element::pathtext(&path, " ")
            .align(PathAlign::Center)
            .at(247.)?
            .gap(18.)?,
        "label",
    )?;
    let frame = plot.render_for_picking()?;
    let text = frame.output().text_metrics(plot.element_ref("label")?)?;
    let (x, y) = text.path().unwrap().page_samples()[1];
    // The triangle is closed for fill only. Station 247 lies in a
    // hatch space, 263 on the main gradient. Both lie inside the cut.
    let probes = [
        ((x - 30., y - 22.), false),
        ((x - 70., y - 22.), true),
        ((x + 29., y + 38.), true),
        ((x + 29., y + 50.), false),
        ((x + 45., y + 50.), false),
        ((x + 93., y + 50.), true),
        ((x + 109., y + 50.), true),
    ];
    let opts = PixelOptions::default()
        .sizing(PngSizing::Width(1440))
        .transparent(true);
    let actual = frame.output().pixels_with_options(opts.clone())?;
    let original = plain.pixels_with_options(opts)?;
    for (point, after) in probes {
        let hit = frame
            .hit_test(point)?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&path));
        assert_eq!(hit, after, "{point:?}");
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "interior samples on a 2x canvas"
        )]
        let i = (2. * point.1) as usize * actual.stride() + (2. * point.0) as usize * 4;
        let pixel = &actual.as_bytes()[i..i + 4];
        assert_ne!(original.as_bytes()[i + 3], 0, "uncut {point:?}");
        assert_eq!(pixel[3] > 0, after, "live {point:?}");
        if after {
            assert_eq!(pixel, &original.as_bytes()[i..i + 4], "uncut {point:?}");
        }
    }
    Ok(())
}
