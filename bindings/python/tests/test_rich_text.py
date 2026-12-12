"""Read and edit the installed extension's actual native text declarations."""

import pytest

from lichtung_plot import Color, DataError, Text
from lichtung_plot.errors import DiagnosticKind, TextSpan
from lichtung_plot.text import TextLayout, TextRun, TextRunStyle


def test_copy_with_source_replaces_a_formula_with_a_literal():
    formula = Text.math("$x_2$", display=True, alt="equation")
    assert formula.parts[0].syntax == "math" and formula.display is True
    assert formula.copy_with(source=formula.source) == Text("$x_2$")
    assert formula.copy_with(source="new", alt="") == Text("new", alt="")
    with pytest.raises(AttributeError):
        formula.parts = ()


def test_named_scripts_and_replacement_use_declaration_order():
    ion = TextRun.scripts(
        "U", left_superscript="238", left_subscript=TextRun.plain("92", alt="protons"),
        superscript="3+", alt="ion",
    )
    assert ion.children == (ion.base, ion.left_subscript, ion.left_superscript, ion.superscript)
    assert ion.subscript is None and ion.superscript.source == "3+"
    both = TextRun.scripts("PO", subscript="4", superscript=["3", "−"])
    assert both.subscript.source == "4" and both.superscript.kind == "span"
    assert both.children == (both.base, both.subscript, both.superscript)
    index = TextRun.subscript("n")
    assert index.source == "n" and index.children == (TextRun.plain("n"),)
    original = Text.runs([TextRun.span([ion, index], alt="sample")], alt="study")
    changed = original.replace_run([0, 0, 3], TextRun.math("q", alt="charge"))
    new_group, = changed.parts
    new_ion = new_group.children[0]
    assert new_ion.superscript.alt == "charge" and new_ion.left_subscript.alt == "protons"
    assert changed.alt is new_group.alt is new_ion.alt is None
    assert original.source == "U922383+n" and original.alt == "study"
    with pytest.raises(AttributeError):
        ion.subscript = None


def test_sparse_local_style_read_edit_and_reset():
    family = ['"serif"', "serif", "A, B"]
    features = [("kern", 0), ("ss01", 3), ("kern", 1)]
    node = TextRun.plain("word", family=family, font_size=13.5, features=features, underline=False)
    family.clear()
    style = node.style
    style.family.reverse()
    assert style.family == ['"serif"', "serif", "A, B"]
    assert style.features == tuple(features) and style.underline is False
    edited = node.copy_with(relative_size=1.5, underline=None, features=[])
    assert edited.style.relative_size == 1.5 and edited.style.font_size is None
    assert edited.style.underline is None and edited.style.features == ()
    assert edited.style.family == style.family and style.font_size == 13.5
    assert edited.copy_with(style=None).style is None
    assert TextRunStyle(features={"liga": 1}).features == (("liga", 1),)


def test_imported_positions_and_description_lifetime():
    source = "速率 $a$ \\$5\r\n$α+x$"
    t = Text.from_markup(source, syntax="mathtext", alt="rate")
    assert t.markup_source == ("mathtext", source) and t.source == source
    assert tuple(r.source for r in t.parts) == ("速率 ", "a", " $5\r\n", "α+x")
    dollar = t.get_character_span([2], 1)
    assert source.encode()[dollar.start:dollar.end] == b"\\$"
    alpha = t.get_character_span([3], 0)
    assert isinstance(alpha, TextSpan)
    assert (alpha.line, alpha.column, alpha.end - alpha.start) == (2, 2, 2)
    assert t.get_character_span([3], 1) is None
    block = t.copy_with(layout=TextLayout())
    assert block.markup_source == t.markup_source and block.get_markup_span([1]) is not None
    painted = block.replace_run([1], block.parts[1].copy_with(color=Color(1, 2, 3)))
    assert painted.markup_source is None and painted.get_character_span([3], 0) is None
    assert painted.alt == "rate" and painted.get_markup_span([1]) is None
    changed = block.replace_run((1,), TextRun.math("b", alt="new"))
    assert changed.source == "速率 b $5\r\nα+x" and changed.markup_source is None
    assert changed.alt is None and changed.parts[1].alt == "new"
    assert t.source == source and t.get_character_span([3], 0) == alpha


def test_invalid_edits_leave_the_original_intact():
    text = Text.from_markup("a $x$", syntax="mathtext", alt="old")
    for path in ([], [1, 0], [-1], [2**120]):
        with pytest.raises(DataError, match="path"):
            text.replace_run(path, "other")
    with pytest.raises(DataError, match=r"\[1, 1\]"):
        text.replace_run([1], TextRun.span(["ok", "\t"]))
    with pytest.raises(DataError):
        text.replace_run([1], TextRun.math(r"\bad"))
    assert text.markup_source == ("mathtext", "a $x$") and text.alt == "old"
    for invalid in ("string", b"", {1}, [None], [Text("x")]):
        with pytest.raises(TypeError):
            Text.runs(invalid)
    for invalid in ([True], [1.0], "1", b"\x00"):
        with pytest.raises(TypeError):
            text.replace_run(invalid, "other")
    with pytest.raises(ValueError):
        TextRun.plain("x", font_style="leaning")
    for invalid in ({"underline": 1}, {"offset": (1, False)}, {"features": [("liga", True)]},
                    {"font_size": 12, "relative_size": 1.2}, {"unknown": True}):
        with pytest.raises(TypeError):
            TextRun.math("x", **invalid)


@pytest.mark.parametrize("owner", [Text, TextRun])
def test_formula_policy_edits_distinguish_omission_from_none(owner):
    formula = owner.math("1+2=3", math_breaks="binary", math_direction="right_to_left")
    edited = formula.copy_with(math_breaks="relations")
    assert edited.math_breaks == "relations" and edited.math_direction == "right_to_left"
    reset = edited.copy_with(math_direction="left_to_right")
    assert reset.math_direction == "left_to_right" and reset.math_breaks == "relations"
    with pytest.raises(TypeError):
        formula.copy_with(math_breaks=None)
    with pytest.raises(ValueError):
        owner.math("x", math_direction="auto")


@pytest.mark.parametrize("field, policy", [
    ("math_breaks", "binary"), ("math_direction", "right_to_left"),
])
def test_math_policy_edits_require_a_single_formula(field, policy):
    run = TextRun.math("x")
    for value in (Text.runs(["a", run]), TextRun.span([run])):
        with pytest.raises(TypeError, match=f"{field} requires"):
            value.copy_with(**{field: policy})
    with pytest.raises(TypeError, match=f"{field} requires"):
        Text.math("x").copy_with(source="x", **{field: policy})


@pytest.mark.parametrize("owner", [Text, TextRun])
def test_explicit_alt_is_applied_after_local_macros(owner):
    definitions = {r"\x": "a"}
    t = owner.math(r"\x", macros=definitions, alt="old")
    definitions.clear()
    with pytest.raises(TypeError):
        t.macros[r"\x"] = "b"
    assert t.semantic_text() == t.alt == "old"
    edited = t.copy_with(macros={r"\x": "b"}, alt="new")
    assert edited.semantic_text() == edited.alt == "new"
    assert edited.copy_with(alt=None).semantic_text() == "b"
    assert edited.copy_with(macros={r"\x": "c"}).alt is None
    with pytest.raises(DataError):
        t.copy_with(macros={r"\x": r"\x"}, alt="cannot hide a cycle")
    assert t.macros == {r"\x": "a"} and t.semantic_text() == "old"


def test_mathml_direction_round_trips_through_python_policy_names():
    xml = '<math dir="rtl"><mn>12</mn><mo>&lt;</mo><mn>345</mn></math>'
    text = Text.from_markup(xml, syntax="mathml")
    assert text.math_direction == text.parts[0].math_direction == "right_to_left"
    assert text.copy_with(math_direction="left_to_right").markup_source is None


def test_mathtext_error_points_into_original_multiline_markup():
    source = "速率\r\n温 $α+" + r"\bad$"
    with pytest.raises(DataError) as error:
        Text.from_markup(source, syntax="mathtext")
    d = error.value.diagnostic
    assert d.kind is DiagnosticKind.PARSE and d.details.syntax == "mathtext"
    assert "text run [1]" in d.message
    span = d.context.span
    assert span == d.details.span and (span.line, span.column) == (2, 6)
    assert source.encode()[span.start:span.end] == rb"\bad"
