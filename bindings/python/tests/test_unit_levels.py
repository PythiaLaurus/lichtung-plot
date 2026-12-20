"""Scientific identities, referenced levels and density conversions."""

import math

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.units import Equivalency, Measurement, Quantity, Unit, UnitRegistry


def test_named_roles_and_conditional_definitions_retain_scientific_identity():
    assert Unit("mm").family == "length"
    assert Unit("m/s").family is None
    assert Unit("kBd").family == "symbol_rate"
    assert not Unit("Bd").is_compatible("bit/s")
    assert not Unit("px").is_compatible("CSS_px")
    assert not Unit("month").is_compatible("s")
    assert Unit("svedberg").kind == "sedimentation_coefficient"
    assert Unit("enzyme_unit").kind == "catalytic_activity"
    assert Unit("strain").kind == "strain"
    assert not Unit("strain").is_compatible("1")
    assert Unit("K").with_kind("temperature_difference").same_representation("ΔK")

    mercury = Unit("inHg_0C")
    identity = "context:mercury_density_0C"
    assert mercury.contexts[identity]
    assert mercury.symbolic_factors[identity] == (1, 1)
    assert mercury.measurements == {}
    assert Quantity(12, mercury).to("ftHg_32F").value == 1
    assert mercury.div("ftHg_32F").contexts == {}
    with pytest.raises(lp.DataError):
        mercury.converter_to("Pa")


def test_codata_metadata_are_exact_text_and_cancel_by_identity():
    electron = Unit("m_e")
    identity = "CODATA-2022:m_e"
    record = electron.measurements[identity]
    assert isinstance(record, Measurement)
    assert record.unit == "electron_mass"
    assert record.nominal == "9.1093837139e-31"
    assert record.standard_uncertainty == "2.8e-40"
    assert record.exponent == electron.symbolic_factors[identity] == (1, 1)
    assert electron.pow((-1, 2)).measurements[identity].exponent == (-1, 2)
    assert electron.div("electron_mass").measurements == {}
    assert electron.contexts == {}
    with pytest.raises(AttributeError):
        record.nominal = "0"
    with pytest.raises(lp.DataError):
        electron.converter_to("kg")


def test_ratio_conventions_named_levels_and_custom_power_reference():
    power = Unit.log_ratio("dB", kind="power")
    amplitude = Unit.log_ratio("dB", kind="amplitude")
    assert power.log_kind == "power" and power.reference is None
    assert not power.is_compatible(amplitude)
    assert Quantity(10, "1").to(power).value == 10
    assert Quantity(10, "1").to(amplitude).value == 20
    assert Quantity(1, Unit.log_ratio("Np", "amplitude")).to("1").value == math.e
    assert Unit("octave").log_kind == "frequency_ratio"
    assert Unit("decade").log_kind == "ratio"
    assert Unit("W").log_kind is None
    assert Unit("dBm").reference == Quantity(1, "mW")
    width = Unit("dBm").delta()
    assert width.same_representation(Unit("dBW").delta())
    assert not width.is_compatible(power)
    assert not width.is_compatible(amplitude.delta())
    neper = Unit.log_ratio("Np", kind="power").delta()
    assert Quantity(1, width).to(neper).value == pytest.approx(math.log(10) / 20)
    assert Quantity(1, width.pow(-1)).to(neper.pow(-1)).value == pytest.approx(20 / math.log(10))
    assert Quantity(0, "dBm").to("mW").value == 1
    assert Quantity(30, "dBm").to("dBW").value == 0
    assert Quantity(0, "dBV").to("V").value == 1
    scope = UnitRegistry.standard().define("lab_power", Quantity(0.5, "mW"))
    reference = Quantity(2, scope.parse("lab_power"))
    level = Unit.log_level("dB", reference, kind="power")
    assert level.reference == reference
    assert Quantity(0, level).to("dBm").value == 0
    with pytest.raises(lp.DataError):
        power.converter_to(amplitude)
    for name in ("dB", "Np"):
        with pytest.raises(lp.DataError):
            Unit(name)
    with pytest.raises(lp.DataError):
        Unit.log_level("dBW", Quantity(1, "mW"), "power")
    with pytest.raises(ValueError):
        Unit.log_ratio("dB", kind="unknown")


def test_rms_pressure_references_and_axis_snapshot():
    air = Unit("dB_SPL_20uPa")
    water = Unit("dB_SPL_1uPa")
    custom = Unit.log_level("SPL", Quantity(5, "µPa"), kind="rms_sound_pressure")
    assert air.log_kind == "rms_sound_pressure"
    assert air.is_compatible(water) and not air.same_representation(water)
    assert air.reference == Quantity(20, "µPa")
    assert water.reference == Quantity(1, "µPa")
    assert custom.reference == Quantity(5, "µPa")
    assert Quantity(1, "Pa").to(water).value == 120
    assert Quantity(1, "Pa").to(air).value == pytest.approx(93.97940008672037)
    assert air.converter_to(water).inverse().convert(0.) == pytest.approx(-26.020599913279625)
    assert custom.canonical_expression == "dB re 5 µPa"
    assert custom.delta().log_kind == "amplitude"
    measurement = Quantity(20, "µPa")
    assert measurement.to(air).value == 0
    assert measurement.to(water).value == pytest.approx(26.020599913279625)
    assert measurement.to(air).to(water) == measurement.to(water)
    assert Quantity(50, "µPa").to(custom).value == 20
    assert Quantity(0, custom).to("µPa").value == 5
    plot = lp.line(x=[0., 1.], y=[20., 200.]).y_unit("µPa").y_target_unit(air)
    assert plot.get_y_target_unit().fixed_unit.reference == air.reference
    output = plot.y_label(air.format("unicode")).render()
    assert "dB re 20 µPa" in output.encode("svg", preserve_text=True).decode()
    values = plot.data(DataRole.Y).numeric()
    assert list(values.converted(air)) == [0., 20.]
    assert list(values.converted("dB_SPL_water")) == pytest.approx([26.020599913279625, 46.020599913279625])
    assert list(values) == [20., 200.]


@pytest.mark.parametrize("value, unit", [
    (0., "Pa"), (-1., "Pa"), (1., "1"), (1., "W"), (1., "dBm"),
    (1., "K"), (1., "inHg_0C"), (1., "V"), (1., "Pa²*s"),
])
def test_invalid_sound_pressure_references(value, unit):
    with pytest.raises(lp.DataError):
        Unit.log_level("SPL", Quantity(value, unit), kind="rms_sound_pressure")


@pytest.mark.parametrize("expression, canonical, reference", [
    ("dB_SPL_air", "dB re 20 µPa", Quantity(20, "µPa")),
    ("dB (1 μPa)", "dB re 1 µPa", Quantity(1, "µPa")),
    ("dB re 0.775 V", "dBu_audio", Quantity(775, "mV")),
    ("dBuV/m", "dBu_field", Quantity(1, "µV/m")),
    ("dBuV", "dBµV", Quantity(1, "µV")),
    ("dBuW", "dBµW", Quantity(1, "µW")),
])
def test_named_level_aliases_preserve_spelling_and_display_reference(expression, canonical, reference):
    level = UnitRegistry.standard().parse(expression)
    assert level.expression == expression
    assert level.canonical_expression == level.format("unicode") == canonical
    assert level.format("ascii") == canonical.replace("µ", "u")
    assert level.same_representation(Unit(canonical))
    assert Unit(canonical).format("unicode") == canonical
    assert level.reference == reference
    assert Quantity(0, level).to(reference.unit) == reference
    assert reference.to(level).value == 0
    with pytest.raises(lp.DataError):
        level.format("ucum")


@pytest.mark.parametrize("name", ["SPL", "dB_SPL", "sound_pressure_level"])
def test_bare_sound_pressure_does_not_choose_a_medium(name):
    with pytest.raises(lp.DataError) as error:
        Unit(name)
    assert "20 µPa" in str(error.value) and "1 µPa" in str(error.value)
    plot = lp.line(x=[0., 1.], y=[20., 200.]).y_unit("µPa").y_target_unit("dB_SPL_air")
    with pytest.raises(lp.DataError):
        plot.y_target_unit(name)
    assert plot.get_y_target_unit().fixed_unit.reference == Quantity(20, "µPa")


def test_dbu_requires_explicit_voltage_field_or_power_interpretation():
    with pytest.raises(lp.DataError) as error:
        Unit("dBu")
    for candidate in ("dBu_audio", "dBu_field", "dBµW"):
        assert candidate in str(error.value)
    audio = Unit("dBu_audio")
    field = Unit("dBu_field")
    power = Unit("dBµW")
    assert Quantity(0, audio).to("mV").value == 775
    assert Quantity(0, audio).to("dBV").value == pytest.approx(-2.2139659498737942)
    assert Quantity(0, "dBV").to("dBµV").value == 120
    assert Quantity(10, "µV/m").to(field).value == 20
    assert Quantity(10, "µW").to(power).value == 10
    with pytest.raises(lp.DataError):
        Unit.log_level("dBu_audio", Quantity(1, "V"), "rms_voltage")
    assert Quantity(0, field).to("V/m").value == 1e-6
    assert Quantity(0, power).to("µW").value == 1
    assert power.log_kind == "power"
    assert audio.log_kind == "rms_voltage" and field.log_kind == "electric_field_strength"
    for a, b in ((audio, field), (audio, power), (field, power)):
        with pytest.raises(lp.DataError):
            a.converter_to(b)


def test_signed_derivatives_uncertainty_and_density_keep_their_roles():
    spectral = Unit("nm").converter_to("Hz", equivalency=Equivalency.spectral())
    assert spectral.derivative(at=500.) == -1_199_169_832_000.
    assert spectral.propagate_uncertainty(at=500., uncertainty=2.) == 2_398_339_664_000.
    assert spectral.convert_density(at=500., density=1.) == 1 / 1_199_169_832_000
    source_bin = (400., 800.)
    low, high = spectral.convert_interval(source_bin)
    average = spectral.convert_bin_density(source_bin, 0.0025)
    assert average * (high - low) == pytest.approx(1.)
    assert average != spectral.convert_density(600., 0.0025)
    temperature = Unit("°C").converter_to("°F")
    assert temperature.propagate_uncertainty(20., 2.) == 3.6
    assert temperature.convert_interval((18., 23.)) == (64.4, 73.4)
    power = Unit("dBm").converter_to("mW")
    assert power.derivative(0.) == pytest.approx(math.log(10) / 10)
    assert power.inverse().derivative(1.) == pytest.approx(10 / math.log(10))
    assert power.convert_bin_density((-1., 1.), 1.) == pytest.approx(4.304804460099326)
    with pytest.raises(lp.DataError):
        spectral.derivative(0.)
    with pytest.raises(lp.DataError):
        power.convert_bin_density((1., 1.), 1.)
    with pytest.raises(lp.DataError):
        power.convert_density(0., -1.)
    with pytest.raises(lp.DataError):
        power.propagate_uncertainty(0., -1.)
    with pytest.raises(lp.DataError):
        power.inverse().convert(0.)
