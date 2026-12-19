"""Binding-specific callback-root risk for Plot component readback."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, Color, DataError, Element, Layer, NumericFormat, Text, heatmap, scatter
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.coordinates import (
    Axis, AxisRef, AxisScale, DataClip, GridLines, SecondaryAxis, TickGeneration, Ticks, Transform2D,
)
from lichtung_plot.elements import ElementAttachment, LayerSlot, Path2D
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import BadgeLayout, PanelPath, PlacePoint
from lichtung_plot.scales import AlphaMapping, ColorChannel, ComponentColorScale, Normalization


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
        .component(rail(sibling_callback), side="top", gap=9.0)
        .component(named, side="right", gap=5.0)
    )
    root = origin.element_ref("selected")
    origin.move_elements(root, to="below")
    selected = origin.get_components()[0]
    assert origin.element_info(root).attachment == ElementAttachment.COMPONENT
    del origin, named, selected_callback, sibling_callback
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
    read = attached.read_element(attached.element_ref("selected"))
    assert isinstance(read, Element) and read.get_name == "selected"
    assert read.name("renamed").get_name == "renamed" and read.get_name == "selected"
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
        [Element.point()], name="projected", x=[3.0], y=[3.0], point_color=Color(250, 13, 117),
    )
    placement = Placement(
        layer, box=(20.0, 20.0, 300.0, 200.0),
        projection_from=(source, PanelPath.root()),
        x_axis=AxisRef.secondary("top", 0), fit="fill",
    )
    host = (chart().x_tick_generation(TickGeneration.function(locate))
            .component(Element.text("rail").name("rail"), side="right")
            .component(Element.text("a").name("a"), at=(1., 2.))
            .component(placement)
            .component(Element.text("b").name("b"), at=(2., 3.)))
    projected = host.element_ref("projected")
    host.move_elements(host.element_ref("b"), before=host.element_ref("a"))
    host.remove_elements([host.element_ref("rail"), host.element_ref("b")])
    # Scientific and local roots now move in one floating paint order.
    order = host.element_info(projected).order
    assert order == 1
    view = host.get_components()[order]
    exported = view.get_placement()
    assert isinstance(exported, Placement)
    assert view.side is None and view.gap == 0.0
    del host, placement, layer, source, selected, unused, locate
    gc.collect()
    assert locate_ref() is None
    assert selected_fwd() is not None and selected_inv() is not None
    assert unused_fwd() is None and unused_inv() is None

    rebound = chart().component(view)
    shifted = chart().component(Element.text("leading").name("leading"), at=(1., 2.)).component(exported)
    page = Canvas.grid(1, 1).size(700, 500).panel(0, 0, shifted)
    rebound.preflight()
    del view, exported, rebound, shifted
    page.remove_elements(page.element_ref("leading"))
    gc.collect()
    assert selected_fwd() and selected_inv()
    page.preflight()
    del page
    gc.collect()
    assert selected_fwd() is None and selected_inv() is None


def tracked_mark(name, calls):
    def build(ctx):
        calls.append((name, ctx.source_rows[0]))
        return Element.point(x=ctx.x[0], y=ctx.y[0])

    return Element.custom(build=build).name(name), weakref.ref(build)


def test_scientific_float_selects_only_the_closed_subtree_on_nested_mounts() -> None:
    calls = []
    selected, keep = tracked_mark("selected", calls)
    other, sibling = tracked_mark("sibling", calls)
    neighbor, outside = tracked_mark("neighbor", calls)
    group = Element.group([selected, other]).name("group")
    layer = Layer([group], name="samples", x=[.2, .8], y=[.4, .6], source_rows=[4, 904])
    host = (chart().component(Layer([neighbor], x=[.1], y=[.2]), at=(1., 2.))
            .component(Text("gap"), side="top")
            .component(layer, box=(10., 10., 200., 160.)))
    root = host.element_ref("samples")
    assert host.element_info(root).order == 2 and root.layer_slot is None
    view = host.get_components()[2]
    del selected, other, neighbor, group, layer, host
    gc.collect()
    assert outside() is None and keep() and sibling() and not calls

    rebound = chart().component(view)
    del view
    fresh = rebound.element_ref("samples")
    assert fresh != root
    closed = rebound.read_element(rebound.element_ref(parent=fresh))
    rebound.component(closed, at=(5., 5.))
    del closed
    nested = chart().size(800, 600).inset(rebound, rect=(.1, .1, .8, .8))
    child = Canvas.grid(1, 1).panel(0, 0, nested)
    page = Canvas.grid(1, 2).panel(0, 0, child).panel(0, 1, child)
    del child, nested, rebound
    paths = [PanelPath.root().panel(0, i).panel(0, 0).inset(0) for i in range(2)]
    left, right = [page.element_ref(panel=p, name="group") for p in paths]
    assert left != right and page.element_info(right).order == 1
    # A child edit in the other installation must not poison this closed copy.
    page.remove_elements(page.element_ref(parent=left, name="selected"))
    chosen = page.element_ref(parent=right, name="selected")
    assert page.element_info(chosen.row_id(904)).parent == right
    detached = page.read_element(chosen)
    del page
    gc.collect()
    assert keep() and sibling() is None and not calls
    chart().component(detached, box=(5., 5., 180., 120.)).render()
    assert calls == [("selected", 4), ("selected", 904)]
    del detached
    gc.collect()
    assert keep() is None


@pytest.mark.parametrize("mounted", [False, True])
def test_scientific_edits_use_only_the_moved_placement_supplier(mounted):
    def primary(x):
        return x

    def secondary(x):
        return 2. * x

    lower, upper = weakref.ref(primary), weakref.ref(secondary)
    source = (chart().x_scale(AxisScale.function(primary, lambda x: x))
              .secondary_axis(SecondaryAxis.independent(
                  "top", limits=(0., 1.), scale=AxisScale.function(secondary, lambda x: x / 2.)))
              .render())
    top = AxisRef.secondary("top", 0)
    alternate = Transform2D.data().x_axis(top)

    def samples(name, **kwargs):
        return Layer([Element.point()], name=name, x=[.4], y=[.5], **kwargs)

    location = dict(box=(10., 10., 180., 140.), projection_from=(source, PanelPath.root()))
    host = (chart().component(samples("lower"), **location)
            .component(Text("fixed"), at=(0., 0.))
            .component(samples("upper", x_axis=top), **location))
    path = PanelPath.root()
    if mounted:
        child = chart().inset(host, rect=(.1, .1, .8, .8))
        host = Canvas.grid(1, 1).size(900, 700).panel(0, 0, child)
        path = path.panel(0, 0).inset(0)
        del child
    del primary, secondary, source, location
    first, second = [host.element_ref(panel=path, name=name) for name in ("lower", "upper")]
    host.move_elements(second, before=first)
    assert host.element_info(first).order == 2
    a, b = [host.element_ref(parent=r) for r in (first, second)]

    # The earlier target can use this axis. The later one cannot borrow it.
    with pytest.raises(DataError, match="complete Placement"):
        host.edit_elements([b, a], transform=alternate, opacity=.3)
    assert host.element_properties(b).opacity != .3
    clip = DataClip.path(Path2D.rect(0., 0., 1., 1.), transform=alternate)
    with pytest.raises(DataError, match="complete Placement"):
        host.edit_elements(a, clip=clip)
    with pytest.raises(DataError, match="complete Placement"):
        host.replace_element(first, samples("other", x_axis=top))
    assert host.element_ref(panel=path, name="lower") == first
    host.render()
    host.edit_elements(a, visible=False)
    gc.collect()
    assert lower() is None and upper()
    with pytest.raises(DataError, match="complete Placement"):
        host.edit_elements(a, visible=True)
    host.remove_elements(second)
    gc.collect()
    assert upper() is None and host.element_info(first).order == 1


def test_scientific_subtree_replacement_and_joint_removal_follow_root_birth():
    calls = []
    old, previous = tracked_mark("old", calls)
    other, sibling = tracked_mark("other", calls)
    marks = Layer([old, other], name="samples", x=[.2], y=[.4])
    host = (chart().component(Element.text("rail").name("leading"), side="top")
            .component(Text("fixed"), at=(1., 1.))
            .component(marks, box=(10., 10., 200., 160.)))
    del marks, old, other
    root = host.element_ref("samples")
    child, neighbor = host.elements(parent=root)
    replacement, kept = tracked_mark("new", calls)
    host.replace_element(child, replacement)
    del replacement
    gc.collect()
    assert previous() is None and sibling() and kept()
    with pytest.raises(DataError):
        host.read_element(child)
    host.remove_elements([host.element_ref("leading"), neighbor])
    gc.collect()
    assert sibling() is None and host.element_info(root).order == 1
    placement = host.get_components()[1].get_placement()
    incoming, installed = tracked_mark("last", calls)
    host.replace_element(root, Layer([incoming], name="ignored", x=[.1], y=[.3]))
    del incoming
    fresh = host.element_ref("samples")
    assert fresh != root and host.element_info(fresh).order == 1
    host.render()
    assert calls == [("last", 0)]
    host.remove_elements(fresh)
    gc.collect()
    assert installed() is None and kept()
    chart().component(placement).render()
    assert calls[-1] == ("new", 0)
    del placement
    gc.collect()
    assert kept() is None


def tracked_channel():
    def normalize(value):
        return value

    scale = ComponentColorScale.table(
        [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
        normalizations=(Normalization.function(normalize, lambda x: x), None),
    )
    return ColorChannel.components([[0., 1.], [1., 0.]], scale), weakref.ref(normalize)


def test_closed_float_color_survives_readback_without_its_supplier() -> None:
    def forward(value):
        return value * 2.

    supplier = weakref.ref(forward)
    channel, previous = tracked_channel()
    donor = chart().add(Layer([Element.point().name("mark")], name="layer",
                              x=[.2, .8], y=[.3, .7], point_color=channel))
    mark = donor.read_element(donor.element_ref(parent=donor.element_ref("layer")))
    source = chart().x_scale(AxisScale.function(forward, lambda x: x / 2.)).render()
    host = (chart().component(Text("caption"), side="left")
            .component(mark, box=(10., 10., 200., 160.), projection_from=(source, PanelPath.root())))
    page = Canvas.grid(1, 1).panel(0, 0, host)
    del mark, source, donor, channel, forward, host
    ref = page.element_ref("mark")
    channel, color = tracked_channel()
    page.edit_elements(ref, point_color=channel)
    del channel
    page.edit_elements(ref.row_slot(0), point_color=Color(10, 20, 30))
    gc.collect()
    assert previous() is None and supplier() and color()
    props = page.element_properties(ref).point_color
    assert props is not None
    closed = page.read_element(ref)
    del page
    gc.collect()
    assert supplier() is None and color()
    del props
    gc.collect()
    chart().component(closed, at=(5., 5.)).render()
    del closed
    gc.collect()
    assert color() is None


def test_floating_primary_keeps_its_transform_and_formatter_on_detach() -> None:
    def forward(x):
        return 2. * x

    def labels(ctx):
        return ctx.format_builtin()

    transform, fmt = weakref.ref(forward), weakref.ref(labels)
    source = chart().x_scale(AxisScale.function(forward, lambda x: x / 2.))
    grid = (heatmap(grid=[[1., 2.], [3., 4.]]).annotations(True)
            .cell_value_format(NumericFormat.value_function(labels)))

    def floating(host, donor):
        primary = donor.read_element(donor.element_ref(LayerSlot.PRIMARY))
        return host.component(primary, box=(10., 10., 240., 180.))

    page = (Canvas.grid(1, 2).size(1500, 700)
            .panel(0, 0, floating(chart(), source))
            .panel(0, 1, floating(heatmap(grid=[[0., 1.], [1., 0.]]), grid)))
    del source, grid, labels, forward
    scatter_root, grid_root = [page.elements(panel=PanelPath.root().panel(0, i))[1]
                               for i in range(2)]
    channel, color = tracked_channel()
    page.edit_elements(page.element_ref(parent=scatter_root), point_color=channel)
    del channel
    page.render()
    points, cells = page.read_element(scatter_root), page.read_element(grid_root)
    del page
    gc.collect()
    assert transform() and fmt() and color()
    Canvas.grid(1, 1).size(800, 600).panel(0, 0, points).render()
    del points
    gc.collect()
    assert transform() is None and color() is None and fmt()
    Canvas.grid(1, 1).size(800, 600).panel(0, 0, cells).render()
    del cells
    gc.collect()
    assert fmt() is None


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


def tracked_group(name):
    callback = Tracker()
    return rail(callback).name(name), weakref.ref(callback)


def test_float_and_rail_moves_keep_their_attachments_through_compaction() -> None:
    first, a = tracked_group("first")
    second, b = tracked_group("second")
    badge, old = tracked_group("badge")
    host = (chart().component(badge, side="right", gap=5.)
            .component(first, at=(20., 30.))
            .component(Text("caption"), at=(90., 90.))
            .component(second, box=(130., 90., 100., 80.), fit="fill")
            .component(Element.text("left").name("left"), side="left"))
    del first, second, badge
    point, box = host.element_ref("first"), host.element_ref("second")
    right, left = host.element_ref("badge"), host.element_ref("left")
    host.move_elements(box, before=point)
    host.move_elements(left, before=right)
    host.edit_elements(point, opacity=.5)
    host.remove_elements(left)
    replacement, fresh = tracked_group("incoming")
    host.replace_element(right, replacement)
    del replacement
    gc.collect()
    assert old() is None and fresh()
    assert (host.element_info(box).order, host.element_info(point).order) == (0, 2)
    boxed, caption, placed, side = host.get_components()
    assert (side.side, side.gap) == ("right", 5.)
    assert caption.get_placement() is not None
    rebound = chart().component(boxed.get_placement()).component(placed).component(side)
    del host, boxed, caption, placed, side
    gc.collect()
    assert a() and b() and fresh()
    point, box = rebound.element_ref("first"), rebound.element_ref("second")
    assert rebound.element_properties(point).opacity == .5
    out = rebound.render()
    p, q = (out.drawn_element(r).ink_bounds for r in (point, box))
    assert (q.left - p.left, q.top - p.top, q.width, q.height) == pytest.approx((110., 60., 100., 80.))
    rebound.remove_elements(box)
    gc.collect()
    assert b() is None and a()
    assert rebound.element_info(rebound.element_ref("badge")).order == 1
    replacement, new = tracked_group("new")
    rebound.replace_element(point, replacement)
    del replacement
    gc.collect()
    assert a() is None and fresh() and new()
    carried = rebound.get_components()[0].get_placement()
    del rebound
    gc.collect()
    assert fresh() is None and new()
    final = chart().component(carried)
    assert final.element_info(final.element_ref("first")).order == 0
    final.preflight()
    assert "measure" in new().calls


@pytest.mark.parametrize("mounted", [False, True])
def test_float_subtree_changes_keep_only_effective_layouts_through_insets(mounted):
    first, a = tracked_group("first")
    second, b = tracked_group("second")
    replacement, c = tracked_group("replacement")
    outer = Tracker()
    kept = weakref.ref(outer)
    badge = Element.group([first, second]).layout(outer).name("badge")
    root = chart().component(badge, box=(10., 10., 120., 80.))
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
    child = host.element_ref(parent=group)
    host.edit_elements(child, opacity=.6)
    assert host.element_properties(child).opacity == .6
    selected = host.read_element(child)
    host.remove_elements(group)
    gc.collect()
    assert kept() is None and c() is not None
    rebound = chart().component(selected, at=(10., 10.))
    assert rebound.element_properties(rebound.element_ref("first")).opacity == .6
    rebound.render()
    del rebound, selected
    gc.collect()
    assert c() is None


def test_float_replacement_on_one_mount_preserves_sibling_and_projection() -> None:
    def forward(value):
        return value

    def build(ctx):
        return Element.point(x=ctx.x[0], y=ctx.y[0])

    projection, extra = weakref.ref(forward), weakref.ref(build)
    original, a = tracked_group("a")
    sibling, b = tracked_group("b")
    incoming, c = tracked_group("c")
    rail_item, rail_ref = tracked_group("rail")
    plot = (chart().x_scale(AxisScale.function(forward, lambda x: x))
            .add(Layer([Element.custom(build=build)], x=[.5], y=[.5]))
            .component(original, at=(5., 10.)).component(rail_item, side="top")
            .component(sibling, at=(45., 10.)))
    child = Canvas.grid(1, 1).panel(0, 0, plot)
    page = Canvas.grid(1, 2).size(1400, 600).panel(0, 0, child).panel(0, 1, child)
    del forward, build, plot, child, original, sibling, rail_item
    left, right = (PanelPath.root().panel(0, i).panel(0, 0) for i in range(2))
    page.remove_elements(page.element_ref(panel=left, name="rail"))
    page.replace_element(page.element_ref(panel=left, name="a"), incoming)
    del incoming
    gc.collect()
    assert a() and b() and c() and projection()
    page.move_elements(page.element_ref(panel=left, name="b"),
                       before=page.element_ref(panel=left, name="a"))
    page.remove_elements([page.element_ref(panel=right, name="a"),
                          page.element_ref(panel=left, name="b")])
    gc.collect()
    assert a() is None and b() and c() and projection() and extra()
    # Removing the first float on the right shifted the last mounted rail.
    assert rail_ref()
    page.remove_elements(page.element_ref(panel=right, name="rail"))
    gc.collect()
    assert rail_ref() is None
    frozen = page.render()
    assert "measure" in c().calls and "measure" in b().calls
    del page
    gc.collect()
    assert c() is b() is extra() is None and projection()
    del frozen
    gc.collect()
    assert projection() is None


@pytest.mark.parametrize("canvas", [False, True])
@pytest.mark.parametrize("operation", ["move", "remove"])
def test_structural_batch_reentry_keeps_inner_edit_and_original_exception(canvas, operation):
    first, a = tracked_group("a")
    second, b = tracked_group("b")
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
    old, old_ref = tracked_group("old")
    host.component(old, side="left")
    del old

    def observe(_):
        seen.append(len(host.get_components()))
        host.component(Text("new"), side="top")

    observer = weakref.ref(old_ref(), observe)
    host.remove_elements(host.element_ref("old"))
    gc.collect()
    assert observer() is None and seen == [0] and len(host.get_components()) == 1
    cyclic, ref = tracked_group("cycle")
    host.component(Element.text("target").name("target"), side="right")
    host.replace_element(host.element_ref("target"), cyclic)
    ref().owner = host
    del cyclic, host
    gc.collect()
    assert ref() is None


def test_rail_subtree_view_and_axis_survive_mixed_compaction_and_reattach():
    shared, callback = tracked_group("shared")
    outer = Element.group([shared, shared, Element.text("slot")]).layout(BadgeLayout()).name("outer")

    def locate(_ctx):
        return [0., 5., 10.]

    locator = weakref.ref(locate)
    axis = Axis.top(window=(0., 10.), major=TickGeneration.function(locate))
    host = (chart().component(Element.text("zero").name("zero"), at=(1., 2.))
            .component(axis).component(outer, side="right"))
    del shared, outer, axis, locate
    one, two, slot = host.elements(parent=host.element_ref("outer"))
    host.remove_elements([host.element_ref("zero"), one])
    assert host.element_info(two).order == 0
    child, inserted = tracked_group("new")
    host.replace_element(slot, child)
    del child
    guide, selected = host.copy().get_components()
    del host
    rebound = chart().component(guide).component(selected)
    del guide, selected
    gc.collect()
    rebound.render()
    assert locator() and "measure" in callback().calls and "measure" in inserted().calls
    rebound.remove_elements(rebound.element_ref("outer"))
    gc.collect()
    assert callback() is inserted() is None and locator()
    del rebound
    gc.collect()
    assert locator() is None


def test_placement_shorthand_reentry_keeps_inner_edit_and_original_error() -> None:
    host = chart()
    calls = []

    class Reentrant:
        def __float__(self):
            calls.append("convert")
            host.title("inner")
            return 30.0

    with pytest.raises(RuntimeError, match="stale"):
        host.component(Text("outer"), box=(Reentrant(), 0.0, 250.0, 250.0))
    assert calls == ["convert"]
    assert host.get_title() == Text("inner")
    assert host.get_components() == ()

    with pytest.raises(RuntimeError, match="stale"):
        host.component(Text("outer"), side="top", gap=Reentrant())
    assert calls == ["convert", "convert"]
    assert host.get_title() == Text("inner")
    assert host.get_components() == ()

    failure = LookupError("original conversion failure")

    class Failing:
        def __float__(self):
            host.title("inner error")
            raise failure

    with pytest.raises(LookupError) as caught:
        host.component(Text("outer"), at=(0.0, 0.0), width=Failing())
    assert caught.value is failure
    assert host.get_title() == Text("inner error")
    assert host.get_components() == ()

    page = Canvas.grid(1, 1)
    page.title("seed")

    class CanvasConvert:
        def __float__(self):
            page.title("inner")
            return 30.0

    with pytest.raises(RuntimeError, match="stale"):
        page.panel(chart(), at=(0.0, 0.0), width=CanvasConvert(), height=30.0)
    assert page.get_title() == Text("inner")
    assert page.free_panels() == ()

    class Index:
        def __index__(self):
            page.title("span inner")
            return 1

    with pytest.raises(RuntimeError, match="stale"):
        page.panel(0, 0, chart(), row_span=Index())
    assert page.get_title() == Text("span inner")
    assert page.slots() == ()


def test_rail_path_conversion_is_transactional(tmp_path) -> None:
    source = tmp_path / "rail.svg"
    source.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"/>')
    host = chart()
    failure = LookupError("original path error")
    calls = []

    class ReentrantPath:
        def __fspath__(self):
            calls.append(1)
            host.title(f"inner {len(calls)}")
            if len(calls) == 1:
                raise failure
            return str(source)

    with pytest.raises(LookupError) as caught:
        host.component(ReentrantPath(), side="right")
    assert caught.value is failure
    assert host.get_title() == Text("inner 1")
    with pytest.raises(RuntimeError, match="stale"):
        host.component(ReentrantPath(), side="right")
    assert host.get_title() == Text("inner 2")
    assert host.get_components() == ()

    host.component(str(source), side="right", gap=4.0)
    source.unlink()
    rail, = host.get_components()
    assert (rail.side, rail.gap, rail.get_image_asset().width) == ("right", 4.0, 8.0)


def test_callback_free_inset_accepts_its_first_layout_after_copy():
    inset = chart().component(Element.text("before").name("slot"), side="top")
    host = chart().size(850, 600).inset(inset, rect=(.1, .1, .8, .8)).copy()
    panel = PanelPath.root().inset(0)
    replacement, callback = tracked_group("replacement")
    host.replace_element(host.element_ref(panel=panel, name="slot"), replacement)
    page = Canvas.grid(1, 1).size(1000, 720).panel(0, 0, host)
    del host, replacement
    gc.collect()
    page.render()
    assert "measure" in callback().calls
    page.remove_elements(page.element_ref(panel=PanelPath.root().panel(0, 0).inset(0), name="slot"))
    gc.collect()
    assert callback() is None


def test_rebound_region_detaches_only_live_nested_inset_callbacks():
    from lichtung_plot import histogram, marginal
    from lichtung_plot.layout import MarginalRegion

    rect = (.1, .1, .8, .8)
    joint, top = (PanelPath.root().marginal(r) for r in (MarginalRegion.JOINT, MarginalRegion.TOP))
    host = marginal(x=[0., 1.], y=[1., 2.], joint=chart().inset(chart(), rect=rect))
    badge, base = tracked_group("badge")
    split = chart().facet_row(["a", "b"]).inset(chart().component(badge, side="top"), facet="b", rect=rect)
    host.inset(split, target=[joint, top], rect=rect).top(histogram)
    panel = host.get_panel(top)
    del host, split, badge
    gc.collect()
    assert base() is not None
    path = PanelPath.root().inset(1).facet("b").inset(0)
    panel.remove_elements(panel.element_ref(panel=path, name="badge"))
    gc.collect()
    assert base() is None


def test_component_view_preserves_repeated_members_and_rejects_unoccupied_targets():
    def host():
        return (
            scatter(x=[0.0, 1.0, 1.0, 2.0], y=[2.0, 3.0, 1.0, 2.0])
            .facet_grid(
                row=["A", "A", "B", "B"],
                column=["all", "all", "1", "1"],
            )
            .facet_empty("keep")
            .size(2100, 1220)
        )

    a, b, empty = (
        PanelPath.root().facet(v)
        for v in (("A", "all"), ("B", "1"), ("B", "all"))
    )
    plot = host()
    for item, options in (
        (GridLines.major(Axis.bottom(window=(0.0, 2.0))), {}),
        (Element.text("w"), {"side": "top"}),
        (Element.text("w"), {"at": (2.0, 2.0)}),
    ):
        with pytest.raises(DataError):
            plot.component(item, target=[b, empty], **options)
    assert not plot.get_components()

    plot.component(Element.text("dup").name("dup"), side="top", target=[b, b])
    view, = plot.get_components()
    assert view.get_target() == (b, b)
    assert plot.elements(panel=b, name="dup") and not plot.elements(panel=a, name="dup")
    with pytest.raises(DataError, match="explicit target"):
        plot.component(Element.text("missing"), side="right")
    wrong = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).facet_row(["X", "Y"])
    with pytest.raises(DataError):
        wrong.component(view)
    assert not wrong.get_components()
    rebound = host().component(view, target=[a, b, a])
    assert rebound.get_components()[0].get_target() == (a, b, a)
    assert view.get_target() == (b, b)


def test_component_target_conversion_reentry_is_atomic_and_preserves_errors():
    plot = chart().facet_row(["A", "B"])
    path = PanelPath.root().facet("A")

    failure = LookupError("original target failure")

    def targets(label, *, fail=False):
        plot.title(label)
        yield path
        if fail:
            raise failure

    with pytest.raises(RuntimeError, match="stale"):
        plot.component(Element.text("outer"), side="top", target=targets("rail"))
    assert plot.get_title() == Text("rail") and not plot.get_components()

    with pytest.raises(RuntimeError, match="stale"):
        plot.component(Element.text("outer"), at=(1.0, 2.0), target=targets("float"))
    assert plot.get_title() == Text("float") and not plot.get_components()

    with pytest.raises(LookupError) as caught:
        plot.component(Element.text("outer"), side="top", target=targets("failed", fail=True))
    assert caught.value is failure
    assert plot.get_title() == Text("failed") and not plot.get_components()


@pytest.mark.parametrize("mount", ["plot", "canvas", "inset", "facets"])
def test_rail_style_retires_only_replaced_callbacks_at_each_mount(mount):
    from lichtung_plot import Drawing
    from lichtung_plot.coordinates import MinorTicks

    def wrap(plot):
        if mount == "canvas":
            return Canvas.grid(1, 1).panel(0, 0, Canvas.grid(1, 1).panel(0, 0, plot))
        if mount == "facets":
            return chart().facet_row(["A", "B"]).inset(plot, rect=(0.1, 0.1, 0.8, 0.8), target="all")
        if mount == "inset":
            return chart().inset(plot, rect=(0.1, 0.1, 0.8, 0.8))
        return plot

    def group(fmt):
        return LegendGroup.alpha(
            AlphaMapping.linear((0., 1.), (0., 1.)), LegendSymbol.fill(Color(12, 34, 56)),
            format=fmt,
        )

    def rails(axis, fmt):
        return (Drawing().component(Ticks.major(axis))
                .component(Legend.groups([group(fmt)]), side="right"))

    def locate(_):
        return [0., 1.]

    def major(ctx):
        return ctx.format_builtin()

    def minor(ctx):
        return ctx.format_builtin()

    def alpha(ctx):
        return ctx.format_builtin()

    refs = [weakref.ref(f) for f in (locate, major, minor, alpha)]
    ticks = MinorTicks.positions([0.5])
    target = wrap(rails(Axis.bottom(
        window=(0., 1.), major=TickGeneration.function(locate), minor_ticks=ticks,
        format=NumericFormat.value_function(major), minor_format=NumericFormat.value_function(minor),
    ), NumericFormat.set_function(alpha)))
    del locate, major, minor, alpha
    style = wrap(rails(Axis.bottom(window=(1., 3.), format=NumericFormat()), None)).get_recipe().style()
    copied = target.copy()
    target.apply_style(style)
    gc.collect()
    assert all(ref() is not None for ref in refs)
    del copied
    gc.collect()
    assert [ref() is not None for ref in refs] == [True, False, True, False]
    del target
    gc.collect()
    assert all(ref() is None for ref in refs)


@pytest.mark.parametrize("owner", ["plot", "canvas", "faceted", "region", "plan", "placement"])
def test_recipe_float_owns_only_selected_projection_until_last_occurrence(owner):
    from lichtung_plot import facet_series
    from lichtung_plot.composition import CompositionPlan
    from lichtung_plot.layout import FacetLayout

    def primary(x):
        return x

    def secondary(x):
        return x * 2.

    unused, selected = weakref.ref(primary), weakref.ref(secondary)
    source = (chart().x_scale(AxisScale.function(primary, lambda x: x))
              .secondary_axis(SecondaryAxis.independent(
                  "top", limits=(0., 1.), scale=AxisScale.function(secondary, lambda x: x / 2.)))
              .render())
    layer = Layer([Element.point()], name="mark", x=[.4], y=[.5])
    host = chart().component(layer, box=(10., 10., 180., 140.),
                             projection_from=(source, PanelPath.root()), x_axis=AxisRef.secondary("top", 0))
    if owner == "canvas":
        host = chart().inset(host, rect=(.1, .1, .8, .8))
        host = Canvas.grid(1, 1).panel(0, 0, Canvas.grid(1, 1).panel(0, 0, host))
    elif owner == "region":
        from lichtung_plot import marginal
        from lichtung_plot.layout import MarginalRegion
        host = marginal(x=[0., 1.], y=[0., 1.], joint=chart().inset(host, rect=(.1, .1, .8, .8)))
    elif owner == "faceted":
        host = facet_series([("A", host)], layout=FacetLayout.wrap(columns=1))
    elif owner == "plan":
        host = CompositionPlan(host, [Placement(Text("a"), at=(0., 0.))])
    elif owner == "placement":
        host = Placement(host, box=(0., 0., 400., 300.))
    recipe = host.get_recipe()
    def value(req):
        if req.value_type == "frozen":
            return source
        if ".layer." in req.role:
            return [.4] if req.role.endswith(".x") else [.5]
        return [0., 1.]

    bindings = {b.name: value(b.requirements[0]) for b in recipe.bindings()}
    rebuilt = recipe.placements(bindings)[0] if owner == "placement" else recipe.build(bindings)
    del host, source, layer, primary, secondary, bindings
    gc.collect()
    assert unused() is None and selected()

    if owner == "plan":
        rebuilt.compose()
    elif owner == "placement":
        chart().compose([rebuilt])
    else:
        if owner == "canvas":
            plot = rebuilt.get_panel(PanelPath.root().panel(0, 0).panel(0, 0))
            rebuilt.panel(0, 0, chart(), overwrite=True)
        elif owner == "region":
            plot = rebuilt.get_panel(PanelPath.root().marginal(MarginalRegion.JOINT))
            rebuilt = None
        elif owner == "faceted":
            path = PanelPath.root().facet("A")
            plot = rebuilt.get_panel(path)
            rebuilt.replace_panel(path, chart())
        else:
            plot = rebuilt.copy()
            rebuilt.remove_elements(rebuilt.element_ref("mark"))
        gc.collect()
        assert selected()
        plot.render()
        path = PanelPath.root().inset(0) if owner in ("canvas", "region") else PanelPath.root()
        plot.remove_elements(plot.element_ref(name="mark", panel=path))
        gc.collect()
        assert selected() is None
    del rebuilt
    gc.collect()
    assert selected() is None
