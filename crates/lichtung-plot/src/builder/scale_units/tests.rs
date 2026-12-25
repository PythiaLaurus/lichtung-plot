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
fn measured_copy_converts_color_once_when_an_axis_also_changes_unit() -> Result<()> {
    let temperature = observations("temperature", [15., 20., 25.]);
    let plot = scatter()
        .x_unit("cm")?
        .x_target_unit("mm")?
        .point_color(ColorChannel::numeric(temperature).unit("°C")?)
        .scale_target_unit(Channel::PointColor, "°F")?;
    let prepared = plot.description.measured_copy()?.unwrap();
    assert_eq!(prepared.scalar_color().unwrap().get(1), Some(Some(68.)));
    assert_eq!(
        plot.description.scalar_color().unwrap().get(1),
        Some(Some(20.))
    );
    Ok(())
}

#[test]
fn bare_color_domain_captures_the_unit_at_the_time_it_is_set() -> Result<()> {
    let color = ColorChannel::numeric(observations("distance", [0., 10., 20.]).unit("mm")?);
    let key = ScaleRef::from(Channel::PointColor);
    let base = scatter().point_color(color);
    let early = base
        .clone()
        .continuous_color_scale(color_domain()?)
        .scale_target_unit(&key, "cm")?;
    let late = base
        .scale_target_unit(&key, "cm")?
        .continuous_color_scale(color_domain()?);
    // Both domains end at the number 20, in mm before the change and cm after.
    assert_eq!(
        early.scale_target_unit(&key, "m")?.get_scale(&key),
        Some((0., 0.02))
    );
    assert_eq!(
        late.scale_target_unit(&key, "m")?.get_scale(&key),
        Some((0., 0.2))
    );
    Ok(())
}

#[test]
fn cyclic_temperature_scale_offsets_the_origin_but_not_the_period() -> Result<()> {
    let temperature = observations("temperature", [0., 10., 20.]);
    let plot = scatter()
        .point_color(ColorChannel::numeric(temperature).unit("°C")?)
        .continuous_color_scale(ContinuousColorScale::cyclic(0., 20., None)?)
        .scale_target_unit(Channel::PointColor, "°F")?;
    let prepared = plot.description.measured_scale_copy()?.unwrap();
    let scale = prepared.continuous_color_scale_spec().unwrap();
    assert_eq!(scale.get_normalization(), &Normalization::cyclic(32., 36.)?);
    Ok(())
}

#[test]
fn converting_the_size_domain_leaves_the_physical_radii_unchanged() -> Result<()> {
    let mass = observations("mass", [1000., 1500., 2000.]).unit("g")?;
    let plot = scatter()
        .point_size(mass, SizeScale::area(2., 10.)?.domain(1000., 2000.)?)
        .scale_target_unit(Channel::Size, "kg")?;
    let prepared = plot.description.measured_scale_copy()?.unwrap();
    let (values, scale) = prepared.point_size_spec().unwrap();
    assert_eq!(values.get(1), Some(Some(1.5)));
    assert_eq!(scale.get_domain(), Some((1., 2.)));
    assert_eq!(scale.radius_range(), (2., 10.));
    Ok(())
}

#[test]
fn a_target_cannot_imply_a_unit_for_bare_color_values() {
    let bare = observations("mass", [1., 2., 3.]);
    assert!(scatter()
        .point_color(ColorChannel::numeric(bare))
        .scale_target_unit(Channel::Color, "kg")
        .is_err());
}

#[test]
fn applying_a_color_domain_converts_the_limits_to_the_receivers_unit() -> Result<()> {
    let key = ScaleRef::from(Channel::PointColor);
    let style = colored([0., 10., 20.], "mm")?
        .continuous_color_scale(color_domain()?)
        .scale_target_unit(&key, "cm")?
        .get_recipe()?
        .style()?;
    let applied = colored([0., 0.5, 1.], "m")?.apply_style(&style)?;
    assert_eq!(applied.get_scale(&key), Some((0., 0.02)));
    assert!(applied.get_scale_target_unit(&key)?.is_none());
    Ok(())
}

#[test]
fn visible_color_policy_uses_the_authored_domain_for_prefix_selection() -> Result<()> {
    let key = ScaleRef::from(Channel::PointColor);
    let plot = colored([0., 0.001, 0.002], "m")?
        .continuous_color_scale(color_domain()?)
        .scale_target_unit(
            &key,
            UnitTarget::automatic().domain(crate::units::UnitTargetDomain::Visible),
        )?;
    // The points span only 2 mm, but the authored color domain extends to 20 m.
    assert_eq!(plot.get_scale(&key), Some((0., 20.)));
    Ok(())
}

#[test]
fn an_opacity_style_recomputes_the_receivers_opacity_in_the_original_reference() -> Result<()> {
    let grams = observations("mass", [1000., 1500., 2000.]).unit("g")?;
    let kg = observations("other", [1., 1.25, 2.]).unit("kg")?;
    let opacity = |values, domain, range| -> Result<_> {
        scatter().point_alpha(AlphaEncoding::observations(AlphaValues::linear(
            values, domain, range,
        )?))
    };
    let style = opacity(grams, (1000., 2000.), (0.25, 0.75))?
        .get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)?;
    let applied = opacity(kg, (0., 3.), (0., 1.))?.apply_style(&style)?;
    let values = applied
        .description
        .alpha_inputs()
        .get(AlphaTarget::Point)
        .values()
        .unwrap();
    // 1250 g is one quarter of the way from 1000 to 2000, not the donor's midpoint.
    assert_eq!(values.values(), &[0.25, 0.375, 0.75]);
    Ok(())
}

#[test]
fn converting_alpha_thresholds_keeps_the_materialized_side_of_a_boundary() -> Result<()> {
    let temperature = observations("temperature", [15., 20., 25.]).unit("°C")?;
    let alpha = AlphaValues::threshold(temperature, [20.], [0.1, 0.9])?;
    let chart = scatter()
        .point_alpha(AlphaEncoding::observations(alpha))?
        .scale_target_unit(Channel::PointAlpha, "°F")?;
    let prepared = chart.description.measured_scale_copy()?.unwrap();
    let alpha = prepared
        .alpha_inputs()
        .get(AlphaTarget::Point)
        .values()
        .unwrap();
    assert_eq!(alpha.values(), &[0.1, 0.9, 0.9]);
    let crate::scales::AlphaMapping::Threshold { boundaries, .. } = alpha.get_mapping() else {
        panic!("expected threshold mapping")
    };
    assert_eq!(boundaries.as_slice(), &[68.]);
    Ok(())
}

fn colored(values: [f64; 3], unit: &str) -> Result<Plot<crate::kind::Scatter>> {
    Ok(scatter().point_color(ColorChannel::numeric(observations("reading", values)).unit(unit)?))
}

#[test]
fn domain_sharing_converts_both_extremes_back_to_each_layers_temperature_unit() -> Result<()> {
    let host = ScaleRef::from(Channel::PointColor);
    let overlay = ScaleRef::at(PanelPath::root(), LayerSlot::Added(0), Channel::Color);
    let plot = colored([0., 10., 20.], "°C")?
        .overlay(colored([50., 68., 86.], "°F")?)?
        .scale_group_with(
            crate::scales::ScaleShare::Domain,
            [host.clone(), overlay.clone()],
        )?;
    assert_eq!(plot.get_scale(&host), Some((0., 30.)));
    assert_eq!(plot.get_scale(&overlay), Some((32., 86.)));
    Ok(())
}

#[test]
fn removing_the_colored_layer_retires_its_unit_without_changing_the_host() -> Result<()> {
    use crate::elements::{Element, Layer};
    let layer = Layer::new([Element::point()])
        .x(observations("u", [1., 2., 3.]))?
        .y(observations("v", [1., 3., 2.]))?
        .point_color(
            ColorChannel::numeric(observations("time", [1000., 2000., 3000.])).unit("ms")?,
        )?;
    let slot = LayerSlot::Added(0);
    let color = ScaleRef::at(PanelPath::root(), slot, Channel::PointColor);
    let host = ScaleRef::from(Channel::Color);
    let plot = colored([5., 6., 7.], "mm")?
        .add(layer)?
        .scale_target_unit(&color, "s")?;
    assert_eq!(plot.get_scale(&color), Some((1., 3.)));
    let removed = plot.element_ref(slot)?;
    let plot = plot.remove_elements([removed])?;
    assert!(plot.get_scale_unit(&color).is_err());
    assert_eq!(plot.get_scale(&host), Some((5., 7.)));
    Ok(())
}

#[test]
fn a_second_component_target_keeps_the_first_components_facet_mask() -> Result<()> {
    use crate::{
        layout::FacetSpec,
        scales::{ColorLut, ComponentColorScale},
    };
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, [crate::Color::rgb(0, 0, 0); 4])?)?;
    // The other site has zero power (undefined in dBm) and the largest mass.
    let colors = ColorChannel::components(
        [
            observations("power", [1., 0., 100.]).unit("mW")?,
            observations("mass", [1000., 9000., 2000.]).unit("g")?,
        ],
        scale,
    )?;
    let panel = PanelPath::root().facet("a");
    let key = ScaleRef::at(panel, LayerSlot::Primary, Channel::Color);
    let power = key.clone().component(0);
    let mass = key.component(1);
    let plot = scatter()
        .point_color(colors)
        .facet(FacetSpec::column(crate::CategoryValues::new(
            "site",
            ["a", "b", "a"],
        )?))
        .scale_target_unit(&power, "dBm")?
        .scale_target_unit(&mass, "kg")?;
    assert_eq!(plot.get_scale(&power), Some((0., 20.)));
    assert_eq!(plot.get_scale(&mass), Some((1., 2.)));
    Ok(())
}

#[test]
fn a_nested_color_target_selects_one_prefix_from_both_panels() -> Result<()> {
    use crate::Canvas;
    let color = |path| ScaleRef::at(path, LayerSlot::Primary, Channel::PointColor);
    let nested = color(PanelPath::root().panel(0, 0).panel(0, 0));
    let sibling = color(PanelPath::root().panel(0, 1));
    let child = Canvas::grid(1, 1)?.panel(0, 0, colored([0., 0.001, 0.002], "m")?)?;
    let canvas = Canvas::grid(1, 2)?
        .panel(0, 0, child)?
        .panel(0, 1, colored([10., 1000., 2000.], "mm")?)?
        .scale_target_unit(&nested, UnitTarget::automatic())?
        .scale_group_with(
            crate::scales::ScaleShare::Full,
            [nested.clone(), sibling.clone()],
        )?;
    // The child alone would select mm. Only its sibling contributes the 2 m maximum.
    assert_eq!(canvas.get_scale(&nested), Some((0., 2.)));
    assert_eq!(canvas.get_scale(&sibling), Some((0., 2.)));
    assert_eq!(
        canvas
            .get_effective_scale_unit(&nested)?
            .unwrap()
            .expression(),
        "m"
    );
    Ok(())
}

#[test]
fn visible_color_training_uses_the_converted_x_window_but_keeps_all_samples() -> Result<()> {
    let key = ScaleRef::from(Channel::PointColor);
    let plot = colored([0.001, 0.002, 2.], "m")?
        .x_unit("mm")?
        .x_limits(0., 1.)
        .x_target_unit("cm")?
        .scale_target_unit(
            &key,
            UnitTarget::automatic().domain(crate::units::UnitTargetDomain::Visible),
        )?;
    // x=2 mm is outside the visible interval. Its value still extends the domain to 2000 mm.
    assert_eq!(plot.get_scale(&key), Some((1., 2000.)));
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
    use crate::recipe::RecipeFigure;
    let wavelength = observations("wavelength", [400., 500., 800.]).unit("nm")?;
    let cleared = scatter()
        .point_color(ColorChannel::numeric(wavelength.clone()))
        .scale_target_unit_with(Channel::Color, "THz", Equivalency::spectral())?
        .continuous_color_scale(ContinuousColorScale::sequential(
            None,
            Some(ColorDomain::exact(374.740_572_5, 749.481_145)?),
        )?)
        .clear_scale_target_unit(Channel::Color)?;
    let x = observations("x", [0., 1., 2.]);
    let y = observations("y", [1., 2., 1.]);
    let RecipeFigure::Scatter(rebound) =
        cleared
            .get_recipe()?
            .build_with([("x", &x), ("y", &y), ("point_color", &wavelength)])?
    else {
        panic!("scatter")
    };
    assert_eq!(rebound.get_scale_equivalency(Channel::Color)?, None);
    assert_eq!(
        rebound.get_scale(&Channel::Color.into()),
        Some((400., 800.))
    );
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
