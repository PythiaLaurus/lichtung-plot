"""Python entry points for measured text frames and themed frame roles."""

import pytest

from lichtung_plot import Color, Text, Theme, scatter
from lichtung_plot.layout import Insets, Length, RelativeSpacing
from lichtung_plot.style import Paint, Stroke
from lichtung_plot.text import TextFrame, TextLayout, TextTarget
from lichtung_plot.theme import AnnotationTextRoles, LegendSpacing, TextFrameTheme, TickTheme


def test_frame_override_omission_none_false_and_shape_copy_with():
    padding = Insets.symmetric(horizontal=Length.px(6), vertical=Length.px(3))
    fill = Color(23, 112, 201)
    stroke = Stroke(Color(240, 59, 99), width=2)
    frame = TextFrame(shape="round", radius_px=3, padding=padding, fill=fill, stroke=stroke)
    assert frame.copy_with() == frame
    assert frame.fill == Paint.solid(fill) and frame.stroke == stroke

    disabled = frame.copy_with(fill=False, stroke=False)
    assert disabled.fill is False and disabled.stroke is False
    assert disabled.padding == padding and (disabled.shape, disabled.radius_px) == ("round", 3)
    inherited = disabled.copy_with(fill=None, stroke=None, padding=None)
    assert (inherited.fill, inherited.stroke, inherited.padding) == (None, None, None)
    assert (inherited.shape, inherited.radius_px) == ("round", 3)

    pill = frame.copy_with(shape="pill")
    assert pill.shape == "pill" and pill.radius_px is None
    assert pill.fill == frame.fill and pill.stroke == frame.stroke and pill.padding == padding
    assert pill.copy_with(shape="round", radius_px=2).radius_px == 2
    with pytest.raises(ValueError, match="radius_px"):
        pill.copy_with(shape="round")

    layout = TextLayout(frame=frame)
    assert layout.frame == frame
    assert layout.copy_with(alignment="center").frame == frame
    assert layout.copy_with(frame=None).frame is None
    text = Text("first", layout=layout)
    assert text.copy_with(source="second").layout.frame == frame


def test_complete_theme_role_metrics_readback():
    padding = Insets.all(Length.px(5))
    fill = Color(17, 34, 51)
    stroke = Stroke(Color(240, 59, 99), width=1.5)
    role = TextFrameTheme(padding=padding, fill=fill, stroke=stroke)
    assert role.padding == padding
    assert role.fill == Paint.solid(fill) and role.stroke == stroke
    assert role.copy_with(fill=None).fill is None
    assert role.copy_with(fill=None).stroke == stroke

    base = Theme.publication()
    paper = base.for_reading("paper")
    slides = base.for_reading("presentation")
    assert paper.typography.guides.legend_label.font_size < slides.typography.guides.legend_label.font_size
    assert slides.for_reading("paper") == paper
    assert paper.typography.annotations.panel_tag != paper.typography.annotations.panel_text
    assert slides.get_recipe().theme() == slides
    point = paper.marks.points.primary
    assert point.copy_with() == point
    assert point.copy_with(fill_alpha=point.fill_alpha) != point
    no_edge = point.copy_with(outline=None)
    assert no_edge.outline is None
    assert no_edge != no_edge.copy_with(shape=point.shape)
    points = paper.marks.points.copy_with(primary=no_edge)
    edited = paper.copy_with(marks=paper.marks.copy_with(points=points))
    assert edited.get_recipe().theme() == edited
    roles = paper.typography.annotations
    notes = AnnotationTextRoles(
        significance_label=roles.significance_label, estimate_detail=roles.estimate_detail,
        waterfall_total=roles.waterfall_total, point_layer_label=roles.point_layer_label,
        panel_text=roles.panel_text, contrast=roles.contrast,
    )
    assert notes.panel_tag == roles.panel_text
    assert notes.copy_with(panel_tag=roles.panel_tag) == roles
    assert roles.copy_with(panel_text=paper.typography.root.title).panel_tag == roles.panel_tag
    original = base.legend.spacing
    spacing = LegendSpacing(
        padding=original.padding, key_width=original.key_width, key_label_gap=original.key_label_gap,
        outside_gap=original.outside_gap, shared_gap=original.shared_gap, entry_gap=original.entry_gap,
        title_gap=original.title_gap, glyph_edge_padding=original.glyph_edge_padding,
        inside_inset=original.inside_inset, outside_inset=original.outside_inset,
    )
    assert spacing == original and spacing.section_gap == RelativeSpacing(1.5)
    spacing = spacing.copy_with(section_gap=RelativeSpacing(2.25))
    assert spacing.section_gap == RelativeSpacing(2.25)
    assert spacing.title_gap == base.legend.spacing.title_gap
    legend = base.legend.copy_with(spacing=spacing)
    assert legend.spacing == spacing
    ticks = base.axes.ticks
    assert ticks is not None
    assert (
        ticks.x_major_direction,
        ticks.x_minor_direction,
        ticks.y_major_direction,
        ticks.y_minor_direction,
    ) == ("outward", "outward", "outward", "outward")
    custom_ticks = TickTheme(
        stroke=ticks.stroke,
        length=6,
        x_major_direction="inward",
        x_minor_direction="both",
        y_major_direction="both",
        y_minor_direction="inward",
    )
    assert custom_ticks.copy_with(x_major_direction="outward").x_major_direction == "outward"
    with pytest.raises(ValueError, match="outward"):
        TickTheme(stroke=ticks.stroke, length=5, x_major_direction="sideways")
    with pytest.raises(ValueError, match="outward"):
        ticks.copy_with(y_minor_direction="diagonal")

    annotations = base.annotations.copy_with(text_frame=role)
    assert annotations.text_frame == role
    assert annotations.significance == base.annotations.significance
    custom = base.copy_with(
        annotations=annotations, legend=legend,
        axes=base.axes.copy_with(ticks=custom_ticks),
    )
    assert custom.annotations.text_frame == role
    assert custom.get_recipe().theme() == custom

    framed = Text("O", style=base.typography.root.title).copy_with(
        layout=TextLayout(frame=TextFrame()),
    )
    out = scatter(x=[1.0, 2.0], y=[2.0, 3.0]).theme(custom).title(framed).render()
    assert b"#112233" in out.encode("svg", preserve_text=True).lower()
    metrics = out.text_metrics(TextTarget.title())
    assert metrics.frame_bounds is not None
    assert metrics.text_ink_bounds is not None
    assert metrics.ink_bounds is not None and metrics.ink_bounds != metrics.text_ink_bounds
    assert metrics.page_text_ink_bounds is not None
    assert metrics.page_ink_bounds is not None
    assert metrics.page_ink_bounds != metrics.page_text_ink_bounds
