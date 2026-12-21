use super::*;
use crate::scales::{
    AlphaEncoding, AlphaValues, ColorDomain, ContinuousColorScale, Normalization, SizeScale,
    WidthScale,
};

fn observations(name: &str, values: [f64; 3]) -> NumericValues {
    NumericValues::new(name, values)
}

fn scatter() -> Plot<crate::kind::Scatter> {
    Plot::scatter(
        observations("x", [0., 1., 2.]),
        observations("y", [1., 2., 1.]),
    )
}

fn color_domain() -> Result<ContinuousColorScale> {
    ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 20.)?))
}

#[test]
fn temperature_color_trains_after_conversion_and_retains_source() -> Result<()> {
    let raw = observations("temperature", [15., 20., 25.]);
    let plot = scatter()
        .x_unit("cm")?
        .x_target_unit("mm")?
        .point_color(ColorChannel::numeric(raw).unit("°C")?)
        .scale_target_unit(Channel::PointColor, "°F")?;
    let reference = ScaleRef::from(Channel::Color);
    assert_eq!(plot.get_scale(&reference), Some((59., 77.)));
    assert_eq!(plot.get_scale_unit(&reference)?.unwrap().expression(), "°C");
    assert_eq!(
        plot.get_effective_scale_unit(&reference)?
            .unwrap()
            .expression(),
        "°F"
    );
    let prepared = plot.description.measured_scale_copy()?.unwrap();
    assert_eq!(prepared.scalar_color().unwrap().get(1), Some(Some(68.)));
    assert_eq!(
        plot.description.scalar_color().unwrap().get(1),
        Some(Some(20.))
    );
    let both = plot.description.measured_copy()?.unwrap();
    assert_eq!(both.scalar_color().unwrap().get(1), Some(Some(68.)));
    let output = plot.render()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("temperature.svg");
    output.svg_preserve_text(&path)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(text.contains("temperature (°F)"), "effective guide unit");
    assert_eq!(
        plot.clear_scale_target_unit(&reference)?
            .get_scale(&reference),
        Some((15., 25.))
    );
    Ok(())
}

#[test]
fn scale_domain_captures_the_setting_unit_and_a_later_target_keeps_it() -> Result<()> {
    let color = ColorChannel::numeric(observations("distance", [0., 10., 20.]).unit("mm")?);
    let reference = ScaleRef::from(Channel::PointColor);
    let base = scatter().point_color(color);
    let early = base
        .clone()
        .continuous_color_scale(color_domain()?)
        .scale_target_unit(&reference, "cm")?;
    let quantities = crate::scales::ColorDomain::exact(
        crate::units::Quantity::new(0., "cm")?,
        crate::units::Quantity::new(20., "mm")?,
    )?;
    let explicit = base
        .clone()
        .scale_target_unit(&reference, "m")?
        .continuous_color_scale(ContinuousColorScale::sequential(None, Some(quantities))?);
    assert_eq!(explicit.get_scale(&reference), Some((0., 0.02)));
    assert_eq!(
        explicit
            .get_scale_physical_domain(&reference)?
            .unwrap()
            .1
            .unwrap()
            .expression(),
        "cm"
    );
    let late = base
        .scale_target_unit(&reference, "cm")?
        .continuous_color_scale(color_domain()?);
    assert_eq!(early.get_scale(&reference), Some((0., 2.)));
    assert_eq!(late.get_scale(&reference), Some((0., 20.)));
    assert_eq!(
        early
            .scale_target_unit(&reference, "m")?
            .get_scale(&reference),
        Some((0., 0.02))
    );
    assert_eq!(
        late.scale_target_unit(&reference, "m")?
            .get_scale(&reference),
        Some((0., 0.2))
    );
    Ok(())
}

#[test]
fn physical_normalization_moves_points_and_differences_separately() -> Result<()> {
    let base = scatter().point_color(
        ColorChannel::numeric(observations("temperature", [0., 10., 20.])).unit("°C")?,
    );
    let converted = |scale| -> Result<_> {
        let plot = base
            .clone()
            .continuous_color_scale(scale)
            .scale_target_unit(Channel::PointColor, "°F")?;
        let prepared = plot.description.measured_scale_copy()?.unwrap();
        Ok(prepared.continuous_color_scale_spec().unwrap().clone())
    };
    let original = ContinuousColorScale::sequential(
        Some(crate::scales::SequentialGradient::light(
            crate::style::OpaqueColor::rgb(30, 50, 230),
        )?),
        Some(ColorDomain::exact(0., 20.)?),
    )?;
    let fahrenheit = converted(original.clone())?;
    for (c, f) in [(0., 32.), (10., 50.), (20., 68.)] {
        assert_eq!(original.map_value(Some(c))?, fahrenheit.map_value(Some(f))?);
    }
    let cyclic = converted(ContinuousColorScale::cyclic(0., 20., None)?)?;
    assert_eq!(
        cyclic.get_normalization(),
        &Normalization::cyclic(32., 36.)?
    );
    let binned = converted(ContinuousColorScale::binned([0., 10., 20.], false, None)?)?;
    assert_eq!(
        binned.get_normalization(),
        &Normalization::binned([32., 50., 68.], false)?
    );
    let diverging = converted(ContinuousColorScale::diverging(
        10.,
        None,
        Some(ColorDomain::exact(0., 20.)?),
    )?)?;
    assert_eq!(diverging.get_center(), Some(50.));
    Ok(())
}

#[test]
fn size_width_and_materialized_alpha_keep_visual_ranges() -> Result<()> {
    let mass = observations("mass", [1000., 1500., 2000.]).unit("g")?;
    let alpha = AlphaValues::linear(mass.clone(), (1000., 2000.), (0.25, 0.75))?;
    let plot = scatter()
        .point_alpha(AlphaEncoding::observations(alpha.clone()))?
        .point_size(
            mass.clone(),
            SizeScale::area(2., 10.)?.domain(1000., 2000.)?,
        )
        .scale_target_unit(Channel::Size, "kg")?
        .scale_target_unit(Channel::PointAlpha, "kg")?;
    let prepared = plot.description.measured_scale_copy()?.unwrap();
    let (values, scale) = prepared.point_size_spec().unwrap();
    assert_eq!(values.get(1), Some(Some(1.5)));
    assert_eq!(scale.get_domain(), Some((1., 2.)));
    assert_eq!(scale.radius_range(), (2., 10.));
    let effective = prepared
        .alpha_inputs()
        .get(AlphaTarget::Point)
        .values()
        .unwrap();
    assert_eq!(effective.values(), alpha.values());
    assert_eq!(effective.examples().first(), Some(&(1., 0.25)));
    assert_eq!(effective.examples().last(), Some(&(2., 0.75)));
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mass.svg");
    plot.render()?.svg_preserve_text(&path)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(text.contains("mass (kg)"));
    assert!(text.contains("Mass (observation point alpha) (kg)"));
    let plot = Plot::line(
        observations("t", [0., 1., 2.]),
        observations("v", [1., 2., 3.]),
    )
    .line_width(mass, WidthScale::linear(1., 4.)?.domain(1000., 2000.)?)
    .scale_target_unit(Channel::LineWidth, "kg")?;
    assert_eq!(plot.get_scale(&Channel::Width.into()), Some((1., 2.)));
    plot.render()?;
    Ok(())
}

#[test]
fn direct_paints_and_missing_sources_do_not_acquire_a_scale() -> Result<()> {
    let fixed = ColorChannel::fixed(crate::Color::rgb(255, 0, 0));
    assert!(fixed.clone().unit("kg").is_err());
    assert!(scatter()
        .point_color(fixed)
        .scale_target_unit(Channel::Color, "kg")
        .is_err());
    assert!(scatter()
        .point_alpha(0.4)?
        .scale_target_unit(Channel::PointAlpha, "kg")
        .is_err());
    let bare = observations("mass", [1., 2., 3.]);
    assert!(scatter()
        .point_color(ColorChannel::numeric(bare.clone()))
        .scale_target_unit(Channel::Color, "kg")
        .is_err());
    assert!(ColorChannel::numeric(bare.clone().unit("mm")?)
        .unit("cm")
        .is_err());
    assert!(scatter()
        .point_color(ColorChannel::numeric(bare).unit("mm")?)
        .scale_target_unit(Channel::Color, "s")
        .is_err());
    Ok(())
}
#[test]
fn physical_color_style_applies_to_compatible_data_without_replacing_the_target() -> Result<()> {
    use crate::recipe::{PlotRecipeScope, Recipe, RecipeFigure};
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let distance = observations("distance", [0., 10., 20.]);
    let key = ScaleRef::from(Channel::PointColor);
    let source = scatter()
        .point_color(ColorChannel::numeric(distance.clone()).unit("mm")?)
        .continuous_color_scale(color_domain()?)
        .scale_target_unit(&key, "cm")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("physical.toml");
    source.get_recipe()?.write(&path)?;
    let full = Recipe::read(&path)?;
    let RecipeFigure::Scatter(rebuilt) =
        full.build_with([("x", &x), ("y", &y), ("point_color", &distance)])?
    else {
        panic!("expected scatter")
    };
    assert_eq!(rebuilt.get_scale(&key), Some((0., 2.)));
    assert_eq!(rebuilt.get_scale_unit(&key)?.unwrap().expression(), "mm");
    let target = scatter().point_color(ColorChannel::numeric(
        observations("depth", [0., 1., 2.]).unit("cm")?,
    ));
    let bad = scatter().point_color(ColorChannel::numeric(distance.unit("s")?));
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(bad.clone().apply_style(&style).is_err());
        let applied = target.clone().apply_style(&style)?;
        assert!(applied.get_scale_target_unit(&key)?.is_none());
        assert_eq!(applied.get_scale_unit(&key)?.unwrap().expression(), "cm");
        assert_eq!(applied.get_scale(&key), Some((0., 2.)));
        assert_eq!(
            applied.scale_target_unit(&key, "m")?.get_scale(&key),
            Some((0., 0.02))
        );
    }
    Ok(())
}

#[test]
fn automatic_targets_use_the_requested_domain_and_preserve_the_policy() -> Result<()> {
    let raw = observations("distance", [0., 0.001, 0.002]).unit("m")?;
    let plot = scatter()
        .point_color(ColorChannel::numeric(raw))
        .continuous_color_scale(color_domain()?)
        .scale_target_unit(Channel::Color, UnitTarget::automatic())?;
    let key = ScaleRef::from(Channel::Color);
    assert_eq!(
        plot.get_effective_scale_unit(&key)?.unwrap().expression(),
        "mm"
    );
    assert_eq!(plot.get_scale(&key), Some((0., 20_000.)));
    let visible = plot.scale_target_unit(
        &key,
        UnitTarget::automatic().domain(crate::units::UnitTargetDomain::Visible),
    )?;
    assert_eq!(
        visible
            .get_effective_scale_unit(&key)?
            .unwrap()
            .expression(),
        "m"
    );
    assert_eq!(visible.get_scale(&key), Some((0., 20.)));
    Ok(())
}

#[test]
fn physical_alpha_and_size_styles_keep_receiving_measurements() -> Result<()> {
    use crate::recipe::PlotRecipeScope;
    let grams = observations("mass", [1000., 1500., 2000.]).unit("g")?;
    let kg = observations("other", [1., 1.25, 2.]).unit("kg")?;
    let source = scatter()
        .point_size(
            grams.clone(),
            SizeScale::radius(2., 6.)?.domain(1000., 2000.)?,
        )
        .point_alpha(AlphaEncoding::observations(AlphaValues::linear(
            grams,
            (1000., 2000.),
            (0.25, 0.75),
        )?))?;
    let receiver = scatter()
        .point_size(kg.clone(), SizeScale::default())
        .point_alpha(AlphaEncoding::observations(AlphaValues::linear(
            kg,
            (0., 3.),
            (0., 1.),
        )?))?;
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        let applied = receiver.clone().apply_style(&style)?;
        assert_eq!(
            applied.get_scale(&Channel::PointSize.into()),
            Some((1., 2.))
        );
        let alpha = applied
            .description
            .alpha_inputs()
            .get(AlphaTarget::Point)
            .values()
            .unwrap();
        assert_eq!(alpha.values(), &[0.25, 0.375, 0.75]);
        assert_eq!(alpha.get_reference_unit().unwrap().expression(), "g");
        let measured = applied.description.measured_scale_copy()?.unwrap();
        let scaled = measured
            .alpha_inputs()
            .get(AlphaTarget::Point)
            .values()
            .unwrap();
        assert_eq!(scaled.examples().first(), Some(&(1., 0.25)));
        assert_eq!(scaled.examples().last(), Some(&(2., 0.75)));
        assert_eq!(
            alpha
                .get_numeric_source()
                .unwrap()
                .get_unit()
                .unwrap()
                .expression(),
            "kg"
        );
    }
    Ok(())
}

#[test]
fn heatmap_and_threshold_alpha_prepare_their_actual_inputs() -> Result<()> {
    let temperature = observations("temperature", [15., 20., 25.]).unit("°C")?;
    let heatmap = Plot::heatmap(
        crate::CategoryValues::new("x", ["a", "b", "c"])?,
        crate::CategoryValues::new("y", ["a", "a", "a"])?,
        temperature.clone(),
    )
    .scale_target_unit(Channel::FillColor, "°F")?;
    assert_eq!(heatmap.get_scale(&Channel::Color.into()), Some((59., 77.)));
    heatmap.render()?;
    let alpha = AlphaValues::threshold(temperature.clone(), [18., 22.], [0.1, 0.5, 0.9])?;
    let chart = scatter()
        .point_alpha(AlphaEncoding::observations(alpha))?
        .scale_target_unit(Channel::PointAlpha, "°F")?;
    let prepared = chart.description.measured_scale_copy()?.unwrap();
    let alpha = prepared
        .alpha_inputs()
        .get(AlphaTarget::Point)
        .values()
        .unwrap();
    assert_eq!(alpha.values(), &[0.1, 0.5, 0.9]);
    assert!(
        matches!(alpha.get_mapping(),crate::scales::AlphaMapping::Threshold { boundaries,.. } if boundaries.as_slice()==[64.4,71.6])
    );
    let mut calls = 0;
    let mapped = AlphaValues::continuous(temperature, (15., 25.), |t| {
        calls += 1;
        t / 30.
    })?;
    let count = calls;
    let chart = scatter()
        .point_alpha(AlphaEncoding::observations(mapped))?
        .scale_target_unit(Channel::PointAlpha, "°F")?;
    chart.render()?;
    assert_eq!(calls, count);
    Ok(())
}

fn colored(values: [f64; 3], unit: &str) -> Result<Plot<crate::kind::Scatter>> {
    Ok(scatter().point_color(ColorChannel::numeric(observations("reading", values)).unit(unit)?))
}

#[test]
fn overlay_full_and_domain_use_real_temperature_coordinates() -> Result<()> {
    use crate::scales::ScaleShare;
    let a = ScaleRef::from(Channel::PointColor);
    let b = ScaleRef::at(PanelPath::root(), LayerSlot::Added(0), Channel::Color);
    let plot = colored([15., 20., 25.], "°C")?
        .overlay(colored([50., 68., 86.], "°F")?)?
        .size(1100, 500);
    let members = [a.clone(), b.clone()];
    assert!(plot
        .clone()
        .scale_group_with(ScaleShare::Full, members.clone())
        .is_err());
    let domain = plot
        .clone()
        .scale_group_with(ScaleShare::Domain, members.clone())?;
    assert_eq!(domain.get_scale(&a), Some((10., 30.)));
    assert_eq!(domain.get_scale(&b), Some((50., 86.)));
    domain.render()?;
    let common = plot
        .scale_target_unit(&b, "°C")?
        .scale_group_with(ScaleShare::Full, members)?;
    assert_eq!(common.get_scale(&b), Some((10., 30.)));
    assert_eq!(common.get_scale(&a), Some((10., 30.)));
    assert_eq!(common.get_scale_unit(&b)?.unwrap().expression(), "°F");
    assert_eq!(
        common.get_effective_scale_unit(&b)?.unwrap().expression(),
        "°C"
    );
    common.render()?;
    assert!(common
        .clone()
        .scale_target_unit(&a, "°F")
        .and_then(|p| p.render())
        .is_err());
    Ok(())
}

#[test]
fn authored_layer_target_does_not_change_the_host_and_retires_with_the_slot() -> Result<()> {
    use crate::elements::{Element, Layer};
    let points = Layer::new([Element::point()])
        .x(observations("u", [1., 2., 3.]))?
        .y(observations("v", [1., 3., 2.]))?
        .point_color(
            ColorChannel::numeric(observations("time", [1000., 2000., 3000.])).unit("ms")?,
        )?
        .point_size(
            observations("mass", [1000., 2000., 3000.]).unit("g")?,
            SizeScale::default(),
        )?;
    let slot = LayerSlot::Added(0);
    let color = ScaleRef::at(PanelPath::root(), slot, Channel::PointColor);
    let size = ScaleRef::at(PanelPath::root(), slot, Channel::PointSize);
    let plot = colored([1., 2., 3.], "mm")?
        .add(points)?
        .scale_target_unit(&color, "s")?
        .scale_target_unit(&size, "kg")?
        .size(1200, 560);
    assert_eq!(
        plot.get_scale_unit(Channel::Color)?.unwrap().expression(),
        "mm"
    );
    assert_eq!(plot.get_scale(&color), Some((1., 3.)));
    assert_eq!(plot.get_scale(&size), Some((1., 3.)));
    plot.render()?;
    let removed = plot.element_ref(slot)?;
    let plot = plot.remove_elements([removed])?;
    assert!(plot.get_scale_unit(&color).is_err());
    plot.render()?;
    Ok(())
}

#[test]
fn component_units_convert_only_the_addressed_axis_and_roundtrip() -> Result<()> {
    use crate::scales::{ColorLut, ComponentColorScale};
    let colors = [(0, 0), (255, 0), (0, 255), (255, 255)].map(|(r, g)| crate::Color::rgb(r, g, 0));
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, colors)?)?
        .table_domains([Some(ColorDomain::exact(0., 20.)?), None])?;
    let columns = [
        observations("distance", [0., 10., 20.]),
        observations("mass", [1000., 2000., 3000.]),
    ];
    let channel = ColorChannel::components(columns.clone(), scale)?
        .component_units([Some("mm"), Some("g")])?;
    let a = ScaleRef::from(Channel::Color).component(0);
    let b = ScaleRef::from(Channel::Color).component(1);
    let plot = scatter().point_color(channel).scale_target_unit(&a, "cm")?;
    assert_eq!(plot.get_scale(&a), Some((0., 2.)));
    assert_eq!(plot.get_scale(&b), Some((1000., 3000.)));
    assert!(plot.clone().scale_target_unit(Channel::Color, "s").is_err());
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let crate::recipe::RecipeFigure::Scatter(rebound) = plot.get_recipe()?.build_with([
        ("x", &x),
        ("y", &y),
        ("point_color_0", &columns[0]),
        ("point_color_1", &columns[1]),
    ])?
    else {
        panic!("scatter")
    };
    assert_eq!(rebound.get_scale(&a), Some((0., 2.)));
    assert_eq!(rebound.get_scale_unit(&b)?.unwrap().expression(), "g");
    rebound.render()?;
    Ok(())
}

#[test]
fn nested_canvas_plans_one_full_target_and_keeps_domain_units_separate() -> Result<()> {
    use crate::{scales::ScaleShare, Canvas};
    let a = ScaleRef::at(
        PanelPath::root().panel(0, 0).panel(0, 0),
        LayerSlot::Primary,
        Channel::PointColor,
    );
    let b = ScaleRef::at(
        PanelPath::root().panel(0, 1),
        LayerSlot::Primary,
        Channel::Color,
    );
    let chart = colored([0., 0.001, 0.002], "m")?;
    let child = Canvas::grid(1, 1)?.panel(0, 0, chart)?;
    let canvas = Canvas::grid(1, 2)?
        .size(1500, 600)
        .panel(0, 0, child)?
        .panel(0, 1, colored([10., 1000., 2000.], "mm")?)?;
    let members = [a.clone(), b.clone()];
    let domain = canvas
        .clone()
        .scale_group_with(ScaleShare::Domain, members.clone())?;
    assert_eq!(domain.get_scale(&a), Some((0., 2.)));
    assert_eq!(domain.get_scale(&b), Some((0., 2000.)));
    domain.render()?;
    assert!(canvas
        .clone()
        .scale_group_with(ScaleShare::Full, members.clone())
        .is_err());
    let common = canvas
        .clone()
        .scale_target_unit(&a, UnitTarget::automatic())?
        .scale_group_with(ScaleShare::Full, members.clone())?;
    assert_eq!(
        common.get_effective_scale_unit(&a)?.unwrap().expression(),
        "m"
    );
    assert_eq!(
        common.get_effective_scale_unit(&b)?.unwrap().expression(),
        "m"
    );
    assert_eq!(common.get_scale(&b), Some((0., 2.)));
    assert_eq!(common.get_scale_unit(&b)?.unwrap().expression(), "mm");
    assert_eq!(
        common.get_scale_target_unit(&a)?,
        Some(&UnitTarget::automatic())
    );
    assert!(canvas.get_scale_target_unit(&a)?.is_none());
    common.render()?;
    let cm = canvas
        .scale_target_unit(&a, "cm")?
        .scale_group_with(ScaleShare::Full, members)?;
    assert_eq!(cm.get_scale(&b), Some((0., 200.)));
    let recipe = cm.get_recipe()?;
    let mut inputs = crate::recipe::Bindings::new();
    for binding in recipe.bindings() {
        let name = binding.name();
        let column = if name.ends_with("point_color") {
            if name.starts_with("panel_0_1") {
                observations("reading", [10., 1000., 2000.])
            } else {
                observations("reading", [0., 0.001, 0.002])
            }
        } else if name.ends_with("_x") {
            observations("x", [0., 1., 2.])
        } else {
            observations("y", [1., 2., 1.])
        };
        inputs = inputs.bind(name, column)?;
    }
    let crate::recipe::RecipeFigure::Canvas(rebuilt) = recipe.build_with(&inputs)? else {
        panic!("canvas")
    };
    assert_eq!(
        rebuilt.get_scale_target_unit(&a)?,
        Some(&UnitTarget::fixed("cm")?)
    );
    assert_eq!(rebuilt.get_scale(&b), Some((0., 200.)));
    Ok(())
}

#[test]
fn visible_target_uses_the_actual_position_window() -> Result<()> {
    let chart = colored([0.001, 0.002, 2.], "m")?
        .x_unit("mm")?
        .x_limits(0., 1.)
        .x_target_unit("cm")?;
    let training = chart
        .clone()
        .scale_target_unit(Channel::Color, UnitTarget::automatic())?;
    let visible = chart.scale_target_unit(
        Channel::Color,
        UnitTarget::automatic().domain(crate::units::UnitTargetDomain::Visible),
    )?;
    assert_eq!(
        training
            .get_effective_scale_unit(Channel::Color)?
            .unwrap()
            .expression(),
        "m"
    );
    assert_eq!(
        visible
            .get_effective_scale_unit(Channel::Color)?
            .unwrap()
            .expression(),
        "mm"
    );
    assert_eq!(visible.get_scale(&Channel::Color.into()), Some((1., 2000.)));
    Ok(())
}

#[test]
fn shared_exact_domains_and_output_ranges_have_distinct_contracts() -> Result<()> {
    use crate::scales::ScaleShare;
    let chart = |unit: &str, hi: f64, radius: f64| -> Result<_> {
        Ok(scatter().point_size(
            observations("mass", [0., hi / 2., hi]).unit(unit)?,
            SizeScale::radius(2., radius)?.domain(0., hi)?,
        ))
    };
    let a = ScaleRef::from(Channel::Size);
    let b = ScaleRef::at(PanelPath::root(), LayerSlot::Added(0), Channel::PointSize);
    let group = |hi, radius, mode| {
        chart("kg", 2., 8.)?
            .overlay(chart("g", hi, radius)?)?
            .scale_target_unit(&a, "g")?
            .scale_group_with(mode, [a.clone(), b.clone()])
    };
    let plot = group(2000., 8., ScaleShare::Full)?;
    assert_eq!(plot.get_scale(&a), Some((0., 2000.)));
    assert_eq!(plot.get_scale(&b), Some((0., 2000.)));
    assert!(group(2001., 8., ScaleShare::Full).is_err());
    assert!(group(2000., 9., ScaleShare::Full).is_err());
    assert!(group(2000., 9., ScaleShare::Domain).is_ok());
    Ok(())
}

#[test]
fn binding_distinguishes_declared_color_units_from_inherited_measurements() -> Result<()> {
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let raw = observations("rain", [0., 10., 20.]);
    let cm = observations("rain", [0., 1., 2.]).unit("cm")?;
    for explicit in [true, false] {
        let channel = if explicit {
            ColorChannel::numeric(raw.clone()).unit("mm")?
        } else {
            ColorChannel::numeric(raw.clone().unit("mm")?)
        };
        let recipe = scatter()
            .point_color(channel)
            .continuous_color_scale(color_domain()?)
            .scale_target_unit(Channel::Color, "m")?
            .get_recipe()?;
        let role = &recipe
            .bindings()
            .iter()
            .find(|b| b.name() == "point_color")
            .unwrap()
            .requirements()[0];
        assert_eq!(
            role.target_unit()
                .unwrap()
                .fixed_unit()
                .unwrap()
                .expression(),
            "m"
        );
        assert_eq!(role.source_unit().is_some(), explicit);
        assert_eq!(role.observed_unit().is_some(), !explicit);
        let bind = |values: &NumericValues| {
            recipe.build_with([("x", &x), ("y", &y), ("point_color", values)])
        };
        assert!(bind(&raw.clone().unit("s")?).is_err());
        assert!(bind(if explicit { &cm } else { &raw }).is_err());
        let crate::recipe::RecipeFigure::Scatter(rebound) =
            bind(if explicit { &raw } else { &cm })?
        else {
            panic!("scatter")
        };
        assert_eq!(
            rebound
                .get_scale_unit(Channel::Color)?
                .unwrap()
                .expression(),
            if explicit { "mm" } else { "cm" }
        );
        assert_eq!(rebound.get_scale(&Channel::Color.into()), Some((0., 0.02)));
        rebound.render()?;
    }
    Ok(())
}

#[test]
fn inherited_size_width_and_alpha_require_metadata_and_keep_physical_styles() -> Result<()> {
    use crate::recipe::{Bindings, PlotRecipeScope, RecipeFigure};
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let bare = observations("mass", [1., 1.5, 2.]);
    let kg = bare.clone().unit("kg")?;
    let grams = observations("mass", [1000., 1500., 2000.]).unit("g")?;
    let points = scatter()
        .point_size(
            grams.clone(),
            SizeScale::radius(2., 6.)?.domain(1000., 2000.)?,
        )
        .point_alpha(AlphaEncoding::observations(AlphaValues::threshold(
            grams.clone(),
            [1200., 1800.],
            [0.25, 0.5, 0.75],
        )?))?;
    let line = Plot::line(x.clone(), y.clone())
        .line_width(grams, WidthScale::linear(1., 4.)?.domain(1000., 2000.)?);
    for recipe in [points.get_recipe()?, line.get_recipe()?] {
        let bind = |data: &NumericValues| {
            let mut inputs = Bindings::new();
            for binding in recipe.bindings() {
                let column = match binding.name() {
                    "x" => &x,
                    "y" => &y,
                    _ => data,
                };
                inputs = inputs.bind(binding.name(), column.clone())?;
            }
            recipe.build_with(&inputs)
        };
        assert!(bind(&bare).is_err());
        assert!(bind(&bare.clone().unit("s")?).is_err());
        match bind(&kg)? {
            RecipeFigure::Scatter(plot) => {
                assert_eq!(plot.get_scale(&Channel::Size.into()), Some((1., 2.)));
                assert_eq!(plot.get_scale_unit(Channel::PointAlpha)?, kg.get_unit());
                assert_eq!(
                    plot.get_point_alpha().values().unwrap().values(),
                    &[0.25, 0.5, 0.75]
                );
            }
            RecipeFigure::Line(plot) => {
                assert_eq!(plot.get_scale(&Channel::Width.into()), Some((1., 2.)));
            }
            _ => panic!("unexpected plot"),
        }
    }
    let receiver = Plot::line(x, y)
        .line_width(kg.clone(), WidthScale::default())
        .scale_target_unit(Channel::Width, "mg")?;
    for style in [
        line.get_recipe_with_scope(PlotRecipeScope::Style)?,
        line.get_recipe()?.style()?,
    ] {
        let styled = receiver.clone().apply_style(&style)?;
        assert_eq!(styled.get_scale_unit(Channel::Width)?, kg.get_unit());
        assert_eq!(styled.get_scale(&Channel::Width.into()), Some((1e6, 2e6)));
    }
    Ok(())
}

#[test]
fn mixed_component_binding_reinterprets_only_the_explicit_column() -> Result<()> {
    use crate::scales::{ColorLut, ComponentColorScale};
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let mm = observations("rain", [0., 10., 20.]).unit("mm")?;
    let cm = observations("rain", [0., 1., 2.]).unit("cm")?;
    let bare = observations("mass", [10., 15., 20.]);
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, [crate::Color::rgb(0, 0, 0); 4])?)?
        .table_domains([Some(ColorDomain::exact(0., 20.)?), None])?;
    let channel =
        ColorChannel::components([mm, bare.clone()], scale)?.component_units([None, Some("g")])?;
    let recipe = scatter().point_color(channel).get_recipe()?;
    let bind = |a: &NumericValues, b: &NumericValues| {
        recipe.build_with([
            ("x", &x),
            ("y", &y),
            ("point_color_0", a),
            ("point_color_1", b),
        ])
    };
    assert!(bind(&bare, &bare).is_err());
    assert!(bind(&cm, &bare.clone().unit("kg")?).is_err());
    let crate::recipe::RecipeFigure::Scatter(plot) = bind(&cm, &bare)? else {
        panic!("scatter")
    };
    assert_eq!(
        plot.get_scale(&ScaleRef::from(Channel::Color).component(0)),
        Some((0., 2.))
    );
    assert_eq!(
        plot.get_scale(&ScaleRef::from(Channel::Color).component(1)),
        Some((10., 20.))
    );
    Ok(())
}

fn check_local_axis_views(
    plot: &Plot<crate::kind::Scatter>,
    a: &ScaleRef,
    b: &ScaleRef,
) -> Result<()> {
    // A free axis and a local color scale must select the same original
    // rows, including when the axis edit belongs to a non-leading panel.
    use crate::{
        coordinates::{AxisOptions, AxisRef},
        elements::ViewTarget,
        layout::{FacetScales, FacetSpec},
        CategoryValues,
    };
    for site in ["a", "b"] {
        let local = plot
            .clone()
            .facet(
                FacetSpec::column(CategoryValues::new("site", ["b", "a", "b", "a"])?)
                    .column_order(["a", "b"])?
                    .scales(FacetScales::FreeY),
            )
            .y_unit("m")?
            .axis_in(
                ViewTarget::facet(site),
                AxisRef::Y,
                AxisOptions::new().target_unit("cm")?,
            )?
            .scale_target_unit(a, "mm")?
            .scale_target_unit(b, "cm")?;
        let measured = local.description.measured_copy()?.unwrap();
        assert_eq!(measured.payload.facet_scale_views.len(), 2);
        for (key, expected) in [
            ("a", [None, Some(1.), None, Some(2.)]),
            ("b", [Some(200.), None, Some(400.), None]),
        ] {
            let panel = &measured.payload.measured_facets[&crate::layout::FacetCell::single(key)];
            assert!(panel.payload.facet_scale_views.is_empty());
            let colors = panel.scalar_color().unwrap();
            assert_eq!(colors.stored_measurements(), 2);
            assert!(colors.iter().eq(expected));
            assert!(colors
                .select(&[3, 0, 3])?
                .iter()
                .eq([expected[3], expected[0], expected[3]]));
        }
        let out = local.render()?;
        for (key, y) in [("a", 3.), ("b", 1.)] {
            let panel = out
                .scene()
                .drawn_registry()
                .unwrap()
                .panel_projection(&PanelPath::root().facet(key))?;
            let (lo, hi) = panel.projection.0.y_range();
            let value = if key == site { y * 100. } else { y };
            assert!(lo <= value && value <= hi);
        }
    }
    Ok(())
}

fn unique_stored_columns<'a>(
    columns: impl IntoIterator<Item = &'a NumericValues>,
    exclude: &[usize],
) -> (usize, usize) {
    let mut seen: Vec<(usize, usize)> = Vec::new();
    for column in columns {
        let identity = column.stored_identity();
        if exclude.contains(&identity) || seen.iter().any(|(known, _)| *known == identity) {
            continue;
        }
        seen.push((identity, column.stored_measurements()));
    }
    (seen.len(), seen.iter().map(|(_, length)| *length).sum())
}

#[test]
#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "counts and renders the complete 128/256-row facet matrix with exact stored slots"
)]
fn facet_local_unit_matrix_avoids_cartesian_columns_and_renders_original_rows() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisRef},
        elements::ViewTarget,
        layout::{FacetScales, FacetSpec},
        CategoryValues,
    };
    let run_case = |label: &str,
                    n: usize,
                    f: usize,
                    axis_on: bool,
                    axis_site: &str,
                    color_sites: &[&str],
                    reverse: bool|
     -> Result<()> {
        let sites: Vec<String> = (0..f).map(|index| format!("s{index}")).collect();
        let mut x = Vec::new();
        let mut y = Vec::new();
        let mut power = Vec::new();
        let mut facet = Vec::new();
        for i in 0..n {
            x.push((i / f) as f64);
            y.push((i % 16) as f64);
            power.push(1. + (i % 17) as f64);
            facet.push(format!("s{}", i % f));
        }
        let order: Vec<String> = if reverse {
            sites.iter().rev().cloned().collect()
        } else {
            sites.clone()
        };
        let (width, height) = if f > 4 { (3600, 760) } else { (2600, 680) };
        let mut plot = Plot::scatter(
            NumericValues::new("x", x),
            NumericValues::new("temperature", y).unit("°C")?,
        )
        .point_color(ColorChannel::numeric(
            NumericValues::new("power", power).unit("m")?,
        ))
        .facet(
            FacetSpec::column(CategoryValues::new("site", facet)?)
                .column_order(order)?
                .scales(FacetScales::FreeY),
        )
        .size(width, height);
        for site in color_sites {
            let key = ScaleRef::at(
                PanelPath::root().facet(*site),
                LayerSlot::Primary,
                Channel::Color,
            );
            plot = plot.scale_target_unit(&key, "cm")?;
        }
        if axis_on {
            plot = plot.axis_in(
                ViewTarget::facet(axis_site),
                AxisRef::Y,
                AxisOptions::new().target_unit("°F")?,
            )?;
        }

        let original_color = plot.description.scalar_color().unwrap().stored_identity();
        let original_y = plot.description.measurement(1).unwrap().stored_identity();
        let measured = plot.description.measured_copy()?.unwrap();
        let mut color_columns = Vec::new();
        if let Some(column) = measured.scalar_color() {
            color_columns.push(column);
        }
        color_columns.extend(
            measured
                .payload
                .facet_scale_views
                .iter()
                .filter_map(|(_, view)| view.scalar_color()),
        );
        for panel in measured.payload.measured_facets.values() {
            if let Some(column) = panel.scalar_color() {
                color_columns.push(column);
            }
            color_columns.extend(
                panel
                    .payload
                    .facet_scale_views
                    .iter()
                    .filter_map(|(_, view)| view.scalar_color()),
            );
        }
        let color_count = unique_stored_columns(color_columns, &[original_color]);
        let rows_per_panel = n / f;
        assert_eq!(
            color_count,
            (color_sites.len(), color_sites.len() * rows_per_panel),
            "{label}: sparse local color columns"
        );

        let mut axis_columns = Vec::new();
        if let Some(column) = measured.measurement(1) {
            axis_columns.push(column);
        }
        axis_columns.extend(
            measured
                .payload
                .facet_scale_views
                .iter()
                .filter_map(|(_, view)| view.measurement(1)),
        );
        for panel in measured.payload.measured_facets.values() {
            if let Some(column) = panel.measurement(1) {
                axis_columns.push(column);
            }
        }
        let axis_count = unique_stored_columns(axis_columns, &[original_y]);
        let expected_axis = if axis_on { (f, n) } else { (0, 0) };
        assert_eq!(axis_count, expected_axis, "{label}: local axis columns");

        for (site_index, site) in sites.iter().enumerate() {
            let path = PanelPath::root().facet(site.as_str());
            let targeted = color_sites.contains(&site.as_str());
            let unit = if targeted { "cm" } else { "m" };
            let scale = if targeted { 100. } else { 1. };
            let view = measured.scale_view(&path);
            let view_color = view.scalar_color().unwrap();
            assert_eq!(view_color.get_unit().unwrap().expression(), unit);
            if targeted {
                assert_eq!(view_color.stored_measurements(), rows_per_panel);
            }
            let panel = measured
                .payload
                .measured_facets
                .get(&crate::layout::FacetCell::single(site.as_str()));
            if let Some(panel) = panel {
                assert_eq!(
                    panel
                        .scalar_color()
                        .unwrap()
                        .get_unit()
                        .unwrap()
                        .expression(),
                    unit
                );
            }
            for i in 0..n {
                if i % f == site_index {
                    let expected = (1. + (i % 17) as f64) * scale;
                    let actual = view_color.get(i).flatten().unwrap();
                    assert!(
                        (actual - expected).abs() < 1e-12,
                        "{label} {site} row {i}: {actual} != {expected}"
                    );
                    assert_eq!(view_color.source_slot(i), Some(i));
                    if let Some(panel) = panel {
                        let actual = panel.scalar_color().unwrap().get(i).flatten().unwrap();
                        assert!((actual - expected).abs() < 1e-12);
                        assert_eq!(panel.scalar_color().unwrap().source_slot(i), Some(i));
                    }
                } else if targeted {
                    assert_eq!(view_color.get(i), Some(None));
                    if let Some(panel) = panel {
                        assert_eq!(panel.scalar_color().unwrap().get(i), Some(None));
                    }
                }
            }
            let Some(panel) = panel else { continue };
            let expected_slots: Vec<usize> = (0..n).filter(|i| i % f == site_index).collect();
            assert_eq!(
                panel.payload.measurement_rows[1].as_deref(),
                Some(expected_slots.as_slice())
            );
            let panel_y = panel.measurement(1).unwrap();
            assert_eq!(panel_y.stored_measurements(), rows_per_panel);
            for i in 0..n {
                if i % f == site_index {
                    let raw = (i % 16) as f64;
                    let expected = if axis_on && site == axis_site {
                        raw * 9. / 5. + 32.
                    } else {
                        raw
                    };
                    let actual = panel_y.get(i).flatten().unwrap();
                    assert!(
                        (actual - expected).abs() < 1e-12,
                        "{label} {site} y row {i}: {actual} != {expected}"
                    );
                    assert_eq!(panel_y.source_slot(i), Some(i));
                } else {
                    assert_eq!(panel_y.get(i), Some(None));
                }
            }
        }

        let output = plot.render().map_err(|error| error.with_prefix(label))?;
        for (site_index, site) in sites.iter().enumerate() {
            let panel = output
                .scene()
                .drawn_registry()
                .unwrap()
                .panel_projection(&PanelPath::root().facet(site.as_str()))?;
            let (lo, hi) = panel.projection.0.y_range();
            assert!(lo <= hi);
            for i in (site_index..n).step_by(f) {
                let raw = (i % 16) as f64;
                let expected = if axis_on && site == axis_site {
                    raw * 9. / 5. + 32.
                } else {
                    raw
                };
                assert!(
                    lo <= expected && expected <= hi,
                    "{label} {site}: {expected} outside {lo}..{hi}"
                );
            }
            if axis_on && site == axis_site {
                assert!(hi > 30., "{label}: converted panel range {lo}..{hi}");
            } else {
                assert!(hi <= 20., "{label}: untouched panel range {lo}..{hi}");
            }
            let measurement = panel.metadata.measurement(&AxisRef::Y).unwrap();
            let expected_unit = if axis_on && site == axis_site {
                "°F"
            } else {
                "°C"
            };
            assert_eq!(
                measurement.effective.expression(),
                expected_unit,
                "{label} {site}: frozen y unit"
            );
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(format!("{label}.svg"));
        output.svg_preserve_text(&path)?;
        let text = std::fs::read_to_string(path)?;
        let labels: Vec<&str> = text.lines().filter(|line| line.contains("power")).collect();
        if !color_sites.is_empty() {
            assert!(
                text.contains("power (cm)"),
                "{label}: missing cm title; {labels:?}"
            );
            if color_sites.len() < f {
                assert!(
                    text.contains("power (m)"),
                    "{label}: missing m title; {labels:?}"
                );
            }
        }
        Ok(())
    };

    run_case(
        "128x4-axis-all-colors",
        128,
        4,
        true,
        "s0",
        &["s0", "s1", "s2", "s3"],
        false,
    )?;
    run_case(
        "128x4-nonleading-one-color",
        128,
        4,
        true,
        "s1",
        &["s2"],
        false,
    )?;
    run_case(
        "128x4-no-local-axis",
        128,
        4,
        false,
        "",
        &["s0", "s1", "s2", "s3"],
        false,
    )?;
    run_case("128x4-axis-only", 128, 4, true, "s3", &[], false)?;
    let all_eight = ["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"];
    run_case(
        "128x8-axis-all-colors",
        128,
        8,
        true,
        "s7",
        &all_eight,
        false,
    )?;
    run_case(
        "256x8-axis-all-colors",
        256,
        8,
        true,
        "s3",
        &all_eight,
        false,
    )?;
    run_case(
        "128x4-reversed-few-targets",
        128,
        4,
        true,
        "s1",
        &["s3", "s1"],
        true,
    )?;
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks complete-root sharing, local axis views and Canvas mounts together"
)]
fn facet_shared_domain_resolves_complete_root_with_local_axis_and_canvas() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisRef},
        elements::ViewTarget,
        layout::{FacetScales, FacetSpec},
        scales::ScaleShare,
        Canvas, CategoryValues,
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [1., 3., 4., 2.]),
    )
    .point_color(
        ColorChannel::numeric(NumericValues::new("length", [2., 0.001, 4., 0.002])).unit("m")?,
    )
    .facet(
        FacetSpec::column(CategoryValues::new("site", ["b", "a", "b", "a"])?)
            .column_order(["a", "b"])?
            .scales(FacetScales::FreeY),
    )
    .y_unit("m")?
    .size(1400, 540);
    let at = |site: &str| {
        ScaleRef::at(
            PanelPath::root().facet(site),
            LayerSlot::Primary,
            Channel::Color,
        )
    };
    let a = at("a");
    let b = at("b");
    let local = plot
        .clone()
        .axis_in(
            ViewTarget::facet("b"),
            AxisRef::Y,
            AxisOptions::new().target_unit("cm")?,
        )?
        .scale_target_unit(&a, "mm")?
        .scale_target_unit(&b, "cm")?
        .scale_group_with(ScaleShare::Domain, [a.clone(), b.clone()])?;
    assert_eq!(local.get_scale(&a), Some((1., 4000.)));
    assert_eq!(local.get_scale(&b), Some((0.1, 400.)));
    let measured = local.description.measured_copy()?.unwrap();
    for (site, unit, expected) in [
        ("a", "mm", [None, Some(1.), None, Some(2.)]),
        ("b", "cm", [Some(200.), None, Some(400.), None]),
    ] {
        let view = measured.scale_view(&PanelPath::root().facet(site));
        let colors = view.scalar_color().unwrap();
        assert_eq!(colors.get_unit().unwrap().expression(), unit);
        assert_eq!(colors.stored_measurements(), 2);
        assert!(colors.iter().eq(expected));
        let panel = measured
            .payload
            .measured_facets
            .get(&crate::layout::FacetCell::single(site))
            .expect("local axis panel");
        let panel_colors = panel.scalar_color().unwrap();
        assert_eq!(panel_colors.get_unit().unwrap().expression(), unit);
        assert!(panel_colors.iter().eq(expected));
    }

    let output = local.render()?;
    let registry = output.scene().drawn_registry().unwrap();
    let panel_a = registry.panel_projection(&PanelPath::root().facet("a"))?;
    let panel_b = registry.panel_projection(&PanelPath::root().facet("b"))?;
    for value in [2., 3.] {
        let (lo, hi) = panel_a.projection.0.y_range();
        assert!(lo <= value && value <= hi, "a: {value} outside {lo}..{hi}");
    }
    for value in [100., 400.] {
        let (lo, hi) = panel_b.projection.0.y_range();
        assert!(lo <= value && value <= hi, "b: {value} outside {lo}..{hi}");
    }
    assert!(panel_b.projection.0.y_range().1 > 50.);
    assert_eq!(
        panel_a
            .metadata
            .measurement(&AxisRef::Y)
            .unwrap()
            .effective
            .expression(),
        "m"
    );
    assert_eq!(
        panel_b
            .metadata
            .measurement(&AxisRef::Y)
            .unwrap()
            .effective
            .expression(),
        "cm"
    );
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("shared-local.svg");
    output.svg_preserve_text(&file)?;
    let text = std::fs::read_to_string(file)?;
    assert!(
        text.contains("length (mm)") && text.contains("length (cm)"),
        "expected both shared group display units"
    );

    let ungrouped = plot
        .clone()
        .axis_in(
            ViewTarget::facet("b"),
            AxisRef::Y,
            AxisOptions::new().target_unit("cm")?,
        )?
        .scale_target_unit(&a, "mm")?
        .scale_target_unit(&b, "cm")?;
    let mounted = |site: &str| {
        ScaleRef::at(
            PanelPath::root().panel(0, 0).facet(site),
            LayerSlot::Primary,
            Channel::Color,
        )
    };
    let canvas = Canvas::grid(1, 1)?
        .panel(0, 0, ungrouped)?
        .size(1500, 600)
        .scale_group_with(ScaleShare::Domain, [mounted("a"), mounted("b")])?;
    assert_eq!(canvas.get_scale(&mounted("a")), Some((1., 4000.)));
    assert_eq!(canvas.get_scale(&mounted("b")), Some((0.1, 400.)));
    let canvas_output = canvas.render()?;
    let canvas_registry = canvas_output.scene().drawn_registry().unwrap();
    for (site, unit, values) in [("a", "m", [2., 3.]), ("b", "cm", [100., 400.])] {
        let panel = canvas_registry.panel_projection(&PanelPath::root().panel(0, 0).facet(site))?;
        let (lo, hi) = panel.projection.0.y_range();
        for value in values {
            assert!(
                lo <= value && value <= hi,
                "{site}: {value} outside {lo}..{hi}"
            );
        }
        assert_eq!(
            panel
                .metadata
                .measurement(&AxisRef::Y)
                .unwrap()
                .effective
                .expression(),
            unit
        );
    }
    let local_canvas = Canvas::grid(1, 1)?.panel(0, 0, local)?.size(1500, 600);
    let mounted_a = ScaleRef::at(
        PanelPath::root().panel(0, 0).facet("a"),
        LayerSlot::Primary,
        Channel::Color,
    );
    assert_eq!(local_canvas.get_scale(&mounted_a), Some((1., 4000.)));
    local_canvas.render()?;
    Ok(())
}

#[test]
fn facet_local_log_scales_skip_outside_zeros_and_keep_missing_values() -> Result<()> {
    use crate::{layout::FacetSpec, CategoryValues};
    let power = NumericValues::nullable(
        "power",
        [
            Some(0.),
            Some(100.),
            Some(0.),
            Some(1.),
            Some(0.),
            None,
            Some(0.),
            Some(1000.),
        ],
    )
    .unit("mW")?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3., 4., 5., 6., 7.]),
        NumericValues::new("y", [1., 2., 3., 4., 5., 6., 7., 8.]),
    )
    .point_color(ColorChannel::numeric(power))
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["a", "b", "a", "b", "a", "b", "a", "b"],
    )?))
    .size(1400, 560);
    let key = ScaleRef::at(
        PanelPath::root().facet("b"),
        LayerSlot::Primary,
        Channel::Color,
    );
    let local = plot.scale_target_unit(&key, "dBm")?;
    let measured = local.description.measured_copy()?.unwrap();
    let view_b = measured.scale_view(&PanelPath::root().facet("b"));
    let colors = view_b.scalar_color().unwrap();
    assert_eq!(colors.get_unit().unwrap().expression(), "dBm");
    assert_eq!(colors.stored_measurements(), 3);
    assert_eq!(colors.get(0), Some(None));
    assert_eq!(colors.get(1), Some(Some(20.)));
    assert_eq!(colors.get(2), Some(None));
    assert!((colors.get(3).flatten().unwrap()).abs() < 1e-12);
    assert_eq!(colors.get(4), Some(None));
    assert_eq!(colors.get(5), Some(None));
    assert_eq!(colors.get(6), Some(None));
    assert!((colors.get(7).flatten().unwrap() - 30.).abs() < 1e-12);
    assert_eq!(colors.source_slot(7), Some(7));
    assert_eq!(colors.is_valid(5), Some(false));
    assert_eq!(colors.is_valid(7), Some(true));
    // Untargeted panel keeps its original zeros and source units.
    let view_a = measured.scale_view(&PanelPath::root().facet("a"));
    let source = view_a.scalar_color().unwrap();
    assert_eq!(source.get_unit().unwrap().expression(), "mW");
    assert_eq!(source.get(0), Some(Some(0.)));
    assert_eq!(source.get(1), Some(Some(100.)));
    local.render()?;
    Ok(())
}

#[test]
fn facet_targets_respect_original_keys_and_shared_scale_ownership() -> Result<()> {
    use crate::{layout::FacetSpec, scales::ScaleShare, Canvas, CategoryValues};
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [1., 3., 4., 2.]),
    )
    .point_color(
        ColorChannel::numeric(NumericValues::new("length", [2., 0.001, 4., 0.002])).unit("m")?,
    )
    .facet(
        FacetSpec::column(CategoryValues::new("site", ["b", "a", "b", "a"])?)
            .column_order(["a", "b"])?,
    )
    .size(1400, 540);
    let at = |s: &str| {
        ScaleRef::at(
            PanelPath::root().facet(s),
            LayerSlot::Primary,
            Channel::Color,
        )
    };
    let a = at("a");
    let b = at("b");
    check_local_axis_views(&plot, &a, &b)?;
    let independent = plot
        .clone()
        .scale_target_unit(&a, UnitTarget::automatic())?;
    assert_eq!(independent.get_scale(&a), Some((1., 2.)));
    assert_eq!(independent.get_scale(&b), Some((2., 4.)));
    assert_eq!(
        independent
            .get_effective_scale_unit(&a)?
            .unwrap()
            .expression(),
        "mm"
    );
    assert_eq!(independent.get_scale_unit(&a)?.unwrap().expression(), "m");
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("local.svg");
    independent.render()?.svg_preserve_text(&file)?;
    let text = std::fs::read_to_string(file)?;
    assert!(
        text.contains("length (mm)") && text.contains("length (m)"),
        "{:?}",
        text.lines()
            .filter(|l| l.contains("length ("))
            .collect::<Vec<_>>()
    );
    assert!(independent
        .clone()
        .scale_target_unit(at("missing"), "cm")
        .is_err());
    let domain = independent
        .clone()
        .scale_group_with(ScaleShare::Domain, [a.clone(), b.clone()])?;
    assert_eq!(domain.get_scale(&a), Some((1., 4000.)));
    assert_eq!(domain.get_scale(&b), Some((0.001, 4.)));
    let domain = domain.scale_target_unit(&b, "cm")?;
    assert_eq!(domain.get_scale(&b), Some((0.1, 400.)));
    domain.render()?;
    let full = plot
        .clone()
        .scale_group_with(ScaleShare::Full, [a.clone(), b.clone()])?;
    assert!(full.clone().scale_target_unit(&a, "mm").is_err());
    assert!(full.clone().clear_scale_target_unit(&b).is_err());
    assert_eq!(full.get_scale(&a), Some((0.001, 4.)));
    let panel = PanelPath::root().panel(0, 0);
    let mounted = |site: &str| {
        ScaleRef::at(
            panel.clone().facet(site),
            LayerSlot::Primary,
            Channel::PointColor,
        )
    };
    let canvas = Canvas::grid(1, 1)?
        .panel(0, 0, plot)?
        .scale_group_with(ScaleShare::Full, [mounted("a"), mounted("b")])?;
    assert!(canvas.scale_target_unit(mounted("a"), "cm").is_err());
    Ok(())
}

#[test]
fn domain_bridge_keeps_full_peers_in_one_representation() -> Result<()> {
    use crate::{scales::ScaleShare, Canvas};
    let key = |i| {
        ScaleRef::at(
            PanelPath::root().panel(0, i),
            LayerSlot::Primary,
            Channel::Color,
        )
    };
    let canvas = Canvas::grid(1, 3)?
        .size(1800, 580)
        .panel(0, 0, colored([0., 10., 20.], "°C")?)?
        .panel(0, 1, colored([50., 68., 86.], "°F")?)?
        .panel(0, 2, colored([20., 30., 40.], "°C")?)?
        .scale_target_unit(key(1), "°C")?
        .scale_group_with(ScaleShare::Full, [key(0), key(1)])?
        .scale_group_with(ScaleShare::Domain, [key(1), key(2)])?
        .scale_target_unit(key(2), "°F")?;
    assert_eq!(canvas.get_scale(&key(0)), Some((0., 40.)));
    assert_eq!(canvas.get_scale(&key(1)), Some((0., 40.)));
    assert_eq!(canvas.get_scale(&key(2)), Some((32., 104.)));
    assert!(canvas.clone().scale_target_unit(key(0), "°F").is_err());
    assert!(canvas.clone().clear_scale_target_unit(key(1)).is_err());
    canvas.render()?;
    Ok(())
}

#[test]
fn level_colors_thresholds_and_materialized_opacity_use_the_same_reference() -> Result<()> {
    let power = observations("power", [0.1, 1., 10.]).unit("mW")?;
    let threshold = AlphaValues::threshold(power.clone(), [1.], [0.25, 0.75])?;
    let scale = ContinuousColorScale::binned(
        [0.1, 1., 10.],
        false,
        Some(crate::scales::SequentialGradient::light(
            crate::style::OpaqueColor::rgb(35, 55, 215),
        )?),
    )?;
    let plot = scatter()
        .point_color(ColorChannel::numeric(power.clone()))
        .continuous_color_scale(scale.clone())
        .point_alpha(AlphaEncoding::observations(threshold))?
        .scale_target_unit(Channel::Color, "dBm")?
        .scale_target_unit(Channel::PointAlpha, "dBm")?
        .size(1100, 560);
    let prepared = plot.description.measured_scale_copy()?.unwrap();
    let levels = prepared.continuous_color_scale_spec().unwrap();
    assert_eq!(
        levels.get_normalization(),
        &Normalization::binned([-10., 0., 10.], false)?
    );
    for (mw, dbm) in [(0.1, -10.), (1., 0.), (10., 10.)] {
        assert_eq!(scale.map_value(Some(mw))?, levels.map_value(Some(dbm))?);
    }
    let alpha = prepared
        .alpha_inputs()
        .get(AlphaTarget::Point)
        .values()
        .unwrap();
    assert_eq!(alpha.values(), &[0.25, 0.75, 0.75]);
    assert!(
        matches!(alpha.get_mapping(),crate::scales::AlphaMapping::Threshold{boundaries,..} if boundaries==&[0.])
    );
    plot.render()?;
    let opacity = AlphaValues::log10(power, (0.1, 10.), (0.25, 0.75))?;
    let log = scatter()
        .point_alpha(AlphaEncoding::observations(opacity.clone()))?
        .scale_target_unit(Channel::PointAlpha, "dBm")?;
    let measured = log.description.measured_scale_copy()?.unwrap();
    assert_eq!(
        measured
            .alpha_inputs()
            .get(AlphaTarget::Point)
            .values()
            .unwrap()
            .values(),
        opacity.values()
    );
    log.render()?;
    assert!(colored([0., 1., 10.], "mW")?
        .scale_target_unit(Channel::Color, "dBm")?
        .render()
        .is_err());
    assert!(colored([1., 2., 3.], "mW")?
        .continuous_color_scale(ContinuousColorScale::cyclic(1., 2., None)?)
        .scale_target_unit(Channel::Color, "dBm")?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn spectral_color_requires_explicit_relation_preserves_source_and_rebinds() -> Result<()> {
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let raw = observations("wavelength", [400., 500., 800.]).unit("nm")?;
    let plot = scatter()
        .point_color(ColorChannel::numeric(raw.clone()))
        .continuous_color_scale(ContinuousColorScale::sequential(
            None,
            Some(ColorDomain::exact(400., 800.)?),
        )?);
    assert!(plot
        .clone()
        .scale_target_unit(Channel::Color, "Hz")
        .is_err());
    let eq = Equivalency::spectral();
    let plot = plot.scale_target_unit_with(Channel::Color, "Hz", eq)?;
    let key = ScaleRef::from(Channel::PointColor);
    assert_eq!(
        plot.get_scale(&key),
        Some((374_740_572_500_000., 749_481_145_000_000.))
    );
    assert_eq!(plot.get_scale_unit(&key)?, raw.get_unit());
    let view = plot.description.measured_scale_copy()?.unwrap();
    assert_eq!(
        view.scalar_color().unwrap().get(1),
        Some(Some(599_584_916_000_000.))
    );
    plot.render()?;
    let recipe = plot.get_recipe()?;
    let bind = |v: &NumericValues| recipe.build_with([("x", &x), ("y", &y), ("point_color", v)]);
    assert!(bind(&raw.converted_with("Hz", eq)?).is_err());
    let crate::recipe::RecipeFigure::Scatter(rebound) = bind(&raw.converted("µm")?)? else {
        panic!("scatter")
    };
    assert_eq!(rebound.get_scale_equivalency(&key)?, Some(eq));
    assert_eq!(rebound.get_scale(&key), plot.get_scale(&key));
    assert_eq!(
        plot.clear_scale_target_unit(&key)?.get_scale(&key),
        Some((400., 800.))
    );
    Ok(())
}

#[test]
fn facet_level_conversions_ignore_other_sites_zero_readings() -> Result<()> {
    use crate::{layout::FacetSpec, CategoryValues};
    let power = NumericValues::new("power", [0., 0.1, 0., 10.]).unit("mW")?;
    let alpha = AlphaValues::threshold(power.clone(), [1.], [0.25, 0.75])?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [1., 3., 4., 2.]),
    )
    .point_color(ColorChannel::numeric(power))
    .point_alpha(AlphaEncoding::observations(alpha))?
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["off", "on", "off", "on"],
    )?))
    .size(1420, 580);
    let at = |site: &str, channel| {
        ScaleRef::at(PanelPath::root().facet(site), LayerSlot::Primary, channel)
    };
    let color = at("on", Channel::Color);
    let opacity = at("on", Channel::PointAlpha);
    let plot = plot
        .scale_target_unit(&color, "dBm")?
        .scale_target_unit(&opacity, "dBm")?;
    assert_eq!(plot.get_scale(&color), Some((-10., 10.)));
    let measured = plot.description.measured_scale_copy()?.unwrap();
    let local = measured.scale_view(opacity.panel());
    let alpha = local
        .alpha_inputs()
        .get(AlphaTarget::Point)
        .values()
        .unwrap();
    assert_eq!(alpha.get_numeric_source().unwrap().get(0), Some(None));
    assert_eq!(alpha.get_numeric_source().unwrap().get(1), Some(Some(-10.)));
    assert_eq!(alpha.values(), &[0.25, 0.25, 0.25, 0.75]);
    assert_eq!(
        plot.get_effective_scale_unit(at("off", Channel::PointAlpha))?
            .unwrap()
            .expression(),
        "mW"
    );
    plot.render()?;
    assert!(plot
        .scale_target_unit(at("off", Channel::PointAlpha), "dBm")?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn authored_frequency_domains_keep_their_relation_after_clearing_the_target() -> Result<()> {
    use crate::recipe::{PlotRecipeScope, RecipeFigure};
    let relation = Equivalency::spectral();
    let wavelength = observations("wavelength", [400., 500., 800.]).unit("nm")?;
    let input = scatter()
        .point_color(ColorChannel::numeric(wavelength.clone()))
        .point_size(wavelength.clone(), SizeScale::default());
    let shown = input
        .clone()
        .scale_target_unit_with(Channel::Color, "THz", relation)?
        .scale_target_unit_with(Channel::Size, "THz", relation)?;
    let (lo, hi) = (374.740_572_5, 749.481_145);
    let plot = shown
        .clone()
        .continuous_color_scale(ContinuousColorScale::sequential(
            None,
            Some(ColorDomain::exact(lo, hi)?),
        )?)
        .point_size(
            wavelength.clone(),
            SizeScale::radius(3., 9.)?.domain(lo, hi)?,
        );
    let cleared = plot
        .clone()
        .clear_scale_target_unit(Channel::Color)?
        .clear_scale_target_unit(Channel::Size)?;
    for key in [Channel::Color, Channel::Size] {
        assert_eq!(cleared.get_scale_equivalency(key)?, None);
        assert_eq!(
            cleared
                .get_scale_physical_domain(key)?
                .unwrap()
                .1
                .unwrap()
                .expression(),
            "THz"
        );
        assert_eq!(cleared.get_scale(&key.into()), Some((400., 800.)));
    }
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let RecipeFigure::Scatter(rebound) = cleared.get_recipe()?.build_with([
        ("x", &x),
        ("y", &y),
        ("point_color", &wavelength),
        ("point_size", &wavelength),
    ])?
    else {
        panic!("scatter")
    };
    for key in [Channel::Color, Channel::Size] {
        assert_eq!(rebound.get_scale_equivalency(key)?, None);
        assert_eq!(rebound.get_scale(&key.into()), Some((400., 800.)));
    }
    for style in [
        plot.get_recipe_with_scope(PlotRecipeScope::Style)?,
        plot.get_recipe()?.style()?,
    ] {
        assert!(input.clone().apply_style(&style).is_err());
        let styled = shown.clone().apply_style(&style)?;
        for key in [Channel::Color, Channel::Size] {
            assert_eq!(styled.get_scale_equivalency(key)?, Some(relation));
            assert_eq!(styled.get_scale(&key.into()), Some((lo, hi)));
        }
    }
    Ok(())
}

#[test]
fn full_alpha_compares_materialized_examples_after_level_conversion() -> Result<()> {
    use crate::{scales::ScaleShare, Canvas};
    let power = observations("power", [0.1, 1., 10.]).unit("mW")?;
    let levels = power.converted("dBm")?;
    let channel = |input, domain| -> Result<_> {
        scatter().point_alpha(AlphaEncoding::observations(AlphaValues::linear(
            input,
            domain,
            (0.25, 0.75),
        )?))
    };
    let a = channel(power, (0.1, 10.))?.scale_target_unit(Channel::PointAlpha, "dBm")?;
    let b = channel(levels, (-10., 10.))?;
    let key = |col| {
        ScaleRef::at(
            PanelPath::root().panel(0, col),
            LayerSlot::Primary,
            Channel::PointAlpha,
        )
    };
    let page = Canvas::grid(1, 2)?.panel(0, 0, a)?.panel(0, 1, b)?;
    assert!(page
        .clone()
        .scale_group_with(ScaleShare::Full, [key(0), key(1)])
        .is_err());
    let page = page.scale_group_with(ScaleShare::Domain, [key(0), key(1)])?;
    assert_eq!(page.get_scale(&key(1)), Some((-10., 10.)));
    Ok(())
}
