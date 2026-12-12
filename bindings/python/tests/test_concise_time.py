"""Contextual time labels on real temporal axes in the installed wheel."""

from __future__ import annotations

import weakref
from datetime import date, timedelta
from types import MappingProxyType
from xml.etree import ElementTree

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import SecondaryAxis, TimeTickContext, TimeTicks
from lichtung_plot.data import LocalTimestamp, TimeValues, TimeZone
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.formatting import TimeFormat


def _labels(output: lp.Output) -> set[str]:
    svg = ElementTree.fromstring(output.encode("svg", preserve_text=True))
    return {"".join(node.itertext()) for node in svg.findall(".//{*}text")}


def test_format_snapshots_mapping_and_distinguishes_pattern_shorthand() -> None:
    patterns = {"day": "%d", "subsecond": "%S.%f"}
    fmt = TimeFormat.concise(
        show_context=False, formats=MappingProxyType(patterns), zero_formats={"day": "%d %b"},
        context_formats={"day": "%Y"},
    )
    ticks = TimeTicks.calendar("quarter", format=fmt)
    patterns.clear()
    assert ticks.format.show_context is False
    assert ticks.format.formats == {"day": "%d", "subsecond": "%S.%f"}
    assert ticks.format.zero_formats == {"day": "%d %b"}
    assert ticks.format.context_formats == {"day": "%Y"}
    with pytest.raises(TypeError):
        ticks.format.formats["day"] = "%Y"
    pattern = ticks.with_format("%Y-%m").format
    assert pattern.get_pattern() == "%Y-%m" and pattern.formats is None
    assert ticks.format.is_concise and ticks.format.get_pattern() is None


@pytest.mark.parametrize("options", [
    {"locale": 7}, {"show_context": 1}, {"formats": [("day", "%d")]},
    {"zero_formats": {1: "%d"}}, {"context_formats": {"day": lp.NumericFormat()}},
])
def test_strict_concise_options(options) -> None:
    with pytest.raises(TypeError):
        TimeFormat.concise(**options)


def test_calendar_rejects_boolean_step_and_non_time_policies() -> None:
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
    days = [date(2024, 2, 28), date(2024, 3, 2)]
    with pytest.raises(TypeError, match="Gregorian date"):
        lp.line(x=days, y=[1., 2.]).x_tick_generation(ticks).render()
    with pytest.raises(RuntimeError, match="no longer active"):
        _ = escaped[0].domain


def test_picked_context_note_exposes_its_axis() -> None:
    days = [date(2024, 2, 28), date(2024, 3, 2)]
    ticks = TimeTicks.calendar("day", format=TimeFormat.concise())
    frame = lp.line(x=days, y=[1., 2.]).x_tick_generation(ticks).render_for_picking()
    note, = [
        part for element in frame.elements if element.role == ElementRole.TEXT
        for part in element.parts if part.axis is not None
    ]
    assert note.axis.kind == "x" and note.visible_bounds is not None


def test_callback_preserves_folds_and_revokes_layer_slot() -> None:
    zone = TimeZone.iana("America/New_York")
    wall = LocalTimestamp(date(2024, 11, 3), 1, 30, 0, 0)
    times = TimeValues.local_with_folds("t", [wall, wall], zone, [0, 1])
    first, second = times
    calls = []

    def locate(ctx: TimeTickContext):
        assert tuple(t.unix_ns for t in ctx.domain) == (first.unix_ns, second.unix_ns)
        assert tuple(t.with_zone(ctx.display_zone).fold for t in ctx.domain) == (0, 1)
        assert ctx.layer_slot == LayerSlot.PRIMARY
        calls.append(ctx)
        return ctx.domain

    ticks = TimeTicks.function(locate, format=TimeFormat.concise()).with_zone(zone)
    plot = lp.scatter(x=times, y=[1., 2.]).x_limits(first, second).x_tick_generation(ticks)
    output = plot.render()
    assert {"01:30-04:00", "01:30-05:00"} <= _labels(output)
    with pytest.raises(RuntimeError, match="no longer active"):
        _ = calls[-1].layer_slot


def test_secondary_axis_preserves_context_and_exact_ticks() -> None:
    dates = [date(2024, 2, 28), date(2024, 3, 2)]
    layer = lp.line(x=dates, y=[1., 2.]).x_limits(*dates)
    fmt = TimeFormat.concise(locale="fr", context_formats={"day": "Année %Y"})
    axis = SecondaryAxis.independent("top", label="Date").generation(TimeTicks.calendar("day", format=fmt))

    def render(top: SecondaryAxis):
        host = lp.scatter(x=[0., 1.], y=[1., 2.]).size(680, 400).secondary_axis(top)
        return _labels(host.overlay(layer, x_axis="top").render())

    assert {"28 févr.", "Année 2024"} <= render(axis)
    manual = render(axis.ticks([(dates[0], "start"), (dates[1], "finish")]))
    assert {"start", "finish"} <= manual and "Année 2024" not in manual


def test_concise_style_preserves_the_target_locator_on_a_copy() -> None:
    fmt = TimeFormat.concise(
        locale="fr", formats={"day": "j%d"}, zero_formats={"day": "%d %b"},
        context_formats={"day": "An %Y"},
    )
    days = [date(2024, 2, 28), date(2024, 3, 2)]
    source = lp.line(x=days, y=[10., 20.]).x_tick_generation(TimeTicks.calendar("day", format=fmt))
    style = source.get_recipe(scope="style")
    target = [date(2025, 4, 29), date(2025, 5, 2)]
    calls = []

    def locate(ctx: TimeTickContext):
        calls.append(ctx.domain)
        return [target[0] + timedelta(days=n) for n in (0, 1, 2)]

    other = lp.line(x=target, y=[1., 2.]).x_limits(*target)
    other.x_tick_generation(TimeTicks.function(locate))
    reference = weakref.ref(locate)
    del locate
    styled = other.copy().apply_style(style)
    del other
    rows = _labels(styled.render())
    ticks = styled.get_x_tick_generation()
    assert isinstance(ticks, TimeTicks) and ticks.is_function
    assert ticks.format.locale == "fr"
    del styled
    assert reference() is not None
    replay = lp.line(x=target, y=[1., 2.]).x_limits(*target).x_tick_generation(ticks)
    calls.clear()
    assert _labels(replay.render()) == rows
    assert calls and all(pair == tuple(target) for pair in calls)
    assert {"29 avr.", "j30", "01 mai", "An 2025"} <= rows
    assert "j02" not in rows
