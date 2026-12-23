"""Python binding identities, deferred failures and callback ownership in native recipes."""

from xml.etree import ElementTree

import pytest

from lichtung_plot import Color, DataError
from lichtung_plot.recipe import Recipe


def _svg_texts(svg: bytes) -> set[str]:
    return {"".join(node.itertext()) for node in ElementTree.fromstring(svg).findall(".//{*}text")}


def test_whole_raincloud_binding_survives_a_replacement_without_result_domains():
    import lichtung_plot as lp

    result = lp.raincloud(category=["a"] * 3, value=[1., 2., 4.]).stat_result()
    recipe = lp.raincloud(geometry=result).get_recipe().rename_binding("geometry", "clouds")
    recipe.set_selector("plot.input.geometry.result", index=-1)
    direct = lp.raincloud(category=["x"], q1=[1.], median=[2.], q3=[3.],
                          density_category=["x"] * 3, density_y=[1., 2., 3.],
                          normalized_width=[0., 1., 0.], point_category=["x"],
                          point_y=[2.], normalized_strip=[.5]).get_geometry()
    rebuilt = recipe.build({"clouds": [direct]})
    fresh = rebuilt.get_recipe().build({"clouds": [direct, result]})
    assert tuple(fresh.get_geometry().point_y) == (1., 2., 4.)


def test_adopted_recipe_io_error_retains_original_errno_and_actual_path(tmp_path):
    import errno
    from pathlib import Path

    recipe_path = tmp_path / "input.toml"
    recipe_path.write_text(
        'recipe_version="0.7.0"\n[bindings.data]\npath="missing.csv"\n'
        '[plot]\nkind="line"\ninput.xy={binding="data",x="day",y="mean"}\n',
        encoding="utf-8",
    )
    recipe = Recipe.read(recipe_path)
    with pytest.raises(FileNotFoundError) as failure:
        recipe.check()
    assert failure.value.errno == errno.ENOENT
    assert Path(failure.value.filename) == tmp_path / "missing.csv"
    assert "plot.input.xy.x" in failure.value.recipe_context


def test_derived_default_source_and_python_errors_are_lazy():
    import pandas as pd
    from lichtung_plot import line
    from lichtung_plot.data import DataRole

    original = ValueError("deferred table access")

    class BrokenTable(pd.DataFrame):
        @property
        def shape(self):
            raise original

    recipe = line(x=[0, 2], y=[21, 24]).get_recipe()
    recipe.add_binding("shared", None)
    recipe.set_binding_source("x", binding="shared", key="time")
    recipe.set_binding_source("y", binding="shared", key="mean")
    failed = BrokenTable({"time": [0, 2], "mean": [21, 24]})
    fig = recipe.build({"shared": failed, "x": [0, 2], "y": [20, 23]})
    assert list(fig.data(DataRole.Y)) == [20., 23.]
    with pytest.raises(ValueError) as error:
        recipe.build({"shared": failed})
    assert error.value is original


def test_recipe_adopts_typed_target_and_facet_sequences(tmp_path):
    from lichtung_plot.elements import SignificanceTarget
    from lichtung_plot.layout import FacetCell

    path = tmp_path / "typed.toml"
    path.write_text("""
recipe_version="0.7.0"
[bindings.data]
[bindings.targets]
[bindings.marks]
[bindings.cells]
[plot]
kind="bar"
binding="data"
facet={column="site",scales="free_x"}
significance=[{kind="attached_batch", target={values={binding="targets"}}, marks={values={binding="marks"}}, facets={values={binding="cells"}}}]
[plot.input.estimates]
category="category"
value="value"
""")
    inputs = {
        "data": {"category": ["A", "B"], "value": [2., 3.], "site": ["north", "south"]},
        "targets": [SignificanceTarget.category("A"), SignificanceTarget.category("B")],
        "marks": ["**", 0.04],
        "cells": [FacetCell.single("north"), FacetCell.single("south")],
    }
    annotations = Recipe.read(path).build(inputs).get_significance()
    assert list(annotations[0].binding.marks.get_values()) == ["**", 0.04]
    assert [a.at_target().get_category() for a in annotations] == ["A", "B"]
    assert [a.facet_cell.single_level.get_raw() for a in annotations] == ["north", "south"]


def test_generated_column_selector_keeps_exact_integer_supply_and_new_named_keys():
    import numpy as np
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.scales import Alpha

    data = np.array([[0., 2., 4.], [1., 3., 5.]])
    selectors = pd.DataFrame({"target": [1, 2], "quality": [.25, .75]})
    plot = lp.line(data, x=0, y=lp.cols[2, 1]).line_alpha(
        Alpha.columns("quality", column_key="target", data=selectors)
    )
    recipe = plot.get_recipe()
    requirement = next(
        role for binding in recipe.bindings() for role in binding.requirements
        if role.role == "plot.line_alpha.keys[0].values"
    )
    assert requirement.value_type == "column_index"
    named = pd.DataFrame(data, columns=["day", "left", "right"])
    rebound = recipe.build({"data": named, "line_alpha": selectors})
    keys, values = rebound.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == ["left", "right"]
    assert values.values == (.25, .75)
    with pytest.raises(DataError, match="exact integers"):
        recipe.build({"data": named, "line_alpha": selectors.assign(target=[1., 2.])})


def test_text_fields_keep_numeric_headers_separate_from_positions(tmp_path):
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    recipe = lp.line(x=[0, 1], y=[3, 4]).get_recipe()
    data = tmp_path / "values.csv"
    recipe.add_binding("raw", data, schema={0: "u8", "0": "f32"},
                       null_values={0: [], "0": ["NA"]},
                       key_map={"time": {"index": 0}, "signal": "0"})
    recipe.set_binding_source("x", binding="raw", key="time")
    recipe.set_binding_source("y", binding="raw", key="signal")
    data.write_text("t,0\n0,16777217\n1,NA\n", encoding="utf-8")
    path = tmp_path / "line.toml"
    recipe.write(path)
    recipe = Recipe.read(path)
    assert list(recipe.build().data(DataRole.Y)) == [16777216., None]

    recipe.set_binding_source("raw", data, has_header=False, schema={-1: "i8"},
                              null_values={-1: ["?"]},
                              key_map={"time": {"index": 0}, "signal": {"index": -1}})
    data.write_text("0,?\n1,-4\n", encoding="utf-8")
    assert list(recipe.build().data(DataRole.Y)) == [None, -4.]
    data.write_text("0,ignored,?\n1,NA,128\n", encoding="utf-8")
    with pytest.raises(DataError, match="declared type"):
        recipe.check()
    memory = pd.DataFrame({"signal": [1.5, 128.], "time": [1., 2.]})
    assert list(recipe.build({"raw": memory}).data(DataRole.Y)) == [1.5, 128.]


@pytest.mark.parametrize("option", ["schema", "null_values"])
def test_text_fields_accept_only_builtin_strings_and_integers(tmp_path, option):
    import numpy as np
    import lichtung_plot as lp

    recipe = lp.line(x=[0, 1], y=[3, 4]).get_recipe()
    value = "f64" if option == "schema" else ["NA"]
    for key in [True, False, 1., None, ("x",), np.int64(1), np.str_("x")]:
        with pytest.raises(TypeError, match="plain str"):
            recipe.add_binding("bad", tmp_path / "absent.csv", **{option: {key: value}})
        with pytest.raises(TypeError, match="plain str"):
            recipe.set_binding_source("x", tmp_path / "absent.csv", **{option: {key: value}})


@pytest.mark.parametrize("option", ["schema", "null_values"])
def test_text_fields_resolve_against_only_original_headers(tmp_path, option):
    import lichtung_plot as lp

    recipe = lp.line(x=[0, 1], y=[3, 4]).get_recipe()
    data = tmp_path / "values.csv"
    recipe.add_binding("raw")
    recipe.set_binding_source("x", binding="raw", key="time")
    recipe.set_binding_source("y", binding="raw", key="signal")
    value = "i32" if option == "schema" else []
    for fields, header, message in [
        ({"a": value}, "a,a\n", "unique original header"),
        ({"time": value}, "", "unique original header"),
        ({"Column 0": value}, "", "unique original header"),
        ({0: value, "0": value}, "0,b\n", "twice"),
        ({1: value, -1: value}, "", "twice"),
        ({-3: value}, "", "outside width"),
        ({0: value}, None, "outside width"),
    ]:
        data.write_text(header + "0,3\n1,4\n" if header is not None else "", encoding="utf-8")
        recipe.set_binding_source("raw", data, has_header=bool(header),
                                  key_map={"time": {"index": 0}, "signal": {"index": 1}},
                                  **{option: fields})
        with pytest.raises(DataError, match=message):
            recipe.check()


def test_reverse_slice_replays_explicit_stop_against_each_width(tmp_path):
    import numpy as np
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    data = np.array([[1., 2., 3.], [4., 5., 6.]])
    plot = lp.scatter(data, by_row_position=True, y=lp.cols[2:-4:-1])
    assert list(plot.data(DataRole.Y)) == [3., 2., 1., 6., 5., 4.]
    path = tmp_path / "reverse.toml"
    plot.recipe(path)
    recipe = Recipe.read(path)
    replay = recipe.build({"data": data}).data(DataRole.Y)
    assert list(replay) == list(plot.data(DataRole.Y))
    assert replay.info.selector.slice == slice(2, -4, -1)

    # With four columns, -4 stops before column zero, unlike an omitted stop.
    wider = np.column_stack((data, [7., 8.]))
    assert list(recipe.build({"data": wider}).data(DataRole.Y)) == [3., 2., 6., 5.]
    omitted = lp.scatter(data, by_row_position=True, y=lp.cols[2::-1]).get_recipe()
    assert list(omitted.build({"data": wider}).data(DataRole.Y)) == list(replay)
    # A stop beyond the reverse sentinel must still fail, without clipping.
    stride = lp.scatter(wider, by_row_position=True, y=lp.cols[:-5:-2]).get_recipe()
    assert list(stride.build({"data": wider}).data(DataRole.Y)) == [7., 2., 8., 5.]
    with pytest.raises(DataError, match="slice endpoint"):
        stride.build({"data": data})


def test_recipe_wide_float_keys_do_not_alias_rounded_numeric_values():
    import math
    import numpy as np
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, UnavailableKey
    from lichtung_plot.scales import Alpha

    one = np.longdouble(1)
    frame = pd.DataFrame({"x": [0., 1.], 1.: [5., 6.], 2.: [7., 8.]})
    plot = lp.line(frame, x="x", y=lp.cols[1., 2.]).line_alpha(
        Alpha.columns([.25, .75], column_key=[1., 2.]))
    recipe = plot.get_recipe()

    def rebound(keys):
        built = recipe.build({"data": frame, "line_alpha_key": keys, "line_alpha": [.25, .75]})
        return list(built.get_line_alpha().get_keyed()[0].columns[0].values)

    wider_longdouble = np.finfo(np.longdouble).nmant > np.finfo(np.float64).nmant
    if wider_longdouble:
        near = np.nextafter(one, np.longdouble(2))
        assert one != near and float(one) == float(near)
        first, second = rebound([near, np.float32(2)])
        assert isinstance(first, UnavailableKey) and second == 2.
    else:
        first, second = rebound([one, np.float32(2)])
        assert first == 1. and second == 2.

    # One binding serves both roles. Only its numeric consumer may round or keep NaN.
    recipe.set_binding_source("line_alpha", binding="line_alpha_key")
    if wider_longdouble:
        near = np.nextafter(one, np.longdouble(2))
        built = recipe.build({"data": frame, "line_alpha_key": [one, near]})
        keys, values = built.get_line_alpha().get_keyed()
        first, second = keys.columns[0].values
        assert isinstance(first, UnavailableKey) and isinstance(second, UnavailableKey)
        assert first != second
        assert values.values == (1., 1.)
        sample = near
    else:
        built = recipe.build({"data": frame, "line_alpha_key": [one, np.float32(0.5)]})
        keys, values = built.get_line_alpha().get_keyed()
        assert list(keys.columns[0].values) == [1., 0.5]
        assert values.values == (1., 0.5)
        sample = one

    numeric = lp.scatter(x=[0., 1.], y=[1., 2.]).get_recipe()
    values = numeric.build({"x": [0., 1., 2., 3.],
                            "y": [None, sample, -np.longdouble(0), np.float32("nan")]}).data(DataRole.Y)
    assert list(values)[:3] == [None, 1., 0.] and math.copysign(1., values[2]) == -1.
    assert math.isnan(values[3]) and values.is_valid(3)


def test_recipe_tuple_key_vectors_do_not_become_rectangles():
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole
    from lichtung_plot.scales import Alpha

    a, b = ("site", "A"), ("site", "B")
    original = pd.DataFrame({"time": [0., 2., 4.],
                             a: [1., 2., 3.], b: [3., 4., 5.]})
    plot = lp.line(original, x="time", y=lp.cols[b, a]).line_alpha(
        Alpha.columns([.25, .75], column_key=[b, a]))
    recipe = plot.get_recipe()
    built = recipe.build({"data": original,
                          "line_alpha_key": [b, a],
                          "line_alpha": [.25, .75]})
    keys, values = built.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [b, a]
    assert values.values == (.25, .75)

    # The same host list syntax is rectangular in a numeric collection role.
    plot = lp.line(x=[0., 1.], y=[[1., 3.], [2., 4.]])
    rebuilt = plot.get_recipe().build({"x": [0., 1.], "y": [[1., 3.], [2., 4.]]})
    assert list(rebuilt.data(DataRole.Y).numeric()) == [1., 3., 2., 4.]


@pytest.mark.parametrize("schema", [None, {"A": "bool", "B": "bool"}])
def test_csv_boolean_role_accepts_mixed_case_and_preserves_missing(tmp_path, schema):
    import numpy as np
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    grid = np.array([[1., 2.], [3., 4.]])
    plot = lp.heatmap(grid=grid).highlight_cells([[True, False], [False, True]])
    recipe = plot.get_recipe()
    path = tmp_path / "flags.csv"
    recipe.set_binding_source("highlight_cells", path, schema=schema, null_values={"A": ["NA"]})
    path.write_text("A,B\n tRuE ,FaLsE\nNA, \n", encoding="utf-8")
    built = recipe.build({"fill": grid})
    assert list(built.data(DataRole.HIGHLIGHT_CELLS).boolean()) == [True, False, None, None]

    path.write_text("A,B\ntrue,1\nfalse,0\n", encoding="utf-8")
    with pytest.raises(DataError, match="declared type|invalid Boolean token"):
        recipe.build({"fill": grid})


def test_rectangular_heatmap_recipe_preserves_grid_axes_and_cell_domains():
    import math
    import numpy as np
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    data = np.array([[-0., 2., 5.], [3., 4., 6.]])
    highlights = np.array([[False, True, False], [True, False, True]])
    ids = np.array([[11, 12, 13], [21, 22, 2**63 + 1]], dtype=np.uint64)
    from lichtung_plot.scales import ContinuousColorScale
    from lichtung_plot.layout import RelativeSpacing

    theme = lp.Theme.publication()
    lengths = theme.legend.gradient_lengths.copy_with(heatmap_fraction=0.75, thickness=RelativeSpacing(1.2))
    theme = theme.copy_with(legend=theme.legend.copy_with(gradient_lengths=lengths, colorbar_tick_direction="both"))
    plot = (lp.heatmap(grid=data)
            .theme(theme)
            .continuous_color_scale(ContinuousColorScale.sequential().with_ticks([1., 3., 5.]))
            .x_labels(["X1", "X2", "X3"])
            .y_labels(["Y1", "Y2"])
            .highlight_cells(highlights)
            .source_rows(Wide.cells(ids))
            .size(900, 650))
    hidden = np.array([[False, False, True], [False, False, False]])
    labels = [["001", None, "hidden"], ["003", "004", "006"]]
    plot.display_mask(hidden).annotation_values(labels).annotations(True)
    recipe = plot.get_recipe()
    supplied = {"fill": data, "highlight_cells": highlights, "source_rows": ids}
    supplied.update(display_mask=hidden, annotation_values=labels)
    built = recipe.build(supplied)
    assert built.encode("svg", preserve_text=True) == plot.encode("svg", preserve_text=True)
    fill = built.data(DataRole.FILL)
    assert list(fill) == list(data.ravel())
    assert math.copysign(1., fill[0]) == -1.
    assert fill.source_rows == (11, 12, 13, 21, 22, 2**63 + 1)
    assert fill.members(5).entries[0].members[0].address.value == (1, 2)
    assert list(built.data(DataRole.HIGHLIGHT_CELLS).boolean()) == [False, True, False, True, False, True]
    assert list(built.data(DataRole.DISPLAY_MASK)) == list(hidden.ravel())
    assert [None if v is None else v.source for v in built.get_annotation_values()] == [
        "001", None, "hidden", "003", "004", "006"
    ]
    visible = _svg_texts(built.encode("svg", preserve_text=True))
    assert {"001", "003", "004", "006"} <= visible and "hidden" not in visible
    for name in ("highlight_cells", "source_rows", "display_mask"):
        with pytest.raises(DataError):
            recipe.build({**supplied, name: supplied[name].T})
    # The replacement's hidden maximum stays readable and cannot train the scale.
    from lichtung_plot.scales import ScaleChannel
    replacement = recipe.build({
        "fill": [[1., 3., 5.], [1000., 2., 4.]],
        "source_rows": [[31, 32, 33], [34, 35, 36]],
        "highlight_cells": [[False, False, False], [True, False, False]],
        "display_mask": [[False, False, False], [True, False, False]],
        "annotation_values": [["007", "", None], ["secret", "008", "009"]],
    })
    assert list(replacement.data(DataRole.FILL))[3] == 1000.
    assert replacement.get_scale(ScaleChannel.COLOR) == (1., 5.)
    assert replacement.get_annotation_values()[1].source == ""
    assert replacement.get_annotation_values()[2] is None
    assert replacement.get_annotation_values()[3].source == "secret"
    built.x_labels(["C1", "C2", "C3"])
    built.y_labels(["R1", "R2"])
    built.highlight_cells(~highlights)
    edited = built.get_recipe().build({**supplied, "highlight_cells": ~highlights})
    assert list(edited.data(DataRole.HIGHLIGHT_CELLS).boolean()) == [True, False, True, False, True, False]
    texts = _svg_texts(edited.encode("svg", preserve_text=True))
    assert {"C1", "C2", "C3", "R1", "R2"} <= texts
    assert {"X1", "X2", "X3", "Y1", "Y2"}.isdisjoint(texts)
    assert "Value" not in texts

    custom = plot.copy().color_label("Dose (Gy)").get_recipe().build(supplied)
    assert custom.get_color_label() == lp.Text("Dose (Gy)")
    assert "Dose (Gy)" in _svg_texts(custom.encode("svg", preserve_text=True))

    omitted = plot.copy().color_label(None).get_recipe().build(supplied)
    assert "Value" not in _svg_texts(omitted.encode("svg", preserve_text=True))
    explicit = omitted.get_color_label()
    assert explicit is not None
    assert explicit.layout is not None and explicit.layout.visibility.kind == "hidden"
    from lichtung_plot.text import TextTarget

    hidden_metrics = omitted.render().text_metrics(TextTarget.guide_title(0))
    assert hidden_metrics.is_hidden and hidden_metrics.visible_bounds is None
    omitted.color_label("Power")
    assert omitted.get_color_label() == lp.Text("Power")
    assert "Power" in _svg_texts(omitted.encode("svg", preserve_text=True))


def test_rebuilt_collection_supports_generated_and_row_scoped_edits():
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide
    from lichtung_plot.scales import Alpha

    a, b = 2**80 + 1, ("site", "B")
    source = pd.DataFrame({"t": [0., 1., 2.], a: [1., 3., 2.], b: [2., 4., 3.]})
    plot = lp.line(source, x="t", y=lp.cols[b, a]).group(["A", "B", "C"])
    recipe = plot.get_recipe()
    built = recipe.build({"data": source, "group": ["A", "B", "C"]})
    built.group(Wide.columns())
    built.line_alpha(Alpha.columns([.25, .75], column_key=[b, a]))
    built.point_alpha([.1, .4, .7])
    assert list(built.data(DataRole.GROUP)) == [b, a] * 3
    keys, values = built.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [b, a]
    assert values.values == (.25, .75)
    assert built.get_point_alpha().values.values == (.1, .1, .4, .4, .7, .7)


def test_generated_alpha_observation_roles_do_not_require_supplied_data():
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    source = pd.DataFrame({"A": [2., 3., 4.], "B": [4., 5., 7.]})
    plot = lp.scatter(source, by_row_position=True, y=lp.cols[:])
    plot.point_alpha(plot.data(DataRole.X).numeric(), linear=((0., 3.), (.2, .8)))
    built = plot.get_recipe().build({"data": source})
    assert built.get_point_alpha().values.values == pytest.approx((.2, .2, .4, .4, .6, .6))
    plot.point_alpha(plot.data(DataRole.HUE).category(), categories=lambda key: .2 if key == "A" else .8)
    built = plot.get_recipe().build({"data": source})
    assert built.get_point_alpha().values.values == (.2, .8, .2, .8, .2, .8)


def test_canvas_recipe_native_content_and_explicit_binding_owner_names(tmp_path):
    import lichtung_plot as lp
    import pandas as pd
    from lichtung_plot.data import DataRole

    source = pd.DataFrame({"day": [0., 1., 2.], "rain": [1., 2., 3.]})
    plot = lp.line(source, x="day", y="rain")

    path = tmp_path / "native.toml"
    path.write_text('recipe_version="0.7.0"\n[bindings.model]\n'
                    '[canvas]\nrows=1\ncolumns=1\npanels=[{row=0,column=0,native={binding="model"}}]\n')
    recipe = Recipe.read(path)
    built = recipe.build({"model": plot})
    assert list(built.data(DataRole.Y)) == [1., 2., 3.]
    assert [binding.name for binding in built.get_recipe().bindings()] == ["model"]
    with pytest.raises(DataError):
        recipe.build({"model": source})


def test_recipe_path_conversion_keeps_the_entry_snapshot_and_rejects_stale_style(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.plots import CellStyle

    page = lp.Canvas.grid(1, 1).title("before")
    target = lp.table(rows=[[1]])
    style_path = tmp_path / "style.toml"
    lp.table(rows=[[2]]).table_style(CellStyle(alignment="end")).recipe(style_path, scope="style")

    class Destination:
        def __fspath__(self):
            page.title("after")
            return str(tmp_path / "page.toml")

    class Source:
        def __fspath__(self):
            target.set_cell_value(0, 0, 77)
            return str(style_path)

    page.recipe(Destination())
    assert Recipe.read(tmp_path / "page.toml").build().get_title().source == "before"
    assert page.get_title().source == "after"
    with pytest.raises(RuntimeError, match="stale edit"):
        target.apply_style(Source())
    assert target.cell(0, 0).value == 77 and target.get_table_style() is None


def test_style_application_releases_replaced_callback_roots_and_keeps_failed_edits_atomic():
    import gc
    import weakref
    import lichtung_plot as lp
    from lichtung_plot.text import TextRun

    class Formatter:
        def __call__(self, context):
            return context.format_builtin()

    callback = Formatter()
    reference = weakref.ref(callback)
    title = lp.Text.from_markup("Rate $v$", syntax="mathtext")
    target = (lp.line(x=[1., 2., 3.], y=[3., 2., 4.]).size(900, 600)
              .title(title).subtitle(lp.Text.from_markup("$a$ and $b$", syntax="mathtext"))
              .x_tick_format(lp.NumericFormat.value_function(callback)))
    del callback
    accent = lp.Text.runs([TextRun.math("x", color=Color(24, 80, 140))])
    source = lp.line(x=[1., 2.], y=[2., 3.]).title(accent).subtitle(accent).get_recipe().style()
    # The title matches first. The ambiguous subtitle must roll back that edit too.
    with pytest.raises(DataError, match=r"subtitle.*fragments\.math"):
        target.apply_style(source)
    assert target.get_title() == title
    assert target.get_title().markup_source == title.markup_source
    assert reference() is not None
    target.render()
    copied = target.copy()
    target.subtitle(lp.Text.math("a")).apply_style(source)
    assert target.get_title().markup_source is None
    gc.collect()
    assert reference() is not None
    copied.render()
    del copied
    gc.collect()
    assert reference() is None


def test_composition_plan_retains_actual_callbacks_for_compose_but_rejects_program_recipes():
    import gc
    import weakref
    import lichtung_plot as lp
    from lichtung_plot.composition import CompositionPlan, ImageAsset, Placement

    class Formatter:
        def __init__(self):
            self.calls = 0

        def __call__(self, context):
            self.calls += 1
            return context.format_builtin()

    callback = Formatter()
    reference = weakref.ref(callback)
    plot = lp.line(x=[1., 2., 3.], y=[2., 4., 3.]).x_tick_format(lp.NumericFormat.value_function(callback))
    mark = ImageAsset.from_svg_bytes(
        b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>"
    )
    plan = CompositionPlan(plot, [Placement(mark, at=(0, 0))]).then(
        [Placement(mark, at=(-20, -10))], expand_canvas=True
    )
    assert callback.calls == 0
    with pytest.raises(DataError, match="callback"):
        plan.get_recipe()
    assert callback.calls == 0
    # A chained plan should prepare the base only as often as a single render.
    plot.render()
    expected = callback.calls
    assert expected > 0
    callback.calls = 0
    del plot, callback
    gc.collect()
    assert reference() is not None
    result = plan.compose()
    assert reference().calls == expected
    result.encode("svg")
    assert reference().calls == expected
    del plan
    gc.collect()
    assert reference() is None
