"""Focused tests for B07 precision time axes, timezones, DST and TimeTicks."""

from __future__ import annotations

import datetime as dt
import gc
import re
import weakref
from zoneinfo import ZoneInfo

import numpy as np
import pandas as pd
import polars as pl
import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import (
    DateValues,
    Duration,
    DurationUnit,
    DurationValues,
    LocalTimestamp,
    TimeValues,
    TimeZone,
    Timestamp,
)
from lichtung_plot.formatting import TimeFormat


def _circle_cx(svg: str) -> list[float]:
    return [float(m.group(1)) for m in re.finditer(r'<circle[^>]*\bcx="([^"]+)"', svg)]


def test_modern_epoch_nanosecond_midpoint_and_negative_floor() -> None:
    t = 1_800_000_000_000_000_000
    x = TimeValues.unix_ns("t", [t, t + 1, t + 2])
    out = (
        lp.scatter(x=x, y=[0.0, 1.0, 2.0])
        .x_limits(Timestamp.from_unix_ns(t), Timestamp.from_unix_ns(t + 2))
        .size(640, 360)
        .legend("hidden")
        .render()
    )
    svg = out.encode("svg").decode("utf-8")
    cxs = _circle_cx(svg)
    assert len(cxs) >= 3
    x0, x1, x2 = cxs[:3]
    assert x2 > x0 + 50.0
    assert abs(x1 - 0.5 * (x0 + x2)) < 1e-6

    neg = Timestamp.from_unix_ns(-1)
    assert neg.seconds == -1
    assert neg.nanos == 999_999_999
    assert neg.unix_ns == -1


def test_one_ns_window_callback_zero_replay_revocation_and_gc() -> None:
    t = 1_800_000_000_000_000_000
    t0 = Timestamp.from_unix_ns(t)
    t1 = Timestamp.from_unix_ns(t + 1)
    observed: list[int] = []
    escaped: list[object] = []

    def locator(ctx):
        escaped.append(ctx)
        lo, hi = ctx.domain
        assert isinstance(lo, Timestamp) and isinstance(hi, Timestamp)
        observed.append(hi.unix_ns - lo.unix_ns)
        return [lo, hi]

    policy = TimeTicks.function(locator)
    plot = (
        lp.scatter(x=TimeValues.unix_ns("t", [t, t + 1]), y=[1.0, 2.0])
        .x_limits(t0, t1)
        .x_tick_generation(policy)
        .size(600, 320)
        .legend("hidden")
    )
    out = plot.render()
    assert observed and all(diff == 1 for diff in observed)

    calls_before_replay = len(observed)
    _ = out.encode("svg")
    _ = out.encode("png")
    assert len(observed) == calls_before_replay

    # Escaped context must be synchronously revoked after callback exit.
    with pytest.raises(RuntimeError):
        _ = escaped[0].lower  # type: ignore[attr-defined]

    # Non-portable callback cannot export a portable recipe.
    with pytest.raises((lp.DataError, lp.RenderError, ValueError, TypeError)):
        _ = plot.get_recipe()

    # Self-referential cycle holding TimeTicks.function must be collected by GC.
    box: list[object] = []

    def cyclic(ctx):
        _ = box
        return [ctx.lower]

    cyclic_policy = TimeTicks.function(cyclic)
    cyclic_plot = lp.scatter(x=TimeValues.unix_ns("t", [t, t + 1]), y=[1.0, 2.0]).x_tick_generation(
        cyclic_policy
    )
    box.append(cyclic_plot)
    ref = weakref.ref(cyclic_policy)
    del cyclic, cyclic_policy, cyclic_plot, box
    gc.collect()
    assert ref() is None


def test_dst_fallback_spring_forward_and_instant_equality() -> None:
    ny = TimeZone.iana("America/New_York")
    repeated = LocalTimestamp(dt.date(2024, 11, 3), 1, 30, 0, 0)
    with pytest.raises(lp.DataError):
        TimeValues.local("t", [repeated], ny)

    resolved = TimeValues.local_with_folds("t", [repeated, repeated], ny, [0, 1])
    assert resolved[0] is not None and resolved[1] is not None
    assert resolved[1].unix_ns - resolved[0].unix_ns == 3600 * 1_000_000_000

    gap = LocalTimestamp(dt.date(2024, 3, 10), 2, 30, 0, 0)
    with pytest.raises(lp.DataError):
        TimeValues.local("t", [gap], ny)

    # 12:00+08:00 == 04:00Z: zero separation and duplicate x rejection on line().
    plus8 = dt.datetime(2024, 6, 1, 12, 0, tzinfo=dt.timezone(dt.timedelta(hours=8)))
    utc = dt.datetime(2024, 6, 1, 4, 0, tzinfo=dt.timezone.utc)
    out = (
        lp.scatter(x=[plus8, utc], y=[1.0, 2.0])
        .size(600, 320)
        .legend("hidden")
        .render()
    )
    cxs = _circle_cx(out.encode("svg").decode("utf-8"))
    assert abs(cxs[0] - cxs[1]) < 1e-9

    with pytest.raises(lp.DataError):
        lp.line(x=[plus8, utc], y=[1.0, 2.0]).render()


def test_default_display_zone_inheritance_and_mixed_utc_fallback() -> None:
    ny = ZoneInfo("America/New_York")
    winter = dt.datetime(2024, 1, 15, 9, 0, tzinfo=ny)
    summer = dt.datetime(2024, 7, 15, 9, 0, tzinfo=ny)
    same_zone = TimeValues("t", [winter, summer])
    assert same_zone.default_display_zone.get_iana() == "America/New_York"

    mixed = TimeValues("t", [winter, dt.datetime(2024, 7, 15, 9, 0, tzinfo=dt.timezone.utc)])
    assert mixed.default_display_zone == TimeZone.utc()

    pure_unix = TimeValues.unix_ns("t", [0, 1_000_000_000])
    assert pure_unix.default_display_zone == TimeZone.utc()


def test_naive_datetime_and_numeric_format_rejected_on_temporal_axes() -> None:
    naive = dt.datetime(2024, 1, 1, 12, 0)
    with pytest.raises(TypeError):
        lp.scatter(x=[naive], y=[1.0])

    with pytest.raises(TypeError):
        lp.scatter(x=np.array(["2024-01-01", "2024-01-02"], dtype="datetime64[ns]"), y=[1.0, 2.0])

    naive_pl = pl.DataFrame({"t": [dt.datetime(2024, 1, 1), dt.datetime(2024, 1, 2)], "y": [1.0, 2.0]})
    with pytest.raises(TypeError):
        lp.scatter(naive_pl, x="t", y="y")

    naive_pd = pd.DataFrame({"t": pd.to_datetime(["2024-01-01", "2024-01-02"]), "y": [1.0, 2.0]})
    with pytest.raises(TypeError):
        lp.scatter(naive_pd, x="t", y="y")

    # NumericFormat rejected on temporal axis.
    dates = DateValues.ymd("day", [(2024, 1, 1), (2024, 1, 10)])
    with pytest.raises(lp.DataError):
        lp.scatter(x=dates, y=[1.0, 2.0]).x_tick_format(lp.NumericFormat()).render()


def test_polars_pandas_dates_durations_calendar_ticks_and_recipe(tmp_path) -> None:
    df = pl.DataFrame(
        {
            "day": [dt.date(2024, 1, 1), dt.date(2024, 2, 1), dt.date(2024, 3, 1)],
            "a": [1.0, 2.5, 2.0],
            "b": [0.5, 1.5, 3.0],
        }
    )
    svg = (
        lp.line(df, x="day", y=lp.cols["a", "b"])
        .x_tick_generation(TimeTicks.calendar("month", format=TimeFormat.pattern("%Y-%m")))
        .size(640, 360)
        .render()
        .encode("svg", preserve_text=True)
        .decode("utf-8")
    )
    assert "2024-01" in svg and "2024-02" in svg and "2024-03" in svg

    aware_pl = pl.DataFrame(
        {
            "ts": pl.Series(
                [dt.datetime(2024, 6, 1, 0, 0, tzinfo=dt.timezone.utc),
                 dt.datetime(2024, 6, 1, 2, 0, tzinfo=dt.timezone.utc)]
            ).dt.cast_time_unit("ns"),
            "dur": pl.Series([dt.timedelta(seconds=0), dt.timedelta(seconds=30)]),
            "y": [10.0, 20.0],
        }
    )
    _ = lp.scatter(aware_pl, x="ts", y="dur").x_tick_generation(
        TimeTicks.elapsed(Duration.from_units(1, DurationUnit.HOUR), zone=TimeZone.fixed_offset(3600))
    ).size(600, 320).render().encode("svg")

    aware_pd = pd.DataFrame(
        {
            "ts": pd.to_datetime(["2024-06-01T00:00:00Z", "2024-06-01T01:00:00Z"]),
            "y": [1.0, 2.0],
        }
    )
    _ = lp.scatter(aware_pd, x="ts", y="y").size(600, 320).render().encode("svg")

    durs = DurationValues("elapsed", [0, 500, 1000], unit=DurationUnit.MILLISECOND)
    dur_plot = (
        lp.line(x=durs, y=[0.0, 1.0, 0.5])
        .x_limits(Duration(0), Duration(1_000_000_000))
        .x_ticks([(Duration(0), "start"), (Duration(1_000_000_000), "end")])
        .size(600, 320)
    )
    dur_svg = dur_plot.render().encode("svg", preserve_text=True).decode("utf-8")
    assert "start" in dur_svg and "end" in dur_svg

    # Empty exact tick list must fail preflight cleanly.
    with pytest.raises(lp.DataError):
        lp.scatter(x=durs, y=[0.0, 1.0, 0.5]).x_ticks([]).render()

    # Portable recipe round-trip for calendar TimeTicks and temporal limits.
    base = (
        lp.scatter(x=DateValues.ymd("d", [(2024, 1, 1), (2024, 4, 1)]), y=[1.0, 2.0])
        .x_limits(dt.date(2024, 1, 1), dt.date(2024, 4, 1))
        .x_tick_generation(TimeTicks.calendar("month", step=1, format="%Y-%m"))
    )
    recipe_path = tmp_path / "temporal.toml"
    base.get_recipe().write(recipe_path)
    toml_text = recipe_path.read_text(encoding="utf-8")
    reread = lp.recipe.Recipe.read(recipe_path)
    assert "calendar" in toml_text and "2024-01-01" in toml_text
    assert reread is not None
