use polars_core::prelude::*;

use crate::{scales::AlphaValues, AdapterError, Raincloud};

#[test]
fn supplied_histogram_components_have_independent_lookup_and_dimensions() {
    use crate::{stats::HistogramStat, Histogram};
    let bins = polars_core::df!(
        "lo" => [0., 1., 3.], "hi" => [1., 3., 4.], "h" => [0.25; 3], "d" => [0.1; 3]
    )
    .unwrap();
    let curve = polars_core::df!(
        "x" => [0., 1., 2., 3., 4.], "density" => [0.1, 0.2, 0.4, 0.2, 0.1]
    )
    .unwrap();
    let obs = polars_core::df!(
        "residual" => [0.5, 3.5], "base" => [0., 0.], "top" => [0.05, 0.05]
    )
    .unwrap();
    let bins_only =
        Histogram::geometry_from_data(&bins, "lo", "hi", "h", HistogramStat::Density).unwrap();
    assert_eq!(
        bins_only.get_geometry().unwrap().get_height_dimension(),
        "h"
    );
    assert!(matches!(
        bins_only.clone().kde_from_data(&curve, "x", "d"),
        Err(AdapterError::Lookup { .. })
    ));
    assert!(bins_only.clone().kde("lo", "d").is_err());
    let plot = bins_only
        .kde_from_data(&curve, "x", "density")
        .unwrap()
        .rug_from_data(&obs, "residual", "base", "top")
        .unwrap();
    drop(curve);
    drop(obs);
    let (plot, _) = plot.into_parts();
    drop(bins);
    let geometry = plot.get_geometry().unwrap();
    let bin_values = geometry.get_bins();
    let bin_source = bin_values.bin_lower().get_source().reference();
    assert_eq!(bin_source, bin_values.bin_upper().get_source().reference());
    assert_eq!(bin_source, bin_values.bin_height().get_source().reference());
    assert_eq!(
        bin_values.bin_height().get_source().selected_indices(),
        Some(&[2][..])
    );
    assert_eq!(
        bin_values.bin_height().field_key(),
        Some(&crate::data::RawKey::from("h"))
    );
    let (curve_x, curve_density) = geometry.get_kde().unwrap().get_precomputed().unwrap();
    let curve_source = curve_x.get_source().reference();
    assert_eq!(curve_source, curve_density.get_source().reference());
    assert!(!bin_source.same_source(curve_source));
    let rug = geometry.get_rug().unwrap();
    assert_eq!(
        rug.rug_x().get_source().reference(),
        rug.rug_top().get_source().reference()
    );
    assert!(!curve_source.same_source(rug.rug_x().get_source().reference()));
    assert_eq!(geometry.get_value_dimension(), "residual");
    assert_eq!(curve_x.get(2), Some(Some(2.)));
    assert_eq!(curve_density.get(2), Some(Some(0.4)));
    assert_eq!(geometry.get_rug().unwrap().rug_x().get(1), Some(Some(3.5)));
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
    let geometry = adapted.get_geometry().unwrap();
    assert_eq!(geometry.point_y().get(2), Some(Some(1.)));
    assert_eq!(geometry.normalized_strip().get(2), Some(Some(0.75)));
    let density = geometry.density_category();
    let points = geometry.point_category();
    assert_eq!(
        density.get_category().unwrap().iter().collect::<Vec<_>>(),
        [Some("b"), Some("a"), Some("b"), Some("a")]
    );
    assert_eq!(
        points.get_category().unwrap().iter().collect::<Vec<_>>(),
        [Some("b"), Some("a"), Some("b")]
    );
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
        .unwrap();
    let (plot, _) = adapted.into_parts();
    drop(summary);
    let (keys, _) = plot.get_line_alpha().get_keyed().unwrap();
    assert_eq!(keys.columns()[0].key, "category".into());
    assert_eq!(keys.columns()[1].key, "cohort".into());
    let groups = keys.columns()[0].values.get_strings().unwrap();
    assert_eq!(groups.iter().collect::<Vec<_>>(), [Some("a"), Some("b")]);
}
