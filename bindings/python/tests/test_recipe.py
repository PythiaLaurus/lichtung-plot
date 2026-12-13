"""Python binding identities, deferred failures and callback ownership in native recipes."""

import struct
from xml.etree import ElementTree

import pytest

from lichtung_plot import Color, DataError
from lichtung_plot.errors import CancelledError
from lichtung_plot.operation import CancelToken
from lichtung_plot.recipe import Recipe


def _svg_texts(svg: bytes) -> set[str]:
    return {"".join(node.itertext()) for node in ElementTree.fromstring(svg).findall(".//{*}text")}


def test_adopted_recipe_io_error_retains_original_errno_and_actual_path(tmp_path):
    import errno
    from pathlib import Path

    recipe_path = tmp_path / "input.toml"
    recipe_path.write_text(
        'recipe_version="0.5.0"\n[bindings.data]\npath="missing.csv"\n'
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
recipe_version="0.5.0"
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
    assert [a.facet_cell.get_single() for a in annotations] == ["north", "south"]


def test_wide_recipe_restores_pandas_raw_column_identities_and_author_labels(tmp_path):
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    a, b = 2**80 + 1, ("region", "B")
    original = pd.DataFrame({"time": [0., 5.], a: [2., 3.], b: [3., 4.]})
    plot = (lp.line(original, x="time", y=lp.cols[b, a])
            .column_labels(["SiteB", "SiteA"])
            .facet_column(Wide.columns())
            .size(1100, 700))
    path = tmp_path / "wide.toml"
    recipe = plot.recipe(path)
    selected = next(role for role in recipe.bindings()[0].requirements
                    if role.role == "plot.input.wide.y")
    assert selected.selector.keys == (b, a)
    built = Recipe.read(path).build({"data": original[[a, "time", b]]})
    assert list(built.data(DataRole.FACET_COLUMN)) == [b, a, b, a]
    assert list(built.data(DataRole.Y)) == [3., 2., 4., 3.]
    texts = _svg_texts(built.encode("svg", preserve_text=True))
    assert {"SiteB", "SiteA"} <= texts
    assert not any(str(a) in text for text in texts)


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


def test_rectangular_heatmap_recipe_preserves_grid_axes_and_cell_domains():
    import math
    import numpy as np
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    data = np.array([[-0., 2., 5.], [3., 4., 6.]])
    highlights = np.array([[False, True, False], [True, False, True]])
    ids = np.array([[11, 12, 13], [21, 22, 2**63 + 1]], dtype=np.uint64)
    plot = (lp.heatmap(grid=data)
            .x_labels(["X1", "X2", "X3"])
            .y_labels(["Y1", "Y2"])
            .highlight_cells(highlights)
            .source_rows(Wide.cells(ids))
            .size(900, 650))
    recipe = plot.get_recipe()
    supplied = {"fill": data, "highlight_cells": highlights, "source_rows": ids}
    built = recipe.build(supplied)
    fill = built.data(DataRole.FILL)
    assert list(fill) == list(data.ravel())
    assert math.copysign(1., fill[0]) == -1.
    assert fill.source_rows == (11, 12, 13, 21, 22, 2**63 + 1)
    assert fill.members(5).entries[0].members[0].address.value == (1, 2)
    assert list(built.data(DataRole.HIGHLIGHT_CELLS).boolean()) == [False, True, False, True, False, True]
    for name in ("highlight_cells", "source_rows"):
        with pytest.raises(DataError):
            recipe.build({**supplied, name: supplied[name].T})
    built.x_labels(["C1", "C2", "C3"])
    built.y_labels(["R1", "R2"])
    built.highlight_cells(~highlights)
    edited = built.get_recipe().build({**supplied, "highlight_cells": ~highlights})
    assert list(edited.data(DataRole.HIGHLIGHT_CELLS).boolean()) == [True, False, True, False, True, False]
    texts = _svg_texts(edited.encode("svg", preserve_text=True))
    assert {"C1", "C2", "C3", "R1", "R2"} <= texts
    assert {"X1", "X2", "X3", "Y1", "Y2"}.isdisjoint(texts)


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
    path.write_text('recipe_version="0.5.0"\n[bindings.model]\n'
                    '[canvas]\nrows=1\ncolumns=1\npanels=[{row=0,column=0,native={binding="model"}}]\n')
    recipe = Recipe.read(path)
    built = recipe.build({"model": plot})
    assert list(built.data(DataRole.Y)) == [1., 2., 3.]
    assert [binding.name for binding in built.get_recipe().bindings()] == ["model"]
    with pytest.raises(DataError):
        recipe.build({"model": source})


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


def test_recipe_output_setter_restores_typed_region_and_encoder_without_changing_the_scene(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.layout import Rect
    from lichtung_plot.output import ExportRegion

    data = {"x": [1., 2., 3.], "y": [2., 4., 3.]}
    recipe = lp.line(**data).size(600, 400).get_recipe()
    region = ExportRegion.rect(Rect(10, 20, 40, 20))
    path = tmp_path / "crop.png"
    recipe.set_output(action="image", output=path, device="png", region=region, scale=2)
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        recipe.run(bindings=data, cancel=token)
    assert not path.exists()
    output = recipe.run(bindings=data)
    assert (output.width, output.height) == (600., 400.)
    assert struct.unpack(">II", path.read_bytes()[16:24]) == (80, 40)


def test_output_outline_is_a_fixed_recipe_input(tmp_path):
    from lichtung_plot import Drawing
    from lichtung_plot.text import TextTarget

    path = tmp_path / "ink.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.ink]\n'
        '[plot]\nkind="drawing"\ninput.blank={}\nprimary_present=false\n'
        '[[plot.added_layers]]\nslot=0\nname="copy"\n'
        'elements=[{kind="path",path={binding="ink"}}]\n',
        encoding="utf-8",
    )
    recipe = Recipe.read(path)
    requirement, = recipe.bindings()[0].requirements
    outline = Drawing().title("O").render().text_outline(TextTarget.title(), space="local")
    recipe.check({"ink": outline})
    with pytest.raises(DataError, match=r"elements\[0\]\.path.*Path2D"):
        recipe.build({"ink": [0, 1, 2]})
    recipe.set_selector(requirement.role, index=-1)
    drawing = recipe.build({"ink": [None, outline]})
    leaf = drawing.element_ref(parent=drawing.element_ref(name="copy"))
    assert drawing.read_element(leaf).get_path() == outline
