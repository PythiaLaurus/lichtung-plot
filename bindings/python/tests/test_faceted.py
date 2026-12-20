"""Independent heterogeneous faceting, native snapshots, GC roots and Full recipes."""

import gc
import io
import weakref

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.layout import FacetCell, FacetLayout, LayoutReport, PanelPath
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
    distinct = lp.facet_series([(True, line()), (1, line())], layout=FacetLayout.row())
    assert isinstance(distinct.get_panel(PanelPath.root().facet(True)), Line)
    assert isinstance(distinct.get_panel(PanelPath.root().facet(1)), Line)
    raw_cell = FacetCell.single(("N", "all"))
    raw = lp.facet_series([(raw_cell, line())], layout=FacetLayout.row())
    assert isinstance(raw.get_panel(PanelPath.root().facet(raw_cell)), Line)
    with pytest.raises(lp.DataError):
        lp.facet_series([(("N", "all"), line())], layout=FacetLayout.row())
    with pytest.raises(lp.DataError):
        lp.facet_series([(FacetCell.single("A"), line())], layout=FacetLayout.grid())
    with pytest.raises(lp.DataError):
        lp.facet_series([], layout=FacetLayout.row())
    with pytest.raises(TypeError):
        lp.facet_series([("A", line()), ("B", lp.Canvas.grid(1, 1))], layout=FacetLayout.row())

    def duplicate_panels():
        yield ("A", line())
        yield ("A", scatter())
        raise AssertionError("overconsumed")
    with pytest.raises(lp.DataError):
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
    with pytest.raises(lp.DataError):
        FacetLayout.wrap(columns=0)


def test_faceted_replacement_copy_callback_roots_and_gc():
    calls = []
    def first(ctx):
        calls.append("first")
        return ctx.format_builtin()
    def second(ctx):
        calls.append("second")
        return ctx.format_builtin()
    first_ref, second_ref = weakref.ref(first), weakref.ref(second)
    frame = pd.DataFrame({"x": [0., 1., 2.], "y": [2., 1., 3.]})
    frame_ref = weakref.ref(frame)
    source = lp.scatter(frame, x="x", y="y").x_tick_format(
        lp.NumericFormat.value_function(first)
    )
    source_ref = weakref.ref(source)
    other = scatter().x_tick_format(lp.NumericFormat.value_function(second))
    faceted = lp.facet_series([("A", source), ("B", other)], layout=FacetLayout.row())
    a_path = PanelPath.root().facet("A")
    b_path = PanelPath.root().facet("B")
    del frame, source, other, first, second
    gc.collect()
    assert frame_ref() is None and source_ref() is None
    assert first_ref() is not None and second_ref() is not None
    old_b = faceted.get_panel(b_path)
    copied = faceted.copy()

    replacement = line().theme(lp.Theme.science())
    old_output = faceted.render()
    original_svg = old_output.encode("svg")
    assert faceted.replace_panel(b_path, replacement) is faceted
    assert isinstance(faceted.get_panel(b_path), Line)
    assert isinstance(faceted.get_panel(a_path), Scatter)
    assert isinstance(copied.get_panel(b_path), Scatter)
    assert old_b.render().encode("svg") and copied.render().encode("svg")
    assert faceted.render().encode("svg") != original_svg
    assert old_output.encode("svg") == original_svg
    del old_b, copied
    gc.collect()
    assert second_ref() is None
    calls.clear()
    faceted.render()
    assert calls and set(calls) == {"first"}

    box = []
    def cyclic(ctx):
        assert box
        return ctx.format_builtin()
    cyclic_ref = weakref.ref(cyclic)
    cyclic_plot = lp.facet_series(
        [("A", scatter().x_tick_format(lp.NumericFormat.value_function(cyclic)))],
        layout=FacetLayout.row(),
    )
    box.append(cyclic_plot)
    del cyclic, cyclic_plot, box
    gc.collect()
    assert cyclic_ref() is None


def test_faceted_full_recipe_publication_and_facet_scales(tmp_path):
    frame = pd.DataFrame({"x": [0., 1., 2.], "y": [1., 2., 3.]})
    a = lp.line(frame, x="x", y="y").y_limits(0., 2.)
    b = scatter().y_limits(0., 10.)
    faceted = lp.facet_series([("A", a), ("B", b)], layout=FacetLayout.wrap(columns=2))
    with pytest.raises(lp.DataError):
        faceted.preflight()
    with pytest.raises(ValueError):
        faceted.facet_scales("invalid")
    assert faceted.facet_scales("free_y") is faceted
    faceted.preflight()
    assert isinstance(faceted.layout_report(), LayoutReport)
    assert isinstance(faceted.render(), lp.Output)
    assert faceted.render_for_picking().elements
    assert faceted.render_with_results().results is not None

    assert faceted.get_recipe().bindings()
    written = tmp_path / "faceted.toml"
    assert isinstance(faceted.recipe(written), lp.recipe.Recipe) and written.exists()
    loaded = Recipe.read(written)
    assert {binding.name for binding in loaded.bindings()} == {
        "facet_0_data", "facet_1_x", "facet_1_y",
    }
    replacement_table = pd.DataFrame({"y": [4., 5., 6.], "x": [2., 1., 0.]})
    rebuilt = loaded.build({
        "facet_0_data": replacement_table,
        "facet_1_x": [3., 4., 5.],
        "facet_1_y": [6., 5., 4.],
    })
    assert isinstance(rebuilt, lp.Faceted)
    rebuilt_a = rebuilt.get_panel(PanelPath.root().facet("A"))
    rebuilt_b = rebuilt.get_panel(PanelPath.root().facet("B"))
    assert isinstance(rebuilt_a, Line) and isinstance(rebuilt_b, Scatter)
    assert list(rebuilt_a.data(DataRole.X)) == [2., 1., 0.]
    assert list(rebuilt_a.data(DataRole.Y)) == [4., 5., 6.]
    assert list(rebuilt_b.data(DataRole.X)) == [3., 4., 5.]
    assert list(rebuilt_b.data(DataRole.Y)) == [6., 5., 4.]
    rebound = lp.scatter(x=[1., 2., 3.], y=[7., 8., 9.])
    assert rebuilt.replace_panel(PanelPath.root().facet("B"), rebound) is rebuilt
    assert list(rebuilt.get_panel(PanelPath.root().facet("B")).data(DataRole.X)) == [1., 2., 3.]
    assert rebuilt.encode("svg")

    assert faceted.save_with(tmp_path / "saved.svg", "svg").encode("svg")
    assert faceted.svg(tmp_path / "plot.svg").encode("svg")
    assert faceted.png(tmp_path / "plot.png").encode("png")
    assert faceted.png_preview(tmp_path / "preview.png").encode("png")
    stream = io.BytesIO()
    assert isinstance(faceted.write_to(stream, "svg"), lp.Output) and stream.getvalue()
    pixels = faceted.pixels(width=160)
    assert pixels.width == 160
    target = bytearray(pixels.width * pixels.height * 4)
    faceted.pixels_into(target, width=pixels.width, height=pixels.height)
    assert any(target)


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
    expected_svg = faceted.render().encode("svg")
    svg_path = PathLike(tmp_path / "base.svg", lambda: faceted.theme(None))
    assert faceted.svg(svg_path).encode("svg") == expected_svg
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
    for style in (path, Recipe.read(path), source.get_recipe(scope="style"), source.get_recipe().style()):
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
        with pytest.raises(lp.DataError):
            bad.apply_style(path)
        assert bad.get_panel(a).get_theme() == lp.Theme.science()
        assert bad.get_theme() is None
    with pytest.raises(lp.DataError):
        source.get_recipe(scope="layout")


def test_canvas_series_style_releases_replaced_guides_but_keeps_locator():
    from lichtung_plot.coordinates import TickGeneration
    from lichtung_plot.guides import LegendGroup
    from lichtung_plot.scales import ColorDomain, ContinuousColorScale

    def page(formatter=None, locator=None):
        scale = ContinuousColorScale.sequential(domain=ColorDomain(0., 1.))
        fmt = lp.NumericFormat.value_function(formatter) if formatter else lp.NumericFormat()
        group = LegendGroup.colorbar(scale, format=fmt)
        child = scatter().component(group, side="top").legend_content(append=group)
        if locator:
            child.x_tick_generation(TickGeneration.function(locator))
        series = lp.facet_series([("A", child), ("B", line())], layout=FacetLayout.row())
        return lp.Canvas.grid(1, 1).panel(0, 0, series).name_panel(0, 0, "r")

    def format_value(ctx):
        return ctx.format_builtin()

    def locate(ctx):
        return [0., 1., 2.]

    replaced, retained = weakref.ref(format_value), weakref.ref(locate)
    canvas = page(format_value, locate)
    saved = canvas.copy()
    del format_value, locate
    canvas.apply_style(page().get_recipe(scope="style"))
    gc.collect()
    assert replaced() is not None
    del saved
    gc.collect()
    assert retained() is not None
    assert replaced() is None
    del canvas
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
        assert root.render().physical_size.unit == "in"
        assert root.height(800).get_size() == {"height": 800}
        output = root.render()
        assert output.height == 800 and output.physical_size is None
        assert root.width(700).get_size() == {"width": 700}
        assert root.max_width(900).get_size() == {"max_width": 900}
        assert root.clear_size().get_size() is None
