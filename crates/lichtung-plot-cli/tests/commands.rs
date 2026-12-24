use std::{ffi::OsString, path::Path};

use lichtung_plot::{
    composition::{Composite, ImageAsset, Placement},
    output::Format,
    recipe::{Recipe, RunResult},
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
fn ambiguous_template_does_not_overwrite_a_selected_input_mode() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("line.toml");
    success(&["template", "line", "--input-mode=wide", "-o", path(&output)]);
    let wide = std::fs::read_to_string(&output).unwrap();
    assert!(wide.contains("[plot.input.wide]"));
    failure(
        &["template", "line", "-o", path(&output)],
        "xy, wide, indexed",
    );
    assert_eq!(std::fs::read_to_string(output).unwrap(), wide);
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
fn a_missing_requested_font_is_not_reported_as_an_installed_fallback() {
    let missing = "Lichtung nonexisting family 8737495";
    let reports: Value =
        serde_json::from_slice(&success(&["fonts", "check", "--json", missing])).unwrap();
    assert_eq!(reports[0]["requested"], missing);
    assert_eq!(reports[0]["discovery"], "not_found");
    assert!(reports[0]["family"].is_null());
}

fn image(width: u32, height: u32, color: &str) -> Vec<u8> {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'><rect width='{width}' height='{height}' fill='{color}'/></svg>").into_bytes()
}

#[test]
fn a_boxed_overlay_does_not_move_the_next_anchored_overlay() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = fixture(root, "base.svg", image(16, 8, "white"));
    let red = fixture(root, "red.svg", image(2, 2, "red"));
    let blue = fixture(root, "blue.svg", image(4, 4, "blue"));
    let out = root.join("layers.png");
    success(&[
        "composite",
        path(&base),
        "--overlay",
        path(&red),
        "--box",
        "0",
        "0",
        "8",
        "8",
        "--overlay",
        path(&blue),
        "--at",
        "12",
        "4",
        "--anchor",
        "center",
        "-o",
        path(&out),
    ]);
    let mut reader = png::Decoder::new(std::io::Cursor::new(std::fs::read(out).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    let rgb = |x: usize, y: usize| {
        let offset = (y * info.width as usize + x) * info.color_type.samples();
        &pixels[offset..offset + 3]
    };
    assert_eq!(rgb(6, 3), [255, 0, 0]);
    assert_eq!(rgb(11, 3), [0, 0, 255]);
}

#[test]
fn a_placement_without_an_overlay_is_rejected_before_opening_inputs() {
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
}

#[test]
fn overriding_a_destination_keeps_the_recipes_png_sampling() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let recipe = fixture(
        root,
        "trend.toml",
        r#"
recipe_version="0.7.0"
[plot]
kind="drawing"
input.blank={}
size={width=32,height=20}
[output]
action="image"
image="declared.png"
image_options={scale=2}
"#,
    );
    success(&["run", path(&recipe), "-o", path(&root.join("alternate"))]);
    assert!(!root.join("declared.png").exists());
    let bytes = std::fs::read(root.join("alternate.png")).unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    assert_eq!((reader.info().width, reader.info().height), (64, 40));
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

#[test]
fn fortran_pixel_arrays_keep_channels_with_their_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // A 1×2 Fortran array stores channel planes: red, then blue.
    let mut npy =
        b"\x93NUMPY\x01\x00\x46\x00{'descr': '|u1', 'fortran_order': True, 'shape': (1, 2, 4), }"
            .to_vec();
    npy.resize(79, b' ');
    npy.push(b'\n');
    npy.extend([255, 0, 0, 0, 0, 255, 255, 255]);
    fixture(root, "pair.npy", npy);
    let recipe = fixture(
        root,
        "pair.toml",
        r#"
recipe_version = "0.7.0"
[bindings.pixels]
path = "pair.npy"
[plot]
kind = "drawing"
size = { width = 80, height = 40 }
input.blank = {}
primary_present = false
axes.x.window = [0.0, 2.0]
axes.y.window = [0.0, 1.0]
[[plot.added_layers]]
slot = 0
elements = [{ kind = "pixel_image", mode = "rgba8", pixels = { binding = "pixels" }, extent = [0.0, 2.0, 0.0, 1.0] }]
"#,
    );
    let out = root.join("pair.png");
    success(&["run", path(&recipe), "--action", "image", "-o", path(&out)]);
    let mut reader = png::Decoder::new(std::io::Cursor::new(std::fs::read(out).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    let center = |x: u32| {
        let offset = (info.height / 2 * info.width + x) as usize * info.color_type.samples();
        &pixels[offset..offset + 3]
    };
    assert_eq!(center(info.width / 4), [255, 0, 0]);
    assert_eq!(center(info.width * 3 / 4), [0, 0, 255]);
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
    fixture(
        root,
        "response.csv",
        include_bytes!("../examples/response/response.csv"),
    );
    fixture(
        root,
        "response.toml",
        include_bytes!("../examples/response/response.toml"),
    );
    let svg = root.join("response.svg");
    let result = executable(
        root,
        &[
            "publication-report",
            "response.toml",
            "--width-mm",
            "25.4",
            "--dpi",
            "240",
            "--json",
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["sample_width_px"], 240);
    assert!(!svg.exists());
    assert!(executable(root, &["run", "response.toml"]).status.success());
    assert!(std::fs::read_to_string(svg).unwrap().contains("<svg"));
}

#[test]
fn repeated_definition_keeps_its_two_durations_in_the_report_and_animation() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fixture(
        root,
        "frames.toml",
        r"
recipe_version='0.7.0'
[definitions.a.plot]
kind='drawing'
primary_present=false
input.blank={}
size={width=16,height=8}
[frames]
items=[{use='a',duration='1/30s'},{use='a',duration='0.2s'}]
[output]
action='animation'
animation='show.apng'
",
    );
    let result = executable(
        root,
        &[
            "publication-report",
            "frames.toml",
            "--width-mm",
            "25.4",
            "--no-sampling",
            "--json",
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    let frames = report["reports"].as_array().unwrap();
    assert_eq!(frames.len(), 2);
    assert!(executable(root, &["run", "frames.toml"]).status.success());
    let image = std::fs::read(root.join("show.apng")).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(image))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().animation_control.unwrap().num_frames, 2);
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    for (frame, denominator) in frames.iter().zip([30, 5]) {
        assert_eq!(frame["occurrence"]["duration"], format!("1/{denominator}s"));
        reader.next_frame(&mut pixels).unwrap();
        let control = reader.info().frame_control.unwrap();
        assert_eq!(control.delay_num * denominator, control.delay_den);
    }
}
