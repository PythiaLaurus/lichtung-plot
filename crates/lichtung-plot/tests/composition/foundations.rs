use super::*;

fn context_plot() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 2.]),
    )
}

#[test]
fn native_theme_scope_restores_on_unwind_and_is_thread_local() {
    let a = Theme::nature();
    let b = Theme::science();
    let barrier = std::sync::Barrier::new(2);
    let (left, right) = std::thread::scope(|scope| {
        let left = scope.spawn(|| {
            a.with_context(|| {
                barrier.wait();
                context_plot()
            })
        });
        let right = scope.spawn(|| {
            b.with_context(|| {
                barrier.wait();
                context_plot()
            })
        });
        (left.join().unwrap(), right.join().unwrap())
    });
    assert_eq!(left.get_default_theme(), Some(&a));
    assert_eq!(right.get_default_theme(), Some(&b));
    std::thread::scope(|scope| {
        let left = scope.spawn(|| left.render().unwrap());
        let right = scope.spawn(|| right.render().unwrap());
        left.join().unwrap();
        right.join().unwrap();
    });
    a.with_context(|| {
        let caught = std::panic::catch_unwind(|| b.with_context(|| panic!("scope unwind")));
        assert!(caught.is_err());
        assert_eq!(context_plot().get_default_theme(), Some(&a));
        assert!(std::thread::spawn(context_plot)
            .join()
            .unwrap()
            .get_default_theme()
            .is_none());
    });
    assert!(context_plot().get_default_theme().is_none());
}

#[test]
fn shared_legend_draws_one_explicit_frame_on_a_frameless_theme() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        guides::CanvasLegendPolicy,
        layout::RelativeSpacing,
        theme::{LegendFrameTheme, OutlineTheme},
        Color,
    };

    let publication = Theme::publication();
    assert!(publication.legend().get_frame().is_none());
    let frame = LegendFrameTheme::new(
        Color::rgb(231, 241, 251),
        Some(OutlineTheme::new(Color::rgb(13, 17, 19), 1.0)?),
        RelativeSpacing::ratio(2, 11)?,
    )?;
    let framed = publication
        .customize()
        .legend(publication.legend().clone().frame(Some(frame))?)
        .build()?;
    let plot = context_plot().hue(CategoryValues::new("treatment", ["Control", "Treated"])?);
    let page = Canvas::grid(1, 2)?
        .size(1600, 700)
        .panel(0, 0, &plot)?
        .panel(0, 1, plot)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .theme(framed);
    let unframed = render_canvas(page.clone().theme(Theme::publication()), "shared-plain")?;
    assert!(!unframed.contains("#E7F1FB") && !unframed.contains("#0D1113"));
    let svg = render_canvas(page, "shared-frame")?;
    assert_eq!(svg.matches("fill=\"#E7F1FB\"").count(), 1);
    assert_eq!(svg.matches("stroke=\"#0D1113\"").count(), 1);
    Ok(())
}
