"""Binding-specific callback-root risk for Plot component readback."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, Color, DataError, Element, Layer, NumericFormat, scatter
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.coordinates import (
    Axis, AxisRef, AxisScale, SecondaryAxis, TickGeneration, Ticks,
)
from lichtung_plot.elements import ElementAttachment, LayerSlot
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

    read_a, read_b = Tracker(), Tracker()
    a_ref, b_ref = weakref.ref(read_a), weakref.ref(read_b)
    plot = (
        chart()
        .component(rail(read_a).name("a"), side="right")
        .component(rail(read_b).name("b"), side="top")
    )
    a, b = plot.element_ref("a"), plot.element_ref("b")
    assert plot.element_info(a).attachment == ElementAttachment.COMPONENT
    assert plot.element_info(b).attachment == ElementAttachment.COMPONENT
    read = plot.read_element(a)
    del plot, a, b, read_a, read_b
    gc.collect()
    assert isinstance(read, Element)
    assert a_ref() is not None and b_ref() is None
    del read
    gc.collect()
    assert a_ref() is None


def test_independent_axis_and_ticks_rails_preserve_selection_roots_and_remount() -> None:
    def traced(label):
        def locate(_ctx):
            return [0.0, 5.0, 10.0]

        def fmt(ctx):
            return label + ctx.format_builtin()

        axis = Axis.top(
            window=(0.0, 10.0), title=f"rail-{label}",
            major=TickGeneration.function(locate),
            format=NumericFormat.value_function(fmt),
        )
        return axis, weakref.ref(locate), weakref.ref(fmt)

    left, left_locate, left_fmt = traced("A")
    right, right_locate, right_fmt = traced("B")
    draft = chart().component(left).component(Ticks.major(right.show_labels(False)), gap=7.0)
    axis_view, ticks_view = draft.copy().get_components()
    assert (axis_view.side, axis_view.gap) == ("top", 0.0)
    assert (ticks_view.side, ticks_view.gap) == ("top", 7.0)
    assert axis_view.get_axis() is not None and axis_view.get_ticks() is None
    assert ticks_view.get_axis() is None and ticks_view.get_ticks().get_axis().side == "top"
    del draft, left, right, ticks_view
    gc.collect()
    assert left_locate() is not None and left_fmt() is not None
    assert right_locate() is None and right_fmt() is None
    host = chart()
    with pytest.raises(DataError):
        host.component(axis_view, side="bottom")
    assert not host.get_components()
    host.component(axis_view)
    del axis_view
    gc.collect()
    assert left_locate() is not None and left_fmt() is not None
    del host
    gc.collect()
    assert left_locate() is None and left_fmt() is None


def test_borrowed_tick_view_keeps_the_path_but_not_the_supplier() -> None:
    axis = Axis.from_panel("source", "x")
    host = chart().component(Ticks.major(axis), side="top", gap=5.0)
    with pytest.raises(DataError, match="source"):
        host.preflight()

    def locate(ctx):
        spans.append(ctx.span)
        return [0.0, 1.0]

    spans = []
    locator_ref = weakref.ref(locate)
    page = (
        Canvas.grid(1, 2).size(1100, 460)
        .panel(0, 0, chart().x_tick_generation(TickGeneration.function(locate)))
        .name_panel(0, 0, "source")
        .panel(0, 1, host)
    )
    out = page.render()
    assert spans
    view, = host.get_components()
    del page, host, locate
    gc.collect()
    assert locator_ref() is None
    spans.clear()
    out.encode("svg")
    assert not spans

    assert (view.side, view.gap) == ("top", 5.0)
    declaration = view.get_ticks().get_axis()
    assert declaration.side == "bottom"
    assert declaration.get_source() == (PanelPath.root().panel("source"), AxisRef.x())
    rebound = chart().component(view, side="bottom")
    moved, = rebound.get_components()
    assert (moved.side, moved.gap) == ("bottom", 5.0)
    with pytest.raises(DataError):
        rebound.component(view, side="right")
    assert len(rebound.get_components()) == 1


def test_floating_placement_readback_keeps_effective_supplier_roots_and_reattaches() -> None:
    def scale():
        def forward(value):
            return value * value

        def inverse(value):
            return value ** 0.5

        return AxisScale.function(forward, inverse), weakref.ref(forward), weakref.ref(inverse)

    selected, selected_fwd, selected_inv = scale()
    unused, unused_fwd, unused_inv = scale()

    def locate(_ctx):
        return [0.0, 0.5, 1.0]

    locate_ref = weakref.ref(locate)
    source = (
        chart().x_limits(1.0, 10.0).y_limits(1.0, 10.0)
        .x_scale(unused)
        .secondary_axis(SecondaryAxis.independent(
            "top", limits=(1.0, 10.0), scale=selected,
        ))
    ).render()
    layer = Layer(
        [Element.point()], x=[3.0], y=[3.0], point_color=Color(250, 13, 117),
    )
    placement = Placement(
        layer, box=(20.0, 20.0, 300.0, 200.0),
        projection_from=(source, PanelPath.root()),
        x_axis=AxisRef.secondary("top", 0), fit="fill",
    )
    host = chart().x_tick_generation(TickGeneration.function(locate)).component(placement)
    view = host.get_components()[0]
    exported = view.get_placement()
    assert isinstance(exported, Placement)
    assert view.side is None and view.gap == 0.0
    del host, placement, layer, source, selected, unused, locate
    gc.collect()
    assert locate_ref() is None
    assert selected_fwd() is not None and selected_inv() is not None
    assert unused_fwd() is None and unused_inv() is None

    rebound = chart().component(view)
    shifted = chart().component(exported)
    rebound.preflight()
    shifted.preflight()
    del view, exported, rebound, shifted
    gc.collect()
    assert selected_fwd() is None and selected_inv() is None


def test_floating_placement_failure_is_atomic_and_cycle_is_collected() -> None:
    kept_callback = Tracker()
    kept_ref = weakref.ref(kept_callback)
    host = chart().component(rail(kept_callback), side="right")
    boundary = (
        Canvas.grid(1, 1).size(600, 400).panel(0, 0, chart())
        .render().layout_report().boundaries[0]
    )
    extra = Tracker()
    extra_ref = weakref.ref(extra)
    badge = rail(extra)
    with pytest.raises(DataError, match="paint boundary"):
        host.component(badge, at=(4.0, 3.0), boundary=boundary)
    del badge, extra
    gc.collect()
    assert kept_ref() is not None and extra_ref() is None
    assert len(host.get_components()) == 1

    cyclic = Tracker()
    cyclic_ref = weakref.ref(cyclic)
    floating = chart().component(rail(cyclic), at=(2.0, 2.0))
    cyclic.plot = floating
    del floating, cyclic, host, kept_callback
    gc.collect()
    assert kept_ref() is None and cyclic_ref() is None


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
