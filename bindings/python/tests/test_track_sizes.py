"""Binding-specific reentrant track readback and copy isolation."""

from lichtung_plot import Canvas
from lichtung_plot.layout import TrackSize


def test_track_readback_reentrancy_and_copy_isolation() -> None:
    page = Canvas.grid(2, 2).column_track(0, TrackSize.fixed(80))

    class Reenter:
        def __index__(self) -> int:
            assert page.row_track(0, TrackSize.natural()) is page
            return 0

    assert page.get_column_track(Reenter()) == TrackSize.fixed(80)
    assert page.get_row_track(0) == TrackSize.natural()

    branch = page.copy()
    assert branch.clear_column_track(0) is branch
    assert branch.row_track(1, TrackSize.weight(2)) is branch
    assert page.get_column_track(0) == TrackSize.fixed(80)
    assert page.get_row_track(1) is None
    assert branch.get_column_track(0) is None
    assert branch.get_row_track(1) == TrackSize.weight(2)
    aspect = TrackSize.aspect(0, 2.5)
    assert branch.column_track(1, aspect) is branch
    assert branch.get_column_track(1) == aspect
    assert page.get_column_track(1) is None
    assert branch.copy().get_row_track(1) == TrackSize.weight(2)
