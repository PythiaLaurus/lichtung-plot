"""Python-specific nested Canvas projection lifetime and reentrancy regressions."""

import gc
from io import BytesIO
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot import Canvas, DataError, Text, scatter
from lichtung_plot.composition import ImageAsset
from lichtung_plot.coordinates import AxisScale
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.layout import PanelPath, PlacePoint, RectRef
from lichtung_plot.scales import ColorChannel, ComponentColorScale, Normalization


def _scale(calls: list[float] | None = None):
    def fwd(v: float) -> float:
        if calls is not None:
            calls.append(v)
        return v * v if v >= 0.0 else -(v * v)

    def inv(v: float) -> float:
        return v ** 0.5 if v >= 0.0 else -((-v) ** 0.5)

    return AxisScale.function(fwd, inv), weakref.ref(fwd)


def test_grid_naming_commits_content_and_callback_lifetime_together():
    scale, callback = _scale()
    page = Canvas.grid(1, 3).panel(
        0, 0, scatter(x=[1., 2.], y=[1., 2.]).x_scale(scale), name="trend"
    )
    del scale
    with pytest.raises(DataError, match="already belongs"):
        page.reserve(0, 1, min_width=160, min_height=96, name="trend")
    with pytest.raises(DataError, match="must not be empty"):
        page.panel(0, 1, Text("unused"), name="")
    with pytest.raises(TypeError, match="panel name"):
        page.panel(0, 1, Text("unused"), name=42)
    assert page.reserve(0, 1, min_width=160, min_height=96, column_span=2, name="notes") is page
    with pytest.raises(DataError, match="already belongs"):
        page.panel(0, 0, Text("unused"), overwrite=True, name="notes")
    with pytest.raises(TypeError, match="name="):
        page.panel("notes", Text("unused"), name="new")
    gc.collect()
    assert callback() is not None
    assert [(s.name, s.is_filled, s.column_span) for s in page.slots()] == [
        ("trend", True, 1), ("notes", False, 2),
    ]
    page.panel("notes", title="Observations", body="Two measurements.")
    assert page.slots()[1].column_span == 2
    page.panel("trend", Text("replacement"), overwrite=True)
    gc.collect()
    assert callback() is None


def test_nested_slot_fill_keeps_sibling_callbacks_until_mount_retires():
    child = Canvas.mosaic([["a", "b"]])
    page = Canvas.mosaic([["group"]]).panel("group", child)
    page = page.get_recipe(scope="layout").build()
    group = PanelPath.root().panel("group")

    def fill(name):
        scale, callback = _scale()
        plot = scatter(x=[1., 2.], y=[1., 2.]).x_scale(scale)
        assert page.panel(group.panel(name), plot) is page
        return callback

    first = fill("a")
    second = fill("b")
    gc.collect()
    assert first() is not None and second() is not None
    page.panel("group", Text("replacement"), overwrite=True)
    gc.collect()
    assert first() is None and second() is None


def _nested_parent():
    calls: list[float] = []
    active, active_ref = _scale(calls)
    stale, stale_ref = _scale()
    plot = (scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 2.0])
            .x_limits(0.0, 2.0).y_limits(0.0, 2.0).x_scale(stale).axis_in("x", scale=active))
    child = Canvas.grid(1, 1).panel(0, 0, plot).name_panel(0, 0, "leaf")
    parent = Canvas.grid(1, 2).size(400, 300).subgrid(0, 0, child, column_span=2).name_panel(0, 0, "sub")
    return parent, active_ref, stale_ref, calls


def test_nested_canvas_frozen_output_keeps_effective_projection_only():
    parent, active_ref, stale_ref, calls = _nested_parent()
    gc.collect()
    assert active_ref() is not None and stale_ref() is not None
    out = parent.write_to(BytesIO(), "svg")
    parent.panel(0, 1, Text("replaced"), overwrite=True)
    gc.collect()
    assert stale_ref() is None and active_ref() is not None
    del parent
    gc.collect()
    assert active_ref() is not None
    calls.clear()
    dot = ImageAsset.from_svg_bytes(b'<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>')
    out.compose(dot, at=PlacePoint.project((1.0, 1.0), panel=PanelPath.root().panel("sub").panel("leaf")))
    assert calls
    del out
    gc.collect()
    assert active_ref() is None


def test_subgrid_reentrant_index_rejects_stale_edit_and_keeps_inner_edit():
    parent = Canvas.grid(2, 2)
    child = Canvas.grid(1, 1).panel(0, 0, Text("inner"))

    class Reentrant:
        def __index__(self):
            parent.panel(1, 1, Text("inner_edit"))
            return 1

    with pytest.raises(RuntimeError, match="stale"):
        parent.subgrid(0, 0, child, row_span=Reentrant())
    assert [(slot.row, slot.column) for slot in parent.slots()] == [(1, 1)]


def test_nested_mapped_edit_callback_root_and_overwrite_identity():
    def channel():
        def fwd(v: float) -> float:
            return v

        scale = ComponentColorScale.table(
            [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
            normalizations=(Normalization.function(fwd, lambda v: v), None),
        )
        return ColorChannel.components([[0.0, 1.0], [1.0, 0.0]], scale), weakref.ref(fwd)

    child = (
        Canvas.grid(1, 2)
        .panel(0, 0, scatter(x=[0.0, 1.0], y=[1.0, 2.0]))
        .panel(0, 1, scatter(x=[0.0, 1.0], y=[1.0, 2.0]))
    )
    parent = Canvas.grid(1, 1).size(420, 260).panel(0, 0, child).name_panel(0, 0, "sub")
    layers = [
        parent.element_ref(LayerSlot.PRIMARY, panel=PanelPath.root().panel("sub").panel(0, col))
        for col in range(2)
    ]
    points = [parent.element_ref(parent=layer, role=ElementRole.POINT) for layer in layers]

    color, cleared = channel()
    parent.edit_elements([points[0]], point_color=color)
    del color
    gc.collect()
    assert cleared() is not None
    parent.edit_elements([points[0]], point_color=None)
    gc.collect()
    assert cleared() is None

    left_color, left_ref = channel()
    parent.edit_elements([points[0]], point_color=left_color)
    del left_color
    right_color, right_ref = channel()
    parent.edit_elements([points[1]], point_color=right_color)
    del right_color
    gc.collect()
    assert left_ref() is not None and right_ref() is not None
    props_readback = parent.element_properties(points[0]).point_color
    layer_readback = parent.read_element(layers[0])
    assert props_readback is not None and isinstance(layer_readback, lp.Layer)

    replacement, replacement_ref = channel()
    parent.edit_elements([points[1]], point_color=replacement)
    del replacement
    gc.collect()
    assert right_ref() is None and replacement_ref() is not None and left_ref() is not None
    parent.edit_elements([points[0]], point_color=None)
    gc.collect()
    assert left_ref() is not None
    del props_readback, layer_readback
    gc.collect()
    assert left_ref() is None and replacement_ref() is not None

    parent.panel(0, 0, Text("evict"), overwrite=True)
    gc.collect()
    assert replacement_ref() is None
    with pytest.raises(DataError):
        parent.element_info(points[0])


@pytest.mark.parametrize("nested", [False, True])
def test_primary_read_keeps_only_its_own_projection_and_marks(nested):
    from lichtung_plot.composition import compose
    from lichtung_plot.coordinates import TickGeneration

    calls = set()

    def plot():
        def forward(value: float) -> float:
            calls.add("forward")
            return value * 2.0

        def inverse(value: float) -> float:
            calls.add("inverse")
            return value / 2.0

        def sibling(ctx):
            calls.add("sibling")
            return lp.Element.point(x=ctx.x[0], y=ctx.y[0])

        def locate(_context):
            calls.add("locator")
            return [1.0, 2.0]

        item = (
            scatter(x=[1.0, 2.0], y=[2.0, 3.0])
            .x_scale(AxisScale.function(forward, inverse))
            .x_tick_generation(TickGeneration.function(locate))
            .add(lp.Layer([lp.Element.custom(per="row", build=sibling)], x=[1.5], y=[2.5]))
        )
        return item, tuple(map(weakref.ref, (forward, inverse, locate, sibling)))

    paper = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="600" height="440"/>'
    )
    left, (left_scale, left_inverse, left_tick, left_sibling) = plot()
    right, (right_scale, _, right_tick, right_sibling) = plot()
    grid = Canvas.grid(1, 2).panel(0, 0, left).panel(0, 1, right)
    owner = Canvas.free().panel(grid, name="charts", rect=(0.0, 0.0, 1.0, 1.0))
    path = PanelPath.root().panel("charts").panel(0, 0)
    if nested:
        layer = owner.read_element(owner.element_ref(LayerSlot.PRIMARY, panel=path))
    else:
        layer = left.read_element(left.element_ref(LayerSlot.PRIMARY))
    assert not calls
    base = compose(owner, []).output
    del left, right, grid, owner
    gc.collect()
    assert left_scale() is not None and left_inverse() is not None
    assert left_tick() is right_tick() is left_sibling() is right_sibling() is None
    target = PlacePoint.project((2.0, 2.0), panel=PanelPath.root().panel("charts").panel(0, 1))
    assert right_scale() is not None
    assert base.compose(paper, at=target)
    assert right_scale() is not None
    del base
    gc.collect()
    assert right_scale() is None
    assert left_scale() is not None and left_inverse() is not None
    calls.clear()
    assert paper.compose(layer, box=(0.0, 0.0, 600.0, 440.0)).encode("png")
    assert calls == {"forward", "inverse"}
    del layer
    gc.collect()
    assert left_scale() is left_inverse() is None


def test_inset_snapshots_child_roots_and_rejects_reentrant_rect_atomically():
    events = []

    def forward(value):
        events.append(value)
        return value * value if value >= 0.0 else -(value * value)

    scale = AxisScale.function(
        forward,
        lambda value: value ** 0.5 if value >= 0.0 else -((-value) ** 0.5),
    )
    forward_ref = weakref.ref(forward)
    child = scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 1.0]).x_scale(scale)
    parent = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(500, 400)
    parent.inset(child, rect=(0.2, 0.2, 0.6, 0.6))
    child.x_scale(AxisScale.linear())
    del child, scale, forward
    gc.collect()
    assert forward_ref() is not None
    out = parent.render()
    assert events
    child_path = PanelPath.root().inset(0)
    assert out.layout_report().rect(RectRef.panel(child_path)).width > 0

    class Reentrant:
        def __float__(self):
            parent.theme(lp.Theme.publication())
            return 0.5

    other = scatter(x=[0.0, 1.0], y=[0.0, 1.0])
    with pytest.raises(RuntimeError, match="stale"):
        parent.inset(other, rect=(Reentrant(), 0.1, 0.4, 0.4))
    assert parent.get_theme() == lp.Theme.publication()
    rerendered = parent.render()
    assert rerendered.layout_report().rect(RectRef.panel(child_path)).width > 0
    with pytest.raises(DataError):
        rerendered.layout_report().rect(RectRef.panel(PanelPath.root().inset(1)))
    del parent, out, rerendered, other
    gc.collect()
    assert forward_ref() is None


def test_shared_scale_group_rejects_structural_layer_edits_atomically():
    from lichtung_plot import Element, Layer
    from lichtung_plot.scales import ScaleChannel, ScaleRef

    def chart(value: float):
        marker = scatter(x=[1.0, 2.0], y=[1.0, 2.0]).point_color(
            numeric=[value, value + 5.0], name="v"
        )
        return scatter(x=[0.0, 1.0], y=[1.0, 3.0]).overlay(marker, name="points")

    page = Canvas.grid(1, 2).panel(0, 0, chart(0.0)).panel(0, 1, chart(10.0))
    members = [
        ScaleRef.at((0, column), layer=0, channel=ScaleChannel.POINT_COLOR)
        for column in range(2)
    ]
    page.scale_group(members, mode="domain")
    assert page.get_scale(members[0]) == (0.0, 15.0)
    panel = PanelPath.root().panel(0, 0)
    refs = page.elements(panel=panel)
    added = next(ref for ref in refs if ref.layer_slot == 0)
    with pytest.raises(DataError):
        page.remove_elements([added])
    assert page.elements(panel=panel) == refs
    assert page.get_scale(members[0]) == (0.0, 15.0)
    with pytest.raises(DataError):
        page.replace_element(
            added, Layer(Element.point(), x=[0.0, 1.0], y=[0.5, 1.5])
        )
    assert page.elements(panel=panel) == refs
    assert page.get_scale(members[0]) == (0.0, 15.0)


def test_rect_ref_slot_owner_forwarding_and_rejection():
    inner = Canvas.grid(1, 2).panel(0, 0, Text("L")).reserve(0, 1, min_width=60, min_height=60)
    outer = Canvas.grid(1, 1).subgrid(0, 0, inner).name_panel(0, 0, "inner")
    page = (Canvas.grid(1, 2).size(320, 160)
            .subgrid(0, 0, outer).name_panel(0, 0, "outer")
            .reserve(0, 1, min_width=60, min_height=60))
    named = RectRef.slot(0, 1, owner=PanelPath.root().panel("outer").panel("inner"))
    canon = RectRef.slot(0, 1, owner=PanelPath.root().panel(0, 0).panel(0, 0))
    root = RectRef.slot(0, 1)
    assert named != root
    report = page.layout_report()
    assert report.rect(named) == report.rect(canon) != report.rect(root)
    with pytest.raises(TypeError):
        RectRef.slot(0, 1, owner=(True, 0))
    with pytest.raises(TypeError):
        RectRef.slot(0, 1, "outer")


def test_direct_layer_child_ownership_survives_move_replace_and_remount():
    calls = []

    def mark(label):
        def build(ctx):
            calls.append((label, ctx.source_rows[0]))
            return lp.Element.point(x=ctx.x[0], y=ctx.y[0])

        return lp.Element.custom(build=build).name(label), weakref.ref(build)

    left, a = mark("left")
    right, b = mark("right")
    layer = lp.Layer([left, right], x=[1., 2.], y=[4., 8.], source_rows=[4, 904])
    template = layer.get_elements()[0]
    drawing = lp.Drawing().add(layer)
    closed = drawing.read_element(drawing.element_ref(parent=drawing.element_ref(), name="left"))
    grid = Canvas.grid(1, 1).panel(0, 0, layer)
    page = Canvas.free().panel(grid, name="sheet", rect=(0., 0., 1., 1.)).copy()
    del layer, left, right, drawing, grid
    path = PanelPath.root().panel("sheet").panel(0, 0)
    root = page.element_ref(panel=path)
    first, second = page.elements(parent=root)
    failure = LookupError("target iteration failed")

    def failing_targets():
        yield second
        raise failure

    with pytest.raises(LookupError) as caught:
        page.move_elements(failing_targets(), before=first)
    assert caught.value is failure and page.elements(parent=root) == (first, second)
    page.move_elements((ref for ref in (second,)), before=first)
    assert page.elements(parent=root) == (second, first)
    branch = page.read_element(first)
    new, c = mark("new")
    page.replace_element(second, new)
    del new
    gc.collect()
    assert b() is None and a() is not None and c() is not None
    with pytest.raises(DataError):
        page.remove_elements([first, second])
    page.remove_elements(ref for ref in (first,))
    del closed, template
    gc.collect()
    assert a() is not None and not calls
    page.render()
    assert calls == [("new", 4), ("new", 904)]
    page.remove_elements(root)
    gc.collect()
    assert c() is None
    out = Canvas.grid(1, 1).panel(0, 0, branch).render()
    assert calls[-2:] == [("left", 4), ("left", 904)]
    del branch
    gc.collect()
    assert a() is None and out.encode("svg")


def test_closed_point_keeps_color_but_not_plot_projection_and_retires_edits():
    def mapped():
        def forward(x):
            return x

        scale = ComponentColorScale.table(
            [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
            normalizations=(Normalization.function(forward, lambda x: x), None),
        )
        return ColorChannel.components([[0., 1.], [1., 0.]], scale), weakref.ref(forward)

    axis, projection = _scale()
    original, a = mapped()
    plot = scatter(x=[1., 2.], y=[3., 4.]).source_rows([4, 904]).x_scale(axis)
    point = plot.element_ref(parent=plot.element_ref(), role=ElementRole.POINT)
    plot.edit_elements(point, point_color=original)
    item = plot.read_element(point)
    page = Canvas.free().panel(item, name="points", rect=(0., 0., 1., 1.))
    del plot, item, axis, original
    gc.collect()
    assert projection() is None and a() is not None
    ref = page.element_ref()
    assert ref.layer_slot is None
    y, = page.data_roles(target=ref, role=DataRole.Y)
    assert y.reference.owner == ref
    values = page.data(y.reference)
    assert list(values) == [3., 4.] and values.source_rows == (4, 904)
    page.edit_elements((target for target in (ref.row_id(904),)), point_color="#f41a53")
    page.render()
    props = page.element_properties(ref).point_color
    replacement, b = mapped()
    page.edit_elements(ref, point_color=replacement)
    del replacement
    gc.collect()
    assert a() is not None and b() is not None
    del props
    gc.collect()
    assert a() is None
    page.replace_element(ref, lp.Element.point(x=3., y=4.))
    gc.collect()
    assert b() is None
    with pytest.raises(DataError):
        page.element_info(ref)


@pytest.mark.parametrize("family", ["heatmap", "coefficient", "waterfall"])
def test_direct_primary_keeps_numeric_marks_through_readback_and_remount(family):
    calls = []

    def prepare():
        def labels(context):
            label = context.format_builtin()
            calls.append(label)
            return label

        fmt = lp.NumericFormat.value_function(labels)
        if family == "heatmap":
            plot = lp.heatmap(grid=[[1., 2.], [3., 4.]]).annotations(True).cell_value_format(fmt)
        elif family == "coefficient":
            plot = (lp.coefficient(term=["A", "B"], estimate=[1., 2.])
                    .estimate_labels(True).estimate_label_format(fmt))
        else:
            plot = lp.waterfall(category=["A", "B"], delta=[1., 2.], base=0.).total_format(fmt)
        plot.size(950, 730).render()
        owner = Canvas.grid(1, 1).panel(0, 0, plot)
        layer = owner.read_element(owner.element_ref(LayerSlot.PRIMARY))
        return Canvas.grid(1, 1).size(950, 730).panel(0, 0, layer), weakref.ref(labels)

    page, formatter = prepare()
    expected = calls.copy()
    assert expected
    calls.clear()
    gc.collect()
    assert formatter() is not None
    page.render()
    assert calls == expected
    snapshot = page.read_element(page.element_ref())
    del page
    gc.collect()
    assert formatter() is not None
    calls.clear()
    remount = Canvas.grid(1, 1).size(950, 730).panel(0, 0, snapshot)
    del snapshot
    gc.collect()
    output = remount.render()
    assert calls == expected
    del remount
    gc.collect()
    assert formatter() is None and output.encode("svg")


def test_direct_primary_panel_freezes_only_inherited_projection():
    from lichtung_plot.coordinates import TickGeneration

    def prepare():
        def ticks(_ctx):
            return [1., 2.]

        def extra(_ctx):
            raise AssertionError("sibling was not mounted")

        axis, scale_ref = _scale()
        # Both axis declarations share a projection key in the panel index.
        plot = (scatter(x=[1., 2.], y=[2., 3.]).x_scale(axis).y_scale(axis)
                .x_tick_generation(TickGeneration.function(ticks))
                .y_tick_generation(TickGeneration.function(ticks))
                .add(lp.Layer([lp.Element.custom(build=extra)], x=[1.], y=[1.])))
        owner = Canvas.grid(1, 1).panel(0, 0, plot)
        layer = owner.read_element(owner.element_ref(LayerSlot.PRIMARY))
        return Canvas.grid(1, 1).panel(0, 0, layer), scale_ref, weakref.ref(ticks), weakref.ref(extra)

    page, projection, ticks, sibling = prepare()
    gc.collect()
    assert projection() is not None and ticks() is None and sibling() is None
    root = page.element_ref()
    frame = page.render_for_picking()
    page.replace_element(root, lp.Layer([lp.Element.point()], x=[1., 2.], y=[3., 4.]))
    gc.collect()
    assert projection() is not None
    assert frame.project(1., 2., panel=PanelPath.root().panel(0, 0))
    del frame
    gc.collect()
    assert projection() is None
