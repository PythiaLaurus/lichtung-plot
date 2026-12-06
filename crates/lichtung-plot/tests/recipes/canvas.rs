use lichtung_plot::{
    composition::{ImageAsset, ObjectFit, ObjectPosition, PanelImage, Placement},
    coordinates::AxisRef,
    layout::{GridCellState, PanelPath, ReservedSlot, SizeUnit, TextPanel},
    output::Format,
    recipe::{Bindings, CanvasRecipeScope, Recipe, RecipeFigure},
    Canvas, NumericValues, Plot, Theme,
};

fn line() -> lichtung_plot::Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("day", [0., 1., 2.]),
        NumericValues::new("value", [3., 4., 2.]),
    )
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one grid's complete and fillable renderings are compared with the same actual owners"
)]
fn complete_canvas_and_fillable_layout_retain_real_owners_and_theme_slots() {
    let asset = ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12' fill='red'/></svg>").unwrap();
    let original = Canvas::grid(2, 3)
        .unwrap()
        .default_theme(Theme::nature())
        .theme(Theme::science())
        .size_with_unit(400., 220., SizeUnit::Millimeter)
        .unwrap()
        .panel_span(0, 0, 2, 1, line().default_theme(Theme::chi()))
        .unwrap()
        .name_panel(0, 0, "overview")
        .unwrap()
        .panel(0, 1, line().theme(Theme::chi()))
        .unwrap()
        .name_panel(0, 1, "detail")
        .unwrap()
        .panel(
            1,
            1,
            TextPanel::new("Notes", "Independent content").unwrap(),
        )
        .unwrap()
        .reserve(
            0,
            2,
            ReservedSlot::at_least(100., 80.)
                .unwrap()
                .span(2, 1)
                .unwrap(),
        )
        .unwrap()
        .name_panel(0, 2, "photo")
        .unwrap()
        .panel_placement(
            Placement::in_slot(&asset, 0, 2)
                .unwrap()
                .fit(ObjectFit::Contain)
                .position(ObjectPosition::bottom()),
        )
        .unwrap()
        .range_group(AxisRef::X, ["overview", "detail"])
        .unwrap()
        .title("Plate");
    let recipe = original.get_recipe().unwrap();
    let names: Vec<_> = recipe
        .bindings()
        .iter()
        .map(lichtung_plot::recipe::BindingInfo::name)
        .collect();
    assert_eq!(
        names,
        [
            "overview_x",
            "overview_y",
            "detail_x",
            "detail_y",
            "placement_0_asset"
        ]
    );
    let day = NumericValues::new("day", [0., 1., 2.]);
    let value = NumericValues::new("value", [3., 4., 2.]);
    let bindings = Bindings::new()
        .bind("overview_x", &day)
        .unwrap()
        .bind("overview_y", &value)
        .unwrap()
        .bind("detail_x", &day)
        .unwrap()
        .bind("detail_y", &value)
        .unwrap()
        .bind("placement_0_asset", &asset)
        .unwrap();
    recipe.check_with(&bindings).unwrap();
    let RecipeFigure::Canvas(built) = recipe.build_with(&bindings).unwrap() else {
        panic!("Canvas")
    };
    assert_eq!(built.slots(), original.slots());
    assert_eq!(built.get_theme(), Some(&Theme::science()));
    assert_eq!(built.get_default_theme(), Some(&Theme::nature()));
    let format = Format::svg().preserve_text(true);
    assert_eq!(
        built.render().unwrap().encode(format.clone()).unwrap(),
        original.render().unwrap().encode(format).unwrap()
    );
    assert_eq!(
        built
            .get_recipe()
            .unwrap()
            .bindings()
            .iter()
            .map(lichtung_plot::recipe::BindingInfo::name)
            .collect::<Vec<_>>(),
        names
    );

    let layout = original
        .get_recipe_with_scope(CanvasRecipeScope::Layout)
        .unwrap();
    assert!(layout.bindings().is_empty());
    let RecipeFigure::Canvas(template) = Theme::publication()
        .with_context(|| layout.build())
        .unwrap()
    else {
        panic!("Canvas")
    };
    assert_eq!(template.get_theme(), Some(&Theme::science()));
    assert_eq!(template.get_default_theme(), Some(&Theme::nature()));
    assert!(template.slots().iter().all(|slot| !slot.is_filled()));
    assert_eq!(template.slots()[0].reservation(), None);
    assert_eq!(template.slots()[2].reservation(), Some((100., 80.)));
    layout.check().unwrap();
    assert_eq!(
        template.layout_report().unwrap().grid_cells()[0].state(),
        GridCellState::Vacant
    );
    let partial = template.panel_named("overview", line()).unwrap();
    assert_eq!(partial.slots()[0].row_span(), 2);
    assert!(partial.slots()[0].is_filled());
    let report = partial.layout_report().unwrap();
    assert_eq!(report.grid_cells()[1].state(), GridCellState::Vacant);
    assert_eq!(report.grid_cells()[2].state(), GridCellState::Reserved);
    assert_eq!(report.grid_cells()[3].state(), GridCellState::Covered);
    let filled = partial.panel_named("detail", line()).unwrap();
    assert!(filled.layout_report().is_ok());
}

#[test]
fn complete_canvas_preserves_fixed_source_types_and_shared_binding_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.svg");
    std::fs::write(&path,b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12'/></svg>").unwrap();
    let output = line().size(600, 400).render().unwrap();
    let canvas = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, PanelImage::new(&path).width(120.))
        .unwrap()
        .panel(0, 1, &output)
        .unwrap();
    let recipe = canvas.get_recipe().unwrap();
    recipe.write(dir.path().join("fixed.toml")).unwrap();
    assert_eq!(recipe.bindings().len(), 1);
    assert_eq!(recipe.bindings()[0].name(), "panel_0_1_frozen");
    let bindings = Bindings::new().bind("panel_0_1_frozen", &output).unwrap();
    let restored = recipe.build_with(&bindings).unwrap();
    assert_eq!(
        restored.render().unwrap().encode(Format::svg()).unwrap(),
        canvas.render().unwrap().encode(Format::svg()).unwrap()
    );
    let wrong = Bindings::new()
        .bind("panel_0_1_frozen", ImageAsset::from_path(&path).unwrap())
        .unwrap();
    assert!(recipe.build_with(&wrong).is_err());

    let file = dir.path().join("shared.toml");
    std::fs::write(
        &file,
        r#"
recipe_version="0.4.0"
[bindings.trend]
[canvas]
rows=1
columns=2
[[canvas.panels]]
name="left"
row=0
column=0
plot.kind="line"
plot.input.xy={binding="trend",x="day",y="mean"}
[[canvas.panels]]
name="right"
row=0
column=1
plot.kind="line"
plot.input.xy={binding="trend",x="day",y="mean"}
"#,
    )
    .unwrap();
    let table = Bindings::new()
        .bind("day", NumericValues::new("day", [0., 1., 2.]))
        .unwrap()
        .bind("mean", NumericValues::new("mean", [2., 3., 4.]))
        .unwrap();
    let data = Bindings::new().bind("trend", &table).unwrap();
    let recipe = Recipe::read(file).unwrap();
    let built = recipe.build_with(&data).unwrap();
    let captured = built.get_recipe().unwrap();
    assert_eq!(captured.bindings().len(), 1);
    assert_eq!(captured.bindings()[0].name(), "trend");
    assert_eq!(captured.bindings()[0].requirements().len(), 4);
    let RecipeFigure::Canvas(canvas) = built else {
        panic!("Canvas")
    };
    assert!(canvas
        .layout_report()
        .unwrap()
        .rect(&lichtung_plot::layout::RectRef::plot_area(PanelPath::from(
            "right"
        )))
        .is_ok());
}

#[test]
fn canvas_declarations_reject_missing_and_conflicting_owners_before_reading_sources() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plate.toml");
    let prefix = r#"
recipe_version="0.4.0"
[bindings.trend]
path="missing.csv"
[canvas]
rows=1
columns=2
"#;
    for (panels, message) in [
        (r#"panels=[{row=0,column=0,name="overview"}]"#, "overview"),
        (
            r#"panels=[{row=0,column=0,column_span=2,plot={kind="line",input.xy={binding="trend",x="x",y="y"}}},{row=0,column=1,text={title="A",body="B"}}]"#,
            "overlaps",
        ),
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
recipe_version="0.4.0"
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
    let figure = recipe.build_with([("model", &plot)]).unwrap();
    let exported = figure.get_recipe().unwrap();
    assert_eq!(exported.bindings()[0].name(), "model");
    assert_eq!(
        exported.bindings()[0].requirements()[0].value_type(),
        lichtung_plot::recipe::BindingValueType::Native
    );
    let bad = plot.x_tick_format(
        lichtung_plot::NumericFormat::default().value_function(|_| Ok("custom".into())),
    );
    assert!(recipe.build_with([("model", &bad)]).is_err());
}
