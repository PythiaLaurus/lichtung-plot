"""Only explicit math preparation needs an offline TeX toolchain."""

import os

import pytest

from lichtung_plot import DataError, Drawing, RenderError, Text
from lichtung_plot.composition import ImageAsset
from lichtung_plot.errors import OperationPhase
from lichtung_plot.text import FormulaBox, LocalLatex, TextRun, TextTarget


def test_local_latex_defers_tool_lookup_and_keeps_the_failure_reason(tmp_path):
    missing = tmp_path / "missing tectonic"
    tex = LocalLatex(tectonic=os.fsencode(missing), ghostscript=tmp_path / "gs")
    with pytest.raises(TypeError):
        tex.math("x", size_px=True)
    with pytest.raises(DataError, match="size_px"):
        tex.math("x", size_px=0)
    with pytest.raises(RenderError, match="Tectonic.*missing tectonic.*could not execute") as error:
        tex.math("x", size_px=16)
    assert error.value.diagnostic.context.operation is OperationPhase.PREPARE


def test_prepared_box_is_a_native_recipe_input_without_tools(monkeypatch, tmp_path):
    if os.environ.get("LICHTUNG_TEST_LOCAL_LATEX") == "1":
        tex = LocalLatex(preamble=r"\usepackage{amsmath}")
        box = tex.math(r"x_i=\frac{\alpha}{\sqrt{1+t^2}}", size_px=16)
    else:
        # Exercise the same raster-box consumer on hosts without a TeX cache.
        formula = Drawing().size(240, 110).title(Text.math("x_i")).render()
        image = ImageAsset.from_png_bytes(formula.encode("png"))
        box = FormulaBox.from_asset(image, baseline=16, width=72)
    assert isinstance(box, FormulaBox)
    monkeypatch.setenv("PATH", str(tmp_path))
    label = Text.runs([TextRun.formula(box, alt="ratio")])
    recipe = Drawing().title(label).get_recipe()
    binding, = recipe.bindings()
    assert binding.requirements[0].value_type == "formula_box"
    built = recipe.build({binding.name: box})
    assert built.get_title() == label
    out = built.render()
    advance = label.measure().lines[0].advance
    assert advance == pytest.approx(box.advance, abs=1 / 1024)
    assert out.text_metrics(TextTarget.title()).lines[0].advance == advance
    assert b"data:image/png;" in out.encode("svg", preserve_text=True)
