"""Read and edit the installed extension's actual native text declarations."""

import pytest

from lichtung_plot import Color, DataError, Text, Theme
from lichtung_plot.errors import DiagnosticKind, Parse, TextSpan
from lichtung_plot.text import TextLayout, TextRun, TextRunStyle


def test_literals_formulas_and_explicit_empty_declarations():
    literal = Text("$x_2$")
    formula = Text.math("$x_2$", display=True, alt="equation")
    assert literal.source == formula.source == "$x_2$"
    assert literal.parts == (TextRun.plain("$x_2$"),)
    assert literal.parts[0].syntax is None and literal.display is None
    assert formula.parts[0].kind == "math" and formula.parts[0].syntax == "math"
    assert formula.display is formula.parts[0].display is True
    assert formula.math_style == "display"
    assert formula.copy_with(display=False).math_style == "inline"
    assert formula.alt == "equation" and formula.parts[0].alt is None
    assert formula.markup_source is None and formula != literal
    assert formula.copy_with(source=formula.source) == literal
    assert formula.copy_with(source="new", alt="") == Text("new", alt="")
    assert formula.copy_with(alt=None).alt is None
    assert Text.runs([]).parts == () and Text.runs([]) != Text("")
    assert Text.runs(["$x$"]).parts[0].kind == "plain"
    with pytest.raises(AttributeError):
        formula.parts = ()
    with pytest.raises(TypeError):
        TextRun()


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
    assert TextRun.superscript("3").source == "3"
    index = TextRun.subscript("n")
    assert index.source == "n" and index.children == (TextRun.plain("n"),)
    original = Text.runs([TextRun.span([ion, index], alt="sample")], alt="study")
    changed = original.replace_run([0, 0, 3], TextRun.math("q", alt="charge"))
    new_group, = changed.parts
    new_ion = new_group.children[0]
    assert new_ion.superscript.alt == "charge" and new_ion.left_subscript.alt == "protons"
    assert changed.alt is new_group.alt is new_ion.alt is None
    assert original.source == "U922383+n" and original.alt == "study"
    described = original.replace_run([0, 0], ion.copy_with(alt="new"))
    assert described.alt is described.parts[0].alt is None
    assert original.parts[0].children[0].alt == "ion"
    with pytest.raises(AttributeError):
        ion.subscript = None


def test_sparse_local_style_read_edit_and_reset():
    family = ['"serif"', "serif", "A, B"]
    features = [("kern", 0), ("ss01", 3), ("kern", 1)]
    red = Color(200, 1, 2)
    node = TextRun.plain(
        "word", family=family, math_family="monospace", weight="semibold",
        font_style="oblique", font_size=13.5, color=red, language="zh-Hans",
        features=features, underline=False, strikethrough=True, offset=(2, -0.25), alt="keep",
    )
    family.clear()
    style = node.style
    assert style.family == ['"serif"', "serif", "A, B"]
    style.family.reverse()
    assert style.family[0] == '"serif"' and style.math_family == ["monospace"]
    assert style.color == red and style.weight == "semibold" and style.font_style == "oblique"
    assert style.font_size == 13.5 and style.relative_size is None
    assert style.language == "zh-Hans" and style.features == tuple(features)
    assert style.underline is False and style.strikethrough is True
    assert style.offset == (2, -0.25)
    edited = node.copy_with(relative_size=1.5, underline=None, features=[])
    assert edited.style.relative_size == 1.5 and edited.style.font_size is None
    assert edited.style.underline is None and edited.style.features == ()
    assert edited.style.family == style.family and edited.alt == "keep"
    assert edited.copy_with(style=None).style is None
    assert node.copy_with(style=style.copy_with(color=None)).style.color is None
    assert TextRun.span([node], style=TextRunStyle(features={"liga": 1})).style.features == (("liga", 1),)
    with pytest.raises(AttributeError):
        style.font_size = 42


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
    style = Theme.publication().typography.root.title
    block = t.copy_with(layout=TextLayout(), style=style).replace_run([1], TextRun.math("a"))
    assert block.markup_source == t.markup_source and block.alt == t.alt
    painted = block.replace_run([1], block.parts[1].copy_with(color=Color(1, 2, 3)))
    assert painted.markup_source is None and painted.get_character_span([3], 0) is None
    assert painted.alt == "rate" and painted.layout == TextLayout() and painted.style == style
    changed = block.replace_run((1,), TextRun.math("b", alt="new"))
    assert changed.source == "速率 b $5\r\nα+x" and changed.markup_source is None
    assert changed.alt is None and changed.parts[1].alt == "new"
    assert t.source == source and t.get_character_span([3], 0) == alpha
    assert t.copy_with(source=source).parts == (TextRun.plain(source),)


def test_html_and_markdown_derive_mapped_nodes():
    source = '<span style="font-size:120%" lang="zh-Hans">水&amp;α<sub><i>2</i></sub></span>'
    t = Text.from_markup(source, syntax="html")
    span, = t.parts
    assert span.style.language == "zh-Hans" and span.style.relative_size == 1.2
    assert span.children[1].children[0].style.font_style == "italic"
    entity = t.get_character_span([0, 0], 3)
    assert source.encode()[entity.start:entity.end] == b"&amp;"
    script = t.get_markup_span([0, 1])
    assert source.encode()[script.start:script.end] == b"<sub><i>2</i></sub>"
    edited = t.replace_run([0, 1, 0, 0], "3")
    assert edited.source == "水&α3" and edited.get_markup_span([0, 1]) is None
    assert Text.from_markup("**cost** $5", syntax="markdown").semantic_text() == "cost $5"


def test_math_sources_macros_and_parse_error():
    defs = {r"\ratio": r"\frac{#1}{#2}"}
    t = Text.math(r"\ratio{a}{b}", macros=defs)
    run = TextRun.math(t.source, macros=defs)
    defs.clear()
    assert run.macros == t.macros == {r"\ratio": r"\frac{#1}{#2}"}
    assert t.semantic_text() == run.semantic_text() == "(a)/(b)"
    with pytest.raises(TypeError):
        t.macros["x"] = "y"
    assert t.copy_with(alt="old").copy_with(macros={r"\ratio": "#2+#1"}).alt is None
    assert run.copy_with(display=True).display is True
    xml = '<math display="block"><mfrac><mi>a</mi><mi>b</mi></mfrac></math>'
    imported = Text.from_markup(xml, syntax="mathml")
    assert imported.parts[0].syntax == "mathml" and imported.parts[0].source == xml
    assert imported.semantic_text() == "(a)/(b)"
    with pytest.raises(DataError) as error:
        Text.from_markup(r"α+\bad", syntax="math")
    d = error.value.diagnostic
    assert d.kind is DiagnosticKind.PARSE and isinstance(d.details, Parse)
    assert d.details.syntax == "math" and d.details.span == d.context.span
    assert (d.details.span.start, d.details.span.end, d.details.span.column) == (3, 7, 3)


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
    for invalid in ({"font_style": "leaning"}, {"language": "zh_CN"}, {"family": []},
                    {"font_size": 0}, {"relative_size": float("inf")}, {"features": [("abc", 1)]}):
        with pytest.raises(ValueError):
            TextRun.plain("x", **invalid)
    for invalid in ({"display": 1}, {"underline": 1}, {"font_size": True}, {"offset": (1, False)},
                    {"features": [("liga", True)]}, {"family": ("serif",)}, {"weight": 700},
                    {"font_size": 12, "relative_size": 1.2}, {"unknown": True}):
        with pytest.raises(TypeError):
            TextRun.math("x", **invalid)


@pytest.mark.parametrize("owner", [Text, TextRun])
def test_math_breaks_edit_keeps_formula_content_and_description(owner):
    source = r"\sumtwo=3"
    macros = {r"\sumtwo": "1+2"}
    original = owner.math(source, macros=macros, alt="sum")
    assert original.math_breaks == "explicit"
    for policy in ("relations", "binary", "relations_and_binary", "explicit"):
        edited = original.copy_with(math_breaks=policy)
        assert edited == owner.math(source, macros=macros, alt="sum", math_breaks=policy)
        assert edited.math_breaks == edited.copy_with(display=True).math_breaks == policy
        assert edited.source == source and edited.macros == macros and edited.alt == "sum"
        assert edited.copy_with(alt=None).semantic_text() == "1+2=3"
    assert original.math_breaks == "explicit"


@pytest.mark.parametrize("syntax, source", [
    ("mathtext", "$1=2$"),
    ("mathml", "<math><mn>1</mn><mo>=</mo><mn>2</mn></math>"),
])
def test_math_breaks_invalidate_only_changed_markup(syntax, source):
    text = Text.from_markup(source, syntax=syntax, alt="equation")
    leaf, = text.parts
    assert text.math_breaks == leaf.math_breaks == "explicit"
    unchanged = text.copy_with(math_breaks="explicit")
    assert unchanged.markup_source == (syntax, source)
    assert unchanged.get_markup_span([0]) == text.get_markup_span([0]) is not None
    edited = text.copy_with(math_breaks="relations")
    assert edited == text.replace_run([0], leaf.copy_with(math_breaks="relations"))
    assert edited.math_breaks == edited.parts[0].math_breaks == "relations"
    assert edited.alt == "equation" and edited.parts[0].syntax == leaf.syntax
    assert edited.source == leaf.source and edited.copy_with(alt=None).semantic_text() == "1=2"
    assert edited.markup_source is None and edited.get_markup_span([0]) is None


@pytest.mark.parametrize("owner", [Text, TextRun])
def test_math_breaks_reject_invalid_values(owner):
    formula = owner.math("x")
    for invalid, error in [
        (None, TypeError), (False, TypeError), (b"binary", TypeError),
        ("relation", ValueError), ("Binary", ValueError),
    ]:
        with pytest.raises(error):
            owner.math("x", math_breaks=invalid)
        with pytest.raises(error):
            formula.copy_with(math_breaks=invalid)


@pytest.mark.parametrize("field, policy", [
    ("math_breaks", "binary"), ("math_direction", "right_to_left"),
])
def test_math_policy_edits_require_a_single_formula(field, policy):
    run = TextRun.math("x")
    for value in (Text("x"), Text.runs(["a", run]), TextRun.plain("x"), TextRun.span([run])):
        assert getattr(value, field) is None
        with pytest.raises(TypeError, match=f"{field} requires"):
            value.copy_with(**{field: policy})
    with pytest.raises(TypeError, match=f"{field} requires"):
        Text.math("x").copy_with(source="x", **{field: policy})


@pytest.mark.parametrize("owner", [Text, TextRun])
def test_math_direction_accepts_only_explicit_directions(owner):
    formula = owner.math("x")
    assert formula.math_direction == "left_to_right"
    rtl = owner.math("x", math_direction="right_to_left")
    assert rtl.math_direction == "right_to_left"
    assert rtl.copy_with(math_direction="left_to_right") == formula
    for invalid, error in [
        (None, TypeError), (True, TypeError), (b"right_to_left", TypeError),
        ("auto", ValueError), ("rtl", ValueError),
    ]:
        with pytest.raises(error):
            owner.math("x", math_direction=invalid)
        with pytest.raises(error):
            formula.copy_with(math_direction=invalid)


@pytest.mark.parametrize("attribute, direction, other", [
    ("rtl", "right_to_left", "left_to_right"),
    ("ltr", "left_to_right", "right_to_left"),
])
def test_mathml_direction_tracks_the_leaf_and_markup(attribute, direction, other):
    xml = f'<math dir="{attribute}" display="block"><mn>12</mn><mo>&lt;</mo><mn>345</mn></math>'
    text = Text.from_markup(xml, syntax="mathml", alt="less")
    leaf, = text.parts
    assert text.math_direction == leaf.math_direction == direction
    unchanged = text.copy_with(math_direction=direction)
    assert unchanged.markup_source == ("mathml", xml)
    assert unchanged.get_markup_span([0]) == text.get_markup_span([0]) is not None
    edited = text.copy_with(math_direction=other)
    assert edited == text.replace_run([0], leaf.copy_with(math_direction=other))
    assert edited.math_direction == edited.parts[0].math_direction == other
    assert edited.markup_source is None and edited.get_markup_span([0]) is None
    assert edited.alt == "less" and edited.display is True
    assert edited.parts[0].source == xml and edited.parts[0].semantic_text() == "12<345"


@pytest.mark.parametrize("xml, attribute", [
    ('<math\n dir="auto"><mn>1</mn></math>', 'dir="auto"'),
    ('<math dir="RTL"><mn>1</mn></math>', 'dir="RTL"'),
    ('<math><mi>α</mi><mrow dir="rtl"><mn>1</mn></mrow></math>', 'dir="rtl"'),
])
def test_mathml_direction_error_points_to_the_attribute(xml, attribute):
    with pytest.raises(DataError) as error:
        Text.from_markup(xml, syntax="mathml")
    d = error.value.diagnostic
    assert d.kind is DiagnosticKind.PARSE and isinstance(d.details, Parse)
    assert d.details.syntax == "mathml" and d.details.span == d.context.span
    span = d.details.span
    assert xml.encode()[span.start:span.end] == attribute.encode()


def test_nested_math_direction_edit_preserves_descriptions_and_macro_scope():
    leaf = TextRun.math(r"\v<345", macros={r"\v": "12"}, math_breaks="relations", alt="less")
    group = TextRun.span(["a", leaf], alt="group")
    text = Text.runs([group], alt="label")
    edited = text.replace_run([0, 1], leaf.copy_with(math_direction="right_to_left"))
    span, = edited.parts
    changed = span.children[1]
    assert edited.alt == "label" and span.alt == "group" and changed.alt == "less"
    assert changed.math_direction == "right_to_left" and leaf.math_direction == "left_to_right"
    assert changed.macros == leaf.macros and changed.math_breaks == "relations"
    assert changed.copy_with(alt=None).semantic_text() == "12<345"


@pytest.mark.parametrize("owner", [Text, TextRun])
def test_explicit_alt_is_applied_after_local_macros(owner):
    t = owner.math(r"\x", macros={r"\x": "a"}, alt="old")
    assert t.semantic_text() == t.alt == "old"
    edited = t.copy_with(macros={r"\x": "b"}, alt="new")
    assert edited.semantic_text() == edited.alt == "new"
    assert edited.copy_with(alt=None).semantic_text() == "b"
    assert edited.copy_with(macros={r"\x": "c"}).alt is None
    with pytest.raises(DataError):
        t.copy_with(macros={r"\x": r"\x"}, alt="cannot hide a cycle")
    assert t.macros == {r"\x": "a"} and t.semantic_text() == "old"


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
