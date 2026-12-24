"""Calendar policies on bound Python dates and instants."""

from datetime import date
from xml.etree import ElementTree

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import LocalTimestamp, TimeValues, TimeZone
from lichtung_plot.formatting import TimeFormat


def test_a_saved_later_fold_selects_the_second_utc_offset() -> None:
    ny = TimeZone.iana("America/New_York")
    wall = LocalTimestamp(date(2024, 11, 3), 1, 0, 0, 0)
    times = TimeValues.local_with_folds("t", [wall, wall], ny, [0, 1])
    ticks = TimeTicks.calendar("hour", zone=ny, ambiguous="later", format=TimeFormat.concise())
    plot = lp.scatter(x=times, y=[1., 2.]).x_limits(*times).x_tick_generation(ticks)
    rebuilt = plot.get_recipe().build({"x": times, "y": [1., 2.]})
    svg = ElementTree.fromstring(rebuilt.render().encode("svg", preserve_text=True))
    labels = {"".join(node.itertext()) for node in svg.findall(".//{*}text")}
    assert "01:00-05:00" in labels and "01:00-04:00" not in labels


def test_a_week_anchor_rejects_an_untyped_date_string() -> None:
    with pytest.raises(TypeError):
        TimeTicks.calendar("week").with_week_anchor("2024-01-07")
