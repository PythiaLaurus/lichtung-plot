"""Explicit elapsed quantities, CF coordinates and native recipe bindings."""

import math

import pytest

import lichtung_plot as lp
from lichtung_plot.data import AxisValueType, CfTimeReference, DataRole, Duration, DurationUnit, TimeValues, Timestamp
from lichtung_plot.recipe import Recipe
from lichtung_plot.units import Quantity, Unit, UnitRegistry


def test_fixed_duration_conversion_keeps_integer_and_ratio_precision():
    t = 1_800_000_000_000_000_120
    elapsed = Duration.from_unit(t, Unit("ns"))
    assert elapsed.whole_units("ns") == t
    assert elapsed.to_quantity("s").value == t / 1_000_000_000
    assert elapsed.to_quantity("s").value != float(t) / 1_000_000_000
    assert Duration.from_unit(1, "ms") == Duration.from_units(1, DurationUnit.MILLISECOND)
    tick = UnitRegistry.standard().define("clock_tick", Quantity(0.5, "ms")).parse("clock_tick")
    assert Duration.from_ratio(3, 2, tick).nanoseconds == 750_000
    assert Duration(1_000_000).whole_units(tick) == 2
    assert Duration(1_000_000).to_quantity(tick).to_duration() == Duration(1_000_000)
    for sign in (-1, 1):
        assert Duration.from_ratio(3, sign * 2, "ns") == Duration(sign * 2)
        assert Quantity(sign * 2.5, "ns").to_duration() == Duration(sign * 2)
        with pytest.raises(lp.DataError):
            Duration.from_ratio(sign, 2, "ns")
    for bad in (True, 1.0, "1"):
        with pytest.raises(TypeError):
            Duration.from_unit(bad, "s")
        with pytest.raises(TypeError):
            Duration.from_ratio(1, bad, "s")
    with pytest.raises(lp.DataError):
        Duration(1).whole_units("s")
    with pytest.raises(lp.DataError):
        Duration.from_ratio(1, 0, "s")
    with pytest.raises(lp.DataError):
        Duration.from_unit(2**126, "s")
    with pytest.raises(OverflowError):
        Duration.from_unit(2**127, "ns")
    with pytest.raises(lp.DataError):
        Quantity(1, "Hz").to_duration()


def test_explicit_year_definitions_and_non_elapsed_units():
    for name, seconds in (("yr", 31_557_600), ("julian_year", 31_557_600),
                          ("common_year", 31_536_000), ("leap_year", 31_622_400)):
        year = Duration.from_unit(1, name)
        assert year.whole_units("s") == seconds
        assert year.to_quantity(name).to_duration() == year
    for name in ("month", "sidereal_year"):
        unit = Unit(name)
        with pytest.raises(lp.DataError):
            Quantity(1, unit).to_duration()
        with pytest.raises(lp.DataError):
            Duration.from_ratio(1, 2, unit)
        with pytest.raises(lp.DataError):
            Duration(1).to_quantity(unit)
    for name in ("a", "year"):
        with pytest.raises(lp.DataError):
            Unit(name)
    for name in ("month", "year", "yr", "julian_year"):
        with pytest.raises(lp.DataError):
            CfTimeReference(f"{name} since 2000-01-01")


@pytest.mark.parametrize("epoch, date", [
    (-1, "1969-12-31 23:59:59.999999999"),
    (1, "1970-01-01 00:00:00.000000001"),
])
def test_cf_rounds_final_instant_on_both_sides_of_epoch(epoch, date):
    ref = CfTimeReference(f"ns since {date}")
    assert ref.epoch.unix_ns == epoch
    assert ref.unit == Unit("ns")
    assert (ref.calendar, ref.time_scale) == ("standard", "unix")
    for n in (-5, -3, -1, 1, 3, 5):
        expected = round(epoch + n / 2)
        assert ref.decode_ratio(n, 2).unix_ns == expected
        assert ref.decode(n / 2).unix_ns == expected
    t = 2**63 + 1
    assert ref.encode_integer(ref.decode(t)) == t
    assert ref.decode_integer(-t).unix_ns == epoch - t
    column = TimeValues.from_cf("clock", iter([t, None, -0.5, 0, -t]), ref)
    assert column.cf_reference == ref
    assert [None if x is None else x.unix_ns for x in column] == [
        epoch + t, None, epoch - 1, epoch, epoch - t,
    ]
    with pytest.raises(lp.DataError):
        ref.decode_ratio(1, 3)
    with pytest.raises(TypeError):
        TimeValues.from_cf("clock", [0], ref, calendar="gregorian")
    with pytest.raises(AttributeError):
        ref.calendar = "julian"


def test_cf_rejects_ambiguous_or_unrepresentable_input():
    units = "ns since 1970-01-01"
    for calendar in ("360_day", "noleap", "all_leap", "julian", "none", "utc", "tai"):
        with pytest.raises(lp.DataError, match=calendar):
            TimeValues.from_cf("t", [], units, calendar=calendar)
    for scale in ("utc", "TAI", "leap_seconds: unknown", "leap_seconds: utc"):
        with pytest.raises(lp.DataError, match=scale):
            CfTimeReference(units, time_scale=scale)
    for invalid in ("s since 2016-12-31 23:59:60Z", "months since 1970-01-01"):
        with pytest.raises(lp.DataError):
            CfTimeReference(invalid)
    for value in (math.nan, math.inf, -math.inf, 0.5, -0.5, 2**126):
        with pytest.raises(lp.DataError, match="row 2"):
            TimeValues.from_cf("t", [0, None, value], units)
    for value in (False, "1"):
        with pytest.raises(TypeError):
            TimeValues.from_cf("t", [value], units)
    seconds = CfTimeReference("s since 1970-01-01")
    assert seconds.encode(Timestamp.from_unix_ns(-1)) == -1e-9
    with pytest.raises(lp.DataError):
        seconds.encode_integer(Timestamp.from_unix_ns(-1))


def test_cf_readback_and_recipe_rebinding(tmp_path):
    gap = "\t \u2002" * 1024
    units = f"hours{gap}since{gap}1970-01-01 01:00:00 +01"
    times = TimeValues.from_cf("clock", [0, 1], units=units, calendar="gregorian",
                               time_scale="leap_seconds: none")
    ref = times.cf_reference
    assert ref.units == units and ref.epoch.unix_ns == 0 and ref.epoch.offset_seconds == 3600
    plot = lp.scatter(x=times, y=[1., 2.])
    x = plot.data(DataRole.X)
    assert x.info.cf_reference == x.info.domains[0].components[0].cf_reference == ref
    assert x.axis().get_instant().cf_reference == ref
    assert plot.data(DataRole.Y).info.cf_reference is None
    path = tmp_path / "clock.toml"
    plot.recipe(path)
    saved = Recipe.read(path)
    requirements = [r for b in saved.bindings() for r in b.requirements]
    assert [r.cf_reference for r in requirements if r.temporal_type is AxisValueType.INSTANT] == [ref]
    assert all(r.temporal_type is None for r in requirements if r.value_type == "numeric")
    fresh = TimeValues.from_cf("t", [0, 1], "ns since 2000-01-01 00:00:00.000000123Z")
    for source, expected in ((times, times), (x.axis(), times), (fresh, fresh)):
        rebuilt = saved.build({"x": source, "y": [1., 2.]})
        clock = rebuilt.data(DataRole.X).axis().get_instant()
        assert list(clock) == list(expected)
        assert clock.cf_reference == expected.cf_reference
        rebuilt.render()
    plain = TimeValues.unix_ns("t", [0, 1])
    assert plain.cf_reference is None
    with pytest.raises(lp.DataError, match="CF"):
        saved.build({"x": plain, "y": [1., 2.]})
