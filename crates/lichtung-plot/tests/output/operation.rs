use std::{
    fs,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use lichtung_plot::{
    coordinates::{TickGeneration, TickPositions},
    errors::{BudgetResource, DiagnosticKind, OperationPhase},
    operation::{CancelToken, OperationOptions},
    stats::distribution::{kde, kde_with_operation},
    Canvas, Error, NumericValues, Output, Plot,
};

fn plot() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 1., 3.]),
    )
    .size(800, 600)
}

#[test]
fn budget_and_cancellation_are_owned_by_the_current_call() {
    fn shared<T: Send + Sync>() {}
    shared::<CancelToken>();
    shared::<OperationOptions>();
    shared::<Output>();
    shared::<Canvas>();
    shared::<Plot<lichtung_plot::kind::Scatter>>();

    let token = CancelToken::new();
    let cancelled = OperationOptions::default().cancellation(token.clone());
    token.cancel();
    assert!(token.is_cancelled());
    assert!(matches!(
        plot().preflight_with_operation(&cancelled),
        Err(Error::Cancelled)
    ));

    let samples = [0., 1., 2., 3., 4.];
    let grid = [0., 2., 4.];
    let reference = kde(&samples, &grid).unwrap();
    // Two bandwidth passes, one finite-value validation pass and three
    // evaluations of the five-point Gaussian kernel.
    let needed = 5 + 5 + 8 + 15;
    let insufficient = OperationOptions::default().work_limit(needed - 1);
    let Err(Error::Data(diagnostic)) = kde_with_operation(&samples, &grid, &insufficient) else {
        panic!("expected a scientific work-budget refusal");
    };
    assert!(matches!(diagnostic.kind(), DiagnosticKind::BudgetExceeded {
        resource: BudgetResource::Work, required, limit,
    } if *required == u128::from(needed) && *limit == u128::from(needed - 1)));
    let exact = insufficient.work_limit(needed).memory_limit_bytes(24);
    assert_eq!(
        kde_with_operation(&samples, &grid, &exact).unwrap(),
        reference
    );
    let Err(Error::Data(diagnostic)) =
        kde_with_operation(&samples, &grid, &exact.memory_limit_bytes(23))
    else {
        panic!("expected scientific storage admission refusal");
    };
    assert!(matches!(
        diagnostic.kind(),
        DiagnosticKind::BudgetExceeded {
            resource: BudgetResource::MemoryBytes,
            required: 24,
            limit: 23,
        }
    ));

    let figure = plot();
    let refused = figure.render_with_operation(&OperationOptions::default().memory_limit_bytes(1));
    let Err(Error::Render(diagnostic)) = refused else {
        panic!("expected native preparation storage admission");
    };
    assert!(matches!(diagnostic.kind(), DiagnosticKind::BudgetExceeded {
        resource: BudgetResource::MemoryBytes, required, limit: 1,
    } if *required > 1));
    let directory = tempfile::tempdir().unwrap();
    let baseline = directory.path().join("baseline.svg");
    figure.svg_preserve_text(&baseline).unwrap();
    let sufficient = OperationOptions::default()
        .memory_limit_bytes(128 * 1024 * 1024)
        .work_limit(10_000_000);
    let bounded = directory.path().join("bounded.svg");
    figure
        .svg_preserve_text_with_operation(&bounded, &sufficient)
        .unwrap();
    assert_eq!(fs::read(baseline).unwrap(), fs::read(bounded).unwrap());
}

#[test]
fn cancellation_from_another_thread_stops_after_one_reached_callback() {
    let token = CancelToken::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let first = Arc::new(AtomicBool::new(true));
    let (entered_tx, entered_rx) = mpsc::sync_channel(0);
    let (release_tx, release_rx) = mpsc::sync_channel(0);
    let release = std::sync::Mutex::new(release_rx);

    let figure = plot().x_tick_generation(TickGeneration::function({
        let calls = Arc::clone(&calls);
        move |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            if first.swap(false, Ordering::SeqCst) {
                entered_tx.send(()).unwrap();
                release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap();
            }
            Ok(TickPositions::Data(vec![1., 2., 3.]))
        }
    }));
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cancelled.svg");
    fs::write(&path, "previous").unwrap();
    let options = OperationOptions::default().cancellation(token.clone());

    std::thread::scope(|threads| {
        let worker = threads.spawn(|| figure.svg_preserve_text_with_operation(&path, &options));
        entered_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        token.cancel();
        release_tx.send(()).unwrap();
        assert!(matches!(worker.join().unwrap(), Err(Error::Cancelled)));
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(fs::read(&path).unwrap(), b"previous");

    // The old cancelled token stays cancelled; the same declaration can render
    // again under a new request.
    figure.svg_preserve_text(&path).unwrap();
    assert!(fs::read_to_string(&path).unwrap().starts_with("<svg"));
    assert!(token.is_cancelled());
}

#[test]
fn frozen_publication_checks_cancellation_at_install_and_retries() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("result.svg");
    fs::write(&path, "previous").unwrap();
    let figure = plot()
        .point_alpha(lichtung_plot::scales::AlphaEncoding::fixed(1.0).unwrap())
        .unwrap();
    let output = figure.render().unwrap();

    let token = CancelToken::new();
    let at_install = Arc::new(AtomicBool::new(false));
    let options = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check({
            let token = token.clone();
            let at_install = Arc::clone(&at_install);
            let directory = directory.path().to_path_buf();
            let path = path.clone();
            move |phase| {
                if phase == OperationPhase::Install {
                    assert_eq!(fs::read(&path).unwrap(), b"previous");
                    assert!(fs::read_dir(&directory).unwrap().any(|entry| {
                        entry
                            .unwrap()
                            .file_name()
                            .as_encoded_bytes()
                            .starts_with(b".lichtung-tmp-")
                    }));
                    at_install.store(true, Ordering::SeqCst);
                    token.cancel();
                }
                Ok(())
            }
        });
    assert!(matches!(
        output.svg_with_operation(&path, &options),
        Err(Error::Cancelled)
    ));
    assert!(at_install.load(Ordering::SeqCst));
    assert_eq!(fs::read(&path).unwrap(), b"previous");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

    // A budget refusal on first outline derivation must not be cached on the
    // frozen output. Re-use a fresh scene to exercise that path.
    let fresh = figure.render().unwrap();
    let refused =
        fresh.svg_with_operation(&path, &OperationOptions::default().memory_limit_bytes(1));
    assert!(matches!(refused, Err(Error::Render(_))));
    assert_eq!(fs::read(&path).unwrap(), b"previous");
    fresh.svg(&path).unwrap();
    let first = fs::read(&path).unwrap();
    output.svg(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), first);

    // With the outline already retained and opaque paints, the target RGBA
    // buffer is the first charged PNG allocation. Refusal precedes staging.
    let png = directory.path().join("result.png");
    let raw = 800 * 600 * 4;
    let refused = fresh.png_preview_with_operation(
        &png,
        &OperationOptions::default().memory_limit_bytes(raw - 1),
    );
    let Err(Error::Render(diagnostic)) = refused else {
        panic!("expected a PNG storage admission failure");
    };
    assert!(matches!(diagnostic.kind(), DiagnosticKind::BudgetExceeded {
        resource: BudgetResource::MemoryBytes, required, limit,
    } if *required == u128::from(raw) && *limit == u128::from(raw - 1)));
    assert!(!png.exists());
    fresh.png_preview(&png).unwrap();
    assert!(fs::read(&png).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
}
