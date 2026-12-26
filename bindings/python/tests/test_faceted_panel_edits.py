"""Panel selections, local axis edits and facet controls for Plot and Faceted."""

import gc
import weakref
from xml.etree import ElementTree

import lichtung_plot as lp
import pytest
from lichtung_plot.coordinates import AxisRef, AxisScale, SecondaryAxis
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import FacetLayout, PanelPath, PanelSelection, RectRef
from lichtung_plot.text import TextPosition, TextTarget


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
    assert plot.theme_in(lp.Theme.science(), target=selection) is plot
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
    with pytest.raises(lp.DataError, match="requested side is absent"):
        row.select_panels(column="A")

    faceted = lp.facet_series(
        [("A", _line()), ("B", _line()), ("C", _line())], layout=FacetLayout.row(),
    )
    selected = faceted.select_panels(row="B", margins=True)
    assert isinstance(selected, PanelSelection)
    faceted.theme_in(lp.Theme.science(), target=selected)
    assert faceted.get_panel(PanelPath.root().facet("B")).get_theme() == lp.Theme.science()
    assert faceted.get_panel(PanelPath.root().facet("A")).get_theme() is None
    with pytest.raises(lp.DataError, match="requested side is absent"):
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
    assert b.top < a.top and b.height / a.height == pytest.approx(10., rel=1e-5)
    assert plot.get_theme_in(PanelPath.root().facet("B")) == lp.Theme.science()
    assert out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                            panel=PanelPath.root().facet("B")).is_hidden
    assert not out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                panel=PanelPath.root().facet("A")).is_hidden
    assert out.encode("svg", preserve_text=True).count(b">LocalX</text>") == 1

    faceted = lp.facet_series(
        [("A", _line()), ("B", _line())], layout=FacetLayout.row(),
    )
    assert faceted.facet_axes("all", labels="outer") is faceted
    faceted_out = faceted.render()
    assert faceted_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                    panel=PanelPath.root().facet("A")).is_hidden
    assert not faceted_out.text_metrics(TextTarget.tick_label(AxisRef.x(), 0),
                                        panel=PanelPath.root().facet("B")).is_hidden
    with pytest.raises(ValueError, match="facet_axes"):
        faceted.facet_axes("outer", labels="all")



def test_faceted_empty_cross_keep_binding_roundtrip_and_mounts():
    hole = PanelPath.root().facet(("N", 2))
    root = lp.facet_series(
        [(("N", 1), _line()), (("S", 2), _line())], layout=FacetLayout.grid(),
    ).facet_empty("keep")
    root.text_annotation(TextPosition.axes(0.5, 0.5), "no sample", target=hole)
    with pytest.raises(lp.DataError, match="invalidate the empty facet target"):
        root.facet_empty("drop")
    assert root.get_facet_empty() == "keep"

    rebuilt = root.get_recipe().build({
        "facet_0_x": [0., 1.], "facet_0_y": [1., 2.],
        "facet_1_x": [0., 1.], "facet_1_y": [2., 3.],
    })
    assert rebuilt.get_facet_empty() == "keep"
    frame = (lp.Canvas.grid(1, 2).size(2600, 1020)
             .panel(0, 0, rebuilt).panel(0, 1, rebuilt).render_for_picking())
    for column in range(2):
        path = PanelPath.root().panel(0, column).facet(("N", 2))
        note, = [mark for mark in frame.elements if mark.panel == path]
        assert note.role == ElementRole.TEXT and note.source_rows is None
        with pytest.raises(lp.DataError, match="no actual allocated rectangle"):
            frame.output.layout_report().rect(RectRef.plot_area(path))


def test_faceted_facet_space_and_plot_getter_readback():
    plot = _panel_grid()
    with pytest.raises(lp.DataError, match="select a facet layout"):
        _line().facet_space("equal")
    assert plot.get_facet_space() == "equal"
    assert plot.facet_space("by_x_span") is plot
    assert plot.get_facet_space() == "by_x_span"
    with pytest.raises(ValueError, match="facet_space"):
        plot.facet_space("invalid")
    assert plot.get_facet_space() == "by_x_span"

    faceted = lp.facet_series(
        [("A", _line()), ("B", _line())], layout=FacetLayout.row(),
    )
    assert faceted.get_facet_space() == "equal"
    assert faceted.facet_space("by_both") is faceted
    assert faceted.get_facet_space() == "by_both"
    copied = faceted.copy()
    faceted.facet_space("equal")
    assert faceted.get_facet_space() == "equal"
    assert copied.get_facet_space() == "by_both"
    with pytest.raises(ValueError, match="facet_space"):
        faceted.facet_space("invalid")
    assert faceted.get_facet_space() == "equal"
    with pytest.raises(lp.DataError, match="select a facet layout"):
        lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).get_facet_space()


def test_plot_facet_shrink_strict_bool_and_tristate_readback():
    plot = _line()
    assert plot.get_facet_shrink() is None
    assert plot.facet_shrink(True) is plot
    assert plot.get_facet_shrink() is True
    assert plot.copy().get_facet_shrink() is True
    assert plot.facet_shrink(False) is plot
    assert plot.get_facet_shrink() is False

    calls = []

    class Truthy:
        def __bool__(self):
            calls.append(True)
            return True

    for value in (1, 0, "true", None, Truthy()):
        with pytest.raises(TypeError, match="bool"):
            plot.facet_shrink(value)
        assert plot.get_facet_shrink() is False
    assert not calls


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
    assert replaced_svg.count(b">ParentX</text>") == 1
    assert replaced_svg.count(b">ParentSec</text>") == 1 and calls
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


def test_faceted_formatter_retires_only_after_the_last_panel_clears_it():
    page = lp.facet_series([("A", _line()), ("B", _line())], layout=FacetLayout.row())

    def tick(_ctx):
        return "kept"

    callback = weakref.ref(tick)
    page.axis_in("x", target="all", format=lp.NumericFormat.value_function(tick))
    del tick
    page.axis_in("x", facet="A", format=None)
    gc.collect()
    assert callback() is not None
    assert b">kept</text>" in page.encode("svg", preserve_text=True)
    page.axis_in("x", facet="B", format=None)
    gc.collect()
    assert callback() is None
    page.get_recipe()


def test_row_axis_retires_explicit_batch_but_keeps_broadcast_for_new_keys():
    plot = lp.scatter(x=[1., 2., 3., 4.], y=[2., 3., 4., 5.]).facet_row(["A", "A", "B", "B"])
    calls = []

    def install(target, tag):
        def tick(ctx):
            calls.append(tag)
            return ctx.format_builtin()

        plot.axis_in("x", target=target, format=lp.NumericFormat.value_function(tick))
        return weakref.ref(tick)

    broadcast = install("all", "default")
    batch = install([PanelPath.root().facet(k) for k in ("A", "B")], "batch")
    plot.axis_in("x", facet="A", format=None).render()
    assert set(calls) == {"batch"}
    plot.axis_in("x", facet="B", format=None)
    gc.collect()
    assert batch() is None and broadcast() is not None
    calls.clear()
    plot.facet_row(["A", "B", "C", "C"]).render()
    assert set(calls) == {"default"}
    plot.axis_in("x", target="all", format=None)
    gc.collect()
    assert broadcast() is None
    plot.get_recipe()


def test_faceted_inset_broadcast_roots_reclaim_and_restore_template():
    from lichtung_plot.layout import BadgeLayout

    class Layout:
        def intrinsic(self, context):
            return BadgeLayout().intrinsic(context)

        def measure(self, context, constraints):
            return BadgeLayout().measure(context, constraints)

    def rail(callback):
        return lp.Element.group([lp.Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(callback).name("badge")

    base = Layout()
    base_ref = weakref.ref(base)
    child = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(400, 300).component(
        rail(base), side="top",
    )
    parent = lp.scatter(
        x=[0.0, 1.0, 0.0, 1.0], y=[1.0, 2.0, 2.0, 3.0],
    ).facet_row(["A", "A", "B", "B"]).size(1200, 800)
    parent.inset(child, rect=(0.1, 0.1, 0.8, 0.8), target="all")
    del child, base
    path_a = PanelPath.root().facet("A").inset(0)
    path_b = PanelPath.root().facet("B").inset(0)
    replacement_a, replacement_b = Layout(), Layout()
    ref_a, ref_b = weakref.ref(replacement_a), weakref.ref(replacement_b)
    parent.replace_element(parent.element_ref(panel=path_a, name="badge"), rail(replacement_a))
    parent.replace_element(parent.element_ref(panel=path_b, name="badge"), rail(replacement_b))
    del replacement_a, replacement_b
    gc.collect()
    assert base_ref() is not None and ref_a() is not None and ref_b() is not None
    parent.remove_elements([parent.element_ref(panel=path_a, name="badge")])
    gc.collect()
    assert base_ref() is not None and ref_a() is None and ref_b() is not None
    parent.facet_row(["A", "A", "B", "B"])
    gc.collect()
    assert base_ref() is not None and ref_b() is None
    assert parent.element_ref(panel=path_a, name="badge") != parent.element_ref(panel=path_b, name="badge")
    parent.render()
    del parent
    gc.collect()
    assert base_ref() is None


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
    with pytest.raises(lp.DataError, match="strictly ascending"):
        root.axis_in("x", target="all", window=(2.0, 1.0))
    with pytest.raises(lp.DataError, match="unknown facet"):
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
    from lichtung_plot.elements import LayerSlot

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
    (x,) = root.data_roles(panel=path_a, role=DataRole.X)
    assert x.reference.owner == primary and list(root.data(x.reference)) == [0., 1.]
    normalize_ref = _install_point_color_normalization(root, path_a)
    gc.collect()
    assert normalize_ref() is not None
    root.edit_elements(inset_child, visible=False)
    root.move_elements(inset, before=LayerSlot.PRIMARY)
    assert root.element_properties(inset_child).visible is False
    root.remove_elements(inset)
    with pytest.raises(lp.DataError, match="stale"):
        root.element_info(inset_child)
    old_layer = root.element_ref(panel=path_a)
    root.replace_panel(path_a, lp.scatter(x=[0.0, 1.0], y=[4.0, 5.0]))
    with pytest.raises(lp.DataError, match="stale"):
        root.element_info(old_layer)
    gc.collect()
    assert normalize_ref() is None


def test_extracted_panel_keeps_callback_added_after_recipe_build():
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
    svg = ElementTree.fromstring(child.render().encode("svg", preserve_text=True))
    assert [p.get("fill") for p in svg.findall(".//{*}circle")] == ["#00FF00", "#FF0000"]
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
    with pytest.raises(KeyError, match="all"):
        other.text_annotation(note)
    assert root.guide_vertical(1.0, facet="all") is root
    assert root.guide_horizontal(1.0, target="all") is root
    with pytest.raises(ValueError, match="at most one"):
        root.guide_horizontal(1.0, facet="B", target="all")
    b_path = PanelPath.root().facet("B")
    counts = (len(root.elements(panel=all_path)), len(root.elements(panel=b_path)))
    assert counts == (4, 2) and len(root.get_panel(all_path).elements()) == 1
    with pytest.raises(lp.DataError, match="unknown facet"):
        root.guide_horizontal(2.0, target=[b_path, PanelPath.root().facet("missing")])
    assert (len(root.elements(panel=all_path)), len(root.elements(panel=b_path))) == counts
    assert root.preflight() is None
    root.replace_panel(all_path, _line("New"))
    assert len(root.elements(panel=all_path)) == counts[0]
    marks = root.render_for_picking().elements
    assert [m.panel for m in marks if m.role == ElementRole.TEXT] == [all_path]
    rules = [m.panel for m in marks if m.role == ElementRole.REFERENCE_LINE]
    assert rules.count(all_path) == 2 and rules.count(b_path) == 1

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


def test_rule_targets_resolve_at_attachment_for_independent_point_layers():

    keys = ["A", "A", "B", "B"]
    source = lp.line(x=[0., 1., 0., 1.], y=[2., 1., 3., 4.]).facet_column(keys)
    chosen = source.select_panels(column="B")
    bars = lp.bar(category=["x", "y", "x", "y"], estimate=[1., 2., 3., 4.])
    bars.facet_column(keys).facet_order(columns=["B", "A"])
    bars.point_layer(category=["x"], value=[1.5], target=chosen)
    frame = bars.size(900, 500).render_for_picking()
    marks = frame.elements
    (point,) = [m for m in marks if m.role == ElementRole.POINT]
    assert point.panel == PanelPath.root().facet("B")
    hits = frame.hit_test(*frame.project("x", 1.5, panel=point.panel))
    assert any(h.element is not None and h.element.role == ElementRole.POINT for h in hits)
    source.facet_column(["A", "A", "C", "C"])
    with pytest.raises(KeyError):
        source.overlay(_line(), target=chosen)
    assert len(source.elements()) == 1
