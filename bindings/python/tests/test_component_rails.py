"""Binding-specific callback-root risk for Plot component readback."""

import gc
import weakref

import pytest

from lichtung_plot import Canvas, Color, DataError, Element, Layer, NumericFormat, scatter
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.coordinates import AxisScale
from lichtung_plot.elements import LayerSlot
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import BadgeLayout, LayoutRole, PaintRole, PanelPath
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


def host_chart():
    return scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(640, 640)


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


def solid(width, height, color):
    return ImageAsset.from_svg_bytes(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<rect width="{width}" height="{height}" fill="{color}"/></svg>'.encode()
    )


def component_rails(report):
    found = []

    def visit(node):
        if node.role is LayoutRole.COMPONENT_RAIL:
            found.append(node)
        for child in node.children:
            visit(child)

    for node in report.nodes:
        visit(node)
    return found


def test_fixed_media_rails_readback_reattach_and_failure_atomicity() -> None:
    base, chip = solid(20, 10, "red"), solid(6, 4, "blue")
    composite = base.compose(chip, at=(-3.0, -2.0), expand_canvas=True)
    source = scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 4.0]).size(180, 140)
    frozen = source.render()
    fragment = frozen.drawn_element(source.element_ref(LayerSlot.PRIMARY))
    origin = chart()
    origin.component(composite, side="right", gap=6.0)
    origin.component(frozen, side="top", gap=4.0)
    origin.component(fragment, side="bottom", gap=5.0)
    origin.component(base, side="left", gap=3.0)
    views = origin.get_components()
    composite_view, output_view, drawn_view, image_view = views
    assert (composite_view.side, composite_view.gap) == ("right", 6.0)
    assert (output_view.side, output_view.gap) == ("top", 4.0)
    assert (drawn_view.side, drawn_view.gap) == ("bottom", 5.0)
    assert (image_view.side, image_view.gap) == ("left", 3.0)
    assert composite_view.get_composite().width == composite.width == 23.0
    assert composite_view.get_output() is None
    assert composite_view.get_drawn_element() is None
    assert composite_view.get_image_asset() is None
    assert output_view.get_output().width == frozen.width
    assert output_view.get_composite() is None
    assert drawn_view.get_drawn_element().width == fragment.width
    assert drawn_view.get_output() is None
    assert image_view.get_image_asset().width == base.width == 20.0
    assert image_view.get_composite() is None

    attached = host_chart()
    for view in views:
        attached.component(view)
    assert [(view.side, view.gap) for view in attached.get_components()] == [
        ("right", 6.0), ("top", 4.0), ("bottom", 5.0), ("left", 3.0)
    ]
    side_only = chart().component(composite_view, side="left")
    gap_only = chart().component(composite_view, gap=8.0)
    chosen, moved, spaced = (
        item.get_components()[0] for item in (attached, side_only, gap_only)
    )
    assert (chosen.side, chosen.gap) == ("right", 6.0)
    assert (moved.side, moved.gap) == ("left", 6.0)
    assert (spaced.side, spaced.gap) == ("right", 8.0)

    frame = attached.render_for_picking()
    report = frame.output.layout_report()
    rails = component_rails(report)
    assert len(rails) == 4 and len({rail.owner for rail in rails}) == 4
    rail_owners = {rail.owner for rail in rails}
    batch_roles = {
        batch.role for batch in report.paint_order if batch.owner in rail_owners
    }
    assert {PaintRole.IMAGE_PANEL, PaintRole.FROZEN_PANEL} <= batch_roles

    before = chart().component(base, side="left", gap=2.0)
    with pytest.raises(DataError, match="side"):
        before.component(frozen)
    with pytest.raises(DataError):
        before.component(frozen, side="top", gap=-1.0)
    survivors = before.get_components()
    assert [(view.side, view.gap) for view in survivors] == [("left", 2.0)]
    assert survivors[0].get_image_asset().width == 20.0


def projection_supplier(failure):
    calls = []
    armed = [False]

    def forward(value):
        calls.append(value)
        if armed[0] and value == 3.0:
            raise failure
        return value * value

    def inverse(value):
        return value ** 0.5

    plot = (
        scatter(x=[1.0, 10.0], y=[1.0, 10.0])
        .x_limits(1.0, 10.0).y_limits(1.0, 10.0)
        .x_scale(AxisScale.function(forward, inverse))
    )
    output = (
        Canvas.grid(1, 1).size(220, 160)
        .panel(0, 0, plot).name_panel(0, 0, "src").render()
    )
    return output, PanelPath.root().panel("src"), (weakref.ref(forward), weakref.ref(inverse)), calls, armed


def assert_readback_projection_works(readback, path, failure, calls, armed):
    paper = solid(150, 100, "white")
    point = Layer([Element.point()], x=[3.0], y=[3.0], point_color=Color(235, 7, 91))
    armed[0] = True
    with pytest.raises(LookupError) as caught:
        paper.compose(Placement(point, box=(20.0, 20.0, 120.0, 90.0),
                                 projection_from=(readback, path), fit="fill"))
    assert caught.value is failure
    del caught
    failure.__traceback__ = None
    armed[0] = False
    calls.clear()
    frozen = paper.compose(Placement(point, box=(20.0, 20.0, 120.0, 90.0),
                                     projection_from=(readback, path), fit="fill"))
    assert 3.0 in calls
    calls.clear()
    assert readback.encode("svg").startswith(b"<svg")
    assert frozen.encode("svg").startswith(b"<svg")
    assert calls == []


def test_fixed_output_and_composite_readback_keep_projection_roots() -> None:
    failure = LookupError("fixed supplier failed")
    selected_output, path, refs, calls, armed = projection_supplier(failure)
    sibling_output, _, sibling_refs, _, _ = projection_supplier(failure)
    host = host_chart()
    host.component(selected_output, side="bottom", gap=3.0)
    host.component(sibling_output, side="top")
    frozen_host = host.render()
    del selected_output, sibling_output
    gc.collect()
    selected_view = host.get_components()[0]
    del host
    gc.collect()
    assert all(ref() is not None for ref in refs)
    assert all(ref() is None for ref in sibling_refs)
    assert frozen_host.encode("svg").startswith(b"<svg")
    readback = selected_view.get_output()
    assert selected_view.get_composite() is None
    del selected_view
    gc.collect()
    assert all(ref() is not None for ref in refs)
    assert_readback_projection_works(readback, path, failure, calls, armed)
    del readback
    gc.collect()
    assert all(ref() is None for ref in refs)

    source, composite_path, composite_refs, composite_calls, composite_armed = projection_supplier(failure)
    composite = source.compose(solid(6, 4, "blue"), at=(-2.0, -1.0), expand_canvas=True)
    host = host_chart().component(composite, side="right", gap=4.0)
    del source, composite
    gc.collect()
    composite_view = host.get_components()[0]
    del host
    gc.collect()
    assert all(ref() is not None for ref in composite_refs)
    composite_readback = composite_view.get_composite()
    assert composite_view.get_output() is None
    del composite_view
    gc.collect()
    assert all(ref() is not None for ref in composite_refs)
    composite_output = composite_readback.output
    del composite_readback
    gc.collect()
    assert all(ref() is not None for ref in composite_refs)
    assert_readback_projection_works(
        composite_output, composite_path, failure, composite_calls, composite_armed
    )
    del composite_output
    gc.collect()
    assert all(ref() is None for ref in composite_refs)
