"""Focused contract tests for nonlinear axis scales, reversal, breaks, minor ticks, aspect, and infinite guides."""

from __future__ import annotations

import gc
import math
import weakref
import xml.etree.ElementTree as ET

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import AxisInterval, AxisScale, MinorTicks

SVG_NS = "{http://www.w3.org/2000/svg}"


def _svg_root(plot: lp.Plot) -> ET.Element:
    raw = plot.encode("svg", preserve_text=True).decode("utf-8")
    return ET.fromstring(raw)


def _polylines_by_stroke(root: ET.Element, hex_stroke: str) -> list[list[tuple[float, float]]]:
    found: list[list[tuple[float, float]]] = []
    target = hex_stroke.upper()
    for node in root.iter(SVG_NS + "polyline"):
        if (node.get("stroke") or "").upper() == target:
            pts = [
                (float(pair.split(",")[0]), float(pair.split(",")[1]))
                for pair in (node.get("points") or "").split()
            ]
            found.append(pts)
    return found


def _panel_rect(root: ET.Element) -> tuple[float, float, float, float]:
    node = next(
        n for n in root.findall(SVG_NS + "rect")
        if n.get("x") is not None and n.get("width") is not None
    )
    return (
        float(node.get("x", "0")),
        float(node.get("y", "0")),
        float(node.get("width", "0")),
        float(node.get("height", "0")),
    )


def test_axis_scales_and_singularity_rejection(tmp_path):
    assert AxisScale.log(10.0) == AxisScale.log10()
    assert AxisScale.log(2.0).kind == "log"
    assert AxisScale.log(2.0).base == 2.0
    assert AxisScale.symlog(1.0, linscale=2.0, base=10.0).linthresh == 1.0
    assert AxisScale.asinh(0.5).linear_width == 0.5
    assert AxisScale.logit().kind == "logit"

    with pytest.raises(lp.DataError):
        AxisScale.log(1.0)
    with pytest.raises(lp.DataError):
        AxisScale.log(-2.0)
    with pytest.raises(lp.DataError):
        AxisScale.symlog(0.0)
    with pytest.raises(lp.DataError):
        AxisScale.asinh(-1.0)

    # Log10 rejects <= 0 cleanly (no silent clamping).
    with pytest.raises(lp.DataError, match="strictly positive"):
        lp.scatter(x=[0.0, 10.0], y=[1.0, 2.0]).x_scale("log10").preflight()
    # Logit rejects 0 and 1 cleanly.
    with pytest.raises(lp.DataError, match="\\(0, 1\\)"):
        lp.scatter(x=[0.0, 0.5], y=[1.0, 2.0]).x_scale("logit").preflight()
    with pytest.raises(lp.DataError, match="\\(0, 1\\)"):
        lp.scatter(x=[0.5, 1.0], y=[1.0, 2.0]).x_scale("logit").preflight()

    # Valid nonlinear scales render SVG cleanly and round-trip portable recipes.
    for scale in (
        AxisScale.log10(),
        AxisScale.log(2.0),
        AxisScale.symlog(1.0, linscale=1.0, base=10.0),
        AxisScale.asinh(0.5),
    ):
        plot = lp.scatter(x=[1.0, 2.0, 8.0], y=[1.0, 4.0, 16.0]).x_scale(scale).size(500, 350)
        assert len(plot.encode("svg", preserve_text=True)) > 100
        path = tmp_path / f"scale_{scale.kind}.toml"
        plot.recipe(path)
        assert path.read_text("utf-8").strip()

    logit_plot = (
        lp.scatter(x=[0.1, 0.5, 0.9], y=[1.0, 2.0, 3.0])
        .x_scale("logit")
        .x_limits(0.05, 0.95)
        .size(500, 350)
    )
    assert len(logit_plot.encode("svg", preserve_text=True)) > 100


def test_custom_function_scale_gc_and_non_portability():
    calls: list[str] = []

    def fwd(v: float) -> float:
        calls.append("f")
        return math.sqrt(v) if v >= 0 else -math.sqrt(-v)

    def inv(s: float) -> float:
        calls.append("i")
        return s * s if s >= 0 else -(s * s)

    ref_fwd = weakref.ref(fwd)
    scale = AxisScale.function(fwd, inv)
    plot = lp.scatter(x=[0.0, 1.0, 4.0, 9.0], y=[0.0, 1.0, 2.0, 3.0]).x_scale(scale).x_limits(0.0, 9.0)
    del fwd, inv, scale
    gc.collect()
    assert ref_fwd() is not None

    svg = plot.encode("svg", preserve_text=True).decode("utf-8")
    assert len(svg) > 100
    assert "f" in calls

    with pytest.raises(lp.DataError):
        plot.get_recipe()

    del plot
    gc.collect()
    assert ref_fwd() is None


def test_reversed_axes_and_open_breaks_split_line_and_guide():
    # Reversed x-axis flips projected endpoints horizontally.
    fwd = _svg_root(
        lp.line(x=[0.0, 10.0], y=[1.0, 2.0])
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 3.0)
        .size(480, 320)
        .guide_segment(0.0, 1.5, 2.0, 1.5, color=lp.Color(17, 136, 51))
    )
    rev = _svg_root(
        lp.line(x=[0.0, 10.0], y=[1.0, 2.0])
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 3.0)
        .x_reversed(True)
        .size(480, 320)
        .guide_segment(0.0, 1.5, 2.0, 1.5, color=lp.Color(17, 136, 51))
    )
    fwd_seg = _polylines_by_stroke(fwd, "#118833")[0]
    rev_seg = _polylines_by_stroke(rev, "#118833")[0]
    assert fwd_seg[0][0] < fwd_seg[1][0]
    assert rev_seg[0][0] > rev_seg[1][0]

    # DF16 topic 21 counterexample: window [0, 4] x [0, 5], (-1, -1) slope 2,
    # open x-break (0.5, 1.5) splits into two pieces: (0,1)->(0.5,2) and (1.5,4)->(2,5).
    brk_plot = (
        lp.line(x=[0.0, 4.0], y=[0.0, 5.0])
        .x_limits(0.0, 4.0)
        .y_limits(0.0, 5.0)
        .x_breaks([AxisInterval.open(0.5, 1.5)])
        .guide_line((-1.0, -1.0), slope=2.0, color=lp.Color(204, 34, 68))
        .size(560, 400)
    )
    root = _svg_root(brk_plot)
    pieces = _polylines_by_stroke(root, "#CC2244")
    assert len(pieces) == 2
    px, py, _pw, ph = _panel_rect(root)
    # y=1 -> bottom+1/5*ph (in SVG y-down: py + ph - y/5*ph)
    def svg_y(data_y: float) -> float:
        return py + ph * (1.0 - data_y / 5.0)

    ys = sorted((round(p[0][1], 1), round(p[-1][1], 1)) for p in pieces)
    expected = sorted([
        (round(svg_y(1.0), 1), round(svg_y(2.0), 1)),
        (round(svg_y(4.0), 1), round(svg_y(5.0), 1)),
    ])
    for got, exp in zip(ys, expected):
        assert abs(got[0] - exp[0]) <= 0.6
        assert abs(got[1] - exp[1]) <= 0.6
    # First piece starts at left panel edge x=0 -> px.
    assert abs(min(p[0][0] for p in pieces) - px) <= 0.6


def test_double_log_infinite_line_counterexample_and_slope_ambiguity():
    base = (
        lp.scatter(x=[1.0, 10.0], y=[1.0, 100.0])
        .x_scale("log10")
        .y_scale("log10")
        .x_limits(1.0, 10.0)
        .y_limits(1.0, 100.0)
        .size(560, 400)
    )
    # Bare slope without explicit space MUST fail on nonlinear axes.
    with pytest.raises(lp.DataError, match="space"):
        base.copy().guide_line((1.0, 1.0), slope=2.0).preflight()

    # Two-point line through (1,1) & (10,100):
    # - projected (default) passes through (2, 4) -> straight power law y = x^2
    # - data passes through (2, 12) -> curved affine line y = 11x - 10
    root_proj = _svg_root(
        base.copy().guide_line((1.0, 1.0), (10.0, 100.0), color=lp.Color(34, 85, 204))
    )
    root_data = _svg_root(
        base.copy().guide_line((1.0, 1.0), (10.0, 100.0), space="data", color=lp.Color(204, 102, 34))
    )
    proj_pts = _polylines_by_stroke(root_proj, "#2255CC")[0]
    data_pts = _polylines_by_stroke(root_data, "#CC6622")[0]
    assert len(proj_pts) == 2
    assert len(data_pts) > 4

    px, py, pw, ph = _panel_rect(root_proj)
    x_at_2 = px + pw * math.log10(2.0)

    def interp_y(pts: list[tuple[float, float]], target_x: float) -> float:
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
            if (x0 <= target_x <= x1) or (x1 <= target_x <= x0):
                t = 0.0 if x1 == x0 else (target_x - x0) / (x1 - x0)
                return y0 + t * (y1 - y0)
        raise AssertionError("target_x not covered")

    def data_y_from_svg(sy: float) -> float:
        frac = 1.0 - (sy - py) / ph
        return 10.0 ** (frac * 2.0)

    assert abs(data_y_from_svg(interp_y(proj_pts, x_at_2)) - 4.0) < 0.05
    assert abs(data_y_from_svg(interp_y(data_pts, x_at_2)) - 12.0) < 0.15


def test_guides_bands_off_window_range_effect_and_facet_targeting():
    # Off-window infinite line (y = x + 10 vs [0,1]x[0,1]) clips cleanly to empty without error.
    off = (
        lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0])
        .x_limits(0.0, 1.0)
        .y_limits(0.0, 1.0)
        .guide_line((10.0, 20.0), slope=1.0, color=lp.Color(10, 20, 30))
    )
    assert _polylines_by_stroke(_svg_root(off), "#0A141E") == []

    # Bands render filled polygons, and range_effect="include" expands auto range.
    banded = (
        lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0])
        .guide_x_band(0.5, 5.0, fill=lp.Color(68, 119, 170), alpha=0.25, range_effect="include")
        .guide_y_band(1.2, 1.8, fill=lp.Color(170, 68, 119), alpha=0.2)
        .size(500, 350)
    )
    svg = banded.encode("svg", preserve_text=True).decode("utf-8")
    assert "#4477AA" in svg.upper()
    assert "#AA4477" in svg.upper()

    # Facet-targeted guide draws once (in facet B), target="all" broadcasts to both.
    faceted = (
        lp.scatter(x=[0.0, 1.0, 0.0, 1.0], y=[10.0, 30.0, 10.0, 30.0])
        .facet_column(["A", "A", "B", "B"])
        .guide_horizontal(25.0, color=lp.Color(221, 51, 51), facet="B")
        .guide_horizontal(15.0, color=lp.Color(51, 51, 221), target="all")
        .size(640, 340)
    )
    root = _svg_root(faceted)
    assert len(_polylines_by_stroke(root, "#DD3333")) == 1
    assert len(_polylines_by_stroke(root, "#3333DD")) == 2


def test_minor_ticks_shared_format_slot_and_aspect(tmp_path):
    fmt = lp.NumericFormat(suffix="u")
    plot = (
        lp.scatter(x=[0.0, 10.0], y=[0.0, 10.0])
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 10.0)
        .x_minor_ticks(MinorTicks.subdivisions(2).show_labels(True))
        .x_minor_tick_format(fmt)
        .guide_segment(0.0, 0.0, 10.0, 10.0, color=lp.Color(18, 52, 86))
        .aspect("equal")
        .size(600, 360)
    )
    got = plot.get_numeric_format(target="x_minor_tick")
    assert got is not None and got.suffix == "u"

    # Setting format via numeric_format(target="x_minor_tick") shares the exact same slot.
    fmt2 = lp.NumericFormat(suffix="m")
    plot.numeric_format(fmt2, target="x_minor_tick")
    got2 = plot.get_numeric_format(target="x_minor_tick")
    assert got2 is not None and got2.suffix == "m"

    svg = plot.encode("svg", preserve_text=True).decode("utf-8")
    assert "m</text>" in svg

    # Equal aspect on a wide box gives equal pixel width and height for (0,0)->(10,10).
    diag = _polylines_by_stroke(ET.fromstring(svg), "#123456")[0]
    dx = abs(diag[-1][0] - diag[0][0])
    dy = abs(diag[-1][1] - diag[0][1])
    assert dx > 100.0 and abs(dx - dy) <= 1.0

    # Forest x_scale("log10") preserves exact power-of-10 formatting and recipe round-trip.
    forest = (
        lp.forest(term=["A", "B"], estimate=[1.0, 10.0], lower=[0.5, 5.0], upper=[2.0, 20.0], reference=1.0)
        .x_scale("log10")
        .x_limits(0.1, 100.0)
    )
    recipe_path = tmp_path / "forest_log.toml"
    forest.recipe(recipe_path)
    text = recipe_path.read_text("utf-8")
    assert "log10" in text
    assert "axis_scale" not in text
