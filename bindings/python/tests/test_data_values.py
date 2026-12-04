from datetime import date, datetime, timedelta, timezone
import math

import pytest

from lichtung_plot import Color, DataError, Text, point_interval
from lichtung_plot.data import (
    ArrayElementType, BindingSelectorKind, DataRole, DateValues, Duration, DurationUnit, DurationValues,
    NdArray, TimeValues,
)


def test_native_arrays_keep_shape_and_original_slots():
    values = [-0., None, float("nan"), float("inf"), 5., 6.]
    array = NdArray((2, 3), values, element=ArrayElementType.F64)
    values[0] = 9.
    assert array.shape == (2, 3)
    assert array.array_type.element is ArrayElementType.F64
    assert array.array_type.rank == 2
    assert math.copysign(1., array[0, 0]) == -1.
    assert array[0, 1] is None and not array.is_valid((0, 1))
    assert array.is_valid(index=(0, 0))
    assert math.isnan(array[0, 2]) and array.is_valid((0, 2))
    assert array[1, 0] == float("inf") and array.is_valid((1, 0))
    assert array[-1, -1] == 6.
    assert tuple(array)[-2:] == (5., 6.)
    with pytest.raises(IndexError):
        array[1, 0, 0]
    with pytest.raises(TypeError):
        array[True, 0]
    with pytest.raises(ValueError):
        NdArray((3, 3), [1.], element=ArrayElementType.F64)
    with pytest.raises(TypeError):
        NdArray((2, 3), [False] * 6, element=ArrayElementType.F64)
    huge = 2**180 + 1
    exact = NdArray((1, 2), [huge, None], element=ArrayElementType.INTEGER)
    assert tuple(exact) == (huge, None)
    keys = NdArray((1, 2), [("sample", huge), False], element=ArrayElementType.RAW_KEY)
    assert tuple(keys) == (("sample", huge), False)
    color = Color(1, 2, 3, alpha=0.5)
    colors = NdArray((1,), [color], element=ArrayElementType.COLOR)
    assert colors[0,].alpha == 0.5
    text = NdArray((1, 2), [Text("001"), None], element=ArrayElementType.TEXT)
    assert isinstance(text[0, 0], Text)
    assert text[0, 1] is None


def test_exact_temporal_columns_and_arrays():
    days = DateValues("day", [date(2000, 2, 29), None, date(2026, 12, 4)])
    assert tuple(days) == (date(2000, 2, 29), None, date(2026, 12, 4))
    times = TimeValues("instant", [datetime(1969, 12, 31, 23, 59, 59, 999999, timezone.utc), None])
    assert times[0].unix_ns == -1000
    assert times[0].offset_seconds == 0
    assert not times.is_valid(1)
    assert times.is_valid(index=0)
    values = point_interval(category=["a"], estimate=[1.], lower=[0.], upper=[2.]).data(DataRole.ESTIMATE).value
    assert values.is_valid(index=0)
    elapsed = DurationValues("elapsed", [-17, None, timedelta(microseconds=4)], unit=DurationUnit.MICROSECOND)
    assert elapsed.unit is DurationUnit.MICROSECOND
    assert elapsed[0].nanoseconds == -17000
    assert elapsed[-1].nanoseconds == 4000
    with pytest.raises(TypeError):
        TimeValues("local", [datetime(2026, 1, 1)])
    with pytest.raises(TypeError):
        DurationValues("bool", [True], unit=DurationUnit.NANOSECOND)
    pd = pytest.importorskip("pandas")
    instant = pd.Timestamp(-1, unit="ns", tz="UTC")
    original = TimeValues("ns", [instant])
    assert original[0].unix_ns == -1
    grid = NdArray((1, 2), [instant, None], element=ArrayElementType.INSTANT)
    assert grid[0, 0].unix_ns == -1 and not grid.is_valid((0, 1))
    durations = NdArray((1, 1), [Duration(-17)], element=ArrayElementType.DURATION)
    assert durations[0, 0].nanoseconds == -17
    assert tuple(DateValues("boundary", [date.min, date.max])) == (date.min, date.max)
    boundary = TimeValues("instant", [datetime.min.replace(tzinfo=timezone.utc),
                                      datetime.max.replace(tzinfo=timezone.utc)])
    assert boundary[0].unix_ns == -62135596800000000000
    assert boundary[1].unix_ns == 253402300799999999000


def test_original_validity_and_signed_selection_across_providers():
    import lichtung_plot as lp
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    series = pd.Series(pd.arrays.FloatingArray(
        np.array([float("nan"), -0., 1.]), np.array([False, False, True]),
    ))
    values = lp.scatter(x=[0., 1., 2.], y=series).data(DataRole.Y)
    assert math.isnan(values[0]) and values.is_valid(0)
    assert math.copysign(1., values[1]) == -1. and values.is_valid(1)
    assert values[2] is None and not values.is_valid(2)

    for missing in (float("nan"), pd.NA, pd.NaT):
        table = pd.DataFrame([[1., 2.], [3., 4.]],
                             columns=pd.Index([missing, "actual"], dtype="object"))
        plot = lp.line(table, y=lp.cols[:], by_row_position=True)
        keys = list(plot.data(DataRole.GROUP))
        assert isinstance(keys[0], lp.data.UnavailableKey) and keys[0] == keys[2]
        assert keys[1] == keys[3] == "actual"
        assert plot.data(DataRole.Y).info.selector.slice == slice(None, None, 1)

    data = [[1., 2., 3.], [4., 5., 6.]]
    for table, expected in (
        (np.array(data), [2, 1, 0]),
        (pd.DataFrame(data, columns=["a", "b", "c"]), ["c", "b", "a"]),
        (pl.DataFrame({"a": [1., 4.], "b": [2., 5.], "c": [3., 6.]}), ["c", "b", "a"]),
    ):
        plot = lp.line(table, y=lp.cols[::-1], by_row_position=True)
        assert list(plot.data(DataRole.GROUP)) == expected * 2
        assert plot.data(DataRole.Y).info.selector.slice == slice(None, None, -1)


def test_estimate_status_owns_original_mapping_and_capture():
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    for constructor in (pd.DataFrame, pl.DataFrame):
        table = constructor({
            "sample": ["A", "B"],
            "estimate": [1., None],
            "lower": [0., None],
            "upper": [2., None],
            "available": [True, False],
            "status": ["yes", "unknown"],
        })
        if constructor is pd.DataFrame:
            table = table.astype({name: "Float64" for name in ("estimate", "lower", "upper")})
        plot = point_interval(
            table, category="sample", estimate="estimate", lower="lower", upper="upper",
        )
        assert plot.get_estimate_status() is None
        plot.estimate_status_boolean("available")
        original = plot.get_estimate_status()
        assert original.statuses == ("estimated", "not_estimable")
        assert tuple(original.get_boolean()) == (True, False)
        assert original.get_categorical() is None
        assert original.source.selector.kind is BindingSelectorKind.KEY
        assert original.source.selected_keys == ("available",)
        replayed = plot.copy().estimate_status_boolean(original.get_boolean())
        assert replayed.get_estimate_status().source == original.source
        assert replayed.get_estimate_status().statuses == original.statuses
        replayed.preflight()
        mapping = [("unused", "estimated"), ("unknown", "not_estimable"), ("yes", "estimated")]
        plot.estimate_status_categorical("status", mapping)
        declaration = plot.get_estimate_status()
        values, actual_mapping = declaration.get_categorical()
        assert tuple(values) == ("yes", "unknown")
        assert actual_mapping == tuple(mapping)
        mapping.reverse()
        assert declaration.get_categorical()[1] == actual_mapping
        assert declaration.source.reference.same_source(original.source.reference)
        assert declaration.source.reference != original.source.reference
        assert declaration.source.selected_indices == (5,)
        with pytest.raises(DataError, match="unmapped category"):
            plot.estimate_status_categorical("status", [("yes", "estimated")])
        assert plot.get_estimate_status().source == declaration.source
        plot.estimate_status(["estimated", "not_estimable"])
        assert plot.get_estimate_status().get_categorical() is None
        assert plot.get_estimate_status().source.selector is None
        assert original.statuses == declaration.statuses
