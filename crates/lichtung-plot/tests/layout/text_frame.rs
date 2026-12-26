//! The measured block and the painted background travel together.
#![expect(clippy::float_cmp, reason = "exact CSS quanta in integral fixtures")]
use lichtung_plot::{
    composition::ImageAsset,
    coordinates::DataAreaCorner,
    elements::{
        Element, ElementEdit, ElementQuery, ElementRef, ElementRole, LayerSlot, PickedElement,
        PlotTextAnnotation, PointLabels,
    },
    layout::{Insets, Length, Rect},
    output::Format,
    recipe::{Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    style::{ColorStop, LinePattern, Paint, Stroke, StyleOverride},
    text::{
        OutlineSpace, TextAlignment, TextBounds, TextFrame, TextLayout, TextOverlap, TextRotation,
    },
    CategoryValues, Color, FormulaBox, NumericValues, Plot, Result, Text, TextRun, TextTarget,
    Theme,
};

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
}

fn bindings() -> Result<Bindings<'static>> {
    Bindings::new()
        .bind("x", NumericValues::new("x", [1., 2.]))?
        .bind("y", NumericValues::new("y", [2., 1.]))
}

fn bind_labels(recipe: &Recipe) -> Result<Bindings<'static>> {
    let mut bindings = Bindings::new();
    for info in recipe.bindings() {
        let roles: Vec<&str> = info
            .requirements()
            .iter()
            .map(lichtung_plot::recipe::BindingRequirement::role)
            .collect();
        let name = info.name();
        bindings = if roles.iter().any(|role| role.contains("labels_at.values")) {
            bindings.bind(name, CategoryValues::new("labels", ["one", "two"])?)?
        } else if roles.iter().any(|role| role.ends_with(".input.xy.x")) {
            bindings.bind(name, NumericValues::new("x", [1., 2.]))?
        } else if roles.iter().any(|role| role.ends_with(".input.xy.y")) {
            bindings.bind(name, NumericValues::new("y", [2., 1.]))?
        } else {
            return Err(lichtung_plot::Error::Data(
                format!("unexpected binding {} roles {roles:?}", info.name()).into(),
            ));
        };
    }
    Ok(bindings)
}

fn sample(out: &lichtung_plot::Output) -> Result<impl Fn(f64, f64) -> [u8; 3]> {
    let pixels = out.pixels()?;
    let (width, height) = (out.width(), out.height());
    Ok(move |x: f64, y: f64| {
        let col = (x * f64::from(pixels.width()) / width).floor();
        let row = (y * f64::from(pixels.height()) / height).floor();
        let (_, scan) = (0..pixels.height())
            .zip(pixels.as_bytes().chunks_exact(pixels.stride()))
            .find(|(r, _)| f64::from(*r) == row)
            .unwrap();
        let (_, p) = (0..pixels.width())
            .zip(scan.chunks_exact(4))
            .find(|(c, _)| f64::from(*c) == col)
            .unwrap();
        [p[0], p[1], p[2]]
    })
}

fn frame_of(text: Option<&Text>) -> Option<&TextFrame> {
    text.and_then(Text::get_layout)
        .and_then(TextLayout::get_frame)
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
    let rgb = sample(&out)?;
    // Traverse the formula, its padding and then the frame stroke.
    for (dx, color) in [(3., [255, 0, 0]), (10., [0, 255, 0]), (12., [0, 0, 255])] {
        assert_eq!(rgb(x + dx, y + 20.), color, "offset {dx}");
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
    let recipe = custom.get_recipe()?;
    assert_eq!(recipe.theme()?, custom);
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("theme.toml");
    recipe.write(&path)?;
    let saved = std::fs::read_to_string(&path)?;
    assert!(saved.contains("text_frame") && saved.contains("#22D335"));
    assert_eq!(Recipe::read(&path)?.theme()?, custom);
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
    Ok(())
}

#[test]
fn disabled_paint_keeps_spacing_and_recipes_round_trip_it() -> Result<()> {
    let frame = TextFrame::round(4.)?
        .fill(StyleOverride::Disabled)
        .stroke(StyleOverride::Disabled);
    let layout = TextLayout::default().frame(frame.clone());
    let text = Text::new("O").layout(layout.clone());
    let m = text.measure()?;
    assert_eq!(m.logical_bounds().top(), m.font_size() / 4.);
    assert_eq!(text.outline()?, Text::new("O").outline()?);
    let plot = scatter().title(text);
    assert_eq!(layout.clear_frame(), TextLayout::default());
    assert_eq!(m.ink_bounds(), m.text_ink_bounds());
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("disabled.toml");
    plot.recipe_with_scope(&path, PlotRecipeScope::Full)?;
    let saved = std::fs::read_to_string(&path)?;
    assert!(saved.contains("fill = false") && saved.contains("stroke = false"));
    let RecipeFigure::Scatter(rebuilt) = Recipe::read(&path)?.build_with(&bindings()?)? else {
        panic!("expected scatter");
    };
    assert_eq!(frame_of(rebuilt.get_title()).cloned(), Some(frame.clone()));
    let out = rebuilt.render()?;
    let title = out.text_metrics(TextTarget::title())?;
    assert_eq!(title.page_text_ink_bounds(), title.page_ink_bounds());
    assert_eq!(title.logical_bounds().top(), title.font_size() / 4.);
    let style = plot.get_recipe_with_scope(PlotRecipeScope::Style)?;
    let styled = scatter().title(Text::new("O")).apply_style(&style)?;
    assert_eq!(frame_of(styled.get_title()).cloned(), Some(frame));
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
    let rgb = sample(out)?;
    assert_eq!(at(2.)?, [LayerSlot::Added(0)]);
    assert_eq!(at(bounds.width() / 2.)?, [LayerSlot::Added(1)]);
    assert_eq!(rgb(bounds.left() + 2., bounds.top() + 2.), [255, 0, 0]);
    assert_eq!(
        rgb(bounds.left() + bounds.width() / 2., bounds.top() + 2.),
        [0, 255, 0]
    );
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
    assert_eq!(
        sample(&out)?(
            painted.left() + painted.width() / 2.,
            painted.top() + painted.height() / 2.
        ),
        [0, 200, 11]
    );
    Ok(())
}

#[test]
fn frame_codec_round_trips_shapes_spacing_and_paint() -> Result<()> {
    let stops = [
        ColorStop::new(0., Color::rgba(12, 34, 56, 0.5)?)?,
        ColorStop::new(1., Color::rgb(200, 150, 100))?,
    ];
    let round = TextFrame::round(4.5)?
        .padding(Insets::symmetric(Length::em(0.5)?, Length::px(2.)?))
        .fill(Paint::linear((0., 0.), (1., 0.), stops)?)
        .stroke(
            Stroke::new(Paint::solid(Color::rgba(80, 90, 100, 0.75)?), 1.5)?
                .pattern(LinePattern::ShortDash),
        );
    let pill = TextFrame::pill()
        .padding(Insets::zero())
        .fill(StyleOverride::Disabled);
    let square = TextFrame::square();
    let plot = scatter()
        .title(Text::new("rounded").layout(build_frame_layout(round.clone())))
        .x_label(Text::new("pill").layout(build_frame_layout(pill.clone())))
        .caption(Text::new("square").layout(build_frame_layout(square.clone())));
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("frames.toml");
    plot.recipe_with_scope(&path, PlotRecipeScope::Full)?;
    let RecipeFigure::Scatter(rebuilt) = Recipe::read(&path)?.build_with(&bindings()?)? else {
        panic!("expected scatter");
    };
    assert_eq!(frame_of(rebuilt.get_title()).cloned(), Some(round));
    assert_eq!(frame_of(rebuilt.get_x_label()).cloned(), Some(pill));
    assert_eq!(frame_of(rebuilt.get_caption()).cloned(), Some(square));
    Ok(())
}

fn nonportable_tile() -> Result<Paint> {
    let asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#,
    )?;
    Paint::tile_image(asset, (4., 4.))
}

fn framed_tile(mut paint: Paint) -> Result<Paint> {
    for _ in 0..2 {
        let pattern = LinePattern::dashes([3., 2.], 0.)?.gap_paint(paint);
        let stroke = Stroke::new(Color::rgb(0, 0, 0), 1.)?.pattern(pattern);
        let layout = TextLayout::default().frame(TextFrame::square().stroke(stroke));
        paint = Paint::tile_element(Element::text(Text::new("inner").layout(layout)), (8., 6.))?;
    }
    Ok(paint)
}

#[test]
fn tile_text_recurses_through_frame_strokes_and_dash_gaps() -> Result<()> {
    let title = |paint| {
        Text::new("title").layout(TextLayout::default().frame(TextFrame::pill().fill(paint)))
    };
    let text = title(framed_tile(Paint::solid(Color::rgb(1, 2, 3)))?);
    let recipe = scatter().title(text.clone()).get_recipe()?;
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(&bindings()?)? else {
        panic!("expected scatter");
    };
    assert_eq!(rebuilt.get_title(), Some(&text));

    let plot = scatter().title(title(framed_tile(nonportable_tile()?)?));
    for scope in [PlotRecipeScope::Full, PlotRecipeScope::Style] {
        let error = plot.get_recipe_with_scope(scope).unwrap_err().to_string();
        assert!(
            error.contains("gap_paint") && error.contains("Paint::Tile image"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn theme_recipe_rejects_nonportable_dash_gaps_outside_text() -> Result<()> {
    let base = Theme::publication();
    let pattern = LinePattern::dashes([3., 2.], 0.)?.gap_paint(nonportable_tile()?);
    let grid = lichtung_plot::theme::StrokeTheme::new(Color::rgb(10, 20, 30), 1., pattern)?;
    let axes = base.axes().clone().grid(Some(grid))?;
    let theme = base.customize().axes(axes).build()?;
    let error = theme.get_recipe().unwrap_err().to_string();
    assert!(
        error.contains("gap_paint") && error.contains("Paint::Tile image"),
        "{error}"
    );
    Ok(())
}

#[test]
fn theme_frame_overrides_and_local_layout_entries_round_trip_and_validate() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let theme_path = directory.path().join("theme.toml");
    std::fs::write(
        &theme_path,
        r#"
recipe_version = "0.7.0"

[theme]
preset = "nature"

[theme.annotations.text_frame]
padding = { left = { px = 0.0 } }
fill = false
"#,
    )?;
    let theme = Recipe::read(&theme_path)?.theme()?;
    let role = theme.annotations().get_text_frame();
    let base = Theme::nature();
    let base_role = base.annotations().get_text_frame();
    assert_eq!(role.get_padding().get_left(), &Length::px(0.)?);
    assert_eq!(
        role.get_padding().get_right(),
        base_role.get_padding().get_right()
    );
    assert_eq!(role.get_fill(), None);
    assert_eq!(role.get_stroke(), base_role.get_stroke());
    assert_eq!(theme.get_recipe()?.theme()?, theme);

    let entry = TextFrame::round(3.25)?
        .padding(Insets::symmetric(Length::px(4.)?, Length::em(0.25)?))
        .fill(Paint::solid(Color::rgb(220, 230, 240)))
        .stroke(Stroke::new(Color::rgb(20, 30, 40), 1.25)?);
    let labels_layout = build_frame_layout(
        TextFrame::pill()
            .padding(Insets::zero())
            .fill(StyleOverride::Disabled),
    );
    let source =
        scatter().labels_at(["one", "two"], PointLabels::default().layout(labels_layout))?;
    let label = data_label(&source)?;
    let edited = source.edit_elements(
        [label],
        [
            ElementEdit::text_layout(build_frame_layout(entry.clone())),
            ElementEdit::text("edited"),
        ],
    )?;
    let path = directory.path().join("entries.toml");
    edited.recipe_with_scope(&path, PlotRecipeScope::Full)?;
    let saved = std::fs::read_to_string(&path)?;
    assert!(saved.contains("element_overrides") && saved.contains("text_layout"));
    assert!(saved.contains("labels_at") && saved.contains(r#"shape = "pill""#));
    let recipe = Recipe::read(&path)?;
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(&bind_labels(&recipe)?)? else {
        panic!("expected scatter");
    };
    let rebuilt_label = data_label(&rebuilt)?;
    let snapshot = rebuilt.read_element(&rebuilt_label)?;
    let layout = snapshot
        .get_element()
        .unwrap()
        .properties()
        .text_layout()?
        .unwrap();
    assert_eq!(layout.get_frame(), Some(&entry));
    let display = rebuilt
        .render()?
        .encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&display).unwrap();
    let doc = roxmltree::Document::parse(svg).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("text") && n.text() == Some("edited"))
            .count(),
        2
    );
    assert_eq!(
        doc.descendants()
            .filter(|n| n.attribute("fill") == Some("#DCE6F0"))
            .count(),
        2
    );
    let bad = build_frame_layout(TextFrame::square().fill(nonportable_tile()?));
    let plot = scatter().labels_at(["one", "two"], PointLabels::default().layout(bad))?;
    let error = plot.get_recipe().unwrap_err().to_string();
    assert!(error.contains("Paint::Tile image"), "{error}");
    Ok(())
}

fn build_frame_layout(frame: TextFrame) -> TextLayout {
    TextLayout::default().frame(frame)
}

fn data_label(plot: &Plot<lichtung_plot::kind::Scatter>) -> Result<ElementRef> {
    let parent = plot.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?;
    plot.element_ref(ElementQuery::children(&parent).role(ElementRole::DataLabel))
}
