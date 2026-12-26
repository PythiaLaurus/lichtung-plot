"""Secondary measurements retain their own source, policy and physical coordinates."""

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import Axis, AxisOptions, AxisRef, SecondaryAxis, UnitTransform
from lichtung_plot.data import DataRole
from lichtung_plot.layout import PanelPath
from lichtung_plot.recipe import Recipe
from lichtung_plot.units import Equivalency, Quantity, Unit, UnitTarget


def right(index=0):
    return AxisRef.secondary("right", index)


def test_secondary_modes_and_atomic_edits(tmp_path):
    data = {"x": [1., 2.], "y": [15., 25.]}
    plot = lp.scatter(**data).y_unit("°C").y_limits(0., 100.)
    plot.secondary_axis("right", unit=Unit("°F"))
    plot.secondary_axis("right", factor=1.8, offset=32., result_unit=Unit("°F"))
    plot.y_target_unit("K")
    standard = plot.get_secondary_axis(right())
    assert standard.unit == Unit("°F") and standard.independent is None
    assert standard.transform is None and standard.input_unit is None
    manual = plot.get_secondary_axis(right(1))
    assert manual.input_unit == Unit("°C") and manual.result_unit == Unit("°F")
    assert manual.transform.forward(20.) == 68. and manual.transform.inverse(68.) == 20.
    plot.axis_in(right(), target_unit="K").axis_in(right(1), result_unit=None)
    path = tmp_path / "temperature.toml"
    plot.recipe(path)
    restored = Recipe.read(path).build(data)
    root = PanelPath.root()
    assert restored.get_secondary_axis(right(), panel=root).unit == Unit("K")
    assert restored.get_secondary_axis(right(1), panel=root).result_unit is None
    assert restored.get_secondary_axis(right(1)).result_unit == Unit("°F")
    restored.render()
    for kwargs in ({"target_unit": None}, {"unit": "mm"}, {"result_unit": "K"}):
        with pytest.raises(lp.DataError):
            plot.axis_in(right(), **kwargs)
    with pytest.raises(lp.DataError):
        plot.get_secondary_axis(right(2))
    with pytest.raises(TypeError):
        plot.secondary_axis("right", unit="K", factor=1.)
    with pytest.raises(TypeError):
        plot.secondary_axis("right", transform=UnitTransform.affine(2.), independent=AxisOptions())
    assert plot.get_secondary_axis(right(), panel=root).unit == Unit("K")
    assert list(plot.data(DataRole.Y)) == data["y"]


def test_independent_overlay_units_and_mixed_window():
    window = (Quantity(10., "mm"), Quantity(2., "cm"))
    opts = AxisOptions(unit=Unit("mm"), target_unit="cm", window=window)
    assert opts.unit == Unit("mm") and opts.unit_declaration == "mm"
    assert opts.target_unit == UnitTarget.fixed("cm")
    assert opts.physical_limits == ((10., Unit("mm")), (2., Unit("cm")))
    plot = lp.scatter(x=[1., 2.], y=[15., 25.]).y_unit("°C")
    plot.secondary_axis("right", independent=opts)
    plot.overlay(lp.scatter(x=[1., 2.], y=[10., 20.]), y_axis="right")
    plot.axis_in(right(), target_unit=Unit("m"))
    actual = plot.get_secondary_axis(right(), panel=PanelPath.root()).independent
    assert actual.target_unit.fixed_unit == Unit("m")
    assert actual.physical_limits == opts.physical_limits
    assert plot.get_y_unit() == Unit("°C")
    rain = plot.read_element(plot.element_ref(0)).values(DataRole.Y)
    assert list(rain) == [10., 20.] and rain.info.unit == Unit("mm")
    plot.render()
    assert Axis.right(window=window, target_unit="m").get_options().physical_limits == opts.physical_limits
    assert SecondaryAxis.independent("top", opts).independent.unit == Unit("mm")
    with pytest.raises(lp.DataError):
        plot.axis_in(right(), unit="cm")
    with pytest.raises(lp.DataError):
        plot.axis_in(right(), result_unit="K")


def test_spectral_equivalency_and_local_recipe(tmp_path):
    eq = Equivalency.spectral()
    data = {"x": [1., 2.], "y": [500., 600.]}
    plot = lp.line(**data).y_unit("nm").y_limits(400., 800.)
    with pytest.raises(lp.DataError):
        plot.secondary_axis("right", unit="Hz")
    plot.secondary_axis("right", unit="Hz", equivalency=eq)
    plot.secondary_axis(SecondaryAxis.converted_unit("right", "nm"))
    plot.axis_in(right(1), target_unit="Hz", equivalency=eq)
    assert plot.get_secondary_axis(right()).equivalency == eq
    path = tmp_path / "spectral.toml"
    plot.recipe(path)
    rebuilt = Recipe.read(path).build(data)
    assert rebuilt.get_secondary_axis(right(1), panel=PanelPath.root()).equivalency == eq
    assert rebuilt.get_secondary_axis(right(1)).equivalency is None
    rebuilt.render()
    independent = AxisOptions(unit="nm", target_unit="Hz", equivalency=eq)
    assert independent.equivalency == eq
    with pytest.raises(ValueError):
        AxisOptions(target_unit=UnitTarget.automatic(), equivalency=eq)
    with pytest.raises(ValueError):
        plot.axis_in("y", equivalency=eq)


def test_free_facets_convert_only_their_own_rows_and_replay_windows(tmp_path):
    data = {"x": [1., 2., 1., 2.], "y": [-10., 0., 500., 600.], "band": ["a", "a", "b", "b"]}
    plot = (lp.scatter(x=data["x"], y=data["y"]).y_unit("nm")
            .facet_column(data["band"]).facet_scales("free_y").size(1100, 500))
    plot.axis_in("y", facet="a", window=(-20., 20.))
    plot.axis_in("y", facet="b", target_unit="Hz", equivalency=Equivalency.spectral(),
                 window=(Quantity(400., "nm"), Quantity(800., "nm")))
    plot.secondary_axis("right", independent=AxisOptions(unit="mm", window=(0., 40.)))
    plot.axis_in(right(), facet="b", target_unit="cm")
    path = tmp_path / "facets.toml"
    plot.recipe(path)
    recipe = Recipe.read(path)
    assert plot.get_y_unit() == Unit("nm")
    assert list(plot.data(DataRole.Y)) == data["y"]
    for owner in [plot, recipe.build({"x": data["x"], "y": data["y"], "facet_column": data["band"]})]:
        assert owner.get_secondary_axis(right(), panel=PanelPath.root().facet("b")).independent.target_unit == UnitTarget.fixed("cm")
        assert owner.get_secondary_axis(right(), panel=PanelPath.root().facet("a")).independent.target_unit is None
        owner.render()


def test_secondary_kinds_do_not_leak_to_neighboring_axes():
    plot = lp.scatter(x=[1., 2.], y=[15., 25.]).y_unit("°C")
    plot.secondary_axis("right", independent=AxisOptions(unit="Hz", window=(1., 10.)))
    plot.secondary_axis("right", independent=AxisOptions(unit="Bq", window=(1., 10.)))
    with pytest.raises(lp.DataError):
        plot.axis_in(right(0), target_unit="Bq")
    with pytest.raises(lp.DataError):
        plot.axis_in(right(1), target_unit="Hz")
    assert plot.get_secondary_axis(right(0)).independent.unit == Unit("Hz")
    assert plot.get_secondary_axis(right(1)).independent.unit == Unit("Bq")
    plot.render()


@pytest.mark.parametrize("with_window", [False, True])
def test_canvas_shares_secondary_domain_in_each_local_unit(with_window):
    def panel(unit, values):
        plot = lp.scatter(x=[1., 2.], y=[15., 25.]).y_unit("°C")
        plot.secondary_axis("right", independent=AxisOptions(unit=unit))
        return plot.overlay(lp.line(x=[1., 2.], y=values), y_axis="right")

    def page(mode, right_max=5.):
        left = panel("mm", [10., 20.])
        right_panel = panel("cm", [1., 4.])
        if with_window:
            left.axis_in("right", window=(0., 50.))
            right_panel.axis_in("right", window=(0., right_max))
        return (lp.Canvas.grid(1, 2).panel(0, 0, left).panel(0, 1, right_panel)
                .size(1100, 520).range_group(right(), [(0, 0), (0, 1)], mode=mode))

    page("domain").render()
    if with_window:
        # Equal numeric endpoints describe conflicting physical windows (50 mm vs 50 cm).
        with pytest.raises(lp.DataError):
            page("domain", right_max=50.).render()
    with pytest.raises(lp.DataError):
        page("ticks").render()
