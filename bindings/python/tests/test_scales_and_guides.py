"""Python callback-scale GC root retention, release, and non-portability checks."""

from __future__ import annotations

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import AxisScale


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

    # Ergonomic shorthand unions across scales, colors, formats, paints, guides and themes.
    from lichtung_plot.coordinates import Axis, AxisRef, MinorTicks, SecondaryAxis
    from lichtung_plot.elements import PixelData
    from lichtung_plot.guides import LegendGroup, LegendSymbol
    from lichtung_plot.layout import RelativeSpacing
    from lichtung_plot.scales import (
        AccentPalette, AlphaMapping, CategoricalColorMap, ColorDomain, ColorStop,
        ComponentColorScale, ContinuousColorScale, DivergingGradient,
        QualitativePalette, SequentialGradient,
    )
    from lichtung_plot.style import OpaqueColor, Paint, PaintStop, PathEffect, Stroke
    from lichtung_plot.theme import (
        OutlineTheme, PointOutlineTheme, SolidStrokeTheme, StrokeTheme, SurfaceTheme, TextTheme,
    )

    named_ids = QualitativePalette.named_ids()
    assert set(named_ids) == {
        "seaborn:deep", "seaborn:muted", "seaborn:pastel", "seaborn:colorblind",
        "okabe_ito", "tableau10",
    }
    for pal_id in named_ids:
        assert len(QualitativePalette.named(pal_id).colors) >= 8

    # OpaqueColor | str shorthands and translucent-hex rejection.
    pal = QualitativePalette.fixed(["#1f77b4", "css:crimson", OpaqueColor(10, 20, 30)])
    assert pal.copy_with(colors=["xkcd:sky blue", "crayon:Green"]).colors[0] == OpaqueColor.named("xkcd:sky blue")
    assert len(QualitativePalette.extendable(["#112233", "css:navy"]).colors) == 2
    assert len(AccentPalette(["#112233", "css:teal"]).seeds) == 2
    assert ColorStop(0.5, "#112233").copy_with(color="css:gold").color == OpaqueColor.named("css:gold")
    seq_grad = SequentialGradient([(0.0, "#112233"), (1.0, "css:white")])
    assert seq_grad.copy_with(stops=[(0.0, "css:navy"), ColorStop(1.0, "#ffffff")]).stops[0].color == OpaqueColor.named("css:navy")
    assert len(SequentialGradient.light("css:steelblue").stops) >= 2
    assert len(SequentialGradient.dark("#336699").stops) >= 2
    assert len(SequentialGradient.blend(["#112233", "css:crimson"]).stops) >= 2
    div_grad = DivergingGradient([(0.0, "#2166ac"), (0.5, "#f7f7f7"), (1.0, "#b2182b")])
    assert div_grad.copy_with(stops=[(0.0, "css:blue"), (0.5, "css:white"), (1.0, "css:red")]).neutral == OpaqueColor.named("css:white")
    with pytest.raises(lp.DataError):
        QualitativePalette.fixed(["#11223380"])
    with pytest.raises(TypeError):
        QualitativePalette.fixed([lp.Color(1, 2, 3, alpha=0.5)])

    # Categorical & continuous scale auto-wrapping + ColorDomain tuple shorthand.
    cmap = CategoricalColorMap([("A", "#1f77b4"), ("B", "css:crimson")])
    sc = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).hue(["A", "B"])
    sc.categorical_color_scale(pal).categorical_color_scale(cmap)
    sc_num = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).point_color(numeric=[0.0, 1.0]).continuous_color_scale(seq_grad)
    with pytest.raises(TypeError):
        sc_num.continuous_color_scale(div_grad)  # type: ignore[arg-type]
    px_scalar = PixelData.scalar([[0.0, 1.0]], color_scale=seq_grad, missing_color="#cccccc")
    assert px_scalar.width == 2
    with pytest.raises(TypeError):
        PixelData.scalar([[0.0, 1.0]], color_scale=div_grad)  # type: ignore[arg-type]

    cscale = ContinuousColorScale.sequential(gradient=seq_grad, domain=(0.0, 10.0))
    assert cscale.domain == ColorDomain(0.0, 10.0)
    assert cscale.copy_with(domain=(1.0, 5.0)).domain == ColorDomain(1.0, 5.0)
    dscale = ContinuousColorScale.diverging(0.0, gradient=div_grad, domain=(-2.0, 2.0))
    assert dscale.domain == ColorDomain(-2.0, 2.0)
    comp = ComponentColorScale.table([["#000000", "#ff0000"], ["#00ff00", "#ffff00"]], domains=((0.0, 1.0), (2.0, 3.0)))
    assert comp.domains == [ColorDomain(0.0, 1.0), ColorDomain(2.0, 3.0)]
    assert comp.copy_with(domains=(None, (0.0, 10.0))).domains == [None, ColorDomain(0.0, 10.0)]

    # Color | OpaqueColor | str across plots, guides, legends, paints, elements, and themes.
    sc_col = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    sc_col.point_color("#1f77b4").point_color(OpaqueColor(1, 2, 3)).point_color(colors=["#112233", "css:crimson"])
    sc_col.labels_at(["a", "b"], color="css:navy")
    sc_col.guide_horizontal(1.5, color="#33333380").guide_vertical(0.5, color="css:gray")
    sc_col.guide_segment(0.0, 1.0, 1.0, 2.0, color=OpaqueColor(20, 30, 40))
    sc_col.guide_line((0.0, 1.0), slope=1.0, color="xkcd:sky blue")
    sc_col.guide_x_band(0.2, 0.8, fill="#11223340", color="css:steelblue")
    sc_col.guide_y_band(1.2, 1.8, fill="css:lightgray", color="#222222")
    lp.line(x=[0.0, 1.0], y=[1.0, 2.0]).point_layer(x=[0.5], y=[1.5], color="css:crimson", labels_at=["p"], label_color="#222222")
    lp.dumbbell(category=["A"], left=[1.0], right=[2.0], left_label="L", left_color="#1f77b4", right_label="R", right_color="css:crimson")
    assert LegendSymbol.point("css:steelblue") == LegendSymbol.point(lp.Color.named("css:steelblue"))
    assert LegendSymbol.line("#11223380") == LegendSymbol.line(lp.Color.hex("#11223380"))
    assert LegendSymbol.fill(OpaqueColor(5, 6, 7)) == LegendSymbol.fill(lp.Color(5, 6, 7))

    assert SurfaceTheme(canvas_root="#ffffff", plot_panel="css:whitesmoke").canvas_root == lp.Color(255, 255, 255)
    assert StrokeTheme(color="css:black", width=1.0, pattern="solid").color == lp.Color(0, 0, 0)
    assert SolidStrokeTheme(color="#112233", width=1.0).color == lp.Color.hex("#112233")
    assert OutlineTheme(color=OpaqueColor(1, 2, 3), width=1.0).color == lp.Color(1, 2, 3)
    assert PointOutlineTheme(color="#ffffff", width_ratio=RelativeSpacing(0.1)).color == lp.Color(255, 255, 255)
    assert TextTheme(family="sans-serif", color="css:black", font_size=10.0, weight="normal", line_height=1.2).color == lp.Color(0, 0, 0)

    # Tier 2 Paint / Stroke / PathEffect / Element shorthands.
    assert PaintStop(0.5, "css:red").color == lp.Color.named("css:red")
    assert Paint.solid("#112233") == Paint.solid(lp.Color.hex("#112233"))
    assert Paint.linear((0.0, 0.0), (1.0, 1.0), [(0.0, "#000000"), (1.0, "css:white")]) is not None
    assert Paint.radial((0.5, 0.5), 0.5, [(0.0, "css:white"), (1.0, "#000000")]) is not None
    assert Paint.hatch(45.0, 4.0, 1.0, "#112233", background="css:white").background("#ffffff") is not None
    assert Stroke("#112233", 2.0).paint == Paint.solid("#112233")
    assert PathEffect.shadow("#00000040", (1.0, 1.0)) is not None
    rect_el = lp.Element.rect(0.0, 0.0, 1.0, 1.0).fill("css:steelblue")
    line_el = lp.Element.line(x=[0.0, 1.0], y=[0.0, 1.0]).stroke("#112233")
    pt_el = lp.Element.point(x=0.5, y=0.5).point_outline("css:white")
    assert rect_el.properties().fill == Paint.solid("css:steelblue")
    assert line_el.properties().stroke == Stroke("#112233", 1.0)
    assert pt_el.properties().point_outline == Stroke("css:white", 1.0)

    # Tier 1 #6 NumericFormat | str | None across formatters, guides and axes.
    sc_fmt = (
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
        .x_tick_format(".1f")
        .y_tick_format(".2f")
        .point_size([1.0, 2.0])
        .point_size_label_format(".0f")
        .point_color(numeric=[0.0, 1.0])
        .color_label_format(".1f")
        .secondary_axis(SecondaryAxis.independent("top", limits=(0.0, 1.0)).format(".1f"))
        .secondary_tick_format(AxisRef.secondary("top"), ".2f")
        .axis_in("x", format=".3f", minor_format=".1f")
    )
    assert sc_fmt.get_numeric_format(target="x_tick") is not None
    assert sc_fmt.get_numeric_format(target="point_size_label") is not None
    lp.line(x=[0.0, 1.0], y=[1.0, 2.0]).line_width([1.0, 2.0]).line_width_label_format(".1f")
    lp.coefficient(term=["a"], estimate=[1.0], lower=[0.5], upper=[1.5]).estimate_label_format(".2f")
    lp.heatmap(grid=[[1.0, 2.0], [3.0, 4.0]]).cell_value_format(".1f")
    import pandas as pd

    lp.matrix(pd.DataFrame({"a": [1.0, 2.0], "b": [2.0, 3.0]}), variables=lp.cols["a", "b"]).matrix_tick_format("a", ".1f")
    lp.waterfall(category=["A", "B"], delta=[1.0, -0.5], base=0.0).total_format(".1f")
    lp.table(rows=[[1.23, 4.56]]).table_value_format(0, ".1f")
    assert MinorTicks.automatic().format(".1f").get_format() is not None
    assert Axis.bottom(window=(0.0, 1.0), format=".1f", minor_format=".2f").get_options().format is not None
    assert LegendGroup.colorbar(ContinuousColorScale.sequential(), domain=(0.0, 1.0), format=".1f") is not None
    assert LegendGroup.alpha(AlphaMapping.linear((0.0, 1.0), (0.2, 1.0)), LegendSymbol.fill("#112233"), format=".1f") is not None
