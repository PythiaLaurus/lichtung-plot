"""Independent axis declarations and callback ownership across the Python boundary."""

import gc
import weakref
from datetime import datetime
from zoneinfo import ZoneInfo

import numpy as np
import pytest

from lichtung_plot import Canvas, DataError, NumericFormat, Text
from lichtung_plot.coordinates import Axis, AxisRef, TickGeneration, TimeTicks
from lichtung_plot.data import Duration, DurationUnit, DurationValues, RawKeyValues
from lichtung_plot.layout import LayoutRole, PanelPath
from lichtung_plot.text import TextTarget


def test_axis_captures_rich_tick_pairs_and_exposes_native_report_roles():
    label = Text.math("x^2", alt="square")
    ticks = [(0, "0"), (2, label)]
    axis = Axis.bottom(window=(0, 2), major=ticks)
    ticks.clear()
    assert axis.get_options().exact_ticks == ((0, Text("0")), (2, label))

    report = Canvas.grid(1, 1).panel(0, 0, axis).render().layout_report()
    grid = next(n for n in report.nodes[0].children if n.role is LayoutRole.GRID)
    panel, = grid.children
    assert panel.role is LayoutRole.AXIS_PANEL
    assert panel.children[0].role is LayoutRole.AXIS_SPINE


def test_axis_values_keep_exact_masked_durations_across_window_override():
    start = 2**57 + 701
    raw = np.ma.array(
        [start + 11, None, start + 1, 0, start], dtype=">m8[ns]",
        mask=[False, False, False, True, False],
    )[::-1]
    auto = Axis.bottom(values=raw)
    raw[:] = 0
    assert auto.get_options().window is None
    values = auto.get_values()
    assert isinstance(values, DurationValues) and values.unit is DurationUnit.NANOSECOND
    window = (Duration(start), Duration(start + 1))
    detail = Axis.top(values=values, window=window)
    assert detail.get_options().window == window
    assert tuple(detail.get_values()) == (window[0], None, window[1], None, Duration(start + 11))


def test_category_pairs_distinguish_keys_that_python_mappings_merge():
    values = RawKeyValues("group", [1, None, True, "1", 1])
    formula = Text.math("x^2", alt="square")
    axis = Axis.left(
        values=values, category_order=("1", True, 1),
        category_label=[(True, "flag"), (1, formula)],
    )
    assert tuple(map(type, axis.get_category_keys())) == (str, bool, int)
    assert axis.get_category_label(True) == Text("flag")
    assert axis.get_category_label(1) == formula
    assert axis.get_category_label("1") is None


def test_numpy_duration_cannot_override_an_integer_category():
    codes = RawKeyValues("code", [1])
    with pytest.raises(DataError):
        Axis.top(values=codes, category_label=[(np.timedelta64(1, "ns"), "elapsed")])


def test_axis_locator_survives_neighbor_and_reentrant_span_replacement():
    page = Canvas.grid(1, 3)
    calls = []

    def locate(ctx):
        if not calls:
            page.panel(0, 1, Text("replacement"), overwrite=True)
        calls.append(ctx.owner.canvas_cell)
        return [0, 1]

    def format_value(ctx):
        return ctx.format_builtin()

    locator, formatter = weakref.ref(locate), weakref.ref(format_value)
    axis = Axis.top(
        window=(0, 1), major=TickGeneration.function(locate),
        format=NumericFormat.value_function(format_value),
    )
    policy = axis.get_options().generation
    del axis, locate, format_value
    gc.collect()
    assert formatter() is None

    page.panel(0, 0, Axis.top(window=(0, 1), major=policy), column_span=2)
    del policy
    page.panel(0, 2, Text("neighbor"), overwrite=True)
    out = page.render()
    assert set(calls) == {(0, 0)}
    gc.collect()
    assert locator() is None
    tick = TextTarget.tick_label(AxisRef.x(), 1)
    assert out.text_metrics(tick, panel=PanelPath.root().panel(0, 0)).visible_bounds is not None


def test_time_axis_reuses_captured_folds_and_locator_after_readback():
    first = datetime(2024, 11, 3, 1, 30, tzinfo=ZoneInfo("America/New_York"))
    window = (first, first.replace(fold=1))
    calls = []

    def locate(ctx):
        calls.append((ctx.lower.unix_ns, ctx.upper.unix_ns, ctx.display_zone.get_iana()))
        return ctx.domain

    options = Axis.right(window=window, major=TimeTicks.function(locate)).get_options()
    bounds, policy = options.window, options.generation
    del options, locate
    assert (bounds[0].fold, bounds[1].fold) == (0, 1)
    assert bounds[1].unix_ns - bounds[0].unix_ns == 3_600_000_000_000
    assert isinstance(policy, TimeTicks) and policy.is_function

    label = Text.math("t_1", alt="second occurrence")
    manual = Axis.left(window=bounds, ticks=[(window[1], label)])
    assert manual.get_options().exact_ticks == ((bounds[1], label),)
    replay = Axis.right(window=bounds, major=policy)
    del policy
    Canvas.grid(1, 2).panel(0, 0, manual).panel(0, 1, replay).render()
    assert set(calls) == {(bounds[0].unix_ns, bounds[1].unix_ns, "America/New_York")}
