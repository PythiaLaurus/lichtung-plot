"""Normal Python composition entry points share the frozen native scene."""

import gc
import struct
import weakref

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


def test_projected_point_nonlinear_callbacks_lifetime_and_recipes(tmp_path):
    import numpy as np
    from lichtung_plot.composition import CompositionPlan
    from lichtung_plot.coordinates import AxisScale, Coordinates, Domain2D
    from lichtung_plot.layout import BoxTarget, PlacePoint
    from lichtung_plot.recipe import Recipe

    for bad in ((True, 1.0), (1.0, np.bool_(False)), (1.0,), [1.0, 2.0]):
        with pytest.raises(TypeError):
            PlacePoint.project(bad)

    def x_fwd(v):
        return (v * v) if v >= 0.0 else -(v * v)

    def x_inv(v):
        return (v ** 0.5) if v >= 0.0 else -((-v) ** 0.5)

    def fmt_x(ctx):
        return ctx.format_builtin()

    def coord_fwd(u, v):
        return u, v + 0.15 * u

    def coord_inv(x, y):
        return x, y - 0.15 * x

    scale_ref = weakref.ref(x_fwd)
    fmt_ref = weakref.ref(fmt_x)
    coord_ref = weakref.ref(coord_fwd)

    plot = (
        scatter(x=[0.0, 1.0, 2.0, 3.0], y=[0.0, 1.0, 2.0, 3.0])
        .size(320, 240)
        .axis_in(
            "x",
            scale=AxisScale.function(x_fwd, x_inv),
            format=NumericFormat.value_function(fmt_x),
        )
        .coordinates(
            Coordinates.curvilinear(
                domain=Domain2D.rect((-20.0, 20.0), (-20.0, 20.0)),
                forward=coord_fwd,
                inverse=coord_inv,
            )
        )
    )
    pick = plot.render_for_picking()
    del plot, x_fwd, x_inv, fmt_x, coord_fwd, coord_inv
    gc.collect()
    assert fmt_ref() is None
    assert scale_ref() is not None and coord_ref() is not None

    expected = pick.project(2.0, 1.5)
    assert expected is not None

    def badge_fwd(v):
        return v

    def badge_inv(v):
        return v

    badge_scale_ref = weakref.ref(badge_fwd)
    badge = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(220, 160).x_scale(
        AxisScale.function(badge_fwd, badge_inv)
    )
    comp = pick.output.compose(
        badge,
        at=PlacePoint.project((2.0, 1.5)).offset(8.0, -6.0),
        anchor="top_left",
        width=220,
        height=160,
    )
    del badge, badge_fwd, badge_inv, pick
    gc.collect()
    assert badge_scale_ref() is None
    assert scale_ref() is not None and coord_ref() is not None

    # Chain on native Composite with mixed corners and TOML recipe round-trip.
    comp2 = comp.compose(
        solid(10, 10, "#0000ff"),
        box=BoxTarget.corners(
            PlacePoint.project((1.0, 1.0)),
            PlacePoint.xy(expected[0] + 18.0, expected[1] + 18.0),
        ),
    )
    mark_img = solid(12, 12, "#00ff00")
    marker = Placement(
        mark_img,
        at=PlacePoint.project((2.0, 1.5)).offset(8.0, -6.0),
        anchor="center",
    )
    recipe_path = tmp_path / "projected_comp.toml"
    CompositionPlan(comp2, [marker]).recipe(recipe_path)
    loaded = Recipe.read(recipe_path)
    bindings = {
        b.name: comp2 if any(r.role == "base.frozen" for r in b.requirements) else mark_img
        for b in loaded.bindings()
    }
    rerun = loaded.run(
        bindings=bindings,
        action="image",
        output=tmp_path / "rerun.svg",
    )
    del comp, comp2, marker, loaded, bindings
    gc.collect()
    assert scale_ref() is not None and coord_ref() is not None

    rgba = np.asarray(rerun.pixels(scale=1.0).view)
    px, py = round(expected[0] + 8.0), round(expected[1] - 6.0)
    r, g, b, a = rgba[py, px].tolist()
    assert (r, g, b, a) == (0, 255, 0, 255)

    # Returned Output from recipe.run retains base projection callbacks for further chaining.
    chained = rerun.compose(solid(6, 6, "#ff0000"), at=PlacePoint.project((2.0, 1.5)))
    assert chained.width == rerun.width
    del rerun, chained
    gc.collect()
    assert scale_ref() is None and coord_ref() is None


def test_projected_point_propagates_python_exception_and_reentrant_compose():
    from lichtung_plot.coordinates import AxisScale
    from lichtung_plot.layout import PlacePoint

    class BoomError(RuntimeError):
        pass

    class InnerError(ValueError):
        pass

    state = {"mode": "normal", "out": None}
    outer_err = BoomError("exact-scale-failure")
    inner_err = InnerError("inner-reentrant-failure")
    caught_inner = []

    def fwd(v):
        mode = state["mode"]
        if mode == "fail":
            raise outer_err
        if mode == "reenter_ok":
            state["mode"] = "inner_fail"
            try:
                state["out"].compose(solid(6, 6, "#ff0000"), at=PlacePoint.project((1.0, 1.0)))
            except InnerError as exc:
                caught_inner.append(exc)
            finally:
                state["mode"] = "normal"
            return v * 2.0
        if mode == "reenter_fail":
            state["mode"] = "inner_fail"
            try:
                state["out"].compose(solid(6, 6, "#ff0000"), at=PlacePoint.project((1.0, 1.0)))
            except InnerError as exc:
                caught_inner.append(exc)
            finally:
                state["mode"] = "normal"
            raise outer_err
        if mode == "inner_fail":
            raise inner_err
        return v * 2.0

    def inv(v):
        return v / 2.0

    plot = scatter(x=[0.0, 2.0], y=[0.0, 2.0]).size(240, 180).x_scale(
        AxisScale.function(fwd, inv)
    )
    rwr = plot.render_with_results()
    out = rwr.output
    del plot, rwr
    gc.collect()

    state["out"] = out
    state["mode"] = "fail"
    with pytest.raises(BoomError) as exc_info:
        out.compose(solid(6, 6, "#ff0000"), at=PlacePoint.project((1.5, 1.5)))
    assert exc_info.value is outer_err

    state["mode"] = "reenter_ok"
    ok_comp = out.compose(solid(6, 6, "#00ff00"), at=PlacePoint.project((1.5, 1.5)))
    assert ok_comp.width == out.width
    assert caught_inner == [inner_err] and caught_inner[0] is inner_err

    caught_inner.clear()
    state["mode"] = "reenter_fail"
    with pytest.raises(BoomError) as exc_info2:
        out.compose(solid(6, 6, "#ff0000"), at=PlacePoint.project((1.5, 1.5)))
    assert exc_info2.value is outer_err
    assert caught_inner == [inner_err] and caught_inner[0] is inner_err

    with pytest.raises(Exception, match="native target output"):
        compose(solid(40, 40, "white"), solid(6, 6, "red"), at=PlacePoint.project((1.0, 1.0)))
