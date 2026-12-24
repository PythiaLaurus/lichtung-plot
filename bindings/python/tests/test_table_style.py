"""Python table style declarations and Cell.copy_with semantics."""

import pytest

import lichtung_plot as lp
from lichtung_plot import Color, DataError
from lichtung_plot.layout import Insets, Length
from lichtung_plot.plots import Cell, CellStyle
from lichtung_plot.style import Stroke


def test_omitting_a_cell_border_preserves_it_while_none_and_false_are_distinct() -> None:
    stroke = Stroke(Color(17, 34, 51), width=1.5)
    style = CellStyle(left=stroke)
    assert style.copy_with(fill=False).left == stroke
    assert style.copy_with(left=None).left is None
    assert style.copy_with(left=False).left is False


def test_cell_clear_display_reaches_table_rendering_readback_and_value_edit() -> None:
    t = lp.table(rows=[["old", 3], ["row", 4]])
    original = t.cell(0, 0)
    shown = original.copy_with(display="override", style=CellStyle(alignment="end"))
    t.set_cell(0, 0, shown)
    cleared = t.cell(0, 0).copy_with(display=None)
    assert cleared.display is None and cleared.source == original.source
    assert cleared.display_text.source == "old" and cleared.style == shown.style
    t.set_cell(0, 0, cleared)
    readback = t.cell(0, 0)
    assert readback.display is None and readback.display_text.source == "old"
    assert readback.value == "old" and readback.source == original.source
    svg = t.render().encode("svg", preserve_text=True)
    assert b"old" in svg and b"override" not in svg
    copied = readback.copy_with(value=9)
    assert copied.display is None and copied.value == 9
    assert copied.source != original.source
    t.set_cell(0, 0, readback.copy_with())
    assert t.cell(0, 0).display is None and t.cell(0, 0).source == original.source
    t.set_cell_value(0, 0, 7)
    edited = t.cell(0, 0)
    assert edited.value == 7 and edited.display is None
    assert edited.display_text.source == "7" and edited.source != original.source
    assert b">7<" in t.render().encode("svg", preserve_text=True)


def test_table_style_scopes_readback_validation_and_render() -> None:
    padding = Insets.symmetric(horizontal=Length.px(4), vertical=Length.px(2))
    table_style = CellStyle(fill=Color.hex("#eeeeee"), padding=padding)
    row_style = CellStyle(alignment="center", top=False)
    column_style = CellStyle(alignment="end", border=Stroke(Color.hex("#112233"), width=2))
    cell_style = CellStyle(
        alignment="start", fill=False, left=Stroke(Color.hex("#abcdef"), width=1)
    )
    t = lp.table(rows=[["A", 3], ["B", 2]]).table_style(table_style)
    t.row_style(1, row_style).column_style(1, column_style)
    t.set_cell(0, 0, t.cell(0, 0).copy_with(style=cell_style))
    t.set_column_header(1, Cell("n", style=CellStyle(alignment="center")))
    t.set_row_header(0, Cell("r0").copy_with(style=CellStyle(alignment="start")))
    assert t.get_table_style() == table_style
    assert t.get_row_style(1) == row_style and t.get_row_style(0) is None
    assert t.get_column_style(1) == column_style and t.get_column_style(0) is None
    assert t.cell(0, 0).style == cell_style and t.cell(0, 0).padding is None
    assert t.column_header(1).style.alignment == "center"
    assert t.row_header(0).style.alignment == "start"
    svg = t.render().encode("svg", preserve_text=True).lower()
    assert b"#eeeeee" in svg and b"#112233" in svg and b"#abcdef" in svg

    original = t.cell(0, 0).source
    t.set_cell(0, 0, t.cell(0, 0).copy_with(style=CellStyle()))
    assert t.cell(0, 0).style == CellStyle() and t.cell(0, 0).source == original
    t.set_cell(0, 0, t.cell(0, 0).copy_with(style=None))
    assert t.cell(0, 0).style is None and t.cell(0, 0).source == original
    padded = t.cell(0, 1).copy_with(padding=padding)
    assert padded.style is not None and padded.copy_with(padding=None).style is None

    bad = CellStyle(padding=Insets(left=Length.short_side(1)))
    with pytest.raises(DataError):
        t.table_style(bad)
    assert t.get_table_style() == table_style
    with pytest.raises(DataError):
        t.row_style(99, CellStyle())
    with pytest.raises(DataError):
        t.column_style(99, CellStyle())


def test_table_style_reentry_rejects_stale_edits() -> None:
    t = lp.table(rows=[["old", 1]])

    class ReentrantIndex:
        def __index__(self) -> int:
            t.set_cell(0, 0, "inner")
            return 0

    with pytest.raises(RuntimeError, match="stale edit"):
        t.row_style(ReentrantIndex(), CellStyle(alignment="center"))
    assert t.cell(0, 0).value == "inner" and t.get_row_style(0) is None
