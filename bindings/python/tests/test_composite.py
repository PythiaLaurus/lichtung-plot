"""Python placement conversion, callback ownership and frozen composition."""

import gc
import struct
import weakref
from datetime import datetime
from zoneinfo import ZoneInfo

import numpy as np
import pytest
from lichtung_plot import Canvas, Element, Layer, scatter
from lichtung_plot.composition import CompositionPlan, ImageAsset, Placement
from lichtung_plot.coordinates import AxisRef, AxisScale, SecondaryAxis, UnitTransform
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.text import TextCoordinate, TextPosition


def square(size=8):
    return ImageAsset.from_svg_bytes(
        (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}">'
         '<rect width="100%" height="100%" fill="red"/></svg>').encode()
    )


def test_flat_composite_and_native_output_select_different_png_sampling():
    flat = square().compose([])
    assert struct.unpack(">II", flat.encode("png")[16:24]) == (8, 8)
    assert struct.unpack(">II", flat.output.encode("png")[16:24]) == (25, 25)


def test_numpy_boolean_is_not_a_pixel_coordinate():
    with pytest.raises(TypeError, match="Boolean"):
        PlacePoint.axes(np.bool_(True), 2.)


def test_projected_datetime_retains_the_second_occurrence_in_a_fold():
    later = datetime(2024, 11, 3, 1, 30, tzinfo=ZoneInfo("America/New_York"), fold=1)
    earlier = later.replace(fold=0)
    frame = scatter(x=[earlier, later], y=[1., 3.]).render_for_picking()
    pin = PlacePoint.project((later, 2.))
    position, _ = pin.projected_target
    assert (position.x.value.fold, position.x.value.offset_seconds) == (1, -18000)
    assert frame.project(earlier, 2.)[0] < frame.project(later, 2.)[0]
    _assert_mark(frame.output, pin, frame.project(later, 2.))


def test_projected_text_position_preserves_its_mixed_reference():
    from lichtung_plot.coordinates import DataCoordinate

    position = TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(10.)),
        y=TextCoordinate.figure_fraction(.75),
    )
    pin = PlacePoint.project(position)
    target, _ = pin.projected_target
    assert target == position
    frame = scatter(x=[1., 11.], y=[1., 9.]).render_for_picking()
    _assert_mark(frame.output, pin, (frame.project(10., 1.)[0], frame.output.height * .25))


def _assert_mark(output, pin, expected):
    pixels = np.asarray(output.compose(square(), at=pin).pixels().view)
    x, y = (round(v) + 4 for v in expected)
    assert pixels[y, x].tolist() == [255, 0, 0, 255]


def scale():
    def identity(value):
        return value

    return AxisScale.function(identity, identity), weakref.ref(identity)


def test_facet_overrides_release_the_fully_shadowed_projection():
    base, old = scale()
    local, live = scale()
    plot = (scatter(x=[1., 2.], y=[1., 2.]).facet_column(["A", "B"])
            .x_scale(base).axis_in("x", facet="A", scale=local)
            .axis_in("x", facet="B", scale="linear"))
    out = plot.render()
    del plot, base, local
    gc.collect()
    assert old() is None and live() is not None
    del out
    gc.collect()
    assert live() is None


def test_inner_projection_failure_does_not_replace_the_outer_exception():
    inner = ValueError("inner")
    outer = RuntimeError("outer")
    pin = PlacePoint.project((1., 1.))
    mark = square()
    output = None
    nested = False

    def forward(value):
        nonlocal nested
        if output is None:
            return value
        if nested:
            raise inner
        nested = True
        with pytest.raises(ValueError) as caught:
            output.compose(mark, at=pin)
        assert caught.value is inner
        raise outer

    plot = scatter(x=[0., 2.], y=[0., 2.]).x_scale(AxisScale.function(forward, float))
    output = plot.render()
    with pytest.raises(RuntimeError) as caught:
        output.compose(mark, at=pin)
    assert caught.value is outer


def test_frozen_secondary_pin_keeps_the_inverse_callable_alive():
    def inverse(value):
        calls.append(value)
        return (value - 7) / 3

    calls = []
    ref = weakref.ref(inverse)
    axis = SecondaryAxis.converted("top", UnitTransform.function(lambda v: v * 3 + 7, inverse))
    frame = scatter(x=[1., 11.], y=[1., 9.]).secondary_axis(axis).render_for_picking()
    out, expected = frame.output, frame.project(4., 5.)
    del frame
    del axis, inverse
    gc.collect()
    calls.clear()
    pin = PlacePoint.project((19., 5.), x_axis=AxisRef.secondary("top", 0))
    _assert_mark(out, pin, expected)
    assert calls == [19.]
    del out
    gc.collect()
    assert ref() is None


def test_external_supplier_keeps_only_the_selected_panel_transform():
    chosen, chosen_ref = scale()
    other, other_ref = scale()
    source = (Canvas.grid(1, 2)
              .panel(0, 0, scatter(x=[1., 2.], y=[1., 2.]).x_scale(chosen))
              .panel(0, 1, scatter(x=[1., 2.], y=[1., 2.]).x_scale(other)).render())
    layer = Layer(Element.point(), x=[1.5], y=[1.5])
    placed = Placement(layer, box=(0., 0., 160., 160.),
                       projection_from=(source, PanelPath.root().panel(0, 0)))
    del chosen, other, source
    gc.collect()
    assert chosen_ref() is not None and other_ref() is None
    out = square(160).compose([placed])
    del placed
    gc.collect()
    assert chosen_ref() is None
    assert np.asarray(out.pixels().view)[80, 80].tolist() != [255, 0, 0, 255]


def test_pick_frame_retains_base_transform_but_releases_the_placed_transform():
    primary, base_ref = scale()
    overlay, placed_ref = scale()
    base = scatter(x=[1., 2.], y=[1., 2.]).x_scale(primary).size(260, 200)
    placed = scatter(x=[1., 2.], y=[1., 2.]).x_scale(overlay).size(200, 140)
    frame = CompositionPlan(base, [Placement(placed, at=(8., 8.))]).render_for_picking()
    del base, placed, primary, overlay
    gc.collect()
    assert placed_ref() is None and base_ref() is not None
    (hit,) = frame.hit_test(*frame.project(2., 2.))
    assert (hit.data_position.x.value, hit.data_position.y.value) == (2., 2.)
    del frame
    gc.collect()
    assert base_ref() is None
