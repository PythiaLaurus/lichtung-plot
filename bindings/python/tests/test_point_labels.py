"""Original per-observation labels at Python's foreign and typed input boundaries."""

import pytest

import lichtung_plot as lp
from lichtung_plot.data import CategoryValues, DataRole as R, DataValueType, MemberAddressKind, TextValues
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import PanelPath
from lichtung_plot.text import TextLayout, TextTarget


def test_selected_field_is_recaptured_by_key_and_parse_failure_keeps_the_old_role():
    pd = pytest.importorskip("pandas")
    key = ("formula", 2**81)
    source = pd.DataFrame({"x": [1., 0.], "y": [3., 2.], key: [None, r"α+\bad"]})
    plot = lp.scatter(source, x="x", y="y").source_rows([73, 19])
    assert plot.labels_at(lp.col[key]) is plot
    old = plot.data(R.LABELS)
    assert old.info.selector.key == key and old.info.source.same_source(plot.data(R.X).info.source)
    assert old.source_rows == (73, 19)
    with pytest.raises(lp.DataError) as error:
        plot.labels_at(lp.col[key], syntax="math")
    assert error.value.diagnostic.context.member.value == 19
    source[key] = ["x_1", None]
    assert list(plot.data(old.info.reference)) == [None, r"α+\bad"]
    plot.labels_at(lp.col[key], syntax="math")
    assert list(plot.data(R.LABELS).category()) == ["x_1", None]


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
    assert labels.info.value_type is DataValueType.TEXT_VALUES and isinstance(labels.value, TextValues)
    assert labels[0] == literal and labels[1].markup_source == ("mathtext", "$x_2$")
    assert not labels.is_valid(2) and labels.value[-1] is not None
    plot.labels_at(labels.value, syntax="math")
    assert list(plot.data(R.LABELS)) == list(labels)


def test_recipe_text_values_keep_native_trees_across_member_selection_and_reuse():
    term = lp.Text.math("x_2", alt="second")
    source = lp.scatter(x=[0, 1], y=[2, 3]).source_rows([19, 73])
    recipe = source.labels_at([term, None], syntax="math").get_recipe()
    binding = next(b for b in recipe.bindings() if b.name == "labels_at")
    req, = binding.requirements
    assert req.value_type == "text_values" and req.role == "plot.labels_at.values"
    key = ("formula", 2**81)
    recipe.set_selector(req.role, key=key)
    inputs = {"x": [1, 0, 2], "y": [3, 2, 1], "source_rows": [73, 19, 904]}

    def rebuild(values):
        return recipe.build({**inputs, "labels_at": {key: values}}).data(R.LABELS)

    labels = rebuild((None, term, r"\bad"))
    assert labels.info.selector.key == key and labels.source_rows == (73, 19, 904)
    assert isinstance(labels.value, TextValues)
    assert list(rebuild(labels.value)) == [None, term, lp.Text(r"\bad")]
    with pytest.raises(lp.DataError):
        rebuild([None, "x", "y"])
    with pytest.raises(TypeError):
        rebuild([None, term, 42])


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
    with pytest.raises(TypeError):
        plot.labels_at(["a", "b"], alpha=True)
    with pytest.raises(TypeError, match=r"labels_at\[1\]"):
        plot.labels_at([lp.Text("a"), 1])
    assert list(plot.data(original)) == ["a", "b"]

    # The retained labels still resolve by original ID and panel after failed edits.
    out = plot.facet_column(["A", "B"]).render()
    labels = plot.element_ref(parent=plot.element_ref(), role=ElementRole.DATA_LABEL)
    target = TextTarget.element(labels.row_id(82))
    panel = PanelPath.root().facet("B")
    assert out.text_metrics(target) == out.text_metrics(labels, panel=panel)
    with pytest.raises(lp.DataError):
        out.text_metrics(target, panel=PanelPath.root().facet("A"))


def test_line_appends_only_complete_local_bindings_and_keeps_legacy_categories():
    pl = pytest.importorskip("polars")
    source = pl.DataFrame({"x": [2., 1.], "y": [2., 4.], "eq": ["x_1", None]})
    line = lp.line(x=[1, 2, 3], y=[3, 4, 5]).source_rows([30, 40, 50])
    with pytest.raises(TypeError):
        line.point_layer(source, x="x", y="y", labels="eq", labels_at="eq")
    with pytest.raises(lp.DataError):
        line.point_layer(source, x="x", y="y", labels_at=[lp.Text("x")] * 3)
    assert line.point_layer(source, x="x", y="y", labels_at=lp.col["eq"],
                            label_syntax="math", alpha=.3, label_alpha=.7) is line
    layer = line.read_element(line.element_ref(0))
    labels = layer.values(R.LABELS)
    assert labels.info.source == layer.values(R.X).info.source
    assert labels.source_rows is None and list(labels) == ["x_1", None]
    assert layer.get_point_labels().syntax == "math" and layer.get_point_labels().alpha == .7
    line.point_layer(x=[1], y=[1], labels=["old"])
    legacy = line.read_element(line.element_ref(1))
    assert legacy.get_point_labels() is None and isinstance(legacy.values(R.LABELS).value, CategoryValues)
