"""Authored guide declarations captured by the installed Python API."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, DataError, NumericFormat, Text, scatter
from lichtung_plot.guides import Legend, LegendContent, LegendEntry, LegendGroup, LegendSymbol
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


def test_legend_content_declaration_validation_and_dormancy():
    calls = []

    def labels(ctx):
        calls.append(1)
        return ctx.format_builtin()

    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    bar = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels))
    strip = LegendGroup.swatches(["#3B6FB6"], labels=["A"])
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    assert plot.legend_content(prepend=bar, append=[strip, strip]) is plot
    content = plot.get_legend_content()
    assert not content.is_auto and not content.is_replace
    assert content.prepend_groups == (bar,)
    assert content.append_groups == (strip, strip)
    assert content.replace_groups is None
    with pytest.raises(AttributeError):
        setattr(content, "is_auto", True)
    with pytest.raises(TypeError):
        LegendContent()
    assert plot.legend_content(replace=bar) is plot
    content = plot.get_legend_content()
    assert content.is_replace and content.prepend_groups == ()
    assert content.append_groups == () and content.replace_groups == (bar,)
    assert plot.legend_content() is plot and plot.get_legend_content().is_auto
    with pytest.raises(DataError):
        plot.legend_content(replace=[])
    for bad in (True, (item for item in [strip]), "group", {1}, {"group": strip}):
        with pytest.raises(TypeError):
            plot.legend_content(append=bad)
    with pytest.raises(TypeError):
        plot.legend_content(prepend=strip, replace=strip)
    failure = LookupError("length refused")

    class BadLength(list):
        def __len__(self):
            raise failure

    with pytest.raises(LookupError) as caught:
        plot.legend_content(append=BadLength([strip]))
    assert caught.value is failure
    page = Canvas.grid(1, 1).panel(0, 0, Text("panel"))
    assert page.legend_content(append=bar) is page
    assert page.get_legend_content().append_groups == (bar,)
    assert calls == []
    page.render()
    assert calls == []


def test_legend_content_roots_follow_slots_and_getter_keepalive():
    calls = []

    def labels(ctx):
        calls.append(1)
        return ctx.format_builtin()

    formatter = weakref.ref(labels)
    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    bar = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels))
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).legend_content(prepend=bar)
    kept = plot.get_legend_content().prepend_groups[0]
    copy = plot.copy()
    page = Canvas.grid(2, 2).panel(0, 0, plot, row_span=2, column_span=2)
    page.name_panel(0, 0, "main")
    del plot, bar, labels
    gc.collect()
    assert formatter() is not None and calls == []
    page.panel("main", Text("replacement"), overwrite=True)
    gc.collect()
    assert formatter() is not None
    del copy
    gc.collect()
    assert formatter() is not None
    del kept
    gc.collect()
    assert formatter() is None and calls == []

    calls.clear()

    def shared_labels(ctx):
        calls.append(1)
        return ctx.format_builtin()

    formatter = weakref.ref(shared_labels)
    scale = ContinuousColorScale.sequential(domain=ColorDomain(0, 1))
    bar = LegendGroup.colorbar(scale, format=NumericFormat.set_function(shared_labels))
    page = Canvas.grid(1, 1).panel(0, 0, Text("panel")).legend_content(append=bar)
    kept = page.get_legend_content().append_groups[0]
    del bar, shared_labels, scale
    gc.collect()
    assert formatter() is not None
    page.render()
    assert calls == []
    page.legend_policy("shared")
    out = page.render()
    assert len(calls) == 1
    page.legend_content()
    gc.collect()
    assert formatter() is not None
    del kept, page
    gc.collect()
    assert formatter() is None
    assert out.encode("svg", preserve_text=True).startswith(b"<svg")
