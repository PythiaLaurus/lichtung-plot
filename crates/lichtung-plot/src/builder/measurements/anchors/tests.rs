use super::*;
use crate::{
    coordinates::{AxisRef, DataCoordinate, Transform2D},
    data::AxisValues,
    elements::{Element, ElementKind, GuideGeometry, GuideSpec, Layer, PlotTextAnnotation},
    recipe::{Recipe, RecipeFigure},
    text::{
        position::{Coordinate, Position},
        TextCoordinate, TextPosition,
    },
    units::Quantity,
    Plot,
};

fn el(plot: &PlotDescription, i: usize) -> &Element {
    &plot.added_layers_spec()[i].as_authored().unwrap().elements[0]
}
fn guide(plot: &PlotDescription, i: usize) -> GuideGeometry {
    *el(plot, i).get_guide().unwrap().geometry()
}

#[test]
fn target_order_quantities_and_pending_anchors_survive_a_full_file() -> Result<()> {
    let pitch = crate::units::UnitRegistry::standard()
        .define("lab_pitch", Quantity::new(0.5, "mm")?)?
        .parse("lab_pitch")?;
    let annotation = PlotTextAnnotation::at(
        TextPosition::new(
            TextCoordinate::data(DataCoordinate::numeric(Quantity::new(400., &pitch)?)?),
            TextCoordinate::data_area_fraction(0.25)?,
        ),
        "reference",
    )?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .guide(GuideSpec::vertical(20.))
        .x_unit("mm")?
        .y_unit("degC")?
        .x_target_unit("cm")?
        .guide(GuideSpec::vertical(20.))
        .guide(GuideSpec::vertical(Quantity::new(20., "mm")?))
        .guide_x_band(Quantity::new(20., "mm")?, Quantity::new(3., "cm")?)?
        .text_annotation(annotation)
        .add(Element::rect(1., 20., Quantity::new(5., "mm")?, 2.)?)?
        .x_target_unit("m")?
        .x_limits(0., 0.4)
        .y_target_unit("degF")?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("anchors.toml");
    p.get_recipe()?.write(&file)?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(&file)?.build()? else {
        panic!("drawing")
    };
    for plot in [&p, &rebuilt] {
        let original = &plot.description;
        let copy = original.measured_copy()?.unwrap();
        assert_eq!(guide(&copy, 0), GuideGeometry::Vertical { x: 0.02 });
        assert_eq!(guide(&copy, 1), GuideGeometry::Vertical { x: 0.2 });
        assert_eq!(guide(&copy, 2), GuideGeometry::Vertical { x: 0.02 });
        assert_eq!(
            guide(&copy, 3),
            GuideGeometry::XBand {
                lower: 0.02,
                upper: 0.03
            }
        );
        let Position::Coordinates(x, y) = &el(&copy, 4).get_at().unwrap().0 else {
            panic!("anchor")
        };
        let Coordinate::Data(x) = &x.0 else {
            panic!("x")
        };
        assert_eq!(x.get_numeric_value(), Some(0.2));
        let Position::Coordinates(x, _) = &el(original, 4).get_at().unwrap().0 else {
            panic!("anchor")
        };
        let Coordinate::Data(x) = &x.0 else {
            panic!("x")
        };
        assert_eq!(x.get_unit(), Some(&pitch));
        assert_eq!(*y, TextCoordinate::data_area_fraction(0.25)?);
        let ElementKind::Rect {
            x,
            y,
            width,
            height,
        } = el(&copy, 5).kind()
        else {
            panic!("rect")
        };
        assert_eq!((*x, *y, *width, *height), (0.01, 68., 0.005, 3.6));
        assert_eq!(guide(original, 0), GuideGeometry::Vertical { x: 20. });
        assert_eq!(
            el(original, 1).get_geometry_units()[0][0]
                .unwrap()
                .expression(),
            "cm"
        );
        assert_eq!(
            el(original, 5).get_geometry_units()[0][1]
                .unwrap()
                .expression(),
            "mm"
        );
    }
    Ok(())
}

#[test]
fn device_offsets_blends_and_local_symbols_are_not_physical_lengths() -> Result<()> {
    let mixed = Transform2D::blend(Transform2D::data(), Transform2D::panel())?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("degC")?
        .add(
            Element::rect(10., 0.25, 20., 0.5)?
                .transform(mixed)
                .offset(4., 7.)?,
        )?
        .add(
            Element::group([Element::rect(1., 2., 3., 4.)?])
                .at((Quantity::new(1., "cm")?, 20.), Transform2D::data())?,
        )?
        .add(
            Element::bracket((10., Quantity::new(32., "degF")?), (30., 20.))?
                .bracket_depth_px(12.)?,
        )?
        .x_target_unit("cm")?
        .y_target_unit("degF")?;
    let copy = p.description.measured_copy()?.unwrap();
    let ElementKind::Rect {
        x,
        y,
        width,
        height,
    } = el(&copy, 0).kind()
    else {
        panic!("rect")
    };
    assert_eq!((*x, *y, *width, *height), (1., 0.25, 2., 0.5));
    assert_eq!(el(&copy, 0).offset, Some((4., 7.)));
    assert_eq!(el(&copy, 1).at.as_ref().unwrap().0, (1., 68.));
    let ElementKind::Group { children } = el(&copy, 1).kind() else {
        panic!("group")
    };
    let ElementKind::Rect {
        x,
        y,
        width,
        height,
    } = children[0].kind()
    else {
        panic!("local rect")
    };
    assert_eq!((*x, *y, *width, *height), (1., 2., 3., 4.));
    let ElementKind::Bracket { spec } = el(&copy, 2).kind() else {
        panic!("bracket")
    };
    let [a, b] = spec.endpoints.as_ref().unwrap();
    assert_eq!(a.as_numeric(), Some([1., 32.]));
    assert_eq!(b.as_numeric(), Some([3., 68.]));
    assert_eq!(spec.bracket_depth_px, Some(12.));
    Ok(())
}

#[test]
fn bound_columns_use_their_sources_and_inline_geometry_takes_the_target() -> Result<()> {
    let layer = Layer::new([Element::line()])
        .x(NumericValues::new("x", [10., 20.]))?
        .y(NumericValues::new("y", [0.01, 0.02]).unit("m")?)?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("mm")?
        .x_target_unit("cm")?
        .y_target_unit("cm")?
        .add(layer)?
        .add(Element::segment_xy(10., 20., 30., 40.)?)?
        .x_target_unit("m")?;
    let copy = p.description.measured_copy()?.unwrap();
    let layer = copy.added_layers_spec()[0].as_authored().unwrap();
    let values = |v: &Option<AxisValues>| {
        v.as_ref()
            .unwrap()
            .as_numeric()
            .unwrap()
            .iter()
            .flatten()
            .collect::<Vec<_>>()
    };
    assert_eq!(values(&layer.x), [0.01, 0.02]);
    assert_eq!(values(&layer.y), [1., 2.]);
    let ElementKind::Segment { x0, y0, .. } = el(&copy, 1).kind() else {
        panic!("segment")
    };
    assert_eq!(x0.as_deref(), Some([0.1].as_slice()));
    assert_eq!(y0.as_deref(), Some([20.].as_slice()));
    let layer = p.description.added_layers_spec()[0].as_authored().unwrap();
    assert_eq!(values(&layer.x), [10., 20.]);
    assert_eq!(values(&layer.y), [0.01, 0.02]);
    Ok(())
}

#[test]
fn incompatible_units_are_not_discarded() -> Result<()> {
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .guide(GuideSpec::vertical(Quantity::new(2., "s")?));
    assert!(p.description.measured_copy().is_err());
    assert!(Element::text("device")
        .at((Quantity::new(2., "s")?, 0.), Transform2D::panel_px())
        .is_err());
    let no_axis = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(Element::point_at(Quantity::new(10., "mm")?, 0.)?)?;
    assert!(no_axis.description.measured_copy().is_err());
    Ok(())
}

#[test]
fn automatic_selection_uses_only_participating_data_geometry() -> Result<()> {
    use crate::{elements::GuideRangeEffect, units::UnitTarget};
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("m")?
        .x_target_unit(UnitTarget::automatic())?
        .add(Element::point_at(0.002, 0.)?)?
        .add(Element::point_at(2000., 0.)?.transform(Transform2D::panel_px()))?
        .guide(GuideSpec::vertical(30.));
    let first = p.description.measured_copy()?.unwrap();
    assert_eq!(
        first.x_axis_spec().effective_unit().unwrap().expression(),
        "mm"
    );
    assert_eq!(guide(&first, 2), GuideGeometry::Vertical { x: 30000. });
    let second = p
        .guide(GuideSpec::vertical(2.).range_effect(GuideRangeEffect::Include))
        .description
        .measured_copy()?
        .unwrap();
    assert_eq!(
        second.x_axis_spec().effective_unit().unwrap().expression(),
        "m"
    );
    Ok(())
}

#[test]
fn line_anchor_and_direction_are_independent_points_and_differences() -> Result<()> {
    use crate::elements::InfiniteLineSpec;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("degC")?
        .guide(GuideSpec::line_direction(
            (Quantity::new(1., "cm")?, 20.),
            (10., 2.),
        )?)
        .x_target_unit("cm")?
        .y_target_unit("degF")?;
    let copy = p.description.measured_copy()?.unwrap();
    let GuideGeometry::Infinite {
        anchor, definition, ..
    } = guide(&copy, 0)
    else {
        panic!("line")
    };
    assert_eq!(anchor, (1., 68.));
    assert_eq!(definition, InfiniteLineSpec::Direction((1., 3.6)));
    Ok(())
}

#[test]
fn bound_drawing_supplies_a_unique_reference_but_mixed_automatic_inputs_do_not() -> Result<()> {
    use crate::units::UnitTarget;
    let series = |unit: &str| {
        Layer::new([Element::line()])
            .x(NumericValues::new("x", [10., 20.]).unit(unit)?)?
            .y(NumericValues::new("y", [1., 2.]))
    };
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(series("mm")?)?
        .guide(GuideSpec::vertical(20.));
    let second = p
        .clone()
        .x_target_unit("cm")?
        .description
        .measured_copy()?
        .unwrap();
    assert_eq!(guide(&second, 1), GuideGeometry::Vertical { x: 2. });
    let mixed = p
        .add(series("cm")?)?
        .x_target_unit(UnitTarget::automatic())?;
    assert!(mixed
        .clone()
        .guide(GuideSpec::vertical(20.))
        .description
        .measured_copy()
        .is_err());
    let measured = mixed
        .guide(GuideSpec::vertical(Quantity::new(20., "mm")?))
        .description
        .measured_copy()?
        .unwrap();
    let unit = measured.x_axis_spec().effective_unit().unwrap();
    let expected = Unit::parse("mm")?.converter_to(unit)?.convert(20.)?;
    assert_eq!(guide(&measured, 3), GuideGeometry::Vertical { x: expected });
    Ok(())
}

#[test]
fn paths_clips_and_projected_directions_follow_their_own_spaces() -> Result<()> {
    use crate::{
        coordinates::DataClip,
        elements::{InfiniteLineSpec, LineSpace, Path2D},
    };
    let path = Path2D::rect(10., 20., 20., 30.)?;
    let layer = Layer::new([Element::path(path.clone())]).clip(DataClip::path(path)?)?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("mm")?
        .add(layer)?
        .guide(GuideSpec::line_direction((10., 20.), (1., 2.))?.space(LineSpace::Projected))
        .x_target_unit("cm")?;
    let copy = p.description.measured_copy()?.unwrap();
    let expected = Some((1., 20., 3., 50.));
    assert_eq!(el(&copy, 0).get_path().unwrap().bounds(), expected);
    let DataClip::Path { shape, .. } = &copy.added_layers_spec()[0].as_authored().unwrap().clip
    else {
        panic!("clip")
    };
    assert_eq!(shape.to_path2d().bounds(), expected);
    let GuideGeometry::Infinite {
        anchor, definition, ..
    } = guide(&copy, 1)
    else {
        panic!("line")
    };
    assert_eq!(anchor, (1., 20.));
    assert_eq!(definition, InfiniteLineSpec::Direction((1., 2.)));
    Ok(())
}

#[test]
fn projection_uses_the_frozen_panel_unit() -> Result<()> {
    let p = Plot::scatter(
        NumericValues::new("x", [0., 20.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_unit("mm")?
    .x_target_unit("cm")?
    .y_unit("mm")?;
    let panel = p.clone().render_for_picking()?;
    let next = p.x_target_unit("m")?.render_for_picking()?;
    let expected = panel.project((1., 5.))?.unwrap();
    let point = || Ok::<_, crate::Error>((Quantity::new(10., "mm")?, Quantity::new(0.5, "cm")?));
    assert_eq!(next.project(point()?)?, next.project((0.01, 5.))?);
    assert_eq!(panel.project(point()?)?, Some(expected));
    assert!(panel.project((Quantity::new(1., "s")?, 5.)).is_err());
    Ok(())
}

#[test]
fn only_live_bare_sources_follow_host_redeclarations() -> Result<()> {
    use crate::data::DataRole;
    let series = Layer::new([Element::line()])
        .x(NumericValues::new("x", [10., 20.]))?
        .y(NumericValues::new("y", [0.01, 0.02]).unit("m")?)?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("mm")?
        .y_target_unit("cm")?
        .add_named(series, "series")?
        .guide(GuideSpec::vertical(10.));
    let root = p.element_ref("series")?;
    let snapshot = p.read_element(&root)?;
    let p = p.clear_x_unit()?.x_unit("cm")?.x_target_unit("m")?;
    let current = p.read_element(&root)?;
    assert_eq!(
        snapshot
            .numeric(DataRole::X)?
            .get_unit()
            .unwrap()
            .expression(),
        "mm"
    );
    assert_eq!(
        current
            .numeric(DataRole::X)?
            .get_unit()
            .unwrap()
            .expression(),
        "cm"
    );
    assert_eq!(
        current
            .numeric(DataRole::Y)?
            .get_unit()
            .unwrap()
            .expression(),
        "m"
    );
    let copy = p.description.measured_copy()?.unwrap();
    assert_eq!(guide(&copy, 1), GuideGeometry::Vertical { x: 0.01 });
    let source = copy.added_layers_spec()[0].as_authored().unwrap();
    assert_eq!(
        source.x.as_ref().unwrap().as_numeric().unwrap().get(0),
        Some(Some(0.1))
    );
    Ok(())
}

#[test]
fn transform_operands_use_the_frame_on_each_side_of_projection() -> Result<()> {
    use crate::coordinates::Affine2D;
    let shift = Affine2D::translate(10., 2.)?;
    let transform = Transform2D::data().before(shift).after(shift);
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("degC")?
        .add(Element::point_at(Quantity::new(1., "cm")?, 20.)?.transform(transform))?
        .x_target_unit("cm")?
        .y_target_unit("degF")?;
    let copy = p.description.measured_copy()?.unwrap();
    let t = el(&copy, 0).get_transform().unwrap();
    assert_eq!(t.before_affines(), [Affine2D::translate(1., 3.6)?]);
    assert_eq!(t.after_affines(), [shift]);
    Ok(())
}

#[test]
fn reciprocal_extents_ribbons_and_columns_keep_endpoint_semantics() -> Result<()> {
    use crate::units::Equivalency;
    let r = Equivalency::period_frequency();
    let layer = Layer::new([Element::ribbon_template()])
        .x(NumericValues::new("x", [2., 4.]).unit("s")?)?
        .lower(NumericValues::new("lo", [1000., 2000.]).unit("ms")?)?
        .upper(NumericValues::new("hi", [4., 8.]).unit("s")?)?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("s")?
        .y_unit("s")?
        .guide_x_band(2., 4.)?
        .add(Element::rect(2., 2., Quantity::new(2000., "ms")?, 6.)?)?
        .add(Element::ribbon_xy([1., 2.], [1., 2.], [4., 8.])?)?
        .add(layer)?
        .x_target_unit_with("Hz", r)?
        .y_target_unit_with("Hz", r)?;
    let copy = p.description.measured_copy()?.unwrap();
    assert_eq!(
        guide(&copy, 0),
        GuideGeometry::XBand {
            lower: 0.25,
            upper: 0.5
        }
    );
    let ElementKind::Rect {
        x,
        y,
        width,
        height,
    } = el(&copy, 1).kind()
    else {
        panic!("rect")
    };
    assert_eq!((*x, *y, *width, *height), (0.25, 0.125, 0.25, 0.375));
    let ElementKind::Ribbon {
        lower: Some(lo),
        upper: Some(hi),
        ..
    } = el(&copy, 2).kind()
    else {
        panic!("ribbon")
    };
    assert_eq!(lo, &[0.25, 0.125]);
    assert_eq!(hi, &[1., 0.5]);
    let bound = copy.added_layers_spec()[3].as_authored().unwrap();
    assert_eq!(bound.lower.as_ref().unwrap().get(0), Some(Some(0.25)));
    assert_eq!(bound.upper.as_ref().unwrap().get(0), Some(Some(1.)));
    assert_eq!(
        bound.x.as_ref().unwrap().as_numeric().unwrap().get(0),
        Some(Some(0.5))
    );
    Ok(())
}

#[test]
fn spectral_equivalency_is_local_and_frozen() -> Result<()> {
    use crate::units::Equivalency;
    let plot = Plot::scatter(
        NumericValues::new("x", [400., 600.]),
        NumericValues::new("y", [0., 1.]),
    )
    .x_unit("nm")?
    .x_target_unit_with("Hz", Equivalency::spectral())?
    .guide(GuideSpec::vertical(Quantity::new(500., "nm")?))
    .guide(GuideSpec::vertical(5e14));
    let copy = plot.description.measured_copy()?.unwrap();
    assert_eq!(
        guide(&copy, 0),
        GuideGeometry::Vertical {
            x: 599_584_916_000_000.
        }
    );
    assert_eq!(guide(&copy, 1), GuideGeometry::Vertical { x: 5e14 });
    let panel = plot.render_for_picking()?;
    let point = panel.project((Quantity::new(500., "nm")?, 0.5))?;
    assert!(point.is_some());
    assert_eq!(point, panel.project((599_584_916_000_000., 0.5))?);
    assert!(panel.project((5e14, Quantity::new(500., "nm")?)).is_err());
    Ok(())
}

#[test]
fn nonlinear_conversion_cannot_rescale_a_constant_direction_or_curved_path() -> Result<()> {
    use crate::{elements::Path2D, units::Equivalency};
    let base = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("s")?;
    for (p, reason) in [
        (
            base.clone()
                .guide(GuideSpec::line_direction((1., 1.), (1., 1.))?),
            "difference",
        ),
        (
            base.add(Element::path(Path2D::rect(1., 1., 2., 2.)?))?,
            "path",
        ),
    ] {
        let p = p.x_target_unit_with("Hz", Equivalency::period_frequency())?;
        let error = p.description.measured_copy().err().unwrap().to_string();
        assert!(
            error.contains("affine") && error.contains(reason),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn cleared_display_keeps_local_relations_in_recipes() -> Result<()> {
    use crate::units::Equivalency;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("s")?
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .guide_x_band(0.25, 0.5)?
        .guide(GuideSpec::line_through(
            (0.25, 1.),
            (Quantity::new(0.25, "s")?, 1.),
        )?)
        .add(Element::point_at(0.25, 1.)?)?
        .clear_x_target_unit()?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("retarget.toml");
    p.get_recipe()?.write(&file)?;
    let RecipeFigure::Drawing(rebuilt) = Recipe::read(&file)?.build()? else {
        panic!("drawing")
    };
    for p in [p, rebuilt] {
        let copy = p.description.measured_copy()?.unwrap();
        assert_eq!(
            guide(&copy, 0),
            GuideGeometry::XBand {
                lower: 2.,
                upper: 4.
            }
        );
        let GuideGeometry::Infinite {
            anchor, definition, ..
        } = guide(&copy, 1)
        else {
            panic!("guide through two points")
        };
        assert_eq!(anchor, (4., 1.));
        assert_eq!(
            definition,
            crate::elements::InfiniteLineSpec::Through((0.25, 1.))
        );
        let ElementKind::Point { x: Some(xs), .. } = el(&copy, 2).kind() else {
            panic!("point")
        };
        assert_eq!(xs, &[4.]);
        assert!(p
            .guide(GuideSpec::vertical(Quantity::new(1., "Hz")?))
            .description
            .measured_copy()
            .is_err());
    }
    Ok(())
}

#[test]
fn authored_training_uses_selected_slots_and_each_fields_unit() -> Result<()> {
    use crate::{data::DataSourceInfo, units::UnitTarget};
    let fields = NumericValues::new("distance", [1., 2., 1e9, 2e9])
        .with_source(DataSourceInfo::direct_fields(vec![2, 2], None))?
        .with_column_units(vec![Some(Unit::parse("mm")?), Some(Unit::parse("cm")?)])?
        .select(&[1, 0, 1])?;
    let layer = Layer::new([Element::line()])
        .x(fields)?
        .y(NumericValues::new("y", [0., 1., 2.]))?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(layer)?
        .x_target_unit(UnitTarget::automatic())?;
    let copy = p.description.measured_copy()?.unwrap();
    let x = copy.added_layers_spec()[0]
        .as_authored()
        .unwrap()
        .x
        .as_ref()
        .unwrap()
        .as_numeric()
        .unwrap();
    assert_eq!(x.get_unit().unwrap().expression(), "mm");
    assert_eq!(
        x.iter().collect::<Vec<_>>(),
        [Some(20.), Some(1.), Some(20.)]
    );
    Ok(())
}
#[test]
fn directed_arcs_convert_center_radius_and_angles_in_their_own_units() -> Result<()> {
    use crate::elements::AngleUnit;
    let arc = Layer::new([Element::arc()]).arc_sweep(
        NumericValues::new("x", [20.]).unit("mm")?,
        NumericValues::new("y", [0.03]).unit("m")?,
        NumericValues::new("r", [5.]).unit("mm")?,
        NumericValues::new("start", [0.5]).unit("turn")?,
        NumericValues::new("sweep", [-0.25]).unit("turn")?,
        AngleUnit::Degree,
    )?;
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(arc)?
        .x_target_unit("cm")?
        .y_target_unit("cm")?;
    let copy = p.description.measured_copy()?.unwrap();
    let arc = copy.added_layers_spec()[0].as_authored().unwrap();
    assert_eq!(arc.arc_radius.as_ref().unwrap().get(0), Some(Some(0.5)));
    assert_eq!(arc.arc_start.as_ref().unwrap().get(0), Some(Some(180.)));
    assert_eq!(arc.arc_end.as_ref().unwrap().get(0), Some(Some(-90.)));
    assert!(p.y_target_unit("mm")?.description.measured_copy().is_err());
    Ok(())
}
#[test]
fn marker_readback_and_conversion_follow_each_transform_component() -> Result<()> {
    use crate::data::DataRole;
    let symbol = Element::rect(-1., -1., 2., 2.)?;
    let marker = Element::markers(
        NumericValues::new("x", [10.]),
        NumericValues::new("y", [0.5]),
        symbol,
    )?
    .transform(Transform2D::blend(
        Transform2D::data(),
        Transform2D::panel(),
    )?);
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("mm")?
        .y_unit("s")?
        .add_named(marker, "marks")?
        .x_target_unit("cm")?
        .y_target_unit("ms")?;
    let snapshot = p.read_element(&p.element_ref("marks")?)?;
    assert_eq!(
        snapshot.numeric(DataRole::X)?.get_unit(),
        Some(&Unit::parse("mm")?)
    );
    assert!(snapshot.numeric(DataRole::Y)?.get_unit().is_none());
    let copy = p.description.measured_copy()?.unwrap();
    let ElementKind::Markers { x, y, .. } = el(&copy, 0).kind() else {
        panic!("marker")
    };
    assert_eq!(x.as_numeric().unwrap().get(0), Some(Some(1.)));
    assert_eq!(y.as_numeric().unwrap().get(0), Some(Some(0.5)));
    Ok(())
}

#[test]
fn affine_equivalency_differences_allow_negative_and_zero_components() -> Result<()> {
    use crate::{elements::InfiniteLineSpec, units::Equivalency};
    let p = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("Hz")?
        .y_unit("Hz")?
        .guide(GuideSpec::line_direction((2., 3.), (-1., 0.))?)
        .x_target_unit_with("J", Equivalency::spectral())?
        .y_target_unit_with("J", Equivalency::spectral())?;
    let copy = p.description.measured_copy()?.unwrap();
    let GuideGeometry::Infinite { definition, .. } = guide(&copy, 0) else {
        panic!("line")
    };
    assert_eq!(
        definition,
        InfiniteLineSpec::Direction((-6.626_070_15e-34, 0.))
    );
    Ok(())
}

fn right(index: usize) -> AxisRef {
    AxisRef::secondary(crate::coordinates::AxisSide::Right, index)
}

#[test]
fn secondary_observations_and_positions_share_only_the_display() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisSide, SecondaryAxis},
        data::DataRole,
        elements::Overlay,
    };
    let layer = Layer::new([Element::line()])
        .x(NumericValues::new("t", [1., 2.]))?
        .y(NumericValues::new("distance", [10., 20.]))?
        .y_axis(right(0))?;
    let plot = Plot::scatter(
        NumericValues::new("t", [1., 2.]),
        NumericValues::new("temperature", [10., 20.]),
    )
    .y_unit("degC")?
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .options(AxisOptions::new().unit("mm")?.target_unit("cm")?)?,
    )?
    .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "degF")?)?
    .add_named(layer, "observations")?
    .add_with(
        Element::guide(GuideSpec::horizontal(1.5)),
        Overlay::default().y_axis(right(0)),
    )?
    .add_with(
        Element::guide(GuideSpec::horizontal(68.)),
        Overlay::default().y_axis(right(1)),
    )?
    .axis_in(
        ViewTarget::Each,
        right(0),
        AxisOptions::new().target_unit("m")?,
    )?
    .axis_in(
        ViewTarget::Each,
        right(1),
        AxisOptions::new().target_unit("degC")?,
    )?;
    let snapshot = plot.read_element(&plot.element_ref("observations")?)?;
    assert_eq!(
        snapshot.numeric(DataRole::Y)?.get_unit(),
        Some(&Unit::parse("mm")?)
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("axes.toml");
    plot.recipe(&path)?;
    let recipe = Recipe::read(path)?;
    let inputs = recipe
        .bindings()
        .iter()
        .map(|binding| (binding.name(), NumericValues::new("sample", [10., 20.])));
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(inputs)? else {
        panic!()
    };
    for p in [&plot, &rebuilt] {
        let copy = p.description.measured_copy()?.unwrap();
        let values = copy.added_layers_spec()[0]
            .as_authored()
            .unwrap()
            .y
            .as_ref()
            .unwrap()
            .as_numeric()
            .unwrap();
        assert_eq!(values.get(0), Some(Some(0.01)));
        assert_eq!(values.get_unit(), Some(&Unit::parse("m")?));
        assert_eq!(guide(&copy, 1), GuideGeometry::Horizontal { y: 0.015 });
        assert_eq!(guide(&copy, 2), GuideGeometry::Horizontal { y: 20. });
    }
    let invalid = Layer::new([Element::line()])
        .x(NumericValues::new("x", [1., 2.]))?
        .y(NumericValues::new("y", [10., 20.]).unit("degC")?)?
        .y_axis(right(1))?;
    assert!(plot.clone().add(invalid).and_then(|p| p.render()).is_err());
    assert!(plot
        .add(
            Element::point_at(1., Quantity::new(10., "s")?)?
                .transform(Transform2D::data().y_axis(right(0)))
        )
        .and_then(|p| p.render())
        .is_err());
    Ok(())
}

#[test]
fn blend_children_select_the_axis_for_columns_markers_and_training() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisSide, SecondaryAxis},
        data::DataRole,
        units::UnitTarget,
    };
    let tf = Transform2D::blend(Transform2D::panel(), Transform2D::data().y_axis(right(0)))?;
    let series = Layer::new([Element::line().transform(tf.clone())])
        .x(NumericValues::new("fraction", [0.2, 0.8]))?
        .y(NumericValues::new("distance", [0.002, 0.003]).unit("m")?)?;
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .x_unit("s")?
        .y_unit("K")?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Right).options(
                AxisOptions::new()
                    .unit("m")?
                    .target_unit(UnitTarget::automatic())?,
            )?,
        )?
        .add(series)?
        .add_named(
            Element::markers(
                NumericValues::new("fraction", [0.4]),
                NumericValues::new("distance", [0.004]),
                Element::rect(0., 0., 1., 1.)?,
            )?
            .transform(tf.clone()),
            "marks",
        )?
        .add(Element::guide(GuideSpec::horizontal(10000.)).transform(tf))?;
    let copy = plot.description.measured_copy()?.unwrap();
    assert_eq!(
        copy.get_secondary_axis_spec(&right(0))
            .unwrap()
            .display_unit(),
        Some(&Unit::parse("mm")?)
    );
    let values = copy.added_layers_spec()[0]
        .as_authored()
        .unwrap()
        .y
        .as_ref()
        .unwrap()
        .as_numeric()
        .unwrap();
    assert_eq!(values.get(0), Some(Some(2.)));
    assert_eq!(guide(&copy, 2), GuideGeometry::Horizontal { y: 1e7 });
    let snapshot = plot.read_element(&plot.element_ref("marks")?)?;
    assert!(snapshot.numeric(DataRole::X)?.get_unit().is_none());
    assert_eq!(
        snapshot.numeric(DataRole::Y)?.get_unit(),
        Some(&Unit::parse("m")?)
    );
    let ElementKind::Markers { y, .. } = el(&copy, 1).kind() else {
        panic!()
    };
    assert_eq!(y.as_numeric().unwrap().get(0), Some(Some(4.)));
    Ok(())
}

#[test]
fn independent_relation_is_captured_and_reverses_intervals() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisSide, SecondaryAxis},
        units::Equivalency,
    };
    let axis =
        SecondaryAxis::independent(AxisSide::Right).options(AxisOptions::new().unit("s")?)?;
    let layer = Layer::new([Element::rect(1., 2., 3., 2.)?]).y_axis(right(0))?;
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .y_unit("m")?
        .secondary_axis(axis)?
        .add(layer)?
        .axis_in(
            ViewTarget::Each,
            right(0),
            AxisOptions::new().target_unit_with("Hz", Equivalency::period_frequency())?,
        )?
        .add(
            Element::guide(GuideSpec::y_band(0.25, 0.5)?)
                .transform(Transform2D::data().y_axis(right(0))),
        )?;
    let copy = plot.description.measured_copy()?.unwrap();
    let ElementKind::Rect { y, height, .. } = el(&copy, 0).kind() else {
        panic!()
    };
    assert_eq!((*y, *height), (0.25, 0.25));
    let cleared = plot.axis_in(
        ViewTarget::Each,
        right(0),
        AxisOptions::new().clear_target_unit(),
    )?;
    let copy = cleared.description.measured_copy()?.unwrap();
    assert_eq!(
        guide(&copy, 1),
        GuideGeometry::YBand {
            lower: 2.,
            upper: 4.
        }
    );
    Ok(())
}

#[test]
fn pending_secondary_guides_take_the_first_observation_reference() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisSide, SecondaryAxis},
        elements::Overlay,
    };
    let data = || {
        Plot::scatter(
            NumericValues::new("t", [1., 2.]),
            NumericValues::new("v", [10., 20.]),
        )
    };
    let assignment = Overlay::default().y_axis(right(0));
    let plot = data()
        .y_unit("K")?
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right))?
        .add_with(
            Element::guide(GuideSpec::horizontal(15.)),
            assignment.clone(),
        )?
        .add_with(
            Layer::new([Element::line()])
                .x(NumericValues::new("t", [1., 2.]))?
                .y(NumericValues::new("depth", [10., 20.]).unit("mm")?)?,
            assignment.clone(),
        )?
        .axis_in(
            ViewTarget::Each,
            right(0),
            AxisOptions::new().target_unit("cm")?,
        )?
        .overlay_with(data().y_unit("mm")?, assignment.clone())?;
    let prepared = plot.description.measured_copy()?.unwrap();
    assert_eq!(guide(&prepared, 0), GuideGeometry::Horizontal { y: 1.5 });
    let AddedLayerContent::Scientific(layer) = &prepared.added_layers_spec()[2].content else {
        panic!()
    };
    assert_eq!(layer.source.measurement(1).unwrap().get(0), Some(Some(1.)));
    let bare = Layer::new([Element::point()])
        .x(NumericValues::new("t", [1.]))?
        .y(NumericValues::new("depth", [1.]))?;
    assert!(plot
        .add_with(bare, assignment)?
        .description
        .measured_copy()
        .is_err());
    Ok(())
}
