use lichtung_plot_ndarray::{
    binding::with_unit,
    data::DataRole,
    stats::{Bandwidth, BinField, HistogramStat, Kernel, ScientificResult},
    units::{Equivalency, Unit},
    Boxplot, Density, Histogram, Raincloud, Violin,
};
use ndarray::{array, s};

#[test]
fn measured_sample_views_and_native_raincloud_reuse() -> Result<(), Box<dyn std::error::Error>> {
    let periods = array![13., 12., 11., 10.];
    let groups = array!["a", "a", "a", "a"];
    let seconds = || with_unit(periods.slice(s![..;-1]), "s");
    let relation = Equivalency::period_frequency();
    let density = Density::new(seconds()?)?
        .kernel(Kernel::Epanechnikov)
        .bandwidth(Bandwidth::Absolute(0.5))
        .adjust(2.)
        .x_target_unit_with("Hz", relation)?;
    let (plot, metadata) = density.into_parts();
    let density = Density::from_parts(plot, metadata);
    let result = density.stat_result()?;
    assert_eq!(result.kernel(), &Kernel::Epanechnikov);
    assert_eq!(result.bandwidth(), Some(1.));
    assert_eq!(result.bandwidth_unit(), Some(&Unit::parse("s")?));
    assert!(result.support().0 < result.support().1);
    let hist = Histogram::new(seconds()?)?.x_target_unit("ms")?;
    assert_eq!(
        hist.data(DataRole::Samples)?.numeric()?.get(0),
        Some(Some(10.))
    );
    assert_eq!(
        hist.stat_result()?
            .geometry()
            .get_bins()
            .bin_lower()
            .get_unit(),
        Some(&Unit::parse("ms")?)
    );
    let summary = Boxplot::new(groups.view(), seconds()?)?
        .y_target_unit("ms")?
        .stat_result()?;
    assert_eq!(summary.median().get(0), Some(Some(11500.)));
    let profiles = Violin::new(groups.view(), seconds()?)?
        .kernel(Kernel::Triangular)
        .bandwidth(Bandwidth::function(|view| {
            assert_eq!(view.get_unit(), Some(&Unit::parse("s")?));
            Ok((view.values()[3] - view.values()[0]) / 2.)
        }))
        .y_target_unit("ms")?
        .stat_result()?;
    assert_eq!(profiles.bandwidth().get(0), Some(Some(1500.)));
    assert!(profiles
        .density()
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse("1/ms")?));
    let cloud = Raincloud::new(groups.view(), seconds()?)?.stat_result()?;
    let supplied = Raincloud::from_geometry(cloud)
        .y_target_unit_with("Hz", relation)?
        .stat_result()?;
    assert_eq!(supplied.point_y().get_unit(), Some(&Unit::parse("Hz")?));
    assert_eq!(supplied.point_y().get(0), Some(Some(0.1)));
    assert_eq!(
        supplied.normalized_strip().get_unit(),
        Some(&Unit::parse("1")?)
    );
    Ok(())
}

#[test]
fn measured_bin_selectors_and_independent_curve_views() -> Result<(), Box<dyn std::error::Error>> {
    let bins = array![[1., 2., 0.25], [2., 4., 0.375]];
    let x = array![1000., 2000., 4000.];
    let y = array![0.0001, 0.0002, 0.0003];
    let plot = Histogram::geometry_from_data(
        bins.view(),
        with_unit(0, "s")?,
        with_unit(1, "s")?,
        with_unit(2, "1/s")?,
        HistogramStat::Density,
    )?
    .kde(with_unit(x.view(), "ms")?, with_unit(y.view(), "1/ms")?)?
    .x_target_unit_with("Hz", Equivalency::period_frequency())?
    .size(900, 700);
    let run = plot.render_with_results()?;
    let ScientificResult::Histogram(result) = run.results()[0].value() else {
        panic!("histogram")
    };
    assert!(result.kde_bandwidth_unit().is_none());
    let field = result
        .bins()
        .fields()
        .iter()
        .find(|f| f.field() == BinField::Density.into())
        .unwrap();
    assert!(field
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse("1/Hz")?));
    let converted = result.geometry().get_bins();
    assert_eq!(converted.bin_height().get(0), Some(Some(3.)));
    assert_eq!(converted.bin_height().source_slot(0), Some(1));
    let (grid, curve) = result
        .geometry()
        .get_kde()
        .unwrap()
        .get_precomputed()
        .unwrap();
    assert_eq!(grid.source_slot(0), Some(2));
    assert!((curve.get(0).flatten().unwrap() - 4.8).abs() < 1e-12);
    assert_eq!(
        plot.get_geometry()
            .unwrap()
            .get_bins()
            .bin_lower()
            .get_unit(),
        Some(&Unit::parse("s")?)
    );
    Ok(())
}
