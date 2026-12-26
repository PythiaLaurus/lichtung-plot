"""Python-specific table scalar, conversion snapshot, reentry and callback contracts."""

import gc
import math
import weakref
from decimal import Decimal

import lichtung_plot as lp
import pytest
from lichtung_plot import DataError, NumericFormat
from lichtung_plot.plots import Cell


def test_table_publishes_exact_integers_without_treating_bool_as_int() -> None:
    huge = 2**200 + 3
    table = lp.table(rows=[[True, 1, huge]])
    svg = table.render().encode("svg", preserve_text=True)
    assert b">true<" in svg and b">1<" in svg
    assert str(huge).encode() in svg


def test_cell_index_conversion_cannot_overwrite_a_newer_edit() -> None:
    table = lp.table(rows=[["old"]])

    class ReentrantIndex:
        def __index__(self) -> int:
            table.set_cell_value(0, 0, "inner")
            return 0

    with pytest.raises(RuntimeError, match="stale edit"):
        table.set_cell_value(ReentrantIndex(), 0, "outer")
    assert table.cell(0, 0).value == "inner"
    svg = table.render().encode("svg", preserve_text=True)
    assert b">inner</text>" in svg and b">outer</text>" not in svg


def test_table_formatter_receives_exact_integer_and_uncompressed_row() -> None:
    seen = []

    def emit(ctx):
        seen.append((ctx.value.identity.row_slot, ctx.value.operand.integer))
        return "exact"

    table = lp.table(rows=[[True], [2**53 + 1]])
    output = table.table_value_format(0, NumericFormat.value_function(emit)).render()
    svg = output.encode("svg", preserve_text=True)
    assert svg.count(b">exact</text>") == 1 and b">true</text>" in svg
    assert seen == [(1, 2**53 + 1)]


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
    assert b">7</text>" in t.render().encode("svg", preserve_text=True)
    t.table_value_format(0, prior)
    assert b"original" in t.render_for_picking().output.encode(
        "svg", preserve_text=True
    )


def test_only_the_readback_format_retains_a_removed_table_callback() -> None:
    def emit(ctx):
        return ctx.format_builtin()

    callback = weakref.ref(emit)
    table = lp.table(rows=[[7]]).table_value_format(
        0, NumericFormat.value_function(emit)
    )
    retained = table.get_numeric_format(target="table_value", owner=0)
    table.numeric_format(None, target="table_value", owner=0)
    del emit
    gc.collect()
    assert callback() is not None
    del retained
    gc.collect()
    assert callback() is None


def test_nullable_uint64_table_column_preserves_integers_above_binary64_precision() -> (
    None
):
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({"n": pd.Series([2**53 + 1, None], dtype="UInt64")})
    table = lp.table(frame, columns=lp.cols["n"])
    assert table.cell(0, 0).value == 2**53 + 1
    assert not table.cell(1, 0).is_valid


def test_object_column_keeps_a_valid_nan_distinct_from_a_null() -> None:
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({"value": pd.Series([float("nan"), None], dtype=object)})
    table = lp.table(frame)
    assert table.cell(0, 0).is_valid and math.isnan(table.cell(0, 0).value)
    assert not table.cell(1, 0).is_valid


def test_table_recipe_shares_only_compatible_row_id_captures() -> None:
    pd = pytest.importorskip("pandas")
    rows = pd.DataFrame({"id": pd.array([2**64 - 1, 10], dtype="UInt64"), "n": [3, 7]})
    t = lp.table(rows).source_rows("id")
    assert len(t.get_recipe().bindings()) == 1

    # A subsequent selector can observe a different value in the same
    # physical column. The two IDs would alias after conversion to float.
    rows.loc[0, "id"] = 2**64 - 2
    t.source_rows("id")
    assert len(t.get_recipe().bindings()) == 2
    assert t.cell(0, 0).value == 2**64 - 1
    assert t.get_source_rows() == (2**64 - 2, 10)


def test_table_recipe_follows_both_keys_when_integer_and_text_columns_move() -> None:
    pd = pytest.importorskip("pandas")
    table = lp.table(pd.DataFrame({7: [1, 2], "7": [3, 4]})).source_rows([10, 20])
    table.set_cell(0, 1, table.cell(0, 1).copy_with(display="reviewed"))
    rebuilt = table.get_recipe().build(
        {"data": pd.DataFrame({"7": [5, 6], 7: [7, 8]}), "source_rows": [20, 10]}
    )
    assert rebuilt.cell(1, 0).value == 6
    assert rebuilt.cell(1, 0).display.source == "reviewed"
    assert rebuilt.cell(1, 1).value == 8
    assert rebuilt.render().encode("svg", preserve_text=True).count(b">reviewed</text>") == 1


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


def test_repeated_table_callbacks_receive_their_own_canvas_cell() -> None:
    cells = []

    def emit(ctx):
        cells.append(ctx.set.owner.canvas_cell)
        return ctx.format_builtin()

    table = lp.table(rows=[[5]]).table_value_format(
        0, NumericFormat.value_function(emit)
    )
    page = lp.Canvas.grid(1, 2).panel(0, 0, table).panel(0, 1, table)
    page.render()
    assert sorted(cells) == [(0, 0), (0, 1)]


def test_table_header_hit_does_not_inherit_a_body_row_id() -> None:
    from lichtung_plot.elements import CellRole

    table = lp.table(rows=[[11]]).source_rows([9]).column_headers(["reading"])
    frame = table.size(140, 100).render_for_picking()
    cells = [h.cell for h in frame.hit_test(70, 50, radius=90) if h.cell is not None]
    (header,) = [cell for cell in cells if cell.role == CellRole.COLUMN_HEADER]
    (body,) = [cell for cell in cells if cell.role == CellRole.BODY]
    assert (body.row_id, body.cell.value) == (9, 11)
    assert header.row_id is None and header.column_key == 0
    assert header.cell.value == "reading"


def test_detached_table_rail_keeps_its_callback_after_host_release() -> None:
    def emit(ctx):
        return "rail label"

    source = lp.table(rows=[[7]]).table_value_format(
        0, NumericFormat.value_function(emit)
    )
    host = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).component(source, side="bottom")
    retained = weakref.ref(emit)
    (view,) = host.get_components()
    readback = view.get_table()
    del host, view, source, emit
    gc.collect()
    assert b">rail label</text>" in readback.render().encode("svg", preserve_text=True)
    del readback
    gc.collect()
    assert retained() is None


def test_table_positions_must_increase_after_conversion_to_common_units() -> None:
    from lichtung_plot.units import Quantity

    table = lp.table(rows=[["first", "next"]])
    table.align_columns("clock", positions=[Quantity(10, "ms"), Quantity(2, "s")])
    with pytest.raises(DataError, match="increasing"):
        table.align_columns("clock", positions=[Quantity(2, "s"), Quantity(10, "ms")])


def test_table_positions_follow_an_automatic_grid_target_from_column_metadata() -> None:
    from lichtung_plot.coordinates import AxisInterval
    from lichtung_plot.data import DataRole
    from lichtung_plot.units import UnitTarget

    observations = (
        lp.line(x=[0.0, 0.01], y=[0.0, 1.0]).x_unit("s").data(DataRole.X).numeric()
    )
    clock = lp.line(x=observations, y=[0.0, 1.0]).x_limits(0.0, 0.01)
    clock.x_breaks([AxisInterval.open(0.001, 0.003)]).x_target_unit(
        UnitTarget.automatic()
    )
    table = (
        lp.table(rows=[["a", "b", "c"]])
        .align_columns(
            "clock",
            positions=[0.0, 0.002, 0.01],
        )
        .column_position_reference("s")
    )
    page = lp.Canvas.grid(2, 1).panel(0, 0, clock).name_panel(0, 0, "clock")
    with pytest.raises(DataError, match="column 1.*break"):
        page.panel(1, 0, table).preflight()
