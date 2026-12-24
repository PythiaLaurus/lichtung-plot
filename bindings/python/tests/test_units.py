"""Physical units at Python input, binding and projection boundaries."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole
from lichtung_plot.units import Equivalency, Quantity, Unit, UnitRegistry, UnitTarget


def test_converter_preserves_integer_input_until_after_division():
    triple = UnitRegistry.standard().define("triple", Quantity(3, "m")).parse("triple")
    assert Unit("m").converter_to(triple).convert(2**53 + 1) == 3_002_399_751_580_331


def test_failed_target_change_preserves_the_existing_spectral_conversion():
    relation = Equivalency.spectral()
    plot = lp.line(x=[500., 600.], y=[1., 2.]).x_unit("nm")
    plot.x_target_unit("Hz", equivalency=relation)
    with pytest.raises(lp.DataError):
        plot.x_target_unit("Hz")
    assert plot.get_x_equivalency() == relation
    assert plot.get_x_target_unit() == UnitTarget.fixed("Hz")


def test_frozen_pick_frame_uses_its_own_physical_scale():
    plot = lp.scatter(x=[0., 20.], y=[0., 1.]).x_unit("mm").x_target_unit("cm")
    frame = plot.render_for_picking()
    plot.x_target_unit("m")
    point = frame.project(Quantity(20., "mm"), 1.)
    x = frame.hit_test(*point)[0].element.data_position.x
    assert (x.value, x.unit) == (2., Unit("cm"))


def test_numeric_rebind_converts_valid_slots_only():
    values = lp.line(x=[0., 1., 2.], y=[10., None, 20.]).y_unit("mm").data(DataRole.Y).numeric()
    column = lp.line(x=[0., 1., 2.], y=values).data(DataRole.Y).numeric()
    assert list(column.converted("cm")) == [1., None, 2.]


def test_cleared_spectral_target_preserves_the_window_in_a_recipe(tmp_path):
    from lichtung_plot.recipe import Recipe

    data = {"x": [0., 1.], "y": [500., 600.]}
    plot = lp.line(**data).y_unit("nm").y_target_unit("Hz", equivalency=Equivalency.spectral())
    plot.y_limits(374_740_572_500_000., 749_481_145_000_000.).y_target_unit(None)
    path = tmp_path / "window.toml"
    plot.recipe(path)
    restored = Recipe.read(path).build(data)
    assert restored.get_y_equivalency() is None

    def windows(nodes):
        for node in nodes:
            if node.y_physical_limits is not None:
                yield node.y_physical_limits
            yield from windows(node.children)

    assert list(windows(restored.render().layout_report().nodes)) == [(400., 800.)]


def test_matrix_diagonal_converts_only_the_original_integer_key():
    from lichtung_plot.layout import PanelPath
    from lichtung_plot.stats import DensityField

    frame = pytest.importorskip("pandas").DataFrame({7: [490., 500.], "7": [8., 9.]})
    plot = lp.matrix(frame, variables=lp.cols[7, "7"]).matrix_unit(7, "nm").matrix_unit("7", "mW")
    plot.matrix_target_unit(7, "THz", equivalency=Equivalency.spectral())
    wave = plot.stat_result(panel=PanelPath.root().matrix(7, 7))
    power = plot.stat_result(panel=PanelPath.root().matrix("7", "7"))
    assert wave.fields.values(DensityField.X).unit == Unit("THz")
    assert power.fields.values(DensityField.X).unit == Unit("mW")
