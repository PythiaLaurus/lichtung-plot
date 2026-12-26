"""Focused native-data and reusable-owner contracts, not scene snapshots."""

import asyncio
from contextlib import ExitStack
import xml.etree.ElementTree as ET

import pytest

from lichtung_plot import Canvas, DataError, Text, Theme, scatter
from lichtung_plot.data import DataRole
from lichtung_plot.layout import PositionComponent
from lichtung_plot.plots import Scatter


SVG = "{http://www.w3.org/2000/svg}"


def test_mutation_alias_copy_and_rejected_edits() -> None:
    plot = scatter(x=[0., 1.], y=(1., 3.)).title("Original")
    alias = plot
    assert alias.caption("Alias edit") is plot
    branch = plot.copy()
    assert isinstance(branch, Scatter)
    assert branch.title("Independent") is branch

    with pytest.raises(TypeError):
        plot.title("Must not be committed", style=object())
    with pytest.raises(TypeError, match=r"hue\[1\]"):
        plot.hue(["valid", True])
    with pytest.raises(AttributeError):
        plot.title = "No method shadowing"
    assert plot.get_title() == Text("Original")
    assert branch.get_title() == Text("Independent")
    assert branch.get_caption() == Text("Alias edit")
    assert not plot.data_roles(role=DataRole.HUE)


def test_native_input_grammar_is_explicit() -> None:
    with pytest.raises(TypeError, match=r"x\[0\]"):
        scatter(x=[True], y=[1.0])
    # Numeric-looking text retains separate category keys on the vertical axis.
    frame = scatter(x=[0., 0.], y=["1.0", "1"]).render_for_picking()
    assert [e.data_position.y.value for e in frame.elements] == ["1.0", "1"]
    with pytest.raises(TypeError, match=r"y\[1\]"):
        scatter(x=[0., 1.], y=[1., "1.0"])


def _context_plot():
    return scatter(x=[0., 1.], y=[1., 2.])


def test_a_child_task_keeps_its_theme_after_the_parent_scope_closes():
    async def run():
        async def child():
            return _context_plot().get_default_theme()

        paper = Theme.nature()
        with Theme.context(paper):
            task = asyncio.create_task(child())
        assert await task == paper
        assert _context_plot().get_default_theme() is None

    asyncio.run(run())


def test_theme_is_captured_before_unpack_reenters_the_context():
    paper, detail = Theme.nature(), Theme.science()

    def unpack(value):
        contexts.enter_context(Theme.context(detail))
        return value, value

    with Theme.context(paper), ExitStack() as contexts:
        plot = scatter(points=[1, 2], unpack=unpack)
        assert _context_plot().get_default_theme() == detail
        assert plot.get_default_theme() == paper


def test_canvas_mosaic_named_slots_fill_and_capture_theme_before_rows():
    paper, detail = Theme.nature(), Theme.science()

    class Rows(list):
        def __len__(self):
            with Theme.context(detail):
                return super().__len__()

    with Theme.context(paper):
        page = Canvas.mosaic(Rows([["总览", "总览"], ["left", "."]]))
    assert page.get_default_theme() == paper
    assert [
        (slot.name, slot.row, slot.column, slot.row_span, slot.column_span, slot.is_filled)
        for slot in page.slots()
    ] == [
        ("总览", 0, 0, 1, 2, False),
        ("left", 1, 0, 1, 1, False),
    ]
    plot = scatter(x=[0., 1.], y=[1., 2.])
    assert page.panel("总览", plot) is page
    filled = page.slots()
    assert filled[0].is_filled and filled[0].column_span == 2
    assert not filled[1].is_filled
    custom = Canvas.mosaic([["A", "."], ["A", "-"]], empty="-")
    assert [slot.name for slot in custom.slots()] == ["A", "."]

    with pytest.raises(DataError, match=r'name "A".*cell \(1, 1\).*"B"'):
        Canvas.mosaic([["A", "A"], ["A", "B"]])
    with pytest.raises(TypeError):
        Canvas.mosaic(["总览"])


def test_canvas_split_preserves_fraction_and_offset_in_a_mixed_cut_sequence() -> None:
    cut = PositionComponent(0.75, 4.0)
    canvas = Canvas.split(x_cuts=[10, PositionComponent.fraction(0.5), cut])
    assert [(c.get_fraction(), c.get_offset()) for c in canvas.get_x_cuts()] == [
        (0.0, 10.0), (0.5, 0.0), (0.75, 4.0),
    ]
    with pytest.raises(TypeError):
        Canvas.split(x_cuts={120, 240})


def test_boolean_dpi_cannot_write_a_one_dpi_figure(tmp_path):
    with pytest.raises(TypeError, match="[Bb]oolean"):
        _context_plot().png(tmp_path / "boolean", dpi=True)
    assert not (tmp_path / "boolean.png").exists()


def test_canvas_label_policy_retains_actual_captured_field_projections() -> None:
    import lichtung_plot as lp
    from lichtung_plot.formatting import Labels
    pd = pytest.importorskip("pandas")
    large, pair = 2**80 + 1, ("measurement", 2)
    frame = pd.DataFrame({"time_stamp": [0., 1.], large: [1., 2.], pair: [3., 4.]})
    plot = lp.line(frame, x="time_stamp", y=lp.cols[large, pair])
    plot.labels(Labels(mode="raw", aliases=[("time_stamp", "Old author title")]))
    policy = Labels(mode="raw", aliases=[("time_stamp", "Recorded time")])

    def words(canvas):
        root = ET.fromstring(canvas.encode("svg", preserve_text=True))
        return ["".join(node.itertext()) for node in root.iter(f"{SVG}text")]

    canvas = Canvas.grid(1, 2).labels(policy).panel(0, 0, plot).panel(0, 1, plot.copy())
    original = words(canvas.legend_policy("shared"))
    assert original.count("Recorded time") == 2
    assert original.count(str(large)) == original.count(str(pair)) == 1
    assert not any("__lichtung" in text or "Old author title" in text for text in original)
