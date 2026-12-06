"""Focused semantic & pixel verification for DF16 01, 03, 03a, 04, 27bk, and 27cb."""

from __future__ import annotations

import gc
import math
import re
import weakref
from pathlib import Path

import numpy as np
import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset
from lichtung_plot.coordinates import Affine2D, AxisRef, DataClip, SecondaryAxis, Transform2D
from lichtung_plot import Element
from lichtung_plot.elements import (
    CurveShape,
    Geometry2D,
    MultiPolygon,
    Path2D,
    PixelData,
    Polygon,
)
from lichtung_plot.layout import PlacePoint
from lichtung_plot.plots import PlotKind
from lichtung_plot.style import (
    ArrowStyle,
    LinePattern,
    Paint,
    PaintStop,
    PathEffect,
    PointShape,
    Stroke,
)


def _rgba(plot: lp.Plot, *, scale: float = 1.0, transparent: bool = True) -> np.ndarray:
    buf = plot.pixels(scale=scale, transparent=transparent, pixel_format="rgba8", row_order="top_down")
    return np.frombuffer(buf.view, dtype=np.uint8).reshape((buf.height, buf.width, 4)).copy()


def test_blank_drawing_has_zero_axes_and_rejects_untrained_axis() -> None:
    d = lp.Drawing().size(200, 100)
    assert d.get_axes() == ()
    svg = d.encode("svg").decode("utf-8")
    assert 'width="200"' in svg and 'height="100"' in svg
    # Zero fabricated ticks or spines on blank drawing.
    assert "<line" not in svg
    assert PlotKind.DRAWING.value == "drawing"

    # Requesting axes without real limits or trainable data must fail naming the missing axis.
    missing_x = lp.Drawing(axes=("x", "y")).size(200, 100)
    with pytest.raises(lp.DataError, match="x"):
        missing_x.render()

    # Providing explicit limits succeeds and draws real axes.
    explicit = lp.Drawing(axes=("x", "y")).x_limits(0, 10).y_limits(0, 5).size(240, 160)
    svg_explicit = explicit.encode("svg").decode("utf-8")
    assert len(svg_explicit) > len(svg)

    # Exact plot converted via as_drawing() keeps its Primary layer and data.
    sc = lp.scatter(x=[1.0, 2.0, 3.0], y=[2.0, 4.0, 6.0])
    conv = sc.as_drawing().add(Element.rect(1.2, 2.5, 0.5, 1.0).fill(lp.Color(20, 120, 200)))
    assert conv.encode("svg").decode("utf-8").count("<path") >= 1


def test_group_opacity_vs_per_element_alpha_and_w3c_blends() -> None:
    black = lp.Color(0, 0, 0)
    r1 = Element.rect(10, 10, 60, 60).fill(black).stroke(False)
    r2 = Element.rect(30, 10, 60, 60).fill(black).stroke(False)

    # Isolated group opacity=0.5: overlap alpha MUST be ~0.5 (128), NOT 0.75 (191).
    grp = Element.group([r1, r2]).composite(opacity=0.5, blend="normal").transform("figure_px")
    d_grp = lp.Drawing().size(100, 80).add(grp)
    px_grp = _rgba(d_grp, transparent=True)
    alpha_grp = int(px_grp[40, 45, 3])
    assert abs(alpha_grp - 128) <= 2, f"expected ~128 for isolated group opacity=0.5, got {alpha_grp}"

    # Per-element alpha=0.5: overlap alpha MUST be ~0.75 (191).
    half_black = lp.Color(0, 0, 0, alpha=0.5)
    e1 = Element.rect(10, 10, 60, 60).fill(half_black).stroke(False).transform("figure_px")
    e2 = Element.rect(30, 10, 60, 60).fill(half_black).stroke(False).transform("figure_px")
    d_per = lp.Drawing().size(100, 80).add(e1).add(e2)
    px_per = _rgba(d_per, transparent=True)
    alpha_per = int(px_per[40, 45, 3])
    assert abs(alpha_per - 191) <= 2, f"expected ~191 for per-element alpha=0.5, got {alpha_per}"

    # W3C multiply: red over blue -> (0, 0, 0).
    blue = Element.rect(0, 0, 80, 80).fill(lp.Color(0, 0, 255)).stroke(False).transform("figure_px")
    red_mul = (
        Element.rect(20, 20, 40, 40)
        .fill(lp.Color(255, 0, 0))
        .stroke(False)
        .blend("multiply")
        .transform("figure_px")
    )
    px_mul = _rgba(lp.Drawing().size(80, 80).add(blue).add(red_mul), transparent=True)
    assert tuple(int(c) for c in px_mul[40, 40]) == (0, 0, 0, 255)

    # W3C screen: red over blue -> (255, 0, 255).
    red_scr = (
        Element.rect(20, 20, 40, 40)
        .fill(lp.Color(255, 0, 0))
        .stroke(False)
        .blend("screen")
        .transform("figure_px")
    )
    px_scr = _rgba(lp.Drawing().size(80, 80).add(blue).add(red_scr), transparent=True)
    assert tuple(int(c) for c in px_scr[40, 40]) == (255, 0, 255, 255)


def test_path_effect_pass_major_ink_bounds_and_2x_png() -> None:
    # Exact local ink bounds counterexample (DF16 03a):
    # circle at (30, 20) r=3 with (shadow(0.5, (8, 4)), stroke(#FFFFFF, 4), normal)
    # -> [25, 41] x [15, 27]; cleared -> [27, 33] x [17, 23].
    effects = [
        PathEffect.shadow(lp.Color(0, 0, 0, alpha=0.5), offset=(8.0, 4.0)),
        PathEffect.stroke(Stroke(lp.Color(255, 255, 255), 4.0)),
        PathEffect.normal(),
    ]
    base_pt = Element.path(Path2D.circle(30.0, 20.0, 3.0)).fill(lp.Color(255, 0, 0)).stroke(False)
    with_fx = base_pt.path_effects(effects)
    b = with_fx.local_ink_bounds.bounds
    assert b is not None
    assert (b.left, b.top, b.left + b.width, b.top + b.height) == pytest.approx((25.0, 15.0, 41.0, 27.0))

    cleared = with_fx.path_effects([])
    bc = cleared.local_ink_bounds.bounds
    assert bc is not None
    assert (bc.left, bc.top, bc.left + bc.width, bc.top + bc.height) == pytest.approx((27.0, 17.0, 33.0, 23.0))

    # Pass-major overlap: point 1 at (30, 20) red, point 2 at (22, 16) red,
    # shadow green at offset (+8, +4). Point 2's shadow lands directly on (30, 20).
    # In pass-major execution ALL shadows draw before ALL normal bodies -> (30, 20) is pure RED!
    pts = (
        Element.point(x=[30.0, 22.0], y=[20.0, 16.0])
        .point_radius(4.0)
        .fill(lp.Color(255, 0, 0))
        .point_outline(False)
        .path_effects([
            PathEffect.shadow(lp.Color(0, 255, 0), offset=(8.0, 4.0)),
            PathEffect.normal(),
        ])
        .transform("figure_px")
    )
    d = lp.Drawing().size(64, 48).add(pts)
    px1 = _rgba(d, scale=1.0, transparent=True)
    assert tuple(int(c) for c in px1[20, 30]) == (255, 0, 0, 255)
    # Shadow of point 1 lands at (38, 24) in 1x -> (76, 48) in 2x PNG!
    assert tuple(int(c) for c in px1[24, 38]) == (0, 255, 0, 255)
    px2 = _rgba(d, scale=2.0, transparent=True)
    assert px2.shape == (96, 128, 4)
    assert tuple(int(c) for c in px2[48, 76]) == (0, 255, 0, 255)
    assert tuple(int(c) for c in px2[40, 60]) == (255, 0, 0, 255)


def test_dashes_paints_custom_marker_and_pixel_data() -> None:
    assert LinePattern.dashes([]).kind == "solid"
    odd = LinePattern.dashes([4.0, 2.0, 1.0], offset=-1.0, unit="line_width")
    assert odd.lengths == [4.0, 2.0, 1.0, 4.0, 2.0, 1.0]
    assert odd.offset == pytest.approx(13.0)
    assert odd.unit == "line_width"
    with pytest.raises(lp.DataError):
        LinePattern.dashes([0.0, 0.0])

    grad_lin = Paint.linear((0, 0), (1, 0), [PaintStop(0.0, lp.Color(255, 0, 0)), (1.0, lp.Color(0, 0, 255))])
    grad_rad = Paint.radial((0.5, 0.5), 0.5, [(0.0, lp.Color(255, 255, 0)), (1.0, lp.Color(0, 0, 0, alpha=0.0))])
    hatch = Paint.hatch(45.0, 6.0, 1.5, lp.Color(10, 20, 30), background=lp.Color(240, 240, 240))
    tile_dot = Element.path(Path2D.circle(4, 4, 2)).fill(lp.Color(80, 0, 160)).stroke(False)
    tile = Paint.tile(tile_dot, (8.0, 8.0))

    d = (
        lp.Drawing()
        .size(160, 40)
        .add(Element.rect(0, 0, 40, 40).fill(grad_lin).transform("figure_px"))
        .add(Element.rect(40, 0, 40, 40).fill(grad_rad).transform("figure_px"))
        .add(Element.rect(80, 0, 40, 40).fill(hatch).transform("figure_px"))
        .add(Element.rect(120, 0, 40, 40).fill(tile).transform("figure_px"))
    )
    svg = d.encode("svg").decode("utf-8")
    assert "<linearGradient" in svg
    assert "<radialGradient" in svg
    assert "<pattern" in svg
    px = _rgba(d, transparent=True)
    assert px.shape == (40, 160, 4)

    # Custom diamond Path2D marker & Stroke outline on Scatter + PixelData scalar/rgba8
    diamond = Path2D([(0, -1), (1, 0), (0, 1), (-1, 0)], closed=True)
    sc = (
        lp.scatter(x=[1.0, 2.0], y=[3.0, 4.0])
        .point_shape(PointShape.path(diamond))
        .point_outline(Stroke(lp.Color(0, 0, 0), 1.5, pattern=LinePattern.dashes([3.0, 2.0])))
        .primary_path_effects([PathEffect.shadow(lp.Color(0, 0, 0, alpha=0.3), (2, 2)), PathEffect.normal()])
    )
    assert "<path" in sc.encode("svg").decode("utf-8")

    pd_scalar = PixelData.scalar([[0.0, 1.0], [None, 2.0]], sampling="bilinear", stage="values")
    assert pd_scalar.extent == pytest.approx((-0.5, 1.5, -0.5, 1.5))
    rgba_arr = np.zeros((2, 2, 4), dtype=np.uint8)
    rgba_arr[:, :] = [200, 100, 50, 255]
    pd_rgba = PixelData.rgba8(rgba_arr, extent=(0.0, 2.0, 0.0, 2.0))
    d_img = (
        lp.Drawing(axes=("x", "y"))
        .x_limits(-1, 3)
        .y_limits(-1, 3)
        .add(Element.image(pd_scalar))
        .add(Element.image(pd_rgba))
    )
    assert "<image" in d_img.encode("svg").decode("utf-8")


def test_mixed_coordinates_log_subdivision_and_2x_asset_scaling() -> None:
    # Log-x segment (20, 0) -> (80, 1): in data coordinates y(40) = (40-20)/(80-20) = 1/3,
    # whereas straight projected midpoint at log10(40) would be y = 0.5!
    d_log = (
        lp.Drawing()
        .size(200, 100)
        .x_scale("log10")
        .x_limits(20.0, 80.0)
        .y_limits(0.0, 1.0)
        .add(
            Element.segment((20.0, 0.0), (80.0, 1.0))
            .stroke(Stroke(lp.Color(0, 0, 0), 2.0))
            .transform("data")
        )
    )
    svg_log = d_log.encode("svg").decode("utf-8")
    # Extract subdivided path points and check y at x=100 (midpoint of [0, 200], which is log x=40).
    m = re.search(r'\bd="([^"]+)"', svg_log)
    assert m is not None
    nums = [float(v) for v in re.findall(r"-?\d+(?:\.\d+)?", m.group(1))]
    pts = list(zip(nums[0::2], nums[1::2], strict=True))
    assert len(pts) > 4, "expected adaptive nonlinear subdivision on log-x data segment"
    # Interpolate y at x=100.0 (CSS y is top-down: y=0 data -> 100 CSS, y=1/3 data -> 66.67 CSS).
    pts.sort(key=lambda p: p[0])
    y_at_mid = np.interp(100.0, [p[0] for p in pts], [p[1] for p in pts])
    assert y_at_mid == pytest.approx(100.0 * (1.0 - 1.0 / 3.0), abs=0.5)

    # Fixed 24px ImageAsset -> 48px at 2x PNG; 6px butt tick -> 12px at 2x PNG.
    asset_svg = b'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#ff0000"/></svg>'
    asset = ImageAsset.from_svg_bytes(asset_svg)
    d_asset = (
        lp.Drawing()
        .size(80, 60)
        .add(Element.image(asset).at((40.0, 30.0), transform="figure_px").anchor("center"))
        .add(
            Element.segment((10.0, 10.0), (16.0, 10.0))
            .stroke(Stroke(lp.Color(0, 0, 255), 2.0, cap="butt"))
            .transform("figure_px")
        )
    )
    px2 = _rgba(d_asset, scale=2.0, transparent=True)
    red_cols = np.where((px2[60, :, 0] > 200) & (px2[60, :, 3] > 200))[0]
    assert len(red_cols) == 48
    blue_cols = np.where((px2[20, :, 2] > 200) & (px2[20, :, 3] > 200))[0]
    assert len(blue_cols) == 12

    # Blended transform + before/after + secondary axis binding + PlacePoint.project
    blended = Transform2D.blend("data", "panel").after(Affine2D.translate(8.0, -4.0))
    assert Transform2D.data().before(Affine2D.translate(20.0, 0.0)) != Transform2D.data().after(Affine2D.translate(20.0, 0.0))
    d_sec = (
        lp.Drawing(axes=("x", "y"))
        .x_limits(20.0, 80.0)
        .x_scale("log10")
        .y_limits(0.0, 10.0)
        .secondary_axis(SecondaryAxis.independent("right", limits=(0.0, 100.0)))
        .add(Element.point(x=40.0, y=0.25).transform(blended))
        .add(
            Element.point(x=40.0, y=50.0)
            .transform(Transform2D.data().y_axis(AxisRef.secondary("right", 0)))
        )
    )
    assert "<path" in d_sec.encode("svg").decode("utf-8")
    pp = PlacePoint.project((1.0, 2.0))
    assert pp == PlacePoint.project((1.0, 2.0))


def test_27bk_directed_arcs_and_27cb_curve_grob() -> None:
    # start=350°, stop=10°, 370°, 1090° -> sweeps -340°, +20°, +740°
    assert Path2D.arc((0, 0), 10.0, 350.0, stop=10.0).sweep == pytest.approx(-340.0)
    assert Path2D.arc((0, 0), 10.0, 350.0, stop=370.0).sweep == pytest.approx(20.0)
    assert Path2D.arc((0, 0), 10.0, 350.0, stop=1090.0).sweep == pytest.approx(740.0)
    # 2 full turns r=10 -> 40*pi; inward offset -2 -> 32*pi
    two_turns = Path2D.arc((0, 0), 10.0, 0.0, sweep=720.0)
    assert two_turns.arc_length == pytest.approx(40.0 * math.pi, rel=1e-6)
    assert two_turns.offset_arc_length(-2.0) == pytest.approx(32.0 * math.pi, rel=1e-6)
    # Mutual exclusion of stop and sweep
    with pytest.raises(ValueError, match="exactly one"):
        Path2D.arc((0, 0), 10.0, 0.0, stop=90.0, sweep=90.0)
    with pytest.raises(ValueError, match="either"):
        Path2D.arc((0, 0), 10.0, 0.0)

    # 27cb CurveShape: +k / -k bend to opposite sides; k=0 is straight; reversed axis keeps arrowhead at end.
    pos = CurveShape(curvature=0.5, angle=90.0, control_point_count=5).sample_points((0, 0), (10, 0))
    neg = CurveShape(curvature=-0.5, angle=90.0, control_point_count=5).sample_points((0, 0), (10, 0))
    mid_pos = pos[len(pos) // 2][1]
    mid_neg = neg[len(neg) // 2][1]
    assert mid_pos * mid_neg < 0.0 and abs(mid_pos + mid_neg) < 1e-9
    straight = CurveShape(curvature=0.0).sample_points((0, 0), (10, 0))
    assert all(abs(y) < 1e-9 for _, y in straight)

    d_curve = (
        lp.Drawing(axes=("x", "y"))
        .x_limits(0, 10)
        .y_limits(0, 10)
        .x_reversed(True)
        .add(
            Element.curve((1.0, 2.0), (9.0, 8.0), curvature=0.4)
            .arrow(ArrowStyle.filled())
        )
    )
    assert d_curve.encode("svg").decode("utf-8").count("<path") >= 2

    # Layer with column-bound directed arcs + polygon/multipolygon clip
    arc_layer = lp.Layer(
        [Element.arc()],
        data={"cx": [0.0], "cy": [0.0], "r": [5.0], "s": [0.0], "e": [180.0]},
        cx="cx",
        cy="cy",
        radius="r",
        start="s",
        stop="e",
        clip=DataClip.path(Polygon([(-6, -6), (6, -6), (6, 6), (-6, 6)]), transform="data"),
    )
    d_arc = lp.Drawing(axes=("x", "y")).x_limits(-10, 10).y_limits(-10, 10).add(arc_layer)
    assert "<clipPath" in d_arc.encode("svg").decode("utf-8")
    mp = MultiPolygon([Polygon([(0, 0), (2, 0), (2, 2), (0, 2)])])
    assert len(mp) == 1 and not Geometry2D.multi_polygon(mp).is_empty


def test_element_custom_call_counts_recipe_rejection_and_gc(tmp_path: Path) -> None:
    row_calls = 0

    def build_row(ctx: lp.elements.CustomElementContext) -> Element:
        nonlocal row_calls
        row_calls += 1
        x0 = ctx.x[0] or 0.0
        y0 = ctx.y[0] or 0.0
        return Element.point(x=x0, y=y0).point_radius(3.0)

    layer_row = lp.Layer(
        [Element.custom(per="row", build=build_row)],
        data={"x": [1.0, 2.0, 3.0], "y": [4.0, 5.0, 6.0], "row_id": [10, 20, 30]},
        x="x",
        y="y",
        source_rows="row_id",
        name="custom_rows",
    )
    d_row = lp.Drawing(axes=("x", "y")).add(layer_row)
    out = d_row.render()
    assert row_calls == 3
    # Re-exporting frozen Output MUST invoke 0 callbacks.
    out.svg(tmp_path / "custom.svg")
    out.png(tmp_path / "custom.png")
    assert row_calls == 3

    # Portable recipe rejects Element.custom naming field clearly.
    with pytest.raises(lp.DataError, match="custom_rows"):
        d_row.get_recipe()

    # Per-group callback on 2 groups (male / female) calls exactly twice.
    group_calls: list[object] = []

    def build_group(ctx: lp.elements.CustomElementContext) -> list[Element]:
        group_calls.append(ctx.group)
        return [Element.point(x=ctx.x[0] or 0.0, y=ctx.y[0] or 0.0)]

    layer_grp = lp.Layer(
        [Element.custom(per="group", build=build_group)],
        data={"x": [1.0, 2.0, 3.0, 4.0], "y": [1.0, 2.0, 3.0, 4.0], "g": ["male", "female", "male", "female"]},
        x="x",
        y="y",
        group="g",
    )
    lp.Drawing(axes=("x", "y")).add(layer_grp).render()
    assert group_calls == ["male", "female"]

    # GC reference cycle collection: Element.custom closing over the Drawing itself MUST collect cleanly!
    class Box:
        plot: lp.Drawing | None = None

    box = Box()
    el = Element.custom(per="row", build=lambda ctx: (box.plot, Element.point(x=0.0, y=0.0))[1])
    cyc = lp.Drawing().add(lp.Layer([el], x=[1.0], y=[1.0]))
    box.plot = cyc
    ref = weakref.ref(cyc)
    del el, cyc, box
    gc.collect()
    assert ref() is None
