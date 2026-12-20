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
