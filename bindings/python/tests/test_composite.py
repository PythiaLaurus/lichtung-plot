"""Normal Python composition entry points share the frozen native scene."""

import gc
import struct
import weakref

import pytest

from lichtung_plot import Canvas, DataError, NumericFormat, compose, scatter
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.layout import Anchor, BoxTarget, GridCellState, PaintRole, PanelPath, PlacePoint, RectRef
from lichtung_plot.operation import CancelToken
from lichtung_plot.errors import CancelledError


def solid(width, height, color):
    return ImageAsset.from_svg_bytes(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<rect width="{width}" height="{height}" fill="{color}"/></svg>'.encode()
    )


def test_flat_chain_origin_shared_entry_points_and_png_defaults(tmp_path):
    source = tmp_path / "base.svg"
    source.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="60">'
        '<rect width="100" height="60" fill="white"/></svg>'
    )
    first = compose(source, solid(20, 10, "red"),
                    box=(-20, -10, 20, 10), expand_canvas=True)
    source.unlink()
    assert first.base_origin_in_output == (20, 10)
    assert (first.width, first.height) == (120, 70)
    mark = solid(8, 8, "blue")
    second = first.compose(mark, at=(0, 0))
    other = first.output.compose(Placement(mark, at=(0, 0)))
    assert second.base_origin_in_output == other.base_origin_in_output == (20, 10)
    a = tmp_path / "a.svg"
    b = tmp_path / "b.svg"
    second.svg(a)
    other.svg(b)
    assert a.read_bytes() == b.read_bytes()
    path = tmp_path / "default.png"
    second.png(path)
    assert struct.unpack(">II", path.read_bytes()[16:24]) == (120, 70)
    second.output.png(path)
    assert struct.unpack(">II", path.read_bytes()[16:24]) == (375, 219)
    with pytest.raises(DataError):
        second.layout_report()
    with pytest.raises(DataError):
        second.compose(mark, slot=(0, 0))
    with pytest.raises(TypeError):
        second.compose([Placement(mark, at=(0, 0))], at=(0, 0))

    page = Canvas.grid(1, 1).size(260, 160).panel(0, 0, second)
    page.render().png_preview(tmp_path / "whole-chain.png")


def test_real_native_boundaries_keep_report_and_base_callbacks_frozen(tmp_path):
    count = 0

    def tick(context):
        nonlocal count
        count += 1
        return context.format_builtin()

    plot = scatter(x=[0, 1, 2], y=[2, 1, 2]).size(600, 420).title("Original")
    plot.x_tick_format(NumericFormat.value_function(tick))
    base = plot.render()
    original_calls = count
    report = base.layout_report()
    boundary = next(
        item for item in report.boundaries
        if item.ahead is not None and item.ahead.role in (PaintRole.BODY, PaintRole.PRIMARY)
    )
    area = RectRef.plot_area(PanelPath.root())
    mark = solid(10, 10, "green")
    comp = base.compose([
        Placement(mark, box=area, boundary=boundary, fit="fill"),
        Placement(mark, at=PlacePoint.on(RectRef.viewport(), "top_left").offset(-10, -10),
                  boundary=boundary),
    ], expand_canvas=True)
    assert comp.base_origin_in_output == (10, 10)
    assert comp.layout_report().viewport == report.viewport
    assert comp.layout_report().boundaries == report.boundaries
    plot.title("Later")
    comp.svg(tmp_path / "retained.svg", preserve_text=True)
    comp.png_preview(tmp_path / "retained.png")
    assert ">Original</text>" in (tmp_path / "retained.svg").read_text()
    assert count == original_calls

    flat = solid(100, 60, "white")
    with pytest.raises(DataError, match="paint boundaries"):
        flat.compose(mark, at=(0, 0), boundary=boundary)
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        base.compose(mark, at=(0, 0), cancel=token)


def test_slot_borrow_and_mixed_rectangle_coordinates(tmp_path):
    page = Canvas.grid(2, 2).size(500, 400)
    page.reserve(0, 0, min_width=220, min_height=180, row_span=2, column_span=2)
    ref = RectRef.slot(0, 0)
    mark = solid(20, 10, "blue")
    assert page.panel(Placement(mark, slot=ref, fit="contain")) is page
    assert not page.slots()[0].is_filled
    out = page.render()
    report = out.layout_report()
    assert report.grid_cells[0].state == GridCellState.RESERVED
    with pytest.raises(DataError):
        page.panel(Placement(mark, slot=(1, 1)))
    corner = PlacePoint.axes(ref.x(1), ref.y(1))
    bounds = BoxTarget.corners(PlacePoint.on(ref, "top_left"), corner)
    comp = out.compose([
        Placement(mark, box=bounds, fit="fill"),
        Placement(mark, at=PlacePoint.on(ref, "center"), anchor=Anchor.local(10, 5)),
    ])
    comp.png_preview(tmp_path / "borrowed.png")


def test_placement_captures_actual_owner_and_pins_callbacks(tmp_path):
    plot = scatter(x=[0, 1, 2], y=[2, 1, 2]).size(520, 360).title("Captured")

    class Formatter:
        def __init__(self, owner):
            self.owner = owner

        def __call__(self, context):
            return context.format_builtin()

    formatter = Formatter(plot)
    plot.x_tick_format(NumericFormat.value_function(formatter))
    plot_ref = weakref.ref(plot)
    callback_ref = weakref.ref(formatter)
    placement = Placement(plot, slot=(0, 0))
    plot.title("Edited later")
    page = Canvas.grid(1, 1).size(620, 460).reserve(0, 0, min_width=520, min_height=360)
    page.panel(placement)
    del plot, formatter, placement
    gc.collect()
    assert plot_ref() is not None and callback_ref() is not None
    frozen = page.render()
    del page
    gc.collect()
    assert plot_ref() is None and callback_ref() is None
    path = tmp_path / "frozen.svg"
    frozen.svg(path, preserve_text=True)
    assert ">Captured</text>" in path.read_text()
    assert "Edited later" not in path.read_text()