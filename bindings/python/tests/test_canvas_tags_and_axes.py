"""Python boundaries for panel-tag rules and collected-axis reports."""

import pytest

from lichtung_plot import Canvas, scatter
from lichtung_plot.layout import (
    AxisCollectionKind,
    CollectAxes,
    PanelPath,
    PanelTagSequence,
)


def _chart():
    return scatter(x=[0.0, 1.0, 2.0], y=[2.0, 3.0, 4.0]).y_label("Value")


def test_shared_y_axis_reports_the_owner_among_the_collected_panels() -> None:
    page = (
        Canvas.grid(1, 2).size(720, 320)
        .panel(0, 0, _chart()).name_panel(0, 0, "left")
        .panel(0, 1, _chart()).name_panel(0, 1, "right")
        .range_group("y", ["left", "right"], mode="ticks")
        .collect_axes("y")
    )
    group, = page.layout_report().axis_collections
    assert group.kind is AxisCollectionKind.TICKS
    assert group.axis.kind == "y"
    assert set(group.members) == {PanelPath.root().panel(0, col) for col in (0, 1)}
    assert group.owner in group.members


def test_canvas_policy_failures_preserve_exception_identity_and_state() -> None:
    page = Canvas.grid(1, 1)
    page.auto_panel_tags(PanelTagSequence.decimal())
    page.collect_axes("x")

    failure = LookupError("start conversion refused")
    class FailingIndex:
        def __index__(self):
            page.auto_panel_tags(PanelTagSequence.upper_alpha())
            raise failure

    with pytest.raises(LookupError) as caught:
        PanelTagSequence.lower_roman(start=FailingIndex())
    assert caught.value is failure
    assert page.get_auto_panel_tags() == PanelTagSequence.upper_alpha()

    with pytest.raises(ValueError):
        page.collect_axes("diagonal")
    assert page.get_collect_axes() is CollectAxes.X

    with pytest.raises(TypeError):
        page.auto_panel_tags("decimal")
    assert page.get_auto_panel_tags() == PanelTagSequence.upper_alpha()
