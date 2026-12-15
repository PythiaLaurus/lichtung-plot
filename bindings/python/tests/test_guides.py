"""Authored guide declarations captured by the installed Python API."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, DataError, NumericFormat, Text
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import AlphaMapping, ColorDomain, ContinuousColorScale, Normalization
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
    from lichtung_plot.composition import ImageAsset, ObjectPosition
    from lichtung_plot.layout import PositionComponent
    from lichtung_plot.guides import GuideHit

    asset = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">'
        b'<rect width="20" height="20" fill="#102030"/></svg>'
    )
    symbol = LegendSymbol.image(
        asset,
        fit="cover",
        position=ObjectPosition(PositionComponent.percent(50), PositionComponent.percent(50)),
        key_size=(20, 20),
    )
    with pytest.raises(TypeError):
        LegendSymbol.image("missing.png")
    with pytest.raises(TypeError, match="[Bb]oolean"):
        LegendSymbol.image(asset, key_size=(True, 1))
    for invalid in ("20x20", [20, 10], (20, 10, 5)):
        with pytest.raises((TypeError, ValueError)):
            LegendSymbol.image(asset, key_size=invalid)
    for invalid in ((float("inf"), 10), (0, 10), (float("nan"), 10)):
        with pytest.raises(DataError):
            LegendSymbol.image(asset, key_size=invalid)
    with pytest.raises(DataError):
        LegendSymbol.image(asset, fit="stretch")
    with pytest.raises((TypeError, ValueError)):
        LegendSymbol.image(asset, position="nowhere")
    frame = Canvas.grid(1, 1).panel(0, 0, symbol).render_for_picking()
    root = ElementTree.fromstring(frame.output.encode("svg", preserve_text=True))
    fixed = next(node for node in root.iter() if node.tag.endswith("svg") and "x" in node.attrib)
    x = float(fixed.attrib["x"]) + float(fixed.attrib["width"]) / 2
    y = float(fixed.attrib["y"]) + float(fixed.attrib["height"]) / 2
    (hit,) = frame.hit_test(x, y)
    guide = hit.guide
    assert isinstance(guide, GuideHit)
    assert guide.kind == "image"
    assert (guide.section, guide.index, guide.part) == (0, 0, 0)
    assert guide.color is None and guide.outline is None and guide.value is None
