"""The scale bar belongs to the scientific layer, including on replay."""

import pytest

import lichtung_plot as lp
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import FacetLayout
from lichtung_plot.recipe import Recipe
from lichtung_plot.units import Quantity, Unit


def bar(plot, slot=0):
    layer = plot.element_ref(slot)
    ref = plot.element_ref(parent=layer, role=ElementRole.SCALE_BAR)
    return plot.read_element(ref)


def test_scale_bar_capture_readback_and_frozen_replay(tmp_path):
    data = {"x": [0., 5., 10.], "y": [1., 4., 2.]}
    profile = lp.line(**data).x_unit("km").y_unit("m")
    profile.scale_bar(5).x_target_unit("m")
    profile.scale_bar(500, unit=Unit("m"), anchor="top_right")
    profile.scale_bar(Quantity(2, "km"), anchor="top_left")
    assert bar(profile).get_scale_bar() == (5., Unit("km"), "bottom_left")
    assert bar(profile, 1).get_scale_bar() == (500., Unit("m"), "top_right")
    assert bar(profile, 2).get_scale_bar() == (2., Unit("km"), "top_left")
    path = tmp_path / "bar.toml"
    profile.recipe(path)
    rebuilt = Recipe.read(path).build(data)
    assert bar(rebuilt).get_scale_bar() == bar(profile).get_scale_bar()
    frozen = rebuilt.render()
    before = frozen.encode("svg", preserve_text=True)
    assert b"5 km" in before and b"500 m" in before
    rebuilt.x_target_unit("cm").scale_bar(20)
    assert bar(rebuilt, 3).get_scale_bar()[1] == Unit("cm")
    assert frozen.encode("svg", preserve_text=True) == before
    receiver = lp.line(x=[0., 20000.], y=[1., 2.]).x_unit("m")
    receiver.add(bar(profile))
    assert b"5 km" in receiver.encode("svg", preserve_text=True)


def test_scale_bar_invalid_edits_leave_no_layer_and_no_fake_scale():
    plot = lp.line(x=[0., 10.], y=[0., 1.]).x_unit("km")
    for value, options in [
        (0, {}), (-1, {}), (float("inf"), {}), (True, {}),
        (5, {"unit": "kg"}), (5, {"unit": "no_such_unit"}),
        (Quantity(5, "m"), {"unit": "m"}), (5, {"axis": "y"}),
        (5, {"anchor": "outside"}),
    ]:
        with pytest.raises((lp.DataError, ValueError, TypeError)):
            plot.scale_bar(value, **options)
    plot.scale_bar(2)
    assert bar(plot).get_scale_bar() == (2., Unit("km"), "bottom_left")
    bare = lp.line(x=[0., 10.], y=[0., 1.]).x_label("Distance (km)")
    with pytest.raises(lp.DataError):
        bare.scale_bar(1).render()
    bare.x_unit("km")
    assert bar(bare).get_scale_bar()[1] == Unit("km")
    with pytest.raises(lp.DataError):
        plot.scale_bar(20).render()


def test_scale_bar_faceted_destination():
    plot = lp.line(x=[0., 10.], y=[0., 1.]).x_unit("km")
    panels = lp.facet_series([("A", plot), ("B", plot)], layout=FacetLayout.row())
    panels.scale_bar(1, facet="B")
    assert panels.render().encode("svg", preserve_text=True).count(b"1 km") == 1


def test_scale_bar_facet_selection_captures_each_axis_and_installs_atomically():
    km = lp.line(x=[0., 10.], y=[0., 1.]).x_unit("km")
    m = lp.line(x=[0., 10.], y=[0., 1.]).x_unit("m")
    panels = lp.facet_series([("km", km), ("m", m)], layout=FacetLayout.row())
    panels.scale_bar(2, target="all")
    rendered = panels.render().encode("svg", preserve_text=True)
    assert rendered.count(b"2 km") == rendered.count(b"2 m") == 1

    seconds = lp.line(x=[0., 10.], y=[0., 1.]).x_unit("s")
    panels = lp.facet_series([("km", km), ("s", seconds)], layout=FacetLayout.row())
    panels.facet_scales("free_x")
    with pytest.raises(lp.DataError):
        panels.scale_bar(Quantity(2, "km"), target="all")
    assert b"2 km" not in panels.render().encode("svg", preserve_text=True)


def test_scale_bar_mixed_units_and_portable_explicit_reference(tmp_path):
    from lichtung_plot.units import UnitRegistry, UnitTarget

    raw = lp.line(x=[0., 10.], y=[0., 1.]).x_unit("km")
    other = lp.line(x=[0., 10000.], y=[1., 2.]).x_unit("m")
    raw.x_target_unit(UnitTarget.automatic()).overlay(other)
    with pytest.raises(lp.DataError, match="scale_bar.*Quantity"):
        raw.scale_bar(1)
    raw.scale_bar(Quantity(500, "m"))
    assert b"500 m" in raw.encode("svg", preserve_text=True)
    raw.x_target_unit("m").scale_bar(600).x_target_unit(None)
    assert bar(raw, 2).get_scale_bar() == (600., Unit("m"), "bottom_left")

    step = UnitRegistry.standard().define("field_step", Quantity(2, "m")).parse("field_step")
    data = {"x": [0., 100.], "y": [0., 1.]}
    single = lp.line(**data).x_unit("m").scale_bar(10, unit=step)
    path = tmp_path / "reference.toml"
    single.recipe(path)
    rebuilt = Recipe.read(path).build(data)
    assert bar(rebuilt).get_scale_bar() == (10., step, "bottom_left")
    rebuilt.render()
