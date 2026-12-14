"""Authored text stays native across typed owner and annotation boundaries."""

import pytest

import lichtung_plot as lp
from lichtung_plot.text import TextLayout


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
