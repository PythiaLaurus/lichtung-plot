"""Python-specific Canvas alignment conversion, reentrancy and exception identity."""

import sys

import pytest

from lichtung_plot import Canvas, DataError, Text, scatter
from lichtung_plot.coordinates import AxisRef
from lichtung_plot.layout import AlignmentGroup, LayoutRect, PanelPath, RectRef
from lichtung_plot.text import TextTarget


def test_canvas_align_batch_conversion_reentrancy_and_error_identity():
    plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0])
    page = (
        Canvas.grid(2, 2).size(480, 320)
        .panel(0, 0, plot).name_panel(0, 0, "upper")
        .panel(1, 0, plot).name_panel(1, 0, "lower")
        .panel(1, 1, plot)
    )
    upper = PanelPath.root().panel(0, 0)
    lower = PanelPath.root().panel(1, 0)
    next_col = PanelPath.root().panel(1, 1)

    class Index:
        def __index__(self):
            assert page.align(AxisRef.y(), [(1, 0), (1, 1)], edges="center") is page
            return 1

    class Batch:
        def __len__(self):
            return sys.maxsize

        def __iter__(self):
            return iter(["upper", (Index(), 0)])

    assert page.align("x", Batch(), edges="start") is page
    expected = (
        AlignmentGroup("y", (lower, next_col), "plot_area", "center"),
        AlignmentGroup("x", (upper, lower), "plot_area", "start"),
    )
    assert page.alignments() == expected
    for axis in (AxisRef.secondary("top", 0), AxisRef.floating("u")):
        with pytest.raises((TypeError, ValueError)):
            page.align(axis, [upper, lower])
        with pytest.raises((TypeError, ValueError)):
            page.clear_alignment(axis)
    assert page.alignments() == expected

    original = AttributeError("original")
    only_x = (AlignmentGroup("x", (upper, lower), "plot_area", "start"),)

    class Broken:
        def __index__(self):
            assert page.clear_alignment("y") is page
            raise original

    with pytest.raises(AttributeError) as caught:
        page.align("x", ["upper", (Broken(), 0)], edges="end")
    assert caught.value is original
    assert page.alignments() == only_x

    def failing():
        yield upper
        raise original

    with pytest.raises(AttributeError) as caught:
        page.align("x", failing())
    assert caught.value is original
    assert page.alignments() == only_x

    for box, edges in (
        ("panel", "start"),
        ("plot_area", "left"),
        ("allocated", "left"),
    ):
        with pytest.raises(ValueError):
            page.align("x", [upper, lower], box=box, edges=edges)
    assert page.alignments() == only_x


def test_canvas_align_allocated_boxes_readback_and_clear():
    plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0])
    page = (
        Canvas.free().size(960, 560)
        .panel(
            plot,
            rect=LayoutRect.pixels(24.0, 24.0, 520.0, 340.0),
            name="chart",
        )
        .panel(
            Text("independent notes"),
            rect=LayoutRect.pixels(140.0, 420.0, 420.0, 110.0),
            name="note",
        )
    )
    baseline = page.render().encode("svg")
    paths = {panel.name: panel.path for panel in page.free_panels()}
    assert page.align("x", ["note", "chart"], box="allocated", edges="end") is page
    declared = (
        AlignmentGroup("x", (paths["note"], paths["chart"]), "allocated", "end"),
    )
    assert page.alignments() == declared
    report = page.layout_report()
    note_box = report.rect(RectRef.panel(paths["note"]))
    chart_box = report.rect(RectRef.panel(paths["chart"]))
    assert abs(
        (note_box.left + note_box.width) - (chart_box.left + chart_box.width)
    ) <= 1.0 / 1024.0
    with pytest.raises((DataError, ValueError)):
        page.align("x", ["note", "chart"], box="plot_area")
    assert page.alignments() == declared
    assert page.clear_alignment("x") is page
    assert page.alignments() == ()
    assert page.render().encode("svg") == baseline


def test_canvas_align_baseline_needs_an_explicit_allocated_box():
    page = (
        Canvas.grid(1, 2).size(540, 260)
        .panel(0, 0, Text("Reading"))
        .panel(0, 1, Text.math(r"\frac{8}{3}"))
    )
    pair = [(0, 0), (0, 1)]
    with pytest.raises(DataError):
        page.align("y", pair, edges="baseline")
    assert not page.alignments()
    assert page.align("y", pair, box="allocated", edges="baseline") is page
    group, = page.alignments()
    assert (group.box, group.edges) == ("allocated", "baseline")
    with pytest.raises(AttributeError):
        group.edges = "both"  # type: ignore[misc]

    out = page.render()
    left, right = (
        out.text_metrics(TextTarget.text_panel_body(), panel=path).lines[0]
        for path in group.panels
    )
    assert abs(left.page_baseline[0][1] - right.page_baseline[0][1]) <= 1 / 1024
