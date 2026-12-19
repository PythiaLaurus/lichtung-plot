"""Focused native-data and reusable-owner contracts, not scene snapshots."""

import asyncio
from contextlib import ExitStack
from contextvars import copy_context
from importlib.util import find_spec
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
    with pytest.raises(TypeError, match=r"y\[0\]"):
        scatter(x=[0.0], y=["1.0"])


def _context_plot():
    return scatter(x=[0., 1.], y=[1., 2.])


def test_theme_context_is_task_local_and_obeys_thread_context_propagation():
    paper = Theme.nature()
    detail = Theme.science()

    async def run():
        paper_ready = asyncio.Event()
        detail_ready = asyncio.Event()

        async def worker(theme, ready, other_ready):
            with Theme.context(theme):
                first = _context_plot()
                ready.set()
                await other_ready.wait()
                second = _context_plot()
                assert first.get_default_theme() == second.get_default_theme() == theme
            assert _context_plot().get_default_theme() is None

        await asyncio.gather(
            worker(paper, paper_ready, detail_ready),
            worker(detail, detail_ready, paper_ready),
        )
        release = asyncio.Event()

        async def child():
            await release.wait()
            return _context_plot().get_default_theme()

        with Theme.context(paper):
            task = asyncio.create_task(child())
            assert await asyncio.to_thread(lambda: _context_plot().get_default_theme()) == paper
            loop = asyncio.get_running_loop()
            assert await loop.run_in_executor(None, lambda: _context_plot().get_default_theme()) is None
            inherited = copy_context()
            assert await loop.run_in_executor(
                None, inherited.run, lambda: _context_plot().get_default_theme(),
            ) == paper
        release.set()
        assert await task == paper
        assert _context_plot().get_default_theme() is None

    asyncio.run(run())


def test_theme_context_is_captured_before_foreign_input_conversion():
    paper, detail = Theme.nature(), Theme.science()

    def unpack(item):
        if item == 1:
            contexts.enter_context(Theme.context(detail))
        assert _context_plot().get_default_theme() == detail
        return item, item

    with Theme.context(paper):
        with ExitStack() as contexts:
            plot = scatter(points=[1, 2], unpack=unpack)
            assert plot.get_default_theme() == paper
            assert _context_plot().get_default_theme() == detail
        assert _context_plot().get_default_theme() == paper

    pd = pytest.importorskip("pandas")

    class ReentrantSeries(pd.Series):
        def to_numpy(self, *args, **kwargs):
            contexts.enter_context(Theme.context(detail))
            assert _context_plot().get_default_theme() == detail
            return super().to_numpy(*args, **kwargs)

    class ReentrantDimension:
        def __index__(self):
            contexts.enter_context(Theme.context(detail))
            return 1

    class ReentrantCut:
        def __float__(self):
            contexts.enter_context(Theme.context(detail))
            assert Canvas.split().get_default_theme() == detail
            return 100.0

    # Leave the nested context active until each constructor has returned.
    with Theme.context(paper):
        with ExitStack() as contexts:
            plot = scatter(x=ReentrantSeries([0., 1.]), y=[2., 3.])
            assert _context_plot().get_default_theme() == detail
            assert plot.get_default_theme() == paper
        assert _context_plot().get_default_theme() == paper
        with ExitStack() as contexts:
            page = Canvas.grid(ReentrantDimension(), 1)
            assert _context_plot().get_default_theme() == detail
            assert page.get_default_theme() == paper
        with ExitStack() as contexts:
            page = Canvas.split(x_cuts=[ReentrantCut()])
            assert _context_plot().get_default_theme() == detail
            assert page.get_default_theme() == paper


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


def test_canvas_split_accepts_mixed_cuts_and_rejects_non_sequences() -> None:
    from collections.abc import Sequence

    class FailingSequence(Sequence):
        def __len__(self) -> int:
            return 1

        def __getitem__(self, index: int) -> float:
            raise ValueError("cut iteration failed")

    cut = PositionComponent(0.75, 4.0)
    canvas = Canvas.split(
        x_cuts=[10, PositionComponent.fraction(0.5), cut],
        y_cuts=(PositionComponent.percent(40),),
    )
    assert Canvas.split().get_x_cuts() == ()
    cuts = canvas.get_x_cuts()
    assert all(isinstance(component, PositionComponent) for component in cuts)
    assert [(c.get_fraction(), c.get_offset()) for c in cuts] == [
        (0.0, 10.0), (0.5, 0.0), (0.75, 4.0),
    ]
    assert [
        (c.get_fraction(), c.get_offset()) for c in canvas.get_y_cuts()
    ] == [(0.4, 0.0)]
    for bad in ({120, 240}, {120: 0, 240: 1}, "120", b"120", (x for x in (120, 240))):
        with pytest.raises(TypeError):
            Canvas.split(x_cuts=bad)
    for check in (lambda: Canvas.split(x_cuts=[True]), lambda: PositionComponent.fraction(True)):
        with pytest.raises(TypeError, match="[Bb]oolean"):
            check()
    with pytest.raises(ValueError, match="cut iteration failed"):
        Canvas.split(y_cuts=FailingSequence())
    with pytest.raises(DataError, match=r"x_cuts\[0\].*x_cuts\[1\]"):
        Canvas.split(x_cuts=[PositionComponent.fraction(0.7), PositionComponent.fraction(0.2)])


def test_boolean_arguments_are_not_numeric_sizes_budgets_or_guide_coordinates(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.layout import Length, RelativeSpacing

    plot = _context_plot()
    canvas = Canvas.grid(1, 1).panel(0, 0, plot)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        plot.size(True, 600)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        canvas.size(True, 100., unit="mm")
    if find_spec("numpy") is not None:
        import numpy as np

        with pytest.raises(TypeError, match="[Bb]oolean"):
            canvas.size(np.bool_(True), 100., unit="mm")
    with pytest.raises(TypeError, match="[Bb]oolean"):
        plot.png(tmp_path / "boolean", dpi=True)
    output = canvas.render()
    with pytest.raises(TypeError, match="[Bb]oolean"):
        output.png(tmp_path / "boolean", width=True)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        plot.guide_horizontal(True)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        plot.guide_horizontal(1., width=True)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        Canvas.grid(True, 1)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        lp.histogram(samples=[0., 1.]).bins(count=True)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        RelativeSpacing(True)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        Length.px(True)
    assert not (tmp_path / "boolean.png").exists()


def test_canvas_label_policy_retains_actual_captured_field_projections() -> None:
    import lichtung_plot as lp
    from lichtung_plot.formatting import Labels
    from lichtung_plot.scales import Alpha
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

    # Generated grid captions supplied by a host table are structural
    # display projections; the parent's policy may replace author aliases.
    grid = lp.heatmap(frame, grid=lp.cols[large, pair]).x_labels(["Old A", "Old B"])
    grid_canvas = Canvas.grid(1, 1).panel(0, 0, grid).labels(Labels(mode="raw")).size(1200, 600)
    actual = words(grid_canvas)
    assert str(large) in actual and str(pair) in actual
    assert "Old A" not in actual and "Old B" not in actual
    assert not any("__lichtung" in text for text in actual)

    source = lp.scatter(frame, x="time_stamp", y=lp.col[large]).data(DataRole.Y)
    again = lp.scatter(x=[0., 1.], y=source.numeric())
    view = again.data(DataRole.Y)
    assert view.info.source == source.info.source
    assert view.members(0).entries[0].field_key == large
    actual = words(Canvas.grid(1, 1).panel(0, 0, again).labels(policy))
    assert str(large) in actual and not any("__lichtung" in text for text in actual)

    alpha = plot.copy().line_alpha(
        Alpha.columns("quality", column_key=[large, pair],
                      data=pd.DataFrame({"quality": [0., 1.]})),
        linear=((0., 1.), (.2, .8)),
    )
    alpha_canvas = Canvas.grid(1, 1).panel(0, 0, alpha).labels(
        Labels(mode="raw", aliases=[("quality", "Confidence")])
    )
    assert "Confidence (series line alpha)" in words(alpha_canvas)
