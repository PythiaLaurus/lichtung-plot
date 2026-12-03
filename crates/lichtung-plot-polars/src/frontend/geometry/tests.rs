use polars_core::prelude::*;

use crate::{kind, scales::AlphaValues, AdapterError, Plot, Raincloud};

fn render<K: kind::Marker>(plot: &Plot<K>, case: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "lichtung-polars-geometry-{}-{case}.svg",
        std::process::id()
    ));
    plot.svg_preserve_text(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    text
}

fn enum_column(name: &str, values: &[&str], levels: &[&str]) -> Column {
    Series::new(name.into(), values)
        .strict_cast(&DataType::from_frozen_categories(
            FrozenCategories::new(levels.iter().copied()).unwrap(),
        ))
        .unwrap()
        .into_column()
}

#[test]
fn raincloud_geometry_decodes_independent_keys_and_keeps_original_point_alpha_scope() {
    let summary = DataFrame::new_infer_height(vec![
        enum_column("group", &["a", "b"], &["a", "unused", "b"]),
        Column::new("hue".into(), ["one"; 2]),
        Column::new("q1".into(), [-1.; 2]),
        Column::new("median".into(), [0.; 2]),
        Column::new("q3".into(), [1.; 2]),
    ])
    .unwrap();
    let density = DataFrame::new_infer_height(vec![
        enum_column("group", &["b", "a", "b", "a"], &["b", "a"]),
        Column::new("hue".into(), ["one"; 4]),
        Column::new("y".into(), [-2., -2., 2., 2.]),
        Column::new("width".into(), [0.5; 4]),
    ])
    .unwrap();
    let points = DataFrame::new_infer_height(vec![
        enum_column("group", &["b", "a", "b"], &["unused", "b", "a"]),
        Column::new("hue".into(), ["one"; 3]),
        Column::new("y".into(), [0., 0.5, 1.]),
        Column::new("strip".into(), [0.25, 0.5, 0.75]),
    ])
    .unwrap();
    let adapted = Raincloud::geometry_with_hue_from_data(
        &summary,
        Some(&density),
        Some(&points),
        "group",
        "hue",
        "q1",
        "median",
        "q3",
        "group",
        "hue",
        "y",
        "width",
        "group",
        "hue",
        "y",
        "strip",
        "category",
        "value",
        "cohort",
    )
    .unwrap();
    drop(density);
    drop(points);
    let adapted = adapted
        .point_alpha_linear(
            &Series::new("confidence".into(), [0., 230., 128.]),
            (0., 255.),
            (0.0, 1.0),
        )
        .unwrap();
    assert!(matches!(
        adapted
            .clone()
            .point_alpha_linear("q1", (0., 255.), (0.0, 1.0)),
        Err(AdapterError::Length {
            expected: 3,
            actual: 2,
            ..
        })
    ));
    assert!(matches!(
        adapted
            .clone()
            .point_alpha_linear("y", (0., 255.), (0.0, 1.0)),
        Err(AdapterError::Lookup { .. })
    ));
    let adapted = adapted
        .line_alpha_keyed_map(
            [("category", "group"), ("cohort", "hue")],
            &Series::new("quality".into(), [0.25, 0.75]),
            |values| AlphaValues::linear(values, (0., 1.), (80.0 / 255.0, 240.0 / 255.0)),
        )
        .unwrap()
        .fill_alpha(180.0 / 255.0)
        .unwrap();
    assert_hue_title_forwarding(&adapted);
    let native: Plot<kind::Raincloud> = adapted.labels(crate::formatting::Labels::raw()).into();
    drop(summary);
    native.preflight().unwrap();
    let svg = render(&native, "independent-keys");
    assert!(svg.contains("category") && svg.contains("value") && svg.contains("cohort"));
}

fn assert_hue_title_forwarding(adapted: &Raincloud<'_>) {
    let style = crate::Theme::publication()
        .typography()
        .get_guides()
        .get_legend_title()
        .clone()
        .color(crate::Color::rgb(32, 81, 130))
        .unwrap();
    let layout =
        crate::text::TextLayout::default().fit(crate::text::TextFit::range(9., 9.).unwrap());
    let title = crate::Text::new("Custom cohort")
        .style(style.clone())
        .layout(layout.clone());
    let with_title = adapted.clone().hue_label(title);
    with_title.preflight().unwrap();
    let reference: Plot<kind::Raincloud> = adapted.clone().into();
    let cleared_style: Plot<kind::Raincloud> = with_title.clone().clear_hue_label_style().into();
    let cleared_layout: Plot<kind::Raincloud> = with_title.clear_hue_label_layout().into();
    let expected_style = reference
        .clone()
        .hue_label(crate::Text::new("Custom cohort").layout(layout));
    let expected_layout = reference.hue_label(crate::Text::new("Custom cohort").style(style));
    assert_eq!(
        render(&cleared_style, "cleared-style"),
        render(&expected_style, "expected-style")
    );
    assert_eq!(
        render(&cleared_layout, "cleared-layout"),
        render(&expected_layout, "expected-layout")
    );
}
