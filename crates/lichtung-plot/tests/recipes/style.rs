use lichtung_plot::{
    coordinates::{TickGeneration, TickSpace},
    data::DataRole,
    elements::{GuideSpec, PointLayer},
    formatting::{
        NumericExplanation, NumericNotation, NumericPrecision, NumericUnit, NumericUnitPlacement,
    },
    guides::{LegendPolicy, LegendPosition},
    output::Format,
    recipe::{CanvasRecipeScope, PlotRecipeScope},
    scales::{AlphaEncoding, AlphaValues},
    style::LinePattern,
    text::TextAlignment,
    Canvas, Color, NumericFormat, NumericValues, Plot, Text, Theme,
};

fn series(name: &str, values: [f64; 3]) -> NumericValues {
    NumericValues::new(name, values)
}

fn title(text: &str, size: f64, color: Color) -> Text {
    Text::new(text)
        .style(
            Theme::publication()
                .typography()
                .get_root()
                .get_title()
                .clone()
                .font_size(size)
                .unwrap()
                .color(color)
                .unwrap(),
        )
        .alignment(TextAlignment::Start)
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
        .default_theme(Theme::nature())
        .title(title("January rainfall", 16., Color::rgb(180, 30, 20)))
        .x_tick_format(format(1, "mm", "January scale"))
        .x_tick_generation(TickGeneration::exact_count(4, TickSpace::Data))
        .line_alpha(0.5)?
        .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
        .guide(
            GuideSpec::horizontal(2.5)
                .color(Color::rgb(20, 30, 50))
                .width(2.5)?
                .pattern(LinePattern::Dashed),
        )
        .point_layer(
            PointLayer::new(
                NumericValues::new("extra_x", [2.]),
                NumericValues::new("extra_y", [3.]),
            )
            .radius(7)?
            .legend_label("January point"),
        );
    let february = Plot::line(series("day", [4., 5., 6.]), series("rain", [3., 6., 4.]))
        .default_theme(Theme::chi())
        .title(title("February rainfall", 12., Color::rgb(0, 0, 0)))
        .x_limits(3., 7.)
        .y_limits(0., 8.)
        .size(1100, 650)
        .x_tick_format(format(2, "day", "February scale"))
        .guide(GuideSpec::horizontal(5.))
        .point_layer(
            PointLayer::new(
                NumericValues::new("extra_x", [5.]),
                NumericValues::new("extra_y", [4.]),
            )
            .legend_label("February point"),
        );
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("paper.toml");
    let style = january.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    assert!(style.bindings().is_empty());
    style.check()?;
    assert!(style.build().is_err());
    let document = std::fs::read_to_string(&path)?;
    assert!(
        !document.contains("January")
            && !document.contains("input")
            && !document.contains("window")
    );
    let applied = february.clone().apply_style(&path)?;
    let projected = february
        .clone()
        .apply_style(&january.get_recipe()?.style()?)?;
    assert_eq!(applied.get_theme(), Some(&Theme::nature()));
    assert_eq!(applied.get_default_theme(), Some(&Theme::chi()));
    assert_eq!(projected.get_theme(), Some(&Theme::nature()));
    let expected = Plot::line(series("day", [4., 5., 6.]), series("rain", [3., 6., 4.]))
        .default_theme(Theme::chi())
        .theme(Theme::nature())
        .title(title("February rainfall", 16., Color::rgb(180, 30, 20)))
        .x_limits(3., 7.)
        .y_limits(0., 8.)
        .size(1100, 650)
        .x_tick_format(format(1, "day", "February scale"))
        .x_tick_generation(TickGeneration::exact_count(4, TickSpace::Data))
        .line_alpha(0.5)?
        .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
        .guide(
            GuideSpec::horizontal(5.)
                .color(Color::rgb(20, 30, 50))
                .width(2.5)?
                .pattern(LinePattern::Dashed),
        )
        .point_layer(
            PointLayer::new(
                NumericValues::new("extra_x", [5.]),
                NumericValues::new("extra_y", [4.]),
            )
            .radius(7)?
            .legend_label("February point"),
        );
    let output = Format::svg().preserve_text(true);
    assert_eq!(applied.encode(output.clone())?, expected.encode(output)?);
    assert_eq!(
        applied
            .data(DataRole::X)?
            .numeric()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(4.), Some(5.), Some(6.)]
    );
    assert!(february.apply_style(&january.get_recipe()?).is_err());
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
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("numeric.toml");
    source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let document = std::fs::read_to_string(&path)?;
    assert!(
        !document.contains("previous explanation")
            && !document.contains("old-unit")
            && !document.contains("\"old\"")
    );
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
    let from_file = lichtung_plot::recipe::Recipe::read(&path)?;
    for style in [&from_file, &source.get_recipe()?.style()?] {
        let applied = target.clone().apply_style(style)?;
        assert_eq!(
            applied.get_numeric_format(NumericTarget::X_TICK)?,
            Some(&policy)
        );
    }
    let err = plot
        .x_tick_format(NumericFormat::default())
        .apply_style(&from_file)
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
        .y_label(Text::runs(vec![
            TextRun::Math("z".into()).style(ink.clone())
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
    let xml = "<math><mi>z</mi></math>";
    let xml_axis = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("actual variable");
    let target = Plot::line(series("x", [1., 2., 3.]), series("y", [4., 5., 6.]))
        .title(title(heading(receiver.clone())))
        .x_label(axis.clone())
        .y_label(xml_axis)
        .caption(axis.clone());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let document = std::fs::read_to_string(&path)?;
    for forbidden in [
        "private",
        "source leaf",
        "source block",
        "old base",
        "old caption",
        "macros",
        "alt =",
    ] {
        assert!(!document.contains(forbidden), "{forbidden}");
    }
    let expected = title(heading(receiver.style(ink.clone())).style(accent));
    let edited_axis = axis
        .clone()
        .replace_run([1], axis.parts()[1].clone().style(ink.clone()))?;
    let from_file = Recipe::read(&path)?;
    assert!(from_file.bindings().is_empty());
    let applied = target.clone().apply_style(&from_file)?;
    assert_eq!(applied.get_title(), Some(&expected));
    assert_eq!(applied.get_x_label(), Some(&edited_axis));
    assert!(applied.get_x_label().unwrap().get_markup_source().is_none());
    let y = applied.get_y_label().unwrap();
    assert_eq!(y.get_markup_source(), None);
    assert_eq!(y.get_alt_text(), Some("actual variable"));
    assert_eq!(y.parts()[0].get_source(), Some(xml));
    assert_eq!(y.parts()[0].get_syntax(), Some(TextSyntax::Mathml));
    assert_eq!(y.parts()[0].get_style(), Some(&ink));
    assert_eq!(
        applied.get_caption(),
        Some(&axis.alignment(TextAlignment::Start))
    );
    let projected = target.clone().apply_style(&source.get_recipe()?.style()?)?;
    assert_eq!(projected.get_title(), Some(&expected));
    assert!(target.get_x_label().unwrap().get_markup_span([1]).is_some());
    Ok(())
}

#[test]
fn fragment_style_rejects_non_unique_roles_and_preserves_unchanged_imports(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{TextRun, TextRunStyle, TextSyntax};
    let import = Text::from_markup("**same**", TextSyntax::Markdown)?;
    let source = Plot::drawing().title(import.clone().alignment(TextAlignment::End));
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("style.toml");
    let style = source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let original = std::fs::read(&path)?;
    let target = Plot::drawing().title(import.clone());
    let applied = target.clone().apply_style(&style)?;
    assert_eq!(
        applied.get_title().unwrap().get_markup_source(),
        import.get_markup_source()
    );
    let duplicate = Text::runs(vec![
        import.parts()[0].clone(),
        TextRun::span(vec!["other".into()]),
    ]);
    let ambiguous = Plot::drawing().title(duplicate);
    for err in [
        ambiguous
            .recipe_with_scope(&path, PlotRecipeScope::Style)
            .unwrap_err(),
        ambiguous.get_recipe()?.style().unwrap_err(),
        ambiguous.apply_style(&style).err().unwrap(),
        Plot::drawing()
            .title("same")
            .apply_style(&style)
            .err()
            .unwrap(),
    ] {
        let message = err.to_string();
        assert!(
            message.contains("title") && message.contains("fragments.span"),
            "{message}"
        );
    }
    assert_eq!(std::fs::read(&path)?, original);
    let replacement = TextRunStyle::default().underline(true);
    let different = Plot::drawing().title(Text::runs(vec![
        TextRun::span(vec!["old".into()]).style(replacement.clone())
    ]));
    let applied = target.apply_style(&different.get_recipe()?.style()?)?;
    let title = applied.get_title().unwrap();
    assert_eq!(title.parts()[0].get_style(), Some(&replacement));
    assert_eq!(title.parts()[0].children(), import.parts()[0].children());
    assert_eq!(title.get_markup_source(), None);
    Ok(())
}

#[test]
fn style_uses_the_target_opacity_values_and_rejects_unrelated_domains() {
    let source = Plot::scatter(series("x", [1., 2., 3.]), series("y", [1., 3., 2.]))
        .point_alpha(AlphaEncoding::observations(
            AlphaValues::linear(series("confidence", [0., 5., 10.]), (0., 10.), (0.2, 1.)).unwrap(),
        ))
        .unwrap();
    let target = Plot::scatter(series("x", [1., 2., 3.]), series("y", [2., 1., 4.]));
    let style = source
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    assert!(target.clone().apply_style(&style).is_err());
    let target = target
        .point_alpha(AlphaEncoding::observations(
            AlphaValues::linear(series("confidence", [2., 4., 8.]), (0., 10.), (0., 0.5)).unwrap(),
        ))
        .unwrap();
    let applied = target.apply_style(&style).unwrap();
    let expected =
        AlphaValues::linear(series("confidence", [2., 4., 8.]), (0., 10.), (0.2, 1.)).unwrap();
    assert_eq!(applied.get_point_alpha().values().unwrap(), &expected);
}

#[test]
fn style_ignores_inactive_programs_and_rejects_effective_formatters() {
    use lichtung_plot::coordinates::AxisTick;
    let plot = Plot::line(series("x", [1., 2., 3.]), series("y", [2., 3., 4.]))
        .x_tick_format(NumericFormat::default().value_function(|_| Ok("custom".into())));
    assert!(plot.get_recipe_with_scope(PlotRecipeScope::Style).is_err());
    let inactive = plot.x_ticks(vec![AxisTick::new(1., "one"), AxisTick::new(3., "three")]);
    assert!(inactive
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .is_ok());
}

#[test]
fn canvas_style_restores_child_inheritance_by_real_names_without_replacing_grid() {
    let line = || Plot::line(series("x", [1., 2., 3.]), series("y", [2., 3., 4.]));
    let source = Canvas::grid(1, 2)
        .unwrap()
        .default_theme(Theme::science())
        .panel(
            0,
            0,
            line().default_theme(Theme::chi()).title(title(
                "January",
                16.,
                Color::rgb(180, 20, 20),
            )),
        )
        .unwrap()
        .name_panel(0, 0, "main")
        .unwrap()
        .panel(0, 1, line().theme(Theme::nature()))
        .unwrap()
        .name_panel(0, 1, "detail")
        .unwrap();
    let target = Canvas::grid(2, 1)
        .unwrap()
        .theme(Theme::chi())
        .default_theme(Theme::publication())
        .size(1000, 1200)
        .panel(0, 0, line().theme(Theme::chi()).title("February detail"))
        .unwrap()
        .name_panel(0, 0, "detail")
        .unwrap()
        .panel(
            1,
            0,
            line()
                .theme(Theme::publication())
                .title(title("February", 12., Color::rgb(0, 0, 0))),
        )
        .unwrap()
        .name_panel(1, 0, "main")
        .unwrap();
    let recipe = source
        .get_recipe_with_scope(CanvasRecipeScope::Style)
        .unwrap();
    let full = source.get_recipe().unwrap();
    let selected = full.style_in("main").unwrap();
    let standalone = line()
        .default_theme(Theme::nature())
        .apply_style(&selected)
        .unwrap();
    assert_eq!(standalone.get_theme(), Some(&Theme::science()));
    assert_eq!(standalone.get_default_theme(), Some(&Theme::nature()));
    let projected = target.clone().apply_style(&full.style().unwrap()).unwrap();
    recipe.check().unwrap();
    let applied = target.clone().apply_style(&recipe).unwrap();
    assert_eq!(applied.slots(), target.slots());
    assert_eq!(applied.get_theme(), Some(&Theme::science()));
    assert_eq!(applied.get_default_theme(), Some(&Theme::publication()));
    let expected = Canvas::grid(2, 1)
        .unwrap()
        .theme(Theme::science())
        .default_theme(Theme::publication())
        .size(1000, 1200)
        .panel(0, 0, line().theme(Theme::nature()).title("February detail"))
        .unwrap()
        .name_panel(0, 0, "detail")
        .unwrap()
        .panel(
            1,
            0,
            line().title(title("February", 16., Color::rgb(180, 20, 20))),
        )
        .unwrap()
        .name_panel(1, 0, "main")
        .unwrap();
    let applied_svg = applied.encode(Format::svg()).unwrap();
    assert_eq!(applied_svg, expected.encode(Format::svg()).unwrap());
    assert_eq!(projected.encode(Format::svg()).unwrap(), applied_svg);
    let layout = source
        .get_recipe_with_scope(CanvasRecipeScope::Layout)
        .unwrap();
    assert!(target.apply_style(&layout).is_err());
}

#[test]
fn style_preserves_the_explicit_color_domain_and_requires_compatible_literal_units() {
    use lichtung_plot::{
        scales::{ColorDomain, ContinuousColorScale},
        CategoryValues,
    };
    let heatmap = |values| {
        Plot::heatmap(
            CategoryValues::new("x", ["a", "b", "a", "b"]).unwrap(),
            CategoryValues::new("y", ["one", "one", "two", "two"]).unwrap(),
            NumericValues::new("rain", values),
        )
        .size(850, 630)
    };
    let scale =
        ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 20.).unwrap())).unwrap();
    let source = heatmap([2., 3., 4., 8.])
        .continuous_color_scale(scale.clone())
        .color_label(title("old color", 14., Color::rgb(38, 71, 93)))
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
    let expected = heatmap([8., 4., 15., 12.])
        .continuous_color_scale(scale)
        .color_label(title("Rain", 14., Color::rgb(38, 71, 93)))
        .color_label_format(format(1, "mm", "February"))
        .theme(Theme::publication());
    assert_eq!(
        applied.encode(Format::svg()).unwrap(),
        expected.encode(Format::svg()).unwrap()
    );
}

#[test]
fn omitted_waterfall_total_style_restores_the_native_default_policy() {
    use lichtung_plot::CategoryValues;
    let plot = |base, deltas| {
        Plot::waterfall(
            CategoryValues::new("step", ["A", "B", "C"]).unwrap(),
            NumericValues::new("deltas", deltas),
            base,
        )
        .size(850, 630)
    };
    let source = plot(1.2345, [2.1234, -1.05, 8.876]);
    let target = plot(5.4567, [1.1234, -2.3456, 2.3456]);
    let style = source
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let updated = target
        .clone()
        .total_format(NumericFormat::default())
        .apply_style(&style)
        .unwrap();
    let output = Format::svg().preserve_text(true);
    let target_svg = target.encode(output.clone()).unwrap();
    assert_eq!(updated.encode(output.clone()).unwrap(), target_svg);
    let explicit = source
        .total_format(NumericFormat::default())
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let changed = target.apply_style(&explicit).unwrap();
    assert_ne!(changed.encode(output).unwrap(), target_svg);
}

#[test]
fn canvas_style_preserves_actual_fixed_frames_and_borrowed_native_content(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ImageAsset, ObjectFit, ObjectPosition, PanelImage, Placement},
        layout::{ReservedSlot, TextPanel},
    };
    let decorated = |value: &str| {
        Text::runs(vec![lichtung_plot::TextRun::from(value)
            .style(lichtung_plot::TextRunStyle::default().underline(true))])
    };
    let image = ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12' fill='red'/></svg>")?;
    let line = || Plot::line(series("x", [1., 2., 3.]), series("y", [2., 3., 4.])).size(700, 400);
    let build = |theme,
                 sub: Text,
                 header: Text,
                 img: PanelImage,
                 panel: TextPanel,
                 place|
     -> lichtung_plot::Result<Canvas> {
        Canvas::grid(2, 2)?
            .theme(theme)
            .subtitle(sub)
            .column_header(0, 2, header)?
            .panel(0, 0, img)?
            .panel(1, 0, panel)?
            .reserve(0, 1, ReservedSlot::at_least(300., 300.)?.span(2, 1)?)?
            .panel_placement(place)
    };
    let source = build(
        Theme::science(),
        decorated("Winter"),
        decorated("Before"),
        PanelImage::from(&image)
            .width(120.)
            .fit(ObjectFit::Cover)
            .position(ObjectPosition::bottom()),
        TextPanel::new(
            title("January", 16., Color::rgb(180, 20, 20)),
            decorated("January notes"),
        )?,
        Placement::in_slot(line().theme(Theme::nature()), 0, 1)?.fit(ObjectFit::Contain),
    )?;
    let target = build(
        Theme::chi(),
        "Spring".into(),
        "After".into(),
        PanelImage::from(&image)
            .width(180.)
            .height(80.)
            .fit(ObjectFit::Fill),
        TextPanel::new("February", "February notes")?,
        Placement::in_slot(line().theme(Theme::chi()), 0, 1)?,
    )?
    .size(1200, 800);
    let expected = build(
        Theme::science(),
        decorated("Spring"),
        decorated("After"),
        PanelImage::from(&image)
            .width(180.)
            .height(80.)
            .fit(ObjectFit::Cover)
            .position(ObjectPosition::bottom()),
        TextPanel::new(
            title("February", 16., Color::rgb(180, 20, 20)),
            decorated("February notes"),
        )?,
        Placement::in_slot(line().theme(Theme::nature()), 0, 1)?.fit(ObjectFit::Contain),
    )?
    .size(1200, 800);
    let native = source.get_recipe_with_scope(CanvasRecipeScope::Style)?;
    let projected = source.get_recipe()?.style()?;
    let output = Format::svg();
    let expected_svg = expected.encode(output.clone())?;
    assert_eq!(
        target
            .clone()
            .apply_style(&native)?
            .encode(output.clone())?,
        expected_svg
    );
    assert_eq!(
        target.apply_style(&projected)?.encode(output)?,
        expected_svg
    );
    Ok(())
}

#[test]
fn keyed_opacity_style_retains_target_selector_members_and_order() {
    use lichtung_plot::CategoryValues;
    let plot = |groups: [&str; 4]| {
        Plot::line(
            NumericValues::new("x", [0., 1., 0., 1.]),
            NumericValues::new("y", [1., 2., 3., 4.]),
        )
        .group(CategoryValues::new("arm", groups).unwrap())
    };
    let source = plot(["a", "a", "b", "b"])
        .line_alpha(
            AlphaEncoding::keyed(
                [CategoryValues::new("arm", ["a", "b"]).unwrap()],
                AlphaValues::linear(
                    NumericValues::new("confidence", [1., 3.]),
                    (0., 10.),
                    (0.2, 1.),
                )
                .unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
    let target_keys = CategoryValues::new("arm", ["c", "a"]).unwrap();
    let target = plot(["a", "a", "c", "c"])
        .line_alpha(
            AlphaEncoding::keyed(
                [target_keys.clone()],
                AlphaValues::linear(
                    NumericValues::new("confidence", [8., 2.]),
                    (0., 10.),
                    (0., 0.6),
                )
                .unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
    let recipe = source
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let updated = target.apply_style(&recipe).unwrap();
    let (keys, alpha) = updated.get_line_alpha().get_keyed().unwrap();
    assert_eq!(keys.columns()[0].values, target_keys.key_values());
    assert_eq!(
        alpha,
        &AlphaValues::linear(
            NumericValues::new("confidence", [8., 2.]),
            (0., 10.),
            (0.2, 1.)
        )
        .unwrap()
    );
}
