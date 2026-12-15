"""Python free-panel declarations, LayoutRect values and callback-root lifetimes."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, DataError, NumericFormat, Text, scatter
from lichtung_plot.coordinates import Axis, AxisScale, GridLines, TickGeneration
from lichtung_plot.guides import LegendGroup
from lichtung_plot.layout import FreePanel, LayoutRect, PanelPath, Rect, RectRef
from lichtung_plot.scales import ColorDomain, ContinuousColorScale


def test_free_panels_layout_rect_identity_and_frozen_rects(tmp_path):
    fraction = LayoutRect.fraction(0.0, 0.0, 0.5, 1.0)
    pixels = LayoutRect.pixels(20.0, 20.0, 180.0, 120.0)
    assert isinstance(fraction, LayoutRect) and isinstance(pixels, LayoutRect)
    assert (fraction.left, fraction.top, fraction.width, fraction.height) == (0.0, 0.0, 0.5, 1.0)
    assert fraction.is_fraction and not fraction.is_pixels
    assert pixels.is_pixels and not pixels.is_fraction
    assert LayoutRect.fraction(0.0, 0.0, 0.5, 1.0) == fraction
    assert pixels == LayoutRect.pixels(20.0, 20.0, 180.0, 120.0)
    assert fraction != pixels

    canvas = Canvas.free().size(600, 400)
    assert canvas.slots() == ()
    assert canvas.panel(Text("body"), rect=fraction, name="hero") is canvas
    assert canvas.panel(Text("unnamed"), rect=pixels) is canvas
    panels = canvas.free_panels()
    assert isinstance(panels, tuple) and len(panels) == 2
    hero, unnamed = panels
    assert isinstance(hero, FreePanel) and isinstance(unnamed, FreePanel)
    assert (hero.name, hero.rect) == ("hero", fraction)
    assert unnamed.name is None and unnamed.rect == pixels
    assert isinstance(hero.path, PanelPath) and not hero.path.is_root()
    assert hero.path != unnamed.path
    assert hero.path != PanelPath.root().panel(0, 0)
    assert canvas.get_rect(hero.path) == fraction
    assert canvas.get_rect("hero") == fraction
    assert canvas.get_rect(PanelPath.root().panel("hero")) == fraction
    assert canvas.get_rect(unnamed.path) == pixels
    assert canvas.get_rect("missing") is None
    assert canvas.get_rect(PanelPath.root().panel(0, 0)) is None

    moved = LayoutRect.pixels(5.0, 5.0, 190.0, 140.0)
    assert canvas.set_rect("hero", moved) is canvas
    assert canvas.get_rect(hero.path) == moved
    assert hero.rect == fraction
    assert [panel.path for panel in canvas.free_panels()] == [hero.path, unnamed.path]
    assert canvas.free_panels()[0].rect == moved

    copied = canvas.copy()
    assert copied.free_panels() == canvas.free_panels()
    copied.set_rect(hero.path, fraction)
    assert copied.get_rect(hero.path) == fraction
    assert canvas.get_rect(hero.path) == moved

    out = canvas.render()
    report = out.layout_report()
    assert report.grid_cells == ()
    declared = report.rect(RectRef.panel(hero.path))
    assert isinstance(declared, Rect) and not isinstance(declared, LayoutRect)
    assert declared == report.rect(RectRef.panel("hero"))

    split = Canvas.split(x_cuts=[0.5]).panel(0, 0, Text("grid")).panel(
        Text("free"), rect=fraction, name="free",
    )
    assert len(split.free_panels()) == 1 and split.free_panels()[0].name == "free"
    with pytest.raises(DataError):
        Canvas.free().panel(0, 0, Text("forged grid"))
    with pytest.raises(DataError):
        Canvas.free().name_panel(0, 0, "forged grid")

    source = tmp_path / "tile.svg"
    source.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">'
        '<rect width="20" height="10" fill="red"/></svg>'
    )
    image_canvas = Canvas.free().size(160, 80)
    assert image_canvas.panel(
        str(source), rect=(0.0, 0.0, 0.5, 0.5), name="tile",
        width=60.0, height=30.0, fit="contain", position="center",
        image_rendering="auto",
    ) is image_canvas
    tile, = image_canvas.free_panels()
    assert tile.name == "tile"
    assert image_canvas.get_rect("tile") == LayoutRect.fraction(0.0, 0.0, 0.5, 0.5)
    source.unlink()
    image_canvas.render()


def test_free_panel_rejects_invalid_inputs_and_mixed_keywords():
    with pytest.raises(TypeError):
        Canvas.free().panel(Text("x"), rect=[0.0, 0.0, 1.0, 1.0])
    with pytest.raises(TypeError):
        Canvas.free().panel(Text("x"), rect=(0.0, 0.0, 1.0))
    with pytest.raises(TypeError, match="[Bb]oolean"):
        LayoutRect.fraction(True, 0.0, 1.0, 1.0)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        Canvas.free().panel(Text("x"), rect=(True, 0.0, 1.0, 1.0))
    for build in (
        lambda: LayoutRect.fraction(float("nan"), 0.0, 1.0, 1.0),
        lambda: LayoutRect.fraction(0.0, 0.0, 0.0, 1.0),
        lambda: LayoutRect.fraction(0.6, 0.0, 0.5, 1.0),
        lambda: LayoutRect.pixels(-1.0, 0.0, 1.0, 1.0),
        lambda: LayoutRect.pixels(0.0, 0.0, float("inf"), 1.0),
    ):
        with pytest.raises(DataError):
            build()

    rect = LayoutRect.fraction(0.0, 0.0, 1.0, 1.0)
    canvas = Canvas.free()
    with pytest.raises(TypeError):
        canvas.panel(Text("x"), rect=rect, overwrite=True)
    with pytest.raises(TypeError):
        canvas.panel(Text("x"), rect=rect, row_span=1)
    with pytest.raises(TypeError):
        canvas.panel(Text("x"), rect=rect, title="title", body="body")
    with pytest.raises(TypeError):
        canvas.panel(Text("x"), rect=rect, width=10.0)
    with pytest.raises(TypeError):
        canvas.panel("name", Text("x"), rect=rect)
    with pytest.raises(TypeError):
        canvas.panel(Text("x"), rect=rect, name=True)
    with pytest.raises(DataError):
        canvas.panel(Text("x"), rect=rect, name="")
    canvas.panel(Text("x"), rect=rect, name="hero")
    with pytest.raises(DataError):
        canvas.panel(Text("y"), rect=rect, name="hero")
    assert len(canvas.free_panels()) == 1
    with pytest.raises((KeyError, DataError)):
        canvas.set_rect("missing", rect)
    with pytest.raises(DataError):
        canvas.set_rect(PanelPath.root().panel(0, 0), rect)
    grid = Canvas.grid(1, 1).panel(0, 0, Text("grid")).name_panel(0, 0, "grid")
    with pytest.raises(DataError):
        grid.panel(Text("free"), rect=rect, name="grid")
    assert grid.free_panels() == ()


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


def test_free_panel_roots_survive_unrelated_grid_overwrite_and_reentrant_edit():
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
