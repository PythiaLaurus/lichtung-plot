use lichtung_plot::{
    data::DataRole,
    layout::SizeUnit,
    recipe::{BindingSelector, BindingSource, Bindings, Recipe, RecipeFigure},
    NumericValues, Plot, Theme,
};

fn line_values(figure: RecipeFigure) -> (Vec<f64>, Vec<f64>) {
    let RecipeFigure::Line(plot) = figure else {
        panic!("expected a Line")
    };
    let x = plot.data(DataRole::X).unwrap().numeric().unwrap();
    let y = plot.data(DataRole::Y).unwrap().numeric().unwrap();
    (
        x.iter().map(Option::unwrap).collect(),
        y.iter().map(Option::unwrap).collect(),
    )
}

#[test]
fn actual_line_rebuild_uses_new_inputs_and_preserves_physical_size_and_theme_slots() {
    let x = NumericValues::new("time", [0., 2.]);
    let y = NumericValues::new("rain", [21., 24.]);
    let source = Theme::nature()
        .with_context(|| Plot::line(x, y))
        .theme(Theme::chi())
        .size_with_unit(180., 120., SizeUnit::Millimeter)
        .unwrap();
    let mut recipe = source.get_recipe().unwrap();
    recipe.rename_binding("y", "trend").unwrap();
    let days = NumericValues::new("other", [0., 1., 2.]);
    let rain = NumericValues::new("other", [20., 21., 23.]);
    let RecipeFigure::Line(restored) = Theme::science()
        .with_context(|| recipe.build_with([("x", &days), ("trend", &rain)]))
        .unwrap()
    else {
        panic!("Line")
    };
    assert_eq!(restored.get_theme(), Some(&Theme::chi()));
    assert_eq!(restored.get_default_theme(), Some(&Theme::nature()));
    let values = restored.data(DataRole::Y).unwrap().numeric().unwrap();
    assert_eq!(values.name(), "rain");
    assert_eq!(
        values.iter().collect::<Vec<_>>(),
        [Some(20.), Some(21.), Some(23.)]
    );
    let size = restored.render().unwrap().physical_size().unwrap();
    assert_eq!(
        (size.width(), size.height(), size.unit()),
        (180., 120., SizeUnit::Millimeter)
    );
}

#[test]
fn file_and_reference_defaults_are_lazy_and_editing_cycles_is_atomic() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("trend.toml");
    std::fs::write(
        &file,
        r#"
recipe_version = "0.7.0"
[bindings.data]
path = "${UNDEFINED_LICHTUNG_RECIPE_DATA_DIR}/rain.unknown"
format = "unsupported"
delimiter = "bad"
[bindings.x]
binding = "data"
key = "time"
[bindings.y]
binding = "data"
key = "rain"
[plot]
kind = "line"
[plot.input.xy]
x = { binding = "x", value_name = "time" }
y = { binding = "y", value_name = "rain" }
"#,
    )
    .unwrap();
    let mut recipe = Recipe::read(&file).unwrap();
    let x = NumericValues::new("x", [0., 2.]);
    let y = NumericValues::new("y", [20., 23.]);
    let data = Bindings::new()
        .bind("time", &x)
        .unwrap()
        .bind("rain", &y)
        .unwrap();
    assert_eq!(
        line_values(recipe.build_with([("x", &x), ("y", &y)]).unwrap()),
        (vec![0., 2.], vec![20., 23.])
    );
    assert!(recipe.build().is_err());
    let data_source = |r: &Recipe| {
        r.bindings()
            .iter()
            .find(|b| b.name() == "data")
            .unwrap()
            .source()
            .cloned()
    };
    let original = data_source(&recipe);
    assert!(recipe
        .set_binding_source("data", BindingSource::binding("x"))
        .is_err());
    assert_eq!(data_source(&recipe), original);
    assert_eq!(
        line_values(recipe.build_with([("data", &data)]).unwrap()).0,
        [0., 2.]
    );
}

fn file_recipe(path: &std::path::Path, source: &str, plot: &str) -> Recipe {
    std::fs::write(
        path,
        format!(
            "recipe_version = \"0.7.0\"\n[bindings]\n{source}\n[plot]\nkind = \"line\"\n{plot}\n"
        ),
    )
    .unwrap();
    Recipe::read(path).unwrap()
}

#[test]
fn fortran_columns_and_parquet_record_ids_keep_their_logical_values() {
    use arrow_array::{Date32Array, Float64Array, RecordBatch, UInt64Array};
    use lichtung_plot::data::AxisValues;
    use npyz::WriterBuilder;
    use std::{fs::File, sync::Arc};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let recipe_path = root.join("trend.toml");

    let mut array = Vec::new();
    let mut writer = npyz::WriteOptions::<f64>::new()
        .default_dtype()
        .shape(&[2, 2])
        .order(npyz::Order::Fortran)
        .writer(&mut array)
        .begin_nd()
        .unwrap();
    writer.extend([0., 2., 20., 23.]).unwrap();
    writer.finish().unwrap();
    std::fs::write(root.join("rain.npy"), array).unwrap();
    let recipe = file_recipe(
        &recipe_path,
        "path=\"rain.npy\"\nkey_map={day={index=0},reading={index=1}}",
        r#"input.xy={x="day",y="reading"}"#,
    );
    assert_eq!(
        line_values(recipe.build().unwrap()),
        (vec![0., 2.], vec![20., 23.])
    );

    let batch = RecordBatch::try_from_iter([
        (
            "day",
            Arc::new(Float64Array::from(vec![0., 2.])) as arrow_array::ArrayRef,
        ),
        (
            "reading",
            Arc::new(Float64Array::from(vec![20., 23.])) as arrow_array::ArrayRef,
        ),
        (
            "calendar",
            Arc::new(Date32Array::from(vec![i32::MIN, i32::MAX])) as arrow_array::ArrayRef,
        ),
        (
            "id",
            Arc::new(UInt64Array::from(vec![1_u64 << 53, (1_u64 << 53) + 1]))
                as arrow_array::ArrayRef,
        ),
    ])
    .unwrap();
    let mut writer = parquet::arrow::ArrowWriter::try_new(
        File::create(root.join("rain.parquet")).unwrap(),
        batch.schema(),
        None,
    )
    .unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let recipe = file_recipe(
        &recipe_path,
        "path=\"rain.parquet\"",
        "input.xy={x=\"day\",y=\"reading\"}\nsource_rows=\"id\"",
    );
    let RecipeFigure::Line(plot) = recipe.build().unwrap() else {
        panic!("Line")
    };
    let x = plot.data(DataRole::X).unwrap();
    assert_eq!(
        x.source_rows().unwrap().as_slice(),
        &[1_usize << 53, (1_usize << 53) + 1]
    );
    let calendar = file_recipe(
        &recipe_path,
        r#"path="rain.parquet""#,
        r#"input.xy={x="calendar",x_type="date",y="reading"}"#,
    );
    let RecipeFigure::Line(plot) = calendar.build().unwrap() else {
        panic!("Line")
    };
    let AxisValues::Date(days) = plot.data(DataRole::X).unwrap().axis().unwrap() else {
        panic!("date column")
    };
    assert_eq!(
        days.iter()
            .map(|d| d.unwrap().days_since_epoch())
            .collect::<Vec<_>>(),
        [i64::from(i32::MIN), i64::from(i32::MAX)]
    );
}

#[test]
fn file_labels_keep_string_selection_and_report_errors_at_original_ids() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{data::MemberAddress, recipe::BindingValueType};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("labels.toml");
    let table = dir.path().join("data.csv");
    std::fs::write(
        &path,
        r#"
recipe_version="0.7.0"
[bindings.data]
path="data.csv"
schema={eq="string"}
null_values={eq=["NA"]}
[plot]
kind="scatter"
binding="data"
input.xy={x="x",y="y"}
source_rows="id"
labels_at={values="eq",syntax="math",alpha=0.0,color='#123456',layout={}}
"#,
    )?;
    let recipe = Recipe::read(&path)?;
    let projected = recipe.style()?;
    assert!(projected.bindings().is_empty());
    std::fs::write(&table, "x,y,id,eq\n1,2,71,x_1\n2,1,93,NA\n")?;
    let RecipeFigure::Scatter(plot) = recipe.build()? else {
        panic!("expected scatter")
    };
    let values = plot.data(DataRole::Labels)?.category()?;
    assert_eq!(values.iter().collect::<Vec<_>>(), [Some("x_1"), None]);
    let appearance = dir.path().join("appearance.toml");
    projected.write(&appearance)?;
    let bytes = std::fs::read_to_string(&appearance)?;
    assert!(!bytes.contains("syntax") && !bytes.contains("data.csv") && !bytes.contains("x_1"));
    let captured = plot.recipe(&path)?;
    let input = captured.bindings()[0]
        .requirements()
        .iter()
        .find(|r| r.role() == "plot.labels_at.values")
        .unwrap();
    assert_eq!(input.selector(), &BindingSelector::Key("eq".into()));
    assert_eq!(input.value_type(), BindingValueType::Category);
    assert!(!std::fs::read_to_string(&path)?.contains("x_1"));
    let mut rebound = Recipe::read(&path)?;
    rebound.set_binding_source("data", BindingSource::file(&table))?;
    std::fs::write(&table, "x,y,id,eq\n1,2,93,α+\\bad\n2,1,71,x_2\n")?;
    let err = rebound.check().unwrap_err();
    let context = err.diagnostic().unwrap().context();
    assert_eq!(context.role(), Some(DataRole::Labels));
    assert_eq!(context.member(), Some(&MemberAddress::RowId(93)));
    assert_eq!(context.span().unwrap().start(), 3);
    assert!(err.to_string().contains("plot.labels_at.values"), "{err}");
    std::fs::write(&table, "x,y,id,eq\n1,2,93,x_3\n2,1,71,x_2\n")?;
    rebound.check()?;
    Ok(())
}

#[test]
fn text_fields_follow_physical_positions_before_units_and_logical_keys() -> lichtung_plot::Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("line.toml");
    let data = dir.path().join("raw.tsv");
    let mut recipe = file_recipe(&path, r#"path="raw.tsv""#, r#"input.xy={x="t",y="d"}"#);
    let source = BindingSource::file(&data)
        .has_header(false)
        .schema([
            (BindingSelector::index(0), "u8"),
            (BindingSelector::index(-1), "f32"),
        ])
        .field_null_values([(BindingSelector::index(-1), ["NA"])])
        .column_units([(BindingSelector::index(-1), "cm")])?
        .key_map([
            ("t", BindingSelector::index(0)),
            ("d", BindingSelector::index(-1)),
        ]);
    recipe.set_binding_source("data", source)?;
    recipe.write(&path)?;
    let mut recipe = Recipe::read(&path)?;
    for text in ["0\t16777217\n1\tNA\n", "0\tignore\t16777217\n1\tNA\tNA\n"] {
        std::fs::write(&data, text)?;
        let RecipeFigure::Line(plot) = recipe.build()? else {
            panic!("line")
        };
        let y = plot.data(DataRole::Y)?.numeric()?;
        assert_eq!(y.iter().collect::<Vec<_>>(), [Some(16_777_216.), None]);
        assert_eq!(y.get_unit().unwrap().expression(), "cm");
    }
    std::fs::write(&data, "256\t3\n1\t4\n")?;
    assert!(recipe
        .check()
        .unwrap_err()
        .to_string()
        .contains("declared type"));
    let memory = vec![
        NumericValues::new("t", [256., 1.]),
        NumericValues::new("d", [16_777_217., 4.]),
    ];
    let RecipeFigure::Line(plot) = recipe.build_with([("data", &memory)])? else {
        panic!("line")
    };
    let y = plot.data(DataRole::Y)?.numeric()?;
    assert_eq!(y.get(0), Some(Some(16_777_217.)));
    assert!(y.get_unit().is_none());

    // A replacement supplies the entire source, with no inherited options.
    std::fs::write(&data, "d\tt\n16777217\t256\n4\t1\n")?;
    recipe.set_binding_source(
        "data",
        BindingSource::file(&data)
            .schema([
                (BindingSelector::key("t"), "u16"),
                (BindingSelector::index(0), "f64"),
            ])
            .field_null_values([("d", ["missing"])]),
    )?;
    assert_eq!(line_values(recipe.build()?).1, [16_777_217., 4.]);
    Ok(())
}

#[test]
fn text_fields_normalize_maps_and_records_without_losing_empty_options() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("line.toml");
    let source = |options: &str| {
        let recipe = file_recipe(
            &file,
            &format!("path=\"data.csv\"\n{options}"),
            r#"input.xy={x="x",y="0"}"#,
        );
        recipe.bindings()[0].source().unwrap().clone()
    };
    let named = source("schema={\"0\"=\"f32\"}\nnull_values={x=[]}");
    let records = source(
        "schema=[{source={key=\"0\"},dtype=\"f32\"}]\nnull_values=[{source=\"x\",values=[]}]",
    );
    assert_eq!(named, records);
    assert_eq!(source("schema=[]"), source("schema={}"));
    assert_ne!(source("null_values=[]"), source("null_values={}"));
}

#[test]
fn text_fields_reject_aliases_at_the_first_available_boundary() -> lichtung_plot::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data.csv");
    let mut recipe = file_recipe(
        &dir.path().join("line.toml"),
        r#"path="data.csv""#,
        r#"input.xy={x="time",y="value"}"#,
    );
    let file = || BindingSource::file(&data);
    for selector in [
        BindingSelector::Whole,
        BindingSelector::All,
        BindingSelector::NumericOnly,
        BindingSelector::keys(["time"]),
        BindingSelector::indices([0]),
        BindingSelector::key(0_i32),
    ] {
        assert!(recipe
            .set_binding_source("data", file().schema([(selector.clone(), "f64")]))
            .is_err());
        assert!(recipe
            .set_binding_source("data", file().field_null_values([(selector, ["NA"])]))
            .is_err());
    }
    for pair in [
        [BindingSelector::key("value"), BindingSelector::key("value")],
        [BindingSelector::index(-1), BindingSelector::index(-1)],
    ] {
        assert!(recipe
            .set_binding_source("data", file().schema(pair.clone().map(|s| (s, "f64"))))
            .is_err());
        assert!(recipe
            .set_binding_source("data", file().field_null_values(pair.map(|s| (s, ["NA"]))))
            .is_err());
    }
    std::fs::write(&data, "time,value\n0,2\n1,3\n")?;
    for pair in [
        [BindingSelector::key("value"), BindingSelector::index(1)],
        [BindingSelector::index(-1), BindingSelector::key("value")],
        [BindingSelector::index(1), BindingSelector::index(-1)],
    ] {
        for source in [
            file().schema(pair.clone().map(|s| (s, "f64"))),
            file().field_null_values(pair.clone().map(|s| (s, Vec::<String>::new()))),
            file().column_units(pair.map(|s| (s, "mm")))?,
        ] {
            recipe.set_binding_source("data", source)?;
            let error = recipe.check().unwrap_err().to_string();
            assert!(error.contains("twice"), "{error}");
        }
    }
    for i in [-3, 2, isize::MIN] {
        recipe.set_binding_source("data", file().schema([(BindingSelector::index(i), "f32")]))?;
        assert!(recipe
            .check()
            .unwrap_err()
            .to_string()
            .contains("outside width"));
    }
    Ok(())
}

#[test]
fn text_precision_and_json_integer_zero_preserve_role_semantics() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.join("trend.toml");
    std::fs::write(root.join("trend.json"), r#"{"time":[-0,2],"mean":[1,3]}"#).unwrap();
    let recipe = file_recipe(
        &path,
        "path=\"trend.json\"",
        "input.xy={x=\"time\",y=\"mean\"}\nsource_rows=\"time\"",
    );
    let RecipeFigure::Line(plot) = recipe.build().unwrap() else {
        panic!("Line")
    };
    let x = plot.data(DataRole::X).unwrap();
    assert_eq!(
        x.numeric().unwrap().get(0).unwrap().unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    assert_eq!(x.source_rows().unwrap().as_slice(), &[0, 2]);
}

#[test]
fn fixed_paths_share_one_indexed_source_then_belong_to_the_native_drawing(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        elements::{ElementQuery, Path2D},
        style::FillRule,
    };
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("forms.toml");
    std::fs::write(
        &file,
        r#"recipe_version="0.7.0"
[bindings.forms]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
name="ink"
elements=[{kind="path", path={binding="forms",index=-1}, clip={kind="path",path={binding="forms",index=0}}}]
"#,
    )?;
    let mut recipe = Recipe::read(&file)?;
    recipe.rename_binding("forms", "art")?;
    let clip = Path2D::rect(-2., 3., 20., 19.)?;
    let ink = Path2D::new()
        .move_to(-1., 5.)?
        .cubic_to(2., -7., 8., 9., 11., 5.)?
        .close()
        .extend_path(&Path2D::rect(2., 4., 1., 1.)?)
        .fill_rule(FillRule::EvenOdd)
        .reference_area(97.)?;
    let paths = [clip.clone(), ink.clone()];
    let RecipeFigure::Drawing(drawing) = recipe.build_with([("art", &paths)])? else {
        panic!()
    };
    let fixed = drawing.get_recipe()?;
    assert!(fixed.bindings().is_empty());
    let RecipeFigure::Drawing(rebuilt) = fixed.build()? else {
        panic!()
    };
    let leaf = rebuilt.element_ref(ElementQuery::children(&rebuilt.element_ref("ink")?))?;
    let snapshot = rebuilt.read_element(&leaf)?;
    let element = snapshot.get_element().unwrap();
    assert_eq!(element.get_path(), Some(&ink));
    assert_eq!(element.get_clip(), Some(&DataClip::path(clip)?));
    Ok(())
}

#[test]
fn matrix_corner_rebinds_original_pairs_before_removing_positions() -> lichtung_plot::Result<()> {
    use lichtung_plot::{data::RawKey, layout::PanelPath};
    let a = |scale| {
        NumericValues::new("sensor", [0., scale, scale * 2.])
            .with_field_key(RawKey::from(7), "temperature")
    };
    let b = NumericValues::new("7", [2.; 3]);
    let c = NumericValues::new("C", [2., 4., 5.]);
    let pairs = Plot::matrix_pairs(vec![a(1.), b.clone(), c.clone()], vec![c.clone(), a(1.)]);
    // Equal names and values are not evidence of a common capture.
    assert!(pairs.get_recipe().is_err());
    let original = a(1.);
    let pairs = Plot::matrix_pairs(
        vec![original.clone(), b.clone(), c.clone()],
        vec![c.clone(), original.clone()],
    )
    .corner(true);
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("corner.toml");
    pairs.get_recipe()?.write(&file)?;
    let recipe = Recipe::read(&file)?;
    let roles = recipe.bindings()[0].requirements();
    assert_eq!(roles[0].shape()[0], roles[1].shape()[0]);
    assert_ne!(roles[0].shape()[1], roles[1].shape()[1]);
    let replacement = vec![c.clone(), b, a(10.)];
    let RecipeFigure::Matrix(rebound) = recipe.build_with([("variables", &replacement)])? else {
        panic!("Matrix")
    };
    let aa = PanelPath::root().matrix(7, 7);
    let cc = PanelPath::root().matrix("C", "C");
    assert_eq!(
        rebound.stat_result_in(&aa)?.bandwidth(),
        Plot::matrix(vec![a(10.), c.clone()])
            .stat_result_in(&aa)?
            .bandwidth()
    );
    assert!(rebound.data_roles_in(&cc).is_err());
    rebound.data_roles_in(&PanelPath::root().matrix("7", 7))?;
    assert!(rebound
        .stat_result_in(&PanelPath::root().matrix("7", 7))
        .is_err());
    rebound.corner(false).stat_result_in(&cc)?;

    let mut square = Plot::matrix(vec![original, c]).corner(true).get_recipe()?;
    assert_eq!(
        square.bindings()[0].requirements()[0].role(),
        "plot.input.columns.variables"
    );
    let RecipeFigure::Matrix(fixed) = square.build_with([("variables", &replacement)])? else {
        panic!("Matrix")
    };
    assert!(fixed
        .data_roles_in(&PanelPath::root().matrix("C", 7))
        .is_err());
    fixed.data_roles_in(&PanelPath::root().matrix(7, "C"))?;
    assert_eq!(fixed.render_with_results()?.results().len(), 2);

    square.set_selector("plot.input.columns.variables", "measurements")?;
    let nested = Bindings::new().bind("measurements", &replacement)?;
    let stored = square.build_with([("variables", &nested)])?.get_recipe()?;
    assert_eq!(
        stored.bindings()[0].requirements()[0].selector(),
        &BindingSelector::key("measurements")
    );
    Ok(())
}

#[test]
fn matrix_repeats_only_the_discovery_axis_after_recapture() -> lichtung_plot::Result<()> {
    use lichtung_plot::{data::DataPayload, layout::PanelPath};
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("axes.toml");
    let declaration = r#"
recipe_version = "0.7.0"
[bindings.data]
[plot]
kind = "matrix"
[plot.input.pairs]
binding = "data"
x_vars = {keys = ["B", "A"]}
y_vars = {numeric_only = true}
"#;
    std::fs::write(&file, declaration)?;
    let a = NumericValues::new("A", [1., 3., 4.]);
    let b = NumericValues::new("B", [0., 2., 6.]);
    let first = vec![a.clone(), b.clone()];
    let RecipeFigure::Matrix(plot) = Recipe::read(&file)?.build_with([("data", &first)])? else {
        panic!("Matrix")
    };
    let recipe = plot.get_recipe()?;
    let roles = recipe.bindings()[0].requirements();
    assert_eq!(roles[0].selector(), &BindingSelector::keys(["B", "A"]));
    assert_eq!(roles[1].selector(), &BindingSelector::NumericOnly);
    let second = vec![b, NumericValues::new("C", [5.; 3]), a];
    let RecipeFigure::Matrix(plot) = recipe.build_with([("data", &second)])? else {
        panic!("Matrix")
    };
    let data = plot.data(DataRole::Variables)?;
    let DataPayload::Variables(grid) = data.value() else {
        panic!("variables")
    };
    assert_eq!(grid.x_variables().len(), 2);
    assert_eq!(
        grid.y_variables()
            .map(|v| v.values.name())
            .collect::<Vec<_>>(),
        ["B", "C", "A"]
    );
    plot.data_roles_in(&PanelPath::root().matrix("A", "C"))?;
    assert!(plot
        .data_roles_in(&PanelPath::root().matrix("C", "A"))
        .is_err());
    plot.stat_result_in(&PanelPath::root().matrix("A", "A"))?;

    std::fs::write(
        &file,
        declaration
            .replace("[plot]", "[bindings.other]\n[plot]")
            .replace("numeric_only", "binding = \"other\", numeric_only"),
    )?;
    let conflict = Recipe::read(&file)?.build_with([("data", &first), ("other", &first)]);
    let message = conflict.err().expect("independent sources").to_string();
    assert!(
        message.contains("plot.input.pairs") && message.contains("conflicting"),
        "{message}"
    );
    Ok(())
}

#[test]
fn calendar_keys_rebuild_across_the_full_native_year_range() -> lichtung_plot::Result<()> {
    use lichtung_plot::data::{Date, LocalTimestamp, RawKey};

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("dates.toml");
    let mut recipe = Plot::line(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [3., 4.]),
    )
    .get_recipe()?;
    for year in [0, -1, 10_000, i32::MIN, i32::MAX] {
        let day = Date::new(year, 1, 2)?;
        let key = RawKey::Tuple(vec![
            RawKey::Date(day),
            RawKey::LocalTimestamp(LocalTimestamp::new(day, 3, 4, 5, 1)?),
        ]);
        recipe.set_selector("plot.input.xy.x", BindingSelector::Key(key.clone()))?;
        recipe.write(&path)?;
        let values = Bindings::new().bind(key, NumericValues::new("x", [5., 6.]))?;
        let inputs = Bindings::new()
            .bind("x", &values)?
            .bind("y", NumericValues::new("y", [3., 4.]))?;
        assert_eq!(
            line_values(Recipe::read(&path)?.build_with(&inputs)?).0,
            [5., 6.]
        );
    }
    Ok(())
}

fn write_measured_parquet(
    path: &std::path::Path,
    encoded: &str,
    epoch: &str,
) -> lichtung_plot::Result<()> {
    use arrow_array::{Float64Array, RecordBatch, UInt64Array};
    use arrow_schema::{DataType, Field, Schema};
    use std::{collections::HashMap, fs::File, sync::Arc};

    let field = |name: &str, dtype, key: &str, value: &str| {
        Field::new(name, dtype, true)
            .with_metadata(HashMap::from([(key.to_owned(), value.to_owned())]))
    };
    let native = "org.lichtung.plot.unit";
    let schema = Arc::new(Schema::new_with_metadata(
        vec![
            field("time", DataType::Float64, "units", epoch),
            field("gauge", DataType::Float64, native, encoded),
            field("unknown", DataType::Float64, native, "v2:mm"),
            field("id", DataType::UInt64, native, "v1:1"),
            Field::new("plain", DataType::UInt64, true),
        ],
        HashMap::from([("Conventions".to_owned(), "CF-1.12".to_owned())]),
    ));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Float64Array::from(vec![0., 0.5, 2.])),
            Arc::new(Float64Array::from(vec![Some(10.), None, Some(12.)])),
            Arc::new(Float64Array::from(vec![0.; 3])),
            Arc::new(UInt64Array::from(vec![1, (1_u64 << 53) + 1, 3])),
            Arc::new(UInt64Array::from(vec![1, (1_u64 << 53) + 1, 3])),
        ],
    )
    .unwrap();
    let mut writer =
        parquet::arrow::ArrowWriter::try_new(File::create(path)?, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();

    Ok(())
}

#[test]
fn parquet_measurements_follow_selected_fields_and_retain_cf_offsets() -> lichtung_plot::Result<()>
{
    use lichtung_plot::units::{Quantity, Unit, UnitRegistry};

    let step = UnitRegistry::standard()
        .define("gauge_step", Quantity::new(0.5, "mm")?)?
        .parse("gauge_step")?;
    let encoded = step.to_arrow_metadata()?;
    assert_eq!(Unit::from_arrow_metadata(&encoded)?, step);
    assert!(Unit::from_arrow_metadata(&encoded.replace("scientific-1:", "unknown:")).is_err());
    let epoch = "ns since 2000-01-01T01:00:00.000000001+01:00";
    let dir = tempfile::tempdir()?;
    write_measured_parquet(&dir.path().join("measure.parquet"), &encoded, epoch)?;
    let path = dir.path().join("line.toml");
    let plot_source = |name: &str, options: &str| {
        file_recipe(
            &path,
            &format!("path=\"measure.parquet\"\n{options}"),
            &format!("input.xy={{x=\"time\",x_type=\"instant\",y=\"{name}\"}}\nsource_rows=\"id\""),
        )
    };
    let recipe = plot_source("reading", "key_map={reading=\"gauge\"}");
    let RecipeFigure::Line(plot) = recipe.build()? else {
        panic!("line")
    };
    let x = plot.data(DataRole::X)?;
    let times = x.axis()?;
    let clock = times.get_instant().unwrap();
    assert_eq!(clock.cf_reference().unwrap().units(), epoch);
    assert_eq!(
        clock.get(1).unwrap().unwrap().unix_ns(),
        946_684_800_000_000_002
    );
    let y = plot.data(DataRole::Y)?.numeric()?;
    assert_eq!(y.get_unit(), Some(&step));
    assert_eq!(y.get(1), Some(None));
    assert_eq!(y.converted(&Unit::parse("mm")?)?.get(2), Some(Some(6.)));
    assert_eq!(x.source_rows().unwrap().as_slice()[1], (1_usize << 53) + 1);
    assert!(plot_source("gauge", "column_units={gauge=\"mm\"}")
        .build()
        .is_err());
    assert!(plot_source("unknown", "").build().is_err());
    for name in ["id", "plain"] {
        let error = plot_source(name, "")
            .build()
            .err()
            .expect("inexact integer");
        assert!(error.to_string().contains("binary64"));
    }

    let table_source = |options: &str| -> lichtung_plot::Result<RecipeFigure> {
        std::fs::write(
            &path,
            format!(
                r#"recipe_version="0.7.0"
[bindings.data]
path="measure.parquet"
{options}
[plot]
kind="table"
input.columns={{binding="data",keys=["id","time","gauge"]}}
"#
            ),
        )?;
        Recipe::read(&path)?.build()
    };
    let RecipeFigure::Table(table) = table_source("")? else {
        panic!("table")
    };
    assert_eq!(table.cell(1, 0)?.value(), &9_007_199_254_740_993_u64.into());
    assert_eq!(
        table.table_field(0)?.unwrap().measurement_unit(),
        Some(&Unit::parse("1")?)
    );
    assert_eq!(
        table
            .table_field(1)?
            .unwrap()
            .cf_reference()
            .unwrap()
            .units(),
        epoch
    );
    assert_eq!(
        table.table_field(2)?.unwrap().measurement_unit(),
        Some(&step)
    );
    assert!(table_source("column_units={gauge=\"mm\"}").is_err());
    Ok(())
}
