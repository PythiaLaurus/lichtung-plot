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


def test_projected_point_typed_inputs_readback_corners_and_errors(tmp_path):
    import datetime as dt
    from zoneinfo import ZoneInfo

    import numpy as np

    from lichtung_plot import DataError, horizontal_bar
    from lichtung_plot.coordinates import DataCoordinate, DataPosition
    from lichtung_plot.data import (
        Duration, DurationUnit, DurationValues, LocalTimestamp, RawKeyValues,
        TimeValues, TimeZone, Timestamp,
    )
    from lichtung_plot.layout import BoxTarget, PanelPath, PlacePoint
    from lichtung_plot.recipe import Recipe

    # Legacy numeric pairs, DataPosition, and readback (projected_target + get_offset).
    numeric = PlacePoint.project((10, 6))
    assert numeric == PlacePoint.project((10.0, 6.0)) == PlacePoint.project(
        DataPosition(x=DataCoordinate.numeric(10.0), y=DataCoordinate.numeric(6.0))
    )
    assert numeric.get_offset() == (0.0, 0.0)
    assert PlacePoint.xy(1.0, 2.0).projected_target is None
    assert PlacePoint.xy(1.0, 2.0).offset(3.0, -4.0).get_offset() == (3.0, -4.0)

    # Both dimensions preserve exact temporal precision, fold, big ints, bool/int/str, tuples, and series.
    ny = ZoneInfo("America/New_York")
    fold0 = dt.datetime(2024, 11, 3, 1, 30, tzinfo=ny, fold=0)
    fold1 = dt.datetime(2024, 11, 3, 1, 30, tzinfo=ny, fold=1)
    ts_ns = Timestamp.from_unix_ns(1_730_611_800_000_000_123).with_zone(TimeZone.iana("America/New_York"))
    dur_ns, day = Duration(123_456_789), dt.date(2024, 2, 29)
    cat_panel, time_panel = PanelPath.root().panel("cat"), PanelPath.root().panel("time")

    p_fold = PlacePoint.project((fold1, dur_ns), panel=time_panel).offset(5.0, -3.0)
    assert p_fold != PlacePoint.project((fold0, dur_ns), panel=time_panel).offset(5.0, -3.0)
    pos_fold, panel_read = p_fold.projected_target
    assert panel_read == time_panel and p_fold.get_offset() == (5.0, -3.0)
    assert (pos_fold.x.kind, pos_fold.x.value.fold, pos_fold.x.value.offset_seconds) == ("instant", 1, -18000)
    assert pos_fold.x.value.zone.get_iana() == "America/New_York"
    assert (pos_fold.y.kind, pos_fold.y.value.nanoseconds) == ("duration", 123_456_789)

    pos_prec, panel_none = PlacePoint.project((day, ts_ns)).projected_target
    assert panel_none is None and pos_prec.x.value == day and pos_prec.y.value.nanos == 123
    assert PlacePoint.project((dt.timedelta(microseconds=7), "1")).projected_target[0].x.value == Duration(7_000)

    big_int = (1 << 80) + 1
    pos_key, _ = PlacePoint.project(
        (DataCoordinate.key(big_int), DataCoordinate.key_series((True, 1), False)),
        panel=cat_panel,
    ).projected_target
    assert pos_key.x.value == big_int and type(pos_key.x.value) is int
    assert pos_key.y.kind == "key_series" and pos_key.y.value == ((True, 1), False)
    assert [type(part) for part in pos_key.y.value[0]] == [bool, int] and type(pos_key.y.value[1]) is bool
    assert PlacePoint.project((DataCoordinate.key(True), 1.0)) != PlacePoint.project((DataCoordinate.key(1), 1.0))
    assert PlacePoint.project((DataCoordinate.key(1), 1.0)) != PlacePoint.project(("1", 1.0))
    assert PlacePoint.project(("1", 1.0)) == PlacePoint.project((DataCoordinate.category("1"), 1.0))
    assert PlacePoint.project((DataCoordinate.category_series("A", "S"), 1.0)).projected_target[0].x.kind == "category_series"

    # Reject ambiguous or invalid bare values with TypeError; non-finite numbers with DataError.
    for bad in (
        True, np.bool_(True), ("A", "S"), (True, 1), dt.datetime(2024, 1, 1, 12, 0),
        LocalTimestamp(dt.date(2024, 1, 1), 12, 0, 0), np.timedelta64(1, "s"), np.datetime64("2024-01-01"), {},
    ):
        for pair in ((bad, 1.0), (1.0, bad)):
            with pytest.raises(TypeError):
                PlacePoint.project(pair)
    for bad_point in ([1.0, 2.0], (1.0,), (1.0, 2.0, 3.0), 1.0):
        with pytest.raises(TypeError):
            PlacePoint.project(bad_point)
    with pytest.raises(TypeError):
        PlacePoint.project((1.0, 2.0), panel="cat")
    with pytest.raises(DataError):
        PlacePoint.project((float("nan"), 1.0))
    with pytest.raises(DataError):
        PlacePoint.project((1.0, 2.0)).offset(float("inf"), 0.0)

    # End-to-end compose on one frozen native Canvas: categorical Y raw keys/series,
    # temporal X fold + Duration Y, DataPosition, both corners + offset, recipe round-trip, and mismatch DataError.
    cat_plot = horizontal_bar(
        category=RawKeyValues("cat", [True, 1, "two", (True, 1)]),
        estimate=[2.0, 3.0, 4.0, 5.0],
        series=RawKeyValues("ser", [False, 2, False, 2]),
    ).x_limits(0.0, 6.0).legend("hidden")
    time_plot = scatter(
        x=TimeValues("t", [fold0, fold1]),
        y=DurationValues("d", [Duration(0), Duration(1_000_000_000)], unit=DurationUnit.NANOSECOND),
    ).x_limits(fold0, fold1).y_limits(Duration(0), Duration(1_000_000_000)).legend("hidden")
    frame = (
        Canvas.grid(1, 2).size(640, 280)
        .panel(0, 0, cat_plot).name_panel(0, 0, "cat")
        .panel(0, 1, time_plot).name_panel(0, 1, "time")
        .render_for_picking()
    )
    out, green, blue = frame.output, solid(6, 6, "#00ff00"), solid(6, 6, "#0000ff")
    tuple_series = DataCoordinate.key_series((True, 1), False)
    expected_cat = frame.project(3.0, tuple_series, panel=cat_panel)
    assert expected_cat is not None
    assert frame.project(3.0, DataCoordinate.key(1), panel=cat_panel) != frame.project(3.0, DataCoordinate.key(True), panel=cat_panel)
    assert frame.project(3.0, "two", panel=cat_panel) is not None

    at_item = Placement(
        green,
        at=PlacePoint.project((3.0, tuple_series), panel=cat_panel).offset(6.0, -4.0),
        anchor="center",
    )
    box_item = Placement(
        blue,
        box=BoxTarget.corners(
            PlacePoint.project(
                DataPosition(x=DataCoordinate.instant(fold0), y=DataCoordinate.duration(Duration(1_000_000_000))),
                panel=time_panel,
            ).offset(4.0, 4.0),
            PlacePoint.project((fold1, Duration(0)), panel=time_panel).offset(-4.0, -4.0),
        ),
    )
    recipe_path = tmp_path / "typed_project.toml"
    at_item.recipe(recipe_path)
    rebuilt = Recipe.read(recipe_path).placements({"placement_0_asset": green})
    pixels = np.asarray(out.compose([*rebuilt, box_item]).pixels().view)
    assert pixels[int(expected_cat[1] - 4.0), int(expected_cat[0] + 6.0)].tolist() == [0, 255, 0, 255]
    mid_time = frame.project(
        Timestamp.from_unix_ns(Timestamp.from_unix(1_730_611_800).unix_ns + 1_800_000_000_000),
        Duration(500_000_000),
        panel=time_panel,
    )
    assert mid_time is not None and pixels[int(mid_time[1]), int(mid_time[0])].tolist() == [0, 0, 255, 255]

    for mismatched in ((3.0, 1), (3.0, "1")):
        with pytest.raises(DataError):
            out.compose(green, at=PlacePoint.project(mismatched, panel=cat_panel))
