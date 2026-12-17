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


def test_local_axis_batch_cannot_override_an_edit_from_its_target_iterator():
    from lichtung_plot.layout import PanelPath

    plot = scatter(x=[0., 1., 2.], y=[1., 2., 3.]).facet_column(["A", "A", "B"])
    panel = PanelPath.root().facet("A")

    def targets():
        plot.axis_in("x", target=panel, ticks=[(0.5, "inner")])
        yield panel

    with pytest.raises(RuntimeError, match="stale edit"):
        plot.axis_in("x", target=targets(), ticks=[(0.5, "outer")])
    svg = plot.encode("svg", preserve_text=True)
    assert b">inner<" in svg and b">outer<" not in svg


def test_secondary_axis_temporal_limits_and_structured_ticks():
    import datetime as dt
    from decimal import Decimal
    from fractions import Fraction
    from zoneinfo import ZoneInfo

    from lichtung_plot import DataError
    from lichtung_plot.coordinates import SecondaryAxis

    assert SecondaryAxis.independent("top", limits=(Decimal("1.25"), Fraction(8, 4))).window == (1.25, 2.0)
    ny = ZoneInfo("America/New_York")
    fold0 = dt.datetime(2024, 11, 3, 1, 30, tzinfo=ny, fold=0)
    fold1 = dt.datetime(2024, 11, 3, 1, 30, tzinfo=ny, fold=1)
    sec = SecondaryAxis.independent("top", limits=(fold0, fold1)).ticks([
        (fold0, Text.math("t_0", alt="first")),
        (fold1, ""),
    ])
    assert (sec.window[0].fold, sec.window[1].fold) == (0, 1)
    for bad in (True, np.bool_(True), np.timedelta64(1, "s"), dt.datetime(2024, 1, 1)):
        with pytest.raises(TypeError):
            SecondaryAxis.independent("top", limits=(bad, 2.0))
    for bad_ticks in ([], [(fold0, "a"), (1.0, "b")]):
        with pytest.raises(DataError):
            sec.ticks(bad_ticks)
    with pytest.raises(DataError):
        scatter(x=[0.0, 1.0], y=[0.0, 1.0]).secondary_axis(sec).get_recipe()
