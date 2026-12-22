"""Authored guide declarations captured by the installed Python API."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, DataError, NumericFormat, Text, scatter
from lichtung_plot.guides import (
    Legend, LegendAnchor, LegendEdit, LegendEntry, LegendGroup, LegendRef, LegendSymbol,
)
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import (
    AlphaMapping, ColorDomain, ContinuousColorScale, Normalization, ScaleChannel,
)
from lichtung_plot.text import TextLayout, TextTarget


def test_symbol_none_inherits_color_but_disables_an_outline():
    for factory in (LegendSymbol.point, LegendSymbol.fill):
        assert factory() == factory(None)
        assert factory() != factory(outline=None)
    color = Color(16, 32, 48)
    assert LegendSymbol.fill(color) == LegendSymbol.fill(color, outline=None)


def test_builtin_point_shape_names_round_trip_as_style_values():
    from lichtung_plot.plots import InteractionStyle
    from lichtung_plot.style import PointShape

    for name in (
        "circle",
        "square",
        "diamond",
        "triangle_up",
        "triangle_down",
        "plus",
        "cross",
        "asterisk",
        "hollow_circle",
        "hollow_square",
        "hollow_triangle_up",
        "hollow_diamond",
    ):
        assert getattr(PointShape, name)().kind == name
        style = InteractionStyle("G1", point_shape=name)
        assert style.point_shape == name
        assert style.copy_with(point_shape="circle").point_shape == "circle"


def test_legend_entries_capture_order_and_freeze_at_the_named_anchor():
    blue = LegendSymbol.fill(Color(16, 32, 48, alpha=0.375))
    entries = [LegendEntry("Treatment", LegendSymbol.point()), LegendEntry(Text("Control"), blue)]
    group = LegendGroup.entries(entries, title=Text("Sample"))
    entries.clear()
    out = Canvas.grid(1, 1).panel(0, 0, group).name_panel(0, 0, "key").render()
    anchor = PanelPath.root().panel("key")
    assert out.text_metrics(TextTarget.guide_entry(0, 1), panel=anchor).visible_bounds is not None
    root = ElementTree.fromstring(out.encode("svg", preserve_text=True))
    assert ["".join(t.itertext()) for t in root.findall(".//{*}text")] == ["Sample", "Treatment", "Control"]

    point, = root.findall(".//{*}circle")
    assert point.get("fill-opacity", "1") == "1"
    assert any(key.get("fill-opacity") == "0.375" for key in root.findall(".//{*}polygon"))

    def title_center(alignment):
        title = Text("Sample", layout=TextLayout(alignment=alignment))
        group = LegendGroup.entries([LegendEntry("Treatment", LegendSymbol.point()),
                                     LegendEntry("Control", blue)], title=title)
        page = Canvas.grid(1, 1).panel(0, 0, group).render()
        metrics = page.text_metrics(TextTarget.guide_title(0), panel=PanelPath.root().panel(0, 0))
        bounds = metrics.page_logical_bounds
        return bounds.left + bounds.width / 2

    default = out.text_metrics(TextTarget.guide_title(0), panel=anchor).page_logical_bounds
    left, right = title_center("start"), title_center("end")
    assert right > left
    assert default.left + default.width / 2 == pytest.approx((left + right) / 2, abs=.002)


def test_colorbar_retains_scale_and_format_callbacks_per_placement():
    from lichtung_plot import Theme, heatmap
    from lichtung_plot.layout import RelativeSpacing

    theme = Theme.publication()
    lengths = theme.legend.gradient_lengths
    assert lengths.heatmap_fraction == 1.0
    half = lengths.copy_with(heatmap_fraction=0.5, thickness=RelativeSpacing(1.5))
    assert half.copy_with(preferred=lengths.preferred) == half
    with pytest.raises(TypeError):
        half.copy_with(heatmap_fraction=True)
    with pytest.raises(TypeError):
        type(half)(minimum=half.minimum, preferred=half.preferred, heatmap_fraction=True)
    with pytest.raises(DataError, match="binary64"):
        ContinuousColorScale.sequential().with_ticks([2**53 + 1])
    with pytest.raises(DataError, match="fraction"):
        half.copy_with(heatmap_fraction=1.1)
    log = ContinuousColorScale.sequential(
        normalization=Normalization.log(10.0), domain=ColorDomain(1.0, 100.0),
    ).with_ticks([1.0, 10.0, 100.0])
    assert log.copy_with().tick_positions == [1.0, 10.0, 100.0]
    assert log.with_ticks(count=3).tick_positions is None
    assert log.with_ticks(count=3).tick_count == 3
    with pytest.raises(TypeError):
        log.with_ticks(count=True)
    with pytest.raises(TypeError):
        log.with_ticks([True, 10.0])
    with pytest.raises(DataError, match="increasing"):
        log.with_ticks([1.0, 1.0])

    def measured(direction):
        legend = theme.legend.copy_with(gradient_lengths=half, colorbar_tick_direction=direction)
        plot = heatmap(grid=[[1.0, 10.0], [100.0, None]]).size(540, 480)
        output = plot.theme(theme.copy_with(legend=legend)).continuous_color_scale(log).render()
        root = ElementTree.fromstring(output.encode("svg", preserve_text=True))
        bar = next(r for r in root.findall(".//{*}rect") if r.get("fill", "").startswith("url("))
        cells = root.find(".//{*}clipPath/{*}rect")
        assert float(bar.get("height")) == pytest.approx(float(cells.get("height")) / 2, abs=0.001)
        right = float(bar.get("x")) + float(bar.get("width"))
        ticks = []
        for line in root.findall(".//{*}polyline"):
            points = [tuple(map(float, p.split(","))) for p in line.get("points").split()]
            if len(points) == 2 and points[0][0] <= right <= points[1][0] and points[0][1] == points[1][1]:
                ticks.append((points[0][1] - float(bar.get("y"))) / float(bar.get("height")))
        return sorted(ticks)

    assert measured("both") == pytest.approx([0, 0.5, 1], abs=0.001)
    assert measured(None) == []

    boundaries = ContinuousColorScale.binned([-4., -2., 0., 2., 4.])
    with pytest.raises(DataError):
        boundaries.with_ticks([-3., 4.])
    with pytest.raises(DataError):
        boundaries.with_ticks(count=3)
    supplied = []

    def boundary_labels(ctx):
        supplied.append((ctx.domain.scale_limits, len(ctx.values)))
        return ctx.format_builtin()

    partial = heatmap(grid=[[-4., -1.], [1., 4.]]).size(600, 400)
    partial.continuous_color_scale(boundaries.with_ticks([-2., 0., 2.]))
    partial.color_label_format(NumericFormat.set_function(boundary_labels)).render()
    assert supplied == [((-4., 4.), 3)]

    cells = []
    calls = []

    def normalize(x):
        calls.append(x)
        return x

    def inverse(x):
        calls.append(x)
        return x

    def labels(ctx):
        cells.append(ctx.owner.canvas_cell)
        return ctx.format_builtin()

    transform, formatter = weakref.ref(normalize), weakref.ref(labels)
    scale = ContinuousColorScale.sequential(
        normalization=Normalization.function(normalize, inverse),
    )
    bar = LegendGroup.colorbar(
        scale, domain=ColorDomain(0, 1), format=NumericFormat.set_function(labels),
    )
    assert scale.domain is None
    explicit = ContinuousColorScale.sequential(
        domain=ColorDomain(0, 1), normalization=Normalization.function(normalize, inverse),
    )
    calls.clear()
    explicit = explicit.with_ticks([0., 0.375, 1.])
    assert calls == []
    assert explicit.copy_with().tick_positions == [0., 0.375, 1.]
    calls.clear()
    LegendGroup.colorbar(explicit, domain=ColorDomain(0, 1))
    with pytest.raises(DataError, match="domain"):
        LegendGroup.colorbar(explicit, domain=ColorDomain(2, 3))
    assert calls == []
    assert explicit.domain == ColorDomain(0, 1)
    del explicit, scale, normalize, labels
    page = Canvas.grid(1, 2).panel(0, 0, bar).panel(0, 1, bar)
    del bar
    out = page.render()
    assert sorted(cells) == [(0, 0), (0, 1)]
    page.panel(0, 0, Text("first"), overwrite=True)
    assert transform() is not None and formatter() is not None
    page.panel(0, 1, Text("second"), overwrite=True)
    assert transform() is None and formatter() is None
    target = TextTarget.guide_number(0, 1)
    assert out.text_metrics(target, panel=PanelPath.root().panel(0, 1)).visible_bounds is not None


def test_alpha_legend_group_component_and_anchor_callbacks():
    calls = []

    def labels(ctx):
        calls.append(ctx.owner.canvas_cell)
        return ctx.format_builtin()

    formatter = weakref.ref(labels)
    mapping = AlphaMapping.linear((0, 1), (0, 1))
    symbol = LegendSymbol.fill(Color(16, 32, 48))
    group = LegendGroup.alpha(
        mapping, symbol, format=NumericFormat.set_function(labels),
    )
    multi = LegendSymbol.combine([LegendSymbol.point(), LegendSymbol.line()])
    with pytest.raises(DataError, match="component"):
        LegendGroup.alpha(mapping, multi)
    with pytest.raises(TypeError, match="[Bb]oolean"):
        LegendGroup.alpha(mapping, multi, component=True)

    class Part:
        def __index__(self):
            return 1

    LegendGroup.alpha(mapping, multi, component=Part())
    legend = Legend.groups([group])
    source = legend.source[0]
    page = Canvas.grid(1, 1).panel(0, 0, source)
    assert calls == []
    del group, legend, source, labels, mapping, symbol, multi
    gc.collect()
    assert formatter() is not None
    page.render()
    assert calls == [(0, 0)]
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert formatter() is None


def test_legend_groups_source_routes_sections_and_reuses_callbacks_per_section():
    assert Legend.shared().source == "shared"
    named = Legend.from_panel("profile")
    assert isinstance(named.source, PanelPath)
    assert named.source == PanelPath.root().panel("profile")
    assert Legend.from_panel((0, 1)).source == PanelPath.root().panel(0, 1)
    with pytest.raises(ValueError):
        Legend.groups([])

    calls = 0

    def labels(ctx):
        nonlocal calls
        calls += 1
        return ctx.format_builtin()

    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 10))
    bar = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels))
    strip = LegendGroup.swatches(
        ["#3B6FB6", Color(208, 128, 66, alpha=0.8)],
        labels=["A", "B"], title=Text.math("Palette"),
    )
    legend = Legend.groups([strip, bar, bar])
    assert legend.source == (strip, bar, bar)
    anchor = PanelPath.root().panel(0, 0)
    out = Canvas.grid(1, 1).panel(0, 0, legend).render()
    assert calls == 2
    assert out.text_metrics(TextTarget.guide_title(0), panel=anchor).visible_bounds is not None
    assert out.text_metrics(TextTarget.guide_number(1, 0), panel=anchor).visible_bounds is not None
    assert out.text_metrics(TextTarget.guide_number(2, 0), panel=anchor).visible_bounds is not None


def test_legend_groups_keep_callbacks_independently_and_reclaim_after_replacement():
    def normalize(x):
        return x

    def labels_a(ctx):
        return ctx.format_builtin()

    def labels_b(ctx):
        return ctx.format_builtin()

    normalize_ref = weakref.ref(normalize)
    a_ref, b_ref = weakref.ref(labels_a), weakref.ref(labels_b)
    scale = ContinuousColorScale.sequential(
        domain=ColorDomain(0, 1),
        normalization=Normalization.function(normalize, lambda x: x),
    )
    first = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels_a))
    second = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels_b))
    legend = Legend.groups([first, second])
    kept = legend.source[0]
    page = Canvas.grid(1, 1).panel(0, 0, legend)
    del scale, normalize, labels_a, labels_b, first, second, legend
    gc.collect()
    assert normalize_ref() is not None and a_ref() is not None and b_ref() is not None

    # Canvas owns the other section; kept retains only its own source group.
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert normalize_ref() is not None and a_ref() is not None and b_ref() is None

    del kept
    gc.collect()
    assert normalize_ref() is None and a_ref() is None


def test_legend_groups_propagates_length_errors():
    failure = LookupError("length refused")

    class BadLength(list):
        def __len__(self):
            raise failure

    group = LegendGroup.entries([LegendEntry("key", LegendSymbol.fill(Color(16, 32, 48)))])
    with pytest.raises(LookupError) as caught:
        Legend.groups(BadLength([group]))
    assert caught.value is failure


def test_legend_image_key_validates_and_exports_visible_image_hits():
    from lichtung_plot.composition import ImageAsset
    from lichtung_plot.guides import GuideHit

    asset = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">'
        b'<rect width="20" height="20" fill="#102030"/></svg>'
    )
    with pytest.raises(TypeError, match="[Bb]oolean"):
        LegendSymbol.image(asset, key_size=(True, 10))
    symbol = LegendSymbol.image(asset, key_size=(20, 20))
    frame = Canvas.grid(1, 1).panel(0, 0, symbol).render_for_picking()
    root = ElementTree.fromstring(frame.output.encode("svg", preserve_text=True))
    fixed = next(node for node in root.iter() if node.tag.endswith("svg") and "x" in node.attrib)
    x = float(fixed.attrib["x"]) + float(fixed.attrib["width"]) / 2
    y = float(fixed.attrib["y"]) + float(fixed.attrib["height"]) / 2
    (hit,) = frame.hit_test(x, y)
    guide = hit.guide
    assert isinstance(guide, GuideHit)
    assert (guide.kind, guide.section, guide.index, guide.part) == ("image", 0, 0, 0)
    assert guide.color is None and guide.outline is None and guide.value is None


def test_legend_content_reentrant_sequence_does_not_overwrite_newer_plan():
    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    old = LegendGroup.colorbar(scale, title="old")
    newer = LegendGroup.colorbar(scale, title="newer")
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).legend_content(append=old)

    class Reentrant(list):
        def __len__(self):
            plot.legend_content(replace=newer)
            return super().__len__()

    with pytest.raises(RuntimeError, match="stale"):
        plot.legend_content(append=Reentrant([old]))
    content = plot.get_legend_content()
    assert content.is_replace and content.replace_groups == (newer,)


def test_legend_content_getter_and_slot_replace_independent_groups():
    def labels_a(ctx):
        return ctx.format_builtin()

    def labels_b(ctx):
        return ctx.format_builtin()

    a_ref, b_ref = weakref.ref(labels_a), weakref.ref(labels_b)
    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    first = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels_a))
    second = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels_b))
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).legend_content(
        prepend=first, append=second,
    )
    kept = plot.get_legend_content().prepend_groups[0]
    page = Canvas.grid(1, 1).panel(0, 0, plot)
    del plot, first, second, labels_a, labels_b, scale
    gc.collect()
    assert a_ref() is not None and b_ref() is not None
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert a_ref() is not None
    assert b_ref() is None
    del kept
    gc.collect()
    assert a_ref() is None


def test_legend_ref_raw_keys_readback_and_sequence_errors():
    reference = LegendRef.group(
        "entries", field=True, channel=ScaleChannel.POINT_COLOR,
    ).entry_pair([(True, 1), ("site", "A")])
    assert reference.field_key is True and type(reference.field_key) is bool
    assert reference.channel_value is ScaleChannel.POINT_COLOR
    assert reference.entry_pairs == ((True, 1), ("site", "A"))
    assert [type(value) for value in reference.entry_pairs[0]] == [bool, int]
    assert reference != LegendRef.group(
        "entries", field=True, channel=ScaleChannel.POINT_COLOR,
    ).entry_pair([(1, 1), ("site", "A")])

    failure = LookupError("length refused")

    class BadLength(list):
        def __len__(self):
            raise failure

    with pytest.raises(LookupError) as caught:
        LegendRef.group("entries", fields=BadLength([True]))
    assert caught.value is failure
    with pytest.raises(LookupError) as caught:
        LegendRef.group("entries").entry_pair(BadLength([(True, 1)]))
    assert caught.value is failure


def test_legend_ref_target_unit_and_domain_protocol():
    from decimal import Decimal
    from fractions import Fraction
    import numpy as np

    ref = LegendRef.group("alpha", target="fill", unit="bin", domain=(Decimal("-0.0"), Fraction(3, 2)))
    assert (ref.target_value, ref.unit_value, ref.domain_bounds) == ("fill", "bin", (0.0, 1.5))
    for bad in ([0.0, 1.0], (0.0,), (True, 1.0), (0.0, np.bool_(True))):
        with pytest.raises(TypeError):
            LegendRef.group("colorbar", domain=bad)
    failure = LookupError("bad float")

    class BadFloat:
        def __float__(self):
            raise failure

    with pytest.raises(LookupError) as caught:
        LegendRef.group("colorbar", domain=(BadFloat(), 1.0))
    assert caught.value is failure


def test_legend_ref_owner_path_readback_and_protocol():
    ref = LegendRef.group("entries", owner="left")
    assert LegendRef.group("entries", owner=None).owner_path is None
    assert ref.owner_path == PanelPath.root().panel("left")
    assert LegendEdit.remove(ref).target.owner_path == ref.owner_path
    assert ref == LegendRef.group("entries", owner="left")
    assert ref != LegendRef.group("entries", owner="right")

    failure = AttributeError("original")

    class Raising:
        def __index__(self):
            raise failure

    with pytest.raises(AttributeError) as caught:
        LegendRef.group("entries", owner=(Raising(), 0))
    assert caught.value is failure

    calls = []

    class Lying:
        def __index__(self):
            calls.append(1)
            return 6

        def __getattribute__(self, name):
            if name == "__index__":
                return lambda: 8
            return object.__getattribute__(self, name)

    lying = LegendRef.group("entries", owner=(Lying(), 0))
    assert lying.owner_path == PanelPath.root().panel(6, 0)
    assert calls == [1]

    class Fake:
        pass

    fake = Fake()
    fake.__index__ = lambda: 4
    with pytest.raises(TypeError):
        LegendRef.group("entries", owner=(fake, 0))


def test_legend_symbol_build_custom_hit_and_python_roots():
    from lichtung_plot import Element
    from lichtung_plot.layout import PanelPath, RectRef
    from lichtung_plot.style import Paint

    calls = []

    def build():
        calls.append(1)
        return Element.rect(-6.0, -4.0, 12.0, 8.0).fill(
            Paint.solid(Color(20, 120, 180))
        )

    callback = weakref.ref(build)
    symbol = LegendSymbol.build(build, key_size=(40.0, 20.0))
    combined = LegendSymbol.combine([LegendSymbol.fill(Color(1, 2, 3)), symbol])
    page = Canvas.grid(1, 1).panel(0, 0, combined)
    del build, symbol, combined
    gc.collect()
    assert callback() is not None and calls == []

    frame = page.render_for_picking()
    assert calls == [1]
    panel = frame.output.layout_report().rect(
        RectRef.panel(PanelPath.root().panel(0, 0))
    )
    hits = frame.hit_test(panel.left + panel.width * 0.5, panel.top + panel.height * 0.5)
    guide = next(hit.guide for hit in hits if hit.guide.kind == "custom")
    assert (guide.section, guide.index, guide.part) == (0, 0, 1)
    assert guide.color is None and guide.outline is None

    copied = page.copy()
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert callback() is not None
    del copied
    gc.collect()
    assert callback() is None


def test_legend_symbol_build_callback_exception_retry():
    from lichtung_plot import Element
    from lichtung_plot.style import Paint

    class Failure(Exception):
        pass

    failure = Failure("authored callback failure")
    calls = []

    def build():
        calls.append(1)
        if len(calls) == 1:
            raise failure
        return Element.rect(-4.0, -3.0, 8.0, 6.0).fill(
            Paint.solid(Color(1, 2, 3))
        )

    page = Canvas.grid(1, 1).panel(0, 0, LegendSymbol.build(build))
    with pytest.raises(Failure) as caught:
        page.render()
    assert caught.value is failure
    page.render()
    assert len(calls) == 2


def test_legend_edits_isolate_per_edit_and_per_item_callback_roots():
    def setup():
        build_a, build_b, build_u = (lambda: None), (lambda: None), (lambda: None)
        ref = LegendRef.group("entries", field="group").entry("A")
        ins = LegendEdit.insert(
            LegendAnchor.after(ref),
            [LegendEntry("a", LegendSymbol.build(build_a)), LegendEntry("b", LegendSymbol.build(build_b))],
        )
        upd = LegendEdit.update(ref, symbol=LegendSymbol.build(build_u))
        plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).legend_content(edit=[ins, upd])
        kept_edit = plot.get_legend_content().edits[0]
        kept_item = kept_edit.items[0]
        plot.legend_content()
        return kept_edit, kept_item, weakref.ref(build_a), weakref.ref(build_b), weakref.ref(build_u)

    kept_edit, kept_item, a_ref, b_ref, u_ref = setup()
    gc.collect()
    assert u_ref() is None and a_ref() is not None and b_ref() is not None
    del kept_edit
    gc.collect()
    assert b_ref() is None and a_ref() is not None
    del kept_item
    gc.collect()
    assert a_ref() is None


def test_legend_edits_reentrant_sequence_and_length_errors():
    ref = LegendRef.group("entries", field="group").entry("A")
    entry = LegendEntry("extra", LegendSymbol.fill(Color(16, 32, 48)))
    group = LegendGroup.entries([entry])
    op = LegendEdit.remove(ref)
    failure = LookupError("edit sequence refused")

    class BadLength(list):
        def __len__(self):
            raise failure

    page = Canvas.grid(1, 1).legend_content(edit=op)
    with pytest.raises(LookupError) as caught:
        LegendEdit.insert(LegendAnchor.after(ref), BadLength([entry]))
    assert caught.value is failure
    with pytest.raises(LookupError) as caught:
        page.legend_content(edit=BadLength([op]))
    assert caught.value is failure
    assert page.get_legend_content().edits == (op,)

    class Reentrant(list):
        def __len__(self):
            page.legend_content(replace=group)
            return super().__len__()

    with pytest.raises(RuntimeError, match="stale"):
        page.legend_content(edit=Reentrant([op]))
    assert page.get_legend_content().replace_groups == (group,)


def test_recipe_legend_readback_keeps_native_slots_and_retires_replaced_formatters():
    ref = LegendRef.group("entries", field="site").entry("A")
    entry = LegendEntry("extra", LegendSymbol.line(Color(16, 32, 48)))
    edit = LegendEdit.insert(LegendAnchor.after(ref), [entry, ref])
    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    source = Canvas.grid(1, 1).legend_content(append=LegendGroup.colorbar(scale), edit=edit)
    loaded = source.get_recipe().build().get_legend_content()
    assert loaded.append_groups == source.get_legend_content().append_groups
    assert loaded.edits[0].items == (entry, ref)

    def format_value(ctx):
        return ctx.format_builtin()

    formatter = weakref.ref(format_value)
    group = LegendGroup.colorbar(scale, format=NumericFormat.value_function(format_value))
    receiver = Canvas.grid(1, 1).legend_content(append=group, edit=edit)
    copied = receiver.copy()
    del group, format_value
    receiver.apply_style(source.get_recipe().style())
    assert receiver.get_legend_content().edits == (edit,)
    assert formatter() is not None
    del copied
    gc.collect()
    assert formatter() is None
    # The occurrence and its broadcast template share this formatter. A
    # detached snapshot owns an independent pin until it too is discarded.
    def host(section):
        child = scatter(x=[1, 2], y=[3, 4]).legend_content(append=section)
        # The same callback is pinned by both stores on every occurrence.
        child.component(section, side="right")
        plot = scatter(x=[1, 2], y=[3, 4]).facet_column(["a", "b"])
        plot.inset(child, target="all", rect=(.2, .2, .5, .5))
        return Canvas.grid(1, 1).panel(0, 0, plot)

    def inset_format(ctx):
        return ctx.format_builtin()

    formatter = weakref.ref(inset_format)
    receiver = host(LegendGroup.colorbar(scale, format=NumericFormat.value_function(inset_format)))
    detached = receiver.get_panel((0, 0))
    del inset_format
    receiver.apply_style(host(LegendGroup.colorbar(scale)).get_recipe(scope="style"))
    assert formatter() is not None
    del detached
    gc.collect()
    assert formatter() is None
