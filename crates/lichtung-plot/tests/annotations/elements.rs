use lichtung_plot::{
    composition::{CompositionPlan, Placement},
    coordinates::Transform2D,
    elements::{
        CustomElementCallback, CustomElementScope, Element, ElementEdit, ElementQuery, ElementRole,
        Layer,
    },
    output::Format,
    recipe::{BindingValueType, Bindings, RecipeFigure},
    scales::ColorChannel,
    text::{FontFamily, FontStack, TextLayout, TextVisibility},
    Canvas, CategoryValues, Color, NumericValues, Output, Plot, Result, Text, TextRun,
    TextRunStyle,
};

fn ratio(alt: &str) -> Text {
    Text::runs(vec![
        "Ratio ".into(),
        TextRun::Math(r"\frac{11}{23}".into())
            .style(TextRunStyle::default().color(Color::rgb(17, 51, 85))),
    ])
    .alt_text(alt)
}

fn unpainted_ratio(alt: &str) -> Text {
    Text::runs(vec![
        "Ratio ".into(),
        TextRun::Math(r"\frac{11}{23}".into()),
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

fn check_native_panel_style(fresh: &Element) -> Result<()> {
    let panel = Canvas::grid(1, 1)?.size(320, 180).panel(0, 0, fresh)?;
    let style = super::checked_style(
        &panel.get_recipe_with_scope(lichtung_plot::recipe::CanvasRecipeScope::Style)?,
        &panel.get_recipe()?,
    )?;
    let receiver =
        Canvas::grid(1, 1)?
            .size(320, 180)
            .panel(0, 0, label(unpainted_ratio("canvas"))?)?;
    ratio_svg(&receiver.apply_style(&style)?.render()?, "canvas")?;
    Ok(())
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
    ratio_svg(&original, "original")?;
    check_native_panel_style(&fresh)?;
    let base = Plot::drawing().size(320, 180).render()?;
    ratio_svg(
        base.compose([Placement::at(fresh, (0., 0.))?])?.output(),
        "original",
    )?;
    let plan = CompositionPlan::new(
        &base,
        [Placement::at(
            Element::group([label(ratio("nested"))?]),
            (0., 0.),
        )?],
    )?;
    ratio_svg(plan.compose()?.output(), "nested")?;
    let recipe = plan.get_recipe()?;
    let replacement = Element::group([label(ratio("rebound"))?]);
    let mut bindings = Bindings::new();
    for input in recipe.bindings() {
        bindings = match input.requirements()[0].value_type() {
            BindingValueType::Native => bindings.bind(input.name(), &replacement)?,
            BindingValueType::Frozen => bindings.bind(input.name(), &base)?,
            other => panic!("unexpected composition input {other:?}"),
        };
    }
    ratio_svg(
        recipe.composition_with(&bindings)?.compose()?.output(),
        "rebound",
    )?;
    let original_png = original.encode(Format::png())?;
    let mut piece = original.drawn_element(&reference)?;
    for _ in 0..2 {
        let replay = Plot::drawing().size(320, 180).add(Element::frozen(piece))?;
        let out = replay.render()?;
        ratio_svg(&out, "original")?;
        assert_eq!(original_png.as_ref(), out.encode(Format::png())?.as_ref());
        piece = out.drawn_element(&replay.element_ref(ElementQuery::root())?)?;
    }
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
    let replaced = edited
        .clone()
        .replace_element(&reference, label(ratio("replacement"))?)?;
    assert!(replaced
        .render()?
        .text_metrics(&reference)
        .unwrap_err()
        .to_string()
        .contains("stale"));
    let display = ratio_svg(&out, "replacement")?;
    assert!(display.contains("#010203") && !display.contains("original"));
    let snapshot = edited.read_element(&reference)?;
    ratio_svg(
        base.compose([Placement::at(snapshot, (0., 0.))?])?.output(),
        "replacement",
    )?;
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
    out.encode(Format::png())?;
    let frozen = out.drawn_element(&drawing.element_ref(ElementQuery::root())?)?;
    ratio_svg(
        &Plot::drawing().size(320, 180).add(frozen)?.render()?,
        "retry",
    )?;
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
    let display = ratio_svg(&out, "on axes")?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let run = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("Ratio "))
        .unwrap();
    assert!(run
        .attribute("transform")
        .unwrap()
        .starts_with("rotate(-90,"));
    assert!(!display.contains("unused"));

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
        ratio("donor").style(style).layout(
            TextLayout::default()
                .rotation(TextRotation::vertical_down())
                .fit(TextFit::range(16., 18.)?),
        ),
    );
    let donor = Plot::drawing().add(Element::markers(
        NumericValues::new("x", [11., 15.]),
        NumericValues::new("y", [8., 42.]),
        symbol,
    )?)?;
    let appearance = super::annotation_style(&donor)?;
    let marker = Element::markers(
        NumericValues::new("x", [150.]),
        NumericValues::new("y", [90.]),
        Element::text(unpainted_ratio("marker")),
    )?
    .marker_source_rows(SourceRows::new([42])?)?
    .transform(Transform2D::figure_px());
    let drawing = Plot::drawing()
        .size(320, 180)
        .add(marker)?
        .apply_style(&appearance)?;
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
    let replay = Plot::drawing()
        .size(320, 180)
        .add(piece)?
        .render_for_picking()?;
    ratio_svg(replay.output(), "marker")?;
    assert!(replay.hit_test(point)?.iter().any(|hit| hit
        .element()
        .is_some_and(|e| e.role() == ElementRole::Frozen)));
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
    ratio_svg(&out, "clip")?;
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
