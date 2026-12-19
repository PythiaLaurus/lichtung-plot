use crate::{
    data::{BindingSelector, DataSourceInfo, DataSourceRef, SourceRows},
    plots::{CellValue, TableColumn},
    recipe::{BindingValueType, Bindings, Recipe, RecipeFigure},
    Plot, Result,
};

#[test]
fn independent_edit_follows_both_reordered_axes_and_requires_its_own_value() -> Result<()> {
    let source = DataSourceInfo::selected(
        DataSourceRef::capture(),
        BindingSelector::All,
        Some(vec!["A".into(), "B".into()]),
        vec![0, 1],
        vec![2, 2],
        vec![2, 2],
    );
    let original = Plot::table_columns([
        TableColumn::new("A", [1, 2])?.with_source_field(source.clone(), 0)?,
        TableColumn::new("B", [3, 4])?.with_source_field(source, 1)?,
    ])?
    .source_rows(SourceRows::new([10, 20])?)
    .set_cell_value(0, 1, 123_456_789)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("table.toml");
    original.recipe(&path)?;
    let recipe = Recipe::read(&path)?;
    let edit = recipe
        .bindings()
        .iter()
        .find(|b| b.requirements()[0].value_type() == BindingValueType::CellValue)
        .unwrap();
    let columns = [
        TableColumn::new("B", [40, 30])?,
        TableColumn::new("A", [20, 10])?,
    ];
    let base = Bindings::new()
        .bind("data", &columns)?
        .bind("source_rows", SourceRows::new([20, 10])?)?;
    assert!(recipe
        .build_with(&base)
        .err()
        .unwrap()
        .to_string()
        .contains("cells[0].value"));
    let next = base.bind(edit.name(), CellValue::decimal(12300, 3))?;
    let RecipeFigure::Table(table) = recipe.build_with(&next)? else {
        panic!("table")
    };
    let moved = table.cell(1, 0)?;
    assert_eq!(moved.value(), &CellValue::decimal(12300, 3));
    assert_ne!(
        moved.source().reference(),
        table.cell(0, 0)?.source().reference()
    );
    assert_eq!(table.cell(0, 1)?.value(), &20.into());
    Ok(())
}

#[test]
fn positional_rows_rebind_without_inventing_keys_and_reject_short_inputs() -> Result<()> {
    let recipe = Plot::table([[1, 2], [3, 4]])?
        .set_cell_value(0, 1, 5)?
        .get_recipe()?;
    let supplied = Bindings::new().bind("cell", CellValue::Missing)?;
    assert!(recipe.build_with(&supplied.bind("rows", &[[0]])?).is_err());
    let next = Bindings::new()
        .bind("cell", CellValue::Missing)?
        .bind("rows", &[[3, 4], [1, 2]])?;
    let RecipeFigure::Table(table) = recipe.build_with(&next)? else {
        panic!("table")
    };
    assert_eq!(table.cell(0, 1)?.value(), &CellValue::Missing);
    assert_eq!(table.cell(1, 0)?.source_slot(), Some(2));
    Ok(())
}

#[test]
fn named_csv_selection_preserves_exact_integers_and_does_not_fall_back_on_override() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("table.toml");
    std::fs::write(
        dir.path().join("actual.csv"),
        "n,station,unused\n9007199254740993,A,0\n",
    )?;
    std::fs::write(
        &path,
        r#"recipe_version="0.6.0"
[bindings.data]
path="actual.csv"
[plot]
kind="table"
input.columns={binding="data",keys=["station","n"]}
"#,
    )?;
    let recipe = Recipe::read(path)?;
    let RecipeFigure::Table(table) = recipe.build()? else {
        panic!("table")
    };
    assert_eq!(table.cell(0, 1)?.value(), &9_007_199_254_740_993_u64.into());
    assert_eq!(table.column_header(0)?.value(), &"station".into());
    let incomplete = [TableColumn::new("n", [2])?];
    assert!(recipe.build_with([("data", &incomplete)]).is_err());
    Ok(())
}

#[test]
fn display_only_edit_uses_the_fresh_observation_and_ids_from_the_same_binding() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ids.toml");
    std::fs::write(
        &path,
        r#"recipe_version="0.6.0"
[bindings.data]
[plot]
kind="table"
input.columns={binding="data",keys=["n"]}
source_rows={binding="data",key="id"}
[[plot.cells]]
at={row_id=10,column_key="n"}
display="reviewed"
"#,
    )?;
    let recipe = Recipe::read(path)?;
    let first = [
        TableColumn::new("id", [10, 20])?,
        TableColumn::new("n", [1, 2])?,
    ];
    let RecipeFigure::Table(table) = recipe.build_with([("data", &first)])? else {
        panic!("table")
    };
    let captured = table.get_recipe()?;
    let second = [
        TableColumn::new("n", [40, 30])?,
        TableColumn::new("id", [20, 10])?,
    ];
    let RecipeFigure::Table(next) = captured.build_with([("data", &second)])? else {
        panic!("table")
    };
    let cell = next.cell(1, 0)?;
    assert_eq!(cell.value(), &30.into());
    assert_eq!(cell.display_text().as_str(), "reviewed");
    assert_eq!(cell.source_slot(), Some(1));
    let bad = [TableColumn::new("id", ["10", "20"])?, second[0].clone()];
    let error = captured.build_with([("data", &bad)]).err().unwrap();
    assert!(error.to_string().contains("expected an exact integer"));
    Ok(())
}

#[test]
fn table_style_retargets_appearance_without_copying_observations_or_display_text() -> Result<()> {
    use crate::{
        formatting::NumericTarget, plots::CellStyle, recipe::PlotRecipeScope, text::TextAlignment,
        NumericFormat,
    };
    let style = CellStyle::new().alignment(TextAlignment::Center);
    let format = NumericFormat::from_specifier(".1%")?;
    let source = Plot::table_columns([
        TableColumn::new("A", [0, 1])?,
        TableColumn::new("B", [2, 3])?,
    ])?
    .source_rows(SourceRows::new([10, 20])?)
    .column_headers(["secret label", "other"])?
    .row_style(0, style.clone())?
    .table_value_format("B", format.clone())?;
    let cell = source
        .cell(0, 1)?
        .with_value("secret replacement")
        .display("secret display")
        .style(style.clone());
    let source = source.set_cell(0, 1, cell)?;
    let target = Plot::table_columns([
        TableColumn::new("B", [0.25, 0.125])?,
        TableColumn::new("A", [4, 5])?,
    ])?
    .source_rows(SourceRows::new([20, 10])?);
    let edited = target.cell(1, 0)?.display("receiver");
    let target = target.set_cell(1, 0, edited)?;
    let original = target.cell(1, 0)?;
    for recipe in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        assert!(recipe.bindings().is_empty());
        assert!(!recipe.document.to_string().contains("secret"));
        let styled = target.clone().apply_style(&recipe)?;
        let actual = styled.cell(1, 0)?;
        assert_eq!(actual.source(), original.source());
        assert_eq!(actual.display_text().as_str(), "receiver");
        assert_eq!(actual.get_style(), Some(&style));
        assert_eq!(styled.get_row_style(1), Some(&style));
        assert_eq!(
            styled.get_numeric_format(NumericTarget::table_value("B"))?,
            Some(&format)
        );
    }
    Ok(())
}

#[test]
fn sparse_full_restores_distinct_header_and_body_footprints() -> Result<()> {
    use crate::{
        layout::TrackSize,
        plots::{Cell, CellSide, CellStyle},
        style::{Paint, Stroke},
        Color,
    };
    let style = CellStyle::new()
        .fill(Paint::Solid(Color::rgb(1, 2, 3)))
        .edge(
            CellSide::Bottom,
            Stroke::new(Paint::Solid(Color::rgb(198, 36, 50)), 2.)?,
        );
    let earlier = CellStyle::new().edge(
        CellSide::Top,
        Stroke::new(Paint::Solid(Color::rgb(17, 72, 211)), 2.)?,
    );
    let table = Plot::table_empty(2, 2)?
        .column_track(0, TrackSize::fixed(80.)?)?
        .column_track(1, TrackSize::fixed(120.)?)?
        .set_cell(
            0,
            0,
            Cell::new(7).span(2, 1)?.display("pending").style(earlier),
        )?
        .set_column_header(0, Cell::new("result").span(1, 2)?.style(style.clone()))?;
    let recipe = table.get_recipe()?;
    let RecipeFigure::Table(built) = recipe.build_with([("cell", CellValue::Missing)])? else {
        panic!("table")
    };
    let header = built.column_header(0)?;
    assert_eq!(header.get_style(), Some(&style));
    assert_eq!(header.get_span(), (1, 2));
    assert_eq!(built.get_column_track(1), Some(TrackSize::fixed(120.)?));
    let body = built.cell(0, 0)?;
    assert_eq!(body.get_span(), (2, 1));
    assert_eq!(body.display_text().as_str(), "pending");
    assert!(built.cell(0, 1).is_err());
    // The later header must win its equal-width shared edge, even though
    // the body is reconstructed last.
    let svg = built.render()?.encode(crate::output::Format::svg())?;
    let colors = std::str::from_utf8(&svg).unwrap().to_ascii_lowercase();
    assert!(colors.contains("#c62432") && !colors.contains("#1148d3"));
    Ok(())
}

#[test]
fn canvas_table_preserves_an_independent_vector_and_rebinds_as_a_layout_panel() -> Result<()> {
    use crate::{recipe::CanvasRecipeScope, Canvas, NumericFormat};
    let table = Plot::table_columns([TableColumn::new("rate", [0.125])?])?
        .table_value_format("rate", NumericFormat::from_specifier(".1%")?)?;
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, table)?;
    let recipe = canvas.get_recipe()?;
    let rates = TableColumn::new("rate", [0.275])?;
    let RecipeFigure::Canvas(next) = recipe.build_with([(recipe.bindings()[0].name(), &rates)])?
    else {
        panic!("canvas")
    };
    let styled = next.apply_style(&canvas.get_recipe_with_scope(CanvasRecipeScope::Style)?)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rates.svg");
    styled.svg_preserve_text(&path)?;
    assert!(std::fs::read_to_string(path)?.contains("27.5%"));
    Ok(())
}
