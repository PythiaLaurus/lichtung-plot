"""Focused native-data and reusable-owner contracts, not scene snapshots."""

import asyncio
from contextvars import copy_context
import gc
import math
from pathlib import Path
import struct
import weakref
import xml.etree.ElementTree as ET

import pytest

from lichtung_plot import Canvas, Color, Plot, RenderError, Text, Theme, scatter
from lichtung_plot.plots import Scatter


SVG = "{http://www.w3.org/2000/svg}"


def svg_text(path: Path) -> str:
    root = ET.parse(path).getroot()
    return "\n".join("".join(node.itertext()) for node in root.iter(f"{SVG}text"))


def test_mutation_alias_copy_and_rejected_edits(tmp_path: Path) -> None:
    plot = scatter(x=[0.0, 1.0, 2.0], y=(1.0, 3.0, 2.0))
    assert isinstance(plot, Scatter)
    assert isinstance(plot, Plot)
    alias = plot
    assert plot.title(Text("Original")).theme(Theme.publication()) is plot
    assert alias.caption("Alias edit") is plot
    branch = plot.copy()
    assert isinstance(branch, Scatter)
    assert branch is not plot
    assert branch.title("Independent") is branch

    with pytest.raises(TypeError):
        plot.title("Must not be committed", style=object())
    with pytest.raises(TypeError):
        plot.hue(["valid", True, "valid"])
    with pytest.raises(AttributeError):
        plot.title = "No method shadowing"
    with pytest.raises(AttributeError):
        branch.bins
    assert not hasattr(plot, "__dict__")

    plot.svg(tmp_path / "original", preserve_text=True)
    branch.svg(tmp_path / "branch", preserve_text=True)
    original = svg_text(tmp_path / "original.svg")
    independent = svg_text(tmp_path / "branch.svg")
    assert "Original" in original and "Alias edit" in original
    assert "Independent" not in original
    assert "Must not be committed" not in original
    assert "Independent" in independent and "Alias edit" in independent
    root = ET.parse(tmp_path / "original.svg").getroot()
    assert len(list(root.iter(f"{SVG}circle"))) == 3


def test_bound_values_and_optional_hue_are_snapshots(tmp_path: Path) -> None:
    x = [0.0, None, 2.0, 3.0]
    y = [1.0, 100.0, None, 4.0]
    plot = scatter(x=x, y=y).title("Nullable observations")
    x[:] = [True]
    y[:] = [float("inf")]
    plot.svg(tmp_path / "snapshot", preserve_text=True)
    reference = scatter(
        x=[0.0, None, 2.0, 3.0], y=[1.0, 100.0, None, 4.0]
    ).title("Nullable observations")
    reference.svg(tmp_path / "reference", preserve_text=True)
    assert (tmp_path / "snapshot.svg").read_bytes() == (
        tmp_path / "reference.svg"
    ).read_bytes()
    root = ET.parse(tmp_path / "snapshot.svg").getroot()
    assert len(list(root.iter(f"{SVG}circle"))) == 2

    hue = ["control", "treated", "control"]
    constructor = scatter(x=[0.0, 1.0, 2.0], y=[2.0, 3.0, 1.0], hue=hue)
    chained = scatter(x=[0.0, 1.0, 2.0], y=[2.0, 3.0, 1.0])
    assert chained.hue(hue) is chained
    hue[:] = ["changed"]
    constructor.svg(tmp_path / "constructor-hue", preserve_text=True)
    chained.svg(tmp_path / "chained-hue", preserve_text=True)
    assert (tmp_path / "constructor-hue.svg").read_bytes() == (
        tmp_path / "chained-hue.svg"
    ).read_bytes()
    assert "Control" in svg_text(tmp_path / "chained-hue.svg")
    assert "Changed" not in svg_text(tmp_path / "chained-hue.svg")


def test_native_input_grammar_is_explicit() -> None:
    with pytest.raises(TypeError):
        scatter([0.0, 1.0], [1.0, 2.0])
    with pytest.raises(TypeError):
        scatter({"x": [0.0]}, x=[0.0], y=[1.0])
    with pytest.raises(TypeError):
        scatter(x=[True], y=[1.0])
    with pytest.raises(TypeError):
        scatter(x=[0.0], y=["1.0"])
    with pytest.raises(TypeError):
        scatter(x=[0.0])


def test_canvas_captures_native_configuration_without_python_children(
    tmp_path: Path,
) -> None:
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).title("Captured")
    reference = weakref.ref(plot)
    canvas = Canvas.grid(1, 2)
    assert canvas.panel(0, 0, plot) is canvas
    plot.title("External later edit")
    canvas.panel(
        0, 1, scatter(x=(0.0, 1.0), y=(2.0, 1.0)).title("Temporary child")
    )
    del plot
    gc.collect()
    assert reference() is None
    with pytest.raises(AttributeError):
        canvas.title = "No method shadowing"
    assert not hasattr(canvas, "__dict__")

    branch = canvas.copy()
    assert branch is not canvas
    assert branch.title("Independent Canvas") is branch
    with pytest.raises(OSError):
        canvas.svg(tmp_path / "missing-canvas-parent" / "figure")
    assert canvas.preflight() is None
    frozen = canvas.render()
    assert not (tmp_path / "capture.svg").exists()
    frozen.svg(tmp_path / "capture", preserve_text=True)
    branch.svg(tmp_path / "canvas-branch", preserve_text=True)
    captured = svg_text(tmp_path / "capture.svg")
    assert "Captured" in captured and "Temporary child" in captured
    assert "External later edit" not in captured
    assert "Independent Canvas" not in captured
    assert "Independent Canvas" in svg_text(tmp_path / "canvas-branch.svg")


def test_new_terminals_frozen_output_and_io_failure_preserve_handles(
    tmp_path: Path,
) -> None:
    plot = scatter(x=[0.0, 1.0, 2.0], y=[1.0, 3.0, 2.0]).title("First scene")
    assert plot.width(640) is plot
    assert plot.preflight() is None
    first = plot.render()
    assert not list(tmp_path.iterdir())
    first.svg(tmp_path / "first", preserve_text=True)
    first_bytes = (tmp_path / "first.svg").read_bytes()
    assert first.width == 640
    assert first.height > 0
    with pytest.raises(AttributeError):
        first.width = 1

    plot.title("Second scene")
    second = plot.svg(tmp_path / "second", preserve_text=True)
    assert "Second scene" in svg_text(tmp_path / "second.svg")
    assert "First scene" not in svg_text(tmp_path / "second.svg")
    assert second.width == first.width
    fresh_png = plot.png_preview(tmp_path / "second-preview")
    assert struct.unpack(
        ">II", (tmp_path / "second-preview.png").read_bytes()[16:24]
    ) == (fresh_png.width, fresh_png.height)

    replay = first.svg(tmp_path / "replay", preserve_text=True)
    assert replay is not first
    assert (tmp_path / "replay.svg").read_bytes() == first_bytes
    first.png_preview(tmp_path / "preview")
    png = (tmp_path / "preview.png").read_bytes()
    assert png[:8] == b"\x89PNG\r\n\x1a\n"
    assert struct.unpack(">II", png[16:24]) == (first.width, first.height)
    first.svg(tmp_path / "outlined")
    assert not list(ET.parse(tmp_path / "outlined.svg").getroot().iter(f"{SVG}text"))

    for owner in (plot, Canvas.grid(1, 1).panel(0, 0, plot), first):
        with pytest.raises(ValueError, match="dpi.*width.*mutually exclusive"):
            owner.png(tmp_path / "conflict", dpi=300, width=960)
        assert not (tmp_path / "conflict.png").exists()
    first.png(tmp_path / "print", dpi=192, compression="fast")
    assert struct.unpack(">II", (tmp_path / "print.png").read_bytes()[16:24]) == (
        first.width * 2,
        first.height * 2,
    )

    missing = tmp_path / "missing-parent" / "figure"
    with pytest.raises(OSError):
        plot.svg(missing)
    with pytest.raises(OSError):
        first.svg(missing, preserve_text=True)
    assert (tmp_path / "first.svg").read_bytes() == first_bytes
    first.copy().svg(tmp_path / "after-failure-replay", preserve_text=True)
    assert (tmp_path / "after-failure-replay.svg").read_bytes() == first_bytes
    plot.svg(tmp_path / "after-failure-render", preserve_text=True)
    assert "Second scene" in svg_text(tmp_path / "after-failure-render.svg")


def test_physical_root_preserves_original_request_and_exact_sampling(tmp_path):
    from lichtung_plot.layout import PhysicalSize

    plot = scatter(x=[0., 1., 2.], y=[1., 2., 3.])
    assert plot.size(210, 297, unit="mm") is plot
    output = plot.render()
    assert output.width == 100800 / 127
    assert output.height == 142560 / 127
    assert isinstance(output.width, float)
    physical = output.physical_size
    assert isinstance(physical, PhysicalSize)
    assert (physical.width, physical.height, physical.unit) == (210., 297., "mm")

    # Both sides of an exact half-pixel boundary survive Python f64 option binding.
    plot.size(800, 600)
    tie = 97.5
    for value, expected in ((math.nextafter(tie, 0.), 812), (tie, 813)):
        plot.png(tmp_path / "tie", dpi=value)
        assert struct.unpack(">II", (tmp_path / "tie.png").read_bytes()[16:24]) == (expected, 609)

    with pytest.raises(RenderError, match="png scale must be positive"):
        output.png(tmp_path / "invalid-scale", scale=0.)
    assert not (tmp_path / "invalid-scale.png").exists()

    with pytest.raises(TypeError):
        plot.size(640.5, 480)
    with pytest.raises(ValueError, match="unit"):
        plot.size(8, 6, unit="inch")
    for invalid in [0., -1., float("nan"), float("inf"), 1e-300]:
        with pytest.raises(RenderError, match="positive|finite|representable|range"):
            plot.size(invalid, 6, unit="in")
    canvas = Canvas.grid(1, 1).panel(0, 0, plot).size(8, 6, unit="in")
    result = canvas.render()
    assert (result.width, result.height) == (768., 576.)
    assert result.physical_size.unit == "in"
    assert plot.size(640, 480, unit="px").render().physical_size is None
    assert output.physical_size == physical


def _surface_theme(root, panel):
    theme = Theme.publication()
    return theme.copy_with(surfaces=theme.surfaces.copy_with(
        canvas_root=Color.hex(root), plot_panel=Color.hex(panel),
    ))


def _context_plot():
    return scatter(x=[0., 1.], y=[1., 2.])


def test_theme_context_captures_both_slots_and_preserves_frozen_parent_appearance(tmp_path):
    paper = _surface_theme("#DEE9F4", "#D4DFEA")
    detail = _surface_theme("#D3EADE", "#C9E0D4")
    explicit = _surface_theme("#F4DEE9", "#EAD4DF")
    manager = Theme.context(paper)
    assert _context_plot().get_default_theme() is None
    with manager:
        left = _context_plot()
        with Theme.context(detail):
            child = _context_plot()
        page = Canvas.grid(1, 2).panel(0, 0, child).panel(
            0, 1, child.copy().theme(explicit),
        )
        assert left.get_default_theme() == paper
        assert page.get_default_theme() == paper
        assert page.get_theme() is None
        with pytest.raises(TypeError):
            Theme.context("not a Theme")
        with pytest.raises(ValueError):
            with Theme.context(detail):
                raise ValueError("scope error")
        assert _context_plot().get_default_theme() == paper
    assert _context_plot().get_default_theme() is None
    assert child.get_default_theme() == detail
    assert child.get_theme() is None

    with Theme.context(explicit):
        copied = child.copy()
        result = page.render()
    assert copied.get_default_theme() == detail
    result.svg(tmp_path / "captured", preserve_text=True)
    svg = (tmp_path / "captured.svg").read_text()
    assert "#DEE9F4" in svg and "#D4DFEA" in svg and "#EAD4DF" in svg
    assert "#C9E0D4" not in svg and "#F4DEE9" not in svg
    child.svg(tmp_path / "standalone", preserve_text=True)
    assert "#C9E0D4" in (tmp_path / "standalone.svg").read_text()
    child.theme(explicit).theme(None)
    assert child.get_default_theme() == detail and child.get_theme() is None
    child.default_theme(None)
    assert child.get_default_theme() is None
    page.theme(explicit).default_theme(None)
    result.svg(tmp_path / "replay", preserve_text=True)
    assert (tmp_path / "replay.svg").read_text() == svg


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
    pd = pytest.importorskip("pandas")
    paper, detail = Theme.nature(), Theme.science()
    entered = []

    class ReentrantSeries(pd.Series):
        def to_numpy(self, *args, **kwargs):
            # Input conversion can execute arbitrary Python, including changing
            # the caller's context and constructing another independent plot.
            manager = Theme.context(detail)
            manager.__enter__()
            entered.append(manager)
            assert _context_plot().get_default_theme() == detail
            return super().to_numpy(*args, **kwargs)

    with Theme.context(paper):
        try:
            plot = scatter(x=ReentrantSeries([0., 1.]), y=[2., 3.])
            assert entered
            assert plot.get_default_theme() == paper
        finally:
            for manager in reversed(entered):
                manager.__exit__(None, None, None)
        assert _context_plot().get_default_theme() == paper

    entered.clear()

    class ReentrantDimension:
        def __index__(self):
            manager = Theme.context(detail)
            manager.__enter__()
            entered.append(manager)
            return 1

    with Theme.context(paper):
        try:
            page = Canvas.grid(ReentrantDimension(), 1)
            assert entered
            assert page.get_default_theme() == paper
        finally:
            for manager in reversed(entered):
                manager.__exit__(None, None, None)


def test_boolean_arguments_are_not_numeric_sizes_budgets_or_guide_coordinates(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.layout import Length, RelativeSpacing

    plot = scatter(x=[0., 1.], y=[1., 2.]).size(800, 600)
    canvas = Canvas.grid(1, 1).panel(0, 0, plot)
    output = plot.render()
    for owner in (plot, canvas):
        with pytest.raises(TypeError, match="[Bb]oolean"):
            owner.size(True, 600)
        with pytest.raises(TypeError, match="[Bb]oolean"):
            owner.size(True, 100., unit="mm")
    for owner in (plot, canvas, output):
        with pytest.raises(TypeError, match="[Bb]oolean"):
            owner.png(tmp_path / "boolean", dpi=True)
        with pytest.raises(TypeError, match="[Bb]oolean"):
            owner.png(tmp_path / "boolean", width=True)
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


def test_shared_guides_use_original_keys_across_independent_captures(tmp_path: Path) -> None:
    import lichtung_plot as lp
    from lichtung_plot.formatting import Labels
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")

    def shared(name, first, second):
        canvas = Canvas.grid(1, 2).panel(0, 0, first).panel(0, 1, second)
        path = tmp_path / (name + ".svg")
        canvas.legend_policy("shared").size(1200, 600).svg(path, preserve_text=True)
        root = ET.parse(path).getroot()
        guide, = (group for group in root.iter(f"{SVG}g")
                  if group.get("id") == "canvas-shared-legend")
        labels = ["".join(node.itertext()) for node in guide.iter(f"{SVG}text")]
        points = [node.get("fill") for node in guide.iter(f"{SVG}circle")]
        panels = [list(group.iter(f"{SVG}circle")) for group in root.iter(f"{SVG}g")
                  if group.get("clip-path") is not None]
        return labels, points, panels

    labels = Labels(mode="raw", aliases=[("cohort", "Cohort"), ("a", "same"), ("b", "same")])
    for carrier in (pd.DataFrame, pl.DataFrame):
        first = scatter(pd.DataFrame({"x": [0., 1.], "y": [1., 2.], "cohort": ["a", "b"]}),
                        x="x", y="y", hue="cohort").labels(labels)
        second = scatter(carrier({"x": [0., 1.], "y": [2., 3.], "cohort": ["b", "a"]}),
                         x="x", y="y", hue="cohort").labels(labels)
        words, colors, panels = shared(carrier.__module__, first, second)
        assert words == ["Cohort", "same", "same"]
        assert len(colors) == 2 and len(set(colors)) == 2
        for index, panel in enumerate(panels):
            ordered = sorted(panel, key=lambda node: float(node.get("cx")))
            assert [node.get("fill") for node in ordered] == (
                colors if index == 0 else colors[::-1]
            )

    for index, (first_key, second_key) in enumerate(((2**80 + 1, ("sample", 2)), (1, "1"))):
        first = lp.line(pd.DataFrame({"x": [0., 1.], first_key: [1., 2.], second_key: [3., 4.]}),
                        x="x", y=lp.cols[first_key, second_key])
        second = lp.line(pd.DataFrame({"x": [0., 1.], second_key: [2., 3.], first_key: [4., 5.]}),
                         x="x", y=lp.cols[second_key, first_key])
        first.labels(Labels(mode="raw"))
        second.labels(Labels(mode="raw"))
        words, colors, panels = shared(f"wide-{index}", first, second)
        assert words == ["Variable", str(first_key), str(second_key)]
        assert len(colors) == 2 and len(set(colors)) == 2
        for slot, panel in enumerate(panels):
            # The lower-valued series is first in the first input and second
            # in the other key order. Compare actual point paints by projection.
            ordered = sorted(panel, key=lambda node: -float(node.get("cy")))
            assert [node.get("fill") for node in ordered] == [
                color for color in (colors if slot == 0 else colors[::-1]) for _ in range(2)
            ]

    # A string-keyed exact map addresses the captured columns, not the
    # renderer's private tokens or their display aliases.
    from lichtung_plot.scales import CategoricalColorMap, CategoricalColorScale
    from lichtung_plot.style import OpaqueColor
    exact = CategoricalColorScale.from_map(CategoricalColorMap([
        ("first", OpaqueColor.hex("#123456")), ("second", OpaqueColor.hex("#AABBCC")),
    ]))

    def mapped_line(keys):
        table = pd.DataFrame({"x": [0., 1.], "first": [1., 2.], "second": [3., 4.]})
        return lp.line(table, x="x", y=lp.cols[tuple(keys)]).labels(Labels(mode="raw")).categorical_color_scale(exact)

    words, colors, panels = shared("exact-shared", mapped_line(["first", "second"]), mapped_line(["second", "first"]))
    assert words == ["Variable", "first", "second"]
    assert colors == ["#123456", "#AABBCC"]
    assert all({node.get("fill") for node in panel} == set(colors) for panel in panels)

def test_canvas_label_policy_retains_actual_captured_field_projections(tmp_path: Path) -> None:
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole
    from lichtung_plot.formatting import Labels
    pd = pytest.importorskip("pandas")
    large, pair = 2**80 + 1, ("measurement", 2)
    frame = pd.DataFrame({"time_stamp": [0., 1.], large: [1., 2.], pair: [3., 4.]})
    plot = lp.line(frame, x="time_stamp", y=lp.cols[large, pair])
    plot.labels(Labels(mode="raw", aliases=[("time_stamp", "Old author title")]))
    policy = Labels(mode="raw", aliases=[("time_stamp", "Recorded time")])

    def words(output, name):
        path = tmp_path / (name + ".svg")
        output.svg(path, preserve_text=True)
        return ["".join(node.itertext()) for node in ET.parse(path).getroot().iter(f"{SVG}text")]

    canvas = Canvas.grid(1, 2).labels(policy).panel(0, 0, plot).panel(0, 1, plot.copy())
    canvas.legend_policy("shared")
    frozen = canvas.render()
    original = words(frozen, "captured-shared")
    assert original.count("Recorded time") == 2
    assert original.count(str(large)) == original.count(str(pair)) == 1
    assert not any("__lichtung" in text or "Old author title" in text for text in original)

    # Independent binding and label policy changes after placement must leave
    # the actual captured child and previous frozen output intact.
    replacement = lp.line(pd.DataFrame({"time_stamp": [0., 1.], "replacement": [8., 9.]}),
                          x="time_stamp", y="replacement")
    branch = canvas.copy()
    with pytest.raises(lp.DataError, match="overlaps"):
        branch.panel(0, 1, replacement)
    assert words(branch.render(), "failed-placement") == original
    branch.legend_policy("per_plot").panel(0, 1, replacement, overwrite=True)
    branch.labels(Labels(mode="raw", aliases=[("time_stamp", "New time")]))
    plot.labels(Labels(mode="raw", aliases=[("time_stamp", "Later author edit")]))
    updated = words(branch.render(), "replacement-per-plot")
    assert updated.count("New time") == 2
    assert str(large) in updated and str(pair) in updated and "replacement" in updated
    assert not any("__lichtung" in text for text in updated)
    assert words(canvas.render(), "original-canvas") == original
    assert words(frozen, "old-frozen") == original
    assert (tmp_path / "old-frozen.svg").read_bytes() == (tmp_path / "captured-shared.svg").read_bytes()

    # Generated grid captions supplied by a host table are structural
    # display projections; the parent's policy may replace author aliases.
    grid = lp.heatmap(frame, grid=lp.cols[large, pair]).x_labels(["Old A", "Old B"])
    grid_canvas = Canvas.grid(1, 1).panel(0, 0, grid).labels(Labels(mode="raw")).size(1200, 600)
    actual = words(grid_canvas.render(), "grid-labels")
    assert str(large) in actual and str(pair) in actual
    assert "Old A" not in actual and "Old B" not in actual
    assert not any("__lichtung" in text for text in actual)

    source = lp.scatter(frame, x="time_stamp", y=lp.col[large]).data(DataRole.Y)
    again = lp.scatter(x=[0., 1.], y=source.numeric())
    view = again.data(DataRole.Y)
    assert view.info.source == source.info.source
    assert view.members(0).entries[0].field_key == large
    actual = words(Canvas.grid(1, 1).panel(0, 0, again).labels(policy).render(), "owned")
    assert str(large) in actual and not any("__lichtung" in text for text in actual)

    from lichtung_plot.scales import Alpha
    alpha = plot.copy().line_alpha(
        Alpha.columns("quality", column_key=[large, pair],
                      data=pd.DataFrame({"quality": [0., 1.]})),
        linear=((0., 1.), (.2, .8)),
    )
    alpha_canvas = Canvas.grid(1, 1).panel(0, 0, alpha).labels(
        Labels(mode="raw", aliases=[("quality", "Confidence")])
    )
    assert "Confidence (series line alpha)" in words(alpha_canvas.render(), "independent-alpha")
