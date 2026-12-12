"""Native declarations use the core's versioned TOML codec."""

import pytest

from lichtung_plot import Color, Theme, DataError
from lichtung_plot.layout import Insets, Length, RelativeSpacing
from lichtung_plot.operation import CancelToken
from lichtung_plot.errors import CancelledError
from lichtung_plot.recipe import Recipe
from lichtung_plot.theme import SurfaceTheme


def test_native_template_uses_explicit_modes_and_marks_fillable_roles(tmp_path):
    from lichtung_plot import Canvas, plots

    with pytest.raises(DataError, match="xy, wide, indexed"):
        Recipe.template("line")
    assert Recipe.template_modes("forest") == ["intervals"]
    assert Recipe.template_modes("coefficient") == ["estimates", "intervals"]
    path = tmp_path / "trend.toml"
    path.write_text(Recipe.template("line", input_mode="xy"), encoding="utf-8")
    recipe = Recipe.read(path)
    assert {warning.field for warning in recipe.warnings()} == {
        "plot.input.xy.x", "plot.input.xy.y",
    }
    with pytest.raises(DataError, match="required"):
        recipe.check()
    recipe.set_selector("plot.input.xy.x", key="day")
    recipe.set_selector("plot.input.xy.y", key="mean")
    source = tmp_path / "trend.csv"
    source.write_text("day,mean\n1,3\n2,5\n", encoding="utf-8")
    recipe.set_binding_source("data", source)
    recipe.check()
    assert isinstance(recipe.build(), plots.Line)
    assert not recipe.warnings()
    path.write_text(Recipe.template("canvas_layout"), encoding="utf-8")
    canvas = Recipe.read(path).build()
    assert isinstance(canvas, Canvas)
    assert [slot.name for slot in canvas.slots()] == ["overview", "detail"]
    assert all(not slot.is_filled for slot in canvas.slots())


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


def test_theme_recipe_owns_complete_native_values_and_ignores_context(tmp_path):
    base = Theme.nature()
    title = base.typography.root.title.copy_with(
        family=['"sans-serif"', "SANS-SERIF", "A missing literal family"],
        font_size=18.5, color=Color(25, 130, 100, alpha=0.5),
    )
    custom = base.copy_with(
        typography=base.typography.copy_with(root=base.typography.root.copy_with(title=title)),
        composition=base.composition.copy_with(
            root_padding=Insets.all(Length.em(RelativeSpacing.ratio(1, 3))),
        ),
        surfaces=SurfaceTheme(
            canvas_root=Color.hex("#19826480"),
            plot_panel=Color(25, 130, 100, alpha=0.5),
        ),
    )
    path = tmp_path / "theme.toml"
    declaration = custom.recipe(path)
    assert isinstance(declaration, Recipe)
    assert declaration.theme() == custom
    assert declaration.build() == custom
    with Theme.context(Theme.chi()):
        restored = Recipe.read(path).theme()
    assert restored == custom
    assert restored.typography.root.title.family == title.family
    assert restored.composition.root_padding.left.value == RelativeSpacing.ratio(1, 3)
    assert restored.surfaces.canvas_root.alpha != restored.surfaces.plot_panel.alpha
    memory = custom.get_recipe()
    assert memory.theme() == restored
    saved = tmp_path / "copy.toml"
    memory.write(saved)
    assert Recipe.read(saved).theme() == custom


def test_recipe_path_and_unknown_field_diagnostics(tmp_path):
    path = tmp_path / "paper.toml"
    copy = tmp_path / "copy.toml"
    source = ('recipe_version = "0.5.0"\n[theme]\npreset = "science"\n'
              '[theme.axes]\ngrid = false\n')
    # TOML accepts both line endings. A native declaration round-trip retains
    # content, while the document serializer may normalize the line endings.
    for newline in ("\n", "\r\n"):
        original = source.replace("\n", newline).encode("utf-8")
        path.write_bytes(original)
        recipe = Recipe.read(path)
        assert recipe.theme().axes.grid is None
        assert recipe.theme().surfaces == Theme.science().surfaces
        recipe.write(copy)
        assert copy.read_text(encoding="utf-8") == source
        assert Recipe.read(copy).theme() == recipe.theme()
        assert path.read_bytes() == original
    path.write_text('recipe_version = "0.5.0"\n[theme.axes]\ngrids = false\n', encoding="utf-8")
    with pytest.raises(DataError, match="theme.*axes.*grids"):
        Recipe.read(path)
    with pytest.raises(FileNotFoundError):
        Recipe.read(tmp_path / "missing.toml")
    token = CancelToken()
    token.cancel()
    before = path.read_bytes()
    with pytest.raises(CancelledError):
        Theme.publication().recipe(path, cancel=token)
    assert path.read_bytes() == before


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


def test_derived_default_source_and_python_errors_are_lazy(tmp_path):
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
    assert r.set_binding_source("shared", None) is r
    with pytest.raises(DataError, match="cyclic"):
        r.set_binding_source("shared", binding="x")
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


def test_reader_data_roles_and_real_file_formats(tmp_path):
    import numpy as np
    import polars as pl
    from lichtung_plot.data import DataRole

    path = tmp_path / "trend.toml"
    path.write_text(
        'recipe_version = "0.5.0"\n[bindings]\npath="trend.csv"\n'
        '[plot]\nkind="line"\n[plot.input.xy]\nx="day"\ny="mean"\n',
        encoding="utf-8",
    )
    (tmp_path / "trend.csv").write_text("day,mean\n0,20\n2,23\n")
    (tmp_path / "trend.tsv").write_text("day\tmean\n0\t20\n2\t23\n")
    (tmp_path / "trend.json").write_text('{"day":[0,2],"mean":[20,23],"unused":[[[1]]]}')
    np.save(tmp_path / "trend.npy", np.asfortranarray([[0., 20.], [2., 23.]]))
    np.savez_compressed(tmp_path / "trend.npz", day=[0., 2.], mean=[20., 23.])
    pl.DataFrame({"day": [0., 2.], "mean": [20., 23.]}).write_parquet(
        tmp_path / "trend.parquet", compression="snappy"
    )
    r = Recipe.read(path)
    for extension in ("csv", "tsv", "json", "npy", "npz", "parquet"):
        kwargs = {"key_map": {"day": {"index": 0}, "mean": {"index": 1}}} if extension == "npy" else {}
        r.set_binding_source("data", tmp_path / f"trend.{extension}", **kwargs)
        fig = r.build()
        assert list(fig.data(DataRole.X).numeric()) == [0., 2.]
        assert list(fig.data(DataRole.Y).numeric()) == [20., 23.]
    old_file = tmp_path / "original.csv"
    old_file.write_text("day,mean\n001,20\n002,23\n")
    r.set_binding_source("data", old_file)
    assert list(r.build().data(DataRole.X).numeric()) == [1., 2.]
    path.write_text(
        'recipe_version = "0.5.0"\n[bindings]\npath="original.csv"\n'
        '[plot]\nkind="horizontal_bar"\n[plot.input.estimates]\ncategory="day"\nvalue="mean"\n',
        encoding="utf-8",
    )
    figure = Recipe.read(path).build()
    assert list(figure.data(DataRole.CATEGORY).category()) == ["001", "002"]


def test_recaptured_fields_keep_compatible_batches_and_actual_labels():
    import pandas as pd
    from lichtung_plot import line
    from lichtung_plot.data import DataRole

    frame = pd.DataFrame({"time_mm": [0., 2.], "mean_value": [20., 24.],
                          "upper_value": [22., 26.]})
    plot = line(frame, x="time_mm", y="mean_value")
    assert plot.get_recipe().build({"data": frame}).render().encode("svg") == plot.render().encode("svg")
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
    assert list(built.data(DataRole.Y).numeric()) == [20., 24.]
    assert built.render().encode("svg") == changed.render().encode("svg")

    # Unselected duplicate headers need not be resolved or imported.
    duplicated = pd.DataFrame([[0., 20., 10, 11], [2., 24., 12, 13]],
                              columns=["time_mm", "mean_value", "unused", "unused"])
    assert list(plot.get_recipe().build({"data": duplicated}).data(DataRole.Y).numeric()) == [20., 24.]

def test_recipe_native_text_numeric_and_independent_point_layer(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.coordinates import TickGeneration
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
            .title(lp.Text("Observed curve", layout=TextLayout(
                alignment="start", fit=TextFit.shrink_to(12.0))))
            .x_tick_generation(TickGeneration.exact_count(4))
            .x_tick_format(format)
            .guide_horizontal(2.5, color=Color(25, 130, 100, alpha=0.5), width=1.5)
            .point_layer(x=px, y=py, color=Color(25, 130, 100, alpha=0.5),
                         radius=5, alpha=0.6, legend_label="Selected observations")
            .point_alpha(confidence, continuous=((0., 1.), mapper))
            .line_alpha(fixed=0.5))
    called = len(calls)
    path = tmp_path / "line.toml"
    recipe = plot.recipe(path)
    bindings = {"x": x, "y": y, "point_alpha": confidence, "points_x": px, "points_y": py}
    restored = Recipe.read(path).build(bindings)
    assert restored.render().encode("svg") == plot.render().encode("svg")
    assert restored.get_line_alpha().get_fixed() == 0.5
    assert restored.get_point_alpha().values.get_mapping().get_continuous() == (
        plot.get_point_alpha().values.get_mapping().get_continuous())
    assert len(calls) == called
    with pytest.raises(DataError, match="no declared value"):
        recipe.build({**bindings, "point_alpha": [0.0, 0.37, 0.5, 1.0]})

    marked = path.read_bytes()
    plot.x_tick_format(lp.NumericFormat(value_function=lambda _: "custom"))
    with pytest.raises(DataError, match="callback"):
        plot.recipe(path)
    assert path.read_bytes() == marked


def test_recipe_facet_and_explicit_status_keep_actual_configuration():
    import lichtung_plot as lp
    from lichtung_plot.text import TextLayout

    x, y = [0., 1., 2., 3.], [2., 3., 4., 5.]
    region = ["west", "west", "east", "east"]
    p = (lp.line(x=x, y=y).size(1000, 720)
         .facet_wrap(region, 2).facet_scales("free_x")
         .x_tick_text_layout(TextLayout(alignment="center")))
    r = p.get_recipe()
    actual = r.build({"x": x, "y": y, "facet_wrap": region})
    assert actual.render().encode("svg") == p.render().encode("svg")

    term, estimates = ["A", "B"], [1., None]
    statuses = ["estimated", "not_estimable"]
    p = lp.coefficient(term=term, estimate=estimates).estimate_status(statuses)
    r = p.get_recipe()
    actual = r.build({"term": term, "estimate": estimates, "estimate_status": statuses})
    assert actual.get_estimate_status().statuses == p.get_estimate_status().statuses
    assert actual.render().encode("svg") == p.render().encode("svg")

def test_recipe_color_domains_and_supplied_histogram_overlay_preserve_geometry():
    import lichtung_plot as lp
    from lichtung_plot.scales import ColorDomain, ContinuousColorScale

    x, y, fill = ["a", "b", "a", "b"], ["one", "one", "two", "two"], [-1., 1., None, None]
    plot = (lp.heatmap(x=x, y=y, fill=fill).size(900, 650)
            .continuous_color_scale(ContinuousColorScale.diverging(0., domain=ColorDomain(-2., 2.)))
            .annotations(True).cell_value_format(lp.NumericFormat.from_specifier(".1f"))
            .heatmap_null_row_annotation("two", "Not available"))
    r = plot.get_recipe()
    assert r.build({"x": x, "y": y, "fill": fill}).render().encode("svg") == plot.render().encode("svg")

    samples = [0., 1., 2., 3., 4., 5.]
    kx, ky = [0., 2.5, 5.], [0.1, 0.2, 0.1]
    plot = lp.histogram(samples=samples).stat("density").bins(count=5).composite_precomputed_kde(x=kx, y=ky)
    r = plot.get_recipe()
    assert r.build({"values": samples, "kde_x": kx, "kde_y": ky}).render().encode("svg") == plot.render().encode("svg")

@pytest.mark.parametrize("backend", ["pandas", "polars"])
def test_recipe_preserves_supplied_significance_and_independent_result_domains(tmp_path, backend):
    import importlib
    import lichtung_plot as lp

    table = importlib.import_module(backend).DataFrame
    main = table({"category": ["A", "B", "A", "B"],
                  "value": [2., 3., 2.5, 3.5],
                  "site": ["north", "north", "south", "south"]})
    marks = table({"target": ["A", "B"], "grade": ["hit", "miss"],
                   "where": ["north", "south"]})
    pairs = table({"end": ["B"], "p": [0.004], "where": ["north"]})
    mapping = [("unused", 1.2), ("hit", "*"), ("miss", 0.15)]
    plot = (lp.bar(main, category="category", estimate="value")
            .facet_column("site").size(1200, 850)
            .significance_attached(marks, target="target", marks="grade",
                                   mapping=mapping, split="where")
            .significance_pairwise(pairs, left_value="A", right="end",
                                   marks="p", split="where")
            .significance_attached(target_value="A", mark="**", facet="south"))
    path = tmp_path / "results.toml"
    recipe = plot.recipe(path)
    assert {binding.name for binding in recipe.bindings()} == {"data", "results", "results_2"}
    inputs = {"data": main, "results": marks, "results_2": pairs}
    loaded = Recipe.read(path)
    loaded.check(inputs)
    built = loaded.build(inputs)
    assert built.render().encode("png", scale=1) == plot.render().encode("png", scale=1)
    annotations = built.get_significance()
    assert [a.mark for a in annotations] == ["*", 0.15, 0.004, "**"]
    assert [a.binding_row for a in annotations] == [0, 1, 0, 0]
    first, supplied = annotations[0].binding.marks.get_categories()
    assert list(first) == ["hit", "miss"]
    assert supplied == tuple(mapping)
    assert list(annotations[0].get_significance_split().get_wrap()) == ["north", "south"]
    assert annotations[2].binding.get_pairwise()[0].get_fixed().get_category() == "A"
    assert list(annotations[2].binding.marks.get_p_values()) == [0.004]
    assert annotations[3].binding.facets.get_fixed().get_single() == "south"
    replacement = table({"target": ["B"], "grade": ["hit"], "where": ["south"]})
    changed = loaded.build({**inputs, "results": replacement})
    assert [a.mark for a in changed.get_significance()] == ["*", 0.004, "**"]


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
    annotations = plot.get_significance()
    assert list(annotations[0].binding.marks.get_values()) == ["**", 0.04]
    assert [a.at_target().get_category() for a in annotations] == ["A", "B"]
    assert [a.facet_cell.get_single() for a in annotations] == ["north", "south"]
    assert plot.get_recipe().build(inputs).render().encode("svg") == plot.render().encode("svg")

def test_wide_recipe_restores_pandas_raw_column_identities_and_author_labels(tmp_path):
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    a, b = 2**80 + 1, ("region", "B")
    original = pd.DataFrame({"time": [0., 5., 20.], a: [2., 3., 4.],
                             b: [3., 4., 5.], "quality": [.25, .5, .75]})
    plot = (lp.line(original, x="time", y=lp.cols[b, a])
            .column_labels(["Site B", "Site A"])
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
    assert list(built.data(DataRole.X).numeric()) == [0., 0., 5., 5., 20., 20.]
    assert built.get_point_alpha().values.values == plot.get_point_alpha().values.values
    assert built.render().encode("png", scale=1) == plot.render().encode("png", scale=1)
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
    assert built.render().encode("svg") == plot.render().encode("svg")
    named = pd.DataFrame(data, columns=["day", "left", "right"])
    rebound = recipe.build({"data": named, "line_alpha": selectors})
    keys, values = rebound.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == ["left", "right"]
    assert values.values == (.25, .75)
    again = rebound.get_recipe().build({"data": named, "line_alpha": selectors})
    assert again.render().encode("svg") == rebound.render().encode("svg")
    with pytest.raises(DataError, match="exact integers"):
        recipe.build({"data": named, "line_alpha": selectors.assign(target=[1., 2.])})


def test_dynamic_wide_recipe_repeats_row_scope_even_from_single_column():
    import polars as pl
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    original = pl.DataFrame({"A": [1., 2.], "unused": ["x", "y"]})
    plot = (lp.scatter(original, by_row_position=True, numeric_only=True)
            .hue(["north", "south"]).point_alpha([.25, .75]))
    recipe = plot.get_recipe()
    replacement = pl.DataFrame({"B": [3., 4., 5.], "A": [1., 2., 3.],
                                "unused": ["x", "y", "x"]})
    built = recipe.build({"data": replacement, "hue": ["a", "b", "a"],
                          "point_alpha": [.2, .5, .8]})
    assert list(built.data(DataRole.X).numeric()) == [0., 0., 1., 1., 2., 2.]
    assert list(built.data(DataRole.Y).numeric()) == [3., 1., 4., 2., 5., 3.]
    assert list(built.data(DataRole.HUE).category()) == ["a", "a", "b", "b", "a", "a"]
    assert built.get_point_alpha().values.values == (.2, .2, .5, .5, .8, .8)
    explicit = plot.copy().hue(Wide.cells(["north", "south"])).get_recipe()
    with pytest.raises(DataError):
        explicit.build({"data": replacement, "hue": ["a", "b", "a"],
                        "point_alpha": [.2, .5, .8]})

def test_recipe_tuple_key_vectors_do_not_become_rectangles():
    import pandas as pd
    import lichtung_plot as lp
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
    assert built.render().encode("png", scale=1) == plot.render().encode("png", scale=1)

    # The same host list syntax is rectangular in a numeric collection role.
    plot = lp.line(x=[0., 1.], y=[[1., 3.], [2., 4.]])
    rebuilt = plot.get_recipe().build({"x": [0., 1.], "y": [[1., 3.], [2., 4.]]})
    assert rebuilt.render().encode("png", scale=1) == plot.render().encode("png", scale=1)

def test_rectangular_heatmap_recipe_preserves_grid_axes_and_cell_domains(tmp_path):
    import numpy as np
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole, Wide

    data = np.array([[-0., 2., 5.], [3., 4., 6.]])
    highlights = np.array([[False, True, False], [True, False, True]])
    ids = np.array([[11, 12, 13], [21, 22, 23]], dtype=np.uint64)
    plot = (lp.heatmap(grid=data)
            .x_labels(["First", "Second", "Third"])
            .y_labels(["Top", "Bottom"])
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
    assert list(built.data(DataRole.FILL)) == list(data.ravel())
    assert built.data(DataRole.FILL).members(5).entries[0].members[0].address.value == (1, 2)
    assert built.render().encode("png", scale=1) == plot.render().encode("png", scale=1)
    assert "__lichtung_grid_" not in path.read_text()
    assert any(
        role.shape == ["plot.rows", "plot.columns"]
        for binding in recipe.bindings() for role in binding.requirements
    )
    for name in ("highlight_cells", "source_rows"):
        with pytest.raises(DataError):
            recipe.build({**supplied, name: supplied[name].T})
    built.x_labels(["One", "Two", "Three"])
    built.y_labels(["A", "B"])
    built.highlight_cells(~highlights)
    edited = built.get_recipe().build({**supplied, "highlight_cells": ~highlights})
    assert edited.render().encode("png", scale=1) == built.render().encode("png", scale=1)


def test_grid_row_labels_remain_bound_and_literal_labels_replace_them(tmp_path):
    import polars as pl
    import lichtung_plot as lp

    source = pl.DataFrame({"A": [1., 2., 3.], "B": [2., 3., 4.],
                           "label": ["Alpha", "Beta", "Gamma"]})
    plot = lp.heatmap(source, grid=lp.cols["B", "A"]).y_labels("label")
    path = tmp_path / "bound-grid.toml"
    recipe = plot.recipe(path)
    assert {binding.name for binding in recipe.bindings()} == {"data"}
    text = path.read_text()
    assert "row_labels" in text
    assert "Alpha" not in text and "Beta" not in text and "Gamma" not in text
    new = pl.DataFrame({"label": ["North", "South"], "A": [2., 3.], "B": [4., 7.]})
    built = recipe.build({"data": new})
    expected = lp.heatmap(new, grid=lp.cols["B", "A"]).y_labels("label")
    assert built.render().encode("png", scale=1) == expected.render().encode("png", scale=1)
    built.y_labels(["Literal 1", "Literal 2"])
    built.recipe(path)
    assert "row_labels" not in path.read_text()
    assert "Literal 1" in path.read_text()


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
    built.hue(Wide.columns()).group(Wide.columns()).column_labels(["Site B", "Site A"])
    built.line_alpha(Alpha.columns([.25, .75], column_key=[b, a]))
    built.point_alpha([.1, .4, .7]).facet_column(Wide.columns())
    assert list(built.data(DataRole.HUE)) == [b, a] * 3
    assert built.get_point_alpha().values.values == (.1, .1, .4, .4, .7, .7)
    expected = (lp.line(source, x="t", y=lp.cols[b, a]).column_labels(["Site B", "Site A"])
                .line_alpha(Alpha.columns([.25, .75], column_key=[b, a]))
                .point_alpha([.1, .4, .7]).facet_column(Wide.columns()))
    assert built.render().encode("png", scale=1) == expected.render().encode("png", scale=1)


def test_matrix_collection_recipe_retains_origin_and_dynamic_selection(tmp_path):
    import numpy as np
    import pandas as pd
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    data = np.array([[1., 2., 3.], [3., 4., 2.], [2., 1., 4.], [5., 4., 6.]])
    plot = lp.matrix(data, variables=lp.cols[2, 0]).column_labels(["First", "Second"])
    path = tmp_path / "matrix.toml"
    built = plot.recipe(path).build({"data": data})
    assert [value.key for value in built.data(DataRole.VARIABLES).value.variables] == [2, 0]
    assert built.render().encode("png", scale=1) == plot.render().encode("png", scale=1)
    built.column_labels(["Other 1", "Other 2"])
    assert built.get_recipe().build({"data": data}).render().encode("png", scale=1) == built.render().encode("png", scale=1)
    original = pd.DataFrame({"a": [1., 2., 3.], "b": [3., 2., 4.], "unused": ["a", "b", "c"]})
    dynamic = lp.matrix(original, numeric_only=True).get_recipe()
    replacement = original.assign(c=[2., 4., 1.])[["c", "unused", "b", "a"]]
    rebuilt = dynamic.build({"data": replacement})
    assert [value.key for value in rebuilt.data(DataRole.VARIABLES).value.variables] == ["c", "b", "a"]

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
    assert built.get_point_alpha().values.values == plot.get_point_alpha().values.values
    plot.point_alpha(plot.data(DataRole.HUE).category(), categories=lambda key: .2 if key == "A" else .8)
    recipe = plot.get_recipe()
    assert [binding.name for binding in recipe.bindings()] == ["data"]
    built = recipe.build({"data": source})
    assert built.get_point_alpha().values.values == (.2, .8, .2, .8, .2, .8)
    assert built.render().encode("png", scale=1) == plot.render().encode("png", scale=1)

def test_canvas_full_and_fillable_layout_retain_spans_and_scientific_names(tmp_path):
    import lichtung_plot as lp
    import pandas as pd
    from lichtung_plot.data import DataRole
    from lichtung_plot.layout import GridCellState, PanelPath

    data = pd.DataFrame({"day": [0., 1., 2.], "rain": [2., 3., 4.]})
    with Theme.context(Theme.nature()):
        canvas = lp.Canvas.grid(2, 2).theme(Theme.science())
    plot = lp.line(data, x="day", y="rain").default_theme(Theme.chi())
    canvas.panel(0, 0, plot, row_span=2).name_panel(0, 0, "overview")
    canvas.panel(0, 1, lp.line(data, x="day", y="rain").theme(Theme.chi())).name_panel(0, 1, "detail")
    canvas.reserve(1, 1, min_width=120, min_height=60)
    canvas.range_group("x", ["overview", "detail"]).size(1200, 720)
    path = tmp_path / "plate.toml"
    recipe = canvas.recipe(path)
    assert [binding.name for binding in recipe.bindings()] == ["overview_data", "detail_data"]
    supplied = {"overview_data": data, "detail_data": data}
    built = Recipe.read(path).build(supplied)
    assert isinstance(built, lp.Canvas)
    assert built.get_theme() == Theme.science()
    assert built.get_default_theme() == Theme.nature()
    assert built.render().encode("png", scale=1) == canvas.render().encode("png", scale=1)
    recipe.set_selector("canvas.panels[1].plot.input.xy.y", key="rain")
    recipe.check(supplied)
    role = built.data_roles(role=DataRole.Y, panel=PanelPath.root().panel("overview"))[0]
    assert list(built.data(role.reference)) == [2., 3., 4.]

    layout = canvas.recipe(path, scope="layout")
    assert layout.bindings() == []
    with Theme.context(Theme.publication()):
        template = Recipe.read(path).build()
    assert template.get_theme() == Theme.science()
    assert template.get_default_theme() == Theme.nature()
    assert [(slot.name, slot.row_span, slot.is_filled, slot.reservation) for slot in template.slots()] == [
        ("overview", 2, False, None), ("detail", 1, False, None), (None, 1, False, (120., 60.)),
    ]
    template.panel("overview", plot)
    assert template.slots()[0].row_span == 2
    report = template.layout_report()
    assert [cell.state for cell in report.grid_cells] == [
        GridCellState.FILLED, GridCellState.VACANT, GridCellState.COVERED, GridCellState.RESERVED,
    ]
    template.panel("detail", plot)
    assert template.layout_report() is not None
    assert all(not slot.is_filled for slot in layout.build().slots())


def test_canvas_recipe_fixed_sources_and_relative_asset_paths(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.composition import ImageAsset, Placement

    rectangle = b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='12'><rect width='24' height='12' fill='red'/></svg>"
    photo = ImageAsset.from_svg_bytes(rectangle)
    frozen = lp.scatter(x=[1., 2.], y=[2., 3.]).size(500, 400).render()
    canvas = lp.Canvas.grid(1, 3).size(1500, 500)
    canvas.panel(0, 0, photo, width=120, fit="contain")
    canvas.panel(0, 1, frozen)
    canvas.reserve(0, 2, min_width=120, min_height=60)
    canvas.panel(Placement(photo, slot=(0, 2), fit="contain"))
    recipe = canvas.get_recipe()
    assert [binding.name for binding in recipe.bindings()] == ["panel_0_0_asset", "panel_0_1_frozen", "placement_0_asset"]
    supplied = {"panel_0_0_asset": photo, "panel_0_1_frozen": frozen, "placement_0_asset": photo}
    built = recipe.build(supplied)
    assert [binding.name for binding in built.get_recipe().bindings()] == list(supplied)
    assert built.render().encode("png", scale=1) == canvas.render().encode("png", scale=1)
    with pytest.raises(DataError):
        recipe.build({**supplied, "panel_0_1_frozen": photo})

    file = tmp_path / "image.toml"
    file.write_text('recipe_version="0.5.0"\n[bindings.photo]\npath="${NO_LICHTUNG_ASSET_DIR}/unavailable.svg"\n'
                    '[canvas]\nrows=1\ncolumns=2\n'
                    'panels=[{row=0,column=0,asset="local.svg"}, {row=0,column=1,asset={binding="photo"}}]\n')
    recipe = Recipe.read(file)
    other = tmp_path / "other"
    other.mkdir()
    recipe.write(other / "copy.toml")
    (tmp_path / "local.svg").write_bytes(rectangle)
    rebuilt = Recipe.read(other / "copy.toml").build({"photo": photo})
    assert rebuilt.render().width > 0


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

def test_style_transfers_actual_appearance_and_preserves_target_inputs(tmp_path):
    import lichtung_plot as lp
    import pandas as pd
    from lichtung_plot.data import DataRole
    from lichtung_plot.text import TextLayout

    jan_data = pd.DataFrame({"day": [1., 2., 3.], "rain": [2., 4., 3.]})
    feb_data = pd.DataFrame({"day": [4., 5., 6.], "rain": [3., 7., 4.]})
    style = Theme.nature().typography.root.title.copy_with(
        font_size=16., color=Color(180, 30, 20),
    )
    first = (lp.line(jan_data, x="day", y="rain")
             .default_theme(Theme.nature())
             .title(lp.Text("January rainfall", style=style, layout=TextLayout(alignment="start")))
             .line_alpha(fixed=0.5))
    black = style.copy_with(font_size=12., color=Color(0, 0, 0))
    feb = (lp.line(feb_data, x="day", y="rain").default_theme(Theme.chi())
           .title(lp.Text("February rainfall", style=black))
           .x_limits(3., 7.).size(950, 630))
    path = tmp_path / "paper.toml"
    recipe = first.recipe(path, scope="style")
    assert recipe.bindings() == []
    recipe.check()
    assert "January rainfall" not in path.read_text()
    assert "default_theme" not in path.read_text()
    with pytest.raises(DataError):
        recipe.build()
    expected = (lp.line(feb_data, x="day", y="rain")
                .default_theme(Theme.chi()).theme(Theme.nature())
                .title(lp.Text("February rainfall", style=style, layout=TextLayout(alignment="start")))
                .line_alpha(fixed=0.5).x_limits(3., 7.).size(950, 630))
    expected_svg = expected.render().encode("svg", preserve_text=True)
    full_projection = first.get_recipe().style()
    for source in (recipe, path, Recipe.read(path), full_projection):
        target = feb.copy()
        assert target.apply_style(source) is target
        assert target.get_default_theme() == Theme.chi()
        assert target.get_theme() == Theme.nature()
        assert list(target.data(DataRole.Y)) == [3., 7., 4.]
        assert target.render().encode("svg", preserve_text=True) == expected_svg

    original = feb.render().encode("svg")
    with pytest.raises(DataError):
        feb.apply_style(lp.scatter(x=[1., 2.], y=[2., 1.]).get_recipe(scope="style"))
    with pytest.raises(DataError):
        feb.apply_style(first.get_recipe())
    assert feb.render().encode("svg") == original
    with pytest.raises(CancelledError):
        cancel = CancelToken()
        cancel.cancel()
        feb.apply_style(recipe, cancel=cancel)
    assert feb.render().encode("svg") == original


def test_project_selected_canvas_style_without_adopting_observations(tmp_path):
    import lichtung_plot as lp

    path = tmp_path / "plate.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.obs]\npath="missing.csv"\n'
        '[canvas]\nrows=1\ncolumns=2\ndefault_theme.preset="nature"\n'
        '[[canvas.panels]]\nname="left"\nrow=0\ncolumn=0\nplot.kind="line"\n'
        'plot.default_theme.preset="science"\nplot.input.xy={binding="obs",x="day",y="rain"}\n'
        '[[canvas.panels]]\nname="right"\nrow=0\ncolumn=1\nplot.kind="line"\n'
        'plot.theme.preset="chi"\nplot.input.xy={binding="obs",x="day",y="rain"}\n'
    )
    full = Recipe.read(path)
    target = lp.line(x=[1., 2., 3.], y=[3., 2., 4.]).default_theme(Theme.chi())
    for owner in ("left", (0, 0)):
        style = full.style(owner=owner)
        assert style.bindings() == []
        assert target.copy().apply_style(style).get_theme() == Theme.nature()
    assert target.copy().apply_style(full.style(owner="right")).get_theme() == Theme.chi()
    canvas = (lp.Canvas.grid(2, 1)
              .panel(0, 0, target.copy().theme(Theme.science())).name_panel(0, 0, "right")
              .panel(1, 0, target.copy().theme(Theme.publication())).name_panel(1, 0, "left")
              .size(900, 1100))
    style = full.style()
    assert canvas.apply_style(style) is canvas
    assert canvas.get_theme() == Theme.nature()
    layout = canvas.get_recipe(scope="layout")
    with pytest.raises(DataError):
        canvas.apply_style(layout)
    assert canvas.render().width == 900
    assert canvas.get_recipe(scope="style").bindings() == []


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

def test_native_composition_plan_keeps_real_base_and_placement_dependencies(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.composition import CompositionPlan, ImageAsset, Placement
    from lichtung_plot.layout import PanelPath, RectRef

    badge = ImageAsset.from_svg_bytes(
        b"<svg xmlns='http://www.w3.org/2000/svg' width='20' height='10'><rect width='20' height='10' fill='red'/></svg>"
    )
    plot = lp.line(x=[0., 1., 2.], y=[2., 3., 4.]).title("Original plate")
    canvas = lp.Canvas.grid(1, 2).panel(0, 0, plot).name_panel(0, 0, "overview")
    canvas.reserve(0, 1, min_width=200, min_height=120).size(1100, 650)
    plan = CompositionPlan(canvas, [Placement(badge, slot=(0, 1), fit="contain")])
    expected = plan.compose().encode("svg")
    canvas.title("Later edit")
    assert plan.compose().encode("svg") == expected
    path = tmp_path / "plan.toml"
    recipe = plan.recipe(path)
    supplied = {"base_overview_x": [0., 1., 2.], "base_overview_y": [2., 3., 4.],
                "placement_0_asset": badge}
    assert [binding.name for binding in recipe.bindings()] == list(supplied)
    rebuilt = Recipe.read(path).build(supplied)
    assert isinstance(rebuilt, CompositionPlan)
    assert rebuilt.compose().encode("svg") == expected
    assert rebuilt.compose().layout_report().rect(RectRef.plot_area(PanelPath.root().panel("overview"))) is not None
    assert len(recipe.placements({"placement_0_asset": badge})) == 1
    recipe.check(supplied)

    mixed = tmp_path / "mixed.toml"
    mixed.write_text(
        'recipe_version="0.5.0"\n[bindings.obs]\npath="missing.csv"\n'
        '[bindings.badge]\npath="${UNDEFINED_LICHTUNG_ASSET}/badge.svg"\n'
        '[plot]\nkind="line"\ninput.xy={binding="obs",x="day",y="rain"}\n'
        '[base]\nnative=true\n'
        '[[placements]]\nasset={binding="badge"}\nbox={role="plot_area"}\n'
    )
    recipe = Recipe.read(mixed)
    data = {"day": [0., 1., 2.], "rain": [2., 3., 4.]}
    assert isinstance(recipe.build({"obs": data}), type(plot))
    assert len(recipe.placements({"badge": badge})) == 1
    with pytest.raises(DataError):
        recipe.composition({"obs": data})
    composed = recipe.composition({"obs": data, "badge": badge}).compose()
    assert composed.layout_report() is not None


def test_chained_composition_recipe_and_standalone_placements(tmp_path):
    from lichtung_plot.composition import CompositionPlan, ImageAsset, Placement

    def asset(w, h, color):
        return ImageAsset.from_svg_bytes(
            f"<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'>"
            f"<rect width='{w}' height='{h}' fill='{color}'/></svg>".encode()
        )

    base, red, green = asset(100, 60, "white"), asset(20, 10, "red"), asset(8, 8, "green")
    first = Placement(red, at=(-10, 0))
    second = Placement(red, box=(-20, -10, 20, 10))
    third = Placement(green, at=(0, 0))
    original = CompositionPlan(base, [first]).then([second], expand_canvas=True).then([third])
    path = tmp_path / "chain.toml"
    original.recipe(path)
    supplied = {"base_asset": base, "step_0_placement_0_asset": red,
                "step_1_placement_0_asset": red, "step_2_placement_0_asset": green}
    rebuilt = Recipe.read(path).build(supplied).compose()
    assert rebuilt.base_origin_in_output == (20., 10.)
    assert (rebuilt.width, rebuilt.height) == (120., 70.)
    assert rebuilt.encode("png") == original.compose().encode("png")
    with pytest.raises(DataError):
        Recipe.read(path).placements(supplied)
    standalone = first.recipe(tmp_path / "item.toml")
    items = standalone.placements({"placement_0_asset": red})
    assert base.compose(items).encode("svg") == base.compose([first]).encode("svg")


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

@pytest.mark.parametrize("backend", ["pandas", "polars", "numpy"])
def test_reused_recipe_definitions_keep_selected_native_inputs_and_independent_roles(tmp_path, backend):
    import numpy as np
    import pandas as pd
    import polars as pl
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole
    from lichtung_plot.layout import PanelPath

    if backend == "numpy":
        jan = np.array([[1, 5, 50, 42], [2, 6, 60, 17]])
        feb = np.array([[1, 9, 90, 42], [2, 8, 80, 17]])[::-1]
        fields = "x={index=0},y={index=1}"
        id_selector = "{index=3}"
        alternate = {"index": 2}
    else:
        frame = pd.DataFrame if backend == "pandas" else pl.DataFrame
        jan = frame({"day": [1, 2], "rain": [5, 6], "other": [50, 60], "id": [42, 17]})
        feb = frame({"day": [2, 1], "rain": [8, 9], "other": [80, 90], "id": [17, 42]})
        fields = 'x="day",y="rain"'
        id_selector = '"id"'
        alternate = {"key": "other"}
    path = tmp_path / "reuse.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.jan]\npath="missing.csv"\n'
        '[bindings.feb]\npath="${UNDEFINED_LICHTUNG_REUSE}/missing.csv"\n'
        'key_map={rain={key="reading"}}\n'
        '[definitions.trend.plot]\nkind="line"\nbinding="jan"\n'
        f'input.xy={{{fields}}}\nsource_rows={id_selector}\n'
        '[definitions.revisit]\nuse="trend"\nbinding_map={jan="feb"}\n'
        '[canvas]\nrows=1\ncolumns=3\n'
        'panels=[{row=0,column=0,name="before",use="trend"},'
        '{row=0,column=1,name="after",use="revisit"},'
        '{row=0,column=2,name="copy",use="revisit"}]\n'
    )
    recipe = Recipe.read(path)
    supplied = {"jan": jan, "feb": feb}
    recipe.check(supplied)

    def values(canvas, owner):
        role = canvas.data_roles(role=DataRole.Y, panel=PanelPath.root().panel(owner))[0]
        return list(canvas.data(role.reference))

    canvas = recipe.build(supplied)
    assert isinstance(canvas, lp.Canvas)
    assert values(canvas, "before") == [5., 6.]
    assert values(canvas, "after") == values(canvas, "copy") == [8., 9.]
    recipe.set_selector("canvas.panels[1].plot.input.xy.y", **alternate)
    recipe.rename_binding("feb", "new")
    supplied["new"] = supplied.pop("feb")
    written = tmp_path / "edited.toml"
    recipe.write(written)
    rebuilt = Recipe.read(written).build(supplied)
    assert values(rebuilt, "before") == [5., 6.]
    assert values(rebuilt, "after") == [80., 90.]
    assert values(rebuilt, "copy") == [8., 9.]
    assert values(canvas, "after") == [8., 9.]
    assert "use" in written.read_text()

def test_recipe_run_uses_only_native_layout_inputs_and_returns_the_same_frozen_image(tmp_path):
    import json
    import lichtung_plot as lp
    from lichtung_plot.composition import ImageAsset
    from lichtung_plot.layout import LayoutReport, RectRef

    path = tmp_path / "actions.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.obs]\npath="missing.csv"\n'
        '[bindings.badge]\npath="${UNDEFINED_LICHTUNG_RUN}/missing.svg"\n'
        '[bindings.extra]\npath="missing.csv"\n'
        '[canvas]\nrows=1\ncolumns=2\nsize={width=1000,height=600}\n'
        'panels=[{row=0,column=0,name="data",plot={kind="line",input={xy={binding="obs",x="x",y="y"}}}},'
        '{row=0,column=1,reserve={min_width=200,min_height=100}}]\n'
        '[base]\nnative=true\n'
        '[[placements]]\nasset={binding="badge"}\nat=[4,6]\n'
        '[[placements]]\nslot=[0,1]\nplot={kind="line",input={xy={binding="extra",x="x",y={key={}}}}}\n'
        '[output]\naction="image"\nimage="figure.svg"\n'
        '[output.image_options]\npreserve_text=true\n'
    )
    recipe = Recipe.read(path)
    data = {"x": [0., 1., 2.], "y": [2., 3., 4.]}
    report_path = tmp_path / "layout.json"
    report = recipe.run(bindings={"obs": data}, action="layout", output=report_path)
    assert isinstance(report, LayoutReport)
    assert report.viewport.width == 1000.
    assert json.loads(report_path.read_text()) == json.loads(report.to_json())
    assert json.loads(report.to_json())["grid_cells"][1]["state"] == "reserved"
    assert report.rect(RectRef.plot_area("data")).width > 0
    assert not (tmp_path / "figure.svg").exists()

    badge = ImageAsset.from_svg_bytes(
        b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>"
    )
    supplied = {"obs": data, "extra": data, "badge": badge}
    with pytest.raises(DataError, match="original key"):
        recipe.run(bindings=supplied)
    recipe.set_selector("placements[1].plot.input.xy.y", "y")
    output = recipe.run(bindings=supplied, output=tmp_path / "other.png")
    assert isinstance(output, lp.Output)
    assert (tmp_path / "other.png.svg").read_bytes() == output.encode("svg", preserve_text=True)
    assert not (tmp_path / "other.png").exists()
    assert not (tmp_path / "figure.svg").exists()
    assert path.read_text().count('key={}') == 1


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
    assert (tmp_path / "crop.png").read_bytes() == output.encode(
        "png", region=region, scale=2, transparent=True
    )
    before = (tmp_path / "crop.png").read_bytes()
    with pytest.raises(DataError):
        restored.set_output(action="image", output=path, device="svg", scale=2)
    restored.run(bindings=data)
    assert (tmp_path / "crop.png").read_bytes() == before
    restored.set_output(action="layout")
    assert restored.run(bindings=data).viewport.width == 600.
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        restored.run(bindings=data, cancel=token)
