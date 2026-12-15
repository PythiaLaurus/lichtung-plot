"""Authored guide declarations captured by the installed Python API."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, DataError, NumericFormat, Text, scatter
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendRef, LegendSymbol
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import (
    AlphaMapping, ColorDomain, ContinuousColorScale, Normalization, ScaleChannel,
)
from lichtung_plot.text import TextTarget


def test_symbol_none_inherits_color_but_disables_an_outline():
    for factory in (LegendSymbol.point, LegendSymbol.fill):
        assert factory() == factory(None)
        assert factory() != factory(outline=None)
    color = Color(16, 32, 48)
    assert LegendSymbol.fill(color) == LegendSymbol.fill(color, outline=None)


def test_legend_entries_capture_order_and_freeze_at_the_named_anchor():
    blue = LegendSymbol.fill(Color(16, 32, 48, alpha=0.375))
    entries = [LegendEntry("Treatment", blue), LegendEntry(Text("Control"), blue)]
    group = LegendGroup.entries(entries, title=Text("Sample"))
    entries.clear()
    out = Canvas.grid(1, 1).panel(0, 0, group).name_panel(0, 0, "key").render()
    anchor = PanelPath.root().panel("key")
    assert out.text_metrics(TextTarget.guide_entry(0, 1), panel=anchor).visible_bounds is not None
    root = ElementTree.fromstring(out.encode("svg", preserve_text=True))
    assert ["".join(t.itertext()) for t in root.findall(".//{*}text")] == ["Sample", "Treatment", "Control"]


def test_colorbar_retains_scale_and_format_callbacks_per_placement():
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
    ).entry((True, 1, "1"))
    assert reference.kind == "entries"
    assert reference.field_key is True and type(reference.field_key) is bool
    assert reference.fields_keys is None
    assert reference.channel_value is ScaleChannel.POINT_COLOR
    assert reference.entry_value == (True, 1, "1")
    assert [type(value) for value in reference.entry_value] == [bool, int, str]
    assert reference.entry_pairs is None
    assert reference.alpha_sample_value is None
    assert reference.alpha_interval_bounds is None
    base = LegendRef.group("entries", field="site")
    assert base.entry_value is None and base.entry("A").entry_value == "A"
    fields = ["arm", "site"]
    captured = LegendRef.group("entries", fields=fields)
    fields.append("extra")
    assert captured.fields_keys == ("arm", "site")

    paired = LegendRef.group("entries", fields=("arm", "site")).entry_pair(
        [(True, 1), ("site", "A")]
    )
    assert paired.field_key is None
    assert paired.fields_keys == ("arm", "site")
    assert paired.entry_value is None
    assert paired.entry_pairs == ((True, 1), ("site", "A"))
    assert [type(value) for value in paired.entry_pairs[0]] == [bool, int]
    assert reference != LegendRef.group(
        "entries", field=True, channel=ScaleChannel.POINT_COLOR,
    ).entry((1, 1, "1"))

    alpha = LegendRef.group("alpha", field="power").alpha_sample(True)
    assert alpha.kind == "alpha"
    assert alpha.alpha_sample_value is True and type(alpha.alpha_sample_value) is bool
    assert LegendRef.group("alpha").alpha_interval(None, 2.5).alpha_interval_bounds == (None, 2.5)
    assert LegendRef.group("alpha").alpha_interval(float("-inf"), float("inf")).alpha_interval_bounds == (None, None)

    plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0])
    with pytest.raises(DataError, match="mutually exclusive"):
        plot.legend_content(replace=LegendRef.group("entries", field="a", fields=("b",)))
    with pytest.raises(DataError, match="exactly two"):
        plot.legend_content(replace=LegendRef.group("entries").entry_pair([("a", "b")]))
    with pytest.raises(DataError, match="not selectable members"):
        plot.legend_content(replace=LegendRef.group("colorbar").entry(0.0))
    with pytest.raises(DataError, match="Unavailable"):
        plot.legend_content(replace=[LegendRef.group("entries").entry({})])
    with pytest.raises(TypeError, match="str"):
        LegendRef.group("entries", fields="field")

    failure = LookupError("length refused")

    class BadLength(list):
        def __len__(self):
            raise failure

    with pytest.raises(LookupError) as caught:
        LegendRef.group("entries", fields=BadLength(["a"]))
    assert caught.value is failure
    with pytest.raises(LookupError) as caught:
        LegendRef.group("entries").entry_pair(BadLength([("a", "b")]))
    assert caught.value is failure

    group = LegendGroup.entries([
        LegendEntry("authored", LegendSymbol.fill(Color(16, 32, 48))),
        LegendRef.group("entries", field="group").entry("A"),
    ])
    plot.legend_content(replace=[reference, group])
    read = plot.get_legend_content().replace_groups
    assert isinstance(read[0], LegendRef) and read[0] == reference
    assert isinstance(read[1], LegendGroup) and read[1] == group
    with pytest.raises(DataError, match="automatic legend baseline"):
        Canvas.grid(1, 1).panel(0, 0, group)
    with pytest.raises(DataError, match="requires LegendContent::replace"):
        plot.legend_content(prepend=group)


def test_legend_ref_replace_preserves_callbacks_copy_and_frozen_output():
    calls = []

    def labels(ctx):
        calls.append(ctx.owner.canvas_cell)
        return ctx.format_builtin()

    labels_ref = weakref.ref(labels)
    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    bar = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels))
    plot = scatter(x=[0.0, 1.0, 2.0, 3.0], y=[1.0, 2.0, 1.0, 2.0]).hue(
        ["A", "A", "B", "B"]
    )
    selected = LegendRef.group(
        "entries", field="hue", channel=ScaleChannel.POINT_COLOR,
    ).entry("B")
    plot.legend_content(replace=[selected, bar])
    page = Canvas.grid(1, 1).size(640, 400).panel(0, 0, plot)
    out = page.render()
    assert calls == [(0, 0)]
    display = out.encode("svg", preserve_text=True).decode()
    assert ">B</text>" in display and ">A</text>" not in display
    kept = plot.get_legend_content().replace_groups[1]
    branch = plot.copy()
    del plot, bar, scale, selected, labels
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert labels_ref() is not None
    del branch, kept
    gc.collect()
    assert labels_ref() is None
    assert out.encode("svg", preserve_text=True).decode() == display
