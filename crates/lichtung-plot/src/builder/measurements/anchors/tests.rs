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
    rebuilt.render()?;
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
        .add(Element::segment(10., 20., 30., 40.)?)?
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
    mixed
        .guide(GuideSpec::vertical(Quantity::new(20., "mm")?))
        .description
        .measured_copy()?;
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
    let p = p.x_unit("cm")?.x_target_unit("m")?;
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
