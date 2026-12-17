"""Panel selections, local axis edits and facet controls for Plot and Faceted."""

import gc
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import AxisRef, AxisScale, SecondaryAxis
from lichtung_plot.layout import FacetLayout, PanelPath, PanelSelection, RectRef
from lichtung_plot.text import TextTarget


def _line(title="A"):
    return lp.line(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0]).title(title)


def _panel_grid():
    return lp.scatter(
        x=[0.0, 1.0, 0.0, 1.0], y=[1.0, 2.0, 2.0, 3.0],
    ).facet_grid(
        row=["R1", "R1", "R2", "R2"], column=["C1", "C2", "C1", "C2"],
    )


def test_select_panels_rules_validate_reuse_and_resolve_against_current_receiver():
    plot = _panel_grid()
    reference = weakref.ref(plot)
    selection = plot.select_panels(row="R1", column="C2", margins=False)
    assert isinstance(selection, PanelSelection)
    assert selection == plot.select_panels(row="R1", column="C2", margins=False)
    assert isinstance(plot.theme_in(lp.Theme.science(), target=selection), type(plot))
    path = PanelPath.root().facet(("R1", "C2"))
    assert plot.get_theme_in(path) == lp.Theme.science()
    assert plot.get_theme_in(PanelPath.root().facet(("R1", "C1"))) is None
    del plot
    gc.collect()
    assert reference() is None

    other = _panel_grid()
    other.theme_in(lp.Theme.publication(), target=selection)
    assert other.get_theme_in(path) == lp.Theme.publication()
    assert other.get_theme_in(PanelPath.root().facet(("R1", "C1"))) is None
    other.theme_in(None, target=path)
    assert other.get_theme_in(path) is None
    with pytest.raises(KeyError):
        other.select_panels(row="missing")
    row = lp.scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0]).facet_row(["A", "A", "B"])
    with pytest.raises(lp.DataError):
        row.select_panels(column="A")

    faceted = lp.facet_series(
        [("A", _line()), ("B", _line()), ("C", _line())], layout=FacetLayout.row(),
    )
    selected = faceted.select_panels(row="B", margins=True)
    assert isinstance(selected, PanelSelection)
    faceted.theme_in(lp.Theme.science(), target=selected)
    assert faceted.get_panel(PanelPath.root().facet("B")).get_theme() == lp.Theme.science()
    assert faceted.get_panel(PanelPath.root().facet("A")).get_theme() is None
    with pytest.raises(lp.DataError):
        faceted.select_panels(column="A")
    with pytest.raises(KeyError):
        faceted.select_panels(row="missing")


def test_facet_space_and_axes_combined_semantics():
    plot = (lp.scatter(x=[0.0, 1.0, 0.0, 1.0], y=[1.0, 2.0, 10.0, 20.0])
            .facet_row(["A", "A", "B", "B"]).facet_scales("free_y")
            .theme_in(lp.Theme.science(), facet="B").facet_order(rows=["B", "A"])
            .axis_in("x", facet="A", title="LocalX"))
    def panel_rects(output):
        report = output.layout_report()
        return [report.rect(RectRef.panel(PanelPath.root().facet(key))) for key in ("B", "A")]
    equal_b, equal_a = panel_rects(plot.render())
    assert abs(equal_b.height - equal_a.height) < 1.0
    assert plot.facet_space("by_y_span") is plot
    assert plot.facet_axes("all", labels="outer") is plot
    out = plot.render()
    b, a = panel_rects(out)
    assert b.top < a.top and b.height > 5.0 * a.height
    assert plot.get_theme_in(PanelPath.root().facet("B")) == lp.Theme.science()
    assert out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                            panel=PanelPath.root().facet("B")).is_hidden
    assert not out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                panel=PanelPath.root().facet("A")).is_hidden
    assert b"LocalX" in out.encode("svg", preserve_text=True)

    grid = _panel_grid()
    all_marks = grid.render().encode("svg", preserve_text=True).count(b"<polyline")
    grid.facet_axes("all", labels="outer")
    labels_out = grid.render()
    labels_svg = labels_out.encode("svg", preserve_text=True)
    assert labels_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                   panel=PanelPath.root().facet(("R1", "C1"))).is_hidden
    assert not labels_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                       panel=PanelPath.root().facet(("R2", "C1"))).is_hidden
    assert labels_out.text_metrics(TextTarget.tick_label(AxisRef.y(), 0),
                                   panel=PanelPath.root().facet(("R1", "C2"))).is_hidden
    grid.facet_axes("outer")
    outer_marks = grid.render().encode("svg", preserve_text=True).count(b"<polyline")
    assert all_marks == labels_svg.count(b"<polyline") > outer_marks

    faceted = lp.facet_series(
        [("A", _line()), ("B", _line())], layout=FacetLayout.row(),
    )
    assert faceted.facet_axes("all", labels="outer") is faceted
    faceted_out = faceted.render()
    labels_marks = faceted_out.encode("svg", preserve_text=True).count(b"<polyline")
    assert faceted_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                    panel=PanelPath.root().facet("A")).is_hidden
    assert not faceted_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                        panel=PanelPath.root().facet("B")).is_hidden
    assert faceted.facet_axes("outer") is faceted
    assert faceted.render().encode("svg", preserve_text=True).count(b"<polyline") < labels_marks
    with pytest.raises(ValueError):
        grid.facet_axes("outer", labels="all")
    with pytest.raises(ValueError):
        faceted.facet_axes("outer", labels="all")
    with pytest.raises(ValueError):
        plot.facet_space("invalid")
    with pytest.raises(lp.DataError):
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).facet_space("equal")


def test_faceted_axis_in_callbacks_secondary_replacement_and_panel_isolation():
    calls = []
    def format_tick(ctx):
        calls.append(1)
        return ctx.format_builtin()
    callback = weakref.ref(format_tick)
    path_a = PanelPath.root().facet("A")
    secondary = SecondaryAxis.independent("right", limits=(0.0, 10.0), label="Origin")
    root = lp.facet_series(
        [("A", lp.scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0]).secondary_axis(secondary)),
         ("B", lp.scatter(x=[0.0, 1.0, 2.0], y=[3.0, 2.0, 1.0]))],
        layout=FacetLayout.row(),
    )
    selected = root.select_panels(row="A")
    root.axis_in("x", target=selected, title="ParentX",
                 format=lp.NumericFormat.value_function(format_tick))
    root.axis_in("right", target=selected, window=(2.0, 8.0), title="ParentSec")
    del format_tick
    gc.collect()
    assert callback() is not None
    calls.clear()
    svg = root.encode("svg", preserve_text=True)
    assert b"ParentX" in svg and b"ParentSec" in svg and calls
    child = root.get_panel(path_a)
    calls.clear()
    child_svg = child.encode("svg", preserve_text=True)
    assert b"ParentX" not in child_svg and b"ParentSec" not in child_svg and not calls
    assert child.get_secondary_axis(AxisRef.secondary("right", 0)).window == (0.0, 10.0)

    root.replace_panel(path_a, lp.scatter(x=[0.0, 1.0, 2.0], y=[4.0, 5.0, 6.0])
                       .secondary_axis(SecondaryAxis.independent("right", limits=(0.0, 10.0))))
    calls.clear()
    replaced_svg = root.encode("svg", preserve_text=True)
    assert b"ParentX" in replaced_svg and b"ParentSec" in replaced_svg and calls
    replacement_child = root.get_panel(path_a)
    calls.clear()
    replacement_svg = replacement_child.encode("svg", preserve_text=True)
    assert b"ParentX" not in replacement_svg and b"ParentSec" not in replacement_svg
    assert not calls
    del child, replacement_child, root
    gc.collect()
    assert callback() is None

    def scale_pair():
        def fwd(value):
            return value * 2.0
        return AxisScale.function(fwd, lambda value: value / 2.0), weakref.ref(fwd)
    projected = lp.facet_series(
        [("A", lp.scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 3.0])),
         ("B", lp.scatter(x=[0.0, 1.0, 2.0], y=[3.0, 2.0, 1.0]))],
        layout=FacetLayout.row(),
    )
    scale, scale_ref = scale_pair()
    target = projected.select_panels(row="A")
    projected.axis_in("x", target=target, scale=scale)
    del scale
    gc.collect()
    assert scale_ref() is not None
    projected.axis_in("x", target=target, scale="linear")
    gc.collect()
    assert scale_ref() is None


def test_faceted_axis_in_atomic_reentry_and_exception_identity():
    root = lp.facet_series(
        [("A", _line()), ("B", _line())], layout=FacetLayout.row(),
    )
    failure = LookupError("target refused")
    class BrokenTargets:
        def __iter__(self):
            raise failure
    with pytest.raises(LookupError) as caught:
        root.axis_in("x", target=BrokenTargets(), title="Broken")
    assert caught.value is failure

    inner = lp.Theme.nature()
    class ReentrantTargets:
        def __iter__(self):
            root.theme(inner)
            yield PanelPath.root().facet("A")
    with pytest.raises(RuntimeError, match="stale edit"):
        root.axis_in("x", target=ReentrantTargets(), title="Outer")
    assert root.get_theme() == inner
    with pytest.raises(lp.DataError):
        root.axis_in("x", target="all", window=(2.0, 1.0))
    with pytest.raises((KeyError, lp.DataError)):
        root.axis_in("x", target=PanelPath.root().facet("missing"), title="Missing")
    svg = root.encode("svg", preserve_text=True)
    assert b"Broken" not in svg and b"Outer" not in svg and b"Missing" not in svg
