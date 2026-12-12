"""Standalone measurements through the installed native Text API."""

import pytest

from lichtung_plot import Color, DataError, RenderError, Text, Theme
from lichtung_plot.coordinates import DataCoordinate, DataPosition
from lichtung_plot.errors import CancelledError, DiagnosticKind, OperationPhase
from lichtung_plot.layout import Rect
from lichtung_plot.operation import CancelToken
from lichtung_plot.text import (
    TextBounds, TextEllipsis, TextFit, TextLayout, TextLineMetrics, TextMetrics,
    TextOffset, TextOrientation, TextOverflow, TextRotation, TextRun, TextVisibility,
)


def test_selected_lines_are_frozen_local_geometry():
    text = Text.runs([TextRun.plain("Wide\r", color=Color(50, 90, 120)), "\n\nx"])
    metrics = text.measure()
    assert isinstance(metrics, TextMetrics)
    assert metrics == Text("Wide\n\nx").measure()
    assert metrics == Text.from_markup("Wide<br><br>x", syntax="html").measure()
    assert isinstance(metrics.lines, tuple) and metrics.line_count == 3
    first, blank, last = metrics.lines
    assert all(isinstance(line, TextLineMetrics) for line in metrics.lines)
    assert metrics.first_baseline == first.baseline < blank.baseline < last.baseline
    assert metrics.last_baseline == last.baseline
    assert blank.advance == 0 and blank.ink_bounds is None
    assert first.logical_bounds.width == first.advance
    assert first.logical_bounds.top == metrics.logical_bounds.top == 0
    assert last.logical_bounds.top + last.logical_bounds.height == metrics.height
    assert metrics.height == metrics.logical_bounds.height
    assert isinstance(metrics.ink_bounds, Rect) and isinstance(first.ink_bounds, Rect)
    assert metrics.ink_bounds.width == metrics.width == max(
        first.ink_bounds.width, last.ink_bounds.width,
    )
    placed = TextLayout(
        orientation=TextOrientation.fixed(TextRotation.vertical_up()), offset=TextOffset(7, 9),
    )
    assert text.copy_with(layout=placed).measure() == metrics
    for cls in (TextMetrics, TextLineMetrics):
        with pytest.raises(TypeError):
            cls()
    with pytest.raises(AttributeError):
        metrics.width = 0
    with pytest.raises(AttributeError):
        first.baseline = 0


def test_hidden_empty_and_space_are_distinct():
    hidden = Text("x", layout=TextLayout(visibility=TextVisibility.hidden())).measure()
    assert hidden.is_hidden and hidden.lines == () and hidden.line_count == 0
    assert hidden.first_baseline is hidden.last_baseline is hidden.ink_bounds is None
    assert hidden.logical_bounds == Rect(0, 0, 0, 0)
    assert hidden.width == hidden.height == 0
    empty = Text("").measure()
    spaces = Text("   ").measure()
    for visible in (empty, spaces):
        assert not visible.is_hidden and visible.line_count == 1
        assert visible.first_baseline == visible.last_baseline == visible.lines[0].baseline
        assert visible.ink_bounds is None and visible.width == 0 and visible.height > 0
    assert empty.lines[0].advance == 0
    assert spaces.lines[0].advance == spaces.logical_bounds.width > 0


def test_default_role_and_authored_style_precedence():
    body = Theme.publication().typography.composition.body
    larger = body.copy_with(font_size=body.font_size * 2)
    text = Text("Sample")
    bounds = TextBounds(max_lines=1)
    with Theme.context(Theme.nature()):
        natural = text.measure()
        assert natural.font_size == body.font_size
        assert natural == text.measure(style=body) == text.measure(bounds=bounds)
    changed = text.measure(style=larger, bounds=bounds)
    assert changed.font_size == larger.font_size and changed.width > natural.width
    assert text.copy_with(style=larger).measure(style=body) == changed
    assert text.style is None and text.layout is None


def test_fit_updates_relative_but_not_fixed_run_sizes():
    text = Text.runs([
        TextRun.plain("A", font_size=15), "\n",
        TextRun.span([TextRun.plain("A", relative_size=0.5)], relative_size=1.5),
    ], style=Theme.publication().typography.composition.body.copy_with(font_size=20))
    original = text.measure()
    small = text.copy_with(layout=TextLayout(fit=TextFit.range(10, 10))).measure()
    assert original.font_size == 20 and small.font_size == 10
    assert original.lines[0].advance == original.lines[1].advance
    assert small.lines[0].advance == original.lines[0].advance > small.lines[1].advance


def test_external_limits_intersect_authored_limits_and_allow_retry():
    word = Text("test ").measure()
    narrow = TextBounds(max_width=max(word.width, word.lines[0].advance) + 1)
    text = Text.runs([TextRun.plain("test", color=Color(1, 2, 3)), " test"])
    wrapped = text.measure(bounds=narrow)
    assert text.measure().line_count == 1 and wrapped.line_count == 2
    assert wrapped == text.measure(style=Theme.publication().typography.composition.body, bounds=narrow)
    local = text.copy_with(layout=TextLayout(bounds=narrow))
    for extra in (TextBounds(max_width=4 * narrow.max_width, max_lines=1),
                  TextBounds(max_height=word.height)):
        with pytest.raises(RenderError) as error:
            local.measure(bounds=extra)
        assert error.value.diagnostic.kind is DiagnosticKind.LAYOUT_CONFLICT
        assert error.value.diagnostic.context.operation is OperationPhase.LAYOUT
    assert local.measure() == wrapped and local.layout.bounds == narrow
    capped = TextLayout(bounds=TextBounds(max_lines=1), overflow=TextOverflow(failure="hide"))
    assert text.copy_with(layout=capped).measure(bounds=narrow.copy_with(max_lines=2)).is_hidden
    with pytest.raises(RenderError):
        text.replace_run([1], "test").measure(bounds=narrow)


@pytest.mark.parametrize("policy, pieces", [
    ("relations", ("12=", "333")),
    ("binary", ("12+", "333")),
    ("relations_and_binary", ("12+", "34=", "567")),
])
def test_math_breaks_only_affect_narrow_measurement(policy, pieces):
    source = "".join(pieces)
    formula = Text.math(source)
    enabled = Text.runs([TextRun.math(source, math_breaks=policy)])
    assert enabled.math_breaks == policy
    assert enabled.measure() == formula.measure()
    parts = [Text.math(piece).measure() for piece in pieces]
    narrow = TextBounds(max_width=max(max(p.width, p.lines[0].advance) for p in parts) + 1)
    with pytest.raises(RenderError):
        formula.measure(bounds=narrow)
    wrapped = enabled.measure(bounds=narrow)
    assert wrapped == Text.math(r"\allowbreak ".join(pieces)).measure(bounds=narrow)
    assert [line.advance for line in wrapped.lines] == [p.lines[0].advance for p in parts]
    assert enabled.source == enabled.semantic_text() == source


def test_math_direction_is_independent_of_paragraph_and_keeps_line_order():
    source = "12<345"
    paragraph = TextLayout(direction="right_to_left")
    default = Text.math(source, layout=paragraph)
    assert default.math_direction == "left_to_right"
    assert default.measure() == Text.math(source).measure()
    rtl = Text.math(source, math_direction="right_to_left", math_breaks="relations")
    assert rtl.measure() == Text.math("345>12").measure()
    assert rtl.copy_with(layout=paragraph).measure() == rtl.measure()
    first = Text.math(">12").measure()
    last = Text.math("345").measure()
    narrow = TextBounds(max_width=max(first.width, first.lines[0].advance, last.width, last.lines[0].advance) + 1)
    wrapped = rtl.measure(bounds=narrow)
    assert wrapped.line_count == 2 and wrapped.lines[0] == first.lines[0]
    assert wrapped.lines[1].advance == last.lines[0].advance
    xml = '<math dir="rtl"><mn>12</mn><mo>&lt;</mo><mn>345</mn></math>'
    imported = Text.from_markup(xml, syntax="mathml").copy_with(math_breaks="relations")
    assert imported.measure(bounds=narrow) == wrapped
    assert rtl.source == rtl.semantic_text() == imported.semantic_text() == source


def test_grapheme_across_runs_and_conflicting_style():
    accent = "\u0301"
    split = Text.runs(["e", accent])
    assert split.measure() == Text("e" + accent).measure()
    conflict = Text.runs(["e", TextRun.plain(accent, color=Color(30, 80, 120))])
    with pytest.raises(DataError, match=r"grapheme.*0\.\.3"):
        conflict.measure()
    assert conflict.replace_run([1], accent).measure() == split.measure()


def test_ellipsis_measures_selected_view_and_validates_marker_on_demand():
    first = TextRun.plain("A", font_size=21)
    text = Text.runs([first, "\nB"])
    overflow = TextOverflow(ellipsis=TextEllipsis("end", marker="-", max_lines=None))
    bounded = TextBounds(max_lines=1)
    authored = text.copy_with(layout=TextLayout(overflow=overflow))
    assert authored.measure(bounds=bounded) == Text.runs([first, "-"]).measure()
    assert authored.source == "A\nB" and authored.measure() == text.measure()
    bad = overflow.copy_with(ellipsis=overflow.ellipsis.copy_with(marker="\t"))
    retry = text.copy_with(layout=TextLayout(overflow=bad))
    with pytest.raises(DataError, match=r"ellipsis marker.*U\+0009"):
        retry.measure(bounds=bounded)
    assert retry.measure() == text.measure()


def test_standalone_context_and_hidden_source_validation():
    zero, one = DataCoordinate.numeric(0), DataCoordinate.numeric(1)
    direction = TextOrientation.data_direction(DataPosition(x=zero, y=zero), DataPosition(x=one, y=one))
    for layout, reason in (
        (TextLayout(fit=TextFit.fixed(grouping="uniform")), "group"),
        (TextLayout(orientation=TextOrientation.automatic_ticks([TextRotation(0)])), "tick group"),
        (TextLayout(orientation=direction), "axes"),
        (TextLayout(overflow=TextOverflow(ellipsis=TextEllipsis("end", distinct=True))), "group"),
    ):
        with pytest.raises(DataError, match=reason):
            Text("x", layout=layout).measure()
    hidden = TextLayout(visibility=TextVisibility.hidden())
    with pytest.raises(DataError, match=r"U\+0009"):
        Text("bad\t", layout=hidden).measure()
    with pytest.raises(DataError, match=r"run \[1\]") as error:
        Text.runs(["x", TextRun.math(r"\frac{a}")], layout=hidden).measure()
    assert error.value.diagnostic.kind is DiagnosticKind.PARSE


def test_keyword_only_cancellation_and_retry():
    text = Text("value")
    body = Theme.publication().typography.composition.body
    token = CancelToken()
    token.cancel()
    for options in ({}, {"bounds": TextBounds(max_lines=1)}, {"style": body}):
        with pytest.raises(CancelledError):
            text.measure(cancel=token, **options)
    assert text.measure(cancel=CancelToken()) == text.measure()
    with pytest.raises(TypeError):
        text.measure(body)
    for invalid in ({"style": TextRun.plain("x")}, {"bounds": Rect(0, 0, 1, 1)}, {"cancel": True}):
        with pytest.raises(TypeError):
            text.measure(**invalid)
