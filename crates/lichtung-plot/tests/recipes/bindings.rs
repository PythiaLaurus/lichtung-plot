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
    let directory = tempfile::tempdir().unwrap();
    let x = NumericValues::new("time", [0., 2.]);
    let y = NumericValues::new("rain", [21., 24.]);
    let source = Theme::nature()
        .with_context(|| Plot::line(x, y))
        .theme(Theme::chi())
        .size_with_unit(180., 120., SizeUnit::Millimeter)
        .unwrap()
        .title("Rain");
    let path = directory.path().join("line.toml");
    let mut recipe = source.recipe(&path).unwrap();
    assert_eq!(
        recipe
            .bindings()
            .iter()
            .map(lichtung_plot::recipe::BindingInfo::name)
            .collect::<Vec<_>>(),
        ["x", "y"]
    );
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
    assert_eq!(
        restored
            .data(DataRole::Y)
            .unwrap()
            .numeric()
            .unwrap()
            .name(),
        "rain"
    );
    assert_eq!(
        restored.render().unwrap().physical_size(),
        source.render().unwrap().physical_size()
    );
    assert_eq!(
        restored
            .get_recipe()
            .unwrap()
            .bindings()
            .iter()
            .map(lichtung_plot::recipe::BindingInfo::name)
            .collect::<Vec<_>>(),
        ["x", "trend"]
    );
    let loaded = Recipe::read(path).unwrap();
    assert_eq!(
        line_values(loaded.build_with([("x", &days), ("y", &rain)]).unwrap()),
        (vec![0., 1., 2.], vec![20., 21., 23.])
    );
}

#[test]
fn file_and_reference_defaults_are_lazy_and_editing_cycles_is_atomic() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("trend.toml");
    std::fs::write(
        &file,
        r#"
recipe_version = "0.5.0"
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
    let inputs = Bindings::new()
        .bind("data", &data)
        .unwrap()
        .bind("x", &x)
        .unwrap()
        .bind("y", &y)
        .unwrap();
    assert_eq!(
        line_values(recipe.build_with(&inputs).unwrap()),
        (vec![0., 2.], vec![20., 23.])
    );
    assert!(recipe.build().is_err());
    assert!(recipe
        .set_binding_source("data", BindingSource::binding("x"))
        .is_err());
    assert_eq!(
        line_values(recipe.build_with(&inputs).unwrap()).1,
        [20., 23.]
    );
    recipe.set_binding_source("data", None).unwrap();
    assert_eq!(
        line_values(recipe.build_with([("data", &data)]).unwrap()).0,
        [0., 2.]
    );
    assert!(recipe.add_binding("data", None).is_err());
}

fn file_recipe(path: &std::path::Path, source: &str, input: &str) -> Recipe {
    std::fs::write(path,format!("recipe_version = \"0.5.0\"\n[bindings]\n{source}\n[plot]\nkind = \"line\"\n[plot.input.xy]\n{input}\n")).unwrap();
    Recipe::read(path).unwrap()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compare all six independently written data carriers through one native declaration"
)]
fn six_local_readers_use_the_same_native_selection_and_exact_record_ids() {
    use arrow_array::{Float64Array, RecordBatch, UInt64Array};
    use npyz::WriterBuilder;
    use std::{fs::File, io::Write, sync::Arc};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let recipe_path = root.join("trend.toml");
    let expected = (vec![0., 2.], vec![20., 23.]);
    for (name, bytes) in [
        ("rain.CSV", "day,reading\n0,20\n2,23\n"),
        ("rain.tsv", "day\treading\n0\t20\n2\t23\n"),
    ] {
        std::fs::write(root.join(name), bytes).unwrap();
        let recipe = file_recipe(
            &recipe_path,
            &format!("path = \"{name}\""),
            "x = \"day\"\ny = \"reading\"",
        );
        assert_eq!(line_values(recipe.build().unwrap()), expected);
    }

    std::fs::write(root.join("rain.json"), r#"{"day":[0,2],"reading":[20,23]}"#).unwrap();
    let recipe = file_recipe(
        &recipe_path,
        "path=\"rain.json\"",
        "x=\"day\"\ny=\"reading\"",
    );
    assert_eq!(line_values(recipe.build().unwrap()), expected);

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
        "x=\"day\"\ny=\"reading\"",
    );
    assert_eq!(line_values(recipe.build().unwrap()), expected);

    let mut archive = zip::ZipWriter::new(File::create(root.join("rain.npz")).unwrap());
    for (name, values) in [("day.npy", [0., 2.]), ("reading.npy", [20., 23.])] {
        archive
            .start_file(
                name,
                zip::write::FileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        let mut bytes = Vec::new();
        let mut writer = npyz::WriteOptions::<f64>::new()
            .default_dtype()
            .shape(&[2])
            .writer(&mut bytes)
            .begin_nd()
            .unwrap();
        writer.extend(values).unwrap();
        writer.finish().unwrap();
        archive.write_all(&bytes).unwrap();
    }
    archive.finish().unwrap();
    let recipe = file_recipe(
        &recipe_path,
        "path=\"rain.npz\"",
        "x=\"day\"\ny=\"reading\"",
    );
    assert_eq!(line_values(recipe.build().unwrap()), expected);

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
        "x=\"day\"\ny=\"reading\"",
    );
    assert_eq!(line_values(recipe.build().unwrap()), expected);
    let mut document = std::fs::read_to_string(&recipe_path).unwrap();
    document = document.replace("kind = \"line\"", "kind = \"line\"\nsource_rows = \"id\"");
    std::fs::write(&recipe_path, document).unwrap();
    let recipe = Recipe::read(&recipe_path).unwrap();
    let RecipeFigure::Line(plot) = recipe.build().unwrap() else {
        panic!("Line")
    };
    let x = plot.data(DataRole::X).unwrap();
    assert_eq!(
        x.source_rows().unwrap().as_slice(),
        &[1_usize << 53, (1_usize << 53) + 1]
    );
}

#[test]
fn pending_and_raw_keys_are_distinct_from_logical_positions_and_recoverable() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("trend.toml");
    let mut recipe = file_recipe(&path, "path=\"unused.csv\"", "x={key={}}\ny=\"reading\"");
    assert_eq!(recipe.warnings().len(), 1);
    let x = NumericValues::new("day", [0., 2.]);
    let y = NumericValues::new("reading", [20., 23.]);
    let data = Bindings::new()
        .bind("day", &x)
        .unwrap()
        .bind("reading", &y)
        .unwrap();
    assert!(recipe.build_with([("data", &data)]).is_err());
    recipe.set_selector("plot.input.xy.x", "day").unwrap();
    assert!(recipe.warnings().is_empty());
    assert_eq!(
        line_values(recipe.build_with([("data", &data)]).unwrap()).0,
        [0., 2.]
    );
    recipe
        .set_selector("plot.input.xy.x", BindingSelector::Index(0))
        .unwrap();
    assert!(recipe.build_with([("data", &data)]).is_err());
}

#[test]
fn file_labels_keep_string_selection_and_report_errors_at_original_ids() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        data::MemberAddress,
        elements::{ElementQuery, ElementRole, PointLabels},
        recipe::BindingValueType,
        text::TextLayout,
        Color, TextSyntax,
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("labels.toml");
    let table = dir.path().join("data.csv");
    std::fs::write(
        &path,
        r#"
recipe_version="0.5.0"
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
    let root = plot.element_ref(ElementQuery::root())?;
    let labels = plot.element_ref(ElementQuery::children(&root).role(ElementRole::DataLabel))?;
    let snapshot = plot.read_element(&labels)?;
    let options = PointLabels::default()
        .layout(TextLayout::default())
        .alpha(0.)?
        .color(Color::rgb(18, 52, 86))
        .syntax(TextSyntax::Math);
    assert_eq!(
        snapshot.get_element().unwrap().get_point_labels(),
        Some(&options)
    );
    let values = plot.data(DataRole::Labels)?.category()?;
    assert_eq!(values.iter().collect::<Vec<_>>(), [Some("x_1"), None]);
    let appearance = dir.path().join("appearance.toml");
    projected.write(&appearance)?;
    let bytes = std::fs::read_to_string(&appearance)?;
    assert!(!bytes.contains("syntax") && !bytes.contains("data.csv") && !bytes.contains("x_1"));
    plot.recipe_with_scope(&appearance, lichtung_plot::recipe::PlotRecipeScope::Style)?;
    assert_eq!(std::fs::read_to_string(&appearance)?, bytes);
    let captured = plot.recipe(&path)?;
    assert_eq!(captured.bindings().len(), 1);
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
    assert_eq!(values.get(0), Some(Some("x_1")));
    std::fs::write(&table, "x,y,id,eq\n1,2,93,x_3\n2,1,71,x_2\n")?;
    rebound.check()?;
    Ok(())
}

#[test]
fn text_precision_and_json_integer_zero_preserve_role_semantics() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.join("trend.toml");
    std::fs::write(
        root.join("trend.csv"),
        "time,mean\n0,16777217\n1,16777219\n",
    )
    .unwrap();
    let recipe = file_recipe(
        &path,
        "path=\"trend.csv\"\nschema={mean=\"f32\"}",
        "x=\"time\"\ny=\"mean\"",
    );
    assert_eq!(
        line_values(recipe.build().unwrap()).1,
        [16_777_216., 16_777_220.]
    );
    let mut ambiguous = recipe.clone();
    ambiguous
        .set_binding_source(
            "data",
            BindingSource::file(root.join("trend.csv")).key_map([("mean", "time")]),
        )
        .unwrap();
    assert!(ambiguous.build().is_err());

    std::fs::write(root.join("trend.json"), r#"{"time":[-0,2],"mean":[1,3]}"#).unwrap();
    let recipe = file_recipe(&path, "path=\"trend.json\"", "x=\"time\"\ny=\"mean\"");
    assert_eq!(
        line_values(recipe.build().unwrap()).0[0].to_bits(),
        (-0.0_f64).to_bits()
    );
    let document = std::fs::read_to_string(&path)
        .unwrap()
        .replace("kind = \"line\"", "kind = \"line\"\nsource_rows=\"time\"");
    std::fs::write(&path, document).unwrap();
    let RecipeFigure::Line(plot) = Recipe::read(&path).unwrap().build().unwrap() else {
        panic!("Line")
    };
    assert_eq!(
        plot.data(DataRole::X)
            .unwrap()
            .source_rows()
            .unwrap()
            .as_slice(),
        &[0, 2]
    );
}

#[test]
fn check_prepares_science_without_fonts_or_publication() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("trend.toml");
    let x = NumericValues::new("time", [0., 2.]);
    let y = NumericValues::new("rain", [20., 23.]);
    let recipe = Plot::line(x.clone(), y.clone()).get_recipe().unwrap();
    let bad = NumericValues::new("rain", [f64::NAN, f64::NAN]);
    assert!(recipe.check_with([("x", &x), ("y", &bad)]).is_err());
    recipe.check_with([("x", &x), ("y", &y)]).unwrap();
    let figure = recipe.build_with([("x", &x), ("y", &y)]).unwrap();
    assert_eq!(
        figure.encode(lichtung_plot::output::Format::svg()).unwrap(),
        figure
            .render()
            .unwrap()
            .encode(lichtung_plot::output::Format::svg())
            .unwrap()
    );
    figure.recipe(&path).unwrap();
    assert!(path.is_file());
}

#[test]
fn fixed_paths_share_one_indexed_source_then_belong_to_the_native_drawing(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::DataClip,
        elements::{ElementQuery, Path2D},
        recipe::BindingValueType,
        style::FillRule,
    };
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("forms.toml");
    std::fs::write(
        &file,
        r#"recipe_version="0.5.0"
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
    let roles = recipe.bindings()[0].requirements();
    assert_eq!(roles.len(), 2);
    assert!(roles
        .iter()
        .all(|r| r.value_type() == BindingValueType::Path2D && r.shape().is_empty()));
    assert_eq!(roles[0].role(), "plot.added_layers[0].elements[0].path");
    assert_eq!(
        roles[1].role(),
        "plot.added_layers[0].elements[0].clip.path"
    );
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
fn a_marker_binding_needs_a_real_shape_before_style_projection() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::Path2D, style::PointShape};
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("marker.toml");
    std::fs::write(
        &file,
        r#"recipe_version="0.5.0"
[bindings.symbol]
[bindings.xy]
[plot]
kind="scatter"
input.xy={x={binding="xy"},y={binding="xy"}}
point_shape_override={path={binding="symbol"}}
"#,
    )?;
    let mut recipe = Recipe::read(file)?;
    let role = "plot.point_shape_override.path";
    assert!(recipe.style().unwrap_err().to_string().contains(role));
    let xy = NumericValues::new("position", [1., 2.]);
    let inputs = Bindings::new()
        .bind("xy", &xy)?
        .bind("symbol", Path2D::new())?;
    let err = recipe.check_with(&inputs).unwrap_err().to_string();
    assert!(
        err.contains(role) && err.contains("symbol") && err.contains("non-empty"),
        "{err}"
    );

    recipe.set_selector(role, BindingSelector::key("Q"))?;
    let path = Path2D::circle(1., -2., 7.)?.reference_area(99.)?;
    let symbols = Bindings::new().bind("Q", &path)?;
    let inputs = Bindings::new().bind("xy", &xy)?.bind("symbol", &symbols)?;
    let RecipeFigure::Scatter(plot) = recipe.build_with(&inputs)? else {
        panic!()
    };
    assert_eq!(
        plot.get_point_shape(),
        Some(&PointShape::path(path.clone())?)
    );
    assert!(plot.get_recipe()?.style()?.bindings().is_empty());
    assert!(plot.clear_point_shape().get_point_shape().is_none());
    Ok(())
}
