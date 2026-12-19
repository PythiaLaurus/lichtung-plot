"""Native measurement declarations, conversions and axis ownership."""

import math

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.elements import LayerSlot
from lichtung_plot.units import Converter, Equivalency, Quantity, Unit, UnitRegistry, UnitTarget


def test_unit_syntax_dimension_and_kind():
    foot = Unit("[ft_i]", syntax="ucum")
    assert foot.expression == "[ft_i]" and foot.syntax == "ucum"
    assert foot.same_representation("ft")
    assert Unit("ft").format("ucum") == "[ft_i]"
    assert not Unit("ft", syntax="ucum").is_compatible(foot)
    assert Unit("kg").mul("m").div(Unit("s").pow(2)).is_compatible("N")
    amplitude = Unit("V").div(Unit("Hz").pow((1, 2)))
    assert amplitude.dimension["s"] == (-5, 2)
    assert Unit(amplitude.canonical_expression).same_representation(amplitude)
    assert Unit("N*m").with_kind("energy").is_compatible("J")
    assert not Unit("N*m").with_kind("torque").is_compatible("J")
    assert Unit("Hz").kind == "frequency"
    assert not Unit("Hz").is_compatible("Bq")
    with pytest.raises(lp.DataError):
        Unit("[ft_i]")
    with pytest.raises(lp.DataError):
        Unit("m").pow((1, 0))
    with pytest.raises(TypeError):
        Unit("s").pow(0.5)
    with pytest.raises(AttributeError):
        foot.expression = "cm"


def test_temperature_and_finite_scalars():
    point = Quantity(20, "°C")
    assert point.to("°F") == Quantity(68, "°F")
    assert point.value == 20 and point.unit == Unit("°C")
    difference = point.unit.delta()
    assert Quantity(2, difference).to(Unit("°F").delta()).value == 3.6
    assert not difference.is_compatible(point.unit)
    assert math.copysign(1, Quantity(-0., "mm").to("cm").value) == -1
    with pytest.raises(lp.DataError):
        Quantity(math.nan, "s")
    with pytest.raises(TypeError):
        Quantity(1, UnitTarget.automatic())


def test_registry_snapshots_and_exact_integer_conversion():
    standard = UnitRegistry.standard()
    first = standard.define("lab_step", Quantity(0.5, "mm"), aliases=["lab_stride"])
    second = standard.define("lab_step", Quantity(2, "mm"))
    small, large = first.parse("lab_step"), second.parse("lab_step")
    assert first.parse("lab_stride").same_representation(small)
    assert small.definition_identity != large.definition_identity
    assert Quantity(4, small).to("mm").value == 2
    assert Quantity(4, large).to("mm").value == 8
    with pytest.raises(lp.DataError):
        standard.parse("lab_step")
    triple = standard.define("triple", Quantity(3, "m")).parse("triple")
    converter = Unit("m").converter_to(triple)
    assert converter.is_affine and converter.target == triple
    assert converter.convert(2**53 + 1) == 3_002_399_751_580_331


def test_equivalencies_are_explicit_and_intervals_are_ordered():
    wavelength = Quantity(500, "nm")
    with pytest.raises(lp.DataError):
        wavelength.to("Hz")
    relation = Equivalency.spectral()
    frequency = wavelength.to("Hz", equivalency=relation)
    assert frequency.value == 599_584_916_000_000
    converter = wavelength.unit.converter_to("Hz", equivalency=relation)
    assert isinstance(converter, Converter)
    assert converter.is_decreasing and not converter.is_affine
    assert converter.inverse().convert(frequency.value) == 500
    assert converter.convert_interval((500, 1000)) == (frequency.value / 2, frequency.value)
    with pytest.raises(lp.DataError):
        converter.convert(0)
    angular = Equivalency.frequency_angular_frequency()
    assert Quantity(1, "Hz").to("rad/s", equivalency=angular).value == math.tau


def test_axis_units_retain_raw_data_and_fail_atomically():
    scope = UnitRegistry.standard().define("lab_step", Quantity(0.5, "mm"))
    unit = scope.parse("lab_step")
    plot = lp.line(x=[0., 1.], y=[4., 8.]).x_unit("s").y_unit(unit).y_target_unit("mm")
    assert plot.get_x_unit() == Unit("s")
    assert plot.get_y_unit_declaration() == "lab_step"
    assert plot.get_y_target_unit().fixed_unit == Unit("mm")
    snapshot = plot.data(DataRole.Y)
    assert snapshot.info.unit == unit
    assert snapshot.info.unit_declaration == "lab_step"
    component, = snapshot.info.domains[0].components
    assert component.unit == unit and component.unit_declaration == "lab_step"
    assert snapshot.numeric().unit == unit
    assert snapshot.numeric().unit.expression == "lab_step"
    with pytest.raises(lp.DataError):
        plot.y_target_unit("kg")
    with pytest.raises(lp.DataError):
        plot.y_unit("not_a_known_unit")
    with pytest.raises(TypeError):
        plot.y_unit(UnitTarget.automatic())
    assert plot.get_y_target_unit() == UnitTarget.fixed("mm")
    assert plot.get_y_unit() == unit
    plot.y_target_unit(None).y_unit(None)
    assert plot.get_y_unit() is None and plot.get_y_target_unit() is None
    assert list(snapshot) == [4., 8.] and snapshot.info.unit == unit


def test_target_changes_preserve_windows_and_frozen_projection():
    base = lp.scatter(x=[0., 20.], y=[0., 1.]).x_unit("mm")
    before = base.copy().x_limits(0, 20).x_target_unit("cm")
    after = base.copy().x_target_unit("cm").x_limits(0, 20)
    assert before.get_x_physical_limits() == ((0, Unit("mm")), (20, Unit("mm")))
    assert after.get_x_physical_limits() == ((0, Unit("cm")), (20, Unit("cm")))
    explicit = base.copy().x_target_unit("m").x_limits(Quantity(0, "mm"), Quantity(2, "cm"))
    assert explicit.get_x_physical_limits() == ((0, Unit("mm")), (2, Unit("cm")))
    frame = before.render_for_picking()
    point = frame.project(2., 1.)
    assert point is not None and frame.hit_test(*point, radius=2)
    new = before.x_target_unit("m").render_for_picking()
    assert new.hit_test(*new.project(0.02, 1.), radius=2)
    assert frame.project(2., 1.) == point
    assert list(before.data(DataRole.X)) == [0., 20.]


def test_automatic_policy_and_overlay_keep_each_layers_source():
    auto = UnitTarget.automatic()
    assert auto.domain == "training" and auto.fixed_unit is None
    assert auto.resolve("m", (0.0012, 0.0018)).same_representation("mm")
    assert UnitTarget.automatic(domain="visible").domain == "visible"
    with pytest.raises(ValueError):
        UnitTarget.automatic(domain="viewport")
    raw = lp.line(x=[0., 1.], y=[10., 20.]).y_unit("mm")
    other = lp.line(x=[0., 1.], y=[1., 2.]).y_unit("cm")
    with pytest.raises(lp.DataError):
        raw.copy().overlay(other).render()
    plot = raw.y_target_unit("cm").overlay(other)
    plot.render()
    primary = plot.read_element(plot.element_ref(LayerSlot.PRIMARY)).values(DataRole.Y)
    added = plot.read_element(plot.element_ref(0)).values(DataRole.Y)
    assert list(primary) == [10., 20.] and primary.info.unit == Unit("mm")
    assert list(added) == [1., 2.] and added.info.unit == Unit("cm")
    plot.y_target_unit(auto).render()
    assert plot.get_y_target_unit() == auto


def test_numeric_snapshot_rebinding_preserves_units_and_validity():
    values = lp.line(x=[0., 1., 2.], y=[10., None, 20.]).y_unit("mm").data(DataRole.Y).numeric()
    plot = lp.line(x=[0., 1., 2.], y=values).y_target_unit("cm")
    with pytest.raises(lp.DataError):
        plot.y_unit("cm")
    plot.y_unit(None)
    assert plot.get_y_unit_declaration() == "mm"
    column = plot.data(DataRole.Y).numeric()
    assert column.unit.expression == "mm"
    converted = column.converted("cm")
    assert list(converted) == [1., None, 2.] and converted.unit.expression == "cm"
    assert converted.source_slot(2) == column.source_slot(2)
    assert list(column) == [10., None, 20.] and not column.is_valid(1)


def test_epoch_coordinates_remain_exact_temporal_values():
    from lichtung_plot.data import TimeValues

    epoch = 1_800_000_000_000_000_000
    times = TimeValues.unix_ns("t", [epoch, epoch + 1])
    plot = lp.line(x=times, y=[1., 2.]).y_unit("mm")
    instants = plot.data(DataRole.X).axis().get_instant()
    assert [t.unix_ns for t in instants] == [epoch, epoch + 1]
    assert plot.data(DataRole.X).info.unit is None
    with pytest.raises(lp.DataError):
        Unit("seconds since 1970-01-01")


def test_recipe_and_frozen_panel_retain_their_own_units(tmp_path):
    from lichtung_plot.recipe import Recipe

    def panels(nodes):
        for node in nodes:
            if node.y_unit is not None:
                yield node
            yield from panels(node.children)

    pitch = UnitRegistry.standard().define("lab_pitch", Quantity(0.5, "mm")).parse("lab_pitch")
    data = {"x": [1., 2.], "y": [25., 35.]}
    plot = lp.line(**data).x_unit("s").y_unit(pitch)
    plot.y_limits(Quantity(10, "mm"), Quantity(2, "cm")).y_target_unit("cm")
    path = tmp_path / "physical.toml"
    plot.recipe(path)
    rebuilt = Recipe.read(path).build(data)
    assert rebuilt.data(DataRole.Y).numeric().unit == pitch
    frozen = rebuilt.render()
    changed, = panels(rebuilt.y_target_unit("mm").render().layout_report().nodes)
    original, = panels(frozen.layout_report().nodes)
    assert original.y_unit == Unit("cm") and original.y_physical_limits == (1., 2.)
    assert changed.y_unit == Unit("mm") and changed.y_physical_limits == (10., 20.)
