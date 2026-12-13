use lichtung_plot::{
    elements::{GuideSpec, PointLayer},
    formatting::{
        NumericExplanation, NumericNotation, NumericPrecision, NumericUnit, NumericUnitPlacement,
    },
    guides::{LegendPolicy, LegendPosition},
    output::Format,
    recipe::{CanvasRecipeScope, PlotRecipeScope},
    scales::{AlphaEncoding, AlphaValues},
    text::TextAlignment,
    Canvas, Color, NumericFormat, NumericValues, Plot, Text, Theme,
};

fn series(name: &str, values: [f64; 3]) -> NumericValues {
    NumericValues::new(name, values)
}

fn format(digits: u8, unit: &str, explanation: &str) -> NumericFormat {
    NumericFormat::new(
        NumericNotation::Decimal,
        NumericPrecision::Fractional(digits),
    )
    .unwrap()
    .unit(Some(NumericUnit::new(unit, NumericUnitPlacement::PerLabel)))
    .unwrap()
    .explanation(NumericExplanation::text(explanation))
}

#[test]
fn style_application_keeps_target_values_prose_units_windows_and_layer_geometry(
) -> lichtung_plot::Result<()> {
    let january = Plot::line(series("day", [1., 2., 3.]), series("rain", [2., 4., 1.]))
        .theme(Theme::nature())
        .x_tick_format(format(1, "mm", "January scale"))
        .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
        .guide(GuideSpec::horizontal(2.5).width(2.5)?)
        .point_layer(
            PointLayer::new(
                NumericValues::new("extra_x", [2.]),
                NumericValues::new("extra_y", [3.]),
            )
            .radius(7)?
            .legend_label("January point"),
        );
    let february = Plot::line(series("day", [4., 5., 6.]), series("rain", [3., 6., 4.]))
        .x_limits(3., 7.)
        .y_limits(0., 8.)
        .size(1100, 650);
    let points = PointLayer::new(
        NumericValues::new("extra_x", [5.]),
        NumericValues::new("extra_y", [4.]),
    )
    .legend_label("February point");
    let target = february
        .clone()
        .x_tick_format(format(2, "day", "February scale"))
        .guide(GuideSpec::horizontal(5.))
        .point_layer(points.clone());
    let applied = target.apply_style(&january.get_recipe_with_scope(PlotRecipeScope::Style)?)?;
    let expected = february
        .theme(Theme::nature())
        .x_tick_format(format(1, "day", "February scale"))
        .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
        .guide(GuideSpec::horizontal(5.).width(2.5)?)
        .point_layer(points.radius(7)?);
    let output = Format::svg().preserve_text(true);
    assert_eq!(applied.encode(output.clone())?, expected.encode(output)?);
    Ok(())
}

#[test]
fn path_label_style_keeps_the_receivers_guide_and_member_edits() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, ElementKind, ElementQuery, LayerSlot, Path2D},
        CategoryValues, Element, TextRun, TextRunStyle,
    };
    let base = Plot::line_path_grouped(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("y", [1., 1., 2., 2.]),
        CategoryValues::new("route", ["a", "a", "b", "b"])?,
    )
    .x_limits(0., 1.)
    .y_limits(0., 3.);
    let ink = TextRunStyle::default().underline(true);
    let styled = |s: &str| Text::runs(vec![TextRun::from(s).style(ink.clone())]);
    let source = base.clone().add_named(
        Element::pathtext(Path2D::circle(0., 0., 1.)?, styled("old")),
        "names",
    )?;
    let leaf = source.element_ref(ElementQuery::children(&source.element_ref("names")?))?;
    let source = source.edit_elements([leaf], [ElementEdit::font_size(21.)?])?;

    let line = base.element_ref(LayerSlot::Primary)?;
    let target = base.clone().add_named(
        Element::pathtext(&line, Text::new("new").alt_text("local"))
            .bend(true)
            .repeat_groups(true)
            .gap(4.)?,
        "names",
    )?;
    let names = target.element_ref(ElementQuery::children(&target.element_ref("names")?))?;
    let target = target.edit_elements([names.group("b")], [ElementEdit::font_size(13.)?])?;
    let before = target.read_element(&names)?;
    let ElementKind::PathText {
        guide: original, ..
    } = before.get_element().unwrap().kind()
    else {
        panic!("expected a path label")
    };
    let plain = base.add_named(Element::text("new"), "names")?;
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert!(plain.clone().apply_style(&style).is_err());
        let applied = target.clone().apply_style(&style)?;
        let snapshot = applied.read_element(&names)?;
        let ElementKind::PathText { text, guide } = snapshot.get_element().unwrap().kind() else {
            panic!("expected a path label")
        };
        assert_eq!(text.parts(), styled("new").parts());
        assert_eq!(text.get_alt_text(), Some("local"));
        assert_eq!(guide, original);
        let frame = applied.render()?;
        for (group, size) in [("a", 21.), ("b", 13.)] {
            assert!((frame.text_metrics(names.group(group))?.font_size() - size).abs() < 1e-6);
        }
    }
    Ok(())
}

#[test]
fn numeric_style_edits_only_the_receivers_explanation_tree() -> lichtung_plot::Result<()> {
    use lichtung_plot::{formatting::NumericTarget, TextRun, TextRunStyle, TextSyntax};
    let ink = TextRunStyle::default().underline(true);
    let explanation = Text::runs(vec![TextRun::Math("old".into()).style(ink.clone())])
        .alt_text("previous explanation")
        .alignment(TextAlignment::End);
    let plot = Plot::line(series("x", [1., 2., 3.]), series("y", [3., 2., 1.]));
    let source = plot.clone().x_tick_format(
        format(1, "old-unit", "").explanation(NumericExplanation::text(explanation)),
    );
    let style = source.get_recipe()?.style()?;
    let xml = "<math><mi>x</mi></math>";
    let actual = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("live explanation");
    let target = plot
        .clone()
        .x_tick_format(format(3, "kg", "").explanation(NumericExplanation::text(actual.clone())));
    let expected = actual
        .clone()
        .replace_run([0], actual.parts()[0].clone().style(ink))?
        .alignment(TextAlignment::End);
    let policy = format(1, "kg", "").explanation(NumericExplanation::text(expected));
    let applied = target.apply_style(&style)?;
    assert_eq!(
        applied.get_numeric_format(NumericTarget::X_TICK)?,
        Some(&policy)
    );
    let err = plot
        .x_tick_format(NumericFormat::default())
        .apply_style(&style)
        .err()
        .unwrap()
        .to_string();
    assert!(
        err.contains("axes.x.format")
            && err.contains("explanation")
            && err.contains("fragments.math"),
        "{err}"
    );
    Ok(())
}

#[test]
fn fragment_styles_follow_roles_without_transferring_formula_content() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        recipe::Recipe,
        text::{MathBreaks, MathDirection, MathStyle},
        TextRun, TextRunStyle, TextSyntax,
    };
    let ink = TextRunStyle::default()
        .underline(false)
        .color(Color::rgb(13, 25, 49));
    let accent = TextRunStyle::default().relative_size(0.8)?.offset(1., 2.)?;
    let formula = TextRun::Math(r"\private".into())
        .math_macros([(r"\private", "123")])?
        .style(ink.clone())
        .alt_text("source leaf");
    let source = Plot::line(series("old x", [1., 2., 3.]), series("old y", [1., 2., 3.]))
        .title(
            Text::runs(vec![TextRun::scripts("old base")
                .superscript(formula)
                .style(accent.clone())])
            .alt_text("source block"),
        )
        .x_label(Text::runs(vec![
            TextRun::Math("x".into()).style(ink.clone())
        ]))
        .caption(Text::new("old caption").alignment(TextAlignment::Start));
    let receiver = TextRun::Math(r"\target".into())
        .math_macros([(r"\target", "456")])?
        .math_direction(MathDirection::RightToLeft)
        .math_style(MathStyle::Script)
        .math_breaks(MathBreaks::Relations)
        .alt_text("target leaf");
    let heading = |run| {
        TextRun::scripts("base")
            .left_subscript("extra")
            .superscript(run)
            .alt_text("target group")
    };
    let title = |scripts| Text::runs(vec!["prefix".into(), scripts]).alt_text("target block");
    let axis = Text::from_markup("rate $y$", TextSyntax::Mathtext)?.alt_text("axis");
    let target = Plot::line(series("x", [1., 2., 3.]), series("y", [4., 5., 6.]))
        .title(title(heading(receiver.clone())))
        .x_label(axis.clone())
        .caption(axis.clone());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let document = std::fs::read_to_string(&path)?;
    assert!(!document.contains("private") && !document.contains("source leaf"));
    let expected = title(heading(receiver.style(ink.clone())).style(accent));
    let edited_axis = axis
        .clone()
        .replace_run([1], axis.parts()[1].clone().style(ink))?;
    let applied = target.apply_style(&Recipe::read(&path)?)?;
    assert_eq!(applied.get_title(), Some(&expected));
    assert_eq!(applied.get_x_label(), Some(&edited_axis));
    assert_eq!(
        applied.get_caption(),
        Some(&axis.alignment(TextAlignment::Start))
    );
    Ok(())
}

#[test]
fn fragment_style_rejects_non_unique_roles_and_preserves_unchanged_imports(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{TextRun, TextSyntax};
    let import = Text::from_markup("**same**", TextSyntax::Markdown)?;
    let source = Plot::drawing().title(import.clone().alignment(TextAlignment::End));
    let style = source.get_recipe_with_scope(PlotRecipeScope::Style)?;
    let applied = Plot::drawing().title(import.clone()).apply_style(&style)?;
    assert_eq!(
        applied.get_title(),
        Some(&import.clone().alignment(TextAlignment::End))
    );

    // An unstyled sibling still makes the styled span ambiguous on either side.
    let duplicate = Text::runs(vec![
        import.parts()[0].clone(),
        TextRun::span(vec!["other".into()]),
    ]);
    let ambiguous = Plot::drawing().title(duplicate);
    for err in [
        ambiguous.get_recipe()?.style().unwrap_err(),
        ambiguous.apply_style(&style).err().unwrap(),
    ] {
        let message = err.to_string();
        assert!(
            message.contains("title") && message.contains("fragments.span"),
            "{message}"
        );
    }
    Ok(())
}

#[test]
fn canvas_style_restores_child_inheritance_by_real_names_without_replacing_grid(
) -> lichtung_plot::Result<()> {
    let line = || Plot::line(series("x", [1., 2., 3.]), series("y", [2., 3., 4.]));
    let source = Canvas::grid(1, 2)?
        .default_theme(Theme::science())
        .panel(0, 0, line())?
        .name_panel(0, 0, "main")?
        .panel(0, 1, line().theme(Theme::nature()))?
        .name_panel(0, 1, "detail")?;
    let target = Canvas::grid(2, 1)?
        .default_theme(Theme::publication())
        .panel(0, 0, line().theme(Theme::chi()))?
        .name_panel(0, 0, "detail")?
        .panel(1, 0, line().theme(Theme::publication()))?
        .name_panel(1, 0, "main")?;
    let slots = target.slots();
    let applied = target.apply_style(&source.get_recipe_with_scope(CanvasRecipeScope::Style)?)?;
    assert_eq!(applied.slots(), slots);
    assert_eq!(applied.get_theme(), Some(&Theme::science()));
    assert_eq!(applied.get_default_theme(), Some(&Theme::publication()));

    // Changing the parent distinguishes inherited appearance from a copied preset.
    let full = applied.theme(Theme::chi()).get_recipe()?;
    let main = line()
        .default_theme(Theme::nature())
        .apply_style(&full.style_in("main")?)?;
    let detail = line().apply_style(&full.style_in("detail")?)?;
    assert_eq!(main.get_theme(), Some(&Theme::chi()));
    assert_eq!(main.get_default_theme(), Some(&Theme::nature()));
    assert_eq!(detail.get_theme(), Some(&Theme::nature()));
    Ok(())
}

#[test]
fn style_preserves_the_explicit_color_domain_and_requires_compatible_literal_units() {
    use lichtung_plot::{
        elements::LayerSlot,
        layout::PanelPath,
        scales::{ColorDomain, ContinuousColorScale, ScaleChannel, ScaleRef},
        CategoryValues,
    };
    let heatmap = |values| {
        Plot::heatmap(
            CategoryValues::new("x", ["a", "b", "a", "b"]).unwrap(),
            CategoryValues::new("y", ["one", "one", "two", "two"]).unwrap(),
            NumericValues::new("rain", values),
        )
    };
    let scale =
        ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 20.).unwrap())).unwrap();
    let source = heatmap([2., 3., 4., 8.])
        .continuous_color_scale(scale)
        .color_label_format(format(1, "mm", "January"));
    let style = source
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let unit_err = heatmap([8., 4., 15., 12.])
        .color_label_format(format(2, "cm", "February"))
        .apply_style(&style)
        .err()
        .unwrap()
        .to_string();
    assert!(unit_err.contains("incompatible literal unit"), "{unit_err}");
    let target = heatmap([8., 4., 15., 12.]).color_label_format(format(2, "mm", "February"));
    let applied = target.apply_style(&style).unwrap();
    let fill = ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::FillColor,
    );
    assert_eq!(applied.get_scale(&fill), Some((0., 20.)));
}

#[test]
fn canvas_style_preserves_actual_fixed_frames_and_borrowed_native_content(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ImageAsset, ObjectFit, ObjectPosition, PanelImage, Placement},
        layout::ReservedSlot,
    };
    let image = ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12' fill='red'/></svg>")?;
    let line = |values| Plot::line(series("x", [1., 2., 3.]), series("y", values)).size(700, 400);
    let build = |panel: PanelImage, placement| {
        Canvas::grid(1, 2)?
            .size(1200, 800)
            .panel(0, 0, panel)?
            .reserve(0, 1, ReservedSlot::at_least(300., 300.)?)?
            .panel_placement(placement)
    };
    let source = build(
        PanelImage::from(&image)
            .width(120.)
            .fit(ObjectFit::Cover)
            .position(ObjectPosition::bottom()),
        Placement::in_slot(line([2., 3., 4.]).theme(Theme::nature()), 0, 1)?
            .fit(ObjectFit::Contain),
    )?;
    let frame = PanelImage::from(&image).width(180.).height(80.);
    let receiver = line([4., 2., 3.]);
    let target = build(
        frame.clone().fit(ObjectFit::Fill),
        Placement::in_slot(receiver.clone().theme(Theme::chi()), 0, 1)?,
    )?;
    let expected = build(
        frame
            .fit(ObjectFit::Cover)
            .position(ObjectPosition::bottom()),
        Placement::in_slot(receiver.theme(Theme::nature()), 0, 1)?.fit(ObjectFit::Contain),
    )?;
    let applied = target.apply_style(&source.get_recipe()?.style()?)?;
    assert_eq!(
        applied.encode(Format::svg())?,
        expected.encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn keyed_opacity_style_retains_target_selector_members_and_order() -> lichtung_plot::Result<()> {
    use lichtung_plot::CategoryValues;
    let plot = |groups: [&str; 4]| {
        Plot::line(
            NumericValues::new("x", [0., 1., 0., 1.]),
            NumericValues::new("y", [1., 2., 3., 4.]),
        )
        .group(CategoryValues::new("arm", groups).unwrap())
    };
    let source = plot(["a", "a", "b", "b"]).line_alpha(AlphaEncoding::keyed(
        [CategoryValues::new("arm", ["a", "b"])?],
        AlphaValues::linear(
            NumericValues::new("confidence", [1., 3.]),
            (0., 10.),
            (0.2, 1.),
        )?,
    )?)?;
    let target_keys = CategoryValues::new("arm", ["c", "a"])?;
    let confidence = NumericValues::new("confidence", [8., 2.]);
    let target = plot(["a", "a", "c", "c"]).line_alpha(AlphaEncoding::keyed(
        [target_keys.clone()],
        AlphaValues::linear(confidence.clone(), (0., 10.), (0., 0.6))?,
    )?)?;
    let updated = target.apply_style(&source.get_recipe_with_scope(PlotRecipeScope::Style)?)?;
    let (keys, alpha) = updated.get_line_alpha().get_keyed().unwrap();
    assert_eq!(keys.columns()[0].values, target_keys.key_values());
    assert_eq!(alpha.get_numeric_source(), Some(&confidence));
    let [first, second] = alpha.values() else {
        panic!("expected one coefficient per target key")
    };
    assert!((first - 0.84).abs() < 1e-12 && (second - 0.36).abs() < 1e-12);
    Ok(())
}
