"""Real selector descriptions and public data bindings."""

import xml.etree.ElementTree as ET
import pytest

from lichtung_plot import DataError, col, cols, heatmap, scatter
from lichtung_plot.plots import Heatmap, Scatter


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


def test_heatmap_cell_highlights_and_row_metadata_use_one_binding(tmp_path):
    pd = pytest.importorskip("pandas")
    source = pd.DataFrame({
        "a": [1., 4.], "b": [2., 5.], "c": [3., 6.],
        "display": ["Top", "Bottom"],
    })
    chart = heatmap(source, grid=cols["a", "b", "c"]).size(800, 600)
    assert chart.y_labels(col["display"]) is chart
    assert chart.highlight_cells([[True, False, False], [False, True, False]]) is chart
    assert not hasattr(Heatmap, "row_labels")
    assert not hasattr(Heatmap, "heatmap_highlight")
    assert not hasattr(Heatmap, "heatmap_highlight_cells")

    def render(owner, name):
        path = tmp_path / name
        owner.svg(path, preserve_text=True)
        svg = path.with_suffix(".svg").read_text()
        root = ET.fromstring(svg)
        ns = "{http://www.w3.org/2000/svg}"
        cells = [
            node for group in root.iter(ns + "g") if group.get("clip-path")
            for node in group.iter(ns + "polygon")
        ]
        assert len(cells) == 6
        assert sum(float(cell.get("stroke-width", "0")) == 2.5 for cell in cells) == 2
        assert ">Top</text>" in svg and ">Bottom</text>" in svg
        return svg

    selected = render(chart, "selected")
    from lichtung_plot.data import DataRole
    original = chart.data(DataRole.HIGHLIGHT_CELLS)
    replayed = chart.copy().highlight_cells(original.boolean())
    assert replayed.data(DataRole.HIGHLIGHT_CELLS).info.source == original.info.source
    assert render(replayed, "native-highlight") == selected
    with pytest.raises(DataError):
        chart.highlight_cells([[True, False], [False, True], [True, False]])
    assert render(chart, "failed-update") == selected
    chart.y_labels(["Top", "Bottom"]).highlight_cells([True, False, False, False, True, False])
    assert render(chart, "flat") == selected

    records = heatmap(
        x=["a", "b", "c"] * 2, y=["Top"] * 3 + ["Bottom"] * 3,
        fill=[1., 2., 3., 4., 5., 6.],
    ).size(800, 600).highlight_cells([True, False, False, False, True, False])
    render(records, "record-cells")


def test_heatmap_raw_row_labels_retain_captured_display_only(tmp_path):
    pd = pytest.importorskip("pandas")
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole as R

    class ForeignKey:
        def __str__(self):
            return "Foreign field"

    first, second = 2**60 + 1, ForeignKey()
    frame = pd.DataFrame([[1., 2.]], columns=pd.Index([first, second], dtype="object"))
    keys = lp.line(frame, by_row_position=True, y=lp.cols[first, second]).data(R.HUE).value
    chart = heatmap(grid=[[1., 2.], [3., 4.]]).size(900, 600)
    original = chart.data(R.Y)
    chart.y_labels(keys)
    assert list(chart.data(R.Y)) == list(original) == [0, 0, 1, 1]
    assert chart.data(R.Y).info.reference == original.info.reference
    path = tmp_path / "raw-row-labels"
    chart.svg(path, preserve_text=True)
    svg = path.with_suffix(".svg").read_text()
    assert f">{first}</text>" in svg
    assert ">Foreign field</text>" in svg
    assert "__lichtung_python_key_" not in svg
