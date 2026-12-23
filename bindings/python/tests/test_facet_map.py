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
        'recipe_version="0.7.0"\n[bindings.data]\n'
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
        'recipe_version="0.7.0"\n[bindings.data]\npath="missing.csv"\n'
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

    table = pd.DataFrame(dict(g=["A", "B", "A"], v=[2., 3., 5.], rid=[10, 11, 12],
                              count=[2, 1, 4]))
    interval = ConfidenceInterval(bootstrap=Bootstrap(units=["u", "v", "u"]))
    root = lp.facet_map(table, row="g", draw=lp.bar, draw_options={
        "category": "g", "samples": "v", "error_bar": interval,
        "weights": "count", "weight_kind": "frequency",
    }).source_rows("rid")
    recipe = root.get_recipe()
    changed = table.assign(g=["A", "A", "B"], count=[1, 3, 2])
    inputs = {}
    for binding in recipe.bindings():
        is_table = any(r.role == "faceted.map.rows[0].field" for r in binding.requirements)
        inputs[binding.name] = changed if is_table else ["x", "z", "z"]
    rebuilt = recipe.build(inputs)
    a = PanelPath.root().facet("A")
    units = rebuilt.get_panel(a).data(DataRole.SAMPLING_UNITS)
    assert tuple(units) == ("x", "z") and units.source_rows == (10, 11)
    assert tuple(root.get_panel(a).data(DataRole.SAMPLING_UNITS)) == ("u", "u")
    original = root.get_panel(a).data(DataRole.WEIGHTS)
    assert tuple(original) == (2, 4) and original.value.source_slot(1) == 2
    projected = []

    def center(sample):
        projected.append((sample.slots, sample.row_ids, sample.weights))
        return sum(sample)

    root.get_panel(a).statistic(center).stat_result()
    assert projected == [((0, 2), (10, 12), (2, 4))]
    weights = rebuilt.get_panel(a).data(DataRole.WEIGHTS)
    assert tuple(weights) == (1, 3) and weights.source_rows == (10, 11)
    result = rebuilt.get_panel(a).stat_result()
    assert result.values(lp.stats.SummaryField.WEIGHT_SUM)[0] == 4
    assert result.values(lp.stats.SummaryField.ESTIMATE)[0] == 2.75


def test_histogram_draw_rebinds_the_curve_without_gathering_parent_slots():
    bins = pd.DataFrame(dict(g=["a", "b", "a"], lo=[0., 0., 1.], hi=[1., 1., 2.],
                             h=[1., 2., 3.], rid=[10, 11, 12]))
    curve = pd.DataFrame(dict(x=[0., 1., 2.], h=[.2, .6, .2]))
    root = lp.facet_map(bins, row="g", draw=lp.histogram, draw_options={
        "bin_lower": "lo", "bin_upper": "hi", "bin_height": "h", "bin_stat": "density",
        "kde_data": curve, "kde_x": "x", "kde_y": "h",
    })
    a = PanelPath.root().facet("a")
    geometry = root.source_rows("rid").get_panel(a).get_geometry()
    assert geometry.get_bins().bin_height.row_slot(1) == 2
    _, density = geometry.get_kde().get_precomputed()
    assert tuple(density) == (.2, .6, .2) and density.row_slot(1) is None

    recipe = root.get_recipe()
    changed = bins.assign(g=["b", "a", "b"])
    inputs = {b.name: changed if b.requirements[0].shape == ["faceted.rows"]
              else curve.assign(h=[.1, .8, .1]) for b in recipe.bindings()}
    geometry = recipe.build(inputs).get_panel(a).get_geometry()
    assert tuple(geometry.get_bins().bin_height) == (2.,)
    assert tuple(geometry.get_kde().get_precomputed()[1]) == (.1, .8, .1)


def test_raincloud_draw_on_sample_split_keeps_direct_point_and_density_domains():
    table = pd.DataFrame(dict(g=["a", "b"], c=["x", "x"], m=[1., 2.]))
    split = lp.raincloud(table, category="c", value="m").facet_row("g")
    root = split.map_facets(lp.raincloud, draw_options={
        "category": "c", "q1": [0., 1.], "median": "m", "q3": [2., 3.],
        "density_category": ["x"] * 3, "density_y": [0., 1., 3.], "normalized_width": [0., 1., 0.],
        "point_category": ["x", "x"], "point_y": [1., 2.], "normalized_strip": [.1, .2],
    })
    geometry = root.get_panel(PanelPath.root().facet("b")).get_geometry()
    assert tuple(geometry.median) == (2.,)
    assert tuple(geometry.density_y) == (0., 1., 3.)
    assert tuple(geometry.point_y) == (1., 2.) and geometry.point_y.row_slot(0) is None


def test_independent_raincloud_result_rebinds_without_gathering_parent_rows():
    table = pd.DataFrame(dict(g=["a", "b"]))
    samples = lp.raincloud(category=["A", "B", "A", "B"], value=[1., 4., 2., 5.])
    root = lp.facet_map(table, row="g", draw=lp.raincloud,
                        draw_options={"geometry": samples.stat_result()})
    result = samples.source_rows([10, 20, 30, 40]).stat_result()
    fresh = root.get_recipe().build({"data": table.iloc[:1], "draw_geometry": result})
    panel = fresh.get_panel(PanelPath.root().facet("a"))
    geometry = panel.get_geometry()
    assert geometry.domains()[2].reference == result.domains()[2].reference
    assert geometry.domains()[2].source_rows == (10, 30, 20, 40)
    assert geometry.get_profiles() is not None


def test_grid_parent_repeats_attached_axes_at_the_replacement_width():
    table = pd.DataFrame(dict(g=["a", "b", "a"], t=[1., 2., 3.], u=[4., 5., 6.]))
    split = lp.heatmap(table, grid=lp.cols[2:]).facet_row("g")
    root = split.map_facets(lp.line, draw_options={"x": "t", "y": "u"})
    changed = table.assign(v=[7., 8., 9.], u=[10., 11., 12.])
    panel = root.get_recipe().build({"data": changed}).get_panel(PanelPath.root().facet("a"))
    assert tuple(panel.data(DataRole.X)) == (1., 1., 3., 3.)
    y = panel.data(DataRole.Y).numeric()
    assert tuple(y) == (10., 10., 12., 12.)
    assert (y.row_slot(3), y.source_slot(3)) == (5, 2)


def test_grid_parent_projects_sparse_cells_as_heatmap_records():
    from lichtung_plot.data import Wide

    table = pd.DataFrame(dict(u=[1., 2., 3.], v=pd.array([4., 5., None], dtype="Float64")))
    groups = Wide.cells(["a", "b", "a", "b", "b", "a"])
    split = lp.heatmap(table, grid=lp.cols["v", "u"]).facet_row(groups)
    root = split.source_rows(Wide.cells(list(range(10, 16)))).map_facets(lp.heatmap)
    panel = root.get_panel(PanelPath.root().facet("b"))
    assert tuple(panel.data(DataRole.X)) == (1, 1, 0)
    assert tuple(panel.data(DataRole.Y)) == (0, 1, 2)
    fill = panel.data(DataRole.FILL)
    assert tuple(fill) == (1., 2., None) and fill.source_rows == (11, 13, 14)
    assert fill.members(2).entries[0].field_key == "v"
    assert panel.size(800, 800).encode("svg")


def test_grid_slice_rebinds_from_one_cell_per_parent_row_to_multiple_cells():
    table = pd.DataFrame(dict(g=["a", "b", "a"], rid=[10, 11, 12], u=[1., 2., 3.]))
    root = lp.facet_map(table, row="g", draw=lp.heatmap,
                        draw_options={"grid": lp.cols[2:]}).source_rows("rid")
    a = PanelPath.root().facet("a")
    assert root.get_panel(a).data(DataRole.FILL).source_rows == (10, 12)

    changed = table.assign(v=pd.array([4., 5., None], dtype="Float64"))
    child = root.get_recipe().build({"data": changed}).get_panel(a)
    fill = child.data(DataRole.FILL)
    assert tuple(fill) == (1., 4., 3., None) and fill.source_rows is None
    missing = fill.members(3).entries[0]
    assert missing.field_key == "v" and missing.members[0].address.value == 2


def test_grid_recipe_replays_relative_selection_on_replacement():
    from lichtung_plot.data import PanelRole

    data = pd.DataFrame(dict(g=["a", "b", "a"], u=[1., 2., 3.]))
    recipe = lp.heatmap(data, grid=lp.cols["u",]).get_recipe().rename_binding("data", "measures")
    recipe.add_binding("data").set_binding_source("measures", binding="data", indices=slice(1, None))
    recipe.set_selector("plot.input.grid.fill", indices=[-1])
    draw = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    root = lp.facet_map(data, row="g", draw=draw)
    for name in ("v", "w"):
        data[name] = [4., 5., 6.]
        root = root.get_recipe().build({"data": data})
        fill = root.get_panel(PanelPath.root().facet("a")).data(DataRole.FILL)
        cell = fill.members(1).entries[0]
        assert cell.field_key == name and cell.members[0].address.value == 2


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


def test_matrix_axes_share_original_keys_across_full_table_replacement():
    from lichtung_plot.data import PanelRole

    table = pd.DataFrame({"g": ["a", "b", "a"], 7: [1., 2., 3.], "7": [4., 5., 6.],
                          "v": [7., 8., 9.], "unused": [object()] * 3})
    options = dict(x_vars=lp.cols[7, "7"], y_vars=lp.cols["v", "7"], corner=True,
                   upper=lp.line, lower="blank", diagonal=lp.histogram)
    recipe = lp.matrix(table, **options).get_recipe()
    explicit = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    changed = table[["v", "7", "g", 7]].assign(g=["b", "a", "a"], v=[11., 12., 13.])
    for draw, kwargs in ((lp.matrix, options), (explicit, None)):
        root = lp.facet_map(table, row="g", draw=draw, draw_options=kwargs)
        panel = root.get_recipe().build({"data": changed}).get_panel(PanelPath.root().facet("a"))
        grid = panel.data(DataRole.VARIABLES).value
        assert grid.is_corner and [v.key for v in grid.x_variables] == [7, "7"]
        assert [v.key for v in grid.y_variables] == ["v", "7"]
        assert tuple(grid.y_variables[0].values) == (12., 13.)
        upper = panel.corner(False).get_panel(PanelPath.root().matrix("7", "v"))
        assert isinstance(upper, Line) and tuple(upper.data(DataRole.Y)) == (12., 13.)


def test_matrix_discovers_on_replacement_but_not_subtotal():
    table = pd.DataFrame(dict(site=["A", "B", "A"], x=[1., 2., 3.], y=[4., 5., 6.]))
    root = lp.facet_map(table, row="site", draw=lp.matrix, draw_options={"numeric_only": True})
    table["z"] = [7., 8., 9.]
    root.facet_margins(over=["site"])
    total = PanelPath.root().facet(FacetMargin.total())
    assert len(root.get_panel(total).data(DataRole.VARIABLES).value.x_variables) == 2
    fresh = root.get_recipe().build({"data": table}).get_panel(PanelPath.root().facet("A"))
    z = fresh.data(DataRole.VARIABLES).value.x_variables[2]
    assert z.key == "z" and tuple(z.values) == (7., 9.) and z.values.row_slot(1) == 2


def test_marginal_subtotal_projects_recipe_but_keeps_independent_strip_ids(tmp_path):
    from lichtung_plot.data import PanelRole
    from lichtung_plot.layout import MarginalRegion
    from lichtung_plot.recipe import Recipe

    table = pd.DataFrame(dict(g=["a", "b", "a"], x=[1., 2., 3.], y=[4., 5., 6.],
                              v=[7., 8., 9.], rid=[10, 20, 30]))
    recipe = lp.line(table, x="x", y="v").get_recipe()
    joint = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    split = lp.scatter(table, x="x", y="y").facet_row("g")
    top = lp.histogram(table, samples="y").source_rows("rid")
    root = split.map_facets(lp.marginal, draw_options={"joint": joint, "top": top})
    changed = table.assign(g=["b", "a", "a"], v=[11., 12., 13.])
    table["v"] = -1.
    root.source_rows("rid").facet_margins(over=["g"])
    for level, expected, ids in (
        ("a", (7., 9.), (10, 30)),
        (FacetMargin.total(), (7., 8., 9.), (10, 20, 30)),
    ):
        host = root.get_panel(PanelPath.root().facet(level))
        child = host.get_panel(PanelPath.root().marginal(MarginalRegion.JOINT))
        values = child.data(DataRole.Y)
        assert tuple(values) == expected and values.source_rows == ids
    path = tmp_path / "regions.toml"
    root.recipe(path)
    recipe = Recipe.read(path)
    extra = pd.DataFrame(dict(y=[31., 32., 33., 34.], rid=[61, 62, 63, 64]))
    inputs = {b.name: extra if ".region_plots." in b.requirements[0].role else changed
              for b in recipe.bindings()}
    rebuilt = recipe.build(inputs).get_panel(PanelPath.root().facet("a"))
    v = rebuilt.get_panel(PanelPath.root().marginal(MarginalRegion.JOINT)).data(DataRole.Y)
    assert tuple(v) == (12., 13.) and v.source_rows == (20, 30)
    samples = rebuilt.get_panel(PanelPath.root().marginal(MarginalRegion.TOP)).data(DataRole.SAMPLES)
    assert tuple(samples) == (31., 32., 33., 34.) and samples.source_rows == (61, 62, 63, 64)


def test_wide_joint_gathers_paired_rows_after_facet_selection():
    from lichtung_plot.data import PanelRole
    from lichtung_plot.layout import MarginalRegion

    table = pd.DataFrame(dict(g=["a", "b", "a", "a"], x=[1., 2., None, 4.],
                              y=[5., 6., 7., 8.], z=pd.array([9, None, 11, 12], dtype="Int64")))
    line = lp.line(table, x="x", y=lp.cols["z", "y"]).get_recipe()
    joint = PanelDraw.recipe(line, bind={"data": PanelRole.DATA})
    split = lp.scatter(table, x="x", y="y").facet_row("g")
    host = split.map_facets(lp.marginal, draw_options={"joint": joint})
    a = host.get_panel(PanelPath.root().facet("a"))
    y = a.get_panel(PanelPath.root().marginal(MarginalRegion.JOINT)).data(DataRole.Y)
    assert tuple(y) == (9., 5., 12., 8.)
    assert [y.numeric().source_slot(i) for i in range(4)] == [0, 1, 6, 7]
    assert [y.members(i).entries[0].domain.components[0].has_nulls for i in (0, 1)] == [True, False]


def test_matrix_recipe_rebinds_regional_discovery_separately_from_single_column():
    from lichtung_plot.data import PanelRole

    table = pd.DataFrame(dict(g=["a", "b", "a"], x=[1., 2., 3.], y=[4., 5., 6.]))

    def draw(plot):
        return PanelDraw.recipe(plot.get_recipe(), bind={"data": PanelRole.DATA})

    lower = draw(lp.line(table, by_row_position=True, y=lp.cols["y"]))
    upper = draw(lp.line(table, by_row_position=True, numeric_only=True))
    matrix = lp.matrix(table, variables=lp.cols["x", "y"], lower=lower, upper=upper)
    ids = [10, 11, 12]
    root = lp.facet_map(table, row="g", draw=draw(matrix)).source_rows(ids)
    fresh = root.get_recipe().build({"data": table.assign(z=[7., 8., 9.]), "source_rows": ids})
    a = fresh.get_panel(PanelPath.root().facet("a"))
    single = a.get_panel(PanelPath.root().matrix("x", "y")).data(DataRole.Y)
    cells = a.get_panel(PanelPath.root().matrix("y", "x")).data(DataRole.Y)
    assert tuple(single) == (4., 6.) and single.source_rows == (10, 12)
    assert tuple(cells) == (1., 4., 7., 3., 6., 9.) and cells.source_rows is None


def test_indexed_draw_rebuild_expands_original_rows_without_repeating_ids():
    table = pd.DataFrame(dict(site=["A", "B", "A"], u=pd.array([1, None, 3], dtype="Int64")))
    root = lp.facet_map(table, row="site", draw=lp.line,
                        draw_options={"by_row_position": True, "numeric_only": True})
    root.source_rows([10, 11, 12])
    a = PanelPath.root().facet("A")
    assert root.get_panel(a).data(DataRole.Y).source_rows == (10, 12)
    panel = root.get_recipe().build({"data": table.assign(v=[4, 5, 6]),
                                     "source_rows": [10, 11, 12]}).get_panel(a)
    y = panel.data(DataRole.Y)
    assert tuple(panel.data(DataRole.X)) == (0., 0., 2., 2.)
    assert tuple(y) == (1., 4., 3., 6.) and y.source_rows is None
    assert [y.members(i).entries[0].domain.components[0].has_nulls for i in (0, 1)] == [True, False]


def test_direct_draw_rectangle_keeps_missingness_per_anonymous_column():
    table = pd.DataFrame(dict(site=["A", "B", "A"], x=[1., 2., 3.]))
    root = lp.facet_map(table, row="site", draw=lp.line,
                        draw_options={"x": "x", "y": [[1.], [2.], [3.]]})
    fresh = root.get_recipe().build({"data": table,
                                     "collection": [[1., 4.], [None, 5.], [3., 6.]]})
    y = fresh.get_panel(PanelPath.root().facet("A")).data(DataRole.Y)
    left, right = (y.members(i).entries[0] for i in (2, 3))
    assert right.members[0].address.value == (2, 1)
    assert left.domain.components[0].has_nulls and not right.domain.components[0].has_nulls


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


@pytest.mark.parametrize("draw_kind", ["function", "constructor"])
def test_temporal_panel_function_and_constructor_preserve_exact_axes(draw_kind):
    import datetime as dt
    from zoneinfo import ZoneInfo

    zone = ZoneInfo("America/New_York")
    hour = dt.datetime(2024, 11, 3, 1, 30, tzinfo=zone)
    table = pd.DataFrame({
        "g": ["N", "S", "N"], "v": [2., 4., 6.], "rid": [10, 11, 12],
        "t": [hour, hour, hour.replace(fold=1)],
    })

    def draw(panel):
        with pytest.raises((TypeError, lp.DataError)):
            _ = panel.x
        return lp.line(x=panel.values(DataRole.X).axis(), y=panel.y)

    root = lp.scatter(table, x="t", y="v").facet_row("g").source_rows("rid").map_facets(
        draw if draw_kind == "function" else lp.line
    )
    north = root.get_panel(PanelPath.root().facet("N"))
    times = north.data(DataRole.X).axis().get_instant()
    assert [(t.fold, t.offset_seconds) for t in times] == [(0, -14400), (1, -18000)]
    assert times.default_display_zone.get_iana() == "America/New_York"
    assert (times.row_slot(1), times.source_slot(1)) == (2, 2)
    assert north.data(DataRole.X).source_rows == (10, 12)


def test_temporal_recipe_and_rebuild_keep_backend_exactness(tmp_path):
    import polars as pl
    from lichtung_plot.data import DurationUnit, PanelRole
    from lichtung_plot.recipe import Recipe

    path = tmp_path / "temporal.toml"
    path.write_text(
        'recipe_version="0.7.0"\n[bindings.data]\n[plot]\nkind="line"\n'
        'input.xy={binding="data",x="t",x_type="instant",'
        'y="lag",y_type="duration",y_duration_unit="min"}\n'
    )
    draw = PanelDraw.recipe(Recipe.read(path), bind={"data": PanelRole.DATA})
    t0 = 1_800_000_000_000_000_000
    frame = pl.DataFrame({
        "g": ["N", "S", "N"], "rid": [10, 11, 12],
        "t": pl.Series([t0, t0 + 1, t0 + 2], dtype=pl.Datetime("ns", "UTC")),
        "lag": pl.Series([5, 9, 11], dtype=pl.Duration("ms")),
    })
    changed = pd.DataFrame({
        "g": ["S", "N", "N"], "rid": [20, 21, 22],
        "t": pd.to_datetime([t0 + 10, t0 + 11, t0 + 12], unit="ns", utc=True),
        "lag": pd.to_timedelta([6, 10, 12], unit="ms").as_unit("ms"),
    })
    north = PanelPath.root().facet("N")
    root = lp.facet_map(frame, row="g", draw=draw).source_rows("rid")
    old = root.get_panel(north)
    new = root.get_recipe().build({"data": changed}).get_panel(north)
    assert [t.unix_ns for t in old.data(DataRole.X).axis().get_instant()] == [t0, t0 + 2]
    assert [t.unix_ns for t in new.data(DataRole.X).axis().get_instant()] == [t0 + 11, t0 + 12]
    elapsed = new.data(DataRole.Y).axis().get_duration()
    assert elapsed.unit is DurationUnit.MINUTE
    assert [v.nanoseconds for v in elapsed] == [10_000_000, 12_000_000]
    assert new.data(DataRole.Y).source_rows == (21, 22)


def test_existing_plot_draw_snapshots_callback_roots_and_own_row_ids():
    def tick(ctx):
        return ctx.format_builtin()
    tick_ref = weakref.ref(tick)
    table = pd.DataFrame(dict(group=["A", "B", "A"], v=[2., 5., 9.], rid=[10, 11, 12]))
    fit = lp.line(x=[0., 4.], y=[2., 5.]).source_rows([70, 71]).title("fit")
    fit = fit.x_tick_format(lp.NumericFormat.value_function(tick))
    root = lp.facet_map(table, row="group", draw=fit)
    fit.title("changed").source_rows([1, 2])
    del fit, tick
    gc.collect()
    assert tick_ref() is not None
    root.source_rows("rid")
    child = root.get_panel(PanelPath.root().facet("A"))
    assert child.get_title() == lp.Text("fit")
    assert child.data(DataRole.X).source_rows == (70, 71)
    assert root.encode("svg")
    assert tick_ref() is not None


def test_existing_plot_overlay_and_subtotal_release_callbacks_on_delete():
    table = pd.DataFrame(dict(group=["A", "B", "A"], v=[2., 5., 9.], rid=[10, 11, 12]))
    a = PanelPath.root().facet("A")
    total = PanelPath.root().facet(FacetMargin.total())
    root = lp.facet_map(table, row="group",
                        draw=PanelDraw.function(lambda s: lp.scatter(x=[0.], y=[1.])))
    before = {ref.layer_slot for ref in root.elements(panel=a)}
    def overlay_tick(ctx):
        return ctx.format_builtin()
    overlay_ref = weakref.ref(overlay_tick)
    overlay = lp.scatter(x=[1., 2.], y=[3., 4.]).x_tick_format(
        lp.NumericFormat.value_function(overlay_tick))
    root.map_facets(overlay, target=a, mode="overlay")
    (slot,) = {ref.layer_slot for ref in root.elements(panel=a)} - before
    del overlay, overlay_tick
    def margin_tick(ctx):
        return ctx.format_builtin()
    margin_ref = weakref.ref(margin_tick)
    margin = lp.line(x=[2., 5.], y=[8., 11.]).source_rows([90, 91]).x_tick_format(
        lp.NumericFormat.value_function(margin_tick))
    root.facet_margins(over=["group"], draw=margin)
    del margin, margin_tick
    gc.collect()
    assert overlay_ref() is not None and margin_ref() is not None
    assert root.get_panel(total).data(DataRole.X).source_rows == (90, 91)
    root.remove_elements([root.element_ref(slot, panel=a)])
    gc.collect()
    assert overlay_ref() is None and margin_ref() is not None
    root.replace_panel(total, lp.line(x=[0.], y=[0.]))
    gc.collect()
    assert margin_ref() is None
    assert root.encode("svg")


def test_panel_text_values_reject_category_substitution():
    table = pd.DataFrame({"g": ["a"], "v": [1.], "note": ["text"]})
    with pytest.raises(TypeError, match="TextValues"):
        lp.facet_map(
            table, row="g",
            draw=PanelDraw.function(
                lambda s: lp.scatter(x=s.numeric("v"), y=s.numeric("v")),
                numeric={"v": "v"}, text_values={"note": "note"},
            ),
        )


def test_nested_status_binding_keeps_native_declaration():
    direct = lp.coefficient(term=["a"], estimate=[1.]).estimate_status(["estimated"])
    recipe = direct.get_recipe().set_selector("plot.estimate_status.values", key="leaf")
    inputs = {
        "term": ["a"], "estimate": [1.],
        "estimate_status": {"leaf": direct.get_estimate_status()},
    }
    assert recipe.build(inputs).get_estimate_status().statuses == ("estimated",)
    mapped = lp.coefficient(term=["a"], estimate=[1.]).estimate_status_categorical(
        ["fit"], [("fit", "estimated")],
    ).get_estimate_status()
    with pytest.raises(lp.DataError, match="expected direct estimate statuses"):
        recipe.build({**inputs, "estimate_status": {"leaf": mapped}})


def test_mapped_style_projection_rebind_and_atomic_key_failure(tmp_path):
    from lichtung_plot.data import PanelRole
    from lichtung_plot.errors import CancelledError
    from lichtung_plot.operation import CancelToken
    from lichtung_plot.recipe import Recipe

    def make(keys, values, theme):
        data = pd.DataFrame(dict(group=keys, x=[1., 2.], y=values, rid=[31, 32]))
        template = lp.scatter(data, x="x", y="y").theme(theme)
        draw = PanelDraw.recipe(template.get_recipe(), bind={"data": PanelRole.DATA})
        return lp.facet_map(data, row="group", draw=draw)

    source = make(["B", "A"], [1., 2.], lp.Theme.nature())
    source.theme_in(lp.Theme.science(), facet="B")
    path = tmp_path / "map-style.toml"
    source.recipe(path, scope="style")
    total = PanelPath.root().facet(FacetMargin.total())
    b = PanelPath.root().facet("B")
    for style in (path, Recipe.read(path), source.get_recipe().style()):
        target = make(["A", "B"], [7., 9.], lp.Theme.publication())
        assert target.apply_style(style) is target
        target.source_rows("rid").facet_margins(over=["group"])
        assert target.get_panel(b).get_theme() == lp.Theme.science()
        assert target.get_panel(total).get_theme() == lp.Theme.nature()
        assert tuple(target.get_panel(total).data(DataRole.Y)) == (7., 9.)
        assert target.get_panel(b).data(DataRole.Y).source_rows == (32,)

    token = CancelToken()
    token.cancel()
    cancelled = make(["A", "B"], [7., 9.], lp.Theme.publication())
    with pytest.raises(CancelledError):
        cancelled.apply_style(path, cancel=token)
    assert cancelled.get_panel(b).get_theme() == lp.Theme.publication()

    bad = make(["A", "C"], [7., 9.], lp.Theme.publication())
    with pytest.raises(lp.DataError, match="B"):
        bad.apply_style(path)
    bad.source_rows("rid").facet_margins(over=["group"])
    assert bad.get_panel(total).get_theme() == lp.Theme.publication()

    calls = []

    def factory(panel):
        calls.append(panel)
        return lp.scatter(x=[1.], y=[2.])

    opaque = lp.facet_map(pd.DataFrame(dict(group=["A", "B"])), row="group", draw=factory)
    calls.clear()
    with pytest.raises(lp.DataError, match=r"map\.draw"):
        opaque.get_recipe(scope="style")
    with pytest.raises(lp.DataError, match=r"map\.draw"):
        opaque.apply_style(path)
    assert not calls

    source.map_facets(factory, target=b, mode="overlay")
    calls.clear()
    with pytest.raises(lp.DataError, match=r"overlay\[0\]"):
        source.get_recipe(scope="style")
    with pytest.raises(lp.DataError, match=r"overlay\[0\]"):
        source.apply_style(path)
    assert not calls


def test_mapped_style_distinguishes_literal_all_from_real_margin():
    def make(values, theme, alternate):
        data = pd.DataFrame(dict(group=["all", "B"], rid=[10, 11]))
        default = lp.line(x=[1., 2.], y=values).default_theme(lp.Theme.publication())
        if theme is not None:
            default.theme(theme)
        root = lp.facet_map(data, row="group", draw=default)
        margin = lp.scatter(x=[1., 2.], y=values).source_rows([90, 91]).theme(alternate)
        root.facet_margins(over=["group"], draw=margin)
        return root

    literal = PanelPath.root().facet("all")
    total = PanelPath.root().facet(FacetMargin.total())
    source = make([1., 2.], None, lp.Theme.nature())
    source.theme_in(lp.Theme.science(), facet="all")
    target = make([7., 9.], lp.Theme.science(), lp.Theme.publication())
    target.apply_style(source.get_recipe(scope="style")).source_rows("rid")
    assert target.get_panel(literal).get_theme() == lp.Theme.science()
    inherited = target.get_panel(PanelPath.root().facet("B"))
    assert inherited.get_theme() is None
    assert inherited.get_default_theme() == lp.Theme.publication()
    margin = target.get_panel(total)
    assert margin.get_theme() == lp.Theme.nature()
    assert tuple(margin.data(DataRole.Y)) == (7., 9.)
    assert margin.data(DataRole.Y).source_rows == (90, 91)
