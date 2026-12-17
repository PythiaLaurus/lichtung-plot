"""Python-specific Canvas alignment conversion, reentrancy and exception identity."""

import sys

import pytest

from lichtung_plot import Canvas, scatter
from lichtung_plot.coordinates import AxisRef
from lichtung_plot.layout import AlignmentGroup, LayoutRect, PanelPath, RectRef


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
            assert page.align(AxisRef.y(), [(1, 0), (1, 1)]) is page
            return 1

    class Batch:
        def __len__(self):
            return sys.maxsize

        def __iter__(self):
            return iter(["upper", (Index(), 0)])

    assert page.align("x", Batch()) is page
    expected = (
        AlignmentGroup("y", (lower, next_col), "plot_area", "both"),
        AlignmentGroup("x", (upper, lower), "plot_area", "both"),
    )
    assert page.alignments() == expected
    assert AlignmentGroup._fields == ("axis", "panels", "box", "edges")
    assert all(isinstance(group, AlignmentGroup) for group in page.alignments())
    for axis in (AxisRef.secondary("top", 0), AxisRef.floating("u")):
        with pytest.raises((TypeError, ValueError)):
            page.align(axis, [upper, lower])
        with pytest.raises((TypeError, ValueError)):
            page.clear_alignment(axis)
    assert page.alignments() == expected

    original = AttributeError("original")
    only_x = (AlignmentGroup("x", (upper, lower), "plot_area", "both"),)

    class Broken:
        def __index__(self):
            assert page.clear_alignment("y") is page
            raise original

    with pytest.raises(AttributeError) as caught:
        page.align("x", ["upper", (Broken(), 0)])
    assert caught.value is original
    assert page.alignments() == only_x

    def failing():
        yield upper
        raise original

    with pytest.raises(AttributeError) as caught:
        page.align("x", failing())
    assert caught.value is original
    assert page.alignments() == only_x

    for edges in ("start", "end", "center"):
        assert page.align("x", [upper, lower], edges=edges) is page
    assert page.alignments() == (
        only_x[0],
        AlignmentGroup("x", (upper, lower), "plot_area", "start"),
        AlignmentGroup("x", (upper, lower), "plot_area", "end"),
        AlignmentGroup("x", (upper, lower), "plot_area", "center"),
    )
    group = page.alignments()[1]
    with pytest.raises(AttributeError):
        group.edges = "both"  # type: ignore[misc]
    for box, edges in (("panel", "both"), ("plot_area", "left")):
        with pytest.raises(ValueError):
            page.align("x", [upper, lower], box=box, edges=edges)
    assert len(page.alignments()) == 4

    geometry = (
        Canvas.free().size(1200, 800)
        .panel(plot, rect=LayoutRect.fraction(0.05, 0.05, 0.68, 0.70), name="a")
        .panel(plot, rect=LayoutRect.fraction(0.08, 0.12, 0.60, 0.66), name="b")
    )
    for axis in ("x", "y"):
        for edges in ("start", "end", "center"):
            report = geometry.copy().align(axis, ["a", "b"], edges=edges).layout_report()
            a = report.rect(RectRef.plot_area("a"))
            b = report.rect(RectRef.plot_area("b"))
            if axis == "x":
                low_a, size_a, low_b, size_b = a.left, a.width, b.left, b.width
            else:
                low_a, size_a, low_b, size_b = a.top, a.height, b.top, b.height
            if edges == "start":
                assert abs(low_a - low_b) <= 1.0 / 1024.0
            elif edges == "end":
                assert abs((low_a + size_a) - (low_b + size_b)) <= 1.0 / 1024.0
            else:
                assert abs((low_a + size_a / 2.0) - (low_b + size_b / 2.0)) <= 1.0 / 1024.0
