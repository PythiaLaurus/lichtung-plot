use lichtung_plot::{
    composition::{CompositionPlan, ImageAsset, Placement},
    coordinates::{Axis, AxisOptions, AxisRef, MajorTicks, MinorTicks, Ticks},
    data::{Date, DateValues, RawKey, RawKeyValues},
    layout::{LayoutRect, PanelPath, ReservedSlot},
    output::Format,
    recipe::{Bindings, CanvasRecipeScope, Recipe, RecipeFigure},
    Canvas, FormulaBox, NumericValues, Plot, Result, Text, TextRun,
};

fn document(recipe: &Recipe) -> Result<toml_edit::DocumentMut> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("axis.toml");
    recipe.write(&path)?;
    Ok(std::fs::read_to_string(path)?.parse().unwrap())
}

#[test]
fn band_keeps_the_hidden_declaration_and_rebinds_a_rich_exact_tick() -> Result<()> {
    let formula = FormulaBox::from_asset(ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="5" cy="5" r="3"/></svg>"#,
    )?, 9.)?;
    let axis = Axis::top((0., 10.))?
        .options(
            AxisOptions::new()
                .label("hidden title")
                .minor_ticks(MinorTicks::positions([2., 7.])?),
        )
        .show_title(false)
        .show_ticks(false)
        .major(MajorTicks::exact([
            (0., Text::new("zero")),
            (5., Text::runs(vec![TextRun::formula(formula.clone())])),
            (10., Text::math("x_1")),
        ]));
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, Ticks::major(&axis))?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("band.toml");
    canvas.recipe(&path)?;
    let full = Recipe::read(path)?;
    let binding = &full.bindings()[0];
    assert_eq!(
        binding.requirements()[0].role(),
        "canvas.panels[0].ticks.axis.options.exact_ticks[1].label.runs[0].formula"
    );
    let RecipeFigure::Canvas(rebuilt) = full.build_with([(binding.name(), formula)])? else {
        panic!()
    };
    let doc = document(&rebuilt.get_recipe()?)?;
    let ruler = &doc["canvas"]["panels"][0]["ticks"]["axis"];
    assert_eq!(ruler["side"].as_str(), Some("top"));
    assert_eq!(ruler["show_ticks"].as_bool(), Some(false));
    assert_eq!(ruler["show_title"].as_bool(), Some(false));
    assert_eq!(ruler["options"]["label"].as_str(), Some("hidden title"));
    assert!(ruler["options"].get("minor_ticks").is_some());
    assert_eq!(
        ruler["options"]["exact_ticks"][0]["label"].as_str(),
        Some("zero")
    );
    rebuilt.render()?;
    let layout = canvas.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = layout.build()? else {
        panic!()
    };
    assert!(!template.slots()[0].is_filled());
    Ok(())
}

#[test]
fn axis_bindings_retrain_automatic_order_but_enforce_an_authored_order() -> Result<()> {
    let keys = RawKeyValues::new("groups", [1.into(), "1".into()])?;
    let axis = Axis::left(keys)?.category_label(1, Text::math("x_1"))?;
    let dates = DateValues::ymd("days", [(2024, 1, 1), (2024, 1, 2)])?;
    let clock = Axis::right(dates)?.major(MajorTicks::exact([(
        Date::new(2024, 1, 1)?,
        Text::math("t_0"),
    )]));
    let canvas = Canvas::grid(1, 3)?
        .panel(
            0,
            0,
            axis.clone().category_order([RawKey::from(1), "1".into()])?,
        )?
        .name_panel(0, 0, "ordered")?
        .panel(0, 1, axis)?
        .name_panel(0, 1, "automatic")?
        .panel(0, 2, clock)?
        .name_panel(0, 2, "clock")?;
    let full = canvas.get_recipe()?;
    let replacement = RawKeyValues::new("new", ["new".into(), 1.into(), 1.into()])?;
    let bindings = Bindings::new()
        .bind("automatic_values", &replacement)?
        .bind(
            "ordered_values",
            RawKeyValues::new("new", ["1".into(), 1.into()])?,
        )?
        .bind(
            "clock_values",
            DateValues::ymd("days", [(2024, 1, 1), (2024, 1, 3)])?,
        )?;
    let RecipeFigure::Canvas(rebuilt) = full.build_with(&bindings)? else {
        panic!()
    };
    let doc = document(&rebuilt.get_recipe()?)?;
    let panels = &doc["canvas"]["panels"];
    assert!(panels[0]["axis"]["categories"].get("order").is_some());
    assert!(panels[1]["axis"]["categories"].get("order").is_none());
    assert_eq!(panels[2]["axis"]["values_type"].as_str(), Some("date"));
    let bad = Bindings::new()
        .bind("ordered_values", &replacement)?
        .bind("automatic_values", &replacement)?
        .bind(
            "clock_values",
            DateValues::ymd("days", [(2024, 1, 1), (2024, 1, 3)])?,
        )?;
    assert!(full
        .build_with(&bad)
        .err()
        .unwrap()
        .to_string()
        .contains("category key"));
    Ok(())
}

#[test]
fn borrowed_grid_and_composition_bands_use_the_actual_supplier() -> Result<()> {
    let x = NumericValues::new("x", [1., 3.]);
    let y = NumericValues::new("y", [3., 1.]);
    let outer = Plot::scatter(x.clone(), y.clone()).size(1140, 780);
    let ticks = Ticks::major(&Axis::from_panel(PanelPath::root(), AxisRef::X));
    let boxed = Placement::boxed(ticks, (30., 650., 950., 100.))?;
    CompositionPlan::new(&outer, [boxed])?
        .get_recipe()?
        .check_with([("base_x", &x), ("base_y", &y)])?;

    // Only the inset enables minor ticks. Looking up the parent instead
    // would reject a valid recipe, and a missing child must not fall back.
    let child = Plot::scatter(x.clone(), y.clone()).x_minor_ticks(MinorTicks::positions([2.])?);
    let outer = outer.inset(child, LayoutRect::fraction(0.32, 0.15, 0.54, 0.52)?)?;
    let check = |slot| {
        let ticks = Ticks::minor(&Axis::from_panel(PanelPath::root().inset(slot), AxisRef::X));
        CompositionPlan::new(&outer, [Placement::boxed(ticks, (30., 650., 950., 100.))?])?
            .get_recipe()?
            .check_with([
                ("base_x", &x),
                ("base_y", &y),
                ("base_inset_0_x", &x),
                ("base_inset_0_y", &y),
            ])
    };
    check(0)?;
    let error = check(1).unwrap_err();
    assert!(error.to_string().contains("inset panel"), "{error}");

    let source = Plot::line(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [1., 2.]),
    )
    .x_minor_ticks(MinorTicks::positions([3.])?);
    let axis = Axis::from_panel("source", AxisRef::X).options(AxisOptions::new().label("borrowed"));
    let base = Canvas::grid(1, 3)?
        .panel(0, 0, &axis)?
        .panel(0, 1, source)?
        .name_panel(0, 1, "source")?
        .reserve(0, 2, ReservedSlot::at_least(280., 120.)?)?;
    let placement = Placement::in_slot(Ticks::minor(&axis).show_labels(true), 0, 2)?;
    let full = CompositionPlan::new(&base, [placement])?.get_recipe()?;
    let inputs = Bindings::new()
        .bind("base_source_x", NumericValues::new("x", [0., 8.]))?
        .bind("base_source_y", NumericValues::new("y", [5., 6.]))?;
    full.check_with(&inputs)?;
    let output = full.composition_with(&inputs)?.compose()?;
    let svg = output.encode(Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&svg).unwrap().contains("borrowed"));
    let bad = Placement::in_slot(Ticks::minor(&Axis::from_panel("source", AxisRef::Y)), 0, 2)?;
    let error = CompositionPlan::new(base, [bad])?
        .get_recipe()?
        .check_with(&inputs)
        .unwrap_err();
    assert!(error.to_string().contains("Ticks::minor"), "{error}");
    Ok(())
}

#[test]
fn placement_style_preserves_receiver_band_window_units_and_title() -> Result<()> {
    let sender = Axis::left((0., 10.))?.show_spine(false).options(
        AxisOptions::new()
            .label("sender")
            .result_unit("old")
            .minor_ticks(MinorTicks::automatic()),
    );
    let receiver = Axis::right((30., 50.))?.options(
        AxisOptions::new()
            .label("receiver")
            .result_unit("new")
            .minor_ticks(MinorTicks::positions([42.])?),
    );
    let grid = |axis: &Axis, band: Ticks| {
        Canvas::grid(1, 2)?
            .panel(0, 0, axis)?
            .reserve(0, 1, ReservedSlot::at_least(100., 200.)?)?
            .panel_placement(Placement::in_slot(band, 0, 1)?)
    };
    let source = grid(&sender, Ticks::minor(&sender).show_labels(true))?;
    for style in [
        source.get_recipe_with_scope(CanvasRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let applied = grid(&receiver, Ticks::minor(&receiver))?.apply_style(&style)?;
        let doc = document(&applied.get_recipe()?)?;
        let panels = &doc["canvas"]["panels"];
        assert_eq!(panels[0]["axis"]["show_spine"].as_bool(), Some(false));
        let band = &panels[2]["ticks"];
        assert_eq!(band["show_labels"].as_bool(), Some(true));
        assert_eq!(band["axis"]["side"].as_str(), Some("right"));
        let options = &band["axis"]["options"];
        assert_eq!(options["window"][0].as_float(), Some(30.));
        assert_eq!(options["result_unit"].as_str(), Some("new"));
        assert_eq!(options["label"].as_str(), Some("receiver"));
        assert!(grid(&receiver, Ticks::major(&receiver))?
            .apply_style(&style)
            .is_err());
    }
    Ok(())
}

#[test]
fn composition_uses_bound_training_values_even_with_a_configured_window() -> Result<()> {
    let base = Axis::bottom(NumericValues::new("depth", [1., 9.]))?
        .options(AxisOptions::new().limits(0., 10.)?.label("depth"));
    let full = CompositionPlan::new(base, [])?.get_recipe()?;
    let role = &full.bindings()[0].requirements()[0];
    assert_eq!(role.role(), "base.axis.values");
    let plan =
        full.composition_with([("base_values", NumericValues::new("depth", [3., 4., 6.]))])?;
    let doc = document(&plan.get_recipe()?)?;
    let axis = &doc["base"]["axis"];
    assert!(axis.get("values").is_some());
    assert_eq!(axis["options"]["window"][1].as_float(), Some(10.));
    plan.compose()?;
    Ok(())
}
