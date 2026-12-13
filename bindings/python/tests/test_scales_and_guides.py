"""Python callback-scale GC root retention, release, and non-portability checks."""

from __future__ import annotations

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import AxisScale


def test_custom_function_scale_gc_and_non_portability():
    calls: list[str] = []

    def fwd(v: float) -> float:
        calls.append("f")
        return math.sqrt(v) if v >= 0 else -math.sqrt(-v)

    def inv(s: float) -> float:
        calls.append("i")
        return s * s if s >= 0 else -(s * s)

    ref_fwd = weakref.ref(fwd)
    scale = AxisScale.function(fwd, inv)
    plot = lp.scatter(x=[0.0, 1.0, 4.0, 9.0], y=[0.0, 1.0, 2.0, 3.0]).x_scale(scale).x_limits(0.0, 9.0)
    del fwd, inv, scale
    gc.collect()
    assert ref_fwd() is not None

    svg = plot.encode("svg", preserve_text=True).decode("utf-8")
    assert len(svg) > 100
    assert "f" in calls

    with pytest.raises(lp.DataError):
        plot.get_recipe()

    del plot
    gc.collect()
    assert ref_fwd() is None
