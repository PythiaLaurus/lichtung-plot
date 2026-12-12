"""Comprehensive DF16 22 & 22a color space, catalog, normalization, and multi-component guide tests."""

from __future__ import annotations

import math
from pathlib import Path
from xml.etree import ElementTree

import numpy as np
import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot import Color, DataError, Drawing, Element, NumericFormat
from lichtung_plot.elements import PixelData
from lichtung_plot.layout import PanelPath
from lichtung_plot.recipe import Recipe
from lichtung_plot.scales import (
    ColorChannel,
    ColorDomain,
    ColorExtremes,
    ColorStop,
    ComponentColorScale,
    ContinuousColorScale,
    DivergingGradient,
    Normalization,
    QualitativePalette,
    ScaleChannel,
    ScaleRef,
    SequentialGradient,
)
from lichtung_plot.style import OpaqueColor
from lichtung_plot.text import TextTarget


def _rgba(plot: lp.Plot, *, scale: float = 1.0, transparent: bool = True) -> np.ndarray:
    buf = plot.pixels(
        scale=scale, transparent=transparent, pixel_format="rgba8", row_order="top_down"
    )
    return np.frombuffer(buf.view, dtype=np.uint8).reshape((buf.height, buf.width, 4)).copy()


# ── 1. Vetted namespaced named color catalogs (zero cross-catalog fallback) ──


def test_22_named_color_catalogs_and_strict_namespaces() -> None:
    assert OpaqueColor.named("css:green") == OpaqueColor.hex("#008000")
    assert OpaqueColor.named("css:SteelBlue") == OpaqueColor.hex("#4682B4")
    assert OpaqueColor.named("css:rebeccapurple") == OpaqueColor.hex("#663399")
    assert OpaqueColor.named("xkcd:green") == OpaqueColor.hex("#15B01A")
    assert OpaqueColor.named("crayon:Green") == OpaqueColor.hex("#1CAC78")
    assert OpaqueColor.named("crayon:Almond") == OpaqueColor.hex("#EFDECD")
    assert Color.named("css:green") == Color(0, 128, 0, alpha=1.0)

    # Distinct values for same name across catalogs
    assert OpaqueColor.named("css:green") != OpaqueColor.named("xkcd:green")
    assert OpaqueColor.named("css:green") != OpaqueColor.named("crayon:Green")

    # Unqualified, unknown namespace, and wrong-case non-CSS names MUST fail (no fallback!)
    for bad in ("green", "steelblue", "unknown:green", "crayon:green", "xkcd:Almond", "css:"):
        with pytest.raises(DataError):
            OpaqueColor.named(bad)

    # Strict hex contract unchanged
    with pytest.raises(DataError):
        OpaqueColor.hex("css:green")


# ── 2. Color spaces, mixing, premultiplied alpha, desaturate, gamut policies ─


def test_22_midpoints_premultiplied_alpha_desaturate_and_gamut() -> None:
    black = OpaqueColor.hex("#000000")
    white = OpaqueColor.hex("#FFFFFF")
    assert black.mix(white, 0.5, space="srgb") == OpaqueColor.hex("#808080")
    assert black.mix(white, 0.5, space="srgb_linear") == OpaqueColor.hex("#BCBCBC")
    assert black.mix(white, 0.5) == OpaqueColor.hex("#636363")
    assert black.mix(white, 0.5, space="oklab") == OpaqueColor.hex("#636363")

    # Premultiplied alpha: transparent red + opaque blue -> (0, 0, 255, 0.5)
    t_red = Color(255, 0, 0, alpha=0.0)
    s_blue = Color(0, 0, 255, alpha=1.0)
    mid = t_red.mix(s_blue, 0.5, space="srgb")
    assert (mid.red, mid.green, mid.blue) == (0, 0, 255)
    assert mid.alpha == pytest.approx(0.5)
    # Exact endpoints preserved verbatim
    assert t_red.mix(s_blue, 0.0, space="srgb") == t_red
    assert t_red.mix(s_blue, 1.0, space="srgb") == s_blue
    # Both transparent interior -> (0, 0, 0, 0.0)
    both_t = Color(200, 10, 10, alpha=0.0).mix(Color(10, 200, 10, alpha=0.0), 0.5, space="srgb")
    assert (both_t.red, both_t.green, both_t.blue, both_t.alpha) == (0, 0, 0, 0.0)

    # HLS red desaturate(0) -> gray, alpha preserved!
    red_a = Color(255, 0, 0, alpha=0.35)
    gray_a = red_a.desaturate(0.0)
    assert gray_a.red == gray_a.green == gray_a.blue == 128
    assert gray_a.alpha == pytest.approx(0.35)

    # Out-of-gamut OKLCh: error fails; reduce_chroma != clip_rgb
    oog = (0.7, 0.4, 150.0)
    with pytest.raises(DataError, match="gamut"):
        OpaqueColor.from_components("oklch", oog, gamut="error")
    rc = OpaqueColor.from_components("oklch", oog, gamut="reduce_chroma")
    cl = OpaqueColor.from_components("oklch", oog, gamut="clip_rgb")
    assert rc != cl

    # Display-P3 pure red (1, 0, 0) lies outside sRGB gamut!
    with pytest.raises(DataError, match="gamut"):
        OpaqueColor.from_components("display_p3", (1.0, 0.0, 0.0), gamut="error")
    _ = OpaqueColor.from_components("display_p3", (1.0, 0.0, 0.0), gamut="reduce_chroma")

    # Round-trip across all 10 working spaces including D50 Bradford CIELab/CIELCh & HSLuv
    sample = OpaqueColor(70, 130, 180)
    for sp in (
        "srgb", "srgb_linear", "hsl", "hsv", "hsluv",
        "oklab", "oklch", "cielab", "cielch", "display_p3",
    ):
        comps = sample.components(sp)
        back = OpaqueColor.from_components(sp, comps)  # type: ignore[arg-type]
        assert abs(back.red - sample.red) <= 1
        assert abs(back.green - sample.green) <= 1
        assert abs(back.blue - sample.blue) <= 1


# ── 3. Palettes, gradients, cubehelix, truncation & concat ───────────────────


def test_22_palettes_gradients_truncation_and_concat() -> None:
    p_hls = QualitativePalette.hls(6)
    p_husl = QualitativePalette.husl(6)
    assert len(p_hls.colors) == 6 and len(p_husl.colors) == 6
    assert p_hls.colors != p_husl.colors  # distinct algorithms!
    deep = QualitativePalette.named("seaborn:deep")
    assert len(deep.colors) == 10
    assert len(deep.sample(4).colors) == 4
    with pytest.raises(DataError):
        deep.sample(11)
    ext = QualitativePalette.extendable([OpaqueColor(20, 60, 140), OpaqueColor(200, 80, 40)])
    assert ext.sample(5).colors[:2] == ext.colors

    # Cubehelix default & reversed & light/dark/blend
    ch = SequentialGradient.cubehelix(start=0.0, rot=0.4)
    assert len(ch.stops) == 16
    assert ch.reversed().at(0.0) == ch.at(1.0)
    assert ch.sample(1).colors == (ch.at(0.5),)
    assert len(SequentialGradient.light(OpaqueColor(30, 90, 180)).stops) == 2
    assert len(SequentialGradient.dark(OpaqueColor(30, 90, 180)).stops) == 2

    # Truncation preserves interior stops (`G'(t) = G(lo + (hi - lo) * t)`)
    g3 = SequentialGradient.blend(
        [OpaqueColor(0, 0, 0), OpaqueColor(0, 255, 0), OpaqueColor(255, 255, 255)],
        space="srgb",
    )
    tr = g3.truncated(0.25, 0.75)
    assert tr.at(0.0) == g3.at(0.25)
    assert tr.at(1.0) == g3.at(0.75)
    # Interior green stop at 0.5 MUST still be present (NOT interpolated black-white!)
    assert tr.at(0.5) == OpaqueColor(0, 255, 0)
    assert len(tr.stops) == 3

    # Diverging truncated off-center returns SequentialGradient; symmetric returns DivergingGradient
    div = DivergingGradient.from_hues(240.0, 20.0)
    sym = div.truncated(0.25, 0.75)
    off = div.truncated(0.25, 0.90)
    assert isinstance(sym, DivergingGradient)
    assert sym.neutral == div.neutral
    assert isinstance(off, SequentialGradient)
    assert off.at(0.0) == div.at(0.25) and off.at(1.0) == div.at(0.90)

    # Cyclic gradient sample(n) is half-open (no duplicate endpoint!)
    cyc = SequentialGradient(
        [
            ColorStop(0.0, OpaqueColor(255, 0, 0)),
            ColorStop(0.5, OpaqueColor(0, 255, 255)),
            ColorStop(1.0, OpaqueColor(255, 0, 0)),
        ],
        space="srgb",
        cyclic=True,
    )
    s4 = cyc.sample(4).colors
    assert len(s4) == 4 and s4[0] != s4[-1]

    # Piecewise concat
    c_grad = SequentialGradient.concat([(0.0, 0.4, g3), (0.4, 1.0, g3.reversed())])
    assert c_grad.at(0.0) == OpaqueColor(0, 0, 0)
    assert c_grad.at(1.0) == OpaqueColor(0, 0, 0)


# ── 4. Normalization, extremes (under/over/missing), log reject & recipes ────


def test_22_normalization_extremes_diverging_quarter_and_recipes(tmp_path: Path) -> None:
    bw = SequentialGradient(
        [ColorStop(0.0, OpaqueColor(0, 0, 0)), ColorStop(1.0, OpaqueColor(255, 255, 255))],
        space="srgb",
    )
    under_c = Color(0, 255, 255)
    over_c = Color(255, 255, 0)
    miss_c = Color(255, 0, 255)
    ext = ColorExtremes(under=under_c, over=over_c, missing=miss_c)
    sc = ContinuousColorScale.sequential(
        gradient=bw, domain=ColorDomain(0.0, 1.0), extremes=ext
    )
    assert [sc.map_value(v) for v in (-1.0, 0.0, 1.0, 2.0, None)] == [
        under_c,
        Color(0, 0, 0),
        Color(255, 255, 255),
        over_c,
        miss_c,
    ]

    # Log [1, 100]: 10 maps to midpoint; non-positive is an ERROR, NEVER `under`!
    log_sc = ContinuousColorScale.sequential(
        gradient=bw,
        domain=ColorDomain(1.0, 100.0),
        normalization=Normalization.log(10.0),
        extremes=ext,
    )
    assert log_sc.map_value(10.0) == Color(128, 128, 128)
    assert log_sc.map_value(0.5) == under_c
    for bad in (0.0, -5.0):
        with pytest.raises(DataError, match="positive"):
            log_sc.map_value(bad)

    # Heatmap rejects non-positive under log norm (cannot masquerade as `under`)
    with pytest.raises(DataError, match="positive"):
        lp.heatmap(grid=[[0.0, 10.0], [10.0, 100.0]]).continuous_color_scale(log_sc).render()

    # Heatmap with diverging [-1, 3] center=0 places neutral stop at physical 1/4 (0.25)!
    div_g = DivergingGradient(
        [
            ColorStop(0.0, OpaqueColor(40, 80, 180)),
            ColorStop(0.5, OpaqueColor(245, 245, 245)),
            ColorStop(1.0, OpaqueColor(200, 40, 40)),
        ]
    )
    div_sc = ContinuousColorScale.diverging(0.0, gradient=div_g, domain=ColorDomain(-1.0, 3.0))
    hm = lp.heatmap(grid=[[-1.0, 0.0], [1.0, 3.0]]).size(420, 320).continuous_color_scale(div_sc)
    svg = hm.encode("svg").decode("utf-8")
    assert 'offset="0.250000" stop-color="#F5F5F5"' in svg

    # Binned left-closed vs right-closed internal boundaries
    b_left = ContinuousColorScale.binned([0.0, 10.0, 20.0], right_closed=False, gradient=bw)
    b_right = ContinuousColorScale.binned([0.0, 10.0, 20.0], right_closed=True, gradient=bw)
    assert b_left.map_value(10.0) == Color(255, 255, 255)   # 10 enters right bin [10, 20]
    assert b_right.map_value(10.0) == Color(0, 0, 0)        # 10 enters left bin [0, 10]
    assert b_left.map_value(20.0) == Color(255, 255, 255)   # outer upper edge included
    assert b_right.map_value(0.0) == Color(0, 0, 0)         # outer lower edge included

    # Custom FuncNorm works at runtime, rejects recipe export as non-portable!
    fn_norm = Normalization.function(lambda x: math.sqrt(x), lambda y: y * y)
    assert not fn_norm.is_portable
    fn_sc = ContinuousColorScale.sequential(
        gradient=bw, domain=ColorDomain(0.0, 100.0), normalization=fn_norm
    )
    assert fn_sc.map_value(25.0) == Color(128, 128, 128)
    hm_fn = lp.heatmap(grid=[[0.0, 25.0], [50.0, 100.0]]).size(420, 320).continuous_color_scale(fn_sc)
    assert hm_fn.render().width > 0.0
    with pytest.raises(DataError, match="non-portable"):
        hm_fn.get_recipe()
    with pytest.raises(DataError, match="non-portable"):
        hm_fn.get_recipe(scope="style")

    # Portable recipe round-trips space, normalization & extremes cleanly!
    grid_vals = np.array([[1.0, 10.0], [20.0, 100.0]])
    hm_port = lp.heatmap(grid=grid_vals).size(420, 320).continuous_color_scale(log_sc)
    rec_path = tmp_path / "log_heatmap.toml"
    hm_port.recipe(rec_path)
    toml_text = rec_path.read_text(encoding="utf-8")
    assert 'kind = "log"' in toml_text
    assert 'space = "srgb"' in toml_text
    assert "#00FFFF" in toml_text and "#FF00FF" in toml_text
    rebuilt = Recipe.read(rec_path).build({"fill": grid_vals})
    assert rebuilt.render().encode("png", scale=1) == hm_port.render().encode("png", scale=1)  # type: ignore[union-attr]


# ── 5. 22a Bivariate LUT, circular radial clamp, combine add/sub & 2D guide ──


def test_22a_bivariate_lut_circle_combine_alpha_and_2d_guide() -> None:
    # 2x3 LUT: row 0 [black, red, yellow], row 1 [blue, magenta, white]
    lut_2x3 = [
        [(0, 0, 0), (255, 0, 0), (255, 255, 0)],
        [(0, 0, 255), (255, 0, 255), (255, 255, 255)],
    ]
    dom01 = (ColorDomain(0.0, 1.0), ColorDomain(0.0, 1.0))
    cells = ComponentColorScale.table(lut_2x3, sampling="cells", domains=dom01)
    assert cells.lut_shape == (2, 3)
    assert cells.at([1.0, 0.0]) == Color(255, 255, 0)    # yellow
    assert cells.at([0.0, 1.0]) == Color(0, 0, 255)      # blue
    assert cells.at([0.5, 0.5]) == Color(255, 0, 255)    # magenta
    assert cells.at_index(2, 0) == Color(255, 255, 0)
    with pytest.raises(DataError, match="rows=2, cols=3"):
        cells.at_index(3, 0)

    bilin = ComponentColorScale.table(lut_2x3, sampling="bilinear", space="srgb", domains=dom01)
    assert bilin.at([0.5, 0.5]) == Color(255, 0, 128)    # exact midpoint red..magenta!

    # Auto-domain rejects direct `.at(...)` (never pretends [0, 1])
    auto_tbl = ComponentColorScale.table(lut_2x3)
    with pytest.raises(DataError, match="explicit domain"):
        auto_tbl.at([0.5, 0.5])

    # Joint valid-tuple auto-domain: (0,0), (1,1), (999, None) -> both [0.0, 1.0]!
    assert auto_tbl.train_domains([[0.0, 1.0, 999.0], [0.0, 1.0, None]]) == (
        (0.0, 1.0),
        (0.0, 1.0),
    )

    # Transposed [2,3] vs [3,2] grids MUST fail naming component & both shapes!
    with pytest.raises(DataError, match=r"\[3, 2\].*\[2, 3\]"):
        PixelData.components(
            [
                [[0.0, 0.5, 1.0], [0.0, 0.5, 1.0]],
                [[0.0, 1.0], [0.0, 1.0], [0.0, 1.0]],
            ],
            cells,
        )

    # Continuous RGB=(u, v, 0): (1, 1) square -> (255, 255, 0); circle radial clamp -> ~(218, 218, 0)!
    uv_lut = [
        [(0, 0, 0), (255, 0, 0)],
        [(0, 255, 0), (255, 255, 0)],
    ]
    sq = ComponentColorScale.table(uv_lut, sampling="bilinear", space="srgb", shape="square", domains=dom01)
    assert sq.at([1.0, 1.0]) == Color(255, 255, 0)
    circ = ComponentColorScale.table(uv_lut, sampling="bilinear", space="srgb", shape="circle", domains=dom01)
    c11 = circ.at([1.0, 1.0])
    assert (c11.red, c11.green, c11.blue) == (218, 218, 0)

    # Transparent `outside`, opaque magenta `missing`: missing beats outside on (None, 1.2)!
    circ_out = ComponentColorScale.table(
        uv_lut,
        sampling="bilinear",
        space="srgb",
        shape="circle",
        outside=Color(0, 0, 0, alpha=0.0),
        missing=Color(255, 0, 255, alpha=1.0),
        domains=dom01,
    )
    assert circ_out.at([1.0, 1.0]).alpha == 0.0
    assert circ_out.at([None, 1.2]) == Color(255, 0, 255, alpha=1.0)

    # Zero-alpha valid LUT cell stays transparent in rendered RGBA image!
    hole_lut = [
        [Color(0, 0, 0, alpha=0.0), Color(255, 0, 0, alpha=1.0)],
        [Color(0, 255, 0, alpha=1.0), Color(0, 0, 255, alpha=1.0)],
    ]
    hole_scale = ComponentColorScale.table(hole_lut, sampling="cells", domains=dom01)
    pd_hole = PixelData.components(
        [[[0.1, 0.9], [0.1, 0.9]], [[0.1, 0.1], [0.9, 0.9]]],
        hole_scale,
        extent=(0.0, 2.0, 0.0, 2.0),
    )
    img_board = (
        Drawing()
        .size(40, 40)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element.image(pd_hole))
    )
    px = _rgba(img_board, transparent=True)
    # Top-left cell (row 0, col 0 -> u=0.1, v=0.1) is valid zero-alpha transparent!
    assert int(px[5, 5, 3]) == 0
    # Top-right cell (u=0.9, v=0.1) is opaque red!
    assert tuple(int(v) for v in px[5, 35]) == (255, 0, 0, 255)

    # Multivariate combine: (180,60,20) + (100,80,250) -> add=(255,140,255), sub=(25,0,15)
    c_a = OpaqueColor(180, 60, 20)
    c_b = OpaqueColor(100, 80, 250)
    s_a = ContinuousColorScale.sequential(
        gradient=SequentialGradient([ColorStop(0.0, c_a), ColorStop(1.0, c_a)]),
        domain=ColorDomain(0.0, 1.0),
        alpha_range=(0.5, 0.5),
    )
    s_b = ContinuousColorScale.sequential(
        gradient=SequentialGradient([ColorStop(0.0, c_b), ColorStop(1.0, c_b)]),
        domain=ColorDomain(0.0, 1.0),
        alpha_range=(0.25, 0.25),
    )
    add_sc = ComponentColorScale.combine([s_a, s_b], mode="srgb_add")
    sub_sc = ComponentColorScale.combine([s_a, s_b], mode="srgb_sub")
    r_add = add_sc.at([0.5, 0.5])
    r_sub = sub_sc.at([0.5, 0.5])
    assert (r_add.red, r_add.green, r_add.blue) == (255, 140, 255)
    assert (r_sub.red, r_sub.green, r_sub.blue) == (25, 0, 15)
    assert r_add.alpha == pytest.approx(0.125)
    assert round(r_add.alpha * 255.0) == 32

    # 3x (200, 200, 200) srgb_sub -> (90, 90, 90)
    g200 = OpaqueColor(200, 200, 200)
    s200 = ContinuousColorScale.sequential(
        gradient=SequentialGradient([ColorStop(0.0, g200), ColorStop(1.0, g200)]),
        domain=ColorDomain(0.0, 1.0),
    )
    sub3 = ComponentColorScale.combine([s200, s200, s200], mode="srgb_sub")
    c3 = sub3.at([0.5, 0.5, 0.5])
    assert (c3.red, c3.green, c3.blue, c3.alpha) == (90, 90, 90, 1.0)

    # Zero alpha factor -> output alpha == 0.0
    s_zero = s_b.copy_with(alpha_range=(0.0, 0.0))
    assert ComponentColorScale.combine([s_a, s_zero], mode="srgb_add").at([0.5, 0.5]).alpha == 0.0

    # Scatter point_color preserves 0.5*0.25 = 0.125 (32/255) without point_alpha,
    # and explicit point_alpha(fixed=0.8) replaces final alpha ONCE (0.8 -> 204/255, NOT 0.1!)
    sc_prod = (
        lp.scatter(x=[0.0], y=[0.0])
        .size(260, 180)
        .x_limits(-1.0, 1.0)
        .y_limits(-1.0, 1.0)
        .point_color(components=([0.5], [0.5]), scale=add_sc)
    )
    assert 'fill-opacity="0.125"' in sc_prod.encode("svg").decode("utf-8")

    sc_plot = (
        lp.scatter(x=[0.0], y=[0.0])
        .size(260, 180)
        .x_limits(-1.0, 1.0)
        .y_limits(-1.0, 1.0)
        .point_color(components=([0.5], [0.5]), scale=add_sc)
        .point_alpha(fixed=0.8)
    )
    svg_alpha = sc_plot.encode("svg").decode("utf-8")
    assert 'fill-opacity="0.8"' in svg_alpha

    # Present float64 NaN (not a true null mask) MUST fail validation rather than masquerading as missing!
    obs_nan = pd.DataFrame(
        {
            "east": [1.0, 2.0, 3.0],
            "north": [10.0, 20.0, 15.0],
            "temperature": [0.0, 1.0, 999.0],
            "humidity": [0.0, 1.0, float("nan")],
        }
    )
    bi_df = ComponentColorScale.table(lut_2x3, sampling="cells", shape="circle")
    with pytest.raises(DataError, match="finite"):
        lp.scatter(obs_nan, x="east", y="north").point_color(
            components=("temperature", "humidity"), scale=bi_df
        ).render()

    # Nullable Float64 column with true null mask trains joint valid-tuple domains [0, 1] x [0, 1]
    # and independent second-axis guide formatting (`owner=ScaleRef.component(1)`)!
    obs = pd.DataFrame(
        {
            "east": [1.0, 2.0, 3.0],
            "north": [10.0, 20.0, 15.0],
            "temperature": [0.0, 1.0, 999.0],
            "humidity": pd.Series([0.0, 1.0, None], dtype="Float64"),
        }
    )
    ref = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_COLOR)
    p = (
        lp.scatter(obs, x="east", y="north")
        .point_color(components=("temperature", "humidity"), scale=bi_df)
        .numeric_format(
            NumericFormat.value_function(lambda ctx: f"RH={ctx.format_builtin()}%"),
            target="color_label",
            owner=ref.component(1),
        )
    )
    svg_guide = p.encode("svg", preserve_text=True).decode("utf-8")
    assert "RH=0.00%" in svg_guide and "RH=1.00%" in svg_guide
    # Joint valid-tuple excluded (999.0, None): no guide label shows it. Path coordinates may
    # contain the same digits, so inspect text content rather than the whole document.
    guide_texts = [
        "".join(node.itertext())
        for node in ElementTree.fromstring(svg_guide).iter("{http://www.w3.org/2000/svg}text")
    ]
    assert not any("999" in text for text in guide_texts)
    assert ">temperature</text>" in svg_guide and ">humidity</text>" in svg_guide
    # First axis must NOT get the RH= formatter!
    assert svg_guide.count("RH=") == 2

    # 3-component Scatter renders explicit multi-bar + formula key (never single scalar bar)
    p3 = lp.scatter(x=[1.0, 2.0], y=[2.0, 3.0]).point_color(
        components=([0.0, 1.0], [0.0, 1.0], [0.0, 1.0]),
        scale=sub3,
    )
    out = p3.render()
    assert out.text_metrics(TextTarget.scale_combination(ref)).visible_bounds is not None
    assert out.text_metrics(TextTarget.scale_number(ref.component(2), 0)).visible_bounds is not None
    with pytest.raises(DataError):
        out.text_metrics(TextTarget.scale_combination(ref.component(2)))
    svg_3 = out.encode("svg", preserve_text=True).decode("utf-8")
    assert "combine: srgb_sub" in svg_3

    # ColorChannel.components readback
    cc = ColorChannel.components([[0.0, 1.0], [1.0, 0.0]], cells)
    assert cc.kind == "components"
    assert cc.component_scale == cells
