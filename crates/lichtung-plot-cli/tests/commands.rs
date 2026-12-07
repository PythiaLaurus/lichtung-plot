use std::{ffi::OsString, path::Path};

use lichtung_plot::{
    composition::{ComposeOptions, Composite, ImageAsset, ImageRendering, ObjectFit, Placement},
    layout::Anchor,
    output::{Format, PngCompression, PngSizing},
    recipe::{Recipe, RunAction, RunOptions, RunResult},
};
use serde_json::Value;

fn command(arguments: &[&str]) -> (u8, Vec<u8>, String) {
    let mut output = Vec::new();
    let mut errors = Vec::new();
    let status = lichtung_plot_cli::run(
        arguments.iter().map(OsString::from).collect(),
        &mut output,
        &mut errors,
    );
    (status, output, String::from_utf8(errors).unwrap())
}

fn path(value: &Path) -> &str {
    value.to_str().unwrap()
}

fn success(arguments: &[&str]) -> Vec<u8> {
    let (status, output, errors) = command(arguments);
    assert_eq!(status, 0, "{arguments:?}: {errors}");
    assert!(errors.is_empty());
    output
}

fn failure(arguments: &[&str], message: &str) {
    let (status, output, error) = command(arguments);
    assert_ne!(status, 0, "{arguments:?}");
    assert!(output.is_empty());
    assert!(
        error.contains(message),
        "{error:?} does not contain {message:?}"
    );
}

fn fixture(directory: &Path, name: &str, contents: impl AsRef<[u8]>) -> std::path::PathBuf {
    let path = directory.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn command_templates_and_checks_use_the_actual_native_modes() {
    assert_eq!(
        success(&["template", "forest"]),
        Recipe::template("forest").unwrap().as_bytes()
    );
    assert_eq!(
        success(&["template", "line", "--input-mode=wide"]),
        Recipe::template_for("line", "wide").unwrap().as_bytes()
    );
    failure(&["template", "line"], "xy, wide, indexed");
    failure(&["template", "pages"], "unknown template task");
    failure(
        &["template", "forest", "--input-mode", "estimates"],
        "intervals",
    );
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("theme.toml");
    assert!(success(&["template", "theme", "-o", path(&output)]).is_empty());
    assert_eq!(
        std::fs::read_to_string(&output).unwrap(),
        Recipe::template("theme").unwrap()
    );
    failure(
        &["template", "line", "-o", path(&output)],
        "xy, wide, indexed",
    );
    assert_eq!(
        std::fs::read_to_string(&output).unwrap(),
        Recipe::template("theme").unwrap()
    );
    assert!(success(&["check", path(&output)]).is_empty());
    assert!(success(&[
        "template",
        "line",
        "--input-mode",
        "xy",
        "-o",
        path(&output)
    ])
    .is_empty());
    failure(&["check", path(&output)], "plot.input.xy.x");
    failure(&["check"], "requires an argument");
    failure(&["check", path(&output), "--json"], "unexpected argument");
}

#[test]
fn font_commands_return_copyable_names_and_actual_reports() {
    let list = String::from_utf8(success(&["fonts", "list"])).unwrap();
    let json: Vec<String> = serde_json::from_slice(&success(&["fonts", "list", "--json"])).unwrap();
    assert_eq!(list.lines().collect::<Vec<_>>(), json);
    let missing = "Lichtung nonexisting family 8737495";
    let mut requests = vec![missing];
    if let Some(first) = json.first() {
        requests.push(first);
    }
    let mut arguments = vec!["fonts", "check", "--json"];
    arguments.extend(requests.iter().copied());
    let reports: Value = serde_json::from_slice(&success(&arguments)).unwrap();
    let reports = reports.as_array().unwrap();
    assert_eq!(reports.len(), requests.len());
    let native = lichtung_plot::text::check_fonts(requests.as_slice()).unwrap();
    for (report, expected) in reports.iter().zip(native) {
        assert_eq!(report["requested"], expected.requested);
        assert_eq!(report["discovery"], expected.discovery.as_str());
        assert_eq!(report["support"], expected.support.as_str());
        assert_eq!(
            report["variants"].as_array().unwrap().len(),
            expected.variants.len()
        );
    }
    let all: Vec<Value> =
        serde_json::from_slice(&success(&["fonts", "check", "--all", "--json"])).unwrap();
    assert_eq!(all.len(), json.len());
    failure(&["fonts", "check"], "FAMILY... or --all");
    failure(&["fonts", "check", "--json=--all"], "does not accept");
    failure(&["fonts", "check", "--all", missing], "exclusively");
}

fn image(width: u32, height: u32, color: &str) -> Vec<u8> {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'><rect width='{width}' height='{height}' fill='{color}'/></svg>").into_bytes()
}

#[test]
fn ordered_composite_uses_independent_placement_options_and_native_sampling() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let base = fixture(root, "base.svg", image(100, 60, "white"));
    let red = ImageAsset::from_svg_bytes(&image(20, 20, "red")).unwrap();
    let red = Composite::new(red, [])
        .unwrap()
        .encode(Format::png())
        .unwrap();
    let red = fixture(root, "red.png", red);
    let blue = fixture(root, "blue.svg", image(8, 10, "blue"));
    let output = root.join("composite.png");
    let arguments = [
        "composite",
        path(&base),
        "--overlay",
        path(&red),
        "--box",
        "-10",
        "-5",
        "30",
        "20",
        "--fit",
        "cover",
        "--position",
        "25% bottom",
        "--image-rendering",
        "crisp-edges",
        "--overlay",
        path(&blue),
        "--at",
        "7",
        "8",
        "--anchor",
        "center",
        "--overlay-width",
        "16",
        "--expand-canvas",
        "--png-compression",
        "fast",
        "-o",
        path(&output),
    ];
    assert!(success(&arguments).is_empty());
    let expected = Composite::with_options(
        &base,
        [
            Placement::boxed(&red, (-10., -5., 30., 20.))
                .unwrap()
                .fit(ObjectFit::Cover)
                .position("25% bottom".parse().unwrap())
                .image_rendering(ImageRendering::CrispEdges),
            Placement::at(&blue, (7., 8.))
                .unwrap()
                .anchor(Anchor::Center)
                .width(16.),
        ],
        ComposeOptions {
            expand_canvas: true,
        },
    )
    .unwrap();
    assert_eq!(expected.default_png_sizing(), PngSizing::Source);
    assert_eq!(
        std::fs::read(&output).unwrap(),
        expected
            .encode(Format::png().compression(PngCompression::Fast))
            .unwrap()
            .as_ref()
    );
    let original = std::fs::read(&output).unwrap();
    let missing = root.join("not-present.svg");
    failure(
        &[
            "composite",
            path(&base),
            "--overlay",
            path(&missing),
            "--at",
            "0",
            "0",
            "-o",
            path(&output),
        ],
        "not-present.svg",
    );
    assert_eq!(std::fs::read(&output).unwrap(), original);
}

#[test]
fn composite_rejects_wrong_option_owners_before_opening_files() {
    failure(
        &[
            "composite",
            "unread-base.svg",
            "--at",
            "0",
            "0",
            "--overlay",
            "unread-overlay.png",
            "-o",
            "unused.png",
        ],
        "preceding --overlay",
    );
    failure(
        &[
            "composite",
            "unread-base.svg",
            "--overlay",
            "unread-overlay.png",
            "--at",
            "0",
            "0",
            "--fit",
            "cover",
            "-o",
            "unused.png",
        ],
        "require --box",
    );
    failure(
        &[
            "composite",
            "unread-base.svg",
            "--overlay",
            "unread-overlay.png",
            "--box",
            "0",
            "0",
            "10",
            "10",
            "--anchor",
            "center",
            "-o",
            "unused.png",
        ],
        "require --at",
    );
    failure(
        &[
            "composite",
            "unread-base.svg",
            "--overlay",
            "unread-overlay.png",
            "--at",
            "0",
            "0",
            "--dpi",
            "96",
            "--scale",
            "2",
            "-o",
            "unused.png",
        ],
        "conflicts",
    );
    failure(
        &[
            "composite",
            "unread-base.svg",
            "--overlay",
            "unread-overlay.png",
            "--at",
            "0",
            "0",
            "--preserve-text",
            "-o",
            "unused.png",
        ],
        "preserve_text",
    );
}

#[test]
fn run_layout_consumes_only_native_base_and_respects_the_report_destination() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fixture(root, "observations.csv", "day,mean\n1,3\n2,5\n");
    let recipe_path = fixture(
        root,
        "figure.toml",
        r#"
recipe_version="0.4.0"
[bindings.data]
path="observations.csv"
[plot]
kind="line"
input.xy={binding="data",x="day",y="mean"}
[base]
native=true
[[placements]]
asset="missing.svg"
at=[0,0]
[output]
action="layout"
image="unused.svg"
"#,
    );
    let recipe = Recipe::read(&recipe_path).unwrap();
    let RunResult::Layout(report) = recipe.run().unwrap() else {
        panic!("native report")
    };
    let expected = report.to_json().unwrap() + "\n";
    assert_eq!(success(&["run", path(&recipe_path)]), expected.as_bytes());
    let file = root.join("selected.json");
    assert!(success(&[
        "run",
        path(&recipe_path),
        "--action",
        "layout",
        "-o",
        path(&file)
    ])
    .is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);
    assert!(!root.join("unused.svg").exists());
    let source = std::fs::read_to_string(&recipe_path).unwrap();
    std::fs::write(&recipe_path, source.clone() + "layout=\"declared.json\"\n").unwrap();
    assert!(success(&["run", path(&recipe_path)]).is_empty());
    assert_eq!(
        std::fs::read_to_string(root.join("declared.json")).unwrap(),
        expected
    );
    failure(
        &["run", path(&recipe_path), "--action", "image"],
        "missing.svg",
    );
    assert!(!root.join("unused.svg").exists());
    failure(&["check", path(&recipe_path)], "missing.svg");
    assert_eq!(
        std::fs::read_to_string(&recipe_path).unwrap(),
        source + "layout=\"declared.json\"\n"
    );
}

#[test]
fn run_image_retains_declared_encoder_and_actual_input_error_context() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let data = fixture(root, "observations.csv", "day,mean\n1,3\n2,5\n");
    let recipe_path = fixture(
        root,
        "trend.toml",
        r#"
recipe_version="0.4.0"
[bindings.data]
path="observations.csv"
[plot]
kind="line"
input.xy={binding="data",x="day",y="mean"}
[output]
action="image"
image="declared.png"
image_options={scale=1}
"#,
    );
    let target = root.join("alternate");
    let recipe = Recipe::read(&recipe_path).unwrap();
    let RunResult::Image(expected) = recipe
        .run_with(RunOptions::default().action(RunAction::Image))
        .unwrap()
    else {
        panic!("image")
    };
    assert!(success(&["run", path(&recipe_path), "-o", path(&target)]).is_empty());
    assert_eq!(
        std::fs::read(target.with_extension("png")).unwrap(),
        expected
            .encode(Format::png().sizing(PngSizing::Scale(1.)))
            .unwrap()
            .as_ref()
    );
    std::fs::remove_file(&data).unwrap();
    let (status, output, error) = command(&["check", path(&recipe_path)]);
    assert_ne!(status, 0);
    assert!(output.is_empty());
    assert!(error.contains("plot.input.xy.x"), "{error}");
    assert!(error.contains(path(&data)), "{error}");
    assert!(error.contains("caused by"), "{error}");
}

#[test]
fn a_failed_output_stream_is_a_command_failure() {
    struct Closed;
    impl std::io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut errors = Vec::new();
    let status = lichtung_plot_cli::run(vec!["--version".into()], &mut Closed, &mut errors);
    assert_ne!(status, 0);
    assert!(String::from_utf8(errors).unwrap().contains("pipe"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "verifies end-to-end CLI check/run on original, reordered, and missing-column CSV inputs"
)]
fn run_component_color_recipe_rebinds_single_reordered_csv_table() {
    use lichtung_plot::{
        data::{BindingSelector, DataSourceInfo, DataSourceRef, RawKey},
        scales::{ColorChannel, ColorLut, ColorSpace, ComponentColorScale, TableSampling},
        style::OpaqueColor,
        NumericValues, Plot,
    };

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let lut = ColorLut::from_opaque(
        2,
        2,
        [
            OpaqueColor::rgb(0, 0, 0),
            OpaqueColor::rgb(255, 0, 0),
            OpaqueColor::rgb(0, 255, 0),
            OpaqueColor::rgb(255, 255, 0),
        ],
    )
    .unwrap();
    let scale = ComponentColorScale::table(lut)
        .unwrap()
        .sampling(TableSampling::Bilinear)
        .unwrap()
        .space(ColorSpace::Srgb)
        .unwrap();
    let src = DataSourceRef::capture();
    let col = |name: &str, idx: usize, vals: [f64; 3]| {
        NumericValues::new(name, vals)
            .with_source(DataSourceInfo::selected(
                src.clone(),
                BindingSelector::Key(RawKey::from(name)),
                Some(vec![RawKey::from(name)]),
                vec![idx],
                vec![3, 4],
                vec![3],
            ))
            .unwrap()
    };
    let jan_plot = Plot::scatter(col("x", 0, [1.0, 2.0, 3.0]), col("y", 1, [1.0, 2.0, 1.0]))
        .point_color(
            ColorChannel::components(
                [
                    col("u", 2, [0.0, 50.0, 100.0]),
                    col("v", 3, [100.0, 50.0, 0.0]),
                ],
                scale.clone(),
            )
            .unwrap(),
        )
        .size(640, 420);

    let jan_csv = fixture(
        root,
        "obs.csv",
        "x,y,u,v\n1,1,0,100\n2,2,50,50\n3,1,100,0\n",
    );
    let mut recipe = jan_plot.get_recipe().unwrap();
    assert_eq!(recipe.bindings().len(), 1);
    recipe.set_binding_source("data", &jan_csv).unwrap();
    let recipe_path = root.join("bivariate.toml");
    recipe.write(&recipe_path).unwrap();

    assert!(success(&["check", path(&recipe_path)]).is_empty());
    let jan_svg = root.join("jan.svg");
    assert!(success(&[
        "run",
        path(&recipe_path),
        "--action",
        "image",
        "-o",
        path(&jan_svg),
    ])
    .is_empty());
    assert_eq!(
        std::fs::read(&jan_svg).unwrap(),
        jan_plot.encode(Format::svg()).unwrap().as_ref()
    );

    // Replace CSV with reordered columns (`v,x,u,y`) and new values -> CLI reads exact original keys.
    std::fs::write(&jan_csv, "v,x,u,y\n0,1,2,1\n2,2,3,2\n3,3,1,1\n").unwrap();
    let feb_plot = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0, 3.0]),
        NumericValues::new("y", [1.0, 2.0, 1.0]),
    )
    .point_color(
        ColorChannel::components(
            [
                NumericValues::new("u", [2.0, 3.0, 1.0]),
                NumericValues::new("v", [0.0, 2.0, 3.0]),
            ],
            scale,
        )
        .unwrap(),
    )
    .size(640, 420);
    let feb_svg = root.join("feb.svg");
    assert!(success(&[
        "run",
        path(&recipe_path),
        "--action",
        "image",
        "-o",
        path(&feb_svg),
    ])
    .is_empty());
    assert_eq!(
        std::fs::read(&feb_svg).unwrap(),
        feb_plot.encode(Format::svg()).unwrap().as_ref()
    );

    // Dropping selected column `u` reports the exact component role path.
    std::fs::write(&jan_csv, "v,x,y\n0,1,1\n2,2,2\n3,3,1\n").unwrap();
    failure(&["check", path(&recipe_path)], "plot.point_color.values.c0");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end CLI CSV rebind test for authored layer and overlay split"
)]
fn cli_rebinds_authored_layer_and_overlay_split_from_csv() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::data::{
        BindingSelector, CapturedValue, DataSourceInfo, DataSourceRef, RawKey, SourceRows,
    };
    use lichtung_plot::elements::{
        Element, ElementEdit, ElementQuery, ElementRole, Layer, LayerSlot, Overlay,
    };
    use lichtung_plot::output::Format;
    use lichtung_plot::{CategoryValues, NumericValues, Plot};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    let sel = |sref: &DataSourceRef, key: &str, idx: usize, rows: usize, cols: usize| {
        DataSourceInfo::selected(
            sref.clone(),
            BindingSelector::Key(RawKey::from(key)),
            Some(vec![RawKey::from(key)]),
            vec![idx],
            vec![rows, cols],
            vec![rows],
        )
        .with_selected_names(vec![key.to_owned()])
        .unwrap()
    };

    // 1. Authored Layer + row_id override rebound from reordered CSV via CLI.
    let lref = DataSourceRef::capture();
    let drawing = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(640, 420)
        .add(
            Layer::new([Element::point()])
                .name("obs")
                .unwrap()
                .x(NumericValues::new("u", [1.0, 2.0])
                    .retain(sel(&lref, "u", 0, 2, 3), 1, None)
                    .unwrap())
                .unwrap()
                .y(NumericValues::new("v", [10.0, 20.0])
                    .retain(sel(&lref, "v", 1, 2, 3), 1, None)
                    .unwrap())
                .unwrap()
                .source_rows(
                    SourceRows::new([17_usize, 42])
                        .unwrap()
                        .retain(sel(&lref, "id", 2, 2, 3), 1, None)
                        .unwrap(),
                )
                .unwrap(),
        )
        .unwrap();
    let added_ref = drawing.element_ref(LayerSlot::Added(0)).unwrap();
    let r42 = drawing
        .element_ref(
            ElementQuery::default()
                .parent(added_ref)
                .role(ElementRole::Point),
        )
        .unwrap()
        .row_id(42);
    let drawing = drawing
        .edit_elements([r42], [ElementEdit::point_size(12.0).unwrap()])
        .unwrap();
    let obs_csv = root.join("obs.csv");
    std::fs::write(&obs_csv, "u,v,id\n1,10,17\n2,20,42\n").unwrap();
    let mut rec = drawing.get_recipe().unwrap();
    assert_eq!(rec.bindings().len(), 1);
    rec.set_binding_source("layer_0_data", &obs_csv).unwrap();
    let rec_path = root.join("authored.toml");
    rec.write(&rec_path).unwrap();
    let out_svg = root.join("authored.svg");
    assert!(success(&["check", path(&rec_path)]).is_empty());
    assert!(success(&[
        "run",
        path(&rec_path),
        "--action",
        "image",
        "-o",
        path(&out_svg),
    ])
    .is_empty());
    assert_eq!(
        std::fs::read(&out_svg).unwrap(),
        drawing.encode(Format::svg()).unwrap().as_ref()
    );

    // Swap column order & row order with new coordinates.
    std::fs::write(&obs_csv, "id,v,u\n42,90,9\n17,30,3\n").unwrap();
    let expected = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(640, 420)
        .add(
            Layer::new([Element::point()])
                .name("obs")
                .unwrap()
                .x(NumericValues::new("u", [9.0, 3.0]))
                .unwrap()
                .y(NumericValues::new("v", [90.0, 30.0]))
                .unwrap()
                .source_rows(SourceRows::new([42_usize, 17]).unwrap())
                .unwrap(),
        )
        .unwrap();
    let exp_added = expected.element_ref(LayerSlot::Added(0)).unwrap();
    let exp_r42 = expected
        .element_ref(
            ElementQuery::default()
                .parent(exp_added)
                .role(ElementRole::Point),
        )
        .unwrap()
        .row_id(42);
    let expected = expected
        .edit_elements([exp_r42], [ElementEdit::point_size(12.0).unwrap()])
        .unwrap();
    let rebound_svg = root.join("authored2.svg");
    assert!(success(&[
        "run",
        path(&rec_path),
        "--action",
        "image",
        "-o",
        path(&rebound_svg),
    ])
    .is_empty());
    assert_eq!(
        std::fs::read(&rebound_svg).unwrap(),
        expected.encode(Format::svg()).unwrap().as_ref()
    );

    // Dropping `u` reports `plot.added_layers[0].x`.
    std::fs::write(&obs_csv, "id,v\n42,90\n17,30\n").unwrap();
    failure(&["check", path(&rec_path)], "plot.added_layers[0].x");

    // 2. Scientific overlay `split` rebound from CSV with reversed site routing.
    let href = DataSourceRef::capture();
    let oref = DataSourceRef::capture();
    let host = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0])
            .retain(sel(&href, "x", 0, 2, 3), 1, None)
            .unwrap(),
        NumericValues::new("y", [1.0, 2.0])
            .retain(sel(&href, "y", 1, 2, 3), 1, None)
            .unwrap(),
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("site", ["A", "B"])
            .unwrap()
            .retain(sel(&href, "site", 2, 2, 3), 1, None)
            .unwrap(),
    ))
    .size(800, 420);
    let ov = Plot::scatter(
        NumericValues::new("x", [1.5, 2.5])
            .retain(sel(&oref, "x", 0, 2, 4), 1, None)
            .unwrap(),
        NumericValues::new("y", [1.5, 2.5])
            .retain(sel(&oref, "y", 1, 2, 4), 1, None)
            .unwrap(),
    )
    .source_rows(
        SourceRows::new([17_usize, 42])
            .unwrap()
            .retain(sel(&oref, "row", 2, 2, 4), 1, None)
            .unwrap(),
    );
    let sp = CategoryValues::new("site", ["A", "B"])
        .unwrap()
        .retain(sel(&oref, "site", 3, 2, 4), 1, None)
        .unwrap();
    let combined = host.overlay_with(ov, Overlay::split(sp)).unwrap();
    let host_csv = root.join("host.csv");
    let ov_csv = root.join("ov.csv");
    std::fs::write(&host_csv, "x,y,site\n1,1,A\n2,2,B\n").unwrap();
    std::fs::write(&ov_csv, "x,y,row,site\n1.5,1.5,17,B\n2.5,2.5,42,A\n").unwrap();
    let mut ov_rec = combined.get_recipe().unwrap();
    ov_rec.set_binding_source("data", &host_csv).unwrap();
    ov_rec.set_binding_source("layer_0_data", &ov_csv).unwrap();
    let ov_toml = root.join("split.toml");
    ov_rec.write(&ov_toml).unwrap();
    let ov_svg = root.join("split.svg");
    assert!(success(&[
        "run",
        path(&ov_toml),
        "--action",
        "image",
        "-o",
        path(&ov_svg),
    ])
    .is_empty());
    let expected_ov = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("site", ["A", "B"]).unwrap(),
    ))
    .size(800, 420)
    .overlay_with(
        Plot::scatter(
            NumericValues::new("x", [1.5, 2.5]),
            NumericValues::new("y", [1.5, 2.5]),
        )
        .source_rows(SourceRows::new([17_usize, 42]).unwrap()),
        Overlay::split(CategoryValues::new("site", ["B", "A"]).unwrap()),
    )
    .unwrap();
    assert_eq!(
        std::fs::read(&ov_svg).unwrap(),
        expected_ov.encode(Format::svg()).unwrap().as_ref()
    );

    // Unknown split key in new CSV fails `check`.
    std::fs::write(&ov_csv, "x,y,row,site\n1.5,1.5,17,Z\n2.5,2.5,42,A\n").unwrap();
    failure(&["check", path(&ov_toml)], "unknown original facet key");
}
