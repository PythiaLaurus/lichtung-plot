use lichtung_plot::{
    composition::{ImageAsset, Placement},
    coordinates::AxisRef,
    layout::{GridCellState, ReservedSlot, SizeUnit, TextPanel},
    recipe::{CanvasRecipeScope, Recipe, RecipeFigure},
    Canvas, NumericValues, Plot, Theme,
};

fn line() -> lichtung_plot::Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("day", [0., 1., 2.]),
        NumericValues::new("value", [3., 4., 2.]),
    )
}

#[test]
fn layout_keeps_named_spans_reservations_and_both_themes_without_inputs(
) -> lichtung_plot::Result<()> {
    let asset = ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12' fill='red'/></svg>")?;
    let original = Canvas::grid(2, 3)?
        .default_theme(Theme::nature())
        .theme(Theme::science())
        .size_with_unit(400., 220., SizeUnit::Millimeter)?
        .panel_span(0, 0, 2, 1, line())?
        .name_panel(0, 0, "overview")?
        .panel(0, 1, line())?
        .name_panel(0, 1, "detail")?
        .panel(1, 1, TextPanel::new("Notes", "Independent content")?)?
        .reserve(0, 2, ReservedSlot::at_least(100., 80.)?.span(2, 1)?)?
        .panel_placement(Placement::in_slot(&asset, 0, 2)?)?
        .range_group(AxisRef::X, ["overview", "detail"])?;
    let layout = original.get_recipe_with_scope(CanvasRecipeScope::Layout)?;
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = Theme::publication().with_context(|| layout.build())?
    else {
        panic!("Canvas")
    };
    assert_eq!(template.get_theme(), Some(&Theme::science()));
    assert_eq!(template.get_default_theme(), Some(&Theme::nature()));
    assert!(template.slots().iter().all(|slot| !slot.is_filled()));
    assert_eq!(
        template.layout_report()?.grid_cells()[0].state(),
        GridCellState::Vacant
    );

    let partial = template.panel_named("overview", line())?;
    let report = partial.layout_report()?;
    let cells = report.grid_cells();
    assert_eq!(cells[0].state(), GridCellState::Filled);
    assert_eq!(cells[1].state(), GridCellState::Vacant);
    assert_eq!(cells[2].state(), GridCellState::Reserved);
    assert_eq!(cells[2].slot().unwrap().reservation(), Some((100., 80.)));
    assert_eq!(cells[3].state(), GridCellState::Covered);
    assert_eq!(cells[3].anchor(), Some((0, 0)));
    Ok(())
}

#[test]
fn shared_axes_and_borrowed_slots_require_the_right_owner_before_loading_inputs() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plate.toml");
    let prefix = r#"
recipe_version="0.5.0"
[bindings.trend]
path="missing.csv"
[canvas]
rows=1
columns=2
"#;
    for (panels, message) in [
        (
            r#"panels=[{row=0,column=0,name="overview",plot={kind="line",input.xy={binding="trend",x="x",y="y"}}},{row=0,column=1,name="notes",text={title="A",body="B"}}]
range_groups=[{panels=["overview","notes"]}]"#,
            "shared scientific axes",
        ),
        (
            r#"panels=[{row=0,column=0,plot={kind="line",input.xy={binding="trend",x="x",y="y"}}},{slot=[0,1],asset="missing.svg"}]"#,
            "reserved anchor",
        ),
    ] {
        std::fs::write(&path, format!("{prefix}{panels}")).unwrap();
        let error = Recipe::read(&path).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
    }
}

#[test]
fn native_content_binding_checks_portability_in_the_core() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("native.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
[bindings.model]
[canvas]
rows=1
columns=1
panels=[{row=0,column=0,native={binding="model"}}]
"#,
    )
    .unwrap();
    let recipe = Recipe::read(&path).unwrap();
    let plot = line();
    recipe.build_with([("model", &plot)]).unwrap();
    let bad = plot.x_tick_format(
        lichtung_plot::NumericFormat::default().value_function(|_| Ok("custom".into())),
    );
    let error = recipe
        .build_with([("model", &bad)])
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("formatting callback"), "{error}");
}

#[test]
fn canvas_recipes_reject_at_box_and_named_free_placements() -> lichtung_plot::Result<()> {
    let asset = ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10'><rect width='20' height='10' fill='red'/></svg>")?;
    let at = Canvas::grid(1, 2)?
        .reserve(0, 1, (40., 30.))?
        .panel_placement(Placement::at(&asset, (5., 5.))?)?;
    for scope in [
        None,
        Some(CanvasRecipeScope::Layout),
        Some(CanvasRecipeScope::Style),
    ] {
        let error = match scope {
            None => at.get_recipe(),
            Some(scope) => at.get_recipe_with_scope(scope),
        }
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("at/box") || error.contains("reserved-slot"),
            "{error}"
        );
    }
    let named = Canvas::grid(1, 2)?
        .reserve(0, 1, (40., 30.))?
        .panel_placement(("mark", Placement::in_slot(&asset, 0, 1)?))?;
    let error = named.get_recipe().unwrap_err().to_string();
    assert!(error.contains("named"), "{error}");
    let boxed = Canvas::grid(1, 2)?
        .reserve(0, 1, (40., 30.))?
        .panel_placement(Placement::boxed(
            &asset,
            lichtung_plot::layout::RectRef::slot(0, 1),
        )?)?;
    let recipe = boxed.get_recipe()?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("reserved-slot.toml");
    recipe.write(&path)?;
    let loaded = Recipe::read(&path)?;
    let RecipeFigure::Canvas(restored) = loaded.build_with([("placement_0_asset", &asset)])? else {
        panic!("Canvas");
    };
    assert_eq!(restored.free_panels().len(), 1);
    assert!(restored.free_panels()[0].rect().is_none());
    let style = boxed.get_recipe_with_scope(CanvasRecipeScope::Style)?;
    assert!(boxed.clone().apply_style(&style).is_ok());
    Ok(())
}
