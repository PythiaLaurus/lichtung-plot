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
    assert lp.animation in modules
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
    assert len(owners) == 26
    for owner in owners:
        assert owner.__module__ == "lichtung_plot.plots"
        assert not hasattr(lp, owner.__name__)


def test_bar_point_layers_match_original_keys_across_owned_captures(tmp_path):
    pd = pytest.importorskip("pandas")
    from lichtung_plot.data import DataRole as R

    first, second = 2**60 + 1, ("field", 2)
    frame = pd.DataFrame([[1., 2.]], columns=pd.Index([first, second], dtype="object"))
    main = lp.line(frame, by_row_position=True, y=lp.cols[first, second]).data(R.HUE).value
    reverse = lp.line(frame, by_row_position=True, y=lp.cols[second, first]).data(R.HUE).value
    assert list(main) == [first, second]
    assert list(reverse) == [second, first]
    for constructor in (lp.bar, lp.horizontal_bar):
        for series_keys in (False, True):
            chart = constructor(
                category=["A", "A"] if series_keys else main, estimate=[1., 2.],
                series=main if series_keys else None,
            ).legend("hidden").size(1150, 700)
            chart.point_layer(
                category=["A", "A"] if series_keys else reverse, value=[3., 4.],
                series=reverse if series_keys else None,
            )
            layer = chart.read_element(chart.element_ref(0))
            role = R.SERIES if series_keys else R.CATEGORY
            assert list(layer.values(role)) == list(reverse)
            path = tmp_path / f"raw-points-{constructor.__name__}-{series_keys}"
            chart.svg(path, preserve_text=True)
            svg = path.with_suffix(".svg").read_text()
            assert "__lichtung_python_key_" not in svg
            assert svg.count("<circle") == 2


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
        .annotations(True)
        .cell_value_format(format)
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
    # Only the cell formatter belongs to the primary, even though the plot
    # also uses this holder for its color legend.
    primary = lp.elements.LayerSlot.PRIMARY
    assert _holder_ids(plot.read_element(plot.element_ref(primary))) == [holder]
    left = canvas.element_ref(primary, panel=lp.layout.PanelPath.root().panel(0, 0))
    snapshot = canvas.read_element(left)
    assert _holder_ids(snapshot) == [holder]
    direct = lp.Canvas.grid(1, 1).panel(0, 0, snapshot)
    assert _holder_ids(direct._owner) == [holder]
    assert _holder_ids(direct.read_element(direct.element_ref())) == [holder]
    del snapshot, direct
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

    # Visibility keeps the format and its callback alive for later reuse.
    plot.annotations(False)
    assert _holder_ids(plot._owner) == [fresh_holder, holder]
    plot.svg(tmp_path / "hidden-values-keeps-color", preserve_text=True)
    assert reached and {role for role, _ in reached} == {"continuous_color"}
    reached.clear()
    retained = plot.get_numeric_format(target="cell_value")
    assert retained is not None and _holder_ids(retained) == [holder]
    plot.numeric_format(None, target="cell_value")
    assert _holder_ids(plot._owner) == [fresh_holder]
    assert plot.get_numeric_format(target="cell_value") is None
    del retained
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
