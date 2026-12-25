use super::{check, close, numeric};
use lichtung_plot::{
    data::{MemberAddress, SourceRows},
    plots::{HistogramGeometry, HistogramInput, RaincloudGeometry, RaincloudInput},
    stats::{BinField, DensityField, HistogramBins, HistogramStat},
    units::{Equivalency, Unit},
    CategoryValues, NumericValues, Plot, Result,
};

#[test]
fn supplied_period_bins_keep_mass_while_curve_and_rugs_use_local_jacobians() -> Result<()> {
    let bins = HistogramGeometry::bins(
        NumericValues::new("left", [1., 2.]).unit("s")?,
        NumericValues::new("right", [2., 4.]),
        NumericValues::new("height", [0.25, 0.375]).unit("1/s")?,
        HistogramStat::Density,
    )
    .kde(
        NumericValues::new("period", [1., 2., 4.]),
        NumericValues::new("density", [0.1, 0.2, 0.3]),
    )
    .rug(
        NumericValues::new("observations", [2., 1.]),
        NumericValues::new("baseline", [0.1, 0.]),
        NumericValues::new("top", [0.3, 0.2]),
    );
    let result = Plot::histogram(HistogramInput::geometry(bins))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()?;
    // The [2, 4] bin carries mass 0.75 across 0.25 Hz. In contrast the
    // curve at 4 s and the rug at 2 s scale by the local factors 16 and 4.
    let geometry = result.geometry();
    check(geometry.get_bins().bin_height(), &[3., 0.5], "1/Hz");
    let (x, density) = geometry.get_kde().unwrap().get_precomputed().unwrap();
    check(x, &[0.25, 0.5, 1.], "Hz");
    check(density, &[4.8, 0.8, 0.1], "1/Hz");
    let rug = geometry.get_rug().unwrap();
    check(rug.rug_baseline(), &[0.4, 0.], "1/Hz");
    check(rug.rug_top(), &[1.2, 0.2], "1/Hz");
    Ok(())
}

#[test]
fn sampled_bins_reverse_whole_partitions_including_empty_bins() -> Result<()> {
    let periods = NumericValues::new("period", [1., 1.5, 4.]).unit("s")?;
    let result = Plot::histogram(HistogramInput::samples(periods))
        .source_rows(SourceRows::new([11, 18, 34])?)
        .bins(HistogramBins::Count(3))
        .stat(HistogramStat::Density)
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()?;
    let bins = result.bins();
    check(
        numeric(bins, BinField::Probability),
        &[1. / 3., 0., 2. / 3.],
        "1",
    );
    check(numeric(bins, BinField::Density), &[4., 0., 4. / 3.], "1/Hz");
    let members = bins.get_members(BinField::Count)?;
    assert_eq!(
        members[0].as_ref().unwrap().entries()[0].members().unwrap()[0].row_id(),
        Some(34)
    );
    assert!(members[1].as_ref().unwrap().entries().is_empty());
    Ok(())
}

#[test]
fn spectral_density_transforms_the_fitted_wavelength_instead_of_refitting() -> Result<()> {
    let wavelengths = NumericValues::new("wavelength", [490., 510., 515.]).unit("nm")?;
    let raw = Plot::density(wavelengths);
    let before = raw.stat_result()?;
    let result = raw
        .x_target_unit_with("THz", Equivalency::spectral())?
        .stat_result()?;
    let last = |field| {
        let v = numeric(before.fields(), field);
        v.get(v.len() - 1).flatten().unwrap()
    };
    let first = |field| numeric(result.fields(), field).get(0).flatten().unwrap();
    let wavelength = last(DensityField::X);
    let frequency = 299_792.458 / wavelength;
    close(first(DensityField::X), frequency);
    close(
        first(DensityField::Density),
        last(DensityField::Density) * wavelength / frequency,
    );
    assert_eq!(result.bandwidth(), before.bandwidth());
    assert_eq!(result.bandwidth_reference(), Some(&Unit::parse("nm")?));
    assert!(result.display_bandwidth().is_none());
    Ok(())
}

#[test]
fn decreasing_summaries_map_quartiles_without_reestimating_or_sorting_observations() -> Result<()> {
    let c = CategoryValues::new("group", ["a"; 4])?;
    let v = NumericValues::new("period", [10., 11., 12., 13.]).unit("s")?;
    let boxplot = Plot::boxplot(c.clone(), v.clone())
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()?;
    check(boxplot.q1(), &[1. / 12.25], "Hz");
    check(boxplot.q3(), &[1. / 10.75], "Hz");
    check(boxplot.median(), &[1. / 11.5], "Hz");
    let before = Plot::violin(c.clone(), v.clone()).stat_result()?;
    let rain = Plot::raincloud(RaincloudInput::samples(c, v))
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()?;
    let after = rain.get_profiles().unwrap();
    check(
        rain.point_y(),
        &[1. / 10., 1. / 11., 1. / 12., 1. / 13.],
        "Hz",
    );
    check(rain.q1(), &[1. / 12.25], "Hz");
    assert_eq!(before.bandwidth(), after.bandwidth());
    let n = before.coordinate().len();
    for i in 0..n {
        let x = before.coordinate().get(i).flatten().unwrap();
        close(after.coordinate().get(n - 1 - i).flatten().unwrap(), 1. / x);
        close(
            after.density().get(n - 1 - i).flatten().unwrap(),
            before.density().get(i).flatten().unwrap() * x * x,
        );
    }
    Plot::raincloud(RaincloudInput::geometry(rain))
        .size(900, 700)
        .render()?;
    Ok(())
}

#[test]
fn supplied_raincloud_reverses_interleaved_nodes_within_each_group_only() -> Result<()> {
    let groups = CategoryValues::new("group", ["a", "b"])?;
    let rain = RaincloudGeometry::new(
        "group",
        "period",
        groups.clone(),
        NumericValues::new("q1", [1.5, 3.]),
        NumericValues::new("median", [2., 4.]),
        NumericValues::new("q3", [3., 6.]),
        CategoryValues::new("group", ["a", "b", "b", "a", "a", "b"])?,
        NumericValues::new("support", [1., 2., 4., 2., 4., 8.]).unit("s")?,
        NumericValues::new("width", [0.1, 0.2, 0.9, 1., 0.3, 0.4]),
        groups,
        NumericValues::new("points", [2., 4.]),
        NumericValues::new("strip", [0.3, 0.7]),
    );
    let plot = Plot::raincloud(RaincloudInput::geometry(rain))
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .size(900, 700);
    let result = plot.stat_result()?;
    check(result.density_y(), &[0.25, 0.125, 0.25, 0.5, 1., 0.5], "Hz");
    check(
        result.normalized_width(),
        &[0.3, 0.4, 0.9, 1., 0.1, 0.2],
        "1",
    );
    check(result.q1(), &[1. / 3., 1. / 6.], "Hz");
    check(result.point_y(), &[0.5, 0.25], "Hz");
    assert!(result.get_profiles().is_none());
    for (slot, original) in [4, 5, 2, 3, 0, 1].into_iter().enumerate() {
        let members = result
            .members_in(result.domains()[1].reference(), slot)?
            .unwrap();
        assert_eq!(
            members.entries()[0].members().unwrap()[0].address(),
            &MemberAddress::Slot(original)
        );
    }
    plot.render()?;
    Ok(())
}

#[test]
fn a_frequency_window_cannot_hide_invalid_kernel_support() -> Result<()> {
    // Samples are positive, but the kernel extends below zero.
    let error = Plot::density(NumericValues::new("period", [1., 2., 3.]).unit("s")?)
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .x_limits(0.4, 0.8)
        .stat_result()
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("outside physical conversion domain"),
        "{error}"
    );
    Ok(())
}

#[test]
fn histogram_rejects_a_missing_period_before_computing_mass() -> Result<()> {
    let missing = NumericValues::nullable("period", [Some(1.), None, Some(2.)]).unit("s")?;
    let error = Plot::histogram(HistogramInput::samples(missing))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()
        .unwrap_err();
    assert!(
        error.to_string().contains("null at source row 1"),
        "{error}"
    );
    Ok(())
}

#[test]
fn transformed_density_preserves_finite_results_even_when_a_local_factor_overflows() -> Result<()> {
    let lower = NumericValues::new("lo", [1e160]).unit("s")?;
    let bin = |height| {
        HistogramGeometry::bins(
            lower.clone(),
            NumericValues::new("hi", [2e160]),
            NumericValues::new("height", [height]),
            HistogramStat::Density,
        )
    };
    let converted = |geometry| {
        Plot::histogram(HistogramInput::geometry(geometry))
            .x_target_unit_with("Hz", Equivalency::period_frequency())?
            .stat_result()
    };
    let finite = bin(1e-160).kde(
        NumericValues::new("period", [1e160, 2e160]),
        NumericValues::new("density", [1e-160, 1e-160]),
    );
    let result = converted(finite)?;
    check(result.geometry().get_bins().bin_height(), &[2e160], "1/Hz");
    let (_, curve) = result
        .geometry()
        .get_kde()
        .unwrap()
        .get_precomputed()
        .unwrap();
    check(curve, &[4e160, 1e160], "1/Hz");
    // With the same bin and a larger density the final height really overflows.
    let error = converted(bin(1.)).unwrap_err();
    assert!(
        error.to_string().contains("exceeds finite binary64"),
        "{error}"
    );
    Ok(())
}

#[test]
fn affine_physical_equivalencies_scale_bandwidths_and_heights_once() -> Result<()> {
    let raw = Plot::density(NumericValues::new("frequency", [10., 11., 12.]).unit("Hz")?);
    let original = raw.stat_result()?;
    let result = raw
        .x_target_unit_with("rad/s", Equivalency::frequency_angular_frequency())?
        .stat_result()?;
    assert_eq!(result.bandwidth_reference(), Some(&Unit::parse("rad/s")?));
    assert_eq!(result.display_bandwidth(), result.bandwidth());
    let scale = std::f64::consts::TAU;
    close(
        result.bandwidth().unwrap(),
        original.bandwidth().unwrap() * scale,
    );
    assert!(result
        .bandwidth_unit()
        .unwrap()
        .same_representation(&Unit::parse("rad/s")?));
    for (before, after) in numeric(original.fields(), DensityField::Density)
        .iter()
        .zip(numeric(result.fields(), DensityField::Density).iter())
    {
        close(before.unwrap() / scale, after.unwrap());
    }
    Ok(())
}
