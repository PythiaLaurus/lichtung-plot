use lichtung_plot_polars::{
    binding::{with_unit, ColumnProjection},
    data::{DataPayload, DataRole, RawKey},
    units::Unit,
    Line, Matrix,
};
use polars_core::prelude::df;

#[test]
fn axis_declarations_and_captured_limits_survive_handoff() -> Result<(), Box<dyn std::error::Error>>
{
    let frame = df!("time" => [0., 1.], "distance" => [10., 20.])?;
    let plot = Line::from_data(&frame, "time", "distance")?
        .x_unit("s")?
        .y_unit(Unit::parse("mm")?)?
        .y_limits(0., 20.)
        .y_target_unit("cm")?
        .x_target_unit("ms")?;
    let (native, metadata) = plot.into_parts();
    let plot = Line::from_parts(native, metadata);
    assert_eq!(plot.get_x_unit_declaration(), Some("s"));
    assert_eq!(plot.get_y_unit_declaration(), Some("mm"));
    assert_eq!(
        plot.get_y_physical_limits().unwrap()[1]
            .1
            .unwrap()
            .expression(),
        "mm"
    );
    assert!(plot.get_x_target_unit().is_some());
    assert!(plot.get_y_target_unit().is_some());
    let plot = plot.y_limits(0., 20.);
    assert_eq!(
        plot.get_y_physical_limits().unwrap()[1]
            .1
            .unwrap()
            .expression(),
        "cm"
    );
    let plot = plot.clear_y_target_unit()?.clear_x_target_unit()?;
    assert!(plot.get_y_target_unit().is_none());
    assert_eq!(plot.get_y_unit().unwrap().expression(), "mm");
    assert!(plot.y_unit("definitely_unknown_unit").is_err());
    Ok(())
}

#[test]
fn scalar_binding_retains_original_slots_and_validity() -> Result<(), Box<dyn std::error::Error>> {
    let frame = df!("t" => [0., 1., 2., 3.], "height (cm)" => [Some(10.), None, Some(f64::NAN), Some(20.)])?;
    let plot = Line::from_data(
        &frame,
        with_unit("t", "s")?,
        with_unit("height (cm)", "mm")?,
    )?;
    let values = plot.data(DataRole::Y)?.numeric()?;
    assert_eq!(values.field_key(), Some(&RawKey::from("height (cm)")));
    assert_eq!(values.get_unit().unwrap().expression(), "mm");
    assert_eq!(values.get(0), Some(Some(10.)));
    assert_eq!(values.get(1), Some(None));
    assert!(values.get(2).flatten().unwrap().is_nan());
    assert_eq!(values.get(3), Some(Some(20.)));
    assert_eq!(plot.get_x_unit().unwrap().expression(), "s");
    assert!(plot.y_unit("cm").is_err());
    Ok(())
}

#[test]
fn wide_order_and_independent_matrix_units_follow_original_keys(
) -> Result<(), Box<dyn std::error::Error>> {
    let frame = df!("time" => [0., 1.], "B" => [1., 2.], "A" => [10., 20.])?;
    let columns = [frame.column("A")?.clone(), frame.column("B")?.clone()];
    let names = ["time", "B", "A"];
    let projection = || ColumnProjection::new(2, &names, &columns);
    assert!(projection()?.with_units([("time", "s")]).is_err());
    assert!(projection()?
        .with_units([("A", "cm"), ("A", "mm")])
        .is_err());
    let source = projection()?.with_units([("B", "cm"), ("A", "mm")])?;
    let plot = Line::from_data(&frame, with_unit("time", "s")?, &source)?.y_target_unit("cm")?;
    let x = plot.data(DataRole::X)?.numeric()?;
    assert_eq!(x.get_unit().unwrap().expression(), "s");
    assert_eq!(
        x.iter().collect::<Vec<_>>(),
        [Some(0.), Some(0.), Some(1.), Some(1.)]
    );
    let y = plot.data(DataRole::Y)?;
    assert!(y.numeric().is_err());
    let DataPayload::Variables(vars) = y.value() else {
        panic!("mixed units require the original variables")
    };
    let a = vars.get(&RawKey::from("A"))?;
    let b = vars.get(&RawKey::from("B"))?;
    assert_eq!(a.get_unit().unwrap().expression(), "mm");
    assert_eq!(b.get_unit().unwrap().expression(), "cm");
    assert_eq!(a.iter().collect::<Vec<_>>(), [Some(10.), Some(20.)]);
    assert_eq!(b.iter().collect::<Vec<_>>(), [Some(1.), Some(2.)]);
    assert_eq!(
        a.converted("cm")?.iter().collect::<Vec<_>>(),
        b.iter().collect::<Vec<_>>()
    );
    plot.render()?;
    let independent = projection()?.with_units([("A", "mm"), ("B", "kg")])?;
    let matrix = Matrix::new(&independent)?;
    let data = matrix.data(DataRole::Variables)?;
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert_eq!(
        vars.get(&RawKey::from("B"))?
            .get_unit()
            .unwrap()
            .expression(),
        "kg"
    );
    Ok(())
}

#[test]
fn measured_overlay_and_drawing_accept_bound_inputs() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_polars::{coordinates::AxisRef, elements::LayerSlot, kind, Drawing};
    let data = df!("t" => [0.,1.], "a" => [10.,20.], "b" => [1.,2.])?;
    let mm = Line::from_data(&data, "t", with_unit("a", "mm")?)?;
    let cm = Line::from_data(&data, "t", with_unit("b", "cm")?)?;
    let layer = mm.read_element(&mm.element_ref(LayerSlot::Primary)?)?;
    let plot = mm.y_target_unit("cm")?.overlay::<kind::Line>(cm)?;
    plot.render()?;
    assert_eq!(plot.get_y_unit_declaration(), Some("mm"));
    Drawing::new()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(layer)?
        .y_target_unit("cm")?
        .render()?;
    Ok(())
}

#[test]
fn measured_guides_follow_explicit_axis_relations() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_polars::units::{Equivalency, Quantity};
    let frame = df!("wave" => [400., 600.], "time" => [1., 2.])?;
    let plot = Line::from_data(&frame, "wave", "time")?
        .x_unit("nm")?
        .y_unit("s")?
        .guide_x_band(Quantity::new(450., "nm")?, Quantity::new(0.55, "µm")?)?
        .guide_y_band(Quantity::new(1.2, "s")?, 1.8)?
        .x_target_unit_with("Hz", Equivalency::spectral())?
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .guide_line((Quantity::new(500., "nm")?, 0.75), 0.)?;
    assert_eq!(plot.get_x_equivalency(), Some(Equivalency::spectral()));
    assert_eq!(
        plot.get_y_equivalency(),
        Some(Equivalency::period_frequency())
    );
    plot.render()?;
    Ok(())
}
