from xml.etree import ElementTree as ET

import pytest

from lichtung_plot import Canvas, Color, DataError, scatter
from lichtung_plot.composition import ImageAsset, compose
from lichtung_plot.layout import Insets, Length, PanelPath, RectRef
from lichtung_plot.output import ExportRegion


def test_region_all_destinations_and_absolute_four_edges():
    out = compose(
        ImageAsset.from_svg_bytes(
            b'<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80">'
            b'<rect x="10" y="20" width="40" height="20" fill="red"/></svg>'
        ),
        [],
    )
    edges = Insets(left=Length.px(2), right=Length.px(3), top=Length.px(1), bottom=Length.px(4))
    region = ExportRegion.tight().pad(edges)
    px = out.pixels(region=region)
    assert px.view.shape == (25, 45, 4)
    assert px.view[0, 0, 3] == 0
    assert px.view[1, 2, 0] == 255
    assert ET.fromstring(out.encode("svg", region=region)).attrib["viewBox"] == "0 0 45 25"
    with pytest.raises((DataError, ValueError), match="twice"):
        out.pixels(region=region, pad=0)
    with pytest.raises(TypeError):
        out.pixels(region=(10, 20, 40, 20))
    with pytest.raises((DataError, ValueError), match="absolute"):
        out.pixels(region="tight", pad=Insets(left=Length.em(2)))
    with pytest.raises((DataError, ValueError), match="layout"):
        out.pixels(region="tight", pad="layout")
    with pytest.raises((DataError, ValueError)):
        out.pixels(matte=Color(2, 3, 4, alpha=0.5))
    assert out.pixels().view.shape == (80, 100, 4)


def test_native_paper_and_actual_rect_refs(tmp_path):
    p = scatter(x=[0, 1, 2], y=[1, 0, 1]).size(640, 480).title("Visible title")
    page = Canvas.grid(1, 1).panel(0, 0, p).name_panel(0, 0, "plot").size(640, 480)
    out = page.render()
    area = RectRef.plot_area(PanelPath.root().panel("plot"))
    rect = out.layout_report().rect(area)
    assert p.svg(tmp_path / "plot", region="tight", pad=0).width == 640
    transparent = out.pixels(transparent=True)
    assert transparent.view[0, 0, 3] == 0
    white = out.pixels(transparent=True, matte=Color(255, 255, 255))
    assert white.view[0, 0, 3] == 255
    selected = out.pixels(region=area, pad="layout")
    assert selected.width > rect.width and selected.height > rect.height
