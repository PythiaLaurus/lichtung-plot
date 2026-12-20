use super::*;
use lichtung_plot::{layout::LayoutNode, units::Quantity, Output, Result};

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
fn coaxes_use_the_same_positions_and_keep_the_original_measurements() -> Result<()> {
    let a = distance([10., 20.]).x_unit("s")?.y_unit("mm")?;
    let b = distance([1., 2.]).x_unit("s")?.y_unit("cm")?;
    let shared = a.clone().y_target_unit("cm")?.overlay(b.clone())?;
    let reference = b.clone().overlay(b.clone())?;
    let plot = render_svg(&shared, "unit-positions")?;
    let expected = render_svg(&reference, "unit-reference")?;
    assert!(plot.contains("Distance (cm)"));
    let positions = |doc: &str| {
        doc.lines()
            .filter(|line| line.starts_with("<polyline "))
            .filter_map(|line| {
                line.split_once("points=\"")?
                    .1
                    .split_once('"')
                    .map(|s| s.0.to_owned())
            })
            .collect::<Vec<_>>()
    };
    let marks = positions(&plot);
    assert!(marks.len() >= 2);
    assert_eq!(marks, positions(&expected));
    assert_eq!(a.get_y_unit_declaration(), Some("mm"));
    assert_eq!(shared.get_y_unit_declaration(), Some("mm"));
    assert!(a.clone().overlay(b).and_then(|p| p.render()).is_err());
    assert!(a.clone().y_target_unit("s").is_err());
    assert!(a.clone().y_unit("cm").is_err());
    assert!(distance([1., 2.]).y_target_unit("cm")?.render().is_err());
    let bare = distance([10., 20.]).x_unit("s")?;
    assert!(a.overlay(bare)?.render().is_ok());
    Ok(())
}

#[test]
fn physical_limits_capture_the_reference_at_the_time_of_the_edit() -> Result<()> {
    let p = distance([1., 15.]).y_unit("mm")?;
    let first = p.clone().y_limits(0., 20.).y_target_unit("cm")?;
    let second = p.clone().y_target_unit("cm")?.y_limits(0., 20.);
    let quantity = p
        .y_limits(Quantity::new(0., "cm")?, Quantity::new(200., "mm")?)
        .y_target_unit("cm")?;
    assert_eq!(
        first.get_y_physical_limits().unwrap()[1]
            .1
            .unwrap()
            .expression(),
        "mm"
    );
    assert_eq!(
        second.get_y_physical_limits().unwrap()[1]
            .1
            .unwrap()
            .expression(),
        "cm"
    );
    let frozen = first.render()?;
    let window = |output: &Output| -> Result<_> {
        Ok(measured_panel(output)?
            .y_physical_limits()
            .expect("captured window")
            .1
            .to_bits())
    };
    assert_eq!(window(&frozen)?, 2.0_f64.to_bits());
    assert_eq!(window(&second.render()?)?, 20.0_f64.to_bits());
    assert_eq!(window(&quantity.render()?)?, 20.0_f64.to_bits());
    assert_eq!(
        window(&first.y_target_unit("m")?.render()?)?,
        0.02_f64.to_bits()
    );
    assert_eq!(
        window(&second.y_target_unit("m")?.render()?)?,
        0.2_f64.to_bits()
    );
    assert_eq!(window(&frozen)?, 2.0_f64.to_bits());
    assert_eq!(
        measured_panel(&frozen)?.y_unit().unwrap().expression(),
        "cm"
    );
    Ok(())
}

#[test]
fn column_units_are_not_labels_and_follow_source_selections() -> Result<()> {
    let source =
        NumericValues::nullable("temperature", [None, Some(32.), Some(-40.), Some(f64::NAN)])
            .unit("degF")?;
    let selected = source.select(&[2, 0, 1, 3])?;
    let converted = selected.converted("degC")?;
    assert_eq!(converted.source_slot(0), selected.source_slot(0));
    assert_eq!(converted.get(0), Some(Some(-40.)));
    assert_eq!(converted.get(1), Some(None));
    assert_eq!(converted.get(2), Some(Some(0.)));
    assert!(converted.get(3).flatten().unwrap().is_nan());
    assert_eq!(source.get(1), Some(Some(32.)));
    let line = Plot::line(
        NumericValues::new("time", [0., 1.]),
        source.select(&[1, 2])?,
    );
    assert!(line.clone().y_unit("degC").is_err());
    let title = line.y_target_unit("degC")?.y_label("Sample temperature");
    let doc = render_svg(title, "physical-explicit-title")?;
    assert!(doc.contains("Sample temperature"));
    assert!(!doc.contains("Sample temperature ("));
    Ok(())
}

#[test]
fn full_recipe_keeps_definitions_and_authored_tick_references() -> Result<()> {
    use lichtung_plot::{
        data::DataRole,
        recipe::{Recipe, RecipeFigure},
        units::{UnitRegistry, UnitTarget, UnitTargetDomain},
    };
    let registry = UnitRegistry::standard()
        .define("lab_pitch", Quantity::new(0.5, "mm")?)?
        .define("unused_unit", Quantity::new(1., "g")?)?;
    let pitch = registry.parse("lab_pitch")?;
    let x = NumericValues::new("time", [1., 2.]);
    let y = NumericValues::new("distance", [25., 35.]);
    let plot = Plot::line(x.clone(), y.clone())
        .x_unit("s")?
        .x_target_unit(UnitTarget::automatic().domain(UnitTargetDomain::Visible))?
        .y_unit(&pitch)?
        .y_limits(Quantity::new(10., "mm")?, Quantity::new(2., "cm")?)
        .y_ticks(vec![
            (22., lichtung_plot::Text::from("first")),
            (38., lichtung_plot::Text::from("last")),
        ])
        .y_target_unit("cm")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("physical.toml");
    plot.get_recipe()?.write(&path)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(!text.contains("unused_unit"));
    assert!(text.contains("lab_pitch"));
    let RecipeFigure::Line(rebuilt) = Recipe::read(&path)?.build_with([("x", &x), ("y", &y)])?
    else {
        panic!("line recipe");
    };
    assert_eq!(rebuilt.get_y_unit(), Some(&pitch));
    assert_eq!(rebuilt.get_x_target_unit(), plot.get_x_target_unit());
    let original = rebuilt.data(DataRole::Y)?;
    assert_eq!(original.info().unit(), Some(&pitch));
    assert_eq!(original.numeric()?.get(0), Some(Some(25.)));
    let frozen = rebuilt.render()?;
    assert_eq!(measured_panel(&frozen)?.y_physical_limits(), Some((1., 2.)));
    let retargeted = rebuilt.y_target_unit("mm")?;
    assert_eq!(
        measured_panel(&retargeted.render()?)?.y_physical_limits(),
        Some((10., 20.))
    );
    std::fs::write(&path, text.replace("scientific-1:", "unknown-profile:"))?;
    assert!(Recipe::read(&path).is_err());
    Ok(())
}

#[test]
fn mixed_fields_convert_by_source_slot_after_selection() -> Result<()> {
    use lichtung_plot::{
        data::{DataSourceInfo, RawKey},
        units::Unit,
    };
    let origin =
        DataSourceInfo::direct_fields(vec![2, 2], Some(vec![RawKey::from("a"), RawKey::from("b")]));
    let columns = NumericValues::nullable("distance", [Some(10.), Some(1.), None, Some(2.)])
        .with_source(origin)?
        .with_column_units(vec![Some(Unit::parse("mm")?), Some(Unit::parse("cm")?)])?;
    let reordered = columns.select(&[3, 1, 0, 2, 3])?.converted("cm")?;
    assert_eq!(
        reordered.iter().collect::<Vec<_>>(),
        [Some(2.), Some(1.), Some(1.), None, Some(2.)]
    );
    assert_eq!(reordered.source_slot(4), Some(3));
    assert_eq!(columns.get(0), Some(Some(10.)));
    assert!(columns.clone().unit("cm").is_err());
    use lichtung_plot::coordinates::{AxisInterval, TickGeneration, TickRequirement, TickSpace};
    let plot = Plot::line(
        NumericValues::new("sample", [0., 1., 3.]),
        columns.select(&[0, 1, 3])?,
    )
    .y_target_unit(lichtung_plot::units::UnitTarget::automatic())?;
    let ticks = vec![(10., lichtung_plot::Text::from("ten"))];
    for ambiguous in [
        plot.clone().y_ticks(ticks.clone()),
        plot.clone().y_breaks([AxisInterval::open(12., 15.)?])?,
        plot.clone().y_tick_generation(TickGeneration::interval(
            5.,
            0.,
            TickSpace::Data,
            TickRequirement::Preferred,
        )?),
    ] {
        let error = ambiguous
            .render()
            .err()
            .expect("missing physical reference");
        assert!(error.to_string().contains("ambiguous physical"), "{error}");
    }
    let concrete = plot
        .y_target_unit("mm")?
        .y_ticks(ticks)
        .y_target_unit("cm")?;
    concrete.render()?;
    let missing = NumericValues::new("partial", [1., 2.])
        .with_source(DataSourceInfo::direct_fields(vec![1, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mm")?), None])?;
    assert!(missing.converted("cm").is_err());
    Ok(())
}

#[test]
fn canvas_domain_is_shared_in_physical_coordinates_and_ticks_use_one_target() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        layout::{PanelPath, RectRef},
        scales::RangeShare,
        units::UnitTarget,
        Canvas,
    };
    let page = |a, b, mode| {
        Canvas::grid(1, 2)?
            .panel(0, 0, a)?
            .name_panel(0, 0, "left")?
            .panel(0, 1, b)?
            .name_panel(0, 1, "right")?
            .size(960, 440)
            .range_group_with(AxisRef::Y, mode, ["left", "right"])
    };
    let a = distance([10., 20.]).y_unit("mm")?;
    let b = distance([1., 4.]).y_unit("cm")?;
    let position = |a, b, left_y, right_y| -> Result<()> {
        let frame = page(a, b, RangeShare::Domain)?.render_for_picking()?;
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
        let left = fraction("left", left_y)?;
        let right = fraction("right", right_y)?;
        assert!((left - right).abs() < 1e-7, "{left} vs {right}");
        Ok(())
    };
    position(a.clone(), b.clone(), 20., 2.)?;
    position(
        a.clone().y_limits(0., 50.),
        b.clone().y_limits(0., 5.),
        20.,
        2.,
    )?;
    assert!(page(
        a.clone().y_limits(0., 50.),
        b.clone().y_limits(0., 50.),
        RangeShare::Domain
    )?
    .render()
    .is_err());
    assert!(page(
        a.clone(),
        distance([1., 2.]).y_unit("s")?,
        RangeShare::Domain
    )?
    .render()
    .is_err());
    // Only the member that requested an automatic target receives it.
    // Both train on the same range, with the fixed cm member defining
    // the visible window despite the large data beyond it.
    let fixed = distance([1., 400_000.])
        .y_unit("cm")?
        .y_target_unit("cm")?
        .y_limits(0., 4.);
    let automatic = distance([0.01, 3_000.]).y_unit("m")?;
    position(
        fixed.clone(),
        automatic.clone().y_target_unit(UnitTarget::automatic())?,
        2.,
        0.00002,
    )?;
    position(
        fixed,
        automatic.y_target_unit(
            UnitTarget::automatic().domain(lichtung_plot::units::UnitTargetDomain::Visible),
        )?,
        2.,
        20.,
    )?;
    assert!(page(a.clone(), b, RangeShare::Ticks)?.render().is_err());
    let shared = page(
        a.y_target_unit(UnitTarget::automatic())?,
        distance([1., 3.])
            .y_unit("km")?
            .y_target_unit(UnitTarget::automatic())?,
        RangeShare::Ticks,
    )?
    .render()?;
    assert_eq!(
        measured_panel(&shared)?.y_unit().unwrap().expression(),
        "km"
    );
    Ok(())
}

#[test]
fn spectral_axis_reorders_endpoints_and_keeps_the_selected_relation_local() -> Result<()> {
    use lichtung_plot::{
        recipe::{Recipe, RecipeFigure},
        units::Equivalency,
    };
    let relation = Equivalency::spectral();
    let x = NumericValues::new("time", [0., 1.]);
    let y = NumericValues::new("wavelength", [500., 600.]);
    let observed = Plot::line(x.clone(), y.clone()).y_unit("nm")?;
    assert!(observed.clone().y_target_unit("Hz").is_err());
    let display = observed
        .clone()
        .y_limits(400., 800.)
        .y_ticks(vec![
            (500., lichtung_plot::Text::from("green")),
            (600., lichtung_plot::Text::from("orange")),
        ])
        .y_target_unit_with("Hz", relation)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("spectral.toml");
    display.get_recipe()?.write(&path)?;
    let RecipeFigure::Line(rebuilt) = Recipe::read(&path)?.build_with([("x", &x), ("y", &y)])?
    else {
        panic!("expected line")
    };
    assert_eq!(rebuilt.get_y_equivalency(), Some(relation));
    let output = rebuilt.render()?;
    let expected = Some((374_740_572_500_000., 749_481_145_000_000.));
    assert_eq!(measured_panel(&output)?.y_physical_limits(), expected);
    let frequency_window = rebuilt
        .clone()
        .y_limits(374_740_572_500_000., 749_481_145_000_000.)
        .clear_y_target_unit()?;
    frequency_window.get_recipe()?.write(&path)?;
    let RecipeFigure::Line(reloaded) = Recipe::read(&path)?.build_with([("x", &x), ("y", &y)])?
    else {
        panic!("expected line")
    };
    assert_eq!(reloaded.get_y_equivalency(), None);
    assert_eq!(
        measured_panel(&reloaded.render()?)?.y_physical_limits(),
        Some((400., 800.))
    );
    let restored = rebuilt.clear_y_target_unit()?;
    assert_eq!(restored.get_y_equivalency(), None);
    assert_eq!(
        measured_panel(&restored.render()?)?.y_physical_limits(),
        Some((400., 800.))
    );
    let snapshot = y.unit("nm")?.converted_with("Hz", relation)?;
    assert_eq!(snapshot.get(0), Some(Some(599_584_916_000_000.)));
    assert!(distance([0., 500.])
        .y_unit("nm")?
        .y_target_unit_with("Hz", relation)?
        .render()
        .is_err());
    assert!(observed.y_target_unit_with("s", relation).is_err());
    Ok(())
}

#[test]
fn automatic_display_uses_the_current_selection_and_visible_physical_range() -> Result<()> {
    use lichtung_plot::{
        data::DataSourceInfo,
        units::{Unit, UnitTarget, UnitTargetDomain},
    };
    let fields = NumericValues::new("length", [1., 2., 1e9, 2e9])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mm")?), Some(Unit::parse("cm")?)])?;
    let selected = Plot::line(
        NumericValues::new("step", [0., 1.]),
        fields.select(&[0, 1])?,
    )
    .y_target_unit(UnitTarget::automatic())?
    .render()?;
    assert_eq!(
        measured_panel(&selected)?.y_unit().unwrap().expression(),
        "mm"
    );
    let base = distance([0.001, 2500.]).y_unit("m")?.y_limits(0.001, 0.003);
    let full = base
        .clone()
        .y_target_unit(UnitTarget::automatic())?
        .render()?;
    let visible = base
        .y_target_unit(UnitTarget::automatic().domain(UnitTargetDomain::Visible))?
        .render()?;
    assert_eq!(measured_panel(&full)?.y_unit().unwrap().expression(), "km");
    assert_eq!(
        measured_panel(&visible)?.y_unit().unwrap().expression(),
        "mm"
    );
    Ok(())
}

#[test]
fn automatic_zero_domain_uses_the_family_reference_in_either_field_order() -> Result<()> {
    use lichtung_plot::{
        data::DataSourceInfo,
        units::{Unit, UnitTarget},
    };
    let zeros = |a: &str, b: &str| -> Result<Output> {
        let fields = NumericValues::new("length", [0., -0.])
            .with_source(DataSourceInfo::direct_fields(vec![1, 2], None))?
            .with_column_units(vec![Some(Unit::parse(a)?), Some(Unit::parse(b)?)])?;
        Plot::line(NumericValues::new("step", [0., 1.]), fields)
            .y_target_unit(UnitTarget::automatic())?
            .render()
    };
    for (a, b, expected) in [
        ("mm", "cm", "m"),
        ("cm", "mm", "m"),
        ("mm", "mm", "mm"),
        ("mg", "g", "kg"),
    ] {
        assert_eq!(
            measured_panel(&zeros(a, b)?)?
                .y_unit()
                .unwrap()
                .expression(),
            expected
        );
    }
    Ok(())
}

#[test]
fn semantic_units_round_trip_without_granting_a_physical_calibration() -> Result<()> {
    use lichtung_plot::{
        recipe::{Recipe, RecipeFigure},
        units::{Unit, UnitTarget},
    };
    let x = NumericValues::new("position", [0., 1.]);
    let y = NumericValues::new("rate", [1000., 3000.]);
    let measured = Plot::line(x.clone(), y.clone())
        .x_unit("px")?
        .y_unit("baud")?
        .y_target_unit("kBd")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("signals.toml");
    measured.get_recipe()?.write(&path)?;
    let RecipeFigure::Line(rebuilt) = Recipe::read(&path)?.build_with([("x", &x), ("y", &y)])?
    else {
        panic!("expected line")
    };
    let frame = rebuilt.render()?;
    let panel = measured_panel(&frame)?;
    assert_eq!(panel.x_unit().unwrap().expression(), "px");
    assert_eq!(panel.y_unit().unwrap().expression(), "kBd");
    assert_eq!(rebuilt.get_y_unit_declaration(), Some("baud"));
    assert!(rebuilt.clone().y_target_unit("bit/s").is_err());
    assert!(rebuilt.x_target_unit("CSS_px").is_err());
    for (name, other) in [
        ("px", "m"),
        ("dpi", "ppi"),
        ("bpp", "bit"),
        ("slpm", "L/min"),
        ("month", "s"),
        ("RIU", "absorbance_unit"),
        ("statC", "C"),
        ("bohr", "m"),
        ("inHg_60F", "inHg_0C"),
    ] {
        let unit = Unit::parse(name)?;
        let target = UnitTarget::automatic().resolve(&unit, (1., 2.))?;
        assert!(unit.converter_to(&target).is_ok(), "{name}");
        assert!(
            unit.converter_to(&Unit::parse(other)?).is_err(),
            "{name} to {other}"
        );
    }
    for (value, from, to, expected) in [
        (1., "US_therm", "J", 105_480_400.),
        (1., "EC_therm", "J", 105_506_000.),
        (1., "FDA_cup", "mL", 240.),
        (1., "US_cup", "mL", 236.588_236_5),
        (1., "imperial_cup", "mL", 284.130_625),
        (254., "ppi", "ppcm", 100.),
        (1., "ftHg_32F", "inHg_0C", 12.),
        (1., "D", "C*m", 3.335_640_951_981_521e-30),
        (1., "a0", "bohr", 1.),
        (1., "Bd", "symbol/s", 1.),
        (1., "planck_length/planck_time", "m/s", 299_792_458.),
    ] {
        assert_eq!(
            Quantity::new(value, from)?.to(to)?.value().to_bits(),
            f64::to_bits(expected),
            "{from} to {to}"
        );
    }
    Ok(())
}

#[test]
fn a_sound_level_replays_its_own_reference_and_the_window_reference() -> Result<()> {
    use lichtung_plot::{
        recipe::{Recipe, RecipeFigure},
        units::{LogKind, Unit, UnitRegistry},
    };
    let x = NumericValues::new("time", [0., 1.]);
    let y = NumericValues::new("pressure", [20., 200.]);
    let registry = UnitRegistry::standard().define("probe_step", Quantity::new(0.5, "µPa")?)?;
    let reference = Quantity::new(10., registry.parse("probe_step")?)?;
    let target = Unit::log_level("SPL", reference, LogKind::RmsSoundPressure)?;
    let measured = Plot::line(x.clone(), y.clone())
        .y_unit("µPa")?
        .y_target_unit("dB_SPL_20uPa")?
        .y_limits(0., 20.)
        .y_target_unit(target.clone())?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("acoustics.toml");
    measured.get_recipe()?.write(&path)?;
    let RecipeFigure::Line(rebuilt) = Recipe::read(&path)?.build_with([("x", &x), ("y", &y)])?
    else {
        panic!("expected line")
    };
    let frozen = rebuilt.render()?;
    let panel = measured_panel(&frozen)?;
    assert_eq!(panel.y_unit(), Some(&target));
    let (low, high) = panel.y_physical_limits().unwrap();
    assert!((low - 12.041_199_826_559_248).abs() < 1e-13);
    assert!((high - 32.041_199_826_559_25).abs() < 1e-13);
    let water = rebuilt.y_target_unit("dB_SPL_1uPa")?.render()?;
    let (low, high) = measured_panel(&water)?.y_physical_limits().unwrap();
    assert!((low - 26.020_599_913_279_625).abs() < 1e-13);
    assert!((high - 46.020_599_913_279_625).abs() < 1e-13);
    assert_eq!(panel.y_unit(), Some(&target));
    let text = std::fs::read_to_string(&path)?;
    for invalid in [
        text.replace("4024000000000000", "0000000000000000"),
        text.replace("rms_sound_pressure", "rms_voltage"),
        text.replace("bits =", "factor = 10, bits ="),
    ] {
        assert_ne!(invalid, text);
        std::fs::write(&path, invalid)?;
        assert!(Recipe::read(&path)
            .and_then(|r| r.build_with([("x", &x), ("y", &y)]))
            .is_err());
    }
    Ok(())
}

#[test]
fn named_levels_preserve_their_signal_and_reference_in_recipes() -> Result<()> {
    use lichtung_plot::recipe::{Recipe, RecipeFigure};
    for (signal, target, reference, wrong) in [
        ("mV", "dBu_audio", 775., "dBu_field"),
        ("µV/m", "dBu_field", 1., "dBµV"),
        ("µV", "dBµV", 1., "dBµW"),
        ("µW", "dBµW", 1., "dBu_audio"),
    ] {
        let x = NumericValues::new("time", [0., 1.]);
        let y = NumericValues::new("signal", [reference, reference * 10.]);
        let measured = Plot::line(x.clone(), y.clone())
            .y_unit(signal)?
            .y_limits(reference, reference * 10.)
            .y_target_unit(target)?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("signal.toml");
        measured.get_recipe()?.write(&path)?;
        let RecipeFigure::Line(rebuilt) =
            Recipe::read(&path)?.build_with([("x", &x), ("y", &y)])?
        else {
            panic!("expected line")
        };
        let output = rebuilt.render()?;
        let panel = measured_panel(&output)?;
        assert_eq!(panel.y_unit().unwrap().expression(), target);
        let upper = if signal == "µW" { 10. } else { 20. };
        assert_eq!(panel.y_physical_limits(), Some((0., upper)));
        assert!(rebuilt.clone().y_target_unit("dBu").is_err());
        assert!(rebuilt.y_target_unit(wrong).is_err());
    }
    Ok(())
}
