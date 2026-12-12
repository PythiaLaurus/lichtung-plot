"""Standalone measurement through the installed native Text API."""

import pytest

from lichtung_plot import RenderError, Text, Theme
from lichtung_plot.errors import CancelledError, DiagnosticKind, OperationPhase
from lichtung_plot.layout import Rect
from lichtung_plot.operation import CancelToken
from lichtung_plot.text import TextBounds, TextLayout, TextRun, TextVisibility


def test_selected_lines_are_frozen_local_geometry():
    metrics = Text.runs([TextRun.plain("Wide\r"), "\n\nx"]).measure()
    assert isinstance(metrics.lines, tuple)
    first, blank, last = metrics.lines
    assert metrics.first_baseline == first.baseline < blank.baseline < last.baseline
    assert metrics.last_baseline == last.baseline
    assert blank.advance == 0 and blank.ink_bounds is None
    assert isinstance(first.ink_bounds, Rect)
    with pytest.raises(AttributeError):
        first.baseline = 0


def test_hidden_baselines_are_absent_rather_than_zero():
    hidden = Text("x", layout=TextLayout(visibility=TextVisibility.hidden())).measure()
    assert hidden.is_hidden and hidden.lines == ()
    assert hidden.first_baseline is hidden.last_baseline is None
    assert Text("").measure().first_baseline is not None


def test_bounds_only_uses_publication_body_even_inside_a_theme_context():
    body = Theme.publication().typography.composition.body
    larger = body.copy_with(font_size=body.font_size * 2)
    text = Text("Sample")
    bounds = TextBounds(max_lines=1)
    with Theme.context(Theme.nature()):
        assert text.measure(bounds=bounds).font_size == body.font_size
        assert text.measure(style=larger, bounds=bounds).font_size == larger.font_size


def test_external_limits_report_layout_failure_and_allow_retry():
    text = Text("one\ntwo", layout=TextLayout(bounds=TextBounds(max_lines=2)))
    with pytest.raises(RenderError) as error:
        text.measure(bounds=TextBounds(max_lines=1))
    assert error.value.diagnostic.kind is DiagnosticKind.LAYOUT_CONFLICT
    assert error.value.diagnostic.context.operation is OperationPhase.LAYOUT
    assert text.measure().line_count == 2


def test_keyword_only_cancellation_and_retry():
    text = Text("value")
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        text.measure(cancel=token)
    assert text.measure(cancel=CancelToken()).line_count == 1
    with pytest.raises(TypeError):
        text.measure(Theme.publication().typography.composition.body)
    with pytest.raises(TypeError):
        text.measure(bounds=Rect(0, 0, 1, 1))
