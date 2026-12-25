"""Check public input contracts against installed declarations.

Use strict checking with unused-ignore errors. Each targeted ignore must still
reject its call: an Any-poisoned provider/union makes these guards fail. The
adjacent configuration follows real pandas source when no pandas-stubs provider
is installed; it does not supply replacement pandas declarations.
"""

from __future__ import annotations

from typing import Literal

import pandas as pd
import polars as pl
from lichtung_plot import (
    Canvas,
    NumericFormat,
    Text,
    bar,
    col,
    cols,
    matrix,
    scatter,
    table,
)
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import Timestamp
from lichtung_plot.elements import CellHit, DrawnElement, ElementRef, Hit
from lichtung_plot.plots import (
    Bar,
    CellSide,
    CellStyle,
    Heatmap,
    Matrix,
    Scatter,
    Table,
)
from lichtung_plot.stats import FitDiagnostics
from lichtung_plot.style import Stroke
from typing_extensions import assert_type


def fit_contract(diagnostics: FitDiagnostics) -> None:
    assert_type(diagnostics.r_squared, float | None)


def table_value_format_requires_a_column(frame: pd.DataFrame) -> None:
    t = table(frame, columns=cols["a"])
    fmt = NumericFormat()
    assert_type(t.numeric_format(fmt, target="table_value", owner=1), Table)
    t.numeric_format(fmt, target="table_value")  # type: ignore[call-overload]


def cell_edges_distinguish_inheritance_from_suppression(style: CellStyle) -> None:
    assert_type(style.get_edge(CellSide.RIGHT), Stroke | Literal[False] | None)
    style.edge(CellSide.RIGHT, False)
    style.edge(CellSide.RIGHT, True)  # type: ignore[arg-type]


def cell_hit_may_lack_an_observation(hit: Hit) -> None:
    assert_type(hit.cell, CellHit | None)
    if hit.cell is not None:
        assert_type(hit.cell.row_slot, int | None)
        assert_type(hit.cell.row_id, int | None)


def exact_ticks_pair_an_axis_coordinate_with_a_label(
    plot: Scatter, t: Timestamp
) -> None:
    label = Text.math("v_2")
    assert_type(plot.x_ticks([(t, label)]), Scatter)
    plot.x_ticks([("bad", label)])  # type: ignore[list-item]
    plot.x_ticks([(t, 42)])  # type: ignore[list-item]


def supplied_bins_accept_the_result_columns() -> None:
    from lichtung_plot import histogram
    from lichtung_plot.plots import Histogram

    result = histogram(samples=[10.0, 11.0, 12.0]).stat_result()
    bins = result.geometry.get_bins()
    assert_type(
        histogram(
            bin_lower=bins.bin_lower,
            bin_upper=bins.bin_upper,
            bin_height=bins.bin_height,
            bin_stat=result.bin_stat,
        ),
        Histogram,
    )
    histogram(bin_lower=bins.bin_lower, bin_upper=bins.bin_upper)  # type: ignore[call-overload]


def custom_stat_fields() -> None:
    from lichtung_plot.elements import MappingExpression, after_stat
    from lichtung_plot.stats import StatField

    assert_type(after_stat(StatField.numeric("height")), MappingExpression)
    after_stat("height")  # type: ignore[arg-type]


def temporal_tick_callback_cannot_return_numeric_positions() -> None:
    assert_type(TimeTicks.function(lambda ctx: ctx.domain), TimeTicks)
    TimeTicks.function(lambda ctx: [0.0])  # type: ignore[list-item]


def heatmap_cell_roles(grid: Heatmap) -> None:
    grid.annotations(True).cell_value_format(NumericFormat())
    grid.annotations(NumericFormat())  # type: ignore[arg-type]


def sample_bar_policies(sample_bar: Bar) -> None:
    assert_type(sample_bar.weights([1, 2], kind="frequency"), Bar)
    sample_bar.weights([0.5, 1.0], kind="frequency")  # type: ignore[call-overload]


def significance_inputs(frame: pd.DataFrame) -> None:
    result_plot = bar(frame, category="category", estimate="mean")
    result_plot.significance_attached(target="category", marks="p", split="facet")
    result_plot.significance_attached(target=["A"], mark="*", target_value="A")  # type: ignore[call-overload]


def matrix_axis_inputs(frame: pd.DataFrame) -> None:
    assert_type(matrix(frame, x_vars=cols["x", "y"], y_vars=cols["y"]), Matrix)
    matrix(frame, x_vars=cols["x"])  # type: ignore[call-overload]


def role_boundaries(frame: pd.DataFrame, series: pd.Series, column: pl.Series) -> None:
    assert_type(scatter(frame, x=col["x"], y=col["y"]), Scatter)
    assert_type(scatter(x=series, y=column), Scatter)
    scatter(series, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(x=frame, y=[1])  # type: ignore[call-overload]
    scatter(frame, x=cols["x"], y=col["y"])  # type: ignore[call-overload]


def frozen_element_replacement(
    plot: Scatter, piece: DrawnElement, ref: ElementRef
) -> None:
    plot.replace_element(ref, piece)
    plot.replace_element(ref, object())  # type: ignore[arg-type]


def mounted_scale_requires_an_owner(canvas: Canvas) -> None:
    from lichtung_plot.scales import ScaleChannel, ScaleRef

    color = ScaleChannel.POINT_COLOR
    mounted = ScaleRef.at((0, 1), channel=color)
    assert_type(canvas.scale_target_unit(mounted, "Hz"), Canvas)
    canvas.scale_target_unit(color, "Hz")  # type: ignore[arg-type]
