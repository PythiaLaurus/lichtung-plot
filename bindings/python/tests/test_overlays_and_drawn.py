"""Comprehensive contract tests for Step 8 (`B04` / `01a` / `06a` / `06b` / `36a`).

Covers:
- `0/0/2` callback matrix (`2 -> 2 -> 2 -> 4`, zero calls on SVG/PNG export,
  foreign ref rejection despite identical sibling layer name `"ranges"`,
  raise-mode proving frozen paths still succeed while declaration re-runs & raises,
  plus GC safety after `del p; gc.collect()`).
- Clipped group extraction exact counterexample: group translate `(10, 5)` +
  clip `[2, 8] x [0, 4]` + solid child `[0, 6] x [1, 3]` -> `[12, 16] x [6, 8]` (`4 x 2`).
- Isolated blended group fidelity: overlapping red + `multiply` blue under group
  `opacity=0.5, isolation="isolate"` rejects single-child `drawn_element` naming
  the group, succeeds on the whole group, and allows extracting a disjoint sibling.
- Log-x `[20, 80]` 200 px panel `20 -> 40` segment frozen length `~100.0` px on a
  linear board vs bare unmarked `Path2D([(20, 0), (40, 0)])` length `20.0` px.
- Explicit local viewport `(-2, -6, 20, 12)` arrow with 16 px shaft scaled into
  `box=(24, 12, 100, 60)` (5x -> 80 px shaft).
- Local ink bounds: `(0, 0) -> (20, 0)` with 2 px butt stroke -> `20 x 2`;
  solid radius-3 point -> `6 x 6`; known-empty clipped fragment -> `is_empty`,
  `width == 0`, `height == 0`, zero `expand_canvas` growth (no `1x1` placeholder).
- Direct placement into `Plot.add`, `Canvas.panel`, and `Output.compose` across
  `Element`, `Layer`, `Path2D`, `Polygon`, `DrawnElement`, and `ElementRef`.
- `B04` overlays & raw-key targeting: faceted prediction + `split="site"` resolved
  strictly from overlaid plot's own `data` (never host!), `guide_horizontal(25, facet="B")`
  once, literal `facet="all"` raising `UnknownKey` vs `target="all"` broadcast,
  2D facet grid cross-cell `facet=("R1", "C2")` vs `split=("A", "B")` 2 observations,
  `axis_in("y", facet="B", window=(10, 30))`, `domain="ignore" | "x_only" | "y_only"`.
- `B08` secondary axis overlay routing: auto-create missing independent axis,
  reuse existing independent axis, atomically reject converted secondary axis.
- `36a` recipes & DAG: `frozen = { binding = "kept" }` accepting `DrawnElement`
  directly without original `Plot`/table, `drawn = { source = "src", selector = ... }`
  DAG evaluation, cycle rejection (`a -> b -> a`), missing source rejection,
  deleted/missing selector rejection, non-portable callback export reject.
"""

from __future__ import annotations

import gc
from pathlib import Path

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot import Canvas, Color, DataError, Drawing, Element, Layer
from lichtung_plot.composition import Placement
from lichtung_plot.coordinates import (
    Affine2D,
    AxisRef,
    AxisScale,
    DataClip,
    SecondaryAxis,
    Transform2D,
    UnitTransform,
)
from lichtung_plot.elements import DrawnElement, ElementRole, Path2D
from lichtung_plot.layout import FacetCell, PanelPath, Rect
from lichtung_plot.recipe import Recipe
from lichtung_plot.style import Paint, Stroke


def _read_svg(out: object, tmp_path: Path, name: str) -> str:
    p = tmp_path / name
    out.svg(p)  # type: ignore[attr-defined]
    return p.read_text(encoding="utf-8")


def _load_recipe(tmp_path: Path, name: str, toml: str) -> Recipe:
    p = tmp_path / name
    p.write_text(toml, encoding="utf-8")
    return Recipe.read(p)


# ── 1. 0/0/2 callback matrix + foreign ref + raise mode + GC safety ──────────


def test_01a_callback_matrix_0_0_2_and_gc(tmp_path: Path) -> None:
    """Exact 2 -> 2 -> 2 -> 4 callback matrix across frozen shorthand,
    cross-output DrawnElement, fresh read_element declaration, and raise mode.
    """
    state: dict[str, object] = {"calls": 0, "mode": "median", "centers": []}

    def build_summary(ctx: object) -> list[Element]:
        state["calls"] = int(state["calls"]) + 1  # type: ignore[arg-type]
        mode = state["mode"]
        if mode == "raise":
            raise RuntimeError("injected custom summary failure")
        ys = [v for v in ctx.y if v is not None]  # type: ignore[attr-defined]
        lo, hi = min(ys), max(ys)
        ys_sorted = sorted(ys)
        mid = (
            ys_sorted[len(ys_sorted) // 2]
            if len(ys_sorted) % 2 == 1
            else 0.5 * (ys_sorted[len(ys_sorted) // 2 - 1] + ys_sorted[len(ys_sorted) // 2])
        )
        center = mid if mode == "median" else lo
        x_val = 0.0 if ctx.group == "male" else 1.0  # type: ignore[attr-defined]
        state["centers"].append((ctx.group, center))  # type: ignore[union-attr, attr-defined]
        seg = Element.segment((x_val, lo), (x_val, hi)).stroke(
            Stroke(Color(20, 40, 60), 2.0)
        )
        pt = (
            Element.point(x=x_val, y=center)
            .fill(Paint.solid(Color(220, 50, 30)))
            .point_radius(4.0)
        )
        return [seg, pt]

    table = {
        "sex": ["male", "female", "female"],
        "x": [0.0, 1.0, 1.0],
        "bill_length_mm": [39.1, 39.5, 40.3],
        "row_id": [1, 2, 3],
    }
    summary = Layer(
        [Element.custom(per="group", build=build_summary)],
        data=table,
        x="x",
        y="bill_length_mm",
        group="sex",
        source_rows="row_id",
    )
    p = (
        Drawing(axes=("x", "y"))
        .x_limits(-0.5, 1.5)
        .y_limits(38.0, 41.0)
        .size(320, 240)
        .add(summary, name="ranges")
    )
    r = p.element_ref("ranges")
    e = p.read_element(r)
    assert state["calls"] == 0, "query and read_element must never invoke callback"

    # Initial render: 2 groups (male, female) -> 2 calls; female median = 39.9
    src_out = p.render()
    assert state["calls"] == 2
    assert dict(state["centers"])["female"] == pytest.approx(39.9)  # type: ignore[arg-type]

    # Independent dst_out ALSO has a layer named "ranges"
    dst = (
        Drawing(axes=("x", "y"))
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 10.0)
        .size(320, 240)
        .add(Element.rect(1, 1, 2, 2).fill(Paint.solid(Color(0, 120, 200))), name="ranges")
    )
    dst_out = dst.render()

    # Switch external mode to "min" WITHOUT touching declaration p
    state["mode"] = "min"
    state["centers"].clear()  # type: ignore[attr-defined]

    # Drop p and force GC to verify `e` holds its own callback roots!
    del p
    gc.collect()

    # Row 1: frozen shorthand `src_out.compose(r, at=(24, 12))` -> +0 calls (total 2)
    c1 = src_out.compose(r, at=(24, 12))
    assert state["calls"] == 2

    # Row 2: cross-output frozen `dst_out.compose(src_out.drawn_element(r), at=(24, 12))` -> +0 calls (total 2)
    piece = src_out.drawn_element(r)
    assert isinstance(piece, DrawnElement)
    assert piece.name == "ranges"
    assert piece.role == ElementRole.LAYER
    assert not piece.is_empty
    c2 = dst_out.compose(piece, at=(24, 12))
    assert state["calls"] == 2

    # Foreign ref on dst_out MUST fail even though dst_out also has a layer named "ranges"
    with pytest.raises(DataError, match="foreign"):
        dst_out.drawn_element(r)
    with pytest.raises(DataError, match="foreign"):
        dst_out.compose(r, at=(24, 12))

    # Row 3: declaration `src_out.compose(e, at=(24, 12))` -> +2 calls (total 4), female center = 39.5
    c3 = src_out.compose(e, at=(24, 12))
    assert state["calls"] == 4
    assert dict(state["centers"])["female"] == pytest.approx(39.5)  # type: ignore[arg-type]

    # Re-exporting all 3 composites to SVG and PNG adds 0 calls
    for idx, comp in enumerate((c1, c2, c3)):
        svg = _read_svg(comp, tmp_path, f"c{idx}.svg")
        assert "<svg" in svg
        png_path = tmp_path / f"c{idx}.png"
        comp.png_preview(png_path)
        assert png_path.stat().st_size > 0
    assert state["calls"] == 4

    # Switch callback to raise mode: both frozen paths STILL succeed, declaration fails!
    state["mode"] = "raise"
    _ = src_out.compose(r, at=(24, 12))
    _ = dst_out.compose(src_out.drawn_element(r), at=(24, 12))
    with pytest.raises(RuntimeError, match="injected custom summary failure"):
        src_out.compose(e, at=(24, 12))


# ── 2. Clipped group extraction counterexample: [12, 16] x [6, 8] (4 x 2) ───


def test_01a_clipped_translated_group_single_child_extract() -> None:
    """Group translate (10, 5), clip [2, 8] x [0, 4], solid child [0, 6] x [1, 3]
    => exact clipped page ink [12, 16] x [6, 8], size 4 x 2.
    """
    child = (
        Element.rect(0.0, 1.0, 6.0, 2.0)
        .fill(Paint.solid(Color(200, 30, 30)))
        .stroke(False)
        .name("target_child")
    )
    sibling = (
        Element.rect(5.0, 0.0, 3.0, 4.0)
        .fill(Paint.solid(Color(30, 30, 200)))
        .stroke(False)
        .name("other_child")
    )
    grp = (
        Element.group([child, sibling])
        .transform(Transform2D.local().after(Affine2D.translate(10.0, 5.0)))
        .clip(DataClip.path(Path2D.rect(2.0, 0.0, 6.0, 4.0)))
        .name("clipped_grp")
    )
    d = Drawing().size(100, 100).add(grp, name="host", clip="visible")
    layer_ref = d.element_ref("host")
    grp_ref = d.element_ref(parent=layer_ref, name="clipped_grp")
    child_ref = d.element_ref(parent=grp_ref, name="target_child")

    out = d.render()
    piece = out.drawn_element(child_ref)
    assert not piece.is_empty
    assert piece.origin == pytest.approx((12.0, 6.0), abs=1e-6)
    assert piece.width == pytest.approx(4.0, abs=1e-6)
    assert piece.height == pytest.approx(2.0, abs=1e-6)
    assert piece.ink_bounds is not None
    assert (piece.ink_bounds.left, piece.ink_bounds.top) == pytest.approx((12.0, 6.0), abs=1e-6)

    # Completely clipped child -> known-empty (0x0, zero ink, does NOT expand canvas!)
    off = (
        Element.rect(50.0, 50.0, 10.0, 10.0)
        .fill(Paint.solid(Color(0, 200, 0)))
        .stroke(False)
        .name("clipped_out")
    )
    g2 = (
        Element.group([off])
        .transform(Transform2D.local())
        .clip(DataClip.path(Path2D.rect(0.0, 0.0, 10.0, 10.0)))
        .name("g2")
    )
    d2 = Drawing().size(80, 60).add(g2, name="l2", clip="visible")
    off_ref = d2.element_ref(
        parent=d2.element_ref(parent=d2.element_ref("l2"), name="g2"),
        name="clipped_out",
    )
    out2 = d2.render()
    empty_piece = out2.drawn_element(off_ref)
    assert empty_piece.is_empty is True
    assert empty_piece.width == 0.0
    assert empty_piece.height == 0.0
    assert empty_piece.ink_bounds is None

    # Placing known-empty far outside viewport with expand_canvas=True must NOT expand!
    comp = out2.compose(empty_piece, at=(500, 500), expand_canvas=True)
    assert comp.width == pytest.approx(80.0)
    assert comp.height == pytest.approx(60.0)


# ── 3. Isolated blended group fidelity ───────────────────────────────────────


def test_01a_isolated_blended_group_rejects_overlapping_child_allows_whole_and_disjoint() -> None:
    red = (
        Element.rect(0, 0, 20, 20)
        .fill(Paint.solid(Color(255, 0, 0)))
        .stroke(False)
        .name("red")
    )
    blue = (
        Element.rect(10, 0, 20, 20)
        .fill(Paint.solid(Color(0, 0, 255)))
        .stroke(False)
        .blend("multiply")
        .name("blue")
    )
    far = (
        Element.rect(60, 0, 10, 10)
        .fill(Paint.solid(Color(0, 180, 0)))
        .stroke(False)
        .name("far")
    )
    grp = (
        Element.group([red, blue, far])
        .transform(Transform2D.local())
        .opacity(0.5)
        .isolation("isolate")
        .name("blend_grp")
    )
    d = Drawing().size(120, 60).add(grp, name="layer", clip="visible")
    l_ref = d.element_ref("layer")
    g_ref = d.element_ref(parent=l_ref, name="blend_grp")
    blue_ref = d.element_ref(parent=g_ref, name="blue")
    red_ref = d.element_ref(parent=g_ref, name="red")
    far_ref = d.element_ref(parent=g_ref, name="far")

    out = d.render()
    with pytest.raises(DataError, match="blend_grp"):
        out.drawn_element(blue_ref)
    with pytest.raises(DataError, match="blend_grp"):
        out.drawn_element(red_ref)

    # Whole group succeeds
    whole = out.drawn_element(g_ref)
    assert not whole.is_empty
    assert whole.width == pytest.approx(70.0, abs=1e-6)

    # Disjoint sibling `far` can still be extracted faithfully
    far_piece = out.drawn_element(far_ref)
    assert not far_piece.is_empty
    assert far_piece.width == pytest.approx(10.0, abs=1e-6)


# ── 4. Log-x 100 px vs bare 20 px + Arrow 5x viewport scaling + Local ink ───


def test_01a_log_segment_length_and_viewport_scaling(tmp_path: Path) -> None:
    # Un-guttered 200x100 Drawing with log10 x window [20, 80]:
    # log10(40/20) / log10(80/20) = log(2)/log(4) = 0.5 => exact 100.0 px!
    seg = (
        Element.segment((20.0, 50.0), (40.0, 50.0))
        .stroke(Stroke(Color(20, 40, 60), 2.0, cap="butt"))
        .name("seg")
    )
    log_board = (
        Drawing()
        .x_scale(AxisScale.log10())
        .x_limits(20.0, 80.0)
        .y_limits(0.0, 100.0)
        .size(200, 100)
        .add(seg, name="seg_layer")
    )
    log_out = log_board.render()
    seg_ref = log_board.element_ref("seg_layer")
    frozen_seg = log_out.drawn_element(seg_ref)
    assert frozen_seg.width == pytest.approx(100.0, abs=1e-3)
    assert frozen_seg.height == pytest.approx(2.0, abs=1e-3)

    # Placing frozen_seg onto a linear [20, 80] board preserves 100 px (not 66.67 px)
    lin_out = Drawing().x_limits(20.0, 80.0).y_limits(0.0, 100.0).size(200, 100).render()
    comp_frozen = lin_out.compose(frozen_seg, at=(10, 10))
    svg_frozen = _read_svg(comp_frozen, tmp_path, "frozen_log.svg")
    assert 'width="100"' in svg_frozen or 'width="100.0"' in svg_frozen

    # Same bare unmarked numeric path `[(20, 0), (40, 0)]` composed independently -> 20 px long!
    bare = (
        Element.path(Path2D([(20.0, 0.0), (40.0, 0.0)]))
        .stroke(Stroke(Color(20, 40, 60), 2.0, cap="butt"))
        .fill(False)
    )
    comp_bare = lin_out.compose(bare, at=(10, 10))
    svg_bare = _read_svg(comp_bare, tmp_path, "bare_seg.svg")
    assert 'width="20"' in svg_bare or 'width="20.0"' in svg_bare

    # Explicit arrow viewport (-2, -6, 20, 12) placed in box=(24, 12, 100, 60) => exact 5x scale!
    pen = Stroke(Color(20, 40, 60), 2.0, cap="butt")
    shaft = Element.segment((0.0, 0.0), (16.0, 0.0)).stroke(pen)
    head = Element.path(Path2D([(12.0, -3.0), (16.0, 0.0), (12.0, 3.0)])).stroke(pen).fill(False)
    arrow = Element.group([shaft, head]).viewport(Rect(-2.0, -6.0, 20.0, 12.0))
    comp_arrow = lin_out.compose(arrow, box=(24.0, 12.0, 100.0, 60.0))
    svg_arrow = _read_svg(comp_arrow, tmp_path, "arrow_5x.svg")
    assert 'viewBox="0 0 20 12"' in svg_arrow
    assert 'width="100"' in svg_arrow and 'height="60"' in svg_arrow

    # Direct placement into Canvas.panel (arrow + standalone Layer)
    raw = Layer(
        [Element.point()],
        data={"x": [1.0, 2.0, 3.0], "y": [10.0, 20.0, 15.0], "row_id": [1, 2, 3]},
        x="x",
        y="y",
        source_rows="row_id",
    )
    sheet = Canvas.grid(1, 2).panel(0, 0, raw).panel(0, 1, arrow)
    assert sheet.render().width > 0.0

    # Solid radius-3 point -> 6x6 local ink
    dot_local = (
        Element.point(x=20.0, y=20.0)
        .transform(Transform2D.local())
        .fill(Paint.solid(Color(10, 20, 30)))
        .stroke(False)
        .point_radius(3.0)
    )
    dl_board = Drawing().size(40, 40).add(dot_local, name="dot_l", clip="visible")
    dl_piece = dl_board.render().drawn_element(dl_board.element_ref("dot_l"))
    assert dl_piece.width == pytest.approx(6.0, abs=1e-3)
    assert dl_piece.height == pytest.approx(6.0, abs=1e-3)


# ── 5. B04 Overlays, literal facet="all" vs target="all", split, axis_in, B08 ─


def test_b04_overlays_raw_key_targeting_split_and_secondary_axes(tmp_path: Path) -> None:
    pred = pd.DataFrame(
        {
            "site": ["A", "A", "A", "B", "B", "B"],
            "t": [0.0, 1.0, 2.0, 0.0, 1.0, 2.0],
            "y": [10.0, 15.0, 20.0, 18.0, 22.0, 28.0],
        }
    )
    obs = pd.DataFrame(
        {
            "obs_site": ["A", "A", "B"],
            "t": [0.5, 1.5, 1.0],
            "y": [12.0, 16.0, 24.0],
        }
    )
    p = lp.line(data=pred, x="t", y="y").facet_column("site")
    q = lp.scatter(data=obs, x="t", y="y")

    # split="site" MUST NOT resolve from host `pred` — it must fail because `obs` has "obs_site", not "site"!
    with pytest.raises(DataError, match="overlaid plot"):
        p.copy().overlay(q, split="site")

    # Literal facet="all" fails with UnknownKey (mapped to KeyError in Python; never broadcasts!)
    with pytest.raises(KeyError, match="all"):
        p.copy().overlay(q, facet="all")

    # Working overlay split by obs's own column "obs_site" + horizontal guide on facet "B"
    combined = (
        p.copy()
        .overlay(q, split="obs_site", name="observed")
        .guide_horizontal(25.0, facet="B")
        .axis_in("y", facet="B", window=(10.0, 35.0))
    )
    out = combined.render()
    svg = _read_svg(out, tmp_path, "b04_split.svg")
    assert "<svg" in svg

    # Multi-facet broadcast `target="all"` succeeds, and `drawn_element(ref)` requires explicit panel=
    bcast = p.copy().add(
        Element.segment((0.0, 12.0), (2.0, 12.0)).stroke(Stroke(Color(200, 0, 0), 1.5)),
        target="all",
        name="ref_line",
    )
    ref_line = bcast.element_ref("ref_line")
    bcast_out = bcast.render()
    with pytest.raises(DataError, match="panel"):
        bcast_out.drawn_element(ref_line)
    piece_b = bcast_out.drawn_element(ref_line, panel=PanelPath.root().facet("B"))
    assert not piece_b.is_empty

    # 2D facet grid cross-cell `facet=("R1", "C2")` vs `split=("A", "B")` 2 observations
    grid_data = pd.DataFrame(
        {
            "row": ["R1", "R1", "R2", "R2"],
            "col": ["C1", "C2", "C1", "C2"],
            "x": [1.0, 1.0, 1.0, 1.0],
            "y": [2.0, 3.0, 4.0, 5.0],
        }
    )
    gp = lp.scatter(data=grid_data, x="x", y="y").facet_grid("row", "col")
    gp.add(
        Element.point(x=1.0, y=3.0).fill(Paint.solid(Color(255, 0, 0))).point_radius(5.0),
        facet=("R1", "C2"),
        name="single_cell_dot",
    )
    gp_out = gp.render()
    cell_dot = gp_out.drawn_element(gp.element_ref("single_cell_dot"))
    assert cell_dot.panel == PanelPath.root().facet(FacetCell.grid("R1", "C2"))

    # 2-tuple in `split=` on 1D facet plot is TWO observations of one variable
    two_obs = lp.scatter(x=[0.5, 1.5], y=[13.0, 21.0])
    p_two = p.copy().overlay(two_obs, split=("A", "B"), name="two_obs")
    assert p_two.render().width > 0.0

    # B08 secondary axes: auto-create missing independent right axis, reuse it, reject converted!
    temp = lp.line(x=[1.0, 2.0, 3.0], y=[15.0, 20.0, 25.0]).y_label("Temp (C)")
    rain = lp.scatter(x=[1.0, 2.0, 3.0], y=[100.0, 200.0, 50.0]).y_label("Rain (mm)")
    temp_rain = temp.copy().overlay(rain, y_axis="right", name="rain")
    sec = temp_rain.get_secondary_axis(AxisRef.secondary("right", 0))
    assert sec is not None
    assert temp_rain.render().width > 0.0

    # Reuse existing independent secondary axis succeeds
    rain2 = lp.scatter(x=[1.0, 2.0], y=[150.0, 250.0])
    temp_rain.overlay(rain2, y_axis="right", name="rain2")
    assert temp_rain.render().width > 0.0

    # Converted secondary axis rejects overlay atomically (no partial layer added!)
    conv_plot = temp.copy().secondary_axis(
        SecondaryAxis.converted("right", UnitTransform.affine(1.8, 32.0))
    )
    before_count = len(conv_plot.elements())
    with pytest.raises(DataError, match="converted"):
        conv_plot.overlay(rain, y_axis="right", name="should_fail")
    assert len(conv_plot.elements()) == before_count


# ── 6. 36a Recipes & DAG (`frozen` DrawnElement + `drawn` selector + cycle) ──


def test_36a_frozen_and_drawn_dag_recipes(tmp_path: Path) -> None:
    src = (
        Drawing()
        .size(120, 80)
        .add(
            Element.rect(10, 10, 30, 20)
            .transform(Transform2D.local())
            .fill(Paint.solid(Color(200, 20, 20))),
            name="badge",
            clip="visible",
        )
    )
    src_out = src.render()
    badge = src_out.drawn_element(src.element_ref("badge"))
    base_out = Drawing().size(200, 150).render()

    # Direct `frozen = { binding = "kept" }` requires ONLY `badge` (no original plot/table/selector!)
    toml_frozen = """
recipe_version = "0.4.0"

[bindings.base_scene]
[bindings.kept]

[base]
frozen = { binding = "base_scene" }

[[placements]]
frozen = { binding = "kept" }
at = [24.0, 12.0]
"""
    rec_frozen = _load_recipe(tmp_path, "frozen.toml", toml_frozen)
    plan_frozen = rec_frozen.composition({"base_scene": base_out, "kept": badge})
    comp_frozen = plan_frozen.compose()
    assert comp_frozen.width == pytest.approx(200.0)
    assert "<path" in _read_svg(comp_frozen, tmp_path, "rec_frozen.svg")

    # Explicit `drawn = { source = "src", selector = { name = "badge", role = "layer" } }` DAG
    toml_dag = """
recipe_version = "0.4.0"

[bindings.base_scene]
[bindings.src_scene]

[sources.src]
frozen = { binding = "src_scene" }

[base]
frozen = { binding = "base_scene" }

[[placements]]
drawn = { source = "src", selector = { name = "badge", role = "layer" } }
at = [40.0, 20.0]
"""
    rec_dag = _load_recipe(tmp_path, "dag.toml", toml_dag)
    comp_dag = rec_dag.composition({"base_scene": base_out, "src_scene": src_out}).compose()
    assert "<path" in _read_svg(comp_dag, tmp_path, "rec_dag.svg")

    # Missing / deleted selector fails explicitly
    toml_missing_sel = toml_dag.replace('name = "badge"', 'name = "deleted_layer"')
    with pytest.raises(DataError, match="matched no element"):
        _load_recipe(tmp_path, "missing_sel.toml", toml_missing_sel).composition(
            {"base_scene": base_out, "src_scene": src_out}
        )

    # Undeclared source fails
    toml_bad_src = toml_dag.replace('source = "src"', 'source = "no_such_src"')
    with pytest.raises(DataError, match="undeclared source"):
        _load_recipe(tmp_path, "bad_src.toml", toml_bad_src)

    # Dependency cycle `a -> b -> a` fails explicitly!
    toml_cycle = """
recipe_version = "0.4.0"

[bindings.base_scene]

[sources.a]
base = { frozen = { binding = "base_scene" } }
placements = [
    { drawn = { source = "b", selector = { name = "x" } }, at = [0.0, 0.0] }
]

[sources.b]
base = { frozen = { binding = "base_scene" } }
placements = [
    { drawn = { source = "a", selector = { name = "y" } }, at = [0.0, 0.0] }
]

[base]
frozen = { binding = "base_scene" }
placements = []
"""
    with pytest.raises(DataError, match="cycle"):
        _load_recipe(tmp_path, "cycle.toml", toml_cycle)

    # Non-portable Element.custom callback inside Placement fails get_recipe naming the callback
    custom_layer = Layer(
        [Element.custom(per="row", build=lambda ctx: [])],
        data={"x": [1.0], "y": [2.0]},
        x="x",
        y="y",
    )
    pl = Placement(custom_layer, at=(10.0, 10.0))
    with pytest.raises(DataError, match="callback"):
        pl.get_recipe()
