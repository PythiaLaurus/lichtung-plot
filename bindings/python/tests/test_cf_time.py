"""Exact physical durations and CF time coordinates at the Python boundary."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import CfTimeReference, Duration, TimeValues


def test_duration_uses_integer_nanoseconds_before_converting_to_seconds():
    ns = 1_800_000_000_000_000_120
    assert Duration.from_unit(ns, "ns").to_quantity("s").value == ns / 1_000_000_000


def test_cf_half_nanosecond_rounds_the_instant_after_adding_the_epoch():
    ref = CfTimeReference("ns since 1970-01-01 00:00:00.000000001")
    values = TimeValues.from_cf("clock", [-0.5, 0.5], ref)
    assert [v.unix_ns for v in values] == [0, 2]


def test_cf_rejects_a_fractional_nanosecond_at_its_original_row():
    with pytest.raises(lp.DataError, match="row 2"):
        TimeValues.from_cf("t", [0, None, 0.5], "ns since 1970-01-01")
