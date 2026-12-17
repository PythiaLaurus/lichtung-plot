"""Authored text stays native across typed owner and annotation boundaries."""

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.text import TextCoordinate, TextLayout, TextPosition, TextTarget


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


def test_panel_note_declaration_preserves_position_and_reuses_without_rows():
    position = TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(1.5)),
        y=TextCoordinate.data_area_fraction(0.75),
    )
    plot = (
        lp.scatter(x=[1.0, 2.0], y=[3.0, 4.0])
        .size(480, 320)
        .text_annotation(position, "release")
    )
    layer = plot.element_ref(0)
    leaf = plot.element_ref(parent=layer, role=ElementRole.TEXT)
    root = plot.read_element(layer)
    assert isinstance(root, lp.Layer) and root.data_roles() == ()
    declared = plot.read_element(leaf)
    assert isinstance(declared, lp.Element)
    assert declared.get_at() == position
    assert declared.data_roles() == ()
    point = plot.element_ref(parent=plot.element_ref(LayerSlot.PRIMARY), role=ElementRole.POINT)
    assert plot.read_element(point).get_at() is None
    assert (
        lp.Element.text("placed")
        .at((1.0, 2.0), transform="data")
        .get_at()
        is None
    )

    out = plot.render()
    assert (
        out.text_metrics(leaf)
        == out.text_metrics(TextTarget.element(leaf))
        == out.text_metrics(TextTarget.panel_annotation(0))
    )
    picked = next(e for e in plot.render_for_picking().elements if e.reference == leaf)
    assert picked.role == ElementRole.TEXT
    assert picked.source_rows is None and picked.member_key is None

    host = lp.Drawing().size(480, 320).x_limits(0.0, 2.0).add(declared)
    moved = host.element_ref(parent=host.element_ref(0), role=ElementRole.TEXT)
    reused = host.render()
    assert (
        reused.text_metrics(moved)
        == reused.text_metrics(TextTarget.element(moved))
        == reused.text_metrics(TextTarget.panel_annotation(0))
    )
    assert reused.drawn_element(moved).role == ElementRole.TEXT
    assert out.text_metrics(leaf) == out.text_metrics(TextTarget.panel_annotation(0))
