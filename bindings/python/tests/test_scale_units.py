"""Scientific inputs, display policies and physical scale settings."""

import pytest

import lichtung_plot as lp
from lichtung_plot.data import NumericValues
from lichtung_plot.layout import PanelPath
from lichtung_plot.recipe import Recipe
from lichtung_plot.scales import (
    ColorChannel, ColorDomain, ComponentColorScale, ContinuousColorScale, ScaleChannel as C,
    ScaleRef, SizeScale, WidthScale,
)
from lichtung_plot.units import Equivalency, Quantity, Unit, UnitTarget


def points():
    return lp.scatter(x=[0., 1., 2.], y=[1., 2., 1.])


def test_explicit_color_unit_accepts_bare_replacement_and_preserves_domain(tmp_path):
    domain = ColorDomain(Quantity(0, "°C"), Quantity(68, "°F"))
    assert domain.unit == Unit("°C") and domain.maximum == 20
    assert domain.copy_with().unit == domain.unit
    plot = points().point_color(numeric=[0., 10., 20.], unit=Unit("°C"))
    scale = ContinuousColorScale.sequential(domain=domain).with_ticks([0., 10., 20.])
    plot.continuous_color_scale(scale)
    plot.scale_target_unit(C.POINT_COLOR, "°F")
    assert plot.get_scale(C.COLOR) == (32., 68.)
    assert plot.get_scale_physical_domain(C.COLOR) == ((0., 20.), Unit("°C"))
    with pytest.raises(lp.DataError):
        plot.scale_target_unit(C.COLOR, "s")
    assert plot.get_scale_target_unit(C.COLOR) == UnitTarget.fixed("°F")
    path = tmp_path / "temperature.toml"
    plot.recipe(path)
    recipe = Recipe.read(path)
    roles = {r.role: r for binding in recipe.bindings() for r in binding.requirements}
    color = roles["plot.point_color.values"]
    assert color.source_unit == Unit("°C") and color.observed_unit is None
    assert color.target_unit == UnitTarget.fixed("°F")
    rebuilt = recipe.build(
        {"x": [0., 1., 2.], "y": [1., 2., 1.], "point_color": [5., 10., 15.]}
    )
    assert rebuilt.get_scale_unit(C.COLOR) == Unit("°C")
    assert rebuilt.get_effective_scale_unit(C.COLOR) == Unit("°F")
    svg = rebuilt.encode("svg", preserve_text=True)
    assert all(label in svg for label in (b">32</text>", b">50</text>", b">68</text>"))
    assert scale.tick_positions == [0., 10., 20.]
    assert rebuilt.clear_scale_target_unit(C.COLOR).get_scale(C.COLOR) == (0., 20.)
    assert plot.get_effective_scale_unit(C.COLOR) == Unit("°F")
    rebuilt.render()

    named = points().point_color(numeric=[0., 10., 20.], unit=Unit("°C"), name="Temp")
    display = named.encode("svg", preserve_text=True).decode("utf-8")
    assert ">Temp (°C)</text>" in display
    named.color_label("Dose (Gy)")
    display = named.encode("svg", preserve_text=True).decode("utf-8")
    assert ">Dose (Gy)</text>" in display and "Temp (°C)" not in display

    heat = lp.heatmap(
        x=["A", "B"], y=["r", "r"],
        fill=NumericValues.measured([1., 2.], "Gy", name="Dose"),
    )
    assert ">Dose (Gy)</text>" in heat.encode("svg", preserve_text=True).decode("utf-8")


def test_measured_snapshots_size_width_and_opacity():
    mass = NumericValues.measured([1000., 1500., 2000.], "g", name="Sample mass")
    limits = Quantity(1, "kg"), Quantity(2000, "g")
    size = SizeScale.radius(2., 8., domain=limits)
    assert size.domain == (1., 2.) and size.domain_unit == Unit("kg")
    plot = points().point_size(mass, size).point_alpha(mass, threshold=([1500.], [.25, .75]))
    plot.scale_target_unit(C.SIZE, "kg").scale_target_unit(C.POINT_ALPHA, "kg")
    assert plot.get_scale(C.POINT_SIZE) == (1., 2.)
    assert plot.get_scale(C.POINT_ALPHA) == (1., 2.)
    assert plot.get_point_alpha().values.values == (.25, .75, .75)
    plot.render()
    width = WidthScale.linear(1., 4., domain=limits)
    path = lp.line(x=[0., 1., 2.], y=[1., 2., 1.]).line_width(mass, width)
    assert path.scale_target_unit(C.WIDTH, "kg").get_scale(C.LINE_WIDTH) == (1., 2.)
    assert list(mass) == [1000., 1500., 2000.]
    assert mass.unit == Unit("g")
    unnamed = NumericValues.measured(list(mass), "g")
    for chart, role in [(points().point_size(unnamed, size), C.SIZE),
                        (path.line_width(unnamed, width), C.WIDTH)]:
        svg = chart.scale_target_unit(role, "kg").encode("svg", preserve_text=True)
        assert b">kg</text>" in svg
    with pytest.raises(TypeError):
        points().point_color(categories=["a", "b", "c"], unit="m")


def test_power_levels_and_spectral_equivalence_are_scoped():
    channel = ColorChannel.numeric([.1, 1., 10.], unit=Unit("mW"))
    assert channel.unit == Unit("mW")
    scale = ContinuousColorScale.binned([.1, 1., 10.]).with_reference_unit("mW")
    assert scale.reference_unit == scale.copy_with().reference_unit == channel.unit
    p = points().point_color(numeric=channel.numeric_values).continuous_color_scale(scale)
    assert p.scale_target_unit(C.COLOR, "dBm").get_scale(C.COLOR) == (-10., 10.)
    p.render()
    spectral = Equivalency.spectral()
    p = points().point_color(numeric=[400., 500., 800.], unit="nm")
    with pytest.raises(lp.DataError):
        p.scale_target_unit(C.COLOR, "Hz")
    p.scale_target_unit(C.COLOR, "THz", equivalency=spectral)
    assert p.get_scale_equivalency(C.COLOR) == spectral
    roles = {r.role: r for binding in p.get_recipe().bindings() for r in binding.requirements}
    assert roles["plot.point_color.values"].equivalency == spectral
    assert roles["plot.input.xy.x"].equivalency is None
    assert p.get_scale(C.COLOR) == (374.7405725, 749.481145)
    with pytest.raises(ValueError):
        p.scale_target_unit(C.COLOR, UnitTarget.automatic(), equivalency=spectral)
    assert p.scale_target_unit(C.COLOR, None).get_scale_equivalency(C.COLOR) is None


def test_canvas_resolves_real_scale_addresses_and_rejects_full_member_edits():
    a, b = [ScaleRef.at(PanelPath.root().panel(0, i), channel=C.COLOR) for i in range(2)]
    first = points().point_color(numeric=[0., 10., 20.], unit="°C")
    second = points().point_color(numeric=[50., 68., 86.], unit="°F")
    page = lp.Canvas.grid(1, 2).panel(0, 0, first).panel(0, 1, second)
    page.scale_target_unit(b, "°C").scale_group([a, b])
    assert page.get_scale(a) == page.get_scale(b) == (0., 30.)
    assert page.get_scale_unit(b) == Unit("°F")
    with pytest.raises(lp.DataError):
        page.scale_target_unit(a, "°F")
    assert page.get_effective_scale_unit(a) == Unit("°C")
    assert second.get_scale_target_unit(C.COLOR) is None
    page.clear_scale_group().scale_group([a, b], mode="domain")
    assert page.clear_scale_target_unit(b).get_scale(b) == (32., 86.)


def test_mixed_color_components_rebind_each_column_by_origin(tmp_path):
    scale = ComponentColorScale.table(
        [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
        domains=(ColorDomain(0., 20.), None),
    )
    rain = NumericValues.measured([0., 10., 20.], "mm")
    mass = [10., 15., 20.]
    units = [None, Unit("g")]
    channel = ColorChannel.components([rain, mass], scale, units=units)
    assert channel.component_units == (Unit("mm"), Unit("g"))
    first = ScaleRef.at(PanelPath.root(), channel=C.COLOR).component(0)
    second = ScaleRef.at(PanelPath.root(), channel=C.COLOR).component(1)
    plot = points().point_color(components=[rain, mass], scale=scale, units=units)
    plot.scale_target_unit(second, "kg")
    path = tmp_path / "components.toml"
    plot.recipe(path)
    recipe = Recipe.read(path)
    data = {"x": [0., 1., 2.], "y": [1., 2., 1.], "point_color_1": mass}
    roles = {r.role: r for binding in recipe.bindings() for r in binding.requirements}
    assert roles["plot.point_color.values.c0"].observed_unit == Unit("mm")
    assert roles["plot.point_color.values.c0"].target_unit is None
    assert roles["plot.point_color.values.c1"].target_unit == UnitTarget.fixed("kg")
    with pytest.raises(lp.DataError):
        recipe.build({**data, "point_color_0": [0., 10., 20.]})
    rebuilt = recipe.build({**data, "point_color_0": rain.converted("cm")})
    assert rebuilt.get_scale(first) == (0., 2.)
    assert rebuilt.get_scale(second) == (.01, .02)
    assert rebuilt.get_scale_unit(first) == Unit("cm")
    assert rebuilt.get_scale_unit(second) == Unit("g")
    svg = rebuilt.encode("svg", preserve_text=True)
    assert b">cm</text>" in svg and b">kg</text>" in svg
    assert b"component_" not in svg and b"Value (" not in svg
