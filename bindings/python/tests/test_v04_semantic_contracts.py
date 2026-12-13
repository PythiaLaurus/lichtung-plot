"""Python conversion, selection and callback lifetimes at the native boundary."""

from __future__ import annotations

import gc
import weakref
from pathlib import Path

import pytest

import lichtung_plot as lp
from lichtung_plot import Element, Layer
from lichtung_plot.composition import Placement
from lichtung_plot.data import DataRole, DurationUnit, Timestamp, TimeValues
from lichtung_plot.elements import DrawnSelector, ElementRole, ElementSide, LayerSlot
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import (
    ColorChannel, ComponentColorScale, Normalization, ScaleChannel, ScaleRef, SizeScale,
)


def _svg_texts(out: lp.Output | lp.composition.Composite) -> list[str]:
    from xml.etree import ElementTree as ET

    root = ET.fromstring(out.encode("svg", preserve_text=True))
    return ["".join(n.itertext()) for n in root.iter("{http://www.w3.org/2000/svg}text")]


def test_boxplot_independent_whisker_sides_geometry_width_and_frozen_extraction() -> None:
    p = lp.boxplot(category=["A"] * 5, value=[1.0, 2.0, 3.0, 4.0, 10.0])
    kids = p.elements(parent=p.element_ref(LayerSlot.PRIMARY))
    wl = next(k for k in kids if k.role == ElementRole.WHISKER and k.side == ElementSide.LOWER)
    wu = next(k for k in kids if k.role == ElementRole.WHISKER and k.side == ElementSide.UPPER)
    body = next(k for k in kids if k.role == ElementRole.BOX_BODY)

    p.edit_elements(wl, line_width=8.5)
    p.edit_elements(wu, line_width=2.0)
    p.edit_elements(body, body_width=0.92)
    with pytest.raises(lp.DataError):
        p.edit_elements(body, bar_width=0.5)

    out = p.render()
    w_lo = out.drawn_element(wl).ink_bounds
    w_hi = out.drawn_element(wu).ink_bounds
    assert w_lo is not None and w_hi is not None
    assert w_lo.width > w_hi.width
    assert (w_lo.width - w_hi.width) == pytest.approx(8.5 - 2.0)

    p.edit_elements(wl, line_width=None)
    assert p.element_properties(wl).line_width is None
    assert p.element_properties(wu).line_width == pytest.approx(2.0)
    assert p.element_properties(body).body_width == pytest.approx(0.92)
    p.edit_elements(body, body_width=None)
    assert p.element_properties(body).body_width is None


def test_python_callback_gc_reentrancy_revocation_and_root_retention(tmp_path: Path) -> None:
    from lichtung_plot.coordinates import AxisScale, Coordinates, Domain2D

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

    projected = []

    def curved():
        def forward(x, y):
            projected.append((x, y))
            return x + 0.25 * y, y

        coords = Coordinates.curvilinear(
            domain=domain, forward=forward, inverse=lambda u, v: (u - 0.25 * v, v)
        )
        return lp.scatter(x=[0., 2.], y=[0., 4.]).coordinates(coords).size(360, 260)

    escaped = []

    def capture(ctx):
        escaped.append(ctx)
        assert ctx.text == ("lbl",)
        return Element.point()

    plot = curved().x_scale(AxisScale.function(lambda x: x * 2, lambda x: x / 2))
    plot.add(Layer(Element.custom(per="row", build=capture), x=[1.5], y=[2.], text=["lbl"]))
    del capture
    plain = lp.scatter(x=[0., 1.], y=[0., 1.])
    plot.apply_style(plain.get_recipe(scope="style"))
    gc.collect()
    plot.render()
    ctx, = escaped
    with pytest.raises(RuntimeError):
        _ = ctx.text
    with pytest.raises(RuntimeError):
        _ = ctx.x

    canvas = lp.Canvas.grid(1, 1).panel(0, 0, plot)
    del plot
    canvas.apply_style(lp.Canvas.grid(1, 1).panel(0, 0, plain).get_recipe(scope="style"))
    gc.collect()
    canvas.render()
    assert len(escaped) == 2

    # Each result must own its projection without help from another live result.
    frame = curved().render_for_picking()
    out = curved().render()
    saved = curved().save_with(tmp_path / "projection.svg", "svg")
    gc.collect()
    inv = frame.unproject(*frame.project(1., 2.))
    assert inv.kind == "unique" and inv.point == pytest.approx((1., 2.))
    mark = Placement(
        Element.point(x=1., y=2.), box=(0, 0, 360, 260), projection_from=PanelPath.root()
    )
    for result in (out, saved):
        projected.clear()
        result.compose([mark])
        assert (1., 2.) in projected


def test_drawn_selector_submembers_layer_bindings_and_color_recipe_roundtrip() -> None:
    with pytest.raises(ValueError):
        DrawnSelector()
    with pytest.raises(ValueError):
        DrawnSelector(row_id=0, row_slot=0)

    # ID zero names the second point; the added layer also has a slot zero.
    plot = lp.scatter(x=[1., 3.], y=[2., 4.]).source_rows([100, 0])
    plot.add(
        Layer(Element.point().name("dot"), x=[1.5, 2.5], y=[2.5, 3.5], source_rows=[10, 20]),
        name="obs",
    )
    out = plot.render()
    point = plot.element_ref(parent=plot.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)
    selected = DrawnSelector(slot="primary", role=ElementRole.POINT, row_id=0)
    assert selected.row_id == 0 and selected.row_slot is None
    second = out.drawn_element(point.row_slot(1))
    assert not second.is_empty and second.origin != out.drawn_element(point.row_slot(0)).origin
    assert out.drawn_element(point.row_id(0)).origin == second.origin
    assert out.select_drawn(selected).origin == second.origin

    added = plot.element_ref(parent=plot.element_ref("obs"), role=ElementRole.POINT)
    selector = DrawnSelector(slot=0, name="dot", row_id=20)
    expected = out.drawn_element(added.row_slot(1))
    assert not expected.is_empty and expected.origin != out.drawn_element(added.row_slot(0)).origin
    assert out.select_drawn(selector).origin == expected.origin
    composite = out.compose([Placement(second, at=(10, 10))])
    assert composite.select_drawn(selector).origin == expected.origin


def test_native_scientific_overlay_read_add_gc_split_and_member_keys() -> None:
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


def test_exact_temporal_overlay_date_duration_secondary_facet_canvas_and_1ns_picking() -> None:
    t = 1_800_000_000_000_000_000
    start, end = Timestamp.from_unix_ns(t), Timestamp.from_unix_ns(t + 1)
    plot = lp.scatter(x=TimeValues.unix_ns("t", [t, t + 1]), y=[1., 2.]).x_limits(start, end)
    frame = plot.render_for_picking()
    for instant, y in ((start, 1.), (end, 2.)):
        inv = frame.unproject(*frame.project(instant, y))
        assert inv.kind == "unique" and inv.point[0].unix_ns == instant.unix_ns
        assert inv.position.x.value == instant

    # Put the overlay inside the window so hit testing cannot miss a clipped endpoint.
    plot.x_limits(start, Timestamp.from_unix_ns(t + 2)).y_limits(0., 4.)
    overlay = lp.scatter(x=TimeValues.unix_ns("t", [t + 1]), y=[3.]).source_rows([42])
    frame = plot.overlay(overlay).render_for_picking()
    mark, = (e for e in frame.elements if e.role == ElementRole.POINT and e.source_rows == (42,))
    assert isinstance(mark.data_position.x.value, Timestamp)
    assert mark.data_position.x.value.unix_ns == t + 1
    hit = frame.hit_test(*frame.project(end, 3.))[0]
    assert hit.source_rows == (42,) and hit.data_position.x.value == end


def test_raw_key_category_union_collision_isolation_and_four_endpoints() -> None:
    import pandas as pd
    from lichtung_plot.formatting import Labels

    def raw_keys(a, b):
        df = pd.DataFrame({"x": [0.], a: [1.], b: [2.]})
        return lp.line(df, x="x", y=lp.cols[a, b]).data(DataRole.GROUP).value

    shared = ("both", 2)
    host = lp.bar(category=raw_keys(7, shared), estimate=[2., 4.]).size(900, 520)
    other = lp.bar(category=raw_keys(9, shared), estimate=[3., 1.])
    frame = host.copy().overlay(other).render_for_picking()
    labels = _svg_texts(frame.output)
    for key in (7, shared, 9):
        assert labels.count(str(key)) == 1
    keys = {}
    for bar in frame.elements:
        if bar.role == ElementRole.BAR:
            bounds = bar.ink_bounds
            inv = frame.unproject(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2)
            assert inv.kind == "unique"
            keys[bar.layer_slot, bar.member_key.value] = inv.point[0]
    assert keys == {
        (LayerSlot.PRIMARY, (0,)): 7, (LayerSlot.PRIMARY, (1,)): shared,
        (0, (0,)): 9, (0, (1,)): shared,
    }

    # The string alias must disambiguate only the string, not integer 7.
    collision = host.overlay(lp.bar(category=["7"], estimate=[3.]))
    with pytest.raises((lp.DataError, lp.RenderError)) as err:
        collision.render()
    assert "does not change identical display text" in str(err.value).lower()
    assert "__lichtung" not in str(err.value)
    collision.labels(Labels(mode="raw", aliases=[("7", "str seven")]))
    assert {"7", "str seven"} <= set(_svg_texts(collision.render()))


def test_multiscale_guides_owner_layer_slot_forwarding_clear_style_and_gc() -> None:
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
    plot.remove_elements([plot.element_ref("other")])
    gc.collect()
    assert attached() is None and override() is None


def test_unified_whole_owner_declarations_alpha_gc_and_stubs() -> None:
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

    canvas = lp.Canvas.grid(1, 1).panel(0, 0, plot)
    color, ref = channel()
    canvas.edit_elements(point(canvas), point_color=color)
    del color
    gc.collect()
    assert ref() is not None
    canvas.render()

    color, ref = channel()
    plot.add(Layer(Element.point(), x=[0., 1.], y=[0.5, 1.5], point_color=color))
    del color
    gc.collect()
    assert ref() is not None
    plot.replace_element(plot.element_ref(0), Layer(Element.point(), x=[0., 1.], y=[0.5, 1.5]))
    gc.collect()
    assert ref() is None


def test_channel_and_component_color_source_identity_rebind_and_cli() -> None:
    import numpy as np
    import pandas as pd
    from lichtung_plot.data import BindingSelectorKind
    from lichtung_plot.recipe import RecipeWarning

    scale = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    df = pd.DataFrame({
        "x": [1., 2.], "y": [2., 3.], 7: [0., 50.], "7": [99., 99.], ("met", 2): [50., 0.],
    })
    plot = lp.scatter(df, x="x", y="y").point_color(components=(7, lp.col["met", 2]), scale=scale)
    recipe = plot.get_recipe()
    binding, = recipe.bindings()
    c0, c1 = "plot.point_color.values.c0", "plot.point_color.values.c1"
    keys = {r.role: r.selector.key for r in binding.requirements}
    assert type(keys[c0]) is int and keys[c0] == 7 and keys[c1] == ("met", 2)
    rebound = recipe.build({binding.name: df.iloc[:, ::-1]})
    svg = rebound.encode("svg", preserve_text=True)
    assert b"__lichtung_python_key_" not in svg
    assert svg == plot.encode("svg", preserve_text=True)

    # A Series with the same name and values is still a separate supply.
    mixed = lp.scatter(df, x="x", y="y").point_color(
        components=(df[7], lp.col["met", 2]), scale=scale
    )
    table, direct = mixed.get_recipe().bindings()
    req, = direct.requirements
    assert req.role == c0 and req.selector.kind == BindingSelectorKind.WHOLE
    assert c1 in {r.role for r in table.requirements}

    stamp = pd.Timestamp("2026-01-02T03:04:05.000000001Z")
    interval = pd.Interval(0, 10, closed="right")
    typed = df.rename(columns={7: stamp, ("met", 2): interval})
    chart = lp.scatter(typed, x="x", y="y").point_color(
        components=(lp.col[stamp], lp.col[interval]), scale=scale
    )
    binding, = chart.get_recipe().bindings()
    keys = {r.role: r.selector.key for r in binding.requirements}
    assert keys[c0].unix_ns == stamp.value
    assert (keys[c1].left, keys[c1].right, keys[c1].closed) == (0, 10, "right")

    class Opaque:
        def __str__(self):
            return "opaque"

    key = Opaque()
    ref = weakref.ref(key)
    foreign = lp.scatter(df.rename(columns={7: key}), x="x", y="y").point_color(
        components=(lp.col[key], lp.col["met", 2]), scale=scale
    )
    with pytest.warns(RecipeWarning):
        warnings = foreign.get_recipe().warnings()
    assert [w.field for w in warnings] == [c0]
    del foreign, key
    gc.collect()
    assert ref() is None

    # Mutating an already captured column creates one new snapshot for both components.
    changed = lp.scatter(df, x="x", y="y")
    df["x"] = [9., 8.]
    changed.point_color(components=("x", lp.col["met", 2]), scale=scale)
    original, batch = changed.get_recipe().bindings()
    assert {r.role for r in batch.requirements} == {c0, c1}
    assert original.name != batch.name

    array = np.array([[1., 2., 0., 50.], [2., 3., 50., 0.]])
    indexed = lp.scatter(array, x=0, y=1)

    class ReentrantIndex:
        def __index__(self) -> int:
            indexed.title("mutated mid-prepare")
            return 2

    with pytest.raises(RuntimeError, match="plot changed during input preparation"):
        indexed.point_color(components=(ReentrantIndex(), 3), scale=scale)
    point = indexed.element_ref(parent=indexed.element_ref(), role=ElementRole.POINT)
    assert indexed.element_properties(point).point_color is None
    indexed.point_color(components=(lp.col[2], lp.col[-1]), scale=scale)
    binding, = indexed.get_recipe().bindings()
    indices = {r.role: r.selector.index for r in binding.requirements}
    assert (indices[c0], indices[c1]) == (2, -1)


def test_authored_layer_and_overlay_split_portable_recipes_and_temporal_rebind(tmp_path: Path) -> None:
    import numpy as np
    import pandas as pd
    import polars as pl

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
    size = snap.numeric(DataRole.POINT_SIZE)
    assert size.name == "('met', 2)" and list(size) == [4., 2.]

    # A mapping and the split selected later by add() belong to the same source.
    host = pd.DataFrame({"x": [1., 2.], "y": [2., 3.], "site": ["A", "B"]})
    faceted = lp.scatter(host, x="x", y="y").facet_column("site")
    data = {"u": [2., 8.], "v": [3., 7.], "site": ["B", "A"]}
    layer = Layer(Element.point(), data=data, x="u", y="v")
    _, added = faceted.copy().add(layer, split="site").get_recipe().bindings()
    assert {r.selector.key for r in added.requirements} == {"u", "v", "site"}

    wide = host.assign(z=[3., 4.])
    faceted.overlay(lp.line(wide, x="x", y=lp.cols["y", "z"]), split="site")
    recipe = faceted.get_recipe()
    base, added = recipe.bindings()
    split, = (r for r in added.requirements if r.role.endswith(".split"))
    assert split.selector.key == "site" and split.shape == ["plot.added_layers[0].plot.rows"]
    with pytest.raises(KeyError) as caught:
        recipe.build({base.name: host, added.name: wide.assign(site=["Z", "A"])})
    assert caught.value.args == ("Z",)

    # Both crossed split lookups must see the same post-mutation snapshot.
    grid = host.assign(row=["R1", "R2"])
    source = grid.copy()
    overlay = lp.scatter(source, x="x", y="y")
    source["extra"] = [9, 10]
    chart = lp.scatter(grid, x="x", y="y").facet_grid(row="row", column="site")
    chart.overlay(overlay, split_row="row", split_column="site")
    _, _, batch = chart.get_recipe().bindings()
    assert {r.selector.key for r in batch.requirements} == {"row", "site"}

    t = 1_800_000_000_000_000_000
    table = pl.DataFrame({
        "t": pl.Series([t, t + 1], dtype=pl.Datetime("ns", "UTC")),
        "d": pl.Series([5, 9], dtype=pl.Duration("ms")),
    })
    drawing = lp.Drawing(axes=("x", "y"))
    drawing.add(Layer(Element.point(), data=table, x="t", y="d"))
    recipe = drawing.get_recipe()
    binding, = recipe.bindings()
    assert {r.selector.key for r in binding.requirements} == {"t", "d"}
    rebuilt = recipe.build({binding.name: table.reverse()})
    timed = rebuilt.read_element(rebuilt.element_ref(0))
    assert [v.unix_ns for v in timed.axis(DataRole.X).get_instant()] == [t + 1, t]

    direct = Layer(Element.point(), x=table["t"], y=table["d"])
    recipe = lp.Drawing(axes=("x", "y")).add(direct).get_recipe()
    rebuilt = recipe.build({
        "layer_0_x": TimeValues.unix_ns("t", [t + 2, t + 3]),
        "layer_0_y": np.array([15_000_000, 25_000_000], dtype="timedelta64[ns]"),
    })
    timed = rebuilt.read_element(rebuilt.element_ref(0))
    assert [v.unix_ns for v in timed.axis(DataRole.X).get_instant()] == [t + 2, t + 3]
    durations = timed.axis(DataRole.Y).get_duration()
    assert [v.nanoseconds for v in durations] == [15_000_000, 25_000_000]


def test_round7_pixel_data_scalar_rgba8_components_and_limits() -> None:
    import numpy as np
    import pandas as pd
    import polars as pl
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
    nullable = pd.DataFrame({"a": pd.array([None], dtype="Float64"), "b": [0.]})
    polars = pl.DataFrame({"a": pl.Series([None], dtype=pl.Float64), "b": [0.]})
    for frame in (nullable, polars):
        assert cells(recipe.build({binding.name: frame})) == [missing, valid]
    with pytest.raises(lp.DataError):
        recipe.build({binding.name: masked.data})
    with pytest.raises(lp.DataError):
        recipe.build({binding.name: nullable.astype("float64")})

    rgba = np.array([[[255, 0, 0, 255], [0, 255, 0, 128]]], dtype=np.uint8)
    image = drawing(PixelData.rgba8(rgba, extent=extent))
    assert cells(image) == rgba[0].tolist()
    recipe = image.get_recipe()
    binding, = recipe.bindings()
    assert cells(recipe.build({binding.name: rgba[:, ::-1].tolist()})) == rgba[0, ::-1].tolist()
    rgb = lp.Drawing().size(64, 48).add(
        Element.rect(0, 0, 64, 48).fill(lp.Color(10, 20, 30))
    ).pixels(pixel_format="rgb8")
    assert cells(recipe.build({binding.name: rgb})) == [[10, 20, 30, 255]] * 2
    with pytest.raises(lp.DataError):
        recipe.build({binding.name: rgba[:, :, :3]})
    with pytest.raises((lp.DataError, TypeError)):
        recipe.build({binding.name: rgba.astype(np.float32)})

    scale = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    a, b = np.array([[0., 1.]]), np.array([[1., 0.]])
    image = drawing(PixelData.components([a, b], scale, extent=extent))
    recipe = image.get_recipe()
    first, second = recipe.bindings()
    swapped = recipe.build({first.name: b, second.name: a})
    assert cells(swapped) == [[255, 0, 0, 255], [0, 255, 0, 255]]


def test_round7_frozen_drawn_element_detached_gc_and_zero_callbacks() -> None:
    import numpy as np
    import pandas as pd
    from lichtung_plot.composition import CompositionPlan

    calls = []

    def build(ctx):
        calls.append(ctx.row_slots)
        return Element.rect(10, 20, 30, 40).fill(lp.Color(200, 0, 0)).transform("figure_px")

    df = pd.DataFrame({"x": [1.]})
    callback, source = weakref.ref(build), weakref.ref(df)
    src = lp.Drawing().size(100, 80).add(
        Layer(Element.custom(per="row", build=build), data=df, x="x", y="x"), name="box"
    )
    piece = src.render().drawn_element(src.element_ref("box"))
    del src, df, build
    gc.collect()
    assert callback() is None and source() is None
    assert calls == [(0,)]

    other = lp.Drawing().size(100, 80).add(
        Element.rect(5, 5, 50, 50).fill(lp.Color(0, 120, 220)).transform("figure_px"), name="blue"
    )
    out = other.render()
    blue = out.drawn_element(other.element_ref("blue"))

    def has_ink(owner, color):
        pixels = np.asarray(owner.pixels(transparent=True).view)
        return np.any(np.all(pixels == color, axis=-1))

    # Each Python entrance must paint the detached fragment, then honor a different supply.
    direct = lp.Drawing().size(160, 120).add(piece)
    frozen = Element.frozen(piece).at((50, 40), transform="figure_px").anchor("center")
    group = lp.Drawing().size(160, 120).add(Layer(Element.group([frozen.offset(4, -3)])))
    canvas = lp.Canvas.grid(1, 1).size(160, 120).panel(0, 0, piece)
    red_ink, blue_ink = [200, 0, 0, 255], [0, 120, 220, 255]
    for owner in (direct, group, canvas):
        assert has_ink(owner, red_ink)
        recipe = owner.get_recipe()
        binding, = recipe.bindings()
        assert binding.requirements[0].value_type == "frozen"
        assert has_ink(recipe.build({binding.name: blue}), blue_ink)

    plan = CompositionPlan(lp.Drawing().size(160, 120), [Placement(piece, box=(10, 10, 80, 60))])
    assert has_ink(plan.compose(), red_ink)
    recipe = plan.get_recipe()
    binding, = recipe.bindings()
    replay = recipe.composition({binding.name: blue}).compose()
    assert has_ink(replay, blue_ink)
    assert calls == [(0,)]

    recipe = direct.get_recipe()
    binding, = recipe.bindings()
    for invalid in (out, lp.compose(out, []), pd.DataFrame({"x": [1.]})):
        with pytest.raises(lp.DataError):
            recipe.build({binding.name: invalid})


def test_round7_wide_temporal_scatter_line_and_parquet() -> None:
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

    values = TimeValues.unix_ns("t", [t, t + 1])
    direct = lp.scatter(df, x=values, y=lp.cols["a", "b"]).get_recipe()
    built = direct.build({"x": TimeValues.unix_ns("t", [t + 2, t + 3]), "data": replacement})
    instants = built.data(DataRole.X).axis().get_instant()
    assert [v.unix_ns for v in instants] == [t + 2, t + 2, t + 3, t + 3]


def test_round9_fresh_native_text_compose_plan_recipe_callbacks_and_readback() -> None:
    from lichtung_plot.errors import CancelledError
    from lichtung_plot.operation import CancelToken
    from lichtung_plot.theme import TextTheme

    base = lp.Drawing().size(230, 140).render()
    theme = TextTheme(
        family="serif", font_size=14., color=lp.Color(20, 40, 60), weight="normal", line_height=1.2,
    )
    rows = []

    def row_label(ctx):
        rows.append(ctx.row_slots)
        i, = ctx.row_slots
        label = Element.text(lp.Text(f"Row {i}", style=theme))
        return label.transform("figure_px").offset(30, 25 + 30 * i)

    layer = Layer(Element.custom(per="row", build=row_label), x=[1., 2.], y=[3., 4.])
    assert rows == []
    composed = base.compose(layer, at=(10, 10))
    assert rows == [(0,), (1,)]
    assert {"Row 0", "Row 1"} <= set(_svg_texts(composed))
    assert composed.pixels().view != base.pixels().view
    assert rows == [(0,), (1,)]

    groups = []

    def group_label(ctx):
        groups.append(ctx.group)
        return Element.text(f"Group {ctx.group}").transform("figure_px").offset(50, 40)

    layer = Layer(
        Element.custom(per="group", build=group_label),
        x=[1., 2., 3.], y=[4., 5., 6.], group=["male", "female", "female"],
    )
    composed = base.compose(layer, at=(0, 0))
    assert {"Group male", "Group female"} <= set(_svg_texts(composed))
    assert groups == ["male", "female"]

    error = RuntimeError("custom text boom")

    def boom(ctx):
        raise error

    with pytest.raises(RuntimeError) as caught:
        base.compose(Layer(Element.custom(per="row", build=boom), x=[1.], y=[2.]), at=(0, 0))
    assert caught.value is error

    token = CancelToken()
    seen = []

    def cancel_after_first(ctx):
        seen.append(ctx.row_slots)
        token.cancel()
        return Element.text("cancelled")

    layer = Layer(Element.custom(per="row", build=cancel_after_first), x=[1., 2.], y=[3., 4.])
    with pytest.raises(CancelledError):
        base.compose(layer, at=(0, 0), cancel=token)
    assert seen == [(0,)]
