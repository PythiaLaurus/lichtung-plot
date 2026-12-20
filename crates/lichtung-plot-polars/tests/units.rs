use lichtung_plot_polars::{
    binding::{with_unit, ColumnProjection},
    data::{DataPayload, DataRole, RawKey},
    recipe::{BindingInfo, BindingRequirement, BindingSelector, Bindings, RecipeFigure},
    units::{Equivalency, Quantity, Unit},
    Line, Matrix,
};
use polars_core::prelude::df;

#[test]
fn scale_bar_retains_measured_x_across_handoff() -> Result<(), Box<dyn std::error::Error>> {
    use lichtung_plot_polars::{coordinates::DataAreaCorner, elements::ScaleBarOptions};
    let frame = df!("distance" => [0., 5., 10.], "height" => [1., 3., 2.])?;
    let plot = Line::from_data(&frame, with_unit("distance", "km")?, "height")?
        .scale_bar(5.)?
        .x_target_unit("m")?
        .scale_bar_with(
            500.,
            ScaleBarOptions::default()
                .unit("m")?
                .anchor(DataAreaCorner::TopRight),
        )?
        .scale_bar(Quantity::new(1., "km")?)?;
    let (native, metadata) = plot.into_parts();
    let units = native
        .get_guides()
        .map(|bar| bar.get_scale_bar_unit().unwrap().expression())
        .collect::<Vec<_>>();
    assert_eq!(units, ["km", "m", "km"]);
    let restored = Line::from_parts(native, metadata);
    assert_eq!(restored.get_guides().count(), 3);
    restored.render()?;
    assert!(restored.scale_bar(Quantity::new(2., "s")?).is_err());
    Ok(())
}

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
    let recipe = plot.get_recipe()?;
    let next = df!("B" => [10.,20.], "A" => [1.,2.], "time" => [0.,1.])?;
    let expected = [BindingSelector::key("A"), BindingSelector::key("B")];

    let mut memory = Bindings::new();
    for entry in recipe.bindings() {
        memory = memory
            .bind(entry.name(), &next)?
            .column_units(entry.name(), [("B", "mm"), ("A", "cm"), ("time", "s")])?;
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
fn spectral_windows_and_observed_units_survive_rebinding() -> Result<(), Box<dyn std::error::Error>>
{
    let relation = Equivalency::spectral();
    let raw = df!("left" => [500.,600.], "right" => [600.,500.])?;
    let plot = Line::from_data(&raw, with_unit("left", "nm")?, with_unit("right", "nm")?)?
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
    let next = df!("right" => [0.6,0.5], "left" => [0.5,0.6])?;
    let supply = |unit| {
        Bindings::new()
            .bind(binding.name(), &next)?
            .column_units(binding.name(), [("right", unit), ("left", "µm")])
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
    use lichtung_plot_polars::{
        data::PanelData,
        layout::{MarginalRegion, PanelPath},
        Marginal, Plot,
    };

    let data = df!("wave"=>[490.,500.,512.,532.], "power"=>[8.,9.,10.,11.])?;
    let relation = Equivalency::spectral();
    let diagonal = PanelPath::root().matrix("wave", "wave");
    let matrix = Matrix::from_data(&data, ["wave", "power"])?
        .matrix_unit("wave", "nm")?
        .matrix_unit("power", "mW")?
        .matrix_target_unit("power", "dBm")?
        .off_diagonal(|p: &PanelData| Ok(Plot::scatter(p.x()?, p.y()?)))?
        .matrix_target_unit_with("wave", "THz", relation)?;
    assert_eq!(matrix.get_matrix_unit("wave")?, Some(&Unit::parse("nm")?));
    assert_eq!(matrix.get_matrix_equivalency("wave")?, Some(relation));
    assert_eq!(
        matrix
            .get_matrix_target_unit("power")?
            .unwrap()
            .fixed_unit(),
        Some(&Unit::parse("dBm")?)
    );
    let result = matrix.stat_result_in(&diagonal)?;
    assert_eq!(result.bandwidth_unit(), Some(&Unit::parse("nm")?));
    assert!(result.display_bandwidth().is_none());
    matrix.render_with_results()?;
    let reset = matrix
        .clear_matrix_target_unit("wave")?
        .clear_matrix_unit("wave")?;
    assert!(reset.get_matrix_unit_declaration("wave")?.is_none());
    assert!(reset.get_matrix_equivalency("wave")?.is_none());
    let plot = Marginal::from_data(&data, with_unit("wave", "nm")?, with_unit("power", "mW")?)?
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
    use lichtung_plot_polars::{
        scales::{ScaleChannel as C, SizeScale},
        Scatter,
    };
    let eq = Equivalency::spectral();
    let input = df!("x"=>[1.,2.,3.],"y"=>[2.,3.,2.],"wavelength"=>[400.,500.,800.],"mass"=>[1000.,2500.,3000.])?;
    let plot = Scatter::from_data(&input, "x", "y")?
        .point_color_numeric(with_unit("wavelength", "nm")?)?
        .point_size(
            with_unit("mass", "g")?,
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
        Some((374.7405725, 749.481145))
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
    let next =
        df!("mass"=>[1.,2.5,3.],"wavelength"=>[0.4,0.5,0.8],"y"=>[2.,3.,2.],"x"=>[1.,2.,3.])?;
    let bare = Bindings::new().bind(binding.name(), &next)?;
    let supply = |unit| {
        Bindings::new()
            .bind(binding.name(), &next)?
            .column_units(binding.name(), [("wavelength", unit), ("mass", "kg")])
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
    use lichtung_plot_polars::{
        scales::{ColorLut, ComponentColorScale, ScaleChannel as C, ScaleRef},
        Color, Scatter,
    };
    let colors = [(0, 0), (255, 0), (0, 255), (255, 255)].map(|(r, g)| Color::rgb(r, g, 0));
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, colors)?)?;
    let a = ScaleRef::from(C::PointColor).component(0);
    let b = ScaleRef::from(C::PointColor).component(1);
    let input = df!("x"=>[1.,2.,3.],"y"=>[2.,3.,2.],"wavelength"=>[400.,500.,800.],"mass"=>[1000.,2500.,3000.])?;
    let plot = Scatter::from_data(&input, "x", "y")?
        .point_color_components(
            [with_unit("wavelength", "nm")?, with_unit("mass", "g")?],
            scale,
        )?
        .point_alpha_linear(with_unit("mass", "g")?, (1000., 3000.), (0.2, 1.))?
        .scale_target_unit(&a, "µm")?
        .scale_target_unit(C::PointAlpha, "kg")?;
    assert_eq!(plot.get_scale(&a), Some((0.4, 0.8)));
    assert_eq!(plot.get_scale(&b), Some((1000., 3000.)));
    assert_eq!(plot.get_scale(&C::PointAlpha.into()), Some((1., 3.)));
    assert_eq!(plot.get_point_alpha().values().unwrap().get(0), Some(0.2));
    Ok(())
}
