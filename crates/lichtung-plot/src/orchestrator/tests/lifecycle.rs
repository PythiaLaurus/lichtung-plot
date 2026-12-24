use std::sync::atomic::Ordering;

use super::{
    BackendFailure, Plot, PlotKind, RecordingBackend, FINAL_PLOT_RENDER_CALLS, TEMP_FILE_COUNTER,
};
use crate::NumericValues;

#[test]
fn malformed_exact_tick_sources_fail_before_font_discovery_and_backend_begin() {
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .x_ticks(vec![
        crate::coordinates::AxisTick::new(1.0, ""),
        crate::coordinates::AxisTick::new(0.0, ""),
    ]);
    crate::font::canonical::FONT_DISCOVERY_CALLS.with(|calls| calls.set(0));
    let mut backend = RecordingBackend::default();
    let error = plot.render_with_backend(&mut backend).unwrap_err();
    assert!(
        matches!(&error, crate::Error::Data(message) if message.message().contains("strictly ascending")),
        "{error}"
    );
    assert_eq!(
        crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get),
        0
    );
    assert_eq!((backend.begins, backend.ends), (0, 0));
}

#[test]
fn png_reuses_the_outlined_scene_without_reopening_fonts() {
    use crate::font::canonical::{FONT_DISCOVERY_CALLS, FONT_OUTLINE_GLYPHS, FONT_SHAPE_CALLS};
    use crate::output::Format;
    use crate::scene::SCENE_CONSTRUCTION_CALLS;
    let counts = || {
        (
            FINAL_PLOT_RENDER_CALLS.get(),
            SCENE_CONSTRUCTION_CALLS.get(),
            FONT_DISCOVERY_CALLS.get(),
            FONT_SHAPE_CALLS.get(),
            FONT_OUTLINE_GLYPHS.with_borrow(Vec::len),
        )
    };
    let output = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0, 3.0]),
        NumericValues::new("y", [3.0, 1.0, 2.0]),
    )
    .size(320, 240)
    .title("Canonical scene")
    .render()
    .unwrap();
    let before = counts();
    output.encode(Format::svg()).unwrap();
    let outlined = counts();
    assert!(outlined.4 > before.4);
    assert_eq!(
        outlined,
        (before.0, before.1, before.2, before.3, outlined.4)
    );
    output.encode(Format::png()).unwrap();
    assert_eq!(counts(), outlined);
}

#[test]
fn invalid_plot_preflights_before_output_path_access() {
    let plot = Plot::scatter(
        crate::NumericValues::new("x", [1.0, 2.0]),
        crate::NumericValues::new("y", [1.0]),
    );
    let parent = std::env::temp_dir().join(format!(
        "lichtung-invalid-preflight-{}-{}",
        std::process::id(),
        TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let output = parent.join("missing").join("chart.svg");

    let error = plot.svg(&output).err().unwrap();

    assert!(error
        .to_string()
        .contains("plot value \"y\" has length 1, expected 2"));
    assert!(!parent.exists());
}

#[test]
fn scope_and_canvas_cleanup_errors_preserve_primary_context() {
    let plot = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0, 3.0, 4.0]),
        NumericValues::new("y", [1.0, 3.0, 2.0, 5.0]),
    );
    let mut backend = RecordingBackend {
        failures: vec![
            BackendFailure::Scatter,
            BackendFailure::ClipEnd,
            BackendFailure::End,
        ],
        ..RecordingBackend::default()
    };

    let error = plot
        .render_kind(PlotKind::Scatter, &mut backend)
        .unwrap_err()
        .to_string();

    assert!(error.contains("scatter draw failed"));
    assert!(error.contains("clip cleanup failed"));
    assert!(error.contains("canvas cleanup failed"));
    assert_eq!((backend.clip_ends, backend.ends), (1, 1));
}
