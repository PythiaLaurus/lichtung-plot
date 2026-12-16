"""Python-specific nested Canvas callback lifetimes, dispatch, reentrancy and full paths."""

import ctypes
import gc
from io import BytesIO
import weakref

import pytest

from lichtung_plot import Canvas, DataError, NumericFormat, Text, scatter
from lichtung_plot.coordinates import Axis, AxisScale, GridLines
from lichtung_plot.layout import LayoutRect, PanelPath, RectRef, TextPanel
from lichtung_plot.text import TextTarget


def _clear_gc_object(value) -> None:
    get_slot = ctypes.pythonapi.PyType_GetSlot
    get_slot.argtypes = (ctypes.py_object, ctypes.c_int)
    get_slot.restype = ctypes.c_void_p
    pointer = get_slot(type(value), 51)  # Stable-ABI Py_tp_clear.
    assert pointer
    clear = ctypes.PYFUNCTYPE(ctypes.c_int, ctypes.py_object)(pointer)
    assert clear(value) == 0


def _custom_scale():
    def fwd(value: float) -> float:
        return value * value if value >= 0.0 else -(value * value)

    def inv(value: float) -> float:
        return value ** 0.5 if value >= 0.0 else -((-value) ** 0.5)

    return AxisScale.function(fwd, inv), weakref.ref(fwd)


def test_nested_canvas_roots_copy_overwrite_gc_reentrancy_and_frozen_projections():
    calls = []

    class CyclicFormatter:
        def __init__(self, owner):
            self.owner = owner

        def __call__(self, context):
            calls.append(context.value)
            return context.format_builtin()

    active_scale, active_ref = _custom_scale()
    stale_scale, stale_ref = _custom_scale()
    free_scale, free_scale_ref = _custom_scale()

    def free_format(context):
        return context.format_builtin()

    free_fmt_ref = weakref.ref(free_format)

    grandchild = Canvas.grid(1, 1)
    fmt = CyclicFormatter(grandchild)
    fmt_ref = weakref.ref(fmt)
    leaf_plot = (
        scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .x_tick_format(NumericFormat.value_function(fmt))
        .x_scale(stale_scale)
        .axis_in("x", scale=active_scale)
    )
    grandchild.panel(0, 0, leaf_plot).name_panel(0, 0, "leaf")

    child = Canvas.grid(1, 1)
    assert child.subgrid(0, 0, grandchild) is child

    free_plot = (
        scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .x_tick_format(NumericFormat.value_function(free_format))
        .x_scale(free_scale)
    )
    free_child = Canvas.grid(1, 1).panel(0, 0, free_plot)

    parent = Canvas.grid(1, 2).size(640, 360)
    assert parent.subgrid(0, 0, child, column_span=2) is parent
    assert parent.panel(
        free_child, rect=LayoutRect.fraction(0.55, 0.55, 0.35, 0.35), name="inset",
    ) is parent

    # Insertion captures a snapshot with no live alias to the child or grandchild.
    child.title("Mutated Child")
    grandchild.title("Mutated Grandchild")
    svg = parent.encode("svg", preserve_text=True).decode()
    assert "Mutated Child" not in svg and "Mutated Grandchild" not in svg
    assert calls

    # Self-nesting snapshots the pre-insertion state without borrow conflicts.
    self_nest = Canvas.grid(1, 1).panel(0, 0, Text("seed"))
    assert self_nest.panel(0, 0, self_nest, overwrite=True) is self_nest
    self_nest.preflight()

    copied = parent.copy()
    del (
        leaf_plot, grandchild, child, free_plot, free_child,
        fmt, active_scale, stale_scale, free_scale, free_format,
    )
    gc.collect()
    assert fmt_ref() is not None and free_fmt_ref() is not None
    assert active_ref() is not None and stale_ref() is not None and free_scale_ref() is not None

    out = parent.render()
    written = parent.write_to(BytesIO(), "svg")

    # Overwriting a covered cell of the spanning subgrid releases its roots while free roots survive.
    parent.panel(0, 1, Text("replaced"), overwrite=True)
    gc.collect()
    assert free_fmt_ref() is not None and free_scale_ref() is not None
    assert fmt_ref() is not None and active_ref() is not None and stale_ref() is not None
    copied.render()

    del parent, copied
    gc.collect()
    assert fmt_ref() is None and free_fmt_ref() is None
    assert stale_ref() is None
    assert active_ref() is not None and free_scale_ref() is not None

    del out
    gc.collect()
    assert active_ref() is not None and free_scale_ref() is not None
    del written
    gc.collect()
    assert active_ref() is None and free_scale_ref() is None

    # Reentrancy, cleared child, dispatch errors and native unsupported boundaries stay atomic.
    guard = Canvas.grid(2, 2).panel(0, 1, Text("anchor"))
    valid = Canvas.grid(1, 1).panel(0, 0, Text("inner"))

    class ReentrantSpan:
        def __index__(self):
            guard.panel(1, 1, Text("inner_edit"))
            return 1

    with pytest.raises(RuntimeError, match="stale"):
        guard.subgrid(0, 0, valid, row_span=ReentrantSpan())
    assert [(s.row, s.column) for s in guard.slots()] == [(0, 1), (1, 1)]

    free_guard = Canvas.free().panel(Text("seed"), rect=(0.0, 0.0, 0.5, 0.5), name="hero")
    inner_rect = LayoutRect.pixels(12.0, 16.0, 120.0, 80.0)

    class ReentrantCoord:
        def __float__(self):
            free_guard.set_rect("hero", inner_rect)
            return 0.1

    with pytest.raises(RuntimeError, match="stale"):
        free_guard.panel(valid, rect=(ReentrantCoord(), 0.1, 0.5, 0.5), name="second")
    assert free_guard.get_rect("hero") == inner_rect
    assert [panel.name for panel in free_guard.free_panels()] == ["hero"]

    dead = Canvas.grid(1, 1)
    _clear_gc_object(dead._owner)
    with pytest.raises(RuntimeError, match="cleared"):
        guard.subgrid(0, 0, dead)
    with pytest.raises(TypeError):
        guard.subgrid(0, 0, scatter(x=[0.0, 1.0], y=[0.0, 1.0]))
    with pytest.raises(TypeError):
        guard.panel(0, 0, valid, fit="contain")
    with pytest.raises(TypeError):
        free_guard.panel(valid, rect=(0.0, 0.0, 0.5, 0.5), width=50.0)

    for unsupported in (
        Canvas.grid(1, 1).column_header(0, 1, "Header"),
        Canvas.grid(1, 1).legend_policy("shared"),
        Canvas.grid(1, 1).panel(
            0, 0,
            scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(GridLines.major(Axis.bottom(window=(0.0, 1.0)))),
        ),
    ):
        with pytest.raises(DataError):
            guard.subgrid(0, 0, unsupported)
    assert [(s.row, s.column) for s in guard.slots()] == [(0, 1), (1, 1)]

    guard.subgrid(0, 0, valid)
    for scope in ("full", "style", "layout"):
        with pytest.raises(DataError):
            guard.get_recipe(scope=scope)
    with pytest.raises(DataError):
        guard.elements(panel=PanelPath.root().panel(0, 0).panel(0, 0))


def test_nested_canvas_full_panel_paths_text_metrics_picking_and_projection():
    left_scale, left_scale_ref = _custom_scale()
    left_plot = (
        scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .x_scale(left_scale)
        .title("Left Same")
    )
    right_plot = (
        scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .title("Right Same")
    )
    inset_plot = (
        scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .title("Inset Same")
    )

    left_child = (
        Canvas.grid(2, 1)
        .panel(0, 0, left_plot)
        .name_panel(0, 0, "same")
        .panel(1, 0, TextPanel("Note", "Left body"))
        .name_panel(1, 0, "note")
    )
    right_child = Canvas.grid(1, 1).panel(0, 0, right_plot).name_panel(0, 0, "same")
    inset_child = Canvas.grid(1, 1).panel(0, 0, inset_plot).name_panel(0, 0, "same")

    parent = (
        Canvas.grid(1, 2)
        .size(840, 560)
        .reserve(0, 0, min_width=120.0, min_height=120.0)
        .name_panel(0, 0, "left")
        .panel("left", left_child)
    )
    assert parent.panel("left", plot=left_child, overwrite=True) is parent
    assert parent.subgrid(0, 1, right_child).name_panel(0, 1, "right") is parent
    assert parent.panel(
        inset_child, rect=LayoutRect.fraction(0.52, 0.45, 0.44, 0.5), name="inset",
    ) is parent

    frame = parent.render_for_picking()
    out = frame.output
    report = out.layout_report()
    del parent, left_child, right_child, inset_child, left_plot, right_plot, inset_plot, left_scale
    gc.collect()
    assert left_scale_ref() is not None

    left_same = PanelPath.root().panel("left").panel("same")
    right_same = PanelPath.root().panel("right").panel("same")
    inset_same = PanelPath.root().panel("inset").panel("same")
    left_note = PanelPath.root().panel("left").panel("note")

    left_rect = report.rect(RectRef.panel(left_same))
    right_rect = report.rect(RectRef.panel(right_same))
    inset_rect = report.rect(RectRef.panel(inset_same))
    assert left_rect == report.rect(RectRef.panel(PanelPath.root().panel(0, 0).panel(0, 0)))
    assert left_rect.left + left_rect.width <= right_rect.left + 1e-6
    assert inset_rect != left_rect and inset_rect != right_rect

    left_title = out.text_metrics(TextTarget.title(), panel=left_same)
    right_title = out.text_metrics(TextTarget.title(), panel=right_same)
    note_body = out.text_metrics(TextTarget.text_panel_body(), panel=left_note)
    assert left_title.page_ink_bounds is not None
    assert right_title.page_ink_bounds is not None
    assert note_body.page_ink_bounds is not None
    assert left_title.page_ink_bounds.left < right_title.page_ink_bounds.left
    assert note_body.page_ink_bounds.top >= left_rect.top + left_rect.height - 1e-6

    pt_left = frame.project(1.0, 1.0, panel=left_same)
    pt_right = frame.project(1.0, 1.0, panel=right_same)
    pt_inset = frame.project(1.0, 1.0, panel=inset_same)
    assert pt_left is not None and pt_right is not None and pt_inset is not None
    for pt, rect in ((pt_left, left_rect), (pt_right, right_rect), (pt_inset, inset_rect)):
        assert rect.left <= pt[0] <= rect.left + rect.width
        assert rect.top <= pt[1] <= rect.top + rect.height
    assert pt_left[0] < pt_right[0]

    inv = frame.unproject(pt_left[0], pt_left[1], panel=left_same)
    assert inv.kind == "unique" and inv.point is not None
    assert inv.point[0] == pytest.approx(1.0, abs=1e-3)
    assert inv.point[1] == pytest.approx(1.0, abs=1e-3)

    hits = frame.hit_test(pt_left[0], pt_left[1], radius=12.0)
    canonical_leaf = PanelPath.root().panel(0, 0).panel(0, 0)
    assert any(hit.panel == canonical_leaf for hit in hits)
    assert not any(hit.panel == PanelPath.root().panel(0, 0) for hit in hits)

    del frame, out, report
    gc.collect()
    assert left_scale_ref() is None
