"""Authored text stays native across typed owner and annotation boundaries."""

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.text import TextCoordinate, TextLayout, TextPosition


def scatter():
    return lp.scatter(x=[1, 2], y=[2, 3])


@pytest.mark.parametrize("make", [scatter, lambda: lp.Canvas.grid(1, 1)])
def test_native_prose_preserves_presence_and_separate_instructions(make):
    owner = make()
    assert owner.get_title() is None
    style = lp.Theme.publication().typography.root.title
    layout = TextLayout(alignment="end")
    heading = lp.Text.from_markup("rate $x$", syntax="mathtext", alt="rate", style=style, layout=layout)
    assert owner.title(heading).subtitle("").caption(lp.Text.runs([])) is owner
    assert owner.get_subtitle() == lp.Text("")
    assert owner.get_caption() == lp.Text.runs([])
    stored = owner.get_title()
    copy = owner.copy()
    assert owner.title("$x$").get_title() == lp.Text("$x$", style=style, layout=layout)
    assert owner.title(heading, layout=None).get_title() == heading.copy_with(layout=None)
    assert owner.title(heading, style=None, layout=TextLayout()).get_title() == heading.copy_with(
        style=None, layout=TextLayout(),
    )
    assert stored == copy.get_title() == heading
    before = owner.get_title()
    with pytest.raises(TypeError):
        owner.title("must not commit", style=style, layout=False)
    with pytest.raises(TypeError):
        owner.title(None)
    assert owner.get_title() == before


def test_panel_note_get_at_preserves_authored_text_position():
    position = TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(1.5)),
        y=TextCoordinate.data_area_fraction(0.75),
    )
    plot = lp.scatter(x=[1.0, 2.0], y=[3.0, 4.0]).text_annotation(position, "release")
    layer = plot.element_ref(0)
    note = plot.read_element(plot.element_ref(parent=layer, role=ElementRole.TEXT))
    assert isinstance(note, lp.Element)
    assert type(note.get_at()) is TextPosition
    assert note.get_at() == position
    point = plot.element_ref(parent=plot.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)
    assert plot.read_element(point).get_at() is None


def test_panel_note_target_rule_replaces_prior_destination_by_value():
    from lichtung_plot.elements import PlotTextAnnotation

    plot = (
        lp.scatter(x=[0., 1., 2., 3.], y=[0., 1., 0., 1.])
        .facet_column(["A", "A", "B", "B"]).size(900, 450)
    )
    selection = plot.select_panels(column="B")
    position = TextPosition.axes(0.5, 0.7)
    style = lp.Theme.publication().typography.root.title
    layout = TextLayout(alignment="end")
    text = lp.Text("chosen", alt="fallback", style=style, layout=layout)
    selected = PlotTextAnnotation(position, text, target=selection)
    for old in (
        PlotTextAnnotation(position, text),
        PlotTextAnnotation(position, text, facet="A"),
        PlotTextAnnotation(position, text).facet("A"),
        selected.facet("A"),
    ):
        changed = old.target(selection)
        assert changed == selected
        assert changed.get_target() == selection
        assert changed.position == position
        assert changed.get_text() == text
        assert old != selected
    plot.text_annotation(selected)
    assert plot.encode("svg", preserve_text=True).count(b"chosen") == 1


def test_faceted_annotation_targets_preserve_original_keys_and_reject_bad_destinations():
    from lichtung_plot.layout import FacetCell, PanelPath

    all_path = PanelPath.root().facet("all")
    b_path = PanelPath.root().facet("B")
    corner = TextPosition.corner
    plot = (
        lp.scatter(x=[0., 1., 2., 3.], y=[0., 1., 0., 1.])
        .facet_column(["all", "B", "all", "B"])
        .size(960, 460)
    )
    note = lp.elements.PlotTextAnnotation(corner("bottom_right"), "prepared", target=[b_path])
    assert note.get_target() == (b_path,)
    assert note.facet("all").get_target() == FacetCell.single("all")
    assert note.target("all").get_target() == "all"

    plot.text_annotation(corner("top_left"), "literal", facet="all")
    plot.text_annotation(corner("top_right"), "broadcast", target="all")
    plot.text_annotation(corner("bottom_left"), "paths", target=[b_path, all_path])
    plot.text_annotation(note)
    assert [
        plot.read_element(plot.element_ref(index)).get_annotation_target()
        for index in range(4)
    ] == [FacetCell.single("all"), "all", (b_path, all_path), (b_path,)]
    frame = plot.render_for_picking()
    assert sum(m.role == ElementRole.TEXT and m.panel == all_path for m in frame.elements) == 3
    assert sum(m.role == ElementRole.TEXT and m.panel == b_path for m in frame.elements) == 3

    added = len(plot.elements())
    for call in (
        lambda: plot.text_annotation(corner("top_left"), "wrong key", facet="C"),
        lambda: plot.text_annotation(corner("top_left"), "missing destination"),
        lambda: plot.guide_vertical(1.5, target=[PanelPath.root()]),
        lambda: plot.text_annotation(note, target="all"),
    ):
        with pytest.raises((KeyError, lp.DataError, TypeError)):
            call()
        assert len(plot.elements()) == added


def test_faceted_annotation_conversion_reentry_is_atomic_and_keeps_errors():
    from lichtung_plot.layout import PanelPath

    b_path = PanelPath.root().facet("B")
    plot = (
        lp.scatter(x=[0., 1., 2., 3.], y=[0., 1., 0., 1.])
        .facet_column(["all", "B", "all", "B"])
        .size(960, 460)
    )
    count = len(plot.elements())

    class ReentrantFloat:
        def __float__(self):
            plot.guide_vertical(1.5, target="all")
            return 0.25

    with pytest.raises(RuntimeError, match="stale"):
        plot.guide_horizontal(ReentrantFloat(), target="all")
    assert len(plot.elements()) == count + 1
    plot.guide_horizontal(0.25, target="all")
    assert len(plot.elements()) == count + 2

    failure = LookupError("conversion refused")
    count = len(plot.elements())

    class FailingPaths:
        def __iter__(self):
            plot.text_annotation(TextPosition.corner("top_left"), "inner", target=[b_path])
            raise failure

    with pytest.raises(LookupError) as caught:
        plot.text_annotation(TextPosition.corner("top_left"), "failed", target=FailingPaths())
    assert caught.value is failure
    assert len(plot.elements()) == count + 1
    plot.text_annotation(TextPosition.corner("top_left"), "retry", target=[b_path])
    assert len(plot.elements()) == count + 2
