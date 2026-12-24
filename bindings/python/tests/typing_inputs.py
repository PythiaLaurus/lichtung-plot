"""Installed public input contracts, not executable rendering tests.

Use strict checking with unused-ignore errors. Each targeted ignore must still
reject its call: an Any-poisoned provider/union makes these guards fail. The
adjacent configuration follows real pandas source when no pandas-stubs provider
is installed; it does not supply replacement pandas declarations.
"""

from __future__ import annotations

from datetime import date, datetime, time, timedelta
from decimal import Decimal
from typing import Literal

import pandas as pd
import polars as pl
from typing_extensions import assert_type

from lichtung_plot import Canvas, Element, NumericFormat, Text, bar, col, cols, heatmap, line, matrix, scatter, table
from lichtung_plot.coordinates import CalendarUnit, SecondaryAxis, TickGeneration, TimeTicks, UnitTransform
from lichtung_plot.elements import CellHit, CellRole, DrawnElement, ElementRef, Hit, SignificanceLayout
from lichtung_plot.formatting import TimeFormat, TimeGranularity
from lichtung_plot.plots import Bar, Cell, CellSide, CellStyle, Heatmap, Matrix, Scatter, Table
from lichtung_plot.stats import FitDiagnostics
from lichtung_plot.style import Stroke
from lichtung_plot.units import Equivalency, Quantity, Unit
from lichtung_plot.data import Date, DateValues, Duration, RawKey, Timestamp, TimeValues
from lichtung_plot.scales import ColorChannel



def fit_contract(diagnostics: FitDiagnostics) -> None:
    assert_type(diagnostics.r_squared, float | None)


def table_contract(frame: pd.DataFrame) -> None:
    t = table(frame, columns=cols["a"])
    assert_type(t, Table)
    assert_type(t.cell(0, 0).value, RawKey | Decimal | time | datetime | timedelta | None)
    fmt = NumericFormat()
    assert_type(t.numeric_format(fmt, target="table_value", owner=1), Table)
    t.numeric_format(fmt, target="table_value")  # type: ignore[call-overload]
    t.x_limits(0.0, 1.0)  # type: ignore[attr-defined]


def table_style_contract(style: CellStyle, cell: Cell) -> None:
    assert_type(style.get_edge(CellSide.RIGHT), Stroke | Literal[False] | None)
    assert_type(style.copy_with(fill=None, left=False), CellStyle)
    style.edge("side", None)  # type: ignore[arg-type]
    cell.copy_with(style=False)  # type: ignore[arg-type]


def cell_hit_contract(hit: Hit, cell: CellHit) -> None:
    assert_type(hit.cell, CellHit | None)
    assert_type(cell.role, CellRole)
    assert_type(cell.row_slot, int | None)
    assert_type(cell.column_slot, int | None)
    assert_type(cell.row_id, int | None)
    assert_type(cell.cell, Cell)


def exact_tick_boundaries(times: TimeValues, t: Timestamp, labels: list[tuple[float, str]]) -> None:
    plot = scatter(x=times, y=[1., 2.])
    label = Text.math("v_2")
    plot.x_ticks([(t, label)]).y_ticks(labels)
    assert_type(plot.get_x_tick_generation(), TickGeneration | TimeTicks)
    assert_type(plot.get_y_tick_generation(), TickGeneration | TimeTicks)
    assert_type(plot.get_x_tick_generation().is_function, bool)
    plot.y_ticks([(1., "one"), (2., label)]).x_ticks(((t, "start"),))
    plot.x_ticks([("bad", label)])  # type: ignore[list-item]
    plot.y_ticks([(1., 42)])  # type: ignore[list-item]
    plot.y_ticks([[1., "one"]])  # type: ignore[list-item]
    sec = SecondaryAxis.independent("top", limits=(t, t), label=label).ticks([(t, label)])
    assert_type(sec.label, Text | None)
    assert_type(sec.window, tuple[float, float] | tuple[date | Date, date | Date] | tuple[Timestamp, Timestamp] | tuple[Duration, Duration] | None)
    assert_type(SecondaryAxis.independent("right", limits=(date(2024, 1, 1), date(2024, 1, 2))).ticks(labels), SecondaryAxis)
    converted = SecondaryAxis.converted("right", UnitTransform.affine(2., 0.), label=label)
    assert_type(converted.label, Text | None)
    assert_type(converted.ticks([(1., label)]), SecondaryAxis)
    plot.floating_axis(fixed="y", at=1., name="cut", label=label)
    plot.floating_axis(fixed="y", at=1., ticks=[(1., label)])  # type: ignore[list-item]
    SecondaryAxis.independent("top", limits=(t, 1.))  # type: ignore[arg-type]
    SecondaryAxis.independent("top").ticks([(1., 42)])  # type: ignore[list-item]


def distribution_measurements() -> None:
    from lichtung_plot import density, histogram, raincloud

    sample = histogram(samples=[10., 11., 12.]).x_unit("s")
    hist = sample.x_target_unit("Hz", equivalency=Equivalency.period_frequency()).stat_result()
    assert_type(hist.kde_bandwidth_unit, Unit | None)
    assert_type(hist.bins.fields()[0].get_unit(), Unit | None)
    bins = hist.geometry.get_bins()
    histogram(bin_lower=bins.bin_lower, bin_upper=bins.bin_upper, bin_height=bins.bin_height,
              bin_stat=hist.bin_stat)
    result = density(value=bins.bin_lower).stat_result()
    assert_type(result.bandwidth_unit, Unit | None)
    assert_type(result.fields.fields()[0].get_unit(), Unit | None)
    cloud = raincloud(category=["a"] * 3, value=[10., 11., 12.]).y_unit("s").stat_result()
    assert_type(raincloud(geometry=cloud).stat_result().point_y.unit, Unit | None)


def custom_stat_fields() -> None:
    from lichtung_plot.elements import after_stat, MappingExpression
    from lichtung_plot.stats import StatField

    assert_type(after_stat(StatField.numeric("height")), MappingExpression)
    after_stat("height")  # type: ignore[arg-type]


def temporal_tick_boundaries(days: DateValues, times: TimeValues, unit: CalendarUnit) -> None:
    extended = Date.fromisoformat("10000-01-01")
    assert_type(extended, Date)
    assert_type(DateValues("date", [extended, date.max])[0], date | Date | None)
    assert_type(extended.isoformat(), str)
    scatter(x=[Date(0, 1, 1), extended], y=[1., 2.]).x_limits(date.max, extended)
    patterns: dict[TimeGranularity, str] = {"day": "%d", "subsecond": "%S.%f"}
    fmt = TimeFormat.concise(
        locale="fr", formats=patterns, zero_formats={"day": "%d %b"},
        context_formats={"day": "%Y"},
    )
    line(x=days, y=[1., 2.]).x_tick_generation(TimeTicks.calendar(unit, format=fmt))
    scatter(x=times, y=[1., 2.]).x_tick_generation(TimeTicks.elapsed(Duration(1), format=fmt))
    ticks = TimeTicks.function(lambda ctx: ctx.domain, format=fmt)
    SecondaryAxis.independent("top").generation(ticks)
    if ticks.format is not None and ticks.format.formats is not None:
        pattern: str = ticks.format.formats["day"]
        ticks.with_format(pattern)
        ticks.format.formats["day"] = "%Y"  # type: ignore[index]
    assert_type(TimeTicks.calendar("minute", ambiguous="later", nonexistent="skip"), TimeTicks)
    TimeTicks.calendar("hour", ambiguous="first")  # type: ignore[arg-type]
    TimeTicks.calendar("day", nonexistent="later")  # type: ignore[arg-type]
    weeks = TimeTicks.calendar("week", step=2, week_anchor=date(2024, 1, 7))
    assert_type(weeks.week_anchor, date | Date | None)
    assert_type(weeks.with_week_anchor(extended), TimeTicks)
    weeks.with_week_anchor("2024-01-07")  # type: ignore[arg-type]
    TimeTicks.calendar("subsecond")  # type: ignore[arg-type]
    TimeTicks.calendar("month", format=NumericFormat())  # type: ignore[arg-type]
    TimeFormat.concise(formats={"quarter": "%m"})  # type: ignore[dict-item]
    TimeFormat.concise(zero_formats={"week": "%d"})  # type: ignore[dict-item]
    TimeFormat.concise(context_formats={"day": NumericFormat()})  # type: ignore[dict-item]
    TimeFormat.concise(show_context=1)  # type: ignore[arg-type]
    TimeTicks.function(lambda ctx: [0.0])  # type: ignore[list-item]


def heatmap_cell_roles(frame: pd.DataFrame) -> None:
    grid: Heatmap = heatmap(frame, grid=cols["a", "b"]).y_labels(col["label"])
    grid.annotations(True).cell_value_format(None)
    grid.annotations(NumericFormat())  # type: ignore[arg-type]
    grid.highlight_cells([[True, False], [False, True]])
    grid.y_labels(["First", "Second"])


def sample_bar_policies(sample_bar: Bar) -> None:
    assert_type(sample_bar.weights([1, 2], kind="frequency"), Bar)
    sample_bar.weights([0.5, 1.0], kind="frequency")  # type: ignore[call-overload]


def significance_inputs(frame: pd.DataFrame, plot: Scatter) -> None:
    result_plot = bar(frame, category="category", estimate="mean")
    layout = SignificanceLayout(placement="outside")
    assert_type(result_plot.significance_layout(layout), Bar)
    plot.significance_layout(layout)  # type: ignore[attr-defined]
    result_plot.significance_attached(target="category", marks="p", split="facet")
    result_plot.significance_attached(target=["A"], mark="*", target_value="A")  # type: ignore[call-overload]


def matrix_axis_inputs(frame: pd.DataFrame, plot: Scatter) -> None:
    pairs = matrix(frame, x_vars=cols["x", "y"], y_vars=cols["y"])
    matrix(frame, x_vars=cols["x"])  # type: ignore[call-overload]
    assert_type(pairs.matrix_unit("x", "nm"), Matrix)
    plot.matrix_unit("x", "nm")  # type: ignore[attr-defined]


def role_boundaries(
    frame: pd.DataFrame, series: pd.Series,
    polars_frame: pl.DataFrame, polars_series: pl.Series,
) -> None:
    assert_type(scatter(frame, x=col["x"], y=col["y"]), Scatter)
    assert_type(scatter(x=series, y=polars_series), Scatter)
    scatter(series, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(x=frame, y=[1])  # type: ignore[call-overload]
    scatter(polars_series, x=[0], y=[1])  # type: ignore[call-overload]
    scatter(x=polars_frame, y=[1])  # type: ignore[call-overload]
    scatter(frame, x=cols["x"], y=col["y"])  # type: ignore[call-overload]


def frozen_element_replacement(
    piece: DrawnElement,
    ref: ElementRef,
    unrelated: object,
) -> None:
    _el: Element = Element.frozen(piece)
    Element.frozen(unrelated)  # type: ignore[arg-type]
    plot = scatter(x=[1.0, 2.0], y=[3.0, 4.0])
    plot.replace_element(ref, piece)
    plot.replace_element(ref, unrelated)  # type: ignore[arg-type]


def measured_scales_contract(plot: Scatter, canvas: Canvas) -> None:
    from lichtung_plot.data import NumericValues
    from lichtung_plot.scales import ColorDomain, ScaleChannel, ScaleRef, SizeScale
    from lichtung_plot.units import Equivalency, UnitTarget

    color = ScaleChannel.POINT_COLOR
    size = ScaleChannel.SIZE
    mounted = ScaleRef.at((0, 1), channel=color)
    mass = NumericValues.measured([1., 2.], Unit("kg"))
    assert_type(mass, NumericValues)
    assert_type(ColorChannel.numeric(mass).unit, Unit | None)
    assert_type(ColorDomain(Quantity(0., "kg"), Quantity(2000., "g")).unit, Unit | None)
    plot.point_size(mass, SizeScale.area(2., 6., domain=(Quantity(1., "kg"), Quantity(2., "kg"))))
    assert_type(plot.scale_target_unit(size, UnitTarget.automatic()), Scatter)
    assert_type(plot.get_scale_target_unit(size), UnitTarget | None)
    assert_type(plot.get_effective_scale_unit(size), Unit | None)
    assert_type(plot.get_scale_physical_domain(size), tuple[tuple[float, float], Unit | None] | None)
    assert_type(plot.clear_scale_target_unit(size), Scatter)
    assert_type(canvas.scale_target_unit(mounted, "THz", equivalency=Equivalency.spectral()), Canvas)
    assert_type(canvas.get_scale_equivalency(mounted), Equivalency | None)
    assert_type(canvas.get_scale_unit(mounted), Unit | None)
    assert_type(canvas.clear_scale_target_unit(mounted), Canvas)
    plot.scale_target_unit("color", "Hz")  # type: ignore[arg-type]
    canvas.scale_target_unit(color, "Hz")  # type: ignore[arg-type]
