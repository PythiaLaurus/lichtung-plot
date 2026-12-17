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


def test_faceted_annotation_and_guide_targets_validate_atomically_and_survive_reentry():
    from lichtung_plot.layout import FacetCell, PanelPath

    all_path = PanelPath.root().facet("all")
    b_path = PanelPath.root().facet("B")
    corners = tuple(TextPosition.corner(side) for side in (
        "top_left", "top_right", "bottom_left", "bottom_right",
    ))

    def host():
        return (
            lp.scatter(x=[0., 1., 2., 3.], y=[0., 1., 0., 1.])
            .facet_column(["all", "B", "all", "B"])
            .size(960, 460)
        )

    note = lp.elements.PlotTextAnnotation(corners[3], "prepared", target=[b_path])
    assert note.get_target() == (b_path,)
    assert note.facet("all").get_target() == FacetCell.single("all")
    assert note.target("all").get_target() == "all"

    plot = host()
    plot.text_annotation(corners[0], "literal", facet="all")
    plot.text_annotation(corners[1], "broadcast", target="all")
    plot.text_annotation(corners[2], "paths", target=[b_path, all_path])
    plot.text_annotation(note)
    assert [
        plot.read_element(plot.element_ref(index)).get_annotation_target()
        for index in range(4)
    ] == [
        FacetCell.single("all"),
        "all",
        (b_path, all_path),
        (b_path,),
    ]
    texts = [m for m in plot.render_for_picking().elements if m.role == ElementRole.TEXT]
    assert sum(m.panel == all_path for m in texts) == 3
    assert sum(m.panel == b_path for m in texts) == 3

    before = plot.render().encode("svg", preserve_text=True)
    with pytest.raises(TypeError, match="destination"):
        plot.text_annotation(note, target="all")
    assert plot.render().encode("svg", preserve_text=True) == before

    for call in (
        lambda: plot.text_annotation(corners[0], "wrong key", facet="C"),
        lambda: plot.text_annotation(corners[0], "wrong dim", facet=("all", "B")),
        lambda: plot.text_annotation(corners[0], "missing"),
        lambda: plot.text_annotation(corners[0], "root path", target=[PanelPath.root()]),
        lambda: plot.guide_vertical(1.5, facet="C"),
        lambda: plot.guide_vertical(1.5, target=[PanelPath.root()]),
        lambda: plot.guide_vertical(1.5),
    ):
        before = plot.render().encode("svg", preserve_text=True)
        with pytest.raises((lp.DataError, KeyError)):
            call()
        assert plot.render().encode("svg", preserve_text=True) == before

    for make in (
        lambda target: lambda p: p.guide_horizontal(0.5, target=target),
        lambda target: lambda p: p.guide_vertical(1.5, target=target),
        lambda target: lambda p: p.guide_segment(1.2, 0.2, 1.8, 0.8, target=target),
        lambda target: lambda p: p.guide_line((1.5, 0.5), slope=1.0, target=target),
        lambda target: lambda p: p.guide_x_band(1.2, 1.8, target=target),
        lambda target: lambda p: p.guide_y_band(0.2, 0.8, target=target),
    ):
        for target, expected in ((b_path, {b_path}), ([b_path, all_path], {b_path, all_path})):
            candidate = host()
            make(target)(candidate)
            frame = candidate.render_for_picking()
            marks = [
                m for m in frame.elements
                if m.role in (ElementRole.REFERENCE_LINE, ElementRole.REFERENCE_BAND)
            ]
            assert {m.panel for m in marks} == expected
    literal = host().guide_horizontal(0.5, facet="all").render_for_picking()
    literal_marks = [m for m in literal.elements if m.role == ElementRole.REFERENCE_LINE]
    assert [m.panel for m in literal_marks] == [all_path]
    broadcast = host().guide_horizontal(0.5, target="all").render_for_picking()
    assert {m.panel for m in broadcast.elements if m.role == ElementRole.REFERENCE_LINE} == {all_path, b_path}

    event_plot = host()
    initial = len(event_plot.elements())

    class ReentrantFloat:
        def __float__(self):
            event_plot.guide_vertical(1.5, target="all")
            return 0.25

    with pytest.raises(RuntimeError, match="stale"):
        event_plot.guide_horizontal(ReentrantFloat(), target="all")
    assert len(event_plot.elements()) == initial + 1
    event_plot.guide_horizontal(0.25, target="all")
    assert len(event_plot.elements()) == initial + 2

    failure = LookupError("conversion refused")
    state = len(event_plot.elements())

    class FailingFloat:
        def __float__(self):
            event_plot.guide_vertical(1.5, target="all")
            raise failure

    bad = FailingFloat()
    with pytest.raises(LookupError) as caught:
        event_plot.guide_horizontal(bad)
    assert caught.value is failure
    assert len(event_plot.elements()) == state + 1
    event_plot.guide_horizontal(0.5, target="all")
    assert len(event_plot.elements()) == state + 2

    state = len(event_plot.elements())

    class MutatingPaths:
        def __iter__(self):
            event_plot.guide_vertical(1.5, target="all")
            yield b_path

    class FailingPaths:
        def __iter__(self):
            event_plot.text_annotation(corners[0], "inner", target=[b_path])
            raise failure

    with pytest.raises(RuntimeError, match="stale"):
        event_plot.text_annotation(corners[0], "stale", target=MutatingPaths())
    assert len(event_plot.elements()) == state + 1
    with pytest.raises(LookupError) as caught:
        event_plot.text_annotation(corners[0], "failed", target=FailingPaths())
    assert caught.value is failure
    assert len(event_plot.elements()) == state + 2
