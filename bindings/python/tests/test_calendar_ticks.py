"""Calendar locators: UTC identity, overrides and portable recipes."""

from datetime import date
from xml.etree import ElementTree

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import Date, LocalTimestamp, TimeValues, TimeZone
from lichtung_plot.formatting import TimeFormat
from lichtung_plot.recipe import Recipe


def test_calendar_keeps_both_folds_and_round_trips_choices(tmp_path) -> None:
    ny = TimeZone.iana("America/New_York")
    wall = LocalTimestamp(date(2024, 11, 3), 1, 0, 0, 0)
    times = TimeValues.local_with_folds("t", [wall, wall], ny, [0, 1])
    ticks = TimeTicks.calendar("hour", zone=ny, format=TimeFormat.concise())
    assert (ticks.ambiguous, ticks.nonexistent) == ("both", "skip")
    assert TimeTicks.calendar("day").nonexistent == "next_valid"

    def labels(plot):
        svg = ElementTree.fromstring(plot.render().encode("svg", preserve_text=True))
        return {"".join(node.itertext()) for node in svg.findall(".//{*}text")}

    plot = lp.scatter(x=times, y=[1., 2.]).x_limits(*times).x_tick_generation(ticks)
    assert {"01:00-04:00", "01:00-05:00"} <= labels(plot)
    later = ticks.with_ambiguous("later").with_nonexistent("error")
    assert ticks.ambiguous == "both" and ticks.nonexistent == "skip"
    path = tmp_path / "calendar.toml"
    plot.x_tick_generation(later).get_recipe().write(path)
    rebuilt = Recipe.read(path).build({"x": times, "y": [1., 2.]})
    saved = rebuilt.get_x_tick_generation()
    assert (saved.ambiguous, saved.nonexistent) == ("later", "error")
    rows = labels(rebuilt)
    assert "01:00-05:00" in rows and "01:00-04:00" not in rows
    plot.x_tick_generation(TimeTicks.calendar("hour", ambiguous="error", nonexistent="skip"))
    with pytest.raises(lp.DataError, match="ambiguous"):
        plot.render()


def test_calendar_policy_validation() -> None:
    assert TimeTicks.automatic().ambiguous is None
    assert TimeTicks.automatic().nonexistent is None
    with pytest.raises(lp.DataError, match="calendar"):
        TimeTicks.automatic().with_nonexistent("skip")
    with pytest.raises(lp.DataError, match="ambiguous"):
        TimeTicks.calendar("hour", ambiguous="first")
    with pytest.raises(lp.DataError, match="nonexistent"):
        TimeTicks.calendar("minute", nonexistent="later")
    with pytest.raises(TypeError):
        TimeTicks.calendar("day", ambiguous=1)


def test_week_anchor_selects_weekday_and_survives_a_recipe(tmp_path) -> None:
    sunday = date(2024, 1, 7)
    base = TimeTicks.calendar("week", step=2)
    extended = Date(10000, 1, 2)
    assert TimeTicks.calendar("week", week_anchor=extended).week_anchor == extended
    assert base.with_week_anchor(extended).week_anchor == extended
    ticks = base.with_week_anchor(sunday)
    assert base.week_anchor is None and ticks.week_anchor == sunday
    assert TimeTicks.calendar("week", week_anchor=sunday).week_anchor == sunday
    dates = [date(2024, 1, 1), date(2024, 1, 31)]
    plot = lp.line(x=dates, y=[0., 1.]).x_limits(*dates).x_tick_generation(ticks)
    path = tmp_path / "weeks.toml"
    plot.get_recipe().write(path)
    rebuilt = Recipe.read(path).build({"x": dates, "y": [0., 1.]})
    assert rebuilt.get_x_tick_generation().week_anchor == sunday
    with pytest.raises(lp.DataError, match="week_anchor"):
        TimeTicks.calendar("day", week_anchor=sunday)
    with pytest.raises(TypeError):
        base.with_week_anchor("2024-01-07")
