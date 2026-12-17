"""Fixed-source Canvas panels use the native allocation and frozen resources."""

import base64
import errno
import struct
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

import pytest

from lichtung_plot import Canvas, scatter
from lichtung_plot.composition import ObjectPosition
from lichtung_plot.layout import LayoutRole, PositionComponent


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
    plot = (
        scatter(x=[0, 1], y=[1, 0]).size(360, 240)
        .component(source, side="right", gap=4.0)
        .component(str(source), side="left")
    )
    slots = canvas.slots()
    assert slots[1].is_filled
    source.unlink()
    output = canvas.render()
    report = output.layout_report()
    panel = report.nodes[0].children[0].children[1]
    assert panel.role == LayoutRole.IMAGE_PANEL
    frame = panel.children[0]
    assert frame.role == LayoutRole.OBJECT_FRAME
    assert (frame.allocated.width, frame.allocated.height) == (120, 100)
    svg = ET.fromstring(output.encode("svg"))
    image = svg.find(".//{http://www.w3.org/2000/svg}image")
    assert image is not None
    assert base64.b64decode(image.attrib["href"].split(",", 1)[1]) == original

    rails = plot.get_components()
    assert [(rail.side, rail.gap) for rail in rails] == [("right", 4.0), ("left", 0.0)]
    assert all(rail.get_image_asset().width == 1.0 for rail in rails)
    assert plot.render().encode("svg")
    reattached = scatter(x=[0, 1], y=[1, 0]).size(360, 240).component(rails[0])
    assert reattached.render().encode("svg")

    with pytest.raises(FileNotFoundError) as failure:
        canvas.panel("sample", source, overwrite=True)
    assert failure.value.errno == errno.ENOENT
    assert Path(failure.value.filename) == source
    assert source.name in str(failure.value)

    with pytest.raises(FileNotFoundError) as failure:
        scatter(x=[0, 1], y=[1, 0]).component(source, side="right")
    assert failure.value.errno == errno.ENOENT
    assert Path(failure.value.filename) == source
    assert source.name in str(failure.value)

    parent = tmp_path / "parent.svg"
    missing_child = tmp_path / "missing-child.svg"
    parent.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">'
        '<image href="missing-child.svg" width="20" height="20"/></svg>'
    )
    with pytest.raises(FileNotFoundError) as failure:
        scatter(x=[0, 1], y=[1, 0]).component(parent, side="right")
    assert failure.value.errno == errno.ENOENT
    assert Path(failure.value.filename) == missing_child
    assert missing_child.name in str(failure.value)
    assert str(parent) in failure.value.recipe_context
    assert [(slot.name, slot.is_filled) for slot in canvas.slots()] == [
        (slot.name, slot.is_filled) for slot in slots
    ]


def test_frozen_native_panel_retains_selectable_text_and_no_scientific_alias():
    plot = scatter(x=[0, 1], y=[1, 0]).size(360, 240).title("Frozen source")
    frozen = plot.render()
    canvas = Canvas.grid(1, 1).size(500, 350).panel(0, 0, frozen)
    plot.title("Later edit")
    out = canvas.render()
    report = out.layout_report()
    assert report.nodes[0].children[0].children[0].role == LayoutRole.FROZEN_PANEL
    assert canvas.elements() == ()
    svg = out.encode("svg", preserve_text=True).decode()
    assert ">Frozen source</text>" in svg
    assert "Later edit" not in svg
