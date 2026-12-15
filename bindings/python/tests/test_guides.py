"""Authored guide declarations captured by the installed Python API."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, DataError, NumericFormat, Text, scatter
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

def test_legend_symbol_build_custom_hit_lifetime_copies_and_freeze():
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
    entry = LegendEntry(
        "custom", LegendSymbol.combine([LegendSymbol.fill(Color(1, 2, 3)), symbol])
    )
    group = LegendGroup.entries([entry])
    legend = Legend.groups([group])
    source = legend.source[0]
    page = Canvas.grid(1, 1).panel(0, 0, source)
    del build, symbol, entry, group, legend, source
    gc.collect()
    assert callback() is not None and calls == []

    frame = page.render_for_picking()
    output = frame.output
    assert calls == [1]
    panel = output.layout_report().rect(RectRef.panel(PanelPath.root().panel(0, 0)))
    guide = None
    for y in range(int(panel.top), int(panel.top + panel.height), 4):
        for x in range(int(panel.left), int(panel.left + panel.width), 4):
            guide = next(
                (
                    hit.guide
                    for hit in frame.hit_test(x + 0.5, y + 0.5)
                    if hit.guide is not None and hit.guide.kind == "custom"
                ),
                None,
            )
            if guide is not None:
                break
        if guide is not None:
            break
    assert guide is not None
    assert (guide.section, guide.index, guide.part) == (0, 0, 1)
    assert guide.color is None and guide.outline is None and guide.value is None

    copied = page.copy()
    page.panel(0, 0, Text("replacement"), overwrite=True)
    gc.collect()
    assert callback() is not None
    del copied
    gc.collect()
    assert callback() is None
    assert output.encode("svg", preserve_text=True).startswith(b"<svg")


def test_legend_symbol_build_callback_exception_traceback_retry_and_reentry():
    from lichtung_plot import Element, RenderError
    from lichtung_plot.errors import DiagnosticKind
    from lichtung_plot.style import Paint

    class Failure(Exception):
        pass

    failure = Failure("authored callback failure")
    cause = ValueError("authored cause")
    failure.__cause__ = cause
    original = []
    calls = []

    def build():
        calls.append(1)
        if len(calls) == 1:
            try:
                raise failure
            except Failure:
                original.append(failure.__traceback__)
                raise
        return Element.rect(-4.0, -3.0, 8.0, 6.0).fill(
            Paint.solid(Color(1, 2, 3))
        )

    page = Canvas.grid(1, 1).panel(0, 0, LegendSymbol.build(build))
    with pytest.raises(Failure) as caught:
        page.render()
    assert caught.value is failure and failure.__cause__ is cause
    chain = []
    traceback = failure.__traceback__
    while traceback is not None:
        chain.append(traceback)
        traceback = traceback.tb_next
    assert original[0] in chain
    page.render()
    assert len(calls) == 2

    page_ref = {}

    def reentrant():
        page_ref["page"].render()
        return Element.rect(-4.0, -3.0, 8.0, 6.0).fill(
            Paint.solid(Color(1, 2, 3))
        )

    reentrant_page = Canvas.grid(1, 1).panel(
        0, 0, LegendSymbol.build(reentrant)
    )
    page_ref["page"] = reentrant_page
    with pytest.raises(RenderError) as reentered:
        reentrant_page.render()
    diagnostic = reentered.value.diagnostic
    assert diagnostic is not None
    assert diagnostic.kind is DiagnosticKind.REENTRANT_OPERATION
