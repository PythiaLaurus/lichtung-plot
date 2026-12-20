use lichtung_plot::{
    composition::{CompositionPlan, ImageAsset, ObjectFit, ObjectPosition, Placement},
    coordinates::Orientation,
    guides::{CanvasLegendPolicy, Legend, LegendEntry, LegendGroup, LegendSymbol},
    layout::{PanelPath, ReservedSlot},
    output::Format,
    recipe::{Bindings, CanvasRecipeScope, Recipe, RecipeFigure},
    scales::{AlphaMapping, ColorDomain, ContinuousColorScale},
    style::{LinePattern, PointShape, StyleOverride},
    Canvas, Color, FormulaBox, NumericFormat, NumericValues, Plot, Result, Text, TextRun,
    TextRunStyle, TextTarget, Theme,
};

const SVG:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="5" cy="5" r="3"/></svg>"#;

fn groups(label: &str, ink: Color, sample: f64) -> Result<Legend> {
    let line = LegendSymbol::line(ink)
        .width(2.5)?
        .pattern(LinePattern::Dashed)?;
    let symbol_for = |shape: PointShape| -> Result<LegendSymbol> {
        let marker = LegendSymbol::point(None)
            .shape(shape)?
            .radius(4)?
            .point_outline(StyleOverride::Disabled)?;
        LegendSymbol::combine([
            line.clone(),
            marker,
            LegendSymbol::fill(ink.alpha(0.)?),
            line.clone(),
        ])
    };
    let entries = [
        ("circle", PointShape::Circle),
        ("square", PointShape::Square),
        ("diamond", PointShape::Diamond),
        ("triangle_up", PointShape::TriangleUp),
        ("triangle_down", PointShape::TriangleDown),
    ]
    .into_iter()
    .map(|(name, shape)| {
        let symbol = symbol_for(shape)?;
        let math = Text::runs(vec![
            TextRun::Math(r"\frac{1}{2}".into()).style(TextRunStyle::default().color(ink))
        ])
        .alt_text(format!("{label} {name}"));
        Ok(LegendEntry::new(math, symbol))
    })
    .collect::<Result<Vec<_>>>()?;
    let symbol = symbol_for(PointShape::Circle)?;
    Legend::groups([
        LegendGroup::entries(entries)?.title(format!("Key {label}")),
        LegendGroup::swatches([ink, ink.alpha(0.)?, ink])?
            .labels([label, "middle", "end"])?
            .cell_size(96.25)?,
        LegendGroup::alpha(
            AlphaMapping::Linear {
                domain: [0., 10.],
                range: [0.1, 1.],
            },
            symbol,
        )?
        .component(1)?
        .examples([10., sample, 0.])?,
        LegendGroup::colorbar(
            ContinuousColorScale::sequential(None, Some(ColorDomain::exact(-10., 50.)?))?
                .alpha_range(Some((0.2, 0.9)))?,
        )?
        .orientation(Orientation::Horizontal)
        .format(NumericFormat::default().suffix("!")?),
    ])
}

#[test]
fn full_and_style_keep_ordered_parts_math_and_receiver_examples() -> Result<()> {
    let plate = |legend| Canvas::mosaic([["key"]])?.panel_named("key", legend);
    let ink = Color::rgb(12, 34, 56);
    let source = plate(groups("source", ink, 1.)?)?.default_theme(Theme::science());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("guide.toml");
    source.recipe(&path)?;
    let full = Recipe::read(&path)?;
    let rebuilt = Theme::nature().with_context(|| full.build())?;
    let format = Format::svg().preserve_text(true);
    let expected = source.render()?.encode(format.clone())?;
    assert_eq!(
        rebuilt
            .get_recipe()?
            .build()?
            .render()?
            .encode(format.clone())?,
        expected
    );
    let target =
        plate(groups("receiver", Color::rgb(17, 21, 33), 7.)?)?.default_theme(Theme::chi());
    let expected = plate(groups("receiver", ink, 7.)?)?
        .theme(Theme::science())
        .render()?
        .encode(format.clone())?;
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        full.style()?,
    ] {
        style.write(&path)?;
        assert!(!std::fs::read_to_string(&path)?.contains("source"));
        let applied = target.clone().apply_style(&path)?;
        assert_eq!(applied.get_default_theme(), Some(&Theme::chi()));
        assert_eq!(applied.render()?.encode(format.clone())?, expected);
    }
    Ok(())
}

#[test]
fn nested_image_and_formula_rebind_and_recapture_independently() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(SVG)?;
    let key = LegendSymbol::image(&asset)
        .fit(ObjectFit::None)?
        .position(ObjectPosition::top_left())?
        .key_size((32., 12.))?;
    let label = Text::runs(vec![TextRun::formula(FormulaBox::from_asset(
        asset.clone(),
        9.,
    )?)]);
    let entry = LegendEntry::new(
        label,
        LegendSymbol::combine([LegendSymbol::point(None), key])?,
    );
    let source = Canvas::grid(1, 1)?.panel(0, 0, &entry)?;
    let mut full = source.get_recipe()?;
    assert_eq!(full.bindings().len(), 2);
    for (suffix, new) in [
        ("symbol[1].asset", "key_image"),
        ("label.runs[0].formula", "formula_box"),
    ] {
        let role = format!("canvas.panels[0].guide.groups[0].entries[0].{suffix}");
        let name = full
            .bindings()
            .iter()
            .find(|b| b.requirements()[0].role() == role)
            .expect("declared graphic")
            .name()
            .to_owned();
        full.rename_binding(&name, new)?;
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("key.toml");
    full.write(&path)?;
    let read = Recipe::read(path)?;
    let formula = FormulaBox::from_asset(asset.clone(), 7.)?;
    let inputs = Bindings::new()
        .bind("key_image", &asset)?
        .bind("formula_box", &formula)?;
    let rebuilt = read.build_with(&inputs)?;
    let second = rebuilt.get_recipe()?;
    assert_eq!(second.bindings().len(), 2);
    second.build_with(&inputs)?.render()?;
    assert!(read.style()?.bindings().is_empty());
    assert!(source
        .get_recipe_with_scope(CanvasRecipeScope::Layout)?
        .bindings()
        .is_empty());
    Ok(())
}

#[test]
fn composition_rebuilds_standalone_and_placed_guides_and_moves_image_paths() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let moved = tempfile::tempdir()?;
    let input = dir.path().join("plan.toml");
    let output = moved.path().join("moved.toml");
    std::fs::write(
        &input,
        r#"recipe_version="0.7.0"
[base.guide]
groups=[{entries=[{label="plate",symbol=[{kind="image",asset="key.svg",key_size="intrinsic"}]}]}]
[[placements]]
at=[3,4]
guide.symbol=[{kind="line",width=3}]
"#,
    )?;
    let read = Recipe::read(input)?;
    read.write(&output)?;
    std::fs::write(dir.path().join("key.svg"), SVG)?;
    let plan = Recipe::read(output)?.composition()?;
    let rebuilt = plan.get_recipe()?.composition()?;
    let entry = LegendEntry::new(
        "plate",
        LegendSymbol::image(ImageAsset::from_svg_bytes(SVG)?)
            .key_size(lichtung_plot::guides::KeySize::Intrinsic)?,
    );
    let direct = CompositionPlan::new(
        entry,
        [Placement::at(
            LegendSymbol::line(None).width(3.)?,
            (3., 4.),
        )?],
    )?;
    let format = Format::svg().preserve_text(true);
    assert_eq!(
        rebuilt.compose()?.encode(format.clone())?,
        direct.compose()?.encode(format)?
    );
    Ok(())
}

#[test]
fn grid_and_composition_routes_resolve_against_rebound_contributors() -> Result<()> {
    let x = NumericValues::new("x", [0., 1.]);
    let y = NumericValues::new("y", [1., 0.]);
    let plot = Plot::line(x.clone(), NumericValues::new("y", [2., 4.]))
        .series_key(lichtung_plot::elements::LayerKey::Label("series".into()));
    let receiver = Plot::line(x.clone(), y.clone())
        .series_key(lichtung_plot::elements::LayerKey::Label("series".into()));
    for (policy, legend) in [
        (CanvasLegendPolicy::PerPlot, Legend::from_panel("trace")),
        (CanvasLegendPolicy::Shared, Legend::shared()),
    ] {
        let source = Canvas::grid(1, 2)?
            .legend_policy(policy)
            .panel(0, 0, &legend)?
            .panel(0, 1, &plot)?
            .name_panel(0, 1, "trace")?;
        let bindings = Bindings::new().bind("trace_x", &x)?.bind("trace_y", &y)?;
        let RecipeFigure::Canvas(rebuilt) = source.get_recipe()?.build_with(&bindings)? else {
            panic!("canvas")
        };
        let output = rebuilt.get_recipe()?.build_with(&bindings)?.render()?;
        assert!(output
            .text_metrics_in(&PanelPath::from((0, 0)), TextTarget::guide_entry(0, 0))?
            .visible_bounds()
            .is_some());
        let plan_for = |plot| {
            CompositionPlan::new(
                Canvas::grid(1, 1)?
                    .legend_policy(policy)
                    .panel(0, 0, plot)?
                    .name_panel(0, 0, "trace")?
                    .size(640, 480),
                [Placement::at(&legend, (50., 60.))?],
            )
        };
        let plan = plan_for(&plot)?;
        let inputs = Bindings::new()
            .bind("base_trace_x", &x)?
            .bind("base_trace_y", &y)?;
        let rebuilt = plan
            .get_recipe()?
            .composition_with(&inputs)?
            .get_recipe()?
            .composition_with(&inputs)?;
        let format = Format::svg().preserve_text(true);
        let svg = rebuilt.compose()?.encode(format.clone())?;
        assert!(String::from_utf8_lossy(&svg).contains(">series</text>"));
        assert_eq!(svg, plan_for(&receiver)?.compose()?.encode(format)?);
    }
    Ok(())
}

#[test]
fn borrowed_slot_style_matches_glyph_roles_and_preserves_labels() -> Result<()> {
    let plate = |text: &str, symbol| {
        Canvas::grid(1, 1)?
            .reserve(0, 0, ReservedSlot::at_least(180., 90.)?)?
            .panel_placement(Placement::in_slot(LegendEntry::new(text, symbol), 0, 0)?)
    };
    let line = LegendSymbol::line(Color::rgb(1, 2, 3)).width(2.)?;
    let source = plate("source", line.clone())?;
    let target = plate("receiver", LegendSymbol::line(None))?;
    let format = Format::svg().preserve_text(true);
    let expected = plate("receiver", line)?.render()?.encode(format.clone())?;
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert_eq!(
            target
                .clone()
                .apply_style(&style)?
                .render()?
                .encode(format.clone())?,
            expected
        );
        let error = plate("receiver", LegendSymbol::point(None))?
            .apply_style(&style)
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains("placements[0]: guide: groups[0]: entries[0]: symbol[0]")
                && error.contains("symbol part"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn callbacks_fail_at_the_exact_part_without_running_and_invalid_groups_fail_at_read() -> Result<()>
{
    let symbol = LegendSymbol::combine([
        LegendSymbol::point(None),
        LegendSymbol::build(|| panic!("capture executed callback")),
    ])?;
    let entry = LegendEntry::new("entry", symbol);
    let plan = CompositionPlan::new(
        LegendSymbol::point(None),
        [Placement::at(&entry, (0., 0.))?],
    )?;
    let error = plan.get_recipe().unwrap_err().to_string();
    assert!(
        error.contains("placements[0].guide")
            && error.contains("[1]")
            && error.contains("callback"),
        "{error}"
    );
    let source = Canvas::grid(1, 1)?.panel(0, 0, entry)?;
    for scope in [CanvasRecipeScope::Full, CanvasRecipeScope::Style] {
        let error = source.get_recipe_with_scope(scope).unwrap_err().to_string();
        assert!(
            error.contains("panels[0]")
                && error.contains("symbol")
                && error.contains("[1]")
                && error.contains("callback"),
            "{error}"
        );
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invalid.toml");
    for (body, reason) in [
        (
            "entries=[{reference={kind='entries',entry='A'}}]",
            "automatic legend baseline",
        ),
        ("colorbar={kind='sequential'}", "explicit color domain"),
        (
            "alpha={kind='linear',domain=[0,1],range=[0,1]},symbol=[{kind='line'},{kind='point'}]",
            "explicit component",
        ),
        (
            "entries=[{label='A',symbol=[{kind='point',radius=0}]}]",
            "radius",
        ),
    ] {
        std::fs::write(&path,format!("recipe_version='0.7.0'\n[canvas]\nrows=1\ncolumns=1\npanels=[{{row=0,column=0,guide.groups=[{{{body}}}]}}]"))?;
        let error = Recipe::read(&path).unwrap_err().to_string();
        assert!(
            error.contains("panels[0].guide") && error.contains(reason),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn bound_native_guide_recaptures_the_content_role_and_rejects_callbacks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bound.toml");
    std::fs::write(
        &path,
        r#"recipe_version="0.7.0"
[bindings.key]
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,native={binding="key"}}]
"#,
    )?;
    let recipe = Recipe::read(path)?;
    let entry = LegendEntry::new("first", LegendSymbol::point(None));
    let rebound = recipe.build_with([("key", &entry)])?.get_recipe()?;
    assert_eq!(
        rebound.bindings()[0].requirements()[0].role(),
        "canvas.panels[0].native"
    );
    let symbol = LegendSymbol::line(None);
    let out = rebound.build_with([("key", &symbol)])?.render()?;
    assert!(out
        .text_metrics_in(&PanelPath::from((0, 0)), TextTarget::guide_entry(0, 0))
        .is_err());
    let key = LegendSymbol::build(|| panic!("binding validation executed a callback"));
    let error = recipe.build_with([("key", key)]).err().unwrap().to_string();
    assert!(
        error.contains("callback") && error.contains("native"),
        "{error}"
    );
    Ok(())
}

#[test]
fn alpha_style_matches_original_keys_without_reordering_the_receiver() -> Result<()> {
    let panel = |entries| {
        Canvas::grid(1, 1)?.panel(
            0,
            0,
            LegendGroup::alpha(
                AlphaMapping::Categorical(entries),
                LegendSymbol::point(None),
            )?,
        )
    };
    let source = panel(vec![("low".into(), 0.1), ("high".into(), 0.9)])?;
    let target = panel(vec![("high".into(), 0.2), ("low".into(), 0.8)])?;
    let expected = panel(vec![("high".into(), 0.9), ("low".into(), 0.1)])?;
    let style = source.get_recipe()?.style()?;
    let format = Format::svg().preserve_text(true);
    assert_eq!(
        target
            .apply_style(&style)?
            .render()?
            .encode(format.clone())?,
        expected.render()?.encode(format)?
    );
    let other = panel(vec![("wrong".into(), 0.1), ("high".into(), 0.9)])?;
    let error = other.apply_style(&style).err().unwrap().to_string();
    assert!(
        error.contains("groups[0]") && error.contains("category key"),
        "{error}"
    );
    Ok(())
}

#[test]
fn image_style_uses_the_receivers_intrinsic_size_and_rejects_missing_dimensions() -> Result<()> {
    use lichtung_plot::{guides::KeySize, layout::RectRef};
    let symbol =
        LegendSymbol::image(ImageAsset::from_svg_bytes(SVG)?).key_size(KeySize::Intrinsic)?;
    let source = Canvas::grid(1, 1)?.panel(0, 0, symbol)?;
    let receiver = |svg: &[u8]| {
        Canvas::grid(1, 1)?.panel(0, 0, LegendSymbol::image(ImageAsset::from_svg_bytes(svg)?))
    };
    let target = receiver(br#"<svg xmlns="http://www.w3.org/2000/svg" width="54" height="41"/>"#)?;
    let missing = receiver(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 54 41"/>"#)?;
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let applied = target.clone().apply_style(&style)?;
        let report = applied.layout_report()?;
        let rect = report.rect(&RectRef::panel(PanelPath::from((0, 0))))?;
        assert_eq!((rect.width(), rect.height()), (54., 41.));
        let err = missing
            .clone()
            .apply_style(&style)
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains("guide") && err.contains("symbol[0].key_size"),
            "{err}"
        );
    }
    Ok(())
}

#[test]
fn dormant_legend_plan_matches_native_keys_and_keeps_receiver_actions() -> Result<()> {
    use lichtung_plot::guides::{
        LegendAnchor, LegendContent, LegendEdit, LegendGroupKind, LegendRef,
    };

    let member = |key: &str| {
        LegendRef::group(LegendGroupKind::Entries)
            .field("group")
            .entry(key)
    };
    let canvas = |label: &str, ink: Color, structural: LegendEdit, key: &str| -> Result<Canvas> {
        let note = LegendEntry::new(label, LegendSymbol::line(ink));
        let section = LegendGroup::entries([note.clone()])?;
        let plan = LegendContent::extend_with_edits(
            [section],
            [],
            [
                LegendEdit::insert(LegendAnchor::before(member("b")), [note.clone()])?,
                structural,
                LegendEdit::update(member(key))
                    .label(label)
                    .symbol(LegendSymbol::fill(ink))
                    .into(),
                LegendEdit::replace(member("d"), note),
            ],
        )?;
        Ok(Canvas::grid(1, 1)?
            .panel(0, 0, Text::new("no baseline"))?
            .legend_content(plan))
    };
    let ink = Color::rgb(11, 54, 85);
    let source = canvas("first", ink, LegendEdit::remove(member("c")), "a")?;
    let full = source.get_recipe()?;
    let RecipeFigure::Canvas(copy) = full.build()? else {
        panic!("expected a canvas")
    };
    assert_eq!(copy.get_legend_content(), source.get_legend_content());
    copy.render()?;
    let RecipeFigure::Canvas(blank) = source
        .get_recipe_with_scope(CanvasRecipeScope::Layout)?
        .build()?
    else {
        panic!("expected a layout")
    };
    assert!(blank.get_legend_content().is_auto());
    let movement = || LegendEdit::move_to(member("c"), LegendAnchor::after(member("a")));
    let expected = canvas("second", ink, movement(), "a")?;
    let receiver = |key| canvas("second", Color::rgb(91, 29, 14), movement(), key);
    for style in [
        full.style()?,
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
    ] {
        let styled = receiver("a")?.apply_style(&style)?;
        assert_eq!(styled.get_legend_content(), expected.get_legend_content());
        assert!(receiver("A")?.apply_style(&style).is_err());
    }
    Ok(())
}
