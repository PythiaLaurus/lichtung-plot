use std::{ffi::OsString, path::Path};

use lichtung_plot::{
    composition::{ComposeOptions, Composite, ImageAsset, ImageRendering, ObjectFit, Placement},
    layout::Anchor,
    output::{Format, PngCompression, PngSizing, PpmOptions, PpmTransfer},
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
fn check_headerless_text_fields_and_validate_the_selected_type() {
    let dir = tempfile::tempdir().unwrap();
    let recipe = dir.path().join("depth.toml");
    let csv = dir.path().join("readings.csv");
    std::fs::write(&recipe, include_str!("../examples/headerless/depth.toml")).unwrap();
    std::fs::write(&csv, include_bytes!("../examples/headerless/readings.csv")).unwrap();
    assert!(success(&["check", path(&recipe)]).is_empty());
    assert!(!dir.path().join("depth.svg").exists());
    std::fs::write(&csv, "0,A,NA\n1,A,3.5\n").unwrap();
    failure(&["check", path(&recipe)], "contains null");
    std::fs::write(csv, "-1,A,3.2\n1,A,3.5\n").unwrap();
    failure(&["check", path(&recipe)], "declared type");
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
    failure(
        &["publication-report", path(&output), "--width-mm", "89"],
        "theme",
    );
    failure(&["audit", path(&output)], "unknown command");
    let help = String::from_utf8(success(&["publication-report", "--help"])).unwrap();
    assert!(help.contains("response.toml") && help.contains("--no-sampling"));
    for options in [
        &[][..],
        &["--width-mm"],
        &["--width-mm", "0"],
        &["--preset", "nature"],
        &["--columns", "1"],
        &["--preset", "custom", "--columns", "1"],
        &["--preset", "nature", "--columns", "3"],
        &["--preset", "science", "--columns", "1", "--width-mm", "89"],
        &[
            "--width-mm",
            "89",
            "--dpi",
            "300",
            "--raster-width-px",
            "10",
        ],
        &["--width-mm", "89", "--no-sampling", "--dpi", "300"],
        &[
            "--width-mm",
            "89",
            "--no-sampling",
            "--raster-width-px",
            "10",
        ],
        &["--width-mm", "89", "--dpi", "NaN"],
        &["--width-mm", "89", "--raster-width-px", "0"],
        &["--width-mm", "89", "--matte", "#fff"],
        &["--width-mm", "89", "--ppi", "300"],
        &["--width-mm", "89", "--json", "--json"],
        &["--width-mm", "89", "-o", "out.svg"],
    ] {
        failure(
            &[&["publication-report", "absent.toml"][..], options].concat(),
            "response.toml --preset nature --columns 1",
        );
    }
    for file in ["a.pdf", "b.png", "c.svg"] {
        failure(
            &["publication-report", file, "--width-mm", "89"],
            "TOML recipe",
        );
    }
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
fn faceted_template_checks_and_runs_both_scientific_owners() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = fixture(root, "series.toml", success(&["template", "faceted"]));
    let data = fixture(
        root,
        "observations.csv",
        "day,mean,observed\n1,2,3\n2,4,6\n",
    );
    let mut recipe = Recipe::read(&file).unwrap();
    recipe.set_binding_source("data", data).unwrap();
    for (index, y) in ["mean", "observed"].into_iter().enumerate() {
        let xy = format!("faceted.panels[{index}].plot.input.xy");
        recipe.set_selector(&format!("{xy}.x"), "day").unwrap();
        recipe.set_selector(&format!("{xy}.y"), y).unwrap();
    }
    recipe.write(&file).unwrap();
    assert!(success(&["check", path(&file)]).is_empty());
    let report: Value =
        serde_json::from_slice(&success(&["run", path(&file), "--action", "layout"])).unwrap();
    let boundaries = report["boundaries"].as_array().unwrap();
    for key in ["trend", "observations"] {
        assert!(boundaries
            .iter()
            .any(|entry| entry["owner"][0]["facet"] == key));
    }
    let image = root.join("series.svg");
    let args = ["run", path(&file), "--action", "image", "-o", path(&image)];
    assert!(success(&args).is_empty());
    let drawn = std::fs::read_to_string(&image).unwrap();
    assert!(drawn.contains("<svg"));
    fixture(root, "observations.csv", "day,mean\n1,2\n2,4\n");
    failure(&args, "faceted.panels[1].plot.input.xy.y");
    assert_eq!(std::fs::read_to_string(image).unwrap(), drawn);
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
    check_portable_pixmap(root, &arguments[..arguments.len() - 4], &expected);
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

fn check_portable_pixmap(root: &Path, placement: &[&str], expected: &Composite) {
    let ppm = root.join("composite.ppm");
    let mut portable = placement.to_vec();
    portable.extend([
        "--ppm-transfer",
        "srgb",
        "--ppm-encoding",
        "p3",
        "--ppm-maxval",
        "1023",
        "-o",
        path(&ppm),
    ]);
    failure(&portable, "opaque matte");
    assert!(!ppm.exists());
    portable.extend(["--matte", "#123456"]);
    assert!(success(&portable).is_empty());
    let options = PpmOptions::p3()
        .matte(lichtung_plot::style::OpaqueColor::rgb(18, 52, 86))
        .transfer(PpmTransfer::Srgb)
        .maxval(1023)
        .unwrap();
    assert_eq!(
        std::fs::read(&ppm).unwrap(),
        expected.encode(options).unwrap().as_ref()
    );
}

#[test]
fn composite_rejects_wrong_option_owners_before_opening_files() {
    failure(
        &[
            "composite",
            "unread-base.svg",
            "--overlay",
            "unread-overlay.png",
            "--at",
            "0",
            "0",
            "--sgi-compression",
            "rle",
            "-o",
            "unused.bmp",
        ],
        "require .sgi",
    );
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
recipe_version="0.7.0"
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
    failure(
        &["publication-report", path(&recipe_path), "--width-mm", "89"],
        "missing.svg",
    );
    check_publication_dependencies(root, &source, &recipe);
    assert_eq!(
        std::fs::read_to_string(&recipe_path).unwrap(),
        source + "layout=\"declared.json\"\n"
    );
}

fn check_publication_dependencies(root: &Path, source: &str, recipe: &Recipe) {
    let mixed = source
        .split("[base]")
        .next()
        .unwrap()
        .replace("observations.csv", "missing.csv");
    let base = r"[base.plot]
kind='drawing'
primary_present=false
input.blank={}
size={width=178,height=114}
[output]
action='layout'
layout='${LICHTUNG_UNSET_REPORT}/out.json'
";
    let independent = fixture(root, "independent.toml", format!("{mixed}{base}"));
    failure(&["check", path(&independent)], "missing.csv");
    let json = success(&[
        "publication-report",
        path(&independent),
        "--width-mm",
        "89",
        "--json",
    ]);
    let report: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(report["sample_height_px"], 673);
    std::fs::write(&independent, format!("{mixed}[base]\nnative=true\n")).unwrap();
    failure(
        &["publication-report", path(&independent), "--width-mm", "89"],
        "missing.csv",
    );
    std::fs::write(&independent, source.replace("[base]\nnative=true\n", "")).unwrap();
    failure(
        &["publication-report", path(&independent), "--width-mm", "89"],
        "explicit base",
    );
    let style = recipe.style().unwrap();
    style.write(&independent).unwrap();
    failure(
        &["publication-report", path(&independent), "--width-mm", "89"],
        "style",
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
recipe_version="0.7.0"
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
    let mut print = recipe.clone();
    let format = Format::pdf().graphics(lichtung_plot::output::Graphics::VectorOnly);
    print
        .set_output(lichtung_plot::recipe::OutputDeclaration::image(
            root.join("proof"),
            format.clone(),
        ))
        .unwrap();
    let proof = root.join("print.toml");
    print.write(&proof).unwrap();
    assert!(success(&["run", path(&proof), "-o", path(&target)]).is_empty());
    assert_eq!(
        std::fs::read(target.with_extension("pdf")).unwrap(),
        expected.encode(format).unwrap().as_ref()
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
fn concise_time_check_and_run_read_parquet_logical_types() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // Polars, uncompressed: Date spanning leap day, Datetime(ns, America/New_York)
    // one nanosecond apart at the first 01:30 on 2024-11-03, and Float64 values.
    fixture(
        root,
        "clock.parquet",
        include_bytes!("fixtures/clock.parquet"),
    );
    for (column, kind, locator, labels) in [
        (
            "day",
            "date",
            r#"kind="calendar", unit="day", format={kind="concise", locale="fr"}"#,
            ["28 févr.", ">29<", "1 mars", ">2024<"],
        ),
        (
            "ts",
            "instant",
            r#"kind="elapsed", elapsed_ns="1", format={kind="concise"}"#,
            ["01:30", ".123456789", ".123456790", "America/New_York"],
        ),
    ] {
        let document = format!(
            r#"
recipe_version = "0.7.0"
[bindings.data]
path = "clock.parquet"
[plot]
kind = "line"
input.xy = {{binding="data", x="{column}", x_type="{kind}", y="value"}}
axes.x.time_generation = {{{locator}}}
[output]
action = "image"
image = "{column}.svg"
image_options = {{device="svg", preserve_text=true}}
"#
        );
        let recipe = fixture(root, "clock.toml", document);
        let image = root.join(format!("{column}.svg"));
        assert!(success(&["check", path(&recipe)]).is_empty());
        assert!(!image.exists());
        assert!(success(&["run", path(&recipe)]).is_empty());
        let svg = std::fs::read_to_string(image).unwrap();
        assert!(svg.contains("<svg") && svg.contains("<text"));
        for label in labels {
            assert!(svg.contains(label), "missing {label} for {column}");
        }
    }
}

#[test]
fn temporal_mismatches_report_the_bound_role_and_source_row_without_values() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fixture(
        root,
        "clock.parquet",
        include_bytes!("fixtures/clock.parquet"),
    );
    // Each wide source row produces two slots. The first non-null key is row 1.
    fixture(root, "wide.csv", "t,a,b\nNA,1,2\nprivate-token,3,4\n");
    let check = |binding: &str, input: &str, role: &str, expected: &str| {
        let recipe = fixture(
            root,
            "input.toml",
            format!(
                r#"
recipe_version = "0.7.0"
[bindings.obs]
{binding}
[plot]
kind = "line"
input.{input}
"#
            ),
        );
        let (status, output, error) = command(&["check", path(&recipe)]);
        assert_ne!(status, 0);
        assert!(output.is_empty());
        assert!(
            error.contains(role) && error.contains(r#"binding "obs""#),
            "{error}"
        );
        assert!(error.contains(expected), "{error}");
        for value in [
            "Float(2.0)",
            "year: 2024",
            "America/New_York",
            "private-token",
        ] {
            assert!(!error.contains(value), "{error}");
        }
    };
    let parquet = r#"path="clock.parquet""#;
    check(
        parquet,
        r#"xy={binding="obs", x="value", x_type="date", y="value"}"#,
        "plot.input.xy.x",
        "expected date key at row 0",
    );
    check(
        parquet,
        r#"xy={binding="obs", x="value", y="day", y_type="instant"}"#,
        "plot.input.xy.y",
        "expected instant key at row 0",
    );
    check(
        parquet,
        r#"xy={binding="obs", x="ts", x_type="duration", y="value"}"#,
        "plot.input.xy.x",
        "expected duration key at row 0",
    );
    check(
        "path=\"wide.csv\"\nnull_values=[\"NA\"]",
        r#"wide={binding="obs", x="t", x_type="date", y={keys=["a","b"]}}"#,
        "plot.input.wide.x",
        "expected date key at row 1",
    );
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

fn write_npy(path: &Path, descr: &str, fortran: bool, shape: &str, payload: &[u8]) {
    let mut header = format!(
        "{{'descr': '{descr}', 'fortran_order': {}, 'shape': ({shape}), }}",
        if fortran { "True" } else { "False" }
    );
    while (10 + header.len() + 1) % 16 != 0 {
        header.push(' ');
    }
    header.push('\n');
    let mut bytes = Vec::with_capacity(10 + header.len() + payload.len());
    bytes.extend_from_slice(b"\x93NUMPY\x01\x00");
    bytes.extend_from_slice(&u16::try_from(header.len()).unwrap().to_le_bytes());
    bytes.extend_from_slice(header.as_bytes());
    bytes.extend_from_slice(payload);
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn cli_pixel_data_formats_and_frozen_binding_diagnosis() {
    use lichtung_plot::{
        elements::{Element, PixelData},
        Plot,
    };

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pixel case");
    std::fs::create_dir(&root).unwrap();

    // 1. RGBA8 pixel_image from C-order .npy, Fortran-order .npy, .json, and .png.
    let c_bytes: Vec<u8> = vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
    ];
    write_npy(&root.join("rgba_c.npy"), "|u1", false, "2, 2, 4", &c_bytes);
    let mut f_bytes = Vec::with_capacity(16);
    for ch in 0..4 {
        for col in 0..2 {
            for row in 0..2 {
                f_bytes.push(c_bytes[(row * 2 + col) * 4 + ch]);
            }
        }
    }
    write_npy(&root.join("rgba_f.npy"), "|u1", true, "2, 2, 4", &f_bytes);
    fixture(
        &root,
        "rgba.json",
        "[[[255,0,0,255],[0,255,0,255]],[[0,0,255,255],[255,255,0,255]]]",
    );
    let expected_rgba = Plot::drawing()
        .size(80, 60)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            PixelData::rgba8(2, 2, c_bytes)
                .unwrap()
                .extent(0.0, 2.0, 0.0, 2.0)
                .unwrap(),
        ))
        .unwrap()
        .encode(Format::png())
        .unwrap();
    let rgba_recipe = |name: &str, source: &str| {
        fixture(
            &root,
            name,
            format!(
                r#"
recipe_version = "0.7.0"
[bindings.pixels]
path = "{source}"
[plot]
kind = "drawing"
size = {{ width = 80, height = 60 }}
input.blank = {{}}
primary_present = false
axes.x.window = [0.0, 2.0]
axes.y.window = [0.0, 2.0]
[[plot.added_layers]]
slot = 0
elements = [{{ kind = "pixel_image", mode = "rgba8", pixels = {{ binding = "pixels" }}, extent = [0.0, 2.0, 0.0, 2.0] }}]
"#
            ),
        )
    };
    for (label, source) in [
        ("c", "rgba_c.npy"),
        ("f", "rgba_f.npy"),
        ("json", "rgba.json"),
    ] {
        let toml = rgba_recipe(&format!("rgba_{label}.toml"), source);
        let out = root.join(format!("rgba_{label}.png"));
        assert!(success(&["run", path(&toml), "--action", "image", "-o", path(&out)]).is_empty());
        assert_eq!(
            std::fs::read(&out).unwrap(),
            expected_rgba.as_ref(),
            "{label}"
        );
    }

    // Raster PNG file as rgba8 binding source.
    fixture(&root, "src.png", expected_rgba.as_ref());
    let png_toml = rgba_recipe("rgba_png.toml", "src.png");
    assert!(success(&["check", path(&png_toml)]).is_empty());

    // Wrong channel count (RGB 3-channel raw .npy) fails cleanly.
    write_npy(&root.join("rgb3.npy"), "|u1", false, "2, 2, 3", &[0_u8; 12]);
    let bad_toml = rgba_recipe("bad_rgba.toml", "rgb3.npy");
    failure(&["check", path(&bad_toml)], "4 channels; got 3");

    // 2. Frozen element binding (`frozen = { binding = "kept" }`) rejects file sources in CLI.
    let frozen_file_toml = fixture(
        &root,
        "frozen_file.toml",
        r#"
recipe_version = "0.7.0"
[bindings.kept]
path = "src.png"
[plot]
kind = "drawing"
input.blank = {}
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{ kind = "frozen", frozen = { binding = "kept" } }]
"#,
    );
    failure(&["check", path(&frozen_file_toml)], "in-memory snapshot");
}

#[test]
fn pictex_recipe_infers_tex_and_composite_checks_device_options() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let recipe = fixture(
        root,
        "plate.toml",
        r#"
recipe_version = "0.7.0"
[plot]
kind = "drawing"
input.blank = {}
[output]
action = "image"
image = "plate.tex"
image_options = {mode="color_package", text="document"}
"#,
    );
    success(&["run", path(&recipe)]);
    let target = root.join("plate.tex");
    let tex = std::fs::read_to_string(&target).unwrap();
    assert!(tex.contains(r"\beginpicture") && tex.contains(r"\endpicture"));
    let base = fixture(root, "base.svg", image(96, 72, "black"));
    let args = [
        "composite",
        path(&base),
        "--overlay",
        path(&base),
        "--at",
        "0",
        "0",
        "--pictex-mode",
        "color_package",
        "--text",
        "document",
        "-o",
        path(&target),
    ];
    failure(&args, "PiCTeX page 1: item");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), tex);
    let mut wrong = args;
    wrong[8] = "rgb";
    failure(&wrong, "--pictex-mode");
}

#[test]
fn composite_pgf_selects_one_bundle_and_does_not_create_sidecars() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let base = fixture(root, "base.svg", image(100, 60, "white"));
    let mark = fixture(root, "mark.svg", image(8, 10, "blue"));
    let bundle = root.join("figure.ZIP");
    let single = root.join("figure.pgf");
    let args = [
        "composite",
        path(&base),
        "--overlay",
        path(&mark),
        "--at",
        "3",
        "4",
        "--text",
        "document",
        "--graphics",
        "mixed",
        "--raster-dpi",
        "192",
        "-o",
    ];
    let mut request = args.to_vec();
    request.push(path(&single));
    failure(&request, "pgf_bundle");
    assert!(!single.exists());
    *request.last_mut().unwrap() = path(&bundle);
    assert!(success(&request).is_empty());
    let expected = Composite::new(
        ImageAsset::from_path(&base).unwrap(),
        [Placement::at(ImageAsset::from_path(&mark).unwrap(), (3., 4.)).unwrap()],
    )
    .unwrap();
    let format = Format::pgf_bundle()
        .pgf_text(lichtung_plot::output::PgfText::Document)
        .graphics(lichtung_plot::output::Graphics::Mixed)
        .raster_dpi(192.);
    let bytes = std::fs::read(&bundle).unwrap();
    assert_eq!(bytes.as_slice(), expected.encode(format).unwrap().as_ref());
    request.extend(["--pictex-mode", "pure"]);
    failure(&request, "--pictex-mode requires .tex output");
    assert_eq!(std::fs::read(&bundle).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 3);
}

fn executable(root: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_lichtung-plot"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn publication_report_checks_final_size_before_publishing_the_response_curve() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let csv = fixture(
        root,
        "response.csv",
        include_bytes!("../examples/response/response.csv"),
    );
    let recipe = fixture(
        root,
        "response.toml",
        include_bytes!("../examples/response/response.toml"),
    );
    let svg = root.join("response.svg");
    let report = |args: &[&str]| {
        let mut cmd = vec!["publication-report", "response.toml"];
        cmd.extend_from_slice(args);
        let result = executable(root, &cmd);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(result.stderr.is_empty());
        String::from_utf8(result.stdout).unwrap()
    };
    let text = report(&["--preset", "nature", "--columns", "1"]);
    assert!(text.contains("450 DPI") && text.contains("1577 ×"));
    assert!(text.contains("upper bound") && text.contains("Local text_contrast:"));
    assert!(text.contains("(local item ") && text.contains(" affected)"));
    check_publication_grids(&report);
    let disabled = report(&[
        "--preset",
        "chi",
        "--columns",
        "2",
        "--no-sampling",
        "--json",
    ]);
    let r: Value = serde_json::from_str(&disabled).unwrap();
    assert!(r["spec"]["dpi"].is_null() && r["sample_width_px"].is_null());
    assert_eq!(r["coverage"]["whole_page_sampling"], "disabled");
    let local = &r["coverage"]["local_checks"]["text_contrast"];
    assert!(local["disabled"].as_u64().unwrap() > 0);
    assert_eq!(local["measured"], 0);
    assert_eq!(local["unknown"], 0);
    assert!(r["text_run_count"].as_u64().unwrap() > 0);
    let fixed = report(&[
        "--width-mm",
        "89",
        "--raster-width-px",
        "750",
        "--transparent",
        "--matte",
        "#Ffee01",
        "--json",
    ]);
    let r: Value = serde_json::from_str(&fixed).unwrap();
    assert_eq!(r["sample_width_px"], 750);
    assert_eq!(r["spec"]["matte"], "#FFEE01");
    assert_eq!(r["non_opaque_pixel_count"], 0);
    assert!(r["spec"]["dpi"].is_null());
    assert!(!svg.exists());
    assert!(executable(root, &["run", "response.toml"]).status.success());
    let before = std::fs::read(&svg).unwrap();
    let transparent = report(&[
        "--width-mm",
        "89",
        "--raster-width-px",
        "100",
        "--transparent",
        "--json",
    ]);
    let r: Value = serde_json::from_str(&transparent).unwrap();
    check_transparent_publication_record(&r);
    check_static_color_separation_and_guide_match_cli(root);
    assert_eq!(std::fs::read(&svg).unwrap(), before);
    std::fs::remove_file(csv).unwrap();
    failure(
        &[
            "publication-report",
            path(&recipe),
            "--width-mm",
            "89",
            "--json",
        ],
        "response.csv",
    );
}

fn check_static_color_separation_and_guide_match_cli(root: &Path) {
    use lichtung_plot::recipe::BindingSource;

    let data = fixture(root, "mismatch.csv", "x,y,z\n1,1,0\n2,2,0.5\n3,1.5,1\n");
    let recipe_path = root.join("mismatch.toml");
    let mut recipe = lichtung_plot::Plot::scatter(
        lichtung_plot::NumericValues::new("x", [1.0, 2.0, 3.0]),
        lichtung_plot::NumericValues::new("y", [1.0, 2.0, 1.5]),
    )
    .point_color(lichtung_plot::scales::ColorChannel::numeric(
        lichtung_plot::NumericValues::new("z", [0.0, 0.5, 1.0]),
    ))
    .point_alpha(lichtung_plot::scales::AlphaEncoding::fixed(209.0 / 255.0).unwrap())
    .unwrap()
    .get_recipe()
    .unwrap();
    let bindings: Vec<_> = recipe
        .bindings()
        .iter()
        .map(|binding| binding.name().to_owned())
        .collect();
    recipe
        .add_binding("data", BindingSource::file(data))
        .unwrap();
    for name in bindings {
        let column = if matches!(name.as_str(), "x" | "y") {
            &name
        } else {
            "z"
        };
        recipe
            .set_binding_source(&name, BindingSource::binding("data").key(column))
            .unwrap();
    }
    recipe.write(&recipe_path).unwrap();
    let json_bytes = success(&[
        "publication-report",
        path(&recipe_path),
        "--width-mm",
        "89",
        "--no-sampling",
        "--json",
    ]);
    let parsed: Value = serde_json::from_slice(&json_bytes).unwrap();
    let checks = &parsed["coverage"]["local_checks"];
    assert_eq!(checks["guide_match"]["measured"], 1);
    assert_eq!(checks["source_values"], "not_performed");
    let finding = parsed["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["check"] == "guide_match")
        .expect("guide_match finding");
    assert_eq!(finding["scope"], "static");
    assert_eq!(finding["severity"], "warning");
    assert_eq!(finding["reason"], "mark_guide_appearance_mismatch");
    assert_eq!(finding["unit"], "oklab");
    assert!(finding["measured"].as_f64().unwrap() > 0.04);
    assert_eq!(finding["scale_scope"]["channel"], "point_color");
}

fn check_transparent_publication_record(r: &Value) {
    assert_eq!(r["coverage"]["max_pixel_contrast"], "unknown_background");
    let coverage = &r["coverage"]["local_checks"];
    assert!(coverage["mark_contrast"]["unknown"].as_u64().unwrap() > 0);
    assert_eq!(coverage["color_scale"]["measured"], 0);
    assert_eq!(coverage["color_scale"]["unknown"], 0);
    assert_eq!(coverage["color_scale"]["attempted_sites"], 0);
    assert_eq!(coverage["color_separation"]["measured"], 0);
    assert_eq!(coverage["color_separation"]["unknown"], 0);
    assert_eq!(coverage["color_separation"]["attempted_sites"], 0);
    assert_eq!(coverage["guide_match"]["measured"], 0);
    assert_eq!(coverage["guide_match"]["unknown"], 0);
    assert_eq!(coverage["guide_match"]["attempted_sites"], 0);
    assert_eq!(coverage["source_values"], "not_performed");
    assert!(r["findings"].as_array().unwrap().iter().any(|f| {
        f["check"] == "mark_contrast"
            && f["scope"] == "local"
            && f["site"]["position_css_px"]
                .as_array()
                .is_some_and(|position| position.len() == 2)
            && f["reason"].is_string()
            && f["affected"].as_u64().unwrap() <= f["checked"].as_u64().unwrap()
    }));
    assert!(r["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["severity"] == "limitation" && f["scope"] == "whole_page"));
}

#[test]
fn inspect_and_publish_ordered_pages_and_exactly_timed_frames() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let input = r"recipe_version='0.7.0'
[definitions.a.plot]
kind='drawing'
primary_present=false
input.blank={}
size={width=178,height=114}
";
    for (kind, first, last) in [
        ("pages", "", ""),
        ("frames", ",duration='1/30s'", ",duration='0.2s'"),
    ] {
        let body =
            format!("{input}[{kind}]\nitems=[{{use='a',name='1'{first}}},{{use='a'{last}}}]\n");
        let (action, destination) = if kind == "pages" {
            ("pages", "book.pdf")
        } else {
            ("animation", "show.apng")
        };
        let declaration = format!("{body}[output]\naction='{action}'\n{action}='{destination}'\n");
        let path_buf = fixture(root, "book.toml", &declaration);
        let file = path(&path_buf);
        let result = executable(
            root,
            &[
                "publication-report",
                file,
                "--preset",
                "nature",
                "--columns",
                "1",
                "--json",
            ],
        );
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(result.stderr.is_empty() && !root.join(destination).exists());
        let json: Value = serde_json::from_slice(&result.stdout).unwrap();
        let reports = json["reports"].as_array().unwrap();
        assert_eq!(reports.len(), 2);
        for (index, item) in reports.iter().enumerate() {
            assert_eq!(item["occurrence"]["index"], index);
            assert_eq!(item["occurrence"]["kind"], kind.trim_end_matches('s'));
            assert_eq!(item["sample_width_px"], 1577);
            assert_eq!(item["sample_height_px"], 1010);
            assert_eq!(
                item["coverage"]["local_checks"]["mark_visibility"]["measured"],
                0
            );
            assert!(item["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["severity"] == "advisory"
                    && f["check"] == "mark_contrast"
                    && f["scope"] == "whole_page"
                    && f["measured"] == 1.0));
        }
        assert_eq!(reports[0]["occurrence"]["name"], "1");
        assert!(reports[1]["occurrence"]["name"].is_null());
        if kind == "frames" {
            assert_eq!(reports[0]["occurrence"]["duration"], "1/30s");
            assert_eq!(reports[1]["occurrence"]["duration"], "1/5s");
        }
        let published = executable(root, &["run", file]);
        assert!(
            published.status.success(),
            "{}",
            String::from_utf8_lossy(&published.stderr)
        );
        let artifact = std::fs::read(root.join(destination)).unwrap();
        assert!(!artifact.is_empty());
        std::fs::write(
            file,
            declaration.replace(
                &format!("{{use='a'{last}}}"),
                &format!("{{use='a',name='1'{last}}}"),
            ),
        )
        .unwrap();
        let rejected = executable(root, &["publication-report", file, "--width-mm", "89"]);
        assert!(!rejected.status.success() && rejected.stdout.is_empty());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("items[1].name"));
        assert_eq!(std::fs::read(root.join(destination)).unwrap(), artifact);
    }
}

fn check_publication_grids(report: &impl Fn(&[&str]) -> String) {
    for (args, preset, dpi, width) in [
        (
            &["--preset", "nature", "--columns", "1", "--dpi", "300"][..],
            "nature",
            300,
            1051,
        ),
        (&["--width-mm", "89"][..], "custom", 300, 1051),
        (
            &["--preset", "science", "--columns", "1"][..],
            "science",
            300,
            673,
        ),
        (&["--preset", "chi", "--columns", "1"][..], "chi", 450, 1539),
    ] {
        let json = report(&[args, &["--json"]].concat());
        let r: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(r["spec"]["preset"], preset);
        assert_eq!(r["spec"]["columns"].is_null(), preset == "custom");
        assert_eq!(r["spec"]["dpi"], f64::from(dpi));
        assert_eq!(r["sample_width_px"], width);
        assert!(r["sample_height_px"].as_u64().unwrap() > 0);
        assert!(r["min_raster_dpi"].is_null());
        assert_eq!(
            r["coverage"]["max_pixel_contrast"],
            "whole_page_upper_bound"
        );
        let local = &r["coverage"]["local_checks"]["mark_contrast"];
        assert!(local["measured"].as_u64().unwrap() > 0);
        assert_eq!(local["disabled"], 0);
        assert!(r["findings"].is_array());
    }
}
