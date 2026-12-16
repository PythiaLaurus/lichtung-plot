"""Binding-specific callback-root risk for Plot component readback."""

import gc
import weakref

import pytest

from lichtung_plot import Color, DataError, Element, NumericFormat, Text, scatter
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import BadgeLayout, LayoutRole, PanelPath, TextPanel
from lichtung_plot.scales import AlphaMapping, ColorDomain, ContinuousColorScale
from lichtung_plot.text import TextTarget


class Tracker:
    def __init__(self):
        self.calls = []

    def intrinsic(self, context):
        self.calls.append("intrinsic")
        return BadgeLayout().intrinsic(context)

    def measure(self, context, constraints):
        self.calls.append("measure")
        return BadgeLayout().measure(context, constraints)


def rail(callback):
    return Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(callback)


def chart():
    return scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(400, 300)


def test_readback_keeps_only_selected_rail_callback_across_reattach_and_gc() -> None:
    selected_callback, sibling_callback = Tracker(), Tracker()
    selected_ref, sibling_ref = weakref.ref(selected_callback), weakref.ref(sibling_callback)
    origin = (
        chart()
        .component(rail(selected_callback), side="right", gap=5.0)
        .component(rail(sibling_callback), side="top", gap=9.0)
    )
    selected = origin.get_components()[0]
    assert selected.get_element() is not None
    assert selected.get_legend_symbol() is None
    del origin, selected_callback, sibling_callback
    gc.collect()
    assert selected_ref() is not None and sibling_ref() is None

    attached = chart().component(selected)
    side_only = chart().component(selected, side="left")
    gap_only = chart().component(selected, gap=8.0)
    chosen, moved, spaced = (item.get_components()[0] for item in (attached, side_only, gap_only))
    assert (chosen.side, chosen.gap) == ("right", 5.0)
    assert (moved.side, moved.gap) == ("left", 5.0)
    assert (spaced.side, spaced.gap) == ("right", 8.0)
    del selected, side_only, gap_only, chosen, moved, spaced
    gc.collect()
    assert selected_ref() is not None

    attached.preflight()
    assert "measure" in selected_ref().calls
    del attached
    gc.collect()
    assert selected_ref() is None

    text = Text("side marker")
    panel = TextPanel("Panel title", "Panel body wraps over several words at the assigned width")
    origin = (
        chart()
        .component(text, side="right", gap=3.0)
        .component(panel, side="bottom", gap=4.0)
    )
    views = origin.get_components()
    assert [view.side for view in views] == ["right", "bottom"]
    assert [view.gap for view in views] == [3.0, 4.0]
    assert views[0].get_text() == text and views[0].get_text_panel() is None
    assert views[1].get_text_panel() == panel and views[1].get_text() is None
    assert origin.get_grid_lines() == ()
    moved = chart().component(views[0], side="left").component(views[1], gap=6.0)
    moved_views = moved.get_components()
    assert (moved_views[0].side, moved_views[0].gap) == ("left", 3.0)
    assert (moved_views[1].side, moved_views[1].gap) == ("bottom", 6.0)
    out = moved.render()
    report = out.layout_report()
    rails = []
    stack = list(report.nodes)
    while stack:
        node = stack.pop()
        stack.extend(node.children)
        if node.role is LayoutRole.COMPONENT_RAIL:
            rails.append(node.owner)
    assert len(rails) == 2 and rails[0] != rails[1]
    for owner in rails:
        assert out.text_metrics(TextTarget.text_panel_body(), panel=owner).visible_bounds is not None
    titles = 0
    for owner in rails:
        try:
            out.text_metrics(TextTarget.text_panel_title(), panel=owner)
        except DataError:
            pass
        else:
            titles += 1
    assert titles == 1
    with pytest.raises(DataError):
        out.text_metrics(TextTarget.text_panel_body(), panel=PanelPath.root())


def test_guide_component_rails_keep_selected_callbacks_readback_and_native_errors() -> None:
    entry_calls = []
    entry_builds = 0

    def build_entry() -> Element:
        nonlocal entry_builds
        entry_builds += 1
        entry_calls.append(entry_builds)
        return Element.rect(0.0, 0.0, 10.0, 6.0)

    entry_symbol = LegendSymbol.build(build_entry, key_size=(20.0, 12.0))
    entries = LegendGroup.entries(
        [LegendEntry(Text("key"), entry_symbol)], title="Keys"
    )
    color_calls, alpha_calls = [], []

    def color_format(ctx):
        color_calls.append(ctx.owner.canvas_cell)
        return ctx.format_builtin()

    def alpha_format(ctx):
        alpha_calls.append(ctx.owner.canvas_cell)
        return ctx.format_builtin()

    colorbar = LegendGroup.colorbar(
        ContinuousColorScale.sequential(domain=ColorDomain(0.0, 1.0)),
        title="Scale",
        format=NumericFormat.set_function(color_format),
        orientation="horizontal",
    )
    alpha = LegendGroup.alpha(
        AlphaMapping.linear((0.0, 1.0), (0.0, 1.0)),
        LegendSymbol.fill(Color(16, 32, 48)),
        examples=[0.0, 1.0],
        format=NumericFormat.set_function(alpha_format),
    )
    legend = Legend.groups([entries, colorbar, alpha])
    group = LegendGroup.swatches([Color(16, 32, 48)], title="Swatches")
    entry = LegendEntry("single", LegendSymbol.fill(Color(16, 32, 48)))
    symbol_calls = []

    def build_symbol() -> Element:
        symbol_calls.append(1)
        return Element.rect(-6.0, -4.0, 12.0, 8.0)

    symbol = LegendSymbol.build(build_symbol, key_size=(20.0, 12.0))
    origin = (
        chart()
        .component(legend, side="right", gap=1.0)
        .component(group, side="left", gap=2.0)
        .component(entry, side="top", gap=3.0)
        .component(symbol, side="bottom", gap=4.0)
    )
    views = origin.get_components()
    assert [view.side for view in views] == ["right", "left", "top", "bottom"]
    assert [view.gap for view in views] == [1.0, 2.0, 3.0, 4.0]
    assert views[0].get_legend() == legend
    assert views[0].get_legend().source == legend.source
    assert views[0].get_legend_group() is None
    assert views[1].get_legend_group() == group
    assert views[1].get_legend_entry() is None
    assert views[2].get_legend_entry() == entry
    assert views[2].get_legend_symbol() is None
    assert views[3].get_legend_symbol() == symbol
    assert views[3].get_legend() is None
    assert origin.get_grid_lines() == ()

    moved = chart().component(views[0], side="top").component(views[1], gap=9.0)
    moved_views = moved.get_components()
    assert (moved_views[0].side, moved_views[0].gap) == ("top", 1.0)
    assert (moved_views[1].side, moved_views[1].gap) == ("left", 9.0)
    copy = moved.copy()
    del views, moved, moved_views
    gc.collect()
    assert color_calls == [] and alpha_calls == [] and entry_builds == 0
    out = copy.render()
    assert out.layout_report() is not None
    assert entry_builds == 1 and len(color_calls) >= 1 and len(alpha_calls) >= 1

    selected_ref = weakref.ref(build_symbol)
    selected = origin.get_components()[3]
    del origin, symbol, build_symbol, copy
    gc.collect()
    assert selected_ref() is not None
    reattached = chart().component(selected, gap=7.0)
    selected_view = reattached.get_components()[0]
    assert (selected_view.side, selected_view.gap) == ("bottom", 7.0)
    del selected, selected_view, reattached
    gc.collect()
    assert selected_ref() is None

    failure = LookupError("original authored build failure")

    def fail_build() -> Element:
        raise failure

    failed = chart().component(LegendSymbol.build(fail_build), side="right")
    with pytest.raises(LookupError) as caught:
        failed.preflight()
    assert caught.value is failure
