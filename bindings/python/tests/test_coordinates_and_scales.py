"""Focused tests for secondary axes (B08), custom 2D coordinates & floating axes (07),
and multi-scale sharing / aesthetic channels (08)."""

from __future__ import annotations

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import (
    AxisInterval,
    AxisRef,
    Coordinates,
    Domain2D,
    Inverse2D,
    MinorTicks,
    SecondaryAxis,
    UnitTransform,
)
from lichtung_plot.formatting import NumericExplanation
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ScaleChannel, ScaleRef, SizeScale, WidthScale
from lichtung_plot.text import TextRun, TextTarget


def test_secondary_and_floating_titles_retain_native_text_through_style():
    title = lp.Text.from_markup("Rate $v$", syntax="mathtext", alt="speed")
    independent = SecondaryAxis.independent("top", limits=(0., 4.), label=title)
    assert independent.label == title
    assert independent.label.markup_source == title.markup_source
    assert SecondaryAxis.independent("top", label="$v$").label == lp.Text("$v$")
    assert SecondaryAxis.independent("top").label is None

    accent = lp.Text.runs([TextRun.math("x", underline=True)])
    transform = UnitTransform.affine(2., 0.)
    source = (lp.scatter(x=[0, 1], y=[1, 2])
              .secondary_axis(SecondaryAxis.converted("right", transform, label=accent))
              .floating_axis(fixed="y", at=1.5, name="cut", label=accent))
    target = (lp.scatter(x=[2, 3], y=[3, 4]).secondary_axis(independent)
              .secondary_axis(SecondaryAxis.converted("right", transform, label=title))
              .floating_axis(fixed="y", at=3.5, name="cut", label=title))
    target.apply_style(source.get_recipe().style())
    right = target.get_secondary_axis(AxisRef.secondary("right"))
    assert right.label == title.replace_run([1], title.parts[1].copy_with(underline=True))
    assert target.get_secondary_axis(AxisRef.secondary("top")).label == title
    assert target.render().text_metrics(TextTarget.axis_title(AxisRef.floating("cut"))).visible_bounds


def test_secondary_axes_converted_independent_and_owner_formats(tmp_path):
    c_to_f = UnitTransform.affine(1.8, 32.0)
    top = SecondaryAxis.converted("top", c_to_f, label="Fahrenheit", result_unit="degF").minor_ticks(
        MinorTicks.subdivisions(2).show_labels(True)
    )
    right0 = SecondaryAxis.independent(
        "right", limits=(0.0, 200.0), scale="linear", label="Pressure", result_unit="kPa"
    )
    right1 = SecondaryAxis.independent(
        "right", limits=(1.0, 1000.0), scale="log10", label="Flux"
    )

    plot = (
        lp.scatter(x=[0.0, 50.0, 100.0], y=[10.0, 20.0, 30.0])
        .x_limits(0.0, 100.0)
        .secondary_axis(top)
        .secondary_axis(right0)
        .secondary_axis(right1)
        .size(680, 440)
    )
    r_top = AxisRef.secondary("top", 0)
    r_right0 = AxisRef.secondary("right", 0)
    r_right1 = AxisRef.secondary("right", 1)

    got_top = plot.get_secondary_axis(r_top)
    assert got_top is not None and got_top.kind == "converted" and got_top.result_unit == "degF"
    got_r1 = plot.get_secondary_axis(r_right1)
    assert got_r1 is not None and got_r1.kind == "independent" and got_r1.side == "right"
    assert plot.get_secondary_axis(AxisRef.secondary("right", 2)) is None

    # Owner-addressed NumericFormat shares exact slot with dedicated setter and rejects variable=.
    fmt_f = lp.NumericFormat(suffix="F")
    fmt_p = lp.NumericFormat(suffix="k")
    plot.secondary_tick_format(r_top, fmt_f)
    plot.numeric_format(fmt_p, target="secondary_tick", owner=r_right0)
    assert plot.get_numeric_format(target="secondary_tick", owner=r_top).suffix == "F"
    assert plot.get_numeric_format(target="secondary_tick", owner=r_right0).suffix == "k"
    assert plot.get_numeric_format(target="secondary_tick", owner=r_right1) is None

    with pytest.raises(ValueError, match="variable"):
        plot.numeric_format(fmt_f, target="secondary_tick", variable="top")  # type: ignore[call-overload]
    with pytest.raises(lp.DataError):
        plot.numeric_format(fmt_f, target="secondary_tick", owner=AxisRef.secondary("left", 0))

    for factory, axis in ((AxisRef.secondary, "top"), (TextTarget.tick_label, r_top),
                          (TextTarget.minor_tick_label, r_top)):
        with pytest.raises(TypeError):
            factory(axis, True)
        with pytest.raises(OverflowError):
            factory(axis, -1)
    with pytest.raises(TypeError):
        TextTarget.axis_title("top")

    out = plot.render()
    assert out.text_metrics(TextTarget.axis_title(r_top)).page_ink_bounds is not None
    major = out.text_metrics(TextTarget.tick_label(r_top, 0))
    minor = out.text_metrics(TextTarget.minor_tick_label(r_top, 0))
    assert major != minor
    svg = out.encode("svg", preserve_text=True).decode("utf-8")
    assert "Fahrenheit" in svg
    assert "Pressure" in svg
    assert "Flux" in svg
    assert "F</text>" in svg
    assert "k</text>" in svg

    # Portable recipe round-trip for affine + independent secondary axes.
    recipe_path = tmp_path / "secondary.toml"
    plot.recipe(recipe_path)
    text = recipe_path.read_text("utf-8")
    assert "secondary_axes" in text
    assert "affine" in text

    # Custom function UnitTransform retains GC roots and rejects portable recipe export.
    def f_fwd(v: float) -> float:
        return v * 2.0 + 1.0

    def f_inv(v: float) -> float:
        return (v - 1.0) / 2.0

    ref = weakref.ref(f_fwd)
    tr = UnitTransform.function(f_fwd, f_inv)
    sec_fn = SecondaryAxis.converted("top", tr, label="Custom")
    p_fn = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).secondary_axis(sec_fn)
    del f_fwd, f_inv, tr, sec_fn
    gc.collect()
    assert ref() is not None
    assert "Custom" in p_fn.encode("svg", preserve_text=True).decode("utf-8")
    with pytest.raises(lp.DataError):
        p_fn.get_recipe()
    del p_fn
    gc.collect()
    assert ref() is None


def test_curvilinear_coordinates_counterexamples_overlay_grid_and_floating_axis():
    # DF16 topic 07 #1: F(u, v) = (u, v + u^2) on [-1, 1] x [0, 1].
    parab = Coordinates.curvilinear(
        domain=Domain2D.rect((-1.0, 1.0), (0.0, 1.0)),
        forward=lambda u, v: (u, v + u * u),
        inverse=lambda x, y: (x, y - x * x),
        frame="domain",
    )
    assert parab.forward(-1.0, 0.5) == (-1.0, 1.5)
    assert parab.forward(0.0, 0.5) == (0.0, 0.5)
    assert parab.forward(1.0, 0.5) == (1.0, 1.5)
    assert parab.forward(0.5, 0.5) == (0.5, 0.75)
    inv = parab.inverse(0.5, 0.75)
    assert inv.kind == "unique" and inv.point == (0.5, 0.5)

    p = (
        lp.scatter(x=[-0.8, 0.0, 0.5, 0.8], y=[0.2, 0.5, 0.5, 0.8])
        .coordinates(parab)
        .x_breaks([AxisInterval.open(-0.25, 0.25)])
        .floating_axis(fixed="y", at=0.5, name="mid", label="u-iso")
        .floating_tick_format("mid", lp.NumericFormat(suffix="u"))
        .size(560, 420)
    )
    # Gap u in (-0.25, 0.25) filters out inverse hit at u=0.
    assert p.unproject_coordinates(0.0, 0.5).kind == "none"
    assert p.unproject_coordinates(0.5, 0.75).kind == "unique"
    svg = p.encode("svg", preserve_text=True).decode("utf-8")
    assert "u-iso" in svg
    assert "u</text>" in svg

    # Overlay coordinate grid does NOT transform host points.
    host = (
        lp.scatter(x=[0.5], y=[0.5])
        .x_limits(-1.0, 1.0)
        .y_limits(0.0, 2.0)
        .coordinate_grid(parab, name="survey", frame="panel")
        .floating_axis(grid="survey", fixed="y", at=0.5, name="s_mid")
    )
    assert host.unproject_coordinates(0.5, 0.5).point == (0.5, 0.5)
    assert len(host.encode("svg", preserve_text=True)) > 200

    # DF16 topic 07 #2: Folded projection F(u, v) = (u^2, v) on [-2, 2] x [0, 1].
    folded = Coordinates.curvilinear(
        domain=Domain2D.rect((-2.0, 2.0), (0.0, 1.0)),
        forward=lambda u, v: (u * u, v),
        inverse=lambda x, y: (
            Inverse2D.none() if x < 0 else (
                Inverse2D.unique(0.0, y) if x == 0 else Inverse2D.multiple([(-math.sqrt(x), y), (math.sqrt(x), y)])
            )
        ),
    )
    multi = folded.inverse(1.0, 0.3)
    assert multi.kind == "multiple" and multi.points == ((-1.0, 0.3), (1.0, 0.3))
    assert folded.inverse(-1.0, 0.3).kind == "none"

    # Forward-only reports unsupported without fabricating inverse.
    fwd_only = Coordinates.curvilinear(
        domain=Domain2D.rect((0.0, 1.0), (0.0, 1.0)),
        forward=lambda u, v: (u, v + u),
    )
    assert fwd_only.inverse(0.5, 1.0).kind == "unsupported"


def test_triangulated_calibration_mesh_and_scatter_points(tmp_path):
    # DF16 topic 07 #4: unit square split into 2 triangles, X = u, Y = v + u.
    mesh = Coordinates.triangulated(
        u=[0.0, 1.0, 1.0, 0.0],
        v=[0.0, 0.0, 1.0, 1.0],
        triangles=[[0, 1, 2], [0, 2, 3]],
        x=[0.0, 1.0, 1.0, 0.0],
        y=[0.0, 1.0, 2.0, 1.0],
    )
    fx, fy = mesh.forward(0.25, 0.5)
    assert abs(fx - 0.25) < 1e-12 and abs(fy - 0.75) < 1e-12
    # Shared diagonal edge point deduplicates to Unique.
    edge = mesh.inverse(0.5, 1.0)
    assert edge.kind == "unique" and edge.point is not None
    assert abs(edge.point[0] - 0.5) < 1e-10 and abs(edge.point[1] - 0.5) < 1e-10

    # Missing target node fails naming role `y`.
    with pytest.raises(lp.DataError, match="y"):
        Coordinates.triangulated(
            u=[0.0, 1.0, 1.0, 0.0],
            v=[0.0, 0.0, 1.0, 1.0],
            triangles=[[0, 1, 2], [0, 2, 3]],
            x=[0.0, 1.0, 1.0, 0.0],
            y=[0.0, 1.0, 2.0],
        )

    # Portable recipe round-trip of triangulated coordinates.
    class Station:
        def __init__(self, ch: float, off: float):
            self.chainage = ch
            self.offset = off

    p = lp.scatter(
        points=[Station(0.25, 0.5), Station(0.75, 0.25)],
        unpack=lambda s: (s.chainage, s.offset),
    ).coordinates(mesh)
    rpath = tmp_path / "mesh.toml"
    p.recipe(rpath)
    assert "triangulated" in rpath.read_text("utf-8")
    assert len(p.encode("svg", preserve_text=True)) > 200


def test_guide_and_scale_addresses_require_nonnegative_indices():
    def at(layer):
        return ScaleRef.at(PanelPath.root(), layer=layer, channel=ScaleChannel.POINT_COLOR)

    color = at(0)
    for make in (
        at, color.component, TextTarget.guide_title,
        lambda i: TextTarget.guide_entry(0, i), lambda i: TextTarget.guide_number(i, 0),
        lambda i: TextTarget.scale_entry(color, i), lambda i: TextTarget.scale_number(color, i),
    ):
        with pytest.raises(TypeError):
            make(True)
        with pytest.raises(OverflowError):
            make(-1)
    with pytest.raises(TypeError):
        TextTarget.scale_title(ScaleChannel.POINT_COLOR)


def test_legend_sections_and_panel_scales_have_distinct_text_addresses():
    fmt = lp.NumericFormat(explanation=NumericExplanation.text("grams"))
    heat = lp.heatmap(grid=[[1., 2.], [3., None]]).color_label("Mass").color_label_format(fmt)
    samples = (
        lp.scatter(x=[1, 2], y=[2, 3]).series_key("East")
        .point_color(categories=["East", "West"])
        .point_size([1, 2], SizeScale.area(3, 10), name="Mass").point_size_label_format(fmt)
    )
    out = lp.Canvas.grid(1, 2).panel(0, 0, heat).panel(0, 1, samples).size(1400, 520).render()
    left, right = PanelPath.root().panel(0, 0), PanelPath.root().panel(0, 1)
    size = ScaleRef.at(right, channel=ScaleChannel.POINT_SIZE)
    color = ScaleRef.at(right, channel=ScaleChannel.POINT_COLOR)
    for legend, channel in (
        (TextTarget.guide_title(0), TextTarget.scale_title(size)),
        (TextTarget.guide_explanation(0), TextTarget.scale_explanation(size)),
    ):
        assert out.text_metrics(legend, panel=left) != out.text_metrics(channel)
    assert out.text_metrics(TextTarget.guide_entry(0, 0), panel=right) != out.text_metrics(
        TextTarget.scale_entry(color, 0)
    )
    assert out.text_metrics(TextTarget.guide_number(0, 0), panel=left) != out.text_metrics(
        TextTarget.guide_missing(0), panel=left
    )


def test_scale_channels_sharing_and_guides():
    # ScaleChannel MUST NOT inherit str.
    assert not isinstance(ScaleChannel.POINT_COLOR, str)

    sc = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 4.0, 9.0])
        .point_size([10.0, 50.0, 100.0], SizeScale.area(3.0, 10.0), name="Mass")
        .point_size_label_format(lp.NumericFormat(suffix="g"))
        .point_color(numeric=[0.0, 20.0, 40.0], unit="PSU", name="Salt")
        .color_label("Salinity")
        .color_label_format(lp.NumericFormat(suffix="psu"))
        .size(640, 400)
    )
    # Full scale_group across different channel families (color vs size) fails; mode="domain" succeeds!
    r_col = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_COLOR)
    r_sz = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_SIZE)
    with pytest.raises(lp.DataError, match="Domain"):
        sc.copy().scale_group([r_col, r_sz], mode="full")
    shared = sc.copy().scale_group([r_col, r_sz], mode="domain")
    assert shared.get_scale(r_col) == (0.0, 100.0)
    assert shared.get_scale(r_sz) == (0.0, 100.0)

    svg = sc.encode("svg", preserve_text=True).decode("utf-8")
    assert "Mass" in svg and "g</text>" in svg
    assert "Salinity" in svg and "psu</text>" in svg

    # Line width scale + formatted guide.
    ln = (
        lp.line(x=[0.0, 1.0, 2.0], y=[1.0, 3.0, 2.0])
        .line_width([2.0, 5.0, 8.0], WidthScale.linear(1.0, 6.0), name="Flow")
        .line_width_label_format(lp.NumericFormat(suffix="L"))
        .size(580, 360)
    )
    ln_svg = ln.encode("svg", preserve_text=True).decode("utf-8")
    assert "Flow" in ln_svg and "L</text>" in ln_svg

    # Plain scatter without numeric point_color MUST still reject target="color_label".
    with pytest.raises(lp.DataError):
        lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).numeric_format(
            lp.NumericFormat(), target="color_label"
        )

    # Canvas scale_group + y range_group.
    p_west = lp.scatter(x=[0.0, 1.0], y=[0.0, 10.0]).point_color(numeric=[0.0, 50.0])
    p_east = lp.scatter(x=[0.0, 1.0], y=[5.0, 30.0]).point_color(numeric=[25.0, 100.0])
    canvas = (
        lp.Canvas.grid(1, 2)
        .panel(0, 0, p_west)
        .name_panel(0, 0, "west")
        .panel(0, 1, p_east)
        .name_panel(0, 1, "east")
        .range_group("y", ["west", "east"], mode="ticks")
        .scale_group(ScaleChannel.POINT_COLOR, ["west", "east"])
        .size(860, 380)
    )
    out = canvas.render()
    assert len(out.encode("svg", preserve_text=True)) > 400
    west = ScaleRef.at("west", channel=ScaleChannel.POINT_COLOR)
    target = TextTarget.scale_number(west, index=0)
    assert out.text_metrics(target) == out.text_metrics(target, panel=PanelPath.root().panel(0, 0))
    with pytest.raises(lp.DataError):
        out.text_metrics(target, panel=PanelPath.root().panel("east"))
