use lichtung_plot::{
    coordinates::Transform2D,
    elements::{
        CustomElementCallback, CustomElementScope, Element, ElementEdit, ElementQuery, ElementRole,
        Layer,
    },
    output::Format,
    text::{FontFamily, FontStack, TextLayout, TextVisibility},
    CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun, TextRunStyle,
};

fn ratio(alt: &str) -> Text {
    Text::runs(vec![
        "Ratio ".into(),
        TextRun::Math(r"\frac{11}{23}".into())
            .style(TextRunStyle::default().color(Color::rgb(17, 51, 85))),
    ])
    .alt_text(alt)
}

fn label(text: Text) -> Result<Element> {
    Element::text(text)
        .transform(Transform2D::figure_px())
        .offset(150., 90.)
}

fn svg(out: &Output) -> Result<String> {
    Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

#[test]
fn a_custom_group_cannot_hide_invalid_math_from_validation() -> Result<()> {
    let layer = Layer::new([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(|_| {
            let text = Text::math(r"\bad")
                .layout(TextLayout::default().visibility(TextVisibility::hidden()));
            Ok(vec![Element::group([label(text)?])])
        }),
    )])
    .x(NumericValues::new("x", [1.]))?
    .y(NumericValues::new("y", [1.]))?;
    let error = Plot::drawing().add(layer)?.render().unwrap_err();
    assert!(error.to_string().contains("text run [0]"), "{error}");
    Ok(())
}

#[test]
fn empty_projection_is_not_a_column_template() -> Result<()> {
    let layer = Layer::new([label(Text::runs(vec![]).alt_text("empty"))?])
        .x(NumericValues::new("x", [1.]))?
        .y(NumericValues::new("y", [1.]))?
        .text(CategoryValues::new("label", [r"\frac{1}{2}"])?)?;
    let display = svg(&Plot::drawing().size(320, 180).add(layer)?.render()?)?;
    assert!(display.contains("aria-label=\"empty\""));
    assert_eq!(display.matches(r"\frac{1}{2}").count(), 1);
    Ok(())
}

#[test]
fn capturing_an_edited_template_row_excludes_the_other_label() -> Result<()> {
    use lichtung_plot::data::SourceRows;
    let layer = Layer::new([Element::text("")])
        .transform(Transform2D::figure_px())?
        .x(NumericValues::new("x", [60., 140.]))?
        .y(NumericValues::new("y", [40., 40.]))?
        .source_rows(SourceRows::new([23, 17])?)?
        .text(CategoryValues::new("label", ["first", "second"])?)?;
    let drawing = Plot::drawing().size(240, 80).add(layer)?;
    let root = drawing.element_ref(ElementQuery::root())?;
    let row = drawing
        .element_ref(ElementQuery::children(&root).role(ElementRole::Text))?
        .row_id(17);
    let drawing = drawing.edit_elements([row.clone()], [ElementEdit::text(Text::new("edited"))])?;
    let piece = drawing.render()?.drawn_element(&row)?;
    let output = Plot::drawing().size(240, 80).add(piece)?.render()?;
    let display = svg(&output)?;
    assert!(display.contains("edited") && !display.contains("first"));
    Ok(())
}

#[test]
fn a_hidden_inline_run_does_not_require_its_font() -> Result<()> {
    let hidden = Text::runs(vec![TextRun::from("unused").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing hidden inline family",
        )?])?),
    )])
    .layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let plot = Plot::drawing().size(320, 180).add(label(hidden)?)?;
    let group = plot.element_ref(ElementQuery::root())?;
    let child = plot.element_ref(ElementQuery::children(&group).role(ElementRole::Text))?;
    assert!(plot.render()?.text_metrics(&child)?.is_hidden());
    Ok(())
}

#[test]
fn marker_rule_picks_the_original_row_even_with_transparent_block_paint() -> Result<()> {
    use lichtung_plot::{data::SourceRows, Theme};
    let transparent = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .color(Color::rgba(0, 0, 0, 0.)?)?;
    let symbol = Element::text(ratio("marker").style(transparent));
    let marker = Element::markers(
        NumericValues::new("x", [150.]),
        NumericValues::new("y", [90.]),
        symbol,
    )?
    .marker_source_rows(SourceRows::new([42])?)?
    .transform(Transform2D::figure_px());
    let drawing = Plot::drawing().size(320, 180).add(marker)?;
    let root = drawing.element_ref(ElementQuery::root())?;
    let row = drawing
        .element_ref(ElementQuery::children(&root).role(ElementRole::Point))?
        .row_id(42);
    let frame = drawing.render_for_picking()?;
    let display = svg(frame.output())?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let group = doc
        .descendants()
        .find(|n| n.attribute("aria-label") == Some("marker"))
        .unwrap();
    let rule = group
        .descendants()
        .find(|n| n.has_tag_name("rect"))
        .unwrap();
    let value = |name| rule.attribute(name).unwrap().parse::<f64>().unwrap();
    let x = value("x") + value("width") / 2.;
    let y = value("y") + value("height") / 2.;
    let hits = frame.hit_test((x, y))?;
    assert!(hits
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&row)));
    Ok(())
}

#[test]
fn local_width_clips_rotated_text_along_page_height() -> Result<()> {
    use lichtung_plot::text::{TextAnchor, TextBounds, TextOverflow, TextRotation};
    let layout = TextLayout::default()
        .anchor(TextAnchor::top_left())
        .bounds(TextBounds::new(Some(12.), None, None)?)
        .rotation(TextRotation::vertical_down())
        .overflow(TextOverflow::clip());
    let drawing = Plot::drawing()
        .size(320, 180)
        .add(label(ratio("clip").layout(layout))?)?;
    let reference = drawing.element_ref(ElementQuery::root())?;
    let original = drawing.render()?;
    let metrics = original.text_metrics(&reference)?;
    assert!(metrics.visible_bounds().unwrap().height() <= 12.);
    assert!(metrics.page_ink_bounds().unwrap().height() > 12.);
    Ok(())
}

#[test]
fn decimal_cubic_fill_and_picking_agree_across_the_arch() -> Result<()> {
    use lichtung_plot::{elements::Path2D, style::FillRule};

    let arch = Path2D::new()
        .move_to(30., 200.1)?
        .cubic_to(130., 40., 230., 40., 330., 200.1)?
        .close();
    let plot = Plot::drawing().size(360, 240).add(
        Element::path(arch.clone())
            .transform(Transform2D::figure_px())
            .no_stroke()
            .fill_paint(Color::rgb(40, 110, 180)),
    )?;
    let frame = plot.render_for_picking()?;
    // x = 30 + 300t; y = 200.1 - 480.3t(1-t). Both crossings
    // matter even though the leading power coefficient nearly vanishes.
    for x in [50., 179., 300.] {
        let t = (x - 30.) / 300.;
        let inside = 139. > 200.1 - 480.3 * t * (1. - t);
        assert_eq!(arch.contains_point((x, 139.), FillRule::NonZero), inside);
        assert_eq!(!frame.hit_test((x, 139.))?.is_empty(), inside);
    }
    Ok(())
}

#[test]
fn clipped_dashed_cubic_has_no_ink_at_zero_width_butt_runs() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        elements::Path2D,
        style::{LinePattern, Stroke},
    };
    // The clip straddles station 37, within the space [7, 47]. A
    // nominally zero cubic reconstructed there can have nonzero tangents.
    let path = Path2D::new()
        .move_to(0., 10.)?
        .cubic_to(0., 110., 100., 110., 100., 10.)?;
    let clip =
        DataClip::path(Path2D::rect(0., 40., 12., 10.)?)?.transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(120, 120).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .clip(clip)
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 4.)?
                    .pattern(LinePattern::dashes([10., 30., 0., 10.], 3.)?),
            ),
        "link",
    )?;
    let frame = plot.render_for_picking()?;
    assert!(frame.hit_test((5., 46.))?.is_empty());
    assert!(frame
        .output()
        .drawn_element(&plot.element_ref("link")?)?
        .is_empty());
    Ok(())
}

#[test]
fn closed_stationary_dash_has_the_same_phase_in_pixels_and_picking() -> Result<()> {
    use lichtung_plot::{
        elements::Path2D,
        style::{LineCap, LinePattern, Stroke},
    };
    let path = Path2D::new()
        .move_to(25., 25.)?
        .close()
        .move_to(60., 80.)?
        .quad_to(60., 80., 60., 80.)?
        .move_to(20., 55.)?
        .quad_to(20., 55., 20., 55.)?
        .line_to(75., 55.)?;
    for (offset, on) in [(0., true), (11., false)] {
        let pen = Stroke::new(Color::rgb(0, 0, 0), 6.)?
            .cap(LineCap::Round)
            .pattern(LinePattern::dashes([10., 12.], offset)?);
        let frame = Plot::drawing()
            .size(96, 96)
            .add(
                Element::path(path.clone())
                    .transform(Transform2D::figure_px())
                    .no_fill()
                    .stroke(pen),
            )?
            .render_for_picking()?;
        let pixels = frame.output().pixels()?;
        // The close lies beyond the segment bounds; the quadratic has no travel.
        // The same zero-length segment must not fill a later dash gap.
        for (col, row, painted) in [(25_u16, 25_u16, on), (60, 80, on), (36, 55, !on)] {
            let (x, y) = (f64::from(col), f64::from(row));
            assert_eq!(!frame.hit_test((x, y))?.is_empty(), painted);
            assert_eq!(
                pixels.as_bytes()[usize::from(row) * pixels.stride() + usize::from(col) * 4] < 128,
                painted
            );
        }
    }
    Ok(())
}

#[test]
fn the_closed_dash_has_a_miter_where_the_last_and_first_runs_meet() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        elements::Path2D,
        style::{LineJoin, LinePattern, Stroke},
    };
    // Neither isolated butt cap reaches this patch outside the corner.
    let clip =
        DataClip::path(Path2D::rect(25., 25., 2., 2.)?)?.transform(Transform2D::figure_px())?;
    let ring = Element::path(Path2D::rect(30., 30., 100., 100.)?)
        .transform(Transform2D::figure_px())
        .clip(clip)
        .stroke(
            Stroke::new(Color::rgb(0, 0, 0), 12.)?
                .join(LineJoin::Miter)
                .pattern(LinePattern::dashes([10., 10.], 3.)?),
        );
    let plot = Plot::drawing().size(160, 160).add_named(ring, "ring")?;
    let frozen = plot.render()?.drawn_element(&plot.element_ref("ring")?)?;
    let ink = frozen.ink_bounds().expect("miter touches the clip");
    assert!(ink.left() < 27. && ink.top() < 27.);
    Ok(())
}

#[test]
fn infinite_guide_checks_the_selected_axis_instead_of_the_primary_scale() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisScale, AxisSide, SecondaryAxis},
        elements::{GuideSpec, Overlay},
    };
    let chart = Plot::scatter(
        NumericValues::new("x", [1., 10.]),
        NumericValues::new("y", [1., 5.]),
    )
    .x_scale(AxisScale::Log10)
    .y_limits(1., 5.)
    .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(-10., 10.)?)?;
    let rule = GuideSpec::line((0., 3.), 0.5)?;
    let frame = chart
        .clone()
        .add_with(
            Element::guide(rule.clone()),
            Overlay::default().x_axis(AxisSide::Top),
        )?
        .render_for_picking()?;
    let area = frame
        .output()
        .layout_report()?
        .rect(&lichtung_plot::layout::RectRef::plot_area(
            lichtung_plot::layout::PanelPath::root(),
        ))?;
    // The line on the independent axis passes through the panel center.
    let at = (
        area.left() + area.width() / 2.,
        area.top() + area.height() / 2.,
    );
    assert!(frame
        .hit_test(at)?
        .iter()
        .filter_map(|h| h.element())
        .any(|m| m.role() == ElementRole::ReferenceLine));
    let error = chart.guide(rule).render().unwrap_err().to_string();
    assert!(error.contains("nonlinear"), "{error}");
    Ok(())
}

#[test]
fn composed_statistical_marks_publish_the_same_frozen_sample() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::DataRole,
        elements::{after_stat, DrawnSelector, MappingExpression},
        stats::{Stat, StatField},
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let field = StatField::numeric("response")?;
    let value = after_stat(&field);
    let stat = Stat::function([field.clone()], move |group| {
        counter.fetch_add(1, Ordering::Relaxed);
        group
            .result()
            .numeric(&field, group.numeric(DataRole::Y)?)?
            .members([Some(group.take([0])?), Some(group.take([1])?)])
    })?;
    let layer = Layer::new([
        Element::line().x(value.clone()).y(value.clone()),
        Element::point().x(value.clone()).y(value.clone()),
        Element::segment(
            MappingExpression::literal(0.),
            value.clone(),
            value.clone(),
            value.clone(),
        )
        .line_color(value),
    ])
    .stat(stat)?
    .y(NumericValues::new("y", [1., 2.]))?;
    let run = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(layer)?
        .x_limits(-1., 3.)
        .y_limits(0., 3.)
        .render_with_results()?;
    for role in [ElementRole::Point, ElementRole::Line] {
        assert!(!run
            .output()
            .select_drawn(&DrawnSelector::new().role(role))?
            .is_empty());
    }
    // Isolate the actual strokes so a color guide cannot satisfy the assertion.
    let segments = run
        .output()
        .select_drawn(&DrawnSelector::new().role(ElementRole::Segment))?;
    let ink = svg(&Plot::drawing().add(Element::frozen(segments))?.render()?)?;
    let doc = roxmltree::Document::parse(&ink).unwrap();
    let colors: std::collections::HashSet<_> = doc
        .descendants()
        .filter_map(|node| node.attribute("stroke"))
        .filter(|color| *color != "none")
        .collect();
    assert_eq!(colors.len(), 2);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    Ok(())
}
