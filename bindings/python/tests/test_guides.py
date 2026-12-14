"""Authored guide declarations captured by the installed Python API."""

import weakref
from xml.etree import ElementTree

from lichtung_plot import Canvas, Color, NumericFormat, Text
from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol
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
