"""Authored text stays native across typed owner and annotation boundaries."""

import pytest

import lichtung_plot as lp
from lichtung_plot.elements import PlotTextAnnotation
from lichtung_plot.formatting import NumericExplanation
from lichtung_plot.layout import PanelPath, TextPanel
from lichtung_plot.plots import HeatmapNullRowAnnotation, WaterfallLabels
from lichtung_plot.text import TextLayout, TextPosition, TextRun, TextTarget


def scatter():
    return lp.scatter(x=[1, 2], y=[2, 3])


@pytest.mark.parametrize("make", [scatter, lambda: lp.Canvas.grid(1, 1)])
def test_native_prose_preserves_presence_and_separate_instructions(make):
    owner = make()
    assert owner.get_title() is None
    style = lp.Theme.publication().typography.root.title
    layout = TextLayout(alignment="end")
    heading = lp.Text.from_markup("rate $x$", syntax="mathtext", alt="rate", style=style, layout=layout)
    assert owner.title(heading).subtitle("").caption(lp.Text.runs([])) is owner
    assert owner.get_subtitle() == lp.Text("")
    assert owner.get_caption() == lp.Text.runs([])
    stored = owner.get_title()
    copy = owner.copy()
    assert owner.title("$x$").get_title() == lp.Text("$x$", style=style, layout=layout)
    assert owner.title(heading, layout=None).get_title() == heading.copy_with(layout=None)
    assert owner.title(heading, style=None, layout=TextLayout()).get_title() == heading.copy_with(
        style=None, layout=TextLayout(),
    )
    assert stored == copy.get_title() == heading
    before = owner.get_title()
    with pytest.raises(TypeError):
        owner.title("must not commit", style=style, layout=False)
    with pytest.raises(TypeError):
        owner.title(None)
    assert owner.get_title() == before


def test_plot_family_specific_authored_labels():
    t = lp.Text.runs(["H", TextRun.subscript("2"), "O"], alt="water")
    sc = scatter()
    line = lp.line(x=[1, 2], y=[2, 3])
    assert sc.point_size_label(t).get_point_size_label() == t
    assert line.line_width_label(t).get_line_width_label() == t
    with pytest.raises(TypeError):
        sc.point_size_label(TextRun.math("x"))
    assert sc.get_point_size_label() == t
    assert NumericExplanation.text(t).get_text() == t


def test_header_anchors_and_text_panel():
    title = lp.Text.math("x", alt="equation")
    body = lp.Text.from_markup("**bold**", syntax="markdown")
    panel = TextPanel(title, body)
    assert panel.get_title() == title and panel.get_body() == body
    canvas = lp.Canvas.grid(2, 2)
    assert canvas.panel(0, 0, panel) is canvas
    canvas.column_header(0, 2, title).row_header(0, 2, body).row_title(1, "")
    assert canvas.get_row_header(0) == body and canvas.get_row_header(1) is None
    assert canvas.get_row_title(1) == lp.Text("") and canvas.get_row_title(0) is None
    with pytest.raises(TypeError):
        canvas.get_row_title(True)
    with pytest.raises(lp.DataError):
        canvas.column_header(1, 1, lp.Text.math(r"\bad"))
    assert canvas.get_column_header(0) == title and canvas.get_column_header(1) is None
    with pytest.raises(lp.DataError):
        canvas.panel(1, 1, title=title, body=lp.Text.math(r"\bad"))
    assert canvas.panel(1, 1, title=title, body=body) is canvas

    for target in (TextTarget.column_header, TextTarget.row_header, TextTarget.row_title):
        with pytest.raises(TypeError):
            target(True)
        with pytest.raises(OverflowError):
            target(-1)

    out = canvas.name_panel(0, 0, "notes").render()
    assert out.text_metrics(TextTarget.row_title(row=1)).line_count == 1
    for target in (TextTarget.column_header, TextTarget.row_header):
        assert out.text_metrics(target(0)).page_ink_bounds is not None
        with pytest.raises(lp.DataError):
            out.text_metrics(target(1))
    notes = PanelPath.root().panel("notes")
    heading = out.text_metrics(TextTarget.text_panel_title(), panel=notes)
    assert heading != out.text_metrics(TextTarget.text_panel_body(), panel=notes)


def test_panel_text_targets_select_the_declaring_panel_and_slot():
    for target in (TextTarget.facet_strip, TextTarget.panel_annotation):
        with pytest.raises(TypeError):
            target(True)
        with pytest.raises(OverflowError):
            target(-1)

    key = PanelPath.root().facet("B")
    heat = lp.heatmap(x=["a", "a"], y=["r", "r"], fill=[1., 2.]).facet_column(["A", "B"])
    fmt = lp.NumericFormat(explanation=NumericExplanation.text(lp.Text.math("m")))
    out = heat.annotations(True).cell_value_format(fmt).size(980, 420).render()
    strip = out.text_metrics(TextTarget.facet_strip(index=0), panel=key)
    explanation = out.text_metrics(TextTarget.value_explanation(), panel=key)
    assert strip.visible_bounds is not None and explanation.visible_bounds is not None
    assert strip != explanation
    with pytest.raises(lp.DataError):
        out.text_metrics(TextTarget.value_explanation())

    notes = scatter().text_annotation(TextPosition.corner("top_left"), "first")
    notes.text_annotation(TextPosition.corner("bottom_right"), lp.Text.math("b"))
    out = notes.render()
    assert out.text_metrics(TextTarget.panel_annotation(index=1)) != out.text_metrics(
        TextTarget.panel_annotation(0)
    )


def test_native_annotations_and_waterfall_values():
    t = lp.Text.runs(["rate ", TextRun.math("x", alt="x")])
    position = TextPosition.corner("top_left")
    note = PlotTextAnnotation(position, t)
    assert note.get_text() == t
    p = scatter()
    assert p.text_annotation(note) is p
    with pytest.raises(TypeError):
        p.text_annotation(note, "extra")
    with pytest.raises(lp.DataError) as error:
        p.text_annotation(position, lp.Text.math(r"α+\bad"))
    assert error.value.diagnostic.context.span.start == 3
    row = HeatmapNullRowAnnotation("r2", t)
    heat = lp.heatmap(x=["a", "a"], y=["r1", "r2"], fill=[2, None])
    assert heat.heatmap_null_row_annotation(row) is heat
    with pytest.raises(TypeError):
        heat.heatmap_null_row_annotation(row, layout=None)
    labels = WaterfallLabels(t, "")
    waterfall = lp.waterfall(category=["a", "b"], delta=[1., 2.], base=4)
    assert waterfall.total_labels(labels) is waterfall
    with pytest.raises(TypeError):
        waterfall.total_labels(labels, "extra")
