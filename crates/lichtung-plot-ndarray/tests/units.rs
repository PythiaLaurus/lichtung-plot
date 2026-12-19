use lichtung_plot_ndarray::{
    binding::{with_unit, ArraySource, ColumnProjection},
    data::{DataPayload, DataRole, RawKey},
    units::Unit,
    Line, Matrix,
};
use ndarray::{array, s};

#[test]
fn axis_declarations_and_captured_limits_survive_handoff() -> Result<(), Box<dyn std::error::Error>>
{
    let t = array![0., 1.];
    let y = array![10., 20.];
    let plot = Line::new(t.view(), y.view())?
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
    let t = array![0., 1., 2., 3.];
    let y = array![20., f64::NAN, -1., 10.];
    let valid = array![true, true, false, true];
    let plot = Line::new(
        with_unit(t.view(), "s")?,
        with_unit((y.slice(s![..;-1]), valid.slice(s![..;-1])), "mm")?,
    )?;
    let values = plot.data(DataRole::Y)?.numeric()?;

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
    let raw = array![[0., -1., 1., 10.], [1., -1., 2., 20.]];
    let t = raw.slice(s![.., 0..1]);
    let a = raw.slice(s![.., 3..4]);
    let b = raw.slice(s![.., 2..3]);
    let entries: [(usize, &dyn ArraySource); 3] = [(2, &b), (0, &t), (3, &a)];
    let names = [(0, "time"), (2, "B"), (3, "A")];
    let projection = || ColumnProjection::new((2, 4), &entries)?.with_identities(&names);
    assert!(projection()?.with_units([(1, "s")]).is_err());
    assert!(projection()?.with_units([(3, "cm"), (3, "mm")]).is_err());
    let source = projection()?.with_units([(2, "cm"), (3, "mm"), (0, "s")])?;
    let plot = Line::from_data(source, 0usize, [3, 2])?.y_target_unit("cm")?;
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
    let matrix = Matrix::from_data(projection()?.with_units([(3, "mm"), (2, "kg")])?, [3, 2])?;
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
fn borrowed_projection_retains_host_keys_and_resolved_units(
) -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::data::{BindingSelector, DataSourceInfo, DataSourceRef};
    let raw = array![[10., 0., 1.], [20., 1., 2.]];
    let a = raw.slice(s![.., 0..1]);
    let b = raw.slice(s![.., 2..3]);
    let entries: [(usize, &dyn ArraySource); 2] = [(2, &b), (0, &a)];
    let keys = vec![RawKey::from("second"), RawKey::from("first")];
    let host = DataSourceInfo::selected(
        DataSourceRef::capture(),
        BindingSelector::Indices(vec![2, 0]),
        Some(keys.clone()),
        vec![2, 0],
        vec![2, 3],
        vec![2, 2],
    );
    let projection = ColumnProjection::new((2, 3), &entries)?
        .with_origin(&host)?
        .with_units([(0, Unit::parse("mm")?), (2, Unit::parse("cm")?)])?;
    let plot = Line::new(raw.column(1), &projection)?.y_target_unit("cm")?;
    let data = plot.data(DataRole::Y)?;
    let DataPayload::Variables(vars) = data.value() else {
        panic!("mixed host selection")
    };
    assert_eq!(vars.get(&keys[0])?.get_unit().unwrap().expression(), "cm");
    assert_eq!(vars.get(&keys[1])?.get_unit().unwrap().expression(), "mm");
    assert_eq!(vars.get(&keys[1])?.get(1), Some(Some(20.)));
    Ok(())
}

#[test]
fn measured_overlay_and_drawing_accept_bound_inputs() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::{coordinates::AxisRef, elements::LayerSlot, kind, Drawing};
    let data = array![[0., 10., 1.], [1., 20., 2.]];
    let mm = Line::from_data(data.view(), 0usize, with_unit(1usize, "mm")?)?;
    let cm = Line::from_data(data.view(), 0usize, with_unit(2usize, "cm")?)?;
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
