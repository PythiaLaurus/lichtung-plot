use super::*;
use lichtung_plot::{
    layout::LayoutNode,
    units::{Unit, UnitTarget},
    Output, Result,
};

fn measured_panel(output: &Output) -> Result<&LayoutNode> {
    fn visit(nodes: &[LayoutNode]) -> Option<&LayoutNode> {
        nodes.iter().find_map(|node| {
            if node.y_unit().is_some() {
                Some(node)
            } else {
                visit(node.children())
            }
        })
    }
    Ok(visit(output.layout_report()?.nodes()).expect("physical panel"))
}

fn distance(ys: [f64; 2]) -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("time", [0., 1.]),
        NumericValues::new("distance", ys),
    )
}

#[test]
fn a_window_keeps_the_unit_in_effect_when_it_was_set() -> Result<()> {
    let output = distance([10., 15.])
        .y_unit("mm")?
        .y_target_unit("cm")?
        .y_limits(0., 2.)
        .y_target_unit("m")?
        .render()?;
    assert_eq!(
        measured_panel(&output)?.y_physical_limits(),
        Some((0., 0.02))
    );
    Ok(())
}

fn mixed_lengths() -> Result<NumericValues> {
    use lichtung_plot::data::DataSourceInfo;
    NumericValues::new("distance", [10., 2.])
        .with_source(DataSourceInfo::direct_fields(vec![1, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mm")?), Some(Unit::parse("cm")?)])
}

#[test]
fn reordered_values_use_the_unit_of_their_source_column() -> Result<()> {
    let cm = mixed_lengths()?.select(&[1, 0])?.converted("cm")?;
    assert_eq!(cm.iter().collect::<Vec<_>>(), [Some(2.), Some(1.)]);
    Ok(())
}

#[test]
fn a_bare_tick_cannot_guess_between_two_source_units() -> Result<()> {
    let line = Plot::line(NumericValues::new("step", [0., 1.]), mixed_lengths()?)
        .y_target_unit(UnitTarget::automatic())?
        .y_ticks(vec![(1., lichtung_plot::Text::from("one"))]);
    let error = line.render().unwrap_err();
    assert!(error.to_string().contains("ambiguous physical"), "{error}");
    Ok(())
}

#[test]
fn a_shared_range_aligns_equal_lengths_across_different_panel_units() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        layout::{PanelPath, RectRef},
        scales::RangeShare,
        Canvas,
    };

    let frame = Canvas::grid(1, 2)?
        .panel(0, 0, distance([10., 20.]).y_unit("mm")?)?
        .name_panel(0, 0, "left")?
        .panel(0, 1, distance([1., 4.]).y_unit("cm")?)?
        .name_panel(0, 1, "right")?
        .range_group_with(AxisRef::Y, RangeShare::Domain, ["left", "right"])?
        .render_for_picking()?;
    let fraction = |key: &str, value| -> Result<f64> {
        let rect = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(key))?;
        let (_, y) = frame
            .project_in(&PanelPath::from(key), (0.5, value))?
            .expect("in range");
        Ok((y - rect.top()) / rect.height())
    };
    assert!((fraction("left", 20.)? - fraction("right", 2.)?).abs() < 1e-7);
    Ok(())
}

#[test]
fn spectral_conversion_reverses_the_window_endpoints() -> Result<()> {
    let output = distance([500., 600.])
        .y_unit("nm")?
        .y_limits(400., 800.)
        .y_target_unit_with("Hz", lichtung_plot::units::Equivalency::spectral())?
        .render()?;
    assert_eq!(
        measured_panel(&output)?.y_physical_limits(),
        Some((374_740_572_500_000., 749_481_145_000_000.))
    );
    Ok(())
}

#[test]
fn a_distant_value_outside_the_window_does_not_set_a_visible_prefix() -> Result<()> {
    use lichtung_plot::units::UnitTargetDomain;
    let output = distance([0.001, 2500.])
        .y_unit("m")?
        .y_limits(0.001, 0.003)
        .y_target_unit(UnitTarget::automatic().domain(UnitTargetDomain::Visible))?
        .render()?;
    assert_eq!(
        measured_panel(&output)?.y_unit().unwrap().expression(),
        "mm"
    );
    Ok(())
}

#[test]
fn a_recipe_preserves_the_pressure_reference_of_the_authored_window() -> Result<()> {
    use lichtung_plot::recipe::{Recipe, RecipeFigure};

    let time = NumericValues::new("time", [0., 1.]);
    let pressure = NumericValues::new("pressure", [20., 200.]);
    let plot = Plot::line(time.clone(), pressure.clone())
        .y_unit("µPa")?
        .y_target_unit("dB_SPL_20uPa")?
        .y_limits(0., 20.)
        .y_target_unit("dB_SPL_1uPa")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pressure.toml");
    plot.get_recipe()?.write(&path)?;
    let RecipeFigure::Line(line) =
        Recipe::read(&path)?.build_with([("x", &time), ("y", &pressure)])?
    else {
        panic!("expected line")
    };
    // The lower limit still represents 20 µPa, now relative to 1 µPa.
    let low = measured_panel(&line.render()?)?
        .y_physical_limits()
        .unwrap()
        .0;
    assert!((low - 20. * 20_f64.log10()).abs() < 1e-13);
    Ok(())
}

#[test]
fn opening_and_closing_ticks_report_their_own_converted_price() -> Result<()> {
    use lichtung_plot::{
        elements::ElementRole,
        plots::{MarkWidth, OhlcStyle},
    };

    let frame = Plot::ohlc(
        NumericValues::new("time", [1.]),
        NumericValues::new("open", [12.]).unit("m")?,
        NumericValues::new("high", [18.]).unit("m")?,
        NumericValues::new("low", [11.]).unit("m")?,
        NumericValues::new("close", [1400.]).unit("cm")?,
    )
    .style(OhlcStyle::Ticks)
    .bar_width(MarkWidth::px(32.)?)
    .y_target_unit("cm")?
    .render_for_picking()?;
    for (role, price) in [
        (ElementRole::OpenTick, 1200.),
        (ElementRole::CloseTick, 1400.),
    ] {
        let position = frame
            .elements()
            .iter()
            .find(|item| item.role() == role)
            .and_then(|item| item.data_position())
            .expect("tick with a price");
        assert_eq!(position.as_numeric(), Some([1., price]));
        assert_eq!(position.get_y().get_unit(), Some(&Unit::parse("cm")?));
    }
    Ok(())
}
