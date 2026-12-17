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


def test_recipe_rebinds_coincident_key_and_signed_position_independently(tmp_path):
    from lichtung_plot.data import PanelRole
    from lichtung_plot.recipe import Recipe

    path = tmp_path / "pair.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.data]\n'
        '[bindings.pair]\nbinding="data"\nindices=[-1,1]\n'
        '[plot]\nkind="scatter"\n'
        'input.xy={binding="data",x="t",y={binding="pair",key="t"}}\n'
    )
    draw = PanelDraw.recipe(Recipe.read(path), bind={"data": PanelRole.DATA})
    table = pd.DataFrame(dict(g=[1, 2, 1], v=[2., 4., 6.], t=[1., 3., 5.]))
    root = lp.facet_map(table, row="g", draw=draw)
    a = PanelPath.root().facet(1)
    child = root.get_panel(a)
    assert child.data(DataRole.X).info.selector.key == "t"
    assert child.data(DataRole.Y).info.selector.index == -1

    rebuilt = root.get_recipe().build({"data": table[["g", "t", "v"]]})
    child = rebuilt.get_panel(a)
    assert tuple(child.data(DataRole.X)) == (1., 5.)
    assert tuple(child.data(DataRole.Y)) == (2., 6.)


def test_recipe_overlay_does_not_steal_python_factory_on_row_rebind(tmp_path):
    from lichtung_plot.data import PanelRole
    from lichtung_plot.recipe import Recipe

    path = tmp_path / "pair.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.data]\npath="missing.csv"\n'
        '[bindings.pair]\nbinding="data"\nkeys=["unused","v"]\n'
        '[plot]\nkind="scatter"\n'
        'input.xy={binding="data",x="t",y={binding="pair",index=-1}}\n'
    )
    recipe = Recipe.read(path)
    draw = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    recipe.rename_binding("data", "changed")
    table = pd.DataFrame(dict(g=[1, 2, 1], unused=[object()] * 3,
                              t=[1., 2., 3.], v=[4., 5., 6.]))
    root = lp.facet_map(table, row="g", draw=draw)
    a = PanelPath.root().facet(1)
    # The outer recipe must take integer keys from the new table; the
    # original unselected object column is not a projected dependency.
    changed = table.drop(columns="unused").assign(g=[2, 1, 1])
    rebuilt = root.get_recipe().build({"data": changed})
    assert tuple(rebuilt.get_panel(a).data(DataRole.Y)) == (5., 6.)
    calls = []

    def overlay(panel):
        calls.append(panel.source_rows)
        assert not panel.data
        return lp.scatter(x=[1.], y=[2.])

    ref = weakref.ref(overlay)
    root.map_facets(overlay, target=a, mode="overlay")
    root.map_facets(draw, target=a, mode="overlay")
    del overlay
    table["v"] = -1.
    root.source_rows([10, 11, 12])
    root.remove_elements(root.elements(panel=a)[-1])
    gc.collect()
    assert ref() is not None
    root.source_rows([20, 21, 22])
    child = root.get_panel(a)
    y = child.data(DataRole.Y)
    assert y.info.selector.key == "v"
    assert y.info.source.same_source(child.data(DataRole.X).info.source)
    assert tuple(y) == (4., 6.) and y.source_rows == (20, 22)
    assert y.numeric().source_slot(1) == 2
    assert calls == [None, (10, 12), (20, 22)]
    root.map_facets(draw, target=a)
    gc.collect()
    assert ref() is None


def test_constructor_draw_reprojects_bootstrap_units_on_full_rebuild():
    from lichtung_plot.stats import Bootstrap, ConfidenceInterval

    table = pd.DataFrame(dict(g=["A", "B", "A"], v=[2., 3., 5.], rid=[10, 11, 12]))
    interval = ConfidenceInterval(bootstrap=Bootstrap(units=["u", "v", "u"]))
    root = lp.facet_map(table, row="g", draw=lp.bar, draw_options={
        "category": "g", "samples": "v", "error_bar": interval,
    }).source_rows("rid")
    recipe = root.get_recipe()
    changed = table.assign(g=["A", "A", "B"])
    inputs = {}
    for binding in recipe.bindings():
        is_table = any(r.role == "faceted.map.rows[0].field" for r in binding.requirements)
        inputs[binding.name] = changed if is_table else ["x", "z", "z"]
    rebuilt = recipe.build(inputs)
    a = PanelPath.root().facet("A")
    units = rebuilt.get_panel(a).data(DataRole.SAMPLING_UNITS)
    assert tuple(units) == ("x", "z") and units.source_rows == (10, 11)
    assert tuple(root.get_panel(a).data(DataRole.SAMPLING_UNITS)) == ("u", "u")


def test_draw_options_conversion_cannot_overwrite_a_nested_edit():
    table = pd.DataFrame(dict(g=["a", "a"], t=[1., 2.], v=[3., 4.]))
    root = lp.facet_map(table, row="g", draw=lp.line, draw_options={"x": "t", "y": "v"})

    class Options(dict):
        def items(self):
            root.theme(lp.Theme.science())
            return super().items()

    with pytest.raises(RuntimeError, match="stale"):
        root.map_facets(lp.scatter, target="all", draw_options=Options(x="t", y="v"))
    assert root.get_theme() == lp.Theme.science()
    assert isinstance(root.get_panel(PanelPath.root().facet("a")), Line)


def test_existing_split_keeps_axis_snapshots_when_selecting_an_extra_field():
    from lichtung_plot.data import PanelRole

    table = pd.DataFrame(dict(site=["N", "S", "N"], time=[1., 2., 3.], v=[2., 4., 8.],
                              offset=[0., 1., 2.], rid=[10, 11, 12]))
    parent = lp.scatter(table, x="time", y="v").source_rows("rid").facet_row("site")
    table.loc[2, ["v", "offset"]] = [90., 7.]
    north = PanelPath.root().facet("N")
    child = parent.map_facets(lp.line, draw_options={"x": "offset"})
    panel = child.get_panel(north)
    assert tuple(panel.data(DataRole.X)) == (0., 7.)
    y = panel.data(DataRole.Y)
    assert tuple(y) == (2., 8.) and y.source_rows == (10, 12)
    assert y.numeric().source_slot(1) == 2

    pair = lp.scatter(table, x="offset", y="v").get_recipe()
    draw = PanelDraw.recipe(pair, bind={"data": PanelRole.DATA})
    mapped = parent.map_facets(draw).get_panel(north)
    assert tuple(mapped.data(DataRole.X)) == (0., 7.)
    assert tuple(mapped.data(DataRole.Y)) == (2., 8.)


def test_wide_split_separates_row_fields_from_unique_cell_ids():
    from lichtung_plot.data import Wide

    code = 2**53 + 3
    table = pd.DataFrame(dict(t=[1., 3., 5.], a=[2., 4., 6.], b=[7., 9., 11.],
                              label=pd.array([code, None, code], dtype="UInt64")))
    split = lp.scatter(table, x="t", y=lp.cols["a", "b"]).facet_column(Wide.columns())
    seen = {}

    def draw(panel):
        seen[panel.path] = panel.id("label")
        return lp.scatter(x=panel.x, y=panel.y)

    mapped = split.map_facets(PanelDraw.function(draw, id={"label": "label"}))
    b = PanelPath.root().facet("b")
    labels = seen[b]
    assert tuple(labels) == (code, None, code)
    assert (labels.row_slot(2), labels.source_slot(2)) == (5, 2)
    with pytest.raises(lp.DataError, match="cell shape"):
        mapped.source_rows(Wide.cells([[11, 12, 13], [14, 15, 16]]))
    assert seen[b] is labels
    mapped.source_rows(Wide.cells([[11, 12], [13, 14], [15, 16]]))
    assert mapped.get_panel(b).data(DataRole.Y).source_rows == (12, 14, 16)


def test_temporal_panel_function_and_constructor_preserve_exact_axes():
    import datetime as dt
    from zoneinfo import ZoneInfo
    from lichtung_plot.data import DurationUnit

    zone = ZoneInfo("America/New_York")
    early = dt.datetime(2024, 11, 3, 1, 30, tzinfo=zone, fold=0)
    late = dt.datetime(2024, 11, 3, 1, 30, tzinfo=zone, fold=1)
    table = pd.DataFrame({
        "g": ["N", "S", "N"], "v": [2., 4., 6.], "rid": [10, 11, 12],
        "t": [early, late, early],
        "lag": pd.Series([5, 9, 11], dtype="timedelta64[ms]").astype("timedelta64[ms]"),
    })
    rejected = []

    def draw(panel):
        try:
            _ = panel.x
        except (TypeError, lp.DataError):
            rejected.append(True)
        else:
            rejected.append(False)
        return lp.line(x=panel.values(DataRole.X).axis(), y=panel.values(DataRole.Y).axis())

    root = lp.scatter(table, x="t", y="lag").facet_row("g").source_rows("rid").map_facets(draw)
    assert rejected == [True, True]
    south = root.get_panel(PanelPath.root().facet("S"))
    instants = south.data(DataRole.X).axis().get_instant()
    elapsed = south.data(DataRole.Y).axis().get_duration()
    assert (instants[0].fold, instants[0].offset_seconds) == (1, -18000)
    assert instants.default_display_zone.get_iana() == "America/New_York"
    assert elapsed.unit is DurationUnit.MILLISECOND and elapsed[0].nanoseconds == 9_000_000
    assert south.data(DataRole.X).source_rows == (11,)

    north = lp.facet_map(table, row="g", draw=lp.line, draw_options={
        "x": "t", "y": "lag",
    }).source_rows("rid").get_panel(PanelPath.root().facet("N"))
    times = north.data(DataRole.X).axis().get_instant()
    assert [t.fold for t in times] == [0, 0]
    assert (times.row_slot(1), times.source_slot(1)) == (2, 2)
    assert north.data(DataRole.Y).source_rows == (10, 12)
    assert north.data(DataRole.Y).axis().get_duration().unit is DurationUnit.MILLISECOND

    days = [dt.date(2024, 2, 28), dt.date(2024, 2, 29), dt.date(2024, 2, 28)]
    dated = lp.facet_map(table, row="g", draw=lp.line, draw_options={
        "x": days, "y": "v",
    }).get_panel(PanelPath.root().facet("N"))
    date_axis = dated.data(DataRole.X).axis().get_date()
    assert list(date_axis) == [days[0], days[2]]
    assert (date_axis.row_slot(1), date_axis.source_slot(1)) == (2, 2)


def test_temporal_recipe_and_rebuild_keep_backend_exactness(tmp_path):
    import numpy as np
    import polars as pl
    from lichtung_plot.data import DurationUnit, PanelRole
    from lichtung_plot.recipe import Recipe

    path = tmp_path / "temporal.toml"
    path.write_text(
        'recipe_version="0.5.0"\n[bindings.data]\n[plot]\nkind="line"\n'
        'input.xy={binding="data",x="t",x_type="instant",'
        'y="lag",y_type="duration",y_duration_unit="min"}\n'
    )
    draw = PanelDraw.recipe(Recipe.read(path), bind={"data": PanelRole.DATA})
    t0 = 1_800_000_000_000_000_000
    pandas = pd.DataFrame({
        "g": ["N", "S", "N"], "rid": [10, 11, 12],
        "t": pd.to_datetime([t0, t0 + 1, t0 + 2], unit="ns", utc=True).tz_convert("America/New_York"),
        "lag": pd.Series([5, 9, 11], dtype="timedelta64[ms]").astype("timedelta64[ms]"),
    })
    polars = pl.DataFrame({
        "g": ["N", "S", "N"], "rid": [10, 11, 12],
        "t": pl.Series([t0, t0 + 1, t0 + 2], dtype=pl.Datetime("ns", "America/New_York")),
        "lag": pl.Series([5, 9, 11], dtype=pl.Duration("ms")),
    })
    p_changed = pd.DataFrame({
        "g": ["N", "S", "N"], "rid": [20, 21, 22],
        "t": pd.to_datetime([t0 + 10, t0 + 11, t0 + 12], unit="ns", utc=True).tz_convert("America/New_York"),
        "lag": pd.Series([6, 10, 12], dtype="timedelta64[ms]").astype("timedelta64[ms]"),
    })
    pl_changed = pl.DataFrame({
        "g": ["N", "S", "N"], "rid": [20, 21, 22],
        "t": pl.Series([t0 + 10, t0 + 11, t0 + 12], dtype=pl.Datetime("ns", "America/New_York")),
        "lag": pl.Series([6, 10, 12], dtype=pl.Duration("ms")),
    })
    north_path = PanelPath.root().facet("N")
    for frame, changed in ((pandas, p_changed), (polars, pl_changed)):
        root = lp.facet_map(frame, row="g", draw=draw).source_rows("rid")
        child = root.get_panel(north_path)
        instants = child.data(DataRole.X).axis().get_instant()
        elapsed = child.data(DataRole.Y).axis().get_duration()
        assert [t.unix_ns for t in instants] == [t0, t0 + 2]
        assert instants.default_display_zone.get_iana() == "America/New_York"
        assert elapsed.unit is DurationUnit.MINUTE
        assert [v.nanoseconds for v in elapsed] == [5_000_000, 11_000_000]
        assert child.data(DataRole.Y).source_rows == (10, 12)
        rebuild = root.get_recipe()
        rebuilt = rebuild.build({binding.name: changed for binding in rebuild.bindings()})
        new = rebuilt.get_panel(north_path)
        assert [t.unix_ns for t in new.data(DataRole.X).axis().get_instant()] == [t0 + 10, t0 + 12]
        assert [v.nanoseconds for v in new.data(DataRole.Y).axis().get_duration()] == [6_000_000, 12_000_000]
        assert new.data(DataRole.Y).source_rows == (20, 22)
        assert [t.unix_ns for t in child.data(DataRole.X).axis().get_instant()] == [t0, t0 + 2]

    nd = lp.facet_map(
        pd.DataFrame({"g": ["a", "a"], "v": [1., 2.]}), row="g", draw=lp.line,
        draw_options={"x": np.array([5, 9], dtype="timedelta64[ms]"), "y": "v"},
    ).get_panel(PanelPath.root().facet("a")).data(DataRole.X).axis().get_duration()
    assert nd.unit is DurationUnit.MILLISECOND
    assert [v.nanoseconds for v in nd] == [5_000_000, 9_000_000]
