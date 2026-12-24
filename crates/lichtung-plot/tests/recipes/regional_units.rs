use lichtung_plot::{
    data::{DataPayload, DataRole, RawKey, SourceRows},
    layout::{MarginalRegion, PanelPath},
    plots::DensityResult,
    stats::DensityField,
    units::{Equivalency, UnitTarget},
    NumericValues as N, Plot, Result,
};

fn field(result: &DensityResult, field: DensityField) -> &N {
    let DataPayload::Numeric(column) = result.fields().values(field).unwrap() else {
        panic!("numeric KDE field")
    };
    column
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12 * b.abs().max(1.), "{a} vs {b}");
}

#[test]
fn targeting_a_numeric_matrix_key_leaves_its_string_twin_alone() -> Result<()> {
    let plot = Plot::matrix(vec![
        N::new("length", [10., 20., 40.])
            .with_field_key(RawKey::from(7), "length")
            .unit("mm")?,
        N::new("time", [1., 2., 4.])
            .with_field_key(RawKey::from("7"), "time")
            .unit("s")?,
    ])
    .matrix_target_unit(7, "cm")?;
    let diagonal = plot.stat_result_in(&PanelPath::root().matrix(7, 7))?;
    assert_eq!(
        field(&diagonal, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "cm"
    );
    assert!(plot.get_matrix_target_unit("7")?.is_none());
    Ok(())
}

#[test]
fn temperature_bandwidth_converts_as_a_difference_on_the_right_strip() -> Result<()> {
    let native = Plot::marginal(
        N::new("x", [1., 2., 3.]),
        N::new("temperature", [0., 20., 30.]).unit("°C")?,
    );
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let celsius = native.stat_result_in(&right)?.bandwidth().unwrap();
    let fahrenheit = native
        .y_target_unit("°F")?
        .stat_result_in(&right)?
        .bandwidth()
        .unwrap();
    close(fahrenheit, 1.8 * celsius);
    Ok(())
}

#[test]
fn a_right_strip_shares_only_the_measurement_axis() -> Result<()> {
    use lichtung_plot::data::PanelData;
    let frame = Plot::marginal(
        N::new("length", [1., 2., 3.]),
        N::new("time", [1., 2., 3.]).unit("s")?,
    )
    .y_target_unit("ms")?
    .right(|s: &PanelData| {
        Ok(Plot::scatter(
            s.value()?,
            N::new("mass", [0.5, 1., 2.]).unit("kg")?,
        ))
    })?
    .render_for_picking()?;
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let point = frame
        .project_in(
            &PanelPath::root().marginal(MarginalRegion::Joint),
            (2., 2000.),
        )?
        .unwrap();
    let strip = frame.project_in(&right, (1., 2000.))?.unwrap();
    close(point.1, strip.1);
    assert!(frame
        .hit_test(strip)?
        .iter()
        .any(|hit| hit.panel() == &right));
    Ok(())
}

#[test]
fn automatic_marginal_units_exclude_unpaired_outliers() -> Result<()> {
    let plot = Plot::marginal(
        N::new("length", [0.001, 0.002, 0.004, 5000.]).unit("m")?,
        N::new("response", [1., 4., 2., f64::NAN]),
    )
    .x_target_unit(UnitTarget::automatic())?;
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let result = plot.stat_result_in(&top)?;
    assert_eq!(
        field(&result, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "mm"
    );
    Ok(())
}

#[test]
fn a_converted_grid_must_still_have_distinct_nodes() -> Result<()> {
    let cold = N::new("temperature", [0., 1e-15, 2e-15]).unit("°C")?;
    let other = N::new("t", [1., 2., 3.]).unit("s")?;
    let diagonal = PanelPath::root().matrix("temperature", "temperature");
    let plot = Plot::matrix(vec![cold, other]);
    plot.stat_result_in(&diagonal)?;
    assert!(plot
        .matrix_target_unit("temperature", "K")?
        .stat_result_in(&diagonal)
        .is_err());
    Ok(())
}

#[test]
fn extracted_pair_overlay_retains_the_original_variable_units() -> Result<()> {
    use lichtung_plot::elements::Overlay;
    let pair = PanelPath::root().matrix("x", "y");
    let matrix = Plot::matrix(vec![
        N::new("x", [10., 20., 40.]),
        N::new("y", [1., 2., 4.]),
    ])
    .matrix_unit("x", "mm")?
    .matrix_unit("y", "s")?
    .matrix_target_unit("x", "m")?;
    let plot = Plot::scatter(
        N::new("x", [1., 2., 4.]).unit("cm")?,
        N::new("y", [1., 2., 4.]).unit("s")?,
    )
    .x_target_unit("cm")?
    .overlay_with(matrix, Overlay::default().source_panel(pair).name("pair"))?;
    let pair_ref = plot.element_ref("pair")?;
    let layer = plot.read_element(&pair_ref)?;
    assert_eq!(
        layer
            .values(DataRole::X)?
            .info()
            .unit()
            .unwrap()
            .expression(),
        "mm"
    );
    let frame = plot.render_for_picking()?;
    let point = frame.project_in(&PanelPath::root(), (2., 2.))?.unwrap();
    // The matrix point at 20 mm and the primary point at 2 cm coincide.
    let hits = frame.hit_test(point)?;
    assert!(hits
        .iter()
        .any(|hit| hit.layer_slot() == Some(lichtung_plot::elements::LayerSlot::Added(0))));
    Ok(())
}

#[test]
fn a_matrix_diagonal_overlay_uses_the_reciprocal_length_unit() -> Result<()> {
    use lichtung_plot::elements::{Overlay, ViewTarget};
    let diagonal = PanelPath::root().matrix("length", "length");
    let overlay = Plot::scatter(
        N::new("distance", [0.02]).unit("m")?,
        N::new("p", [0.01]).unit("1/mm")?,
    )
    .source_rows(SourceRows::new([130])?);
    let frame = Plot::matrix(vec![
        N::new("length", [10., 20., 40.]).unit("mm")?,
        N::new("time", [1., 2., 4.]).unit("s")?,
    ])
    .matrix_target_unit("length", "cm")?
    .overlay_with(
        overlay,
        Overlay::target(ViewTarget::panel(diagonal.clone())),
    )?
    .render_for_picking()?;
    let position = frame.project_in(&diagonal, (2., 0.1))?.unwrap();
    assert!(frame.hit_test(position)?.iter().any(|hit| hit
        .source_rows()
        .is_some_and(|rows| rows.as_slice() == [130])));
    Ok(())
}

#[test]
fn a_mounted_pair_contributes_to_the_diagonal_prefix() -> Result<()> {
    let child = Plot::scatter(
        N::new("other", [2000.]).unit("mm")?,
        N::new("time", [2.]).unit("s")?,
    );
    let plot = Plot::matrix(vec![
        N::new("length", [0.1, 0.2, 0.4]).unit("m")?,
        N::new("time", [1., 2., 4.]).unit("s")?,
    ])
    .matrix_target_unit("length", UnitTarget::automatic())?
    .pair_mark("length", "time", child)?;
    let diagonal = plot.stat_result_in(&PanelPath::root().matrix("length", "length"))?;
    assert_eq!(
        field(&diagonal, DensityField::X)
            .get_unit()
            .unwrap()
            .expression(),
        "m"
    );
    Ok(())
}

#[test]
fn a_reciprocal_axis_reverses_the_density_and_applies_the_jacobian() -> Result<()> {
    let plot = Plot::marginal(
        N::new("x", [1., 2., 3.]),
        N::new("period", [2., 2.1, 2.2]).unit("s")?,
    );
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let native = plot.stat_result_in(&right)?;
    let hz = plot
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .stat_result_in(&right)?;
    let times = field(&native, DensityField::X);
    let last = times.len() - 1;
    let t = times.get(last).flatten().unwrap();
    let p = field(&native, DensityField::Density)
        .get(last)
        .flatten()
        .unwrap();
    close(
        field(&hz, DensityField::X).get(0).flatten().unwrap(),
        1. / t,
    );
    close(
        field(&hz, DensityField::Density).get(0).flatten().unwrap(),
        p * t * t,
    );
    Ok(())
}

#[test]
fn a_spectral_conversion_rejects_a_kernel_crossing_zero() -> Result<()> {
    let plot = Plot::matrix(vec![
        N::new("wave", [1., 20., 50.]).unit("nm")?,
        N::new("y", [1., 2., 3.]),
    ])
    .matrix_target_unit_with("wave", "Hz", Equivalency::spectral())?;
    assert!(plot
        .stat_result_in(&PanelPath::root().matrix("wave", "wave"))
        .is_err());
    Ok(())
}

#[test]
fn a_decreasing_density_axis_preserves_member_order_within_the_selected_group() -> Result<()> {
    use lichtung_plot::{data::GroupKey, CategoryValues};
    let plot = Plot::matrix(vec![
        N::new("wave", [500., 540., 505., 550.]).unit("nm")?,
        N::new("t", [1., 2., 4., 5.]),
    ])
    .group(CategoryValues::new("arm", ["a", "b", "a", "b"])?)
    .source_rows(SourceRows::new([11, 12, 13, 14])?)
    .matrix_target_unit_with("wave", "Hz", Equivalency::spectral())?;
    let curve = plot.stat_result_group(
        &PanelPath::root().matrix("wave", "wave"),
        &GroupKey::single("a"),
    )?;
    let members = curve.members(0)?.unwrap();
    assert!(members.entries()[0]
        .members()
        .unwrap()
        .iter()
        .map(|v| v.row_id().unwrap())
        .eq([11, 13]));
    Ok(())
}
