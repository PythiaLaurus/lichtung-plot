"""Public constructor consumers, not a family-by-container transport matrix."""

import xml.etree.ElementTree as ET

import pytest

import lichtung_plot as lp

SVG = "{http://www.w3.org/2000/svg}"


def texts(path):
    return [
        "".join(node.itertext())
        for node in ET.parse(path.with_suffix(".svg")).getroot().iter(f"{SVG}text")
    ]


def test_line_path_without_group_preserves_source_order_and_grouped_routes_do_not_connect(tmp_path):
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    x = [0., 5., 1., 4., 0., 3.]
    y = [0., 5., 1., 4., 2., 3.]
    groups = ["A", "B", "A", "B", "A", "B"]

    def paths(owner, name):
        path = tmp_path / name
        owner.size(800, 500).svg(path, preserve_text=True)
        root = ET.parse(path.with_suffix(".svg")).getroot()
        return [
            [float(point.split(",")[0]) for point in node.get("points").split()]
            for node in root.iter(f"{SVG}polyline")
            if node.get("stroke-width") == "1.400390625"
        ], len(list(root.iter(f"{SVG}circle")))

    single = lp.line_path(x=[0., 1., 0.], y=[0., 1., 2.])
    assert isinstance(single, lp.plots.LinePath)
    assert not hasattr(single, "markers")
    assert not hasattr(single, "group")
    connected, marks = paths(single, "single")
    assert len(connected) == 1 and len(connected[0]) == 3
    assert connected[0][0] == connected[0][2] < connected[0][1]
    assert marks == 3
    assert paths(single.show_markers(False), "hidden")[1] == 0

    array = np.column_stack([x, y])
    frame = pd.DataFrame({"x": x, "y": y, "path": groups})
    polars = pl.DataFrame({"x": x, "y": y, "path": groups})
    for index, grouped in enumerate((
        lp.line_path(array, x=0, y=1, group=groups),
        lp.line_path(frame, x="x", y="y", group="path"),
        lp.line_path(polars, x="x", y="y", group="path"),
    )):
        connected, marks = paths(grouped, f"grouped-{index}")
        assert len(connected) == 2 and marks == 6
        first, second = connected
        assert len(first) == len(second) == 3
        assert first[0] < first[1] and first[1] > first[2]
        assert second[0] > second[1] > second[2]
    assert len(paths(lp.line_path(frame, x="x", y="y"), "table-single")[0]) == 1
    assert len(paths(lp.line_path(polars, x="x", y="y", group=None), "polars-single")[0]) == 1
    assert len(paths(lp.line_path(x=x, y=y, hue=groups), "neutral-hue")[0]) == 1
    with pytest.raises(lp.DataError, match="duplicate x"):
        lp.line(x=x, y=y).preflight()


def test_trajectory_axis_is_dtype_driven_and_ambiguity_is_not_fallback(tmp_path):
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    frame = pd.DataFrame({1: pd.Series([1.0, 2.0, 3.0], dtype="Float64")})
    numeric = lp.trajectory(frame, x=lp.col[1], y=[2, 1, 3], group=["g"] * 3).x_limits(0, 4)
    categorical = lp.trajectory(
        x=np.array(["30", "10", "20"]), y=[2, 1, 3], group=["g"] * 3,
    )
    canvas = lp.Canvas.grid(1, 2).size(2400, 1000).panel(
        0, 0, numeric.title("Typed numeric"),
    ).panel(0, 1, categorical.title("Numeric-looking categories"))
    canvas.svg(tmp_path / "typed-axes", preserve_text=True)
    assert [text for text in texts(tmp_path / "typed-axes") if text in {"30", "10", "20"}] == [
        "30", "10", "20",
    ]
    for x in ([], [None, None], [True, False], np.array([True, False])):
        with pytest.raises(TypeError):
            lp.trajectory(x=x, y=[1, 2], group=["g", "g"])
    with pytest.raises(TypeError):
        lp.trajectory(x=pl.Series("untyped", [None, None]), y=[1, 2], group=["g", "g"])
    with pytest.raises(TypeError):
        lp.trajectory(x=pd.Series([None, None], dtype=object), y=[1, 2], group=["g", "g"])
    # Type establishes the axis even when the native useful-data check will fail.
    lp.trajectory(x=np.array([], dtype=float), y=[], group=[])
    lp.trajectory(x=pd.Series([None, None], dtype="string"), y=[1, 2], group=["g", "g"])
