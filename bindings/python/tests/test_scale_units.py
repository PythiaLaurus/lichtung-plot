"""Scientific inputs, display policies and physical scale settings."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import NumericValues
from lichtung_plot.layout import PanelPath
from lichtung_plot.recipe import Recipe
from lichtung_plot.scales import (
    ColorDomain,
    ComponentColorScale,
    ContinuousColorScale,
    ScaleRef,
    WidthScale,
)
from lichtung_plot.scales import (
    ScaleChannel as C,
)
from lichtung_plot.units import Equivalency, Quantity, Unit


def points():
    return lp.scatter(x=[0., 1., 2.], y=[1., 2., 1.])


def test_bare_replacement_inherits_the_declared_color_unit(tmp_path):
    domain = ColorDomain(Quantity(0, "°C"), Quantity(68, "°F"))
    plot = points().point_color(numeric=[0., 10., 20.], unit="°C")
    plot.continuous_color_scale(ContinuousColorScale.sequential(domain=domain))
    plot.scale_target_unit(C.POINT_COLOR, "°F")
    path = tmp_path / "temperature.toml"
    plot.recipe(path)
    rebuilt = Recipe.read(path).build(
        {"x": [0., 1., 2.], "y": [1., 2., 1.], "point_color": [5., 10., 15.]}
    )
    # The display domain is fixed, even though the replacement only spans 5 to 15 °C.
    assert rebuilt.get_scale(C.COLOR) == (32., 68.)
    assert rebuilt.get_scale_physical_domain(C.COLOR) == ((0., 20.), Unit("°C"))
    assert rebuilt.clear_scale_target_unit(C.COLOR).get_scale(C.COLOR) == (0., 20.)


def test_width_guide_uses_the_target_unit_even_without_a_column_name():
    mass = NumericValues.measured([1000., 1500., 2000.], "g")
    path = lp.line(x=[0., 1., 2.], y=[1., 2., 1.]).line_width(mass, WidthScale.linear(1., 4.))
    svg = path.scale_target_unit(C.WIDTH, "kg").encode("svg", preserve_text=True)
    assert b">kg</text>" in svg


def test_spectral_equivalency_is_bound_only_to_the_color_column():
    p = points().point_color(numeric=[400., 500., 800.], unit="nm")
    spectral = Equivalency.spectral()
    p.scale_target_unit(C.COLOR, "THz", equivalency=spectral)
    roles = {r.role: r for binding in p.get_recipe().bindings() for r in binding.requirements}
    assert roles["plot.point_color.values"].equivalency == spectral
    assert roles["plot.input.xy.x"].equivalency is None


def test_a_rejected_member_edit_leaves_the_shared_temperature_scale_intact():
    a, b = [ScaleRef.at(PanelPath.root().panel(0, i), channel=C.COLOR) for i in range(2)]
    first = points().point_color(numeric=[0., 10., 20.], unit="°C")
    second = points().point_color(numeric=[50., 68., 86.], unit="°F")
    page = lp.Canvas.grid(1, 2).panel(0, 0, first).panel(0, 1, second)
    page.scale_target_unit(b, "°C").scale_group([a, b])
    with pytest.raises(lp.DataError):
        page.scale_target_unit(a, "°F")
    assert page.get_scale(a) == page.get_scale(b) == (0., 30.)
    assert page.get_effective_scale_unit(a) == Unit("°C")


def test_only_the_measured_color_component_requires_a_unit_on_rebinding(tmp_path):
    scale = ComponentColorScale.table(
        [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
        domains=(ColorDomain(0., 20.), None),
    )
    rain = NumericValues.measured([0., 10., 20.], "mm")
    mass = [10., 15., 20.]
    color = ScaleRef.at(PanelPath.root(), channel=C.COLOR)
    plot = points().point_color(components=[rain, mass], scale=scale, units=[None, Unit("g")])
    plot.scale_target_unit(color.component(1), "kg")
    path = tmp_path / "components.toml"
    plot.recipe(path)
    recipe = Recipe.read(path)
    data = {"x": [0., 1., 2.], "y": [1., 2., 1.], "point_color_1": mass}
    with pytest.raises(lp.DataError):
        recipe.build({**data, "point_color_0": [0., 10., 20.]})
    rebuilt = recipe.build({**data, "point_color_0": rain.converted("cm")})
    assert rebuilt.get_scale(color.component(0)) == (0., 2.)
    assert rebuilt.get_scale(color.component(1)) == (.01, .02)
