"""Python-specific native table conversion, edit, callback and publication contracts."""

from contextlib import ExitStack
from decimal import Decimal
import gc
import math
from pathlib import Path
import weakref
from xml.etree import ElementTree

import pytest

import lichtung_plot as lp
from lichtung_plot import DataError, NumericFormat, Theme
from lichtung_plot.formatting import NumericPrecision
from lichtung_plot.layout import Insets, Length, TrackSize
from lichtung_plot.plots import Cell, Table
from lichtung_plot.text import TextLayout

SVG_TEXT = "{http://www.w3.org/2000/svg}text"


def _texts(output: object) -> list[str]:
    svg = output.encode("svg", preserve_text=True)  # type: ignore[attr-defined]
    return [
        "".join(node.itertext()).replace("\u2212", "-")
        for node in ElementTree.fromstring(svg).findall(f".//{SVG_TEXT}")
    ]


def test_exact_python_scalars_and_rejection_do_not_convert_implicitly() -> None:
    huge = 2**200 + 3
    negative = -(2**180 + 1)
    nan = float("nan")
    t = lp.table(
        rows=[
            [True, 1, huge, nan, None, "", 0],
            [False, 0, negative, -0.0, None, "", 2**53 + 1],
        ]
    )
    assert isinstance(t, Table)
    assert t.table_shape() == (2, 7)
    values = [[t.cell(r, c).value for c in range(7)] for r in range(2)]
    assert values[0][0] is True and values[1][0] is False
    assert values[0][1] == 1 and type(values[0][1]) is int
    assert values[0][2] == huge and type(values[0][2]) is int
    assert math.isnan(values[0][3])
    assert values[0][4] is None and values[1][4] is None
    assert values[0][5] == "" and type(values[0][5]) is str
    assert values[1][2] == negative and type(values[1][2]) is int
    assert values[1][6] == 2**53 + 1 and type(values[1][6]) is int

    texts = _texts(t.render())
    for expected in ("true", "false", str(huge), str(negative), str(2**53 + 1), "NaN"):
        assert expected in texts, (expected, texts)
    assert "None" not in texts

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
    for rows in ([[1, 2], [3]], [], "not rows", [(1,), (1, 2)]):
        with pytest.raises((TypeError, DataError)):
            lp.table(rows=rows)


def test_sparse_cells_headers_padding_and_tracks_are_transactional() -> None:
    t = Table.empty(3, 3)
    assert isinstance(t, Table) and t.table_shape() == (3, 3)
    with pytest.raises(DataError):
        t.cell(0, 0)
    padding = Insets(left=Length.px(3), right=Length.px(7))
    t.set_cell(1, 0, Cell("note", column_span=2, padding=padding))
    t.set_cell(2, 2, Cell.missing().with_display("pending"))
    anchor = t.cell(1, 0)
    assert anchor.value == "note"
    assert (anchor.row_span, anchor.column_span) == (1, 2)
    assert anchor.padding == padding
    assert anchor.get_span() == (1, 2)
    assert anchor.display is None
    assert anchor.display_text.source == "note"
    with pytest.raises(DataError, match="covered by anchor"):
        t.cell(1, 1)
    with pytest.raises(DataError):
        t.set_cell(1, 1, 0)
    with pytest.raises(DataError):
        t.set_cell_value(2, 1, 0)
    with pytest.raises(DataError):
        t.set_cell(2, 2, Cell(0, row_span=2))
    assert t.cell(1, 0).value == "note" and t.cell(2, 2).value is None

    old = t.cell(1, 0)
    assert t.set_cell_value(1, 0, 7) is t
    new = t.cell(1, 0)
    assert old.value == "note" and new.value == 7
    assert new.source != old.source
    assert (new.row_span, new.column_span) == (1, 2)
    assert new.padding == padding
    assert new.display is None

    with pytest.raises(DataError):
        t.column_headers(["A"])
    t.column_headers(["A", "B", "C"]).row_headers(["r0", "r1", "r2"])
    assert t.column_header(1).value == "B"
    assert t.row_header(2).value == "r2"
    merged = Cell("merged", column_span=2, padding=Insets(left=Length.px(1)))
    with pytest.raises(DataError, match="overlaps anchor"):
        t.set_column_header(0, merged)
    assert t.column_header(0).value == "A"
    with pytest.raises(DataError):
        t.column_headers(["bad"])
    assert t.column_header(0).value == "A"
    spans = Table.empty(3, 3)
    spans.set_column_header(0, merged)
    assert spans.column_header(0).value == "merged"
    assert spans.column_header(0).column_span == 2
    assert spans.column_header(0).padding == Insets(left=Length.px(1))
    with pytest.raises(DataError, match="covered by anchor"):
        spans.column_header(1)
    spans.set_row_header(1, Cell("group", row_span=2))
    assert spans.row_header(1).value == "group" and spans.row_header(1).row_span == 2
    with pytest.raises(DataError, match="covered by anchor"):
        spans.row_header(2)

    assert t.get_column_track(0) is None
    t.column_track(0, TrackSize.fixed(80)).column_track(1, TrackSize.fixed(120))
    assert t.get_column_track(0) == TrackSize.fixed(80)
    assert t.get_column_track(2) is None
    with pytest.raises(DataError):
        t.column_track(3, TrackSize.fixed(1))
    with pytest.raises(DataError):
        t.column_track(2, TrackSize.aspect(0, 1.0))
    assert t.get_column_track(2) is None
    assert t.row_track(1, TrackSize.weight(2)) is t
    assert t.get_row_track(1) == TrackSize.weight(2)
    assert t.get_row_track(0) is None


def test_table_conversion_snapshots_transactions_and_exception_identity() -> None:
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


def test_table_numeric_format_exact_identity_callbacks_and_clear() -> None:
    base = 2**53
    values = {
        0: base,
        3: base + 1,
        7: 10**45 + 5,
        8: -base - 1,
    }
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
        (0, values[0]),
        (1, True),
        (3, values[3]),
        (4, "note"),
        (5, float("nan")),
        (6, None),
        (7, values[7]),
        (8, values[8]),
    ]:
        t.set_cell(row, 1, value)
    fmt = NumericFormat(
        precision=NumericPrecision.fractional(0), grouping=True, value_function=emit,
    )
    assert t.table_value_format(1, fmt) is t
    out = t.render()
    assert seen == [(r, values[r]) for r in [0, 3, 7, 8]]
    texts = _texts(out)
    assert f"[{base + 1:,d}]" in texts
    assert f"[{values[7]:,d}]" in texts
    assert "None" not in texts

    seen.clear()
    assert t.numeric_format(None, target="table_value", owner=1) is t
    assert t.get_numeric_format(target="table_value", owner=1) is None
    cleared = t.render()
    assert seen == []
    assert str(base + 1) in _texts(cleared)

    explicit = NumericFormat()
    assert t.table_value_format(0, explicit) is t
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


def test_table_callback_lifetime_canvas_capture_and_frozen_replay(tmp_path: Path) -> None:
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
    assert "<9,007,199,254,740,993>" in _texts(out)
    calls.clear()
    assert "<9,007,199,254,740,993>" in _texts(out)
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

    cap_calls: list[tuple[tuple[int, int] | None, str, str]] = []

    def capture(ctx):
        cap_calls.append((ctx.set.owner.canvas_cell, ctx.set.owner.plot_kind, ctx.set.role))
        return ctx.format_builtin()

    cap_ref = weakref.ref(capture)
    cap_fmt = NumericFormat(precision=NumericPrecision.fractional(0), value_function=capture)
    captured = lp.table(rows=[[5]]).size(700, 500).table_value_format(0, cap_fmt)
    page = lp.Canvas.grid(1, 2).size(1200, 500).panel(0, 0, captured).panel(0, 1, captured)
    assert captured.numeric_format(None, target="table_value", owner=0) is captured
    del cap_fmt, capture
    gc.collect()
    assert cap_ref() is not None
    rendered = page.render()
    assert set(cap_calls) == {((0, 0), "table", "table_values"), ((0, 1), "table", "table_values")}
    assert "5" in _texts(rendered)
    cap_calls.clear()
    page.panel(0, 0, lp.table(rows=[[6]]), overwrite=True)
    page.panel(0, 1, lp.table(rows=[[8]]), overwrite=True)
    gc.collect()
    assert cap_ref() is None and cap_calls == []

    failure = LookupError("table value callback refused")

    def refuse(_):
        raise failure

    bad = lp.table(rows=[[1]]).table_value_format(
        0, NumericFormat.value_function(refuse),
    )
    with pytest.raises(LookupError) as caught:
        bad.render()
    assert caught.value is failure
    with pytest.raises(LookupError) as caught_svg:
        bad.svg(tmp_path / "table-refused", preserve_text=True)
    assert caught_svg.value is failure
    assert not (tmp_path / "table-refused.svg").exists()


def test_table_canvas_theme_publication_and_axis_free_boundary(tmp_path: Path) -> None:
    t = Table.empty(2, 2)
    t.set_cell(0, 0, 9_007_199_254_740_993).set_cell(0, 1, "x")
    t.set_cell(1, 0, Cell.missing().with_display("pending")).set_cell(1, 1, True)
    t.set_column_header(
        0,
        Cell(
            "merged", column_span=2,
            padding=Insets(left=Length.px(3), right=Length.px(7)),
        ),
    )
    t.row_headers(["r0", "r1"])
    t.column_track(0, TrackSize.fixed(240)).column_track(1, TrackSize.fixed(160))
    theme = Theme.publication()
    assert t.theme(theme) is t and t.get_theme() == theme
    assert t.elements() == ()
    for name in (
        "x_limits", "y_limits", "x_ticks", "y_ticks", "x_scale", "y_scale",
        "x_reversed", "y_reversed", "x_tick_format", "y_tick_format",
        "x_tick_generation", "y_tick_generation", "facet_row", "facet_column",
    ):
        assert not hasattr(t, name), name
    with pytest.raises(TypeError):
        t.legend("hidden")
    with pytest.raises(TypeError):
        t.x_tick_text_layout(TextLayout())
    with pytest.raises(DataError, match="no scientific axes"):
        t.copy().aspect("equal").preflight()

    page = lp.Canvas.grid(1, 1).size(900, 600).theme(Theme.publication()).panel(0, 0, t)
    out = page.render()
    texts = _texts(out)
    for expected in ("merged", "9007199254740993", "x", "pending", "true", "r0", "r1"):
        assert expected in texts, (expected, texts)
    page.svg(tmp_path / "table-publication", preserve_text=True)
    assert "merged" in (tmp_path / "table-publication.svg").read_text()
    page.png(tmp_path / "table-publication")
    assert (tmp_path / "table-publication.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
