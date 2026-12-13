"""Native declarations use the core's versioned TOML codec."""

from xml.etree import ElementTree

import pytest

from lichtung_plot import Color, DataError
from lichtung_plot.layout import Insets, Length
from lichtung_plot.operation import CancelToken
from lichtung_plot.errors import CancelledError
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


def test_named_sources_borrowed_tables_and_missing_file_override(tmp_path):
    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot import line
    from lichtung_plot.data import DataRole
    from lichtung_plot.plots import Line

    for original, replacement, x, y in [
        (np.array([[0., 21.], [2., 24.]]), np.array([[0., 20.], [1., 22.], [2., 23.]]), 0, 1),
        (pd.DataFrame({"time": [0., 2.], "mean": [21., 24.]}),
         pd.DataFrame({"mean": [20., 22., 23.], "time": [0., 1., 2.]}), "time", "mean"),
        (pl.DataFrame({"time": [0., 2.], "mean": [21., 24.]}),
         pl.DataFrame({"mean": [20., 22., 23.], "time": [0., 1., 2.]}), "time", "mean"),
    ]:
        source = line(original, x=x, y=y).title("Original")
        r = source.get_recipe()
        assert [b.name for b in r.bindings()] == ["data"]
        assert r.rename_binding("data", "trend") is r
        r.set_binding_source("trend", "${UNDEFINED_LICHTUNG_RECIPE_DATA_DIR}/bad.invalid",
                             format="unsupported", delimiter="bad")
        with pytest.raises(DataError):
            r.build()
        fig = r.build({"trend": replacement})
        assert isinstance(fig, Line)
        assert list(fig.data(DataRole.Y).numeric()) == [20., 22., 23.]
        assert [b.name for b in fig.get_recipe().bindings()] == ["trend"]
        path = tmp_path / "trend.toml"
        r.write(path)
        assert list(Recipe.read(path).build({"trend": replacement}).data(DataRole.X).numeric()) == [0., 1., 2.]


def test_derived_default_source_and_python_errors_are_lazy():
    from lichtung_plot import line
    from lichtung_plot.data import DataRole

    r = line(x=[0, 2], y=[21, 24]).get_recipe()
    r.add_binding("shared", None)
    r.set_binding_source("x", binding="shared", key="time")
    r.set_binding_source("y", binding="shared", key="mean")
    shared = next(b for b in r.bindings() if b.name == "shared")
    assert [q.binding_path for q in shared.requirements] == [["shared", "x"], ["shared", "y"]]
    assert [q.selector.key for q in shared.requirements] == ["time", "mean"]
    failed = object()  # deliberately not an admissible data object
    fig = r.build({"shared": failed, "x": [0, 2], "y": [20, 23]})
    assert list(fig.data(DataRole.Y).numeric()) == [20., 23.]
    fig = r.build({"shared": {"time": [0, 2], "mean": [20, 23]}})
    assert list(fig.data(DataRole.X).numeric()) == [0., 2.]
    with pytest.raises(TypeError):
        r.build({"shared": failed})
    with pytest.raises(DataError):
        r.build({"unknown": [1, 2]})


def test_recipe_unportable_original_key_warns_once_and_can_be_replaced(tmp_path):
    import pandas as pd
    from lichtung_plot import line
    from lichtung_plot.recipe import RecipeWarning
    from lichtung_plot import col
    from lichtung_plot.data import DataRole

    class Key:
        def __hash__(self):
            return 991

        def __str__(self):
            return "time"

    original = Key()
    fig = line(pd.DataFrame({original: [0, 2], "mean": [20, 23]}), x=col[original], y="mean")
    path = tmp_path / "pending.toml"
    with pytest.warns(RecipeWarning, match="plot.input.xy.x") as warning:
        r = fig.recipe(path)
    assert len(warning) == 1
    assert len(r.warnings()) == 1
    restored = Recipe.read(path)
    with pytest.raises(DataError, match="required"):
        restored.build({"data": {"time": [0, 2], "mean": [20, 23]}})
    restored.set_selector("plot.input.xy.x", key="time")
    assert not restored.warnings()
    actual = restored.build({"data": {"time": [0, 2], "mean": [20, 23]}})
    assert list(actual.data(DataRole.Y).numeric()) == [20., 23.]


def test_recaptured_fields_keep_compatible_batches_and_actual_labels():
    import pandas as pd
    from lichtung_plot import line
    from lichtung_plot.data import DataRole

    frame = pd.DataFrame({"time_mm": [0., 2.], "mean_value": [20., 24.],
                          "upper_value": [22., 26.]})
    plot = line(frame, x="time_mm", y="mean_value")
    same = plot.copy().band(lower="mean_value", upper="upper_value")
    assert [b.name for b in same.get_recipe().bindings()] == ["data"]

    frame["mean_value"] = [19., 23.]
    changed = plot.copy().band(lower="mean_value", upper="upper_value")
    r = changed.get_recipe()
    assert [b.name for b in r.bindings()] == ["data", "data_2"]
    assert {q.role for q in r.bindings()[1].requirements} == {"plot.band.lower", "plot.band.upper"}
    old = frame.copy()
    old["mean_value"] = [20., 24.]
    built = r.build({"data": old, "data_2": frame})
    assert built.data(DataRole.X).info.name == "time_mm"
    assert built.data(DataRole.Y).info.name == "mean_value"
    assert list(built.data(DataRole.Y).numeric()) == [20., 24.]
    assert list(built.data(DataRole.LOWER).numeric()) == [19., 23.]
    assert list(built.data(DataRole.UPPER).numeric()) == [22., 26.]

    # Unselected duplicate headers need not be resolved or imported.
    duplicated = pd.DataFrame([[0., 20., 10, 11], [2., 24., 12, 13]],
                              columns=["time_mm", "mean_value", "unused", "unused"])
    assert list(plot.get_recipe().build({"data": duplicated}).data(DataRole.Y).numeric()) == [20., 24.]


def test_recipe_native_text_numeric_and_independent_point_layer(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.coordinates import TickGeneration
    from lichtung_plot.data import DataRole
    from lichtung_plot.text import TextLayout, TextFit
    from lichtung_plot.formatting import NumericLocale

    x, y = [0., 1., 2., 3.], [2., 3., 2.5, 4.]
    confidence = [0., 0.25, 0.5, 1.]
    px, py = [1., 2.], [3.2, 2.8]
    format = lp.NumericFormat.from_specifier(".1f").copy_with(
        locale=NumericLocale.named("fr-FR"), suffix=" s"
    )
    calls = []
    def mapper(value):
        calls.append(value)
        return 0.2 + 0.8 * value
    plot = (lp.line(x=x, y=y).size(1000, 720)
            .title(lp.Text("Curve", layout=TextLayout(
                alignment="start", fit=TextFit.shrink_to(12.0))))
            .x_tick_generation(TickGeneration.exact_count(4))
            .x_tick_format(format)
            .guide_horizontal(2.5, color=Color(25, 130, 100, alpha=0.5), width=1.5)
            .point_layer(x=px, y=py, color=Color(25, 130, 100, alpha=0.5),
                         radius=5, alpha=0.6, legend_label="Points")
            .point_alpha(confidence, continuous=((0., 1.), mapper))
            .line_alpha(fixed=0.5))
    called = len(calls)
    path = tmp_path / "line.toml"
    recipe = plot.recipe(path)
    bindings = {"x": x, "y": y, "point_alpha": confidence, "points_x": px, "points_y": py}
    restored = Recipe.read(path).build(bindings)
    texts = _svg_texts(restored.render().encode("svg", preserve_text=True))
    assert {"Curve", "Points"} <= texts
    assert sum("," in text and text.endswith(" s") for text in texts) == 4
    assert list(restored.read_element(restored.element_ref(0)).numeric(DataRole.Y)) == py
    assert restored.get_line_alpha().get_fixed() == 0.5
    assert restored.get_point_alpha().values.values == pytest.approx((0.2, 0.4, 0.6, 1.0))
    assert len(calls) == called
    with pytest.raises(DataError, match="no declared value"):
        recipe.build({**bindings, "point_alpha": [0.0, 0.37, 0.5, 1.0]})

    marked = path.read_bytes()
    plot.x_tick_format(lp.NumericFormat(value_function=lambda _: "custom"))
    with pytest.raises(DataError, match="callback"):
        plot.recipe(path)
    assert path.read_bytes() == marked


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
    recipe = Recipe.read(path)
    recipe.check(inputs)
    plot = recipe.build(inputs)
    for annotations in (plot.get_significance(), plot.get_recipe().build(inputs).get_significance()):
        assert list(annotations[0].binding.marks.get_values()) == ["**", 0.04]
        assert [a.at_target().get_category() for a in annotations] == ["A", "B"]
        assert [a.facet_cell.get_single() for a in annotations] == ["north", "south"]


def test_wide_recipe_restores_pandas_raw_column_identities_and_author_labels(tmp_path):
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    a, b = 2**80 + 1, ("region", "B")
    original = pd.DataFrame({"time": [0., 5., 20.], a: [2., 3., 4.],
                             b: [3., 4., 5.], "quality": [.25, .5, .75]})
    plot = (lp.line(original, x="time", y=lp.cols[b, a])
            .column_labels(["SiteB", "SiteA"])
            .facet_column(Wide.columns())
            .point_alpha("quality", linear=((0., 1.), (.2, .8)))
            .size(1100, 700))
    path = tmp_path / "wide.toml"
    recipe = plot.recipe(path)
    assert [binding.name for binding in recipe.bindings()] == ["data"]
    selected = next(role for role in recipe.bindings()[0].requirements
                    if role.role == "plot.input.wide.y")
    assert selected.selector.keys == (b, a)
    assert selected.shape == ["plot.rows", "plot.columns"]
    built = Recipe.read(path).build({"data": original[["quality", a, "time", b]]})
    assert list(built.data(DataRole.HUE).value) == [b, a] * 3
    assert list(built.data(DataRole.FACET_COLUMN).value) == [b, a] * 3
    assert list(built.data(DataRole.X).numeric()) == [0., 0., 5., 5., 20., 20.]
    assert list(built.data(DataRole.Y).numeric()) == [3., 2., 4., 3., 5., 4.]
    assert built.get_point_alpha().values.values == pytest.approx((.35, .35, .5, .5, .65, .65))
    texts = _svg_texts(built.encode("svg", preserve_text=True))
    assert {"SiteB", "SiteA"} <= texts
    assert not any(str(a) in text for text in texts)
    assert "__lichtung_python_key_" not in path.read_text()


def test_generated_column_selector_keeps_exact_integer_supply_and_new_named_keys(tmp_path):
    import numpy as np
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.scales import Alpha

    data = np.array([[0., 2., 4.], [1., 3., 5.]])
    selectors = pd.DataFrame({"target": [1, 2], "quality": [.25, .75]})
    plot = lp.line(data, x=0, y=lp.cols[2, 1]).line_alpha(
        Alpha.columns("quality", column_key="target", data=selectors)
    )
    path = tmp_path / "columns.toml"
    recipe = plot.recipe(path)
    assert {binding.name for binding in recipe.bindings()} == {"data", "line_alpha"}
    requirement = next(
        role for binding in recipe.bindings() for role in binding.requirements
        if role.role == "plot.line_alpha.keys[0].values"
    )
    assert requirement.value_type == "column_index"
    recipe = Recipe.read(path)
    built = recipe.build({"data": data, "line_alpha": selectors})
    keys, values = built.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [1, 2]
    assert values.values == (.25, .75)
    named = pd.DataFrame(data, columns=["day", "left", "right"])
    rebound = recipe.build({"data": named, "line_alpha": selectors})
    keys, values = rebound.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == ["left", "right"]
    assert values.values == (.25, .75)
    again = rebound.get_recipe().build({"data": named, "line_alpha": selectors})
    keys, values = again.get_line_alpha().get_keyed()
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
    assert list(rebuilt.data(DataRole.X).numeric()) == [0., 0., 1., 1.]
    assert list(rebuilt.data(DataRole.Y).numeric()) == [1., 3., 2., 4.]
    assert list(rebuilt.data(DataRole.HUE)) == [0, 1, 0, 1]
    assert rebuilt.data(DataRole.Y).members(3).entries[0].members[0].address.value == (1, 1)


def test_rectangular_heatmap_recipe_preserves_grid_axes_and_cell_domains(tmp_path):
    import math
    import numpy as np
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    data = np.array([[-0., 2., 5.], [3., 4., 6.]])
    highlights = np.array([[False, True, False], [True, False, True]])
    ids = np.array([[11, 12, 13], [21, 22, 23]], dtype=np.uint64)
    plot = (lp.heatmap(grid=data)
            .x_labels(["X1", "X2", "X3"])
            .y_labels(["Y1", "Y2"])
            .highlight_cells(highlights)
            .source_rows(Wide.cells(ids))
            .fill_alpha(Wide.cells([.1, .2, .3, .4, .5, .6]))
            .size(900, 650))
    path = tmp_path / "grid.toml"
    recipe = plot.recipe(path)
    supplied = {"fill": data, "highlight_cells": highlights,
                "source_rows": ids, "fill_alpha": [.1, .2, .3, .4, .5, .6]}
    assert set(supplied) == {binding.name for binding in recipe.bindings()}
    assert "plot.input.grid" in ".".join(
        role.role for binding in recipe.bindings() for role in binding.requirements
    )
    built = Recipe.read(path).build(supplied)
    assert list(built.data(DataRole.X)) == [0, 1, 2, 0, 1, 2]
    assert list(built.data(DataRole.Y)) == [0, 0, 0, 1, 1, 1]
    fill = built.data(DataRole.FILL)
    assert list(fill) == list(data.ravel())
    assert math.copysign(1., fill[0]) == -1.
    assert fill.source_rows == (11, 12, 13, 21, 22, 23)
    assert fill.members(5).entries[0].members[0].address.value == (1, 2)
    assert list(built.data(DataRole.HIGHLIGHT_CELLS).boolean()) == [False, True, False, True, False, True]
    assert built.get_fill_alpha().values.values == (.1, .2, .3, .4, .5, .6)
    assert "__lichtung_grid_" not in path.read_text()
    assert any(
        role.shape == ["plot.rows", "plot.columns"]
        for binding in recipe.bindings() for role in binding.requirements
    )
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
    plot = lp.line(source, x="t", y=lp.cols[b, a]).hue(["A", "B", "C"]).group(["A", "B", "C"])
    recipe = plot.get_recipe()
    built = recipe.build({"data": source, "hue": ["A", "B", "C"], "group": ["A", "B", "C"]})
    built.hue(Wide.columns()).group(Wide.columns()).column_labels(["SiteB", "SiteA"]).size(1100, 700)
    built.line_alpha(Alpha.columns([.25, .75], column_key=[b, a]))
    built.point_alpha([.1, .4, .7]).facet_column(Wide.columns())
    assert list(built.data(DataRole.HUE)) == [b, a] * 3
    assert list(built.data(DataRole.GROUP)) == [b, a] * 3
    assert list(built.data(DataRole.FACET_COLUMN)) == [b, a] * 3
    keys, values = built.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [b, a]
    assert values.values == (.25, .75)
    assert built.get_point_alpha().values.values == (.1, .1, .4, .4, .7, .7)
    texts = _svg_texts(built.encode("svg", preserve_text=True))
    assert {"SiteB", "SiteA"} <= texts
    assert not any(str(a) in text for text in texts)


def test_generated_alpha_observation_roles_do_not_require_supplied_data():
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    source = pd.DataFrame({"A": [2., 3., 4.], "B": [4., 5., 7.]})
    plot = lp.scatter(source, by_row_position=True, y=lp.cols[:])
    plot.point_alpha(plot.data(DataRole.X).numeric(), linear=((0., 3.), (.2, .8)))
    recipe = plot.get_recipe()
    assert [binding.name for binding in recipe.bindings()] == ["data"]
    built = recipe.build({"data": source})
    assert built.get_point_alpha().values.values == pytest.approx((.2, .2, .4, .4, .6, .6))
    plot.point_alpha(plot.data(DataRole.HUE).category(), categories=lambda key: .2 if key == "A" else .8)
    recipe = plot.get_recipe()
    assert [binding.name for binding in recipe.bindings()] == ["data"]
    built = recipe.build({"data": source})
    assert built.get_point_alpha().values.values == (.2, .8, .2, .8, .2, .8)


def test_canvas_recipe_native_content_and_explicit_binding_owner_names(tmp_path):
    import lichtung_plot as lp
    import pandas as pd

    source = pd.DataFrame({"day": [0., 1., 2.], "rain": [1., 2., 3.]})
    plot = lp.line(source, x="day", y="rain")
    recipe = plot.get_recipe().rename_binding("data", "trend")
    left = recipe.build({"trend": source})
    right = recipe.build({"trend": source})
    plate = lp.Canvas.grid(1, 2).panel(0, 0, left).name_panel(0, 0, "left").panel(0, 1, right).name_panel(0, 1, "right")
    assert [binding.name for binding in plate.get_recipe().bindings()] == ["left_trend", "right_trend"]

    path = tmp_path / "native.toml"
    path.write_text('recipe_version="0.5.0"\n[bindings.model]\n'
                    '[canvas]\nrows=1\ncolumns=1\npanels=[{row=0,column=0,native={binding="model"}}]\n')
    built = Recipe.read(path).build({"model": plot})
    assert built.slots()[0].is_filled
    assert [binding.name for binding in built.get_recipe().bindings()] == ["model"]
    with pytest.raises(DataError):
        Recipe.read(path).build({"model": source})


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
    with pytest.raises(DataError):
        target.get_recipe(scope="style")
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
    assert target.get_title().parts[1].style == accent.parts[0].style
    gc.collect()
    assert reference() is not None
    copied.render()
    del copied
    gc.collect()
    assert reference() is None
    assert target.get_recipe().bindings()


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
    with pytest.raises(DataError):
        plan.get_recipe()
    assert callback.calls == 0
    plot.render()
    expected = callback.calls
    callback.calls = 0
    del plot, callback
    gc.collect()
    assert reference() is not None
    result = plan.compose()
    assert reference().calls == expected
    result.encode("png", scale=1)
    assert reference().calls == expected
    del plan
    gc.collect()
    assert reference() is None


def test_recipe_output_setter_restores_typed_region_and_encoder_without_changing_the_scene(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.layout import Rect
    from lichtung_plot.output import ExportRegion

    plot = lp.line(x=[1., 2., 3.], y=[2., 4., 3.]).size(600, 400)
    recipe = plot.get_recipe()
    data = {"x": [1., 2., 3.], "y": [2., 4., 3.]}
    with pytest.raises(DataError, match="explicit action"):
        recipe.run(bindings=data, output=tmp_path / "unknown.svg")
    region = ExportRegion.rect(Rect(10, 20, 40, 20)).pad(
        Insets(left=Length.px(2), right=Length.px(3), top=Length.px(1), bottom=Length.px(4))
    )
    path = tmp_path / "crop"
    assert recipe.set_output(action="image", output=path, device="png", region=region,
                             scale=2, transparent=True) is recipe
    destination = tmp_path / "recipe.toml"
    recipe.write(destination)
    restored = Recipe.read(destination)
    output = restored.run(bindings=data)
    assert (output.width, output.height) == (600., 400.)
    written = (tmp_path / "crop.png").read_bytes()
    assert written == output.encode("png", region=region, scale=2, transparent=True)
    with pytest.raises(DataError):
        restored.set_output(action="image", output=path, device="svg", scale=2)
    restored.run(bindings=data)
    assert (tmp_path / "crop.png").read_bytes() == written
    restored.set_output(action="layout")
    assert restored.run(bindings=data).viewport.width == 600.
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        restored.run(bindings=data, cancel=token)


def test_bend_survives_late_path_binding_and_recapture_but_not_style_transfer(tmp_path):
    from lichtung_plot import Drawing, RenderError, Text
    from lichtung_plot.elements import Path2D
    from lichtung_plot.text import TextRun

    path = tmp_path / "river.toml"
    path.write_text("""
recipe_version="0.5.0"
[bindings.route]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
name="river"
[[plot.added_layers.elements]]
kind="path_text"
text={runs=[{plain="O",style={underline=true}}]}
transform="figure_px"
guide={path={binding="route"},bend=true}
""", encoding="utf-8")
    full = Recipe.read(path)
    circle = Path2D.circle(100, 100, 60)
    local = Drawing().pathtext(circle, "N", transform="figure_px", name="river")
    local.apply_style(full.style())
    leaf = local.element_ref(parent=local.element_ref("river"))
    label = local.read_element(leaf).get_path_text()
    assert label.text == Text.runs([TextRun.plain("N", underline=True)])
    assert label.bend is False

    full.build({"route": circle}).get_recipe().write(path)
    rebuilt = Recipe.read(path).build()
    leaf = rebuilt.element_ref(parent=rebuilt.element_ref("river"))
    assert rebuilt.read_element(leaf).get_path_text().bend is True
    with pytest.raises(RenderError, match="continuously bent"):
        rebuilt.render().encode("svg", preserve_text=True)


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
    assert requirement.value_type == "path2d"
    outline = Drawing().title("O").render().text_outline(TextTarget.title(), space="local")
    recipe.check({"ink": outline})
    with pytest.raises(DataError, match=r"elements\[0\]\.path.*Path2D"):
        recipe.build({"ink": [0, 1, 2]})
    recipe.set_selector(requirement.role, index=-1)
    drawing = recipe.build({"ink": [None, outline]})
    leaf = drawing.element_ref(parent=drawing.element_ref(name="copy"))
    assert drawing.read_element(leaf).get_path() == outline
    assert not drawing.get_recipe().bindings()
