"""Python label-repel leader, routing and report binding contracts."""

import pytest

from lichtung_plot import Color, Theme, line, scatter
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import LabelHideReason
from lichtung_plot.style import Stroke
from lichtung_plot.text import LabelRepel


def test_label_repel_value_copy_with_and_theme_leader_role():
    theme_leader = Stroke(Color.hex("#335577"), width=0.75)
    own_leader = Stroke(Color.hex("#aa2211"), width=0.75)
    theme = Theme.publication()
    theme = theme.copy_with(
        annotations=theme.annotations.copy_with(label_leader=theme_leader)
    )
    assert theme.annotations.label_leader == theme_leader
    base = (
        scatter(x=[1.0, 1.0, 1.0], y=[1.0, 1.0, 1.0])
        .size(620, 290)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .theme(theme)
    )
    labels = ["a", "much longer", "cc"]
    rule = LabelRepel(direction="x", point_padding_px=4.0)
    assert (
        rule.leader,
        rule.copy_with(leader=False).leader,
        rule.copy_with(leader=own_leader).leader,
    ) == (None, False, own_leader)

    inherited = base.labels_at(labels, repel=rule).render()
    reports = inherited.layout_report().label_repels
    assert len(reports) == len(labels)
    assert all(item.leader is not None for item in reports)
    assert b"#335577" in inherited.encode("svg", preserve_text=True).lower()

    overridden = base.labels_at(labels, repel=rule.copy_with(leader=own_leader)).render()
    svg = overridden.encode("svg", preserve_text=True).lower()
    assert b"#aa2211" in svg and b"#335577" not in svg

    disabled = base.labels_at(labels, repel=rule.copy_with(leader=False)).render()
    reports = disabled.layout_report().label_repels
    assert len(reports) == len(labels)
    assert all(item.leader is None for item in reports)
    assert b"#335577" not in disabled.encode("svg", preserve_text=True).lower()


def test_repel_binds_all_label_options_and_reports_members():
    rule = LabelRepel(direction="x", seed=42)
    chart = (
        scatter(x=[1.0, 1.0], y=[1.0, 1.0])
        .source_rows([71, 93])
        .labels_at(["a", "much longer"], repel=rule)
    )
    label_ref = chart.element_ref(parent=chart.element_ref(), role=ElementRole.DATA_LABEL)
    assert chart.read_element(label_ref).get_point_labels().repel == rule
    chart = chart.labels_at(["a", "much longer"])
    label_ref = chart.element_ref(parent=chart.element_ref(), role=ElementRole.DATA_LABEL)
    assert chart.read_element(label_ref).get_point_labels().repel is None

    points = line(x=[0.0, 1.0], y=[0.0, 1.0]).point_layer(
        x=[0.5], y=[0.5], labels_at=["note"], label_repel=rule,
    )
    assert points.read_element(points.element_ref(0)).get_point_labels().repel == rule
    with pytest.raises(TypeError, match="require labels_at"):
        line(x=[0.0, 1.0], y=[0.0, 1.0]).point_layer(
            x=[0.5], y=[0.5], label_repel=rule,
        )

    hidden_plot = (
        scatter(x=[1.0, 1.0], y=[1.0, 1.0])
        .source_rows([71, 93])
        .labels_at(["first", "second"], repel=LabelRepel(max_overlaps=0, failure="hide"))
    )
    first = hidden_plot.render().layout_report().label_repels[0]
    expected = hidden_plot.element_ref(
        parent=hidden_plot.element_ref(), role=ElementRole.DATA_LABEL
    ).row_id(71)
    assert first.reference == expected
    assert first.hidden and first.hide_reason is LabelHideReason.OVERLAP_LIMIT
    assert len(first.conflicts) == 2
    conflict = first.conflicts[0]
    assert conflict.reference is not None and conflict.reference.role is ElementRole.POINT
    assert conflict.reference.selection.row_id == 71
    assert conflict.overlap.width > 0.0 and conflict.overlap.height > 0.0

    visible = (
        scatter(x=[1.0], y=[1.0])
        .source_rows([1])
        .labels_at(["x"], repel=LabelRepel(direction="x"))
    )
    label = visible.element_ref(parent=visible.element_ref(), role=ElementRole.DATA_LABEL).row_id(1)
    report = visible.edit_elements([label], visible=False).render().layout_report().label_repels
    assert report[0].hidden and report[0].hide_reason is LabelHideReason.VISIBILITY
