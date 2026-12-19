"""Python temporal extraction, timezone identity, naive rejection, and TimeTicks callbacks."""

from __future__ import annotations

import datetime as dt
import gc
import weakref
from zoneinfo import ZoneInfo

import numpy as np
import pandas as pd
import polars as pl
import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import TimeValues, TimeZone, Timestamp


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
    # 12:00+08:00 == 04:00Z: Python dt.timezone offset sign and duplicate x rejection on line().
    plus8 = dt.datetime(2024, 6, 1, 12, 0, tzinfo=dt.timezone(dt.timedelta(hours=8)))
    utc = dt.datetime(2024, 6, 1, 4, 0, tzinfo=dt.timezone.utc)
    times = TimeValues("t", [plus8, utc])
    assert times[0].unix_ns == times[1].unix_ns
    assert times[0].offset_seconds == 8 * 3600

    with pytest.raises(lp.DataError):
        lp.line(x=[plus8, utc], y=[1.0, 2.0]).preflight()


def test_default_display_zone_inheritance_and_mixed_utc_fallback() -> None:
    ny = ZoneInfo("America/New_York")
    winter = dt.datetime(2024, 1, 15, 9, 0, tzinfo=ny)
    summer = dt.datetime(2024, 7, 15, 9, 0, tzinfo=ny)
    same_zone = TimeValues("t", [winter, summer])
    assert same_zone.default_display_zone.get_iana() == "America/New_York"

    mixed = TimeValues("t", [winter, dt.datetime(2024, 7, 15, 9, 0, tzinfo=dt.timezone.utc)])
    assert mixed.default_display_zone == TimeZone.utc()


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


def test_numpy_calendar_days_keep_selection_mask_and_exact_recipe_values(tmp_path) -> None:
    from lichtung_plot.data import DataRole

    ticks = np.array([2, 1, np.iinfo("i8").min, -1], dtype=">i8").view(">M8[D]")
    days = np.ma.array(ticks, mask=[False, True, False, False])[::-1]
    expected = [dt.date(1969, 12, 31), None, None, dt.date(1970, 1, 3)]
    source = days[:, None]
    table = lp.table(source)
    assert [table.cell(i, 0).value for i in range(4)] == expected
    y = [1., 2., 3., 4.]
    selected = lp.scatter(source, x=0, y=y)
    assert selected.data(DataRole.X).info.selector.index == 0
    direct = lp.scatter(x=days, y=y)
    for plot in (direct, selected, selected.get_recipe().build({"data": source, "y": y})):
        assert list(plot.data(DataRole.X).axis().get_date()) == expected

    path = tmp_path / "days.npy"
    np.save(path, days.filled(np.datetime64("NaT")))
    recipe = direct.get_recipe().set_binding_source("x", path)
    rebuilt = recipe.build({"y": y})
    assert list(rebuilt.data(DataRole.X).axis().get_date()) == expected
    weeks = np.array([-1, 0, 1, 2], dtype="datetime64[2W]")
    assert list(recipe.build({"x": weeks, "y": y}).data(DataRole.X).axis().get_date()) == [
        dt.date(1970, 1, 1) + dt.timedelta(weeks=2 * n) for n in range(-1, 3)
    ]
