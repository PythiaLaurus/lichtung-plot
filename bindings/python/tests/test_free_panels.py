"""Python-specific free-panel callback lifetimes, reentrancy and dispatch."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, DataError, Element, Layer, NumericFormat, Text, scatter
from lichtung_plot.composition import Placement
from lichtung_plot.coordinates import (
    Axis, AxisRef, AxisScale, GridLines, SecondaryAxis, TickGeneration, Transform2D,
)
from lichtung_plot.guides import LegendGroup
from lichtung_plot.layout import LayoutRect, PanelPath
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


def test_free_placement_content_replacement_tracks_active_external_supplier_roots():
    top = AxisRef.secondary("top", 0)

    def make():
        def primary(value):
            return value

        def selected(value):
            return value * value

        source = (
            scatter(x=[1.0, 2.0], y=[2.0, 4.0]).x_limits(1.0, 10.0)
            .x_scale(AxisScale.function(primary, lambda value: value))
            .secondary_axis(SecondaryAxis.independent(
                "top", limits=(1.0, 10.0),
                scale=AxisScale.function(selected, lambda value: value ** 0.5),
            ))
        ).render()
        placement = Placement(
            Layer([Element.point()], x=[3.0], y=[3.0]),
            box=(20.0, 20.0, 300.0, 200.0),
            projection_from=(source, PanelPath.root()), fit="fill",
        )
        return placement, weakref.ref(primary), weakref.ref(selected)

    placement, primary_ref, selected_ref = make()
    page = (
        Canvas.grid(1, 1).size(830, 520)
        .panel(0, 0, Text("keep"))
        .panel(placement, name="marks")
    )
    del placement
    gc.collect()
    assert primary_ref() is not None and selected_ref() is None
    # A nested declaration edit must consult the supplier retained for
    # this occurrence, even when neither Layer has callbacks of its own.
    nested = Canvas.grid(1, 1).size(960, 640).panel(0, 0, page)
    root = nested.element_ref(panel=PanelPath.root().panel(0, 0).panel("marks"))
    with pytest.raises(DataError, match="complete Placement"):
        nested.replace_element(root, Layer([Element.point()], x=[3.0], y=[3.0], x_axis=top))
    assert nested.element_ref(panel=root.panel) == root
    nested.replace_element(root, Layer([Element.point()], x=[4.0], y=[3.0]))
    assert nested.render().encode("svg")
    del nested
    path, = (panel.path for panel in page.free_panels())
    item = Element.text("test-point").at((3.0, 3.0), transform=Transform2D.data())
    assert page.replace_free_panel(path, item) is page
    gc.collect()
    assert primary_ref() is not None and selected_ref() is None
    assert b"test-point" in page.render().encode("svg", preserve_text=True)
    prior = page.render().encode("svg")
    with pytest.raises(DataError, match="complete Placement"):
        page.replace_free_panel(path, Layer([Element.point()], x=[3.0], y=[3.0], x_axis=top))
    assert page.render().encode("svg") == prior
    assert page.remove_free_panels(path) is page
    gc.collect()
    assert primary_ref() is None and selected_ref() is None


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

    canvas.panel(Text("at"), at=(12.0, 8.0), anchor="center", name="at")
    canvas.panel(Text("boxed"), box=(20.0, 16.0, 80.0, 40.0), name="boxed")
    assert canvas.panel(Placement(Text("placed"), at=(4.0, 4.0)), name="placed") is canvas
    names = {panel.name: panel for panel in canvas.free_panels()}
    assert set(names) >= {"at", "boxed", "placed"}
    assert all(names[name].rect is None for name in ("at", "boxed", "placed"))
    assert canvas.replace_free_panel("placed", Placement(Text("next"), box=(8.0, 8.0, 40.0, 24.0))) is canvas
    replaced = {panel.name: panel for panel in canvas.free_panels()}["placed"]
    assert replaced.path == names["placed"].path
    for conflict in (
        lambda: canvas.panel(Text("both"), at=(0.0, 0.0), box=(0.0, 0.0, 1.0, 1.0)),
        lambda: canvas.panel(Placement(Text("x"), at=(0.0, 0.0)), at=(1.0, 1.0)),
        lambda: canvas.panel(Placement(Text("x"), at=(0.0, 0.0)), fit="contain"),
    ):
        with pytest.raises(TypeError):
            conflict()


def test_free_panel_remove_finalizer_runs_after_owner_borrow_release():
    canvas = Canvas.free().size(600, 400)
    canvas.panel(Text("keep"), rect=(0.0, 0.0, 0.5, 0.5), name="keep")
    events = []
    canvas_ref = weakref.ref(canvas)

    class Finalizer:
        def __call__(self, _):
            return [0.0, 1.0]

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


def test_free_panel_target_iteration_preserves_errors_and_inner_edits():
    canvas = Canvas.free().size(600, 400)
    canvas.panel(Text("a"), rect=(0.0, 0.0, 0.5, 0.5), name="a")
    canvas.panel(Text("b"), rect=(0.5, 0.0, 0.5, 0.5), name="b")
    first = LayoutRect.pixels(10.0, 20.0, 120.0, 80.0)

    class Mask(type):
        @property
        def __mro__(cls):
            return (object,)

        @property
        def __dict__(cls):
            return {}

        def __getattribute__(cls, name):
            if name == "__len__":
                raise AttributeError("masked")
            return super().__getattribute__(name)

    class FailingLength(metaclass=Mask):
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

    class Reentrant:
        def __iter__(self):
            canvas.set_rect("a", second)
            yield "b"

    with pytest.raises(RuntimeError, match="stale"):
        canvas.remove_free_panels(Reentrant())
    assert canvas.get_rect("a") == second
    assert [panel.name for panel in canvas.free_panels()] == ["a", "b"]
