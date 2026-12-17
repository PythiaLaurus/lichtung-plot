"""Callback ownership of scientific children and their physical axes."""

import gc
import weakref

import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.layout import MarginalRegion, PanelPath


def test_detached_right_keeps_parent_axis_callback_but_releases_factory():
    right = PanelPath.root().marginal(MarginalRegion.RIGHT)
    calls = []

    def draw(s):
        return lp.histogram(samples=s.value)

    def format_count(ctx):
        calls.append(1)
        return ctx.format_builtin()

    factory, formatter = weakref.ref(draw), weakref.ref(format_count)
    chart = lp.marginal(x=[1., 3., 0., 2.], y=[1., 4., 2., 3.], right=draw)
    chart.axis_in("x", target=right, format=lp.NumericFormat.value_function(format_count))
    chart.source_rows([7, 8, 9, 10])
    child = chart.get_panel(right)
    del chart, draw, format_count
    gc.collect()
    assert factory() is None and formatter() is not None
    assert child.data(DataRole.SAMPLES).source_rows == (7, 8, 9, 10)
    child.encode("svg")
    assert calls
    del child
    gc.collect()
    assert formatter() is None
