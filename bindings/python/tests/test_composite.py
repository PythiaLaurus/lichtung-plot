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


def test_direct_authored_guide_compose_callbacks_slots_and_recipe_rejection():
    import lichtung_plot as lp
    from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
    from lichtung_plot.layout import PanelPath
    from lichtung_plot.scales import ColorDomain, ContinuousColorScale
    from lichtung_plot.text import TextTarget

    scale = ContinuousColorScale.sequential(domain=ColorDomain(0.0, 10.0))
    out = compose(LegendGroup.colorbar(scale, title="Scale"), []).output
    assert out.text_metrics(TextTarget.guide_title(0)).visible_bounds is not None
    assert out.text_metrics(TextTarget.guide_number(0, 0)).visible_bounds is not None

    calls = []

    def build():
        calls.append(1)
        return lp.Element.rect(-4.0, -3.0, 8.0, 6.0).fill(
            lp.style.Paint.solid(lp.Color(20, 40, 60))
        )

    callback = weakref.ref(build)
    symbol = LegendSymbol.build(build)
    group = LegendGroup.entries([LegendEntry("sample", symbol)])
    comp = compose(Legend.groups([group]), [Placement(symbol, at=(80.0, 8.0)),
                                           Placement(group, at=(8.0, 90.0))])
    assert calls == [1]
    assert comp.encode("svg", preserve_text=True).count(b">sample</text>") == 2

    pub = lp.Theme.publication()
    guides = pub.typography.guides
    theme = pub.copy_with(typography=pub.typography.copy_with(
        guides=guides.copy_with(legend_label=guides.legend_label.copy_with(color=lp.Color.hex("#DD2222")))
    ))
    page = Canvas.grid(1, 2).size(400, 160).theme(theme).panel(0, 0, group)
    page.reserve(0, 1, min_width=120, min_height=80)
    page.panel(Placement(group, slot=(0, 1)))
    rendered = page.render()
    assert calls == [1, 1]
    svg = rendered.encode("svg", preserve_text=True)
    assert svg.count(b">sample</text>") == 2 and b"#DD2222" in svg

    with pytest.raises(lp.DataError, match="unsupported"):
        Placement(group, at=(0.0, 0.0)).get_recipe()
    with pytest.raises(lp.DataError, match="projection_from"):
        comp.compose(Placement(group, at=(0.0, 0.0), projection_from=PanelPath.root()))
    del build, symbol, group, page
    gc.collect()
    assert callback() is None

    class Failure(Exception):
        pass

    state = {"attempts": 0, "inner": None, "active": False, "calls": 0}

    def reentrant():
        state["calls"] += 1
        if state["attempts"] == 0:
            state["attempts"] = 1
            raise Failure("retry")
        if not state["active"]:
            state["active"] = True
            try:
                state["inner"].render()
            finally:
                state["active"] = False
        return lp.Element.rect(-2.0, -2.0, 4.0, 4.0).fill(
            lp.style.Paint.solid(lp.Color(1, 2, 3))
        )

    re_symbol = LegendSymbol.build(reentrant)
    re_group = LegendGroup.entries([LegendEntry("re", re_symbol)])
    state["inner"] = Canvas.grid(1, 1).size(160, 100).panel(0, 0, re_group)
    base = solid(100, 60, "white")
    with pytest.raises(Failure) as caught:
        base.compose(Placement(re_group, at=(4.0, 4.0)))
    assert caught.value.args == ("retry",)
    compose(Legend.groups([re_group]), [Placement(re_symbol, at=(8.0, 8.0))])
    assert state["calls"] == 3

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
        "recipe_version='0.5.0'\n"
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
