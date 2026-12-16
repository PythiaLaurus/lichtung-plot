"""Python-specific nested Canvas projection lifetime and reentrancy regressions."""

import gc
from io import BytesIO
import weakref

import pytest

from lichtung_plot import Canvas, Text, scatter
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.coordinates import AxisScale
from lichtung_plot.layout import PanelPath, PlacePoint, RectRef


def _scale(calls: list[float] | None = None):
    def fwd(v: float) -> float:
        if calls is not None:
            calls.append(v)
        return v * v if v >= 0.0 else -(v * v)

    def inv(v: float) -> float:
        return v ** 0.5 if v >= 0.0 else -((-v) ** 0.5)

    return AxisScale.function(fwd, inv), weakref.ref(fwd)


def _nested_parent():
    calls: list[float] = []
    active, active_ref = _scale(calls)
    stale, stale_ref = _scale()
    plot = (scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
            .x_limits(0.0, 2.0).y_limits(0.0, 2.0).x_scale(stale).axis_in("x", scale=active))
    child = Canvas.grid(1, 1).panel(0, 0, plot).name_panel(0, 0, "leaf")
    parent = Canvas.grid(1, 2).size(400, 300).subgrid(0, 0, child, column_span=2).name_panel(0, 0, "sub")
    return parent, active_ref, stale_ref, calls


def test_nested_canvas_frozen_output_keeps_effective_projection_only():
    parent, active_ref, stale_ref, calls = _nested_parent()
    gc.collect()
    assert active_ref() is not None and stale_ref() is not None
    out = parent.write_to(BytesIO(), "svg")
    parent.panel(0, 1, Text("replaced"), overwrite=True)
    gc.collect()
    assert stale_ref() is None and active_ref() is not None
    del parent
    gc.collect()
    assert active_ref() is not None
    calls.clear()
    dot = ImageAsset.from_svg_bytes(b'<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>')
    out.compose(dot, at=PlacePoint.project((1.0, 1.0), panel=PanelPath.root().panel("sub").panel("leaf")))
    assert calls
    del out
    gc.collect()
    assert active_ref() is None


def test_subgrid_reentrant_index_rejects_stale_edit_and_keeps_inner_edit():
    parent = Canvas.grid(2, 2)
    child = Canvas.grid(1, 1).panel(0, 0, Text("inner"))

    class Reentrant:
        def __index__(self):
            parent.panel(1, 1, Text("inner_edit"))
            return 1

    with pytest.raises(RuntimeError, match="stale"):
        parent.subgrid(0, 0, child, row_span=Reentrant())
    assert [(slot.row, slot.column) for slot in parent.slots()] == [(1, 1)]


def test_rect_ref_slot_owner_python_boundaries():
    import numpy as np

    root = RectRef.slot(0, 1)
    assert root == RectRef.slot(0, 1, owner=None) == RectRef.slot(0, 1, owner=PanelPath.root())
    for bad in (True, np.bool_(True)):
        for args, kw in (((bad, 0), {}), ((0, bad), {}), ((0, 1), {"owner": (bad, 0)}), ((0, 1), {"owner": (0, bad)})):
            with pytest.raises(TypeError):
                RectRef.slot(*args, **kw)
    for call in (lambda: RectRef.slot(0, 1, "sub"), lambda: RectRef.slot(0, 1, owner=1)):
        with pytest.raises(TypeError):
            call()
    child = Canvas.grid(1, 2).panel(0, 0, Text("L")).reserve(0, 1, min_width=60, min_height=60)
    page = Canvas.grid(1, 2).size(320, 160).subgrid(0, 0, child).name_panel(0, 0, "sub").reserve(0, 1, min_width=60, min_height=60)
    owned, dot = RectRef.slot(0, 1, owner="sub"), ImageAsset.from_svg_bytes(b'<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>')
    out = page.panel(Placement(dot, slot=owned)).render()
    assert out.layout_report().rect(owned) != out.layout_report().rect(root)
    assert out.compose(Placement(dot, box=owned)).encode("svg").startswith(b"<svg")
