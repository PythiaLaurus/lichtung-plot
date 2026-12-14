"""Independent axis declarations and callback ownership across the Python boundary."""

import gc
import weakref

from lichtung_plot import Canvas, NumericFormat, Text
from lichtung_plot.coordinates import Axis, AxisRef, TickGeneration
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
