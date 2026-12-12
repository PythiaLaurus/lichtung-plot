"""Only explicit math preparation needs an offline TeX toolchain."""

import os

import pytest

from lichtung_plot import DataError, Drawing, RenderError, Text
from lichtung_plot.errors import BudgetExceeded, BudgetResource, DiagnosticKind, OperationPhase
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


offline_tools = pytest.mark.skipif(
    os.environ.get("LICHTUNG_TEST_LOCAL_LATEX") != "1",
    reason="requires local Tectonic 0.15.0 with cached amsmath and Ghostscript 10",
)


@offline_tools
def test_prepared_box_is_a_native_recipe_input_without_tools(monkeypatch, tmp_path):
    tex = LocalLatex(preamble=r"\usepackage{amsmath}")
    box = tex.math(r"x_i=\frac{\alpha}{\sqrt{1+t^2}}", size_px=16)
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


@offline_tools
def test_local_latex_preserves_the_original_pixel_budget_diagnostic():
    with pytest.raises(RenderError) as error:
        LocalLatex().math(r"\hbox{\kern.5bp\vrule width420bp height420.5bp depth.5bp}", size_px=16)
    diagnostic = error.value.diagnostic
    assert diagnostic.context.operation is OperationPhase.PREPARE
    assert diagnostic.kind is DiagnosticKind.BUDGET_EXCEEDED
    details = diagnostic.details
    assert isinstance(details, BudgetExceeded)
    assert details.resource is BudgetResource.PIXELS
    assert (details.required, details.limit) == (4230 * 4240, 16_777_216)
