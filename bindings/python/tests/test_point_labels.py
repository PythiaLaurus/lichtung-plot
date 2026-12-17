"""Original per-observation labels at Python's foreign and typed input boundaries."""

import pytest

import lichtung_plot as lp
from lichtung_plot.data import CategoryValues, DataRole as R, MemberAddressKind, TextValues
from lichtung_plot.elements import ElementRole
from lichtung_plot.text import TextLayout


def test_mixed_text_import_keeps_tree_and_null_slots_across_rebinding():
    literal = lp.Text(r"\bad", alt="literal")
    values = [literal, "$x_2$", None, ""]
    plot = lp.scatter(x=[0, 1, 2, 3], y=[1, 2, 3, 4])
    layout = TextLayout(alignment="end")
    plot.labels_at(values, syntax="mathtext", layout=layout, color=lp.Color(1, 2, 3), alpha=.25)
    values.clear()
    child = plot.element_ref(parent=plot.element_ref(), role=ElementRole.DATA_LABEL)
    node = plot.read_element(child)
    options = node.get_point_labels()
    assert options.layout == layout and options.alpha == .25 and options.color == lp.Color(1, 2, 3)
    labels = node.values(R.LABELS)
    assert labels[0] == literal and labels[1].markup_source == ("mathtext", "$x_2$")
    assert not labels.is_valid(2) and labels[3].markup_source == ("mathtext", "")
    plot.labels_at(labels.value, syntax="math")
    assert list(plot.data(R.LABELS)) == list(labels)


def test_recipe_text_values_keep_native_trees_across_member_selection_and_reuse():
    term = lp.Text.math("x_2", alt="second")
    source = lp.scatter(x=[0, 1], y=[2, 3]).source_rows([19, 73])
    recipe = source.labels_at([term, None], syntax="math").get_recipe()
    key = ("formula", 2**81)
    recipe.set_selector("plot.labels_at.values", key=key)
    inputs = {"x": [1, 0, 2], "y": [3, 2, 1], "source_rows": [73, 19, 904]}

    def rebuild(values):
        return recipe.build({**inputs, "labels_at": {key: values}}).data(R.LABELS)

    labels = rebuild((None, term, r"\bad"))
    assert labels.info.selector.key == key and labels.source_rows == (73, 19, 904)
    assert isinstance(labels.value, TextValues)
    assert list(rebuild(labels.value)) == [None, term, lp.Text(r"\bad")]
    with pytest.raises(lp.DataError, match="TextValues"):
        rebuild([None, "x", "y"])


def test_mixed_import_reports_original_record_and_span_without_partial_commit():
    plot = lp.scatter(x=[2, 0], y=[1, 3]).source_rows([74, 82]).labels_at(["a", "b"])
    original = plot.data(R.LABELS).info.reference
    with pytest.raises(lp.DataError) as error:
        plot.labels_at([lp.Text("ok"), r"α+\bad"], syntax="math")
    context = error.value.diagnostic.context
    assert context.role is R.LABELS and context.member.kind is MemberAddressKind.ROW_ID
    assert context.member.value == 82 and (context.span.start, context.span.end) == (3, 7)
    with pytest.raises(lp.DataError) as shape:
        plot.labels_at([lp.Text("ok"), None, r"\bad"], syntax="math")
    assert shape.value.diagnostic.details.expected == (2,)
    with pytest.raises(TypeError, match=r"labels_at\[1\]"):
        plot.labels_at([lp.Text("a"), 1])
    assert list(plot.data(original)) == ["a", "b"]


def test_point_layer_routes_keep_local_sources_targets_and_recipe_rebindings():
    pd = pytest.importorskip("pandas")
    from lichtung_plot.data import DataRole as R
    from lichtung_plot.layout import FacetCell, FacetKey, PanelPath

    host = lp.line(x=[0., 5., 0., 5.], y=[1., 2., 1., 2.]).facet_column(["B", "B", "all", "all"]).size(900, 500)
    frame = pd.DataFrame({
        "u": [2., 3., 4.], "v": [4., 91., 6.],
        "site": ["B", "all", "B"], "note": ["a", "b", "c"],
    })
    before = host.render().encode("svg", preserve_text=True)
    for bad in (
        {"facet": "Z"}, {"facet": "B", "split": "site"},
        {"split_row": "site"}, {"split": [None, "B", "B"]},
        {"target": "all", "split": "site"},
    ):
        with pytest.raises((KeyError, ValueError, TypeError, lp.DataError)):
            host.point_layer(frame, x="u", y="v", **bad)
    assert host.render().encode("svg", preserve_text=True) == before

    host.point_layer(frame, x="u", y="v", labels="note", split="site",
                     legend_label="probe", radius=5)
    panel = PanelPath.root().facet("B")
    layer = host.read_element(host.element_ref(0, panel=panel))
    assert layer.get_point_target() is None
    assert list(layer.values(R.SPLIT)) == ["B", "all", "B"]
    assert layer.values(R.SPLIT).info.source == layer.values(R.X).info.source
    assert list(layer.get_point_split().get_wrap()) == ["B", "all", "B"]

    targets = lp.line(x=[0., 5.], y=[1., 2.]).facet_column(["B", "all"])
    targets.point_layer(x=[1.], y=[3.], facet=FacetKey.raw("all"))
    facet_layer = targets.read_element(targets.element_ref(0, panel=PanelPath.root().facet("all")))
    assert facet_layer.get_point_target() == FacetCell.single("all")
    targets.point_layer(x=[1.], y=[3.], target="all")
    broadcast = targets.read_element(targets.element_ref(1, panel=PanelPath.root().facet("B")))
    assert broadcast.get_point_target() == "all"

    bar = lp.horizontal_bar(category=["a", "b"], estimate=[4., 8.]).facet_grid(["N", "S"], ["a", "b"]).size(1100, 800)
    table = pd.DataFrame({"key": ["b", "a"], "val": [7., 3.], "reg": ["S", "N"], "col": ["b", "a"]})
    with pytest.raises((lp.DataError, KeyError)):
        bar.point_layer(table, category="key", value="val", split_row="reg", split_column=["a", "a"])
    bar.point_layer(table, category="key", value="val", split_row="reg", split_column="col")
    point = bar.read_element(bar.element_ref(0, panel=PanelPath.root().facet("S", "b")))
    row, column = point.get_point_split().get_grid()
    assert list(row) == ["S", "N"] and list(column) == ["b", "a"]
    assert list(point.values(R.SPLIT)) == ["S", "N"]
    assert list(point.values(R.FACET_COLUMN)) == ["b", "a"]

    recipe = host.get_recipe()
    replacement = pd.DataFrame({
        "u": [2., 3., 4.], "v": [8., 7., 6.],
        "site": ["all", "B", "all"], "note": ["x", "y", "z"],
    })
    rebuilt = recipe.build({
        "x": [0., 5., 0., 5.], "y": [1., 2., 1., 2.],
        "facet_column": ["B", "B", "all", "all"], "points": replacement,
    })
    assert rebuilt.render().width > 0


def test_line_appends_only_complete_local_bindings_and_keeps_legacy_categories():
    pl = pytest.importorskip("polars")
    source = pl.DataFrame({"x": [2., 1.], "y": [2., 4.], "eq": ["x_1", None]})
    line = lp.line(x=[1, 2, 3], y=[3, 4, 5]).source_rows([30, 40, 50])
    with pytest.raises(TypeError, match="mutually exclusive"):
        line.point_layer(source, x="x", y="y", labels="eq", labels_at="eq")
    with pytest.raises(lp.DataError):
        line.point_layer(source, x="x", y="y", labels_at=[lp.Text("x")] * 3)
    line.point_layer(source, x="x", y="y", labels_at=lp.col["eq"],
                     label_syntax="math", alpha=.3, label_alpha=.7)
    layer = line.read_element(line.element_ref(0))
    labels = layer.values(R.LABELS)
    assert labels.info.source == layer.values(R.X).info.source
    assert labels.source_rows is None and list(labels) == ["x_1", None]
    assert layer.get_point_labels().syntax == "math" and layer.get_point_labels().alpha == .7
    line.point_layer(x=[1], y=[1], labels=["old"])
    legacy = line.read_element(line.element_ref(1))
    assert legacy.get_point_labels() is None and isinstance(legacy.values(R.LABELS).value, CategoryValues)
