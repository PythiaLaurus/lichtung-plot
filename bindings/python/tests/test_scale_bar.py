"""Scale bars retain physical differences through conversion and placement."""

import lichtung_plot as lp
import pytest
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import FacetLayout
from lichtung_plot.recipe import Recipe
from lichtung_plot.units import Quantity, Unit, UnitRegistry, UnitTarget


def bar(plot, slot=0):
    layer = plot.element_ref(slot)
    ref = plot.element_ref(parent=layer, role=ElementRole.SCALE_BAR)
    return plot.read_element(ref).get_scale_bar()


def test_scale_bar_replay_keeps_the_definition_of_a_local_length(tmp_path):
    step = (
        UnitRegistry.standard()
        .define("field_step", Quantity(2, "m"))
        .parse("field_step")
    )
    data = {"x": [0.0, 100.0], "y": [0.0, 1.0]}
    path = tmp_path / "reference.toml"
    lp.line(**data).x_unit("m").scale_bar(10, unit=step, anchor="top_right").recipe(
        path
    )
    rebuilt = Recipe.read(path).build(data)
    assert bar(rebuilt) == (10.0, step, "top_right")
    frame = rebuilt.render_for_picking()
    (mark,) = [m for m in frame.elements if m.role == ElementRole.SCALE_BAR]
    expected = frame.project(20.0, 0.0)[0] - frame.project(0.0, 0.0)[0]
    assert mark.ink_bounds.width == pytest.approx(expected, abs=3.0)


def test_scale_bar_cannot_infer_a_unit_from_an_axis_label():
    plot = lp.line(x=[0.0, 10.0], y=[0.0, 1.0]).x_label("Distance (km)").scale_bar(1)
    with pytest.raises(lp.DataError, match="scale_bar.*measured"):
        plot.render()
    plot.x_unit("km")
    assert bar(plot)[1] == Unit("km")


def test_scale_bar_facet_selection_captures_each_axis_and_installs_atomically():
    km = lp.line(x=[0.0, 10.0], y=[0.0, 1.0]).x_unit("km")
    m = lp.line(x=[0.0, 10.0], y=[0.0, 1.0]).x_unit("m")
    panels = lp.facet_series([("km", km), ("m", m)], layout=FacetLayout.row())
    panels.scale_bar(2, target="all")
    rendered = panels.render().encode("svg", preserve_text=True)
    assert rendered.count(b"2 km") == rendered.count(b"2 m") == 1

    seconds = lp.line(x=[0.0, 10.0], y=[0.0, 1.0]).x_unit("s")
    panels = lp.facet_series([("km", km), ("s", seconds)], layout=FacetLayout.row())
    panels.facet_scales("free_x")
    with pytest.raises(lp.DataError):
        panels.scale_bar(Quantity(2, "km"), target="all")
    assert b"2 km" not in panels.render().encode("svg", preserve_text=True)


def test_scale_bar_on_mixed_sources_requires_a_reference_before_adding_a_layer():
    raw = lp.line(x=[0.0, 10.0], y=[0.0, 1.0]).x_unit("km")
    other = lp.line(x=[0.0, 10000.0], y=[1.0, 2.0]).x_unit("m")
    raw.x_target_unit(UnitTarget.automatic()).overlay(other)
    with pytest.raises(lp.DataError, match="scale_bar.*Quantity"):
        raw.scale_bar(1)
    raw.scale_bar(Quantity(500, "m"))
    assert bar(raw, 1) == (500.0, Unit("m"), "bottom_left")
