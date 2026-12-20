use super::{check, close, numeric};
use lichtung_plot::{
    data::{DataRole, GroupKey, MemberAddress, SourceRows},
    layout::PanelPath,
    plots::{
        HistogramComposite, HistogramGeometry, HistogramInput, HistogramKde, RaincloudGeometry,
        RaincloudInput,
    },
    stats::{BinField, DensityField, HistogramBins, HistogramStat, ScientificResult},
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
    let plot = Plot::histogram(HistogramInput::geometry(bins))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .size(900, 700);
    let result = plot.stat_result()?;
    let geometry = result.geometry();
    check(geometry.get_bins().bin_lower(), &[0.25, 0.5], "Hz");
    check(geometry.get_bins().bin_upper(), &[0.5, 1.], "Hz");
    check(numeric(result.bins(), BinField::Width), &[0.25, 0.5], "Hz");
    check(
        numeric(result.bins(), BinField::Density),
        &[3., 0.5],
        "1/Hz",
    );
    assert!(result.denominator().is_none());
    assert!(result.kde_bandwidth().is_none());
    let (x, density) = geometry.get_kde().unwrap().get_precomputed().unwrap();
    check(x, &[0.25, 0.5, 1.], "Hz");
    check(density, &[4.8, 0.8, 0.1], "1/Hz");
    let rug = geometry.get_rug().unwrap();
    check(rug.rug_x(), &[0.5, 1.], "Hz");
    check(rug.rug_baseline(), &[0.4, 0.], "1/Hz");
    check(rug.rug_top(), &[1.2, 0.2], "1/Hz");
    for (domain, source) in result.domains().iter().zip([1, 2, 0]) {
        let members = result.members_in(domain.reference(), 0)?.unwrap();
        assert_eq!(
            members.entries()[0].members().unwrap()[0].address(),
            &MemberAddress::Slot(source)
        );
    }
    assert_eq!(x.source_slot(0), Some(2));
    assert_eq!(geometry.get_bins().bin_lower().source_slot(0), Some(1));
    let run = plot.render_with_results()?;
    let ScientificResult::Histogram(actual) = run.results()[0].value() else {
        panic!("histogram")
    };
    assert_eq!(actual.geometry(), geometry);
    let scaled = plot.y_target_unit("1/kHz")?.stat_result()?;
    check(
        scaled.geometry().get_bins().bin_height(),
        &[3000., 500.],
        "1/kHz",
    );
    let (_, values) = scaled
        .geometry()
        .get_kde()
        .unwrap()
        .get_precomputed()
        .unwrap();
    check(values, &[4800., 800., 100.], "1/kHz");
    Plot::histogram(HistogramInput::geometry(geometry.clone())).stat_result()?;
    Ok(())
}

#[test]
fn sampled_bins_reverse_whole_partitions_including_empty_bins() -> Result<()> {
    let original = NumericValues::new("period", [1., 1.5, 2., 4.]).unit("s")?;
    let base = Plot::histogram(HistogramInput::samples(original.clone()))
        .source_rows(SourceRows::new([11, 18, 27, 34])?)
        .bins(HistogramBins::Count(3))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?;
    let counts = base.clone().stat_result()?;
    check(
        counts.geometry().get_bins().bin_height(),
        &[1., 1., 2.],
        "count",
    );
    let plot = base
        .clone()
        .stat(HistogramStat::Density)
        .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal));
    let result = plot.stat_result()?;
    check(
        numeric(result.bins(), BinField::Probability),
        &[0.25, 0.25, 0.5],
        "1",
    );
    check(
        numeric(result.bins(), BinField::Density),
        &[3., 1.5, 1.],
        "1/Hz",
    );
    check(
        numeric(result.bins(), BinField::Frequency),
        &[12., 6., 4.],
        "count/Hz",
    );
    assert!(result
        .kde_bandwidth_unit()
        .unwrap()
        .same_representation(&Unit::parse("s")?));
    let members = result.bins().get_members(BinField::Count)?;
    for (bin, rows) in members.iter().zip([vec![34], vec![27], vec![11, 18]]) {
        let actual = bin.as_ref().unwrap().entries()[0].members().unwrap();
        assert_eq!(
            actual
                .iter()
                .map(|row| row.row_id().unwrap())
                .collect::<Vec<_>>(),
            rows
        );
    }
    assert_eq!(plot.data(DataRole::Samples)?.numeric()?, original);
    let empty = base
        .bins(HistogramBins::Count(6))
        .stat(HistogramStat::Probability)
        .stat_result()?;
    check(
        empty.geometry().get_bins().bin_height(),
        &[0.25, 0., 0., 0.25, 0.25, 0.25],
        "1",
    );
    assert!(empty.bins().get_members(BinField::Count)?[1]
        .as_ref()
        .unwrap()
        .entries()
        .is_empty());
    Ok(())
}

#[test]
fn spectral_density_maps_estimated_nodes_and_preserves_selected_group() -> Result<()> {
    let raw = Plot::density(
        NumericValues::new("wavelength", [490., 510., 500., 520., 510., 530.]).unit("nm")?,
    )
    .group(CategoryValues::new("arm", ["a", "b", "a", "b", "a", "b"])?)
    .source_rows(SourceRows::new([71, 72, 73, 74, 75, 76])?);
    let key = GroupKey::single("a");
    let before = raw.stat_result_group(&PanelPath::root(), &key)?;
    let plot = raw
        .x_target_unit_with("THz", Equivalency::spectral())?
        .size(900, 700);
    let result = plot.stat_result_group(&PanelPath::root(), &key)?;
    let x = numeric(before.fields(), DensityField::X);
    let d = numeric(before.fields(), DensityField::Density);
    let mut expected_x = Vec::new();
    let mut expected_d = Vec::new();
    for i in (0..x.len()).rev() {
        let wavelength = x.get(i).flatten().unwrap();
        let frequency = 299_792.458 / wavelength;
        expected_x.push(frequency);
        expected_d.push(d.get(i).flatten().unwrap() * wavelength / frequency);
    }
    check(
        numeric(result.fields(), DensityField::X),
        &expected_x,
        "THz",
    );
    check(
        numeric(result.fields(), DensityField::Density),
        &expected_d,
        "1/THz",
    );
    assert_eq!(result.bandwidth(), before.bandwidth());
    assert_eq!(result.bandwidth_reference(), Some(&Unit::parse("nm")?));
    assert!(result.display_bandwidth().is_none());
    assert!(result
        .bandwidth_unit()
        .unwrap()
        .same_representation(&Unit::parse("nm")?));
    let members = result.members(0)?.unwrap();
    assert_eq!(
        members.entries()[0]
            .members()
            .unwrap()
            .iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [Some(71), Some(73), Some(75)]
    );
    let run = plot.render_with_results()?;
    assert_eq!(run.results().len(), 2);
    let ScientificResult::Density(rendered) = run.results()[0].value() else {
        panic!("density")
    };
    assert_eq!(rendered.support(), result.support());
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
fn invalid_support_missing_data_and_unrepresentable_targets_fail_closed() -> Result<()> {
    let relation = Equivalency::period_frequency();
    // Positive samples, but the actual KDE support crosses zero.
    assert!(
        Plot::density(NumericValues::new("period", [1., 2., 3.]).unit("s")?)
            .x_target_unit_with("Hz", relation)?
            .x_limits(0.4, 0.8)
            .stat_result()
            .is_err()
    );
    let missing = NumericValues::nullable("period", [Some(1.), None, Some(2.)]).unit("s")?;
    let plot = Plot::histogram(HistogramInput::samples(missing.clone()))
        .x_target_unit_with("Hz", relation)?;
    assert!(plot.stat_result().is_err());
    assert_eq!(plot.data(DataRole::Samples)?.numeric()?, missing);
    for (a, b) in [(0., 1.), (f64::from_bits(1), 1.), (1e200, 2e200)] {
        let bin = HistogramGeometry::bins(
            NumericValues::new("lo", [a]).unit("s")?,
            NumericValues::new("hi", [b]),
            NumericValues::new("height", [1.]),
            HistogramStat::Density,
        );
        assert!(Plot::histogram(HistogramInput::geometry(bin))
            .x_target_unit_with("Hz", relation)?
            .stat_result()
            .is_err());
    }
    Ok(())
}

#[test]
fn transformed_density_preserves_finite_results_even_when_a_local_factor_overflows() -> Result<()> {
    let bin = HistogramGeometry::bins(
        NumericValues::new("lo", [1e160]).unit("s")?,
        NumericValues::new("hi", [2e160]),
        NumericValues::new("height", [1e-160]),
        HistogramStat::Density,
    )
    .kde(
        NumericValues::new("period", [1e160, 2e160]),
        NumericValues::new("density", [1e-160, 1e-160]),
    );
    let result = Plot::histogram(HistogramInput::geometry(bin))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()?;
    check(result.geometry().get_bins().bin_height(), &[2e160], "1/Hz");
    let (_, curve) = result
        .geometry()
        .get_kde()
        .unwrap()
        .get_precomputed()
        .unwrap();
    check(curve, &[4e160, 1e160], "1/Hz");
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
