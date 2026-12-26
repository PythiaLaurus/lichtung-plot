"""Lifetime and ordering of facets embedded in Python owners."""

import gc
import weakref

import lichtung_plot as lp
import pandas as pd
import pytest
from lichtung_plot.composition import CompositionPlan, Placement
from lichtung_plot.layout import FacetLayout, PanelPath


def _line(title="A"):
    return lp.line(x=[0., 1., 2.], y=[1., 2., 3.]).title(title)


def test_replacing_a_free_facet_releases_only_its_callback():
    calls = []

    def tick(ctx):
        calls.append(1)
        return ctx.format_builtin()

    callback = weakref.ref(tick)
    frame = pd.DataFrame({"x": [0., 1.], "y": [2., 1.]})
    table = weakref.ref(frame)
    plot = lp.scatter(frame, x="x", y="y").x_tick_format(lp.NumericFormat.value_function(tick))
    root = lp.facet_series([("A", plot)], layout=FacetLayout.row())
    page = lp.Canvas.free().size(480, 320).panel(root, rect=(0., 0., 1., 1.), name="sheet")
    del root, plot, frame, tick
    gc.collect()
    assert table() is None and callback() is not None
    assert not calls
    page.render()
    assert calls

    replacement = lp.facet_series([("B", _line())], layout=FacetLayout.row())
    page.replace_free_panel("sheet", replacement)
    gc.collect()
    assert callback() is None
    assert page.data_roles(panel=page.free_panels()[0].path.facet("B"))


def test_faceted_plan_keeps_the_original_formatter_after_panel_replacement():
    def tick(_ctx):
        return "original"

    callback = weakref.ref(tick)
    line = _line().x_tick_format(lp.NumericFormat.value_function(tick))
    root = lp.facet_series([("A", line)], layout=FacetLayout.row())
    plan = CompositionPlan(root, [Placement(lp.Text("note"), at=(4., 4.))])
    root.replace_panel(PanelPath.root().facet("A"), _line("replacement"))
    del line, tick
    gc.collect()
    assert callback() is not None
    output = plan.compose().output
    labels = {m.source for m in output.publication_page().items if m.kind == "glyph_run"}
    assert {"original", "note"} <= labels and "replacement" not in labels
    del plan
    gc.collect()
    assert callback() is None


def test_composition_faceted_base_callback_exception_identity():
    failure = LookupError("tick failure")

    def fail(_ctx):
        raise failure

    line = _line().x_tick_format(lp.NumericFormat.value_function(fail))
    root = lp.facet_series([("A", line)], layout=FacetLayout.row())
    plan = CompositionPlan(root, [])
    with pytest.raises(LookupError) as caught:
        plan.compose()
    assert caught.value is failure


def test_reentrant_column_order_cannot_commit_the_pending_row_order():
    cells = [("R1", "C1"), ("R2", "C1"), ("R1", "C2")]
    grid = lp.facet_series([(cell, _line()) for cell in cells], layout=FacetLayout.grid())
    inner = lp.Theme.science()

    def columns():
        grid.theme(inner)
        yield "C2"
        yield "C1"

    with pytest.raises(RuntimeError, match="stale"):
        grid.facet_order(rows=["R2", "R1"], columns=columns())
    assert grid.get_theme() == inner
    frame = grid.render_for_picking()
    first, below, right = [
        frame.project(0.5, 1.5, panel=PanelPath.root().facet(cell)) for cell in cells
    ]
    assert first[1] < below[1] and first[0] < right[0]


def test_row_facet_order_moves_the_original_panel_keys():
    plot = lp.scatter(
        x=[0., 1., 0., 1.], y=[1., 2., 2., 3.],
    ).facet_row(["A", "A", "B", "B"])
    path_a = PanelPath.root().facet("A")
    path_b = PanelPath.root().facet("B")
    assert plot.facet_order(rows=["B", "A"]) is plot

    def vertical():
        frame = plot.render_for_picking()
        a = frame.project(0., 1.5, panel=path_a)
        b = frame.project(0., 2.5, panel=path_b)
        assert a is not None and b is not None
        return a[1], b[1]

    a_y, b_y = vertical()
    assert b_y < a_y
