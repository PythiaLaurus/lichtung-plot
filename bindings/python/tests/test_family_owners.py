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


def test_reference_guides_resolve_independent_theme_fields_and_exact_window(tmp_path):
    import xml.etree.ElementTree as ET
    base = lp.Theme.publication()
    reference = lp.theme.StrokeTheme(color=lp.Color(35, 61, 87, alpha=0.3), width=2.25, pattern="medium_dash")
    theme = base.copy_with(marks=base.marks.copy_with(
        strokes=base.marks.strokes.copy_with(
            references=base.marks.strokes.references.copy_with(estimate_reference=reference)
        )
    ))
    plot = lp.scatter(x=[0.5, 1.5], y=[0.5, 1.5]).x_limits(0., 2.).y_limits(0., 2.).legend("hidden").size(800, 600).theme(theme)
    plot.guide_horizontal(1.).guide_vertical(0.5, width=3.).guide_segment(
        -sys.float_info.max, -sys.float_info.max, sys.float_info.max, sys.float_info.max,
        color=lp.Color(19, 73, 121), pattern="solid",
    )
    path = tmp_path / "guides"
    plot.svg(path, preserve_text=True)
    svg = path.with_suffix(".svg").read_text()
    root = ET.fromstring(svg)
    ns = "{http://www.w3.org/2000/svg}"
    references = [line for line in root.iter(ns + "polyline") if line.get("stroke") == "#233D57"]
    assert len(references) == 2
    assert {float(line.get("stroke-width")) for line in references} == {2.25, 3.}
    assert all(float(line.get("stroke-opacity")) == 0.3 for line in references)
    assert {line.get("stroke-dasharray") for line in references} == {"4 3"}
    diagonal = next(line for line in root.iter(ns + "polyline") if line.get("stroke") == "#134979")
    panel = next(node for node in root.findall(ns + "rect") if node.get("x") is not None)
    x, y, w, h = (float(panel.get(key)) for key in ("x", "y", "width", "height"))
    points = [tuple(map(float, pair.split(","))) for pair in diagonal.get("points").split()]
    assert points == [(x, y + h), (x + w, y)]
    plot.guide_horizontal(sys.float_info.max).guide_vertical(-sys.float_info.max)
    plot.svg(path, preserve_text=True)
    assert path.with_suffix(".svg").read_text() == svg
    with pytest.raises(lp.DataError, match="finite"):
        plot.copy().guide_horizontal(float("nan")).preflight()
    with pytest.raises(lp.RenderError, match="nonzero clipped segment collapses"):
        plot.copy().guide_segment(1., 1., 1. + 1e-8, 1.).preflight()
    with pytest.raises(lp.RenderError, match="nonzero clipped segment collapses"):
        plot.copy().guide_segment(-1., 1., 1e-8, 1.).preflight()
    with pytest.raises(lp.DataError):
        plot.guide_horizontal(1., width=0.)
    with pytest.raises(lp.DataError, match="numeric x"):
        lp.trajectory(x=["A", "B"], y=[1., 2.], group=["G", "G"]).guide_vertical(1.).preflight()

    forest = lp.forest(
        term=["A", "B"], estimate=[2., 20.], lower=[1., 10.], upper=[3., 30.], reference=1.,
    ).x_scale("log10").x_limits(1., 100.).size(800, 600).legend("hidden")
    with pytest.raises(lp.DataError, match="strictly positive"):
        forest.copy().guide_vertical(0.).preflight()
    forest.guide_vertical(10., color=lp.Color(87, 65, 43)).svg(path, preserve_text=True)
    root = ET.parse(path.with_suffix(".svg")).getroot()
    panel = next(node for node in root.findall(ns + "rect") if node.get("x") is not None)
    guide = next(node for node in root.iter(ns + "polyline") if node.get("stroke") == "#57412B")
    middle = float(panel.get("x")) + float(panel.get("width")) / 2.
    assert [float(pair.split(",")[0]) for pair in guide.get("points").split()] == [middle, middle]


def test_ordinary_bar_point_layers_use_effective_theme_and_exact_series_centers(tmp_path):
    import xml.etree.ElementTree as ET
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    base = lp.Theme.publication()
    theme = base.copy_with(marks=base.marks.copy_with(
        neutral_paints=base.marks.neutral_paints.copy_with(path=lp.style.OpaqueColor.hex("#113355")),
        points=base.marks.points.copy_with(
            supplemental=lp.theme.SupplementalPointTheme(radius=7, fill_alpha=0.33)
        ),
    ))
    ns = "{http://www.w3.org/2000/svg}"
    rows = {"key": ["A", "B"], "series": ["S2", "S1"], "value": [2.25, 3.25]}
    for horizontal, constructor in ((False, lp.bar), (True, lp.horizontal_bar)):
        for data in (None, pd.DataFrame(rows), pl.DataFrame(rows)):
            plot = constructor(
                category=["A", "A", "B", "B"], estimate=[1., 2., 3., 4.],
            ).series(["S1", "S2", "S1", "S2"]).legend("hidden")
            category, series, value = (
                (rows["key"], rows["series"], rows["value"]) if data is None else ("key", "series", "value")
            )
            plot.point_layer(data, category=category, series=series, value=value)
            plot.point_layer(
                category=["A"], series=["S1"], value=[1.25],
                color=lp.Color(61, 71, 81, alpha=0.), radius=3,
            )
            # Resolve absent paint at the actual Canvas parent, not at the layer setter.
            path = tmp_path / "bar-points"
            lp.Canvas.grid(1, 1).theme(theme).size(950, 700).panel(0, 0, plot).svg(path, preserve_text=True)
            root = ET.parse(path.with_suffix(".svg")).getroot()
            circles = list(root.iter(ns + "circle"))
            assert len(circles) == 3
            defaults = [node for node in circles if node.get("fill") == "#113355"]
            assert len(defaults) == 2
            assert all(float(node.get("r")) == 7. and float(node.get("fill-opacity")) == 0.33 for node in defaults)
            exact = next(node for node in circles if node.get("fill") == "#3D4751")
            assert float(exact.get("r")) == 3. and float(exact.get("fill-opacity")) == 0.
            category_axis = 1 if horizontal else 0
            centers = []
            for polygon in root.iter(ns + "polygon"):
                points = [tuple(map(float, pair.split(","))) for pair in polygon.get("points").split()]
                if len(points) == 4:
                    positions = [point[category_axis] for point in points]
                    centers.append((min(positions) + max(positions)) / 2.)
            assert len(centers) == 4
            point_centers = [float(node.get("cy" if horizontal else "cx")) for node in defaults]
            # The actual bars' slot centers follow source category/series order.
            assert point_centers == pytest.approx([centers[1], centers[2]], abs=1/1024)
            plot.legend("automatic").size(950, 700).theme(theme).svg(path, preserve_text=True)
            root = ET.parse(path.with_suffix(".svg")).getroot()
            assert len(list(root.iter(ns + "circle"))) == 3
            texts = ["".join(node.itertext()).replace(" ", "") for node in root.iter(ns + "text")]
            assert texts.count("S1") == texts.count("S2") == 1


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


def test_numeric_targets_clear_and_preserve_independent_estimate_labels():
    plot = lp.coefficient(term=["a", "b"], estimate=[4., 12.]).size(850, 540)
    baseline = plot.render().encode("svg", preserve_text=True)
    format = lp.NumericFormat(prefix="estimate:")
    assert plot.numeric_format(format, target="estimate_label") is plot
    assert plot.get_numeric_format(target="estimate_label").prefix == "estimate:"
    assert plot.render().encode("svg", preserve_text=True) == baseline
    with pytest.raises(ValueError):
        plot.numeric_format(None, target="unknown")
    with pytest.raises(lp.DataError):
        plot.numeric_format(None, target="y_tick")
    with pytest.raises(TypeError):
        plot.numeric_format(target="estimate_label")
    plot.estimate_labels(True)
    assert b"estimate:4.00" in plot.render().encode("svg", preserve_text=True)
    plot.estimate_labels(False)
    assert plot.render().encode("svg", preserve_text=True) == baseline
    assert plot.get_numeric_format(target="estimate_label").prefix == "estimate:"
    plot.estimate_labels(True).estimate_label_format(None)
    assert plot.get_numeric_format(target="estimate_label") is None
    automatic = lp.coefficient(term=["a", "b"], estimate=[4., 12.]).size(850, 540).estimate_labels(True)
    assert plot.render().encode("svg", preserve_text=True) == automatic.render().encode("svg", preserve_text=True)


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
