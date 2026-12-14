use super::*;

#[test]
fn hidden_shared_plots_validate_the_final_palette_domain_before_fonts() {
    let base = crate::Theme::publication();
    let scales = base
        .color_scales()
        .clone()
        .qualitative(QualitativePalette::fixed([OpaqueColor::rgb(13, 29, 47)]).unwrap())
        .unwrap();
    let theme = base
        .customize()
        .color_scales(scales)
        .font_stack(
            crate::text::FontStack::new([crate::text::FontFamily::named(
                "Absent shared palette preflight font",
            )
            .unwrap()])
            .unwrap(),
        )
        .unwrap()
        .build()
        .unwrap();
    let scatter = |key| {
        crate::Plot::scatter(
            crate::NumericValues::new("x", [1.0, 2.0]),
            crate::NumericValues::new("y", [2.0, 1.0]),
        )
        .hue(crate::CategoryValues::new("raw", [key, key]).unwrap())
        .legend(crate::guides::LegendPolicy::Hidden)
    };
    let canvas = crate::Canvas::grid(1, 2)
        .unwrap()
        .theme(theme)
        .panel(0, 0, scatter("A  B"))
        .unwrap()
        .panel(0, 1, scatter("A B"))
        .unwrap()
        .legend_policy(crate::guides::CanvasLegendPolicy::Shared);
    let discoveries = crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get);
    let error = canvas.preflight().unwrap_err();
    assert!(matches!(error, crate::Error::Data(_)), "{error}");
    assert!(
        error.to_string().contains("1 colors for 2 used identities"),
        "{error}"
    );
    assert_eq!(
        crate::font::canonical::FONT_DISCOVERY_CALLS.with(std::cell::Cell::get),
        discoveries,
    );
}
