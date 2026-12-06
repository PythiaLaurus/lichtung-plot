"""Installed public input contracts, not executable rendering tests.

Use strict checking with unused-ignore errors. Each targeted ignore must still
reject its call: an Any-poisoned provider/union makes these guards fail. The
adjacent configuration follows real pandas source when no pandas-stubs provider
is installed; it does not supply replacement pandas declarations.
"""

from __future__ import annotations

import pandas as pd
import polars as pl

from lichtung_plot import Canvas, Color, NumericFormat, bar, beeswarm, col, cols, heatmap, line_path, matrix, scatter
from lichtung_plot.plots import Beeswarm, Heatmap, LinePath, Matrix
from lichtung_plot.data import Wide
from lichtung_plot.scales import Alpha, AlphaValues


def role_boundaries(
    frame: pd.DataFrame,
    series: pd.Series,
    polars_frame: pl.DataFrame,
    polars_series: pl.Series,
    expression: pl.Expr,
    lazy: pl.LazyFrame,
    unrelated: object,
    float_ids: list[float],
) -> None:
    # Both pandas directions are essential: source-follow must retain nominal
    # DataFrame/Series boundaries, not merely reject unrelated builtin values.
    scatter(series, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(x=frame, y=[1])  # type: ignore[call-overload]
    scatter(polars_series, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(x=polars_frame, y=[1])  # type: ignore[call-overload]
    scatter([0, 1], x=[0], y=[1])  # type: ignore[call-overload]
    scatter([[0, 1]], x=[0], y=[1])  # type: ignore[call-overload]
    scatter(expression, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(lazy, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(unrelated, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(x=unrelated, y=[1])  # type: ignore[call-overload]
    scatter(x=[0], y=[1], unset=unrelated)  # type: ignore[call-overload]
    scatter(x=expression, y=[1])  # type: ignore[call-overload]
    scatter(x=[0], y=lazy)  # type: ignore[call-overload]
    scatter(frame, x=cols["x"], y=col["y"])  # type: ignore[call-overload]
    scatter(frame, x=col["x"], y=col["y"], hue=cols["group"])  # type: ignore[call-overload]
    scatter(x=None, y=[1])  # type: ignore[call-overload]
    scatter(x=[0], y=None)  # type: ignore[call-overload]

    plot = scatter(frame, x=col["x"], y=col["y"])
    plot.numeric_format(NumericFormat(), target="x_tick").x_tick_format(None)
    plot.numeric_format(None, target="not_a_target")  # type: ignore[call-overload]
    plot.get_numeric_format(target="y_tick")
    pairs: Matrix = matrix(frame, variables=cols["x", "y"])
    pairs.matrix_tick_format("x", NumericFormat()).numeric_format(None, target="matrix_tick", variable="x")
    pairs.get_numeric_format(target="matrix_tick", variable=("raw", 2))
    pairs.numeric_format(None, target="matrix_tick")  # type: ignore[call-overload]
    plot.numeric_format(None, target="x_tick", variable="x")  # type: ignore[call-overload]
    plot.matrix_tick_format("x", None)  # type: ignore[attr-defined]
    plot.hue(cols["group"])  # type: ignore[arg-type]
    plot.hue(frame)  # type: ignore[arg-type]
    plot.hue(polars_frame)  # type: ignore[arg-type]
    plot.hue(expression)  # type: ignore[arg-type]
    plot.hue(None)  # type: ignore[arg-type]
    plot.source_rows(float_ids)  # type: ignore[arg-type]
    plot.source_rows(None)  # type: ignore[arg-type]
    plot.labels(None)  # type: ignore[arg-type]
    Canvas.grid(1, 1).labels(None)  # type: ignore[arg-type]
    grid: Heatmap = heatmap(frame, grid=cols["a", "b"]).y_labels(col["label"])
    grid.annotations(True).cell_value_format(None)
    grid.annotations(NumericFormat())  # type: ignore[arg-type]
    grid.highlight_cells([[True, False], [False, True]])
    grid.y_labels(["First", "Second"])
    path: LinePath = line_path(x=[0.0, 1.0, 0.0], y=[0.0, 1.0, 2.0])
    path.show_markers(False)
    line_path(frame, x="x", y="y", group=col["path"]).show_markers(True)
    swarm: Beeswarm = beeswarm(category=["A", "B"], value=[1, 2])
    swarm.preflight()
    beeswarm(frame, category="group", value="value", color=Color.hex("#12345680"))
    beeswarm(frame, category="group", value="value", color=col["value"])
    plot.hue(Wide.cells(["A", "B"]))
    plot.hue(Wide.columns())
    plot.facet_grid(Wide.columns(), Wide.cells(["A", "B"]))
    plot.point_alpha(fixed=0.5)
    plot.point_alpha(single=col["quality"])
    plot.point_alpha(Wide.cells([0.0, 0.5]), linear=((0., 1.), (0.25, 1.)))
    plot.point_alpha(Alpha.observations(AlphaValues("opacity", [0.5])))
    plot.point_alpha(None)
    plot.point_alpha(Alpha.keyed([0.5], keys=[("group", ["A"])], data=None))
    plot.point_alpha(fixed=0.5, single=[0.5])  # type: ignore[call-overload]
    plot.point_alpha(frame)  # type: ignore[call-overload]
    result_plot = bar(frame, category="category", estimate="mean")
    result_plot.significance_attached(target="category", marks="p", split="facet")
    result_plot.significance_pairwise(
        frame, left_value="A", right="arm", marks="p", split_row="site", split_column="sex",
    )
    result_plot.significance_attached(data=None, target_value="A", mark="*", facet=("site", "sex"))
    result_plot.significance_attached(target_value="A", mark="*", facet=frame)  # type: ignore[call-overload]
    result_plot.significance_pairwise(
        left_value="A", right_value="B", marks=["significant"],  # type: ignore[arg-type]
    )
    result_plot.significance_attached(target=["A"], mark="*", target_value="A")  # type: ignore[call-overload]
