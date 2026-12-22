"""Python-specific table scalar, conversion snapshot, reentry and callback contracts."""

from contextlib import ExitStack
from datetime import date, datetime, time, timedelta, timezone
from decimal import Decimal
import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot import DataError, NumericFormat, Theme
from lichtung_plot.formatting import NumericPrecision
from lichtung_plot.data import Duration
from lichtung_plot.layout import FacetCell
from lichtung_plot.plots import Cell, Table


def test_exact_python_scalars_and_no_implicit_conversion() -> None:
    huge = 2**200 + 3
    negative = -(2**180 + 1)
    nan = float("nan")
    t = lp.table(
        rows=[
            [True, 1, huge, nan, None, "", 0],
            [False, 0, negative, -0.0, None, "", 2**53 + 1],
        ]
    )
    assert isinstance(t, Table) and t.table_shape() == (2, 7)
    first = [t.cell(0, column).value for column in range(7)]
    second = [t.cell(1, column).value for column in range(7)]
    assert first[0] is True and second[0] is False
    assert first[1] == 1 and type(first[1]) is int
    assert first[2] == huge and type(first[2]) is int
    assert math.isnan(first[3])
    assert first[4] is None and second[4] is None
    assert first[5] == "" and type(first[5]) is str
    assert second[2] == negative and type(second[2]) is int
    assert second[6] == 2**53 + 1 and type(second[6]) is int
    svg = t.render().encode("svg", preserve_text=True)
    for expected in (
        b"true", b"false", str(huge).encode(), str(negative).encode(),
        str(2**53 + 1).encode(), b"NaN",
    ):
        assert expected in svg
    assert b"None" not in svg

    class Convertible:
        def __str__(self) -> str:
            raise AssertionError("implicit str conversion")

        def __float__(self) -> float:
            raise AssertionError("implicit float conversion")

        def __int__(self) -> int:
            raise AssertionError("implicit int conversion")

        def __index__(self) -> int:
            raise AssertionError("implicit index conversion")

    for invalid in (Convertible(),):
        with pytest.raises(TypeError):
            lp.table(rows=[[invalid]])
        with pytest.raises(TypeError):
            Cell(invalid)
        with pytest.raises(TypeError):
            t.set_cell_value(0, 1, invalid)
    assert t.cell(0, 1).value == 1



def test_extended_exact_scalar_bridge_roundtrips() -> None:
    from lichtung_plot.data import Duration, LocalTimestamp, Timestamp, TimeZone

    decimal_value = Decimal("-123456789012345678901234567890.01200")
    zero_scale = Decimal("0.000")
    day = date(2024, 2, 29)
    wall_time = time(12, 34, 56, 789012)
    local = datetime(2024, 2, 29, 12, 34, 56, 789012)
    aware = datetime(
        2024, 2, 29, 12, 34, 56, 789012,
        tzinfo=timezone(timedelta(hours=5, minutes=30)),
    )
    elapsed = timedelta(days=-1, seconds=3, microseconds=7)
    instant = Timestamp.from_unix(1700000000, 123)
    local_wrapper = LocalTimestamp(day, 1, 2, 3, 456789)
    duration = Duration(-1234567890123456789)
    t = Table.empty(2, 9)
    for column, value in enumerate([
        decimal_value, zero_scale, day, wall_time, local, aware, elapsed, instant, local_wrapper,
    ]):
        t.set_cell(0, column, value)
    t.set_cell(1, 0, duration)
    t.set_cell(1, 1, Cell.category(("A", 2**80)))
    assert t.cell(0, 0).value.as_tuple() == decimal_value.as_tuple()
    assert t.cell(0, 1).value.as_tuple() == zero_scale.as_tuple()
    assert t.cell(0, 2).value == day and type(t.cell(0, 2).value) is date
    assert t.cell(0, 3).value == wall_time and type(t.cell(0, 3).value) is time
    naive = t.cell(0, 4).value
    assert isinstance(naive, LocalTimestamp)
    assert (naive.date, naive.hour, naive.minute, naive.second, naive.nanos) == (
        day, 12, 34, 56, 789012000,
    )
    instant_value = t.cell(0, 5).value
    assert isinstance(instant_value, Timestamp)
    assert instant_value.offset_seconds == 19800
    assert instant_value.zone == TimeZone.fixed_offset(19800)
    assert t.cell(0, 6).value == Duration(-86_396_999_993_000)
    assert t.cell(0, 7).value == instant
    assert t.cell(0, 8).value == local_wrapper
    assert t.cell(1, 0).value == duration
    assert t.cell(1, 1).value == ("A", 2**80) and type(t.cell(1, 1).value) is tuple
    updated = t.cell(0, 0).with_value(Decimal("1.2300"))
    assert updated.value.as_tuple() == Decimal("1.2300").as_tuple()
    assert t.set_cell_value(0, 1, Decimal("-0.0500")) is t
    assert t.cell(0, 1).value.as_tuple() == Decimal("-0.0500").as_tuple()
    t.set_cell_value(0, 2, "replaced")
    assert t.cell(0, 2).value == "replaced" and type(t.cell(0, 2).value) is str
    with pytest.raises(ValueError):
        Cell(Decimal("NaN"))
    with pytest.raises(TypeError):
        Cell(time(1, 2, 3, tzinfo=timezone.utc))

def test_table_conversion_snapshots_reentry_and_exception_identity() -> None:
    t = Table.empty(2, 2).set_cell(0, 0, "old")

    class ReentrantIndex:
        def __index__(self) -> int:
            t.set_cell(0, 0, "inner")
            return 0

    with pytest.raises(RuntimeError, match="stale edit"):
        t.set_cell_value(ReentrantIndex(), 0, "outer")
    assert t.cell(0, 0).value == "inner"

    class ReadIndex:
        def __index__(self) -> int:
            t.set_cell(0, 0, "newer")
            return 0

    assert t.cell(ReadIndex(), 0).value == "inner"
    assert t.cell(0, 0).value == "newer"

    failure = LookupError("index conversion refused")

    class BrokenIndex:
        def __index__(self) -> int:
            raise failure

    with pytest.raises(LookupError) as caught:
        t.set_cell(BrokenIndex(), 0, "refused")
    assert caught.value is failure
    assert t.cell(0, 0).value == "newer"

    span_failure = TypeError("snapshot")

    class BrokenSpan:
        def __index__(self) -> int:
            raise span_failure

    with pytest.raises(TypeError) as caught_span:
        Cell("a", row_span=BrokenSpan())
    assert caught_span.value is span_failure

    paper, detail = Theme.nature(), Theme.science()
    contexts = ExitStack()

    class ReentrantDimension:
        def __index__(self) -> int:
            contexts.enter_context(Theme.context(detail))
            return 2

    with Theme.context(paper):
        with contexts:
            themed = Table.empty(ReentrantDimension(), 1)
            assert themed.get_default_theme() == paper


def test_table_numeric_format_exact_identity_and_clear() -> None:
    base = 2**53
    values = {0: base, 3: base + 1, 7: 10**45 + 5, 8: -base - 1}
    seen: list[tuple[int, int]] = []

    def emit(ctx):
        operand = ctx.value.operand
        identity = ctx.value.identity
        assert ctx.set.role == "table_values"
        assert ctx.set.purpose == "actual_set"
        assert ctx.set.owner.plot_kind == "table"
        assert ctx.set.owner.canvas_cell is None
        assert operand.kind == "integer" and type(operand.integer) is int
        assert operand.binary64 is operand.exponent is operand.index is None
        assert operand.anchor is operand.ratio is None
        assert identity.kind == "table_cell"
        assert identity.row_id is None
        assert identity.column_key == 1 and type(identity.column_key) is int
        assert operand.integer == values[identity.row_slot]
        raw = ctx.format_builtin()
        assert raw.replace("\u2212", "-") == f"{operand.integer:,d}"
        seen.append((identity.row_slot, operand.integer))
        return "[" + raw + "]"

    t = Table.empty(9, 2)
    t.set_cell(0, 0, 1)
    for row, value in [
        (0, values[0]), (1, True), (3, values[3]), (4, "note"),
        (5, float("nan")), (6, None), (7, values[7]), (8, values[8]),
    ]:
        t.set_cell(row, 1, value)
    fmt = NumericFormat(
        precision=NumericPrecision.fractional(0), grouping=True, value_function=emit,
    )
    assert t.table_value_format(1, fmt) is t
    out = t.render()
    assert seen == [(row, values[row]) for row in [0, 3, 7, 8]]
    assert f"[{values[3]:,d}]".encode() in out.encode("svg", preserve_text=True)

    seen.clear()
    assert t.numeric_format(None, target="table_value", owner=1) is t
    assert t.get_numeric_format(target="table_value", owner=1) is None
    cleared = t.render().encode("svg", preserve_text=True)
    assert seen == [] and str(values[3]).encode() in cleared

    assert t.table_value_format(0, NumericFormat()) is t
    assert t.get_numeric_format(target="table_value", owner=0) is not None
    assert t.numeric_format(None, target="table_value", owner=0) is t
    assert t.get_numeric_format(target="table_value", owner=0) is None
    column = NumericFormat.from_specifier(".1f")
    assert t.numeric_format(column, target="table_value", owner=0) is t
    readback = t.get_numeric_format(target="table_value", owner=0)
    assert readback is not None and readback.precision.digits == 1
    with pytest.raises(ValueError):
        t.numeric_format(fmt, target="table_value")
    with pytest.raises(ValueError):
        t.numeric_format(fmt, target="table_value", variable=1, owner=1)
    for bad in ("rain_mm", True, 2**100):
        with pytest.raises(DataError):
            t.table_value_format(bad, fmt)
    assert t.get_numeric_format(target="table_value", owner=0) is not None


def test_table_numeric_read_reentry_retains_native_snapshot_and_roots() -> None:
    t = lp.table(rows=[[7]])

    class Callback:
        def __call__(self, _context):
            return "original"

    callback = Callback()
    callback_ref = weakref.ref(callback)
    t.table_value_format(0, NumericFormat(value_function=callback))
    del callback

    class ClearingKey(int):
        def __int__(self) -> int:
            t.table_value_format(0, None)
            return 0

    prior = t.get_numeric_format(target="table_value", owner=ClearingKey(0))
    gc.collect()
    assert t.get_numeric_format(target="table_value", owner=0) is None
    assert callback_ref() is not None
    t.table_value_format(0, prior)
    assert b"original" in t.render_for_picking().output.encode("svg", preserve_text=True)

    failure = TypeError("owner key conversion refused")

    class BrokenKey(int):
        def __int__(self) -> int:
            raise failure

    with pytest.raises(TypeError) as caught:
        t.get_numeric_format(target="table_value", owner=BrokenKey(1))
    assert caught.value is failure


def test_table_callback_roots_follow_lifetime_and_frozen_output() -> None:
    calls: list[tuple[int, int]] = []

    def emit(ctx):
        assert ctx.set.role == "table_values" and ctx.set.owner.plot_kind == "table"
        value = ctx.value
        calls.append((value.identity.row_slot, value.operand.integer))
        return "<" + ctx.format_builtin() + ">"

    callback_ref = weakref.ref(emit)
    fmt = NumericFormat(
        precision=NumericPrecision.fractional(0), grouping=True, value_function=emit,
    )
    t = lp.table(rows=[[2**53 + 1], [7]]).size(700, 500)
    t.table_value_format(0, fmt)
    del fmt, emit
    gc.collect()
    assert callback_ref() is not None
    out = t.render()
    assert calls == [(0, 2**53 + 1), (1, 7)]
    assert b"&lt;9,007,199,254,740,993&gt;" in out.encode("svg", preserve_text=True)
    calls.clear()
    assert b"&lt;9,007,199,254,740,993&gt;" in out.encode("svg", preserve_text=True)
    out.encode("png")
    assert calls == []
    retained = t.get_numeric_format(target="table_value", owner=0)
    assert retained is not None
    assert t.numeric_format(None, target="table_value", owner=0) is t
    gc.collect()
    assert callback_ref() is not None
    del retained
    gc.collect()
    assert callback_ref() is None



def test_named_columns_preserve_exact_dtypes_validity_source_and_readback() -> None:
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    np = pytest.importorskip("numpy")

    frame = pd.DataFrame({
        "station": pd.Series(["A", "B", None], dtype="string"),
        "n": pd.Series([9007199254740993, 2, None], dtype="UInt64"),
        "rate": pd.Series([0.125, 0.25, None], dtype="Float64"),
        "unused": pd.Series([1 + 2j, 2 + 3j, 3 + 4j]),
    })
    t = lp.table(frame, columns=lp.cols["station", "n", "rate"])
    assert t.table_shape() == (3, 3)
    assert [t.column_key(slot) for slot in range(3)] == ["station", "n", "rate"]
    station, count, rate = (t.table_field(slot) for slot in range(3))
    assert station.dtype == "string"
    assert count.dtype == "UInt64"
    assert rate.dtype == "Float64"
    assert count.unit is None
    assert count.source.selected_keys == ("station", "n", "rate")
    assert count.source.selected_indices == (0, 1, 2)
    assert count.source.selected_shape == (3, 3)
    assert count.source_field == 1
    assert t.column_header(1).value == "n"
    exact = t.cell(0, 1)
    assert exact.value == 9007199254740993 and type(exact.value) is int
    assert exact.is_valid and exact.row_slot == 0 and exact.source_slot == 1
    assert exact.source_field.key == "n" and exact.source_field.dtype == "UInt64"
    assert exact.source.selected_keys == count.source.selected_keys
    assert t.cell(1, 2).value == 0.25
    missing = t.cell(2, 2)
    assert not missing.is_valid and missing.value is None
    assert t.cell(2, 1).value is None and not t.cell(2, 1).is_valid

    reordered = lp.table(frame, columns=["rate", "station"])
    rate_field, station_field = reordered.table_field(0), reordered.table_field(1)
    assert rate_field.key == "rate" and station_field.key == "station"
    assert rate_field.source.selected_indices == (2, 0)
    assert rate_field.source.selected_shape == (3, 2)
    assert reordered.cell(1, 0).source_slot == 2
    assert reordered.cell(0, 1).source_slot == 1

    polars_frame = pl.DataFrame({
        "id": pl.Series([2**64 - 1, None, 2**64 - 2], dtype=pl.UInt64),
        "dt": pl.Series([-3, 0, 1], dtype=pl.Duration("ns")),
        "cat": pl.Series(["A", None, "B"], dtype=pl.Categorical),
        "rate": pl.Series([0.125, float("nan"), None], dtype=pl.Float64),
    })
    ptable = lp.table(
        polars_frame, columns=lp.cols["id", "dt", "cat", "rate"],
    ).source_rows([10, 20, 30])
    assert ptable.get_source_rows() == (10, 20, 30)
    assert ptable.table_field(0).dtype == "UInt64"
    assert ptable.table_field(1).unit == "ns"
    assert ptable.cell(0, 0).value == 2**64 - 1
    assert ptable.cell(1, 0).value is None and not ptable.cell(1, 0).is_valid
    assert ptable.cell_by_key(30, "id").value == 2**64 - 2
    assert ptable.cell_by_key(10, "dt").value == Duration(-3)
    assert ptable.cell(0, 2).value == "A" and ptable.cell(1, 2).value is None
    assert ptable.cell(1, 3).is_valid and math.isnan(ptable.cell(1, 3).value)
    assert not ptable.cell(2, 3).is_valid and ptable.cell(2, 3).value is None
    assert ptable.row_slot(20) == 1
    with pytest.raises(DataError):
        ptable.row_slot(99)
    with pytest.raises(DataError):
        ptable.cell_by_key(10, "missing")

    raw = np.arange(6, dtype=np.uint64).reshape(2, 3)
    masked = np.ma.array(raw, mask=[[False, True, False], [False, False, True]])
    matrix = lp.table(masked, columns=lp.cols[2, 0])
    assert matrix.table_shape() == (2, 2)
    assert matrix.table_field(0).name is None
    assert [matrix.column_key(slot) for slot in range(2)] == [2, 0]
    assert matrix.table_field(0).source.selected_shape == (2, 2)
    assert matrix.table_field(0).source.selected_indices == (2, 0)
    assert matrix.cell(0, 0).value == 2 and matrix.cell(0, 0).source_slot == 0
    assert matrix.cell(1, 0).source_slot == 2
    assert matrix.cell(1, 0).value is None and not matrix.cell(1, 0).is_valid
    assert matrix.cell(0, 1).value == 0 and matrix.cell(0, 1).is_valid
    assert matrix.cell(1, 1).value == 3 and matrix.cell(1, 1).is_valid
    with pytest.raises(DataError):
        matrix.column_header(0)


def test_named_columns_preserve_pandas_temporal_category_and_retained_row_ids() -> None:
    pd = pytest.importorskip("pandas")
    np = pytest.importorskip("numpy")
    from lichtung_plot.data import LocalTimestamp, Timestamp

    frame = pd.DataFrame({
        "id": pd.Series([10, 20], dtype="UInt64"),
        "when": pd.DatetimeIndex([
            datetime(2024, 1, 2, 3, 4, 5, 123456, tzinfo=timezone(timedelta(hours=2))),
            None,
        ]).as_unit("us"),
        "naive": pd.DatetimeIndex([datetime(2024, 1, 2, 3, 4, 5, 123456), None]).as_unit("us"),
        "elapsed": pd.TimedeltaIndex([timedelta(microseconds=-5), None]).as_unit("us"),
        "amount": pd.Series([Decimal("1.20"), None], dtype=object),
        "label": pd.Series(["A", None], dtype="category"),
        "mixed": pd.Series([float("nan"), None], dtype=object),
    })
    t = lp.table(
        frame, columns=["when", "naive", "elapsed", "amount", "label", "mixed"],
    ).source_rows("id")
    assert t.get_source_rows() == (10, 20)
    when, naive, elapsed, amount, label, mixed = (
        t.table_field(slot) for slot in range(6)
    )
    assert "UTC+02:00" in when.dtype and when.unit == "us"
    assert naive.dtype == "datetime64[us]" and naive.unit == "us"
    assert elapsed.dtype == "timedelta64[us]" and elapsed.unit == "us"
    assert when.source.selected_indices == (1, 2, 3, 4, 5, 6)
    assert t.cell(0, 0).value.offset_seconds == 7200
    assert isinstance(t.cell(0, 0).value, Timestamp)
    local = t.cell(0, 1).value
    assert isinstance(local, LocalTimestamp)
    assert (local.hour, local.minute, local.second, local.nanos) == (
        3, 4, 5, 123456000,
    )
    assert t.cell(0, 2).value == Duration(-5_000)
    assert t.cell(0, 3).value.as_tuple() == Decimal("1.20").as_tuple()
    assert t.cell(0, 4).value == "A"
    assert t.cell(0, 5).is_valid and math.isnan(t.cell(0, 5).value)
    assert not t.cell(1, 4).is_valid and t.cell(1, 4).value is None
    assert not t.cell(1, 5).is_valid and t.cell(1, 5).value is None
    assert t.cell_by_key(20, "amount").value is None

    dates = np.array([["2024-01-02T03:04:05.123456", "NaT"]], dtype="datetime64[us]")
    calendar = lp.table(dates)
    assert calendar.table_field(0).dtype == "datetime64[us]"
    assert calendar.table_field(0).unit == "us"
    assert isinstance(calendar.cell(0, 0).value, LocalTimestamp)
    assert not calendar.cell(0, 1).is_valid
    with pytest.raises(TypeError):
        lp.table(None)


def test_table_recipe_shares_only_compatible_row_id_captures() -> None:
    pd = pytest.importorskip("pandas")
    rows = pd.DataFrame({"id": pd.array([2**64 - 1, 10], dtype="UInt64"), "n": [3, 7]})
    t = lp.table(rows).source_rows("id")
    t.set_cell(1, 1, t.cell(1, 1).copy_with(display="reviewed"))
    recipe = t.get_recipe()
    assert len(recipe.bindings()) == 1
    rebound = recipe.build({"data": rows.iloc[::-1, ::-1]})
    assert rebound.cell_by_key(10, "n").display.source == "reviewed"
    assert rebound.get_source_rows() == (10, 2**64 - 1)

    # A subsequent selector can observe a different value in the same
    # physical column. The two IDs would alias after conversion to float.
    rows.loc[0, "id"] = 2**64 - 2
    t.source_rows("id")
    assert len(t.get_recipe().bindings()) == 2


def test_table_recipe_rebinds_exact_fields_and_scalar_by_both_keys(tmp_path) -> None:
    pd = pytest.importorskip("pandas")
    from lichtung_plot.recipe import Recipe

    original = lp.table(pd.DataFrame({7: [1, 2], "7": [3, 4]})).source_rows([10, 20])
    original.set_cell(0, 1, Cell(0, display="reviewed")).recipe(tmp_path / "table.toml")
    recipe = Recipe.read(tmp_path / "table.toml")
    edit = next(b.name for b in recipe.bindings() if b.requirements[0].value_type == "cell_value")
    amount = Decimal("12345678901234567890.0100")
    frame = pd.DataFrame({"7": [amount, None], 7: pd.array([None, 2**64 - 1], dtype="UInt64")})
    args = {"data": frame, "source_rows": [20, 10]}
    with pytest.raises(DataError, match=r"cells\[0\]\.value"):
        recipe.build(args)
    t = recipe.build({**args, edit: time(12, 30)})
    assert t.cell(1, 0).value == time(12, 30)
    assert t.cell_by_key(10, "7").display.source == "reviewed"
    assert t.cell(1, 0).source.binding_name == edit
    assert t.cell(0, 0).value.as_tuple() == amount.as_tuple()
    assert t.cell(1, 1).value == 2**64 - 1 and not t.cell(0, 1).is_valid
    assert t.table_field(1).dtype == "UInt64"
    assert t.table_field(1).source.selected_keys == ("7", 7)


def test_table_recipe_reads_only_selected_values_and_preserves_host_errors() -> None:
    pd = pytest.importorskip("pandas")
    failure = TypeError("cannot read measurement")

    class Broken(int):
        def __int__(self):
            raise failure

    frame = pd.DataFrame({"bad": pd.Series([Broken(1)], dtype=object), "ok": [1]})
    recipe = lp.table(frame, columns=["ok"]).get_recipe()
    assert recipe.build({"data": frame}).cell(0, 0).value == 1
    with pytest.raises(TypeError) as error:
        recipe.build({"data": frame.rename(columns={"ok": "bad", "bad": "ok"})})
    assert error.value is failure


def test_table_recipe_rows_and_scalar_keep_only_the_supplied_values() -> None:
    amount = Decimal("1.200")
    rows = lp.table(rows=[[1, 2]]).set_cell(0, 1, Cell(3, display="old")).get_recipe()
    key = ("A", 2**80)
    t = rows.build({"rows": [[amount, 0]], "cell": Cell.category(key)})
    assert t.cell(0, 0).value.as_tuple() == amount.as_tuple()
    assert t.cell(0, 1).value == key and t.cell(0, 1).display.source == "old"


def test_table_recipe_independent_vectors_keep_dtype_unit_and_mask(tmp_path) -> None:
    np = pytest.importorskip("numpy")
    pl = pytest.importorskip("polars")
    from lichtung_plot.recipe import Recipe

    amount = Decimal("1.200")
    path = tmp_path / "vectors.toml"
    path.write_text('''recipe_version = "0.7.0"
[bindings.x]
[bindings.y]
[plot]
kind = "table"
input.columns = [
    {column_key = "elapsed", values = {binding = "x"}},
    {column_key = "amount", values = {binding = "y"}},
]
''')
    x = np.ma.array([1, -3], dtype="timedelta64[ns]", mask=[True, False])[::-1]
    y = pl.Series("other", [amount, None], dtype=pl.Decimal(18, 3))
    t = Recipe.read(path).build({"x": x, "y": y})
    assert t.cell(0, 0).value == Duration(-3) and not t.cell(1, 0).is_valid
    assert t.table_field(0).unit == "ns" and t.table_field(0).source.source_shape == (2,)
    assert t.column_key(1) == "amount" and t.table_field(1).dtype == str(y.dtype)
    assert t.cell(0, 1).value.as_tuple() == amount.as_tuple()


def test_table_canvas_capture_retains_callback_roots() -> None:
    reached: list[tuple[tuple[int, int] | None, str, str]] = []

    def capture(ctx):
        reached.append((ctx.set.owner.canvas_cell, ctx.set.owner.plot_kind, ctx.set.role))
        return ctx.format_builtin()

    callback_ref = weakref.ref(capture)
    fmt = NumericFormat(precision=NumericPrecision.fractional(0), value_function=capture)
    t = lp.table(rows=[[5]]).size(700, 500).table_value_format(0, fmt)
    page = lp.Canvas.grid(1, 2).size(1200, 500).panel(0, 0, t).panel(0, 1, t)
    assert t.numeric_format(None, target="table_value", owner=0) is t
    del fmt, capture
    gc.collect()
    assert callback_ref() is not None
    out = page.render()
    assert set(reached) == {((0, 0), "table", "table_values"), ((0, 1), "table", "table_values")}
    assert b"5" in out.encode("svg", preserve_text=True)
    reached.clear()
    # Named table panels have no ElementRef to identify their callback owner.
    from lichtung_plot.layout import PanelPath

    page.name_panel(0, 1, "same")
    outer = lp.Canvas.grid(1, 1).panel(0, 0, page).name_panel(0, 0, "same")
    detached = outer.get_panel(PanelPath.root().panel("same").panel("same"))
    del outer
    page.panel(0, 0, lp.table(rows=[[6]]), overwrite=True)
    page.panel(0, 1, lp.table(rows=[[8]]), overwrite=True)
    gc.collect()
    assert detached.cell(0, 0).value == 5 and callback_ref() is not None
    detached.render()
    assert set(reached) == {(None, "table", "table_values")}
    del detached
    gc.collect()
    assert callback_ref() is None


def test_table_column_alignment_preserves_exact_positions_units_and_reentry() -> None:
    from lichtung_plot.coordinates import AxisRef
    from lichtung_plot.data import Timestamp
    from lichtung_plot.layout import PanelPath

    t = lp.table(rows=[["a", "b", "c"]])
    assert t.get_column_alignment() is None
    assert t.get_column_position_unit() is None
    with pytest.raises(TypeError):
        t.align_columns("curve")
    with pytest.raises(TypeError, match="axis"):
        t.align_columns(
            "curve", axis=[0.0, 2.0, 10.0], positions=[0.0, 2.0, 10.0]
        )
    assert t.align_columns("curve", axis="x", positions=[0, 2, 10]) is t
    assert t.get_column_alignment() == (
        PanelPath.root().panel("curve"),
        AxisRef.x(),
        (0.0, 2.0, 10.0),
    )
    assert t.column_position_unit("seconds") is t
    assert t.get_column_position_unit() == "seconds"
    assert t.column_position_unit(lp.units.Unit("s")) is t
    assert t.get_column_position_unit() == "s"
    assert t.column_position_unit("seconds") is t

    stamps = (
        Timestamp(10, 7),
        Timestamp(11, 9),
        Timestamp(20, 11),
    )
    temporal = lp.table(rows=[["a", "b", "c"]])
    assert temporal.align_columns("curve", positions=stamps) is temporal
    with pytest.raises(DataError, match="numeric"):
        temporal.column_position_reference("s")
    assert temporal.get_column_position_references() is None
    _, temporal_axis, readback = temporal.get_column_alignment()
    assert temporal_axis == AxisRef.x()
    assert all(type(value) is Timestamp for value in readback)
    assert [value.unix_ns for value in readback] == [value.unix_ns for value in stamps]

    class Reenter:
        def __float__(self) -> float:
            t.set_cell_value(0, 0, 99)
            return 2.0

    before = t.cell(0, 0).value
    with pytest.raises(RuntimeError, match="stale edit"):
        t.align_columns("curve", positions=[0.0, Reenter(), 10.0])
    assert t.cell(0, 0).value == 99 and before == "a"
    assert t.get_column_position_unit() == "seconds"


def test_table_hit_cell_roles_identity_exact_cell_and_source() -> None:
    from lichtung_plot.elements import CellHit, CellRole
    from lichtung_plot.layout import PanelPath

    body = lp.table(rows=[["a", 11], ["b", 22]])
    t = (
        body.source_rows([7, 9])
        .column_headers(["h0", "h1"])
        .row_headers(["r0", "r1"])
    )
    panel_path = PanelPath.root().panel(0, 0)
    frame = lp.Canvas.grid(1, 1).size(300, 180).panel(0, 0, t).render_for_picking()
    assert frame.elements == ()
    cells: dict[tuple[CellRole, int | None, int | None], CellHit] = {}
    for hit in frame.hit_test(0.0, 0.0, radius=1000.0):
        cell = hit.cell
        if cell is None:
            continue
        assert isinstance(cell, CellHit)
        assert hit.element is None and hit.guide is None and hit.panel == panel_path
        key = (cell.role, cell.row_slot, cell.column_slot)
        assert key not in cells
        cells[key] = cell
    assert set(cells) == {
        (CellRole.BODY, 0, 0),
        (CellRole.BODY, 0, 1),
        (CellRole.BODY, 1, 0),
        (CellRole.BODY, 1, 1),
        (CellRole.COLUMN_HEADER, None, 0),
        (CellRole.COLUMN_HEADER, None, 1),
        (CellRole.ROW_HEADER, 0, None),
        (CellRole.ROW_HEADER, 1, None),
    }
    target = cells[(CellRole.BODY, 1, 1)]
    assert target.row_id == 9 and target.column_key == 1
    assert target.cell.value == 22
    assert target.cell.source == t.cell(1, 1).source
    header = cells[(CellRole.COLUMN_HEADER, None, 1)]
    assert header.row_id is None and header.column_key == 1
    assert header.cell.value == "h1"
    assert header.cell.source == t.column_header(1).source
    row_header = cells[(CellRole.ROW_HEADER, 1, None)]
    assert row_header.row_id == 9 and row_header.column_key is None
    assert row_header.cell.value == "r1"
    assert row_header.cell.source == t.row_header(1).source


def test_table_and_cell_plot_rails_preserve_sources_theme_and_readback() -> None:
    default, explicit = Theme.nature(), Theme.science()
    with Theme.context(default):
        t = lp.table(rows=[["A", 3], ["B", None]])
    t = (
        t.column_headers(["site", "n"])
        .row_headers(["r0", "r1"])
        .table_value_format(1, NumericFormat.from_specifier(".1f"))
        .theme(explicit)
    )
    host = (
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
        .size(700, 500)
        .component(t, side="bottom", gap=6.0)
    )
    view, = host.get_components()
    assert (view.side, view.gap, view.get_target()) == ("bottom", 6.0, None)
    with Theme.context(Theme.publication()):
        readback = view.get_table()
    assert isinstance(readback, Table) and readback.table_shape() == (2, 2)
    assert readback.get_theme() == explicit
    assert readback.get_default_theme() == default
    assert readback.column_header(0).value == "site"
    assert readback.row_header(1).value == "r1"
    format = readback.get_numeric_format(target="table_value", owner=1)
    assert format is not None and format.precision.digits == 1
    for row in range(2):
        for column in range(2):
            expected, actual = t.cell(row, column), readback.cell(row, column)
            assert actual.value == expected.value and actual.source == expected.source
    assert readback.set_cell_value(0, 1, 9) is readback
    assert readback.cell(0, 1).value == 9
    assert t.cell(0, 1).value == 3 and view.get_table().cell(0, 1).value == 3

    rebound = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).component(view)
    attached, = rebound.get_components()
    assert (attached.side, attached.gap) == ("bottom", 6.0)
    assert attached.get_table().get_theme() == explicit
    assert attached.get_table().get_default_theme() == default
    assert attached.get_table().cell(0, 1).value == 3

    faceted = (
        lp.scatter(x=[0.0, 1.0, 0.0, 1.0], y=[1.0, 2.0, 1.0, 2.0])
        .facet_row(["A", "A", "B", "B"])
        .component(t, side="bottom", gap=4.0, facet="A")
    )
    facet_view, = faceted.get_components()
    assert facet_view.get_target() == FacetCell.single("A")
    assert (facet_view.side, facet_view.gap) == ("bottom", 4.0)

    cell = Cell("bound", display=lp.Text("shown"), row_span=2, column_span=3)
    cell_host = (
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
        .component(cell, side="left", gap=3.0)
        .component(cell, side="bottom", gap=4.0)
    )
    left, bottom = cell_host.get_components()
    assert (left.side, left.gap, bottom.side, bottom.gap) == (
        "left", 3.0, "bottom", 4.0,
    )
    for component in (left, bottom):
        table = component.get_table()
        assert isinstance(table, Table) and table.table_shape() == (1, 1)
        snapshot = table.cell(0, 0)
        assert snapshot.value == "bound" and snapshot.display == lp.Text("shown")
        assert snapshot.get_span() == (1, 1) and snapshot.source == cell.source
    copied_cell = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).component(left)
    assert copied_cell.get_components()[0].get_table().cell(0, 0).source == cell.source

    draft = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    source = lp.table(rows=[["old"]])
    failure = LookupError("gap conversion refused")

    class ReentrantGap:
        def __init__(self) -> None:
            self.calls = 0

        def __float__(self) -> float:
            self.calls += 1
            draft.title(f"inner {self.calls}")
            if self.calls == 1:
                return 5.0
            raise failure

    gap = ReentrantGap()
    with pytest.raises(RuntimeError, match="stale edit"):
        draft.component(source, side="bottom", gap=gap)
    assert draft.get_title() == lp.Text("inner 1") and not draft.get_components()
    with pytest.raises(LookupError) as caught:
        draft.component(source, side="bottom", gap=gap)
    assert caught.value is failure
    assert draft.get_title() == lp.Text("inner 2") and not draft.get_components()

    stable = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])

    class SourceGap:
        def __float__(self) -> float:
            source.set_cell_value(0, 0, "inner")
            return 2.0

    stable.component(source, side="top", gap=SourceGap())
    mounted, = stable.get_components()
    assert (mounted.side, mounted.gap) == ("top", 2.0)
    assert mounted.get_table().cell(0, 0).value == "inner"


@pytest.mark.parametrize("nested", [False, True])
def test_recipe_restores_component_slots_in_plot_and_detached_panel(nested) -> None:
    from lichtung_plot.coordinates import Axis, GridLines, Ticks
    from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
    from lichtung_plot.layout import PanelPath, PlacePoint, TextPanel

    def link(x):
        return lp.Element.connector(PlacePoint.xy(x, 5.), PlacePoint.xy(18., 21.))

    axis = Axis.bottom(window=(0., 10.))
    symbol = LegendSymbol.line(lp.Color(22, 45, 76))
    entry = LegendEntry("key", symbol)
    group = LegendGroup.entries([entry])
    groups = (group, LegendGroup.swatches(["#335577", "#6699aa"]))
    plot = (
        lp.Drawing()
        .add_connector(link(5.), name="first")
        .component(lp.Text("note"), side="top")
        .add_connector(link(15.), name="second")
        .component(lp.table(rows=[[1]]), side="left")
        .component(Cell(2), side="bottom")
        .component(TextPanel("Title", "Body"), side="right")
        .component(axis)
        .component(GridLines.major(axis))
        .component(Ticks.major(axis), gap=3.)
        .component(Legend.groups(groups), side="top")
        .component(group, side="bottom")
        .component(entry, side="left")
        .component(symbol, side="right")
    )
    if nested:
        inner = lp.Canvas.grid(1, 1).panel(0, 0, plot)
        recipe = lp.Canvas.grid(1, 1).panel(0, 0, inner).get_recipe()
    else:
        recipe = plot.get_recipe()
    values = {"table_rows": [[11]], "cell_value": 22}
    built = recipe.build({b.name: values[b.requirements[0].value_type] for b in recipe.bindings()})
    if nested:
        built = built.get_panel(PanelPath.root().panel(0, 0).panel(0, 0))

    edited = built.copy().component(lp.Element.text("temporary").name("temp"), side="top")
    edited.remove_elements(edited.element_ref("temp"))
    first, note, second, table, cell, panel, ruler, grid, ticks, legend, section, key, glyph = edited.get_components()
    assert ruler.get_axis().side == "bottom" and grid.get_grid_lines() is not None
    assert ticks.get_ticks().labels_visible and ticks.gap == 3.
    assert legend.get_legend().source == groups
    assert section.get_legend_group() == group
    assert key.get_legend_entry() == entry
    assert glyph.get_legend_symbol() == symbol
    assert built.component(legend).get_components()[-1].get_legend().source == groups
    assert first.get_placement().get_connector().get_name == "first"
    assert note.get_text() == lp.Text("note")
    assert second.get_placement().get_connector().get_name == "second"
    assert table.get_table().cell(0, 0).value == 11
    assert cell.get_table().cell(0, 0).value == 22
    assert panel.get_text_panel().get_title() == lp.Text("Title")


def test_table_rail_callback_roots_follow_lifetime_copy_readback_and_gc() -> None:
    calls: list[tuple[int, int]] = []

    def emit(ctx):
        assert ctx.set.role == "table_values" and ctx.set.owner.plot_kind == "table"
        calls.append((ctx.value.identity.row_slot, ctx.value.operand.integer))
        return "<" + ctx.format_builtin() + ">"

    callback_ref = weakref.ref(emit)
    fmt = NumericFormat(
        precision=NumericPrecision.fractional(0), grouping=True, value_function=emit,
    )
    source = (
        lp.table(rows=[[2**53 + 1], [7]])
        .size(700, 450)
        .table_value_format(0, fmt)
    )
    host = (
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
        .size(700, 450)
        .component(source, side="bottom", gap=5.0)
    )
    del fmt, emit, source
    gc.collect()
    assert callback_ref() is not None and calls == []
    copied = host.copy()
    detached = lp.Canvas.grid(1, 1).panel(0, 0, host).get_panel((0, 0))
    view, = detached.get_components()
    readback = view.get_table()
    assert isinstance(readback, Table)
    del host, detached
    gc.collect()
    assert callback_ref() is not None

    out = copied.render()
    assert calls == [(0, 2**53 + 1), (1, 7)]
    assert b"&lt;9,007,199,254,740,993&gt;" in out.encode("svg", preserve_text=True)
    calls.clear()
    out.encode("png")
    assert calls == []

    read_svg = readback.render().encode("svg", preserve_text=True)
    assert calls == [(0, 2**53 + 1), (1, 7)]
    assert b"&lt;9,007,199,254,740,993&gt;" in read_svg

    calls.clear()
    rebound = (
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
        .size(700, 450)
        .component(view, side="top", gap=2.0)
    )
    del copied, view, readback
    gc.collect()
    assert callback_ref() is not None
    out2 = rebound.render()
    assert calls == [(0, 2**53 + 1), (1, 7)]
    assert b"&lt;9,007,199,254,740,993&gt;" in out2.encode("svg", preserve_text=True)
    del rebound, out, out2
    gc.collect()
    assert callback_ref() is None


def test_table_physical_references_round_trip_and_reject_relabelling(tmp_path) -> None:
    from lichtung_plot.recipe import Recipe
    from lichtung_plot.units import Quantity, Unit

    table = lp.table(rows=[["start", "middle", "end"]])
    assert table.get_column_position_references() is None
    with pytest.raises(DataError, match="align_columns"):
        table.column_position_reference("s")
    table.align_columns("clock", positions=[0, 2, 10]).column_position_unit("elapsed")
    assert table.get_column_position_references() is None
    assert table.column_position_reference(Unit("s")) is table
    assert table.get_column_position_references() == (Unit("s"),) * 3
    assert table.get_column_position_unit() == "elapsed"
    table.align_columns("clock", positions=[
        Quantity(0, "s"), Quantity(2000, "ms"), Quantity(10, "s"),
    ])
    assert table.get_column_position_unit() is None
    assert table.get_column_alignment()[2] == (0., 2000., 10.)
    units = Unit("s"), Unit("ms"), Unit("s")
    assert table.get_column_position_references() == units
    with pytest.raises(DataError, match="relabel"):
        table.column_position_reference("s")
    with pytest.raises(DataError, match="every numeric position"):
        table.align_columns("clock", positions=[0, Quantity(2, "s"), 10])
    with pytest.raises(DataError, match="increasing"):
        table.align_columns("clock", positions=[
            Quantity(0, "s"), Quantity(2, "s"), Quantity(10, "ms"),
        ])
    with pytest.raises(DataError, match="column 1"):
        table.align_columns("clock", positions=[
            Quantity(0, "s"), Quantity(2, "m"), Quantity(10, "s"),
        ])
    assert table.get_column_position_references() == units
    path = tmp_path / "physical-table.toml"
    table.recipe(path)
    rebuilt = Recipe.read(path).build({"rows": [[4, 5, 6]]})
    assert rebuilt.get_column_alignment() == table.get_column_alignment()
    assert rebuilt.get_column_position_references() == units


def test_table_positions_use_the_mounted_clock_before_breaks_and_freeze() -> None:
    from lichtung_plot.coordinates import AxisInterval
    from lichtung_plot.layout import PanelPath
    from lichtung_plot.units import Unit

    def clocks(nodes):
        for node in nodes:
            if node.x_unit is not None:
                yield node
            yield from clocks(node.children)

    table = lp.table(rows=[["early", "middle", "late"]]).align_columns(
        PanelPath.root(), positions=[0, 2, 10],
    ).column_position_reference("s")
    host = lp.line(x=[0., 10000.], y=[0., 1.]).x_unit("ms").x_limits(0., 10000.)
    host.component(table, side="bottom")
    frozen = host.render()
    host.x_target_unit("s")
    seconds, = clocks(host.render().layout_report().nodes)
    millis, = clocks(frozen.layout_report().nodes)
    assert seconds.x_unit == Unit("s") and seconds.x_physical_limits == (0., 10.)
    assert millis.x_unit == Unit("ms") and millis.x_physical_limits == (0., 10000.)
    host.x_breaks([AxisInterval.open(1., 3.)]).x_target_unit("ms")
    with pytest.raises(DataError, match="column 1.*break"):
        host.preflight()


def test_table_positions_follow_an_automatic_grid_target_from_column_metadata() -> None:
    from lichtung_plot.coordinates import AxisInterval
    from lichtung_plot.data import DataRole
    from lichtung_plot.units import UnitTarget

    observations = lp.line(x=[0., 0.01], y=[0., 1.]).x_unit("s").data(DataRole.X).numeric()
    clock = lp.line(x=observations, y=[0., 1.]).x_limits(0., 0.01)
    clock.x_breaks([AxisInterval.open(0.001, 0.003)]).x_target_unit(UnitTarget.automatic())
    table = lp.table(rows=[["a", "b", "c"]]).align_columns(
        "clock", positions=[0., 0.002, 0.01],
    ).column_position_reference("s")
    page = lp.Canvas.grid(2, 1).panel(0, 0, clock).name_panel(0, 0, "clock")
    with pytest.raises(DataError, match="column 1.*break"):
        page.panel(1, 0, table).preflight()
