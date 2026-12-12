"""Captured formula assets across Python's typed text and output boundaries."""

import pytest

from lichtung_plot import DataError, Drawing, Text, scatter
from lichtung_plot.composition import ImageAsset
from lichtung_plot.data import DataRole
from lichtung_plot.layout import Rect
from lichtung_plot.recipe import Recipe
from lichtung_plot.text import FormulaBox, TextRun, TextTarget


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


def test_formula_leaf_preserves_only_valid_sources_and_descriptions():
    asset = ImageAsset.from_svg_bytes(BAR)
    box = FormulaBox.from_asset(asset, baseline=9)
    run = TextRun.formula(box, alt="bar")
    assert run.kind == "formula" and run.formula_box == box
    assert run.children == () and run.source is run.syntax is run.math_style is None
    assert TextRun.math("x").formula_box is None
    original = Text.from_markup("see $x$", syntax="mathtext", alt="old")
    edited = original.replace_run([1], run)
    assert edited.source == "see " and edited.semantic_text() == "see bar"
    assert edited.alt is edited.markup_source is edited.get_markup_span([1]) is None
    assert original.source == "see $x$" and original.alt == "old"

    wrapped = Text.runs([TextRun.span([run], alt="inner")], alt="outer")
    resized = TextRun.formula(FormulaBox.from_asset(box.asset, baseline=8), alt="bar")
    assert resized != run
    assert wrapped.replace_run([0, 0], resized).semantic_text() == "outer"
    shifted = run.copy_with(offset=(-2, 1))
    assert shifted.formula_box == box and wrapped.replace_run([0, 0], shifted).alt == "outer"
    other = ImageAsset.from_svg_bytes(BAR.replace(b"red", b"blue"))
    changed = TextRun.formula(FormulaBox.from_asset(other, baseline=9), alt="bar")
    assert changed != run
    for leaf in (changed, run.copy_with(alt=None)):
        updated = wrapped.replace_run([0, 0], leaf)
        assert updated.alt is updated.parts[0].alt is None
    with pytest.raises(DataError, match="FormulaBox"):
        run.copy_with(alt=None).semantic_text()


def test_source_free_label_survives_rebinding_and_asset_removal(tmp_path):
    path = tmp_path / "bar.svg"
    path.write_bytes(BAR)
    box = FormulaBox.with_metrics(
        ImageAsset.from_path(path), advance=31, ascent=11, descent=4, viewport=Rect(-5, -10, 20, 12),
    )
    label = Text.runs([TextRun.formula(box)])
    assert label.source == ""
    local = label.measure()
    assert local.lines[0].advance == 31 and local.ink_bounds.width == 12

    plot = scatter(x=[0, 1, 2], y=[0, 1, 2]).source_rows([7, 5, 9])
    plot.labels_at([None, label, None]).title(label.copy_with(alt="bar"))
    rows = plot.data(DataRole.LABELS)
    assert list(rows) == [None, label, None]
    assert plot.get_title().parts[0].formula_box == box
    ref = plot.element_ref().row_id(5)
    out = plot.render()
    path.unlink()
    plot.title("new").labels_at(["a", "b", "c"])
    placed = out.text_metrics(ref)
    (x, y), end = placed.lines[0].page_baseline
    assert end == (x + 31, y)
    assert placed.page_ink_bounds == Rect(x - 3, y - 7, 12, 6)
    assert out.text_metrics(TextTarget.title()).lines[0].advance == 31
    svg = out.encode("svg", preserve_text=True)
    assert b'aria-label="bar"' in svg and b'data-missing-semantics="true"' in svg
    assert b"data:image/svg+xml;" in svg and "\ufffc".encode() not in svg
    assert out.encode("png").startswith(b"\x89PNG")
    assert out.text_metrics(ref) == placed


def test_recipe_requires_a_box_and_style_keeps_the_receivers_input():
    asset = ImageAsset.from_svg_bytes(BAR)
    original = FormulaBox.from_asset(asset, baseline=8)
    run = TextRun.formula(original, alt="bar", offset=(2, -1))
    donor = Drawing().title(Text.runs([run]))
    full = donor.get_recipe()
    binding, = full.bindings()
    requirement, = binding.requirements
    assert requirement.value_type == "formula_box"
    assert requirement.role == "plot.title.runs[0].formula"
    full.check({binding.name: original})
    with pytest.raises(DataError, match="FormulaBox"):
        full.build({binding.name: asset})
    with pytest.raises(TypeError):
        full.check({binding.name: run})

    other = FormulaBox.from_asset(asset, baseline=9, width=30)
    rebuilt = full.build({binding.name: other})
    assert rebuilt.get_title().parts == (TextRun.formula(other, alt="bar", style=run.style),)
    assert rebuilt.render().text_metrics(TextTarget.title()).lines[0].advance == 30
    receiver = TextRun.formula(other, alt="receiver")
    for style in (full.style(), donor.get_recipe(scope="style")):
        assert not style.bindings()
        target = Drawing().title(Text.runs([receiver]))
        target.apply_style(style)
        assert target.get_title().parts == (receiver.copy_with(style=run.style),)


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
    assert rebound.render().text_metrics(TextTarget.title()).lines[0].advance == 37
    assert built.get_title().parts[0].children[0].formula_box == original
