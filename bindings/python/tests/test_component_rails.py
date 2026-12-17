"""Binding-specific callback-root risk for Plot component readback."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, Color, Element, NumericFormat, scatter
from lichtung_plot.composition import ImageAsset
from lichtung_plot.coordinates import AxisScale
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import BadgeLayout, PanelPath, PlacePoint
from lichtung_plot.scales import AlphaMapping


class Tracker:
    def __init__(self):
        self.calls = []

    def intrinsic(self, context):
        self.calls.append("intrinsic")
        return BadgeLayout().intrinsic(context)

    def measure(self, context, constraints):
        self.calls.append("measure")
        return BadgeLayout().measure(context, constraints)


def rail(callback):
    return Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(callback)


def chart():
    return scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(400, 300)


def test_readback_keeps_only_selected_rail_callback_across_reattach_and_gc() -> None:
    selected_callback, sibling_callback = Tracker(), Tracker()
    selected_ref, sibling_ref = weakref.ref(selected_callback), weakref.ref(sibling_callback)
    origin = (
        chart()
        .component(rail(selected_callback), side="right", gap=5.0)
        .component(rail(sibling_callback), side="top", gap=9.0)
    )
    selected = origin.get_components()[0]
    del origin, selected_callback, sibling_callback
    gc.collect()
    assert selected_ref() is not None and sibling_ref() is None

    attached = chart().component(selected)
    side_only = chart().component(selected, side="left")
    gap_only = chart().component(selected, gap=8.0)
    chosen, moved, spaced = (item.get_components()[0] for item in (attached, side_only, gap_only))
    assert (chosen.side, chosen.gap) == ("right", 5.0)
    assert (moved.side, moved.gap) == ("left", 5.0)
    assert (spaced.side, spaced.gap) == ("right", 8.0)
    del selected, side_only, gap_only, chosen, moved, spaced
    gc.collect()
    assert selected_ref() is not None

    attached.preflight()
    assert "measure" in selected_ref().calls
    del attached
    gc.collect()
    assert selected_ref() is None


def test_multigroup_legend_roots_follow_selected_group_and_build_once() -> None:
    events = []

    def build() -> Element:
        events.append("build")
        return Element.rect(0.0, 0.0, 12.0, 8.0)

    def format_alpha(ctx):
        events.append("format")
        return ctx.format_builtin()

    legend = Legend.groups([
        LegendGroup.entries([
            LegendEntry("key", LegendSymbol.build(build, key_size=(12.0, 8.0))),
        ]),
        LegendGroup.alpha(
            AlphaMapping.linear((0.0, 1.0), (0.0, 1.0)),
            LegendSymbol.fill(Color(16, 32, 48)),
            examples=[0.0, 1.0],
            format=NumericFormat.set_function(format_alpha),
        ),
    ])
    build_ref, format_ref = weakref.ref(build), weakref.ref(format_alpha)
    views = chart().component(legend, side="right", gap=5.0).copy().get_components()
    del legend, build, format_alpha
    gc.collect()
    assert build_ref() is not None and format_ref() is not None

    selected = views[0].get_legend().source[0]
    del views
    gc.collect()
    assert build_ref() is not None and format_ref() is None and events == []

    attached = chart().component(selected, side="left")
    del selected
    gc.collect()
    assert build_ref() is not None
    attached.render()
    assert events == ["build"]
    del attached
    gc.collect()
    assert build_ref() is None

    failure = LookupError("original build failure")

    def fail() -> Element:
        raise failure

    bad = chart().component(
        LegendGroup.entries([LegendEntry("bad", LegendSymbol.build(fail))]),
        side="left",
    )
    with pytest.raises(LookupError) as caught:
        bad.preflight()
    assert caught.value is failure


def test_fixed_composite_readback_selective_roots_and_reattach() -> None:
    calls = []

    def forward(value):
        calls.append(value)
        return value * value
    inverse = lambda value: value ** 0.5
    other = lambda value: value
    forward_ref, inverse_ref, other_ref = map(weakref.ref, (forward, inverse, other))
    source = (
        Canvas.grid(1, 1).size(220, 160).panel(
            0, 0, scatter(x=[1.0, 10.0], y=[1.0, 10.0]).x_limits(1.0, 10.0)
            .y_limits(1.0, 10.0).x_scale(AxisScale.function(forward, inverse)))
        .name_panel(0, 0, "src").render()
    )
    chip = ImageAsset.from_svg_bytes(b'<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect width="12" height="12" fill="white"/></svg>')
    composite = source.compose(chip, at=(0.0, 0.0))
    sibling = (
        Canvas.grid(1, 1).size(220, 160).panel(0, 0, scatter(x=[1.0, 10.0], y=[1.0, 10.0])
                                               .x_scale(AxisScale.function(other, lambda value: value)))
        .name_panel(0, 0, "other").render()
    )
    host = (
        scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(640, 640)
        .component(composite, side="right", gap=4.0)
        .component(sibling, side="top")
    )
    frozen_host = host.render()
    view = host.get_components()[0]
    del source, composite, sibling, host, forward, inverse, other
    gc.collect()
    assert forward_ref() is not None and inverse_ref() is not None
    assert other_ref() is None
    assert (view.side, view.gap) == ("right", 4.0)
    moved = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(view, side="left")
    moved_view = moved.get_components()[0]
    assert (moved_view.side, moved_view.gap) == ("left", 4.0)
    readback = view.get_composite()
    del view, moved, moved_view
    gc.collect()
    assert forward_ref() is not None and inverse_ref() is not None
    calls.clear()
    frozen = readback.output.compose(
        chip, at=PlacePoint.project((3.0, 3.0), panel=PanelPath.root().panel("src"))
    )
    assert calls == [3.0]
    del readback, frozen
    gc.collect()
    assert forward_ref() is None and inverse_ref() is None
    assert frozen_host.width == 640.0
