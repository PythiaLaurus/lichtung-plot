"""Authored guide declarations captured by the installed Python API."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, NumericFormat, Text
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ColorDomain, ContinuousColorScale, Normalization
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

    def normalize(x):
        return x

    def labels(ctx):
        cells.append(ctx.owner.canvas_cell)
        return ctx.format_builtin()

    transform, formatter = weakref.ref(normalize), weakref.ref(labels)
    scale = ContinuousColorScale.sequential(
        domain=ColorDomain(0, 1), normalization=Normalization.function(normalize, lambda x: x),
    )
    bar = LegendGroup.colorbar(scale, format=NumericFormat.set_function(labels))
    del scale, normalize, labels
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


def test_ordered_guide_sequences_propagate_length_errors():
    from collections.abc import Sequence

    failure = LookupError("length refused")

    class BadLength(Sequence):
        def __init__(self, item):
            self.item = item

        def __len__(self):
            raise failure

        def __getitem__(self, index):
            if index == 0:
                return self.item
            raise IndexError(index)

    color = Color(16, 32, 48)
    symbol = LegendSymbol.fill(color)
    entry = LegendEntry("key", symbol)
    group = LegendGroup.entries([entry])
    for call, item in (
        (Legend.groups, group),
        (LegendGroup.entries, entry),
        (LegendSymbol.combine, symbol),
        (LegendGroup.swatches, color),
    ):
        with pytest.raises(LookupError) as caught:
            call(BadLength(item))
        assert caught.value is failure
    with pytest.raises(LookupError) as caught:
        LegendGroup.swatches([color], labels=BadLength("A"))
    assert caught.value is failure
