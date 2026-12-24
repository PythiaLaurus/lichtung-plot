"""Physical author coordinates, distinct from style and device lengths."""

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import DataCoordinate, DataPosition
from lichtung_plot.data import DataRole
from lichtung_plot.layout import PlacePoint
from lichtung_plot.recipe import Recipe
from lichtung_plot.units import Equivalency, Quantity, Unit


def test_measured_elements_guides_and_frozen_projection(tmp_path):
    data = {"x": [400., 600.], "y": [0., 10.]}
    plot = lp.line(**data).x_unit("nm").y_unit("mm")
    wave = Quantity(500., "nm")
    height = Quantity(0.5, "cm")
    x = DataCoordinate.numeric(wave)
    y = DataCoordinate.numeric(height)
    assert DataPosition(x=wave, y=height) == DataPosition(x=x, y=y)
    assert x.unit == Unit("nm") and x.value == 500.
    assert x.copy_with(value=height) == y
    assert x.copy_with(value=470.) == DataCoordinate.numeric(Quantity(470., "nm"))
    assert x.copy_with(value=x.value) == x
    assert PlacePoint.project((wave, height)) == PlacePoint.project(DataPosition(x=x, y=y))
    plot.guide_vertical(wave).guide_horizontal(height)
    plot.guide_segment(wave, 1., Quantity(0.55, "µm"), height)
    plot.guide_line((wave, height), (Quantity(0.55, "µm"), 6.), space="projected")
    plot.guide_x_band(Quantity(450., "nm"), Quantity(0.55, "µm"))
    plot.guide_y_band(1., height)
    plot.add(lp.Element.rect(wave, 2., Quantity(20., "nm"), Quantity(0.2, "cm")))
    plot.add(lp.Element.point(x=wave, y=height))
    plot.add(lp.Element.segment((wave, 1.), (550., height)))
    plot.add(lp.Element.curve((wave, height), (550., 7.)))
    plot.x_target_unit("Hz", equivalency=Equivalency.spectral()).y_target_unit("cm")
    path = tmp_path / "anchors.toml"
    plot.recipe(path)
    for owner in (plot, Recipe.read(path).build(data)):
        frame = owner.render_for_picking()
        point = frame.project(wave, height)
        assert point is not None
        assert point == frame.project(599_584_916_000_000., 0.5)
        assert point == frame.project(DataPosition(x=x, y=y))
        assert frame.project(wave, wave) == frame.project(wave, 0.00005)
        with pytest.raises(lp.DataError):
            frame.project(wave, Quantity(1., "s"))


def test_display_relation_stays_with_configured_anchors_only(tmp_path):
    data = {"x": [1., 4.], "y": [1., 4.]}
    plot = lp.line(**data).x_unit("s").y_unit("mm")
    plot.x_target_unit("Hz", equivalency=Equivalency.period_frequency())
    plot.guide_x_band(0.25, 0.5).add(lp.Element.point(x=0.5, y=2.))
    plot.x_target_unit(None)
    path = tmp_path / "cleared.toml"
    plot.recipe(path)
    rebuilt = Recipe.read(path).build(data)
    assert rebuilt.get_x_equivalency() is None
    rebuilt.render()
    rebuilt.guide_vertical(Quantity(1., "Hz"))
    with pytest.raises(lp.DataError):
        rebuilt.render()


def test_layer_binding_observations_survive_display_conversion():
    x = lp.line(x=[500., 550.], y=[1., 2.]).x_unit("nm").data(DataRole.X).numeric()
    plot = lp.line(x=[400., 600.], y=[1., 2.]).x_unit("nm")
    plot.add(lp.Layer([lp.Element.line()], x=x, y=[1., 2.]), name="measured")
    plot.x_target_unit("Hz", equivalency=Equivalency.spectral())
    plot.render()
    bound = plot.read_element(plot.element_ref("measured")).numeric(DataRole.X)
    assert bound.unit == Unit("nm") and bound[0] == 500.
    with pytest.raises(TypeError):
        lp.Element.point(x=1., y=1.).point_radius(Quantity(1., "mm"))