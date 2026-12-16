"""Binding-specific track declaration values, readback, copy isolation and errors."""

import pytest

from lichtung_plot import Canvas, DataError
from lichtung_plot.layout import PositionComponent, TrackSize


def test_track_size_factories_validate_and_are_immutable() -> None:
    natural = TrackSize.natural()
    fixed = TrackSize.fixed(80)
    weighted = TrackSize.weight(1.5)
    bounded = TrackSize.minmax(20, 80)
    assert all(isinstance(value, TrackSize) for value in (natural, fixed, weighted, bounded))
    assert TrackSize.fixed(80.0) == fixed
    assert TrackSize.fixed(80) != TrackSize.fixed(81)
    assert TrackSize.natural() == natural
    assert TrackSize.weight(1.5) == weighted
    assert TrackSize.minmax(20, 80) == bounded
    with pytest.raises(AttributeError):
        fixed.value = 90  # type: ignore[attr-defined]

    for build in (
        lambda: TrackSize.fixed(-1),
        lambda: TrackSize.fixed(float("nan")),
        lambda: TrackSize.fixed(float("inf")),
        lambda: TrackSize.weight(0),
        lambda: TrackSize.weight(-1),
        lambda: TrackSize.weight(float("nan")),
        lambda: TrackSize.minmax(-1, 10),
        lambda: TrackSize.minmax(30, 2),
        lambda: TrackSize.minmax(float("nan"), 10),
    ):
        with pytest.raises(ValueError):
            build()
    for build in (
        lambda: TrackSize.fixed(True),
        lambda: TrackSize.weight("1"),
        lambda: TrackSize.minmax(True, 2),
    ):
        with pytest.raises(TypeError):
            build()


def test_canvas_track_declarations_readback_copy_and_atomic_errors() -> None:
    canvas = Canvas.grid(2, 2)
    fixed = TrackSize.fixed(80)
    weighted = TrackSize.weight(2)
    assert canvas.get_column_track(0) is None
    assert canvas.get_row_track(0) is None
    assert canvas.column_track(0, fixed) is canvas
    assert canvas.row_track(1, weighted) is canvas
    assert canvas.get_column_track(0) == fixed
    assert canvas.get_column_track(1) is None
    assert canvas.get_row_track(1) == weighted
    assert canvas.get_row_track(0) is None

    branch = canvas.copy()
    assert branch is not canvas
    assert branch.get_column_track(0) == fixed
    assert branch.clear_column_track(0) is branch
    assert branch.get_column_track(0) is None
    assert canvas.get_column_track(0) == fixed
    assert branch.row_track(0, TrackSize.natural()) is branch
    assert canvas.get_row_track(0) is None
    assert branch.copy().get_row_track(0) == TrackSize.natural()
    assert canvas.clear_row_track(1) is canvas
    assert canvas.get_row_track(1) is None
    assert branch.get_row_track(1) == weighted

    with pytest.raises(DataError, match="out of bounds"):
        canvas.column_track(2, fixed)
    with pytest.raises(DataError, match="out of bounds"):
        canvas.clear_row_track(2)
    with pytest.raises(TypeError):
        canvas.column_track(0, 80)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        canvas.row_track(True, fixed)
    assert canvas.get_column_track(0) == fixed
    with pytest.raises(DataError):
        Canvas.free().column_track(0, fixed)

    split = Canvas.split(x_cuts=[PositionComponent.fraction(0.5)])
    with pytest.raises(DataError, match="x_cuts"):
        split.column_track(0, fixed)
    assert split.get_column_track(0) is None

    class ReentrantIndex:
        def __index__(self) -> int:
            assert canvas.row_track(0, TrackSize.natural()) is canvas
            return 1

    assert canvas.column_track(ReentrantIndex(), fixed) is canvas
    assert canvas.get_column_track(1) == fixed
    assert canvas.get_row_track(0) == TrackSize.natural()
