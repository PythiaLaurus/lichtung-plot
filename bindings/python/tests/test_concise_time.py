"""Time formatting declarations and operation-scoped Python locators."""

from datetime import date
from types import MappingProxyType

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTickContext, TimeTicks
from lichtung_plot.formatting import TimeFormat


def test_format_snapshots_the_callers_mapping() -> None:
    patterns = {"day": "%d"}
    fmt = TimeFormat.concise(formats=MappingProxyType(patterns))
    patterns.clear()
    assert fmt.formats == {"day": "%d"}
    with pytest.raises(TypeError):
        fmt.formats["day"] = "%Y"


def test_calendar_rejects_boolean_step() -> None:
    with pytest.raises(TypeError):
        TimeTicks.calendar("day", step=True)


def test_function_rejects_numeric_positions_and_revokes_context() -> None:
    escaped = []

    def locate(ctx: TimeTickContext):
        escaped.append(ctx)
        return [0, 1]

    ticks = TimeTicks.function(locate)
    days = [date(2024, 2, 28), date(2024, 3, 2)]
    with pytest.raises(TypeError, match="Gregorian date"):
        lp.line(x=days, y=[1., 2.]).x_tick_generation(ticks).render()
    with pytest.raises(RuntimeError, match="no longer active"):
        _ = escaped[0].domain
