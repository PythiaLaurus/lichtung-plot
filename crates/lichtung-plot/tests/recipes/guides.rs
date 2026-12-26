use lichtung_plot::{
    composition::{CompositionPlan, ImageAsset, ObjectFit, ObjectPosition, Placement},
    guides::{CanvasLegendPolicy, Legend, LegendEntry, LegendGroup, LegendSymbol},
    layout::{PanelPath, ReservedSlot},
    output::Format,
    recipe::{Bindings, CanvasRecipeScope, Recipe, RecipeFigure},
    scales::AlphaMapping,
    Canvas, CategoryValues, Color, FormulaBox, NumericValues, Plot, Result, Text, TextRun,
    TextTarget,
};

const SVG:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="5" cy="5" r="3"/></svg>"#;

fn number(node: roxmltree::Node<'_, '_>, name: &str) -> Option<f64> {
    node.attribute(name)?.parse().ok()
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
    let replacement = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="7"><rect width="14" height="7"/></svg>"#)?;
    let formula = FormulaBox::from_asset(replacement, 7.)?;
    let icon=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="23" height="9"><circle cx="4" cy="4" r="2"/></svg>"#)?;
    let inputs = Bindings::new()
        .bind("key_image", &icon)?
        .bind("formula_box", &formula)?;
    let rebuilt = read.build_with(&inputs)?;
    let second = rebuilt.get_recipe()?;
    assert_eq!(second.bindings().len(), 2);
    let svg = second
        .build_with(&inputs)?
        .render()?
        .encode(Format::svg().preserve_text(true))?;
    let document = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let mut widths = document
        .descendants()
        .filter(|n| n.has_tag_name("image"))
        .map(|n| number(n, "width").unwrap())
        .collect::<Vec<_>>();
    widths.sort_by(f64::total_cmp);
    assert_eq!(widths, [14., 23.]);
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
    let svg = rebuilt
        .compose()?
        .encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let image = doc.descendants().find(|n| n.has_tag_name("image")).unwrap();
    assert_eq!(
        (number(image, "width"), number(image, "height")),
        (Some(20.), Some(12.))
    );
    assert!(doc
        .descendants()
        .any(|n| n.has_tag_name("text") && n.text() == Some("plate")));
    let line = doc
        .descendants()
        .find(|n| n.has_tag_name("polyline"))
        .unwrap();
    assert_eq!(number(line, "stroke-width"), Some(3.));
    assert!(line
        .ancestors()
        .any(|n| number(n, "x") == Some(3.) && number(n, "y") == Some(4.)));
    Ok(())
}

#[test]
fn grid_and_composition_routes_resolve_against_rebound_contributors() -> Result<()> {
    let x = NumericValues::new("x", [0., 1.]);
    let y = NumericValues::new("y", [1., 0.]);
    let plot = Plot::line(x.clone(), y.clone()).hue(CategoryValues::new("group", ["Old", "Old"])?);
    let hue = CategoryValues::new("group", ["North", "South"])?;
    for (policy, legend) in [
        (CanvasLegendPolicy::PerPlot, Legend::from_panel("trace")),
        (CanvasLegendPolicy::Shared, Legend::shared()),
    ] {
        let source = Canvas::grid(1, 2)?
            .legend_policy(policy)
            .panel(0, 0, &legend)?
            .panel(0, 1, &plot)?
            .name_panel(0, 1, "trace")?;
        let bindings = Bindings::new()
            .bind("trace_x", &x)?
            .bind("trace_y", &y)?
            .bind("trace_hue", &hue)?;
        let RecipeFigure::Canvas(rebuilt) = source.get_recipe()?.build_with(&bindings)? else {
            panic!("canvas")
        };
        let output = rebuilt.get_recipe()?.build_with(&bindings)?.render()?;
        assert!(output
            .text_metrics_in(&PanelPath::from((0, 0)), TextTarget::guide_entry(0, 1))?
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
            .bind("base_trace_y", &y)?
            .bind("base_trace_hue", &hue)?;
        let rebuilt = plan
            .get_recipe()?
            .composition_with(&inputs)?
            .get_recipe()?
            .composition_with(&inputs)?;
        let svg = rebuilt
            .compose()?
            .encode(Format::svg().preserve_text(true))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let placed = doc
            .descendants()
            .find(|&n| number(n, "x") == Some(50.) && number(n, "y") == Some(60.))
            .unwrap();
        let labels = placed
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .collect::<Vec<_>>();
        assert!(
            labels.contains(&"North") && labels.contains(&"South") && !labels.contains(&"Old"),
            "{labels:?}"
        );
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
    let source = plate("source", line)?;
    let target = plate("receiver", LegendSymbol::line(None))?;
    let format = Format::svg().preserve_text(true);
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        let svg = target
            .clone()
            .apply_style(&style)?
            .render()?
            .encode(format.clone())?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let line = doc
            .descendants()
            .find(|n| n.has_tag_name("polyline"))
            .unwrap();
        assert_eq!(
            (line.attribute("stroke"), number(line, "stroke-width")),
            (Some("#010203"), Some(2.))
        );
        assert_eq!(
            doc.descendants()
                .find(|n| n.has_tag_name("text"))
                .unwrap()
                .text(),
            Some("receiver")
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
            && error.contains("symbol: [1]")
            && error.contains("callback"),
        "{error}"
    );
    let source = Canvas::grid(1, 1)?.panel(0, 0, entry)?;
    for scope in [CanvasRecipeScope::Full, CanvasRecipeScope::Style] {
        let error = source.get_recipe_with_scope(scope).unwrap_err().to_string();
        assert!(
            error.contains("panels[0]")
                && error.contains("symbol: [1]")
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
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("polyline")));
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
    let source = panel(vec![("Low".into(), 0.1), ("High".into(), 0.9)])?;
    let target = panel(vec![("High".into(), 0.2), ("Low".into(), 0.8)])?;
    let style = source.get_recipe()?.style()?;
    let svg = target
        .apply_style(&style)?
        .render()?
        .encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let points = doc
        .descendants()
        .filter(|n| n.has_tag_name("circle"))
        .map(|n| number(n, "fill-opacity").unwrap())
        .collect::<Vec<_>>();
    let labels = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect::<Vec<_>>();
    assert_eq!(labels, ["High", "Low"]);
    assert_eq!(points, [0.9, 0.1]);
    let other = panel(vec![("wrong".into(), 0.1), ("High".into(), 0.9)])?;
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
