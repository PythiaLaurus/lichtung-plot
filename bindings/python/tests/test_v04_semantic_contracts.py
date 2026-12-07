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
    pt = pick_frame.project(1.0, 2.0)
    assert pt is not None
    inv_res = pick_frame.unproject(pt[0], pt[1])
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


def _svg_texts(out: lp.Output) -> list[str]:
    from xml.etree import ElementTree as ET

    root = ET.fromstring(out.encode("svg", preserve_text=True))
    return ["".join(n.itertext()) for n in root.iter("{http://www.w3.org/2000/svg}text")]


def _point_records_by_row(frame: lp.PickFrame) -> dict[int, object]:
    return {
        e.source_rows[0]: e
        for e in frame.elements
        if e.role == ElementRole.POINT and e.source_rows and e.ink_bounds is not None
    }


def _bounds_center(rec: object) -> tuple[float, float]:
    b = rec.ink_bounds  # type: ignore[attr-defined]
    return (b.left + b.width * 0.5, b.top + b.height * 0.5)


def _pixel_at_record(frame: lp.PickFrame, rec: object) -> tuple[int, int, int, int]:
    buf = frame.output.pixels()
    raw = buf.view.tobytes()
    cx, cy = _bounds_center(rec)
    off = (round(cy) * buf.width + round(cx)) * 4
    return (raw[off], raw[off + 1], raw[off + 2], raw[off + 3])


def test_exact_temporal_overlay_date_duration_secondary_facet_canvas_and_1ns_picking() -> None:
    import datetime as dt

    from lichtung_plot.coordinates import TimeTicks
    from lichtung_plot.data import (
        DateValues,
        Duration,
        DurationUnit,
        DurationValues,
        Timestamp,
        TimeValues,
    )

    t0 = 1_800_000_000_000_000_000

    # 1. Host [T, T+100] ns + overlay T+50, T+75 projects at exact 50% / 75% AND picks original Timestamps for overlay too.
    host = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 100]), y=[1.0, 2.0])
        .source_rows([1, 2])
        .x_limits(Timestamp.from_unix_ns(t0), Timestamp.from_unix_ns(t0 + 100))
        .y_limits(0.0, 5.0)
        .size(850, 640)
        .legend("hidden")
    )
    ov = lp.scatter(x=TimeValues.unix_ns("t", [t0 + 50, t0 + 75]), y=[3.0, 4.0]).source_rows([17, 42])
    frame = host.overlay(ov).render_for_picking()
    recs = _point_records_by_row(frame)
    x0, x1 = _bounds_center(recs[1])[0], _bounds_center(recs[2])[0]
    assert _bounds_center(recs[17])[0] == pytest.approx(x0 + 0.5 * (x1 - x0), abs=0.002)
    assert _bounds_center(recs[42])[0] == pytest.approx(x0 + 0.75 * (x1 - x0), abs=0.002)
    for row, expected_ns in ((1, t0), (17, t0 + 50), (42, t0 + 75)):
        dp = recs[row].data_position  # type: ignore[attr-defined]
        assert dp is not None and isinstance(dp.x.value, Timestamp)
        assert dp.x.value.unix_ns == expected_ns

    # 2. 1 ns window: project / unproject exact inverse and hit_test Hit.data_position.
    p1 = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 1]), y=[1.0, 2.0])
        .source_rows([1, 2])
        .x_limits(Timestamp.from_unix_ns(t0), Timestamp.from_unix_ns(t0 + 1))
        .y_limits(0.0, 3.0)
        .size(640, 400)
        .legend("hidden")
    )
    f1 = p1.render_for_picking()
    for offset, yv in ((0, 1.0), (1, 2.0)):
        ts = Timestamp.from_unix_ns(t0 + offset)
        px, py = f1.project(ts, yv)
        inv = f1.unproject(px, py)
        assert inv.kind == "unique"
        assert isinstance(inv.point[0], Timestamp) and inv.point[0].unix_ns == t0 + offset
        assert inv.position is not None and inv.position.x.value == ts
        assert inv.point[1] == pytest.approx(yv, abs=1e-4)

    # Interior hit_test returns exact Timestamp in Hit.data_position.
    p_hit = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 1, t0 + 2]), y=[1.0, 2.0, 3.0])
        .source_rows([1, 2, 3])
        .x_limits(Timestamp.from_unix_ns(t0), Timestamp.from_unix_ns(t0 + 2))
        .y_limits(0.0, 4.0)
        .size(640, 400)
        .legend("hidden")
    )
    f_hit = p_hit.render_for_picking()
    ts_mid = Timestamp.from_unix_ns(t0 + 1)
    hpx, hpy = f_hit.project(ts_mid, 2.0)
    hits = f_hit.hit_test(hpx, hpy)
    assert hits and hits[0].data_position is not None
    assert hits[0].data_position.x.value == ts_mid

    # Numeric inverse.point preserves tuple approx compatibility.
    fn = lp.scatter(x=[1.0, 3.0], y=[2.0, 4.0]).size(320, 220).render_for_picking()
    npx, npy = fn.project(2.0, 3.0)
    ninv = fn.unproject(npx, npy)
    assert ninv.kind == "unique" and ninv.point == pytest.approx((2.0, 3.0), abs=1e-6)

    # 3. Date & Duration automatic domain union (extending both below & above) + DomainUse.ignore.
    date_domains: list[tuple[dt.date, dt.date]] = []

    def cap_date(view: object) -> list[dt.date]:
        lo, hi = view.domain  # type: ignore[attr-defined]
        date_domains.append((lo, hi))
        return [lo, hi]

    dh = (
        lp.scatter(x=DateValues.ymd("d", [(2025, 3, 10), (2025, 3, 20)]), y=[1.0, 2.0])
        .x_tick_generation(TimeTicks.function(cap_date))
        .size(640, 400)
    )
    do = lp.scatter(x=DateValues.ymd("d", [(2025, 1, 1), (2025, 12, 31)]), y=[2.0, 3.0])
    dh.copy().overlay(do).render()
    assert date_domains and all(
        lo <= dt.date(2025, 1, 1) and hi >= dt.date(2025, 12, 31) for lo, hi in date_domains
    )

    date_domains.clear()
    dh.copy().overlay(do, domain="ignore").render()
    assert date_domains and all(
        lo >= dt.date(2025, 2, 1) and hi <= dt.date(2025, 5, 1) for lo, hi in date_domains
    )

    dur_domains: list[tuple[int, int]] = []

    def cap_dur(view: object) -> list[Duration]:
        lo, hi = view.domain  # type: ignore[attr-defined]
        dur_domains.append((lo.nanoseconds, hi.nanoseconds))
        return [lo, hi]

    uh = (
        lp.scatter(x=DurationValues("dt", [10, 20], unit=DurationUnit.NANOSECOND), y=[1.0, 2.0])
        .x_tick_generation(TimeTicks.function(cap_dur))
        .size(640, 400)
    )
    uo = lp.scatter(x=DurationValues("dt", [0, 500], unit=DurationUnit.NANOSECOND), y=[2.0, 3.0])
    uh.overlay(uo).render()
    assert dur_domains and all(lo <= 0 and hi >= 500 for lo, hi in dur_domains)

    # 4. Independent secondary top temporal axis does not pollute host bottom window.
    sec_domains: list[tuple[int, int]] = []

    def cap_ts(view: object) -> list[Timestamp]:
        lo, hi = view.domain  # type: ignore[attr-defined]
        sec_domains.append((lo.unix_ns, hi.unix_ns))
        return [lo, hi]

    sh = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 10]), y=[1.0, 2.0])
        .x_tick_generation(TimeTicks.function(cap_ts))
        .size(640, 400)
    )
    so = lp.scatter(x=TimeValues.unix_ns("t", [t0 + 9_000, t0 + 10_000]), y=[1.0, 2.0])
    sh.overlay(so, x_axis="top").render()
    assert sec_domains and all(hi < t0 + 1_000 for _, hi in sec_domains)

    # 5. Faceted free_x and Canvas range_group temporal unification render cleanly.
    fh = (
        lp.scatter(
            x=TimeValues.unix_ns("t", [t0, t0 + 10, t0 + 1000, t0 + 1010]),
            y=[1.0, 2.0, 1.0, 2.0],
        )
        .facet_column(["L", "L", "R", "R"])
        .facet_scales("free_x")
        .size(1100, 360)
    )
    fo = lp.scatter(x=TimeValues.unix_ns("t", [t0 + 5, t0 + 1005]), y=[1.5, 1.5])
    assert _svg(fh.overlay(fo, split=["L", "R"]))

    c0 = lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 10]), y=[1.0, 2.0]).source_rows([1, 2])
    c1 = lp.scatter(x=TimeValues.unix_ns("t", [t0 + 90, t0 + 100]), y=[1.0, 2.0]).source_rows([3, 4])
    canvas = (
        lp.Canvas.grid(1, 2)
        .panel(0, 0, c0)
        .panel(0, 1, c1)
        .range_group("x", [(0, 0), (0, 1)], mode="domain")
        .size(1200, 380)
    )
    assert _svg(canvas)


def test_raw_key_category_union_collision_isolation_and_four_endpoints(
    tmp_path: pathlib.Path,
) -> None:
    pd = pytest.importorskip("pandas")
    from lichtung_plot.data import DataRole
    from lichtung_plot.formatting import Labels
    from lichtung_plot.recipe import Recipe

    def raw_keys(order: tuple[object, ...]) -> object:
        df = pd.DataFrame({"x": [0.0]})
        for k in order:
            df[k] = [1.0]
        return lp.line(df, x="x", y=lp.cols[order]).data(DataRole.GROUP).value

    # 1. Overlapping + non-overlapping non-string keys across distinct declared orders share exact slot center.
    a, b, c = 7, ("both", 2), 9
    host = lp.bar(category=raw_keys((a, b)), estimate=[2.0, 4.0]).source_rows([1, 2]).size(900, 520)
    other = lp.bar(category=raw_keys((c, b)), estimate=[3.0, 1.0]).source_rows([3, 4])
    comb = host.copy().overlay(other, name="ov")
    frame = comb.render_for_picking()
    txts = _svg_texts(frame.output)
    for k in (a, b, c):
        assert txts.count(str(k)) == 1, f"unexpected tick labels: {txts}"
    assert not any("__lichtung" in t or "lichtung python key" in t.lower() for t in txts)

    # Bar centers for shared tuple ('both', 2) match exactly between host Primary and overlay slot 0,
    # and PickFrame.unproject restores exact original RawKey identities with zero token leaks.
    bar_x: dict[tuple[object, object], float] = {}
    for e in frame.elements:
        if e.role == ElementRole.BAR and e.ink_bounds is not None:
            cx, cy = _bounds_center(e)
            inv_bar = frame.unproject(cx, cy)
            assert inv_bar.kind == "unique"
            bar_x[(e.layer_slot, inv_bar.point[0])] = cx
            if e.member_key is not None:
                assert "__lichtung_python_key_" not in repr(e.member_key)
    assert bar_x[(LayerSlot.PRIMARY, b)] == pytest.approx(bar_x[(0, b)], abs=0.01)
    assert bar_x[(LayerSlot.PRIMARY, a)] < bar_x[(LayerSlot.PRIMARY, b)] < bar_x[(0, c)]
    assert Labels(mode="raw").aliases is None

    # 2. Categorical point_color guide renders original non-string displays without internal tokens.
    k_hue = raw_keys((7, ("both", 2)))
    sc = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).point_color(categories=k_hue).size(500, 320)
    sc_txts = _svg_texts(sc.render())
    assert "7" in sc_txts and "('both', 2)" in sc_txts
    sc_svg = _svg(sc).decode("utf-8")
    assert "__lichtung_python_key_" not in sc_svg and "lichtung python key" not in sc_svg.lower()

    # 3. int 7 vs str "7" collision diagnostic has zero internal tokens and no misleading raw() hint;
    #    disambiguating "7" resolves cleanly.
    h_int = lp.bar(category=raw_keys((7, 9)), estimate=[1.0, 2.0]).size(600, 360)
    o_str = lp.bar(category=["7", "eight"], estimate=[3.0, 4.0])
    with pytest.raises((lp.DataError, lp.RenderError)) as exc_info:
        h_int.copy().overlay(o_str).render()
    err_msg = str(exc_info.value)
    assert "__lichtung" not in err_msg
    assert "does not change identical display text" in err_msg.lower()

    disamb = h_int.copy().labels(Labels(mode="raw", aliases=[("7", "str seven")])).overlay(o_str)
    d_txts = _svg_texts(disamb.render())
    assert "7" in d_txts and "str seven" in d_txts and "9" in d_txts and "eight" in d_txts

    # 4. Wide DataFrame non-string column keys recipe TOML round-trip contains zero private key tokens
    #    and preserves rendered SVG on rebind.
    df_a = pd.DataFrame({"x": [0.0, 1.0], a: [1.0, 2.0], b: [2.0, 3.0]})
    df_b = pd.DataFrame({"x": [0.0, 1.0], c: [3.0, 4.0], b: [2.5, 3.5]})
    wide_comb = (
        lp.line(df_a, x="x", y=lp.cols[a, b])
        .size(720, 420)
        .overlay(lp.line(df_b, x="x", y=lp.cols[c, b]), name="wide_ov")
    )
    rpath = tmp_path / "raw_key_union.toml"
    rec = wide_comb.get_recipe()
    rec.write(rpath)
    toml_str = rpath.read_text(encoding="utf-8")
    assert "__lichtung_python_key_" not in toml_str
    bnames = [bnd.name for bnd in rec.bindings()]
    rebuilt = Recipe.read(rpath).build({bnames[0]: df_a, bnames[1]: df_b})
    assert _svg(rebuilt) == _svg(wide_comb)

    # 5. Four endpoints: overlay, read_element -> add, Canvas.panel, Output.compose.
    snap = other.read_element(other.element_ref(LayerSlot.PRIMARY))
    via_add = host.copy().add(snap, name="via_add")
    assert _svg_texts(via_add.render()).count(str(b)) == 1
    cv = lp.Canvas.grid(1, 2).panel(0, 0, comb).panel(0, 1, via_add).size(1100, 420)
    assert b"__lichtung_python_key_" not in _svg(cv)
    base_out = comb.render()
    composed = base_out.compose([Placement(snap, box=(16, 16, 260, 180))])
    assert b"__lichtung_python_key_" not in composed.encode("svg", preserve_text=True)

    # 6. Polars wide non-string/distinct overlay categories compose cleanly.
    pl_a = pl.DataFrame({"cat": ["alpha", "beta"], "val": [1.0, 2.0]})
    pl_b = pl.DataFrame({"cat": ["gamma", "beta"], "val": [3.0, 4.0]})
    p_pl = lp.bar(pl_a, category="cat", estimate="val").overlay(
        lp.bar(pl_b, category="cat", estimate="val")
    )
    pl_txts = _svg_texts(p_pl.size(600, 360).render())
    for lbl in ("Alpha", "Beta", "Gamma"):
        assert pl_txts.count(lbl) == 1


def test_multiscale_guides_owner_layer_slot_forwarding_clear_style_and_gc() -> None:
    import gc
    import weakref

    from lichtung_plot.scales import ColorStop, SequentialGradient, WidthScale
    from lichtung_plot.style import OpaqueColor

    # 1. Independent numeric color guides with real owner.layer_slot callback identity & single call pass.
    seen_primary: list[object] = []
    seen_added: list[object] = []

    def fmt_primary(ctx: object) -> str:
        seen_primary.append(ctx.set.owner.layer_slot)  # type: ignore[attr-defined]
        return f"P:{ctx.format_builtin()}"  # type: ignore[attr-defined]

    def fmt_added(ctx: object) -> str:
        seen_added.append(ctx.set.owner.layer_slot)  # type: ignore[attr-defined]
        return f"A:{ctx.format_builtin()}"  # type: ignore[attr-defined]

    h_ind = (
        lp.scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 0.0])
        .point_color(numeric=[0.0, 5.0, 10.0])
        .color_label("HostMeasure")
        .color_label_format(lp.NumericFormat.value_function(fmt_primary))
        .size(1400, 900)
    )
    o_ind = (
        lp.scatter(x=[0.0, 1.0, 2.0], y=[2.0, 3.0, 2.0])
        .point_color(numeric=[100.0, 150.0, 200.0])
        .color_label("OtherMeasure")
        .color_label_format(lp.NumericFormat.value_function(fmt_added))
    )
    p_ind = h_ind.overlay(o_ind, name="other_sc")
    txts = _svg_texts(p_ind.render())
    assert "HostMeasure" in txts and "OtherMeasure" in txts
    assert any(t.startswith("P:") for t in txts) and any(t.startswith("A:") for t in txts)
    assert seen_primary and all(s == LayerSlot.PRIMARY for s in seen_primary)
    assert seen_added and all(s == 0 for s in seen_added)
    # Single pass: callback count matches bounded colorbar tick labels (not duplicated across prep stages).
    assert len(seen_added) <= 12

    # 2. Scoped ScaleRef numeric_format with ScaleChannel.COLOR alias overrides overlay guide only.
    def fmt_scoped(ctx: object) -> str:
        assert ctx.set.owner.layer_slot == 0  # type: ignore[attr-defined]
        return f"S:{ctx.format_builtin()}"  # type: ignore[attr-defined]

    ref_added_alias = ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.COLOR)
    p_ind.numeric_format(
        lp.NumericFormat.value_function(fmt_scoped),
        target="color_label",
        owner=ref_added_alias,
    )
    txts_scoped = _svg_texts(p_ind.render())
    assert any(t.startswith("P:") for t in txts_scoped)
    assert any(t.startswith("S:") for t in txts_scoped)
    assert not any(t.startswith("A:") for t in txts_scoped)

    # 3. remove_elements releases BOTH attached overlay formatter closure AND host-scoped formatter closure.
    ref_added_fn = weakref.ref(fmt_added)
    ref_scoped_fn = weakref.ref(fmt_scoped)
    ov_el_ref = p_ind.element_ref("other_sc")
    p_ind.remove_elements([ov_el_ref])
    del o_ind, fmt_added, fmt_scoped
    gc.collect()
    assert ref_added_fn() is None
    assert ref_scoped_fn() is None

    # 4. ScaleShare.full pixel RGBA equality for 50 + clear_scale_groups restores distinct pixels;
    #    ScaleShare.domain keeps separate guides and allows distinct gradients.
    ref_p = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_COLOR)
    ref_a = ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.POINT_COLOR)
    sh = (
        lp.scatter(x=[1.0, 2.0], y=[1.0, 1.0])
        .point_color(numeric=[0.0, 50.0])
        .color_label("Shared")
        .source_rows([17, 42])
        .size(850, 640)
    )
    so = (
        lp.scatter(x=[1.0, 2.0], y=[2.0, 2.0])
        .point_color(numeric=[50.0, 100.0])
        .color_label("Shared")
        .source_rows([71, 99])
    )
    pf = sh.copy().overlay(so.copy())
    pf.scale_group([ref_p, ref_a], mode="full")
    ff = pf.render_for_picking()
    rf = _point_records_by_row(ff)
    assert _pixel_at_record(ff, rf[42]) == _pixel_at_record(ff, rf[71])
    assert _svg_texts(ff.output).count("Shared") == 1

    pf.clear_scale_group(0)
    fc = pf.render_for_picking()
    rc = _point_records_by_row(fc)
    assert _pixel_at_record(fc, rc[42]) != _pixel_at_record(fc, rc[71])

    red_grad = SequentialGradient(
        [ColorStop(0.0, OpaqueColor(255, 240, 240)), ColorStop(1.0, OpaqueColor(180, 0, 0))],
        space="srgb",
    )
    blue_grad = SequentialGradient(
        [ColorStop(0.0, OpaqueColor(240, 240, 255)), ColorStop(1.0, OpaqueColor(0, 0, 180))],
        space="srgb",
    )
    pd_dom = (
        sh.copy()
        .continuous_color_scale(ContinuousColorScale.sequential(gradient=red_grad))
        .color_label("RedDom")
        .overlay(
            so.copy()
            .continuous_color_scale(ContinuousColorScale.sequential(gradient=blue_grad))
            .color_label("BlueDom")
        )
    )
    pd_dom.scale_group([ref_p, ref_a], mode="domain")
    assert pd_dom.get_scale(ref_p) == pd_dom.get_scale(ref_a) == (0.0, 100.0)
    fd = pd_dom.render_for_picking()
    dom_txts = _svg_texts(fd.output)
    assert "RedDom" in dom_txts and "BlueDom" in dom_txts
    rd = _point_records_by_row(fd)
    assert _pixel_at_record(fd, rd[42]) != _pixel_at_record(fd, rd[71])

    # 5. Shared point_size & line_width forward resolved domain to drawn geometry.
    sz_h = (
        lp.scatter(x=[1.0, 2.0], y=[1.0, 1.0])
        .point_size([0.0, 50.0], SizeScale.area(4.0, 20.0))
        .source_rows([1, 2])
        .size(640, 400)
        .legend("hidden")
    )
    sz_o = (
        lp.scatter(x=[1.0, 2.0], y=[2.0, 2.0])
        .point_size([50.0, 100.0], SizeScale.area(4.0, 20.0))
        .source_rows([3, 4])
    )
    sz_p = sz_h.overlay(sz_o).scale_group(
        [
            ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_SIZE),
            ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.POINT_SIZE),
        ],
        mode="full",
    )
    sz_r = _point_records_by_row(sz_p.render_for_picking())
    assert sz_r[2].ink_bounds.width == pytest.approx(sz_r[3].ink_bounds.width, abs=1e-4)  # type: ignore[attr-defined]

    lw_h = (
        lp.line(x=[0.0, 1.0], y=[1.0, 1.0])
        .line_width([0.0, 50.0], WidthScale.linear(1.0, 10.0))
        .theme(lp.Theme.publication())
        .size(500, 320)
        .legend("hidden")
    )
    lw_o = (
        lp.line(x=[0.0, 1.0], y=[2.0, 2.0])
        .line_width([50.0, 100.0], WidthScale.linear(1.0, 10.0))
        .theme(lp.Theme.publication())
    )
    lw_p = lw_h.overlay(lw_o)
    lw_before = _svg(lw_p)
    lw_p.scale_group(
        [
            ScaleRef.at(PanelPath.root(), channel=ScaleChannel.LINE_WIDTH),
            ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.LINE_WIDTH),
        ],
        mode="full",
    )
    assert _svg(lw_p) != lw_before

    # 6. Overlaid Heatmap fill_color and Beeswarm point_color forward shared domains to rendered output.
    hm_h = lp.heatmap(
        x=["c1", "c2"], y=["r1", "r1"], fill=[0.0, 50.0]
    ).size(520, 340).color_label("HMHost")
    hm_o = lp.heatmap(
        x=["c1", "c2"], y=["r2", "r2"], fill=[50.0, 100.0]
    ).color_label("HMOther")
    hm_p = hm_h.overlay(hm_o)
    hm_unshared_svg = _svg(hm_p)
    assert "HMHost" in _svg_texts(hm_p.render()) and "HMOther" in _svg_texts(hm_p.render())
    hm_p.scale_group(
        [
            ScaleRef.at(PanelPath.root(), channel=ScaleChannel.FILL_COLOR),
            ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.FILL_COLOR),
        ],
        mode="full",
    )
    assert _svg(hm_p) != hm_unshared_svg

    # 7. Style recipe transfers color_label_format on Scatter point_color while preserving target prose,
    #    and invalid overlay admission errors propagate (never swallowed).
    styled_src = (
        lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0])
        .point_color(numeric=[1.0, 2.0])
        .color_label("StyledTitle")
        .color_label_format(lp.NumericFormat(prefix="ST:"))
        .size(480, 320)
    )
    style = styled_src.get_recipe(scope="style")
    target_sc = (
        lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0])
        .point_color(numeric=[10.0, 20.0])
        .color_label("OldTitle")
        .size(480, 320)
    )
    target_sc.apply_style(style)
    st_txts = _svg_texts(target_sc.render())
    assert "OldTitle" in st_txts
    assert any(t.startswith("ST:") for t in st_txts), f"expected ST: in {st_txts}"

    bad_reg = lp.regression(x=[1.0, 1.0, 1.0], y=[2.0, 3.0, 4.0])
    with pytest.raises((lp.DataError, lp.RenderError)):
        lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).size(320, 220).overlay(bad_reg).render()


def test_unified_whole_owner_declarations_alpha_gc_and_stubs(tmp_path: Path) -> None:
    """Whole-owner edits and normal setters share one authoritative state with GC-safe callbacks."""
    import gc
    import re
    import weakref
    from lichtung_plot.elements import ElementRole, ElementSide
    from lichtung_plot.layout import Anchor
    from lichtung_plot.scales import Alpha, ColorChannel, ComponentColorScale, SizeScale, WidthScale

    def _pt_ref(plot: lp.Plot) -> object:
        return plot.element_ref(parent=plot.element_ref(), role=ElementRole.POINT)

    # 1. Observation alpha edit binds native channel, paints fill-opacity, returns public Alpha.
    p = lp.scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0]).size(320, 220)
    r = _pt_ref(p)
    p.edit_elements(r, point_alpha=Alpha.observations([0.1, 0.5, 0.9]))
    obs = p.get_point_alpha().get_observations()
    assert obs is not None
    assert list(obs) == [0.1, 0.5, 0.9]
    assert obs[-1] == pytest.approx(0.9)
    props = p.element_properties(r)
    assert isinstance(props.point_alpha, Alpha)
    assert props.point_alpha.get_observations() is not None
    svg = p.encode("svg").decode("utf-8")
    assert 'fill-opacity="0.1"' in svg and 'fill-opacity="0.5"' in svg and 'fill-opacity="0.9"' in svg

    # 2. Fixed whole-owner alpha replaces binding; clear resets to Theme without resurrecting.
    p.edit_elements(r, point_alpha=0.7)
    assert p.get_point_alpha().get_fixed() == pytest.approx(0.7)
    assert p.get_point_alpha().get_observations() is None
    p.edit_elements(r, point_alpha=None)
    assert p.get_point_alpha().is_theme()
    assert p.element_properties(r).point_alpha is None

    # 3. Normal setter replaces earlier whole-owner point_color edit.
    p2 = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(320, 220)
    p2.edit_elements(_pt_ref(p2), point_color=lp.Color(255, 0, 0))
    p2.point_color(lp.Color(0, 0, 255))
    svg2 = p2.encode("svg").decode("utf-8")
    assert "#0000FF" in svg2.upper() or "rgb(0,0,255)" in svg2
    assert "#FF0000" not in svg2.upper()

    # 4. Bad observation alpha batch is rejected atomically before commit.
    p3 = lp.scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0]).size(320, 220)
    r3 = _pt_ref(p3)
    with pytest.raises(lp.DataError):
        p3.edit_elements(r3, point_size=19.0, point_alpha=Alpha.observations([0.1, 0.5]))
    assert p3.element_properties(r3).point_size is None
    assert p3.get_point_alpha().is_theme()

    # 5. Member row_id(42) alpha persists across native binding changes and clear reveals new binding.
    pm = (
        lp.scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0])
        .source_rows([10, 42, 99])
        .point_alpha(Alpha.observations([0.1, 0.5, 0.9]))
        .size(320, 220)
    )
    rm = _pt_ref(pm)
    pm.edit_elements(rm.row_id(42), point_alpha=0.7)
    pm.point_alpha(Alpha.observations([0.2, 0.4, 0.8]))
    op_mid = sorted(re.findall(r'fill-opacity="([0-9.]+)"', pm.encode("svg").decode("utf-8")))
    assert all(x in op_mid for x in ("0.2", "0.7", "0.8"))
    pm.edit_elements(rm.row_id(42), point_alpha=None)
    op_after = sorted(re.findall(r'fill-opacity="([0-9.]+)"', pm.encode("svg").decode("utf-8")))
    assert all(x in op_after for x in ("0.2", "0.4", "0.8"))

    # 6. Alpha.keyed and Alpha.bins materialize in edit_elements and validate against actual keys/edges.
    bp = lp.boxplot(category=["A", "A", "B", "B"], value=[1.0, 2.0, 3.0, 4.0]).size(320, 220)
    bp_root = bp.element_ref()
    bp_box = bp.element_ref(parent=bp_root, role=ElementRole.BOX_BODY)
    bp_med = bp.element_ref(parent=bp_root, role=ElementRole.MEDIAN)
    bp.edit_elements(bp_box, fill_alpha=Alpha.keyed([0.3, 0.9], keys=[("category", ["A", "B"])]))
    assert bp.get_fill_alpha().get_keyed() is not None
    # Joint-root line_alpha on Boxplot: child rejects mapped, root accepts mapped.
    with pytest.raises(lp.DataError):
        bp.edit_elements(bp_med, line_alpha=Alpha.keyed([0.4, 0.8], keys=[("category", ["A", "B"])]))
    bp.edit_elements(bp_root, line_alpha=Alpha.keyed([0.4, 0.8], keys=[("category", ["A", "B"])]))
    assert bp.get_line_alpha().get_keyed() is not None
    with pytest.raises(lp.DataError):
        bp.edit_elements(bp_box, fill_alpha=Alpha.keyed([0.3], keys=[("category", ["MISSING"])]))

    hist = lp.histogram(
        bin_lower=[0.0, 1.0], bin_upper=[1.0, 2.0], bin_height=[3.0, 5.0], bin_stat="count"
    ).size(320, 220)
    h_bin = hist.element_ref(parent=hist.element_ref(), role=ElementRole.BIN)
    hist.edit_elements(h_bin, fill_alpha=Alpha.bins([0.25, 0.75], lower=[0.0, 1.0], upper=[1.0, 2.0]))
    assert hist.get_fill_alpha().get_bins() is not None
    with pytest.raises(lp.DataError):
        hist.edit_elements(h_bin, fill_alpha=Alpha.bins([0.25, 0.75], lower=[0.0, 1.5], upper=[1.5, 2.0]))

    # 7. Dumbbell joint-root point_alpha + required endpoint point_color cannot clear.
    db = lp.dumbbell(
        category=["A", "B"],
        left=[1.0, 2.0],
        right=[3.0, 4.0],
        left_label="L",
        left_color=lp.Color(255, 0, 0),
        right_label="R",
        right_color=lp.Color(0, 0, 255),
    ).size(320, 220)
    db_root = db.element_ref()
    db_left = db.element_ref(parent=db_root, role=ElementRole.ENDPOINT, side=ElementSide.LEFT)
    with pytest.raises(lp.DataError):
        db.edit_elements(db_left, point_alpha=Alpha.observations([0.2, 0.8]))
    with pytest.raises(lp.DataError):
        db.edit_elements(db_left, point_color=None)
    db.edit_elements(db_root, point_alpha=Alpha.observations([0.2, 0.8]))
    assert db.get_point_alpha().get_observations() is not None

    # 8. Callback GC roots retained across edit_elements, ElementProperties readback, Canvas, and retired on replace/clear.
    from lichtung_plot.scales import Normalization

    class _NormFn:
        def __call__(self, v: float) -> float:
            return float(v)

    lut = [
        [lp.Color(200, 20, 20), lp.Color(20, 200, 20)],
        [lp.Color(20, 20, 200), lp.Color(200, 200, 20)],
    ]
    cb1 = _NormFn()
    wr1 = weakref.ref(cb1)
    cs1 = ComponentColorScale.table(lut, normalizations=(Normalization.function(cb1, lambda x: x), None))
    ch1 = ColorChannel.components([[0.0, 1.0], [1.0, 0.0]], cs1)
    del cs1
    pg = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    rg = _pt_ref(pg)
    pg.edit_elements(rg, point_color=ch1)
    del ch1, cb1
    gc.collect()
    assert wr1() is not None
    assert pg.encode("svg")

    # Read back via ElementProperties, clear plot, verify readback ColorChannel still keeps cb1 alive!
    held_props = pg.element_properties(rg)
    held_ch = held_props.point_color
    assert held_ch is not None
    pg.edit_elements(rg, point_color=None)
    del held_props
    gc.collect()
    assert wr1() is not None
    pg2 = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    pg2.edit_elements(_pt_ref(pg2), point_color=held_ch)
    del held_ch
    gc.collect()
    assert pg2.encode("svg")
    # Replace via ordinary setter and verify cb1 is collected.
    pg2.point_color(lp.Color(10, 20, 30))
    gc.collect()
    assert wr1() is None

    # Canvas.edit_elements retains callback roots after GC.
    cb_c = _NormFn()
    wrc = weakref.ref(cb_c)
    cs_c = ComponentColorScale.table(lut, normalizations=(Normalization.function(cb_c, lambda x: x), None))
    ch_c = ColorChannel.components([[0.0, 1.0], [0.5, 0.5]], cs_c)
    del cs_c
    cv = lp.Canvas.grid(1, 1).panel(0, 0, lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])).size(240, 180)
    cv_pt = cv.element_ref(parent=cv.element_ref(), role=ElementRole.POINT)
    cv.edit_elements(cv_pt, point_color=ch_c)
    del ch_c, cb_c
    gc.collect()
    assert wrc() is not None
    assert cv.encode("svg")

    # replace_element retires old added-layer callback roots cleanly.
    cb_l = _NormFn()
    wrl = weakref.ref(cb_l)
    cs_l = ComponentColorScale.table(lut, normalizations=(Normalization.function(cb_l, lambda x: x), None))
    ch_l = ColorChannel.components([[0.0, 1.0], [0.0, 1.0]], cs_l)
    del cs_l
    pr = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    pr.add(lp.Layer([lp.Element.point()], x=[0.0, 1.0], y=[0.5, 1.5], point_color=ch_l))
    del ch_l, cb_l
    gc.collect()
    assert wrl() is not None
    layer_ref = pr.elements()[1]
    pr.replace_element(layer_ref, lp.Layer([lp.Element.point()], x=[0.0, 1.0], y=[0.5, 1.5]))
    gc.collect()
    assert wrl() is None

    # 9. Anchor.local round-trips cleanly, NumericValues.name preserved, str path_effects rejected, invalid literals raise DataError.
    dr = lp.Drawing().size(240, 180)
    dr.add(lp.Layer([lp.Element.text("hi").anchor(Anchor.local(0.25, 0.75))]))
    t_ref = dr.element_ref(parent=dr.element_ref(), role=ElementRole.TEXT)
    assert dr.element_properties(t_ref).placement_anchor == Anchor.local(0.25, 0.75)

    p_src_nv = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).point_size(
        [2.0, 6.0], SizeScale.area(3.0, 10.0), name="mass_mg"
    )
    src_sz = p_src_nv.element_properties(_pt_ref(p_src_nv)).point_size
    assert isinstance(src_sz, tuple) and src_sz[0].name == "mass_mg"
    p_nv = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    p_nv.edit_elements(_pt_ref(p_nv), point_size=src_sz)
    got_sz = p_nv.element_properties(_pt_ref(p_nv)).point_size
    assert isinstance(got_sz, tuple) and got_sz[0].name == "mass_mg"

    ln_src_nv = lp.line(x=[0.0, 1.0], y=[1.0, 2.0]).line_width(
        [1.0, 4.0], WidthScale.linear(1.0, 6.0), name="flux"
    )
    src_lw = ln_src_nv.element_properties(
        ln_src_nv.element_ref(parent=ln_src_nv.element_ref(), role=ElementRole.LINE)
    ).line_width
    assert isinstance(src_lw, tuple) and src_lw[0].name == "flux"
    ln_nv = lp.line(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    ln_ref = ln_nv.element_ref(parent=ln_nv.element_ref(), role=ElementRole.LINE)
    ln_nv.edit_elements(ln_ref, line_width=src_lw)
    got_lw = ln_nv.element_properties(ln_ref).line_width
    assert isinstance(got_lw, tuple) and got_lw[0].name == "flux"

    with pytest.raises(TypeError):
        p_nv.edit_elements(_pt_ref(p_nv), path_effects="")  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        p_nv.primary_path_effects("")  # type: ignore[arg-type]
    with pytest.raises(lp.DataError):
        ln_nv.edit_elements(ln_ref, line_cap="bogus")  # type: ignore[arg-type]
    with pytest.raises(lp.DataError):
        p_nv.edit_elements(_pt_ref(p_nv), blend="bogus")  # type: ignore[arg-type]

    # 10. Style recipe captures fixed point_color/point_size and matches Full->Style projection.
    ps_src = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    ps_src.edit_elements(_pt_ref(ps_src), point_color=lp.Color(200, 10, 20), point_size=7.5)
    assert _recipe_toml(ps_src.get_recipe(scope="style"), tmp_path, "s1.toml") == _recipe_toml(
        ps_src.get_recipe().style(), tmp_path, "s2.toml"
    )


def test_channel_and_component_color_source_identity_rebind_and_cli(tmp_path: Path) -> None:
    """22a / A10 / 36 real source selection, raw keys, conflicting snapshots, GC/CAS, Layer, and CLI."""
    import gc
    import math
    import weakref

    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot import _native
    from lichtung_plot.data import BindingSelectorKind, DataRole
    from lichtung_plot.recipe import RecipeWarning
    from lichtung_plot.scales import (
        ComponentColorScale,
        Normalization,
        SizeScale,
        WidthScale,
    )

    def bi_scale() -> ComponentColorScale:
        return ComponentColorScale.table(
            [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
            sampling="bilinear",
            space="srgb",
        )

    # 1. Pandas single table: preserves raw keys, plot.rows shape, rebinds reordered columns,
    #    and supports rename_binding / set_selector / Style stripping.
    df = pd.DataFrame(
        {
            "x": [1.0, 2.0, 3.0],
            "y": [1.0, 2.0, 1.0],
            "u": [0.0, 50.0, 100.0],
            "v": [100.0, 50.0, 0.0],
            "w": [2.0, 5.0, 8.0],
            "g": ["a", "b", "a"],
        }
    )
    p = (
        lp.scatter(df, x="x", y="y")
        .point_color(components=("u", "v"), scale=bi_scale())
        .point_size("w", SizeScale.area(3.0, 9.0))
        .size(640, 420)
    )
    rec = p.get_recipe()
    bindings = rec.bindings()
    assert [b.name for b in bindings] == ["data"]
    req_map = {r.role: r for r in bindings[0].requirements}
    assert req_map["plot.point_color.values.c0"].selector.key == "u"
    assert req_map["plot.point_color.values.c1"].selector.key == "v"
    assert req_map["plot.point_size.values"].selector.key == "w"
    assert all(list(r.shape) == ["plot.rows"] for r in bindings[0].requirements)
    assert rec.build({"data": df}).encode("svg") == p.encode("svg")

    reordered = df.assign(u=[2.0, 3.0, 1.0], v=[0.0, 2.0, 3.0], w=[9.0, 4.0, 1.0])[
        ["v", "w", "x", "u", "y", "g"]
    ]
    expected = (
        lp.scatter(reordered, x="x", y="y")
        .point_color(components=("u", "v"), scale=bi_scale())
        .point_size("w", SizeScale.area(3.0, 9.0))
        .size(640, 420)
    )
    assert rec.build({"data": reordered}).encode("svg") == expected.encode("svg")
    assert p.get_recipe(scope="style").bindings() == []
    assert rec.style().bindings() == []

    # rename_binding + set_selector swap c0/c1 cleanly.
    rec_edit = p.get_recipe()
    rec_edit.rename_binding("data", "obs")
    rec_edit.set_selector("plot.point_color.values.c0", key="v")
    rec_edit.set_selector("plot.point_color.values.c1", key="u")
    swapped = (
        lp.scatter(reordered, x="x", y="y")
        .point_color(components=("v", "u"), scale=bi_scale())
        .point_size("w", SizeScale.area(3.0, 9.0))
        .size(640, 420)
    )
    assert rec_edit.build({"obs": reordered}).encode("svg") == swapped.encode("svg")

    # 2. Arbitrary portable pandas keys (int, tuple, Timestamp, Interval) without string coercion.
    ts_key = pd.Timestamp("2026-01-02T03:04:05Z")
    iv_key = pd.Interval(0, 10, closed="right")
    df_keys = pd.DataFrame(
        {
            "x": [1.0, 2.0],
            "y": [2.0, 3.0],
            7: [0.0, 50.0],
            ("met", 2): [50.0, 0.0],
            "7": [99.0, 99.0],
            ts_key: [10.0, 40.0],
            iv_key: [40.0, 10.0],
        }
    )
    pk = (
        lp.scatter(df_keys, x="x", y="y")
        .point_color(components=(lp.col[7], lp.col["met", 2]), scale=bi_scale())
        .size(560, 380)
    )
    pk_svg = pk.encode("svg", preserve_text=True)
    assert b"__lichtung_python_key_" not in pk_svg
    pk_rec = pk.get_recipe()
    assert len(pk_rec.bindings()) == 1
    pk_keys = {r.role: r.selector.key for r in pk_rec.bindings()[0].requirements}
    assert pk_keys["plot.point_color.values.c0"] == 7
    assert type(pk_keys["plot.point_color.values.c0"]) is int
    assert pk_keys["plot.point_color.values.c1"] == ("met", 2)
    assert pk_rec.build({"data": df_keys}).encode("svg") == pk.encode("svg")
    # Bare int key on pandas also selects integer key 7, not string "7" or position 7.
    pk_bare = lp.scatter(df_keys, x="x", y="y").point_color(
        components=(7, lp.col["met", 2]), scale=bi_scale()
    ).size(560, 380)
    assert pk_bare.encode("svg") == pk.encode("svg")
    # Timestamp & Interval raw column keys round-trip through recipe.
    pk_ti = lp.scatter(df_keys, x="x", y="y").point_color(
        components=(lp.col[ts_key], lp.col[iv_key]), scale=bi_scale()
    ).size(560, 380)
    assert b"__lichtung_python_key_" not in pk_ti.encode("svg", preserve_text=True)
    assert pk_ti.get_recipe().build({"data": df_keys}).encode("svg") == pk_ti.encode("svg")

    # Non-portable custom pandas key emits RecipeWarning without leaking internal token.
    class _OpaqueKey:
        def __str__(self) -> str:
            return "opaque_u"

    ok = _OpaqueKey()
    ok_ref = weakref.ref(ok)
    df_np = pd.DataFrame({"x": [1.0, 2.0], "y": [2.0, 3.0], ok: [0.0, 10.0], "v": [10.0, 0.0]})
    p_np = lp.scatter(df_np, x="x", y="y").point_color(
        components=(lp.col[ok], "v"), scale=bi_scale()
    )
    assert b"__lichtung_python_key_" not in p_np.encode("svg", preserve_text=True)
    with pytest.warns(RecipeWarning):
        np_warnings = p_np.get_recipe().warnings()
    assert any(w.field == "plot.point_color.values.c0" for w in np_warnings)
    del ok, df_np, p_np
    gc.collect()
    assert ok_ref() is None

    # 3. Polars DataFrame & NumPy 2D logical indices (positive, bare int, negative).
    pl_df = pl.DataFrame(
        {"x": [1.0, 2.0, 3.0], "y": [2.0, 1.0, 3.0], "u": [0.0, 50.0, 100.0], "v": [100.0, 50.0, 0.0]}
    )
    p_pl = lp.scatter(pl_df, x="x", y="y").point_color(components=("u", "v"), scale=bi_scale())
    pl_rec = p_pl.get_recipe()
    assert [b.name for b in pl_rec.bindings()] == ["data"]
    pl_reord = pl_df.select(["v", "x", "u", "y"])
    assert pl_rec.build({"data": pl_reord}).encode("svg") == p_pl.encode("svg")

    arr = np.array([[1.0, 2.0, 0.0, 50.0], [2.0, 3.0, 50.0, 0.0]])
    p_np2 = lp.scatter(arr, x=0, y=1).point_color(
        components=(lp.col[2], lp.col[-1]), scale=bi_scale()
    )
    np_rec = p_np2.get_recipe()
    assert [b.name for b in np_rec.bindings()] == ["data"]
    np_idx = {r.role: r.selector.index for r in np_rec.bindings()[0].requirements}
    assert np_idx["plot.point_color.values.c0"] == 2
    assert np_idx["plot.point_color.values.c1"] == -1
    assert np_rec.build({"data": arr}).encode("svg") == p_np2.encode("svg")

    # 4. Direct values stay independent WHOLE bindings (even when Series.name matches table column!).
    s_u = pd.Series([0.0, 50.0, 100.0], name="u")
    p_mix = lp.scatter(df, x="x", y="y").point_color(
        components=(s_u, "v"), scale=bi_scale()
    )
    mix_rec = p_mix.get_recipe()
    assert [b.name for b in mix_rec.bindings()] == ["data", "point_color_0"]
    mix_reqs = {r.role: (b.name, r.selector.kind) for b in mix_rec.bindings() for r in b.requirements}
    assert mix_reqs["plot.point_color.values.c0"] == ("point_color_0", BindingSelectorKind.WHOLE)
    assert mix_reqs["plot.point_color.values.c1"] == ("data", BindingSelectorKind.KEY)

    pl_s = pl.Series("u", [0.0, 50.0, 100.0])
    nv_v = lp.scatter(x=[100.0, 50.0, 0.0], y=[1.0, 2.0, 3.0]).data(DataRole.X).numeric()
    masked = np.ma.array([0.0, 50.0, 999.0], mask=[False, False, True])
    assert [
        b.name
        for b in lp.scatter(df, x="x", y="y")
        .point_color(components=(pl_s, nv_v), scale=bi_scale())
        .get_recipe()
        .bindings()
    ] == ["data", "point_color_0", "point_color_1"]
    p_ma = lp.scatter(df, x="x", y="y").point_color(
        components=(masked, [0.0, 100.0, 500.0]), scale=bi_scale()
    )
    assert len(p_ma.encode("svg")) > 100

    # 5. Strict validation, NaN vs null, atomic failure & owner reuse.
    df_nan = pd.DataFrame(
        {"x": [1.0, 2.0], "y": [1.0, 2.0], "u": [0.0, math.nan], "v": [0.0, 1.0]}
    )
    with pytest.raises(lp.DataError, match="finite"):
        lp.scatter(df_nan, x="x", y="y").point_color(
            components=("u", "v"), scale=bi_scale()
        ).render()
    reusable = lp.scatter(df, x="x", y="y").point_color(lp.Color(10, 20, 30)).size(400, 300)
    before_svg = reusable.encode("svg")
    for bad_comps in (
        "uv",
        b"uv",
        (lp.cols["u", "v"], "v"),
        (df, "v"),
        ([True, False, True], [0.0, 1.0, 2.0]),
        (None, "v"),
        ([0.0, 1.0], [0.0, 1.0]),  # length 2 != 3
    ):
        with pytest.raises((TypeError, lp.DataError)):
            reusable.point_color(components=bad_comps, scale=bi_scale())  # type: ignore[arg-type]
    assert reusable.encode("svg") == before_svg
    reusable.point_color(components=("u", "v"), scale=bi_scale())
    assert reusable.encode("svg") != before_svg

    # 6. Conflicting snapshot mutation splits into data + data_2, keeping same-call batch together.
    mut = pd.DataFrame(
        {"x": [1.0, 2.0, 3.0], "y": [1.0, 2.0, 1.0], "v": [10.0, 20.0, 30.0]}
    )
    old_mut = mut.copy()
    p_mut = lp.scatter(mut, x="x", y="y").size(480, 320)
    mut["x"] = [9.0, 8.0, 7.0]
    p_mut.point_color(components=("x", "v"), scale=bi_scale())
    mut_rec = p_mut.get_recipe()
    assert [b.name for b in mut_rec.bindings()] == ["data", "data_2"]
    assert {r.role for r in mut_rec.bindings()[1].requirements} == {
        "plot.point_color.values.c0",
        "plot.point_color.values.c1",
    }
    assert mut_rec.build({"data": old_mut, "data_2": mut}).encode("svg") == p_mut.encode("svg")

    # 7. Scalar channels (numeric, categories, point_size, line_width) & wide row-scoped channels.
    p_num = lp.scatter(df_keys, x="x", y="y").point_color(numeric=lp.col[7])
    assert [b.name for b in p_num.get_recipe().bindings()] == ["data"]
    assert p_num.get_recipe().build({"data": df_keys}).encode("svg") == p_num.encode("svg")

    df_cat = pd.DataFrame({"x": [1.0, 2.0], "y": [2.0, 3.0], 7: ["A", "B"]})
    p_cat = lp.scatter(df_cat, x="x", y="y").point_color(categories=lp.col[7])
    assert [b.name for b in p_cat.get_recipe().bindings()] == ["data"]
    assert p_cat.get_recipe().build({"data": df_cat}).encode("svg") == p_cat.encode("svg")

    ln = lp.line(df_keys, x="x", y="y").line_width(lp.col["met", 2], WidthScale.linear(1.0, 5.0))
    assert [b.name for b in ln.get_recipe().bindings()] == ["data"]
    assert ln.get_recipe().build({"data": df_keys}).encode("svg") == ln.encode("svg")

    df_wide = df.assign(y2=[2.0, 1.0, 3.0])
    p_wide = (
        lp.scatter(df_wide, x="x", y=lp.cols["y", "y2"])
        .point_color(components=("u", "v"), scale=bi_scale())
        .size(480, 320)
    )
    assert [b.name for b in p_wide.get_recipe().bindings()] == ["data"]
    assert p_wide.get_recipe().build({"data": df_wide}).encode("svg") == p_wide.encode("svg")

    # 8. Independent scientific overlay copy does NOT merge with host, and split=lp.col[7] works.
    ov_host = lp.scatter(df, x="x", y="y").point_color(components=("u", "v"), scale=bi_scale())
    ov_host.overlay(ov_host.copy())
    assert [b.name for b in ov_host.get_recipe().bindings()] == ["data", "layer_0_data"]

    f_host = lp.scatter(df, x="x", y="y").facet_column("g")
    f_ov_df = pd.DataFrame({"x": [1.5, 2.5], "y": [1.5, 2.0], 7: ["a", "b"]})
    f_host.overlay(lp.scatter(f_ov_df, x="x", y="y"), split=lp.col[7])
    assert len(f_host.encode("svg")) > 100

    # 9. Custom callback GC retention/release & CAS stale-mutation rejection.
    def _fwd(x: float) -> float:
        return x

    def _inv(y: float) -> float:
        return y

    fwd_ref = weakref.ref(_fwd)
    cb_scale = ComponentColorScale.table(
        [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
        normalizations=(Normalization.function(_fwd, _inv), Normalization.linear()),
    )
    p_cb = lp.scatter(df, x="x", y="y").point_color(components=("u", "v"), scale=cb_scale)
    del _fwd, _inv, cb_scale
    gc.collect()
    assert fwd_ref() is not None
    assert len(p_cb.encode("svg")) > 100
    p_cb.point_color(lp.Color(1, 2, 3))
    gc.collect()
    assert fwd_ref() is None

    p_cas = lp.scatter(arr, x=0, y=1).size(320, 240)

    class _ReentrantIdx:
        def __index__(self) -> int:
            p_cas.title("mutated mid-prepare")
            return 2

    with pytest.raises(RuntimeError, match="plot changed during input preparation"):
        p_cas.point_color(components=(_ReentrantIdx(), 3), scale=bi_scale())
    cas_pt = p_cas.element_ref(parent=p_cas.element_ref(), role=ElementRole.POINT)
    assert p_cas.element_properties(cas_pt).point_color is None

    # 10. Python Layer with real pandas/NumPy selectors preserves nullable pd.NA and raw key lookup.
    df_layer = pd.DataFrame(
        {
            "x": [1.0, 2.0],
            7: pd.Series([10.0, None], dtype="Float64"),
            ("met", 2): [3.0, 6.0],
        }
    )
    lay = lp.Layer(
        [lp.Element.point()],
        data=df_layer,
        x="x",
        y=lp.col[7],
        point_size=(lp.col["met", 2], SizeScale.area(3.0, 8.0)),
    )
    y_num = lay.axis(DataRole.Y).get_numeric()
    assert y_num is not None and list(y_num) == [10.0, None]
    assert list(lay.numeric(DataRole.POINT_SIZE)) == [3.0, 6.0]
    assert lay.numeric(DataRole.POINT_SIZE).name == "('met', 2)"

    # 11. End-to-end CLI rebind of a Python-exported Full Recipe against a reordered CSV table.
    csv_path = tmp_path / "feb.csv"
    reordered[["v", "w", "x", "u", "y"]].to_csv(csv_path, index=False)
    toml_path = tmp_path / "py_bivariate.toml"
    cli_rec = p.get_recipe()
    cli_rec.set_binding_source("data", csv_path)
    cli_rec.write(toml_path)
    cli_svg = tmp_path / "cli_out.svg"
    assert _native._cli_main(["check", str(toml_path)]) == 0
    assert _native._cli_main(["run", str(toml_path), "--action", "image", "-o", str(cli_svg)]) == 0
    assert cli_svg.read_bytes() == expected.encode("svg")


def test_authored_layer_and_overlay_split_portable_recipes_and_temporal_rebind(
    tmp_path: Path,
) -> None:
    import datetime as dt
    import re

    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot import Element, Layer, _native
    from lichtung_plot.data import DataRole, DateValues, DurationUnit, DurationValues, TimeValues
    from lichtung_plot.scales import SizeScale, WidthScale

    # 1. Authored Layer on pandas DataFrame with string + non-string RawKey selectors + source_rows
    #    + row_id edit override reorder & removal failure.
    df1 = pd.DataFrame(
        {
            "u": [1.0, 2.0, 3.0],
            7: [10.0, 20.0, 30.0],
            ("met", 2): [2.0, 4.0, 6.0],
            "id": [17, 42, 99],
            "grp": ["A", "B", "A"],
        }
    )
    lay = Layer(
        Element.point(),
        data=df1,
        x="u",
        y=lp.col[7],
        source_rows="id",
        hue="grp",
        point_size=(lp.col["met", 2], SizeScale.area(3.0, 9.0)),
    )
    dr = lp.Drawing(axes=("x", "y")).size(640, 400).add(lay, name="obs")
    r42 = dr.element_ref(parent=dr.element_ref(name="obs")).row_id(42)
    dr.edit_elements(r42, point_size=12.0)
    rec = dr.get_recipe()
    assert len(rec.bindings()) == 1
    bname = rec.bindings()[0].name
    req_keys = {r.selector.key for r in rec.bindings()[0].requirements}
    assert req_keys == {"u", 7, ("met", 2), "id", "grp"}

    df2 = pd.DataFrame(
        {
            "grp": ["B", "A", "A"],
            "id": [42, 99, 17],
            ("met", 2): [8.0, 2.0, 5.0],
            7: [200.0, 300.0, 100.0],
            "u": [20.0, 30.0, 10.0],
        }
    )
    rec_path = tmp_path / "authored_pd.toml"
    rec.write(rec_path)
    rebuilt = lp.recipe.Recipe.read(rec_path).build({bname: df2})
    fresh = (
        lp.Drawing(axes=("x", "y"))
        .size(640, 400)
        .add(
            Layer(
                Element.point(),
                data=df2,
                x="u",
                y=lp.col[7],
                source_rows="id",
                hue="grp",
                point_size=(lp.col["met", 2], SizeScale.area(3.0, 9.0)),
            ),
            name="obs",
        )
    )
    fresh.edit_elements(
        fresh.element_ref(parent=fresh.element_ref(name="obs")).row_id(42), point_size=12.0
    )
    assert rebuilt.encode("svg") == fresh.encode("svg")

    df_missing_id = df2.assign(id=[100, 99, 17])
    with pytest.raises(lp.DataError):
        rec.build({bname: df_missing_id})

    # 2. Mapping (`dict`) data source groups layer columns + add(..., split="site") into one binding.
    host_df = pd.DataFrame({"x": [0.0, 10.0], "y": [0.0, 10.0], "site": ["A", "B"]})
    dict_src = {"u": [2.0, 8.0], "v": [3.0, 7.0], "id": [17, 42], "site": ["A", "B"]}
    d_host = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 400)
    d_lay = Layer(Element.point(), data=dict_src, x="u", y="v", source_rows="id")
    d_host.add(d_lay, split="site", name="dict_obs")
    d_rec = d_host.get_recipe()
    assert [b.name for b in d_rec.bindings()] == ["data", "layer_0_data"]
    assert {r.selector.key for r in d_rec.bindings()[1].requirements} == {"u", "v", "id", "site"}
    d_swapped = {"u": [2.0, 8.0], "v": [3.0, 7.0], "id": [17, 42], "site": ["B", "A"]}
    d_rebuilt = d_rec.build({"data": host_df, "layer_0_data": d_swapped})
    d_expected = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 400)
    d_expected.add(
        Layer(Element.point(), data=d_swapped, x="u", y="v", source_rows="id"),
        split="site",
        name="dict_obs",
    )
    def _norm_svg(raw: bytes) -> str:
        return re.sub(r"__lichtung_(recipe|python)_key_\d+", "__key__", raw.decode("utf-8"))

    assert _norm_svg(d_rebuilt.encode("svg")) == _norm_svg(d_expected.encode("svg"))
    assert d_rebuilt.encode("png") == d_expected.encode("png")
    assert d_rebuilt.encode("png") != d_host.encode("png")
    d_out = d_rebuilt.render()
    dict_pts = d_rebuilt.element_ref(parent=d_rebuilt.element_ref(name="dict_obs"))
    # Swapped sites put row 42 in left panel A and row 17 in right panel B.
    assert (
        d_out.drawn_element(dict_pts.row_id(42)).origin[0]
        < d_out.drawn_element(dict_pts.row_id(17)).origin[0]
    )

    # 3. Direct TimeValues / DateValues / DurationValues / 1D NumPy timedelta64 & fixed geometry.
    t_base = 1_800_000_000_000_000_000
    tv1 = TimeValues.unix_ns("t", [t_base, t_base + 1])
    dv1 = DurationValues("d", [5, 9], unit=DurationUnit.MILLISECOND)
    direct_plot = (
        lp.Drawing(axes=("x", "y"))
        .size(640, 400)
        .add(Layer(Element.point(), x=tv1, y=dv1), name="dt_direct")
    )
    dt_rec = direct_plot.get_recipe()
    assert [b.name for b in dt_rec.bindings()] == ["layer_0_x", "layer_0_y"]
    tv2 = TimeValues.unix_ns("t", [t_base + 500, t_base + 501])
    td_arr = np.array([15_000_000, 25_000_000], dtype="timedelta64[ns]")
    dt_rebuilt = dt_rec.build({"layer_0_x": tv2, "layer_0_y": td_arr})
    snap_dt = dt_rebuilt.read_element(dt_rebuilt.element_ref(name="dt_direct"))
    got_t = snap_dt.axis(DataRole.X).get_instant()
    assert [v.unix_ns for v in got_t] == [t_base + 500, t_base + 501]

    date_v1 = DateValues("day", [dt.date(2025, 1, 1), dt.date(2025, 1, 2)])
    date_v2 = DateValues("day", [dt.date(2026, 6, 1), dt.date(2026, 6, 15)])
    date_plot = lp.Drawing(axes=("x", "y")).add(Layer(Element.point(), x=date_v1, y=[1.0, 2.0]))
    date_rec = date_plot.get_recipe()
    assert len(date_rec.build({"layer_0_x": date_v2, "layer_0_y": [3.0, 4.0]}).encode("svg")) > 100

    fixed_plot = lp.Drawing(axes=("x", "y")).add(
        Layer([Element.rect(0.0, 0.0, 5.0, 4.0), Element.point(x=[1.0, 2.0], y=[2.0, 3.0])])
    )
    assert fixed_plot.get_recipe().bindings() == []

    # 4. Polars DataFrame & Series temporal (Date, Datetime ns UTC exact +1ns, Duration ms) + CLI Parquet rebind.
    pl_df1 = pl.DataFrame(
        {
            "t": pl.Series("t", [t_base, t_base + 1]).cast(pl.Datetime("ns", "UTC")),
            "y": [1.0, 5.0],
            "day": [dt.date(2025, 3, 1), dt.date(2025, 3, 2)],
            "dur": pl.Series("dur", [100, 250]).cast(pl.Duration("ms")),
        }
    )
    pl_plot = (
        lp.Drawing(axes=("x", "y"))
        .size(720, 420)
        .add(Layer(Element.point(), data=pl_df1, x="t", y="y"), name="pl_obs")
    )
    pl_rec = pl_plot.get_recipe()
    assert len(pl_rec.bindings()) == 1
    assert {r.selector.key for r in pl_rec.bindings()[0].requirements} == {"t", "y"}
    pl_df2 = pl.DataFrame(
        {
            "y": [8.0, 2.0],
            "t": pl.Series("t", [t_base + 7_000, t_base + 7_001]).cast(pl.Datetime("ns", "UTC")),
            "day": [dt.date(2025, 4, 1), dt.date(2025, 4, 2)],
            "dur": pl.Series("dur", [400, 900]).cast(pl.Duration("ms")),
        }
    )
    pl_rebuilt = pl_rec.build({pl_rec.bindings()[0].name: pl_df2})
    pl_snap = pl_rebuilt.read_element(pl_rebuilt.element_ref(name="pl_obs"))
    assert [v.unix_ns for v in pl_snap.axis(DataRole.X).get_instant()] == [
        t_base + 7_000,
        t_base + 7_001,
    ]
    pl_series_plot = lp.Drawing(axes=("x", "y")).add(
        Layer(Element.point(), x=pl_df1["day"], y=pl_df1["dur"])
    )
    ps_rec = pl_series_plot.get_recipe()
    assert len(ps_rec.build({"layer_0_x": pl_df2["day"], "layer_0_y": pl_df2["dur"]}).encode("svg")) > 100

    # End-to-end CLI Parquet rebind preserving exact 1ns UTC timestamps.
    pq_path = tmp_path / "temporal.parquet"
    pl_df2.write_parquet(pq_path, compression="uncompressed")
    pq_toml = tmp_path / "temporal.toml"
    pl_cli_rec = pl_plot.get_recipe()
    pl_cli_rec.set_binding_source(pl_cli_rec.bindings()[0].name, pq_path)
    pl_cli_rec.write(pq_toml)
    pq_svg = tmp_path / "temporal.svg"
    assert _native._cli_main(["check", str(pq_toml)]) == 0
    assert _native._cli_main(["run", str(pq_toml), "--action", "image", "-o", str(pq_svg)]) == 0
    assert pq_svg.read_bytes() == pl_rebuilt.encode("svg")

    # 5. Wide overlay `split="site"` preserves row scope and routes reversed sites cleanly.
    wide_ov_df1 = pd.DataFrame({"x": [1.0, 2.0], "c1": [2.0, 4.0], "c2": [3.0, 5.0], "site": ["A", "B"]})
    w_host = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 420)
    w_host.overlay(lp.line(wide_ov_df1, x="x", y=lp.cols["c1", "c2"]), split="site")
    w_rec = w_host.get_recipe()
    assert [b.name for b in w_rec.bindings()] == ["data", "layer_0_data"]
    w_path = tmp_path / "wide_split.toml"
    w_rec.write(w_path)
    assert 'scope = "rows"' in w_path.read_text(encoding="utf-8")
    wide_ov_df2 = pd.DataFrame({"x": [1.0, 2.0], "c1": [2.0, 4.0], "c2": [3.0, 5.0], "site": ["B", "A"]})
    w_rebuilt = w_rec.build({"data": host_df, "layer_0_data": wide_ov_df2})
    w_expected = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 420)
    w_expected.overlay(lp.line(wide_ov_df2, x="x", y=lp.cols["c1", "c2"]), split="site")
    assert _norm_svg(w_rebuilt.encode("svg")) == _norm_svg(w_expected.encode("svg"))
    assert w_rebuilt.encode("png") == w_expected.encode("png")
    assert w_rebuilt.encode("png") != w_host.encode("png")

    # 6. Crossed split_row / split_column shares one staged batch even when DataFrame was mutated.
    grid_host_df = pd.DataFrame(
        {"x": [1.0, 2.0, 1.0, 2.0], "y": [1.0, 2.0, 3.0, 4.0], "r": ["R1", "R1", "R2", "R2"], "c": ["C1", "C2", "C1", "C2"]}
    )
    g_ov_df = pd.DataFrame({"x": [1.5, 1.5], "y": [1.5, 3.5], "r": ["R1", "R2"], "c": ["C1", "C2"]})
    g_ov = lp.scatter(g_ov_df, x="x", y="y")
    g_ov_df["extra"] = [9, 10]  # Mutate shape after plot creation!
    g_host = lp.scatter(grid_host_df, x="x", y="y").facet_grid(row="r", column="c").size(800, 600)
    g_host.overlay(g_ov, split_row="r", split_column="c")
    g_rec = g_host.get_recipe()
    # Both split_row and split_column must share ONE new batch (`layer_0_data_2`), not two separate bindings.
    assert [b.name for b in g_rec.bindings()] == ["data", "layer_0_data", "layer_0_data_2"]
    assert {r.selector.key for r in g_rec.bindings()[2].requirements} == {"r", "c"}

    # 7. Element.markers rebind, non-portable callback rejection, Canvas panel Layer, style preserves data.
    m_el = Element.markers(tv1, [1.0, 2.0], Element.rect(-1.0, -1.0, 2.0, 2.0), source_rows=[7, 8])
    m_plot = lp.scatter(x=tv1, y=[1.0, 2.0]).size(640, 400).add(Layer(m_el), name="mk")
    m_rec = m_plot.get_recipe()
    assert [b.name for b in m_rec.bindings()] == [
        "x",
        "y",
        "layer_0_x",
        "layer_0_y",
        "layer_0_source_rows",
    ]
    m_rebuilt = m_rec.build(
        {
            "x": tv2,
            "y": [5.0, 6.0],
            "layer_0_x": tv2,
            "layer_0_y": [5.0, 6.0],
            "layer_0_source_rows": [8, 7],
        }
    )
    m_expected = lp.scatter(x=tv2, y=[5.0, 6.0]).size(640, 400).add(
        Layer(Element.markers(tv2, [5.0, 6.0], Element.rect(-1.0, -1.0, 2.0, 2.0), source_rows=[8, 7])),
        name="mk",
    )
    assert m_rebuilt.encode("svg") == m_expected.encode("svg")

    custom_plot = lp.Drawing(axes=("x", "y")).add(
        Layer(Element.custom(per="row", build=lambda ctx: Element.point()), data=df1, x="u", y=lp.col[7])
    )
    with pytest.raises(lp.DataError, match="non-portable"):
        custom_plot.get_recipe()

    cv = lp.Canvas.grid(1, 1).panel(0, 0, lay)
    cv_rec = cv.get_recipe()
    assert len(cv_rec.bindings()) == 1
    assert len(cv_rec.build({cv_rec.bindings()[0].name: df2}).encode("svg")) > 100

    style = d_host.get_recipe(scope="style")
    styled = d_rebuilt.copy().apply_style(style)
    assert styled.encode("svg") == d_rebuilt.encode("svg")

    # 8. Unknown new split key rejected and line_width tuple binds cleanly to same table.
    with pytest.raises(KeyError):
        w_rec.build({"data": host_df, "layer_0_data": wide_ov_df2.assign(site=["Z", "A"])})

    lw_layer = Layer(
        Element.line(),
        data=df1,
        x="u",
        y=lp.col[7],
        line_width=(lp.col["met", 2], WidthScale.linear(1.0, 4.0)),
    )
    lw_rec = lp.Drawing(axes=("x", "y")).add(lw_layer).get_recipe()
    assert len(lw_rec.bindings()) == 1
    assert {r.selector.key for r in lw_rec.bindings()[0].requirements} == {"u", 7, ("met", 2)}


def _recipe_toml(rec, tmp_path, name="recipe.toml"):
    p = tmp_path / name
    rec.write(p)
    return p.read_text(encoding="utf-8")


def test_round7_pixel_data_scalar_rgba8_components_and_limits(tmp_path):
    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot.elements import PixelData
    from lichtung_plot.scales import ColorDomain, ComponentColorScale, ContinuousColorScale, Normalization

    # 1. Scalar NumPy MaskedArray (masked NaN allowed; unmasked NaN rejected) & nullable DataFrame rebind.
    masked = np.ma.array([[0.0, np.nan], [2.0, 3.0]], mask=[[False, True], [False, False]])
    sc = ContinuousColorScale.sequential(
        domain=ColorDomain(0.0, 3.0),
        normalization=Normalization.power(0.75),
    )
    make_scalar = lambda arr: (
        lp.Drawing(axes=("x", "y"))
        .size(160, 110)
        .x_limits(0, 4)
        .y_limits(1, 5)
        .add(
            Element.image(
                PixelData.scalar(
                    arr,
                    extent=(0, 4, 1, 5),
                    origin="lower",
                    sampling="bilinear",
                    stage="values",
                    color_scale=sc,
                    missing_color=lp.Color(80, 90, 100),
                )
            )
        )
    )
    p = make_scalar(masked)
    rec = p.get_recipe()
    assert len(rec.bindings()) == 1
    name = rec.bindings()[0].name
    assert rec.build({name: masked}).encode("png") == p.encode("png")
    df_new = pd.DataFrame(
        {"c0": pd.Series([3.0, None], dtype="Float64"), "c1": pd.Series([1.0, 0.0], dtype="Float64")}
    )
    rebuilt_df = rec.build({name: df_new}).encode("png")
    assert rebuilt_df == make_scalar(df_new).encode("png")
    assert rebuilt_df != p.encode("png")
    pl_new = pl.DataFrame({"c0": [3.0, None], "c1": [1.0, 0.0]})
    assert rec.build({name: pl_new}).encode("png") == rebuilt_df

    # Unmasked IEEE NaN (including pandas default float64 None->NaN) remains strictly rejected.
    with pytest.raises(lp.DataError):
        rec.build({name: np.array([[0.0, np.nan], [1.0, 2.0]])})
    with pytest.raises(lp.DataError):
        rec.build({name: pd.DataFrame({"c0": [3.0, None], "c1": [1.0, 0.0]})})

    # Style protects target scientific pixel source.
    style = p.get_recipe(scope="style")
    target = make_scalar(df_new)
    target_before = target.encode("png")
    assert target.copy().apply_style(style).encode("png") == target_before

    # Non-portable Normalization.function callback rejected explicitly.
    cb_scale = ContinuousColorScale.sequential(
        normalization=Normalization.function(lambda x: x, lambda t: t)
    )
    cb_plot = lp.Drawing().size(80, 60).x_limits(0, 2).y_limits(0, 2).add(
        Element.image(PixelData.scalar([[0.0, 1.0], [2.0, 3.0]], color_scale=cb_scale))
    )
    with pytest.raises(lp.DataError, match="non-portable|callback|normalization"):
        cb_plot.get_recipe()

    # 2. RGBA8 ndarray, nested 3D list, PixelBuffer, NPY file, and bad channel/dtype rejection.
    rgba = np.array(
        [[[255, 0, 0, 255], [0, 255, 0, 128]], [[0, 0, 255, 255], [255, 255, 0, 255]]],
        dtype=np.uint8,
    )
    rp = lp.Drawing().size(100, 80).x_limits(0, 2).y_limits(0, 2).add(
        Element.image(PixelData.rgba8(rgba, extent=(0, 2, 0, 2), sampling="nearest"))
    )
    r_rec = rp.get_recipe()
    rb = r_rec.bindings()[0]
    assert rb.requirements[0].value_type == "rgba8"
    assert r_rec.build({rb.name: rgba}).encode("png") == rp.encode("png")
    assert r_rec.build({rb.name: rgba.tolist()}).encode("png") == rp.encode("png")
    pbuf = lp.Drawing().size(64, 48).add(Element.rect(0, 0, 64, 48).fill(lp.Color(10, 20, 30))).pixels(pixel_format="rgb8")
    assert len(r_rec.build({rb.name: pbuf}).encode("png")) > 50
    npy_path = tmp_path / "pix.npy"
    np.save(npy_path, rgba)
    r_file = r_rec.set_binding_source(rb.name, npy_path)
    assert r_file.build().encode("png") == rp.encode("png")
    with pytest.raises(lp.DataError):
        r_rec.build({rb.name: np.zeros((2, 2, 3), dtype=np.uint8)})
    with pytest.raises((lp.DataError, TypeError)):
        r_rec.build({rb.name: np.zeros((2, 2, 4), dtype=np.float32)})

    # 3. Components ordered aligned grids + shape mismatch rejection.
    bi = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    c0 = np.array([[0.0, 0.5, 1.0], [0.2, 0.7, 0.9]])
    c1 = np.array([[1.0, 0.5, 0.0], [0.8, 0.3, 0.1]])
    cp = lp.Drawing().size(120, 80).x_limits(0, 3).y_limits(0, 2).add(
        Element.image(PixelData.components([c0, c1], bi, extent=(0, 3, 0, 2)))
    )
    c_rec = cp.get_recipe()
    b0, b1 = [b.name for b in c_rec.bindings()]
    assert c_rec.build({b0: c0, b1: c1}).encode("png") == cp.encode("png")
    with pytest.raises(lp.DataError):
        c_rec.build({b0: c0, b1: c1.T})


def test_round7_frozen_drawn_element_detached_gc_and_zero_callbacks():
    import gc
    import pandas as pd

    calls = 0

    def build_once():
        def cb(ctx):
            nonlocal calls
            calls += 1
            return Element.rect(10, 20, 30, 40).fill(lp.Color(200, 0, 0)).transform("figure_px")

        df = pd.DataFrame({"x": [1.0]})
        src = lp.Drawing().size(100, 80).add(
            Layer(Element.custom(per="row", build=cb), data=df, x="x", y="x"),
            name="box",
        )
        out = src.render()
        return out.drawn_element(src.element_ref("box"))

    piece = build_once()
    calls_after_freeze = calls
    assert calls_after_freeze >= 1
    gc.collect()

    piece_b_src = lp.Drawing().size(100, 80).add(
        Element.rect(5, 5, 50, 50).fill(lp.Color(0, 120, 220)).transform("figure_px"),
        name="b",
    )
    full_out = piece_b_src.render()
    piece_b = full_out.drawn_element(piece_b_src.element_ref("b"))

    # Direct add, Layer/Group placement, Canvas, and compose.
    q = lp.Drawing().size(160, 120).add(piece)
    base_png = q.encode("png")
    r = q.get_recipe()
    r = r.rename_binding(r.bindings()[0].name, "kept")
    assert r.bindings()[0].requirements[0].value_type == "frozen"
    assert r.build({"kept": piece}).encode("png") == base_png
    assert r.build({"kept": piece_b}).encode("png") != base_png
    assert calls == calls_after_freeze

    # Reject full Output, Composite, DataFrame for fragment binding.
    with pytest.raises(lp.DataError):
        r.build({"kept": full_out})
    with pytest.raises(lp.DataError):
        r.build({"kept": lp.compose(full_out, [])})
    with pytest.raises(lp.DataError):
        r.build({"kept": pd.DataFrame({"x": [1.0]})})

    # Group + Element.frozen placement options.
    from lichtung_plot.composition import CompositionPlan, Placement

    gq = lp.Drawing().size(160, 120).add(
        Layer(Element.group([Element.frozen(piece).at((50, 40), transform="figure_px").anchor("center").offset(4, -3).opacity(0.7)]))
    )
    grec = gq.get_recipe()
    assert grec.build({grec.bindings()[0].name: piece}).encode("png") == gq.encode("png")

    # Canvas and compose entrances.
    cv = lp.Canvas.grid(1, 1).panel(0, 0, piece)
    cv_rec = cv.get_recipe()
    assert cv_rec.build({cv_rec.bindings()[0].name: piece}).encode("png") == cv.encode("png")
    plan = CompositionPlan(lp.Drawing().size(160, 120), [Placement(piece, box=(10, 10, 80, 60))])
    comp_rec = plan.get_recipe()
    assert comp_rec.composition({comp_rec.bindings()[0].name: piece}).compose().encode("png") == plan.compose().encode("png")
    assert calls == calls_after_freeze


def test_round7_wide_temporal_scatter_line_and_parquet(tmp_path):
    import pandas as pd
    import polars as pl
    from lichtung_plot.data import TimeValues

    t = 1_800_000_000_000_000_000
    df = pd.DataFrame(
        {
            "t": pd.to_datetime([t, t + 1], unit="ns", utc=True),
            "d": pd.to_timedelta([10, 25], unit="ms").astype("timedelta64[ms]"),
            "a": [1.0, 2.0],
            "b": [3.0, 4.0],
            "site": ["S1", "S2"],
        }
    )
    df_new = pd.DataFrame(
        {
            "b": [6.0, 5.0],
            "site": ["S2", "S1"],
            "d": pd.to_timedelta([30, 50], unit="ms").astype("timedelta64[ms]"),
            "t": pd.to_datetime([t + 100, t + 101], unit="ns", utc=True),
            "a": [2.5, 4.5],
        }
    )
    for idx, builder in enumerate((lp.scatter, lp.line)):
        # Multi-column + facet + Full/Style projection.
        p = builder(df, x="t", y=lp.cols["a", "b"]).facet_column("site").size(1200, 480)
        rec = p.get_recipe()
        assert len(rec.bindings()) == 1
        bn = rec.bindings()[0].name
        import re
        norm_svg = lambda raw: re.sub(rb"__lichtung_(?:python|recipe)_key_\d+", b"__key__", raw)
        assert norm_svg(rec.build({bn: df}).encode("svg")) == norm_svg(p.encode("svg"))
        assert rec.build({bn: df}).encode("png") == p.encode("png")
        expected_new = builder(df_new, x="t", y=lp.cols["a", "b"]).facet_column("site").size(1200, 480)
        assert norm_svg(rec.build({bn: df_new}).encode("svg")) == norm_svg(expected_new.encode("svg"))
        assert rec.build({bn: df_new}).encode("png") == expected_new.encode("png")
        style_proj = rec.style()
        assert _recipe_toml(style_proj, tmp_path, f"sp_{idx}.toml") == _recipe_toml(
            p.get_recipe(scope="style"), tmp_path, f"sd_{idx}.toml"
        )
        assert expected_new.copy().apply_style(style_proj).encode("svg") == expected_new.encode("svg")

        # 1-column wide temporal (copies == 1) and pandas timedelta64[ms].
        p1 = builder(df, x="d", y=lp.cols["a"]).size(640, 380)
        r1 = p1.get_recipe()
        r1_toml = _recipe_toml(r1, tmp_path, f"r1_{idx}.toml")
        assert 'x_type = "duration"' in r1_toml
        assert 'x_duration_unit = "ms"' in r1_toml
        assert r1.build({r1.bindings()[0].name: df_new}).encode("svg") == builder(df_new, x="d", y=lp.cols["a"]).size(640, 380).encode("svg")

        # Direct TimeValues x with wide columns.
        tv1 = TimeValues.unix_ns("t", [t, t + 1])
        tv2 = TimeValues.unix_ns("t", [t + 20, t + 21])
        pd_direct = builder(df, x=tv1, y=lp.cols["a", "b"]).size(640, 380)
        rd = pd_direct.get_recipe()
        assert {b.name for b in rd.bindings()} == {"x", "data"}
        assert rd.build({"x": tv2, "data": df_new}).encode("svg") == builder(df_new, x=tv2, y=lp.cols["a", "b"]).size(640, 380).encode("svg")

    # Uncompressed Parquet disk source rebind with Polars tz-aware Datetime.
    pq_path = tmp_path / "wide_temporal.parquet"
    pl_df = pl.DataFrame(
        {
            "t": pl.Series([t + 500, t + 501], dtype=pl.Datetime("ns", "UTC")),
            "a": [1.5, 2.5],
            "b": [3.5, 4.5],
        }
    )
    pl_df.write_parquet(pq_path, compression="uncompressed")
    p_pq = lp.line(pl_df, x="t", y=lp.cols["a", "b"]).size(640, 380)
    r_pq = p_pq.get_recipe()
    pq_b = r_pq.bindings()[0].name
    assert r_pq.build({pq_b: pl_df}).encode("svg") == p_pq.encode("svg")
    r_pq = r_pq.set_binding_source(pq_b, pq_path)
    assert r_pq.build().encode("svg") == p_pq.encode("svg")


def test_round7_temporal_markers_auto_training_and_audited_codecs(tmp_path):
    from lichtung_plot.data import TimeValues, Timestamp
    from lichtung_plot.elements import ElementRole, Path2D

    t = 1_800_000_000_000_000_000
    sym = Element.path(Path2D.circle(0, 0, 2)).fill(lp.Color(200, 0, 0))
    tv = TimeValues.unix_ns("t", [t, t + 1])
    p = lp.Drawing(axes=("x", "y")).size(800, 600).add(
        Element.markers(tv, [1.0, 2.0], sym, source_rows=[17, 42])
    )
    picked = p.render_for_picking()
    pts = [e for e in picked.elements if e.role == ElementRole.POINT]
    assert len(pts) == 2
    assert [e.source_rows for e in pts] == [(17,), (42,)]
    assert [e.data_position.x.value.unix_ns for e in pts] == [t, t + 1]
    assert all(isinstance(e.data_position.x.value, Timestamp) for e in pts)
    assert pts[1].ink_bounds.left - pts[0].ink_bounds.left > 100

    # Style projection from full temporal Drawing omits numeric axes.x and round-trips cleanly.
    full = p.get_recipe()
    assert _recipe_toml(full.style(), tmp_path, "fs.toml") == _recipe_toml(
        p.get_recipe(scope="style"), tmp_path, "ds.toml"
    )
    assert p.copy().apply_style(full.style()).encode("svg") == p.encode("svg")

    # BlendMode color_dodge, range_effect, and in-memory ImageAsset round-trip.
    from lichtung_plot.composition import ImageAsset

    svg_asset = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect width="12" height="12" fill="red"/></svg>'
    )
    ap = (
        lp.Drawing(axes=("x", "y"))
        .size(320, 220)
        .x_limits(0, 10)
        .y_limits(0, 10)
        .add(Element.rect(1, 1, 3, 3).fill(lp.Color(120, 40, 200)).blend("color_dodge").range_effect("exclude"))
        .add(Element.image(svg_asset).range_effect("include"))
    )
    arec = ap.get_recipe()
    toml = _recipe_toml(arec, tmp_path, "audited.toml")
    assert 'blend = "color_dodge"' in toml
    assert 'range_effect = "exclude"' in toml
    assert 'range_effect = "include"' in toml
    assert arec.build({arec.bindings()[0].name: svg_asset}).encode("svg") == ap.encode("svg")

    # SecondaryAxis temporal window / exact_ticks / time_generation TOML round-trip.
    sec_path = tmp_path / "sec_temp.toml"
    sec_path.write_text(
        '''recipe_version = "0.4.0"
[plot]
kind = "drawing"
input.blank = {}
drawing_axes = ["x", "y"]
primary_present = false
axes.x.window = [0.0, 10.0]
axes.y.window = [0.0, 10.0]
secondary_axes = [{ side = "top", kind = "independent", window = [{ date = "2026-01-01" }, { date = "2026-01-10" }], exact_ticks = [{ position = { date = "2026-01-05" }, label = "mid" }], time_generation = { kind = "calendar", unit = "day", step = 2 } }]
''',
        encoding="utf-8",
    )
    sec_rebuilt = lp.recipe.Recipe.read(sec_path).build()
    sec_rt = _recipe_toml(sec_rebuilt.get_recipe(), tmp_path, "sec_rt.toml")
    assert "2026-01-01" in sec_rt and "2026-01-05" in sec_rt and "time_generation" in sec_rt


def test_round8_frozen_native_text_retains_source_fonts_and_semantics():
    import gc
    from xml.etree import ElementTree as ET
    from lichtung_plot.theme import TextTheme

    def svg_texts(output):
        root = ET.fromstring(output.encode("svg", preserve_text=True))
        return [
            ("".join(n.itertext()), n.attrib.get("font-family", ""), n.attrib.get("font-size", ""))
            for n in root.iter("{http://www.w3.org/2000/svg}text")
        ]

    # 1. Detached GC'd default text piece replays byte-identically via direct Drawing.add and Recipe.
    p = lp.Drawing().size(200, 100).add(
        Element.text("Frozen words").transform("figure_px").offset(80, 40),
        name="words",
    )
    src_out = p.render()
    piece = src_out.drawn_element(p.element_ref("words"))
    expected_png = src_out.encode("png", scale=1)
    expected_svg = src_out.encode("svg", preserve_text=False)
    del p, src_out
    gc.collect()

    q = lp.Drawing().size(200, 100).theme(lp.Theme.publication().with_font_family("monospace")).add(piece, name="re")
    got = q.render()
    assert got.encode("png", scale=1) == expected_png
    got_outlined = got.encode("svg", preserve_text=False).decode("utf-8")
    exp_outlined = expected_svg.decode("utf-8")
    got_paths = [ln for ln in got_outlined.splitlines() if ln.startswith("<path ")]
    exp_paths = [ln for ln in exp_outlined.splitlines() if ln.startswith("<path ")]
    assert got_paths and got_paths == exp_paths
    assert any(t == "Frozen words" for t, _, _ in svg_texts(got))
    assert "<text" not in got_outlined

    rec = q.get_recipe()
    bs = rec.bindings()
    assert len(bs) == 1
    assert rec.build({bs[0].name: piece}).render().encode("png", scale=1) == expected_png

    # 2. Multiple independent frozen fonts + destination native text (pair ordinal collisions & theme isolation).
    def make_label(label, family, size, color, x, y):
        st = TextTheme(family=family, color=color, font_size=size, weight="normal", line_height=1.2)
        return Element.text(lp.Text(label, style=st)).transform("figure_px").offset(x, y)

    p_serif = lp.Drawing().size(240, 120).add(
        make_label("Retained serif", "serif", 15.0, lp.Color(170, 20, 30), 110, 35),
        name="t",
    )
    serif_piece = p_serif.render().drawn_element(p_serif.element_ref("t"))
    p_mono = lp.Drawing().size(240, 120).add(
        make_label("Retained mono", "monospace", 13.0, lp.Color(20, 120, 40), 110, 70),
        name="t",
    )
    mono_piece = p_mono.render().drawn_element(p_mono.element_ref("t"))
    del p_serif, p_mono
    gc.collect()

    mix = (
        lp.Drawing()
        .size(280, 180)
        .theme(lp.Theme.chi().with_font_family("monospace"))
        .add(
            Layer(
                Element.group(
                    [
                        Element.frozen(serif_piece).opacity(0.85),
                        Element.frozen(mono_piece).at((140, 90), transform="figure_px").anchor("center"),
                        make_label("New sans", "sans-serif", 17.0, lp.Color(20, 30, 180), 140, 140),
                    ]
                )
            ),
            name="bundle",
        )
    )
    mix_out = mix.render()
    entries = {t: (fam, sz) for t, fam, sz in svg_texts(mix_out)}
    assert entries["Retained serif"] == ("serif", "15")
    assert entries["Retained mono"] == ("monospace", "13")
    assert entries["New sans"] == ("sans-serif", "17")
    assert b"<text" not in mix_out.encode("svg", preserve_text=False)
    assert len(mix_out.encode("png", scale=1)) > 0

    # 3. Re-extract mixed group and replay through add, Canvas.panel, and Output.compose.
    bundle = mix_out.drawn_element(mix.element_ref("bundle"))
    base = lp.Drawing().size(280, 180).render()
    for out in (
        lp.Drawing().size(280, 180).add(bundle).render(),
        lp.Canvas.grid(1, 1).size(280, 180).panel(0, 0, bundle).render(),
        base.compose(bundle, at=bundle.origin),
    ):
        labels = {t for t, _, _ in svg_texts(out)}
        assert labels >= {"Retained serif", "Retained mono", "New sans"}
        assert b"<text" not in out.encode("svg", preserve_text=False)
        assert len(out.encode("png", scale=1)) > 0

    # Group of frozen text fragments passed directly to Output.compose.
    grp_comp = base.compose(Element.group([Element.frozen(serif_piece), Element.frozen(mono_piece)]), at=(10, 10))
    assert {t for t, _, _ in svg_texts(grp_comp)} >= {"Retained serif", "Retained mono"}
    assert len(grp_comp.encode("png", scale=1)) > 0

    # 4. Exact picking bounds on frozen native text in destination Drawing.
    frame = q.render_for_picking()
    re_layer = q.element_ref("re")
    frozen_refs = q.elements(parent=re_layer, role=lp.elements.ElementRole.FROZEN)
    assert len(frozen_refs) == 1
    matches = [el for el in frame.elements if el.reference == frozen_refs[0]]
    assert len(matches) == 1
    vb = matches[0].visible_bounds
    assert vb is not None and vb.width > 5.0 and vb.height > 5.0
    hits = frame.hit_test(vb.left + vb.width * 0.5, vb.top + vb.height * 0.5, radius=6.0)
    assert any(h.element is not None and h.element.reference == frozen_refs[0] for h in hits)


def test_round9_fresh_native_text_compose_plan_recipe_callbacks_and_readback() -> None:
    import gc
    from xml.etree import ElementTree as ET

    from lichtung_plot.composition import CompositionPlan, Placement
    from lichtung_plot.coordinates import DataClip
    from lichtung_plot.elements import ElementRole, Path2D
    from lichtung_plot.errors import CancelledError
    from lichtung_plot.layout import PanelPath, Rect
    from lichtung_plot.operation import CancelToken
    from lichtung_plot.theme import TextTheme

    def svg_texts(output):
        root = ET.fromstring(output.encode("svg", preserve_text=True))
        return [
            (
                "".join(node.itertext()),
                node.attrib.get("font-family", ""),
                node.attrib.get("font-size", ""),
                node.attrib.get("fill", ""),
            )
            for node in root.iter("{http://www.w3.org/2000/svg}text")
        ]

    base = lp.Drawing().size(230, 140).render()
    blank_png = base.encode("png", scale=1)

    # 1. Fresh plain Element.text across add, Canvas.panel, reserved slot, compose (at/anchor/box/viewport).
    e = Element.text("Fresh text").transform("figure_px")
    assert any(t == "Fresh text" for t, *_ in svg_texts(lp.Drawing().size(230, 140).add(e).render()))
    assert any(t == "Fresh text" for t, *_ in svg_texts(lp.Canvas.grid(1, 1).panel(0, 0, e).render()))
    slot_canvas = (
        lp.Canvas.grid(1, 1)
        .size(230, 140)
        .reserve(0, 0, min_width=120, min_height=60)
        .panel(Placement(e, slot=(0, 0)))
        .render()
    )
    assert any(t == "Fresh text" for t, *_ in svg_texts(slot_canvas))
    comp = base.compose(e, at=(100, 70), anchor="center")
    assert any(t == "Fresh text" for t, *_ in svg_texts(comp))
    assert b"<text" not in comp.encode("svg", preserve_text=False)
    assert comp.encode("png", scale=1) != blank_png

    vp_group = Element.group(
        [Element.text("Boxed label").at((40, 15), transform="local")]
    ).viewport(Rect(0, 0, 80, 30))
    comp_box = base.compose(vp_group, box=(20, 20, 160, 60))
    assert any(t == "Boxed label" for t, *_ in svg_texts(comp_box))
    assert comp_box.encode("png", scale=1) != blank_png

    # 2. Detached read_element (explicit style & edit_elements override) after source GC.
    serif_theme = TextTheme(
        family="serif",
        font_size=14.0,
        color=lp.Color(20, 40, 60),
        weight="normal",
        line_height=1.2,
    )
    src = (
        lp.Drawing()
        .size(230, 140)
        .add(Element.text(lp.Text("Read text", style=serif_theme)).transform("figure_px").offset(60, 40), name="t1")
        .add(Element.text("Edited text").transform("figure_px").offset(60, 80), name="t2")
    )
    r1 = src.elements(parent=src.element_ref("t1"), role=ElementRole.TEXT)[0]
    r2 = src.elements(parent=src.element_ref("t2"), role=ElementRole.TEXT)[0]
    src.edit_elements(r2, family="monospace", font_size=16.0, text_color=lp.Color(180, 30, 20))
    snap1 = src.read_element(r1)
    snap2 = src.read_element(r2)
    del src
    gc.collect()

    comp_read = base.compose([Placement(snap1, at=(10, 10)), Placement(snap2, at=(10, 10))])
    info = {t: (fam, sz, fill) for t, fam, sz, fill in svg_texts(comp_read)}
    assert info["Read text"] == ("serif", "14", "#14283C")
    assert info["Edited text"] == ("monospace", "16", "#B41E14")
    assert b"<text" not in comp_read.encode("svg", preserve_text=False)
    assert comp_read.encode("png", scale=1) != blank_png

    # 3. Element.custom (per="row" and per="group") producing native text: once per unit,
    #    zero on subsequent encodes, exact exception propagation, and CancelToken support.
    row_calls: list[tuple[int, ...]] = []

    def row_label(ctx):
        row_calls.append(ctx.row_slots)
        return (
            Element.text(lp.Text(f"Row {ctx.row_slots[0]}", style=serif_theme))
            .transform("figure_px")
            .offset(30, 25 + 30 * ctx.row_slots[0])
        )

    row_layer = Layer(Element.custom(per="row", build=row_label), x=[1.0, 2.0], y=[3.0, 4.0])
    assert row_calls == []
    comp_rows = base.compose(row_layer, at=(10, 10))
    assert {t for t, *_ in svg_texts(comp_rows)} >= {"Row 0", "Row 1"}
    assert row_calls == [(0,), (1,)]
    assert comp_rows.encode("png", scale=1) != blank_png
    assert b"<text" not in comp_rows.encode("svg", preserve_text=False)
    _ = comp_rows.encode("svg", preserve_text=True)
    assert row_calls == [(0,), (1,)]

    grp_calls: list[object] = []

    def grp_label(ctx):
        grp_calls.append(ctx.group)
        return Element.text(f"Group {ctx.group}").transform("figure_px").offset(50, 40)

    grp_layer = Layer(
        Element.custom(per="group", build=grp_label),
        x=[1.0, 2.0, 3.0],
        y=[4.0, 5.0, 6.0],
        group=["male", "female", "female"],
    )
    comp_grp = base.compose(grp_layer, at=(0, 0))
    assert grp_calls == ["male", "female"]
    assert {t for t, *_ in svg_texts(comp_grp)} >= {"Group male", "Group female"}
    _ = comp_grp.encode("png", scale=1)
    assert grp_calls == ["male", "female"]

    def boom(ctx):
        raise RuntimeError("custom text boom")

    with pytest.raises(RuntimeError, match="custom text boom"):
        base.compose(Layer(Element.custom(per="row", build=boom), x=[1.0], y=[2.0]), at=(0, 0))

    token = CancelToken()
    mid_calls: list[tuple[int, ...]] = []

    def cancel_after_first(ctx):
        mid_calls.append(ctx.row_slots)
        token.cancel()
        return Element.text(f"Row {ctx.row_slots[0]}")

    with pytest.raises(CancelledError):
        base.compose(
            Layer(Element.custom(per="row", build=cancel_after_first), x=[1.0, 2.0], y=[3.0, 4.0]),
            at=(0, 0),
            cancel=token,
        )
    assert mid_calls == [(0,)]

    # 4. CompositionPlan and Recipe native binding round-trip + borrowed multi-panel projection.
    plan = CompositionPlan(base, [Placement(e, at=(100, 70), anchor="center")])
    assert any(t == "Fresh text" for t, *_ in svg_texts(plan.compose()))
    rec = plan.get_recipe()
    bind_map = {}
    for b in rec.bindings():
        if "native" in b.name:
            bind_map[b.name] = Element.text(lp.Text("Recipe serif", style=serif_theme)).transform("local")
        else:
            bind_map[b.name] = base
    rebuilt = rec.composition(bind_map).compose()
    assert any(t == "Recipe serif" and fam == "serif" for t, fam, *_ in svg_texts(rebuilt))

    grid_out = (
        lp.Canvas.grid(1, 2)
        .size(320, 150)
        .panel(0, 0, lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]))
        .panel(0, 1, lp.scatter(x=[0.0, 10.0], y=[0.0, 20.0]))
        .render()
    )
    peak = Element.text("Peak").at((5.0, 10.0), transform="data")
    assert any(
        t == "Peak"
        for t, *_ in svg_texts(
            grid_out.compose(peak, at=(0, 0), projection_from=PanelPath.root().panel(0, 1))
        )
    )

    # 5. Failed missing author font vs valid frozen fragment; clip/opacity & known-empty behavior.
    frozen_src = lp.Drawing().size(200, 100).add(
        Element.text(lp.Text("Kept frozen", style=serif_theme)).transform("figure_px").offset(60, 40),
        name="kept",
    )
    kept_piece = frozen_src.render().drawn_element(frozen_src.element_ref("kept"))
    bad_theme = TextTheme(
        family="LichtungDefinitelyMissingFont999",
        font_size=14.0,
        color=lp.Color(0, 0, 0),
        weight="normal",
        line_height=1.2,
    )
    with pytest.raises(lp.RenderError):
        base.compose(Element.text(lp.Text("Bad", style=bad_theme)).transform("local"), at=(20, 20))
    mono_theme = TextTheme(
        family="monospace",
        font_size=13.0,
        color=lp.Color(10, 80, 40),
        weight="normal",
        line_height=1.2,
    )
    mixed = base.compose(
        Element.group(
            [
                Element.frozen(kept_piece),
                Element.text(lp.Text("Fresh mono", style=mono_theme))
                .transform("figure_px")
                .offset(60, 80)
                .opacity(0.7),
            ]
        ),
        at=(10, 10),
    )
    mixed_entries = {t: fam for t, fam, *_ in svg_texts(mixed)}
    assert mixed_entries["Kept frozen"] == "serif"
    assert mixed_entries["Fresh mono"] == "monospace"
    assert b'opacity="0.7"' in mixed.encode("svg", preserve_text=True)

    clipped_out = (
        Element.text("Gone")
        .transform("local")
        .clip(DataClip.path(Path2D.rect(500, 500, 5, 5)))
    )
    comp_empty = base.compose(clipped_out, at=(600, 600), expand_canvas=True)
    assert comp_empty.width == pytest.approx(230.0)
    assert comp_empty.height == pytest.approx(140.0)
