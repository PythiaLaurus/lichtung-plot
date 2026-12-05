"""Native declarations use the core's versioned TOML codec."""

import pytest

from lichtung_plot import Color, Theme, DataError
from lichtung_plot.layout import Insets, Length, RelativeSpacing
from lichtung_plot.operation import CancelToken
from lichtung_plot.errors import CancelledError
from lichtung_plot.recipe import Recipe
from lichtung_plot.theme import SurfaceTheme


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
    path.write_text('recipe_version = "0.3.0"\n[theme]\npreset = "science"\n'
                    '[theme.axes]\ngrid = false\n', encoding="utf-8")
    recipe = Recipe.read(path)
    assert recipe.theme().axes.grid is None
    assert recipe.theme().surfaces == Theme.science().surfaces
    copy = tmp_path / "copy.toml"
    recipe.write(copy)
    assert copy.read_bytes() == path.read_bytes()
    path.write_text('recipe_version = "0.3.0"\n[theme.axes]\ngrids = false\n', encoding="utf-8")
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
        'recipe_version = "0.3.0"\n[bindings]\npath="trend.csv"\n'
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
        'recipe_version = "0.3.0"\n[bindings]\npath="original.csv"\n'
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
            .annotations(lp.NumericFormat.from_specifier(".1f"))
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
recipe_version="0.3.0"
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