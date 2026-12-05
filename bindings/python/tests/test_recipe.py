"""Complete Theme declarations use the core's versioned TOML codec."""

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