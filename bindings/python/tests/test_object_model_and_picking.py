"""Comprehensive verification of DF16 topic 02: scientific object model,
element references, birth identity, 53-field ElementProperties, atomic batch
editing, structural replace/move/remove, and same-frame PickFrame hit testing.
"""

from __future__ import annotations

import enum
import inspect
import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import DataClip, Transform2D
from lichtung_plot.data import DataRole, GroupKey
from lichtung_plot.elements import (
    ElementAttachment,
    ElementEditField,
    ElementRole,
    ElementSelectionKind,
    ElementSide,
    GeometryKind,
    LayerSlot,
    MemberKey,
    MemberKind,
    Path2D,
    Polygon,
)
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ColorChannel
from lichtung_plot.style import PathEffect, Stroke


def test_fixed_enums_do_not_inherit_str_and_edit_elements_has_no_kwargs():
    for cls in (
        ElementRole,
        ElementSide,
        ElementAttachment,
        GeometryKind,
        ElementSelectionKind,
        MemberKind,
        ElementEditField,
    ):
        assert issubclass(cls, enum.Enum)
        assert not issubclass(cls, str)
    assert len(list(ElementEditField)) == 53
    sig = inspect.signature(lp.Plot.edit_elements)
    for param in sig.parameters.values():
        assert param.kind != inspect.Parameter.VAR_KEYWORD, (
            "edit_elements must enumerate all 53 explicit keyword arguments with zero **kwargs"
        )
    kw_names = {
        name for name, p in sig.parameters.items() if p.kind == inspect.Parameter.KEYWORD_ONLY
    }
    expected_names = {f.value for f in ElementEditField}
    assert kw_names == expected_names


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

    # Whole-declaration mapped numeric channel + vector outline stroke, then per-row override.
    outline = Stroke(lp.Color(0, 0, 0), 2.0)
    p.edit_elements(
        pt,
        point_color=ColorChannel.numeric([20.0, 25.0, 30.0], unit="PSU"),
        point_outline=outline,
    )
    pt_props = p.element_properties(pt)
    assert pt_props.point_color is not None
    assert pt_props.point_color.kind == "numeric"
    assert pt_props.point_color.unit == "PSU"
    assert isinstance(pt_props.point_outline, Stroke)
    # Unique child owner delegation from PRIMARY root.
    assert p.element_properties(r).point_color is not None
    assert p.element_properties(r).point_color.unit == "PSU"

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


def test_boxplot_ambiguity_and_subfield_independence():
    bp = lp.boxplot(category=["A", "A", "A", "B", "B", "B"], value=[1.0, 2.0, 3.0, 4.0, 5.0, 6.0])
    br = bp.element_ref(LayerSlot.PRIMARY)
    roles = [c.role for c in bp.elements(parent=br)]
    assert ElementRole.BOX_BODY in roles
    assert ElementRole.WHISKER in roles
    assert ElementRole.WHISKER_CAP in roles
    assert ElementRole.MEDIAN in roles
    assert ElementRole.RAW_POINT not in roles

    median = bp.element_ref(parent=br, role=ElementRole.MEDIAN)
    bp.edit_elements(median, line_width=2.0)
    mprops = bp.element_properties(median)
    assert mprops.line_width == 2.0
    # Editing line_width MUST NOT fabricate a complete local stroke directive.
    assert mprops.stroke is None

    # Ambiguous multi-owner property on primary boxplot root raises DataError naming owners.
    with pytest.raises(lp.DataError, match="ambiguous"):
        _ = bp.element_properties(br).line_width

    # Inapplicable property raises DataError.
    with pytest.raises(lp.DataError, match="not applicable"):
        _ = mprops.point_color

    # Enabling raw_points exposes RAW_POINT role child.
    bp.raw_overlay("points")
    roles_with_raw = [c.role for c in bp.elements(parent=br)]
    assert ElementRole.RAW_POINT in roles_with_raw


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


def test_replace_move_remove_and_drawing_primary_protection():
    p = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0])
    primary = p.element_ref(LayerSlot.PRIMARY)
    # Exact plot family protects PRIMARY from remove/replace.
    with pytest.raises(lp.DataError, match="into_drawing|as_drawing"):
        p.remove_elements(primary)
    with pytest.raises(lp.DataError, match="into_drawing|as_drawing"):
        p.replace_element(primary, lp.Layer([lp.Element.rect(0.0, 0.0, 1.0, 1.0)]))

    p.add(lp.Layer([lp.Element.rect(0.0, 0.0, 1.0, 1.0)], name="a"))
    p.add(lp.Layer([lp.Element.rect(1.0, 1.0, 1.0, 1.0)], name="b"))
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
    p.replace_element(ra, lp.Layer([lp.Element.point(x=0.5, y=0.5)], name="a2"))
    with pytest.raises(lp.DataError):
        p.element_info(ra)
    with pytest.raises(lp.DataError):
        p.element_info(child_a)
    ra2 = p.element_ref("a2")
    assert ra2.layer_slot == 0
    assert p.element_info(ra2).order == 2

    # Cannot remove last child inside authored layer.
    only_child = p.element_ref(parent=ra2)
    with pytest.raises(lp.DataError, match="last element"):
        p.remove_elements(only_child)

    # Removing Primary IS allowed after as_drawing().
    d = p.as_drawing()
    d_primary = d.element_ref(LayerSlot.PRIMARY)
    d.remove_elements(d_primary)
    assert [ref.layer_slot for ref in d.elements()] == [1, 0]


def test_group_key_single_tuple_and_source_rows_rebind_invalidation():
    gs = GroupKey.single("alpha")
    gt = GroupKey.tuple(["alpha", "beta"])
    assert gs.get_single() == "alpha"
    assert gs.get_tuple() is None
    assert gt.get_single() is None
    assert gt.get_tuple() == ("alpha", "beta")

    mk = MemberKey.cell("row1", "col2").group("g1")
    assert mk.kind == MemberKind.CELL
    assert mk.value == ("row1", "col2")
    assert mk.group_key == GroupKey.single("g1")

    p = lp.scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0]).hue(["A", "B", "A"]).source_rows([1, 2, 3])
    pt = p.element_ref(parent=p.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)
    info = p.element_info(pt)
    assert info.group_keys == (GroupKey.single("A"), GroupKey.single("B"))
    slot1 = pt.row_slot(1)
    id2 = pt.row_id(2)
    id3 = pt.row_id(3)
    p.edit_elements(id2, point_color="#FF0000")
    p.edit_elements(id3, point_color="#00FF00")

    # Rebind source_rows to [3, 1, 2] — row_id(2) stays valid, old row_slot(1) is stale!
    p.source_rows([3, 1, 2])
    assert p.element_properties(id2).point_color is not None
    assert p.element_properties(id2).point_color.color == lp.Color(255, 0, 0)
    with pytest.raises(lp.DataError, match="stale"):
        p.element_properties(slot1)

    # Rebind dropping id=3 prunes its override so it does NOT resurrect when id=3 returns!
    p.source_rows([1, 2, 99])
    p.source_rows([1, 2, 3])
    assert p.element_properties(id3).point_color is None


def test_render_for_picking_exact_hole_hidden_reorder_and_path_effect_dedup():
    # Polygon with a square hole in figure_px space!
    outer = [(10.0, 10.0), (90.0, 10.0), (90.0, 90.0), (10.0, 90.0)]
    hole = [(35.0, 35.0), (65.0, 35.0), (65.0, 65.0), (35.0, 65.0)]
    donut = (
        lp.Element.polygon(Polygon(outer, holes=[hole]))
        .fill(lp.Color(200, 30, 30))
        .stroke(False)
        .transform(Transform2D.figure_px())
    )
    overlay_rect = (
        lp.Element.rect(15.0, 15.0, 20.0, 20.0)
        .fill(lp.Color(30, 30, 200))
        .stroke(False)
        .transform(Transform2D.figure_px())
    )
    d = lp.Drawing().size(120, 120)
    d.add(lp.Layer([donut], name="donut", clip=DataClip.visible()))
    d.add(lp.Layer([overlay_rect], name="front", clip=DataClip.visible()))

    frame = d.render_for_picking()
    # Inside outer ring: opaque front rect completely occludes donut behind it.
    hits_ring = frame.hit_test(20.0, 20.0)
    assert [h.layer_slot for h in hits_ring] == [1]
    # Inside hole: MISS!
    assert frame.hit_test(50.0, 50.0) == ()

    # Reordering changes topmost visible hit (opaque donut now occludes front rect).
    r_front = d.element_ref("front")
    r_donut = d.element_ref("donut")
    d.move_elements(r_front, before=r_donut)
    frame2 = d.render_for_picking()
    hits_reordered = frame2.hit_test(20.0, 20.0)
    assert [h.layer_slot for h in hits_reordered] == [0]

    # Translucent front layer lets both front and behind contributors remain visible.
    d_trans = lp.Drawing().size(120, 120)
    d_trans.add(lp.Layer([donut], name="donut", clip=DataClip.visible()))
    d_trans.add(
        lp.Layer(
            [
                lp.Element.rect(15.0, 15.0, 20.0, 20.0)
                .fill(lp.Color(30, 30, 200, alpha=0.5))
                .stroke(False)
                .transform(Transform2D.figure_px())
            ],
            name="front",
            clip=DataClip.visible(),
        )
    )
    assert [h.layer_slot for h in d_trans.render_for_picking().hit_test(20.0, 20.0)] == [1, 0]

    # Hiding front element removes it from hit testing.
    d.edit_elements(r_front, visible=False)
    frame3 = d.render_for_picking()
    assert [h.layer_slot for h in frame3.hit_test(20.0, 20.0)] == [0]

    # Scatter primary point with shifted shadow PathEffect: hitting shadow maps ONCE to source row!
    shadow = PathEffect.shadow(lp.Color(0, 0, 0, alpha=0.5), offset=(14.0, 0.0))
    sc = (
        lp.scatter(x=[10.0, 20.0], y=[10.0, 20.0])
        .source_rows([101, 202])
        .size(260, 220)
        .x_limits(0.0, 30.0)
        .y_limits(0.0, 30.0)
    )
    pt = sc.element_ref(parent=sc.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)
    sc.edit_elements(pt, point_size=6.0, path_effects=[shadow, PathEffect.normal()])
    sc_frame = sc.render_for_picking()
    proj = sc_frame.project(10.0, 10.0)
    assert proj is not None
    px, py = proj
    # Round-trip unproject matches original data coordinate.
    inv = sc_frame.unproject(px, py)
    assert inv.kind == "unique"
    assert inv.point is not None
    assert inv.point[0] == pytest.approx(10.0, abs=1e-3)
    assert inv.point[1] == pytest.approx(10.0, abs=1e-3)
    # Hitting the core point maps once to row 101.
    core_hits = sc_frame.hit_test(px, py)
    assert len(core_hits) == 1
    assert core_hits[0].source_rows == (101,)
    # Hitting the shifted shadow (+14 px right) ALSO maps ONCE to row 101 (no duplicate pass hit!).
    shadow_hits = sc_frame.hit_test(px + 14.0, py)
    assert len(shadow_hits) == 1
    assert shadow_hits[0].source_rows == (101,)
    assert shadow_hits[0].element is not None
    assert shadow_hits[0].element.reference == pt.row_id(101)

    # Row-level pixel check: override row 101 to pure red (#FF0000) and hide row 202!
    sc.edit_elements(pt.row_id(101), point_color="#FF0000", point_outline=False, path_effects=[])
    sc.edit_elements(pt.row_id(202), visible=False)
    sc_frame2 = sc.render_for_picking()
    p2 = sc_frame2.project(20.0, 20.0)
    assert p2 is not None
    assert sc_frame2.hit_test(p2[0], p2[1]) == ()
    buf = sc_frame2.output.pixels()
    ix, iy = round(px), round(py)
    off = (iy * buf.width + ix) * 4
    raw = buf.view.tobytes()
    rgba = tuple(raw[off : off + 4])
    assert rgba == (255, 0, 0, 255)


def test_canvas_object_model_and_picking():
    s = lp.scatter(x=[1.0, 2.0], y=[2.0, 4.0]).source_rows([7, 8]).x_limits(0.0, 3.0).y_limits(0.0, 5.0)
    c = lp.Canvas.grid(1, 1).size(240, 200).panel(0, 0, s)
    p0 = PanelPath.root().panel(0, 0)
    prim = c.element_ref(LayerSlot.PRIMARY, panel=p0)
    pt = c.element_ref(parent=prim, role=ElementRole.POINT)
    c.edit_elements(pt.row_id(7), point_color="#00AA55", point_size=6.0)
    assert c.element_properties(pt.row_id(7)).point_color is not None
    frame = c.render_for_picking()
    pos = frame.project(1.0, 2.0, panel=p0)
    assert pos is not None
    hits = frame.hit_test(pos[0], pos[1])
    assert len(hits) == 1
    assert hits[0].source_rows == (7,)
    assert hits[0].panel == p0
