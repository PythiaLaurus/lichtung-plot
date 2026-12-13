"""Installed guide declarations share Canvas placement and frozen text owners."""

import gc
import weakref
from xml.etree import ElementTree

import pytest

from lichtung_plot import Canvas, Color, DataError, NumericFormat, Text, scatter
from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import PanelPath
from lichtung_plot.text import TextTarget


def test_legend_entries_capture_order_and_freeze_at_the_named_anchor():
    blue = LegendSymbol.fill(Color(16, 32, 48, alpha=0.375))
    entries = [LegendEntry("Control", blue), LegendEntry(Text("Treatment"), blue)]
    group = LegendGroup.entries(entries, title=Text("Sample"))
    entries.clear()
    page = Canvas.grid(2, 1).panel(0, 0, group, row_span=2).name_panel(0, 0, "key")
    out = page.render()
    anchor = PanelPath.root().panel("key")
    title = TextTarget.guide_title(0)
    second = TextTarget.guide_entry(0, 1)
    before = out.text_metrics(second, panel=anchor)
    assert before.visible_bounds is not None

    replacement = LegendGroup.entries([LegendEntry("Other", blue)], title=None)
    page.panel("key", replacement, overwrite=True)
    slot, = page.slots()
    assert slot.is_filled and slot.name == "key" and slot.row_span == 2
    updated = page.render()
    assert updated.text_metrics(TextTarget.guide_entry(0, 0), panel=anchor).visible_bounds is not None
    with pytest.raises(DataError):
        updated.text_metrics(title, panel=anchor)
    assert out.text_metrics(title, panel=anchor).visible_bounds is not None
    assert out.text_metrics(second, panel=PanelPath.root().panel(0, 0)) == before
    root = ElementTree.fromstring(out.encode("svg", preserve_text=True))
    assert ["".join(t.itertext()) for t in root.findall(".//{*}text")] == ["Sample", "Control", "Treatment"]


def test_legend_replacement_retires_plot_callbacks_only_on_commit():
    called = False

    def formatter(context):
        nonlocal called
        called = True
        return context.format_builtin()

    callback = weakref.ref(formatter)
    plot = scatter(x=[0, 1], y=[1, 2]).x_tick_format(NumericFormat.value_function(formatter))
    page = Canvas.grid(1, 1).panel(0, 0, plot).name_panel(0, 0, "key")
    del plot, formatter
    symbol = LegendSymbol.fill(Color.hex("#3B6FB6"))
    entry = LegendEntry(Text.math("x_1"), symbol)
    with pytest.raises(DataError):
        LegendGroup.entries([])
    with pytest.raises(TypeError):
        LegendGroup.entries([entry, symbol])
    for item in (entry, symbol):
        with pytest.raises(TypeError, match="LegendGroup"):
            page.panel("key", item, overwrite=True)
    group = LegendGroup.entries((entry,), title="Key")
    with pytest.raises(TypeError, match="image"):
        page.panel("key", group, fit="contain", overwrite=True)
    invalid = LegendGroup.entries([entry], title=Text.math(r"\bad"))
    with pytest.raises(DataError):
        page.panel("key", invalid, overwrite=True)
    with pytest.raises(DataError):
        page.panel("key", group)
    retained = page.copy()
    page.panel("key", plot=group, overwrite=True)
    retained.render()
    assert called
    del retained
    gc.collect()
    assert callback() is None
    assert page.render().text_metrics(
        TextTarget.guide_entry(0, 0), panel=PanelPath.root().panel("key"),
    ).visible_bounds is not None
