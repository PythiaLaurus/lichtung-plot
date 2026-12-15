"""Independent axis declarations and callback ownership across the Python boundary."""

import gc
import weakref
from datetime import datetime
from zoneinfo import ZoneInfo

import numpy as np
import pytest

from lichtung_plot import Canvas, DataError, NumericFormat, Text
from lichtung_plot.coordinates import Axis, AxisRef, TickGeneration, TimeTicks
from lichtung_plot.data import Duration, DurationUnit, DurationValues, RawKeyValues
from lichtung_plot.layout import LayoutRole, PanelPath
from lichtung_plot.text import TextTarget


def test_axis_captures_rich_tick_pairs_and_exposes_native_report_roles():
    label = Text.math("x^2", alt="square")
    ticks = [(0, "0"), (2, label)]
    axis = Axis.bottom(window=(0, 2), major=ticks)
    ticks.clear()
    assert axis.get_options().exact_ticks == ((0, Text("0")), (2, label))

    report = Canvas.grid(1, 1).panel(0, 0, axis).render().layout_report()
    grid = next(n for n in report.nodes[0].children if n.role is LayoutRole.GRID)
    panel, = grid.children
    assert panel.role is LayoutRole.AXIS_PANEL
    assert panel.children[0].role is LayoutRole.AXIS_SPINE


def test_axis_values_keep_exact_masked_durations_across_window_override():
    start = 2**57 + 701
    raw = np.ma.array(
        [start + 11, None, start + 1, 0, start], dtype=">m8[ns]",
        mask=[False, False, False, True, False],
    )[::-1]
    auto = Axis.bottom(values=raw)
    raw[:] = 0
    assert auto.get_options().window is None
    values = auto.get_values()
    assert isinstance(values, DurationValues) and values.unit is DurationUnit.NANOSECOND
    window = (Duration(start), Duration(start + 1))
    detail = Axis.top(values=values, window=window)
    assert detail.get_options().window == window
    assert tuple(detail.get_values()) == (window[0], None, window[1], None, Duration(start + 11))


def test_category_pairs_distinguish_keys_that_python_mappings_merge():
    values = RawKeyValues("group", [1, None, True, "1", 1])
    formula = Text.math("x^2", alt="square")
    axis = Axis.left(
        values=values, category_order=("1", True, 1),
        category_label=[(True, "flag"), (1, formula)],
    )
    assert tuple(map(type, axis.get_category_keys())) == (str, bool, int)
    assert axis.get_category_label(True) == Text("flag")
    assert axis.get_category_label(1) == formula
    assert axis.get_category_label("1") is None


def test_numpy_duration_cannot_override_an_integer_category():
    codes = RawKeyValues("code", [1])
    with pytest.raises(DataError):
        Axis.top(values=codes, category_label=[(np.timedelta64(1, "ns"), "elapsed")])


def test_axis_locator_survives_neighbor_and_reentrant_span_replacement():
    page = Canvas.grid(1, 3)
    calls = []

    def locate(ctx):
        if not calls:
            page.panel(0, 1, Text("replacement"), overwrite=True)
        calls.append(ctx.owner.canvas_cell)
        return [0, 1]

    def format_value(ctx):
        return ctx.format_builtin()

    locator, formatter = weakref.ref(locate), weakref.ref(format_value)
    axis = Axis.top(
        window=(0, 1), major=TickGeneration.function(locate),
        format=NumericFormat.value_function(format_value),
    )
    policy = axis.get_options().generation
    del axis, locate, format_value
    gc.collect()
    assert formatter() is None

    page.panel(0, 0, Axis.top(window=(0, 1), major=policy), column_span=2)
    del policy
    page.panel(0, 2, Text("neighbor"), overwrite=True)
    out = page.render()
    assert set(calls) == {(0, 0)}
    gc.collect()
    assert locator() is None
    tick = TextTarget.tick_label(AxisRef.x(), 1)
    assert out.text_metrics(tick, panel=PanelPath.root().panel(0, 0)).visible_bounds is not None


def test_time_axis_reuses_captured_folds_and_locator_after_readback():
    first = datetime(2024, 11, 3, 1, 30, tzinfo=ZoneInfo("America/New_York"))
    window = (first, first.replace(fold=1))
    calls = []

    def locate(ctx):
        calls.append((ctx.lower.unix_ns, ctx.upper.unix_ns, ctx.display_zone.get_iana()))
        return ctx.domain

    options = Axis.right(window=window, major=TimeTicks.function(locate)).get_options()
    bounds, policy = options.window, options.generation
    del options, locate
    assert (bounds[0].fold, bounds[1].fold) == (0, 1)
    assert bounds[1].unix_ns - bounds[0].unix_ns == 3_600_000_000_000
    assert isinstance(policy, TimeTicks) and policy.is_function

    label = Text.math("t_1", alt="second occurrence")
    manual = Axis.left(window=bounds, ticks=[(window[1], label)])
    assert manual.get_options().exact_ticks == ((bounds[1], label),)
    replay = Axis.right(window=bounds, major=policy)
    del policy
    Canvas.grid(1, 2).panel(0, 0, manual).panel(0, 1, replay).render()
    assert set(calls) == {(bounds[0].unix_ns, bounds[1].unix_ns, "America/New_York")}


def _label_center(out, target, panel):
    ink = out.text_metrics(target, panel=panel).page_ink_bounds
    assert ink is not None
    return (ink.left + ink.width * 0.5, ink.top + ink.height * 0.5)


def test_axis_tick_picking_exposes_detached_operands_slots_and_preserves_legend_hits():
    from lichtung_plot.coordinates import AxisScale, MinorTicks, TickPositions
    from lichtung_plot.formatting import NumericOperand
    from lichtung_plot.guides import GuideHit, LegendGroup
    from lichtung_plot.scales import ColorDomain, ContinuousColorScale

    def _fail(_):
        raise AssertionError("hidden minor formatter must not run")

    axis = Axis.right(
        window=(0.01, 1),
        scale=AxisScale.log10(),
        major=TickGeneration.function(
            lambda _: TickPositions.log10_exponents([-3, -2, -1.25, 0, 1]),
        ),
        minor=MinorTicks.positions([0.001, 0.01, 0.1, 0.1, 2]),
        minor_format=NumericFormat.set_function(_fail),
    )
    bar = LegendGroup.colorbar(ContinuousColorScale.sequential(domain=ColorDomain(0, 10)))
    frame = (
        Canvas.grid(1, 2).size(360, 360).panel(0, 0, axis).panel(0, 1, bar).render_for_picking()
    )
    assert frame.elements == ()
    out = frame.output
    axis_panel, bar_panel = PanelPath.root().panel(0, 0), PanelPath.root().panel(0, 1)
    grid = next(n for n in out.layout_report().nodes[0].children if n.role is LayoutRole.GRID)
    spine = grid.children[0].children[0].allocated

    # Inactive minor_format keeps raw Binary64 position (0.1) and declared slot 2.
    (minor_hit,) = frame.hit_test(spine.left + 2.0, spine.top + spine.height * 0.5, radius=1.5)
    assert minor_hit.panel == axis_panel and minor_hit.element is None
    minor = minor_hit.guide
    assert isinstance(minor, GuideHit)
    assert minor.kind == "axis_tick" and minor.section is None and minor.index == 2
    assert minor.axis == AxisRef.y() and minor.is_minor is True
    assert minor.value == 0.1 and type(minor.value) is float
    assert minor.numeric_operand is not None
    assert minor.numeric_operand.kind == "binary64" and minor.numeric_operand.binary64 == 0.1
    assert (minor.category_key, minor.part, minor.outline, minor.lower, minor.upper, minor.closed, minor.color) == (
        None, None, None, None, None, None, None,
    )

    (major_hit,) = frame.hit_test(
        *_label_center(out, TextTarget.tick_label(AxisRef.y(), 1), axis_panel), radius=2.0,
    )
    major = major_hit.guide
    assert major is not None and major.kind == "axis_tick" and major.section is None
    assert major.index == 2 and major.axis == AxisRef.y() and major.is_minor is False
    assert major.value is None and major.category_key is None
    detached = major.numeric_operand
    assert isinstance(detached, NumericOperand)

    (bar_hit,) = frame.hit_test(
        *_label_center(out, TextTarget.guide_number(0, 1), bar_panel), radius=2.0,
    )
    bar_guide = bar_hit.guide
    assert bar_guide is not None and bar_guide.kind == "colorbar_tick"
    assert bar_guide.section == 0 and bar_guide.index == 1 and type(bar_guide.value) is float
    assert (bar_guide.axis, bar_guide.is_minor, bar_guide.numeric_operand, bar_guide.category_key) == (
        None, None, None, None,
    )

    del frame, out, grid, minor_hit, minor, major_hit, major, bar_hit, bar_guide
    gc.collect()
    assert detached.kind == "power_of_ten" and detached.exponent == -1.25
    assert (detached.binary64, detached.anchor, detached.ratio, detached.index) == (
        None, None, None, None,
    )


def test_axis_tick_picking_preserves_temporal_precision_and_raw_category_keys():
    from lichtung_plot.coordinates import CategoryLabelSelection
    from lichtung_plot.data import TimeZone, Timestamp
    from lichtung_plot.formatting import Labels, TimeFormat

    ny = TimeZone.iana("America/New_York")
    ts = [Timestamp.from_unix_ns(1_730_611_800_000_000_000 + d).with_zone(ny) for d in (0, 2, 4)]
    time_axis = Axis.top(
        window=(ts[0], ts[2]),
        major=TimeTicks.function(lambda _: ts, format=TimeFormat.concise()),
    )
    cat_axis = Axis.top(
        values=RawKeyValues("group", [1, None, True, 1, "1"]),
        category_order=("1", True, 1),
        category_label=[(1, Text.math("x^2", alt="square"))],
        category_labels=CategoryLabelSelection(every=2),
        labels=Labels(mode="raw", aliases=[("1", "string")]),
        reversed=True,
    )
    frame = (
        Canvas.grid(2, 1).size(800, 280).panel(0, 0, time_axis).panel(1, 0, cat_axis)
        .render_for_picking()
    )
    out = frame.output
    (time_hit,) = frame.hit_test(
        *_label_center(out, TextTarget.tick_label(AxisRef.x(), 1), PanelPath.root().panel(0, 0)),
        radius=2.0,
    )
    tg = time_hit.guide
    assert tg is not None and tg.kind == "axis_tick" and tg.section is None and tg.index == 1
    assert tg.axis == AxisRef.x() and tg.is_minor is False
    assert isinstance(tg.value, Timestamp) and tg.value == ts[1] and tg.value.zone == ny
    assert tg.numeric_operand is None and tg.category_key is None

    cat_panel = PanelPath.root().panel(1, 0)
    grid = next(n for n in out.layout_report().nodes[0].children if n.role is LayoutRole.GRID)
    cat_spine = grid.children[1].children[0].allocated
    (label0,) = frame.hit_test(
        *_label_center(out, TextTarget.tick_label(AxisRef.x(), 0), cat_panel), radius=2.0,
    )
    (mark0,) = frame.hit_test(cat_spine.left + cat_spine.width * 5.0 / 6.0, cat_spine.top - 2.5, radius=1.5)
    assert mark0.guide == label0.guide and label0.guide is not None
    assert label0.guide.index == 0 and label0.guide.category_key == "1" and type(label0.guide.category_key) is str
    assert label0.guide.value is None and label0.guide.numeric_operand is None
    (mark1,) = frame.hit_test(cat_spine.left + cat_spine.width * 0.5, cat_spine.top - 2.5, radius=1.5)
    assert mark1.guide is not None and mark1.guide.index == 1 and mark1.guide.category_key is True
    (label2,) = frame.hit_test(
        *_label_center(out, TextTarget.tick_label(AxisRef.x(), 2), cat_panel), radius=2.0,
    )
    assert label2.guide is not None and label2.guide.index == 2
    assert label2.guide.category_key == 1 and type(label2.guide.category_key) is int


def test_axis_part_switches_and_tick_bands_preserve_original_declarations():
    from lichtung_plot.coordinates import MinorTicks, Ticks

    axis = Axis.left(window=(0, 10), title="T", major=[(0, "0"), (5, "5"), (10, "10")])
    assert (axis.labels_visible, axis.ticks_visible, axis.spine_visible, axis.title_visible) == (True,) * 4
    marks_only = axis.show_labels(False).show_spine(False).show_title(False)
    assert (axis.labels_visible, axis.spine_visible, axis.title_visible) == (True, True, True)
    assert (marks_only.labels_visible, marks_only.ticks_visible,
            marks_only.spine_visible, marks_only.title_visible) == (False, True, False, False)

    band = Ticks.major(axis)
    bare = band.show_labels(False)
    assert band.labels_visible and not bare.labels_visible and not band.is_minor
    restored = band.get_axis()
    assert restored.labels_visible and restored.get_options().window == axis.get_options().window
    hidden_axis = axis.show_labels(False).show_title(False)
    from_hidden = Ticks.major(hidden_axis)
    assert from_hidden.labels_visible
    restored_hidden = from_hidden.get_axis()
    assert restored_hidden.labels_visible is False and restored_hidden.title_visible is False

    minor = Ticks.minor(Axis.left(window=(0, 10), minor=MinorTicks.positions([2.0, 8.0])))
    assert minor.is_minor and not minor.labels_visible
    labeled_minor = minor.show_labels(True)
    assert labeled_minor.labels_visible and not minor.labels_visible


def test_tick_band_roots_follow_anchor_and_failed_overwrite_is_atomic():
    from lichtung_plot.coordinates import Ticks

    calls = []
    formatted = []

    def locate(ctx):
        calls.append(ctx.owner.canvas_cell)
        return [0.0, 5.0, 10.0]

    def format_value(ctx):
        formatted.append(ctx.set.owner.canvas_cell)
        return ctx.format_builtin()

    locator, formatter = weakref.ref(locate), weakref.ref(format_value)
    original = Axis.top(
        window=(0, 10), title="Axis", major=TickGeneration.function(locate),
        format=NumericFormat.value_function(format_value),
    ).show_labels(False)
    band = Ticks.major(original).show_labels(True)
    restored = band.get_axis()
    assert restored.labels_visible is False and restored.title_visible is True
    assert restored.get_options().window == original.get_options().window

    page = Canvas.grid(1, 1).size(400, 200).panel(0, 0, band).name_panel(0, 0, "slot")
    del original, restored, band, locate, format_value
    gc.collect()
    assert locator() is not None and formatter() is not None

    # A rejected minor band overwrite leaves the previous Ticks content and roots intact.
    with pytest.raises(DataError):
        page.panel("slot", Ticks.minor(Axis.bottom(window=(0, 1))), overwrite=True)
    gc.collect()
    assert locator() is not None and formatter() is not None
    anchor = PanelPath.root().panel("slot")
    out = page.render()
    assert set(calls) == {(0, 0)}
    assert set(formatted) == {(0, 0)}
    assert out.text_metrics(TextTarget.tick_label(AxisRef.x(), 1), panel=anchor).visible_bounds is not None

    page.panel("slot", Text("replacement"), overwrite=True)
    gc.collect()
    assert locator() is None and formatter() is None


def test_borrowed_panel_axis_source_readback_and_owner_lifecycle():
    from lichtung_plot import scatter
    from lichtung_plot.coordinates import Ticks

    assert Axis.bottom(window=(0, 1)).get_source() is None
    calls, formatted = [], []

    def locate(ctx):
        calls.append(ctx.owner.canvas_cell)
        return [0.0, 5.0, 10.0]

    def format_value(ctx):
        formatted.append(ctx.set.owner.canvas_cell)
        return ctx.format_builtin()

    locator, formatter = weakref.ref(locate), weakref.ref(format_value)
    source = (
        scatter(x=[0.0, 10.0], y=[0.0, 1.0]).x_limits(0.0, 10.0)
        .x_tick_generation(TickGeneration.function(locate))
        .x_tick_format(NumericFormat.value_function(format_value))
    )
    borrowed = Axis.from_panel("source", "x")
    expected = (PanelPath.root().panel("source"), AxisRef.x())
    assert borrowed.get_source() == expected
    band = Ticks.major(borrowed).show_labels(False)
    assert band.get_axis().get_source() == expected
    assert Ticks.minor(borrowed).get_axis().get_source() == expected
    page = (
        Canvas.grid(1, 2).size(800, 320)
        .panel(0, 0, source).name_panel(0, 0, "source").panel(0, 1, borrowed)
    )
    del source, locate, format_value
    gc.collect()
    assert locator() is not None and formatter() is not None
    page.render()
    assert set(calls) == {(0, 0)} and set(formatted) == {(0, 0)}
    page.panel("source", scatter(x=[0.0, 1.0], y=[0.0, 1.0]), overwrite=True)
    gc.collect()
    assert locator() is None and formatter() is None


def test_grid_lines_binding_surface_order_equality_and_errors():
    from lichtung_plot import heatmap, scatter
    from lichtung_plot.coordinates import GridLines, MinorTicks

    axis = Axis.bottom(
        window=(0, 10), title="G", major=[(0, "0"), (10, "10")],
        minor=MinorTicks.positions([2.0, 8.0]),
    )
    major = GridLines.major(axis)
    minor = GridLines.minor(axis)
    assert not major.is_minor and minor.is_minor
    assert not hasattr(major, "labels_visible") and not hasattr(major, "show_labels")
    with pytest.raises(AttributeError):
        major.is_minor = False
    for component in (major, minor):
        restored = component.get_axis()
        assert restored.side == axis.side
        assert restored.get_options().window == axis.get_options().window
        assert restored.get_options().exact_ticks == axis.get_options().exact_ticks
        assert restored.get_options().minor_ticks == axis.get_options().minor_ticks

    borrowed = GridLines.minor(Axis.from_panel("src", AxisRef.x()))
    assert borrowed.get_axis().get_source() == (PanelPath.root().panel("src"), AxisRef.x())

    plot = scatter(x=[0.0, 10.0], y=[0.0, 1.0]).x_limits(0.0, 10.0).y_limits(0.0, 1.0)
    assert plot.component(major) is plot
    assert plot.component(minor) is plot
    assert plot.get_grid_lines() == (major, minor)
    assert isinstance(plot.get_grid_lines(), tuple)
    assert plot.copy().get_grid_lines() == (major, minor)
    with pytest.raises(TypeError, match="GridLines"):
        plot.component(axis)
    assert plot.get_grid_lines() == (major, minor)

    def rejected_locate(_):
        return [0.0, 5.0, 10.0]

    def rejected_format(ctx):
        return ctx.format_builtin()

    rejected_locator = weakref.ref(rejected_locate)
    rejected_formatter = weakref.ref(rejected_format)
    bad_axis = Axis.bottom(
        window=(0, 10), major=TickGeneration.function(rejected_locate),
        format=NumericFormat.value_function(rejected_format),
        minor=MinorTicks.none(),
    )
    with pytest.raises(DataError, match="minor ticks"):
        plot.component(GridLines.minor(bad_axis))
    del bad_axis, rejected_locate, rejected_format
    gc.collect()
    assert rejected_locator() is None and rejected_formatter() is None
    assert plot.get_grid_lines() == (major, minor)

    with pytest.raises(DataError, match="categorical"):
        plot.component(GridLines.major(Axis.bottom(values=["a", "b"])))
    with pytest.raises(DataError, match="single-panel Cartesian coordinate Plot"):
        heatmap(grid=[[1.0, 2.0], [3.0, 4.0]]).component(major).render()
    nested = GridLines.major(Axis.from_panel(PanelPath.root().panel(0, 0), "x"))
    with pytest.raises(DataError, match="non-root panel paths require a Canvas"):
        scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(nested).render()


def test_grid_lines_share_axis_cache_without_formatting_and_keep_readback_roots():
    from lichtung_plot import NumericFormat, scatter
    from lichtung_plot.coordinates import GridLines, MinorTicks

    calls = []

    def locate(ctx):
        calls.append(ctx.owner.canvas_cell)
        return [0.0, 5.0, 10.0]

    def formatter(_):
        raise AssertionError("gridlines must not call formatters")

    locator, format_ref = weakref.ref(locate), weakref.ref(formatter)
    axis = Axis.bottom(
        window=(0, 10), major=TickGeneration.function(locate),
        format=NumericFormat.value_function(formatter),
        minor=MinorTicks.positions([2.0, 8.0]).format(NumericFormat.set_function(formatter)),
    )
    major = GridLines.major(axis)
    minor = GridLines.minor(major.get_axis())
    plot = (
        scatter(x=[0.0, 10.0], y=[0.0, 1.0]).size(800, 400)
        .x_limits(0.0, 10.0).y_limits(0.0, 1.0).component(major).component(minor)
    )
    readback = plot.get_grid_lines()
    copied = plot.copy()
    del axis, major, minor, plot, locate, formatter
    gc.collect()
    assert locator() is not None and format_ref() is not None

    calls.clear()
    Canvas.grid(1, 1).size(800, 400).panel(0, 0, copied).render()
    assert len(calls) == 1
    del copied
    gc.collect()
    assert locator() is not None and format_ref() is not None

    calls.clear()
    other = (
        scatter(x=[0.0, 10.0], y=[0.0, 1.0]).size(800, 400)
        .x_limits(0.0, 10.0).y_limits(0.0, 1.0)
        .component(readback[0]).component(readback[1])
    )
    Canvas.grid(1, 1).size(800, 400).panel(0, 0, other).render()
    assert len(calls) == 1
    del other, readback
    gc.collect()
    assert locator() is None and format_ref() is None


def test_grid_lines_callback_cycle_is_collected():
    from lichtung_plot.coordinates import GridLines

    box = []

    def locate(_):
        _ = box
        return [0.0, 1.0]

    axis = Axis.bottom(window=(0, 1), major=TickGeneration.function(locate))
    component = GridLines.major(axis)
    box.append(component)
    component_ref, locate_ref = weakref.ref(component), weakref.ref(locate)
    del axis, component, locate, box
    gc.collect()
    assert component_ref() is None and locate_ref() is None


def test_grid_lines_roots_follow_canvas_copy_replace_and_rejected_overwrite():
    from lichtung_plot import NumericFormat, scatter
    from lichtung_plot.coordinates import GridLines, Ticks

    calls = []

    def locate(ctx):
        calls.append(ctx.owner.canvas_cell)
        return [0.0, 5.0, 10.0]

    def format_value(_):
        raise AssertionError("gridlines must not call formatters")

    locator, formatter = weakref.ref(locate), weakref.ref(format_value)
    axis = Axis.bottom(
        window=(0, 10), major=TickGeneration.function(locate),
        format=NumericFormat.value_function(format_value),
    )
    plot = scatter(x=[0.0, 10.0], y=[0.0, 1.0]).x_limits(0.0, 10.0).y_limits(0.0, 1.0)
    assert plot.component(GridLines.major(axis)) is plot
    page = Canvas.grid(1, 1).size(400, 200).panel(0, 0, plot).name_panel(0, 0, "slot")
    retained = page.copy()
    del axis, plot, locate, format_value
    gc.collect()
    assert locator() is not None and formatter() is not None

    with pytest.raises(DataError):
        page.panel("slot", Ticks.minor(Axis.bottom(window=(0, 1))), overwrite=True)
    gc.collect()
    assert locator() is not None and formatter() is not None
    calls.clear()
    page.render()
    assert len(calls) == 1
    page.panel("slot", Text("replacement"), overwrite=True)
    gc.collect()
    assert locator() is not None and formatter() is not None
    calls.clear()
    retained.render()
    assert len(calls) == 1
    del retained, page
    gc.collect()
    assert locator() is None and formatter() is None
