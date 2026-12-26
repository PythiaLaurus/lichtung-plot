use lichtung_plot::{
    coordinates::{AxisRef, AxisSide},
    elements::ViewTarget,
    layout::{ComponentOptions, FacetSpec, PanelPath, PlacePoint, TextPanel},
    plots::{Cell, CellStyle, CellValue},
    recipe::{Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    text::TextAlignment,
    CategoryValues, Element, NumericValues, Plot, Result, Text, TextRun, TextRunStyle, Theme,
};

fn link(name: &str) -> Result<Element> {
    Element::connector(PlacePoint::xy(1., 2.)?, PlacePoint::xy(3., 4.)?)?.name(name)
}

#[test]
fn mixed_rails_rebind_exact_cells_after_host_facets_change_order() -> Result<()> {
    let x = NumericValues::new("x", [0., 1., 0., 1.]);
    let y = NumericValues::new("y", [1., 2., 2., 3.]);
    let sites = |a, b| CategoryValues::new("site", [a, a, b, b]);
    let table = Plot::table([[1, 2]])?
        .align_columns(PanelPath::root(), AxisRef::X, [0., 1.])?
        .theme(Theme::nature())
        .default_theme(Theme::chi());
    let selected = ViewTarget::facet("all");
    let host = Plot::scatter(x.clone(), y.clone())
        .facet(FacetSpec::column(sites("all", "north")?))
        .add_connector(link("first")?)?
        .component_with(
            &table,
            ComponentOptions::side(AxisSide::Bottom)
                .gap(6.5)?
                .target(selected.clone()),
        )?
        .component_with(
            Text::runs(vec![TextRun::formula(super::formulas::measured(10.)?)]),
            ComponentOptions::side(AxisSide::Right).target(ViewTarget::each()),
        )?
        .add_connector(link("second")?)?
        .component_with(
            Cell::new(3).display("checked"),
            ComponentOptions::side(AxisSide::Top).target(PanelPath::root().facet("north")),
        )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rails.toml");
    host.recipe(&path)?;
    let recipe = Recipe::read(path)?;
    let binding = |role| {
        recipe
            .bindings()
            .iter()
            .find(|b| b.requirements().iter().any(|r| r.role() == role))
            .unwrap()
            .name()
    };
    let rows = [[9_007_199_254_740_992_u64, 9_007_199_254_740_993]];
    let replacement = CellValue::decimal(12300, 3);
    let formula = super::formulas::measured(32.)?;
    let build = |second| {
        recipe.build_with(
            &Bindings::new()
                .bind("x", &x)?
                .bind("y", &y)?
                .bind("facet_column", sites("north", second)?)?
                .bind(binding("plot.components[0].plot.input.rows"), &rows)?
                .bind(
                    binding("plot.components[1].text.body.runs[0].formula"),
                    formula.clone(),
                )?
                .bind(
                    binding("plot.components[2].plot.cells[0].value"),
                    replacement.clone(),
                )?,
        )
    };
    let error = build("south").err().unwrap().to_string();
    assert!(error.contains("components[0]"), "{error}");
    let RecipeFigure::Scatter(rebound) = build("all")? else {
        panic!("scatter")
    };
    let components = rebound.get_components();
    for (index, name) in [(0, "first"), (3, "second")] {
        let item = components.get(index).unwrap();
        let link = item.get_placement().unwrap().get_connector().unwrap();
        assert_eq!(link.get_name(), Some(name));
    }
    let first = components.get(1).unwrap();
    assert_eq!(first.get_target(), Some(&selected));
    assert_eq!(first.get_side(), Some(AxisSide::Bottom));
    assert_eq!(first.get_gap().to_bits(), 6.5_f64.to_bits());
    let restored = first.get_table().unwrap();
    assert_eq!(restored.get_theme(), table.get_theme());
    assert_eq!(restored.get_default_theme(), table.get_default_theme());
    assert_eq!(
        restored.get_column_alignment(),
        table.get_column_alignment()
    );
    assert_eq!(restored.cell(0, 0)?.value(), &rows[0][0].into());
    assert_eq!(restored.cell(0, 1)?.value(), &rows[0][1].into());
    let note = components.get(2).unwrap();
    assert_eq!(
        note.get_text().unwrap().parts()[0].get_formula(),
        Some(&formula)
    );
    assert_eq!(note.get_target(), Some(&ViewTarget::each()));
    let last = components.get(4).unwrap();
    assert_eq!(
        last.get_target(),
        Some(&ViewTarget::panel(PanelPath::root().facet("north")))
    );
    let cell = last.get_table().unwrap().cell(0, 0)?;
    assert_eq!(cell.value(), &replacement);
    assert_eq!(cell.display_text().as_str(), "checked");
    Ok(())
}

#[test]
fn rail_style_preserves_receiving_geometry_defaults_and_content() -> Result<()> {
    let emphasis = CellStyle::new().alignment(TextAlignment::Center);
    let ink = TextRunStyle::default().underline(true);
    let styled = |s: &str| Text::runs(vec![TextRun::from(s).style(ink.clone())]);
    let source = Plot::drawing()
        .add_connector(link("source")?)?
        .component_with(
            Plot::table([[1]])?
                .table_style(emphasis.clone())?
                .default_theme(Theme::chi()),
            ComponentOptions::side(AxisSide::Top),
        )?
        .component_with(
            TextPanel::new(styled("source"), "caption")?,
            ComponentOptions::side(AxisSide::Left),
        )?;
    let table = Plot::table([[73, 52]])?
        .theme(Theme::nature())
        .default_theme(Theme::science());
    let target =
        Plot::drawing().component_with(&table, ComponentOptions::side(AxisSide::Right).gap(4.)?)?;
    let target = target.add_connector(link("local")?)?.component_with(
        TextPanel::new("local", "body")?,
        ComponentOptions::side(AxisSide::Bottom),
    )?;
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let applied = target.clone().apply_style(&style)?;
        let components = applied.get_components();
        let first = components.get(0).unwrap();
        assert_eq!(first.get_side(), Some(AxisSide::Right));
        assert_eq!(first.get_gap().to_bits(), 4_f64.to_bits());
        let edited = first.get_table().unwrap();
        assert_eq!(edited.get_table_style(), Some(&emphasis));
        assert_eq!(edited.get_theme(), None);
        assert_eq!(edited.get_default_theme(), table.get_default_theme());
        assert_eq!(edited.cell(0, 1)?.source(), table.cell(0, 1)?.source());
        let middle = components.get(1).unwrap();
        let connector = middle.get_placement().unwrap().get_connector().unwrap();
        assert_eq!(connector.get_name(), Some("local"));
        let second = components.get(2).unwrap();
        assert_eq!(second.get_side(), Some(AxisSide::Bottom));
        let note = second.get_text_panel().unwrap();
        assert_eq!(note.get_title(), &styled("local"));
        assert_eq!(note.body(), "body");
    }
    Ok(())
}

#[test]
fn a_rail_cannot_also_request_a_floating_position() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("conflict.toml");
    let declaration = r#"
recipe_version="0.7.0"
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.components]]
side="bottom"
plot={kind="table",input={empty={rows=1,columns=1}}}
"#;
    std::fs::write(&path, declaration)?;
    Recipe::read(&path)?.check()?;
    std::fs::write(&path, format!("{declaration}at=[1,2]"))?;
    let error = Recipe::read(&path).unwrap_err().to_string();
    assert!(
        error.contains("components[0]") && error.contains("\"at\""),
        "{error}"
    );
    Ok(())
}

fn native_rail() -> Result<Recipe> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("native.toml");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.models]
[plot]
kind="drawing"
input.blank={}
primary_present=false
components=[{side="top",gap=3,native={binding="models",key="rail"}}]
"#,
    )?;
    Recipe::read(path)
}

#[test]
fn native_rail_rebinds_the_selected_snapshot_and_preserves_guide_roles() -> Result<()> {
    use lichtung_plot::guides::{Legend, LegendEntry, LegendGroup, LegendSymbol};
    let recipe = native_rail()?;
    assert!(recipe
        .style()
        .unwrap_err()
        .to_string()
        .contains("components[0]"));
    let model = Bindings::new()
        .bind("decoy", Plot::table([[17]])?)?
        .bind("rail", Plot::table([[42]])?)?;
    let RecipeFigure::Drawing(plot) = recipe.build_with([("models", &model)])? else {
        panic!()
    };
    let view = plot.get_components().get(0).unwrap();
    assert_eq!(view.get_table().unwrap().cell(0, 0)?.value(), &42.into());
    assert_eq!(view.get_side(), Some(AxisSide::Top));
    assert_eq!(view.get_gap().to_bits(), 3_f64.to_bits());
    let mut full = Plot::drawing().component(view)?.get_recipe()?;
    let entry = LegendEntry::new("A", LegendSymbol::point(None));
    let group = LegendGroup::entries([LegendEntry::new("B", LegendSymbol::point(None))])?;
    let legend = Legend::groups([group.clone().title("C")])?;
    let note = TextPanel::new("title", "body")?;
    for (i, model) in [
        Bindings::new().bind("rail", entry.clone())?,
        Bindings::new().bind("rail", group.clone())?,
        Bindings::new().bind("rail", legend.clone())?,
        Bindings::new().bind("rail", note.clone())?,
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(full.bindings()[0].name(), "models");
        assert_eq!(
            full.bindings()[0].requirements()[0].role(),
            "plot.components[0].native"
        );
        let RecipeFigure::Drawing(next) = full.build_with([("models", model)])? else {
            panic!()
        };
        let rail = next.get_components().get(0).unwrap();
        match i {
            0 => assert_eq!(rail.get_legend_entry(), Some(&entry)),
            1 => assert_eq!(rail.get_legend_group(), Some(&group)),
            2 => assert_eq!(rail.get_legend(), Some(&legend)),
            _ => assert_eq!(rail.get_text_panel(), Some(&note)),
        }
        assert!(next
            .get_recipe_with_scope(PlotRecipeScope::Style)?
            .bindings()
            .is_empty());
        full = next.get_recipe()?;
    }
    Ok(())
}

#[test]
fn native_rail_edits_recapture_the_installed_element() -> Result<()> {
    use lichtung_plot::elements::ElementEdit;
    let model = Bindings::new().bind("rail", Element::text("old").name("mark")?)?;
    let RecipeFigure::Drawing(plot) = native_rail()?.build_with([("models", &model)])? else {
        panic!()
    };
    let mark = plot.element_ref("mark")?;
    let edited = plot
        .clone()
        .edit_elements([mark], ElementEdit::text("new"))?;
    let style = Plot::drawing()
        .component_with(
            Element::text("sample").opacity(0.5)?,
            ComponentOptions::side(AxisSide::Left),
        )?
        .get_recipe_with_scope(PlotRecipeScope::Style)?;
    let styled = plot.clone().apply_style(&style)?;
    // Only the untouched copy should still observe a replacement binding.
    let other = Bindings::new().bind("rail", Element::text("outside"))?;
    let RecipeFigure::Drawing(fresh) = plot.get_recipe()?.build_with([("models", &other)])? else {
        panic!()
    };
    assert_eq!(
        fresh
            .get_components()
            .get(0)
            .unwrap()
            .get_element()
            .unwrap()
            .get_text(),
        Some(&Text::from("outside"))
    );
    for (chart, text, opacity) in [(edited, "new", None), (styled, "old", Some(0.5))] {
        let full = chart.get_recipe()?;
        assert!(full.bindings().is_empty());
        let RecipeFigure::Drawing(rebuilt) = full.build()? else {
            panic!()
        };
        let rail = rebuilt.get_components().get(0).unwrap();
        let element = rail.get_element().unwrap();
        assert_eq!(element.get_text(), Some(&Text::from(text)));
        assert_eq!(element.get_opacity(), opacity);
        assert_eq!(rail.get_side(), Some(AxisSide::Top));
        assert_eq!(rail.get_gap().to_bits(), 3_f64.to_bits());
    }
    Ok(())
}

#[test]
fn native_rail_rejects_non_rail_content_without_fallback() -> Result<()> {
    let recipe = native_rail()?;
    let invalid = [
        Bindings::new().bind("rail", Plot::drawing())?,
        Bindings::new().bind("rail", lichtung_plot::Canvas::grid(1, 1)?)?,
        Bindings::new().bind(
            "rail",
            Element::point().at((1., 2.), lichtung_plot::coordinates::Transform2D::data())?,
        )?,
        Bindings::new().bind(
            "rail",
            lichtung_plot::Layer::new([Element::point()])
                .x(NumericValues::new("x", [1.]))?
                .y(NumericValues::new("y", [2.]))?,
        )?,
        Bindings::new().bind("rail", Plot::drawing().render()?)?,
    ];
    for (model, reason) in invalid.iter().zip([
        "drawing",
        "incompatible native",
        "local elements",
        "scientific Layer",
        "Frozen",
    ]) {
        let error = recipe
            .build_with([("models", model)])
            .err()
            .expect("invalid rail")
            .to_string();
        assert!(
            error.contains("components[0]") && error.contains(reason),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn table_alignment_replays_original_quantities_and_independent_tick_literal() -> Result<()> {
    use lichtung_plot::units::{Quantity, UnitRegistry};
    let scope = UnitRegistry::standard().define("lab_period", Quantity::new(2., "s")?)?;
    let period = scope.parse("lab_period")?;
    let rows = [[1, 2, 3]];
    let table = Plot::table(rows)?
        .align_columns(
            "clock",
            AxisRef::X,
            [
                Quantity::new(0., "s")?,
                Quantity::new(500., "ms")?,
                Quantity::new(1., &period)?,
            ],
        )?
        .column_position_unit("elapsed")?;
    assert!(table.clone().column_position_reference("s").is_err());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("table.toml");
    for original in [
        table.clone(),
        table
            .align_columns("clock", AxisRef::X, [0., 1., 2.])?
            .column_position_reference(&period)?,
    ] {
        original.recipe(&path)?;
        let full = Recipe::read(&path)?;
        let binding = full.bindings()[0].name();
        let RecipeFigure::Table(rebuilt) = full.build_with([(binding, &rows)])? else {
            panic!("table")
        };
        assert_eq!(
            rebuilt.get_column_alignment(),
            original.get_column_alignment()
        );
        assert_eq!(
            rebuilt.get_column_position_references(),
            original.get_column_position_references()
        );
        assert_eq!(
            rebuilt.get_column_position_unit(),
            original.get_column_position_unit()
        );
    }
    Ok(())
}
