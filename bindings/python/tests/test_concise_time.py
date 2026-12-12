"""Contextual time labels on real temporal axes in the installed wheel."""

from __future__ import annotations

from datetime import date, timedelta
from types import MappingProxyType
from xml.etree import ElementTree

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import SecondaryAxis, TimeTickContext, TimeTicks
from lichtung_plot.data import (
    DataRole, DateValues, Duration, DurationUnit, DurationValues, LocalTimestamp, Timestamp,
    TimeValues, TimeZone,
)
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.formatting import TimeFormat
from lichtung_plot.layout import PanelPath, RectRef
from lichtung_plot.recipe import Recipe
from lichtung_plot.text import font_families


def _text_rows(output: lp.Output) -> dict[str, float]:
    svg = ElementTree.fromstring(output.encode("svg", preserve_text=True))
    return {
        "".join(node.itertext()): float(node.attrib["y"])
        for node in svg.findall(".//{*}text")
    }


def _daily(fmt: TimeFormat):
    start, end = date(2024, 2, 28), date(2024, 3, 2)
    return (
        lp.line(x=[start, end], y=[10., 20.])
        .x_limits(start, end)
        .x_tick_generation(TimeTicks.calendar("day", format=fmt))
        .x_label("Date")
        .size(840, 400)
    )


def test_format_values_snapshot_mappings_and_pattern_shorthand() -> None:
    patterns = {
        "year": "%Y", "month": "%m", "day": "%d", "hour": "%H",
        "minute": "%M", "second": "%S", "subsecond": "%S.%f",
    }
    fmt = TimeFormat.concise(
        locale="fr-fr", show_context=False, formats=MappingProxyType(patterns),
        zero_formats=patterns, context_formats=patterns,
    )
    original = patterns.copy()
    patterns.clear()
    assert fmt.is_concise and fmt.get_pattern() is None
    assert fmt.locale == "fr-FR" and fmt.show_context is False
    assert fmt.formats == fmt.zero_formats == fmt.context_formats == original
    with pytest.raises(TypeError):
        fmt.formats["day"] = "%Y"
    with pytest.raises(AttributeError):
        fmt.locale = "en"
    same = TimeFormat.concise(
        locale=fmt.locale, show_context=False, formats=fmt.formats,
        zero_formats=fmt.zero_formats, context_formats=fmt.context_formats,
    )
    assert {fmt: "frozen"}[same] == "frozen"
    default = TimeFormat.concise()
    assert default.locale is None and default.show_context is True
    assert default.formats == default.zero_formats == default.context_formats == {}
    ticks = TimeTicks.calendar("quarter", format=fmt)
    assert ticks.unit == "quarter" and ticks.format == fmt
    assert ticks.with_step(2).format == fmt
    assert TimeTicks.automatic(format=fmt).format == fmt
    pattern = TimeFormat.pattern("%Y-%m")
    assert pattern == TimeFormat("%Y-%m") == ticks.with_format("%Y-%m").format
    assert not pattern.is_concise and pattern.get_pattern() == "%Y-%m"
    assert pattern.show_context is None and pattern.formats is None
    assert ticks.format == fmt


@pytest.mark.parametrize("options", [
    {"locale": 7}, {"show_context": 1}, {"formats": [("day", "%d")]},
    {"zero_formats": {1: "%d"}}, {"context_formats": {"day": lp.NumericFormat()}},
])
def test_strict_concise_options(options) -> None:
    with pytest.raises(TypeError):
        TimeFormat.concise(**options)


@pytest.mark.parametrize(("options", "message"), [
    ({"locale": "und"}, "locale"),
    ({"formats": {"quarter": "%m"}}, "granularity"),
    ({"zero_formats": {"week": "%d"}}, "granularity"),
    ({"formats": {"day": ""}}, "formats.day"),
    ({"context_formats": {"day": "%Q"}}, "context_formats.day"),
])
def test_invalid_concise_policies(options, message) -> None:
    with pytest.raises(lp.DataError, match=message):
        TimeFormat.concise(**options)


def test_reject_non_temporal_and_duration_axes() -> None:
    ticks = TimeTicks.elapsed(timedelta(seconds=1), format=TimeFormat.concise())
    with pytest.raises(lp.DataError, match="x-axis.*non-temporal"):
        lp.scatter(x=[1, 2], y=[0., 1.]).x_tick_generation(ticks).render()
    durations = DurationValues("dt", [1, 2], unit=DurationUnit.SECOND)
    with pytest.raises(lp.DataError, match="y-axis.*duration"):
        lp.scatter(x=[0., 1.], y=durations).y_tick_generation(ticks).render()
    with pytest.raises(TypeError):
        TimeTicks.calendar("day", format=lp.NumericFormat())
    with pytest.raises(ValueError):
        TimeTicks.calendar("subsecond")
    with pytest.raises(TypeError):
        TimeTicks.calendar("day", step=True)


def test_function_rejects_numeric_positions_and_revokes_context() -> None:
    escaped = []

    def locate(ctx: TimeTickContext):
        escaped.append(ctx)
        return [0, 1]

    ticks = TimeTicks.function(locate, format=TimeFormat.concise())
    with pytest.raises(TypeError, match="Gregorian date"):
        _daily(TimeFormat.concise()).x_tick_generation(ticks).render()
    with pytest.raises(RuntimeError, match="no longer active"):
        _ = escaped[0].domain


def test_leap_day_context_owns_space_and_manual_ticks_bypass_it() -> None:
    plot = _daily(TimeFormat.concise())
    frame = plot.render_for_picking()
    output = frame.output
    rows = _text_rows(output)
    assert {"02-28", "29", "03-01", "02", "2024"} <= rows.keys()
    assert rows["29"] < rows["Date"] < rows["2024"]
    note, = [
        part for element in frame.elements if element.role == ElementRole.TEXT
        for part in element.parts if part.axis is not None and part.axis.kind == "x"
    ]
    assert note.visible_bounds is not None and note.visible_bounds.top > rows["Date"]
    inline = _daily(TimeFormat.concise(show_context=False)).render()
    inline_rows = _text_rows(inline)
    assert "2024-02-28" in inline_rows and "2024" not in inline_rows
    suppressed = _daily(TimeFormat.concise(context_formats={"day": ""})).render()
    assert _text_rows(suppressed).keys() == inline_rows.keys()
    area = RectRef.plot_area(PanelPath.root())
    assert output.layout_report().rect(area).height < inline.layout_report().rect(area).height
    manual = plot.x_ticks([(date(2024, 2, 29), "%d leap"), (date(2024, 3, 2), "end")])
    labels = _text_rows(manual.render())
    assert {"%d leap", "end"} <= labels.keys()
    assert "2024" not in labels and "03-01" not in labels
    assert _text_rows(output) == rows


def test_localized_day_transitions_and_cross_year_months() -> None:
    rows = _text_rows(_daily(TimeFormat.concise(locale="fr")).render())
    assert {"28 févr.", "29", "1 mars", "2024"} <= rows.keys()
    dates = [date(2024, 12, 1), date(2025, 2, 1)]
    plot = lp.line(x=dates, y=[10., 20.]).x_limits(*dates)
    ticks = TimeTicks.calendar("month", format=TimeFormat.concise())
    assert {"2024-12", "2025-01", "02"} <= _text_rows(plot.x_tick_generation(ticks).render()).keys()


@pytest.mark.parametrize(("unit", "dates", "expected"), [
    ("quarter", [date(2024, 1, 1), date(2024, 10, 1)], {"M01", "M04", "M07", "M10"}),
    ("week", [date(2024, 2, 19), date(2024, 3, 11)], {"D19", "D26", "D04", "D11"}),
])
def test_calendar_unit_selects_real_format_granularity(unit, dates, expected) -> None:
    patterns = {"month": "M%m", "day": "D%d"}
    fmt = TimeFormat.concise(formats=patterns, zero_formats=patterns)
    plot = lp.line(x=dates, y=[1., 2.]).x_limits(*dates)
    assert expected <= _text_rows(plot.x_tick_generation(TimeTicks.calendar(unit, format=fmt)).render()).keys()


def test_chinese_context_with_local_cjk_font() -> None:
    families = font_families()
    for family in ("Noto Sans CJK SC", "Microsoft YaHei", "PingFang SC", "Source Han Sans SC"):
        if family in families:
            break
    else:
        pytest.skip("requires a local Chinese font")
    plot = _daily(TimeFormat.concise(locale="zh-CN")).theme(lp.Theme().with_font_family(family))
    rows = _text_rows(plot.render())
    assert {"2月28日", "29日", "3月1日", "2024年"} <= rows.keys()
    assert rows["29日"] < rows["Date"] < rows["2024年"]


def test_fall_back_callback_exact_domain_and_frozen_replay() -> None:
    zone = TimeZone.iana("America/New_York")
    wall = LocalTimestamp(date(2024, 11, 3), 1, 30, 0, 0)
    times = TimeValues.local_with_folds("t", [wall, wall], zone, [0, 1])
    first, second = times
    assert second.unix_ns - first.unix_ns == 3600 * 10**9
    calls = []

    def locate(ctx: TimeTickContext):
        assert tuple(t.unix_ns for t in ctx.domain) == (first.unix_ns, second.unix_ns)
        assert tuple(t.with_zone(ctx.display_zone).fold for t in ctx.domain) == (0, 1)
        assert ctx.axis == "x" and ctx.display_zone == zone and ctx.span_pixels > 0
        assert not ctx.is_shared and ctx.canvas_cell is None
        assert ctx.layer_slot == LayerSlot.PRIMARY
        calls.append(ctx)
        return ctx.domain

    ticks = TimeTicks.function(locate, format=TimeFormat.concise()).with_zone(zone)
    plot = lp.scatter(x=times, y=[1., 2.]).x_limits(first, second).x_tick_generation(ticks)
    output = plot.render()
    count = len(calls)
    assert count > 0
    with pytest.raises(RuntimeError, match="no longer active"):
        _ = calls[-1].layer_slot
    rows = _text_rows(output)
    assert {"01:30-04:00", "01:30-05:00", "2024-11-03 America/New_York"} <= rows.keys()
    assert output.encode("png").startswith(b"\x89PNG")
    assert len(calls) == count
    with pytest.raises(lp.DataError, match="callback"):
        plot.get_recipe()
    assert not plot.get_recipe(scope="style").bindings()
    assert len(calls) == count


def test_elapsed_nanoseconds_match_function_and_recover_exact_positions() -> None:
    base = 1_800_000_000_000_000_000
    times = TimeValues.unix_ns("t", [base, base + 1])
    start, end = times
    fmt = TimeFormat.concise()
    elapsed = TimeTicks.elapsed(Duration(1), format=fmt)
    callback = TimeTicks.function(lambda ctx: ctx.domain).with_format(fmt)
    plot = lp.scatter(x=times, y=[1., 2.]).x_limits(start, end).y_limits(0., 3.)
    frame = plot.x_tick_generation(elapsed).render_for_picking()
    rows = _text_rows(frame.output)
    assert all(any(label.endswith(f".{n:09d}") for label in rows) for n in (0, 1))
    assert any("2027-01-15" in label and "UTC" in label for label in rows)
    for ts, y in [(start, 1.), (end, 2.)]:
        position = frame.unproject(*frame.project(ts, y)).point
        assert isinstance(position[0], Timestamp) and position[0].unix_ns == ts.unix_ns
    assert _text_rows(plot.x_tick_generation(callback).render()).keys() == rows.keys()


def test_secondary_axis_preserves_context_and_exact_ticks() -> None:
    dates = [date(2024, 2, 28), date(2024, 3, 2)]
    layer = lp.line(x=dates, y=[1., 2.]).x_limits(*dates)
    fmt = TimeFormat.concise(locale="fr", context_formats={"day": "Année %Y"})
    axis = SecondaryAxis.independent("top", label="Date").generation(TimeTicks.calendar("day", format=fmt))

    def render(top: SecondaryAxis):
        host = lp.scatter(x=[0., 1.], y=[1., 2.]).size(680, 400).secondary_axis(top)
        return _text_rows(host.overlay(layer, x_axis="top").render())

    assert {"28 févr.", "Année 2024"} <= render(axis).keys()
    manual = render(axis.ticks([(dates[0], "start"), (dates[1], "finish")]))
    assert {"start", "finish"} <= manual.keys() and "Année 2024" not in manual


def test_concise_recipe_rebinds_and_style_uses_target_dates(tmp_path) -> None:
    fmt = TimeFormat.concise(
        locale="fr", formats={"day": "j%d"}, zero_formats={"day": "%d %b"},
        context_formats={"day": "An %Y"},
    )
    plot = _daily(fmt)
    full_path = tmp_path / "dates.toml"
    plot.recipe(full_path)
    full = Recipe.read(full_path)
    dates = DateValues.ymd("day", [(2024, 2, 28), (2024, 3, 2)])
    rebuilt = full.build({"x": dates, "y": [10., 20.]})
    assert {"28 févr.", "j29", "01 mars", "j02", "An 2024"} <= _text_rows(rebuilt.render()).keys()

    style_path = tmp_path / "dates-style.toml"
    plot.recipe(style_path, scope="style")
    target = [date(2025, 4, 29), date(2025, 5, 2)]
    for style in (Recipe.read(style_path), full.style()):
        assert not style.bindings()
        calls = []

        def locate(ctx: TimeTickContext):
            calls.append(ctx.domain)
            return [target[0] + timedelta(days=n) for n in (0, 1, 2)]

        other = lp.line(x=target, y=[1., 2.]).x_limits(*target)
        other = other.x_tick_generation(TimeTicks.function(locate)).copy().apply_style(style)
        rows = _text_rows(other.render())
        assert calls and all(pair == tuple(target) for pair in calls)
        assert {"29 avr.", "j30", "01 mai", "An 2025"} <= rows.keys()
        assert "An 2024" not in rows and "j02" not in rows


def test_elapsed_recipe_rebinds_nanoseconds_in_authored_zone(tmp_path) -> None:
    ticks = TimeTicks.elapsed(
        Duration(1), zone=TimeZone.iana("Asia/Tokyo"),
        format=TimeFormat.concise(show_context=False),
    )
    plot = lp.line(x=TimeValues.unix_ns("t", [0, 1]), y=[1., 2.]).x_tick_generation(ticks)
    path = tmp_path / "instants.toml"
    plot.recipe(path)
    base = 1_730_611_800_123_456_789
    new = TimeValues.unix_ns("t", [base, base + 1])
    rebound = Recipe.read(path).build({"x": new, "y": [1., 2.]})
    assert list(rebound.data(DataRole.X).axis().get_instant()) == list(new)
    labels = " ".join(_text_rows(rebound.render()))
    assert "2024-11-03" in labels and "14:30:00.123456789 Asia/Tokyo" in labels
    assert ".123456790" in labels and "1970" not in labels
