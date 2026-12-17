"""Typed inset source windows and Python option forwarding."""

from datetime import date, datetime, timedelta, timezone

import pytest

from lichtung_plot import DataError, line, scatter
from lichtung_plot.coordinates import AxisWindow2D
from lichtung_plot.data import Duration, TimeZone, Timestamp
from lichtung_plot.layout import PaintRole, PanelPath, RectRef


def test_axis_window_2d_preserves_typed_values_and_errors():
    numeric = AxisWindow2D(x=(0.0, 2.5), y=(1, 3))
    assert numeric.x == (0.0, 2.5)
    assert numeric.y == (1.0, 3.0)
    with pytest.raises(AttributeError):
        numeric.x = (0.0, 1.0)  # type: ignore[misc]

    first, last = date(2024, 1, 1), date(2024, 1, 3)
    dates = AxisWindow2D(x=(first, last), y=(timedelta(seconds=1), timedelta(milliseconds=1500)))
    assert dates.x == (first, last)
    assert [value.nanoseconds for value in dates.y] == [1_000_000_000, 1_500_000_000]

    lo = Timestamp(
        1_700_000_000, 123_456_789,
        zone=TimeZone.iana("Europe/Berlin"), offset_seconds=3600, fold=1,
    )
    hi = Timestamp.from_unix(1_700_000_001, 987_654_321)
    instants = AxisWindow2D(x=(lo, hi), y=(Duration(10), Duration(20)))
    assert isinstance(instants.x[0], Timestamp) and isinstance(instants.x[1], Timestamp)
    assert instants.x[0].unix_ns == lo.unix_ns
    assert instants.x[0].nanos == 123_456_789
    assert instants.x[0].zone.get_iana() == "Europe/Berlin"
    assert instants.x[0].offset_seconds == 3600
    assert instants.x[0].fold == 1
    assert instants.x[1].unix_ns == hi.unix_ns
    assert instants.y[0].nanoseconds == 10
    with pytest.raises(AttributeError):
        instants.y = (Duration(10), Duration(20))  # type: ignore[misc]

    zoned = datetime(2024, 10, 27, 2, 30, 0, 500_000, tzinfo=timezone.utc, fold=1)
    later = datetime(2024, 10, 27, 2, 30, 31, tzinfo=timezone.utc)
    zoned_window = AxisWindow2D(x=(zoned, later), y=(0.0, 1.0))
    captured = zoned_window.x[0]
    assert isinstance(captured, Timestamp)
    assert captured.unix_ns == int(zoned.timestamp()) * 1_000_000_000 + 500_000_000
    assert captured.offset_seconds == 0
    assert captured.fold == 1

    with pytest.raises(DataError):
        AxisWindow2D(x=(2.0, 1.0), y=(0.0, 1.0))
    with pytest.raises(DataError):
        AxisWindow2D(x=(first, 1.0), y=(0.0, 1.0))
    with pytest.raises(TypeError):
        AxisWindow2D(x=(True, 2.0), y=(0.0, 1.0))
    naive = datetime(2024, 1, 1, 12, 0)
    with pytest.raises(TypeError, match="timezone"):
        AxisWindow2D(x=(naive, naive.replace(day=2)), y=(0.0, 1.0))

    class RaisingFloat:
        def __float__(self):
            raise LookupError("original conversion failure")

    with pytest.raises(LookupError, match="original conversion failure"):
        AxisWindow2D(x=(RaisingFloat(), 1.0), y=(0.0, 1.0))


def test_inset_source_window_and_connectors_match_native_semantics():
    main = (
        line(x=[0.0, 10.0, 20.0, 30.0], y=[8.0, 12.0, 14.0, 9.0])
        .x_limits(0.0, 30.0).y_limits(0.0, 20.0).size(800, 600)
    )
    history = (
        line(x=[0.0, 1.0, 2.0], y=[20.0, 24.0, 22.0])
        .x_limits(0.0, 2.0).y_limits(15.0, 25.0)
    )
    rect = (0.58, 0.08, 0.36, 0.38)

    plain = main.copy().inset(history, rect=rect)
    plain_report = plain.render().layout_report()
    assert all(batch.role != PaintRole.ANNOTATION for batch in plain_report.paint_order)

    window = AxisWindow2D(x=(10.0, 20.0), y=(5.0, 15.0))
    marked = main.copy().inset(
        history, rect=rect, connectors=True, source_window=window,
    )
    frame = marked.render_for_picking()
    report = frame.output.layout_report()
    assert any(batch.role == PaintRole.ANNOTATION for batch in report.paint_order)
    child = PanelPath.root().inset(0)
    area = report.rect(RectRef.plot_area(child))
    inverse = frame.unproject(
        area.left + area.width * 0.5, area.top + area.height * 0.5, panel=child,
    )
    assert inverse.kind == "unique"
    assert inverse.point is not None
    assert inverse.point[0] == pytest.approx(1.0, abs=0.2)
    assert inverse.point[1] == pytest.approx(20.0, abs=0.2)

    detail = main.copy().x_limits(10.0, 20.0).y_limits(5.0, 15.0)
    auto = main.copy().inset(detail, rect=rect, connectors=True)
    auto_report = auto.render().layout_report()
    assert any(batch.role == PaintRole.ANNOTATION for batch in auto_report.paint_order)

    with pytest.raises(DataError):
        main.copy().inset(
            history,
            rect=rect,
            source_window=AxisWindow2D(x=(date(2024, 1, 1), date(2024, 1, 2)), y=(5.0, 15.0)),
        )
    with pytest.raises(TypeError):
        main.copy().inset(history, rect=rect, source_window=(10.0, 20.0))


def test_inset_failure_is_atomic_for_option_validation():
    parent = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(400, 300)
    child = scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    with pytest.raises(DataError):
        parent.inset(
            child,
            rect=(0.2, 0.2, 0.4, 0.4),
            source_window=AxisWindow2D(
                x=(date(2024, 1, 1), date(2024, 1, 2)), y=(0.0, 1.0),
            ),
        )
    report = parent.render().layout_report()
    assert all(batch.role != PaintRole.ANNOTATION for batch in report.paint_order)
    with pytest.raises(DataError):
        report.rect(RectRef.panel(PanelPath.root().inset(0)))
