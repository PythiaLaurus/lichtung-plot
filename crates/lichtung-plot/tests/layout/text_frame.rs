//! The measured block and the painted background travel together.
#![expect(clippy::float_cmp, reason = "exact CSS quanta in integral fixtures")]
use lichtung_plot::{
    composition::ImageAsset,
    coordinates::DataAreaCorner,
    elements::{ElementRole, LayerSlot, PickedElement, PlotTextAnnotation},
    layout::{Insets, Length, Rect},
    output::Format,
    recipe::PlotRecipeScope,
    style::{Paint, Stroke, StyleOverride},
    text::{
        OutlineSpace, TextAlignment, TextBounds, TextFrame, TextLayout, TextOverlap, TextRotation,
    },
    Color, FormulaBox, NumericValues, Plot, Result, Text, TextRun, TextTarget, Theme,
};

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
}

#[test]
fn frame_reserves_the_outer_pen_but_preserves_formula_metrics() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="12"><rect width="40" height="12" fill="red"/></svg>"#,
    )?;
    let formula = TextRun::formula(FormulaBox::from_asset(asset, 9.)?);
    let frame = TextFrame::square()
        .padding(Insets::symmetric(Length::px(6.)?, Length::px(3.)?))
        .fill(Paint::solid(Color::rgb(0, 255, 0)))
        .stroke(Stroke::new(Color::rgb(0, 0, 255), 2.)?);
    let layout = TextLayout::default().frame(frame);
    let text = Text::runs(vec![formula]).layout(layout.clone());
    let m = text.measure()?;
    assert_eq!((m.width(), m.height()), (54., 20.));
    assert_eq!(m.frame_bounds(), Some(Rect::new(1., 1., 52., 18.)?));
    assert_eq!(m.logical_bounds(), Rect::new(7., 4., 40., 12.)?);
    assert_eq!(m.first_baseline(), Some(13.));
    let plot = scatter().title(text.layout(layout.rotation(TextRotation::vertical_down())));
    let out = plot.render()?;
    let placed = out.text_metrics(TextTarget::title())?;
    let [(x, y), end] = placed.lines()[0].page_baseline().unwrap();
    assert_eq!(end, (x, y + 40.));
    assert_eq!(
        placed.page_ink_bounds(),
        Some(Rect::new(x - 7., y - 7., 20., 54.)?)
    );
    assert_eq!(
        placed.page_text_ink_bounds(),
        Some(Rect::new(x - 3., y, 12., 40.)?)
    );
    let pixels = out.pixels()?;
    for color in [[0, 255, 0], [0, 0, 255], [255, 0, 0]] {
        assert!(pixels.as_bytes().chunks_exact(4).any(|p| p[..3] == color));
    }
    Ok(())
}

#[test]
fn wrapping_and_fraction_baselines_use_the_actual_host_frame() -> Result<()> {
    let theme = Theme::publication();
    let style = theme
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(16.5)?;
    let text = Text::runs(vec!["OOO ".into(), TextRun::Math(r"\frac{12}{34}".into())]).style(style);
    let bare = text.measure()?;
    let frame = TextFrame::pill();
    let layout = TextLayout::default().frame(frame).bounds(TextBounds::new(
        Some(bare.width() + 4.),
        None,
        None,
    )?);
    let text = text.layout(layout);
    let role = theme
        .annotations()
        .get_text_frame()
        .clone()
        .padding(Insets::all(Length::em(0.5)?).bottom(Length::px(2.)?))?
        .fill(Some(Paint::solid(Color::rgb(34, 211, 53))))?
        .stroke(None)?;
    let custom = theme
        .customize()
        .annotations(theme.annotations().clone().text_frame(role)?)
        .build()?;
    assert!(custom
        .get_recipe()
        .unwrap_err()
        .to_string()
        .contains("text_frame"));
    let plot = scatter().theme(custom).title(text.clone());
    let out = plot.render()?;
    let m = out.text_metrics(TextTarget::title())?;
    assert_eq!(m.line_count(), 2);
    assert_eq!(m.logical_bounds().top(), 8.25);
    assert_eq!(m.height() - m.logical_bounds().height(), 10.25);
    assert_eq!(
        m.last_baseline().unwrap() - m.first_baseline().unwrap(),
        m.lines()[1].page_baseline().unwrap()[0].1 - m.lines()[0].page_baseline().unwrap()[0].1
    );
    let outline = out.text_outline_with(TextTarget::title(), OutlineSpace::Local)?;
    let expected = text
        .layout(
            TextLayout::default()
                .alignment(TextAlignment::Center)
                .bounds(TextBounds::new(Some(bare.width() + 4. - 16.5), None, None)?),
        )
        .outline()?;
    assert_eq!(outline, expected);
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&svg).unwrap();
    assert!(svg.contains("OOO"));
    assert!(svg.contains("#22D335"));
    let outlined = out.encode(Format::svg())?;
    assert!(std::str::from_utf8(&outlined).unwrap().contains("#22D335"));
    assert!(out
        .pixels()?
        .as_bytes()
        .chunks_exact(4)
        .any(|p| p[..3] == [34, 211, 53]));
    assert!(!out.encode(Format::png())?.is_empty());
    Ok(())
}

#[test]
fn disabled_paint_keeps_spacing_and_recipes_refuse_to_drop_it() -> Result<()> {
    let frame = TextFrame::round(4.)?
        .fill(StyleOverride::Disabled)
        .stroke(StyleOverride::Disabled);
    let layout = TextLayout::default().frame(frame);
    let text = Text::new("O").layout(layout.clone());
    let m = text.measure()?;
    assert_eq!(m.logical_bounds().top(), m.font_size() / 4.);
    assert_eq!(text.outline()?, Text::new("O").outline()?);
    let plot = scatter().title(text);
    assert_eq!(layout.clear_frame(), TextLayout::default());
    assert_eq!(m.ink_bounds(), m.text_ink_bounds());
    assert!(plot.get_recipe().unwrap_err().to_string().contains("frame"));
    assert!(plot
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap_err()
        .to_string()
        .contains("frame"));
    Ok(())
}

#[test]
fn rounded_background_occludes_only_inside_its_path() -> Result<()> {
    let note = |shape: TextFrame, color| {
        let frame = shape
            .padding(Insets::all(Length::px(12.)?))
            .fill(Paint::solid(color))
            .stroke(StyleOverride::Disabled);
        let layout = TextLayout::default()
            .overlap(TextOverlap::Allow)
            .frame(frame);
        PlotTextAnnotation::new(DataAreaCorner::TopLeft, Text::new("O").layout(layout))
    };
    let pick = scatter()
        .text_annotation(note(TextFrame::square(), Color::rgb(255, 0, 0))?)
        .text_annotation(note(TextFrame::round(1000.)?, Color::rgb(0, 255, 0))?)
        .render_for_picking()?;
    let out = pick.output();
    let bounds = out
        .text_metrics(TextTarget::panel_annotation(1))?
        .visible_bounds()
        .unwrap();
    let at = |x| -> Result<Vec<_>> {
        Ok(pick
            .hit_test((bounds.left() + x, bounds.top() + 2.))?
            .iter()
            .filter_map(|hit| hit.element())
            .filter(|e| e.role() == ElementRole::Text)
            .filter_map(PickedElement::layer_slot)
            .collect())
    };
    assert_eq!(at(2.)?, [LayerSlot::Added(0)]);
    assert_eq!(at(bounds.width() / 2.)?, [LayerSlot::Added(1)]);
    Ok(())
}

#[test]
fn decoration_ink_keeps_a_rotated_pill_behind_transparent_glyphs() -> Result<()> {
    use lichtung_plot::layout::{InkExtent, LayoutRole};

    let clear = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .color(Color::rgba(0, 0, 0, 0.)?)?;
    let frame = TextFrame::pill()
        .stroke(StyleOverride::Disabled)
        .fill(Paint::solid(Color::rgb(0, 200, 11)));
    let layout = TextLayout::default()
        .frame(frame)
        .rotation(TextRotation::degrees(30.)?);
    let out = scatter()
        .title(Text::new("TITLE").style(clear).layout(layout))
        .render()?;
    let measured = out.text_metrics(TextTarget::title())?;
    assert_eq!(measured.page_text_ink_bounds(), None);
    let painted = measured.page_ink_bounds().expect("the pill is opaque");
    let title = out
        .layout_report()?
        .nodes()
        .iter()
        .flat_map(lichtung_plot::layout::LayoutNode::children)
        .find(|node| node.role() == LayoutRole::Title)
        .unwrap();
    assert_eq!(title.ink(), InkExtent::Bounds(painted));
    Ok(())
}
