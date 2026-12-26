use lichtung_plot::{
    composition::{CompositionPlan, Placement},
    coordinates::{Axis, AxisOptions, AxisRef, AxisValue, MajorTicks, MinorTicks, Ticks},
    data::{Date, DateValues, RawKey, RawKeyValues},
    layout::{LayoutRect, PanelPath, RectRef, ReservedSlot},
    output::Format,
    recipe::{Bindings, CanvasRecipeScope, Recipe, RecipeFigure},
    Canvas, NumericValues, Plot, Result, Text, TextRun, TextTarget,
};

fn document(recipe: &Recipe) -> Result<toml_edit::DocumentMut> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("axis.toml");
    recipe.write(&path)?;
    Ok(std::fs::read_to_string(path)?.parse().unwrap())
}

fn tick(
    frame: &lichtung_plot::elements::PickFrame,
    column: usize,
    target: TextTarget,
) -> Result<lichtung_plot::guides::AxisTickHit> {
    let panel = PanelPath::root().panel(0, column);
    let label = frame
        .output()
        .text_metrics_in(&panel, target)?
        .visible_bounds()
        .unwrap();
    let center = (
        label.left() + 0.5 * label.width(),
        label.top() + 0.5 * label.height(),
    );
    Ok(frame
        .hit_test_with_radius(center, 2.)?
        .iter()
        .find_map(|hit| match hit.guide() {
            Some(lichtung_plot::guides::GuideHit::AxisTick(t)) if hit.panel() == &panel => {
                Some(t.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing tick in {panel:?} at {center:?}")))
}

#[test]
fn band_keeps_the_hidden_declaration_and_rebinds_a_rich_exact_tick() -> Result<()> {
    let formula = super::formulas::measured(20.)?;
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
            (5., Text::runs(vec![TextRun::formula(formula)])),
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
    let RecipeFigure::Canvas(rebuilt) =
        full.build_with([(binding.name(), super::formulas::measured(47.)?)])?
    else {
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
    let out = rebuilt.render()?;
    let metrics = out.text_metrics_in(&(0, 0).into(), TextTarget::tick_label(AxisRef::X, 1))?;
    assert_eq!(metrics.lines()[0].advance().to_bits(), 47_f64.to_bits());
    assert!(metrics.visible_bounds().is_some());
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
    let frame = rebuilt.render_for_picking()?;
    for (column, keys) in [[RawKey::from(1), "1".into()], ["new".into(), 1.into()]]
        .iter()
        .enumerate()
    {
        for (slot, key) in keys.iter().enumerate() {
            let t = tick(&frame, column, TextTarget::tick_label(AxisRef::Y, slot))?;
            assert_eq!(t.category_key(), Some(key));
        }
    }
    assert_eq!(
        tick(&frame, 2, TextTarget::tick_label(AxisRef::Y, 0))?.value(),
        Some(&AxisValue::Date(Date::new(2024, 1, 1)?))
    );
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
    .x_minor_ticks(MinorTicks::positions([3.125])?);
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
    let frame = full.composition_with(&inputs)?.render_for_picking()?;
    let svg = frame.output().encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        std::str::from_utf8(&svg)
            .unwrap()
            .matches(">borrowed</text>")
            .count(),
        1
    );
    // The borrowed band is the only placement. The supplier shows no minor labels.
    let slot = frame.output().layout_report()?.rect(&RectRef::slot(0, 2))?;
    let center = (
        slot.left() + slot.width() * 0.5,
        slot.top() + slot.height() * 0.5,
    );
    let hits = frame.hit_test_with_radius(center, slot.width() * 0.2)?;
    assert!(
        hits.iter().any(|hit| {
            hit.placement_index() == Some(0)
                && matches!(hit.guide(), Some(lichtung_plot::guides::GuideHit::AxisTick(t))
                if t.is_minor() && t.value() == Some(&AxisValue::Numeric(3.125)))
        }),
        "{hits:?}"
    );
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
            .unit("mm")?
            .minor_ticks(MinorTicks::automatic()),
    );
    let receiver = Axis::right((30., 50.))?
        .options(
            AxisOptions::new()
                .label("receiver")
                .unit("s")?
                .minor_ticks(MinorTicks::positions([42.])?),
        )
        .major(MajorTicks::exact([
            (30., Text::new("start")),
            (50., Text::new("end")),
        ]));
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
        assert_eq!(options["unit"]["expression"].as_str(), Some("s"));
        assert_eq!(options["label"].as_str(), Some("receiver"));
        // Only the reserved band shows minor labels. The other panel has the
        // same position, but only its major ticks are labelled.
        let svg = applied
            .render()?
            .encode(Format::svg().preserve_text(true))?;
        let text = std::str::from_utf8(&svg).unwrap();
        assert_eq!(text.matches(">42</text>").count(), 1);
        assert_eq!(text.matches(">receiver</text>").count(), 1);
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
    let plan =
        full.composition_with([("base_values", NumericValues::new("depth", [3., 4., 6.]))])?;
    let rebound = plan.get_recipe()?;
    let doc = document(&rebound)?;
    let axis = &doc["base"]["axis"];
    assert_eq!(axis["options"]["window"][1].as_float(), Some(10.));
    let binding = &rebound.bindings()[0];
    assert_eq!(binding.requirements()[0].role(), "base.axis.values");
    let invalid = NumericValues::new("depth", [f64::NAN]);
    let error = rebound
        .composition_with([(binding.name(), invalid)])
        .and_then(|p| p.compose())
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("depth") && error.contains("slot 0") && error.contains("finite"),
        "{error}"
    );
    plan.compose()?;
    Ok(())
}
