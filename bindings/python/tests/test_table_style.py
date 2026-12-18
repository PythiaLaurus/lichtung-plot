"""Python table style declarations and Cell.copy_with semantics."""

import pytest

import lichtung_plot as lp
from lichtung_plot import Color, DataError, Text, Theme
from lichtung_plot.layout import Insets, Length
from lichtung_plot.plots import Cell, CellSide, CellStyle
from lichtung_plot.style import Paint, Stroke


def test_cell_style_and_cell_copy_with_omission_none_false_and_source() -> None:
    padding = Insets(left=Length.px(3), right=Length.px(7))
    text_style = Theme.publication().typography.composition.body
    fill = Paint.solid(Color(23, 112, 201))
    border = Stroke(Color(240, 59, 99), width=2)
    left = Stroke(Color(17, 34, 51), width=1.5)
    style = CellStyle(
        text_style=text_style,
        alignment="end",
        padding=padding,
        fill=fill,
        border=border,
        top=False,
        edges={CellSide.LEFT: left},
    )
    assert style.copy_with() == style
    assert (style.text_style, style.alignment, style.padding, style.fill) == (
        text_style, "end", padding, fill,
    )
    assert (style.top, style.right, style.bottom, style.left) == (
        False, border, border, left,
    )
    assert style.get_edge(CellSide.BOTTOM) == border
    assert style.edge(CellSide.RIGHT, False).right is False
    cleared = style.copy_with(
        text_style=None, alignment=None, padding=None, fill=None, border=None,
    )
    assert cleared == CellStyle()
    disabled = cleared.copy_with(fill=False, left=False)
    assert (disabled.fill, disabled.left, disabled.right) == (False, False, None)
    with pytest.raises(ValueError):
        CellStyle(alignment="middle")

    cell = Cell("old", display=Text("shown"), style=style, column_span=2, padding=padding)
    source = cell.source
    copied = cell.copy_with()
    assert copied.value == "old" and copied.display == Text("shown")
    assert copied.style == style and copied.get_span() == (1, 2)
    assert copied.source == source

    restyled = cell.copy_with(
        row_span=2, column_span=None, style=CellStyle(alignment="center"), padding=None,
    )
    assert restyled.get_span() == (2, 1)
    assert restyled.style.alignment == "center" and restyled.padding is None
    assert restyled.source == source
    repadded = cell.copy_with(padding=Insets(left=Length.px(1)))
    assert repadded.padding == Insets(left=Length.px(1))
    assert repadded.style.alignment == "end" and repadded.source == source

    empty = cell.copy_with(style=CellStyle())
    assert empty.style == CellStyle() and empty.source == source
    cleared_style = cell.copy_with(style=None)
    assert cleared_style.style is None and cleared_style.padding is None
    assert cleared_style.value == "old" and cleared_style.source == source

    missing = cell.copy_with(value=None)
    boolean = cell.copy_with(value=False)
    assert missing.value is None and missing.source != source
    assert boolean.value is False and boolean.source != source
    assert missing.display == Text("shown") and missing.style == style

    cleared_display = cell.copy_with(display=None)
    assert cleared_display.display is None
    assert cleared_display.display_text.source == "old"
    assert cleared_display.source == source and cleared_display.style == style
    replaced_display = cell.copy_with(display="other")
    assert replaced_display.display == Text("other")
    assert replaced_display.source == source
    with pytest.raises(DataError):
        cell.copy_with(row_span=0)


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
