use lichtung_plot::{
    data::{DataPayload, DataRole, SourceRows},
    plots::{HistogramComposite, HistogramGeometry, HistogramInput, HistogramKde, RaincloudInput},
    stats::{
        Bandwidth, BinField, DensityField, HistogramBins, HistogramStat, Kernel, ScientificResult,
        StatField, StatResult,
    },
    units::Unit,
    CategoryValues, NumericValues, Plot, Result,
};

fn numeric(result: &StatResult, field: impl Into<StatField>) -> &NumericValues {
    let DataPayload::Numeric(values) = result.values(field).unwrap() else {
        panic!("expected numeric result")
    };
    values
}

fn check(values: &NumericValues, expected: &[f64], unit: &str) {
    assert!(values
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse(unit).unwrap()));
    assert_eq!(values.len(), expected.len());
    for (actual, expected) in values.iter().zip(expected) {
        close(actual.unwrap(), *expected);
    }
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-12 * expected.abs().max(1.),
        "{actual} != {expected}"
    );
}

#[test]
fn supplied_nonuniform_bins_density_curve_and_rugs_keep_independent_domains() -> Result<()> {
    let geometry = HistogramGeometry::bins(
        NumericValues::new("lower", [0., 1.]).unit("mm")?,
        NumericValues::new("upper", [1., 4.]),
        NumericValues::new("height", [1. / 6., 5. / 18.]).unit("1/mm")?,
        HistogramStat::Density,
    )
    .kde(
        NumericValues::new("grid", [0., 0.2, 0.4]).unit("cm")?,
        NumericValues::new("ordinate", [2., 3., 1.]),
    )
    .rug(
        NumericValues::new("rug", [0., 3.]),
        NumericValues::new("bottom", [0., 0.1]),
        NumericValues::new("top", [0.1, 0.2]),
    );
    let plot = Plot::histogram(HistogramInput::geometry(geometry.clone())).x_target_unit("cm")?;
    let run = plot.render_with_results()?;
    let ScientificResult::Histogram(result) = run.results()[0].value() else {
        panic!("actual histogram")
    };
    assert!(result.denominator().is_none());
    assert!(result.kde_bandwidth().is_none());
    assert!(result.bins().values(BinField::Count).is_err());
    assert_eq!(result.domains().len(), 3);
    let bins = result.geometry().get_bins();
    check(bins.bin_lower(), &[0., 0.1], "cm");
    check(bins.bin_upper(), &[0.1, 0.4], "cm");
    check(bins.bin_height(), &[5. / 3., 25. / 9.], "1/cm");
    check(numeric(result.bins(), BinField::Width), &[0.1, 0.3], "cm");
    let (x, y) = result
        .geometry()
        .get_kde()
        .unwrap()
        .get_precomputed()
        .unwrap();
    check(x, &[0., 0.2, 0.4], "cm");
    check(y, &[2., 3., 1.], "1/cm");
    let rug = result.geometry().get_rug().unwrap();
    check(rug.rug_x(), &[0., 0.3], "cm");
    check(rug.rug_top(), &[1., 2.], "1/cm");
    check(
        plot.y_target_unit("1/mm")?
            .stat_result()?
            .geometry()
            .get_bins()
            .bin_height(),
        &[1. / 6., 5. / 18.],
        "1/mm",
    );
    check(geometry.get_bins().bin_lower(), &[0., 1.], "mm");
    Ok(())
}

#[test]
fn authored_width_and_members_survive_targets_and_clipping() -> Result<()> {
    let values = NumericValues::new("distance", [0., 4., 10., 20.]).unit("mm")?;
    let plot = Plot::histogram(HistogramInput::samples(values.clone()))
        .source_rows(SourceRows::new([10, 13, 17, 19])?)
        .bins(HistogramBins::Width(10.))
        .stat(HistogramStat::Density)
        .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal));
    let original = plot.stat_result()?;
    let plot = plot.x_target_unit("cm")?.x_limits(0., 1.);
    let result = plot.stat_result()?;
    check(numeric(result.bins(), BinField::Center), &[0.5, 1.5], "cm");
    check(
        numeric(result.bins(), BinField::Frequency),
        &[2., 2.],
        "count/cm",
    );
    check(
        numeric(result.bins(), BinField::Density),
        &[0.5, 0.5],
        "1/cm",
    );
    check(numeric(result.bins(), BinField::Percent), &[50., 50.], "%");
    check(
        numeric(result.bins(), BinField::Probability),
        &[0.5, 0.5],
        "1",
    );
    assert_eq!(result.denominator(), original.denominator());
    close(
        result.kde_bandwidth().unwrap(),
        original.kde_bandwidth().unwrap() / 10.,
    );
    assert!(result
        .kde_bandwidth_unit()
        .unwrap()
        .same_representation(&Unit::parse("cm")?));
    assert_eq!(
        result.bins().get_members(BinField::Count)?[1]
            .as_ref()
            .unwrap()
            .entries()[0]
            .members()
            .unwrap()[0]
            .row_id(),
        Some(17)
    );
    assert_eq!(plot.data(DataRole::Samples)?.numeric()?, values);
    let run = plot.render_with_results()?;
    let ScientificResult::Histogram(captured) = run.results()[0].value() else {
        panic!("actual histogram")
    };
    assert_eq!(captured.geometry(), result.geometry());
    Ok(())
}

#[test]
fn density_uses_inverse_differences_and_preserves_the_estimator_grid() -> Result<()> {
    let plot =
        Plot::density(NumericValues::new("temperature", [-5., 0., 10., 20.])).x_unit("°C")?;
    let original = plot.stat_result()?;
    let plot = plot.x_target_unit("°F")?;
    let result = plot.stat_result()?;
    let expected = |field, a: f64, b: f64| {
        numeric(original.fields(), field)
            .iter()
            .flatten()
            .map(|x| a.mul_add(x, b))
            .collect::<Vec<_>>()
    };
    check(
        numeric(result.fields(), DensityField::X),
        &expected(DensityField::X, 1.8, 32.),
        "°F",
    );
    check(
        numeric(result.fields(), DensityField::Density),
        &expected(DensityField::Density, 1. / 1.8, 0.),
        "1/Δ°F",
    );
    close(
        result.bandwidth().unwrap(),
        1.8 * original.bandwidth().unwrap(),
    );
    assert!(result
        .bandwidth_unit()
        .unwrap()
        .same_representation(&Unit::parse("Δ°F")?));
    assert_eq!(result.denominator(), original.denominator());
    let run = plot.render_with_results()?;
    let ScientificResult::Density(captured) = run.results()[0].value() else {
        panic!("actual density")
    };
    assert_eq!(captured.support(), result.support());
    assert!(captured
        .fields()
        .fields()
        .iter()
        .all(|field| field.get_unit().is_some()));
    Ok(())
}

#[test]
fn categorical_summaries_keep_outlier_identity_and_normalized_geometry() -> Result<()> {
    let categories = CategoryValues::new("group", ["a"; 5])?;
    let values = NumericValues::new("temperature", [0., 1., 2., 3., 20.]).unit("°C")?;
    let boxes = Plot::boxplot(categories.clone(), values.clone())
        .source_rows(SourceRows::new([7, 8, 9, 10, 11])?)
        .y_target_unit("°F")?
        .size(900, 700)
        .render_with_results()?;
    let ScientificResult::Box(summary) = boxes.results()[0].value() else {
        panic!("actual box")
    };
    check(summary.median(), &[35.6], "°F");
    check(summary.get_fences().unwrap().upper(), &[42.8], "°F");
    let outliers = summary.get_outliers().unwrap();
    check(outliers.values(), &[68.], "°F");
    assert_eq!(outliers.source_rows().unwrap().as_slice(), &[11]);
    let violin = Plot::violin(categories.clone(), values.clone())
        .y_target_unit("°F")?
        .stat_result()?;
    let original = Plot::raincloud(RaincloudInput::samples(categories, values)).stat_result()?;
    let profiles = original.get_profiles().unwrap();
    let scaled = |column: &NumericValues, scale: f64| {
        column
            .iter()
            .flatten()
            .map(|v| v * scale)
            .collect::<Vec<_>>()
    };
    check(
        violin.bandwidth(),
        &scaled(profiles.bandwidth(), 1.8),
        "Δ°F",
    );
    check(
        violin.density(),
        &scaled(profiles.density(), 1. / 1.8),
        "1/Δ°F",
    );
    check(
        violin.normalized_width(),
        &scaled(profiles.normalized_width(), 1.),
        "1",
    );
    let supplied = Plot::raincloud(RaincloudInput::geometry(original.clone()))
        .y_target_unit("°F")?
        .size(900, 700)
        .render_with_results()?;
    let ScientificResult::Raincloud(result) = supplied.results()[0].value() else {
        panic!("actual raincloud")
    };
    check(result.median(), &[35.6], "°F");
    check(result.point_y(), &[32., 33.8, 35.6, 37.4, 68.], "°F");
    assert_eq!(result.normalized_width(), original.normalized_width());
    assert_eq!(result.normalized_strip(), original.normalized_strip());
    Ok(())
}

#[test]
fn incompatible_density_units_and_collapsed_edges_are_rejected() -> Result<()> {
    let wrong = HistogramGeometry::bins(
        NumericValues::new("lower", [1.]).unit("mm")?,
        NumericValues::new("upper", [2.]),
        NumericValues::new("height", [0.8]).unit("kg")?,
        HistogramStat::Density,
    );
    assert!(Plot::histogram(HistogramInput::geometry(wrong))
        .stat_result()
        .is_err());
    let tiny = HistogramGeometry::bins(
        NumericValues::new("lower", [0.]).unit("°C")?,
        NumericValues::new("upper", [1e-18]),
        NumericValues::new("height", [4.]),
        HistogramStat::Count,
    );
    let plot = Plot::histogram(HistogramInput::geometry(tiny)).x_target_unit("K")?;
    assert!(plot.stat_result().is_err());
    assert!(plot.render().is_err());
    Ok(())
}

#[test]
fn transposed_right_strip_uses_the_shared_measurement_before_deriving_density() -> Result<()> {
    use lichtung_plot::data::PanelData;
    let plot = Plot::marginal(
        NumericValues::new("time", [0., 1., 2., 3.]),
        NumericValues::new("length", [0., 4., 10., 20.]).unit("mm")?,
    )
    .y_target_unit("cm")?
    .right(|panel: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(panel.value()?))
            .bins(HistogramBins::Width(10.))
            .stat(HistogramStat::Density))
    })?;
    let run = plot.render_with_results()?;
    let result = run
        .results()
        .iter()
        .find_map(|entry| match entry.value() {
            ScientificResult::Histogram(result) => Some(result),
            _ => None,
        })
        .expect("mounted right histogram");
    check(numeric(result.bins(), BinField::Upper), &[1., 2.], "cm");
    check(
        numeric(result.bins(), BinField::Density),
        &[0.5, 0.5],
        "1/cm",
    );
    Ok(())
}

#[test]
fn frozen_axis_units_and_limits_follow_the_measurement_reference() -> Result<()> {
    use lichtung_plot::layout::LayoutNode;
    fn panel(nodes: &[LayoutNode]) -> Option<&LayoutNode> {
        nodes.iter().find_map(|node| {
            if node.y_unit().is_some() {
                Some(node)
            } else {
                panel(node.children())
            }
        })
    }
    let plot = Plot::density(NumericValues::new("length", [2., 3., 5.]).unit("mm")?)
        .y_limits(0., 0.8)
        .x_target_unit("cm")?;
    let output = plot.render()?;
    let report = output.layout_report()?;
    let node = panel(report.nodes()).expect("density axes");
    assert!(node
        .x_unit()
        .unwrap()
        .same_representation(&Unit::parse("cm")?));
    assert!(node
        .y_unit()
        .unwrap()
        .same_representation(&Unit::parse("1/cm")?));
    close(node.y_physical_limits().unwrap().1, 8.);
    assert!(plot
        .clone()
        .y_target_unit("kg")
        .and_then(|p| p.render())
        .is_err());
    let new = plot.x_target_unit("m")?.render()?;
    let new_report = new.layout_report()?;
    close(
        panel(new_report.nodes())
            .unwrap()
            .y_physical_limits()
            .unwrap()
            .1,
        800.,
    );
    close(node.y_physical_limits().unwrap().1, 8.);
    Ok(())
}

#[test]
fn mixed_overlay_densities_share_the_physical_measure_but_keep_independent_inputs() -> Result<()> {
    let left = Plot::density(NumericValues::new("x", [10., 20., 30.]).unit("mm")?)
        .bandwidth(Bandwidth::Absolute(10.));
    let right = Plot::density(NumericValues::new("x", [1., 2., 3.]).unit("cm")?)
        .kernel(Kernel::Triangular)
        .bandwidth(Bandwidth::Absolute(1.));
    let plot = left.clone().x_target_unit("cm")?.overlay(right)?;
    let run = plot.render_with_results()?;
    let curves: Vec<_> = run
        .results()
        .iter()
        .filter_map(|entry| {
            if let ScientificResult::Density(result) = entry.value() {
                Some(result)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(curves.len(), 2);
    for curve in &curves {
        for (field, unit) in [(DensityField::X, "cm"), (DensityField::Density, "1/cm")] {
            assert!(numeric(curve.fields(), field)
                .get_unit()
                .unwrap()
                .same_representation(&Unit::parse(unit)?));
        }
    }
    assert_eq!(curves[0].kernel(), &Kernel::Gaussian);
    assert_eq!(curves[1].kernel(), &Kernel::Triangular);
    close(
        curves[0].bandwidth().unwrap(),
        curves[1].bandwidth().unwrap(),
    );
    close(curves[0].bandwidth().unwrap(), 1.);
    check(
        &left.data(DataRole::Value)?.numeric()?,
        &[10., 20., 30.],
        "mm",
    );
    Ok(())
}

#[test]
fn counts_and_probability_do_not_receive_a_density_factor() -> Result<()> {
    let samples = NumericValues::new("length", [0., 1., 2., 4.]);
    let base = Plot::histogram(HistogramInput::samples(samples)).bins(HistogramBins::Count(2));
    let unmeasured = base.stat_result()?;
    assert!(unmeasured
        .bins()
        .fields()
        .iter()
        .all(|field| field.get_unit().is_none()));
    let converted = base.x_unit("mm")?.x_target_unit("cm")?;
    let counts = converted.clone().stat_result()?;
    check(
        counts.geometry().get_bins().bin_height(),
        &[2., 2.],
        "count",
    );
    for field in [BinField::Count, BinField::Mass] {
        assert!(matches!(
            counts.bins().values(field)?,
            DataPayload::Integer(_)
        ));
        assert!(counts
            .bins()
            .fields()
            .iter()
            .find(|info| info.field() == field.into())
            .unwrap()
            .get_unit()
            .unwrap()
            .same_representation(&Unit::parse("count")?));
    }
    let probability = converted.stat(HistogramStat::Probability).stat_result()?;
    check(
        probability.geometry().get_bins().bin_height(),
        &[0.5, 0.5],
        "1",
    );
    check(
        numeric(probability.bins(), BinField::Density),
        &[2.5, 2.5],
        "1/cm",
    );
    Ok(())
}

#[test]
fn automatic_measurement_uses_both_edges_of_a_supplied_bin() -> Result<()> {
    use lichtung_plot::units::UnitTarget;
    let bin = HistogramGeometry::bins(
        NumericValues::new("lower", [0.]).unit("m")?,
        NumericValues::new("upper", [0.002]),
        NumericValues::new("height", [500.]),
        HistogramStat::Density,
    );
    let result = Plot::histogram(HistogramInput::geometry(bin))
        .x_target_unit(UnitTarget::automatic())?
        .stat_result()?;
    check(result.geometry().get_bins().bin_upper(), &[2.], "mm");
    check(result.geometry().get_bins().bin_height(), &[0.5], "1/mm");
    Ok(())
}

#[test]
fn scott_profiles_match_across_authored_metres_and_nanometres() -> Result<()> {
    let group = CategoryValues::new("group", ["a"; 3])?;
    let metres = NumericValues::new("length", [0., 1e-9, 2e-9]).unit("m")?;
    let nanometres = NumericValues::new("length", [0., 1., 2.]).unit("nm")?;
    let reference = Plot::violin(group.clone(), nanometres).stat_result()?;
    let violin = Plot::violin(group.clone(), metres.clone())
        .y_target_unit("nm")?
        .stat_result()?;
    let rain = Plot::raincloud(RaincloudInput::samples(group, metres.clone()))
        .y_target_unit("nm")?
        .stat_result()?;
    let density = Plot::density(metres.clone())
        .x_target_unit("nm")?
        .stat_result()?;
    let histogram = Plot::histogram(HistogramInput::samples(metres))
        .bins(HistogramBins::Count(2))
        .stat(HistogramStat::Density)
        .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal))
        .x_target_unit("nm")?
        .stat_result()?;

    // Sample standard deviation is exactly one nanometre.
    let bandwidth = 3_f64.powf(-0.2);
    close(density.bandwidth().unwrap(), bandwidth);
    close(histogram.kde_bandwidth().unwrap(), bandwidth);
    for profile in [&violin, rain.get_profiles().unwrap()] {
        close(profile.bandwidth().get(0).flatten().unwrap(), bandwidth);
        for (actual, expected, unit) in [
            (profile.coordinate(), reference.coordinate(), "nm"),
            (profile.density(), reference.density(), "1/nm"),
            (
                profile.normalized_width(),
                reference.normalized_width(),
                "1",
            ),
        ] {
            check(actual, &expected.iter().flatten().collect::<Vec<_>>(), unit);
        }
    }
    Ok(())
}

#[test]
fn constant_groups_and_singletons_keep_their_display_bandwidth() -> Result<()> {
    let groups = CategoryValues::new("group", ["single", "constant", "constant"])?;
    let values = NumericValues::new("length", [0., 1., 1.]).unit("m")?;
    let violin = Plot::violin(groups.clone(), values.clone()).stat_result()?;
    let rain = Plot::raincloud(RaincloudInput::samples(groups.clone(), values)).stat_result()?;
    for profile in [&violin, rain.get_profiles().unwrap()] {
        let widths = profile.bandwidth();
        assert!(!widths.is_empty());
        check(widths, &vec![1e-6; widths.len()], "m");
    }
    // A completely constant dataset still has no categorical distribution.
    let flat = NumericValues::new("length", [1.; 3]).unit("m")?;
    assert!(Plot::violin(groups.clone(), flat.clone())
        .stat_result()
        .is_err());
    assert!(Plot::raincloud(RaincloudInput::samples(groups, flat))
        .stat_result()
        .is_err());
    Ok(())
}

mod nonlinear;

#[test]
fn mixed_samples_use_one_analysis_coordinate_before_nonlinear_display() -> Result<()> {
    use lichtung_plot::{
        data::DataSourceInfo,
        layout::{MarginalRegion, PanelPath},
        units::Equivalency,
    };
    let x = NumericValues::new("period", [1000., 1.1, 1200., 1.3])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("ms")?), Some(Unit::parse("s")?)])?;
    let relation = Equivalency::period_frequency();
    let homogeneous = x.converted("s")?;
    let expected = Plot::density(homogeneous.clone())
        .x_target_unit_with("Hz", relation)?
        .stat_result()?;
    let plot = Plot::density(x.clone()).x_target_unit_with("Hz", relation)?;
    let actual = plot.stat_result()?;
    assert_eq!(actual.bandwidth_reference(), Some(&Unit::parse("s")?));
    assert_eq!(actual.bandwidth(), expected.bandwidth());
    for field in [DensityField::X, DensityField::Density] {
        assert_eq!(
            numeric(actual.fields(), field),
            numeric(expected.fields(), field)
        );
    }
    let bins = |v| Plot::histogram(HistogramInput::samples(v)).bins(HistogramBins::Count(2));
    assert_eq!(
        bins(x.clone())
            .x_target_unit("ms")?
            .stat_result()?
            .geometry(),
        bins(homogeneous.clone())
            .x_target_unit("ms")?
            .stat_result()?
            .geometry()
    );
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let marginal = |v| {
        Plot::marginal(v, NumericValues::new("response", [1., 3., 2., 4.]))
            .x_target_unit_with("Hz", relation)
    };
    let joint = marginal(x)?;
    let observed = joint.stat_result_in(&top)?;
    let reference = marginal(homogeneous)?.stat_result_in(&top)?;
    assert_eq!(observed.bandwidth_reference(), Some(&Unit::parse("s")?));
    assert_eq!(observed.support(), reference.support());
    joint.render()?;
    let levels = NumericValues::new("power", [1., 0., 100., 20.])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mW")?), Some(Unit::parse("dBm")?)])?;
    assert!(Plot::density(levels.clone())
        .x_target_unit("mW")?
        .stat_result()
        .is_err());
    Plot::density(levels.converted("mW")?).stat_result()?;
    Ok(())
}
