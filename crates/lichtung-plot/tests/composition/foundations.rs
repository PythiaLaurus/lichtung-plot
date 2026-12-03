use super::*;
use lichtung_plot::text::{FontFamily, FontStack};

fn themed_surface(root: lichtung_plot::Color, panel: lichtung_plot::Color) -> Theme {
    Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(root, panel).unwrap())
        .build()
        .unwrap()
}

fn context_plot() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 2.]),
    )
}

#[test]
fn construction_defaults_are_captured_and_parent_theme_has_precedence() {
    use lichtung_plot::Color;

    let paper = themed_surface(Color::rgb(222, 233, 244), Color::rgb(212, 223, 234));
    let detail = themed_surface(Color::rgb(211, 234, 222), Color::rgb(201, 224, 212));
    let explicit = themed_surface(Color::rgb(244, 222, 233), Color::rgb(234, 212, 223));
    let outside = context_plot();
    let (child, canvas) = paper.with_context(|| {
        let captured = context_plot();
        let other = context_plot();
        assert!(std::ptr::eq(
            captured.get_default_theme().unwrap(),
            other.get_default_theme().unwrap(),
        ));
        let child = detail.with_context(context_plot);
        let canvas = Canvas::grid(1, 2)
            .unwrap()
            .panel(0, 0, child.clone())
            .unwrap()
            .panel(0, 1, child.clone().theme(explicit.clone()))
            .unwrap();
        assert_eq!(canvas.get_default_theme(), Some(&paper));
        assert_eq!(captured.get_default_theme(), Some(&paper));
        (child, canvas)
    });
    assert!(outside.get_default_theme().is_none());
    assert!(context_plot().get_default_theme().is_none());
    assert!(child.get_theme().is_none());
    assert_eq!(child.get_default_theme(), Some(&detail));
    assert!(canvas.get_theme().is_none());

    let svg = explicit
        .with_context(|| render_canvas(&canvas, "captured-context"))
        .unwrap();
    assert!(svg.contains("#DEE9F4") && svg.contains("#D4DFEA"));
    assert!(svg.contains("#EAD4DF"));
    assert!(!svg.contains("#C9E0D4") && !svg.contains("#F4DEE9"));
    let svg = render_svg(&child, "standalone-context").unwrap();
    assert!(svg.contains("#D3EADE") && svg.contains("#C9E0D4"));
    let cleared = child.clone().theme(explicit.clone()).theme(None);
    assert_eq!(cleared.get_default_theme(), Some(&detail));
    assert!(cleared.get_theme().is_none());
    assert_eq!(render_svg(cleared, "cleared-context").unwrap(), svg);
    assert!(child
        .clone()
        .default_theme(None)
        .get_default_theme()
        .is_none());
    let publication = Canvas::grid(1, 1).unwrap().panel(0, 0, child).unwrap();
    assert!(!render_canvas(publication, "publication-parent")
        .unwrap()
        .contains("#C9E0D4"));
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
fn active_custom_font_roles_are_required_while_unused_preferences_are_not() {
    let base = Theme::publication();
    let title = base
        .typography()
        .get_root()
        .get_title()
        .clone()
        .stack(
            FontStack::new([FontFamily::named("Unavailable public heading role").unwrap()])
                .unwrap(),
        )
        .unwrap();
    let root = base.typography().get_root().clone().title(title).unwrap();
    let typography = base.typography().clone().root(root).unwrap();
    let theme = base.customize().typography(typography).build().unwrap();
    let plot = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [2.0, 1.0]),
    )
    .theme(theme);
    plot.preflight().unwrap();
    let error = plot
        .title("This role is now consumed")
        .preflight()
        .unwrap_err();
    assert!(matches!(error, lichtung_plot::Error::Render(_)), "{error}");
    assert!(
        error.to_string().contains("font candidate list is empty"),
        "{error}"
    );
}
