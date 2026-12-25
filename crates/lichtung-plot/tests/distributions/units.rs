use lichtung_plot::{
    data::{DataPayload, DataRole, SourceRows},
    plots::{HistogramComposite, HistogramGeometry, HistogramInput, HistogramKde},
    stats::{
        BinField, DensityField, HistogramBins, HistogramStat, ScientificResult, StatField,
        StatResult,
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
fn boxplot_converts_the_fence_separately_from_the_last_inlier() -> Result<()> {
    let summary = Plot::boxplot(
        CategoryValues::new("group", ["a"; 5])?,
        NumericValues::new("temperature", [0., 1., 2., 3., 7.]).unit("°C")?,
    )
    .y_target_unit("°F")?
    .stat_result()?;
    // The upper fence is 6 °C. Only the whisker must stop at 3 °C.
    check(summary.high(), &[37.4], "°F");
    check(summary.get_fences().unwrap().upper(), &[42.8], "°F");
    check(summary.get_outliers().unwrap().values(), &[44.6], "°F");
    Ok(())
}

#[test]
fn supplied_bin_density_rejects_mass_in_place_of_inverse_length() -> Result<()> {
    let wrong = HistogramGeometry::bins(
        NumericValues::new("lower", [1.]).unit("mm")?,
        NumericValues::new("upper", [2.]),
        NumericValues::new("height", [0.8]).unit("kg")?,
        HistogramStat::Density,
    );
    let error = Plot::histogram(HistogramInput::geometry(wrong))
        .stat_result()
        .unwrap_err();
    assert!(error.to_string().contains("incompatible units"), "{error}");
    Ok(())
}

#[test]
fn a_positive_bin_width_must_survive_the_temperature_offset() -> Result<()> {
    let tiny = HistogramGeometry::bins(
        NumericValues::new("lower", [0.]).unit("°C")?,
        NumericValues::new("upper", [1e-18]),
        NumericValues::new("height", [4.]),
        HistogramStat::Count,
    );
    let plot = Plot::histogram(HistogramInput::geometry(tiny));
    plot.stat_result()?;
    let error = plot.x_target_unit("K")?.stat_result().unwrap_err();
    assert!(error.to_string().contains("collaps"), "{error}");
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
    let left = Plot::density(NumericValues::new("x", [10., 20., 30.]).unit("mm")?);
    let right = Plot::density(NumericValues::new("x", [1., 2., 3.]).unit("cm")?);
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
    close(
        curves[0].bandwidth().unwrap(),
        curves[1].bandwidth().unwrap(),
    );
    check(
        &left.data(DataRole::Value)?.numeric()?,
        &[10., 20., 30.],
        "mm",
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
fn constant_cells_can_share_a_violin_panel_only_if_the_panel_has_spread() -> Result<()> {
    let groups = CategoryValues::new("group", ["single", "pair", "pair"])?;
    let violin = |first| Plot::violin(groups.clone(), NumericValues::new("y", [first, 1., 1.]));
    let profiles = violin(0.).stat_result()?;
    let widths = profiles.bandwidth();
    assert_eq!(widths.get(0), Some(Some(1e-6)));
    assert_eq!(widths.get(widths.len() - 1), Some(Some(1e-6)));
    let error = violin(1.).stat_result().unwrap_err();
    assert!(error.to_string().contains("zero variance"), "{error}");
    Ok(())
}

mod nonlinear;

#[test]
fn mixed_periods_fit_in_seconds_before_reciprocal_display() -> Result<()> {
    use lichtung_plot::{data::DataSourceInfo, units::Equivalency};
    let x = NumericValues::new("period", [1000., 1.1, 1200., 1.3])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("ms")?), Some(Unit::parse("s")?)])?;
    let result = Plot::density(x)
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result()?;
    // In seconds the samples are 1, 1.1, 1.2 and 1.3, with mean 1.15.
    assert_eq!(result.bandwidth_reference(), Some(&Unit::parse("s")?));
    close(
        result.bandwidth().unwrap(),
        (0.05_f64 / 3.).sqrt() * 4_f64.powf(-0.2),
    );
    Ok(())
}

#[test]
fn pooling_power_levels_requires_an_explicit_analysis_coordinate() -> Result<()> {
    use lichtung_plot::data::DataSourceInfo;
    let levels = NumericValues::new("power", [1., 0., 100., 20.])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mW")?), Some(Unit::parse("dBm")?)])?;
    assert!(matches!(
        Plot::density(levels.clone())
            .x_target_unit("mW")?
            .stat_result(),
        Err(lichtung_plot::Error::Data(_))
    ));
    Plot::density(levels.converted("mW")?).stat_result()?;
    Ok(())
}
