"""Python-specific Canvas alignment conversion, reentrancy and readback."""

import pytest

from lichtung_plot import Canvas, DataError, Text, scatter
from lichtung_plot.layout import LayoutRect, PanelPath


def test_canvas_align_python_conversion_reentrancy_and_readback():
    plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0])
    page = (
        Canvas.grid(2, 2).size(480, 320)
        .panel(0, 0, plot).name_panel(0, 0, "upper")
        .panel(1, 0, plot).name_panel(1, 0, "lower")
        .panel(0, 1, Text("note"))
    )
    assert page.align("x", ["upper", (1, 0)]) is page
    canonical = (PanelPath.root().panel(0, 0), PanelPath.root().panel(1, 0))
    assert page.alignments() == (("x", canonical),)
    with pytest.raises(DataError, match="at least two"):
        page.align("x", ["upper"])
    with pytest.raises(DataError, match="duplicate or aliased"):
        page.align("x", ["upper", (0, 0)])
    with pytest.raises(DataError, match="not an actual Plot"):
        page.align("x", ["upper", (0, 1)])
    with pytest.raises(DataError, match="direct panel address"):
        page.align("x", ["upper", PanelPath.root().panel(0, 0).panel("child")])
    with pytest.raises(ValueError, match="plot_area"):
        page.align("x", ["upper", "lower"], box="panel")
    with pytest.raises(ValueError, match="both"):
        page.align("x", ["upper", "lower"], edges="left")
    with pytest.raises(TypeError, match="iterable"):
        page.align("x", "upper")
    assert page.alignments() == (("x", canonical),)
    assert page.clear_alignment("y") is page
    assert page.alignments() == (("x", canonical),)
    assert page.clear_alignment("x") is page
    assert page.alignments() == ()

    free = Canvas.free().size(500, 400)
    free.panel(plot, rect=LayoutRect.pixels(10, 10, 300, 150), name="a")
    free.panel(plot, rect=LayoutRect.pixels(100, 200, 300, 150), name="b")
    first = LayoutRect.pixels(20, 30, 120, 80)

    class ReentrantBatch:
        def __len__(self):
            free.set_rect("a", first)
            return 2

        def __iter__(self):
            return iter(["a", "b"])

    assert free.align("x", ReentrantBatch()) is free
    assert free.get_rect("a") == first
    paths = tuple(panel.path for panel in free.free_panels())
    assert free.alignments() == (("x", paths),)

    second = LayoutRect.pixels(30, 40, 100, 70)

    class FailingLength:
        def __len__(self):
            free.set_rect("a", second)
            raise LookupError("length failed")

        def __iter__(self):
            return iter(["a", "b"])

    with pytest.raises(LookupError, match="length failed"):
        free.align("x", FailingLength())
    assert free.get_rect("a") == second
    assert free.alignments() == (("x", paths),)
    assert free.clear_alignments() is free
    assert free.alignments() == ()
