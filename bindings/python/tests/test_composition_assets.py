"""Fixed-source Canvas panels use the native allocation and frozen resources."""

import base64
import struct
import xml.etree.ElementTree as ET
import zlib

import pytest

from lichtung_plot import Canvas, DataError, scatter
from lichtung_plot.composition import ImageAsset, ObjectPosition
from lichtung_plot.layout import LayoutRole, PositionComponent, RectRef


def _rgba_png(pixel: bytes) -> bytes:
    def chunk(name: bytes, body: bytes) -> bytes:
        return (struct.pack(">I", len(body)) + name + body
                + struct.pack(">I", zlib.crc32(name + body)))

    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"\0" + pixel))
            + chunk(b"IEND", b""))


def test_fixed_image_panel_captures_path_before_replacing_and_keeps_actual_frame(tmp_path):
    original = _rgba_png(bytes([10, 20, 30, 128]))
    source = tmp_path / "sample.png"
    source.write_bytes(original)
    canvas = Canvas.grid(1, 2).size(600, 300)
    assert canvas.panel(0, 0, scatter(x=[0, 1], y=[1, 0])) is canvas
    canvas.reserve(0, 1, min_width=100, min_height=100).name_panel(0, 1, "sample")
    canvas.panel("sample", source, width=120, height=100, fit="contain",
                 position=ObjectPosition(PositionComponent.percent(100), PositionComponent.percent(50)))
    slots = canvas.slots()
    assert slots[1].is_filled
    source.unlink()
    output = canvas.render()
    report = output.layout_report()
    panel = report.nodes[0].children[0].children[1]
    assert panel.role == LayoutRole.IMAGE_PANEL
    frame = panel.children[0]
    assert frame.role == LayoutRole.OBJECT_FRAME
    assert frame.rect_ref is not None
    assert report.rect(frame.rect_ref) == frame.allocated
    assert (frame.allocated.width, frame.allocated.height) == (120, 100)
    assert report.rect(RectRef.panel("sample")) == panel.allocated
    with pytest.raises(DataError):
        report.rect(RectRef.plot_area("sample"))
    svg_path = tmp_path / "out.svg"
    output.svg(svg_path)
    svg = ET.parse(svg_path)
    image = svg.find(".//{http://www.w3.org/2000/svg}image")
    assert image is not None
    assert base64.b64decode(image.attrib["href"].split(",", 1)[1]) == original
    output.png_preview(tmp_path / "out.png")

    with pytest.raises(FileNotFoundError):
        canvas.panel("sample", source, overwrite=True)
    assert [(slot.name, slot.is_filled) for slot in canvas.slots()] == [
        (slot.name, slot.is_filled) for slot in slots
    ]


def test_frozen_native_panel_retains_selectable_text_and_no_scientific_alias(tmp_path):
    plot = scatter(x=[0, 1], y=[1, 0]).size(360, 240).title("Frozen source")
    frozen = plot.render()
    canvas = Canvas.grid(1, 1).size(500, 350).panel(0, 0, frozen)
    plot.title("Later edit")
    out = canvas.render()
    report = out.layout_report()
    assert report.nodes[0].children[0].children[0].role == LayoutRole.FROZEN_PANEL
    assert canvas.elements() == ()
    path = tmp_path / "retained.svg"
    out.svg(path, preserve_text=True)
    svg = path.read_text()
    assert ">Frozen source</text>" in svg
    assert "Later edit" not in svg
    out.png_preview(tmp_path / "retained.png")


def test_ratio_only_asset_and_self_contained_bytes():
    asset = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20">'
        b'<rect width="40" height="20" fill="red"/></svg>'
    )
    assert asset.width is None and asset.height is None
    assert asset.aspect_ratio == 2
    canvas = Canvas.grid(1, 1).panel(0, 0, asset)
    with pytest.raises(DataError):
        canvas.preflight()
    canvas.width(160).render()
    with pytest.raises(DataError, match="self-contained"):
        ImageAsset.from_svg_bytes(
            b'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">'
            b'<image href="local.png" width="20" height="20"/></svg>'
        )


def test_asset_operations_and_actual_font_fallback(tmp_path):
    from lichtung_plot.operation import CancelToken
    from lichtung_plot.errors import CancelledError

    source = (
        b'<svg xmlns="http://www.w3.org/2000/svg" width="100" height="36">'
        b'<text x="2" y="24" font-family="LichtungMissingAssetTestFont, sans-serif"'
        b' font-size="18">ABC</text></svg>'
    )
    cancel = CancelToken()
    cancel.cancel()
    with pytest.raises(CancelledError):
        ImageAsset.from_svg_bytes(source, cancel=cancel)
    asset = ImageAsset.from_svg_bytes(source)
    output = Canvas.grid(1, 1).size(200, 120).panel(0, 0, asset).render()
    substitutions = output.image_font_substitutions()
    assert any("LichtungMissingAssetTestFont" in item.requested and item.selected
               for item in substitutions)
    output.svg(tmp_path / "outline")
    output.png_preview(tmp_path / "raster")
    assert output.image_font_substitutions() == substitutions
