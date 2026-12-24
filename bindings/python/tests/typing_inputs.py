"""Installed public input contracts, not executable rendering tests.

Use strict checking with unused-ignore errors. Each targeted ignore must still
reject its call: an Any-poisoned provider/union makes these guards fail. The
adjacent configuration follows real pandas source when no pandas-stubs provider
is installed; it does not supply replacement pandas declarations.
"""

from __future__ import annotations

from datetime import date, datetime, time, timedelta
from decimal import Decimal
from statistics import median
from typing import Callable, Literal

import pandas as pd
import polars as pl
from typing_extensions import assert_type

from lichtung_plot import Canvas, Color, Element, NumericFormat, Text, Theme, bar, beeswarm, col, cols, heatmap, line, line_path, matrix, scatter, table
from lichtung_plot.coordinates import AxisRef, CalendarUnit, SecondaryAxis, TickGeneration, TimeTicks, UnitTransform
from lichtung_plot.elements import CellHit, CellRole, DrawnElement, ElementRef, Hit, SignificanceLayout
from lichtung_plot.formatting import TimeFormat, TimeGranularity
from lichtung_plot.layout import Insets, Length, PanelPath, TrackSize
from lichtung_plot.plots import Bar, Beeswarm, Cell, CellSide, CellStyle, Heatmap, LinePath, Matrix, Scatter, Table, TableField
from lichtung_plot.stats import FitDiagnostics
from lichtung_plot.style import Paint, Stroke
from lichtung_plot.theme import TextTheme
from lichtung_plot.units import Equivalency, Quantity, Unit, UnitTarget
from lichtung_plot.data import CellValues, Date, DateValues, Duration, RawKey, Timestamp, TimeValues, Wide
from lichtung_plot.recipe import BindingRequirement
from lichtung_plot.scales import Alpha, AlphaValues, ColorChannel, ComponentColorScale



def fit_contract(diagnostics: FitDiagnostics) -> None:
    assert_type(diagnostics.r_squared, float | None)


def table_contract() -> None:
    padding = Insets(left=Length.px(3), right=Length.px(7))
    cell = Cell("value", display=Text("shown"), column_span=2, padding=padding)
    assert_type(cell, Cell)
    assert_type(
        cell.value, RawKey | Decimal | time | datetime | timedelta | None,
    )
    assert_type(cell.with_value(Decimal("1.20")), Cell)
    assert_type(cell.with_value(date(2024, 1, 1)), Cell)
    assert_type(Cell.category(("A", 1)), Cell)
    assert_type(cell.display, Text | None)
    assert_type(cell.display_text, Text)
    assert_type(cell.padding, Insets | None)
    assert_type(cell.row_span, int)
    assert_type(cell.column_span, int)
    assert_type(cell.get_span(), tuple[int, int])
    assert_type(cell.with_value(2**80), Cell)
    assert_type(cell.with_display("other"), Cell)
    assert_type(cell.span(1, 2), Cell)
    assert_type(Cell.missing(), Cell)
    t = table(rows=[["A", 3], [cell, None]])
    assert_type(t, Table)
    frame = pd.DataFrame({"a": [1, 2]})
    assert_type(table(frame, columns=cols["a"]), Table)
    assert_type(table(frame, columns=["a"]), Table)
    assert_type(Table.empty(2, 2), Table)
    assert_type(t.table_shape(), tuple[int, int])
    from lichtung_plot.data import CfTimeReference
    assert_type(t.table_field(0), TableField | None)
    if (field := t.table_field(0)) is not None:
        assert_type(field.measurement_unit, Unit | None)
        assert_type(field.cf_reference, CfTimeReference | None)
    assert_type(t.column_key(0), RawKey)
    assert_type(t.row_slot(0), int)
    assert_type(t.get_source_rows(), tuple[int, ...] | None)
    assert_type(t.cell_by_key(0, 0), Cell)
    assert_type(t.cell(0, 0), Cell)
    assert_type(t.cell(0, 0).row_slot, int | None)
    assert_type(t.cell(0, 0).source_slot, int | None)
    assert_type(t.cell(0, 0).source_field, TableField | None)
    assert_type(t.cell(0, 0).is_valid, bool)
    assert_type(t.source_rows([1, 2]), Table)
    assert_type(t.set_cell(0, 0, cell), Table)
    assert_type(t.set_cell_value(0, 1, 4), Table)
    assert_type(t.column_headers(["a", "b"]), Table)
    assert_type(t.row_headers(["a", "b"]), Table)
    assert_type(t.set_column_header(0, cell), Table)
    assert_type(t.set_row_header(0, cell), Table)
    assert_type(t.column_header(0), Cell)
    assert_type(t.row_header(0), Cell)
    assert_type(t.column_track(0, TrackSize.fixed(80)), Table)
    assert_type(t.get_column_track(0), TrackSize | None)
    assert_type(t.row_track(0, TrackSize.weight(1)), Table)
    assert_type(t.get_row_track(0), TrackSize | None)
    assert_type(t.align_columns("curve", axis="x", positions=[0.0, 2.0]), Table)
    assert_type(t.column_position_reference("s"), Table)
    assert_type(t.column_position_reference(Unit("s")), Table)
    assert_type(t.get_column_position_references(), tuple[Unit, ...] | None)
    assert_type(t.align_columns("curve", positions=[Quantity(0, "s"), Quantity(10, "ms")]), Table)
    assert_type(t.column_position_unit("s"), Table)
    assert_type(t.get_column_position_unit(), str | None)
    alignment = t.get_column_alignment()
    if alignment is not None:
        assert_type(alignment[0], PanelPath)
        assert_type(alignment[1], AxisRef)
        assert_type(
            alignment[2],
            tuple[float | date | Date | datetime | Timestamp | timedelta | Duration, ...],
        )
    fmt = NumericFormat()
    assert_type(t.table_value_format(1, fmt), Table)
    assert_type(t.numeric_format(fmt, target="table_value", owner=1), Table)
    assert_type(t.get_numeric_format(target="table_value", owner=1), NumericFormat | None)
    t.numeric_format(None, target="table_value", owner=1)
    t.numeric_format(fmt, target="table_value")  # type: ignore[call-overload]
    t.numeric_format(fmt, target="table_value", variable=1, owner=1)  # type: ignore[call-overload]
    host = scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    assert_type(host.component(t, side="bottom", gap=4.0), Scatter)
    assert_type(host.component(cell, side="left"), Scatter)
    assert_type(host.get_components()[0].get_table(), Table | None)
    t.x_limits(0.0, 1.0)  # type: ignore[attr-defined]
    t.x_tick_format(None)  # type: ignore[attr-defined]
    t.facet_row("A")  # type: ignore[attr-defined]

def table_style_contract() -> None:
    stroke = Stroke(Color(240, 59, 99), width=2)
    fill = Paint.solid(Color(23, 112, 201))
    style = CellStyle(
        text_style=Theme.publication().typography.composition.body,
        alignment="center",
        padding=Insets.symmetric(horizontal=Length.px(6), vertical=Length.px(3)),
        fill=fill,
        border=stroke,
        top=False,
        edges={CellSide.LEFT: stroke},
    )
    assert_type(style, CellStyle)
    assert_type(style.text_style, TextTheme | None)
    assert_type(style.alignment, Literal["start", "center", "end"] | None)
    assert_type(style.padding, Insets | None)
    assert_type(style.fill, Paint | Literal[False] | None)
    assert_type(style.left, Stroke | Literal[False] | None)
    assert_type(style.get_edge(CellSide.RIGHT), Stroke | Literal[False] | None)
    assert_type(style.edge(CellSide.LEFT, None), CellStyle)
    assert_type(style.border(False), CellStyle)
    assert_type(style.copy_with(fill=None, top=None, left=False), CellStyle)
    CellSide.LEFT.value == "left"
    style.edge("side", stroke)  # type: ignore[arg-type]
    style.copy_with(alignment="middle")  # type: ignore[arg-type]
    cell = Cell("value", display=Text("shown"), style=style, column_span=2, padding=None)
    assert_type(cell.style, CellStyle | None)
    assert_type(cell.copy_with(value=False), Cell)
    assert_type(
        cell.copy_with(
            value=None,
            display=None,
            style=None,
            row_span=None,
            column_span=2,
            padding=Insets(left=Length.px(3)),
        ),
        Cell,
    )
    cell.copy_with(style=False)  # type: ignore[arg-type]
    t = Table.empty(2, 2)
    assert_type(t.table_style(style), Table)
    assert_type(t.get_table_style(), CellStyle | None)
    assert_type(t.row_style(0, style), Table)
    assert_type(t.get_row_style(0), CellStyle | None)
    assert_type(t.column_style(1, style), Table)
    assert_type(t.get_column_style(1), CellStyle | None)
    t.row_style(0, None)  # type: ignore[arg-type]
    t.column_style(1, "style")  # type: ignore[arg-type]
    t.table_style(style).cell(0, 0).copy_with(display=None)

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


def density_fit_and_support() -> None:
    from lichtung_plot import density, histogram, violin
    from lichtung_plot.plots import Density, Histogram, Violin
    from lichtung_plot.data import AxisValues, EvaluationGrid, GroupDimension, NumericValues
    from lichtung_plot.stats import Bandwidth, Kernel, KernelFunction, SampleView

    configured = density(
        value=[10., 11., 12.], kernel="epanechnikov", weights=[0.5, 1., 1.5],
        bandwidth="silverman", adjust=2.0, support=(9., 14.),
        boundary="reflect", support_norm="within_support", cumulative=True, grid=[9., 10., 13., 14.],
    )
    assert_type(configured, Density)
    nodes = EvaluationGrid.points([9., 11., 12., 14.])
    assert_type(configured.grid(None).grid(nodes), Density)
    assert_type(configured.get_grid(), EvaluationGrid | None)
    assert_type(configured.grid_scope(by=["station"]).normalization(by=[GroupDimension.HUE]), Density)
    assert_type(configured.grid_scope("panel").normalization("pooled"), Density)
    assert_type(nodes.get_points(), AxisValues | None)
    assert_type(configured.get_weights(), NumericValues | None)
    assert_type(configured.weights(None).weights([0., 0.5, 1.]), Density)
    assert_type(configured.stat_result().denominator, int | float | None)
    assert_type(configured.kernel("triangular"), Density)
    assert_type(configured.kernel(Kernel.UNIFORM), Density)
    assert_type(configured.bandwidth(Bandwidth.absolute(2.0)), Density)
    assert_type(configured.bandwidth(2.0), Density)
    assert_type(configured.bandwidth(lambda g: float(len(g))), Density)
    rule = Bandwidth.factor_function(lambda g: 0.5 if g.dimension(GroupDimension.HUE) else 1.0)
    assert_type(rule.callback, Callable[[SampleView], float] | None)
    assert_type(configured.bandwidth(rule), Density)
    assert_type(Bandwidth.function(lambda g: max(g) - min(g)), Bandwidth)
    assert_type(configured.adjust(1.5), Density)
    shape = Kernel.function(lambda u: 1 - abs(u), support=(-1., 1.))
    assert_type(shape, KernelFunction)
    assert_type(configured.kernel(shape), Density)
    sample = histogram(samples=[1., 2., 3.])
    assert_type(sample.kernel(shape).bandwidth(rule).adjust(1.), Histogram)
    assert_type(violin(category=["a"], value=[1.], kernel=shape, bandwidth=1.).adjust(2.), Violin)
    assert_type(configured.get_kernel(), Kernel | KernelFunction)
    assert_type(configured.get_bandwidth(), Bandwidth)
    assert_type(configured.get_adjust(), float)
    assert_type(configured.get_support(), tuple[float, float] | None)
    assert_type(configured.get_boundary(), Literal["truncate", "reflect"])
    assert_type(configured.get_support_norm(), Literal["whole_density", "within_support"])
    assert_type(configured.get_cumulative(), bool)
    assert_type(configured.boundary("truncate").support(None).support_norm("whole_density").cumulative(False), Density)
    assert_type(configured.get_bandwidth().kind, Literal["scott", "silverman", "absolute", "function", "factor_function"])
    assert_type(configured.get_bandwidth().h, float | None)
    assert_type(configured.stat_result().kernel, Kernel)


def histogram_bin_policies() -> None:
    from collections.abc import Sequence
    from lichtung_plot import histogram
    from lichtung_plot.data import GroupDimension, GroupKey, NumericValues
    from lichtung_plot.plots import Histogram, HistogramResult
    from lichtung_plot.stats import SampleView

    sample = histogram(samples=[10., 11.])
    hist = sample.stat_result()
    assert_type(sample.weights([1., 4.]).stat("frequency"), Histogram)
    assert_type(sample.weights(None).stat("percent").get_weights(), NumericValues | None)
    assert_type(sample.stat_result().denominator, int | float | None)
    assert_type(histogram(samples=[1.], hue=["a"]).group(["x"]).stat_result(group=GroupKey.tuple(("x", "a"))), HistogramResult)
    assert_type(sample.bin_scope(by=["station"]).normalization("pooled"), Histogram)
    assert_type(histogram(samples=[1.], bin_scope="plot", normalization="within_panel").get_bin_scope(), Literal["group","panel","plot"] | tuple[GroupDimension | str, ...])
    assert_type(sample.cumulative("reverse").get_cumulative(), Literal["off", "forward", "reverse"])
    assert_type(histogram(samples=[1.], cumulative=True).stat_result().cumulative, Literal["off", "forward", "reverse"])
    assert_type(sample.bin_space("log10", reference=1.).bin_measure("transformed"), Histogram)
    assert_type(sample.get_bin_space(), tuple[Literal["data"], None] | tuple[Literal["log10"], float])
    assert_type(hist.bin_space, tuple[Literal["data"], None] | tuple[Literal["log10"], float])
    assert_type(hist.bin_measure, Literal["data", "transformed"])
    assert_type(hist.geometry.get_bins().decade_widths, NumericValues | None)
    assert_type(histogram(bin_lower=[1.], bin_upper=[10.], bin_height=[1.],
                          bin_stat="density", decade_widths=[1.]), Histogram)
    sample.bin_space("log10")  # type: ignore[call-overload]
    sample.bin_measure("log10")  # type: ignore[arg-type]
    assert_type(sample.bins(discrete=True), Histogram)
    assert_type(sample.bin_closure("right").get_bin_closure(), Literal["left", "right"])
    assert_type(hist.bin_closure, Literal["left", "right"] | None)
    assert_type(sample.bins(width=1., boundary=0.), Histogram)
    assert_type(sample.bins(width=1., center=0.), Histogram)
    assert_type(sample.bins(edges=[0., 1., 4.]).get_bins(), Literal["auto", "integers"] | int | float | tuple[float, ...] | tuple[Literal["center", "boundary"], float, float] | Callable[[SampleView], float] | Callable[[SampleView], Sequence[float]])


def custom_stat_fields(values: list[float]) -> None:
    from lichtung_plot import Drawing, Layer
    from lichtung_plot.elements import after_stat, MappingExpression, ElementMapping
    from lichtung_plot.data import DataRole, GroupKey, SourceMembers
    from lichtung_plot.stats import Stat, StatField, StatFieldRef, StatResult

    position = StatField.numeric("position", unit="Hz")
    producer = Stat.function(
        [position],
        lambda group: group.result(
            {position: group.values(DataRole.X)},
            members=[group.take([i]) for i in range(len(group.slots))],
        ),
    )
    assert_type(producer.outputs()[0].field, StatFieldRef)
    select = after_stat(position)
    assert_type(select, MappingExpression)
    point = Element.point(x=select, y=select)
    assert_type(point.get_mappings(), tuple[ElementMapping, ...])
    after_stat("position")  # type: ignore[arg-type]
    assert_type(Drawing().add([point], stat=producer, x=values), Drawing)
    layer = Layer(point, stat=producer, x=values)
    assert_type(layer.get_stat(), Stat | None)
    assert_type(layer.stat_result(), StatResult)
    grouped = Layer(point, stat=producer, x=values, group=["a"] * len(values))
    assert_type(grouped.stat_result(group=GroupKey.single("a")), StatResult)
    computed = producer.compute(layer)
    assert_type(computed, tuple[StatResult, ...])
    assert_type(computed[0].members(position), tuple[SourceMembers | None, ...])
    computed[0].values("position")  # type: ignore[arg-type]


def point_reduction_mappings() -> None:
    from lichtung_plot import Drawing, Layer
    from lichtung_plot.data import SourceMembers
    from lichtung_plot.elements import after_stat
    from lichtung_plot.stats import Stat, StatResult, CountPointsField
    from lichtung_plot.scales import SizeScale

    scale = SizeScale.area(0., 6., domain=(0., 1.))
    counts = Element.point().point_size(after_stat(CountPointsField.PROP), scale=scale)
    assert_type(counts.get_mappings()[0].size_scale, SizeScale | None)
    point_table = dict(x=[1., 1.], y=[2., 2.], w=[3., 4.])
    figure = Drawing().add(counts, data=point_table, stat=Stat.count_points(missing="omit_null"),
                           x="x", y="y", weights="w")
    assert_type(figure.stat_result(), StatResult)
    assert_type(figure.stat_result().representative_slots, tuple[int, ...] | None)
    assert_type(figure.render_for_picking().elements[0].source_members, SourceMembers | None)
    assert_type(Layer(Element.point(), stat=Stat.unique_rows(), data=point_table, x="x", y="y",
                      compare_key="w").stat_result(), StatResult)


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
    assert_type(grid.color_range("robust").annotation_values([[1, 2]]), Heatmap)
    assert_type(grid.display_mask([[False, True]]).annotation_values([["001", None]]), Heatmap)
    assert_type(grid.display_mask(None).annotation_values(None), Heatmap)
    cells = CellValues.keyed(frame, keys=["row", "column"], values="n")
    assert_type(grid.annotation_values(cells).get_annotation_values_table(), CellValues | None)
    assert_type(grid.display_mask(cells).get_display_mask_table(), CellValues | None)
    grid.annotations(True).cell_value_format(None)
    grid.annotations(NumericFormat())  # type: ignore[arg-type]
    grid.highlight_cells([[True, False], [False, True]])
    grid.y_labels(["First", "Second"])


def sample_bar_policies(frame: pd.DataFrame) -> None:
    from lichtung_plot.stats import SampleView

    sample_bar = bar(frame, category="category", samples="value", statistic="median")
    assert_type(sample_bar.weights("n", kind="frequency"), Bar)
    assert_type(sample_bar.weights(None), Bar)
    assert_type(sample_bar.weights([1, 2], kind="frequency"), Bar)
    assert_type(sample_bar.get_weight_kind(), Literal["case", "frequency"] | None)
    sample_bar.weights([0.5, 1.0], kind="frequency")  # type: ignore[call-overload]
    bar(frame, category="category", samples="value", weight_kind="frequency")  # type: ignore[call-overload]
    assert_type(bar(frame, category="category", samples="value", weights="n", weight_kind="frequency"), Bar)
    assert_type(sample_bar.statistic(median), Bar)
    assert_type(sample_bar.error_bar(lambda g: (min(g), max(g))), Bar)
    assert_type(sample_bar.statistic(lambda g: g.values[0] + g[-1]), Bar)
    sample_bar.error_bar(lambda g: len(g))  # type: ignore[arg-type, return-value]
    assert_type(sample_bar.statistic(("quantile", 0.25)), Bar)
    assert_type(sample_bar.get_statistic(),
                Literal["mean", "median", "sum"] | tuple[Literal["quantile"], float]
                | Callable[[SampleView], float] | None)
    bar(frame, category="category", estimate="mean", statistic="sum")  # type: ignore[call-overload]
    assert_type(bar(frame, category="category", estimate="mean", interval=("lo", "hi")), Bar)


def interval_selection_capabilities(sample_bar: Bar, plot: Scatter) -> None:
    from lichtung_plot.elements import IntervalSelection

    assert_type(sample_bar.interval_selection(every=2, start=1, domain="drawn"), Bar)
    assert_type(sample_bar.interval_selection(cells=[("A", "treated")]), Bar)
    assert_type(sample_bar.get_interval_selection(), IntervalSelection | None)
    assert_type(sample_bar.interval_selection(None), Bar)
    sample_bar.interval_selection(domain="window", indices=[])  # type: ignore[arg-type]
    plot.interval_selection(every=2)  # type: ignore[attr-defined]


def significance_inputs(frame: pd.DataFrame, plot: Scatter) -> None:
    result_plot = bar(frame, category="category", estimate="mean")
    layout = SignificanceLayout(
        placement="outside", order="span_ascending", hide_ns=True,
        step_px=14, tick_height_px=4,
    )
    assert_type(layout.get_placement(), Literal["inside", "outside"])
    assert_type(layout.get_order(), Literal["anchor", "span_ascending"])
    assert_type(layout.get_hide_ns(), bool)
    assert_type(layout.get_step_px(), float | None)
    assert_type(layout.get_tick_height_px(), float | None)
    assert_type(layout.copy_with(step_px=None, hide_ns=False), SignificanceLayout)
    assert_type(result_plot.significance_layout(layout), Bar)
    assert_type(result_plot.significance_layout(None), Bar)
    assert_type(result_plot.get_significance_layout(), SignificanceLayout | None)
    assert_type(plot.get_significance_layout(), SignificanceLayout | None)
    plot.significance_layout(layout)  # type: ignore[attr-defined]
    SignificanceLayout(placement="middle")  # type: ignore[arg-type]
    SignificanceLayout(order="ascending")  # type: ignore[arg-type]
    SignificanceLayout(step_px="14")  # type: ignore[arg-type]
    layout.copy_with(placement="above")  # type: ignore[arg-type]
    result_plot.significance_attached(target="category", marks="p", split="facet")
    result_plot.significance_pairwise(
        frame, left_value="A", right="arm", marks="p", split_row="site", split_column="sex",
    )
    result_plot.significance_attached(data=None, target_value="A", mark="*", facet=("site", "sex"))
    result_plot.point_layer(category="category", value="estimate", split_row="site", split_column="sex")
    result_plot.significance_attached(target_value="A", mark="*", facet=frame)  # type: ignore[call-overload]
    result_plot.significance_pairwise(
        left_value="A", right_value="B", marks=["significant"],  # type: ignore[arg-type]
    )
    result_plot.significance_attached(target=["A"], mark="*", target_value="A")  # type: ignore[call-overload]


def matrix_axis_inputs(frame: pd.DataFrame, plot: Scatter) -> None:
    pairs: Matrix = matrix(frame, variables=cols["x", "y"])
    pairs = matrix(frame, x_vars=cols["x", "y"], y_vars=cols["y"], corner=True).corner(False)
    matrix(frame, x_vars=cols["x"])  # type: ignore[call-overload]
    relation = Equivalency.spectral()
    assert_type(pairs.matrix_unit("x", "nm").matrix_target_unit("x", "Hz", equivalency=relation), Matrix)
    assert_type(pairs.get_matrix_unit("x"), Unit | None)
    assert_type(pairs.get_matrix_unit_declaration("x"), str | None)
    assert_type(pairs.get_matrix_target_unit("x"), UnitTarget | None)
    assert_type(pairs.get_matrix_equivalency("x"), Equivalency | None)
    pairs.matrix_target_unit("x", "Hz", equivalency="spectral")  # type: ignore[arg-type]
    plot.matrix_unit("x", "nm")  # type: ignore[attr-defined]
    curve = pairs.stat_result(panel=PanelPath.root().matrix("y", "y"))
    assert_type(curve.bandwidth_reference, Unit | None)
    assert_type(curve.bandwidth_unit, Unit | None)
    assert_type(curve.display_bandwidth, float | None)
    pairs.matrix_tick_format("x", NumericFormat()).numeric_format(None, target="matrix_tick", variable="x")
    pairs.get_x_tick_generation()  # type: ignore[attr-defined]
    pairs.get_numeric_format(target="matrix_tick", variable=("raw", 2))
    pairs.numeric_format(None, target="matrix_tick")  # type: ignore[call-overload]
    plot.numeric_format(None, target="x_tick", variable="x")  # type: ignore[call-overload]
    plot.matrix_tick_format("x", None)  # type: ignore[attr-defined]


def referenced_log_units() -> None:
    level = Unit.log_level("dB", Quantity(2., "mW"), "power")
    assert_type(level.reference, Quantity | None)
    assert_type(level.delta(), Unit)
    assert_type(Unit("mW").converter_to(level).convert_density(1., 0.2), float)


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
    plot.hue(cols["group"])  # type: ignore[arg-type]
    plot.hue(frame)  # type: ignore[arg-type]
    plot.hue(polars_frame)  # type: ignore[arg-type]
    plot.hue(expression)  # type: ignore[arg-type]
    plot.hue(None)  # type: ignore[arg-type]
    plot.source_rows(float_ids)  # type: ignore[arg-type]
    plot.source_rows(None)  # type: ignore[arg-type]
    plot.labels(None)  # type: ignore[arg-type]
    Canvas.grid(1, 1).labels(None)  # type: ignore[arg-type]
    path: LinePath = line_path(x=[0.0, 1.0, 0.0], y=[0.0, 1.0, 2.0])
    path.show_markers(False)
    line_path(frame, x="x", y="y", group=col["path"]).show_markers(True)
    swarm: Beeswarm = beeswarm(category=["A", "B"], value=[1, 2])
    swarm.get_y_tick_generation()  # type: ignore[attr-defined]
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
    bi = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    plot.point_color(components=("u", "v"), scale=bi)
    plot.point_color(components=(col[7], col["met", 2]), scale=bi)
    plot.point_color(components=(2, 3), scale=bi)
    plot.point_color(components=([0.0, 1.0], series), scale=bi)
    plot.point_color(numeric=col["u"])
    plot.point_color(categories=col["g"])
    plot.point_size(col["w"])
    line(frame, x="x", y="y").line_width(col["w"])
    ColorChannel.components(([0.0, 1.0], polars_series), bi)
    plot.point_color(components=(unrelated,), scale=bi)  # type: ignore[arg-type]
    plot.point_color(components=(frame,), scale=bi)  # type: ignore[arg-type]
    plot.point_color(components=(cols["u", "v"],), scale=bi)  # type: ignore[arg-type]
    plot.point_color(components=(expression,), scale=bi)  # type: ignore[arg-type]
    plot.point_color(numeric=frame)  # type: ignore[arg-type]
    plot.point_color(categories=cols["g"])  # type: ignore[arg-type]
    plot.point_size(frame)  # type: ignore[arg-type]
    line(frame, x="x", y="y").line_width(expression)  # type: ignore[arg-type]
    ColorChannel.components((col["u"],), bi)  # type: ignore[arg-type]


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


def binding_value_types(req: BindingRequirement) -> None:
    _vt: Literal[
        "numeric",
        "category",
        "text_values",
        "table_rows",
        "table_columns",
        "table_column",
        "cell_value",
        "key",
        "column_index",
        "boolean",
        "frequency",
        "record_id",
        "numeric_variables",
        "rgba8",
        "estimate_status",
        "significance_targets",
        "significance_marks",
        "facet_cells",
        "asset",
        "formula_box",
        "raincloud_geometry",
        "path2d",
        "frozen",
        "native",
    ] = req.value_type


def measured_scales_contract(plot: Scatter, canvas: Canvas) -> None:
    from lichtung_plot.data import NumericValues
    from lichtung_plot.scales import ColorDomain, ColorRange, ScaleChannel, ScaleRef, SizeScale
    from lichtung_plot.units import Equivalency, UnitTarget

    assert_type(plot.color_range("robust", lower=0.), Scatter)
    assert_type(plot.get_color_range(), ColorRange)
    assert_type(plot.color_range(ColorRange("quantiles", quantiles=(0.1, 0.9))), Scatter)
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
