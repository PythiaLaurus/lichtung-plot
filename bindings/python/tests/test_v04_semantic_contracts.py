"""Python conversion, selection and callback lifetimes at the native boundary."""

from __future__ import annotations

import gc
import weakref
from pathlib import Path

import lichtung_plot as lp
import pytest
from lichtung_plot import Element, Layer
from lichtung_plot.data import DataRole, DurationUnit
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import (
    ColorChannel,
    ComponentColorScale,
    Normalization,
    ScaleChannel,
    ScaleRef,
    SizeScale,
)


def _svg_texts(out: lp.Output | lp.composition.Composite) -> list[str]:
    from xml.etree import ElementTree as ET

    root = ET.fromstring(out.encode("svg", preserve_text=True))
    return ["".join(n.itertext()) for n in root.iter("{http://www.w3.org/2000/svg}text")]


def test_callback_gc_context_revocation_and_projection_lifetime() -> None:
    from lichtung_plot.coordinates import Coordinates, Domain2D

    def cycle():
        def forward(x):
            return norm.inverse((0.0, 1.0), x)

        norm = Normalization.function(forward, lambda x: x)
        return weakref.ref(norm)

    ref = cycle()
    gc.collect()
    assert ref() is None

    error = RuntimeError("normalization failed")

    def fail(x):
        raise error

    with pytest.raises(RuntimeError) as caught:
        Normalization.function(fail, lambda x: x).forward(1.0)
    assert caught.value is error
    with pytest.raises(TypeError):
        Normalization.function(lambda x: True, lambda x: x).forward(1.0)

    domain = Domain2D.rect((-10.0, 10.0), (-10.0, 10.0))
    with pytest.raises(TypeError):
        Coordinates.curvilinear(
            domain=domain, forward=lambda x, y: (True, y), inverse=lambda u, v: (u, v)
        ).forward(1.0, 2.0)

    escaped = []

    def capture(ctx):
        escaped.append(ctx)
        assert ctx.text == ("lbl",)
        return Element.point()

    coords = Coordinates.curvilinear(
        domain=domain, forward=lambda x, y: (x + 0.25 * y, y),
        inverse=lambda u, v: (u - 0.25 * v, v),
    )
    plot = lp.scatter(x=[0., 2.], y=[0., 4.]).coordinates(coords)
    plot.add(Layer(Element.custom(per="row", build=capture), x=[1.5], y=[2.], text=["lbl"]))
    frame = plot.render_for_picking()
    del coords, plot, capture
    gc.collect()
    ctx, = escaped
    with pytest.raises(RuntimeError):
        _ = ctx.text
    with pytest.raises(RuntimeError):
        _ = ctx.x

    inv = frame.unproject(*frame.project(1., 2.))
    assert inv.kind == "unique" and inv.point == pytest.approx((1., 2.))


def test_detached_layer_splits_by_column_after_source_gc() -> None:
    import pandas as pd

    df = pd.DataFrame({"x": [1., 2.], "y": [1., 2.], "grp": ["B", "A"]})
    src = lp.scatter(df, x="x", y="y").hue("grp").source_rows([17, 42])
    snap = src.read_element(src.element_ref())
    ref = weakref.ref(df)
    del df, src
    gc.collect()
    assert ref() is None

    host = lp.scatter(x=[1., 2.], y=[1., 2.]).facet_column(["A", "B"])
    frame = host.add(snap, split="grp").render_for_picking()
    panels = {
        e.source_rows: e.panel for e in frame.elements
        if e.role == ElementRole.POINT and e.layer_slot == 0
    }
    assert panels == {
        (17,): PanelPath.root().facet("B"),
        (42,): PanelPath.root().facet("A"),
    }


def test_guide_formatters_receive_layer_slots_and_release_on_removal() -> None:
    seen = []

    def primary(ctx):
        assert ctx.set.owner.layer_slot == LayerSlot.PRIMARY
        return f"P:{ctx.format_builtin()}"

    def added(ctx):
        assert ctx.set.owner.layer_slot == 0
        label = f"A:{ctx.format_builtin()}"
        seen.append(label)
        return label

    def scoped(ctx):
        assert ctx.set.owner.layer_slot == 0
        return f"S:{ctx.format_builtin()}"

    plot = lp.scatter(x=[0., 1.], y=[0., 1.]).point_color(numeric=[0., 10.])
    plot.color_label_format(lp.NumericFormat.value_function(primary))
    other = lp.scatter(x=[0., 1.], y=[2., 3.]).point_color(numeric=[100., 200.])
    other.color_label_format(lp.NumericFormat.value_function(added))
    plot.overlay(other, name="other")
    labels = _svg_texts(plot.render())
    assert seen and sorted(seen) == sorted(t for t in labels if t.startswith("A:"))

    plot.numeric_format(
        lp.NumericFormat.value_function(scoped), target="color_label",
        owner=ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.COLOR),
    )
    attached, override = weakref.ref(added), weakref.ref(scoped)
    del other, added, scoped
    gc.collect()
    labels = _svg_texts(plot.render())
    assert any(t.startswith("P:") for t in labels)
    assert any(t.startswith("S:") for t in labels)
    assert not any(t.startswith("A:") for t in labels)
    concrete = ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.POINT_COLOR)
    held = plot.get_numeric_format(target="color_label", owner=concrete)
    assert held is not None
    plot.remove_elements([plot.element_ref("other")])
    gc.collect()
    assert attached() is None and override() is not None
    plot = lp.scatter(x=[0., 1.], y=[0., 1.])
    plot.overlay(lp.scatter(x=[0., 1.], y=[2., 3.]).point_color(numeric=[0., 1.]))
    plot.numeric_format(held, target="color_label", owner=concrete)
    del held
    assert any(t.startswith("S:") for t in _svg_texts(plot.render()))
    plot.numeric_format(None, target="color_label", owner=concrete)
    gc.collect()
    assert override() is None


def test_color_callback_lifetime_across_element_edits_and_readback() -> None:
    def channel():
        def forward(x):
            return x

        scale = ComponentColorScale.table(
            [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
            normalizations=(Normalization.function(forward, lambda x: x), None),
        )
        return ColorChannel.components([[0., 1.], [1., 0.]], scale), weakref.ref(forward)

    def point(owner):
        return owner.element_ref(parent=owner.element_ref(), role=ElementRole.POINT)

    plot = lp.scatter(x=[0., 1.], y=[1., 2.])
    color, ref = channel()
    plot.edit_elements(point(plot), point_color=color)
    del color
    gc.collect()
    assert ref() is not None
    held = plot.element_properties(point(plot)).point_color
    plot.edit_elements(point(plot), point_color=None)
    gc.collect()
    assert ref() is not None
    target = lp.scatter(x=[0., 1.], y=[1., 2.])
    target.edit_elements(point(target), point_color=held)
    del held
    gc.collect()
    target.render()
    target.point_color(lp.Color(10, 20, 30))
    gc.collect()
    assert ref() is None


def test_component_color_recipe_preserves_integer_and_tuple_selectors() -> None:
    import numpy as np
    import pandas as pd

    scale = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    df = pd.DataFrame({
        "x": [1., 2.], "y": [2., 3.], 7: [0., 1.], "7": [1., 0.], ("met", 2): [1., 0.],
    })
    plot = lp.scatter(df, x="x", y="y").point_color(components=(7, lp.col["met", 2]), scale=scale)
    recipe = plot.get_recipe()
    binding, = recipe.bindings()
    # Reverse rows and columns; the string "7" selects the opposite colour component.
    frame = recipe.build({binding.name: df.iloc[::-1, ::-1]}).render_for_picking()
    x, y = map(round, frame.project(2., 3.))
    assert np.asarray(frame.output.pixels().view)[y, x].tolist() == [255, 0, 0, 255]


def test_rebinding_a_layer_reorders_nullable_values_with_their_row_ids(tmp_path: Path) -> None:
    import pandas as pd

    df = pd.DataFrame({
        "u": [1., 2.], 7: pd.array([10., None], dtype="Float64"),
        ("met", 2): [2., 4.], "id": [17, 42],
    })
    layer = Layer(
        Element.point(), data=df, x="u", y=lp.col[7], source_rows="id",
        point_size=(lp.col["met", 2], SizeScale.area(3., 9.)),
    )
    path = tmp_path / "layer.toml"
    recipe = lp.Drawing(axes=("x", "y")).add(layer, name="obs").recipe(path)
    binding, = recipe.bindings()
    assert {r.selector.key for r in binding.requirements} == {"u", 7, ("met", 2), "id"}
    rebuilt = lp.recipe.Recipe.read(path).build({binding.name: df.iloc[::-1, ::-1]})
    snap = rebuilt.read_element(rebuilt.element_ref("obs"))
    y = snap.values(DataRole.Y)
    assert y.source_rows == (42, 17) and list(y) == [None, 10.]


def test_pixel_data_rebinding_preserves_masks_rgba_and_component_order() -> None:
    import numpy as np
    from lichtung_plot.elements import PixelData

    def drawing(image):
        return lp.Drawing().size(96, 64).x_limits(0, 2).y_limits(0, 1).add(Element.image(image))

    def cells(plot):
        return np.asarray(plot.pixels(transparent=True).view)[32, [32, 64]].tolist()

    extent = (0, 2, 0, 1)
    masked = np.ma.array([[0., np.nan]], mask=[[False, True]])
    scalar = drawing(PixelData.scalar(masked, extent=extent, missing_color=lp.Color(80, 90, 100)))
    valid, missing = cells(scalar)
    assert missing == [80, 90, 100, 255] and valid != missing
    recipe = scalar.get_recipe()
    binding, = recipe.bindings()
    assert cells(recipe.build({binding.name: masked[:, ::-1]})) == [missing, valid]
    with pytest.raises(lp.DataError):
        recipe.build({binding.name: masked.data})

    rgba = np.array([[[255, 0, 0, 255], [0, 255, 0, 128]]], dtype=np.uint8)
    image = drawing(PixelData.rgba8(rgba, extent=extent))
    assert cells(image) == rgba[0].tolist()
    recipe = image.get_recipe()
    binding, = recipe.bindings()
    assert cells(recipe.build({binding.name: rgba[:, ::-1].tolist()})) == rgba[0, ::-1].tolist()

    scale = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    a, b = np.array([[0., 1.]]), np.array([[1., 0.]])
    image = drawing(PixelData.components([a, b], scale, extent=extent))
    recipe = image.get_recipe()
    first, second = recipe.bindings()
    swapped = recipe.build({first.name: b, second.name: a})
    assert cells(swapped) == [[255, 0, 0, 255], [0, 255, 0, 255]]


def test_wide_rebinding_preserves_nanosecond_instants_and_duration_units() -> None:
    import pandas as pd

    t = 1_800_000_000_000_000_000
    df = pd.DataFrame({
        "t": pd.to_datetime([t, t + 1], unit="ns", utc=True),
        "d": pd.to_timedelta([10, 25], unit="ms").astype("timedelta64[ms]"),
        "a": [1., 2.], "b": [3., 4.],
    })
    replacement = df.iloc[::-1, ::-1]
    wide = lp.scatter(df, x="t", y=lp.cols["a", "b"]).get_recipe()
    binding, = wide.bindings()
    built = wide.build({binding.name: replacement})
    instants = built.data(DataRole.X).axis().get_instant()
    assert [v.unix_ns for v in instants] == [t + 1, t + 1, t, t]

    # Even one selected column is wide; preserve the pandas unit, not just its magnitude.
    single = lp.scatter(df, x="d", y=lp.cols["a"]).get_recipe()
    binding, = single.bindings()
    built = single.build({binding.name: replacement})
    durations = built.data(DataRole.X).axis().get_duration()
    assert durations.unit == DurationUnit.MILLISECOND
    assert [v.nanoseconds for v in durations] == [25_000_000, 10_000_000]
