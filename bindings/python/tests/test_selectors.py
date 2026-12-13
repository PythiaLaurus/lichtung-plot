"""Real selector descriptions and public data bindings."""

import pytest

from lichtung_plot import DataError, col, cols, heatmap, scatter
from lichtung_plot.data import DataRole
from lichtung_plot.plots import Scatter


def test_partial_date_interval_and_multiindex_queries_fail_even_if_unique():
    pd = pytest.importorskip("pandas")
    date = pd.DataFrame([[0], [1]], columns=pd.DatetimeIndex(["2024-04-03"]))
    interval = pd.Interval(0, 2)
    intervals = pd.DataFrame([[0], [1]], columns=pd.IntervalIndex([interval]))
    multi = pd.DataFrame([[0], [1]], columns=pd.MultiIndex.from_tuples([("a", "b")]))
    for frame, query in ((date, "2024"), (date, "2024-04-03"),
                         (intervals, 1), (multi, "a"), (multi, ("a",))):
        with pytest.raises((KeyError, DataError)):
            scatter(frame, x=col[query], y=[2, 3])
    assert isinstance(scatter(date, x=col[pd.Timestamp("2024-04-03")], y=[2, 3]), Scatter)
    assert isinstance(scatter(intervals, x=col[interval], y=[2, 3]), Scatter)
    assert isinstance(scatter(multi, x=col[("a", "b")], y=[2, 3]), Scatter)


def test_heatmap_cell_highlights_and_row_metadata_use_one_binding():
    pd = pytest.importorskip("pandas")
    source = pd.DataFrame({
        "a": [1., 4.], "b": [2., 5.], "c": [3., 6.],
        "display": ["Top", "Bottom"],
    })
    chart = heatmap(source, grid=cols["a", "b", "c"]).size(800, 600)
    assert chart.y_labels(col["display"]) is chart
    assert chart.highlight_cells([[True, False, False], [False, True, False]]) is chart

    original = chart.data(DataRole.HIGHLIGHT_CELLS)
    assert list(original.boolean()) == [True, False, False, False, True, False]
    replayed = chart.copy().highlight_cells(original.boolean())
    assert replayed.data(DataRole.HIGHLIGHT_CELLS).info.source == original.info.source
    assert list(replayed.data(DataRole.HIGHLIGHT_CELLS).boolean()) == list(original.boolean())
    with pytest.raises(DataError):
        chart.highlight_cells([[True, False], [False, True], [True, False]])
    assert chart.data(DataRole.HIGHLIGHT_CELLS).info.reference == original.info.reference

    selected = chart.encode("svg", preserve_text=True).decode()
    assert ">Top</text>" in selected and ">Bottom</text>" in selected
    chart.y_labels(["Top", "Bottom"]).highlight_cells([True, False, False, False, True, False])
    assert chart.encode("svg", preserve_text=True).decode() == selected


def test_heatmap_raw_row_labels_retain_captured_display_only():
    pd = pytest.importorskip("pandas")
    import lichtung_plot as lp

    class ForeignKey:
        def __str__(self):
            return "Foreign field"

    first, second = 2**60 + 1, ForeignKey()
    frame = pd.DataFrame([[1., 2.]], columns=pd.Index([first, second], dtype="object"))
    keys = lp.line(frame, by_row_position=True, y=lp.cols[first, second]).data(DataRole.HUE).value
    chart = heatmap(grid=[[1., 2.], [3., 4.]]).size(900, 600)
    original = chart.data(DataRole.Y)
    chart.y_labels(keys)
    assert list(chart.data(DataRole.Y)) == list(original) == [0, 0, 1, 1]
    assert chart.data(DataRole.Y).info.reference == original.info.reference
    svg = chart.encode("svg", preserve_text=True).decode()
    assert f">{first}</text>" in svg
    assert ">Foreign field</text>" in svg
    assert "__lichtung_python_key_" not in svg
