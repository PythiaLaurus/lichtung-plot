"""Binding-specific snapshot, callback-root and readback risks for Plot rails."""

import gc
import weakref

import pytest

from lichtung_plot import DataError, Element, scatter
from lichtung_plot.coordinates import Axis, GridLines
from lichtung_plot.layout import BadgeLayout, PlotComponent


class ApplicationFailure(Exception):
    pass


def chart():
    return scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(400, 300)


def rail(layout):
    return Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(layout)


def test_plot_element_rails_keep_snapshots_callbacks_and_readback_contract() -> None:
    calls = []

    class ResponsiveRail:
        def __init__(self):
            self.action = None
            self.failure = None

        def intrinsic(self, ctx):
            calls.append("intrinsic")
            return BadgeLayout().intrinsic(ctx)

        def measure(self, ctx, constraints):
            calls.append("measure")
            if self.action is not None:
                action, self.action = self.action, None
                action()
            if self.failure is not None:
                failure, self.failure = self.failure, None
                raise failure
            return BadgeLayout().measure(ctx, constraints)

    layout = ResponsiveRail()
    layout_ref = weakref.ref(layout)
    axis = Axis.bottom(window=(0.0, 10.0), breaks=[(4.0, 5.0)])
    breaks = axis.get_options().breaks
    grid = GridLines.major(axis)
    plot = chart().component(grid).component(rail(layout), side="left", gap=4.0)
    del axis, grid, layout
    gc.collect()
    assert layout_ref() is not None
    plot.preflight()
    assert layout_ref() is not None and calls

    components = plot.get_components()
    assert all(isinstance(item, PlotComponent) for item in components)
    assert [item.side for item in components] == [None, "left"]
    assert [item.gap for item in components] == [0.0, 4.0]
    assert components[0].get_element() is None
    assert components[1].get_grid_lines() is None
    assert plot.get_grid_lines()[0].get_axis().get_options().breaks == breaks
    element_snapshot = components[1].get_element()
    assert isinstance(element_snapshot, Element)

    copied = chart().component(components[0]).component(components[1])
    copied_components = copied.get_components()
    assert copied_components[0].get_grid_lines().get_axis().get_options().breaks == breaks
    assert (copied_components[1].side, copied_components[1].gap) == ("left", 4.0)
    override = chart().component(components[1], side="right", gap=7.0).get_components()[0]
    assert (override.side, override.gap) == ("right", 7.0)
    gap_only = chart().component(components[1], gap=2.0).get_components()[0]
    assert (gap_only.side, gap_only.gap) == ("left", 2.0)
    del copied, copied_components, override, gap_only

    before = [(item.side, item.gap) for item in plot.get_components()]
    bare = Element.rect(0.0, 0.0, 6.0, 5.0)
    with pytest.raises(DataError, match="explicit side"):
        plot.component(bare)
    with pytest.raises(DataError, match="GridLines components do not accept"):
        plot.component(plot.get_grid_lines()[0], side="left")
    with pytest.raises(DataError, match="GridLines components do not accept"):
        plot.component(plot.get_grid_lines()[0], gap=2.0)
    with pytest.raises(DataError, match="finite and nonnegative"):
        plot.component(components[1], gap=-1.0)
    assert [(item.side, item.gap) for item in plot.get_components()] == before
    assert layout_ref() is not None

    failure = ApplicationFailure("rail callback refused")
    layout_ref().failure = failure
    with pytest.raises(ApplicationFailure) as caught:
        plot.preflight()
    assert caught.value is failure
    del caught
    failure.__traceback__ = None
    del failure
    layout_ref().action = lambda: plot.component(
        Element.rect(0.0, 0.0, 6.0, 5.0), side="top", gap=1.5
    )
    plot.preflight()
    after = plot.get_components()
    assert [item.side for item in after] == [None, "left", "top"]
    assert after[-1].gap == 1.5
    assert len(components) == 2
    assert layout_ref() is not None
    del after

    del plot
    gc.collect()
    assert layout_ref() is not None
    del components
    gc.collect()
    assert layout_ref() is not None
    reattached = chart().component(element_snapshot, side="right", gap=3.0)
    del element_snapshot
    gc.collect()
    assert layout_ref() is not None
    reattached.preflight()
    assert layout_ref() is not None
    del reattached
    gc.collect()
    assert layout_ref() is None

    def plot_cycle():
        cycle_layout = ResponsiveRail()
        cycle_ref = weakref.ref(cycle_layout)
        cycle_plot = chart().component(rail(cycle_layout), side="right")
        cycle_layout.keep = cycle_plot
        return cycle_ref

    def view_cycle():
        cycle_layout = ResponsiveRail()
        cycle_ref = weakref.ref(cycle_layout)
        cycle_plot = chart().component(rail(cycle_layout), side="right")
        cycle_layout.keep = cycle_plot.get_components()[0]
        return cycle_ref

    for make_cycle in (plot_cycle, view_cycle):
        cycle_ref = make_cycle()
        gc.collect()
        assert cycle_ref() is None
