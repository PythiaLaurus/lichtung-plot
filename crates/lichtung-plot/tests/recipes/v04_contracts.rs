use lichtung_plot::{
    coordinates::AxisScale,
    data::{Duration, DurationUnit, DurationValues, SourceRows},
    elements::{Element, ElementEdit, ElementQuery, ElementRole, Layer, LayerSlot},
    layout::PanelPath,
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
    scales::{ScaleChannel, ScaleShare, SizeScale},
    style::{LinePattern, Paint, Stroke},
    Canvas, Color, NumericValues, Plot,
};

fn recipe_toml(recipe: &Recipe) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("recipe.toml");
    recipe.write(&path).expect("write recipe");
    std::fs::read_to_string(path).expect("read toml")
}

fn read_toml(toml: &str) -> lichtung_plot::Result<Recipe> {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("recipe.toml");
    std::fs::write(&path, toml).expect("write toml");
    Recipe::read(&path)
}

#[test]
fn portable_row_id_override_survives_reorder_and_rejects_missing_row_without_birth_tokens() {
    let x = NumericValues::new("x", [1.0, 2.0, 3.0]);
    let y = NumericValues::new("y", [2.0, 4.0, 6.0]);
    let rows = SourceRows::new([17, 42, 71]).expect("unique source rows");
    let plot = Plot::scatter(x, y).source_rows(rows).size(480, 320);
    let prim = plot.element_ref(LayerSlot::Primary).expect("primary ref");
    let pt = plot
        .elements(
            ElementQuery::default()
                .parent(prim)
                .role(ElementRole::Point),
        )
        .expect("point children")
        .into_iter()
        .next()
        .expect("point ref");
    let row_42 = pt.row_id(42);
    let plot = plot
        .edit_elements([row_42], [ElementEdit::point_size(18.0).expect("size")])
        .expect("edit row 42");

    let recipe = plot.get_recipe().expect("capture recipe");
    let toml = recipe_toml(&recipe);
    assert!(
        toml.contains("row_id = 42"),
        "missing portable row_id:\n{toml}"
    );
    assert!(
        !toml.to_lowercase().contains("instance"),
        "leaked birth token:\n{toml}"
    );

    // Reorder rows so original id 42 moves from slot 1 to slot 2.
    let reordered = Bindings::new()
        .bind("x", NumericValues::new("x", [3.0, 1.0, 2.0]))
        .expect("bind x")
        .bind("y", NumericValues::new("y", [6.0, 2.0, 4.0]))
        .expect("bind y")
        .bind("source_rows", SourceRows::new([71, 17, 42]).expect("rows"))
        .expect("bind source_rows");
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(&reordered).expect("rebuild reordered")
    else {
        panic!("expected rebuilt Scatter figure");
    };
    let svg_rebuilt = rebuilt.encode(Format::svg()).expect("render rebuilt");
    let svg_plain = Plot::scatter(
        NumericValues::new("x", [3.0, 1.0, 2.0]),
        NumericValues::new("y", [6.0, 2.0, 4.0]),
    )
    .source_rows(SourceRows::new([71, 17, 42]).expect("rows"))
    .size(480, 320)
    .encode(Format::svg())
    .expect("render plain");
    assert_ne!(
        svg_rebuilt, svg_plain,
        "row_id(42) override did not render after reorder"
    );

    // Missing original id 42 must fail atomically.
    let missing = Bindings::new()
        .bind("x", NumericValues::new("x", [1.0, 2.0, 3.0]))
        .expect("x")
        .bind("y", NumericValues::new("y", [2.0, 4.0, 6.0]))
        .expect("y")
        .bind("source_rows", SourceRows::new([17, 99, 71]).expect("rows"))
        .expect("rows");
    assert!(
        recipe.build_with(&missing).is_err(),
        "missing row_id 42 must fail recipe rebind"
    );
}

#[test]
fn duration_unit_and_dash_gap_paint_roundtrip_and_dag_rejects_reserved_base() {
    let durs = DurationValues::nullable(
        "elapsed",
        DurationUnit::Millisecond,
        [
            Some(Duration::from_units(10, DurationUnit::Millisecond).expect("d0")),
            Some(Duration::from_units(25, DurationUnit::Millisecond).expect("d1")),
        ],
    )
    .expect("duration col");
    let ys = NumericValues::new("y", [1.0, 3.0]);
    let plot = Plot::scatter(durs, ys);
    let toml = recipe_toml(&plot.get_recipe().expect("capture"));
    assert!(
        toml.contains("x_duration_unit = \"ms\""),
        "DurationUnit lost in recipe:\n{toml}"
    );

    // Reserved [sources.base] is rejected during composition admission.
    let bad_dag = r#"
recipe_version = "0.4.0"
[base]
text = { content = "hello" }
[sources.base]
text = { content = "clash" }
placements = []
"#;
    assert!(
        read_toml(bad_dag).and_then(|r| r.composition()).is_err(),
        "reserved source node name 'base' must be rejected"
    );

    // Extraneous keys in AxisScale recipes are rejected.
    let bad_scale = r#"
recipe_version = "0.4.0"
[plot]
kind = "scatter"
[plot.input.xy]
x = [1.0, 2.0]
y = [1.0, 2.0]
[plot.axes.x]
scale = { kind = "log", base = 10.0, linear_width = 1.0 }
"#;
    assert!(
        read_toml(bad_scale).and_then(|r| r.build()).is_err(),
        "extraneous AxisScale field must be rejected"
    );

    // AxisScale::log requires base > 1.0.
    assert!(AxisScale::log(0.5).is_err());
    assert!(AxisScale::log(1.0).is_err());
    assert!(AxisScale::log(2.0).is_ok());

    // DashPattern::gap_paint survives recipe capture.
    let pat = LinePattern::dashes([6.0, 4.0], 0.0)
        .expect("dash")
        .gap_paint(Paint::solid(Color::rgb(255, 0, 0)));
    let stroke = Stroke::new(Color::rgb(0, 0, 255), 2.5)
        .expect("stroke")
        .pattern(pat);
    let layer = Layer::new([Element::line().stroke(stroke)])
        .x(NumericValues::new("x", [0.0, 1.0]))
        .expect("x")
        .y(NumericValues::new("y", [0.0, 1.0]))
        .expect("y");
    let p_gap = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .add(layer)
    .expect("add");
    let gap_toml = recipe_toml(&p_gap.get_recipe().expect("recipe"));
    assert!(
        gap_toml.contains("gap_paint"),
        "gap_paint lost:\n{gap_toml}"
    );

    // Canvas full share rejects incompatible Area vs Radius size scales.
    let p1 = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_size(
        NumericValues::new("s", [1.0, 5.0]),
        SizeScale::area(2.0, 8.0).expect("area"),
    );
    let p2 = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_size(
        NumericValues::new("s", [1.0, 10.0]),
        SizeScale::radius(2.0, 8.0).expect("radius"),
    );
    let canvas_err = Canvas::grid(1, 2)
        .expect("grid")
        .panel(0, 0, p1)
        .expect("p0")
        .panel(0, 1, p2)
        .expect("p1")
        .scale_group_channel_with(
            ScaleShare::Full,
            ScaleChannel::PointSize,
            [PanelPath::from((0, 0)), PanelPath::from((0, 1))],
        );
    assert!(
        canvas_err.is_err(),
        "full share of Area and Radius must fail"
    );
}
