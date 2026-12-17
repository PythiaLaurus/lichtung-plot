"""Binding-specific callback-root risk for Plot component readback."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, Color, DataError, Element, Layer, NumericFormat, Text, scatter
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
    named = rail(selected_callback).name("selected")
    assert named.get_name == "selected"
    origin = (
        chart()
        .component(named, side="right", gap=5.0)
        .component(rail(sibling_callback), side="top", gap=9.0)
    )
    selected = origin.get_components()[0]
    root = origin.element_ref("selected")
    assert origin.element_info(root).attachment == ElementAttachment.COMPONENT
    read = origin.read_element(root)
    assert isinstance(read, Element) and read.get_name == "selected"
    assert read.name("renamed").get_name == "renamed" and read.get_name == "selected"
    del origin, named, selected_callback, sibling_callback
    gc.collect()
    assert selected_ref() is not None and sibling_ref() is None

    attached = chart().component(selected)
    attached_read = attached.read_element(attached.element_ref("selected"))
    assert isinstance(attached_read, Element) and attached_read.get_name == "selected"
    del attached_read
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
    assert selected_ref() is not None
    del read
    gc.collect()
    assert selected_ref() is None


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


def tracked_rail(name):
    callback = Tracker()
    return rail(callback).name(name), weakref.ref(callback)


def test_edited_rail_views_follow_moved_births_and_release_retired_layouts():
    first, a = tracked_rail("first")
    second, b = tracked_rail("second")
    replacement, c = tracked_rail("incoming")
    host = (chart().component(first, side="right", gap=5.)
            .component(Text("caption"), side="top")
            .component(second, side="left"))
    del first, second
    left, right = host.element_ref("first"), host.element_ref("second")
    host.move_elements(right, before=left)
    host.replace_element(left, replacement)
    del replacement
    gc.collect()
    assert a() is None and b() is not None and c() is not None
    chosen, caption, fresh = host.get_components()
    assert (chosen.side, caption.side, fresh.side, fresh.gap) == ("left", "top", "right", 5.)
    host.remove_elements(right)
    assert len(host.get_components()) == 2
    rebound = chart().component(host.get_components()[1])
    del chosen, caption, fresh, host
    gc.collect()
    assert b() is None and c() is not None
    rebound.render()
    assert "measure" in c().calls
    rebound.remove_elements(rebound.element_ref("first"))
    gc.collect()
    assert c() is None and not rebound.get_components()


def test_moved_rail_view_alone_owns_the_selected_layout():
    first, a = tracked_rail("first")
    second, b = tracked_rail("second")
    host = chart().component(first, side="top").component(second, side="right")
    host.move_elements(host.element_ref("second"), before=host.element_ref("first"))
    carried = host.get_components()[0]
    del host, first, second
    gc.collect()
    assert a() is None and b() is not None
    chart().component(carried).preflight()
    assert "measure" in b().calls


@pytest.mark.parametrize("mounted", [False, True])
def test_rail_subtree_changes_keep_only_effective_layouts_through_insets(mounted):
    first, a = tracked_rail("first")
    second, b = tracked_rail("second")
    replacement, c = tracked_rail("replacement")
    outer = Tracker()
    kept = weakref.ref(outer)
    badge = Element.group([first, second]).layout(outer).name("badge")
    root = chart().component(badge, side="right")
    host = chart().size(800, 600).inset(root, rect=(.1, .1, .8, .8))
    path = PanelPath.root().inset(0)
    if mounted:
        host = Canvas.grid(1, 1).size(900, 700).panel(0, 0, host)
        path = PanelPath.root().panel(0, 0).inset(0)
    del root, first, second, outer, badge
    group = host.element_ref(panel=path, name="badge")
    old, sibling = host.elements(parent=group)
    host.move_elements(sibling, before=old)
    host.replace_element(old, replacement)
    del replacement
    gc.collect()
    assert a() is None and b() is not None and c() is not None and kept() is not None
    host.remove_elements(sibling)
    gc.collect()
    assert b() is None
    host.render()
    assert "measure" in c().calls and "measure" in kept().calls
    selected = host.read_element(host.element_ref(parent=group))
    host.remove_elements(group)
    gc.collect()
    assert kept() is None and c() is not None
    chart().component(selected, side="left").render()
    del selected
    gc.collect()
    assert c() is None


def test_rail_replacement_on_one_mount_preserves_sibling_and_projection():
    def forward(value):
        return value

    projection = weakref.ref(forward)
    original, a = tracked_rail("a")
    sibling, b = tracked_rail("b")
    incoming, c = tracked_rail("c")
    plot = (chart().x_scale(AxisScale.function(forward, lambda x: x))
            .component(original, side="top").component(sibling, side="right"))
    child = Canvas.grid(1, 1).panel(0, 0, plot)
    page = Canvas.grid(1, 2).size(1400, 600).panel(0, 0, child).panel(0, 1, child)
    del forward, plot, child, original, sibling
    left, right = (PanelPath.root().panel(0, i).panel(0, 0) for i in range(2))
    page.replace_element(page.element_ref(panel=left, name="a"), incoming)
    del incoming
    gc.collect()
    assert a() and b() and c() and projection()
    page.move_elements(page.element_ref(panel=left, name="b"),
                       before=page.element_ref(panel=left, name="a"))
    page.remove_elements([page.element_ref(panel=right, name="a"),
                          page.element_ref(panel=left, name="b")])
    gc.collect()
    assert a() is None and b() and c() and projection()
    frozen = page.render()
    assert "measure" in c().calls and "measure" in b().calls
    del page
    gc.collect()
    assert c() is b() is None and projection()
    del frozen
    gc.collect()
    assert projection() is None


@pytest.mark.parametrize("canvas", [False, True])
@pytest.mark.parametrize("operation", ["move", "remove"])
def test_structural_batch_reentry_keeps_inner_edit_and_original_exception(canvas, operation):
    first, a = tracked_rail("a")
    second, b = tracked_rail("b")
    host = chart().component(first, side="top").component(second, side="right")
    if canvas:
        host = Canvas.grid(1, 1).panel(0, 0, host)
    del first, second
    left, right = host.element_ref("a"), host.element_ref("b")

    def submit(batch):
        if operation == "move":
            host.move_elements(batch, after=right)
        else:
            host.remove_elements(batch)

    def targets(error=None):
        host.edit_elements(right, visible=False)
        yield left
        if error is not None:
            raise error

    with pytest.raises(RuntimeError, match="stale"):
        submit(targets())
    assert host.element_info(left).order == 0 and not host.element_info(right).visible
    error = LookupError("stop iteration here")
    with pytest.raises(LookupError) as caught:
        submit(targets(error))
    assert caught.value is error
    assert host.element_info(left).order == 0 and not host.element_info(right).visible
    gc.collect()
    assert a() and b()


def test_rail_finalizer_reenters_after_commit_and_cycles_are_collectible():
    seen = []
    host = chart()
    old, old_ref = tracked_rail("old")
    host.component(old, side="left")
    del old

    def observe(_):
        seen.append(len(host.get_components()))
        host.component(Text("new"), side="top")

    observer = weakref.ref(old_ref(), observe)
    host.remove_elements(host.element_ref("old"))
    gc.collect()
    assert observer() is None and seen == [0] and len(host.get_components()) == 1
    cyclic, ref = tracked_rail("cycle")
    host.component(Element.text("target").name("target"), side="right")
    host.replace_element(host.element_ref("target"), cyclic)
    ref().owner = host
    del cyclic, host
    gc.collect()
    assert ref() is None


def test_rail_subtree_view_and_axis_survive_mixed_compaction_and_reattach():
    first, a = tracked_rail("first")
    shared, b = tracked_rail("shared")
    replacement, c = tracked_rail("replacement")
    outer = Element.group([first, shared, shared]).layout(BadgeLayout()).name("outer")

    def locate(_ctx):
        return [0., 5., 10.]

    locator = weakref.ref(locate)
    axis = Axis.top(window=(0., 10.), major=TickGeneration.function(locate))
    host = (chart().component(Element.text("zero").name("zero"), side="bottom")
            .component(axis).component(outer, side="right"))
    del first, shared, outer, axis, locate
    root = host.element_ref("outer")
    old, one, two = host.elements(parent=root)
    host.replace_element(old, replacement)
    del replacement
    host.remove_elements([host.element_ref("zero"), one])
    gc.collect()
    assert a() is None and b() and c() and locator()
    assert host.element_info(two).order == 1
    guide, selected = host.copy().get_components()
    del host
    rebound = chart().component(guide).component(selected)
    del guide, selected
    gc.collect()
    rebound.render()
    assert locator() and "measure" in b().calls and "measure" in c().calls
    rebound.remove_elements(rebound.element_ref("outer"))
    gc.collect()
    assert b() is c() is None and locator()
    del rebound
    gc.collect()
    assert locator() is None


def test_callback_free_inset_accepts_its_first_layout_after_copy():
    inset = chart().component(Element.text("before").name("slot"), side="top")
    host = chart().size(850, 600).inset(inset, rect=(.1, .1, .8, .8)).copy()
    panel = PanelPath.root().inset(0)
    replacement, callback = tracked_rail("replacement")
    host.replace_element(host.element_ref(panel=panel, name="slot"), replacement)
    page = Canvas.grid(1, 1).size(1000, 720).panel(0, 0, host)
    del host, replacement
    gc.collect()
    page.render()
    assert "measure" in callback().calls
    page.remove_elements(page.element_ref(panel=PanelPath.root().panel(0, 0).inset(0), name="slot"))
    gc.collect()
    assert callback() is None
