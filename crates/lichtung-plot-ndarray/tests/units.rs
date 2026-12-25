use lichtung_plot_ndarray::{
    binding::{with_unit, ArraySource, ColumnProjection},
    data::{DataPayload, DataRole, RawKey},
    recipe::{BindingInfo, BindingRequirement, BindingSelector, Bindings, RecipeFigure},
    units::{Equivalency, Quantity, Unit},
    Line, Matrix,
};
use ndarray::{array, s};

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
    let time = raw.slice(s![.., 0..1]);
    let a = raw.slice(s![.., 3..4]);
    let b = raw.slice(s![.., 2..3]);
    let entries: [(usize, &dyn ArraySource); 3] = [(2, &b), (0, &time), (3, &a)];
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
    let recipe = plot.get_recipe()?;
    let next = array![[0., -1., 10., 1.], [1., -1., 20., 2.]];
    let expected = [BindingSelector::index(3), BindingSelector::index(2)];

    let mut memory = Bindings::new();
    for entry in recipe.bindings() {
        memory = memory.bind(entry.name(), next.view())?.column_units(
            entry.name(),
            [
                (BindingSelector::index(0), "s"),
                (BindingSelector::index(2), "mm"),
                (BindingSelector::index(3), "cm"),
            ],
        )?;
    }
    let observed = recipe
        .bindings()
        .iter()
        .flat_map(BindingInfo::requirements)
        .flat_map(BindingRequirement::observed_column_units)
        .collect::<Vec<_>>();
    assert_eq!(observed.len(), 2);
    for (i, (selector, unit)) in observed.into_iter().enumerate() {
        assert_eq!(selector, &expected[i]);
        assert_eq!(unit.expression(), ["mm", "cm"][i]);
    }
    let RecipeFigure::Line(rebuilt) = recipe.build_with(&memory)? else {
        panic!("line")
    };
    let rebound = rebuilt.data(DataRole::Y)?;
    let DataPayload::Variables(columns) = rebound.value() else {
        panic!("wide selection")
    };
    let first = &columns.get_at(0).unwrap().values;
    assert_eq!(first.get_unit().unwrap().expression(), "cm");
    assert_eq!(first.get(0), Some(Some(1.)));
    rebuilt.render()?;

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

#[cfg(feature = "uom")]
#[test]
fn si_snapshot_widens_the_reversed_nullable_view_in_storage_units(
) -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::binding::uom_values;
    use uom::si::{f32::Length, length::millimeter};
    let mut values = array![None, Some(Length::new::<millimeter>(10.))];
    let stored = f64::from(values[1].unwrap().value);
    let snapshot = uom_values("length", values.slice(s![..;-1]))?;
    values[1] = None;
    assert_eq!(snapshot.get_unit().unwrap().expression(), "m");
    assert_eq!(
        snapshot.get(0).flatten().unwrap().to_bits(),
        stored.to_bits()
    );
    assert_eq!(snapshot.get(1), Some(None));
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

#[cfg(feature = "uom")]
#[test]
fn si_temperature_change_does_not_inherit_the_celsius_offset(
) -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::binding::uom_values;
    use uom::si::{
        f64::{TemperatureInterval, ThermodynamicTemperature},
        temperature_interval::kelvin,
        thermodynamic_temperature::degree_celsius,
    };
    let point = uom_values(
        "freezing",
        [ThermodynamicTemperature::new::<degree_celsius>(0.)],
    )?;
    let change = uom_values("warming", [TemperatureInterval::new::<kelvin>(1.)])?;
    assert_eq!(point.converted("K")?.get(0), Some(Some(273.15)));
    assert_eq!(change.converted("Δ°C")?.get(0), Some(Some(1.)));
    assert!(change.converted("°C").is_err());
    Ok(())
}

#[test]
fn spectral_windows_and_observed_units_survive_rebinding() -> Result<(), Box<dyn std::error::Error>>
{
    let relation = Equivalency::spectral();
    let raw = array![[500., 600.], [600., 500.]];
    let plot = Line::from_data(
        raw.view(),
        with_unit(0usize, "nm")?,
        with_unit(1usize, "nm")?,
    )?
    .x_target_unit_with("Hz", relation)?
    .x_limits(Quantity::new(400., "nm")?, Quantity::new(0.8, "µm")?)
    .y_limits(Quantity::new(400., "nm")?, Quantity::new(800., "nm")?)
    .y_target_unit_with(Unit::parse("Hz")?, relation)?;
    assert_eq!(plot.get_x_equivalency(), Some(relation));
    assert_eq!(plot.get_y_equivalency(), Some(relation));
    assert_eq!(
        plot.get_x_physical_limits().unwrap()[1]
            .1
            .unwrap()
            .expression(),
        "µm"
    );
    let recipe = plot.get_recipe()?;
    let [binding] = recipe.bindings() else {
        panic!("one source")
    };
    assert!(binding
        .requirements()
        .iter()
        .any(|r| r.observed_unit().is_some_and(|u| u.expression() == "nm")));
    let next = array![[0.6, 0.5], [0.5, 0.6]];
    let supply = |unit| {
        Bindings::new()
            .bind(binding.name(), next.slice(s![..;-1,..]))?
            .column_units(
                binding.name(),
                [
                    (BindingSelector::index(1), unit),
                    (BindingSelector::index(0), "µm"),
                ],
            )
    };
    assert!(recipe.build_with(&supply("kg")?).is_err());
    let RecipeFigure::Line(rebuilt) = recipe.build_with(&supply("µm")?)? else {
        panic!("line")
    };
    assert_eq!(rebuilt.get_x_equivalency(), Some(relation));
    assert_eq!(rebuilt.get_y_equivalency(), Some(relation));
    assert_eq!(
        rebuilt.data(DataRole::Y)?.numeric()?.get(0),
        Some(Some(0.6))
    );
    assert_eq!(rebuilt.get_y_unit_declaration(), Some("µm"));
    rebuilt.render()?;
    let reset = plot.x_target_unit("nm")?.clear_y_target_unit()?;
    assert_eq!(reset.get_x_equivalency(), None);
    assert_eq!(reset.get_y_equivalency(), None);
    Ok(())
}

#[test]
fn projected_regional_results_retain_source_bandwidths() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::{
        data::PanelData,
        layout::{MarginalRegion, PanelPath},
        Marginal, Plot,
    };

    let data = array![[490., 8.], [500., 9.], [512., 10.], [532., 11.]];
    let relation = Equivalency::spectral();
    let diagonal = PanelPath::root().matrix(0, 0);
    let matrix = Matrix::from_data(data.view(), [0, 1])?
        .matrix_unit(0, "nm")?
        .matrix_unit(1, "mW")?
        .matrix_target_unit(1, "dBm")?
        .off_diagonal(|p: &PanelData| Ok(Plot::scatter(p.x()?, p.y()?)))?
        .matrix_target_unit_with(0, "THz", relation)?;
    assert_eq!(matrix.get_matrix_unit(0)?, Some(&Unit::parse("nm")?));
    assert_eq!(matrix.get_matrix_equivalency(0)?, Some(relation));
    assert_eq!(
        matrix.get_matrix_target_unit(1)?.unwrap().fixed_unit(),
        Some(&Unit::parse("dBm")?)
    );
    let result = matrix.stat_result_in(&diagonal)?;
    assert_eq!(result.bandwidth_unit(), Some(&Unit::parse("nm")?));
    assert!(result.display_bandwidth().is_none());
    matrix.render_with_results()?;
    let reset = matrix.clear_matrix_target_unit(0)?.clear_matrix_unit(0)?;
    assert!(reset.get_matrix_unit_declaration(0)?.is_none());
    assert!(reset.get_matrix_equivalency(0)?.is_none());
    let plot = Marginal::from_data(
        data.view(),
        with_unit(0usize, "nm")?,
        with_unit(1usize, "mW")?,
    )?
    .x_target_unit_with("THz", relation)?
    .y_target_unit("dBm")?;
    let top = plot.stat_result_in(&PanelPath::root().marginal(MarginalRegion::Top))?;
    assert_eq!(top.bandwidth(), result.bandwidth());
    let right = plot.stat_result_in(&PanelPath::root().marginal(MarginalRegion::Right))?;
    assert_eq!(right.bandwidth_reference(), Some(&Unit::parse("mW")?));
    plot.render()?;
    Ok(())
}

#[test]
fn measured_scales_retain_selectors_across_handoff() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::{
        scales::{ScaleChannel as C, SizeScale},
        Scatter,
    };
    let eq = Equivalency::spectral();
    let input = array![
        [1., 2., 400., 1000.],
        [2., 3., 500., 2500.],
        [3., 2., 800., 3000.]
    ];
    let plot = Scatter::from_data(input.view(), 0usize, 1usize)?
        .point_color_numeric(with_unit(2usize, "nm")?)?
        .point_size(
            with_unit(3usize, "g")?,
            SizeScale::radius(2., 8.)?.domain(1000., 3000.)?,
        )?
        .scale_target_unit_with(C::PointColor, "THz", eq)?
        .scale_target_unit(C::Size, "kg")?;
    let (native, metadata) = plot.into_parts();
    let plot = Scatter::from_parts(native, metadata);
    assert_eq!(plot.get_scale_equivalency(C::Color)?, Some(eq));
    assert_eq!(plot.get_scale_unit(C::Color)?.unwrap().expression(), "nm");
    assert_eq!(
        plot.get_scale(&C::Color.into()),
        Some((374.740_572_5, 749.481_145))
    );
    assert_eq!(plot.get_scale(&C::Size.into()), Some((1., 3.)));
    let (domain, unit) = plot.get_scale_physical_domain(C::Size)?.unwrap();
    assert_eq!(domain, (1000., 3000.));
    assert_eq!(unit.unwrap().expression(), "g");
    assert_eq!(
        plot.get_effective_scale_unit(C::Size)?
            .unwrap()
            .expression(),
        "kg"
    );
    assert_eq!(
        plot.get_scale_target_unit(C::Size)?
            .unwrap()
            .fixed_unit()
            .unwrap()
            .expression(),
        "kg"
    );
    plot.render()?;
    let recipe = plot.get_recipe()?;
    let [binding] = recipe.bindings() else {
        panic!("one source")
    };
    let next = array![[1., 2., 0.4, 1.], [2., 3., 0.5, 2.5], [3., 2., 0.8, 3.]];
    let bare = Bindings::new().bind(binding.name(), next.view())?;
    let supply = |unit| {
        Bindings::new()
            .bind(binding.name(), next.view())?
            .column_units(
                binding.name(),
                [
                    (BindingSelector::index(2), unit),
                    (BindingSelector::index(3), "kg"),
                ],
            )
    };
    assert!(recipe.build_with(&bare).is_err());
    assert!(recipe.build_with(&supply("s")?).is_err());
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(&supply("µm")?)? else {
        panic!("scatter")
    };
    assert_eq!(
        rebuilt.get_scale_unit(C::Color)?.unwrap().expression(),
        "µm"
    );
    assert_eq!(rebuilt.get_scale_unit(C::Size)?.unwrap().expression(), "kg");
    for channel in [C::Color, C::Size] {
        assert_eq!(
            rebuilt.get_scale(&channel.into()),
            plot.get_scale(&channel.into())
        );
    }
    let reset = plot.clear_scale_target_unit(C::Color)?;
    assert_eq!(reset.get_scale(&C::Color.into()), Some((400., 800.)));
    assert_eq!(reset.get_scale_equivalency(C::Color)?, None);
    Ok(())
}

#[test]
fn measured_scales_keep_components_and_opacity_independent(
) -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::{
        scales::{ColorLut, ComponentColorScale, ScaleChannel as C, ScaleRef},
        Color, Scatter,
    };
    let colors = [(0, 0), (255, 0), (0, 255), (255, 255)].map(|(r, g)| Color::rgb(r, g, 0));
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, colors)?)?;
    let a = ScaleRef::from(C::PointColor).component(0);
    let b = ScaleRef::from(C::PointColor).component(1);
    let input = array![
        [1., 2., 400., 1000.],
        [2., 3., 500., 2500.],
        [3., 2., 800., 3000.]
    ];
    let plot = Scatter::from_data(input.view(), 0usize, 1usize)?
        .point_color_components([with_unit(2usize, "nm")?, with_unit(3usize, "g")?], scale)?
        .point_alpha_linear(with_unit(3usize, "g")?, (1000., 3000.), (0.2, 1.))?
        .scale_target_unit(&a, "µm")?
        .scale_target_unit(C::PointAlpha, "kg")?;
    assert_eq!(plot.get_scale(&a), Some((0.4, 0.8)));
    assert_eq!(plot.get_scale(&b), Some((1000., 3000.)));
    assert_eq!(plot.get_scale(&C::PointAlpha.into()), Some((1., 3.)));
    assert_eq!(plot.get_point_alpha().values().unwrap().get(0), Some(0.2));
    Ok(())
}

#[test]
fn measured_guides_follow_explicit_axis_relations() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_ndarray::units::{Equivalency, Quantity};
    let x = array![400., 600.];
    let y = array![1., 2.];
    let plot = Line::new(x.view(), y.view())?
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
