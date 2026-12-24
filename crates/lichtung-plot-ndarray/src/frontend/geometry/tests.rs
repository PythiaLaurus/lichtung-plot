use ndarray::array;

use crate::{scales::AlphaValues, AdapterError, NumericValues, Raincloud};

#[test]
fn supplied_histogram_components_have_independent_lookup_and_dimensions() {
    use crate::{stats::HistogramStat, Histogram};
    let bins = array![[0., 1., 0.25], [1., 3., 0.25], [3., 4., 0.25]];
    let curve = array![[0., 0.1], [1., 0.2], [2., 0.4], [3., 0.2], [4., 0.1]];
    let obs = array![[0.5, 0., 0.05], [3.5, 0., 0.05]];
    let bins_only =
        Histogram::geometry_from_data(bins.view(), 0, 1, 2, HistogramStat::Density).unwrap();
    assert_eq!(
        bins_only.get_geometry().unwrap().get_height_dimension(),
        "Column 3"
    );
    assert!(matches!(
        bins_only.clone().kde_from_data(curve.view(), 0, 2),
        Err(AdapterError::Column { index: 2, .. })
    ));
    assert!(matches!(
        bins_only.clone().kde(0, 1),
        Err(AdapterError::MissingSource { .. })
    ));
    let plot = bins_only
        .kde_from_data(curve.view(), 0, 1)
        .unwrap()
        .rug_from_data(obs.view(), 0, 1, 2)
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
    assert_eq!(geometry.get_value_dimension(), "Column 1");
    assert_eq!(curve_x.get(2), Some(Some(2.)));
    assert_eq!(curve_density.get(2), Some(Some(0.4)));
    assert_eq!(geometry.get_rug().unwrap().rug_x().get(1), Some(Some(3.5)));
}

#[test]
fn raincloud_geometry_uses_point_rows_for_alpha_but_only_summary_for_lookup() {
    let summary = array![["a", "one"], ["b", "one"]];
    let density = array![["b", "one"], ["a", "one"], ["b", "one"], ["a", "one"]];
    let points = array![[0., 0.25], [0.5, 0.5], [1., 0.75]];
    let adapted = Raincloud::geometry_with_hue_from_data(
        summary.view(),
        Some(&density.view()),
        Some(&points.view()),
        0,
        1,
        array![-1., -1.].view(),
        array![0., 0.].view(),
        array![1., 1.].view(),
        0,
        1,
        array![-2., -2., 2., 2.].view(),
        array![0.5, 0.5, 0.5, 0.5].view(),
        array!["b", "a", "b"].view(),
        array!["one", "one", "one"].view(),
        0,
        1,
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
    let alpha = array![0., 230., 128.];
    let adapted = adapted
        .point_alpha_linear(alpha.view(), (0., 255.), (0.0, 1.0))
        .unwrap();
    assert!(matches!(
        adapted.clone().point_alpha_linear(array![1., 2.].view(), (0., 255.), (0.0, 1.0)),
        Err(AdapterError::Native(crate::Error::Data(detail)))
            if matches!(detail.kind(), crate::errors::DiagnosticKind::ShapeMismatch { expected, actual }
                if expected == &[3] && actual == &[2])
    ));
    // The primary string table must not silently become the numeric points source.
    assert!(matches!(
        adapted
            .clone()
            .point_alpha_linear(0, (0., 255.), (0.0, 1.0)),
        Err(AdapterError::UnsupportedElement { .. })
    ));
    let adapted = adapted
        .line_alpha_keyed_map(
            [("category", 0), ("cohort", 1)],
            NumericValues::new("quality", [0.25, 0.75]),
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
