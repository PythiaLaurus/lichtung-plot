"""Python-binding object-model checks: element readback/detachment, hex/bool/None
edit extraction, copy-fork identity, atomic batch rollback, move/replace/remove,
and Canvas panel picking.
"""

from __future__ import annotations

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, ElementSelectionKind, LayerSlot
from lichtung_plot.scales import ColorChannel
from lichtung_plot.style import Stroke


def test_scatter_counterexample_readback_and_member_properties():
    p = lp.scatter(x=[1.0, 2.0, 3.0], y=[4.0, 9.0, 16.0]).source_rows([17, 42, 71])
    r = p.element_ref(LayerSlot.PRIMARY)
    assert r.role == ElementRole.LAYER
    children = p.elements(parent=r, role=ElementRole.POINT)
    assert len(children) == 1
    (pt,) = children
    assert pt.role == ElementRole.POINT

    layer = p.read_element(r)
    assert isinstance(layer, lp.Layer)
    point = p.read_element(pt)
    assert isinstance(point, lp.Element)
    assert point.role == ElementRole.POINT
    assert list(point.values(DataRole.Y))[1] == 9.0

    # Member-selected ref MUST fail read_element unless .declaration() is called.
    row42 = pt.row_id(42)
    assert row42.selection is not None
    assert row42.selection.kind == ElementSelectionKind.ROW_ID
    assert row42.selection.row_id == 42
    with pytest.raises(lp.DataError, match="declaration"):
        p.read_element(row42)
    assert isinstance(p.read_element(row42.declaration()), lp.Element)

    from lichtung_plot.units import Unit

    # Whole-declaration mapped numeric channel + vector outline stroke, then per-row override.
    outline = Stroke(lp.Color(0, 0, 0), 2.0)
    p.edit_elements(
        pt,
        point_color=ColorChannel.numeric([20.0, 25.0, 30.0], unit="°C"),
        point_outline=outline,
    )
    pt_props = p.element_properties(pt)
    assert pt_props.point_color is not None
    assert pt_props.point_color.kind == "numeric"
    assert pt_props.point_color.unit == Unit("°C")
    assert isinstance(pt_props.point_outline, Stroke)
    # Unique child owner delegation from PRIMARY root.
    assert p.element_properties(r).point_color is not None
    assert p.element_properties(r).point_color.unit == Unit("°C")

    p.edit_elements(row42, point_color="#FFFFFF", point_outline=False)
    held = p.element_properties(row42)
    assert held.point_color is not None
    assert held.point_color.color == lp.Color(255, 255, 255)
    assert held.point_outline is False

    # Clear local directives on row 42; previously captured `held` stays immutable.
    p.edit_elements(row42, point_color=None, point_outline=None)
    assert held.point_color is not None
    assert held.point_color.color == lp.Color(255, 255, 255)
    assert held.point_outline is False
    cleared = p.element_properties(row42)
    assert cleared.point_color is None
    assert cleared.point_outline is None

    # Disallow mapped channel on member selection.
    with pytest.raises(lp.DataError, match="mapped"):
        p.edit_elements(row42, point_color=ColorChannel.numeric([1.0, 2.0, 3.0]))

    # Re-verify closed env survives after original plot deletion + q.add(point).
    del p
    assert list(point.numeric(DataRole.Y)) == [4.0, 9.0, 16.0]
    q = lp.Drawing().axes(["x", "y"]).add(point)
    assert len(q.elements()) == 1


def test_birth_identity_copy_fork_and_atomic_batch_rollback():
    p = lp.scatter(x=[1.0, 2.0], y=[3.0, 4.0]).source_rows([10, 20])
    r = p.element_ref(LayerSlot.PRIMARY)
    pt = p.element_ref(parent=r, role=ElementRole.POINT)
    q = p.copy()
    # Pre-fork identity survives copy().
    assert q.element_info(r).role == ElementRole.LAYER
    assert q.element_info(pt).role == ElementRole.POINT

    # Post-fork additions get strictly distinct birth identities.
    p.add(lp.Element.rect(0.0, 0.0, 1.0, 1.0), name="box")
    q.add(lp.Element.rect(0.0, 0.0, 1.0, 1.0), name="box")
    p_box = p.element_ref("box")
    q_box = q.element_ref("box")
    assert p_box != q_box
    with pytest.raises(lp.DataError):
        p.element_info(q_box)

    # Atomic conflict rollback: stroke + line_width, duplicate targets, ancestor+descendant overlap.
    p.edit_elements(pt, point_size=5.0)
    with pytest.raises(lp.DataError, match="conflicting"):
        p.edit_elements(
            [], stroke=Stroke(lp.Color(0, 0, 0), 1.0), line_width=2.0
        )
    with pytest.raises(lp.DataError, match="duplicate"):
        p.edit_elements([pt, pt], point_size=9.0)
    with pytest.raises(lp.DataError, match="overlapping"):
        p.edit_elements([r, pt], visible=False)
    with pytest.raises(lp.DataError, match="overlapping"):
        p.edit_elements([pt, pt.row_id(10)], point_size=9.0)
    # Disjoint member selections succeed in one batch.
    p.edit_elements([pt.row_id(10), pt.row_id(20)], point_size=7.0)
    assert p.element_properties(pt).point_size == 5.0
    assert p.element_properties(pt.row_id(10)).point_size == 7.0
    assert p.element_properties(pt.row_id(20)).point_size == 7.0
    # One-shot iterables materialize once; iteration failures stay atomic.
    p.edit_elements((ref for ref in (pt,)), point_size=6.0)
    assert p.element_properties(pt).point_size == 6.0
    failure = TypeError("cannot open target iterator")

    class BrokenTargets:
        def __iter__(self):
            raise failure

    with pytest.raises(TypeError) as caught:
        p.edit_elements(BrokenTargets(), point_size=11.0)
    assert caught.value is failure
    assert p.element_properties(pt).point_size == 6.0
    with pytest.raises(TypeError, match="ElementRef or iterable of ElementRef"):
        p.edit_elements("box", point_size=11.0)
    with pytest.raises(TypeError, match="ElementRef or iterable of ElementRef"):
        p.edit_elements((item for item in ("box",)), point_size=11.0)


def test_replace_move_remove_and_drawing_primary_protection():
    p = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0])
    primary = p.element_ref(LayerSlot.PRIMARY)
    # Exact plot family protects PRIMARY from remove/replace.
    with pytest.raises(lp.DataError, match="into_drawing|as_drawing"):
        p.remove_elements(primary)
    with pytest.raises(lp.DataError, match="into_drawing|as_drawing"):
        p.replace_element(primary, lp.Layer([lp.Element.rect(0.0, 0.0, 1.0, 1.0)]))

    layer_a = lp.Layer([lp.Element.rect(0.0, 0.0, 1.0, 1.0)], name="a")
    layer_b = lp.Layer([lp.Element.rect(1.0, 1.0, 1.0, 1.0)], name="b")
    assert layer_a.get_name == "a" and layer_b.get_name == "b"
    p.add(layer_a)
    p.add(layer_b)
    ra = p.element_ref("a")
    rb = p.element_ref("b")
    assert ra.layer_slot == 0
    assert rb.layer_slot == 1
    child_a = p.element_ref(parent=ra)

    # Reorder preserves monotonic LayerSlot indices.
    p.move_elements(rb, before=primary)
    slots = [ref.layer_slot for ref in p.elements()]
    assert slots == [1, LayerSlot.PRIMARY, 0]
    assert p.element_info(rb).order == 0
    assert p.element_info(primary).order == 1
    assert p.element_info(ra).order == 2

    # Self-anchor / anchor-in-batch rejected.
    with pytest.raises(lp.DataError, match="anchor"):
        p.move_elements([ra, rb], before=rb)

    # Replace invalidates old ref AND old descendant ref while preserving slot & draw order.
    replacement = lp.Layer([lp.Element.point(x=0.5, y=0.5)], name="a2")
    assert replacement.get_name == "a2"
    p.replace_element(ra, replacement)
    with pytest.raises(lp.DataError):
        p.element_info(ra)
    with pytest.raises(lp.DataError):
        p.element_info(child_a)
    ra2 = p.element_ref("a2")
    assert ra2.layer_slot == 0
    assert p.element_info(ra2).order == 2
    read_replacement = p.read_element(ra2)
    assert isinstance(read_replacement, lp.Layer) and read_replacement.get_name == "a2"

    # Cannot remove last child inside authored layer.
    only_child = p.element_ref(parent=ra2)
    with pytest.raises(lp.DataError, match="last element"):
        p.remove_elements(ref for ref in (only_child,))

    # Removing Primary IS allowed after as_drawing().
    d = p.as_drawing()
    d_primary = d.element_ref(LayerSlot.PRIMARY)
    d.remove_elements(d_primary)
    assert [ref.layer_slot for ref in d.elements()] == [1, 0]
