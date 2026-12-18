"""Python-specific table scalar, conversion snapshot, reentry and callback contracts."""

from contextlib import ExitStack
from decimal import Decimal
import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot import DataError, NumericFormat, Theme
from lichtung_plot.formatting import NumericPrecision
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

    for invalid in (Convertible(), Decimal("1.1")):
        with pytest.raises(TypeError):
            lp.table(rows=[[invalid]])
        with pytest.raises(TypeError):
            Cell(invalid)
        with pytest.raises(TypeError):
            t.set_cell_value(0, 1, invalid)
    assert t.cell(0, 1).value == 1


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
    page.panel(0, 0, lp.table(rows=[[6]]), overwrite=True)
    page.panel(0, 1, lp.table(rows=[[8]]), overwrite=True)
    gc.collect()
    assert callback_ref() is None and reached == []
