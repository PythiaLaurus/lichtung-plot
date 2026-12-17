"""Python input capture, original field identities and reentrant edits."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, DataError, col, cols, scatter
from lichtung_plot.data import DataRole


def test_core_native_and_later_foreign_roles_keep_delayed_alignment():
    np = pytest.importorskip("numpy")
    native = scatter(x=[0, 1, 2], y=(2, 3))
    with pytest.raises(DataError, match="y"):
        native.preflight()
    core = scatter(x=[0, 1, 2], y=[2, 3, 1]).hue(np.array(["a"], dtype="U1"))
    with pytest.raises(DataError, match="hue"):
        core.preflight()
    # ND binds y before even resolving the invalid x position.
    with pytest.raises(TypeError, match="y"):
        scatter(np.ones((2, 2), dtype=bool), x=99, y=1)
    # Adapter alignment precedes optional hue; P1's hue extraction precedes
    # native construction and its alignment remains delayed.
    with pytest.raises(DataError, match="y"):
        scatter(x=np.array([0, 1]), y=np.array([2]), hue=object())
    with pytest.raises(TypeError):
        scatter(x=[0, 1], y=[2], hue=object())


def test_numpy_final_carrier_and_bitmap_shape_drift_are_rejected(monkeypatch):
    np = pytest.importorskip("numpy")
    calls = []
    swapped = np.dtype("i8").newbyteorder("S")
    base = np.array([[2, 3], [4, 1]], dtype=swapped)

    class ReshapeCarrier(np.ndarray):
        def astype(self, *args, **kwargs):
            calls.append("payload")
            return super().astype(*args, **kwargs).view(np.ndarray).reshape(4, 1)

    with pytest.raises(DataError, match="shape"):
        scatter(x=[0, 5], y=base.view(ReshapeCarrier))
    assert calls == ["payload"]

    mask = np.zeros((2, 2), dtype=bool)
    masked = np.ma.array(base, mask=False)

    class ChangeBitmap(np.ndarray):
        def astype(self, *args, **kwargs):
            calls.append("bitmap")
            mask.shape = (4, 1)
            return super().astype(*args, **kwargs).view(np.ndarray)

    carrier = base.view(ChangeBitmap)
    monkeypatch.setattr(np.ma, "getdata", lambda value, **kwargs: carrier)
    monkeypatch.setattr(np.ma, "getmaskarray", lambda value: mask)
    with pytest.raises(DataError, match="shape"):
        scatter(x=[0, 5], y=masked)
    assert calls == ["payload", "bitmap"]


def test_explicit_wide_and_row_position_keep_shapes_and_actual_x():
    np = pytest.importorskip("numpy")
    table = np.array([[0, 2, 5], [5, 3, 6], [20, 1, 4]], dtype=np.int64)
    calls = []

    class ChangeAfterY:
        def __index__(self):
            calls.append("x")
            table[:, 1:] = 999
            return 0

    actual = scatter(table, x=col[ChangeAfterY()], y=cols[2, 1]).hue(["a", "a", "b"])
    assert calls == ["x"]
    assert list(actual.data(DataRole.X)) == [0., 0., 5., 5., 20., 20.]
    assert list(actual.data(DataRole.Y)) == [5., 2., 6., 3., 4., 1.]
    assert list(actual.data(DataRole.HUE)) == ["a", "a", "a", "a", "b", "b"]
    indexed = scatter(table, y=cols[1:], by_row_position=True)
    assert list(indexed.data(DataRole.X)) == [0., 0., 1., 1., 2., 2.]
    assert list(indexed.data(DataRole.Y)) == [999.] * 6
    with pytest.raises(TypeError):
        scatter(table, y=col[1], by_row_position=True)


def test_ids_keep_expanded_cell_shape_and_do_not_repeat_rows():
    np = pytest.importorskip("numpy")
    table = np.array([[0, 2, 5, 100, 101], [5, 3, 6, 200, 201]], dtype=np.uint64)
    plot = scatter(table, x=0, y=cols[1, 2])
    with pytest.raises(DataError, match="per-cell"):
        plot.source_rows(col[3])
    with pytest.raises(DataError, match="cell shape"):
        plot.source_rows(np.array([[100, 101, 200, 201]], dtype=np.uint64))
    with pytest.raises(TypeError):
        plot.source_rows(np.array([[True, False], [False, True]]))
    plot.source_rows(cols[4, 3])
    assert plot.data(DataRole.Y).source_rows == (101, 100, 201, 200)


def test_source_key_gc_edges_copy_and_canvas_capture():
    pd = pytest.importorskip("pandas")

    class Key:
        plot = None

        def __hash__(self):
            return 991

        def __str__(self):
            return "time"

    key = Key()
    frame = pd.DataFrame([[0, 2], [1, 3]], columns=[key, "value"])
    plot = scatter(frame, x=col[key], y="value")
    branch = plot.copy()
    # Remove the foreign object-Index's hidden edge to isolate binding-owner GC.
    frame.columns = ["renamed", "value"]
    key.plot = plot
    frame.attrs["plot"] = plot
    canvas = Canvas.grid(1, 1).panel(0, 0, plot)
    references = weakref.ref(key), weakref.ref(frame), weakref.ref(plot)
    del key, frame, plot
    gc.collect()
    assert all(reference() is not None for reference in references)
    del branch
    gc.collect()
    assert all(reference() is None for reference in references)
    assert list(canvas.data(DataRole.Y)) == [2., 3.]


def test_schema_reentry_rechecks_earlier_bound_keys():
    pd = pytest.importorskip("pandas")
    from decimal import Decimal
    from fractions import Fraction
    from lichtung_plot import regression

    class Key:
        frame = None
        replacement = None
        armed = False

        def __hash__(self):
            return 991

        def __str__(self):
            if self.armed:
                self.armed = False
                self.frame.columns = pd.Index([self.replacement, self], dtype="object")
            return "response"

    # Regression binds x first. Capturing the later y display name triggers
    # a canonically equal schema change to the already-captured original x.
    for original, replacement in (
        (Decimal(17), Decimal("17.0")),
        (("field", Decimal(17)), ("field", Fraction(17, 1))),
    ):
        key = Key()
        columns = pd.Index([original, key], dtype="object")
        assert columns.equals(pd.Index([replacement, key], dtype="object"))
        frame = pd.DataFrame([[1., 2.], [3., 4.]], columns=columns)
        key.frame, key.replacement, key.armed = frame, replacement, True
        with pytest.raises(DataError, match="bound column identity changed"):
            regression(frame, x=col[original], y=col[key])

    # Pandas may allocate a fresh scalar for a legitimate selected key. The
    # same missing-float slot must still be selectable.
    frame = pd.DataFrame([[1., 2.], [3., 4.]], columns=[17., float("nan")])
    x, y = frame.columns.to_list()
    assert list(scatter(frame, x=col[x], y=col[y]).data(DataRole.Y)) == [2., 4.]


def test_constructor_channels_share_the_pinned_data_capture():
    pd = pytest.importorskip("pandas")
    import lichtung_plot as lp

    frame = pd.DataFrame({
        "x": [1., 2., 3.], "y": [4., 5., 6.],
        "h": ["H", "H", "H"], "g": ["A", "A", "B"],
    })
    plot = lp.density(frame, value="y", hue="h", group="g")
    original = plot.data(DataRole.VALUE).info.source
    assert plot.data(DataRole.HUE).info.source == plot.data(DataRole.GROUP).info.source == original
    plot.hue("h")
    rebound = plot.data(DataRole.HUE).info.source
    assert rebound != original and rebound.same_source(original)
    assert plot.data(DataRole.GROUP).info.source == original

    class Key:
        armed = False

        def __hash__(self):
            return 712

        def __str__(self):
            if self.armed:
                self.armed = False
                frame.columns = pd.Index([17.0, self], dtype="object")
            return "hue"

    key = Key()
    frame = pd.DataFrame([[1., "A"], [2., "B"]], columns=pd.Index([17, key], dtype="object"))
    key.armed = True
    with pytest.raises(DataError, match="bound column identity changed"):
        lp.density(frame, value=col[17], hue=col[key])


def test_independent_histogram_kde_rechecks_earlier_selected_columns():
    pd = pytest.importorskip("pandas")
    import lichtung_plot as lp

    auxiliary = pd.DataFrame([[0.], [1.], [2.]], columns=pd.Index([17], dtype="object"))

    class ReentrantSeries(pd.Series):
        def to_numpy(self, *args, **kwargs):
            auxiliary.columns = pd.Index([17.0], dtype="object")
            return super().to_numpy(*args, **kwargs)

    plot = lp.histogram(samples=[0., 1., 2.]).stat("density")
    with pytest.raises(DataError, match="bound column identity changed"):
        plot.composite_precomputed_kde_from_data(
            auxiliary, x=col[17], y=ReentrantSeries([.25, .5, .25]),
        )
    assert plot.stat_result().geometry.get_kde() is None


def test_matrix_corner_reactivates_the_same_original_field_after_rebind():
    from lichtung_plot import matrix

    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({7: [1, 2, 3, 4], "v": [1, 2, 2, 4], "7": [4, 1, 2, 7],
                          "batch": ["A", "B", "B", "A"]})
    plot = matrix(frame, x_vars=cols[7, "v"], y_vars=cols["v", "7"], hue="batch", corner=True)
    plot.column_labels(["Integer", "Measurement", "String"])
    rebound = plot.get_recipe().build({"data": frame.iloc[:, ::-1]})
    variables = rebound.data(DataRole.VARIABLES).value
    assert [v.key for v in variables.x_variables] == [7, "v"]
    assert [v.key for v in variables.y_variables] == ["v", "7"]
    rebound.preflight()
    # Only the previously hidden (v, v) needs a bandwidth for batch B.
    with pytest.raises(DataError, match='column "v" in hue "batch"="B".*constant'):
        rebound.corner(False).preflight()
    assert variables.is_corner
