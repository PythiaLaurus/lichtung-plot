"""Host-side ownership and conversion hazards at the native zoom boundary."""

from contextlib import ExitStack
import gc
import weakref

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import AxisRef
from lichtung_plot.data import DataRole
from lichtung_plot.layout import PanelPath
from lichtung_plot.plots import Line


def test_zoom_freezes_the_source_and_root_default_before_window_conversion():
    calls = []

    def label(ctx):
        calls.append(ctx.format_builtin())
        return calls[-1]

    callback = weakref.ref(label)
    source = (lp.line(x=[0., 1., 2.], y=[1., 2., 3.])
              .default_theme(lp.Theme.nature()).theme(lp.Theme.science())
              .x_tick_format(lp.NumericFormat.value_function(label)))
    del label

    class Bound:
        def __float__(self):
            stack.enter_context(lp.Theme.context(lp.Theme.science()))
            source.x_tick_format(None).title("later")
            gc.collect()
            assert callback() is not None
            return 1.5

    with lp.Theme.context(lp.Theme.publication()), ExitStack() as stack:
        page = lp.Canvas.facet_zoom(source, x_limits=(0., Bound()))
    assert page.get_theme() is None
    assert page.get_default_theme() == lp.Theme.publication()
    assert source.get_title() == lp.Text("later")
    for name in ("context", "zoom"):
        child = page.get_panel(name)
        assert isinstance(child, Line) and child.get_title() is None
        assert child.get_default_theme() == lp.Theme.nature()
        assert child.get_theme() == lp.Theme.science()
    del page
    child.render()
    assert calls


def test_zoom_reentrant_axis_updates_keep_inner_edit_and_original_exception():
    page = lp.Canvas.facet_zoom(lp.line(x=[0., 1.], y=[2., 4.]), x_limits=(0., 0.5))
    error = LookupError("sentinel")

    class Bound:
        def __float__(self):
            page.axis_in("zoom", "y", visible=False)
            return 5.

    with pytest.raises(RuntimeError, match="stale"):
        page.axis_in("zoom", "y", window=(0., Bound()))
    assert page.get_zoom_regions()[0].inherit_axes == (AxisRef.y(),)

    class Broken:
        def __float__(self):
            page.axis_in("zoom", "y", window=(1., 5.))
            raise error

    with pytest.raises(LookupError) as caught:
        page.axis_in((0, 1), AxisRef.y(), window=(0., Broken()))
    assert caught.value is error
    assert page.get_zoom_regions()[0].inherit_axes == ()


def test_nested_plot_snapshot_owns_only_its_live_callbacks_and_original_keys():
    first = 2**80 + 1
    second = ("reading", first + 1)
    frame = pd.DataFrame({"day": [10., 20.], first: [1., 5.], second: [4., 6.]})
    source = lp.line(frame, x="day", y=lp.cols[first, second])
    table, plot = weakref.ref(frame), weakref.ref(source)
    page = lp.Canvas.facet_zoom(source, x_limits=(11., 16.), side="left")
    calls = []

    def formatter(ctx):
        calls.append(ctx.format_builtin())
        return calls[-1]

    callback = weakref.ref(formatter)
    page.axis_in("zoom", "y", format=lp.NumericFormat.value_function(formatter))
    parent = lp.Canvas.grid(1, 1).panel(0, 0, page).name_panel(0, 0, "group")
    path = PanelPath.root().panel("group").panel("zoom")
    child = parent.get_panel(path)
    parent.axis_in(path, "y", format=None)
    del source, frame, page, formatter
    gc.collect()
    assert table() is None and plot() is None
    assert child.data(DataRole.Y).info.selector.keys == (first, second)
    child.render()
    assert calls
    del child
    gc.collect()
    assert callback() is None
