use lichtung_plot::{
    composition::Placement,
    coordinates::Transform2D,
    elements::{
        CustomElementCallback, CustomElementScope, Element, ElementEdit, ElementQuery, ElementRole,
        Layer,
    },
    output::Format,
    recipe::{Bindings, RecipeFigure},
    scales::ColorChannel,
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

fn ratio_svg(out: &Output, alt: &str) -> Result<String> {
    let display = svg(out)?;
    assert!(!display.contains(r"\frac"));
    let doc = roxmltree::Document::parse(&display).unwrap();
    let mut groups = doc
        .descendants()
        .filter(|n| n.attribute("aria-label") == Some(alt));
    let group = groups.next().expect(alt);
    assert!(groups.next().is_none());
    let visible: String = group
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(visible, "Ratio 1123");
    assert!(group
        .descendants()
        .any(|n| n.has_tag_name("rect") && n.attribute("fill") == Some("#113355")));
    Ok(display)
}

#[test]
fn native_rich_element_survives_edit_placement_and_reextraction() -> Result<()> {
    let fresh = label(ratio("original"))?;
    let drawing = Plot::drawing().size(320, 180).add(fresh.clone())?;
    let owner = drawing.element_ref(ElementQuery::root())?;
    let reference = drawing.element_ref(ElementQuery::children(&owner).role(ElementRole::Text))?;
    let drawing = drawing.edit_elements([owner.clone()], [ElementEdit::opacity(0.6)?])?;
    let original = drawing.render()?;
    let metrics = original.text_metrics(&reference)?;
    assert_eq!(
        metrics,
        original.text_metrics(lichtung_plot::TextTarget::Element(owner))?
    );
    assert_eq!(
        metrics,
        original.compose([])?.output().text_metrics(&reference)?
    );
    let base = Plot::drawing().size(320, 180).render()?;
    ratio_svg(
        base.compose([Placement::at(fresh, (0., 0.))?])?.output(),
        "original",
    )?;
    let original_png = original.encode(Format::png())?;
    let piece = original.drawn_element(&reference)?;
    let replay = Plot::drawing().size(320, 180).add(piece)?.render()?;
    ratio_svg(&replay, "original")?;
    assert_eq!(
        original_png.as_ref(),
        replay.encode(Format::png())?.as_ref()
    );
    assert!(drawing
        .clone()
        .edit_elements(
            [reference.clone()],
            [ElementEdit::text(Text::math(r"\unknown"))]
        )
        .is_err());
    let edited = drawing.edit_elements(
        [reference.clone()],
        [
            ElementEdit::text(ratio("replacement")),
            ElementEdit::text_color(Some(ColorChannel::fixed(Color::rgb(1, 2, 3)))),
        ],
    )?;
    let out = edited.get_recipe()?.build()?.render()?;
    // Rebuilding creates a new owner even when the declaration is identical.
    assert!(out
        .text_metrics(&reference)
        .unwrap_err()
        .to_string()
        .contains("foreign"));
    let replaced = edited.replace_element(&reference, label(ratio("replacement"))?)?;
    assert!(replaced
        .render()?
        .text_metrics(&reference)
        .unwrap_err()
        .to_string()
        .contains("stale"));
    let display = ratio_svg(&out, "replacement")?;
    assert!(display.contains("#010203") && !display.contains("original"));
    ratio_svg(&original, "original")?;
    Ok(())
}

#[test]
fn callback_trees_are_validated_then_prepared_once_per_operation() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let layer = Layer::new([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |_| {
            let text = match counter.fetch_add(1, Ordering::Relaxed) {
                0 => Text::math(r"\bad")
                    .layout(TextLayout::default().visibility(TextVisibility::hidden())),
                1 => Text::runs(vec![TextRun::from("unavailable").style(
                    TextRunStyle::default().family(FontStack::new([FontFamily::named(
                        "Missing callback family",
                    )?])?),
                )]),
                _ => ratio("retry"),
            };
            Ok(vec![Element::group([label(text)?])])
        }),
    )])
    .x(NumericValues::new("x", [1.]))?
    .y(NumericValues::new("y", [1.]))?;
    let drawing = Plot::drawing().size(320, 180).add(layer)?;
    assert!(drawing.get_recipe().is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let err = drawing.render().unwrap_err().to_string();
    assert!(err.contains("text run [0]"), "{err}");
    assert!(drawing.render().is_err());
    let out = drawing.render()?;
    ratio_svg(&out, "retry")?;
    assert_eq!(calls.load(Ordering::Relaxed), 3);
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
fn template_row_edits_use_the_same_source_row_for_preparation_and_capture() -> Result<()> {
    use lichtung_plot::{data::SourceRows, plots::LabelEndpoints};
    let visibility = TextVisibility::every(2, 0, LabelEndpoints::None)?;
    let x = NumericValues::new("x", [90., 170., 230.]);
    let y = NumericValues::new("y", [60., 90., 110.]);
    let rows = SourceRows::new([23, 17, 11])?;
    let layer = Layer::new([Element::text(
        Text::new("").layout(TextLayout::default().visibility(visibility)),
    )])
    .transform(Transform2D::figure_px())?
    .x(x.clone())?
    .y(y.clone())?
    .source_rows(rows.clone())?
    .text(CategoryValues::new("label", ["a", "b", "c"])?)?;
    let drawing = Plot::drawing().size(320, 180).add(layer)?;
    let root = drawing.element_ref(ElementQuery::root())?;
    let reference = drawing.element_ref(ElementQuery::children(&root).role(ElementRole::Text))?;
    let drawing =
        drawing.edit_elements([reference.row_id(23)], [ElementEdit::text(ratio("row"))])?;
    let bindings = Bindings::new()
        .bind("layer_0_x", x)?
        .bind("layer_0_y", y)?
        .bind("layer_0_source_rows", rows)?
        .bind(
            "layer_0_text",
            CategoryValues::new("label", ["old", "skipped", "$x_2$"])?,
        )?;
    let RecipeFigure::Drawing(drawing) = drawing.get_recipe()?.build_with(&bindings)? else {
        panic!("expected drawing")
    };
    let root = drawing.element_ref(ElementQuery::root())?;
    let reference = drawing.element_ref(ElementQuery::children(&root).role(ElementRole::Text))?;
    let first = reference.row_id(23);
    let frame = drawing.render_for_picking()?;
    let display = ratio_svg(frame.output(), "row")?;
    assert!(display.contains("$x_2$") && !display.contains("old") && !display.contains("skipped"));
    let output = frame.output();
    let hidden = drawing
        .clone()
        .edit_elements([root.clone()], [ElementEdit::visible(false)])?
        .render()?;
    assert!(hidden.text_metrics(&first)?.is_hidden());
    assert!(hidden.drawn_element(&reference).is_err());
    assert!(output
        .text_metrics(&reference)
        .unwrap_err()
        .to_string()
        .contains("row_slot"));
    assert_eq!(
        output.text_metrics(&first)?,
        output.text_metrics(root.row_slot(0))?
    );
    assert!(output.text_metrics(reference.row_id(17))?.is_hidden());
    assert!(output.text_metrics(reference.row_slot(3)).is_err());
    assert!(
        output
            .text_metrics(reference.row_slot(2))?
            .visible_bounds()
            .unwrap()
            .left()
            > 180.
    );
    let piece = frame.output().drawn_element(&first)?;
    let out = Plot::drawing().size(320, 180).add(piece)?.render()?;
    assert!(!ratio_svg(&out, "row")?.contains("$x_2$"));
    assert!(frame
        .elements()
        .iter()
        .any(|el| el.reference() == Some(&first)));
    Ok(())
}

fn styled_axis_elements(
    layout: TextLayout,
    hidden: &Text,
) -> Result<Plot<lichtung_plot::kind::Scatter>> {
    use lichtung_plot::{
        elements::{ElementEditField, LayerSlot, Overlay},
        layout::Anchor,
        TextSyntax, Theme,
    };
    let scatter = || {
        Plot::scatter(
            NumericValues::new("x", [1., 3.]),
            NumericValues::new("y", [1., 3.]),
        )
        .size(420, 300)
    };
    let named = || Overlay::default().name("notes");
    let leaf = |plot: &Plot<lichtung_plot::kind::Scatter>, slot| -> Result<_> {
        let layer = plot.element_ref(LayerSlot::Added(slot))?;
        let group = plot.element_ref(ElementQuery::children(&layer))?;
        Ok(plot.elements(ElementQuery::children(&group))?[0].clone())
    };
    let block = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(13.)?;
    let donor = scatter().add_with(
        Element::group([
            Element::text(ratio("donor").style(block.clone()).layout(layout.clone()))
                .anchor(Anchor::TopLeft)
                .at((54., 87.), Transform2D::data())?,
            Element::text("donor"),
        ]),
        named(),
    )?;
    let first = leaf(&donor, 0)?;
    let donor = donor.edit_elements([first], [ElementEdit::font_size(17.)?])?;
    let style = super::annotation_style(&donor)?;
    let current = Text::from_markup(r"Ratio $\frac{11}{23}$", TextSyntax::Mathtext)?
        .alt_text("on axes")
        .layout(layout);
    let receiving = |element: Element| -> Result<_> {
        scatter()
            .add(Element::text("decoy").at((1., 1.), Transform2D::data())?)?
            .add_with(Element::group([element, label(hidden.clone())?]), named())
    };
    let bad = receiving(Element::group([label(ratio("wrong"))?]))?
        .apply_style(&style)
        .err()
        .unwrap()
        .to_string();
    assert!(
        bad.contains("added_layers[0]") && bad.contains("element_path"),
        "{bad}"
    );
    let plot = receiving(
        Element::text(current)
            .anchor(Anchor::Center)
            .at((2., 2.), Transform2D::data())?,
    )?;
    let first = leaf(&plot, 1)?;
    let plot = plot.apply_style(&style)?;
    let props = plot.element_properties(&first)?;
    assert_eq!(props.placement_anchor()?, Some(Anchor::Center));
    assert_eq!(props.font_size()?, Some(17.));
    let text = props.text()?.unwrap();
    assert_eq!(text.get_style(), Some(&block));
    assert_eq!(text.get_markup_source(), None);
    assert_eq!(text.parts()[1].get_source(), Some(r"\frac{11}{23}"));
    let cleared = plot.clone().edit_elements(
        [first.clone()],
        [ElementEdit::clear(ElementEditField::FontSize)],
    )?;
    assert_eq!(cleared.element_properties(&first)?.font_size()?, Some(13.));
    assert!(cleared
        .edit_elements([first], [ElementEdit::clear(ElementEditField::Text)])
        .is_err());
    Ok(plot)
}

#[test]
fn plot_uses_selected_axes_and_excludes_hidden_inline_families() -> Result<()> {
    use lichtung_plot::{
        coordinates::{DataCoordinate, DataPosition},
        layout::{FacetSpec, PanelPath},
        text::TextOrientation,
    };
    let point = |y| -> Result<_> {
        Ok(DataPosition::new(
            DataCoordinate::numeric(2.)?,
            DataCoordinate::numeric(y)?,
        ))
    };
    let layout =
        TextLayout::default().orientation(TextOrientation::data_direction(point(1.)?, point(3.)?));
    let hidden = Text::runs(vec![TextRun::from("unused").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing hidden inline family",
        )?])?),
    )])
    .layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let plot = styled_axis_elements(layout, &hidden)?;
    let layer = plot.element_ref(lichtung_plot::elements::LayerSlot::Added(1))?;
    let group = plot.element_ref(ElementQuery::children(&layer))?;
    let children = plot.elements(ElementQuery::children(&group))?;
    let out = plot.render()?;
    assert!(out
        .text_metrics(&layer)
        .unwrap_err()
        .to_string()
        .contains("multiple text"));
    assert!(out
        .text_metrics(&group)
        .unwrap_err()
        .to_string()
        .contains("not a text"));
    assert!(out.text_metrics(&children[1])?.is_hidden());
    let [(x, y), (u, v)] = out.text_metrics(&children[0])?.lines()[0]
        .page_baseline()
        .unwrap();
    assert!((x - u).abs() < 1e-9 && y > v);
    ratio_svg(&out, "on axes")?;

    // The exact same text leaf is painted in both panels.
    let faceted = plot
        .size(840, 320)
        .facet(FacetSpec::column(CategoryValues::new("panel", ["a", "b"])?))
        .render()?;
    let leaf = &children[0];
    assert!(faceted
        .text_metrics(leaf)
        .unwrap_err()
        .to_string()
        .contains("PanelPath"));
    let left = faceted.text_metrics_in(&PanelPath::root().facet("a"), leaf)?;
    let right = faceted.text_metrics_in(&PanelPath::root().facet("b"), leaf)?;
    assert!(
        left.page_logical_bounds().unwrap().left() < right.page_logical_bounds().unwrap().left()
    );
    Ok(())
}

#[test]
fn marker_rule_picks_the_original_row_even_with_transparent_block_paint() -> Result<()> {
    use lichtung_plot::{
        data::SourceRows,
        text::{TextFit, TextRotation},
        Theme,
    };
    let style = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .color(Color::rgba(0, 0, 0, 0.)?)?
        .font_size(36.)?;
    let symbol = Element::text(
        ratio("marker").style(style).layout(
            TextLayout::default()
                .rotation(TextRotation::vertical_down())
                .fit(TextFit::range(16., 18.)?),
        ),
    );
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
    let text = group
        .descendants()
        .find(|n| n.has_tag_name("text"))
        .unwrap();
    assert_eq!(text.attribute("font-size"), Some("18"));
    let x = value("x") + value("width") / 2.;
    let y = value("y") + value("height") / 2.;
    let point = (150. - (y - 90.), 90. + (x - 150.));
    let hits = frame.hit_test(point)?;
    assert!(hits
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&row)));
    let piece = frame.output().drawn_element(&row)?;
    let bounds = piece.ink_bounds().unwrap();
    assert!(
        bounds.top() > 90. && bounds.top() < point.1 && bounds.top() + bounds.height() > point.1
    );
    Ok(())
}

#[test]
fn local_bounds_clip_the_actual_rotated_text_and_survive_frozen_translation() -> Result<()> {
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
    let clipped = drawing
        .clone()
        .edit_elements([reference.clone()], [ElementEdit::text_offset((500., 0.))?])?
        .render()?
        .text_metrics(&reference)?;
    assert!(clipped.page_ink_bounds().is_some() && clipped.visible_bounds().is_none());
    assert!(metrics.visible_bounds().unwrap().height() <= 12.);
    assert!(metrics.page_ink_bounds().unwrap().height() > 12.);
    let piece = original.drawn_element(&reference)?;
    let bounds = piece.ink_bounds().unwrap();
    assert!(bounds.top() >= 90. && bounds.top() + bounds.height() <= 102.);
    let shifted = Plot::drawing()
        .size(320, 240)
        .add(Element::frozen(piece).offset(0., 40.)?)?;
    let out = shifted.render()?;
    let moved = out
        .drawn_element(&shifted.element_ref(ElementQuery::root())?)?
        .ink_bounds()
        .unwrap();
    assert!((moved.top() - bounds.top() - 40.).abs() < 0.01);
    assert!((moved.height() - bounds.height()).abs() < 0.01);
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
fn frozen_closed_ink_respects_the_fill_hole_and_dash_across_the_join() -> Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        elements::Path2D,
        style::{FillRule, LineJoin, LinePattern, Stroke},
    };
    let path = Path2D::rect(30., 30., 100., 100.)?
        .extend_path(&Path2D::rect(60., 60., 40., 40.)?)
        .fill_rule(FillRule::EvenOdd);
    let ring = Element::path(path)
        .transform(Transform2D::figure_px())
        .fill_paint(Color::rgb(0, 120, 0))
        .stroke(
            Stroke::new(Color::rgb(0, 0, 0), 12.)?
                .join(LineJoin::Miter)
                .pattern(LinePattern::dashes([10., 10.], 3.)?),
        );
    // The initial and terminal on intervals meet at (30,30).
    // Neither isolated butt cap would reach the outside miter.
    for (x, y, painted) in [(80., 80., false), (42., 27., false), (26., 26., true)] {
        let clip = DataClip::path(Path2D::rect(x - 1., y - 1., 2., 2.)?)?
            .transform(Transform2D::figure_px())?;
        let plot = Plot::drawing()
            .size(160, 160)
            .add_named(ring.clone().clip(clip), "ring")?;
        let frame = plot.render_for_picking()?;
        assert_eq!(!frame.hit_test((x, y))?.is_empty(), painted, "{x} {y}");
        let frozen = frame.output().drawn_element(&plot.element_ref("ring")?)?;
        assert_eq!(!frozen.is_empty(), painted, "{x} {y}");
    }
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
    .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(-10., 10.)?)?;
    let rule = GuideSpec::line((-3., 2.), 0.5)?;
    let frame = chart
        .clone()
        .add_with(
            Element::guide(rule.clone()),
            Overlay::default().x_axis(AxisSide::Top),
        )?
        .render_for_picking()?;
    assert!(frame
        .elements()
        .iter()
        .any(|m| m.role() == ElementRole::ReferenceLine));
    assert!(chart.guide(rule).render().is_err());
    Ok(())
}

#[test]
fn composed_statistical_curve_and_points_publish_the_same_frozen_sample() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{DataPayload, DataRole, SourceRows},
        elements::{after_stat, LayerSlot},
        layout::PanelPath,
        stats::{ScientificResult, Stat, StatField},
        style::{Paint, Stroke},
        Canvas,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let index = StatField::numeric("position")?;
    let estimate = StatField::numeric("estimate")?.unit("mm")?;
    let line = Element::line()
        .x(after_stat(&index))
        .y(after_stat(&estimate))
        .stroke(Stroke::new(Color::rgb(9, 38, 87), 1.5)?);
    let point = Element::point()
        .x(after_stat(&index))
        .y(after_stat(&estimate))
        .fill(Paint::solid(Color::rgb(187, 34, 68)));
    let counter = calls.clone();
    let response = estimate.clone();
    let stat = Stat::function([index.clone(), estimate.clone()], move |group| {
        counter.fetch_add(1, Ordering::Relaxed);
        let y = group.numeric(DataRole::Y)?;
        let means = y
            .iter()
            .collect::<Option<Vec<_>>>()
            .unwrap()
            .chunks_exact(2)
            .map(|pair| f64::midpoint(pair[0], pair[1]))
            .collect::<Vec<_>>();
        group
            .result()
            .numeric(&index, NumericValues::new("distance", [2., 4.]))?
            .numeric(&response, NumericValues::new("height", means).unit("cm")?)?
            .members([Some(group.take([0, 1])?), Some(group.take([2, 3])?)])
    })?;
    let layer = Layer::new([line, point])
        .stat(stat)?
        .y(NumericValues::new("observation", [1., 3., 2., 6., 3., 5., 6., 8.]).unit("cm")?)?
        .group(CategoryValues::new(
            "group",
            ["a", "b", "a", "b", "a", "b", "a", "b"],
        )?)?
        .source_rows(SourceRows::new([10, 20, 30, 40, 50, 60, 70, 80])?)?;
    let drawing = Plot::drawing().axes([AxisRef::X, AxisRef::Y])?.add(layer)?;
    assert!(drawing.get_recipe().is_err());
    let page = Canvas::grid(1, 1)?.panel(0, 0, drawing)?;
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let rendered = page.render_with_results()?;
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let panel = PanelPath::root().panel(0, 0);
    let owner = page.element_ref(
        ElementQuery::root()
            .slot(LayerSlot::Added(0))
            .panel(panel.clone()),
    )?;
    drop(page);
    assert_eq!(rendered.results().len(), 2);
    for (entry, (expected, rows)) in rendered
        .results()
        .iter()
        .zip([([15., 45.], [50, 70]), ([45., 65.], [60, 80])])
    {
        assert_eq!(entry.panel(), &panel);
        assert_eq!(entry.layers(), std::slice::from_ref(&owner));
        let ScientificResult::Stat(result) = entry.value() else {
            panic!("statistical layer")
        };
        let DataPayload::Numeric(column) = result.values(&estimate)? else {
            panic!("numeric estimate")
        };
        assert_eq!(column.iter().flatten().collect::<Vec<_>>(), expected);
        let relation = result.get_members(&estimate)?[1].as_ref().unwrap();
        assert_eq!(
            relation.entries()[0]
                .members()
                .unwrap()
                .iter()
                .filter_map(lichtung_plot::data::SourceMember::row_id)
                .collect::<Vec<_>>(),
            rows
        );
    }
    let display = svg(rendered.output())?.to_ascii_lowercase();
    assert_eq!(display.matches("stroke=\"#092657\"").count(), 2);
    assert_eq!(display.matches("fill=\"#bb2244\"").count(), 4);
    assert!(rendered
        .output()
        .encode(Format::pdf())?
        .starts_with(b"%PDF"));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn rebound_point_masses_publish_and_pick_the_same_observations() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{DataPayload, SourceRows},
        elements::{after_stat, MemberKey},
        scales::SizeScale,
        stats::{CountPointsField as Field, ScientificResult, Stat},
        style::Paint,
    };
    let dot = Element::point()
        .point_size(
            after_stat(Field::Prop),
            SizeScale::area(0., 10.)?.domain(0., 1.)?,
        )
        .fill(Paint::solid(Color::rgb(33, 68, 112)));
    let original = Layer::new([dot])
        .stat(Stat::count_points().omit_null()?)?
        .x(NumericValues::new("x", [1., 2.]))?
        .y(NumericValues::new("y", [2., 3.]))?
        .weights(NumericValues::new("w", [1., 1.]))?
        .source_rows(SourceRows::new([6, 7])?)?;
    let recipe = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(original)?
        .get_recipe()?;
    let next = Bindings::new()
        .bind("layer_0_x", NumericValues::new("x", [1., 1., 2., 3., 4.]))?
        .bind("layer_0_y", NumericValues::new("y", [2., 2., 3., 4., 5.]))?
        .bind(
            "layer_0_weights",
            NumericValues::nullable("w", [Some(1.), Some(3.), Some(1.), Some(0.), None]),
        )?
        .bind("layer_0_source_rows", SourceRows::new([41, 7, 30, 90, 12])?)?;
    let RecipeFigure::Drawing(drawing) = recipe.build_with(&next)? else {
        panic!("expected drawing")
    };
    let prepared = drawing.stat_result()?;
    let DataPayload::Numeric(shares) = prepared.values(Field::Prop)? else {
        panic!("shares")
    };
    assert_eq!(shares.iter().flatten().collect::<Vec<_>>(), [0.8, 0.2, 0.]);
    assert!(prepared.domains()[0].source_rows().is_none());
    let freeze = drawing.render_with_results()?;
    let ScientificResult::Stat(result) = freeze.results()[0].value() else {
        panic!("count result")
    };
    assert_eq!(
        result.get_members(Field::Count)?[2]
            .as_ref()
            .unwrap()
            .entries()[0]
            .members()
            .unwrap()[0]
            .row_id(),
        Some(90)
    );
    let frame = drawing.render_for_picking()?;
    let first = MemberKey::index([0])?;
    let hit = frame
        .elements()
        .iter()
        .find(|item| item.member_key() == Some(&first))
        .expect("first point");
    assert_eq!(hit.source_rows().unwrap().as_slice(), &[41, 7]);
    assert_eq!(
        hit.source_members().unwrap().entries()[0]
            .members()
            .unwrap()
            .len(),
        2
    );
    assert!(hit.reference().is_none());
    let bounds = hit.visible_bounds().expect("visible mass");
    let inside = (
        bounds.left() + bounds.width() * 0.5,
        bounds.top() + bounds.height() * 0.5,
    );
    let picked = frame.hit_test(inside)?;
    assert!(picked.iter().any(|h| h.source_members().is_some()
        && h.source_rows().is_some_and(|ids| ids.as_slice() == [41, 7])));
    let display = svg(freeze.output())?.to_ascii_lowercase();
    assert_eq!(display.matches("fill=\"#214470\"").count(), 2);
    let document = roxmltree::Document::parse(&display).unwrap();
    assert!(document
        .descendants()
        .any(|node| node.has_tag_name("text") && node.text() == Some("prop")));
    Ok(())
}

#[test]
fn horizontal_bar_publishes_frozen_variance_in_the_declared_area_unit() -> Result<()> {
    use lichtung_plot::{
        data::{DataPayload, SourceRows},
        plots::BarInput,
        stats::{ErrorBar, ScientificResult, Summary, SummaryField as Field},
        Canvas,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let variance = Summary::function(move |sample| {
        counter.fetch_add(1, Ordering::Relaxed);
        assert_eq!(sample.get_unit().unwrap().expression(), "mm");
        let [a, b] = sample.values() else {
            panic!("paired measurements")
        };
        Ok((a - b).powi(2) / 4.)
    });
    let interval = ErrorBar::function(|sample| {
        let estimate = sample.estimate().expect("variance before conversion");
        Ok(Some((estimate / 2., estimate * 2.)))
    });
    let input = BarInput::samples(NumericValues::new("depth", [1., 0., 5., 6.]).unit("mm")?)
        .statistic(variance)
        .error_bar(interval);
    let bars = Plot::horizontal_bar(CategoryValues::new("site", ["A", "B", "A", "B"])?, input)
        .source_rows(SourceRows::new([41, 7, 29, 13])?)
        .x_unit("mm²")?
        .x_target_unit("cm²")?;
    // Restoring a built-in estimate cannot silently relabel lengths as areas.
    assert!(bars.clone().statistic(Summary::Mean).is_err());
    let page = Canvas::grid(1, 1)?.panel(0, 0, bars)?;
    let rendered = page.render_with_results()?;
    drop(page);
    let [entry] = rendered.results() else {
        panic!("one bar layer")
    };
    let ScientificResult::Stat(result) = entry.value() else {
        panic!("cell estimates")
    };
    for (field, expected) in [
        (Field::Estimate, [0.04, 0.09]),
        (Field::Lower, [0.02, 0.045]),
        (Field::Upper, [0.08, 0.18]),
    ] {
        let DataPayload::Numeric(column) = result.values(field)? else {
            panic!("numeric result")
        };
        assert!(column
            .get_unit()
            .unwrap()
            .same_representation(&lichtung_plot::units::Unit::parse("cm²")?));
        assert_eq!(column.len(), 2);
        for (actual, want) in column.iter().zip(expected) {
            assert!((actual.unwrap() - want).abs() < 1e-12);
        }
    }
    let relation = result.get_members(Field::Upper)?[1].as_ref().unwrap();
    assert_eq!(
        relation.entries()[0]
            .members()
            .unwrap()
            .iter()
            .filter_map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [7, 13]
    );
    assert!(svg(rendered.output())?.contains("<svg"));
    assert!(rendered
        .output()
        .encode(Format::pdf())?
        .starts_with(b"%PDF"));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn published_summary_draws_one_ribbon_per_mass_from_the_same_reduction() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{DataPayload, SourceRows},
        elements::{after_stat, DrawnSelector, LayerSlot, MemberKey},
        layout::PanelPath,
        stats::{
            DisplayInterval, IntervalField as I, IntervalMethod, ScientificResult, Stat, Summary,
            SummaryField as S,
        },
        Canvas,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let center = Summary::function(move |g| {
        count.fetch_add(1, Ordering::Relaxed);
        Ok(f64::midpoint(g.values()[0], g.values()[1]))
    });
    let band = Element::ribbon(after_stat(I::Lower), after_stat(I::Upper)).x(after_stat(I::X));
    let line = Element::line().y(after_stat(S::Estimate));
    let stat = Stat::summary(center).interval(DisplayInterval::levels(
        [0.5, 1.],
        IntervalMethod::Quantile,
    )?);
    let layer = Layer::new([band, line])
        .stat(stat)?
        .x(NumericValues::new("day", [2., 1., 2., 1.]))?
        .y(NumericValues::new("response", [3., 0., 7., 8.]))?
        .source_rows(SourceRows::new([3, 5, 11, 17])?)?;
    let scene = Plot::drawing().axes([AxisRef::X, AxisRef::Y])?.add(layer)?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, scene)?;
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let run = page.render_with_results()?;
    drop(page);
    let [entry] = run.results() else {
        panic!("one scientific group")
    };
    let ScientificResult::Stat(result) = entry.value() else {
        panic!("summary tables")
    };
    let numbers = |field: lichtung_plot::stats::StatField| -> Result<Vec<f64>> {
        let DataPayload::Numeric(v) = result.values(field)? else {
            panic!("numeric column")
        };
        Ok(v.iter().flatten().collect())
    };
    assert_eq!(numbers(S::Estimate.into())?, [4., 5.]);
    assert_eq!(result.interval_method(), Some(IntervalMethod::Quantile));
    assert_eq!(result.intervals_nested(), Some(true));
    assert_eq!(numbers(I::Level.into())?, [0.5, 0.5, 1., 1.]);
    assert_eq!(numbers(I::Lower.into())?, [2., 4., 0., 3.]);
    assert_eq!(numbers(I::Upper.into())?, [6., 6., 8., 7.]);
    let ids = |field: lichtung_plot::stats::StatField, slot: usize| -> Result<Vec<usize>> {
        let source = result.get_members(field)?[slot].as_ref().unwrap();
        Ok(source.entries()[0]
            .members()
            .unwrap()
            .iter()
            .filter_map(lichtung_plot::data::SourceMember::row_id)
            .collect())
    };
    assert_eq!(ids(S::X.into(), 0)?, [5, 17]);
    assert_eq!(ids(I::X.into(), 2)?, [5, 17]);
    let frozen_band = |level: f64| {
        let selector = DrawnSelector::new()
            .panel(PanelPath::root().panel(0, 0))
            .slot(LayerSlot::Added(0))
            .role(ElementRole::Band)
            .member(MemberKey::level(level)?);
        run.output().select_drawn(&selector)
    };
    let inner = frozen_band(0.5)?;
    let outer = frozen_band(1.)?;
    assert!(!inner.is_empty() && outer.height() > inner.height());
    assert!(svg(run.output())?.contains("<svg"));
    assert!(run.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn published_density_layers_share_coordinates_only_within_their_own_plot() -> Result<()> {
    use lichtung_plot::{
        data::{DataPayload, SourceMember, SourceRows},
        elements::{after_stat, DrawnSelector, LayerSlot, Overlay},
        layout::{FacetSpec, PanelPath},
        stats::{
            Bandwidth, DensityField as F, DistributionNormalization, DistributionScope, Kernel,
            ScientificResult, Stat,
        },
        Canvas,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let width = Bandwidth::function(move |sample| {
        count.fetch_add(1, Ordering::Relaxed);
        assert_eq!(sample.values().len(), 1);
        Ok(1.)
    });
    let spec = Stat::density(width)
        .kernel(Kernel::Triangular)
        .grid_scope(DistributionScope::Plot)
        .normalization(DistributionNormalization::Pooled)
        .cumulative(true);
    let plot = |offset: f64| -> Result<_> {
        let curve = Element::line().y(after_stat(F::Density));
        let layer = Layer::new([curve])
            .stat(spec.clone())?
            .x(NumericValues::new(
                "distance",
                [offset + 2., offset, offset + 7.],
            ))?
            .weights(NumericValues::new("mass", [3., 1., 0.]))?
            .source_rows(SourceRows::new([71, 83, 95])?)?;
        Plot::scatter(
            NumericValues::new("x", [offset, offset + 2.]),
            NumericValues::new("y", [0., 0.]),
        )
        .facet(FacetSpec::column(CategoryValues::new("site", ["a", "b"])?))
        .add_with(
            layer,
            Overlay::split(CategoryValues::new("site", ["b", "a", "b"])?),
        )
    };
    let page = Canvas::grid(2, 1)?
        .panel(0, 0, plot(0.)?)?
        .panel(1, 0, plot(10.)?)?;
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let run = page.render_with_results()?;
    drop(page);
    assert_eq!(run.results().len(), 4);
    for row in 0..2 {
        let mut grid = None;
        let offset = if row == 0 { 0. } else { 10. };
        for (site, mass, ids) in [("a", 0.25, &[83][..]), ("b", 0.75, &[71, 95][..])] {
            let panel = PanelPath::root().panel(row, 0).facet(site);
            let entry = run.results().iter().find(|v| v.panel() == &panel).unwrap();
            let ScientificResult::Stat(result) = entry.value() else {
                panic!("density layer")
            };
            let DataPayload::Numeric(x) = result.values(F::X)? else {
                panic!("grid")
            };
            let x = x.iter().flatten().collect::<Vec<_>>();
            assert_eq!((x[0], x[x.len() - 1]), (offset - 3., offset + 5.));
            if let Some(previous) = grid.replace(x) {
                assert_eq!(grid.as_ref(), Some(&previous));
            }
            let DataPayload::Numeric(cdf) = result.values(F::Cumulative)? else {
                panic!("probability")
            };
            assert_eq!(cdf.iter().flatten().last(), Some(mass));
            let relation = result.get_members(F::Density)?[0].as_ref().unwrap();
            assert_eq!(
                relation.entries()[0]
                    .members()
                    .unwrap()
                    .iter()
                    .filter_map(SourceMember::row_id)
                    .collect::<Vec<_>>(),
                ids
            );
            let selector = DrawnSelector::new()
                .panel(panel)
                .slot(LayerSlot::Added(0))
                .role(ElementRole::Line);
            let curve = run.output().select_drawn(&selector)?;
            assert!(!curve.is_empty() && curve.height() > 0.);
        }
    }
    assert!(svg(run.output())?.contains("<svg"));
    assert!(run.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    assert_eq!(calls.load(Ordering::Relaxed), 4);
    Ok(())
}

#[test]
fn published_bin_rates_size_points_by_admitted_record_count() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{DataPayload, SourceRows},
        elements::{after_stat, DrawnSelector, MemberKey},
        layout::PanelPath,
        scales::SizeScale,
        stats::{BinField as F, HistogramBins, ScientificResult, Stat},
        Canvas,
    };
    let points = Element::point().y(after_stat(F::Density)).point_size(
        after_stat(F::Count),
        SizeScale::area(0., 10.)?
            .domain(0., 3.)?
            .domain_unit("count")?,
    );
    let line = Element::line().y(after_stat(F::Density));
    let layer = Layer::new([line, points])
        .stat(Stat::bin(HistogramBins::edges(vec![0., 1., 3.])?))?
        .x(NumericValues::new("distance", [-1., 0., 1., 2., 3., 4.]).unit("mm")?)?
        .weights(NumericValues::new("mass", [100., 2., 0., 3., 1., 100.]).unit("g")?)?
        .source_rows(SourceRows::new([7, 13, 17, 23, 29, 37])?)?;
    let plot = Plot::drawing().axes([AxisRef::X, AxisRef::Y])?.add(layer)?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, plot)?;
    let run = page.render_with_results()?;
    drop(page);
    let [entry] = run.results() else {
        panic!("both marks must use one table")
    };
    let ScientificResult::Stat(bins) = entry.value() else {
        panic!("bin table")
    };
    let DataPayload::Numeric(density) = bins.values(F::Density)? else {
        panic!("numeric density")
    };
    assert_eq!(
        density.iter().flatten().collect::<Vec<_>>(),
        [1. / 3., 1. / 3.]
    );
    let DataPayload::Numeric(mass) = bins.values(F::Mass)? else {
        panic!("weighted masses")
    };
    assert_eq!(mass.get_unit().unwrap().expression(), "g");
    assert_eq!(mass.iter().flatten().collect::<Vec<_>>(), [2., 4.]);
    let panel = PanelPath::root().panel(0, 0);
    let point = |lo, hi| {
        run.output().select_drawn(
            &DrawnSelector::new()
                .panel(panel.clone())
                .role(ElementRole::Point)
                .member(MemberKey::bin(lo, hi)?),
        )
    };
    let first = point(0., 1.)?;
    let second = point(1., 3.)?;
    assert!(!first.is_empty() && second.width() > first.width());
    let line = run
        .output()
        .select_drawn(&DrawnSelector::new().panel(panel).role(ElementRole::Line))?;
    assert!(!line.is_empty() && line.width() > second.width());
    let relation = bins.get_members(F::Count)?[1].as_ref().unwrap();
    let ids = relation.entries()[0]
        .members()
        .unwrap()
        .iter()
        .map(lichtung_plot::data::SourceMember::row_id)
        .collect::<Vec<_>>();
    assert_eq!(ids, [Some(17), Some(23), Some(29)]);
    assert!(svg(run.output())?.contains("<svg"));
    assert!(run.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    Ok(())
}

#[test]
fn published_rank_paths_keep_competitors_and_original_score_records() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{DataPayload, GroupKey, SourceRows},
        elements::{after_stat, DrawnSelector, LineGrouping},
        layout::PanelPath,
        stats::{RankField as F, RankTies, ScientificResult, Stat},
        Canvas,
    };
    let line = Element::line()
        .x(after_stat(F::X))
        .y(after_stat(F::Rank))
        .group(after_stat(F::Group));
    let scores = Layer::new([line, Element::point()])
        .x(NumericValues::new("round", [2., 1., 3., 1., 2., 3.]))?
        .y(NumericValues::new("distance", [8., 10., 9., 10., 10., 11.]).unit("m")?)?
        .group(CategoryValues::new("club", ["b", "a", "a", "b", "a", "b"])?)?
        .hue(CategoryValues::new(
            "venue",
            ["x", "x", "y", "y", "y", "x"],
        )?)?
        .source_rows(SourceRows::new([23, 13, 37, 17, 29, 31])?)?
        .stat(Stat::rank(RankTies::Average))?;
    let chart = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .y_reversed(true)
        .add(scores)?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, chart)?;
    let publication = page.render_with_results()?;
    drop(page);
    let [entry] = publication.results() else {
        panic!("ranking must compare all groups in the panel")
    };
    let ScientificResult::Stat(table) = entry.value() else {
        panic!("rank table")
    };
    let DataPayload::Numeric(ranks) = table.values(F::Rank)? else {
        panic!("average ranks")
    };
    let ids = table.domains()[0].source_rows().unwrap().as_slice();
    let by_id = ids
        .iter()
        .copied()
        .zip(ranks.iter().flatten())
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(
        by_id.into_iter().collect::<Vec<_>>(),
        [(13, 1.5), (17, 1.5), (23, 2.), (29, 1.), (31, 1.), (37, 2.)]
    );
    let panel = PanelPath::root().panel(0, 0);
    let output = publication.output();
    for club in ["a", "b"] {
        let route = output.select_drawn(
            &DrawnSelector::new()
                .panel(panel.clone())
                .role(ElementRole::Line)
                .group(GroupKey::single(club)),
        )?;
        assert!(route.width() > 0. && route.height() > 0.);
    }
    let by_row = output.select_drawn(
        &DrawnSelector::new()
            .panel(panel)
            .role(ElementRole::Point)
            .row_id(29),
    )?;
    assert!(!by_row.is_empty());
    assert!(output.encode(Format::pdf())?.starts_with(b"%PDF"));
    assert!(svg(output)?.contains("<svg"));
    Ok(())
}

#[test]
fn published_bin_heights_use_the_peak_of_their_own_faceted_plot() -> Result<()> {
    use lichtung_plot::{
        data::DataPayload,
        elements::{
            after_stat, DrawnSelector, LayerSlot, MappingExpression, MappingOp, MemberKey, Overlay,
        },
        layout::{FacetSpec, PanelPath},
        stats::{BinField as F, DistributionScope, HistogramBins, ScientificResult, Stat},
        Canvas,
    };
    let plot = |peak: f64| -> Result<_> {
        let excess = MappingExpression::binary(
            MappingOp::Subtract,
            after_stat(F::Mass),
            MappingExpression::literal(1.),
        )?;
        let layer =
            Layer::new([Element::point().y(excess.normalize_max(DistributionScope::Plot)?)])
                .stat(Stat::bin(HistogramBins::edges(vec![0., 1., 2.])?))?
                .x(NumericValues::new("distance", [0., 0., 1., 1.]))?
                .weights(NumericValues::new("mass", [1., 1., 3., peak + 1.]))?;
        Plot::scatter(
            NumericValues::new("x", [0.5, 1.5, 0.5, 1.5]),
            NumericValues::new("fraction", [0., 1., 0., 1.]).unit("1")?,
        )
        .facet(FacetSpec::column(CategoryValues::new(
            "site",
            ["a", "a", "b", "b"],
        )?))
        .add_with(
            layer,
            Overlay::split(CategoryValues::new("site", ["a", "b", "a", "b"])?),
        )
    };
    let page = Canvas::grid(2, 1)?
        .panel(0, 0, plot(4.)?)?
        .panel(1, 0, plot(8.)?)?;
    let run = page.render_with_results()?;
    drop(page);
    assert_eq!(run.results().len(), 4);
    for (row, peak) in [(0, 4.), (1, 8.)] {
        let span = |site: &str, mass: f64| -> Result<f64> {
            let panel = PanelPath::root().panel(row, 0).facet(site);
            let entry = run
                .results()
                .iter()
                .find(|entry| entry.panel() == &panel)
                .unwrap();
            let ScientificResult::Stat(bins) = entry.value() else {
                panic!("bin table")
            };
            let DataPayload::Numeric(values) = bins.values(F::Mass)? else {
                panic!("bin mass")
            };
            assert_eq!(values.iter().flatten().collect::<Vec<_>>(), [1., mass]);
            let center = |lo: f64| -> Result<f64> {
                let point = run.output().select_drawn(
                    &DrawnSelector::new()
                        .panel(panel.clone())
                        .slot(LayerSlot::Added(0))
                        .role(ElementRole::Point)
                        .member(MemberKey::bin(lo, lo + 1.)?),
                )?;
                assert!(!point.is_empty());
                Ok(point.origin().1 + point.height() / 2.)
            };
            Ok(center(0.)? - center(1.)?)
        };
        // The reference points give each facet the same [0,1] extent.
        let full = span("b", peak + 1.)?;
        assert!(full > 0.);
        assert!((span("a", 3.)? - full * 2. / peak).abs() < 0.01);
    }
    assert!(svg(run.output())?.contains("<svg"));
    assert!(run.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    Ok(())
}

#[test]
fn frozen_summary_curve_retains_the_values_of_a_local_mapping() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisRef, AxisValue},
        data::{DataPayload, DataRole},
        elements::{
            after_stat, DrawnSelector, LayerSlot, MappingExpression as Expr, MappingTarget,
            MappingValue,
        },
        layout::PanelPath,
        stats::{ScientificResult, Stat, Summary, SummaryField as F},
        Canvas,
    };
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let observed = calls.clone();
    let mean = Expr::function(
        [after_stat(F::Estimate), after_stat(F::N)],
        MappingTarget::Data(DataRole::Y),
        move |inputs| {
            let [MappingValue::Axis(AxisValue::Numeric(sum)), MappingValue::Integer(count)] =
                inputs
            else {
                panic!("expected the sum and exact count")
            };
            observed.lock().unwrap().push((*sum, count.clone()));
            let n = u32::try_from(count.to_usize().unwrap()).unwrap();
            Ok((sum / f64::from(n)).into())
        },
    )?;
    let curve = Element::line().y(mean);
    let layer = Layer::new([curve])
        .stat(Stat::summary(Summary::Sum))?
        .x(NumericValues::new("time", [1., 2., 1.]))?
        .y(NumericValues::new("signal", [3., 4., 5.]))?;
    let drawing = Plot::drawing().axes([AxisRef::X, AxisRef::Y])?.add(layer)?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, drawing)?;
    assert!(calls.lock().unwrap().is_empty());
    let result = page.render_with_results()?;
    drop(page);
    let [entry] = result.results() else {
        panic!("one group")
    };
    let ScientificResult::Stat(table) = entry.value() else {
        panic!("summary")
    };
    let DataPayload::Numeric(sums) = table.values(F::Estimate)? else {
        panic!("sum")
    };
    assert_eq!(sums.iter().flatten().collect::<Vec<_>>(), [8., 4.]);
    let curve = result.output().select_drawn(
        &DrawnSelector::new()
            .panel(PanelPath::root().panel(0, 0))
            .slot(LayerSlot::Added(0))
            .role(ElementRole::Line),
    )?;
    // The two means are equal despite the different group totals.
    assert!(!curve.is_empty() && curve.width() > 10. * curve.height());
    assert!(svg(result.output())?.contains("<svg"));
    assert!(result.output().encode(Format::pdf())?.starts_with(b"%PDF"));
    assert_eq!(*calls.lock().unwrap(), [(8., 2.into()), (4., 1.into())]);
    Ok(())
}
