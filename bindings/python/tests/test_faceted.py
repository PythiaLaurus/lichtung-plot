"""Independent heterogeneous faceting, native snapshots, GC roots and Full recipes."""

import gc
import weakref

import lichtung_plot as lp
import pandas as pd
import pytest
from lichtung_plot.layout import FacetCell, FacetLayout, PanelPath
from lichtung_plot.plots import Line, Scatter
from lichtung_plot.recipe import Recipe


def line(title=None):
    plot = lp.line(x=[0., 1., 2.], y=[1., 2., 3.])
    return plot.title(title) if title is not None else plot


def scatter(title=None):
    plot = lp.scatter(x=[0., 1., 2.], y=[2., 1., 3.])
    return plot.title(title) if title is not None else plot


def test_facet_series_mixed_snapshots_original_keys_and_theme_slots():
    a = line("Original A").theme(lp.Theme.science()).default_theme(lp.Theme.nature())
    b = scatter("Original B")
    with lp.Theme.context(lp.Theme.nature()):
        faceted = lp.facet_series([("all", a), ("B", b)], layout=FacetLayout.wrap(columns=2))
    assert isinstance(faceted, lp.Faceted) and not isinstance(faceted, (lp.Plot, lp.Canvas))
    all_path = PanelPath.root().facet("all")
    b_path = PanelPath.root().facet("B")
    panel_a = faceted.get_panel(all_path)
    panel_b = faceted.get_panel(b_path)
    assert isinstance(panel_a, Line) and isinstance(panel_b, Scatter)
    panel_a.line_width_label("Local width")
    panel_b.point_size_label("Local size")
    assert panel_a.get_line_width_label() == lp.Text("Local width")
    assert panel_b.get_point_size_label() == lp.Text("Local size")
    assert faceted.get_panel(all_path).get_line_width_label() is None
    assert faceted.get_panel(b_path).get_point_size_label() is None
    assert panel_a.get_title() == lp.Text("Original A")
    assert panel_a.get_theme() == lp.Theme.science()
    assert panel_a.get_default_theme() == lp.Theme.nature()
    a.title("Changed later")
    assert faceted.get_panel(all_path).get_title() == lp.Text("Original A")
    svg = faceted.encode("svg", preserve_text=True)
    assert b">Original A</text>" in svg and b">Original B</text>" in svg
    assert b">Changed later</text>" not in svg
    assert faceted.get_theme() is None and faceted.get_default_theme() == lp.Theme.nature()

    faceted.theme_in(lp.Theme.publication(), facet="all")
    assert faceted.get_panel(all_path).get_theme() == lp.Theme.publication()
    assert faceted.get_panel(b_path).get_theme() is None
    faceted.theme_in(lp.Theme.science(), target="all")
    assert faceted.get_panel(b_path).get_theme() == lp.Theme.science()
    faceted.theme_in(lp.Theme.publication(), target=[b_path])
    assert faceted.get_panel(b_path).get_theme() == lp.Theme.publication()
    faceted.theme_in(None, facet="all")
    assert faceted.get_panel(all_path).get_theme() is None
    assert faceted.get_panel(b_path).get_theme() == lp.Theme.publication()
    assert faceted.theme(lp.Theme.nature()).default_theme(None).get_default_theme() is None
    assert faceted.get_theme() == lp.Theme.nature()


def test_facet_series_keys_early_rejections_and_snapshot_baseline():
    distinct = lp.facet_series([(True, line()), (1, scatter())], layout=FacetLayout.row())
    assert isinstance(distinct.get_panel(PanelPath.root().facet(True)), Line)
    assert isinstance(distinct.get_panel(PanelPath.root().facet(1)), Scatter)
    raw_cell = FacetCell.single(("N", "all"))
    raw = lp.facet_series([(raw_cell, line())], layout=FacetLayout.row())
    assert isinstance(raw.get_panel(PanelPath.root().facet(raw_cell)), Line)
    with pytest.raises(lp.DataError, match="does not match Row"):
        lp.facet_series([(("N", "all"), line())], layout=FacetLayout.row())
    with pytest.raises(lp.DataError, match="does not match Grid"):
        lp.facet_series([(FacetCell.single("A"), line())], layout=FacetLayout.grid())
    with pytest.raises(lp.DataError, match="at least one plot"):
        lp.facet_series([], layout=FacetLayout.row())
    with pytest.raises(TypeError):
        lp.facet_series([("A", line()), ("B", lp.Canvas.grid(1, 1))], layout=FacetLayout.row())

    def duplicate_panels():
        yield ("A", line())
        yield ("A", scatter())
        raise AssertionError("overconsumed")
    with pytest.raises(lp.DataError, match="duplicate facet"):
        lp.facet_series(duplicate_panels(), layout=FacetLayout.row())

    def invalid_panels():
        yield ("bad", lp.scatter(x=[1., 2.], y=[2., 3.]).facet_column(["a", "b"]))
        raise AssertionError("overconsumed")
    with pytest.raises(lp.DataError, match="row-faceted"):
        lp.facet_series(invalid_panels(), layout=FacetLayout.row())

    failure = LookupError("iterator refused")
    def failing_panels():
        yield ("A", line())
        raise failure
    with pytest.raises(LookupError) as caught:
        lp.facet_series(failing_panels(), layout=FacetLayout.row())
    assert caught.value is failure

    source = line("Yielded")
    def mutating_panels():
        yield ("A", source)
        source.title("After yield")
        yield ("B", scatter())
    faceted = lp.facet_series(mutating_panels(), layout=FacetLayout.row())
    assert faceted.get_panel(PanelPath.root().facet("A")).get_title() == lp.Text("Yielded")

    class Columns:
        def __index__(self):
            return 2
    assert isinstance(FacetLayout.wrap(columns=Columns()), FacetLayout)
    with pytest.raises(TypeError):
        FacetLayout.wrap(columns=True)
    with pytest.raises(lp.DataError, match="positive columns"):
        FacetLayout.wrap(columns=0)


def test_replaced_panel_formatter_lives_until_its_last_copy_is_released():
    def labels(ctx):
        return "copy:" + ctx.format_builtin()

    ref = weakref.ref(labels)
    panel = scatter().x_tick_format(lp.NumericFormat.value_function(labels))
    series = lp.facet_series([("A", panel)], layout=FacetLayout.row())
    copied = series.copy()
    del panel, labels
    series.replace_panel(PanelPath.root().facet("A"), line())
    gc.collect()
    assert ref() is not None
    assert b">copy:" in copied.encode("svg", preserve_text=True)
    del copied
    gc.collect()
    assert ref() is None


def test_rebuilt_facets_bind_each_panel_to_its_own_columns(tmp_path):
    frame = pd.DataFrame({"x": [0., 1.], "y": [1., 2.]})
    faceted = lp.facet_series(
        [("A", lp.line(frame, x="x", y="y")), ("B", scatter())],
        layout=FacetLayout.row(),
    )
    written = tmp_path / "faceted.toml"
    faceted.recipe(written)
    rebuilt = Recipe.read(written).build({
        "facet_0_data": pd.DataFrame({"y": [4., 5.], "x": [2., 1.]}),
        "facet_1_x": [3., 4.],
        "facet_1_y": [6., 5.],
    })
    points = [p for p in rebuilt.render_for_picking().elements if p.role.value == "point"]

    def coordinates(panel):
        return sorted(
            (p.data_position.x.value, p.data_position.y.value)
            for p in points if p.panel == PanelPath.root().facet(panel)
        )

    assert coordinates("A") == [(1., 5.), (2., 4.)]
    assert coordinates("B") == [(3., 6.), (4., 5.)]


def test_faceted_edit_reentry_keeps_baseline_and_original_errors(tmp_path):
    faceted = lp.facet_series([("A", line()), ("B", scatter())], layout=FacetLayout.row())
    inner = lp.Theme.nature()
    class SizeIndex:
        def __index__(self):
            faceted.theme(inner)
            return 640
    with pytest.raises(RuntimeError, match="stale"):
        faceted.size(SizeIndex(), 480)
    assert faceted.get_theme() == inner
    faceted.size(640, 480)

    class TargetSequence:
        def __iter__(self):
            faceted.theme(None)
            yield PanelPath.root().facet("A")
    with pytest.raises(RuntimeError, match="stale"):
        faceted.theme_in(lp.Theme.science(), target=TargetSequence())
    assert faceted.get_theme() is None

    failure = ArithmeticError("bad index")
    class FailingIndex:
        def __index__(self):
            faceted.theme(inner)
            raise failure
    with pytest.raises(ArithmeticError) as caught:
        faceted.size(FailingIndex(), 480)
    assert caught.value is failure
    assert faceted.get_theme() == inner

    class PathLike:
        def __init__(self, target, action):
            self.target, self.action, self.calls = target, action, 0
        def __fspath__(self):
            self.calls += 1
            self.action()
            return str(self.target)
    faceted.replace_panel(PanelPath.root().facet("A"), line("stored"))
    def edit():
        faceted.theme(None)
        faceted.replace_panel(PanelPath.root().facet("A"), line("updated"))

    svg_path = PathLike(tmp_path / "base.svg", edit)
    frozen = faceted.svg(svg_path, preserve_text=True)
    for svg in (svg_path.target.read_bytes(), frozen.encode("svg", preserve_text=True)):
        assert b">stored</text>" in svg and b">updated</text>" not in svg
    assert faceted.get_panel(PanelPath.root().facet("A")).get_title() == lp.Text("updated")
    assert svg_path.calls == 1 and faceted.get_theme() is None
    faceted.theme(inner)
    recipe_path = PathLike(tmp_path / "base.toml", lambda: faceted.theme(None))
    assert faceted.recipe(recipe_path) is not None
    assert "[faceted.theme]" in (tmp_path / "base.toml").read_text(encoding="utf-8")
    assert recipe_path.calls == 1
    assert faceted.get_theme() is None

    path_failure = LookupError("path refused")
    def fail_path():
        faceted.theme(inner)
        raise path_failure
    bad_path = PathLike(tmp_path / "failed.svg", fail_path)
    with pytest.raises(LookupError) as caught:
        faceted.svg(bad_path)
    assert caught.value is path_failure and bad_path.calls == 1
    assert not bad_path.target.exists()
    assert faceted.get_theme() == inner


def test_series_style_file_and_projection_keep_receiver_and_reject_late_mismatch(tmp_path):
    a = PanelPath.root().facet("A")
    b = PanelPath.root().facet("B")
    source = lp.facet_series(
        [("A", line("January")), ("B", scatter().theme(lp.Theme.science()))],
        layout=FacetLayout.row(),
    ).default_theme(lp.Theme.nature())
    path = tmp_path / "series-style.toml"
    source.recipe(path, scope="style")
    text = path.read_text()
    assert all(field not in text for field in ("January", "default_theme", "layout =", "bindings"))
    for style in (path, source.get_recipe().style()):
        target = lp.facet_series(
            [("B", scatter()), ("A", line("February").theme(lp.Theme.science()))],
            layout=FacetLayout.column(),
        ).default_theme(lp.Theme.publication())
        assert target.apply_style(style) is target
        assert target.get_theme() == lp.Theme.nature()
        assert target.get_default_theme() == lp.Theme.publication()
        assert target.get_panel(a).get_theme() is None
        assert target.get_panel(a).get_title() == lp.Text("February")
        assert target.get_panel(b).get_theme() == lp.Theme.science()
    selected = Recipe.read(path).style(owner=a)
    assert line().apply_style(selected).get_theme() == lp.Theme.nature()
    for key, last in (("B", line()), ("C", scatter())):
        bad = lp.facet_series(
            [("A", line().theme(lp.Theme.science())), (key, last)], layout=FacetLayout.row(),
        )
        reason = "compatible scatter owner" if key == "B" else "missing Faceted style key"
        with pytest.raises(lp.DataError, match=reason):
            bad.apply_style(path)
        assert bad.get_panel(a).get_theme() == lp.Theme.science()
        assert bad.get_theme() is None
    with pytest.raises(lp.DataError, match="scope"):
        source.get_recipe(scope="layout")


def test_canvas_series_style_releases_replaced_guides_but_keeps_locator():
    from lichtung_plot.coordinates import TickGeneration
    from lichtung_plot.guides import LegendGroup
    from lichtung_plot.scales import ColorDomain, ContinuousColorScale

    def page(formatter=None, locator=None, other=None):
        scale = ContinuousColorScale.sequential(domain=ColorDomain(0., 1.))
        fmt = lp.NumericFormat.value_function(formatter) if formatter else lp.NumericFormat()
        group = LegendGroup.colorbar(scale, format=fmt)
        child = scatter().component(group, side="top").legend_content(append=group)
        child.x_ticks([(1., "fixed")])
        if locator:
            child.x_tick_generation(TickGeneration.function(locator))
            child.y_tick_generation(TickGeneration.function(other))
        series = lp.facet_series([("A", child), ("B", line())], layout=FacetLayout.row())
        return lp.Canvas.grid(1, 1).panel(0, 0, series).name_panel(0, 0, "r")

    def format_value(ctx):
        return ctx.format_builtin()

    calls = []

    def locate(ctx):
        calls.append(ctx.axis)
        return [0., 1., 2.]

    def vertical(ctx):
        calls.append(ctx.axis)
        return [1., 2., 3.]

    replaced, retained, removed = map(weakref.ref, (format_value, locate, vertical))
    canvas = page(format_value, locate, vertical)
    saved = canvas.copy()
    del format_value, locate, vertical
    canvas.apply_style(page().get_recipe(scope="style"))
    gc.collect()
    assert replaced() is not None and removed() is not None
    del saved
    gc.collect()
    assert replaced() is None
    assert retained() is not None and not calls
    assert removed() is None
    # Exact labels leave the original X locator dormant, unlike the reset Y locator.
    child = canvas.get_panel(PanelPath.root().panel("r").facet("A"))
    del canvas
    child.axis_in("x", target="all", ticks="auto").size(800, 640).render()
    assert set(calls) == {"x"}
    del child
    gc.collect()
    assert retained() is None


def test_page_requests_replace_and_clear_across_roots():
    panels = lp.facet_series([("A", line())], layout=FacetLayout.row())
    for root in (scatter(), lp.Canvas.grid(1, 1).panel(0, 0, line()), panels):
        assert root.get_size() is None
        page = root.size(8.5, 11, unit="in")
        assert page.get_size() == {"width": 8.5, "height": 11, "unit": "in"}
        with pytest.raises(ValueError, match="physical size unit"):
            root.size(1, 1, unit="kg")
        size = root.render().physical_size
        assert (size.width, size.height, size.unit) == (8.5, 11, "in")
        assert root.height(800).get_size() == {"height": 800}
        output = root.render()
        assert output.height == 800 and output.physical_size is None
        assert root.width(700).get_size() == {"width": 700}
        assert root.max_width(900).get_size() == {"max_width": 900}
        assert root.clear_size().get_size() is None
