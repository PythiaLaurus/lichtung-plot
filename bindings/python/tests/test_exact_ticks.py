"""Exact primary ticks capture native positions and display declarations together."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import DataError, NumericFormat, Text, scatter
from lichtung_plot.coordinates import AxisRef, SecondaryAxis, TickGeneration, TimeTicks
from lichtung_plot.data import TimeValues, Timestamp
from lichtung_plot.text import TextRun, TextTarget


def test_mixed_exact_ticks_capture_text_and_suppress_callbacks_in_either_order():
    def unused(context):
        pytest.fail("exact ticks must bypass generation and formatting")

    start = 1_800_000_000_000_000_000
    a, b = Timestamp.from_unix_ns(start), Timestamp.from_unix_ns(start + 1)
    times = TimeValues.unix_ns("t", [start, start + 1])
    plot = scatter(x=times, y=[1., 2.]).x_limits(a, b)
    plot.x_tick_generation(TimeTicks.function(unused))
    ticks = [(a, "$t_0$"), (b, Text.math(r"\frac{1}{2}", alt="half"))]
    assert plot.x_ticks(ticks) is plot
    ticks.clear()
    value = Text.runs(["v", TextRun.subscript("2")], alt="second value")
    assert plot.y_ticks(((1., ""), (2., value))) is plot
    plot.y_tick_generation(TickGeneration.function(unused))
    plot.y_tick_format(NumericFormat.set_function(unused))
    output = plot.render()
    plot.x_ticks([(a, "new")])
    y = AxisRef.y()
    with pytest.raises(DataError):
        output.text_metrics(TextTarget.tick_label(y, 0))
    assert output.text_metrics(TextTarget.tick_label(y, index=1)).page_ink_bounds is not None
    svg = ElementTree.fromstring(output.encode("svg", preserve_text=True))
    assert "$t_0$" in {node.text for node in svg.findall(".//{*}text")}
    fraction = svg.find(".//*[@aria-label='half']")
    assert fraction is not None
    assert "".join(node.text for node in fraction.findall(".//{*}text")) == "12"
    assert svg.find(".//*[@aria-label='second value']") is not None


def test_capture_errors_preserve_ticks_and_formatter_readback():
    def formatter(context):
        pytest.fail("the old exact ticks were lost")

    callback = weakref.ref(formatter)
    plot = scatter(x=[0., 1.], y=[1., 2.]).x_tick_format(NumericFormat.value_function(formatter))
    plot.x_ticks([(0., Text.math("x", alt="original"))])
    del formatter
    for invalid in ([1., "list"], (1.,), (True, "bool"), (1., TextRun.plain("run"))):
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


def test_literal_only_axis_options_reject_text_instead_of_flattening_it():
    plot = scatter(x=[0., 1.], y=[1., 2.])
    ticks = [(1., Text.math("x_1"))]
    with pytest.raises(TypeError):
        SecondaryAxis.independent("top").ticks(ticks)
    with pytest.raises(TypeError):
        plot.floating_axis(fixed="y", at=1., ticks=ticks)
    with pytest.raises(TypeError):
        plot.axis_in("x", ticks=ticks)
