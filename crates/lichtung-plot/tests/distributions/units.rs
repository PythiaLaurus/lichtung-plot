use lichtung_plot::{
    data::{DataPayload, SourceRows},
    plots::{HistogramGeometry, HistogramInput},
    stats::{
        Bandwidth, BinField, DensityField, HistogramBins, HistogramStat, ScientificResult,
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
fn explicit_density_unit_overrides_the_reciprocal_of_the_bin_axis() -> Result<()> {
    let bins = HistogramGeometry::bins(
        NumericValues::new("lower", [0.]).unit("mm")?,
        NumericValues::new("upper", [4.]),
        NumericValues::new("height", [0.25]).unit("1/mm")?,
        HistogramStat::Density,
    );
    let result = Plot::histogram(HistogramInput::geometry(bins))
        .x_target_unit("cm")?
        .y_target_unit("1/mm")?
        .stat_result()?;
    let bins = result.geometry().get_bins();
    check(bins.bin_upper(), &[0.4], "cm");
    check(bins.bin_height(), &[0.25], "1/mm");
    Ok(())
}

#[test]
fn a_display_window_cannot_remove_an_observation_from_a_source_width_bin() -> Result<()> {
    let values = NumericValues::new("distance", [0., 4., 20.]).unit("mm")?;
    let plot = Plot::histogram(HistogramInput::samples(values))
        .source_rows(SourceRows::new([10, 13, 19])?)
        .bins(HistogramBins::Width(10.))
        .stat(HistogramStat::Density)
        .x_target_unit("cm")?
        .x_limits(0., 1.);
    let run = plot.render_with_results()?;
    let ScientificResult::Histogram(result) = run.results()[0].value() else {
        panic!("expected histogram")
    };
    // The observation at 20 mm belongs to the second bin, outside the viewport.
    check(
        numeric(result.bins(), BinField::Density),
        &[2. / 3., 1. / 3.],
        "1/cm",
    );
    let members = result.bins().get_members(BinField::Count)?;
    let second = members[1].as_ref().unwrap().entries()[0].members().unwrap();
    assert_eq!(second[0].row_id(), Some(19));
    Ok(())
}

#[test]
fn fahrenheit_offset_applies_only_to_the_kernel_coordinates() -> Result<()> {
    let result = Plot::density(NumericValues::new("temperature", [-1., 1.]).unit("°C")?)
        .bandwidth(Bandwidth::Absolute(1.))
        .grid(NumericValues::new("grid", [0., 1.]))?
        .x_target_unit("°F")?
        .stat_result()?;
    check(
        numeric(result.fields(), DensityField::X),
        &[32., 33.8],
        "°F",
    );
    // Both samples are one bandwidth from 0 °C. The density there is φ(1) / 1.8.
    let density = numeric(result.fields(), DensityField::Density);
    let expected = (-0.5_f64).exp() / (1.8 * std::f64::consts::TAU.sqrt());
    close(density.get(0).flatten().unwrap(), expected);
    assert!(density
        .get_unit()
        .unwrap()
        .same_representation(&Unit::parse("1/Δ°F")?));
    close(result.display_bandwidth().unwrap(), 1.8);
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
fn marginal_dots_share_the_joint_measurements_and_keep_sample_members() -> Result<()> {
    use lichtung_plot::{
        coordinates::Orientation,
        data::PanelData,
        elements::ElementRole,
        layout::{MarginalRegion, PanelPath},
    };
    let plot = Plot::marginal(
        NumericValues::new("time", [1., f64::NAN, 2., 4., 8., 16.]),
        NumericValues::new("length", [100., 999., 300., 120., 400., 800.]).unit("mm")?,
    )
    .source_rows(SourceRows::new([10, 11, 12, 13, 14, 15])?)
    .y_target_unit("cm")?
    .right(|p: &PanelData| Plot::dotplot(p.value()?).quantiles(4))?
    .top(|p: &PanelData| {
        Plot::dotplot(p.value()?)
            .orientation(Orientation::Vertical)
            .quantiles(4)
    })?
    .size(840, 660);
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let frame = plot.render_for_picking()?;
    let dots = |path: &PanelPath| {
        frame
            .elements()
            .iter()
            .filter(|e| e.panel() == path && e.role() == ElementRole::Point)
            .collect::<Vec<_>>()
    };
    let (xs, ys) = (dots(&top), dots(&right));
    assert_eq!((xs.len(), ys.len()), (4, 4));
    let values = [11., 21., 35., 60.];
    for (i, x) in [1.5, 3., 6., 12.].into_iter().enumerate() {
        let (px, py) = frame.project_in(&joint, (x, values[i]))?.unwrap();
        let a = xs[i].ink_bounds().unwrap();
        let b = ys[i].ink_bounds().unwrap();
        // Allow subpixel rounding in the marker path.
        assert!((a.left() + a.width() / 2. - px).abs() < 1e-6);
        assert!((b.top() + b.height() / 2. - py).abs() < 1e-6);
        let point = ys[i].data_position().unwrap();
        close(point.get_y().get_numeric_value().unwrap(), values[i]);
        assert!(point
            .get_y()
            .get_unit()
            .unwrap()
            .same_representation(&Unit::parse("cm")?));
        assert!(point.get_x().get_unit().is_none());
    }
    let run = plot.render_with_results()?;
    let entry = run.results().iter().find(|e| e.panel() == &right).unwrap();
    let ScientificResult::QuantileDots(result) = entry.value() else {
        panic!("expected quantile dots")
    };
    check(result.values(), &values, "cm");
    let members = result.members(0)?.unwrap();
    let rows = members.entries()[0].members().unwrap();
    assert_eq!(
        rows.iter()
            .map(lichtung_plot::data::SourceMember::row_id)
            .collect::<Vec<_>>(),
        [Some(10), Some(12), Some(13), Some(14), Some(15)]
    );
    Ok(())
}

#[test]
fn marginal_rugs_follow_the_paired_rows_on_both_edges() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisSide,
        data::PanelData,
        elements::ElementRole,
        layout::{MarginalRegion, PanelPath},
    };
    let frame = Plot::marginal(
        NumericValues::new("time", [2., f64::NAN, 5., 19.]),
        NumericValues::new("length", [80., 500., 10., 30.]).unit("mm")?,
    )
    .source_rows(SourceRows::new([10, 11, 12, 13])?)
    .y_target_unit("cm")?
    .top(|p: &PanelData| Ok(Plot::rugplot(p.value()?).side(AxisSide::Left)))?
    .right(|p: &PanelData| Ok(Plot::rugplot(p.value()?)))?
    .size(840, 660)
    .render_for_picking()?;
    let joint = PanelPath::root().marginal(MarginalRegion::Joint);
    for region in [MarginalRegion::Top, MarginalRegion::Right] {
        let path = PanelPath::root().marginal(region);
        let mut ticks = frame
            .elements()
            .iter()
            .filter(|e| e.panel() == &path && e.role() == ElementRole::Rug);
        for (id, x, y) in [(10, 2., 8.), (12, 5., 1.), (13, 19., 3.)] {
            let tick = ticks.next().unwrap();
            let b = tick.ink_bounds().unwrap();
            let (px, py) = frame.project_in(&joint, (x, y))?.unwrap();
            if region == MarginalRegion::Top {
                assert!(b.height() > b.width());
                close(b.left() + b.width() / 2., px);
            } else {
                assert!(b.width() > b.height());
                close(b.top() + b.height() / 2., py);
            }
            assert_eq!(tick.source_rows().unwrap().as_slice(), [id]);
        }
        assert!(ticks.next().is_none());
    }
    Ok(())
}

#[test]
fn a_density_limit_follows_changes_to_the_measurement_unit() -> Result<()> {
    use lichtung_plot::layout::LayoutNode;
    fn upper(nodes: &[LayoutNode]) -> Option<f64> {
        nodes.iter().find_map(|node| {
            node.y_physical_limits()
                .map(|(_, hi)| hi)
                .or_else(|| upper(node.children()))
        })
    }
    // The authored limit is 0.8/mm, even after changing the target twice.
    let plot = Plot::density(NumericValues::new("length", [2., 3., 5.]).unit("mm")?)
        .y_limits(0., 0.8)
        .x_target_unit("cm")?;
    let before = plot.render()?;
    let after = plot.x_target_unit("m")?.render()?;
    close(upper(after.layout_report()?.nodes()).unwrap(), 800.);
    close(upper(before.layout_report()?.nodes()).unwrap(), 8.);
    Ok(())
}

#[test]
fn overlaid_curves_use_their_own_source_units_for_density_conversion() -> Result<()> {
    let left = Plot::density_curve(
        NumericValues::new("x", [0., 10.]).unit("mm")?,
        NumericValues::new("density", [0., 0.2]).unit("1/mm")?,
    );
    let right = Plot::density_curve(
        NumericValues::new("x", [0., 1.]).unit("cm")?,
        NumericValues::new("density", [2., 0.]).unit("1/cm")?,
    );
    let run = left
        .x_target_unit("cm")?
        .overlay(right)?
        .render_with_results()?;
    let curves: Vec<_> = run
        .results()
        .iter()
        .filter_map(|entry| match entry.value() {
            ScientificResult::Density(result) => {
                Some(numeric(result.fields(), DensityField::Density))
            }
            _ => None,
        })
        .collect();
    assert_eq!(curves.len(), 2);
    check(curves[0], &[0., 2.], "1/cm");
    check(curves[1], &[2., 0.], "1/cm");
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
