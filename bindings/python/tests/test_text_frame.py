"""Python entry points for measured text frames and themed frame roles."""

import gc
import weakref

import pytest

from lichtung_plot import Color, DataError, Element, Text, Theme, scatter
from lichtung_plot.layout import Insets, Length
from lichtung_plot.style import Paint, Stroke
from lichtung_plot.text import TextFrame, TextLayout, TextTarget
from lichtung_plot.theme import TextFrameTheme


def test_frame_style_overrides_and_copy_with_readback():
    padding = Insets.symmetric(horizontal=Length.px(6), vertical=Length.px(3))
    fill = Color(23, 112, 201)
    stroke = Stroke(Color(240, 59, 99), width=2)
    frame = TextFrame(shape="round", radius_px=3, padding=padding, fill=fill, stroke=stroke)
    assert frame.shape == "round" and frame.radius_px == 3
    assert frame.padding == padding
    assert frame.fill == Paint.solid(fill)
    assert isinstance(frame.fill, Paint)
    assert frame.stroke == stroke and isinstance(frame.stroke, Stroke)
    assert frame == TextFrame(shape="round", radius_px=3, padding=padding, fill=fill, stroke=stroke)
    assert TextFrame().shape == "square"
    assert (TextFrame().radius_px, TextFrame().padding, TextFrame().fill, TextFrame().stroke) == (
        None, None, None, None,
    )

    disabled = frame.copy_with(fill=False, stroke=False)
    assert disabled.fill is False and disabled.stroke is False
    assert disabled.shape == "round" and disabled.radius_px == 3 and disabled.padding == padding
    inherited = disabled.copy_with(fill=None, stroke=None, padding=None)
    assert inherited.fill is None and inherited.stroke is None and inherited.padding is None
    assert inherited.shape == "round" and inherited.radius_px == 3
    pill = frame.copy_with(shape="pill")
    assert pill.shape == "pill" and pill.radius_px is None and pill.fill == frame.fill
    assert pill.copy_with(radius_px=None).shape == "pill"
    assert TextFrame(padding=Length.px(2)).padding == Insets.all(Length.px(2))

    with pytest.raises(ValueError, match="shape"):
        TextFrame(shape="oval")
    with pytest.raises(ValueError, match="radius_px"):
        TextFrame(shape="square", radius_px=2)
    with pytest.raises(ValueError, match="radius_px"):
        TextFrame(shape="round")
    with pytest.raises(ValueError, match="radius_px"):
        frame.copy_with(radius_px=None)
    with pytest.raises(ValueError, match="radius_px"):
        pill.copy_with(radius_px=2)
    for value in (-1, float("nan"), float("inf")):
        with pytest.raises(ValueError):
            TextFrame(shape="round", radius_px=value)
    for field in ("fill", "stroke"):
        with pytest.raises((TypeError, ValueError)):
            TextFrame(**{field: True})


def test_layout_and_text_preserve_or_clear_the_complete_frame():
    frame = TextFrame(
        shape="round",
        radius_px=4,
        padding=Insets.all(Length.px(2)),
        fill=False,
        stroke=Stroke(Color(1, 2, 3), width=0.5),
    )
    layout = TextLayout(frame=frame)
    assert layout.frame == frame
    assert TextLayout().frame is None
    assert layout.copy_with(alignment="center").frame == frame
    assert layout.copy_with(frame=None).frame is None
    assert layout.copy_with(frame=None) == TextLayout()

    text = Text("first", layout=layout)
    assert text.layout == layout and text.layout.frame == frame
    replaced = text.copy_with(source="second")
    assert replaced.source == "second" and replaced.layout == layout
    assert replaced.copy_with(layout=None).layout is None
    rebuilt = TextLayout().copy_with(frame=frame)
    assert rebuilt.frame == frame and rebuilt == layout


def test_metrics_expose_frame_and_text_bounds():
    plain = Text("O", style=Theme.publication().typography.root.title)
    frame = TextFrame(
        shape="pill",
        padding=Insets.symmetric(horizontal=Length.px(6), vertical=Length.px(3)),
        fill=Color(23, 112, 201),
        stroke=Stroke(Color(240, 59, 99), width=2),
    )
    framed = plain.copy_with(layout=TextLayout(frame=frame))
    bare_metrics = plain.measure()
    metrics = framed.measure()
    assert bare_metrics.frame_bounds is None
    assert bare_metrics.text_ink_bounds == bare_metrics.ink_bounds
    assert metrics.frame_bounds is not None
    assert metrics.text_ink_bounds is not None
    assert metrics.text_ink_bounds.width == bare_metrics.ink_bounds.width
    assert metrics.text_ink_bounds.height == bare_metrics.ink_bounds.height
    assert metrics.ink_bounds is not None and metrics.ink_bounds != metrics.text_ink_bounds
    box = metrics.frame_bounds
    ink = metrics.ink_bounds
    assert ink.left <= box.left <= box.left + box.width <= ink.left + ink.width
    assert ink.top <= box.top <= box.top + box.height <= ink.top + ink.height
    assert metrics.width > bare_metrics.width and metrics.height > bare_metrics.height
    assert metrics.page_text_ink_bounds is None and metrics.page_ink_bounds is None
    assert metrics.page_logical_bounds is None and metrics.visible_bounds is None

    out = scatter(x=[1.0, 2.0], y=[2.0, 3.0]).title(framed).render()
    placed = out.text_metrics(TextTarget.title())
    assert placed.frame_bounds == metrics.frame_bounds
    assert placed.text_ink_bounds == metrics.text_ink_bounds
    assert placed.page_text_ink_bounds is not None and placed.page_ink_bounds is not None
    assert placed.page_text_ink_bounds != placed.page_ink_bounds


def test_custom_theme_role_inheritance_and_explicit_disable():
    base = Theme.publication()
    role = base.annotations.text_frame
    assert isinstance(role, TextFrameTheme)
    assert role.padding == Insets.all(Length.em(0.25))
    assert role.fill == Paint.solid(Color(255, 255, 255))
    assert isinstance(role.stroke, Stroke) and role.stroke.width > 0
    assert role.copy_with() == role
    assert role.copy_with(fill=None).fill is None
    assert role.copy_with(fill=None).stroke == role.stroke
    assert role.copy_with(stroke=None).stroke is None

    color = Color(17, 34, 51)
    custom_role = role.copy_with(
        padding=Insets.all(Length.px(2)),
        fill=color,
        stroke=None,
    )
    assert custom_role.fill == Paint.solid(color) and custom_role.stroke is None
    annotations = base.annotations.copy_with(text_frame=custom_role)
    assert annotations.text_frame == custom_role
    assert annotations.significance == base.annotations.significance
    assert base.annotations.copy_with().text_frame == role
    custom = base.copy_with(annotations=annotations)
    assert custom.annotations.text_frame == custom_role

    inherited = Text("O").copy_with(layout=TextLayout(frame=TextFrame()))
    svg = (
        scatter(x=[1.0, 2.0], y=[2.0, 3.0])
        .theme(custom)
        .title(inherited)
        .render()
        .encode("svg", preserve_text=True)
    ).lower()
    assert b"#112233" in svg

    disabled = Text("O").copy_with(
        layout=TextLayout(frame=TextFrame(fill=False, stroke=False)),
    )
    off = (
        scatter(x=[1.0, 2.0], y=[2.0, 3.0])
        .theme(custom)
        .title(disabled)
        .render()
        .encode("svg", preserve_text=True)
    ).lower()
    assert b"#112233" not in off


def test_theme_roundtrip_and_callback_tile_boundary():
    base = Theme.publication()
    assert base.get_recipe().theme() == base
    custom = base.copy_with(
        annotations=base.annotations.copy_with(
            point_label_gap=base.annotations.point_label_gap.copy_with(value=0.3),
        ),
    )
    assert custom.get_recipe().theme() == custom
    assert custom.get_recipe().theme().annotations.text_frame == base.annotations.text_frame
    changed = custom.copy_with(
        annotations=custom.annotations.copy_with(
            text_frame=custom.annotations.text_frame.copy_with(fill=Color(17, 34, 51)),
        ),
    )
    with pytest.raises(DataError, match="text_frame"):
        changed.get_recipe()

    class Builder:
        def __call__(self, ctx):
            return Element.point(x=0.0, y=0.0)

    builder = Builder()
    reference = weakref.ref(builder)
    element = Element.custom(per="row", build=builder)
    with pytest.raises(ValueError, match="callback"):
        Paint.tile(element, (8.0, 8.0))
    del element, builder
    gc.collect()
    assert reference() is None
