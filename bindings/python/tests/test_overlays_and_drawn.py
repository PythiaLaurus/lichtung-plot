"""Python-binding overlay and drawn-element contracts:
- `0/0/2` callback matrix (`read_element` callback root retention across `del p; gc.collect()`,
  frozen shorthand vs cross-output `DrawnElement` vs re-evaluated declaration, raise mode,
  and foreign-ref rejection).
- Overlay `split` source isolation on pandas DataFrames, literal `facet="all"` `KeyError` vs
  `target="all"` broadcast, 2-tuple `facet` vs `split` disambiguation, and atomic converted
  secondary-axis rejection.
"""

from __future__ import annotations

import gc
from pathlib import Path

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot import Color, DataError, Drawing, Element, Layer
from lichtung_plot.coordinates import AxisRef, SecondaryAxis, UnitTransform
from lichtung_plot.elements import DrawnElement, ElementRole
from lichtung_plot.layout import FacetCell, FacetKey, FacetMargin, PanelPath
from lichtung_plot.style import Paint, Stroke


def _read_svg(out: object, tmp_path: Path, name: str) -> str:
    p = tmp_path / name
    out.svg(p)  # type: ignore[attr-defined]
    return p.read_text(encoding="utf-8")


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
    with pytest.raises(KeyError) as missing:
        p.copy().overlay(q, facet=FacetKey.raw(("N", "all")))
    assert missing.value.args == (("N", "all"),)
    with pytest.raises((DataError, KeyError)):
        p.copy().overlay(q, facet=FacetMargin.total())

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
