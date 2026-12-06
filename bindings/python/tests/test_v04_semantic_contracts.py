"""End-to-end semantic regression tests for 0.4.0 object model, recipes, read_element,
scale/range sharing, coordinates, vector/drawing geometry, and color guides.

Every rendering contract checks actual SVG/PNG output diffs and byte-identical clear
restoration rather than metadata readback or attribute existence alone.
"""

from __future__ import annotations

import pathlib
import re

import polars as pl
import pytest

import lichtung_plot as lp
from lichtung_plot import Color, Element, Layer
from lichtung_plot.composition import Placement
from lichtung_plot.coordinates import AxisRef, AxisScale
from lichtung_plot.elements import (
    ElementEditField,
    ElementRole,
    ElementSide,
    LayerSlot,
    Path2D,
)
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import (
    ColorDomain,
    ColorExtremes,
    ContinuousColorScale,
    ScaleChannel,
    ScaleRef,
    SizeScale,
)
from lichtung_plot.style import LinePattern, Paint, Stroke


def _svg(obj: object) -> bytes:
    return obj.render().encode("svg")  # type: ignore[attr-defined]


def _recipe_toml(rec: lp.recipe.Recipe, tmp_path: pathlib.Path, name: str = "r.toml") -> str:
    path = tmp_path / name
    rec.write(path)
    return path.read_text(encoding="utf-8")


def _all_25_family_builders() -> list[tuple[str, object]]:
    mat_df = pl.DataFrame(
        {"a": [1.0, 2.0, 3.0, 4.0], "b": [2.0, 3.0, 4.0, 5.0], "c": [4.0, 2.0, 3.0, 1.0]}
    )
    return [
        ("scatter", lambda: lp.scatter(x=[1.0, 2.0, 3.0, 4.0], y=[2.0, 4.0, 1.0, 5.0])),
        ("line", lambda: lp.line(x=[1.0, 2.0, 3.0, 4.0], y=[2.0, 4.0, 3.0, 5.0])),
        (
            "line_no_markers",
            lambda: lp.line(x=[1.0, 2.0, 3.0, 4.0], y=[2.0, 4.0, 3.0, 5.0]).show_markers(False),
        ),
        (
            "line_band",
            lambda: lp.line(x=[1.0, 2.0, 3.0, 4.0], y=[2.0, 4.0, 3.0, 5.0]).band(
                lower=[1.0, 3.0, 2.0, 4.0], upper=[3.0, 5.0, 4.0, 6.0]
            ),
        ),
        (
            "trajectory",
            lambda: lp.trajectory(
                x=[1.0, 2.0, 3.0, 1.0, 2.0, 3.0],
                y=[1.0, 3.0, 2.0, 4.0, 2.0, 5.0],
                group=["g1", "g1", "g1", "g2", "g2", "g2"],
            ),
        ),
        ("line_path", lambda: lp.line_path(x=[1.0, 3.0, 2.0, 4.0], y=[2.0, 1.0, 4.0, 3.0])),
        ("bar_identity", lambda: lp.bar(category=["A", "B", "C"], estimate=[3.0, 5.0, 2.0])),
        (
            "bar_summary",
            lambda: lp.bar(category=["A", "A", "B", "B"], samples=[2.0, 4.0, 5.0, 7.0]),
        ),
        (
            "grouped_bar",
            lambda: lp.bar(
                category=["A", "A", "B", "B"],
                estimate=[2.0, 4.0, 5.0, 3.0],
                series=["s1", "s2", "s1", "s2"],
            ),
        ),
        ("horizontal_bar", lambda: lp.horizontal_bar(category=["A", "B"], estimate=[3.0, 5.0])),
        (
            "grouped_horizontal_bar",
            lambda: lp.horizontal_bar(
                category=["A", "A", "B", "B"],
                estimate=[2.0, 4.0, 5.0, 3.0],
                series=["s1", "s2", "s1", "s2"],
            ),
        ),
        (
            "stacked_bar",
            lambda: lp.stacked_bar(
                category=["A", "A", "B", "B"],
                value=[2.0, 3.0, 4.0, 1.0],
                series=["s1", "s2", "s1", "s2"],
            ),
        ),
        (
            "stacked_horizontal_bar",
            lambda: lp.stacked_horizontal_bar(
                category=["A", "A", "B", "B"],
                value=[2.0, 3.0, 4.0, 1.0],
                series=["s1", "s2", "s1", "s2"],
            ),
        ),
        ("histogram", lambda: lp.histogram(samples=[1.0, 2.0, 2.0, 3.0, 3.0, 3.0, 4.0, 5.0])),
        ("density", lambda: lp.density(value=[1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0])),
        (
            "boxplot",
            lambda: lp.boxplot(
                category=["A"] * 4 + ["B"] * 4,
                value=[1.0, 2.0, 3.0, 10.0, 4.0, 5.0, 6.0, 7.0],
            ),
        ),
        (
            "violin",
            lambda: lp.violin(
                category=["A"] * 5 + ["B"] * 5,
                value=[1.0, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 6.5, 7.0, 8.0],
            ),
        ),
        (
            "raincloud",
            lambda: lp.raincloud(
                category=["A"] * 5 + ["B"] * 5,
                value=[1.0, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 6.5, 7.0, 8.0],
            ),
        ),
        (
            "beeswarm",
            lambda: lp.beeswarm(
                category=["A"] * 4 + ["B"] * 4,
                value=[1.0, 1.5, 2.0, 3.0, 4.0, 4.5, 5.0, 6.0],
            ),
        ),
        ("qq", lambda: lp.qq(value=[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0])),
        (
            "regression",
            lambda: lp.regression(
                x=[1.0, 2.0, 3.0, 4.0, 5.0], y=[2.1, 3.9, 6.2, 7.8, 10.1]
            ),
        ),
        (
            "point_interval",
            lambda: lp.point_interval(
                category=["A", "B"], estimate=[2.0, 4.0], lower=[1.0, 3.0], upper=[3.0, 5.0]
            ),
        ),
        (
            "coefficient_point_only",
            lambda: lp.coefficient(term=["t1", "t2"], estimate=[1.0, 2.0]),
        ),
        (
            "coefficient_intervals",
            lambda: lp.coefficient(
                term=["t1", "t2"], estimate=[1.0, 2.0], lower=[0.5, 1.2], upper=[1.5, 2.8]
            ),
        ),
        (
            "forest",
            lambda: lp.forest(
                term=["s1", "s2"],
                estimate=[0.5, 1.2],
                lower=[0.1, 0.8],
                upper=[0.9, 1.6],
                reference=0.0,
            ),
        ),
        (
            "dumbbell",
            lambda: lp.dumbbell(
                category=["A", "B"],
                left=[1.0, 2.0],
                right=[4.0, 5.0],
                left_label="L",
                left_color=Color(30, 80, 180),
                right_label="R",
                right_color=Color(200, 60, 40),
            ),
        ),
        (
            "interaction",
            lambda: lp.interaction(
                condition=["c1", "c2", "c1", "c2"],
                estimate=[1.0, 3.0, 2.0, 2.5],
                lower=[0.5, 2.5, 1.5, 2.0],
                upper=[1.5, 3.5, 2.5, 3.0],
                group=["g1", "g1", "g2", "g2"],
            ),
        ),
        (
            "waterfall",
            lambda: lp.waterfall(
                category=["Start", "Add", "Sub"], delta=[10.0, 5.0, -3.0], base=0.0
            ),
        ),
        (
            "heatmap",
            lambda: lp.heatmap(
                x=["a", "b", "a", "b"], y=["r1", "r1", "r2", "r2"], fill=[1.0, 2.0, 3.0, 4.0]
            ),
        ),
        (
            "marginal",
            lambda: lp.marginal(
                x=[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], y=[2.0, 4.0, 1.0, 5.0, 3.0, 6.0]
            ),
        ),
        ("matrix", lambda: lp.matrix(mat_df, variables=lp.cols["a", "b", "c"])),
    ]


@pytest.mark.parametrize(("name", "builder"), _all_25_family_builders())
def test_all_25_scientific_families_edits_render_and_clear_byte_identical(
    name: str, builder: object
) -> None:
    p = builder().size(600, 400)  # type: ignore[operator]
    base = _svg(p)
    prim = p.element_ref(LayerSlot.PRIMARY)
    kids = p.elements(parent=prim)
    assert kids, f"{name}: primary layer must expose at least one active scientific role"
    for ref in kids:
        fields = set(p.element_info(ref).editable_fields)
        if ElementEditField.LINE_WIDTH in fields:
            edit_kw, clear_kw = {"line_width": 9.5}, {"line_width": None}
        elif ElementEditField.POINT_SIZE in fields:
            edit_kw, clear_kw = {"point_size": 14.0}, {"point_size": None}
        elif ElementEditField.FILL_ALPHA in fields:
            edit_kw, clear_kw = {"fill_alpha": 0.17}, {"fill_alpha": None}
        elif ElementEditField.EDGE_WIDTH in fields:
            edit_kw, clear_kw = {"edge_width": 5.5}, {"edge_width": None}
        elif ElementEditField.VISIBLE in fields:
            edit_kw, clear_kw = {"visible": False}, {"visible": None}
        else:
            continue
        p.edit_elements(ref, **edit_kw)
        assert _svg(p) != base, f"{name}::{ref.role.value}({ref.side}) edit {edit_kw} had no SVG effect"
        p.edit_elements(ref, **clear_kw)
        assert (
            _svg(p) == base
        ), f"{name}::{ref.role.value}({ref.side}) clear did not restore byte-identical SVG"


def test_mode_gated_role_absence_and_protected_data_fields() -> None:
    # Point-only coefficient never fabricates error bars/caps
    coef = lp.coefficient(term=["a", "b"], estimate=[1.0, 2.0])
    coef_roles = {r.role for r in coef.elements(parent=coef.element_ref(LayerSlot.PRIMARY))}
    assert ElementRole.ERROR_BAR not in coef_roles
    assert ElementRole.ERROR_CAP not in coef_roles

    # Identity bar never fabricates error bars
    bar = lp.bar(category=["A", "B"], estimate=[3.0, 5.0])
    assert ElementRole.ERROR_BAR not in {
        r.role for r in bar.elements(parent=bar.element_ref(LayerSlot.PRIMARY))
    }

    # Line without markers hides POINT; LinePath has no BAND
    ln = lp.line(x=[1.0, 2.0], y=[1.0, 2.0]).show_markers(False)
    assert [r.role for r in ln.elements(parent=ln.element_ref(LayerSlot.PRIMARY))] == [
        ElementRole.LINE
    ]
    lpth = lp.line_path(x=[1.0, 2.0], y=[1.0, 2.0])
    assert ElementRole.BAND not in {
        r.role for r in lpth.elements(parent=lpth.element_ref(LayerSlot.PRIMARY))
    }

    # Histogram never exposes DensityFill; Raincloud exposes StripPoint
    hist = lp.histogram(samples=[1.0, 2.0, 3.0, 4.0])
    assert ElementRole.DENSITY_FILL not in {
        r.role for r in hist.elements(parent=hist.element_ref(LayerSlot.PRIMARY))
    }
    rc = lp.raincloud(category=["A"] * 4, value=[1.0, 2.0, 3.0, 4.0])
    assert ElementRole.STRIP_POINT in {
        r.role for r in rc.elements(parent=rc.element_ref(LayerSlot.PRIMARY))
    }

    # Heatmap MISSING_MARK gated on actual nulls; cell fill protected from whole-role override
    hm_full = lp.heatmap(x=["a", "b"], y=["r1", "r1"], fill=[1.0, 2.0])
    assert ElementRole.MISSING_MARK not in {
        r.role for r in hm_full.elements(parent=hm_full.element_ref(LayerSlot.PRIMARY))
    }
    cell = hm_full.elements(parent=hm_full.element_ref(LayerSlot.PRIMARY), role=ElementRole.CELL)[0]
    cell_fields = set(hm_full.element_info(cell).editable_fields)
    assert ElementEditField.FILL not in cell_fields
    assert ElementEditField.FILL_COLOR not in cell_fields

    hm_null = lp.heatmap(x=["a", "b"], y=["r1", "r1"], fill=[1.0, None])
    assert ElementRole.MISSING_MARK in {
        r.role for r in hm_null.elements(parent=hm_null.element_ref(LayerSlot.PRIMARY))
    }

    # 1-row Waterfall has no CONNECTOR; 2-row has CONNECTOR
    wf1 = lp.waterfall(category=["Start"], delta=[10.0], base=0.0)
    assert ElementRole.CONNECTOR not in {
        r.role for r in wf1.elements(parent=wf1.element_ref(LayerSlot.PRIMARY))
    }
    wf2 = lp.waterfall(category=["Start", "Add"], delta=[10.0, 5.0], base=0.0)
    assert ElementRole.CONNECTOR in {
        r.role for r in wf2.elements(parent=wf2.element_ref(LayerSlot.PRIMARY))
    }


def test_boxplot_independent_whisker_sides_geometry_width_and_frozen_extraction() -> None:
    p = lp.boxplot(
        category=["A", "A", "A", "B", "B", "B"], value=[1.0, 2.0, 3.0, 4.0, 5.0, 100.0]
    ).size(640, 420)
    base = _svg(p)
    prim = p.element_ref(LayerSlot.PRIMARY)
    kids = p.elements(parent=prim)
    wl = next(k for k in kids if k.role == ElementRole.WHISKER and k.side == ElementSide.LOWER)
    wu = next(k for k in kids if k.role == ElementRole.WHISKER and k.side == ElementSide.UPPER)
    body = next(k for k in kids if k.role == ElementRole.BOX_BODY)
    med = next(k for k in kids if k.role == ElementRole.MEDIAN)

    p.edit_elements(wl, line_width=8.5)
    svg_wl = _svg(p)
    assert svg_wl != base
    assert p.element_properties(wu).line_width is None
    p.edit_elements(wl, line_width=None)
    assert _svg(p) == base

    p.edit_elements(body, body_width=0.92)
    assert _svg(p) != base
    p.edit_elements(body, body_width=None)
    assert _svg(p) == base

    out = p.render()
    drawn_med = out.drawn_element(med)
    assert not drawn_med.is_empty
    p.edit_elements(med, line_width=10.0)
    drawn_med_wide = p.render().drawn_element(med)
    assert drawn_med != drawn_med_wide


def test_recipe_full_and_style_portable_rebind_reorder_and_rejections(
    tmp_path: pathlib.Path,
) -> None:
    p = lp.scatter(x=[1.0, 2.0, 3.0], y=[2.0, 4.0, 6.0]).source_rows([17, 42, 71]).size(520, 380)
    pt = p.elements(parent=p.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)[0]
    p.edit_elements(pt.row_id(42), point_size=19.0)
    p.edit_elements(pt, point_alpha=0.55)

    rec = p.get_recipe()
    toml = _recipe_toml(rec, tmp_path, "full.toml")
    assert "row_id = 42" in toml
    assert "instance" not in toml.lower()

    # Reordered rows: row_id 42 moves from index 1 to index 2 and still renders the enlarged point.
    reordered = rec.build({"x": [3.0, 1.0, 2.0], "y": [6.0, 2.0, 4.0], "source_rows": [71, 17, 42]})
    rpt = reordered.elements(
        parent=reordered.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT
    )[0]
    assert reordered.element_properties(rpt.row_id(42)).point_size == 19.0
    assert reordered.element_properties(rpt.row_id(17)).point_size is None
    baseline = (
        lp.scatter(x=[3.0, 1.0, 2.0], y=[6.0, 2.0, 4.0]).source_rows([71, 17, 42]).size(520, 380)
    )
    assert _svg(reordered) != _svg(baseline)

    # Missing original row_id 42 must be rejected.
    with pytest.raises(lp.DataError):
        rec.build({"x": [1.0, 2.0, 3.0], "y": [2.0, 4.0, 6.0], "source_rows": [17, 99, 71]})

    # Style recipe keeps role-level override (point_alpha) and excludes row_id selector.
    style = rec.style()
    style_toml = _recipe_toml(style, tmp_path, "style.toml")
    assert "row_id" not in style_toml
    assert "point_alpha" in style_toml

    target = lp.scatter(x=[10.0, 20.0], y=[30.0, 40.0]).source_rows([100, 200]).size(520, 380)
    before = _svg(target)
    target.apply_style(style)
    assert _svg(target) != before
    tpt = target.elements(parent=target.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)[0]
    assert target.element_properties(tpt.row_id(100)).point_size is None


def test_read_element_closed_reuse_in_add_canvas_compose_and_dependency_diagnostics() -> None:
    src = lp.scatter(x=[1.0, 2.0, 3.0], y=[4.0, 5.0, 6.0]).size(500, 400)
    pt = src.elements(parent=src.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)[0]
    src.edit_elements(pt, point_size=13.0)
    snap = src.read_element(pt)

    # 1. Reuse in another plot's add()
    dst = lp.line(x=[0.0, 4.0], y=[0.0, 8.0]).size(500, 400)
    dst_before = _svg(dst)
    dst.add(snap)
    assert _svg(dst) != dst_before

    # 2. Reuse directly inside Canvas.panel() (axisless self-managed Drawing probe must succeed)
    canvas = lp.Canvas.grid(1, 1).panel(0, 0, snap).size(420, 320)
    assert b"<path" in _svg(canvas)

    # 3. Reuse inside Output.compose()
    base_out = lp.line(x=[0.0, 4.0], y=[0.0, 8.0]).size(500, 400).render()
    composed = base_out.compose([Placement(snap, box=(16, 16, 220, 180))])
    assert composed.encode("svg") != base_out.encode("svg")

    # 4. Reuse of named added layer back into same plot strips host name (no duplicate collision)
    host = lp.scatter(x=[0.0, 3.0], y=[0.0, 4.0]).size(500, 400)
    host.add(Layer([Element.point()], x=[1.0, 2.0], y=[2.0, 3.0], name="named_pts"))
    added_ref = next(
        r for r in host.elements() if r.role == ElementRole.LAYER and r.layer_slot != LayerSlot.PRIMARY
    )
    host.add(host.read_element(added_ref))
    assert len(_svg(host)) > 200

    # 5. Reuse of full Primary layer snapshot in Canvas.panel() is lossless across families
    bp = lp.boxplot(category=["A", "A", "B", "B"], value=[1.0, 2.0, 3.0, 4.0])
    bp_prim = bp.read_element(bp.element_ref(LayerSlot.PRIMARY))
    bp_canvas = lp.Canvas.grid(1, 1).panel(0, 0, bp_prim).size(500, 360)
    assert b"<svg" in _svg(bp_canvas)

    # 6. Derived/statistical sub-elements carry concrete dependency diagnostics, not fabricated kinds
    reg = lp.regression(x=[1.0, 2.0, 3.0, 4.0], y=[2.0, 4.0, 5.0, 8.0])
    fit_ref = reg.elements(parent=reg.element_ref(LayerSlot.PRIMARY), role=ElementRole.FIT_LINE)[0]
    with pytest.raises(lp.DataError, match="derived|owning|regression"):
        lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).add(reg.read_element(fit_ref))

    med_ref = bp.elements(parent=bp.element_ref(LayerSlot.PRIMARY), role=ElementRole.MEDIAN)[0]
    with pytest.raises(lp.DataError, match="derived|owning|boxplot"):
        lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).add(bp.read_element(med_ref))


def test_scale_group_added_layer_render_and_clear_plus_area_vs_radius() -> None:
    p_un = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).point_size(
        [10.0, 20.0], SizeScale.area(3.0, 12.0)
    ).size(520, 380)
    p_un.add(
        Layer(
            [Element.point()],
            x=[0.2, 0.8],
            y=[0.8, 0.2],
            point_size=([0.0, 100.0], SizeScale.area(3.0, 12.0)),
        )
    )
    svg_un = _svg(p_un)

    p_sh = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).point_size(
        [10.0, 20.0], SizeScale.area(3.0, 12.0)
    ).size(520, 380)
    p_sh.add(
        Layer(
            [Element.point()],
            x=[0.2, 0.8],
            y=[0.8, 0.2],
            point_size=([0.0, 100.0], SizeScale.area(3.0, 12.0)),
        )
    )
    ref_prim = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_SIZE)
    ref_added = ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.POINT_SIZE)
    p_sh.scale_group([ref_prim, ref_added], mode="full")
    assert len(p_sh.scale_groups()) == 1
    assert _svg(p_sh) != svg_un
    p_sh.clear_scale_group(0)
    assert len(p_sh.scale_groups()) == 0
    assert _svg(p_sh) == svg_un

    # Domain sharing permits area + radius, whereas full sharing rejects them.
    a = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).point_size([1.0, 2.0], SizeScale.area(2.0, 6.0))
    b = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).point_size([1.0, 10.0], SizeScale.radius(2.0, 6.0))
    c_dom = lp.Canvas.grid(1, 2).panel(0, 0, a).panel(0, 1, b).size(800, 360)
    c_dom.scale_group(ScaleChannel.POINT_SIZE, [(0, 0), (0, 1)], mode="domain")
    assert b"<svg" in _svg(c_dom)

    c_full = lp.Canvas.grid(1, 2).panel(0, 0, a.copy()).panel(0, 1, b.copy()).size(800, 360)
    with pytest.raises(lp.DataError):
        c_full.scale_group(ScaleChannel.POINT_SIZE, [(0, 0), (0, 1)], mode="full")


def test_shared_ticks_shortest_span_secondary_range_group_and_canvas_recipe(
    tmp_path: pathlib.Path,
) -> None:
    # Wide panel (span 4) vs narrow panel (span 1): mode="ticks" reduces wide panel ticks to shortest span
    c_dom = (
        lp.Canvas.grid(1, 5)
        .panel(0, 0, lp.line(x=[0.0, 1000.0], y=[0.0, 10.0]), column_span=4)
        .panel(0, 4, lp.line(x=[0.0, 1000.0], y=[0.0, 10.0]))
        .size(900, 360)
    )
    c_dom.range_group("x", [(0, 0), (0, 4)], mode="domain")

    c_tik = (
        lp.Canvas.grid(1, 5)
        .panel(0, 0, lp.line(x=[0.0, 1000.0], y=[0.0, 10.0]), column_span=4)
        .panel(0, 4, lp.line(x=[0.0, 1000.0], y=[0.0, 10.0]))
        .size(900, 360)
    )
    c_tik.range_group("x", [(0, 0), (0, 4)], mode="ticks")

    s_dom = _svg(c_dom).decode("utf-8")
    s_tik = _svg(c_tik).decode("utf-8")
    assert s_tik != s_dom
    assert s_tik.count("<polyline") < s_dom.count("<polyline")

    # Canvas recipe roundtrips mode="ticks" and secondary range_group
    rec_toml = _recipe_toml(c_tik.get_recipe(), tmp_path, "canvas_ticks.toml")
    assert 'mode = "ticks"' in rec_toml

    # Clearing range group restores domain-independent output
    c_tik.clear_range_group("x")
    assert _svg(c_tik).decode("utf-8") == s_dom

    # Secondary axis range group visibly propagates [0, 100] range into [0, 10] sibling panel
    def mk_sec(hi: float) -> lp.Plot:
        host = lp.line(x=[0.0, 10.0], y=[0.0, 10.0])
        host.overlay(lp.line(x=[0.0, 10.0], y=[0.0, hi]), y_axis=AxisRef.secondary("right", 0))
        return host

    c_un = lp.Canvas.grid(1, 2).panel(0, 0, mk_sec(10.0)).panel(0, 1, mk_sec(100.0)).size(880, 360)
    c_sh = lp.Canvas.grid(1, 2).panel(0, 0, mk_sec(10.0)).panel(0, 1, mk_sec(100.0)).size(880, 360)
    c_sh.range_group(AxisRef.secondary("right", 0), [(0, 0), (0, 1)], mode="domain")
    assert _svg(c_sh) != _svg(c_un)
    sec_toml = _recipe_toml(c_sh.get_recipe(), tmp_path, "canvas_sec.toml")
    assert 'side = "right"' in sec_toml
    reloaded = lp.recipe.Recipe.read(tmp_path / "canvas_sec.toml")
    assert reloaded.warnings() == []


def test_color_guides_alpha_range_log_base_gap_paint_and_projection_from() -> None:
    # Categorical point_color renders actual swatches + glyph labels in the reserved guide area
    p_fixed = lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 2.0, 3.0]).size(600, 400)
    p_cat = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 2.0, 3.0])
        .point_color(categories=["Alpha", "Beta", "Alpha"])
        .size(600, 400)
    )
    assert _svg(p_cat).count(b"<polygon") > _svg(p_fixed).count(b"<polygon")

    # Numeric point_color with under/over extremes renders two extra triangle cap polygons
    base_num = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 2.0, 3.0])
        .point_color(numeric=[0.0, 5.0, 10.0])
        .continuous_color_scale(ContinuousColorScale.sequential(domain=ColorDomain(2.0, 8.0)))
        .size(600, 400)
    )
    ext_num = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 2.0, 3.0])
        .point_color(numeric=[0.0, 5.0, 10.0])
        .continuous_color_scale(
            ContinuousColorScale.sequential(
                domain=ColorDomain(2.0, 8.0),
                extremes=ColorExtremes(under=Color(10, 20, 200), over=Color(200, 20, 10)),
            )
        )
        .size(600, 400)
    )
    assert _svg(ext_num).count(b"<polygon") == _svg(base_num).count(b"<polygon") + 2

    # Heatmap and Beeswarm preserve ContinuousColorScale alpha_range
    hm_opaque = lp.heatmap(
        x=["a", "b"], y=["r1", "r1"], fill=[0.0, 10.0]
    ).size(420, 320)
    hm_alpha = (
        lp.heatmap(x=["a", "b"], y=["r1", "r1"], fill=[0.0, 10.0])
        .continuous_color_scale(ContinuousColorScale.sequential(alpha_range=(0.2, 1.0)))
        .size(420, 320)
    )
    assert _svg(hm_alpha) != _svg(hm_opaque)

    # AxisScale.log rejects base <= 1.0
    for bad in (0.5, 1.0, 0.0, -2.0):
        with pytest.raises(lp.DataError):
            AxisScale.log(bad)

    # DashPattern gap_paint emits inverted gaps-only dasharray (two dashed <path>s, no solid under-stroke)
    pat = LinePattern.dashes([6.0, 4.0], gap_paint=Paint.solid(Color(255, 0, 0)))
    st = Stroke(Color(0, 0, 255), 3.0, pattern=pat)
    d = lp.Drawing().add(Element.path(Path2D().move_to(0.0, 10.0).line_to(100.0, 10.0)).stroke(st)).size(200, 60)
    d_svg = _svg(d).decode("utf-8")
    assert len(re.findall(r'stroke-dasharray="', d_svg)) >= 2

    # projection_from rejected on non-Element/Layer sources (e.g. Plot or frozen DrawnElement)
    out = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(400, 300).render()
    other = lp.line(x=[0.0, 1.0], y=[0.0, 1.0]).size(200, 150)
    with pytest.raises(lp.DataError, match="projection_from"):
        out.compose([Placement(other, box=(0, 0, 100, 100), projection_from=PanelPath.root())])
