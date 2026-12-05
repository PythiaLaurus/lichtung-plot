from io import BytesIO
from xml.etree import ElementTree as ET

import pytest

from lichtung_plot import Canvas, Color, DataError, scatter, RenderError
from lichtung_plot.composition import ImageAsset, compose
from lichtung_plot.layout import Insets, Length, Rect, RectRef, PanelPath, PaintRole
from lichtung_plot.output import ExportRegion


def image(body: str, width: int = 100, height: int = 80) -> ImageAsset:
    return ImageAsset.from_svg_bytes(
        (f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
         f'{body}</svg>').encode()
    )


def test_region_all_destinations_and_absolute_four_edges(tmp_path):
    out = compose(image('<rect x="10" y="20" width="40" height="20" fill="red"/>'), [])
    edges = Insets(left=Length.px(2), right=Length.px(3), top=Length.px(1), bottom=Length.px(4))
    region = ExportRegion.tight().pad(edges)
    px = out.pixels(region=region)
    assert px.view.shape == (25, 45, 4)
    assert px.view[0, 0, 3] == 0
    assert px.view[1, 2, 0] == 255
    encoded = out.encode("png", region=region, scale=2)
    stream = BytesIO()
    out.write_to(stream, "png", region=region, scale=2)
    assert stream.getvalue() == encoded
    assert int.from_bytes(encoded[16:20], "big") == 90
    assert int.from_bytes(encoded[20:24], "big") == 50
    returned = out.png(tmp_path / "crop", region=region, scale=2)
    assert (tmp_path / "crop.png").read_bytes() == encoded
    assert (returned.width, returned.height) == (100, 80)
    out.svg(tmp_path / "crop", region=region)
    assert ET.parse(tmp_path / "crop.svg").getroot().attrib["viewBox"] == "0 0 45 25"
    out.png_preview(tmp_path / "preview", region=region)
    assert (tmp_path / "preview.png").read_bytes() == out.encode("png", region=region, scale=1)
    target = bytearray([23] * (25 * 184))
    out.pixels_into(target, width=45, height=25, stride=184, region=region)
    for y in range(25):
        assert target[y*184:y*184+180] == px.view.tobytes()[y*180:(y+1)*180]
        assert target[y*184+180:(y+1)*184] == bytes([23] * 4)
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
    with pytest.raises((DataError, ValueError)):
        out.pixels(region=Rect(0, 0, 0, 2))
    assert out.pixels().view.shape == (80, 100, 4)


def test_native_paper_and_actual_rect_refs(tmp_path):
    p = scatter(x=[0, 1, 2], y=[1, 0, 1]).size(640, 480).title("Visible title")
    page = Canvas.grid(1, 1).panel(0, 0, p).name_panel(0, 0, "plot").size(640, 480)
    out = page.render()
    report = out.layout_report()
    area = RectRef.plot_area(PanelPath.root().panel("plot"))
    rect = report.rect(area)
    tight = ExportRegion.tight().pad(0)
    px = out.pixels(region=tight)
    assert px.width < out.width and px.height < out.height
    assert page.encode("svg", region=area) == out.encode("svg", region=area)
    assert p.svg(tmp_path / "plot", region="tight", pad=0).width == 640
    transparent = out.pixels(transparent=True)
    assert transparent.view[0, 0, 3] == 0
    white = out.pixels(transparent=True, matte=Color(255, 255, 255))
    assert white.view[0, 0, 3] == 255
    selected = out.pixels(region=area, pad="layout")
    assert selected.width > rect.width and selected.height > rect.height
    heading = next(batch for batch in report.paint_order if batch.role == PaintRole.PROSE)
    without = out.pixels(region=tight.exclude(heading.reference))
    assert without.height <= px.height


def test_region_translation_empty_hole_and_sampled_unknown():
    base = image('<rect width="100" height="80" fill="white"/>')
    tag = image('<rect width="20" height="10" fill="red"/>', 20, 10)
    expanded = compose(base, tag, at=(-20, -10), expand_canvas=True)
    assert expanded.base_origin_in_output == (20, 10)
    assert expanded.pixels(region=Rect(0, 0, 20, 10)).view[0, 0, 0] == 255
    by_reference = expanded.pixels(region=RectRef.viewport())
    assert by_reference.view.shape == (80, 100, 4)
    assert by_reference.view[0, 0, 1] == 255
    assert expanded.output.pixels(region=RectRef.viewport()).view.tobytes() == by_reference.view.tobytes()
    hole = image(
        '<defs><clipPath id="hole"><path clip-rule="evenodd" '
        'd="M0 0H100V80H0Z M10 10H90V70H10Z"/></clipPath></defs>'
        '<g clip-path="url(#hole)"><rect x="20" y="20" width="10" height="10"/></g>'
    )
    empty = compose(hole, []).pixels(region="tight", pad=0)
    assert empty.view.shape == (80, 100, 4)
    assert not any(empty.view.tobytes())
    blur = compose(image(
        '<defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs>'
        '<rect x="20" y="20" width="10" height="10" filter="url(#f)"/>'
    ), [])
    with pytest.raises(RenderError, match="visible ink"):
        blur.encode("svg", region="tight")
    assert blur.encode("svg", preserve_text=True)
    sampled = blur.pixels(region=ExportRegion.tight().pixel_coverage(scale=2).pad(0))
    assert 10 < sampled.width < 100