"""Python-specific free-panel callback lifetimes, reentrancy and dispatch."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, DataError, NumericFormat, Text, scatter
from lichtung_plot.coordinates import Axis, AxisScale, GridLines, TickGeneration
from lichtung_plot.guides import LegendGroup
from lichtung_plot.layout import LayoutRect
from lichtung_plot.scales import ColorDomain, ContinuousColorScale


def test_free_panel_roots_keep_active_projection_and_release_grid_legend_on_freeze():
    def pair():
        def fwd(value):
            return value * value if value >= 0 else -(value * value)

        def inv(value):
            return value ** 0.5 if value >= 0 else -((-value) ** 0.5)

        return AxisScale.function(fwd, inv), weakref.ref(fwd)

    projection, projection_ref = pair()

    def locate(_):
        return [0.0, 5.0, 10.0]

    def grid_format(ctx):
        return ctx.format_builtin()

    def legend_labels(ctx):
        return ctx.format_builtin()

    locate_ref = weakref.ref(locate)
    grid_format_ref = weakref.ref(grid_format)
    legend_ref = weakref.ref(legend_labels)
    axis = Axis.bottom(
        window=(0, 10), major=TickGeneration.function(locate),
        format=NumericFormat.value_function(grid_format),
    )
    group = LegendGroup.colorbar(
        ContinuousColorScale.sequential(domain=ColorDomain(0, 1)),
        format=NumericFormat.set_function(legend_labels),
    )
    plot = (
        scatter(x=[0.0, 10.0], y=[0.0, 1.0]).size(400, 300)
        .x_limits(0.0, 10.0).y_limits(0.0, 1.0)
        .x_scale(projection)
        .component(GridLines.major(axis))
        .legend_content(append=group)
    )
    page = Canvas.free().size(600, 400).panel(
        plot, rect=LayoutRect.fraction(0.1, 0.1, 0.8, 0.8), name="hero",
    )
    copied = page.copy()
    del plot, axis, group, projection, locate, grid_format, legend_labels
    gc.collect()
    assert projection_ref() is not None
    assert locate_ref() is not None and grid_format_ref() is not None and legend_ref() is not None
    out = page.render()
    del page, copied
    gc.collect()
    assert projection_ref() is not None
    assert locate_ref() is None and grid_format_ref() is None and legend_ref() is None
    del out
    gc.collect()
    assert projection_ref() is None


def test_free_panel_roots_survive_grid_overwrite_and_reentrant_edit_is_atomic():
    calls = []

    def locate(ctx):
        calls.append(ctx.owner.canvas_cell)
        return [0.0, 5.0, 10.0]

    locate_ref = weakref.ref(locate)
    axis = Axis.bottom(window=(0, 10), major=TickGeneration.function(locate))
    free_plot = (
        scatter(x=[0.0, 10.0], y=[0.0, 1.0]).size(400, 300)
        .x_limits(0.0, 10.0).y_limits(0.0, 1.0)
        .component(GridLines.major(axis))
    )
    page = (
        Canvas.grid(1, 1).size(600, 400)
        .panel(0, 0, scatter(x=[0.0, 1.0], y=[0.0, 1.0]))
        .panel(free_plot, rect=LayoutRect.fraction(0.5, 0.5, 0.4, 0.4), name="free")
    )
    del free_plot, axis, locate
    gc.collect()
    assert locate_ref() is not None
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert locate_ref() is not None
    calls.clear()
    page.render()
    assert calls
    del page
    gc.collect()
    assert locate_ref() is None

    canvas = Canvas.free()
    inner = LayoutRect.pixels(20.0, 30.0, 100.0, 80.0)
    canvas.panel(Text("seed"), rect=LayoutRect.fraction(0.0, 0.0, 0.5, 0.5), name="hero")

    class Reentrant:
        def __float__(self):
            canvas.set_rect("hero", inner)
            return 0.1

    with pytest.raises(RuntimeError, match="stale"):
        canvas.panel(Text("outer"), rect=(Reentrant(), 0.1, 0.5, 0.5), name="second")
    assert canvas.get_rect("hero") == inner
    assert [panel.name for panel in canvas.free_panels()] == ["hero"]


def test_free_panel_dispatch_keeps_bare_path_as_content_and_rejects_mixed_grid_forms(tmp_path):
    source = tmp_path / "tile.svg"
    source.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">'
        '<rect width="20" height="10" fill="red"/></svg>'
    )
    canvas = Canvas.free().size(160, 80)
    assert canvas.panel(
        str(source), rect=(0.0, 0.0, 0.5, 0.5), name="tile",
        width=60.0, height=30.0, fit="contain", position="center",
        image_rendering="auto",
    ) is canvas
    tile, = canvas.free_panels()
    assert tile.name == "tile"
    assert canvas.get_rect("tile") == LayoutRect.fraction(0.0, 0.0, 0.5, 0.5)
    source.unlink()
    canvas.render()

    with pytest.raises(DataError):
        Canvas.free().panel(0, 0, Text("forged grid"))
    with pytest.raises(TypeError):
        canvas.panel(Text("mixed"), rect=(0.0, 0.0, 1.0, 1.0), overwrite=True)


def test_free_panel_edit_methods_preserve_identity_and_dispatch(tmp_path):
    source = tmp_path / "tile.svg"
    source.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">'
        '<rect width="20" height="10" fill="red"/></svg>'
    )
    canvas = Canvas.free().size(600, 400)
    rects = {
        "a": LayoutRect.fraction(0.0, 0.0, 0.5, 0.5),
        "b": LayoutRect.fraction(0.5, 0.0, 0.5, 0.5),
        "c": LayoutRect.fraction(0.0, 0.5, 0.5, 0.5),
    }
    canvas.panel(Text("a"), rect=rects["a"], name="a")
    canvas.panel(scatter(x=[0.0, 1.0], y=[0.0, 1.0]), rect=rects["b"], name="b")
    canvas.panel(Text("c"), rect=rects["c"], name="c")
    paths = {panel.name: panel.path for panel in canvas.free_panels()}

    assert canvas.move_free_panels(
        (paths[name] for name in ("a", "c")), after=paths["b"]
    ) is canvas
    assert [panel.name for panel in canvas.free_panels()] == ["b", "a", "c"]
    assert canvas.move_free_panels("a", to="below") is canvas
    assert [panel.name for panel in canvas.free_panels()] == ["a", "b", "c"]
    assert all(
        panel.path == paths[panel.name] and panel.rect == rects[panel.name]
        for panel in canvas.free_panels()
    )

    old_ref = canvas.element_ref(panel=paths["b"])
    assert canvas.replace_free_panel(
        paths["b"], scatter(x=[0.0, 1.0], y=[1.0, 0.0])
    ) is canvas
    with pytest.raises(DataError):
        canvas.element_info(old_ref)
    assert canvas.element_info(canvas.element_ref(panel=paths["b"])) is not None
    child = Canvas.grid(1, 1).panel(0, 0, Text("nested"))
    assert canvas.replace_free_panel("c", child) is canvas
    assert canvas.replace_free_panel("a", Text("native")) is canvas
    assert canvas.replace_free_panel("a", source) is canvas
    assert all(
        panel.path == paths[panel.name] and panel.rect == rects[panel.name]
        for panel in canvas.free_panels()
    )

    with pytest.raises(DataError, match="repeats target"):
        canvas.move_free_panels([paths["a"], "a"], to="above")
    with pytest.raises(DataError, match="anchor"):
        canvas.move_free_panels(["a", "b"], before="b")
    with pytest.raises(TypeError):
        canvas.move_free_panels("a", before=["b"])
    with pytest.raises(ValueError):
        canvas.move_free_panels("a", to="node")
    with pytest.raises(TypeError):
        canvas.replace_free_panel("a", object())
    assert [panel.name for panel in canvas.free_panels()] == ["a", "b", "c"]
    assert canvas.remove_free_panels("b") is canvas
    assert [panel.name for panel in canvas.free_panels()] == ["a", "c"]
    with pytest.raises(DataError):
        canvas.remove_free_panels(paths["b"])
    assert [panel.name for panel in canvas.free_panels()] == ["a", "c"]


def test_free_panel_edit_iterables_preserve_exceptions_and_inner_edits():
    canvas = Canvas.free().size(600, 400)
    canvas.panel(Text("a"), rect=(0.0, 0.0, 0.5, 0.5), name="a")
    canvas.panel(Text("b"), rect=(0.5, 0.0, 0.5, 0.5), name="b")

    first = LayoutRect.pixels(10.0, 20.0, 120.0, 80.0)

    class FailingLength:
        def __len__(self):
            canvas.set_rect("a", first)
            raise LookupError("length failed")

        def __iter__(self):
            return iter(["b"])

    with pytest.raises(LookupError, match="length failed"):
        canvas.move_free_panels(FailingLength(), to="above")
    assert canvas.get_rect("a") == first
    assert [panel.name for panel in canvas.free_panels()] == ["a", "b"]

    second = LayoutRect.pixels(20.0, 30.0, 100.0, 70.0)

    class ReentrantTargets:
        def __len__(self):
            return 1

        def __iter__(self):
            canvas.set_rect("a", second)
            yield "b"

    with pytest.raises(RuntimeError, match="stale"):
        canvas.remove_free_panels(ReentrantTargets())
    assert canvas.get_rect("a") == second
    assert [panel.name for panel in canvas.free_panels()] == ["a", "b"]

    third = LayoutRect.pixels(30.0, 40.0, 90.0, 60.0)

    class FailingIteration:
        def __iter__(self):
            canvas.set_rect("a", third)
            yield "b"
            raise ValueError("iteration failed")

    with pytest.raises(ValueError, match="iteration failed"):
        canvas.move_free_panels(FailingIteration(), to="above")
    assert canvas.get_rect("a") == third
    assert [panel.name for panel in canvas.free_panels()] == ["a", "b"]


def test_free_panel_replace_retires_and_rebinds_canonical_callback_roots():
    def callback_plot():
        def locate(_):
            return [0.0, 5.0, 10.0]

        ref = weakref.ref(locate)
        axis = Axis.bottom(window=(0, 10), major=TickGeneration.function(locate))
        plot = (
            scatter(x=[0.0, 10.0], y=[0.0, 1.0]).size(300, 200)
            .x_limits(0.0, 10.0).y_limits(0.0, 1.0)
            .component(GridLines.major(axis))
        )
        return plot, ref

    keep, keep_ref = callback_plot()
    remove, remove_ref = callback_plot()
    replace, replace_ref = callback_plot()
    canvas = Canvas.free().size(1200, 800)
    canvas.panel(keep, rect=(0.0, 0.0, 0.5, 0.5), name="keep")
    canvas.panel(remove, rect=(0.5, 0.0, 0.5, 0.5), name="remove")
    canvas.panel(replace, rect=(0.0, 0.5, 0.5, 0.5), name="replace")
    snapshot = canvas.copy()
    del keep, remove, replace
    gc.collect()
    assert all(ref() is not None for ref in (keep_ref, remove_ref, replace_ref))

    replacement, replacement_ref = callback_plot()
    assert canvas.replace_free_panel("replace", replacement) is canvas
    del replacement
    gc.collect()
    assert all(
        ref() is not None
        for ref in (keep_ref, remove_ref, replace_ref, replacement_ref)
    )
    del snapshot
    gc.collect()
    assert keep_ref() is not None and remove_ref() is not None
    assert replacement_ref() is not None
    assert replace_ref() is None
    assert canvas.remove_free_panels("replace") is canvas
    gc.collect()
    assert keep_ref() is not None and remove_ref() is not None
    assert replacement_ref() is None
    assert canvas.remove_free_panels("remove") is canvas
    gc.collect()
    assert keep_ref() is not None
    assert remove_ref() is None
    del canvas
    gc.collect()
    assert keep_ref() is None


def test_free_panel_remove_finalizer_runs_after_owner_borrow_release():
    canvas = Canvas.free().size(600, 400)
    canvas.panel(Text("keep"), rect=(0.0, 0.0, 0.5, 0.5), name="keep")
    events = []
    canvas_ref = weakref.ref(canvas)

    class Finalizer:
        def __call__(self, ctx):
            return ctx.format_builtin()

        def __del__(self):
            target = canvas_ref()
            if target is not None:
                target.set_rect("keep", LayoutRect.pixels(10.0, 20.0, 120.0, 80.0))
                events.append("resized")

    callback = Finalizer()
    axis = Axis.bottom(window=(0, 10), major=TickGeneration.function(callback))
    plot = (
        scatter(x=[0.0, 10.0], y=[0.0, 1.0])
        .x_limits(0.0, 10.0).y_limits(0.0, 1.0)
        .component(GridLines.major(axis))
    )
    canvas.panel(plot, rect=(0.5, 0.0, 0.5, 0.5), name="callback")
    del callback, axis, plot
    gc.collect()
    assert events == []
    assert canvas.remove_free_panels("callback") is canvas
    gc.collect()
    assert events == ["resized"]
    assert canvas.get_rect("keep") == LayoutRect.pixels(10.0, 20.0, 120.0, 80.0)
