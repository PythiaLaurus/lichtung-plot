"""Python factories on actual panel projections and mutable owner transactions."""

import gc
import weakref

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelDraw
from lichtung_plot.plots import Line
from lichtung_plot.layout import FacetKey, FacetMargin, FacetVars, PanelPath


def test_subtotal_reprojects_bound_values_and_preserves_nested_row_identity():
    table = pd.DataFrame(dict(region=["N", "S", "N"], site=["A", "A", "B"],
                              m=[3., 5., 7.], rid=[10, 20, 30]))
    draws = []

    def render(panel):
        draws.append(panel)
        values = panel.numeric("mass")
        return lp.scatter(x=values, y=values)

    root = lp.facet_map(table, row=FacetVars.nested("region", "site"),
                        draw=PanelDraw.function(render, numeric={"mass": "m"}))
    table["m"] = -1.
    root.source_rows("rid").facet_margins(over=["site"])
    north = PanelPath.root().facet(FacetKey.nested("N", FacetMargin.total()))
    data = root.get_panel(north).data(DataRole.X)
    assert tuple(data) == (3., 7.) and data.source_rows == (10, 30)
    panel = next(p for p in draws if p.path == north)
    assert panel.slots == (0, 2) and set(panel.data) == {"mass"}
    root.size(800, 2000).preflight()
    assert len(draws) == 8


def test_failed_panel_batch_preserves_python_error_and_nested_edit():
    data = pd.DataFrame(dict(group=["a", "b"]))
    root = lp.facet_map(data, row="group", draw=lambda s: lp.line(x=[1., 2.], y=[3., 4.]))
    error = ValueError("second panel")
    a = PanelPath.root().facet("a")
    b = PanelPath.root().facet("b")

    def draw(panel):
        if panel.path == b:
            root.theme(lp.Theme.nature())
            raise error
        return lp.scatter(x=[0.], y=[1.])

    with pytest.raises(ValueError) as caught:
        root.map_facets(draw, target="all")
    assert caught.value is error
    assert type(root.get_panel(a)) is Line
    assert root.get_theme() == lp.Theme.nature()

    def nested(panel):
        root.theme(lp.Theme.science())
        return lp.scatter(x=[0.], y=[1.])

    with pytest.raises(RuntimeError, match="stale"):
        root.map_facets(nested, target=a)
    assert type(root.get_panel(a)) is Line
    assert root.get_theme() == lp.Theme.science()


def test_factory_cycle_is_collectible_while_generated_plot_survives():
    def build():
        def draw(panel):
            return lp.scatter(x=[1.], y=[2.])
        owner = lp.facet_map(pd.DataFrame(dict(g=["a"])), row="g", draw=draw)
        draw.owner = owner
        return weakref.ref(owner), weakref.ref(draw), owner.get_panel(PanelPath.root().facet("a"))

    owner, factory, child = build()
    gc.collect()
    assert owner() is None and factory() is None
    assert tuple(child.data(DataRole.Y)) == (2.,)
