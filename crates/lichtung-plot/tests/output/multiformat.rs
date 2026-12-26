use super::*;

#[test]
fn repeated_plot_exports_rerender_but_output_copies_retry_without_callbacks() {
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };
    let directory = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let fail = Arc::new(AtomicBool::new(false));
    let callback_calls = calls.clone();
    let callback_fail = fail.clone();
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [3., 1., 2.]),
    )
    .size(800, 600)
    .x_tick_generation(lichtung_plot::coordinates::TickGeneration::function(
        move |_| {
            callback_calls.fetch_add(1, Ordering::SeqCst);
            if callback_fail.load(Ordering::SeqCst) {
                return Err(lichtung_plot::Error::Data("caller failure".into()));
            }
            Ok(lichtung_plot::coordinates::TickPositions::Data(vec![
                1., 2., 3.,
            ]))
        },
    ));
    let first = directory.path().join("first.svg");
    let output = plot.svg_preserve_text(&first).unwrap();
    assert!(std::fs::read_to_string(&first).unwrap().contains("<text"));
    let materialized = calls.load(Ordering::SeqCst);
    assert!(materialized > 0);
    let shared = output.clone();
    fail.store(true, Ordering::SeqCst);
    assert!(output
        .svg_preserve_text(directory.path().join("missing/failed.svg"))
        .is_err());
    shared
        .svg_preserve_text(directory.path().join("replay.svg"))
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), materialized);
    assert_eq!(
        std::fs::read(&first).unwrap(),
        std::fs::read(directory.path().join("replay.svg")).unwrap()
    );

    assert!(plot
        .svg_preserve_text(directory.path().join("callback-error.svg"))
        .is_err());
    let after_error = calls.load(Ordering::SeqCst);
    assert!(after_error > materialized);
    fail.store(false, Ordering::SeqCst);
    let edited = plot.clone().title("Later configuration");
    let updated = edited.render().unwrap();
    let after_edit = calls.load(Ordering::SeqCst);
    assert!(after_edit > after_error);
    let svg = lichtung_plot::output::Format::svg().preserve_text(true);
    let changed = updated.encode(svg.clone()).unwrap();
    assert!(std::str::from_utf8(&changed)
        .unwrap()
        .contains("Later configuration"));
    let replay = output.encode(svg).unwrap();
    assert_eq!(replay.as_ref(), std::fs::read(first).unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), after_edit);
}
