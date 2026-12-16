"""Python-specific Canvas alignment conversion, reentrancy and exception identity."""

import sys

import pytest

from lichtung_plot import Canvas, scatter
from lichtung_plot.coordinates import AxisRef
from lichtung_plot.layout import PanelPath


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
    assert page.alignments() == (("y", (lower, next_col)), ("x", (upper, lower)))
    for axis in (AxisRef.secondary("top", 0), AxisRef.floating("u")):
        with pytest.raises((TypeError, ValueError)):
            page.align(axis, [upper, lower])
        with pytest.raises((TypeError, ValueError)):
            page.clear_alignment(axis)
    assert page.alignments() == (("y", (lower, next_col)), ("x", (upper, lower)))

    original = AttributeError("original")
    only_x = (("x", (upper, lower)),)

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
