"""Standalone and placed measurement through the installed native API."""

import pytest

from lichtung_plot import DataError, RenderError, Text, Theme, coefficient, scatter
from lichtung_plot.elements import ElementRole, MemberKey
from lichtung_plot.errors import CancelledError, DiagnosticKind, OperationPhase
from lichtung_plot.layout import Rect
from lichtung_plot.operation import CancelToken
from lichtung_plot.text import (
    TextBounds, TextLayout, TextMetrics, TextOverflow, TextRun, TextTarget, TextVisibility,
)


def test_selected_lines_are_frozen_local_geometry():
    metrics = Text.runs([TextRun.plain("Wide\r"), "\n\nx"]).measure()
    assert isinstance(metrics.lines, tuple)
    first, blank, last = metrics.lines
    assert metrics.first_baseline == first.baseline < blank.baseline < last.baseline
    assert metrics.last_baseline == last.baseline
    assert blank.advance == 0 and blank.ink_bounds is None
    assert isinstance(first.ink_bounds, Rect)
    assert first.page_baseline is None
    assert metrics.page_logical_bounds is metrics.page_ink_bounds is metrics.visible_bounds is None
    with pytest.raises(AttributeError):
        first.baseline = 0


def test_output_reads_native_metrics_with_typed_targets_and_immutable_baselines():
    clip = TextLayout(bounds=TextBounds(max_width=0), overflow=TextOverflow(failure="clip"))
    plot = scatter(x=[1., 2.], y=[3., 4.]).title("Sample").caption("Source", layout=clip)
    out = plot.render()
    target = TextTarget.title()
    title = out.text_metrics(target)
    assert isinstance(title, TextMetrics)
    assert isinstance(title.page_logical_bounds, Rect)
    assert isinstance(title.visible_bounds, Rect)
    line, = title.lines
    segment = line.page_baseline
    assert isinstance(segment, tuple) and all(isinstance(point, tuple) for point in segment)
    (x0, y0), (x1, y1) = segment
    assert y0 == y1 and x1 - x0 == pytest.approx(line.advance)
    clipped = out.text_metrics(TextTarget.caption())
    assert isinstance(clipped.page_ink_bounds, Rect) and clipped.visible_bounds is None
    with pytest.raises(DataError):
        out.text_metrics(TextTarget.subtitle())
    with pytest.raises(TypeError):
        out.text_metrics("title")
    assert out.text_metrics(target) == title


def test_significance_index_does_not_alias_a_boolean_to_a_declaration():
    plot = coefficient(term=["A", "B"], estimate=[1., 2.]).source_rows([42, 17])
    plot.significance_attached(target_value="B", mark="*")
    marks = plot.element_ref(parent=plot.element_ref(), role=ElementRole.SIGNIFICANCE)
    out = plot.render()
    assert out.text_metrics(marks.member(MemberKey.index([0]))) == out.text_metrics(marks.row_id(17))
    with pytest.raises(TypeError, match="Boolean"):
        MemberKey.index([False])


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
