"""Standalone and placed measurement through the installed native API."""

import pytest

from lichtung_plot import DataError, Element, Layer, Text, Theme, coefficient, line_path, scatter
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, LayerSlot, MemberKey
from lichtung_plot.errors import CancelledError
from lichtung_plot.layout import Rect
from lichtung_plot.operation import CancelToken
from lichtung_plot.text import (
    PathFraction, PathTextUnit, TextBounds, TextLayout, TextMetrics, TextOverflow, TextRun, TextTarget,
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
    assert first.path is None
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


def test_live_path_label_retains_native_route_and_frozen_member_pens():
    plot = line_path(x=[0., 1., 1., 0.], y=[1., 1., 2., 2.], group=["a", "a", "b", "b"])
    route = plot.element_ref(LayerSlot.PRIMARY)
    label = Text.runs(["Q", TextRun.subscript("i")], alt="flow")
    assert plot.pathtext(route, label, align="center", at=PathFraction(0.5), upright=True,
                         bend=True, repeat_groups=True, name="river") is plot
    layer = plot.element_ref("river")
    ref = plot.element_ref(parent=layer, role=ElementRole.PATH_TEXT)
    decl = plot.read_element(ref).get_path_text()
    assert decl.bend is True
    assert decl.carrier == plot.element_ref(parent=route, role=ElementRole.LINE)
    assert decl.text == label and decl.at == PathFraction(0.5)
    out = plot.render()
    before = out.text_metrics(ref.group("b"))
    assert before.path == before.lines[0].path
    assert before.path.is_flipped and not out.text_metrics(ref.group("a")).path.is_flipped
    units = before.path.units
    assert isinstance(units, tuple) and isinstance(units[0], PathTextUnit)
    assert sum(u.advance for u in units) == pytest.approx(before.lines[0].advance)
    plot.edit_elements(ref, text="New")
    assert plot.read_element(ref).get_path_text().text == Text("New")
    assert out.text_metrics(ref.group("b")) == before


def test_independent_track_binds_its_own_columns_and_preserves_line_assignments():
    pd = pytest.importorskip("pandas")
    main = pd.DataFrame({"x": [0., 10.], "y": [0., 10.], "main_only": [1., 2.]})
    plot = scatter(main, x="x", y="y")
    track = pd.DataFrame({"x": [1., 9., None, 1., 9.], "y": [2., 2., None, 8., 8.]}, dtype="Float64")
    with pytest.raises(TypeError):
        plot.pathtext(text="wrong", x="x", y="y")
    with pytest.raises(KeyError):
        plot.pathtext(text="wrong", data=track, x="x", y="main_only", name="track")
    plot.pathtext(text="upper\nlower", data=track, x="x", y="y", line_parts=[1, 0], bend=True, name="track")
    layer = plot.element_ref("track")
    assert isinstance(plot.read_element(layer), Layer)
    ref = plot.element_ref(parent=layer, role=ElementRole.PATH_TEXT)
    leaf = plot.read_element(ref)
    assert isinstance(leaf, Element) and leaf.get_path_text().carrier == "layer_xy"
    assert leaf.get_path_text().bend is True
    assert list(leaf.values(DataRole.X)) == [1., 9., None, 1., 9.]
    assert leaf.values(DataRole.X).info.source != plot.data(DataRole.X).info.source
    metrics = plot.render().text_metrics(layer)
    assert metrics.path is None
    assert tuple(line.path.part for line in metrics.lines) == leaf.get_path_text().line_parts == (1, 0)


def test_significance_index_does_not_alias_a_boolean_to_a_declaration():
    plot = coefficient(term=["A", "B"], estimate=[1., 2.]).source_rows([42, 17])
    plot.significance_attached(target_value="B", mark="*")
    marks = plot.element_ref(parent=plot.element_ref(), role=ElementRole.SIGNIFICANCE)
    out = plot.render()
    assert out.text_metrics(marks.member(MemberKey.index([0]))) == out.text_metrics(marks.row_id(17))
    with pytest.raises(TypeError, match="Boolean"):
        MemberKey.index([False])


def test_bounds_only_uses_publication_body_even_inside_a_theme_context():
    body = Theme.publication().typography.composition.body
    larger = body.copy_with(font_size=body.font_size * 2)
    text = Text("Sample")
    bounds = TextBounds(max_lines=1)
    with Theme.context(Theme.nature()):
        assert text.measure(bounds=bounds).font_size == body.font_size
        assert text.measure(style=larger, bounds=bounds).font_size == larger.font_size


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
