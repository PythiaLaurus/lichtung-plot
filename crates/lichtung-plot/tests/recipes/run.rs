use lichtung_plot::{
    composition::ImageAsset,
    layout::{Insets, Length, Rect, RectRef},
    operation::{CancelToken, OperationOptions},
    output::{ExportRegion, Format, PngSizing, PublicationSpec},
    recipe::{
        Bindings, OutputDeclaration, PublicationOccurrence, Recipe, RunAction, RunOptions,
        RunResult,
    },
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
recipe_version="0.7.0"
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
recipe_version="0.7.0"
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

    // A flat base accepts local ink, but cannot resolve a named scientific target.
    let invalid = write_recipe(
        folder.path(),
        r#"
recipe_version="0.7.0"
[base]
asset="base.svg"
[[placements]]
asset="base.svg"
at=[0,0]
[[placements]]
asset="base.svg"
at={project=[10,5],panel="survey"}
[output]
action="image"
image="figure.png"
"#,
    );
    let error = invalid.run().unwrap_err();
    let diagnostic = error.diagnostic().unwrap();
    assert_eq!(
        diagnostic.context().panel(),
        Some(&lichtung_plot::layout::PanelPath::from("survey"))
    );
    assert!(
        diagnostic.message().contains("placement 1") && diagnostic.message().contains("survey")
    );
    assert_eq!(
        std::fs::read(folder.path().join("figure.png")).unwrap(),
        bytes
    );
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
recipe_version="0.7.0"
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
    let spec = PublicationSpec::custom(89.)
        .unwrap()
        .raster_width_px(70)
        .unwrap();
    let token = CancelToken::new();
    let interrupted = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |phase| {
            if phase == lichtung_plot::errors::OperationPhase::Write {
                token.cancel();
            }
            Ok(())
        });
    assert!(matches!(
        recipe.publication_reports(spec, &Bindings::new(), &interrupted),
        Err(lichtung_plot::Error::Cancelled)
    ));
    let reports = recipe
        .publication_reports(spec, &Bindings::new(), &OperationOptions::default())
        .unwrap();
    assert_eq!(reports[0].0, PublicationOccurrence::Image);
    assert_eq!(reports[0].1.sample_height_px(), Some(50));
    assert!(!original.join("layout.json").exists());
    assert!(!original.join("figure.svg").exists());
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
recipe_version="0.7.0"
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
fn pages_report_selects_one_occurrence_and_publication_requires_the_whole_book() {
    use lichtung_plot::recipe::{LayoutTarget, RecipeDocument};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    std::fs::write(path.join("first.csv"), "day,rain\n1,10\n2,15\n3,9\n").unwrap();
    let mut recipe = write_recipe(
        path,
        r#"
recipe_version="0.7.0"
[bindings]
first={path="first.csv"}
second={path="second.csv"}
[definitions.trend.plot]
kind="line"
input.xy={binding="first",x="day",y="rain"}
[pages]
items=[
  {name="1",use="trend"},
  {name="detail",use="trend",binding_map={first="second"}},
  {use="trend"},
]
[[pages.bookmarks]]
page=2
title="Again"
[output]
action="pages"
pages="report.pdf"
layout_target={page="1"}
pages_options={device="pdf",metadata={title="Weather"}}
"#,
    );
    let layout = || RunOptions::default().action(RunAction::Layout);
    let RunResult::Layout(first) = recipe.run_with(layout()).unwrap() else {
        panic!("expected layout")
    };
    assert!(recipe
        .run_with(layout().layout_target(LayoutTarget::page(1usize)))
        .is_err());
    let RunResult::Layout(last) = recipe
        .run_with(layout().layout_target(LayoutTarget::page(2usize)))
        .unwrap()
    else {
        panic!("expected layout")
    };
    assert_eq!(first.to_json().unwrap(), last.to_json().unwrap());
    assert!(recipe.run().is_err());
    assert!(!path.join("report.pdf").exists());
    std::fs::write(path.join("second.csv"), "day,rain\n1,29\n2,7\n3,12\n").unwrap();
    let RecipeDocument::Pages(book) = recipe.build_document().unwrap() else {
        panic!("expected book")
    };
    let spec = PublicationSpec::science(1).unwrap().without_sampling();
    let reports = recipe
        .publication_reports(spec, &Bindings::new(), &OperationOptions::default())
        .unwrap();
    assert_eq!(reports.len(), 3);
    for (index, name) in [Some("1"), Some("detail"), None].into_iter().enumerate() {
        assert_eq!(
            reports[index].0,
            PublicationOccurrence::Page {
                index,
                name: name.map(str::to_owned)
            }
        );
    }
    assert_eq!(reports[0].1, reports[2].1);
    assert!(!path.join("report.pdf").exists());
    let destination = path.join("draft.tif");
    assert!(matches!(
        recipe
            .run_with(RunOptions::default().output(&destination))
            .unwrap(),
        RunResult::Written
    ));
    let bytes = std::fs::read(path.join("draft.tif.pdf")).unwrap();
    let metadata = lichtung_plot::output::DocumentMetadata {
        title: Some("Weather".into()),
        ..Default::default()
    };
    assert_eq!(
        bytes,
        book.encode(Format::pdf().metadata(metadata))
            .unwrap()
            .as_ref()
    );
    assert!(!destination.exists());
    recipe
        .set_output(OutputDeclaration::pages(&destination, Format::tiff()))
        .unwrap();
    assert!(recipe.run().unwrap_err().to_string().contains("bookmarks"));
    assert!(!destination.exists());
    assert!(recipe
        .set_output(OutputDeclaration::pages(&destination, Format::png()))
        .is_err());
    let RunResult::Layout(same) = recipe.run_with(layout()).unwrap() else {
        panic!("expected layout")
    };
    assert_eq!(first.to_json().unwrap(), same.to_json().unwrap());
}

#[test]
fn frame_layout_uses_the_prepared_shared_domains_and_only_their_dependencies() {
    use lichtung_plot::output::ApngOptions;
    use lichtung_plot::recipe::{LayoutTarget, RecipeDocument};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let input = r#"
recipe_version="0.7.0"
[bindings]
jan={path="jan.csv"}
feb={path="feb.csv"}
[definitions.trend.plot]
kind="line"
input.xy={binding="jan",x="day",y="rain"}
[frames]
domains="shared"
layout="fixed"
transition="cut"
items=[
  {name="1",use="trend",duration="0.20s"},
  {name="second",use="trend",binding_map={jan="feb"},duration="0.35s"},
]
[output]
action="animation"
animation="days.png"
layout_target={frame="1"}
animation_options={device="apng",loop_count=3}
"#;
    std::fs::write(path.join("jan.csv"), "day,rain\n1,2\n2,3\n3,4\n").unwrap();
    let recipe = write_recipe(path, input);
    let layout = || RunOptions::default().action(RunAction::Layout);
    assert!(recipe.run_with(layout()).is_err());
    let independent = write_recipe(
        path,
        &input
            .replace("shared", "per_frame")
            .replace("fixed", "per_frame"),
    );
    let RunResult::Layout(_) = independent.run_with(layout()).unwrap() else {
        panic!("expected first layout")
    };
    assert!(independent
        .run_with(layout().layout_target(LayoutTarget::frame(1usize)))
        .is_err());
    assert!(independent
        .run_with(layout().layout_target(LayoutTarget::page("1")))
        .is_err());
    std::fs::write(
        path.join("feb.csv"),
        "day,rain\n1,29000\n2,70000\n3,12000\n",
    )
    .unwrap();
    let RecipeDocument::Frames(frames) = recipe.build_document().unwrap() else {
        panic!("expected configured frames")
    };
    let frozen = frames.render().unwrap();
    compare_frame_reports(&recipe, &frozen);
    assert!(!path.join("days.png").exists());
    let RunResult::Layout(first) = recipe.run_with(layout()).unwrap() else {
        panic!("expected shared layout")
    };
    assert_eq!(&first, frozen[0].output().layout_report().unwrap());
    let dest = path.join("proof.gif");
    assert!(matches!(
        recipe
            .run_with(RunOptions::default().output(&dest))
            .unwrap(),
        RunResult::Written
    ));
    assert!(!dest.exists());
    assert_eq!(
        std::fs::read(path.join("proof.gif.apng")).unwrap(),
        frames
            .encode(ApngOptions::default().loop_count(3))
            .unwrap()
            .as_ref()
    );
}

fn compare_frame_reports(recipe: &Recipe, frames: &[lichtung_plot::animation::TimedOutput]) {
    let spec = PublicationSpec::custom(89.)
        .unwrap()
        .raster_width_px(64)
        .unwrap();
    let reports = recipe
        .publication_reports(spec, &Bindings::new(), &OperationOptions::default())
        .unwrap();
    assert_eq!(reports.len(), frames.len());
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(
            reports[index].0,
            PublicationOccurrence::Frame {
                index,
                name: Some(["1", "second"][index].into()),
                duration: frame.duration()
            }
        );
        assert_eq!(
            reports[index].1,
            frame.output().publication_report(spec).unwrap()
        );
    }
    let too_large = spec.raster_width_px(32769).unwrap();
    let err = recipe
        .publication_reports(too_large, &Bindings::new(), &OperationOptions::default())
        .unwrap_err();
    assert!(err.to_string().contains("frame index 0"), "{err}");
}
