"""Exact primary ticks capture native positions and display declarations together."""

import gc
import weakref

import numpy as np
import pytest

from lichtung_plot import NumericFormat, Text, scatter
from lichtung_plot.coordinates import TickGeneration
from lichtung_plot.text import TextRun


def test_capture_errors_preserve_ticks_and_formatter_readback():
    def formatter(context):
        pytest.fail("the old exact ticks were lost")

    callback = weakref.ref(formatter)
    plot = scatter(x=[0., 1.], y=[1., 2.]).x_tick_format(NumericFormat.value_function(formatter))
    plot.x_ticks([(0., Text.math("x", alt="original"))])
    del formatter
    for invalid in (
        [1., "list"], (1.,), (True, "bool"), (1., TextRun.plain("run")),
        (np.timedelta64(1, "ns"), "not a number"),
    ):
        with pytest.raises(TypeError):
            plot.x_ticks([(0., "partial"), invalid])
    with pytest.raises(TypeError, match="list or tuple"):
        plot.x_ticks(iter([(1., "iterator")]))
    assert b'aria-label="original"' in plot.encode("svg", preserve_text=True)
    readback = plot.get_numeric_format(target="x_tick")
    plot.x_tick_format(None)
    gc.collect()
    assert callback() is not None
    del readback
    gc.collect()
    assert callback() is None


def test_exact_label_style_keeps_dormant_callbacks_until_replaced():
    calls = []

    def locate(ctx):
        calls.append(ctx.axis)
        return [1., 2.]

    def formatter(ctx):
        return "live:" + ctx.format_builtin()

    label = Text.runs([TextRun.math("x", underline=True)])
    style = scatter(x=[1., 2.], y=[2., 1.]).x_ticks([(1., label)]).get_recipe(scope="style")
    plot = scatter(x=[1., 2.], y=[1., 2.]).x_ticks([(1., Text.math("k"))])
    plot.x_tick_generation(TickGeneration.function(locate))
    plot.x_tick_format(NumericFormat.value_function(formatter))
    locator, callback = weakref.ref(locate), weakref.ref(formatter)
    del locate, formatter
    plot.apply_style(style)
    gc.collect()
    assert locator() is not None and callback() is not None
    assert not calls
    output = plot.axis_in("x", target="all", ticks="auto").render()
    assert set(calls) == {"x"} and b"live:" in output.encode("svg", preserve_text=True)

    ticks = plot.get_x_tick_generation()
    saved = plot.get_numeric_format(target="x_tick")
    assert isinstance(ticks, TickGeneration) and ticks.is_function
    del plot
    calls.clear()
    other = scatter(x=[1., 2.], y=[1., 2.]).y_tick_generation(ticks).y_tick_format(saved)
    del ticks, saved
    assert b"live:" in other.encode("svg", preserve_text=True)
    assert set(calls) == {"y"}
    replacement = scatter(x=[1., 2.], y=[2., 1.]).y_tick_generation(TickGeneration.target(4))
    other.apply_style(replacement.get_recipe().style())
    gc.collect()
    assert other.get_y_tick_generation().target_count == 4
    assert locator() is None and callback() is None


def test_position_conversion_cannot_overwrite_a_reentrant_edit():
    plot = scatter(x=[0., 1.], y=[1., 2.])

    class Position(int):
        def __float__(self):
            plot.y_ticks([(1., "inner")])
            return 2.

    with pytest.raises(RuntimeError, match="stale edit"):
        plot.y_ticks([(Position(2), Text.math("x_2"))])
    assert b">inner<" in plot.encode("svg", preserve_text=True)


def test_secondary_axis_temporal_limits_rich_ticks_protocols_and_gc():
    import datetime as dt
    from decimal import Decimal
    from fractions import Fraction
    from zoneinfo import ZoneInfo
    from lichtung_plot import DataError
    from lichtung_plot.coordinates import AxisRef, SecondaryAxis, TimeTicks
    from lichtung_plot.data import Duration

    calls, boom = [], RuntimeError("boom")
    Num = type("Num", (), {"__float__": lambda self: calls.append("f") or 1.25})
    Bad = type("Bad", (), {"__float__": lambda self: (_ for _ in ()).throw(boom)})
    SubDate = type("SubDate", (dt.date,), {"__float__": lambda self: 9.0})
    assert SecondaryAxis.independent("top", limits=(Decimal("1.25"), Fraction(8, 4))).window == (1.25, 2.0)
    assert SecondaryAxis.independent("top", limits=(Num(), 2.0)).ticks([(Num(), "a")]).window == (1.25, 2.0) and calls == ["f", "f"]
    with pytest.raises(RuntimeError) as caught:
        SecondaryAxis.independent("top", limits=(Bad(), 2.0))
    assert caught.value is boom
    for bad in (True, np.bool_(True), np.timedelta64(1, "s"), dt.datetime(2024, 1, 1), SubDate(2024, 1, 1)):
        with pytest.raises(TypeError):
            SecondaryAxis.independent("top", limits=(bad, 2.0))

    f0, f1 = (dt.datetime(2024, 11, 3, 1, 30, tzinfo=ZoneInfo("America/New_York"), fold=f) for f in (0, 1))
    locate = lambda ctx: list(ctx.domain)
    ref = weakref.ref(locate)
    sec = SecondaryAxis.independent("top", limits=(f0, f1)).generation(TimeTicks.function(locate)).ticks([(f0, Text.math("t_0", alt="first")), (f1, "")])
    assert (sec.window[0].fold, sec.window[1].fold) == (0, 1) and SecondaryAxis.independent("right", limits=(Duration(0), Duration(13))).window == (Duration(0), Duration(13))
    for bad_ticks in ([], [(f0, "a"), (1.0, "b")]):
        with pytest.raises(DataError):
            sec.ticks(bad_ticks)
    plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).secondary_axis(sec)
    with pytest.raises(DataError):
        plot.get_recipe()
    assert b'aria-label="first"' in plot.encode("svg", preserve_text=True)
    held = plot.get_secondary_axis(AxisRef.secondary("top", 0))
    assert held.window == sec.window
    del sec, plot, locate; gc.collect(); assert ref() is not None
    del held; gc.collect(); assert ref() is None
