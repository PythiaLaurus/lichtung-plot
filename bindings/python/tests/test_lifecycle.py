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


def test_named_slots_and_reservations_use_actual_grid_anchors(tmp_path: Path) -> None:
    from lichtung_plot import DataError
    from lichtung_plot.elements import LayerSlot
    from lichtung_plot.layout import PanelPath, PanelSlot

    plot = scatter(x=[0., 1.], y=[1., 2.]).title("Overview")
    canvas = Canvas.grid(2, 2).panel(0, 0, plot, row_span=2)
    coordinate = PanelPath.root().panel(0, 0)
    reference = canvas.element_ref(LayerSlot.PRIMARY, panel=coordinate)
    assert canvas.name_panel(0, 0, "overview") is canvas
    assert canvas.element_ref(LayerSlot.PRIMARY, panel=PanelPath.root().panel("overview")) == reference
    assert canvas.read_element(reference).reference == reference
    assert canvas.reserve(0, 1, min_width=220., min_height=160., row_span=2) is canvas
    canvas.name_panel(0, 1, "detail")
    first, second = canvas.slots()
    assert isinstance(first, PanelSlot)
    assert (first.name, first.row, first.column, first.row_span, first.column_span) == ("overview", 0, 0, 2, 1)
    assert first.is_filled and first.reservation is None
    assert not second.is_filled and second.reservation == (220., 160.)
    with pytest.raises(DataError, match=r"anchor \(0, 0\)"):
        canvas.name_panel(1, 0, "covered")
    with pytest.raises(DataError, match="already belongs"):
        canvas.name_panel(0, 1, "overview")
    with pytest.raises(KeyError):
        canvas.panel("unknown", plot)
    with pytest.raises(DataError):
        canvas.panel("overview", plot)
    with pytest.raises(DataError):
        canvas.panel(1, 1, plot)
    with pytest.raises(TypeError):
        canvas.panel("detail", plot, row_span=2)
    with pytest.raises(DataError, match=r"anchor \(0, 0\)"):
        canvas.range_group("x", [(1, 0)])
    with pytest.raises(KeyError):
        canvas.range_group("x", ["unknown"])
    with pytest.raises(DataError, match="repeats panel"):
        canvas.range_group("x", ["overview", coordinate])

    branch = canvas.copy()
    assert branch.panel("detail", plot=plot.copy().title("Detail")) is branch
    assert branch.slots()[1].is_filled
    assert branch.slots()[1].row_span == 2
    assert branch.slots()[1].reservation is None
    assert not canvas.slots()[1].is_filled
    shared = branch.copy()
    assert shared.range_group("x", ["overview", "detail"]) is shared
    shared.svg(tmp_path / "filled", preserve_text=True)
    assert "Detail" in svg_text(tmp_path / "filled.svg")
    branch.copy().range_group("x", [(0, 0), (0, 1)]).svg(
        tmp_path / "same-domain", preserve_text=True
    )
    assert (tmp_path / "same-domain.svg").read_bytes() == (tmp_path / "filled.svg").read_bytes()
    assert branch.panel("overview", title="Replaced", body="Text", overwrite=True) is branch
    assert branch.slots()[0].name == "overview" and branch.slots()[0].row_span == 2
    with pytest.raises(DataError):
        branch.read_element(reference)
    branch.svg(tmp_path / "replaced", preserve_text=True)
    assert "Replaced" in svg_text(tmp_path / "replaced.svg")
    assert "Overview" not in svg_text(tmp_path / "replaced.svg")

    blank = Canvas.grid(2, 2).reserve(0, 0, min_width=412., min_height=180., row_span=2, column_span=2)
    output = blank.render()
    assert output.width >= 412 and output.height >= 180
    output.svg(tmp_path / "reserved", preserve_text=True)
    text = (tmp_path / "reserved.svg").read_text()
    assert "<text" not in text and "<circle" not in text
    with pytest.raises(RenderError):
        blank.copy().size(400, 180).preflight()

def test_range_group_rejects_incompatible_members_at_preflight() -> None:
    from lichtung_plot import DataError, bar, forest

    plot = scatter(x=[0., 1.], y=[1., 2.])
    base = Canvas.grid(1, 2).panel(0, 0, plot).name_panel(0, 0, "reference")
    for incompatible, reason in [
        (plot.copy().x_limits(0, 1), "explicit x limits"),
        (bar(category=["A", "B"], estimate=[1., 2.]), "categorical x axis"),
        (forest(term=["A"], estimate=[2.], lower=[1.], upper=[4.],
                reference=1.).x_scale("log10"), "incompatible x-axis scale"),
    ]:
        page = base.copy().panel(0, 1, incompatible)
        with pytest.raises(DataError, match=reason):
            page.range_group("x", ["reference", (0, 1)]).preflight()
    # y-axis range groups and mode='ticks' are active in 0.4.0; invalid modes/axes still fail.
    base.copy().panel(0, 1, plot.copy()).range_group("y", ["reference", (0, 1)]).preflight()
    base.copy().panel(0, 1, plot.copy()).range_group("x", ["reference", (0, 1)], mode="ticks").preflight()
    with pytest.raises(ValueError, match="mode"):
        base.range_group("x", ["reference"], mode="invalid")
    with pytest.raises(DataError, match="unconfigured panel"):
        base.copy().reserve(0, 1, min_width=10, min_height=10).range_group(
            "x", [(0, 0), (0, 1)]
        ).preflight()

def test_frozen_layout_report_has_actual_slots_and_closed_batches(tmp_path: Path) -> None:
    from lichtung_plot import DataError, line
    from lichtung_plot.elements import LayerSlot
    from lichtung_plot.layout import GridCellState, LayoutRole, PaintRole, PanelPath, Rect, RectRef

    plot = (line(x=[0., 1., 2.], y=[2., 3., 2.])
            .point_layer(x=[1.], y=[2.5], legend_label="Observed")
            .legend("visible", position="outside_right"))
    canvas = (Canvas.grid(2, 3).size(1200, 800).title("Report title")
              .column_header(0, 2, "Report header")
              .panel(0, 0, plot, column_span=2).name_panel(0, 0, "overview")
              .reserve(0, 2, min_width=180., min_height=300., row_span=2)
              .name_panel(0, 2, "photo").panel(1, 0, title="Notes", body="Independent prose."))
    output = canvas.render()
    report = output.layout_report()
    assert report.viewport == Rect(0, 0, output.width, output.height)
    assert report.rect(RectRef.viewport()) == report.viewport
    assert [cell.state for cell in report.grid_cells] == [
        GridCellState.FILLED, GridCellState.COVERED, GridCellState.RESERVED,
        GridCellState.FILLED, GridCellState.EMPTY, GridCellState.COVERED,
    ]
    assert report.grid_cells[1].anchor == (0, 0)
    assert report.grid_cells[5].anchor == (0, 2)
    allocated = report.rect(RectRef.panel("overview"))
    assert allocated == report.rect(RectRef.panel((0, 0)))
    area = report.rect(RectRef.plot_area("overview"))
    assert area.width < allocated.width
    grid = report.nodes[0].children[0]
    legend = next(node for node in grid.children[0].children if node.role == LayoutRole.LEGEND)
    assert legend.rect_ref is not None
    assert report.rect(legend.rect_ref) == legend.allocated
    assert legend.allocated.left > area.left + area.width
    header = next(node for node in grid.children if node.role == LayoutRole.COLUMN_HEADER)
    assert header.rect_ref is not None
    assert report.rect(header.rect_ref) == header.allocated
    reserved = report.nodes[0].children[0].children[1]
    assert reserved.role == LayoutRole.RESERVED_SLOT
    assert reserved.measured == (180., 300.)
    assert reserved.ink.kind == "empty"
    assert reserved.ink.bounds is None and not reserved.clips
    slot = report.rect(RectRef.slot(0, 2))
    assert slot.width >= 180 and slot.height >= 300
    for target in (RectRef.slot(1, 1), RectRef.panel("photo"), RectRef.plot_area("photo")):
        with pytest.raises(DataError):
            report.rect(target)
    with pytest.raises(DataError, match=r"anchor \(0, 2\)"):
        report.rect(RectRef.slot(1, 2))
    owner = PanelPath.root().panel(0, 0)
    roles = [(p.owner, p.role) for p in report.paint_order]
    primary = roles.index((owner, PaintRole.PRIMARY))
    first, second = report.paint_order[primary:primary + 2]
    assert first.reference.layer == LayerSlot.PRIMARY
    assert second.role == PaintRole.OVERLAY and second.reference.layer == 0
    assert first.clips == second.clips
    assert first.clips == (area,)
    assert any(b.behind == first.reference and b.ahead == second.reference for b in report.boundaries)
    assert all(p.owner != PanelPath.root().panel(0, 2) for p in report.paint_order)
    output.svg(tmp_path / "before", preserve_text=True)
    canvas.name_panel(0, 0, "changed")
    with pytest.raises(KeyError):
        canvas.layout_report().rect(RectRef.panel("overview"))
    assert output.layout_report().rect(RectRef.panel("overview")) == allocated
    output.svg(tmp_path / "after", preserve_text=True)
    assert (tmp_path / "before.svg").read_bytes() == (tmp_path / "after.svg").read_bytes()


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
        assert not hasattr(owner, "png_with_options")
        assert not hasattr(owner, "svg_preserve_text")
    first.png(tmp_path / "scaled", scale=1, compression="fast")
    first.png(tmp_path / "print", dpi=192)
    first.png(tmp_path / "width", width=1280)
    first.png(tmp_path / "height", height=int(first.height * 2))
    def png_size(name):
        return struct.unpack(">II", (tmp_path / f"{name}.png").read_bytes()[16:24])

    assert png_size("scaled") == (first.width, first.height)
    assert png_size("print") == (first.width * 2, first.height * 2)
    assert png_size("width") == png_size("height") == png_size("print")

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
    output.png(tmp_path / "a4")
    output.svg(tmp_path / "a4", preserve_text=True)
    root = ET.parse(tmp_path / "a4.svg").getroot()
    assert root.attrib["width"] == "210mm"
    assert root.attrib["height"] == "297mm"
    assert tuple(map(float, root.attrib["viewBox"].split())) == (
        0., 0., output.width, output.height,
    )
    assert struct.unpack(">II", (tmp_path / "a4.png").read_bytes()[16:24]) == (2480, 3508)

    narrow = plot.size(70, 100, unit="mm").render()
    narrow.png(tmp_path / "width", width=700)
    assert struct.unpack(">II", (tmp_path / "width.png").read_bytes()[16:24]) == (700, 1000)
    plot.size(769, 288, unit="pt").png(tmp_path / "points", dpi=180)
    assert struct.unpack(">II", (tmp_path / "points.png").read_bytes()[16:24]) == (1923, 720)

    # Both sides of an exact half-pixel boundary must survive Python and
    # native option binding all the way to the device's integer sampling.
    plot.size(800, 600)
    for owner in (plot, Canvas.grid(1, 1).panel(0, 0, plot).size(800, 600), plot.render()):
        for option, tie in (("scale", 1.015625), ("dpi", 97.5)):
            for value, expected in ((math.nextafter(tie, 0.), 812), (tie, 813)):
                owner.png(tmp_path / "tie", **{option: value})
                assert struct.unpack(">II", (tmp_path / "tie.png").read_bytes()[16:24]) == (expected, 609)
    too_wide = plot.size(32769, 600).render()
    with pytest.raises(RenderError, match="png scale must be positive"):
        too_wide.png(tmp_path / "invalid-scale", scale=0.)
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


def test_directional_root_lengths_and_independent_grid_gaps(tmp_path: Path) -> None:
    import lichtung_plot as lp
    from lichtung_plot.layout import GridGap, Insets, Length, RelativeSpacing

    quarter = RelativeSpacing.ratio(1, 4)
    base = Theme.publication()
    converted = base.composition.copy_with(root_padding=quarter, canvas_grid_gap=0.75)
    assert converted.root_padding.left == Length.em(quarter)
    assert converted.root_padding.top == Length.em(quarter)
    assert converted.canvas_grid_gap.row == Length.em(0.75)
    assert Insets(left=Length.px(5)).right == Length.em(0)
    assert Insets.symmetric(horizontal=Length.px(5), vertical=quarter).bottom == Length.em(quarter)
    with pytest.raises(lp.DataError, match="short-side"):
        base.composition.copy_with(root_padding=Length.short_side(0.04))
    with pytest.raises(lp.DataError, match="short-side"):
        base.composition.copy_with(facet_gap=Length.short_side(0.04))
    for bad in (-1, float("nan"), float("inf")):
        with pytest.raises(lp.RenderError):
            Length.px(bad)

    padding = Insets(left=Length.px(11), right=Length.px(29), top=Length.px(13), bottom=Length.px(17))
    base = base.copy_with(composition=base.composition.copy_with(
        root_padding=padding, canvas_grid_gap=0, facet_gap=0, matrix_gap=0, marginal_gap=0,
    ))
    gap = GridGap(row=Length.px(7), column=Length.px(19))

    def clips(owner, name):
        path = tmp_path / (name + ".svg")
        owner.svg(path, preserve_text=True)
        return [
            tuple(float(rect.get(key)) for key in ("x", "y", "width", "height"))
            for clip in ET.parse(path).getroot().iter(f"{SVG}clipPath")
            for rect in clip.iter(f"{SVG}rect")
        ]

    def figure(kind, theme):
        if kind == "canvas":
            canvas = Canvas.grid(2, 2).size(1000, 800)
            for row in range(2):
                for column in range(2):
                    canvas.panel(row, column, scatter(x=[0., 1.], y=[0., 1.]))
            return canvas.theme(theme)
        if kind == "facet":
            return scatter(x=[0., 1.] * 4, y=[0., 1.] * 4).facet_grid(
                ["a"] * 4 + ["b"] * 4, ["x", "x", "y", "y"] * 2,
            ).size(1000, 800).theme(theme)
        if kind == "matrix":
            return lp.matrix(variables=[[0., 1.], [1., 3.], [2., 2.], [3., 4.]]).size(1000, 800).theme(theme)
        return lp.marginal(x=[0., 1., 2., 3.], y=[2., 1., 4., 3.]).size(1000, 800).theme(theme)

    def gaps(rects, kind):
        if kind == "marginal":
            joint, top, right = rects
            return right[0] - joint[0] - joint[2], joint[1] - top[1] - top[3]
        first, right, below, _ = rects
        return right[0] - first[0] - first[2], below[1] - first[1] - first[3]

    for kind, field in (("canvas", "canvas_grid_gap"), ("facet", "facet_gap"),
                        ("matrix", "matrix_gap"), ("marginal", "marginal_gap")):
        actual = base.copy_with(composition=base.composition.copy_with(**{field: gap}))
        before = gaps(clips(figure(kind, base), kind + "-zero-gap"), kind)
        after = gaps(clips(figure(kind, actual), kind + "-directional-gap"), kind)
        assert (after[0] - before[0], after[1] - before[1]) == pytest.approx((19, 7), abs=1/1024)

    plain = scatter(x=[0., 1.], y=[0., 1.]).size(1000, 800)
    before, = clips(plain.copy().theme(base), "original-padding")
    swapped = base.copy_with(composition=base.composition.copy_with(root_padding=Insets(
        left=padding.right, right=padding.left, top=padding.top, bottom=padding.bottom,
    )))
    after, = clips(plain.copy().theme(swapped), "swapped-padding")
    assert after[2:] == before[2:]
    assert after[0] - before[0] == 18


def test_directional_content_insets_use_the_measured_region(tmp_path: Path) -> None:
    import lichtung_plot as lp
    from lichtung_plot.layout import Insets, Length
    from lichtung_plot.text import TextPosition

    base = Theme.publication()
    original = Insets(left=Length.px(11), right=Length.px(29),
                      top=Length.px(13), bottom=Length.px(33))
    swapped = Insets(left=original.right, right=original.left,
                     top=original.bottom, bottom=original.top)
    with pytest.raises(lp.DataError, match="left and right"):
        base.annotations.estimates.copy_with(panel_inset=original)
    with pytest.raises(lp.DataError, match="short-side"):
        base.composition.text_panel.copy_with(padding=Length.short_side(0.1))

    def theme(padding):
        composition = base.composition
        annotations = base.annotations
        return base.copy_with(
            composition=composition.copy_with(
                text_panel=composition.text_panel.copy_with(padding=padding),
                headers=composition.headers.copy_with(
                    column_header_padding=padding, row_header_padding=padding,
                    row_title_padding=padding,
                ),
                facet_strip=composition.facet_strip.copy_with(padding=padding),
            ),
            annotations=annotations.copy_with(
                panel_text_padding=padding,
                cells=annotations.cells.copy_with(
                    value_padding=padding, null_row_padding=padding,
                ),
                estimates=annotations.estimates.copy_with(
                    panel_inset=Insets(left=padding.left, right=padding.right),
                ),
                waterfall_shelf=annotations.waterfall_shelf.copy_with(padding=padding),
            ),
        )

    def read(owner, name, theme):
        path = tmp_path / (name + ".svg")
        owner.copy().theme(theme).size(900, 620).svg(path, preserve_text=True)
        root = ET.parse(path).getroot()
        words = {
            "".join(node.itertext()): (float(node.get("x")), float(node.get("y")))
            for node in root.iter(f"{SVG}text")
        }
        clips = [
            tuple(float(rect.get(key)) for key in ("x", "y", "width", "height"))
            for clip in root.iter(f"{SVG}clipPath")
            for rect in clip.iter(f"{SVG}rect")
        ]
        return words, clips

    cases = [
        ("text-panel", Canvas.grid(1, 1).panel(0, 0, title="Probe title", body="Probe body"),
         {"Probe title": (18, 20), "Probe body": (18, 20)}),
        ("headers", Canvas.grid(1, 1).panel(0, 0, scatter(x=[1, 2], y=[2, 3]))
         .column_header(0, 1, "Column probe").row_header(0, 1, "Row probe").row_title(0, "Title probe"),
         {"Column probe": (18, 20), "Row probe": (18, 20), "Title probe": (18, 20)}),
        ("facet", scatter(x=[1, 2, 1, 2], y=[1, 3, 2, 4])
         .facet_column(["probe-a", "probe-a", "probe-b", "probe-b"]),
         {"Facet column = Probe a": (18, 20), "Facet column = Probe b": (18, 20)}),
        ("corners", scatter(x=[1, 2], y=[2, 3])
         .text_annotation(TextPosition.corner("top_left"), "TL probe")
         .text_annotation(TextPosition.corner("bottom_right"), "BR probe"),
         {"TL probe": (18, 20), "BR probe": (18, 20)}),
        ("heatmap", lp.heatmap(x=["c1", "c2", "c1", "c2"], y=["r1", "r1", "r2", "r2"],
                              fill=[101, 202, None, None])
         .heatmap_null_row_annotation("r2", "Missing probe")
         .annotations(True).cell_value_format(lp.NumericFormat(prefix="v=")),
         {"v=101.00": (18, 20), "v=202.00": (18, 20), "Missing probe": (18, 20)}),
        ("estimate", lp.coefficient(term=["one", "two"], estimate=[1, None])
         .estimate_status(["estimated", "not_estimable"]).x_limits(0, 2),
         {"Not estimable": (9, 0)}),
        ("waterfall", lp.waterfall(category=["a", "b"], delta=[1., 2.], base=4)
         .total_labels("FIRST", "LAST"),
         {"FIRST 4.000": (0, 20), "LAST 7.000": (0, 20)}),
    ]
    for name, owner, expected in cases:
        before, before_clips = read(owner, name + "-original", theme(original))
        after, after_clips = read(owner, name + "-swapped", theme(swapped))
        assert after_clips == before_clips
        for text, shift in expected.items():
            assert tuple(new - old for new, old in zip(after[text], before[text])) == pytest.approx(
                shift, abs=2 / 1024,
            ), (name, text)

    owner = scatter(x=[1, 2], y=[2, 3])
    original_edge = base.copy_with(composition=base.composition.copy_with(panel_edge_clearance=original))
    swapped_edge = base.copy_with(composition=base.composition.copy_with(panel_edge_clearance=swapped))
    _, (before,) = read(owner, "edge-original", original_edge)
    _, (after,) = read(owner, "edge-swapped", swapped_edge)
    assert after[2:] == before[2:]
    assert (after[0] - before[0], after[1] - before[1]) == (18, 20)


def test_legend_insets_reserve_and_align_the_actual_frame(tmp_path: Path) -> None:
    from lichtung_plot import DataError
    from lichtung_plot.layout import Insets, Length, RelativeSpacing
    from lichtung_plot.theme import LegendFrameTheme

    base = Theme.publication()
    spacing = base.legend.spacing
    assert spacing.inside_inset.top == Length.short_side(0.04)
    assert spacing.outside_inset == Insets()
    with pytest.raises(DataError, match="short-side"):
        spacing.copy_with(outside_inset=Length.short_side(0.04))
    original = Insets(left=Length.px(11), right=Length.px(29),
                      top=Length.px(13), bottom=Length.px(33))
    swapped = Insets(left=original.right, right=original.left,
                     top=original.bottom, bottom=original.top)
    frame = LegendFrameTheme(fill=Color.hex("#FAE4B2"), radius=RelativeSpacing.ratio(0, 1))
    source = scatter(x=[0.1, 0.2, 0.3], y=[0.1, 0.2, 0.3], hue=["aa", "bb", "cc"])
    source.x_limits(0, 1).y_limits(0, 1).size(900, 620)

    def read(field, padding, name, position):
        theme = base.copy_with(legend=base.legend.copy_with(
            spacing=spacing.copy_with(**{field: padding}), frame=frame,
        ))
        path = tmp_path / (name + ".svg")
        source.copy().theme(theme).legend("visible", position=position).svg(path, preserve_text=True)
        root = ET.parse(path).getroot()
        def rectangle(rect):
            return tuple(float(rect.get(key)) for key in ("x", "y", "width", "height"))
        guide, = (rectangle(rect) for rect in root.iter(f"{SVG}rect")
                  if rect.get("fill") == "#FAE4B2")
        panel, = (rectangle(rect) for clip in root.iter(f"{SVG}clipPath")
                  for rect in clip.iter(f"{SVG}rect"))
        labels = {"".join(node.itertext()): (float(node.get("x")), float(node.get("y")))
                  for node in root.iter(f"{SVG}text")}
        return guide, panel, labels

    for field in ("padding", "outside_inset", "inside_inset"):
        position = "inside_top_left" if field == "inside_inset" else "outside_right_top"
        before, panel, labels = read(field, original, field + "-original", position)
        after, same_panel, new_labels = read(field, swapped, field + "-swapped", position)
        assert panel == same_panel
        assert before[2:] == after[2:]
        expected = (0, 0) if field == "padding" else (18, 20)
        assert (after[0] - before[0], after[1] - before[1]) == expected
        for key in ("Hue", "Aa", "Bb", "Cc"):
            assert tuple(b - a for a, b in zip(labels[key], new_labels[key])) == (18, 20)

    before, panel, _ = read("inside_inset", spacing.inside_inset, "short-side", "inside_top_left")
    inset = min(panel[2:]) * 0.04
    # The painted frame begins half a pixel inside its allocated rectangle.
    assert before[0] - panel[0] == pytest.approx(inset + 0.5, abs=1/1024)
    assert before[1] - panel[1] == pytest.approx(inset + 0.5, abs=1/1024)


def test_continuous_legend_uses_row_gap_in_both_orientations(tmp_path: Path) -> None:
    import lichtung_plot as lp
    from lichtung_plot.formatting import NumericExplanation
    from lichtung_plot.layout import GridGap, Insets, Length, RelativeSpacing
    from lichtung_plot.scales import ColorDomain, ContinuousColorScale

    base = Theme.publication()

    def heat():
        return lp.heatmap(grid=[[-1., 0.], [9., None]]).continuous_color_scale(
            ContinuousColorScale.diverging(0, domain=ColorDomain(-1, 9)),
        ).color_label_format(lp.NumericFormat(
            prefix="v=", explanation=NumericExplanation.text("Explanation probe"),
        ))

    def read(owner, name, theme):
        path = tmp_path / (name + ".svg")
        owner.copy().theme(theme).svg(path, preserve_text=True)
        root = ET.parse(path).getroot()
        words = {"".join(node.itertext()): (float(node.get("x")), float(node.get("y")))
                 for node in root.iter(f"{SVG}text")}
        gradients = [tuple(float(g.get(key)) for key in ("x1", "y1", "x2", "y2"))
                     for g in root.iter(f"{SVG}linearGradient")]
        clips = [tuple(float(rect.get(key)) for key in ("x", "y", "width", "height"))
                 for clip in root.iter(f"{SVG}clipPath") for rect in clip.iter(f"{SVG}rect")]
        return words, gradients, clips

    def theme(row, column):
        return base.copy_with(legend=base.legend.copy_with(
            spacing=base.legend.spacing.copy_with(
                entry_gap=GridGap(row=Length.px(row), column=Length.px(column))),
            # Make the close endpoint/center pair determine the scale length.
            gradient_lengths=base.legend.gradient_lengths.copy_with(
                preferred=RelativeSpacing.ratio(40, 11)),
        ))

    figures = {
        "vertical": heat().size(900, 720),
        "horizontal": Canvas.grid(1, 2).panel(0, 0, heat()).panel(0, 1, heat())
        .legend_policy("shared").size(620, 550),
    }
    for name, owner in figures.items():
        zero, (zero_scale,), _ = read(owner, name + "-zero", theme(0, 19))
        two, (two_scale,), _ = read(owner, name + "-two", theme(2, 19))
        narrow, (narrow_scale,), _ = read(owner, name + "-narrow-column", theme(2, 2))
        assert two_scale == narrow_scale
        for label in ("v=-1.00", "v=0.00", "v=9.00", "Missing", "Explanation probe"):
            assert two[label] == narrow[label]

        axis = 0 if name == "horizontal" else 1
        perpendicular = 1 - axis
        assert two_scale[perpendicular] == two_scale[perpendicular + 2]
        # Increasing the required endpoint/center gap by 2 grows the scale by
        # 20 (center fraction 0.1) in both actual placements.
        length = lambda scale: abs(scale[axis] - scale[axis + 2])
        assert length(two_scale) - length(zero_scale) == pytest.approx(20, abs=2/1024)
        distance = lambda labels: abs(labels["v=-1.00"][axis] - labels["v=0.00"][axis])
        assert distance(two) - distance(zero) == pytest.approx(2, abs=2/1024)
        explanation_gap = lambda labels: labels["Explanation probe"][1] - labels["Missing"][1]
        assert explanation_gap(two) - explanation_gap(zero) == pytest.approx(2, abs=2/1024)
        if name == "horizontal":
            assert ((two["v=0.00"][1] - two_scale[1])
                    - (zero["v=0.00"][1] - zero_scale[1])) == pytest.approx(2, abs=2/1024)

    discrete = scatter(x=[.1, .2, .3], y=[.1, .2, .3], hue=["aa", "bb", "cc"]).size(900, 620)
    discrete.legend("visible", position="outside_top_left")
    narrow, _, _ = read(discrete, "discrete-narrow", theme(2, 2))
    wide, _, _ = read(discrete, "discrete-wide", theme(2, 19))
    for index, label in enumerate(("Aa", "Bb", "Cc")):
        assert wide[label][0] - narrow[label][0] == pytest.approx(index * 17, abs=1/1024)

    larger_ticks = base.copy_with(typography=base.typography.copy_with(
        axes=base.typography.axes.copy_with(
            tick_label=base.typography.axes.tick_label.copy_with(font_size=24),
        ),
    ))
    matrix = lp.matrix(variables=[[0., 1.], [1., 3.], [2., 2.], [3., 4.]]).size(1000, 800)
    _, _, default = read(matrix, "matrix-default-edge", larger_ticks)
    _, _, zero = read(matrix, "matrix-zero-edge", larger_ticks.copy_with(
        composition=larger_ticks.composition.copy_with(panel_edge_clearance=Insets()),
    ))
    assert default[0][0] - zero[0][0] == 6
    assert default[0][1] - zero[0][1] == 6
    assert (zero[-1][0] + zero[-1][2]) - (default[-1][0] + default[-1][2]) == 6
    assert (zero[-1][1] + zero[-1][3]) - (default[-1][1] + default[-1][3]) == 6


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
        return labels, points, panels, list(root.iter(f"{SVG}linearGradient"))

    labels = Labels(mode="raw", aliases=[("cohort", "Cohort"), ("a", "same"), ("b", "same")])
    for carrier in (pd.DataFrame, pl.DataFrame):
        first = scatter(pd.DataFrame({"x": [0., 1.], "y": [1., 2.], "cohort": ["a", "b"]}),
                        x="x", y="y", hue="cohort").labels(labels)
        second = scatter(carrier({"x": [0., 1.], "y": [2., 3.], "cohort": ["b", "a"]}),
                         x="x", y="y", hue="cohort").labels(labels)
        words, colors, panels, _ = shared(carrier.__module__, first, second)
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
        words, colors, panels, _ = shared(f"wide-{index}", first, second)
        assert words == ["Variable", str(first_key), str(second_key)]
        assert len(colors) == 2 and len(set(colors)) == 2
        for slot, panel in enumerate(panels):
            # The lower-valued series is first in the first input and second
            # in the other key order. Compare actual point paints by projection.
            ordered = sorted(panel, key=lambda node: -float(node.get("cy")))
            assert [node.get("fill") for node in ordered] == [
                color for color in (colors if slot == 0 else colors[::-1]) for _ in range(2)
            ]

    # An invisible guide contributor still contributes its used palette domain.
    def hidden_scatter(hue):
        return scatter(pd.DataFrame({"x": [0., 1.], "y": [1., 2.], "cohort": [hue, hue]}),
                       x="x", y="y", hue="cohort").labels(labels)

    words, colors, panels, _ = shared(
        "hidden", hidden_scatter("a").legend("hidden"), hidden_scatter("b")
    )
    assert words == ["Cohort", "same"]
    assert len(colors) == 1
    assert {node.get("fill") for node in panels[1]} == set(colors)
    assert {node.get("fill") for node in panels[0]}.isdisjoint(colors)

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

    one = mapped_line(["first", "second"])
    one.size(900, 500).svg(tmp_path / "exact-single.svg", preserve_text=True)
    words, colors, panels, _ = shared("exact-shared", one, mapped_line(["second", "first"]))
    assert words == ["Variable", "first", "second"]
    assert colors == ["#123456", "#AABBCC"]
    assert all({node.get("fill") for node in panel} == set(colors) for panel in panels)

    def color_plot(start):
        return lp.beeswarm(pd.DataFrame({"category": ["A", "A"],
                                        "value": [1., 2.], "color": [start, start + 1]}),
                           category="category", value="value", color="color")

    words, _, _, gradients = shared("continuous", color_plot(0.), color_plot(2.))
    assert words == ["color", "0", "3"]
    assert len(gradients) == 1

    def alpha_plot():
        return scatter(pd.DataFrame({"x": [0., 1.], "y": [1., 2.], "quality": [0., 1.]}),
                       x="x", y="y").point_alpha("quality", linear=((0., 1.), (.5, .5)))

    words, colors, _, _ = shared("alpha", alpha_plot(), alpha_plot())
    assert words == ["quality (observation point alpha)", "0", "0.25", "0.5", "0.75", "1"]
    assert len(colors) == 5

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
