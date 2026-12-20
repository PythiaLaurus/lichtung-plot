"""Normal Python composition entry points share the frozen native scene."""

import gc
import struct
import weakref
import xml.etree.ElementTree as ET

import pytest

from lichtung_plot import Canvas, NumericFormat, compose, scatter
from lichtung_plot.composition import ImageAsset, Placement


def solid(width, height, color):
    return ImageAsset.from_svg_bytes(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<rect width="{width}" height="{height}" fill="{color}"/></svg>'.encode()
    )


def test_flat_chain_origin_shared_entry_points_and_png_defaults(tmp_path):
    source = tmp_path / "base.svg"
    source.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="60">'
        '<rect width="100" height="60" fill="white"/></svg>'
    )
    first = compose(source, solid(20, 10, "red"),
                    box=(-20, -10, 20, 10), expand_canvas=True)
    source.unlink()
    assert first.base_origin_in_output == (20, 10)
    assert (first.width, first.height) == (120, 70)
    mark = solid(8, 8, "blue")
    second = first.compose(mark, at=(0, 0))
    other = first.output.compose(Placement(mark, at=(0, 0)))
    assert second.base_origin_in_output == other.base_origin_in_output == (20, 10)
    assert second.encode("svg") == other.encode("svg")
    path = tmp_path / "default.png"
    second.png(path)
    assert struct.unpack(">II", path.read_bytes()[16:24]) == (120, 70)
    second.output.png(path)
    assert struct.unpack(">II", path.read_bytes()[16:24]) == (375, 219)
    with pytest.raises(TypeError):
        second.compose([Placement(mark, at=(0, 0))], at=(0, 0))

    page = Canvas.grid(1, 1).size(260, 160).panel(0, 0, second)
    assert page.render().width == 260


def test_place_point_axes_converts_mixed_components_and_rejects_booleans():
    import numpy as np
    from lichtung_plot.layout import PlacePoint, RectRef

    viewport = RectRef.viewport()
    assert PlacePoint.axes(12, 60) == PlacePoint.xy(12., 60.)
    PlacePoint.axes(viewport.x(0.5), 20.).offset(3., -4.)
    PlacePoint.axes(12., viewport.y(0.5)).offset(3., -4.)
    for bad in (True, np.bool_(True), "12"):
        with pytest.raises(TypeError):
            PlacePoint.axes(bad, 20.)


def test_placement_captures_actual_owner_and_pins_callbacks():
    plot = scatter(x=[0, 1, 2], y=[2, 1, 2]).size(520, 360).title("Captured")

    class Formatter:
        def __init__(self, owner):
            self.owner = owner

        def __call__(self, context):
            return context.format_builtin()

    formatter = Formatter(plot)
    plot.x_tick_format(NumericFormat.value_function(formatter))
    plot_ref = weakref.ref(plot)
    callback_ref = weakref.ref(formatter)
    placement = Placement(plot, slot=(0, 0))
    plot.title("Edited later")
    page = Canvas.grid(1, 1).size(620, 460).reserve(0, 0, min_width=520, min_height=360)
    page.panel(placement)
    del plot, formatter, placement
    gc.collect()
    assert plot_ref() is not None and callback_ref() is not None
    frozen = page.render()
    del page
    gc.collect()
    assert plot_ref() is None and callback_ref() is None
    svg = frozen.encode("svg", preserve_text=True).decode()
    assert ">Captured</text>" in svg
    assert "Edited later" not in svg


def test_projected_point_retains_only_effective_callbacks():
    from lichtung_plot.coordinates import AxisScale

    def pair():
        def fwd(v):
            return v * v if v >= 0 else -(v * v)
        def inv(v):
            return v ** 0.5 if v >= 0 else -((-v) ** 0.5)
        return AxisScale.function(fwd, inv), weakref.ref(fwd)

    old, old_ref = pair()
    plot = scatter(x=[1., 7.], y=[1., 2.]).x_limits(1., 7.).axis_in("x", scale=old)
    del old
    plot = plot.axis_in("x", scale="linear")
    out = plot.render()
    del plot; gc.collect()
    assert old_ref() is None
    del out

    base, base_ref = pair(); a, a_ref = pair(); b, b_ref = pair()
    plot = (scatter(x=[1., 2., 3., 4.], y=[1., 2., 3., 4.])
            .facet_column(["A", "A", "B", "B"])
            .x_scale(base)
            .axis_in("x", facet="A", scale=a)
            .axis_in("x", facet="B", scale=b))
    frame = plot.render_for_picking()
    out = frame.output
    del plot, frame, base, a, b
    gc.collect()
    assert base_ref() is None and a_ref() is not None and b_ref() is not None
    del out; gc.collect()
    assert a_ref() is None and b_ref() is None

    for facets, g_effective in ((["A", "A", "B", "B"], False),
                                (["A", "A", "B", "B", "C", "C"], True)):
        values = [float(i) for i in range(1, len(facets) + 1)]
        g, g_ref = pair(); a, a_ref = pair(); b, b_ref = pair()
        plot = (scatter(x=values, y=values).facet_column(facets)
                .x_limits(1., float(len(facets)))
                .axis_in("x", scale=g)
                .axis_in("x", facet="A", scale=a)
                .axis_in("x", facet="B", scale=b))
        out = plot.render()
        del plot, g, a, b
        gc.collect()
        assert (g_ref() is not None) is g_effective
        assert a_ref() is not None and b_ref() is not None
        del out; gc.collect()
        assert g_ref() is None and a_ref() is None and b_ref() is None


def test_direct_authored_guide_python_roots_reentry_and_shared_sources():
    import lichtung_plot as lp
    from lichtung_plot.composition import CompositionPlan, Placement, compose
    from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol

    calls = []

    def source():
        state = {"active": False}
        def build():
            calls.append("inner" if state["active"] else "outer")
            if not state["active"]:
                state["active"] = True
                try:
                    inner = compose(state["entry"], [])
                finally:
                    state["active"] = False
                assert b">independent</text>" in inner.encode("svg", preserve_text=True)
            return lp.Element.rect(-3.0, -4.0, 6.0, 8.0).fill(lp.Color(239, 25, 78)).stroke(False)
        symbol = LegendSymbol.build(build)
        state["entry"] = LegendEntry("independent", symbol)
        group = LegendGroup.entries([state["entry"]])
        base = Canvas.grid(1, 2).size(420, 180).panel(0, 0, group).reserve(0, 1, min_width=190, min_height=85)
        base.panel(Placement(group, slot=(0, 1)))
        page = Canvas.grid(1, 1).size(460, 220).panel(0, 0, base)
        plan = CompositionPlan(page, [Placement(group, at=(0.0, 0.0))]).then(
            [Placement(state["entry"], at=(40.0, 40.0)), Placement(symbol, at=(65.0, 30.0))]
        )
        return plan, weakref.ref(build)
    plan, callback = source()
    gc.collect()
    assert callback() is not None
    frozen = plan.compose()
    svg = frozen.encode("svg", preserve_text=True)
    assert calls == ["outer", "inner"] and svg.count(b">independent</text>") == 4
    del plan
    gc.collect()
    assert callback() is None
    assert frozen.encode("png") and calls == ["outer", "inner"]

def test_projected_point_propagates_exception_and_reentrant_compose():
    from lichtung_plot.coordinates import AxisScale
    from lichtung_plot.layout import PlacePoint

    class Outer(RuntimeError):
        pass

    class Inner(ValueError):
        pass

    outer_error, inner_error = Outer("outer"), Inner("inner")
    state = {"mode": "ok", "out": None}
    caught = []

    def fwd(v):
        mode = state["mode"]
        if mode == "outer":
            raise outer_error
        if mode != "inner":
            if mode.startswith("reenter"):
                state["mode"] = "inner"
                try:
                    state["out"].compose(solid(4, 4, "#ff0000"),
                                         at=PlacePoint.project((1., 1.)))
                except Inner as error:
                    caught.append(error)
                finally:
                    state["mode"] = "outer" if mode == "reenter_fail" else "ok"
            if mode == "reenter_fail":
                raise outer_error
            return v
        raise inner_error

    def inv(v):
        return v

    plot = scatter(x=[0., 2.], y=[0., 2.]).x_scale(AxisScale.function(fwd, inv))
    out = plot.render_with_results().output
    del plot
    state["out"] = out
    for mode in ("outer", "reenter_ok", "reenter_fail"):
        state["mode"] = mode
        try:
            out.compose(solid(4, 4, "#ff0000"), at=PlacePoint.project((1., 1.)))
        except Outer as error:
            assert error is outer_error
        else:
            assert mode == "reenter_ok"
    assert len(caught) == 2 and all(error is inner_error for error in caught)


def test_projected_secondary_axis_callbacks_lifetime_and_exception_identity():
    from lichtung_plot.coordinates import AxisRef, SecondaryAxis, UnitTransform
    from lichtung_plot.layout import PlacePoint

    calls, armed = [], {"raise": False}
    boom = LookupError("inverse failure")

    def forward(v):
        return v * 3 + 7

    def inverse(v):
        calls.append(v)
        if armed["raise"] and v == 19.0:
            raise boom
        return (v - 7) / 3

    axis = SecondaryAxis.converted("top", UnitTransform.function(forward, inverse))
    plot = (scatter(x=[1., 11.], y=[1., 9.]).x_limits(1., 11.).y_limits(1., 10.)
            .secondary_axis(axis).size(420, 300))
    out = plot.render()
    ref = weakref.ref(inverse)
    top = AxisRef.secondary("top", 0)
    pin = PlacePoint.project((19., 10.), x_axis=top, y_axis="y")
    assert pin.x_axis == top and pin.y_axis == AxisRef.y()
    assert PlacePoint.project((19., 10.)).x_axis is None
    del plot, axis, forward, inverse
    gc.collect()
    assert ref() is not None
    calls.clear()
    mark = solid(4, 4, "#00ff00")
    result = out.compose(mark, at=pin)
    assert calls == [19.0]
    armed["raise"] = True
    with pytest.raises(LookupError) as caught:
        out.compose(mark, at=pin)
    assert caught.value is boom
    del caught
    armed["raise"] = False
    boom.__traceback__ = None
    derived = result.compose(mark, at=pin)
    assert calls == [19.0, 19.0, 19.0]
    assert derived.encode("png")
    del out, result, derived
    gc.collect()
    assert ref() is None


def test_projected_point_python_protocols_ambiguity_and_readback():
    import datetime as dt
    from decimal import Decimal
    from fractions import Fraction
    from zoneinfo import ZoneInfo
    import numpy as np
    from lichtung_plot import DataError
    from lichtung_plot.coordinates import DataCoordinate, DataPosition
    from lichtung_plot.data import Duration, LocalTimestamp
    from lichtung_plot.layout import PanelPath, PlacePoint

    calls, boom = [], RuntimeError("custom")
    Num = type("Num", (), {"__float__": lambda self: calls.append("f") or 1.25})
    Idx = type("Idx", (), {"__index__": lambda self: calls.append("i") or 2})
    class Bad:
        def __float__(self): raise boom
    SubDate = type("SubDate", (dt.date,), {"__float__": lambda self: 9.0})

    ref = PlacePoint.project(DataPosition(x=DataCoordinate.numeric(1.25), y=DataCoordinate.numeric(2.0)))
    assert PlacePoint.project((Decimal("1.25"), Fraction(8, 4))) == ref
    assert PlacePoint.project((Num(), Idx())) == ref and calls == ["f", "i"]
    with pytest.raises(RuntimeError) as caught:
        PlacePoint.project((Bad(), 2.0))
    assert caught.value is boom

    ny, panel = ZoneInfo("America/New_York"), PanelPath.root().panel("P")
    f0, f1 = (dt.datetime(2024, 11, 3, 1, 30, tzinfo=ny, fold=f) for f in (0, 1))
    pt = PlacePoint.project((f1, Duration(13)), panel=panel).offset(5.0, -3.0)
    assert pt != PlacePoint.project((f0, Duration(13)), panel=panel).offset(5.0, -3.0)
    pos, read_panel = pt.projected_target
    assert read_panel == panel and pt.get_offset() == (5.0, -3.0)
    assert (pos.x.value.fold, pos.x.value.offset_seconds, pos.y.value.nanoseconds) == (1, -18000, 13)
    kp, _ = PlacePoint.project((DataCoordinate.key((1 << 80) + 1), DataCoordinate.key_series((True, 1), False))).projected_target
    assert kp.x.value == (1 << 80) + 1 and type(kp.x.value) is int and kp.y.value[1] is False
    assert [type(v) for v in kp.y.value[0]] == [bool, int] and PlacePoint.project((DataCoordinate.key(1), "1")) != PlacePoint.project((1, "1"))

    for bad in (True, np.bool_(True), (True, 1), dt.datetime(2024, 1, 1, 12, 0),
                LocalTimestamp(dt.date(2024, 1, 1), 12, 0, 0), np.timedelta64(1, "s"), SubDate(2024, 1, 1)):
        with pytest.raises(TypeError):
            PlacePoint.project((bad, 1.0))
    with pytest.raises(DataError):
        PlacePoint.project((float("nan"), 1.0))


def test_projected_text_position_passes_through_and_reads_back_original():
    from lichtung_plot import DataError
    from lichtung_plot.coordinates import DataCoordinate, DataPosition
    from lichtung_plot.layout import PanelPath, PlacePoint
    from lichtung_plot.text import TextCoordinate, TextPosition

    position = TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(10.0)),
        y=TextCoordinate.figure_fraction(0.75),
    )
    panel = PanelPath.root().panel("overview")
    point = PlacePoint.project(position, panel=panel).offset(6.0, -4.0)
    target, read_panel = point.projected_target
    assert type(target) is TextPosition and target == position
    assert read_panel == panel and point.get_offset() == (6.0, -4.0)
    scientific, _ = PlacePoint.project((10.0, 6.0)).projected_target
    assert type(scientific) is DataPosition
    with pytest.raises(DataError):
        PlacePoint.project(TextPosition.corner("top_left"))


def test_external_output_projection_supplier_keeps_only_needed_callbacks_until_frozen():
    from lichtung_plot import Color, Element, Layer
    from lichtung_plot.coordinates import AxisScale
    from lichtung_plot.layout import PanelPath

    failure = ValueError("supplier rejected")
    state = {"fail": False}
    calls = []

    def make_supplier():
        def x(v):
            calls.append(v)
            if state["fail"]:
                raise failure
            return v * v

        def other(v):
            return v + 1.

        chart = (scatter(x=[1., 10.], y=[1., 100.])
                 .x_limits(1., 10.).y_limits(0., 100.).x_reversed()
                 .x_scale(AxisScale.function(x, lambda v: v ** 0.5)))
        other_plot = scatter(x=[2., 3.], y=[0., 4.]).x_scale(
            AxisScale.function(other, lambda v: v - 1.))
        src = (Canvas.grid(1, 2).size(1380, 620)
               .panel(0, 0, Canvas.grid(1, 1).panel(0, 0, chart).name_panel(0, 0, "survey"))
               .name_panel(0, 0, "ref")
               .panel(0, 1, other_plot).name_panel(0, 1, "survey").render())
        return src, weakref.ref(x), weakref.ref(other)

    src, x_ref, other_ref = make_supplier()
    path = PanelPath.root().panel("ref").panel("survey")
    layer = Layer([Element.point()], x=[2.], y=[20.], point_color=Color(235, 7, 91))
    placed = Placement(layer, box=(31., 39., 594., 360.),
                       projection_from=(src, path), fit="fill")
    del src
    gc.collect()
    assert x_ref() is not None and other_ref() is None
    paper = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="780" height="480">'
        b'<rect width="780" height="480" fill="lime"/></svg>')
    state["fail"] = True
    try:
        paper.compose([placed])
    except ValueError as error:
        assert error is failure
    else:
        raise AssertionError("supplier exception did not propagate")
    failure.__traceback__ = None
    state["fail"] = False
    out = paper.compose([placed])
    del placed
    gc.collect()
    assert x_ref() is None
    calls.clear()
    assert out.encode("svg")
    assert calls == []


def test_selected_content_axes_retain_supplier_roots_and_explicit_bindings():
    import gc
    import weakref
    from lichtung_plot import Color, Element, Layer
    from lichtung_plot.coordinates import AxisRef, AxisScale, SecondaryAxis, UnitTransform
    from lichtung_plot.layout import PanelPath

    paper = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="350" height="280">'
        b'<rect width="350" height="280" fill="lime"/></svg>')
    boom = LookupError("selected content axis failed")
    armed, calls = [False], []
    primary_fwd = lambda v: v
    primary_inv = lambda v: v
    selected_fwd = lambda v: (
        calls.append(v),
        (_ for _ in ()).throw(boom) if armed[0] and v == 3. else v * v,
    )[1]
    selected_inv = lambda v: v ** 0.5
    other_fwd = lambda v: v
    other_inv = lambda v: v
    callbacks = (primary_fwd, primary_inv, selected_fwd, selected_inv, other_fwd, other_inv)
    chart = (scatter(x=[1., 9.], y=[1., 9.]).x_limits(1., 10.).y_limits(1., 10.)
             .x_scale(AxisScale.function(primary_fwd, primary_inv))
             .secondary_axis(SecondaryAxis.independent(
                 "top", limits=(1., 10.), scale=AxisScale.function(selected_fwd, selected_inv)))
             .secondary_axis(SecondaryAxis.converted(
                 "top", UnitTransform.function(other_fwd, other_inv))))
    out = Canvas.grid(1, 1).panel(0, 0, chart).name_panel(0, 0, "src").render()
    path = PanelPath.root().panel("src")
    top = AxisRef.secondary("top", 0)
    point = Layer([Element.point()], x=[3.], y=[3.], point_color=Color(250, 13, 117))
    explicit = Layer([Element.point()], x=[3.], y=[3.], x_axis=top,
                     point_color=Color(250, 13, 117))
    selected = Placement(point, box=(20., 20., 300., 200.), projection_from=(out, path),
                         x_axis=top, fit="fill")
    bound = Placement(explicit, box=(20., 20., 300., 200.), projection_from=(out, path),
                      fit="fill")
    refs = [weakref.ref(f) for f in callbacks]
    del out, chart, point, explicit, callbacks
    del primary_fwd, primary_inv, selected_fwd, selected_inv, other_fwd, other_inv
    gc.collect()
    assert [ref() is not None for ref in refs] == [False, False, True, True, False, False]

    armed[0] = True
    with pytest.raises(LookupError) as caught:
        paper.compose([selected])
    assert caught.value is boom
    del caught
    armed[0] = False
    boom.__traceback__ = None
    calls.clear()
    result = paper.compose([selected])
    bound_result = paper.compose([bound])
    assert 3. in calls
    for image in (result, bound_result):
        px = image.pixels()
        data = px.view.cast("B")
        assert any(tuple(data[y * px.stride + 4 * x : y * px.stride + 4 * x + 3])
                   == (250, 13, 117) for x in range(40, 48) for y in range(171, 180))
    calls.clear()
    assert result.encode("svg") and bound_result.encode("svg") and calls == []
    del selected, bound, result, bound_result, paper
    gc.collect()
    assert all(ref() is None for ref in refs)


def test_direct_text_and_text_panel_compose_bind_and_recipe(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.layout import PanelPath, TextPanel
    from lichtung_plot.recipe import Recipe

    base = lp.Theme.publication()
    body = base.typography.composition.body
    text = lp.Text.math(
        "x_1", alt="ratio", style=body.copy_with(color=lp.Color.hex("#112233")))
    asset = ImageAsset.from_svg_bytes(
        b"<svg xmlns='http://www.w3.org/2000/svg' width='200' height='100'>"
        b"<rect width='200' height='100' fill='white'/></svg>")
    placed = Placement(text, at=(12, 8), width=120)
    encoded = asset.compose([placed]).encode("svg", preserve_text=True)
    assert b'aria-label="ratio"' in encoded and b"#112233" in encoded
    panel = asset.compose(TextPanel("Head", "Body"), at=(4, 4))
    assert panel.encode("svg", preserve_text=True).decode().count("<text ") == 2
    path = tmp_path / "placed.toml"
    placed.recipe(path)
    assert asset.compose(Recipe.read(path).placements()).encode(
        "svg", preserve_text=True) == encoded
    slot_color = "#DD2222"
    custom_body = body.copy_with(color=lp.Color.hex(slot_color))
    composition = base.typography.composition.copy_with(body=custom_body)
    custom = base.copy_with(
        typography=base.typography.copy_with(composition=composition))
    page = Canvas.grid(1, 1).size(220, 140).theme(custom).reserve(
        0, 0, min_width=180, min_height=100)
    page.panel(Placement(lp.Text("slot"), slot=(0, 0)))
    out = page.render()
    bind = tmp_path / "bind.toml"
    bind.write_text(
        "recipe_version='0.7.0'\n"
        "[bindings.page]\n[bindings.note]\n[bindings.panel]\n"
        "[base]\nfrozen={binding='page'}\n"
        "[[placements]]\nnative={binding='note'}\nat=[4,4]\n"
        "[[placements]]\nnative={binding='panel'}\nat=[4,40]\n"
    )
    plan = Recipe.read(bind).composition({
        "page": out,
        "note": lp.Text("bound"),
        "panel": TextPanel("Heading", "Body"),
    })
    bound = plan.compose().encode("svg", preserve_text=True).decode()
    assert all(term in bound for term in ("bound", "Heading", "Body"))
    composed = out.compose(lp.Text("independent"), at=(10, 10)).encode(
        "svg", preserve_text=True).decode()
    fills = {
        node.text: node.attrib.get("fill")
        for node in ET.fromstring(composed).iter(
            "{http://www.w3.org/2000/svg}text")
    }
    assert fills["slot"] == slot_color
    publication = body.color
    assert fills["independent"] == (
        f"#{publication.red:02X}{publication.green:02X}{publication.blue:02X}")
    with pytest.raises(lp.DataError, match="projection_from"):
        asset.compose(Placement(
            lp.Text("x"), at=(0, 0), projection_from=PanelPath.root()))


def test_composition_plan_render_for_picking_mapping_cancel_and_retry():
    import lichtung_plot as lp
    from lichtung_plot.composition import CompositionPlan
    from lichtung_plot.errors import CancelledError
    from lichtung_plot.operation import CancelToken

    failure = LookupError("composition pick formatter failed")
    armed = True

    def formatter(context):
        if armed:
            raise failure
        return context.format_builtin()

    base = (scatter(x=[1.], y=[1.]).x_limits(0., 2.).y_limits(0., 2.)
            .size(200, 140).point_alpha(fixed=1.)
            .x_tick_format(NumericFormat.value_function(formatter)))
    mark = lp.Element.rect(0., 0., 16., 16.).fill(lp.Color(255, 0, 0)).stroke(False)
    plan = CompositionPlan(base, [Placement(mark, at=(4., 4.))])
    with pytest.raises(LookupError) as caught:
        plan.render_for_picking()
    assert caught.value is failure
    del caught
    failure.__traceback__ = None
    armed = False
    cancelled = CancelToken()
    cancelled.cancel()
    with pytest.raises(CancelledError):
        plan.render_for_picking(cancel=cancelled)
    frame = plan.render_for_picking(cancel=CancelToken())
    base_hit = frame.hit_test(*frame.project(1., 1.))[0]
    placed_hit = frame.hit_test(8., 8.)[0]
    assert base_hit.placement_index is None
    assert placed_hit.placement_index == placed_hit.element.placement_index == 0
    for owner in (placed_hit.element, placed_hit):
        with pytest.raises(AttributeError):
            owner.placement_index = 1


def test_composition_plan_pick_frame_releases_placement_transform_after_plan():
    from lichtung_plot.composition import CompositionPlan
    from lichtung_plot.coordinates import AxisScale

    def scale():
        def identity(value):
            return value

        return AxisScale.function(identity, identity), weakref.ref(identity)

    base_scale, base_ref = scale()
    placed_scale, placed_ref = scale()
    base = (scatter(x=[1., 2.], y=[1., 2.]).x_limits(0., 3.).y_limits(0., 3.)
            .size(200, 140).x_scale(base_scale))
    placed = scatter(x=[1., 2.], y=[1., 2.]).size(160, 120).x_scale(placed_scale)
    plan = CompositionPlan(base, [Placement(placed, at=(8., 8.))])
    del base, placed, base_scale, placed_scale
    gc.collect()
    assert base_ref() is not None and placed_ref() is not None
    frame = plan.render_for_picking()
    del plan
    gc.collect()
    assert placed_ref() is None and base_ref() is not None
    inverse = frame.unproject(*frame.project(2., 2.))
    assert inverse.kind == "unique" and inverse.point == pytest.approx((2., 2.), abs=1e-3)
    out = frame.output
    del frame
    gc.collect()
    assert base_ref() is not None and out.encode("svg")
    del out
    gc.collect()
    assert base_ref() is None


def test_projected_quantities_retain_units_and_replay_on_another_target(tmp_path):
    from lichtung_plot import DataError
    from lichtung_plot.layout import PanelPath, PlacePoint
    from lichtung_plot.recipe import Recipe
    from lichtung_plot.units import Quantity, Unit, UnitRegistry

    plot = (scatter(x=[0., 20.], y=[0., 10.]).x_unit("mm").y_unit("mm")
            .x_limits(0., 20.).y_limits(0., 10.).x_target_unit("cm"))
    frozen = plot.render()
    updated = plot.x_target_unit("m").render()
    panel = PanelPath.root()
    pitch = UnitRegistry.standard().define("pitch_size", Quantity(0.5, "mm")).parse("pitch_size")
    mark = solid(8, 8, "#f113e2")
    pin = PlacePoint.project((Quantity(20., pitch), Quantity(5., "mm")), panel=panel).offset(9., -6.)
    assert pin.projected_units == (pitch, Unit("mm"))
    position, owner = pin.projected_target
    assert (position.x.value, position.y.value, owner) == (20., 5., panel)
    assert (position.x.unit, position.y.unit) == pin.projected_units
    assert PlacePoint.project(position, panel=owner).offset(9., -6.) == pin
    assert PlacePoint.project((1., Quantity(5., "mm"))).projected_units == (None, Unit("mm"))
    assert PlacePoint.project((Quantity(10., "mm"), 5.)).projected_units == (Unit("mm"), None)
    assert PlacePoint.xy(1., 2.).projected_units == (None, None)
    placed = Placement(mark, at=pin, anchor="center")
    path = tmp_path / "physical-pin.toml"
    placed.recipe(path)
    loaded = Recipe.read(path).placements({"placement_0_asset": mark})
    for output, x in ((frozen, 1.), (updated, 0.01)):
        raw = PlacePoint.project((x, 5.), panel=panel).offset(9., -6.)
        expected = output.compose(mark, at=raw, anchor="center").encode("png", scale=1)
        assert output.compose([placed]).encode("png", scale=1) == expected
        assert output.compose(loaded).encode("png", scale=1) == expected
    with pytest.raises(DataError, match="projected x"):
        frozen.compose(mark, at=PlacePoint.project((Quantity(1., "s"), 5.)))


def test_spectral_projection_uses_the_frozen_axis_relation_for_pins_and_layers():
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole
    from lichtung_plot.elements import LayerSlot
    from lichtung_plot.layout import PanelPath, PlacePoint, RectRef
    from lichtung_plot.units import Equivalency, Quantity

    panel = PanelPath.root()
    plot = (scatter(x=[400., 800.], y=[0., 10.]).x_unit("nm")
            .x_limits(400., 800.).y_limits(0., 10.)
            .x_target_unit("Hz", equivalency=Equivalency.spectral()))
    frozen = plot.render()
    plot.x_target_unit(None)
    frequency = 599_584_916_000_000.
    mark = solid(8, 8, "#f113e2")
    pin = PlacePoint.project((Quantity(500., "nm"), 5.))
    expected = frozen.compose(mark, at=PlacePoint.project((frequency, 5.))).encode("png", scale=1)
    assert frozen.compose(mark, at=pin).encode("png", scale=1) == expected
    hz = PlacePoint.project((Quantity(frequency, "Hz"), 5.))
    assert frozen.compose(mark, at=hz).encode("png", scale=1) == expected
    with pytest.raises(lp.DataError):
        frozen.compose(mark, at=PlacePoint.project((Quantity(0., "nm"), 5.)))
    plain = scatter(x=[frequency / 2, frequency * 2], y=[0., 10.]).x_unit("Hz").render()
    with pytest.raises(lp.DataError):
        plain.compose(mark, at=pin)

    def primary(x, unit):
        source = scatter(x=[x], y=[5.]).x_unit(unit)
        return source.read_element(source.element_ref(LayerSlot.PRIMARY))

    def image(layer, supplier):
        return frozen.compose(layer, box=RectRef.plot_area(panel), projection_from=supplier).encode("png", scale=1)

    assert image(primary(0.5, "µm"), panel) == image(primary(frequency, "Hz"), panel)

    def point(x):
        return lp.Layer(lp.Element.point(), x=x, y=[5.], point_color=lp.Color(235, 7, 91))

    values = lp.line(x=[0.5], y=[5.]).x_unit("µm").data(DataRole.X).numeric()
    assert image(point(values), (frozen, panel)) == image(point([500.]), panel)
    with pytest.raises(lp.DataError):
        image(point(values), (plain, panel))
