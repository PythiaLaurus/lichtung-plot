"""Native Canvas mounts, composition bases, keyed order and panel theme slots for facets."""

import gc
import weakref

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot.composition import CompositionPlan, Placement, compose
from lichtung_plot.layout import FacetCell, FacetKey, FacetLayout, PanelPath
from lichtung_plot.recipe import Recipe


def _line(title="A"):
    return lp.line(x=[0., 1., 2.], y=[1., 2., 3.]).title(title)



def test_canvas_mounts_faceted_roots_callbacks_and_recipe_errors():
    calls = []
    def tick(ctx):
        calls.append(1)
        return ctx.format_builtin()
    tick_ref = weakref.ref(tick)
    frame = pd.DataFrame({"x": [0., 1., 2.], "y": [2., 1., 3.]})
    frame_ref = weakref.ref(frame)
    source = lp.scatter(frame, x="x", y="y").x_tick_format(lp.NumericFormat.value_function(tick))
    source_ref = weakref.ref(source)
    root = lp.facet_series([("A", source), ("B", _line("B"))], layout=FacetLayout.row())
    root_ref = weakref.ref(root)
    page = lp.Canvas.grid(1, 2).panel(0, 0, root).panel(0, 1, root)
    nested = lp.Canvas.grid(1, 1).panel(0, 0, page)
    free = lp.Canvas.free().size(640, 480).panel(root, rect=(0., 0., 1., 1.), name="sheet")
    assert page.data_roles(panel=PanelPath.root().panel(0, 0).facet("A"))
    assert page.data_roles(panel=PanelPath.root().panel(0, 1).facet("B"))
    assert nested.data_roles(panel=PanelPath.root().panel(0, 0).panel(0, 1).facet("A"))
    free_path = free.free_panels()[0].path
    assert free.data_roles(panel=free_path.facet("A"))
    assert not calls
    del frame, source, root, tick
    gc.collect()
    assert frame_ref() is None and source_ref() is None and root_ref() is None
    assert tick_ref() is not None
    assert page.encode("svg") and nested.encode("svg") and free.encode("svg")
    assert calls
    with pytest.raises(lp.DataError, match=r"faceted\.panels\[0\].*numeric formatting callback"):
        page.get_recipe()
    replacement = lp.facet_series([("C", _line("C"))], layout=FacetLayout.row())
    assert free.replace_free_panel("sheet", replacement) is free
    assert free.data_roles(panel=free.free_panels()[0].path.facet("C"))
    del page, nested, free, replacement
    gc.collect()
    assert tick_ref() is None


def test_composition_faceted_base_roots_recipe_and_embedding_errors(tmp_path):
    calls = []
    def tick(ctx):
        calls.append(1)
        return ctx.format_builtin()
    tick_ref = weakref.ref(tick)
    root = lp.facet_series([
        ("A", lp.line(x=[0., 1., 2.], y=[1., 2., 3.]).title("Old A")
              .x_tick_format(lp.NumericFormat.value_function(tick))),
        ("B", lp.scatter(x=[0., 1., 2.], y=[2., 1., 3.])),
    ], layout=FacetLayout.row())
    plan = CompositionPlan(root, [Placement(lp.Text("noted"), at=(4., 4.))])
    direct = compose(root, lp.Text("direct"), at=(8., 8.))
    method = root.compose(lp.Text("method"), at=(12., 12.))
    root.replace_panel(
        PanelPath.root().facet("A"),
        lp.line(x=[0., 1., 2.], y=[9., 8., 7.]).title("New A"),
    )
    del root, tick
    gc.collect()
    assert tick_ref() is not None
    calls.clear()
    composed = plan.compose()
    plan_svg = composed.encode("svg", preserve_text=True)
    assert calls and b"Old A" in plan_svg and b"New A" not in plan_svg and b"noted" in plan_svg
    assert b"Old A" in direct.encode("svg", preserve_text=True)
    assert b"method" in method.encode("svg", preserve_text=True)
    del composed, plan, direct, method
    gc.collect()
    assert tick_ref() is None

    plain = lp.facet_series(
        [("A", _line()), ("B", lp.scatter(x=[0., 1., 2.], y=[1., 2., 3.]))],
        layout=FacetLayout.row(),
    ).facet_order(rows=["B", "A"])
    recipe_plan = CompositionPlan(plain, [Placement(lp.Text("note"), at=(4., 4.))])
    path = tmp_path / "plan.toml"
    assert isinstance(recipe_plan.recipe(path), Recipe)
    loaded = Recipe.read(path)
    supplied = {
        binding.name: ([0., 1., 2.] if binding.name.endswith("_x") else [1., 2., 3.])
        for binding in loaded.bindings()
    }
    editable = loaded.build(supplied)
    assert isinstance(editable, lp.Faceted)
    rebuilt_plan = loaded.composition(supplied)
    assert isinstance(rebuilt_plan, CompositionPlan)
    expected = recipe_plan.compose().encode("svg", preserve_text=True)
    assert rebuilt_plan.compose().encode("svg", preserve_text=True) == expected
    placed = Placement(plain, box=(0., 0., 500., 350.))
    recipe = placed.get_recipe()
    rebound, = recipe.placements({
        binding.name: ([0., 1., 2.] if binding.name.endswith("_x") else [1., 2., 3.])
        for binding in recipe.bindings()
    })
    assert plain.compose([rebound]).encode("svg") == plain.compose([placed]).encode("svg")
    with pytest.raises(lp.DataError, match="Faceted"):
        recipe_plan.get_recipe().style()


def test_composition_faceted_base_callback_exception_identity():
    failure = LookupError("tick failure")
    def fail(ctx):
        raise failure
    def source():
        return lp.facet_series(
            [("A", _line().x_tick_format(lp.NumericFormat.value_function(fail)))],
            layout=FacetLayout.row(),
        )
    plan = CompositionPlan(source(), [])
    with pytest.raises(LookupError) as caught:
        plan.compose()
    assert caught.value is failure
    with pytest.raises(LookupError) as caught:
        compose(source(), lp.Text("note"), at=(0., 0.))
    assert caught.value is failure


def _panel_projections(frame, cells):
    projected = {}
    for cell in cells:
        point = frame.project(0.5, 1.5, panel=PanelPath.root().facet(cell))
        assert point is not None
        projected[cell] = point
    return projected


def test_faceted_facet_order_atomic_reentrant_and_scales_keep_controls(tmp_path):
    entries = [
        (("R1", "C1"), _line()),
        (("R1", "C2"), _line()),
        (("R2", "C1"), _line()),
    ]
    faceted = lp.facet_series(entries, layout=FacetLayout.grid())
    cells = [("R1", "C1"), ("R1", "C2"), ("R2", "C1")]
    before = _panel_projections(faceted.render_for_picking(), cells)
    assert before[("R1", "C1")][0] < before[("R1", "C2")][0]
    assert before[("R1", "C1")][1] < before[("R2", "C1")][1]
    consumed, columns_started = [], []
    def bad_rows():
        consumed.append("yield")
        yield ("bad", "key")
        consumed.append("after")
        raise AssertionError("overconsumed")
    class Columns:
        def __iter__(self):
            columns_started.append(1)
            return iter(["C1", "C2"])
    with pytest.raises(KeyError):
        faceted.facet_order(rows=bad_rows(), columns=Columns())
    assert consumed == ["yield"] and columns_started == []
    failure = LookupError("rows refused")
    class BrokenRows:
        def __iter__(self):
            raise failure
    with pytest.raises(LookupError) as caught:
        faceted.facet_order(rows=BrokenRows())
    assert caught.value is failure
    with pytest.raises(KeyError):
        faceted.facet_order(rows=["R2", "R1"], columns=["C1", "missing"])
    assert _panel_projections(faceted.render_for_picking(), cells) == before
    assert faceted.facet_order(rows=["R2", "R1"], columns=["C2", "C1"]) is faceted
    after = _panel_projections(faceted.render_for_picking(), cells)
    assert after[("R1", "C1")][0] > after[("R1", "C2")][0]
    assert after[("R1", "C1")][1] > after[("R2", "C1")][1]
    theme = lp.Theme.nature()
    faceted.theme(theme)
    assert faceted.facet_scales("free_y") is faceted
    assert faceted.get_theme() == theme
    scaled = _panel_projections(faceted.render_for_picking(), cells)
    assert scaled[("R1", "C1")][0] > scaled[("R1", "C2")][0]
    assert scaled[("R1", "C1")][1] > scaled[("R2", "C1")][1]
    path = tmp_path / "ordered.toml"
    faceted.recipe(path)
    text = path.read_text(encoding="utf-8")
    assert "row_order" in text and "column_order" in text and "[faceted.theme]" in text
    loaded = Recipe.read(path)
    supplied = {
        binding.name: ([0., 1., 2.] if binding.name.endswith("_x") else [1., 2., 3.])
        for binding in loaded.bindings()
    }
    rebuilt = loaded.build(supplied)
    assert isinstance(rebuilt, lp.Faceted)
    rebuilt_projection = _panel_projections(rebuilt.render_for_picking(), cells)
    assert rebuilt_projection[("R1", "C1")][0] > rebuilt_projection[("R1", "C2")][0]
    assert rebuilt_projection[("R1", "C1")][1] > rebuilt_projection[("R2", "C1")][1]

    inner = lp.Theme.science()
    class ReentrantKeys:
        def __iter__(self):
            faceted.theme(inner)
            return iter(["R1", "R2"])
    with pytest.raises(RuntimeError, match="stale"):
        faceted.facet_order(rows=ReentrantKeys())
    assert faceted.get_theme() == inner
    post = _panel_projections(faceted.render_for_picking(), cells)
    assert post[("R1", "C1")][1] > post[("R2", "C1")][1]

    raw = lp.facet_series(
        [
            (FacetCell.single(("N", "all")), _line()),
            (FacetCell.single(("N", "B")), _line()),
        ],
        layout=FacetLayout.column(),
    )
    unread = []
    class ColumnsAgain:
        def __iter__(self):
            unread.append(1)
            return iter(["B", "all"])
    with pytest.raises(lp.DataError):
        raw.facet_order(rows=ColumnsAgain())
    assert unread == []
    assert raw.facet_order(columns=[FacetKey.raw(("N", "B")), ("N", "all")]) is raw


def test_row_facet_theme_slots_order_and_scales_preserve_receiver(tmp_path):
    plot = lp.scatter(
        x=[0., 1., 0., 1.], y=[1., 2., 2., 3.],
    ).facet_row(["A", "A", "B", "B"])
    plot.theme(lp.Theme.nature()).default_theme(lp.Theme.publication())
    path_a = PanelPath.root().facet("A")
    path_b = PanelPath.root().facet("B")
    assert plot.get_theme_in(path_a) is None and plot.get_theme_in(path_b) is None
    with pytest.raises(KeyError):
        plot.theme_in(lp.Theme.science(), facet="missing")
    assert plot.get_theme_in(path_b) is None
    plot.theme_in(lp.Theme.science(), facet="B")
    assert plot.get_theme_in(path_a) is None and plot.get_theme_in(path_b) == lp.Theme.science()
    assert plot.get_theme() == lp.Theme.nature()
    assert plot.get_default_theme() == lp.Theme.publication()
    plot.theme_in(lp.Theme.publication(), target="all")
    assert plot.get_theme_in(path_a) == lp.Theme.publication()
    assert plot.get_theme_in(path_b) == lp.Theme.publication()
    assert plot.facet_order(rows=["B", "A"]) is plot

    def vertical():
        frame = plot.render_for_picking()
        a = frame.project(0., 1.5, panel=path_a)
        b = frame.project(0., 2.5, panel=path_b)
        assert a is not None and b is not None
        return a[1], b[1]

    a_y, b_y = vertical()
    assert b_y < a_y
    assert plot.facet_scales("free_y") is plot
    assert plot.get_theme_in(path_a) == lp.Theme.publication()
    assert plot.get_theme_in(path_b) == lp.Theme.publication()
    a_y, b_y = vertical()
    assert b_y < a_y
    plot.theme_in(None, facet="A")
    assert plot.get_theme_in(path_a) is None and plot.get_theme_in(path_b) == lp.Theme.publication()
    with pytest.raises(KeyError):
        plot.facet_order(rows=["B", "missing"])
    a_y, b_y = vertical()
    assert b_y < a_y
    assert plot.get_theme_in(path_b) == lp.Theme.publication()

    inner = lp.Theme.nature()
    class ReentrantTargets:
        def __iter__(self):
            plot.theme(inner)
            yield path_a
    with pytest.raises(RuntimeError, match="stale"):
        plot.theme_in(lp.Theme.science(), target=ReentrantTargets())
    assert plot.get_theme() == inner
    assert plot.get_theme_in(path_a) is None and plot.get_theme_in(path_b) == lp.Theme.publication()
    plot.theme_in(None, target="all")
    assert plot.get_theme_in(path_a) is None and plot.get_theme_in(path_b) is None
    assert plot.get_theme() == inner

    grid = lp.scatter(
        x=[0., 1., 2., 3.], y=[1., 2., 3., 4.],
    ).facet_grid(row=["R1", "R1", "R2", "R2"], column=["C1", "C2", "C1", "C2"])
    consumed, columns_started = [], []
    def bad_grid_rows():
        consumed.append("yield")
        yield ("bad", "key")
        consumed.append("after")
        raise AssertionError("overconsumed")
    class GridColumns:
        def __iter__(self):
            columns_started.append(1)
            return iter(["C1", "C2"])
    with pytest.raises(KeyError):
        grid.facet_order(rows=bad_grid_rows(), columns=GridColumns())
    assert consumed == ["yield"] and columns_started == []
    failure = LookupError("grid rows refused")
    class BrokenGridRows:
        def __iter__(self):
            raise failure
    with pytest.raises(LookupError) as caught:
        grid.facet_order(rows=BrokenGridRows())
    assert caught.value is failure
    path = tmp_path / "grid.toml"
    with pytest.raises(KeyError):
        grid.facet_order(rows=["R2", "R1"], columns=["C1", "missing"])
    grid.recipe(path)
    text = path.read_text(encoding="utf-8")
    assert "row_order" not in text and "column_order" not in text
    assert grid.facet_order(rows=["R2", "R1"], columns=["C2", "C1"]) is grid
    grid.recipe(path)
    text = path.read_text(encoding="utf-8")
    assert "row_order" in text and "column_order" in text
