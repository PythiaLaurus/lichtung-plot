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