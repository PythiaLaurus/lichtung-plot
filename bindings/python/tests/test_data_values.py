from datetime import date, datetime, timedelta, timezone
import math

import pytest

from lichtung_plot import DataError, point_interval
from lichtung_plot.data import (
    ArrayElementType, DataRole, DateValues, DurationUnit, DurationValues,
    NdArray, TimeValues,
)


def test_native_arrays_keep_shape_and_original_slots():
    array = NdArray((2, 3), [-0., None, 3., float("nan"), 5., 6.], element=ArrayElementType.F64)
    assert math.copysign(1., array[0, 0]) == -1.
    assert array[0, 1] is None and not array.is_valid((0, 1))
    assert math.isnan(array[1, 0]) and array.is_valid(index=(1, 0))
    assert array[-1, -1] == 6.
    with pytest.raises(IndexError):
        array[1, 0, 0]
    with pytest.raises(TypeError):
        array[True, 0]
    with pytest.raises(TypeError):
        NdArray((2, 3), [False] * 6, element=ArrayElementType.F64)
    huge = 2**180 + 1
    exact = NdArray((1, 2), [huge, None], element=ArrayElementType.INTEGER)
    assert tuple(exact) == (huge, None)
    keys = NdArray((1, 2), [("sample", huge), False], element=ArrayElementType.RAW_KEY)
    assert tuple(keys) == (("sample", huge), False)


def test_exact_temporal_columns_and_arrays():
    days = DateValues("day", [date.min, None, date.max])
    assert tuple(days) == (date.min, None, date.max)
    boundary = TimeValues("instant", [datetime.min.replace(tzinfo=timezone.utc),
                                      datetime.max.replace(tzinfo=timezone.utc)])
    assert boundary.is_valid(index=0) and boundary[0].unix_ns == -62135596800000000000
    assert boundary[1].unix_ns == 253402300799999999000
    elapsed = DurationValues("elapsed", [-17, None, timedelta(microseconds=4)], unit=DurationUnit.MICROSECOND)
    assert elapsed.unit is DurationUnit.MICROSECOND
    assert elapsed[0].nanoseconds == -17000
    assert elapsed[-1].nanoseconds == 4000
    with pytest.raises(TypeError):
        DurationValues("bool", [True], unit=DurationUnit.NANOSECOND)
    pd = pytest.importorskip("pandas")
    instant = pd.Timestamp(-1, unit="ns", tz="UTC")
    grid = NdArray((1, 2), [instant, None], element=ArrayElementType.INSTANT)
    assert grid[0, 0].unix_ns == -1 and not grid.is_valid((0, 1))


def test_extended_years_survive_python_values_coordinates_and_recipe_keys(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.coordinates import DataCoordinate
    from lichtung_plot.data import Date, LocalTimestamp
    from lichtung_plot.recipe import Recipe

    days = DateValues.ymd("day", [(y, 1, 1) for y in (-2**31, -1, 0, 1, 9999, 10000, 2**31 - 1)])
    assert [type(d) for d in days] == [Date, Date, Date, date, date, Date, Date]
    assert [d.isoformat() for d in days] == [
        "-2147483648-01-01", "-0001-01-01", "0000-01-01", "0001-01-01",
        "9999-01-01", "10000-01-01", "2147483647-01-01",
    ]
    assert DateValues("day", list(days)) == days
    assert {Date.fromisoformat(str(d)): i for i, d in enumerate(days)} == dict(zip(days, range(7)))
    key = days[5]
    assert (key.year, key.month, key.day) == (10000, 1, 1)
    with pytest.raises(AttributeError):
        key.year = 1
    with pytest.raises(lp.DataError):
        Date(10001, 2, 29)
    assert LocalTimestamp(key, 12).date == key
    assert lp.table(rows=[[key]]).cell(0, 0).value == key
    assert DataCoordinate.date(key).value == key
    path = tmp_path / "extended.toml"
    plot = lp.scatter(x=[date.max, key], y=[1., 2.]).x_limits(date.max, key)
    recipe = plot.get_recipe().set_selector("plot.input.xy.x", key=key)
    recipe.write(path)
    read = Recipe.read(path)
    assert read.bindings()[0].requirements[0].selector.key == key
    replacement = {str(key): [1, 2], (10000, 1, 1): [3, 4], key: [date.max, key]}
    rebuilt = read.build({"x": replacement, "y": [1., 2.]})
    assert tuple(rebuilt.data(DataRole.X).axis().get_date()) == (date.max, key)


def test_original_validity_and_signed_selection_across_providers():
    import lichtung_plot as lp
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    series = pd.Series(pd.arrays.FloatingArray(
        np.array([float("nan"), -0., 1.]), np.array([False, False, True]),
    ))
    values = lp.scatter(x=[0., 1., 2.], y=series).data(DataRole.Y)
    assert math.isnan(values[0]) and values.is_valid(0)
    assert math.copysign(1., values[1]) == -1. and values.is_valid(1)
    assert values[2] is None and not values.is_valid(2)

    # The mask must follow the same reverse selection as the NumPy payload.
    table = np.ma.array([[1., 2., np.nan], [4., 5., 6.]],
                        mask=[[True, False, False], [False, False, False]])
    plot = lp.line(table, y=lp.cols[::-1], by_row_position=True)
    y = plot.data(DataRole.Y)
    assert y.info.selector.slice == slice(None, None, -1)
    assert list(plot.data(DataRole.GROUP)) == [2, 1, 0] * 2
    assert math.isnan(y[0]) and y.is_valid(0)
    assert y[2] is None and not y.is_valid(2)
    assert list(y)[3:] == [6., 5., 4.]

    frame = pd.DataFrame([[1., 2.], [3., 4.]], columns=pd.Index([pd.NA, "actual"], dtype="object"))
    plot = lp.line(frame, y=lp.cols[:], by_row_position=True)
    keys = plot.data(DataRole.GROUP)
    assert isinstance(keys[0], lp.data.UnavailableKey) and keys[0] == keys[2]


def test_estimate_status_owns_original_mapping_and_capture():
    pl = pytest.importorskip("polars")
    table = pl.DataFrame({
        "sample": ["A", "B"], "estimate": [1., None],
        "lower": [0., None], "upper": [2., None],
        "available": [True, False], "status": ["yes", "unknown"],
    })
    plot = point_interval(table, category="sample", estimate="estimate", lower="lower", upper="upper")
    original = plot.copy().estimate_status_boolean("available").get_estimate_status()
    assert original.source.selected_keys == ("available",)
    plot.estimate_status_boolean(original.get_boolean())
    replayed = plot.get_estimate_status()
    assert replayed.source == original.source
    assert replayed.statuses == ("estimated", "not_estimable")

    mapping = [("unused", "estimated"), ("unknown", "not_estimable"), ("yes", "estimated")]
    plot.estimate_status_categorical("status", mapping)
    declaration = plot.get_estimate_status()
    values, actual_mapping = declaration.get_categorical()
    assert tuple(values) == ("yes", "unknown")
    assert actual_mapping == tuple(mapping)
    assert declaration.source.selected_keys == ("status",)
    assert declaration.source.reference.same_source(original.source.reference)
    assert declaration.source.reference != original.source.reference
    with pytest.raises(DataError, match="unmapped category"):
        plot.estimate_status_categorical("status", [("yes", "estimated")])
    assert plot.get_estimate_status().source == declaration.source
