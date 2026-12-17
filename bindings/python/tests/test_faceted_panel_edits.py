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

    faceted = lp.facet_series(
        [("A", _line()), ("B", _line())], layout=FacetLayout.row(),
    )
    assert faceted.facet_axes("all", labels="outer") is faceted
    faceted_out = faceted.render()
    assert faceted_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                    panel=PanelPath.root().facet("A")).is_hidden
    assert not faceted_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                        panel=PanelPath.root().facet("B")).is_hidden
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
    target = projected.select_panels()
    projected.axis_in("x", target=target, scale=scale)
    del scale
    gc.collect()
    assert scale_ref() is not None
    projected.axis_in("x", facet="A", scale="linear")
    gc.collect()
    assert scale_ref() is not None  # B still has the override.
    projected.axis_in("x", facet="B", scale="linear")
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


def _color_channel(function):
    from lichtung_plot.scales import ColorChannel, ComponentColorScale, Normalization
    return ColorChannel.components(
        [[0.0, 1.0], [1.0, 0.0]],
        ComponentColorScale.table(
            [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
            normalizations=(Normalization.function(function, lambda value: value), None),
        ),
    )


def _install_point_color_normalization(root, panel):
    from lichtung_plot.elements import ElementRole, LayerSlot

    def normalize(value):
        return value

    layer = root.element_ref(LayerSlot.PRIMARY, panel=panel)
    root.edit_elements(
        root.element_ref(parent=layer, role=ElementRole.POINT),
        point_color=_color_channel(normalize),
    )
    return weakref.ref(normalize)


def test_faceted_whole_root_elements_edits_and_callback_roots():
    from lichtung_plot.data import DataRole
    from lichtung_plot.elements import LayerSlot

    left = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).add(
        lp.Layer([lp.Element.rect(0.0, 0.0, 1.0, 1.0)], name="inset"))
    root = lp.facet_series(
        [("A", left), ("B", lp.scatter(x=[0.0, 1.0], y=[2.0, 1.0]))],
        layout=FacetLayout.row(),
    )
    path_a = PanelPath.root().facet("A")
    primary = root.element_ref(LayerSlot.PRIMARY, panel=path_a)
    inset = root.element_ref("inset", panel=path_a)
    inset_child = root.element_ref(parent=inset)
    assert isinstance(root.read_element(primary), lp.Layer)
    assert root.data_roles(panel=path_a, role=DataRole.X)
    normalize_ref = _install_point_color_normalization(root, path_a)
    gc.collect()
    assert normalize_ref() is not None
    root.edit_elements(inset_child, visible=False)
    root.move_elements(inset, before=LayerSlot.PRIMARY)
    assert root.element_properties(inset_child).visible is False
    root.remove_elements(inset)
    with pytest.raises(lp.DataError):
        root.element_info(inset_child)
    old_layer = root.element_ref(panel=path_a)
    root.replace_panel(path_a, lp.scatter(x=[0.0, 1.0], y=[4.0, 5.0]))
    with pytest.raises(lp.DataError):
        root.element_info(old_layer)
    gc.collect()
    assert normalize_ref() is None


def test_faceted_extracted_panel_keeps_lazy_recipe_and_inset_roots():
    path_a = PanelPath.root().facet("A")
    base = lp.facet_series(
        [("A", lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])),
         ("B", lp.scatter(x=[0.0, 1.0], y=[2.0, 1.0]))],
        layout=FacetLayout.row(),
    )
    rebuilt = base.get_recipe().build({
        "facet_0_x": [0.0, 1.0], "facet_0_y": [1.0, 2.0],
        "facet_1_x": [0.0, 1.0], "facet_1_y": [2.0, 1.0],
    })
    callback = _install_point_color_normalization(rebuilt, path_a)
    child = rebuilt.get_panel(path_a)
    rebuilt.replace_panel(path_a, _line("New"))
    del rebuilt, base
    gc.collect()
    assert callback() is not None
    child.render()
    del child
    gc.collect()
    assert callback() is None

    inset = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).inset(
        lp.scatter(x=[0.0, 1.0], y=[2.0, 1.0]), rect=(0.1, 0.1, 0.5, 0.5))
    root = lp.facet_series(
        [("A", inset), ("B", _line("B"))], layout=FacetLayout.row(),
    )
    callback = _install_point_color_normalization(root, path_a.inset(0))
    child = root.get_panel(path_a)
    root.replace_panel(path_a, _line("New"))
    del root, inset
    gc.collect()
    assert callback() is not None
    child.render()
    del child
    gc.collect()
    assert callback() is None


def test_faceted_parent_notes_guides_targets_replacement_and_reentry():
    from lichtung_plot.elements import PlotTextAnnotation
    from lichtung_plot.text import TextPosition

    all_path = PanelPath.root().facet("all")
    root = lp.facet_series(
        [("all", _line("all")), ("B", _line("B"))], layout=FacetLayout.row(),
    )
    selection = root.select_panels(row="all")
    note = PlotTextAnnotation(TextPosition.axes(0.5, 0.5), "chosen", target=selection)
    assert note.get_target() == selection
    assert root.text_annotation(note) is root
    other = lp.facet_series([("B", _line("B"))], layout=FacetLayout.row())
    with pytest.raises((KeyError, lp.DataError)):
        other.text_annotation(note)
    assert root.guide_vertical(1.0, facet="all") is root
    assert root.guide_horizontal(1.0, target="all") is root
    with pytest.raises(ValueError, match="at most one"):
        root.guide_horizontal(1.0, facet="B", target="all")
    b_path = PanelPath.root().facet("B")
    counts = (len(root.elements(panel=all_path)), len(root.elements(panel=b_path)))
    assert counts == (4, 2) and len(root.get_panel(all_path).elements()) == 1
    for call in (
        lambda: root.guide_vertical(2.0),
        lambda: root.guide_horizontal(2.0, facet="missing"),
        lambda: root.text_annotation(TextPosition.axes(0.5, 0.5), "x", facet="missing"),
        lambda: root.text_annotation(TextPosition.axes(0.5, 0.5), "x"),
    ):
        with pytest.raises((KeyError, lp.DataError)):
            call()
    assert (len(root.elements(panel=all_path)), len(root.elements(panel=b_path))) == counts
    assert root.preflight() is None
    root.replace_panel(all_path, _line("New"))
    assert len(root.elements(panel=all_path)) == counts[0]

    inner = lp.Theme.nature()
    class ReentrantFloat:
        def __float__(self):
            root.theme(inner)
            return 0.5
    with pytest.raises(RuntimeError, match="stale"):
        root.guide_vertical(ReentrantFloat(), target="all")
    assert root.get_theme() == inner
    assert len(root.elements(panel=b_path)) == counts[1]
    failure = LookupError("target refused")
    class BrokenPaths:
        def __iter__(self):
            raise failure
    with pytest.raises(LookupError) as caught:
        root.text_annotation(TextPosition.axes(0.5, 0.5), "x", target=BrokenPaths())
    assert caught.value is failure

    plot = _panel_grid()
    path = PanelPath.root().facet(("R1", "C2"))
    before = len(plot.elements(panel=path))
    plot_selection = plot.select_panels(row="R1", column="C2")
    plot.text_annotation(TextPosition.axes(0.5, 0.5), "p", target=plot_selection)
    plot.guide_vertical(0.5, target=plot_selection)
    assert len(plot.elements(panel=path)) == before + 2


def test_rule_targets_resolve_for_add_overlay_and_point_layers():
    keys = ["A", "A", "B", "B"]
    path_a = PanelPath.root().facet("A")
    path_b = PanelPath.root().facet("B")

    def scatter_host():
        return lp.scatter(x=[0., 1., 2., 3.], y=[1., 2., 3., 4.]).facet_column(keys).size(800, 400)

    def line_host():
        return lp.line(x=[0., 1., 2., 3.], y=[1., 2., 3., 4.]).facet_column(keys).size(800, 400)

    def bar_host():
        return lp.bar(category=["x", "y", "x", "y"], estimate=[1., 2., 3., 4.]).facet_column(keys).size(800, 400)

    foreign = lp.scatter(x=[0., 1., 2., 3.], y=[1., 2., 3., 4.]).facet_column(["C", "C", "D", "D"])
    foreign_selection = foreign.select_panels(column="D")
    cases = (
        ("add", scatter_host, lambda q, **kw: q.add(lp.Element.rect(0., 0., 1., 1.), **kw)),
        ("overlay", scatter_host, lambda q, **kw: q.overlay(lp.scatter(x=[1., 2.], y=[2., 1.]), **kw)),
        ("line_point_layer", line_host, lambda q, **kw: q.point_layer(x=[1., 2.], y=[2., 1.], **kw)),
        ("bar_point_layer", bar_host, lambda q, **kw: q.point_layer(category=["x", "y"], value=[1., 2.], **kw)),
    )

    def counts(owner):
        return len(owner.elements(panel=path_a)), len(owner.elements(panel=path_b))

    def visible(owner):
        result = {path_a: 0, path_b: 0}
        for item in owner.render_for_picking().elements:
            if item.panel in result:
                result[item.panel] += 1
        return result

    for name, make, apply in cases:
        owner = make()
        selection = owner.select_panels(column="B")
        before = visible(owner)
        assert apply(owner, target=selection) is owner, name
        after = visible(owner)
        assert after[path_a] == before[path_a] and after[path_b] > before[path_b], name
        rejected = make()
        rejected_selection = rejected.select_panels(column="B")
        baseline = counts(rejected)
        with pytest.raises((KeyError, lp.DataError)):
            apply(rejected, target=foreign_selection)
        with pytest.raises(ValueError):
            apply(rejected, facet="A", target=rejected_selection)
        assert counts(rejected) == baseline, name
        failure = LookupError(name)
        class Broken:
            def __iter__(self):
                raise failure
        with pytest.raises(LookupError) as caught:
            apply(rejected, target=Broken())
        assert caught.value is failure
        inner = lp.Theme.nature()
        class Reentrant:
            def __iter__(self):
                rejected.theme(inner)
                yield path_a
        with pytest.raises(RuntimeError, match="stale"):
            apply(rejected, target=Reentrant())
        assert rejected.get_theme() == inner
        assert counts(rejected) == baseline, name
