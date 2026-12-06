use lichtung_plot::{
    composition::ImageAsset,
    layout::{Insets, Length, Rect, RectRef},
    output::{ExportRegion, Format, PngSizing},
    recipe::{Bindings, OutputDeclaration, Recipe, RunAction, RunOptions, RunResult},
    NumericValues,
};

fn write_recipe(root: &std::path::Path, text: &str) -> Recipe {
    let path = root.join("recipe.toml");
    std::fs::write(&path, text).unwrap();
    Recipe::read(path).unwrap()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the mixed document and same-operation output comparison cover the two dependency closures"
)]
fn run_layout_adopts_only_the_editable_native_base_and_writes_actual_report() {
    let folder = tempfile::tempdir().unwrap();
    let mut recipe = write_recipe(
        folder.path(),
        r#"
recipe_version="0.4.0"
[bindings.obs]
path="missing.csv"
[bindings.extra]
path="${UNDEFINED_LICHTUNG_RUN}/missing.csv"
[bindings.badge]
path="${UNDEFINED_LICHTUNG_RUN}/missing.svg"
[canvas]
rows=1
columns=2
size={width=1100,height=650}
panels=[
  {row=0,column=0,name="native",plot={kind="line",input={xy={binding="obs",x="day",y="rain"}}}},
  {row=0,column=1,reserve={min_width=220,min_height=120}},
]
[base]
native=true
[[placements]]
plot={kind="line",input={xy={binding="extra",x="day",y={key={}}}}}
slot=[0,1]
[[placements]]
asset={binding="badge"}
at=[0,0]
[output]
action="image"
image="${UNDEFINED_LICHTUNG_RUN}/figure.svg"
[output.image_options]
device="svg"
preserve_text=true
"#,
    );
    let data = Bindings::new()
        .bind("day", NumericValues::new("day", [0., 1., 2.]))
        .unwrap()
        .bind("rain", NumericValues::new("rain", [2., 3., 4.]))
        .unwrap();
    let native = Bindings::new().bind("obs", &data).unwrap();
    let path = folder.path().join("report.json");
    let RunResult::Layout(report) = recipe
        .run_with(
            RunOptions::default()
                .action(RunAction::Layout)
                .bindings(&native)
                .output(&path),
        )
        .unwrap()
    else {
        panic!("Layout")
    };
    let actual: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(actual["viewport"]["width"], 1100.0);
    assert_eq!(actual["grid_cells"][1]["state"], "reserved");
    assert_eq!(
        actual["grid_cells"][1]["slot"]["reservation"],
        serde_json::json!([220.0, 120.0])
    );
    assert!(actual["paint_order"].as_array().unwrap().len() > 1);
    assert!(actual["boundaries"].as_array().unwrap().len() > 1);
    assert_eq!(
        report,
        recipe.build_with(&native).unwrap().layout_report().unwrap()
    );
    assert!(recipe.check_with(&native).is_err());
    assert_eq!(recipe.warnings().len(), 1);
    let badge=ImageAsset::from_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='red'/></svg>").unwrap();
    let all = Bindings::new()
        .bind("obs", &data)
        .unwrap()
        .bind("extra", &data)
        .unwrap()
        .bind("badge", &badge)
        .unwrap();
    let image = folder.path().join("image.png");
    assert!(recipe
        .run_with(RunOptions::default().bindings(&all).output(&image))
        .unwrap_err()
        .to_string()
        .contains("original key"));
    recipe
        .set_selector("placements[0].plot.input.xy.y", "rain")
        .unwrap();
    let RunResult::Image(result) = recipe
        .run_with(RunOptions::default().bindings(&all).output(&image))
        .unwrap()
    else {
        panic!("Image")
    };
    let expected = recipe.composition_with(&all).unwrap().compose().unwrap();
    assert_eq!(result.layout_report().unwrap(), &report);
    assert_eq!(
        std::fs::read(folder.path().join("image.png.svg")).unwrap(),
        expected
            .encode(Format::svg().preserve_text(true))
            .unwrap()
            .as_ref()
    );
    assert!(!image.exists());
}

#[test]
fn run_keeps_the_actual_composition_sampling_default_and_explicit_device_overrides() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("base.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='60'><rect width='100' height='60' fill='red'/></svg>").unwrap();
    let mut recipe = write_recipe(
        folder.path(),
        r#"
recipe_version="0.4.0"
[base]
asset="base.svg"
[output]
action="image"
image="figure.png"
"#,
    );
    let RunResult::Image(output) = recipe.run().unwrap() else {
        panic!("Image")
    };
    let bytes = std::fs::read(folder.path().join("figure.png")).unwrap();
    let direct = recipe.composition().unwrap().compose().unwrap();
    assert_eq!(bytes, direct.encode(Format::png()).unwrap().as_ref());
    assert_ne!(bytes, output.encode(Format::png()).unwrap().as_ref());
    assert!(recipe
        .run_with(RunOptions::default().action(RunAction::Layout))
        .is_err());
    let path = folder.path().join("crop.svg");
    let format = Format::png().sizing(PngSizing::Dpi(300.0)).region(
        ExportRegion::rect(Rect::new(10., 20., 40., 20.).unwrap())
            .pad(Insets::all(Length::px(1.).unwrap())),
    );
    recipe
        .set_output(OutputDeclaration::image(&path, format.clone()))
        .unwrap();
    let RunResult::Image(cropped) = recipe.run().unwrap() else {
        panic!("Image")
    };
    assert_eq!((cropped.width(), cropped.height()), (100., 60.));
    let actual = std::fs::read(folder.path().join("crop.svg.png")).unwrap();
    assert_eq!(actual, direct.encode(format).unwrap().as_ref());
}

#[test]
fn run_uses_independent_declared_paths_and_rejects_missing_actions() {
    let folder = tempfile::tempdir().unwrap();
    let original = folder.path().join("paper");
    let other = folder.path().join("reports");
    std::fs::create_dir(&original).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::write(original.join("data.csv"), "day,rain\n1,2\n2,3\n").unwrap();
    let mut recipe = write_recipe(
        &original,
        r#"
recipe_version="0.4.0"
[bindings]
path="data.csv"
[plot]
kind="line"
size={width=700,height=500}
input.xy={x="day",y="rain"}
[output]
image="figure.svg"
layout="layout.json"
[output.image_options]
region={kind="tight",include=[{role="plot_area"}],within={role="viewport"}}
pad=0
"#,
    );
    recipe.check().unwrap();
    assert!(recipe
        .run()
        .unwrap_err()
        .to_string()
        .contains("explicit action"));
    let copy = other.join("copy.toml");
    recipe.write(&copy).unwrap();
    let loaded = Recipe::read(&copy).unwrap();
    let RunResult::Layout(report) = loaded
        .run_with(RunOptions::default().action(RunAction::Layout))
        .unwrap()
    else {
        panic!("Layout")
    };
    assert!(original.join("layout.json").is_file());
    assert!(!original.join("figure.svg").exists());
    let RunResult::Image(output) = loaded
        .run_with(RunOptions::default().action(RunAction::Image))
        .unwrap()
    else {
        panic!("Image")
    };
    let expected = Format::svg().region(
        ExportRegion::tight()
            .include(RectRef::plot_area(lichtung_plot::layout::PanelPath::root()))
            .within(RectRef::viewport())
            .pad(Insets::zero()),
    );
    assert_eq!(
        std::fs::read(original.join("figure.svg")).unwrap(),
        output.encode(expected).unwrap().as_ref()
    );
    assert_eq!(output.layout_report().unwrap(), &report);
    recipe.set_output(OutputDeclaration::layout(None)).unwrap();
    assert!(matches!(recipe.run().unwrap(), RunResult::Layout(_)));
    let before = std::fs::read(&copy).unwrap();
    loaded
        .run_with(
            RunOptions::default()
                .action(RunAction::Layout)
                .output(other.join("override.json")),
        )
        .unwrap();
    assert_eq!(std::fs::read(copy).unwrap(), before);
}

#[test]
fn layout_stream_uses_the_same_confirmed_prefix_and_respects_file_priority() {
    use lichtung_plot::{errors::OperationEffect, Error};
    use std::io::{self, Write};

    struct ShortWriter(Vec<u8>);
    impl Write for ShortWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let count = (7 - self.0.len()).min(bytes.len());
            if count == 0 {
                return Err(io::Error::from_raw_os_error(28));
            }
            self.0.extend_from_slice(&bytes[..count]);
            Ok(count)
        }
        fn flush(&mut self) -> io::Result<()> {
            panic!("the native run must not flush the caller")
        }
    }

    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("data.csv"), "x,y\n1,2\n2,3\n").unwrap();
    let mut recipe = write_recipe(
        folder.path(),
        r#"
recipe_version="0.4.0"
[bindings]
path="data.csv"
[plot]
kind="line"
input.xy={x="x",y="y"}
[output]
action="layout"
"#,
    );
    let mut short = ShortWriter(Vec::new());
    let Error::Operation(failure) = recipe
        .run_with(RunOptions::default().layout_writer(&mut short))
        .unwrap_err()
    else {
        panic!("expected a stream prefix effect")
    };
    assert_eq!(
        *failure.effect(),
        OperationEffect::StreamPrefix {
            confirmed_bytes: 7,
            may_have_more: false
        }
    );
    assert!(matches!(failure.cause(), Error::Io(error) if error.raw_os_error() == Some(28)));
    let mut bytes = Vec::new();
    let RunResult::Layout(report) = recipe
        .run_with(RunOptions::default().layout_writer(&mut bytes))
        .unwrap()
    else {
        panic!("native report")
    };
    assert_eq!(bytes, (report.to_json().unwrap() + "\n").as_bytes());
    assert_eq!(short.0, bytes[..7]);
    let file = folder.path().join("layout.json");
    recipe
        .set_output(OutputDeclaration::layout(Some(file.clone())))
        .unwrap();
    recipe
        .run_with(RunOptions::default().layout_writer(&mut short))
        .unwrap();
    assert_eq!(std::fs::read(file).unwrap(), bytes);
    assert_eq!(short.0, bytes[..7]);
}

#[test]
fn published_device_and_region_declarations_are_admitted_before_inputs() {
    let folder = tempfile::tempdir().unwrap();
    let prefix = r#"
recipe_version="0.4.0"
[bindings.obs]
path="missing.csv"
[plot]
kind="line"
input.xy={binding="obs",x="day",y="rain"}
[output]
"#;
    for (output, reason) in [
        ("action='pages'", "expected one of"),
        (
            "action='image'\n[output.image_options]\ndevice='pdf'",
            "expected one of",
        ),
        (
            "[output.image_options]\ndevice='png'\ndpi=300\nscale=2",
            "mutually exclusive",
        ),
        (
            "[output.image_options]\ndevice='svg'\nscale=1",
            "require Format::png",
        ),
        ("[output.image_options]\nregion=[0,0,40,20]", "table"),
        (
            "[output.image_options]\nregion={kind='full',include=[{role='viewport'}]}",
            "tight region",
        ),
        (
            "[output.image_options]\nregion={kind='tight',pad=0}\npad=2",
            "specified twice",
        ),
        (
            "[output.image_options]\nregion='tight'\npad={em=1}",
            "absolute CSS-pixel",
        ),
    ] {
        let path = folder.path().join("invalid.toml");
        std::fs::write(&path, format!("{prefix}\n{output}\n")).unwrap();
        let error = Recipe::read(path).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}; expected {reason}");
    }
}
