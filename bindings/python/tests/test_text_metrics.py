"""Standalone and placed measurement through the installed native API."""

import pytest

from lichtung_plot import Element, Layer, Text, Theme, coefficient, scatter
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, MemberKey
from lichtung_plot.text import TextBounds


def test_independent_track_binds_its_own_columns_and_preserves_line_assignments():
    pd = pytest.importorskip("pandas")
    main = pd.DataFrame({"x": [0., 10.], "y": [0., 10.], "main_only": [1., 2.]})
    plot = scatter(main, x="x", y="y")
    track = pd.DataFrame({"x": [1., 9., None, 1., 9.], "y": [2., 2., None, 8., 8.]}, dtype="Float64")
    with pytest.raises(TypeError):
        plot.pathtext(text="wrong", x="x", y="y")
    with pytest.raises(KeyError):
        plot.pathtext(text="wrong", data=track, x="x", y="main_only", name="track")
    plot.pathtext(text="upper\nlower", data=track, x="x", y="y", line_parts=[1, 0], name="track")
    layer = plot.element_ref("track")
    assert isinstance(plot.read_element(layer), Layer)
    ref = plot.element_ref(parent=layer, role=ElementRole.PATH_TEXT)
    leaf = plot.read_element(ref)
    assert isinstance(leaf, Element) and leaf.get_path_text().carrier == "layer_xy"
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
