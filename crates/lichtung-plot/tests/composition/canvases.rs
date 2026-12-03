use super::*;

#[test]
fn canvas_region_overwrite_frees_partial_owners_and_renders_only_replacement_anchors() {
    let plot = |title| {
        Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [1., 2.]),
        )
        .title(title)
    };
    let canvas = Canvas::grid(2, 3)
        .unwrap()
        .panel_span(0, 0, 2, 2, plot("Removed A"))
        .unwrap()
        .text_panel(
            0,
            2,
            lichtung_plot::layout::TextPanel::new("Removed B", "Body").unwrap(),
        )
        .unwrap()
        .panel(1, 2, plot("Removed C"))
        .unwrap()
        .set_panel(1, 1, plot("Removed X"))
        .unwrap()
        // (0,0) lies outside X's footprint but was freed with the whole A owner.
        .panel(0, 0, plot("Edge neighbor"))
        .unwrap()
        .set_panel_span(0, 1, 2, 2, plot("Joined replacement"))
        .unwrap();
    let svg = render_canvas(canvas, "region-overwrite").unwrap();
    for removed in ["Removed A", "Removed B", "Removed C", "Removed X"] {
        assert!(!svg.contains(removed));
    }
    assert_eq!(svg.matches(">Edge neighbor</text>").count(), 1);
    assert_eq!(svg.matches(">Joined replacement</text>").count(), 1);
    assert_unique_svg_ids(&svg);
}

#[test]
fn beeswarm_color_sources_share_only_actual_numeric_domains() {
    use lichtung_plot::{guides::CanvasLegendPolicy, scales::AccentPalette, Color};

    let category = CategoryValues::new("category", ["A", "A", "B"]).unwrap();
    let value = NumericValues::new("value", [0., 1., 2.]);
    let base = Theme::publication();
    let marks = base
        .marks()
        .clone()
        .accents(AccentPalette::new([OpaqueColor::rgb(21, 97, 149)]).unwrap())
        .unwrap();
    let theme = base.customize().marks(marks).build().unwrap();
    let plain = Plot::beeswarm(category.clone(), value.clone()).theme(theme);
    let fixed = Plot::beeswarm_colored(
        category.clone(),
        value.clone(),
        Color::hex("#1D457980").unwrap(),
    );
    let mapped = Plot::beeswarm_colored(
        category,
        value,
        NumericValues::new("signal", [0., 50., 100.]),
    )
    .color_label("Measured signal");

    let plain_svg = render_svg(&plain, "beeswarm-theme").unwrap();
    let fixed_svg = render_svg(&fixed, "beeswarm-fixed").unwrap();
    let mapped_svg = render_svg(&mapped, "beeswarm-mapped").unwrap();
    for svg in [&plain_svg, &fixed_svg, &mapped_svg] {
        assert_eq!(svg.matches("<circle ").count(), 3);
    }
    assert_eq!(plain_svg.matches("fill=\"#156195\"").count(), 3);
    assert_eq!(fixed_svg.matches("fill=\"#1D4579\"").count(), 3);
    assert!(fixed_svg.contains("fill-opacity=\"0.5019607843137255\""));
    assert!(!plain_svg.contains("<linearGradient"));
    assert!(!fixed_svg.contains("<linearGradient"));
    assert_eq!(mapped_svg.matches("<linearGradient").count(), 1);
    assert_eq!(mapped_svg.matches(">Measured signal</text>").count(), 1);
    assert!(plain
        .clone()
        .color_label("Absent color")
        .preflight()
        .is_err());

    let page = Canvas::grid(1, 3)
        .unwrap()
        .panel(0, 0, plain)
        .unwrap()
        .panel(0, 1, fixed)
        .unwrap()
        .legend_policy(CanvasLegendPolicy::Shared)
        .size(1800, 650);
    let unmapped = render_canvas(&page, "beeswarm-unmapped-shared").unwrap();
    assert_eq!(unmapped.matches("<circle ").count(), 6);
    assert!(!unmapped.contains("<linearGradient"));
    let svg = render_canvas(page.panel(0, 2, mapped).unwrap(), "beeswarm-mixed-shared").unwrap();
    assert_eq!(svg.matches("<circle ").count(), 9);
    assert_eq!(svg.matches("<linearGradient").count(), 1);
    assert_eq!(svg.matches(">Measured signal</text>").count(), 1);
    assert_eq!(svg.matches("fill=\"#156195\"").count(), 3);
    assert_eq!(svg.matches("fill=\"#1D4579\"").count(), 3);
}
