"""Exact owners, four additional physical formatter slots and Canvas composition."""

import gc
import inspect
import sys
from types import ModuleType
import weakref

import pytest

import lichtung_plot as lp


def test_public_modules_name_the_actual_registered_types():
    modules = [lp] + [
        value for name in lp.__all__
        if isinstance(value := getattr(lp, name), ModuleType)
    ]
    for module in modules:
        assert {name for name in vars(module) if not name.startswith("_")} == set(module.__all__)

    for name, value in vars(lp._native).items():
        if not name.startswith("_") and inspect.isclass(value):
            canonical = sys.modules[value.__module__]
            assert canonical in modules
            assert getattr(canonical, name) is value
            assert [module for module in modules if name in vars(module)] == [canonical]

    owners = [
        getattr(lp.plots, name) for name in lp.plots.__all__
        if issubclass(getattr(lp.plots, name), lp.Plot)
    ]
    assert len(owners) == 25
    for owner in owners:
        assert owner.__module__ == "lichtung_plot.plots"
        assert not hasattr(lp, owner.__name__)


def test_named_line_patterns_are_shared_by_theme_interaction_and_guides(tmp_path):
    color = lp.Color(80, 120, 140)
    stroke = lp.theme.StrokeTheme(color=color, width=1.5, pattern="short_dash")
    assert stroke.pattern == "short_dash"
    assert stroke.copy_with(pattern="medium_dash").pattern == "medium_dash"
    style = lp.plots.InteractionStyle("treatment", line_pattern=stroke.pattern)
    assert style.line_pattern == stroke.pattern
    assert style.copy_with(line_pattern="medium_dash").line_pattern == "medium_dash"
    with pytest.raises(ValueError):
        stroke.copy_with(pattern="long_dash")
    path = tmp_path / "guide"
    lp.scatter(x=[0., 1., 2.], y=[1., 2., 3.]).guide_horizontal(
        2., color=color, width=stroke.width, pattern=stroke.pattern,
    ).svg(path, preserve_text=True)
    assert 'stroke-dasharray="3 2"' in path.with_suffix(".svg").read_text()


def test_builtin_frame_and_cell_defaults_can_be_restored():
    for factory in (lp.Theme.publication, lp.Theme.nature, lp.Theme.science, lp.Theme.chi):
        theme = factory()
        assert theme.legend.frame is None
        assert theme.marks.cells.cell_outline is None
        assert theme.marks.cells.missing_row_outline is None
        assert theme.marks.cells.missing_key_outline is not None
    base = lp.Theme.publication()
    outline = lp.theme.OutlineTheme(color=lp.Color(255, 255, 255), width=0.5)
    frame = lp.theme.LegendFrameTheme(
        fill=lp.Color(255, 255, 255, alpha=0.8),
        outline=lp.theme.OutlineTheme(color=lp.Color(200, 200, 200), width=1.0),
        radius=lp.layout.RelativeSpacing.ratio(2, 11),
    )
    restored = base.copy_with(
        legend=base.legend.copy_with(frame=frame),
        marks=base.marks.copy_with(cells=base.marks.cells.copy_with(
            cell_outline=outline, missing_row_outline=outline,
        )),
    )
    assert restored.legend.frame == frame
    assert restored.marks.cells.cell_outline == outline
    assert restored.marks.cells.missing_row_outline == outline
    assert base.legend.frame is None


def _holder_ids(value):
    return [
        id(root) for root in gc.get_referents(value)
        if type(root).__name__ == "_CallbackHolder"
    ]


def test_heatmap_values_and_continuous_color_keep_distinct_same_holder_edges(tmp_path):
    reached = []

    def labels(view):
        if view.purpose == "actual_set":
            reached.append((view.role, view.owner.canvas_cell))
        return view.format_builtin()

    callback_ref = weakref.ref(labels)
    format = lp.NumericFormat.set_function(labels)
    holder = _holder_ids(format)[0]
    plot = (
        lp.heatmap(grid=[[1.0, 2.0], [3.0, 4.0]])
        .annotations(format)
        .color_label_format(format)
        .continuous_color_scale(
            lp.scales.ContinuousColorScale.sequential(domain=lp.scales.ColorDomain(0.0, 4.0))
        )
        .color_label("Color")
        .size(1000, 700)
    )
    assert _holder_ids(plot._owner) == [holder, holder]
    copied = plot.copy()
    assert type(copied) is lp.plots.Heatmap and _holder_ids(copied._owner) == [holder, holder]
    canvas = (
        lp.Canvas.grid(1, 2).size(1600, 700)
        .panel(0, 0, copied).panel(0, 1, copied)
    )
    assert _holder_ids(canvas._owner) == [holder] * 4
    fresh = lp.NumericFormat.set_function(labels)
    fresh_holder = _holder_ids(fresh)[0]
    plot.color_label_format(fresh)
    assert fresh_holder != holder and _holder_ids(plot._owner) == [fresh_holder, holder]
    with pytest.raises(TypeError):
        copied.annotations(None)
    with pytest.raises(lp.DataError):
        canvas.panel(0, 0, copied)
    assert _holder_ids(copied._owner) == [holder, holder]
    assert _holder_ids(canvas._owner) == [holder] * 4
    assert reached == []

    # Hiding values retires only that slot. Continuous color still really runs.
    plot.annotations("hidden")
    assert _holder_ids(plot._owner) == [fresh_holder]
    plot.svg(tmp_path / "hidden-values-keeps-color", preserve_text=True)
    assert reached and {role for role, _ in reached} == {"continuous_color"}
    reached.clear()
    del copied, plot, labels, format, fresh
    gc.collect()
    assert callback_ref() is not None
    output = canvas.svg(tmp_path / "captured-two-slot-occurrences", preserve_text=True)
    assert set(reached) == {
        ("continuous_color", (0, 0)), ("heatmap_values", (0, 0)),
        ("continuous_color", (0, 1)), ("heatmap_values", (0, 1)),
    }
    canvas.panel(0, 0, lp.heatmap(grid=[[1.0]]), overwrite=True)
    assert _holder_ids(canvas._owner) == [holder, holder]
    canvas.panel(0, 1, lp.heatmap(grid=[[2.0]]), overwrite=True)
    gc.collect()
    assert (
        _holder_ids(canvas._owner) == [] and callback_ref() is None
        and _holder_ids(output) == []
    )
