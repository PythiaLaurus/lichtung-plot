"""Python-binding coordinate and scale checks: UnitTransform callback GC,
curvilinear Inverse2D return extraction, scatter(points=..., unpack=...),
and non-negative/non-bool index guards on axis, guide, and scale targets.
"""

from __future__ import annotations

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import (
    AxisRef,
    Coordinates,
    Domain2D,
    Inverse2D,
    SecondaryAxis,
    UnitTransform,
)
from lichtung_plot.data import DataRole
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ScaleChannel, ScaleRef
from lichtung_plot.text import TextTarget


def test_secondary_axes_converted_independent_and_owner_formats():
    plot = lp.scatter(x=[0.0, 50.0, 100.0], y=[10.0, 20.0, 30.0]).secondary_axis(
        SecondaryAxis.converted("top", UnitTransform.affine(1.8, 32.0), label="Fahrenheit")
    )
    r_top = AxisRef.secondary("top", 0)
    fmt_f = lp.NumericFormat(suffix="F")
    with pytest.raises(ValueError, match="variable"):
        plot.numeric_format(fmt_f, target="secondary_tick", variable="top")  # type: ignore[call-overload]
    with pytest.raises(lp.DataError):
        plot.numeric_format(fmt_f, target="secondary_tick", owner=AxisRef.secondary("left", 0))

    for factory, axis in (
        (AxisRef.secondary, "top"),
        (TextTarget.tick_label, r_top),
        (TextTarget.minor_tick_label, r_top),
    ):
        with pytest.raises(TypeError):
            factory(axis, True)
        with pytest.raises(OverflowError):
            factory(axis, -1)
    with pytest.raises(TypeError):
        TextTarget.axis_title("top")

    # Custom function UnitTransform retains GC roots and rejects portable recipe export.
    def f_fwd(v: float) -> float:
        return v * 2.0 + 1.0

    def f_inv(v: float) -> float:
        return (v - 1.0) / 2.0

    ref = weakref.ref(f_fwd)
    tr = UnitTransform.function(f_fwd, f_inv)
    sec_fn = SecondaryAxis.converted("top", tr, label="Custom")
    p_fn = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).secondary_axis(sec_fn)
    del f_fwd, f_inv, tr, sec_fn
    gc.collect()
    assert ref() is not None
    assert "Custom" in p_fn.encode("svg", preserve_text=True).decode("utf-8")
    with pytest.raises(lp.DataError):
        p_fn.get_recipe()
    del p_fn
    gc.collect()
    assert ref() is None


def test_curvilinear_coordinates_counterexamples_overlay_grid_and_floating_axis():
    # Python inverse callback returning a bare (u, v) tuple.
    parab = Coordinates.curvilinear(
        domain=Domain2D.rect((-1.0, 1.0), (0.0, 1.0)),
        forward=lambda u, v: (u, v + u * u),
        inverse=lambda x, y: (x, y - x * x),
        frame="domain",
    )
    inv = parab.inverse(0.5, 0.75)
    assert inv.kind == "unique" and inv.point == (0.5, 0.5)

    # Python inverse callback returning Inverse2D.none / unique / multiple.
    folded = Coordinates.curvilinear(
        domain=Domain2D.rect((-2.0, 2.0), (0.0, 1.0)),
        forward=lambda u, v: (u * u, v),
        inverse=lambda x, y: (
            Inverse2D.none() if x < 0 else (
                Inverse2D.unique(0.0, y) if x == 0 else Inverse2D.multiple([(-math.sqrt(x), y), (math.sqrt(x), y)])
            )
        ),
    )
    multi = folded.inverse(1.0, 0.3)
    assert multi.kind == "multiple" and multi.points == ((-1.0, 0.3), (1.0, 0.3))
    assert folded.inverse(-1.0, 0.3).kind == "none"

    # Forward-only reports unsupported without fabricating inverse.
    fwd_only = Coordinates.curvilinear(
        domain=Domain2D.rect((0.0, 1.0), (0.0, 1.0)),
        forward=lambda u, v: (u, v + u),
    )
    assert fwd_only.inverse(0.5, 1.0).kind == "unsupported"


def test_triangulated_calibration_mesh_and_scatter_points():
    class Station:
        def __init__(self, ch: float, off: float):
            self.chainage = ch
            self.offset = off

    p = lp.scatter(
        points=[Station(0.25, 0.5), Station(0.75, 0.25)],
        unpack=lambda s: (s.chainage, s.offset),
    )
    assert list(p.data(DataRole.X)) == [0.25, 0.75]
    assert list(p.data(DataRole.Y)) == [0.5, 0.25]
    with pytest.raises(TypeError, match="cannot be combined"):
        lp.scatter(points=[Station(0.25, 0.5)], unpack=lambda s: (s.chainage, s.offset), x=[0.25])


def test_guide_and_scale_addresses_require_nonnegative_indices():
    def at(layer):
        return ScaleRef.at(PanelPath.root(), layer=layer, channel=ScaleChannel.POINT_COLOR)

    color = at(0)
    for make in (
        at, color.component, TextTarget.guide_title,
        lambda i: TextTarget.guide_entry(0, i), lambda i: TextTarget.guide_number(i, 0),
        lambda i: TextTarget.scale_entry(color, i), lambda i: TextTarget.scale_number(color, i),
    ):
        with pytest.raises(TypeError):
            make(True)
        with pytest.raises(OverflowError):
            make(-1)
    with pytest.raises(TypeError):
        TextTarget.scale_title(ScaleChannel.POINT_COLOR)
