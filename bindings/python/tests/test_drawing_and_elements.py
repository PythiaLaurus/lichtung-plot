"""Python custom-element callback counts, recipe non-portability, and cycle-GC checks."""

from __future__ import annotations

import gc
import weakref
from pathlib import Path

import pytest

import lichtung_plot as lp
from lichtung_plot import Element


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
    el = Element.custom(per="row", build=lambda ctx, box=box: (box.plot, Element.point(x=0.0, y=0.0))[1])
    cyc = lp.Drawing().add(lp.Layer([el], x=[1.0], y=[1.0]))
    box.plot = cyc
    ref = weakref.ref(cyc)
    del el, cyc, box
    gc.collect()
    assert ref() is None
