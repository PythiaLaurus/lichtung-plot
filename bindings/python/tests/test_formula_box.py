"""Captured formula assets across Python's typed text and output boundaries."""

import pytest

from lichtung_plot import DataError, Drawing, Text
from lichtung_plot.composition import ImageAsset
from lichtung_plot.layout import Rect
from lichtung_plot.recipe import Recipe
from lichtung_plot.text import FormulaBox, TextRun


BAR = (
    b'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12">'
    b'<rect x="2" y="3" width="12" height="6" fill="red"/></svg>'
)


def test_box_dimensions_use_the_captured_asset_and_one_optional_side():
    asset = ImageAsset.from_svg_bytes(b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 2"/>')
    with pytest.raises(DataError, match="intrinsic"):
        FormulaBox.from_asset(asset, baseline=7)
    box = FormulaBox.from_asset(asset, baseline=7, width=20)
    assert box == FormulaBox.from_asset(box.asset, baseline=7, height=10)
    assert (box.advance, box.ascent, box.descent) == (20, 7, 3)
    assert box.viewport == Rect(0, -7, 20, 10)
    with pytest.raises(AttributeError):
        box.advance = 40
    with pytest.raises(TypeError):
        FormulaBox.from_asset(asset, baseline=7, width=20, height=10)
    with pytest.raises(TypeError):
        FormulaBox.from_asset(asset, baseline=True, width=20)
    with pytest.raises(DataError, match="baseline"):
        FormulaBox.from_asset(asset, baseline=11, width=20)
    with pytest.raises(TypeError):
        TextRun.formula(asset)


@pytest.mark.parametrize("selector", [{"key": ("term", 2**80)}, {"index": -1}])
def test_recipe_recaptures_the_selected_box_and_rebinds_its_geometry(tmp_path, selector):
    original = FormulaBox.from_asset(ImageAsset.from_svg_bytes(BAR), baseline=8)
    run = TextRun.span([TextRun.formula(original, alt="bar")])
    full = Drawing().title(Text.runs([run])).get_recipe()
    binding, = full.bindings()
    role = binding.requirements[0].role
    full.rename_binding(binding.name, "terms").set_selector(role, **selector)

    def inputs(leaf, unused):
        if "key" in selector:
            return {"terms": {"unused": unused, selector["key"]: leaf}}
        return {"terms": [unused, leaf]}

    built = full.build(inputs(original, object()))
    path = tmp_path / "selected.toml"
    built.get_recipe().write(path)
    saved = Recipe.read(path)
    selected, = saved.bindings()
    assert selected.name == "terms"
    req, = selected.requirements
    assert req.role == role and req.value_type == "formula_box"
    assert req.selector.key == selector.get("key")
    assert req.selector.index == selector.get("index")
    with pytest.raises(DataError, match="FormulaBox"):
        saved.check(inputs(original.asset, original))

    other = FormulaBox.with_metrics(
        ImageAsset.from_svg_bytes(BAR.replace(b"red", b"blue")),
        advance=37, ascent=11, descent=4, viewport=Rect(-5, -10, 20, 12),
    )
    rebound = saved.build({"terms": {selector["key"]: other} if "key" in selector else (other,)})
    assert rebound.get_title().parts[0].children[0].formula_box == other
    assert rebound.get_title().semantic_text() == "bar"
    assert built.get_title().parts[0].children[0].formula_box == original
