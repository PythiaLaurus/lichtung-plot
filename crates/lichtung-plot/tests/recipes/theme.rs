use lichtung_plot::{
    layout::{Insets, Length, RelativeSpacing},
    operation::{CancelToken, OperationOptions},
    recipe::{Recipe, RECIPE_VERSION},
    style::LinePattern,
    text::{FontFamily, FontStack, TextWeight},
    theme::{MarkTheme, StrokeTheme, SurfaceTheme, TickDirection},
    Color, Theme,
};

fn assert_builtin_reference_roles(preset: &Theme, name: &str) {
    let references = preset.marks().get_strokes().get_references();
    let estimate_reference = references.get_estimate_reference();
    assert_eq!(estimate_reference.get_color(), Color::rgb(128, 128, 128));
    assert_eq!(estimate_reference.get_pattern(), LinePattern::MediumDash);
    let expected_width = if name == "nature" { 0.8_f32 } else { 1.0 };
    assert!((estimate_reference.get_width() - expected_width).abs() < 1e-6);
    let foreground = references.get_bar_zero().get_color();
    assert_ne!(foreground, estimate_reference.get_color());
    for baseline in [
        references.get_bar_zero(),
        references.get_waterfall_reference(),
        references.get_beeswarm_reference(),
        references.get_point_interval_reference(),
        references.get_qq_reference(),
    ] {
        assert_eq!(baseline.get_color(), foreground);
    }
}

fn marks_with_explicit_estimate_reference(preset: &Theme) -> (MarkTheme, StrokeTheme) {
    let explicit_reference = preset
        .marks()
        .get_strokes()
        .get_references()
        .get_estimate_reference()
        .clone()
        .color(Color::rgb(17, 34, 51))
        .unwrap()
        .width(2.5)
        .unwrap()
        .pattern(LinePattern::Dashed)
        .unwrap();
    let references = preset
        .marks()
        .get_strokes()
        .get_references()
        .clone()
        .estimate_reference(explicit_reference.clone())
        .unwrap();
    let strokes = preset
        .marks()
        .get_strokes()
        .clone()
        .references(references)
        .unwrap();
    (
        preset.marks().clone().strokes(strokes).unwrap(),
        explicit_reference,
    )
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one complete round-trip checks every preset and an explicit reference-role override"
)]
fn independent_preset_and_complete_custom_theme_round_trip_without_fonts() {
    let folder = tempfile::tempdir().unwrap();
    for (name, build) in [
        ("publication", Theme::publication as fn() -> Theme),
        ("nature", Theme::nature as fn() -> Theme),
        ("science", Theme::science as fn() -> Theme),
        ("chi", Theme::chi as fn() -> Theme),
    ] {
        let preset = build();
        assert_builtin_reference_roles(&preset, name);
        let path = folder.path().join(format!("{name}.toml"));
        let declaration = preset.recipe(&path).unwrap();
        assert_eq!(declaration.theme().unwrap(), preset);
        assert_eq!(
            preset.legend().get_spacing().get_section_gap(),
            &RelativeSpacing::ratio(3, 2).unwrap()
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("recipe_version = \"{RECIPE_VERSION}\"")));
        assert!(text.contains(&format!("preset = \"{name}\"")));
        assert_eq!(Recipe::read(&path).unwrap().theme().unwrap(), preset);

        // A complete custom value serializes every actual component,
        // including unmodified values from this distinct preset.
        let fonts = FontStack::new([
            FontFamily::parse_selection("\"sans-serif\"").unwrap(),
            FontFamily::parse_selection("SANS-SERIF").unwrap(),
            FontFamily::parse_selection("An absent literal family, intentionally").unwrap(),
        ])
        .unwrap();
        let heading = preset
            .typography()
            .get_root()
            .get_title()
            .clone()
            .stack(fonts.clone())
            .unwrap()
            .font_size(16.25)
            .unwrap()
            .weight(TextWeight::Bold)
            .unwrap()
            .color(Color::rgba(25, 130, 100, 0.5).unwrap())
            .unwrap();
        let typography = preset
            .typography()
            .clone()
            .root(
                preset
                    .typography()
                    .get_root()
                    .clone()
                    .title(heading)
                    .unwrap(),
            )
            .unwrap();
        let spacing = RelativeSpacing::ratio(1, 3).unwrap();
        let composition = preset
            .composition()
            .clone()
            .root_padding(Insets::all(Length::Em(spacing.clone())))
            .unwrap();
        let surface = SurfaceTheme::new(
            Color::hex("#19826480").unwrap(),
            Color::rgba(25, 130, 100, 0.5).unwrap(),
        )
        .unwrap();
        let (marks, explicit_reference) = marks_with_explicit_estimate_reference(&preset);
        let custom = preset
            .customize()
            .typography(typography)
            .composition(composition)
            .surfaces(surface)
            .marks(marks)
            .build()
            .unwrap();
        let memory = custom.get_recipe().unwrap();
        assert_eq!(memory.theme().unwrap(), custom);
        let custom_path = folder.path().join(format!("{name}-custom.toml"));
        memory.write(&custom_path).unwrap();
        let restored = Theme::publication()
            .with_context(|| Recipe::read(&custom_path).unwrap().theme().unwrap());
        assert_eq!(restored, custom);
        assert_eq!(
            restored
                .marks()
                .get_strokes()
                .get_references()
                .get_estimate_reference(),
            &explicit_reference
        );
        let title = restored.typography().get_root().get_title();
        assert_eq!(
            title
                .get_stack()
                .families()
                .iter()
                .map(FontFamily::selection)
                .collect::<Vec<_>>(),
            fonts
                .families()
                .iter()
                .map(FontFamily::selection)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            restored.composition().get_root_padding().get_left().value(),
            &spacing
        );
        assert_ne!(
            restored.surfaces().get_canvas_root().get_alpha().to_bits(),
            restored.surfaces().get_plot_panel().get_alpha().to_bits()
        );
    }
}

#[test]
fn hand_authored_theme_overrides_complete_siblings_and_rejects_unknown_fields() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("style.toml");
    std::fs::write(
        &path,
        r##"
recipe_version = "0.7.0"

[theme]
preset = "nature"

[theme.legend.spacing]
section_gap = { numerator = 7, denominator = 4 }

[theme.legend.gradient_lengths]
minimum = { numerator = 3, denominator = 2 }
preferred = { numerator = 5, denominator = 2 }

[theme.typography.root.title]
family = ["One literal", "serif"]
color = { rgb = "#198264", alpha = 0.5 }
font_size = 18.5

[theme.axes]
grid = false

[theme.axes.ticks]
x_major_direction = "both"
y_minor_direction = "inward"

[theme.composition]
root_padding = {left = {px = 2}, top = {em = {numerator = 1, denominator = 3}}}
"##,
    )
    .unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let theme = recipe.theme().unwrap();
    assert!(theme.axes().get_grid().is_none());
    let ticks = theme.axes().get_ticks().unwrap();
    assert_eq!(ticks.get_x_major_direction(), TickDirection::Both);
    assert_eq!(ticks.get_y_minor_direction(), TickDirection::Inward);
    assert_eq!(ticks.get_x_minor_direction(), TickDirection::Outward);
    assert_eq!(ticks.get_y_major_direction(), TickDirection::Outward);
    assert_eq!(
        ticks.get_length(),
        Theme::nature().axes().get_ticks().unwrap().get_length()
    );
    assert_eq!(
        theme
            .typography()
            .get_root()
            .get_title()
            .get_font_size()
            .to_bits(),
        18.5_f64.to_bits()
    );
    assert_eq!(
        theme.typography().get_root().get_title().get_color(),
        Color::rgba(25, 130, 100, 0.5).unwrap()
    );
    assert_eq!(
        theme.legend().get_gradient_lengths().get_minimum(),
        &RelativeSpacing::ratio(3, 2).unwrap()
    );
    assert_eq!(
        theme.legend().get_spacing().get_section_gap(),
        &RelativeSpacing::ratio(7, 4).unwrap()
    );
    assert_eq!(
        theme.legend().get_spacing().get_title_gap(),
        Theme::nature().legend().get_spacing().get_title_gap()
    );
    assert_eq!(theme.surfaces(), Theme::nature().surfaces());
    let other = folder.path().join("copy.toml");
    recipe.write(&other).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(&other).unwrap()
    );
    assert_eq!(Recipe::read(&other).unwrap().theme().unwrap(), theme);

    std::fs::write(
        &path,
        "recipe_version = \"0.7.0\"\n[theme.axes]\ngrids = false\n",
    )
    .unwrap();
    let error = Recipe::read(&path).unwrap_err().to_string();
    assert!(error.contains("theme") && error.contains("axes") && error.contains("grids"));
    std::fs::write(&path, "recipe_version = \"0.5.0\"\n[theme]\n").unwrap();
    assert!(Recipe::read(&path)
        .unwrap_err()
        .to_string()
        .contains("recipe_version"));
}

#[test]
fn recipe_write_keeps_existing_destination_on_cancellation() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("theme.toml");
    std::fs::write(&path, b"original").unwrap();
    let token = CancelToken::new();
    token.cancel();
    let options = OperationOptions::default().cancellation(token);
    assert!(Theme::publication()
        .recipe_with_operation(&path, &options)
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    let recipe = Theme::science().recipe(&path).unwrap();
    assert_eq!(recipe.theme().unwrap(), Theme::science());
}

#[test]
fn theme_owner_paths_follow_recipe_scope_and_panel_indices() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("invalid.toml");
    let check = |body: &str, owner: &str| {
        std::fs::write(&file, format!("recipe_version='{RECIPE_VERSION}'\n{body}")).unwrap();
        let error = Recipe::read(&file).unwrap_err().to_string();
        assert!(
            error.ends_with(&format!(
                "{}: {owner}: unknown theme preset \"bad\"",
                file.display()
            )),
            "{error}"
        );
    };
    let drawing = "kind='drawing'\ninput.blank={}\nprimary_present=false";
    check(
        &format!("[definitions.badge.plot]\n{drawing}\n[[definitions.badge.plot.components]]\n[definitions.badge.plot.components.placement]\nat=[0,0]\n[definitions.badge.plot.components.placement.plot]\n{drawing}\ndefault_theme={{preset='bad'}}"),
        "definitions.badge.plot.components[0].placement.plot.default_theme",
    );
    check(
        &format!("[plot]\n{drawing}\ndefault_theme={{preset='bad'}}"),
        "plot.default_theme",
    );
    check(
        &format!("[canvas]\nrows=1\ncolumns=1\n[[canvas.panels]]\nrow=0\ncolumn=0\n[canvas.panels.plot]\n{drawing}\ntheme={{preset='bad'}}"),
        "canvas.panels[0].plot.theme",
    );
    check(
        "[canvas]\nscope='layout'\nrows=1\ncolumns=1\ndefault_theme={preset='bad'}",
        "canvas.default_theme",
    );
    check(
        "[faceted]\nscope='style'\ntheme={}\n[faceted.map.draw.plot]\nscope='style'\nkind='drawing'\ntheme={preset='bad'}",
        "faceted.map.draw.plot.theme",
    );
    check(
        "[plot]\nkind='line'\nscope='style'\ntheme={}\n[[plot.panel_themes]]\npanel=[{facet=1}]\ntheme={preset='bad'}",
        "plot.panel_themes[0].theme",
    );
    check(
        "[faceted]\nscope='style'\ntheme={}\n[faceted.map.draw.plot]\nscope='style'\nkind='drawing'\n[[faceted.map.edits]]\nfacet=1\ntheme={preset='bad'}",
        "faceted.map.edits[0].theme",
    );
}

#[test]
fn explicit_color_scales_keep_legacy_gradient_values_through_recipe() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        output::Format,
        scales::{ColorChannel, ColorDomain, ContinuousColorScale, QualitativePalette},
        style::OpaqueColor,
        NumericValues, Plot,
    };
    let base = Theme::publication();
    let scales = base
        .color_scales()
        .clone()
        .sequential(base.color_scales().get_sequential().clone())?
        .diverging(base.color_scales().get_diverging().clone())?;
    let explicit = base.customize().color_scales(scales).build()?;
    let scatter = |theme: Theme| -> lichtung_plot::Result<String> {
        let out = Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [0., 1.]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new("z", [0., 1.])))
        .continuous_color_scale(ContinuousColorScale::sequential(
            None,
            Some(ColorDomain::exact(0., 1.)?),
        )?)
        .theme(theme)
        .size(520, 400)
        .render()?;
        Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
    };
    let builtin_svg = scatter(base.clone())?;
    let explicit_svg = scatter(explicit.clone())?;
    assert!(builtin_svg.contains("fill=\"#58749F\""));
    assert!(explicit_svg.contains("fill=\"#F7FBFF\""));
    assert!(!explicit_svg.contains("fill=\"#58749F\""));
    let restored = explicit.get_recipe()?.theme()?;
    assert_eq!(restored, explicit);
    assert_eq!(scatter(restored)?, explicit_svg);

    let qualitative = base
        .color_scales()
        .clone()
        .qualitative(QualitativePalette::fixed([OpaqueColor::hex("#123456")?])?)?;
    let authored_other = base.customize().color_scales(qualitative).build()?;
    assert!(scatter(authored_other)?.contains("fill=\"#58749F\""));
    Ok(())
}
