use crate::{
    coordinates::{
        Axis, AxisOptions, AxisRef, AxisSide, AxisTick, AxisWindow, SecondaryAxis, UnitTransform,
    },
    elements::{projection::CapturedSecondaryProjection, Overlay, ViewTarget},
    layout::PanelPath,
    recipe::{Recipe, RecipeFigure},
    units::{Quantity, Unit, UnitTarget},
    NumericValues, Output, Plot, Result,
};

fn scatter(values: [f64; 2]) -> Plot<crate::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("time", [1., 2.]),
        NumericValues::new("value", values),
    )
    .size(900, 550)
}

fn right(index: usize) -> AxisRef {
    AxisRef::secondary(AxisSide::Right, index)
}

fn projection(output: &Output, index: usize) -> &CapturedSecondaryProjection {
    &output
        .scene()
        .drawn_registry()
        .unwrap()
        .panel_projection(&PanelPath::root())
        .unwrap()
        .metadata
        .secondary
        .iter()
        .find(|entry| entry.axis == right(index))
        .unwrap()
        .projection
}

fn assert_temperature(output: &Output, primary: f64) -> Result<()> {
    for index in [0, 1] {
        let CapturedSecondaryProjection::Converted { transform, domain } =
            projection(output, index)
        else {
            panic!("converted axis expected");
        };
        assert!((transform.forward(primary)? - 68.).abs() < 1e-10);
        assert!((transform.inverse(68.)? - primary).abs() < 1e-10);
        assert!((domain.0 - 32.).abs() < 1e-10);
        assert!((domain.1 - 212.).abs() < 1e-10);
    }
    Ok(())
}

#[test]
fn standard_and_manual_keep_distinct_relations_after_retarget_and_replay() -> Result<()> {
    let transform = UnitTransform::affine(1.8, 32.)?;
    let plot = scatter([15., 25.])
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, transform.clone())?.result_unit("°F")?,
        )?
        .y_unit("°C")?
        .y_limits(0., 100.)
        .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "°F")?)?;
    let original = plot.render()?;
    let plot = plot.y_target_unit("K")?;
    let validate = |plot: &Plot<crate::kind::Scatter>| -> Result<()> {
        let first = plot.get_secondary_axis(&right(0))?;
        assert_eq!(first.get_transform(), Some(&transform));
        assert_eq!(first.get_input_unit().map(Unit::expression), Some("°C"));
        assert_eq!(first.get_result_unit().map(Unit::expression), Some("°F"));
        assert!(first.get_unit().is_none());
        let second = plot.get_secondary_axis(&right(1))?;
        assert!(second.get_transform().is_none());
        assert!(second.get_input_unit().is_none());
        assert_eq!(second.get_unit().map(Unit::expression), Some("°F"));
        assert_temperature(&plot.render()?, 293.15)
    };
    validate(&plot)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("temperature.toml");
    plot.recipe(&file)?;
    let recipe = Recipe::read(file)?;
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with([
        ("x", NumericValues::new("time", [1., 2.])),
        ("y", NumericValues::new("value", [10., 20.])),
    ])?
    else {
        panic!("scatter expected")
    };
    validate(&rebuilt)?;
    assert_temperature(&original, 20.)
}

#[test]
fn local_edits_preserve_role_and_physical_ticks() -> Result<()> {
    let plot = scatter([10., 20.])
        .y_unit("mm")?
        .y_limits(0., 30.)
        .secondary_axis(
            SecondaryAxis::converted_unit(AxisSide::Right, "cm")?
                .ticks(vec![AxisTick::new(2., "two cm")]),
        )?
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::affine(2., 0.)?)?
                .result_unit("s")?,
        )?
        .axis_in(
            ViewTarget::Each,
            right(0),
            AxisOptions::new().target_unit("m")?,
        )?
        .axis_in(
            ViewTarget::Each,
            right(1),
            AxisOptions::new().clear_result_unit(),
        )?;
    let root = PanelPath::root();
    assert_eq!(
        plot.get_secondary_axis_in(&root, &right(0))?
            .get_unit()
            .map(Unit::expression),
        Some("m")
    );
    assert!(plot
        .get_secondary_axis_in(&root, &right(1))?
        .get_result_unit()
        .is_none());
    let output = plot.render()?;
    let CapturedSecondaryProjection::Converted { transform, .. } = projection(&output, 0) else {
        panic!()
    };
    assert_eq!(transform.forward(20.)?.to_bits(), 0.02_f64.to_bits());
    let panel = output
        .scene()
        .drawn_registry()
        .unwrap()
        .panel_projection(&root)?;
    let secondary = panel
        .metadata
        .secondary
        .iter()
        .find(|entry| entry.axis == right(0))
        .unwrap();
    let ticks = &secondary.frozen.axis.ticks;
    assert_eq!(ticks.len(), 1);
    assert_eq!(ticks[0].position.to_bits(), 0.02_f64.to_bits());
    assert_eq!(ticks[0].label.required_source("secondary tick")?, "two cm");
    assert!(plot.get_secondary_axis(&right(2)).is_err());
    for (axis, edit) in [
        (
            right(0),
            AxisOptions::new().target_unit(UnitTarget::automatic())?,
        ),
        (right(0), AxisOptions::new().clear_target_unit()),
        (right(0), AxisOptions::new().result_unit("cm")?),
        (right(1), AxisOptions::new().unit("mm")?),
        (right(1), AxisOptions::new().target_unit("cm")?),
        (AxisRef::Y, AxisOptions::new().result_unit("mm")?),
    ] {
        assert!(plot.clone().axis_in(ViewTarget::Each, axis, edit).is_err());
    }
    assert!(plot
        .overlay_with(scatter([1., 2.]), Overlay::default().y_axis(right(0)))
        .is_err());
    Ok(())
}

#[test]
fn independent_axis_unifies_all_assigned_sources_and_ignores_primary_temperature() -> Result<()> {
    let independent = Overlay::default().y_axis(AxisSide::Right);
    let plot = scatter([15., 25.])
        .y_unit("°C")?
        .overlay_with(
            scatter([10., 20.])
                .y_unit("mm")?
                .y_limits(0., 30.)
                .y_target_unit("cm")?,
            independent.clone(),
        )?
        .overlay_with(scatter([1., 2.]).y_unit("cm")?, independent.clone())?
        .overlay_with(scatter([10., 20.]), independent.clone())?;
    let options = plot
        .get_secondary_axis(&right(0))?
        .get_independent()
        .unwrap();
    assert_eq!(options.get_unit_declaration(), Some("mm"));
    assert_eq!(options.fixed_target().map(Unit::expression), Some("cm"));
    let measured = plot.description.measured_copy()?.unwrap();
    for entry in measured.added_layers_spec() {
        let crate::builder::AddedLayerContent::Scientific(layer) = &entry.content else {
            panic!()
        };
        let column = layer.source.measurement(1).unwrap();
        assert_eq!(column.get(0), Some(Some(1.)));
        assert_eq!(column.get(1), Some(Some(2.)));
    }
    let output = plot.render()?;
    let CapturedSecondaryProjection::Independent { range, .. } = projection(&output, 0) else {
        panic!()
    };
    assert_eq!(*range, (0., 3.));
    assert!(plot
        .clone()
        .axis_in(
            ViewTarget::Each,
            right(0),
            AxisOptions::new().result_unit("cm")?
        )
        .is_err());
    assert!(plot
        .overlay_with(scatter([1., 2.]).y_unit("s")?, independent)
        .and_then(|plot| plot.render())
        .is_err());
    Ok(())
}

#[test]
fn window_and_target_share_the_candidate_reference_while_quantities_keep_their_own() -> Result<()> {
    let edit = AxisOptions::new().limits(0., 20.)?.target_unit("cm")?;
    let plot = scatter([10., 20.])
        .y_unit("mm")?
        .axis_in(ViewTarget::Each, AxisRef::Y, edit)?
        .y_target_unit("m")?;
    let output = plot.render()?;
    let panel = output
        .scene()
        .drawn_registry()
        .unwrap()
        .panel_projection(&PanelPath::root())?;
    assert_eq!(panel.projection.0.y_range(), (0., 0.2));
    let window = AxisWindow::try_from((Quantity::new(10., "mm")?, Quantity::new(2., "cm")?))?;
    let standalone = Axis::right(window.clone())?.options(AxisOptions::new().target_unit("m")?);
    assert_eq!(
        standalone
            .get_options()
            .get_physical_limits()
            .unwrap()
            .map(|(_, u)| u.map(Unit::expression)),
        [Some("mm"), Some("cm")]
    );
    assert_eq!(standalone.admit()?.range()?, (0.01, 0.02));
    let plot = plot.secondary_axis(
        SecondaryAxis::independent(AxisSide::Right).options(
            AxisOptions::new()
                .unit("mm")?
                .window(window)?
                .target_unit("cm")?,
        )?,
    )?;
    let output = plot.render()?;
    let CapturedSecondaryProjection::Independent { range, .. } = projection(&output, 0) else {
        panic!()
    };
    assert_eq!(*range, (1., 2.));
    Ok(())
}

#[test]
fn callback_uses_captured_reference_and_reciprocal_checks_the_correct_domain() -> Result<()> {
    let transform = UnitTransform::function(|x| Ok(2. * x), |x| Ok(x / 2.));
    let plot = scatter([10., 20.])
        .y_unit("°C")?
        .y_limits(1., 30.)
        .secondary_axis(SecondaryAxis::converted(
            AxisSide::Right,
            transform.clone(),
        )?)?
        .y_target_unit("K")?;
    let output = plot.render()?;
    assert!(output
        .projection_transform_ids()
        .any(|id| Some(id) == transform.transform_identity()));
    let CapturedSecondaryProjection::Converted { transform, .. } = projection(&output, 0) else {
        panic!()
    };
    assert!((transform.forward(293.15)? - 40.).abs() < 1e-10);
    assert!(plot.get_recipe().is_err());
    let invalid = scatter([-1., 2.])
        .y_unit("°C")?
        .y_limits(-1., 2.)
        .secondary_axis(SecondaryAxis::converted(
            AxisSide::Right,
            UnitTransform::reciprocal(1.)?,
        )?)?
        .y_target_unit("K")?;
    assert!(invalid.render().is_err());
    Ok(())
}

#[test]
fn independent_automatic_target_trains_on_every_layer_and_replays_local_window() -> Result<()> {
    use crate::units::UnitTargetDomain;
    let overlay = Overlay::default().y_axis(AxisSide::Right);
    let plot = scatter([15., 25.])
        .y_unit("°C")?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Right).options(
                AxisOptions::new()
                    .unit("mm")?
                    .target_unit(UnitTarget::automatic())?,
            )?,
        )?
        .overlay_with(scatter([10., 20.]), overlay.clone())?
        .overlay_with(scatter([1., 2.]).y_unit("m")?, overlay)?
        .axis_in(
            ViewTarget::Each,
            right(0),
            AxisOptions::new().window(AxisWindow::try_from((
                Quantity::new(10., "mm")?,
                Quantity::new(2., "cm")?,
            ))?)?,
        )?;
    let check = |plot: &Plot<crate::kind::Scatter>, expected: (f64, f64)| -> Result<()> {
        let output = plot.render()?;
        let CapturedSecondaryProjection::Independent { range, .. } = projection(&output, 0) else {
            panic!()
        };
        assert_eq!(*range, expected);
        Ok(())
    };
    check(&plot, (0.01, 0.02))?;
    let plot = plot.axis_in(
        ViewTarget::Each,
        right(0),
        AxisOptions::new()
            .target_unit(UnitTarget::automatic().domain(UnitTargetDomain::Visible))?,
    )?;
    check(&plot, (10., 20.))?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("rain.toml");
    plot.recipe(&file)?;
    let recipe = Recipe::read(file)?;
    let inputs = recipe
        .bindings()
        .iter()
        .map(|binding| (binding.name(), NumericValues::new("sample", [10., 20.])));
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(inputs)? else {
        panic!()
    };
    let axis = rebuilt.get_secondary_axis_in(&PanelPath::root(), &right(0))?;
    let options = axis.get_independent().unwrap();
    assert_eq!(
        options
            .get_physical_limits()
            .unwrap()
            .map(|(_, unit)| unit.map(Unit::expression)),
        [Some("mm"), Some("cm")]
    );
    assert_eq!(
        options
            .get_target_unit()
            .and_then(UnitTarget::target_domain),
        Some(UnitTargetDomain::Visible)
    );
    check(&rebuilt, (10., 20.))
}

#[test]
fn incompatible_roles_and_unknown_references_fail_before_rendering() -> Result<()> {
    let manual = SecondaryAxis::converted(AxisSide::Right, UnitTransform::affine(1., 0.)?)?;
    let mixed = scatter([10., 20.])
        .y_unit("mm")?
        .overlay(scatter([1., 2.]).y_unit("cm")?)?;
    assert!(mixed.clone().secondary_axis(manual.clone()).is_err());
    let fixed = mixed.y_target_unit("m")?.secondary_axis(manual)?;
    assert_eq!(
        fixed
            .get_secondary_axis(&right(0))?
            .get_input_unit()
            .map(Unit::expression),
        Some("m")
    );
    assert!(fixed
        .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "s")?)
        .is_err());
    assert!(scatter([0., 1.])
        .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "mm")?)?
        .render()
        .is_err());
    let plot = scatter([1., 2.])
        .y_unit("mm")?
        .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "cm")?)?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("invalid.toml");
    plot.recipe(&file)?;
    let mut doc = std::fs::read_to_string(&file)?
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let first = &mut doc["plot"]["secondary_axes"][0];
    let mut transform = toml_edit::InlineTable::new();
    transform.insert("kind", "affine".into());
    transform.insert("scale", 2.0.into());
    first["transform"] = toml_edit::value(transform);
    std::fs::write(&file, doc.to_string())?;
    assert!(Recipe::read(file).is_err());
    Ok(())
}

#[test]
fn independent_slot_captures_first_reference_without_reinterpreting_bare_layers() -> Result<()> {
    let overlay = Overlay::default().y_axis(AxisSide::Right);
    let plot = scatter([1., 2.])
        .y_unit("s")?
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right).limits(0., 30.)?)?
        .overlay_with(scatter([10., 20.]).y_unit("mm")?, overlay.clone())?
        .axis_in(
            ViewTarget::Each,
            right(0),
            AxisOptions::new().target_unit("cm")?,
        )?;
    let options = plot
        .get_secondary_axis(&right(0))?
        .get_independent()
        .unwrap();
    assert!(options.get_unit().is_none());
    assert_eq!(
        options.get_physical_limits().unwrap()[1]
            .1
            .map(Unit::expression),
        Some("mm")
    );
    let output = plot.render()?;
    let CapturedSecondaryProjection::Independent { range, .. } = projection(&output, 0) else {
        panic!()
    };
    assert_eq!(*range, (0., 3.));
    let bare = plot.overlay_with(scatter([1., 2.]), overlay)?;
    assert!(bare.render().is_err());
    bare.axis_in(ViewTarget::Each, right(0), AxisOptions::new().unit("mm")?)?
        .render()?;
    Ok(())
}

#[test]
fn facet_controls_keep_physical_positions_on_their_own_panel() -> Result<()> {
    use crate::layout::{FacetLayout, FacetScales};
    let source = scatter([10., 20.]).y_unit("mm")?.y_limits(0., 30.);
    let figure = Plot::facet_series([("left", &source), ("right", &source)], FacetLayout::row())?
        .facet_scales(FacetScales::FreeY)?
        .size(1300, 560)
        .axis_in(
            ViewTarget::facet("left"),
            AxisRef::Y,
            AxisOptions::new().target_unit("cm")?.limits(0., 4.)?,
        )?
        .axis_in(
            ViewTarget::facet("left"),
            AxisRef::Y,
            AxisOptions::new().target_unit("m")?,
        )?;
    let output = figure.render()?;
    let registry = output.scene().drawn_registry().unwrap();
    for (name, expected) in [("left", (0., 0.04)), ("right", (0., 30.))] {
        let path = PanelPath::root().facet(name);
        let panel = registry.panel_projection(&path)?;
        assert_eq!(panel.projection.0.y_range(), expected);
        assert!(figure.get_panel(&path)?.get_y_target_unit().is_none());
    }
    Ok(())
}

#[test]
fn spectral_secondary_projects_decreasing_endpoints_and_replays_each_tick() -> Result<()> {
    let eq = crate::units::Equivalency::spectral();
    let observed = scatter([500., 600.]).y_unit("nm")?.y_limits(400., 800.);
    assert!(observed
        .clone()
        .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "Hz")?)
        .is_err());
    let plot = observed
        .secondary_axis(SecondaryAxis::converted_unit_with(
            AxisSide::Right,
            "Hz",
            eq,
        )?)?
        .secondary_axis(
            SecondaryAxis::converted_unit(AxisSide::Right, "nm")?.ticks(vec![
                AxisTick::new(400., "short"),
                AxisTick::new(800., "long"),
            ]),
        )?
        .axis_in(
            ViewTarget::Each,
            right(1),
            AxisOptions::new().target_unit_with("Hz", eq)?,
        )?;
    let file = tempfile::tempdir()?;
    let path = file.path().join("spectral.toml");
    plot.recipe(&path)?;
    let RecipeFigure::Scatter(rebuilt) = Recipe::read(path)?.build_with([
        ("x", NumericValues::new("time", [1., 2.])),
        ("y", NumericValues::new("wavelength", [500., 600.])),
    ])?
    else {
        panic!()
    };
    for plot in [plot, rebuilt] {
        let output = plot.render()?;
        let panel = output
            .scene()
            .drawn_registry()
            .unwrap()
            .panel_projection(&PanelPath::root())?;
        for i in [0, 1] {
            assert_eq!(
                plot.get_secondary_axis_in(&PanelPath::root(), &right(i))?
                    .get_equivalency(),
                Some(eq)
            );
            let selected = panel
                .select_axes(None, Some(&right(i)))?
                .effective_projection(&panel.projection.0)?;
            for (nm, hz) in [
                (400., 749_481_145_000_000.),
                (500., 599_584_916_000_000.),
                (800., 374_740_572_500_000.),
            ] {
                let primary = panel.projection.0.try_project(1., nm)?;
                let secondary = selected.try_project(1., hz)?;
                assert!((primary.1 - secondary.1).abs() < 1e-8);
            }
        }
        let ticks = &panel.metadata.secondary[1].frozen.axis.ticks;
        assert_eq!(ticks[0].label.required_source("low frequency")?, "long");
        assert_eq!(ticks[1].label.required_source("high frequency")?, "short");
    }
    Ok(())
}

#[test]
fn free_facet_targets_follow_original_rows_and_independent_quantities() -> Result<()> {
    use crate::layout::{FacetScales, FacetSpec};
    let values = NumericValues::new("temperature", [0., 20., 30., 40.]).unit("°C")?;
    let plot = Plot::scatter(NumericValues::new("x", [1., 2., 1., 2.]), values.clone())
        .size(1100, 500)
        .facet(
            FacetSpec::column(crate::CategoryValues::new("key", ["a", "a", "b", "b"])?)
                .scales(FacetScales::FreeY),
        )
        .y_limits(0., 100.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Right)
                .options(AxisOptions::new().unit("mm")?.limits(0., 50.)?)?,
        )?
        .axis_in(
            ViewTarget::facet("b"),
            AxisRef::Y,
            AxisOptions::new().target_unit("°F")?,
        )?
        .axis_in(
            ViewTarget::facet("b"),
            right(0),
            AxisOptions::new().target_unit("cm")?,
        )?;
    let output = plot.render()?;
    for (key, temp, rain) in [("a", (0., 100.), (0., 50.)), ("b", (32., 212.), (0., 5.))] {
        let panel = output
            .scene()
            .drawn_registry()
            .unwrap()
            .panel_projection(&PanelPath::root().facet(key))?;
        assert_eq!(panel.projection.0.y_range(), temp);
        let CapturedSecondaryProjection::Independent { range, .. } =
            &panel.metadata.secondary[0].projection
        else {
            panic!()
        };
        assert_eq!(*range, rain);
    }
    assert_eq!(plot.get_y_unit().map(Unit::expression), Some("°C"));
    assert_eq!(
        plot.description.measurement(1).unwrap().get(2),
        values.get(2)
    );
    assert_eq!(
        plot.description.measurement(1).unwrap().source_slot(2),
        values.source_slot(2)
    );
    assert!(plot
        .axis_in(
            ViewTarget::facet("b"),
            AxisRef::Y,
            AxisOptions::new().unit("°F")?
        )
        .is_err());
    Ok(())
}

#[test]
fn secondary_canvas_domain_uses_local_units_while_ticks_need_one_representation() -> Result<()> {
    use crate::{scales::RangeShare, Canvas};
    let panel = |unit, window| {
        let mut axis = AxisOptions::new().unit(unit)?;
        if let Some(max) = window {
            axis = axis.limits(0., max)?;
        }
        scatter([15., 25.])
            .y_unit("°C")?
            .secondary_axis(SecondaryAxis::independent(AxisSide::Right).options(axis)?)
    };
    let page = |mode| {
        Canvas::grid(1, 2)?
            .panel(0, 0, panel("mm", Some(50.))?)?
            .name_panel(0, 0, "a")?
            .panel(0, 1, panel("cm", None)?)?
            .name_panel(0, 1, "b")?
            .size(1150, 520)
            .range_group_with(right(0), mode, ["a", "b"])
    };
    let output = page(RangeShare::Domain)?.render()?;
    for (key, upper) in [((0, 0), 50.), ((0, 1), 5.)] {
        let panel = output
            .scene()
            .drawn_registry()
            .unwrap()
            .panel_projection(&PanelPath::from(key))?;
        let CapturedSecondaryProjection::Independent { range, .. } =
            &panel.metadata.secondary[0].projection
        else {
            panic!()
        };
        assert_eq!(*range, (0., upper));
    }
    assert!(page(RangeShare::Ticks)
        .and_then(|canvas| canvas.render())
        .is_err());
    Ok(())
}
