"""Callback ownership of scientific children and their physical axes."""

import gc
import weakref

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.layout import MarginalRegion, PanelPath


@pytest.mark.parametrize("matrix", [False, True])
def test_regional_recipe_keeps_edits_only_in_their_original_domain(matrix):
    frame = pytest.importorskip("pandas").DataFrame(
        dict(x=[1., 2.], y=[3., 4.], id=[10, 11], other=[10, 11], h=["a", "b"]))
    if matrix:
        path = PanelPath.root().matrix("x", "y")
        chart = lp.matrix(frame, variables=lp.cols["x", "y"], off_diagonal=lp.scatter)
    else:
        path = PanelPath.root().marginal(MarginalRegion.JOINT)
        chart = lp.marginal(frame, x="x", y="y", joint=lp.scatter)
    chart.source_rows("id").overlay(lp.scatter(x=[1.5], y=[3.5]).source_rows([80]), target=path)
    primary = chart.element_ref(LayerSlot.PRIMARY, panel=path)
    chart.edit_elements(primary, point_size=7.)
    chart.edit_elements([primary.row_id(11), primary.row_slot(0)], visible=False)
    chart.edit_elements(chart.element_ref(0, panel=path).row_id(80), visible=False)
    for change, field, expected in [(chart.hue, "h", False), (chart.source_rows, "other", None)]:
        child = change(field).get_panel(path)
        assert child.data(DataRole.X).source_rows == (10, 11)
        root = child.element_ref(LayerSlot.PRIMARY)
        assert child.element_properties(root).point_size == 7.
        assert child.element_properties(root.row_id(11)).visible is expected
        assert child.element_properties(root.row_slot(0)).visible is expected
        assert child.element_properties(child.element_ref(0).row_id(80)).visible is False
        points = [e for e in child.render_for_picking().elements if e.role == ElementRole.POINT]
        assert [e.source_rows for e in points] == ([] if expected is False else [(10,), (11,)])


def test_pair_change_moves_only_the_surviving_overlay_contribution():
    frame = pytest.importorskip("pandas").DataFrame({"x": [1., 2.], "y": [3., 4.]})
    path = PanelPath.root().matrix("x", "y")
    chart = lp.matrix(frame, variables=lp.cols["x", "y"], off_diagonal=lp.scatter)
    chart.overlay(lp.scatter(x=[1.5], y=[3.5]).guide_horizontal(3.), target=path)
    chart.remove_elements(chart.element_ref(0, panel=path))
    chart.edit_elements(chart.elements(panel=path), visible=False)
    chart.move_elements(chart.element_ref(1, panel=path), to="below")
    chart.pair_mark("x", "y", lp.scatter(frame, x="x", y="y").guide_horizontal(4.))
    layers = chart.elements(panel=path)
    assert [r.layer_slot for r in layers] == [2, LayerSlot.PRIMARY, 0]
    assert [chart.element_info(r).visible for r in layers] == [False, True, True]
    child = chart.get_panel(path).render_for_picking()
    lines = [e for e in child.elements if e.role == ElementRole.REFERENCE_LINE]
    assert len(lines) == 1 and lines[0].layer_slot == 0


def test_detached_right_keeps_parent_axis_callback_but_releases_factory():
    right = PanelPath.root().marginal(MarginalRegion.RIGHT)

    def draw(s):
        return lp.histogram(samples=s.value)

    def format_count(ctx):
        return "count:" + ctx.format_builtin()

    factory, formatter = weakref.ref(draw), weakref.ref(format_count)
    chart = lp.marginal(x=[1., 3., 0., 2.], y=[1., 4., 2., 3.], right=draw)
    chart.axis_in("x", target=right, format=lp.NumericFormat.value_function(format_count))
    chart.source_rows([7, 8, 9, 10])
    child = chart.get_panel(right)
    del chart, draw, format_count
    gc.collect()
    assert factory() is None and formatter() is not None
    assert child.data(DataRole.SAMPLES).source_rows == (7, 8, 9, 10)
    assert b">count:" in child.encode("svg", preserve_text=True)
    del child
    gc.collect()
    assert formatter() is None


def test_right_axis_clear_keeps_detached_formatter_until_its_own_clear():
    right = PanelPath.root().marginal(MarginalRegion.RIGHT)
    chart = lp.marginal(x=[1., 3., 2.], y=[1., 4., 2.], right=lp.histogram)
    calls = []

    def tick(ctx):
        calls.append(1)
        return ctx.format_builtin()

    pin = weakref.ref(tick)
    chart.axis_in("x", target=right, format=lp.NumericFormat.value_function(tick))
    child = chart.get_panel(right)
    del tick
    chart.axis_in("x", target=right, format=None)
    chart.get_recipe()
    calls.clear()
    chart.render()
    assert calls == []
    child.render()
    assert calls
    child.axis_in("x", format=None)
    gc.collect()
    assert pin() is None
    child.get_recipe()


def test_qq_diagonal_keeps_observation_formatter_on_x_when_remounted_on_top():
    frame = pytest.importorskip("pandas").DataFrame({"a": [11., 13., 12.], "b": [2., 1., 4.]})

    def tick(ctx):
        return ctx.format_builtin()

    pin = weakref.ref(tick)
    qq = lp.qq(value=frame["a"]).y_tick_format(lp.NumericFormat.value_function(tick))
    matrix = lp.matrix(frame, variables=lp.cols["a", "b"], diagonal=qq)
    cell = matrix.get_panel(PanelPath.root().matrix("a", "a"))
    chart = lp.marginal(frame, x="a", y="b", top=cell)
    top = chart.get_panel(PanelPath.root().marginal(MarginalRegion.TOP))
    del tick, qq, matrix, cell, chart
    top.y_tick_format(None)
    gc.collect()
    assert pin() is not None
    assert tuple(top.data(DataRole.VALUE)) == (11., 13., 12.)
    top.x_tick_format(None)
    gc.collect()
    assert pin() is None


def test_matrix_empty_rule_outlives_retired_cell_and_runs_again():
    frame = pytest.importorskip("pandas").DataFrame({7: [0., 2., 1.], "7": [2., 1., 4.]})
    ticks = []

    def draw(s):
        def tick(ctx):
            return ctx.format_builtin()
        ticks.append(weakref.ref(tick))
        return lp.scatter(x=s.x, y=s.y).x_tick_format(lp.NumericFormat.value_function(tick))

    factory = weakref.ref(draw)
    chart = lp.matrix(frame, variables=lp.cols[7, "7"], upper=draw, corner=True)
    del draw
    assert not ticks
    chart.corner(False).corner(True)
    gc.collect()
    assert factory() is not None and ticks[0]() is None
    chart.corner(False).pair_mark("7", 7, "blank")
    gc.collect()
    assert factory() is not None and ticks[1]() is None
    chart.clear_pair_mark("7", 7)
    assert len(ticks) == 3 and ticks[2]() is not None
    restored = chart.get_panel(PanelPath.root().matrix("7", 7))
    assert tuple(restored.data(DataRole.X)) == (2., 1., 4.)
    assert tuple(restored.data(DataRole.Y)) == (0., 2., 1.)
    del restored
    chart.upper("blank")
    gc.collect()
    assert factory() is None and ticks[2]() is None


def test_matrix_shadowed_plot_has_a_prototype_independent_of_the_last_cell():
    frame = pytest.importorskip("pandas").DataFrame({"a": [0., 2., 1.], "b": [2., 1., 4.]})
    calls = []

    def tick(ctx):
        calls.append(1)
        return ctx.format_builtin()

    pin = weakref.ref(tick)
    original = lp.scatter(x=[1., 2.], y=[3., 4.]).x_tick_format(lp.NumericFormat.value_function(tick))
    chart = lp.matrix(frame, variables=lp.cols["a", "b"], upper=original)
    chart.pair_mark("b", "a", "blank")
    del original, tick
    chart.clear_pair_mark("b", "a").corner(True).source_rows([11, 12, 13])
    child = chart.copy().corner(False).get_panel(PanelPath.root().matrix("b", "a"))
    chart.upper("blank")
    calls.clear()
    child.encode("svg")
    assert calls and child.data(DataRole.X).source_rows is None
    assert tuple(child.data(DataRole.X)) == (1., 2.)
    del child
    gc.collect()
    assert pin() is None


def test_marginal_binds_later_inputs_before_the_joint_factory_runs():
    from lichtung_plot.data import PanelDraw

    weights = [2., 3., 5.]
    observed = []

    def joint(s):
        weights[0] = 99.
        return lp.scatter(x=s.x, y=s.y)

    def right(s):
        observed.append(tuple(s.numeric("w")))
        return lp.histogram(samples=s.value)

    draw = PanelDraw.function(right, numeric={"w": weights})
    lp.marginal(x=[1., 2., 3.], y=[4., 6., 5.], joint=joint, right=draw)
    assert observed == [(2., 3., 5.)]

    weights[:] = [1.]
    with pytest.raises(lp.DataError, match="w"):
        lp.marginal(x=[1., 2., 3.], y=[4., 6., 5.], joint=joint, right=draw)
    assert weights == [1.] and observed == [(2., 3., 5.)]
