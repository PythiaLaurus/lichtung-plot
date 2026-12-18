"""Python boundaries for panel-tag rules and collected-axis reports."""

import pytest

from lichtung_plot import Canvas, scatter
from lichtung_plot.layout import (
    AxisCollection,
    AxisCollectionKind,
    CollectAxes,
    LayoutRole,
    PanelPath,
    PanelTagSequence,
    ReadingDirection,
    TagNesting,
)


def _chart():
    return scatter(x=[0.0, 1.0, 2.0], y=[2.0, 3.0, 4.0]).y_label("Value")


def test_panel_tags_and_axis_collections_expose_native_values() -> None:
    sequence = PanelTagSequence.lower_alpha(
        prefix="(", suffix=")", start=1,
        direction=ReadingDirection.LEFT_TO_RIGHT,
        nested=TagNesting.FLATTEN,
    )
    assert sequence.kind == "lower_alpha"
    assert (sequence.prefix, sequence.suffix, sequence.start) == ("(", ")", 1)
    assert sequence.direction is ReadingDirection.LEFT_TO_RIGHT
    assert sequence.nested is TagNesting.FLATTEN
    assert sequence == PanelTagSequence.lower_alpha(prefix="(", suffix=")")
    assert PanelTagSequence.decimal(direction="right_to_left", nested="restart").direction is ReadingDirection.RIGHT_TO_LEFT
    assert PanelTagSequence.decimal(nested="restart").nested is TagNesting.RESTART
    with pytest.raises(AttributeError):
        sequence.start = 2  # type: ignore[misc]

    page = (
        Canvas.grid(1, 2).size(720, 320)
        .panel(0, 0, _chart()).name_panel(0, 0, "left")
        .panel(0, 1, _chart()).name_panel(0, 1, "right")
        .range_group("y", ["left", "right"], mode="ticks")
        .auto_panel_tags(sequence)
        .collect_axes("y")
        .collect_axis_titles("y")
    )
    assert page.get_auto_panel_tags() == sequence
    assert page.get_collect_axes() is CollectAxes.Y
    assert page.get_collect_axis_titles() is CollectAxes.Y

    report = page.layout_report()
    tags = []
    def walk(nodes):
        for node in nodes:
            if node.role is LayoutRole.PANEL_TAG:
                assert node.panel_tag is not None
                tags.append(node.panel_tag.source)
            walk(node.children)
    walk(report.nodes)
    assert sorted(tags) == ["(a)", "(b)"]

    groups = report.axis_collections
    assert len(groups) == 2
    assert all(isinstance(group, AxisCollection) for group in groups)
    assert {group.kind for group in groups} == {
        AxisCollectionKind.TICKS, AxisCollectionKind.TITLE,
    }
    for group in groups:
        assert group.axis.kind == "y"
        assert isinstance(group.owner, PanelPath)
        assert len(group.members) == 2
        assert group.owner in group.members

    page.auto_panel_tags(None)
    assert page.get_auto_panel_tags() is None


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
