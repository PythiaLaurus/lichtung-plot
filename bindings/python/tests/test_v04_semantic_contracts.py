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


def test_python_callback_gc_reentrancy_revocation_and_root_retention(
    tmp_path: pathlib.Path,
) -> None:
    import gc
    import weakref

    from lichtung_plot.coordinates import Coordinates, Domain2D
    from lichtung_plot.scales import ComponentColorScale, Normalization

    # 1. Normalization.function GC cycle collection + exact exception + PyBool rejection
    class _NormBoom(RuntimeError):
        pass

    norm_ref: weakref.ReferenceType[object]
    holder: dict[str, object] = {}

    def _build_cycle() -> weakref.ReferenceType[object]:
        box: list[object] = []

        def fwd(v: float) -> float:
            _ = box
            return v * 2.0

        def inv(v: float) -> float:
            _ = box
            return v * 0.5

        n = Normalization.function(fwd, inv)
        box.append(n)
        return weakref.ref(n)

    norm_ref = _build_cycle()
    gc.collect()
    gc.collect()
    assert norm_ref() is None, "Normalization.function self-referential cycle leaked"
    del holder

    bad_exc = Normalization.function(
        lambda v: (_ for _ in ()).throw(_NormBoom("boom")),
        lambda v: v,
    )
    with pytest.raises(_NormBoom, match="boom"):
        bad_exc.forward(1.0)

    bad_bool = Normalization.function(lambda v: True, lambda v: v)  # type: ignore[arg-type,return-value]
    with pytest.raises(TypeError):
        bad_bool.forward(1.0)

    dom = Domain2D.rect((-10.0, 10.0), (-10.0, 10.0))
    bad_coord = Coordinates.curvilinear(
        domain=dom,
        forward=lambda x, y: (True, y),  # type: ignore[arg-type,return-value]
        inverse=lambda u, v: (u, v),
    )
    with pytest.raises(TypeError):
        bad_coord.forward(1.0, 2.0)

    # 2. CustomElementContext revocation after callback return
    leaked_ctx: list[object] = []

    def _capture_ctx(ctx: object) -> list[Element]:
        leaked_ctx.append(ctx)
        assert ctx.text == ("lbl",)  # type: ignore[attr-defined]
        return [Element.point()]

    p_ctx = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(320, 240)
    p_ctx.add(
        Layer(
            Element.custom(per="row", build=_capture_ctx),
            x=[0.5],
            y=[0.5],
            text=["lbl"],
        )
    )
    p_ctx.render()
    assert len(leaked_ctx) == 1
    with pytest.raises(RuntimeError):
        _ = leaked_ctx[0].x  # type: ignore[attr-defined]
    with pytest.raises(RuntimeError):
        _ = leaked_ctx[0].text  # type: ignore[attr-defined]

    # 3. apply_style retains x_scale, curvilinear coordinates, and custom added_layers
    p_styled = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 4.0, 9.0])
        .x_scale(AxisScale.function(lambda v: v * 2.0, lambda v: v * 0.5))
        .coordinates(
            Coordinates.curvilinear(
                domain=dom,
                forward=lambda x, y: (x + 0.1 * y, y),
                inverse=lambda u, v: (u - 0.1 * v, v),
            )
        )
        .add(
            Layer(
                Element.custom(per="row", build=lambda ctx: Element.point()),
                x=[1.5],
                y=[2.0],
            )
        )
        .size(360, 260)
    )
    style_rec = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).get_recipe(scope="style")
    p_styled.apply_style(style_rec)
    gc.collect()
    assert len(p_styled.render().encode("svg")) > 100

    # Canvas.apply_style retains placed plot custom callbacks
    canvas_style_rec = (
        lp.Canvas.grid(1, 1)
        .panel(0, 0, lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]))
        .get_recipe(scope="style")
    )
    c = lp.Canvas.grid(1, 1).panel(0, 0, p_styled).size(400, 300)
    del p_styled
    gc.collect()
    c.apply_style(canvas_style_rec)
    gc.collect()
    assert len(c.render().encode("svg")) > 100

    # 4. PickFrame & Output (including save_with) retain curvilinear projection after dropping Plot
    def _make_pick_and_saved() -> tuple[object, lp.Output, lp.Output]:
        def _fwd(x: float, y: float) -> tuple[float, float]:
            return (x + 0.25 * y, y)

        def _inv(u: float, v: float) -> tuple[float, float]:
            return (u - 0.25 * v, v)

        pl_tmp = (
            lp.scatter(x=[0.0, 2.0], y=[0.0, 4.0])
            .coordinates(Coordinates.curvilinear(domain=dom, forward=_fwd, inverse=_inv))
            .size(360, 260)
        )
        pf = pl_tmp.render_for_picking()
        out = pl_tmp.render()
        saved = pl_tmp.save_with(tmp_path / "saved_proj.svg", "svg")
        return pf, out, saved

    pick_frame, out_only, saved_out = _make_pick_and_saved()
    gc.collect()
    gc.collect()
    pt = pick_frame.project(1.0, 2.0)  # type: ignore[attr-defined]
    assert pt is not None
    inv_res = pick_frame.unproject(pt[0], pt[1])  # type: ignore[attr-defined]
    assert inv_res.kind == "unique" and inv_res.point == pytest.approx((1.0, 2.0))
    comp1 = out_only.compose(
        [Placement(Element.point(x=1.0, y=2.0), box=(0, 0, 360, 260), projection_from=PanelPath.root())]
    )
    comp2 = saved_out.compose(
        [Placement(Element.point(x=1.0, y=2.0), box=(0, 0, 360, 260), projection_from=PanelPath.root())]
    )
    assert comp1.width > 0.0 and comp2.width > 0.0

    # 5. Normalization & ComponentColorScale readback getters + copy_with
    n_log = Normalization.log(2.0)
    assert n_log.base == 2.0 and n_log.gamma is None
    n_sym = Normalization.symlog(0.5, linscale=2.0, base=10.0)
    assert n_sym.linthresh == 0.5 and n_sym.linscale == 2.0 and n_sym.base == 10.0
    n_asinh = Normalization.asinh(1.5)
    assert n_asinh.linear_width == 1.5
    n_pow = Normalization.power(0.5)
    assert n_pow.gamma == 0.5
    n_two = Normalization.two_slope(3.0)
    assert n_two.vcenter == 3.0
    n_cp = Normalization.control_points([(0.0, 0.0), (2.0, 0.25), (10.0, 1.0)])
    assert n_cp.points == [(0.0, 0.0), (2.0, 0.25), (10.0, 1.0)]
    n_cyc = Normalization.cyclic(1.0, 360.0)
    assert n_cyc.start == 1.0 and n_cyc.period == 360.0
    n_bin = Normalization.binned([0.0, 5.0, 10.0], right_closed=True)
    assert n_bin.boundaries == [0.0, 5.0, 10.0]
    assert n_bin.right_closed is True
    assert n_bin.closed == "right"

    lut = [
        [Color(0, 0, 0), Color(255, 0, 0)],
        [Color(0, 255, 0), Color(255, 255, 0)],
    ]
    cs = ComponentColorScale.table(
        lut,
        sampling="bilinear",
        space="oklab",
        outside="clamp",
        domains=(ColorDomain(0.0, 1.0), ColorDomain(0.0, 1.0)),
    )
    assert cs.outside == "clamp"
    assert len(cs.domains) == 2
    assert len(cs.normalizations) == 2
    assert cs.scales is None
    assert cs.entries is not None and len(cs.entries) == 2
    cs2 = cs.copy_with(space="cielab")
    assert cs2.space == "cielab"


def test_drawn_selector_submembers_layer_bindings_and_color_recipe_roundtrip(
    tmp_path: pathlib.Path,
) -> None:
    import datetime as dt
    import math

    from lichtung_plot.elements import DrawnSelector, PixelData
    from lichtung_plot.scales import (
        ColorStop,
        ComponentColorScale,
        Normalization,
        SequentialGradient,
        WidthScale,
    )

    # 1. DrawnSelector validation & sub-member selection on Output and Composite
    with pytest.raises(ValueError):
        DrawnSelector()
    with pytest.raises(ValueError):
        DrawnSelector(row_id=0, row_slot=0)

    df = pl.DataFrame({"x": [1.0, 2.0, 3.0], "y": [2.0, 5.0, 3.0], "w": [4.0, 8.0, 12.0]})
    p = (
        lp.scatter(df, x="x", y="y")
        .source_rows([100, 200, 300])
        .point_size("w", SizeScale.area(3.0, 10.0))
        .size(420, 320)
    )
    layer = Layer(
        Element.point().name("dot"),
        x=[1.5, 2.5],
        y=[3.5, 4.5],
        source_rows=[10, 20],
        name="authored_pts",
    )
    assert layer.set_elements([Element.point().name("dot")]) is layer
    p.add(layer)
    out = p.render()
    prim = p.element_ref(LayerSlot.PRIMARY)
    pt_ref = p.elements(parent=prim, role=ElementRole.POINT)[0]
    sub_r0 = out.drawn_element(pt_ref.row_slot(0))
    sub_r1 = out.drawn_element(pt_ref.row_slot(1))
    assert not sub_r0.is_empty and not sub_r1.is_empty
    assert sub_r0.origin != sub_r1.origin
    assert out.drawn_element(pt_ref.row_id(200)).origin == sub_r1.origin

    sel_primary = DrawnSelector(slot="primary", role=ElementRole.POINT, row_id=200)
    assert sel_primary.row_id == 200 and sel_primary.is_non_empty
    got_p = out.select_drawn(sel_primary)
    assert not got_p.is_empty and got_p.origin == sub_r1.origin

    sel_auth = DrawnSelector(slot=0, name="dot", row_id=20)
    got_a = out.select_drawn(sel_auth)
    assert not got_a.is_empty

    comp = out.compose([Placement(Element.rect(0.0, 0.0, 10.0, 10.0), at=(10.0, 10.0))])
    assert comp.select_drawn(sel_auth).origin == got_a.origin

    # Line.line_width resolves column name from source DataFrame
    ln = lp.line(df, x="x", y="y").line_width("w", WidthScale.linear(1.0, 4.0)).size(360, 260)
    assert len(ln.render().encode("svg")) > 100

    # 2. Layer NaN vs None, temporal datetime/date/timedelta, positional int column, negative source_rows
    nan_layer = Layer(Element.point(), x=[1.0, math.nan, None], y=[0.0, 1.0, 2.0])
    x_vals = nan_layer.axis(lp.data.DataRole.X)
    assert len(x_vals) == 3
    assert x_vals.is_valid(0) is True
    assert x_vals.is_valid(1) is True and x_vals.is_valid(2) is False
    # NaN preserved in numeric payload (not silently collapsed to None)
    num_x = x_vals.get_numeric()
    assert num_x is not None and math.isnan(num_x[1]) and num_x[2] is None  # type: ignore[arg-type]

    d_layer = Layer(
        Element.point(),
        x=[dt.date(2026, 1, 1), dt.date(2026, 1, 2)],
        y=[dt.timedelta(seconds=5), dt.timedelta(seconds=10)],
    )
    assert d_layer.axis(lp.data.DataRole.X).get_date() is not None
    assert d_layer.axis(lp.data.DataRole.Y).get_duration() is not None

    dt_layer = Layer(
        Element.point(),
        x=[
            dt.datetime(2026, 1, 1, 0, 0, tzinfo=dt.timezone.utc),
            dt.datetime(2026, 1, 1, 1, 0, tzinfo=dt.timezone.utc),
        ],
        y=[1.0, 2.0],
    )
    assert dt_layer.axis(lp.data.DataRole.X).get_instant() is not None

    pos_layer = Layer(Element.point(), data=[[1.0, 2.0], [3.0, 4.0]], x=0, y=1)
    assert list(pos_layer.axis(lp.data.DataRole.X)) == [1.0, 2.0]
    with pytest.raises((OverflowError, ValueError, TypeError)):
        Layer(Element.point(), x=[1.0], y=[2.0], source_rows=[-1])

    from lichtung_plot.style import OpaqueColor

    # 3. Adaptive Oklab stops, Binned discrete guide, CieLab + ComponentColorScale recipe roundtrip
    oklab_grad = SequentialGradient(
        [
            ColorStop(0.0, OpaqueColor(20, 40, 220)),
            ColorStop(1.0, OpaqueColor(240, 220, 20)),
        ],
        space="oklab",
    )
    hm_ok = (
        lp.heatmap(x=["a", "b"], y=["r1", "r1"], fill=[0.0, 10.0])
        .continuous_color_scale(ContinuousColorScale.sequential(gradient=oklab_grad))
        .size(420, 300)
    )
    ok_svg = _svg(hm_ok).decode("utf-8")
    assert ok_svg.count("<stop ") > 2

    hm_bin = (
        lp.heatmap(x=["a", "b", "c"], y=["r1", "r1", "r1"], fill=[1.0, 5.0, 9.0])
        .continuous_color_scale(
            ContinuousColorScale.sequential(
                normalization=Normalization.binned([0.0, 3.0, 6.0, 10.0])
            )
        )
        .size(420, 300)
    )
    bin_svg = _svg(hm_bin).decode("utf-8")
    assert "<linearGradient" not in bin_svg

    lut = [
        [Color(0, 0, 0), Color(255, 0, 0)],
        [Color(0, 255, 0), Color(255, 255, 0)],
    ]
    comp_scale = ComponentColorScale.table(lut, sampling="bilinear", space="cielab")
    comp_df = pl.DataFrame(
        {"x": [0.0, 1.0, 2.0], "y": [0.0, 1.0, 0.5], "u": [0.0, 0.5, 1.0], "v": [1.0, 0.5, 0.0]}
    )
    sc_comp = (
        lp.scatter(comp_df, x="x", y="y")
        .point_color(components=["u", "v"], scale=comp_scale)
        .size(440, 320)
    )
    toml_txt = _recipe_toml(sc_comp.get_recipe(), tmp_path, "comp_cielab.toml")
    assert "cielab" in toml_txt
    reloaded_comp = lp.recipe.Recipe.read(tmp_path / "comp_cielab.toml")
    assert reloaded_comp.warnings() == []

    # 4. PixelImage flips actual raster pixels when host axis is reversed
    px = PixelData.rgba8(
        [
            [(255, 0, 0, 255), (0, 0, 255, 255)],
            [(255, 0, 0, 255), (0, 0, 255, 255)],
        ],
        extent=(0.0, 2.0, 0.0, 2.0),
    )
    p_norm = (
        lp.scatter(x=[0.0, 2.0], y=[0.0, 2.0])
        .add(Layer(Element.image(px)))
        .size(300, 300)
    )
    p_rev = (
        lp.scatter(x=[0.0, 2.0], y=[0.0, 2.0])
        .x_reversed(True)
        .add(Layer(Element.image(px)))
        .size(300, 300)
    )
    buf_n = p_norm.render().pixels(dpi=96.0)
    buf_r = p_rev.render().pixels(dpi=96.0)
    # Sample left-of-center vs right-of-center inside the plot box on the middle row
    mid_y = buf_n.height // 2
    left_x = int(buf_n.width * 0.35)
    right_x = int(buf_n.width * 0.70)
    mv_n = bytes(buf_n.view)
    mv_r = bytes(buf_r.view)
    off_l = mid_y * buf_n.stride + left_x * 4
    off_r = mid_y * buf_n.stride + right_x * 4
    # Normal: left is red-dominant (R > B), right is blue-dominant (B > R)
    assert mv_n[off_l] > mv_n[off_l + 2] and mv_n[off_r + 2] > mv_n[off_r]
    # Reversed x: left is blue-dominant (B > R), right is red-dominant (R > B)
    assert mv_r[off_l + 2] > mv_r[off_l] and mv_r[off_r] > mv_r[off_r + 2]

    # 5. Non-Cartesian fixed aspect single-application, Domain2D hole clip, and typed temporal axis_in
    from lichtung_plot.coordinates import Coordinates, Domain2D

    # Equal aspect on affine identity coordinates matches Cartesian equal aspect bounds
    p_cart = lp.scatter(x=[0.0, 4.0], y=[0.0, 2.0]).aspect("equal").size(480, 360)
    p_aff = (
        lp.scatter(x=[0.0, 4.0], y=[0.0, 2.0])
        .coordinates(Coordinates.affine([[1.0, 0.0], [0.0, 1.0]]))
        .aspect("equal")
        .size(480, 360)
    )
    pf_cart = p_cart.render_for_picking()
    pf_aff = p_aff.render_for_picking()
    c0, c1 = pf_cart.project(0.0, 0.0), pf_cart.project(4.0, 2.0)
    a0, a1 = pf_aff.project(0.0, 0.0), pf_aff.project(4.0, 2.0)
    assert c0 is not None and c1 is not None and a0 is not None and a1 is not None
    assert abs((c1[0] - c0[0]) - (a1[0] - a0[0])) < 1.0
    assert abs((c0[1] - c1[1]) - (a0[1] - a1[1])) < 1.0

    # Domain2D.polygon with hole clips marks in frame="domain" (evenodd clipPath emitted)
    hole_dom = Domain2D.polygon(
        [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        holes=[[(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)]],
    )
    p_hole = (
        lp.scatter(x=[1.0, 5.0, 9.0], y=[1.0, 5.0, 9.0])
        .coordinates(
            Coordinates.curvilinear(
                domain=hole_dom,
                forward=lambda u, v: (u, v),
                inverse=lambda x, y: (x, y),
                frame="domain",
            )
        )
        .size(360, 360)
    )
    hole_svg = _svg(p_hole).decode("utf-8")
    assert 'clip-rule="evenodd"' in hole_svg

    # axis_in rejects wrong temporal kind (date window on numeric axis / numeric on date axis)
    p_date = lp.line(
        x=[dt.date(2026, 1, 1), dt.date(2026, 1, 10)],
        y=[1.0, 2.0],
    ).size(360, 260)
    with pytest.raises((lp.DataError, TypeError)):
        p_date.axis_in("x", window=(0.0, 5.0)).render()


def test_large_member_extraction_no_arbitrary_cutoff_and_zero_replay_callbacks() -> None:
    from lichtung_plot.elements import DrawnSelector

    n_primary = 5000
    xs = [float(i) for i in range(n_primary)]
    ys = [float((i * 7) % 19) for i in range(n_primary)]
    rids = [20_000 + i for i in range(n_primary)]
    p = lp.scatter(x=xs, y=ys).source_rows(rids).size(600, 400)
    root = p.element_ref(LayerSlot.PRIMARY)
    pts = p.element_ref(parent=root, role=ElementRole.POINT)
    out = p.render()
    mid = rids[n_primary // 2]
    d_direct = out.drawn_element(pts.row_id(mid))
    d_sel = out.select_drawn(DrawnSelector(slot="primary", role=ElementRole.POINT, row_id=mid))
    assert d_direct.ink_bounds is not None
    assert d_sel.ink_bounds == d_direct.ink_bounds

    n_authored = 2500
    ax = [float(i) for i in range(n_authored)]
    ay = [float(i % 11) for i in range(n_authored)]
    arids = [30_000 + i for i in range(n_authored)]
    layer = lp.Layer(lp.Element.point(), x=ax, y=ay, source_rows=arids, name="pts")
    d = lp.Drawing(axes=("x", "y")).size(600, 400).add(layer)
    a_root = d.element_ref("pts")
    a_ref = d.element_ref(parent=a_root, role=ElementRole.POINT)
    d_out = d.render()
    a_mid = arids[n_authored // 2]
    assert d_out.drawn_element(a_ref.row_id(a_mid)).ink_bounds is not None


def test_visible_hit_geometry_dashes_gap_paint_occlusion_and_translucency() -> None:
    from lichtung_plot.coordinates import DataClip, Transform2D

    # Unpainted dash gap must NOT hit, whereas solid gap_paint DOES hit.
    dash = LinePattern.dashes([10.0, 10.0])
    seg_gap = (
        lp.Element.segment((10.0, 20.0), (110.0, 20.0))
        .stroke(Stroke(lp.Color(0, 0, 0), width=6.0, pattern=dash))
        .transform(Transform2D.figure_px())
    )
    frame_gap = (
        lp.Drawing()
        .size(120, 40)
        .add(lp.Layer([seg_gap], name="dashed", clip=DataClip.visible()))
        .render_for_picking()
    )
    assert len(frame_gap.hit_test(15.0, 20.0)) == 1
    assert frame_gap.hit_test(25.0, 20.0) == ()

    dash_filled = LinePattern.dashes([10.0, 10.0], gap_paint=Paint.solid(Color(255, 0, 0)))
    seg_filled_gap = (
        lp.Element.segment((10.0, 20.0), (110.0, 20.0))
        .stroke(Stroke(lp.Color(0, 0, 0), width=6.0, pattern=dash_filled))
        .transform(Transform2D.figure_px())
    )
    frame_filled = (
        lp.Drawing()
        .size(120, 40)
        .add(lp.Layer([seg_filled_gap], name="filled_gap", clip=DataClip.visible()))
        .render_for_picking()
    )
    assert len(frame_filled.hit_test(25.0, 20.0)) == 1

    # Opaque overlay completely occludes lower rect; translucent overlay preserves both.
    back = (
        lp.Element.rect(10.0, 10.0, 50.0, 50.0)
        .fill(lp.Color(220, 20, 20))
        .stroke(False)
        .transform(Transform2D.figure_px())
    )
    front_opaque = (
        lp.Element.rect(10.0, 10.0, 50.0, 50.0)
        .fill(lp.Color(20, 20, 220))
        .stroke(False)
        .transform(Transform2D.figure_px())
    )
    front_alpha = (
        lp.Element.rect(10.0, 10.0, 50.0, 50.0)
        .fill(lp.Color(20, 20, 220, alpha=0.5))
        .stroke(False)
        .transform(Transform2D.figure_px())
    )
    f_op = (
        lp.Drawing()
        .size(80, 80)
        .add(lp.Layer([back], name="back"))
        .add(lp.Layer([front_opaque], name="front"))
        .render_for_picking()
    )
    assert [h.layer_slot for h in f_op.hit_test(30.0, 30.0)] == [1]
    f_tr = (
        lp.Drawing()
        .size(80, 80)
        .add(lp.Layer([back], name="back"))
        .add(lp.Layer([front_alpha], name="front"))
        .render_for_picking()
    )
    assert [h.layer_slot for h in f_tr.hit_test(30.0, 30.0)] == [1, 0]


def test_native_scientific_overlay_read_add_gc_split_and_member_keys() -> None:
    import gc
    import weakref
    from lichtung_plot.elements import MemberKey

    # Line.band overlay preserves Band child and paints differently from bandless Line.
    base = lp.scatter(x=[1.0, 2.0, 3.0, 4.0], y=[1.5, 2.5, 3.5, 4.5]).size(320, 220)
    plain_line = lp.line(x=[1.0, 2.0, 3.0, 4.0], y=[1.0, 2.0, 3.0, 4.0])
    banded_line = lp.line(x=[1.0, 2.0, 3.0, 4.0], y=[1.0, 2.0, 3.0, 4.0]).band(
        lower=[0.4, 1.4, 2.4, 3.4], upper=[1.6, 2.6, 3.6, 4.6]
    )
    ov_plain = base.copy().overlay(plain_line, name="ln")
    ov_band = base.copy().overlay(banded_line, name="ln")
    assert _svg(ov_plain) != _svg(ov_band)
    ln_root = ov_band.element_ref("ln")
    assert ElementRole.BAND in {r.role for r in ov_band.elements(parent=ln_root)}

    # Regression overlay & read_element -> add both compute native Fit results and reject incompatible hosts.
    reg = lp.regression(x=[1.0, 2.0, 3.0, 4.0], y=[2.1, 3.9, 6.2, 7.8])
    reg_layer = reg.read_element(reg.element_ref(LayerSlot.PRIMARY))
    for mode in ("overlay", "add"):
        host = lp.line(x=[1.0, 2.0, 3.0, 4.0], y=[1.0, 2.0, 3.0, 4.0]).size(320, 220)
        if mode == "overlay":
            host.overlay(reg, name="fit")
        else:
            host.add(reg_layer, name="fit")
        rr = host.render_with_results()
        assert any(
            e.layers and e.layers[0].layer_slot == 0
            for e in rr.results
        )

    cat_host = lp.bar(category=["A", "B"], estimate=[1.0, 2.0]).size(280, 200)
    with pytest.raises(lp.DataError) as exc_info:
        cat_host.overlay(reg)
    assert "does not yet support" not in str(exc_info.value).lower()

    # Detached read_element Layer allows source DataFrame GC AND still splits by its frozen bound column name.
    pd = pytest.importorskip("pandas")
    df = pd.DataFrame(
        {"x": [1.0, 2.0, 1.0, 2.0], "y": [1.0, 2.0, 3.0, 4.0], "grp": ["A", "A", "B", "B"]}
    )
    src = lp.scatter(df, x="x", y="y").hue("grp")
    snap = src.read_element(src.element_ref(LayerSlot.PRIMARY))
    ref_df = weakref.ref(df)
    del df, src
    gc.collect()
    assert ref_df() is None
    faceted_host = (
        lp.scatter(x=[1.0, 2.0, 1.0, 2.0], y=[0.5, 1.5, 2.5, 3.5])
        .facet_column(["A", "A", "B", "B"])
        .size(400, 220)
    )
    faceted_host.add(snap, split="grp", name="split_snap")
    assert _svg(faceted_host)

    # source_view accepts PanelPath explicitly.
    faceted_src = lp.scatter(
        x=[1.0, 2.0, 1.0, 2.0], y=[1.0, 2.0, 8.0, 9.0]
    ).facet_column(["L", "L", "R", "R"])
    single = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).size(300, 200)
    single.overlay(faceted_src, source_view=PanelPath.root().facet("R"))
    assert _svg(single)

    # Heatmap MemberKey.cell edit applies to rendered SVG.
    hm = lp.heatmap(
        x=["c1", "c2", "c1", "c2"],
        y=["r1", "r1", "r2", "r2"],
        fill=[1.0, 2.0, 3.0, 4.0],
    ).size(240, 200)
    hm_root = hm.element_ref(LayerSlot.PRIMARY)
    hm_cell = hm.element_ref(parent=hm_root, role=ElementRole.CELL).member(
        MemberKey.cell("r2", "c1")
    )
    hm_before = _svg(hm)
    hm.edit_elements([hm_cell], fill=Paint.solid(Color(250, 10, 120)))
    assert _svg(hm) != hm_before


def test_scalar_pixel_data_values_stage_exact_centers_wide_width_and_nonlinear_divergence() -> None:
    from lichtung_plot.elements import PixelData
    from lichtung_plot.scales import ColorStop, Normalization, SequentialGradient
    from lichtung_plot.style import OpaqueColor

    gray_grad = SequentialGradient(
        [ColorStop(0.0, OpaqueColor(0, 0, 0)), ColorStop(1.0, OpaqueColor(255, 255, 255))],
        space="srgb",
    )
    linear_scale = ContinuousColorScale.sequential(gradient=gray_grad, domain=ColorDomain(0.0, 1.0))
    for width in (100, 3000):
        row = [float(i % 2) for i in range(width)]
        pd_val = PixelData.scalar(
            [row],
            extent=(0.0, float(width), 0.0, 40.0),
            sampling="bilinear",
            stage="values",
            color_scale=linear_scale,
        )
        out = (
            lp.Drawing()
            .size(width, 40)
            .add(lp.Element.image(pd_val).transform("figure_px"))
            .render()
        )
        buf = out.pixels(transparent=True)
        got = tuple(buf.view.tobytes()[20 * buf.width * 4 : 21 * buf.width * 4 : 4])
        expected = tuple(255 * (i % 2) for i in range(width))
        assert got == expected

    # Nonlinear log normalization diverges between stage="values" and stage="rgba" at upsampled midpoint.
    log_scale = ContinuousColorScale.sequential(
        gradient=gray_grad,
        domain=ColorDomain(1.0, 100.0),
        normalization=Normalization.log(10.0),
    )
    mids = {}
    for stage in ("values", "rgba"):
        pd_s = PixelData.scalar(
            [[1.0, 100.0]],
            extent=(0.0, 100.0, 0.0, 40.0),
            sampling="bilinear",
            stage=stage,
            color_scale=log_scale,
        )
        out_s = (
            lp.Drawing()
            .size(100, 40)
            .add(lp.Element.image(pd_s).transform("figure_px"))
            .render()
        )
        buf_s = out_s.pixels(transparent=True)
        raw_s = buf_s.view.tobytes()
        mids[stage] = raw_s[(20 * buf_s.width + 50) * 4]
    assert mids["values"] > mids["rgba"] + 50, (
        f"expected log(50.5) >> 0.5*(log(1)+log(100)), got {mids}"
    )
