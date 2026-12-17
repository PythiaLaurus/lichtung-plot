"""Typed inset source windows and concise Python option forwarding."""

import pytest

from lichtung_plot import DataError, scatter
from lichtung_plot.coordinates import AxisWindow2D
from lichtung_plot.data import Duration, TimeZone, Timestamp
from lichtung_plot.layout import PaintRole, PanelPath, RectRef


def test_axis_window_2d_typed_readback_and_exception_propagation():
    lower = Timestamp(
        1_700_000_000,
        123_456_789,
        zone=TimeZone.iana("Europe/Berlin"),
        offset_seconds=3600,
        fold=1,
    )
    upper = Timestamp.from_unix(1_700_000_001, 987_654_321)
    window = AxisWindow2D(
        x=(lower, upper), y=(Duration(10), Duration(4_000_000_001)),
    )
    x_lower, x_upper = window.x
    assert isinstance(x_lower, Timestamp) and isinstance(x_upper, Timestamp)
    assert (
        x_lower.unix_ns,
        x_lower.nanos,
        x_lower.zone.get_iana(),
        x_lower.offset_seconds,
        x_lower.fold,
    ) == (lower.unix_ns, 123_456_789, "Europe/Berlin", 3600, 1)
    assert x_upper.unix_ns == upper.unix_ns
    y_lower, y_upper = window.y
    assert isinstance(y_lower, Duration) and isinstance(y_upper, Duration)
    assert (y_lower.nanoseconds, y_upper.nanoseconds) == (10, 4_000_000_001)
    with pytest.raises(AttributeError):
        window.y = (Duration(10), Duration(20))  # type: ignore[misc]

    class RaisingFloat:
        def __float__(self):
            raise LookupError("original conversion failure")

    with pytest.raises(LookupError, match="original conversion failure"):
        AxisWindow2D(x=(RaisingFloat(), 1.0), y=(0.0, 1.0))


def test_inset_invalid_source_window_is_atomic_and_forwards_options():
    parent = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(500, 400)
    child = scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    rect = (0.2, 0.2, 0.6, 0.6)
    with pytest.raises(TypeError):
        parent.inset(child, rect=rect, source_window=((0.0, 1.0), (0.0, 1.0)))
    parent.inset(
        child,
        rect=rect,
        connectors=True,
        source_window=AxisWindow2D(x=(0.0, 1.0), y=(0.0, 1.0)),
    )
    report = parent.render().layout_report()
    assert report.rect(RectRef.panel(PanelPath.root().inset(0))).width > 0
    assert any(batch.role == PaintRole.ANNOTATION for batch in report.paint_order)
    with pytest.raises(DataError):
        report.rect(RectRef.panel(PanelPath.root().inset(1)))
