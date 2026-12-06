"""Independent supplemental observations and caller-supplied display results."""

from collections import Counter
import gc
import weakref
import xml.etree.ElementTree as ET

import pytest

import lichtung_plot as lp

SVG = "{http://www.w3.org/2000/svg}"


def scene(path):
    return ET.parse(path.with_suffix(".svg")).getroot()


def text_values(root):
    return ["".join(node.itertext()) for node in root.iter(f"{SVG}text")]


def assert_automatic_height(owner, natural, width):
    # Width-only and bounded-width requests keep automatic height. These
    # inputs also exercise widths near a change in numeric tick selection.
    natural_width = int(natural.width)
    for sized in (owner.copy().width(natural_width), owner.copy().max_width(natural_width)):
        output = sized.render()
        assert (output.width, output.height) == (natural.width, natural.height)
    output = owner.copy().width(width).render()
    assert output.width == width and output.height > 0
    bounded = owner.copy().max_width(width).render()
    assert 0 < bounded.width <= width and bounded.height > 0
    explicit = owner.copy().size(1200, 1000).render()
    assert (explicit.width, explicit.height) == (1200, 1000)


def panel_marks(root, levels):
    # Actual panel surfaces, in the native first-observed row-major facet order.
    # No fixed coordinates or generated field/clip IDs enter the expectation.
    frames = sorted(
        (
            tuple(float(node.get(key)) for key in ("x", "y", "width", "height"))
            for node in root.findall(f"{SVG}rect")
            if all(node.get(key) is not None for key in ("x", "y", "width", "height"))
        ),
        key=lambda frame: (frame[1], frame[0]),
    )
    if len(frames) != len(levels):
        raise ValueError("expected one actual panel surface per supplied facet cell")
    result = {level: Counter() for level in levels}
    for node in root.iter(f"{SVG}text"):
        glyph = "".join(node.itertext())
        if glyph not in ("ns", "*", "**", "***", "****"):
            continue
        x, y = float(node.get("x")), float(node.get("y"))
        cell = next((
            level for level, (left, top, width, height) in zip(levels, frames)
            if left <= x <= left + width and top <= y <= top + height
        ), None)
        result.setdefault(cell, Counter())[glyph] += 1
    return result


def test_supplied_histogram_independent_components_and_raw_heights(tmp_path):
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    height = [0.25] * 3
    bins = {"lo": [0., 1., 3.], "hi": [1., 3., 4.], "h": height, "d": [9.] * 3}
    curve = {"x": [0., 1., 2., 3., 4.], "d": [0.1, 0.2, 0.4, 0.2, 0.1]}
    obs = {"reading": [3.5, 0.5], "base": [0., 0.02], "top": [0.05, 0.06]}
    base = lp.Theme.publication()
    theme = base.copy_with(marks=base.marks.copy_with(strokes=base.marks.strokes.copy_with(
        curves=base.marks.strokes.curves.copy_with(
            histogram_curve=lp.theme.StrokeTheme(color=lp.Color(19, 73, 121), width=1.0, pattern="solid"),
            histogram_rug=lp.theme.StrokeTheme(color=lp.Color(101, 17, 43), width=1.0, pattern="solid"),
        )
    )))
    for carrier in ("direct", "numpy", "pandas", "polars"):
        if carrier == "direct":
            main, kd, rd = None, None, None
            lo, hi, h = bins["lo"], bins["hi"], height
            x, d = curve["x"], curve["d"]
            rx, rb, rt = obs.values()
            height_name, rug_name = "density", "value"
        elif carrier == "numpy":
            main, kd, rd = (np.column_stack(list(table.values())) for table in (bins, curve, obs))
            lo, hi, h = map(lambda index: lp.col[index], range(3))
            x, d = lp.col[0], lp.col[1]
            rx, rb, rt = lo, hi, h
            height_name, rug_name = "Column 3", "Column 1"
        else:
            constructor = pd.DataFrame if carrier == "pandas" else pl.DataFrame
            main, kd, rd = (constructor(table) for table in (bins, curve, obs))
            lo, hi, h = "lo", "hi", "h"
            x, d = "x", "d"
            rx, rb, rt = "reading", "base", "top"
            height_name, rug_name = "h", "reading"
        for has_kde, has_rug in ((False, False), (True, False), (False, True), (True, True)):
            auxiliary = {}
            if has_kde:
                auxiliary.update(kde_data=kd, kde_x=x, kde_y=d)
            if has_rug:
                auxiliary.update(rug_data=rd, rug_x=rx, rug_baseline=rb, rug_top=rt)
            plot = lp.histogram(
                main, bin_lower=lo, bin_upper=hi, bin_height=h, bin_stat="density", **auxiliary,
            )
            geometry = plot.get_geometry()
            assert geometry is not None
            assert geometry.height_dimension == height_name
            assert geometry.value_dimension == (rug_name if has_rug else "value")
            raw = geometry.get_bins()
            assert raw.bin_stat == "density"
            assert tuple(raw.bin_height) == tuple(height)
            assert tuple(raw.bin_lower) == (0., 1., 3.)
            assert tuple(raw.bin_upper) == (1., 3., 4.)
            assert sum((b - a) * h for a, b, h in zip(raw.bin_lower, raw.bin_upper, raw.bin_height)) == 1.
            assert (geometry.get_kde() is not None) == has_kde
            assert (geometry.get_rug() is not None) == has_rug
            if has_kde:
                assert tuple(geometry.get_kde().get_precomputed()[0]) == tuple(curve["x"])
            if has_rug:
                assert tuple(geometry.get_rug().rug_x) == (3.5, 0.5)
            # Explicit windows give an independent measurement of the drawn bin areas.
            path = tmp_path / "supplied-histogram"
            plot.theme(theme).size(800, 600).legend("hidden").x_limits(0., 4.).y_limits(0., 1.).svg(path, preserve_text=True)
            root = scene(path)
            panel = next(node for node in root.findall(SVG + "rect") if node.get("x") is not None)
            width, height_px = float(panel.get("width")), float(panel.get("height"))
            polygons = list(root.iter(SVG + "polygon"))
            assert len(polygons) == 3
            extents = []
            for polygon in polygons:
                pts = [tuple(map(float, pair.split(","))) for pair in polygon.get("points").split()]
                xs, ys = zip(*pts)
                extents.append(((max(xs) - min(xs)) / width * 4, (max(ys) - min(ys)) / height_px))
            assert [w for w, _ in extents] == pytest.approx([1., 2., 1.], abs=1e-5)
            assert [h for _, h in extents] == pytest.approx(height, abs=1e-5)
            strokes = Counter(node.get("stroke") for node in root.iter(SVG + "polyline"))
            assert strokes["#134979"] == int(has_kde)
            assert strokes["#65112B"] == (2 if has_rug else 0)


def test_supplied_histogram_errors_axis_names_and_snapshots(tmp_path):
    pd = pytest.importorskip("pandas")
    bins = pd.DataFrame({"lo": [0., 1., 3.], "hi": [1., 3., 4.], "h": [0.25] * 3, "d": [9.] * 3})
    curve = pd.DataFrame({"x": [0., 1., 2., 3., 4.]})
    args = {"bin_lower": "lo", "bin_upper": "hi", "bin_height": "h", "bin_stat": "density"}
    with pytest.raises(KeyError):
        lp.histogram(bins, **args, kde_data=curve, kde_x="x", kde_y="d")
    with pytest.raises(TypeError):
        lp.histogram(bins, **args, kde_x="lo", kde_y="d")
    with pytest.raises(TypeError, match="kde_y"):
        lp.histogram(bins, **args, kde_x=[0., 1.])
    with pytest.raises(TypeError, match="bin_stat"):
        lp.histogram(bin_lower=[0.], bin_upper=[1.], bin_height=[1.])
    with pytest.raises(TypeError):
        lp.histogram(samples=[0., 1.], **args)
    with pytest.raises(lp.DataError):
        lp.histogram(bins, **args, rug_x=[1., 2.], rug_baseline=[0.], rug_top=[0.1, 0.2])

    curve["d"] = [0.1, 0.2, 0.4, 0.2, 0.1]
    plot = lp.histogram(
        bins, **args, kde_data=curve, kde_x="x", kde_y="d",
        height_dimension="scientific_height", value_label="Displayed X", density_label="Displayed Y",
    )
    captured = plot.get_geometry()
    assert captured.height_dimension == "scientific_height"
    assert captured.value_dimension == "value"
    assert plot.copy().get_geometry() == captured
    curve_ref = weakref.ref(curve)
    bins["h"] = [999.] * 3
    curve["x"] = [10.] * 5
    del curve
    gc.collect()
    assert curve_ref() is None
    assert tuple(captured.get_bins().bin_height) == (0.25,) * 3
    assert tuple(captured.get_kde().get_precomputed()[0]) == (0., 1., 2., 3., 4.)
    path = tmp_path / "supplied-names"
    output = plot.svg(path, preserve_text=True)
    texts = text_values(scene(path))
    assert "Displayed X" in texts and "Displayed Y" in texts
    assert_automatic_height(plot, output, 693)
    with pytest.raises(lp.DataError, match="declared statistic"):
        plot.copy().stat("count").preflight()
    with pytest.raises(lp.DataError, match="density bin heights"):
        lp.histogram(
            bin_lower=[0., 1.], bin_upper=[1., 2.], bin_height=[2., 5.], bin_stat="count",
            kde_x=[0., 2.], kde_y=[0.5, 0.5],
        ).preflight()
    supplied = lp.histogram(
        bin_lower=[0., 1.], bin_upper=[1., 2.], bin_height=[2., 5.], bin_stat="count",
    )
    assert tuple(supplied.get_geometry().get_bins().bin_height) == (2., 5.)
    supplied.preflight()
    samples = lp.histogram(samples=[0., 0.5, 1.5, 2.]).bins(count=2).stat("density")
    assert samples.get_geometry() is None
    samples.composite_precomputed_kde(x=[0., 1., 2.], y=[0.25, 0.5, 0.25]).preflight()


def test_attached_results_keep_independent_count_and_native_pvalue_timing(tmp_path):
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    plot = lp.coefficient(
        term=["A", "B", "C"], estimate=[1.0, 2.0, 3.0],
    ).legend("hidden")
    supplied = pd.DataFrame({"term": ["A", "B"]})
    supplied_ref = weakref.ref(supplied)
    plot.significance_attached(
        supplied, target="term", marks=np.array([0.049, 0.05]),
    ).significance_attached(target_value="C", mark="**")
    supplied["term"] = ["unknown", "unknown"]
    del supplied
    gc.collect()
    assert supplied_ref() is None
    plot.svg(tmp_path / "attached-results", preserve_text=True)
    glyphs = Counter(text_values(scene(tmp_path / "attached-results")))
    assert {glyph: glyphs[glyph] for glyph in ("*", "ns", "**")} == {"*": 1, "ns": 1, "**": 1}
    with pytest.raises(lp.DataError):
        plot.significance_attached(target=["A"], marks=[0.01, 0.2])
    with pytest.raises(lp.DataError, match="duplicate map key"):
        plot.significance_attached(
            target=["A"], marks=["hit"], mapping=[("hit", "*"), ("hit", "**")],
        )
    invalid = plot.copy().significance_attached(target_value="A", mark=1.2)
    with pytest.raises(lp.DataError, match="p-value"):
        invalid.svg(tmp_path / "invalid-display-p")


def test_grid_results_use_vector_cells_and_literal_grid_scalar_without_manual_broadcast(tmp_path):
    pd = pytest.importorskip("pandas")
    rows = [
        {"phase": phase, "site": site, "group": category, "estimate": value}
        for phase in ("Before", "After")
        for site in ("One", "Two")
        for category, value in (("A", 2.0), ("B", 3.0))
    ]
    plot = (
        lp.bar(pd.DataFrame(rows), category="group", estimate="estimate")
        .facet_grid("phase", "site").labels(lp.formatting.Labels(mode="raw")).legend("hidden")
        .size(1500, 1100)
    )
    results = pd.DataFrame({
        "r": ["Before", "Before", "After", "After"],
        "c": ["One", "Two", "One", "Two"], "p": [0.03, 0.04, 0.07, 0.1],
    })
    plot.significance_attached(
        results, target_value="B", marks="p", split_row="r", split_column="c",
    ).significance_attached(
        target_value="A", mark="****", facet=("Before", "One"),
    )
    plot.svg(tmp_path / "grid-results", preserve_text=True)
    assert panel_marks(scene(tmp_path / "grid-results"), [
        ("Before", "One"), ("Before", "Two"), ("After", "One"), ("After", "Two"),
    ]) == {
        ("Before", "One"): {"*": 1, "****": 1}, ("Before", "Two"): {"*": 1},
        ("After", "One"): {"ns": 1}, ("After", "Two"): {"ns": 1},
    }


def test_result_scope_and_independent_lookup_use_raw_facet_keys(tmp_path):
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({
        "category": ["A", "B", "C"] * 2,
        "estimate": [1., 2., 3., 1., 2., 3.],
        "site": ["all"] * 3 + ["Other"] * 3,
        "p": [0.049] * 3 + [0.05] * 3,
    })
    plot = lp.bar(frame, category="category", estimate="estimate").facet_column("site")
    plot.legend("hidden").size(1500, 1000)
    main = plot.copy().significance_attached(target="category", marks="p", split="site")
    main.svg(tmp_path / "main-results", preserve_text=True)
    assert panel_marks(scene(tmp_path / "main-results"), ["all", "Other"]) == {
        "all": {"*": 3}, "Other": {"ns": 3},
    }

    supplied = pd.DataFrame({"end": ["B", "B"], "where": ["all", "Other"], "p": [0.03, 0.1]})
    plot.significance_pairwise(supplied, left_value="A", right="end", marks="p", split="where")
    plot.significance_pairwise(left_value="A", right_value="C", mark="**", facet="all")
    supplied["where"] = ["unknown", "unknown"]
    supplied["p"] = [0.00001, 0.00001]
    plot.svg(tmp_path / "pairwise-results", preserve_text=True)
    expected = {"all": {"*": 1, "**": 1}, "Other": {"ns": 1}}
    assert panel_marks(scene(tmp_path / "pairwise-results"), ["all", "Other"]) == expected

    # An explicit None or independent table cannot borrow another input's columns.
    with pytest.raises((TypeError, lp.DataError, KeyError)):
        plot.significance_pairwise(data=None, left_value="A", right_value="B", marks="p", split="site")
    with pytest.raises((TypeError, lp.DataError, KeyError)):
        plot.significance_pairwise(data=supplied, left_value="A", right_value="B", mark="*", split="site")
    for scope in (
        {"facet": "all", "split": ["all"]},
        {"split_row": ["all"]},
        {"split": ["all"], "split_row": ["all"], "split_column": ["Other"]},
        {"facet": None},
    ):
        with pytest.raises(TypeError):
            plot.significance_pairwise(left_value="B", right_value="C", mark="*", **scope)
    with pytest.raises(lp.DataError):
        plot.significance_pairwise(left_value="B", right_value="C", marks=[0.03, 0.04], split=["all"])
    plot.svg(tmp_path / "failed-results", preserve_text=True)
    assert panel_marks(scene(tmp_path / "failed-results"), ["all", "Other"]) == expected

    plot.significance_pairwise(
        data=None, left_value="B", right_value="C", marks=["hit"],
        mapping={"hit": "***"}, split=["Other"],
    )
    plot.svg(tmp_path / "direct-results", preserve_text=True)
    assert panel_marks(scene(tmp_path / "direct-results"), ["all", "Other"]) == {
        "all": {"*": 1, "**": 1}, "Other": {"ns": 1, "***": 1},
    }
    assert not hasattr(plot, "significance_pairwise_in_facet")
    assert not hasattr(plot, "significance_attached_from_data")

def test_original_significance_declarations_keep_result_sources_and_mapping(tmp_path):
    from lichtung_plot.data import DataRole
    from lichtung_plot.elements import LayerSlot, SignificanceTarget
    from lichtung_plot.layout import FacetCell

    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    for constructor in (pd.DataFrame, pl.DataFrame):
        main = constructor({"category": ["A", "B"], "estimate": [2., 3.],
                            "panel": ["one", "two"], "p": [0.04, 0.1]})
        plot = lp.bar(main, category="category", estimate="estimate").facet_column("panel")
        assert plot.get_significance() is None
        plot.significance_attached(target="category", marks="p", split="panel")
        original = plot.get_significance()
        assert [annotation.mark for annotation in original] == [0.04, 0.1]
        assert [annotation.binding_row for annotation in original] == [0, 1]
        binding = original[0].binding
        target = binding.get_attached()
        assert list(target.get_column()) == ["A", "B"]
        assert list(binding.marks.get_p_values()) == [0.04, 0.1]
        split = original[0].get_significance_split()
        assert list(split.get_wrap()) == ["one", "two"]
        source = target.sources[0].reference
        assert binding.marks.sources[0].reference == source
        assert split.sources[0].reference == source
        assert source.same_source(plot.data(DataRole.CATEGORY).info.source)
        assert source != plot.data(DataRole.CATEGORY).info.source
        assert target.sources[0].selected_keys == ("category",)
        assert split.sources[0].selected_keys == ("panel",)
        assert original[1].facet_cell.get_single() == "two"

        supplied = constructor({"target": ["A", "B"], "grade": ["pass", "fail"], "where": ["one", "two"]})
        supplied_ref = weakref.ref(supplied)
        mapping = [("unused", "****"), ("pass", "*"), ("fail", 0.15)]
        plot.significance_attached(supplied, target="target", marks="grade", mapping=mapping, split="where")
        saved = plot.get_significance()
        assert len(saved) == 4
        new = saved[2].binding
        marks, authored = new.marks.get_categories()
        assert list(marks) == ["pass", "fail"]
        assert marks.name == "grade"
        assert authored == tuple(mapping)
        assert saved[2].mark == "*" and saved[3].mark == 0.15
        assert new.marks.sources[0].reference == new.get_attached().sources[0].reference
        assert not new.marks.sources[0].reference.same_source(source)
        assert new.marks.sources[0].selector.key == "grade"
        assert saved[2].get_significance_split().sources[0].selected_keys == ("where",)
        assert plot.read_element(plot.element_ref(LayerSlot.PRIMARY)).get_significance()[3].mark == 0.15
        with pytest.raises(lp.DataError, match="unmapped key"):
            plot.significance_attached(supplied, target="target", marks="grade", mapping=[("pass", "*")], split="where")
        assert len(plot.get_significance()) == 4
        del supplied
        gc.collect()
        assert supplied_ref() is None
        assert list(saved[2].binding.marks.get_categories()[0]) == ["pass", "fail"]
        assert DataRole.P_VALUES not in {info.role for info in plot.data_roles()}

    # Generated facet keys keep their actual identity, including a complete tuple.
    a, b = 2**80 + 1, ("sample", 2)
    values = pd.DataFrame({"category": ["A", "B"], a: [1., 2.], b: [3., 4.]})
    plot = lp.boxplot(values, category="category", value=lp.cols[a, b]).facet_column(lp.data.Wide.columns())
    plot.significance_pairwise(left_value="A", right_value="B", mark="*", facet=FacetCell.single(b))
    assert plot.get_significance()[0].facet_cell.get_single() == b
    assert plot.get_significance()[0].get_significance_split() is None
    plot.svg(tmp_path / "raw-facet.svg", preserve_text=True)
    assert panel_marks(scene(tmp_path / "raw-facet"), [a, b]) == {a: Counter(), b: Counter({"*": 1})}

    comparison = lp.boxplot(values, value=lp.cols[a, b], by_column_name=True).size(900, 550)
    comparison.significance_pairwise(left_value=a, right_value=SignificanceTarget.category(b), mark="**")
    left, right = comparison.get_significance()[0].endpoints()
    assert left.get_category() == a and right.get_category() == b
    comparison.preflight()
    results = pd.DataFrame({"end": [b], "panel": [b]})
    second = lp.boxplot(values, category="category", value=lp.cols[a, b]).facet_column(lp.data.Wide.columns())
    second.significance_pairwise(results, left_value="A", right=["B"], mark="*", split="panel")
    saved = second.get_significance()[0]
    assert saved.facet_cell.get_single() == b
    assert list(saved.get_significance_split().get_wrap()) == [b]
    second.preflight()


def test_scientific_results_and_callbacks_use_original_facet_cells():
    import pandas as pd
    from lichtung_plot.data import DataRole as R, Wide
    from lichtung_plot.elements import LayerSlot
    from lichtung_plot.layout import FacetCell, PanelPath

    a, b = 2**80 + 1, ("sample", 2)
    table = pd.DataFrame({"category": ["A", "B"], a: [1., 2.], b: [3., 4.]})
    plot = lp.boxplot(table, category="category", value=lp.cols[a, b]).facet_column(Wide.columns())
    seen = set()

    def format_ticks(context):
        facet = context.owner.facet_cell
        if facet is not None:
            seen.add(facet.single_level)
        return context.format_builtin()

    plot.y_tick_format(lp.NumericFormat.set_function(format_ticks))
    run = plot.render_with_results()
    entries = run.results
    assert [entry.panel for entry in entries] == [PanelPath.root().facet(FacetCell.single(key)) for key in (a, b)]
    from lichtung_plot.layout import LayoutRole, RectRef
    report = run.output.layout_report()
    children = report.nodes[0].children[0].children
    for entry in entries:
        panel = next(node for node in children if node.owner == entry.panel)
        assert report.rect(RectRef.plot_area(entry.panel)).width > 0.
        strip = next(node for node in panel.children if node.role == LayoutRole.FACET_STRIP)
        assert strip.rect_ref is not None
        assert report.rect(strip.rect_ref) == strip.allocated
    assert seen == {a, b}
    for entry, key, expected in zip(entries, (a, b), ([1., 2.], [3., 4.])):
        independent = plot.stat_result(panel=entry.panel)
        assert list(independent.median) == list(entry.value.median) == expected
        assert entry.layers == (plot.element_ref(LayerSlot.PRIMARY, panel=entry.panel),)
        members = independent.members(0, domain=independent.domains()[0].reference)
        assert {relation.field_key for relation in members.entries} == {key}

    # Crossed, sparse panels use complete original keys on both axes, and
    # independently present row/column levels do not create an empty owner.
    wide = lp.line(table.assign(x=[0., 1.]), x="x", y=lp.cols[a, b])
    rows = wide.data(R.GROUP).value
    crossed = lp.boxplot(category=["A", "A", "B", "B"], value=[1., 3., 2., 4.]).source_rows([11, 21, 31, 41])
    crossed.facet_grid(rows, ["left", "right", "left", "right"]).size(1200, 900)
    paths = [PanelPath.root().facet(FacetCell.grid(a, "left")), PanelPath.root().facet(FacetCell.grid(b, "right"))]
    entries = crossed.render_with_results().results
    assert [entry.panel for entry in entries] == paths
    for entry, expected in zip(entries, ([1., 2.], [3., 4.])):
        assert list(crossed.stat_result(panel=entry.panel).median) == list(entry.value.median) == expected
    with pytest.raises(lp.DataError, match="no actual panel"):
        crossed.element_ref(LayerSlot.PRIMARY, panel=PanelPath.root().facet(FacetCell.grid(a, "right")))

def test_histogram_same_preparation_results_and_supply(tmp_path):
    from lichtung_plot.stats import BinField

    plot = (lp.histogram(samples=[0., .5, 3.]).bins(count=3).stat("density")
            .composite("kde_and_rug").source_rows([80, 40, 91]))
    standalone = plot.copy().theme(lp.Theme.publication().with_font_family(
        "Unavailable Scientific Result Test Family")).stat_result()
    assert isinstance(standalone, lp.plots.HistogramResult)
    assert list(standalone.bins.values(BinField.COUNT)) == [2, 0, 1]
    assert standalone.denominator == 3
    assert standalone.kde_bandwidth > 0
    assert [d.shape for d in standalone.domains()] == [(3,), (128,), (3,)]
    count_members = standalone.bins.members(BinField.COUNT)
    assert [m.row_id for m in count_members[0].entries[0].members] == [80, 40]
    assert count_members[1].entries == ()
    assert [m.row_id for m in standalone.members(0, domain=standalone.domains()[1].reference).entries[0].members] == [80, 40, 91]
    assert standalone.members(1, domain=standalone.domains()[2].reference).entries[0].members[0].row_id == 40

    run = plot.render_with_results()
    assert isinstance(run, lp.stats.RenderWithResults)
    entry, = run.results
    assert entry.panel == lp.layout.PanelPath.root()
    assert entry.layers == (plot.element_ref(lp.elements.LayerSlot.PRIMARY),)
    assert entry.group is None
    result = entry.value
    with pytest.raises(lp.DataError):
        result.members(0, domain=standalone.domains()[0].reference)
    with pytest.raises(TypeError):
        result.bins.values("count")
    assert list(result.bins.values(BinField.DENSITY)) == list(result.geometry.get_bins().bin_height)
    plot.svg(tmp_path / "plain", preserve_text=True)
    run.output.svg(tmp_path / "same", preserve_text=True)
    assert (tmp_path / "plain.svg").read_bytes() == (tmp_path / "same.svg").read_bytes()
    plot.bins(count=1)
    assert list(result.bins.values(BinField.COUNT)) == [2, 0, 1]
    del plot
    replay = lp.histogram(geometry=result.geometry).stat_result()
    assert replay.denominator is None
    assert replay.kde_bandwidth is None
    assert list(replay.geometry.get_bins().bin_height) == list(result.geometry.get_bins().bin_height)
    with pytest.raises(KeyError) as absent:
        replay.bins.values(BinField.COUNT)
    assert absent.value.diagnostic.kind == lp.errors.DiagnosticKind.UNKNOWN_KEY
    assert replay.bins.members(BinField.DENSITY)[0].entries
    assert all(m.row_id is None for e in replay.bins.members(BinField.DENSITY)[0].entries for m in e.members)


def test_histogram_native_science_cancellation_and_panel_identity():
    import pandas as pd
    from lichtung_plot.stats import BinField

    table = pd.DataFrame({"value": [1., 11., 2., 12.], "panel": ["a", "b", "a", "b"]})
    plot = lp.histogram(table, samples="value").bins(count=1).source_rows([10, 20, 30, 40])
    canvas = lp.Canvas.grid(1, 2).panel(0, 1, plot)
    canvas.name_panel(0, 1, "histogram")
    combined = canvas.render_with_results()
    canvas_entry, = combined.results
    assert canvas_entry.panel == lp.layout.PanelPath.root().panel(0, 1)
    assert canvas_entry.layers == (canvas.element_ref(lp.elements.LayerSlot.PRIMARY, panel=canvas_entry.panel),)
    assert canvas_entry.layers == (canvas.element_ref(
        lp.elements.LayerSlot.PRIMARY, panel=lp.layout.PanelPath.root().panel("histogram")
    ),)
    assert_automatic_height(canvas, combined.output, 744)
    plot.facet_column("panel")
    panel = lp.layout.PanelPath.root().facet(lp.layout.FacetCell.single("b"))
    standalone = plot.stat_result(panel=panel)
    entries = plot.render_with_results().results
    assert [e.panel for e in entries] == [
        lp.layout.PanelPath.root().facet(lp.layout.FacetCell.single("a")), panel]
    for result in (standalone, entries[1].value):
        members = result.bins.members(BinField.COUNT)[0]
        assert [m.address.value for m in members.entries[0].members] == [1, 3]
        assert [m.row_id for m in members.entries[0].members] == [20, 40]
    with pytest.raises(lp.DataError):
        plot.stat_result()
    token = lp.operation.CancelToken()
    token.cancel()
    with pytest.raises(lp.errors.CancelledError):
        plot.stat_result(panel=panel, cancel=token)
    assert list(plot.stat_result(panel=panel).bins.values(BinField.COUNT)) == [2]


def test_histogram_produced_geometry_uses_the_supply_admission():
    values = [1e16 + i for i in (0, 2, 4, 6, 8)]
    plot = lp.histogram(samples=values).bins(count=2).stat("density").composite("kde_and_rug")
    geometry = plot.stat_result().geometry
    x, y = geometry.get_kde().get_precomputed()
    assert list(x) == values
    assert all(value > 0. for value in y)
    replay = lp.histogram(geometry=geometry).stat_result()
    assert tuple(replay.geometry.get_kde().get_precomputed()[0]) == tuple(x)
    assert tuple(replay.geometry.get_kde().get_precomputed()[1]) == tuple(y)

    grid = [i / 2048. for i in range(2049)]
    sample = lp.histogram(samples=[0., .5, 1.]).bins(count=1).stat("density")
    with pytest.raises(lp.DataError, match="2048 point limit"):
        sample.composite_precomputed_kde(x=grid, y=[1.] * len(grid)).stat_result()
    with pytest.raises(lp.DataError, match="2048 point limit"):
        lp.histogram(bin_lower=[0.], bin_upper=[1.], bin_height=[1.],
                     bin_stat="density", kde_x=grid, kde_y=[1.] * len(grid)).stat_result()

    theme = lp.Theme.publication()
    zero_rug = theme.copy_with(marks=theme.marks.copy_with(
        extents=theme.marks.extents.copy_with(sampled_rug_height=lp.layout.RelativeSpacing(0.))))
    no_rug = lp.histogram(samples=[0., .5, 1.]).stat("density").composite("kde_and_rug").theme(zero_rug)
    geometry = no_rug.stat_result().geometry
    assert geometry.get_rug() is None
    assert lp.histogram(geometry=geometry).stat_result().geometry.get_rug() is None


def test_scientific_components_retain_actual_direct_supply_and_axis_types():
    import pandas as pd
    from lichtung_plot.data import AxisValueType

    bins = pd.DataFrame({"left": [0., 1.], "right": [1., 2.], "height": [.5, .5]})
    supplied = lp.histogram(bins, bin_lower="left", bin_upper="right", bin_height="height",
                            bin_stat="density").stat_result()
    components = {component.path[0].value: component for component in supplied.bins.domains()[0].components}
    for field, key in (("lower", "left"), ("upper", "right"), ("density", "height")):
        source, = components[field].sources
        assert source.selected_keys == (key,)
        assert components[field].name == key
    assert components["center"].sources == ()
    assert components["width"].sources == ()
    sampled = lp.histogram(samples=[0., 1., 2.]).bins(count=2).stat_result()
    assert all(not component.sources for component in sampled.bins.domains()[0].components)

    box = lp.boxplot(category=["A", "A", "B", "B"], value=[1., 2., 3., 4.]).stat_result()
    component = box.domains()[0].components[0]
    assert component.axis_type is AxisValueType.CATEGORY
    assert len(component.sources) == 1

def test_density_and_probability_results_keep_actual_groups_and_sorted_rows(tmp_path):
    from lichtung_plot.stats import DensityField, FitField, Kernel
    import numpy as np

    plot = lp.density(value=[1., 3., 2., 4., 10., 12.], group=["b", "a", "b", "a", "b", "a"])
    plot.source_rows([21, 22, 23, 24, 25, 26])
    with pytest.raises(lp.DataError):
        plot.stat_result()
    with pytest.raises(KeyError) as missing:
        plot.stat_result(group=lp.data.GroupKey.single("not a group"))
    assert missing.value.diagnostic.kind is lp.errors.DiagnosticKind.UNKNOWN_KEY
    assert missing.value.diagnostic.details.key == ("not a group",)
    assert missing.value.diagnostic.context.operation is lp.errors.OperationPhase.PREPARE
    run = plot.render_with_results()
    assert [e.group.keys for e in run.results] == [("b",), ("a",)]
    for entry, ids in zip(run.results, ([21, 23, 25], [22, 24, 26])):
        result = entry.value
        assert isinstance(result, lp.plots.DensityResult)
        assert result.kernel == Kernel.GAUSSIAN
        assert result.denominator == 3 and result.bandwidth > 0.
        assert result.domains()[0].reference.group_key == entry.group
        x = result.fields.values(DensityField.X)
        y = result.fields.values(DensityField.DENSITY)
        assert result.support == (x[0], x[-1])
        assert list(result.fields.values(DensityField.GROUP)) == [entry.group.keys[0]] * len(x)
        assert [m.row_id for m in result.members(0).entries[0].members] == ids
        assert [m.row_id for m in result.members(len(x) - 1).entries[0].members] == ids
        standalone = plot.stat_result(group=entry.group)
        assert list(standalone.fields.values(DensityField.DENSITY)) == list(y)
        with pytest.raises(KeyError):
            result.fields.values(FitField.X)
        # Native result columns are directly usable as ordinary numeric inputs.
        lp.line(x=x, y=y).svg(tmp_path / f"given-{ids[0]}")
    qq = lp.qq(value=[3., 1., 3., 2.]).source_rows([11, 12, 13, 14])
    result = qq.stat_result()
    assert isinstance(result, lp.plots.ProbabilityPlotResult)
    assert list(result.plotting_positions) == [.125, .375, .625, .875]
    assert list(result.observed) == [1., 2., 3., 3.]
    assert [result.members(i).entries[0].members[0].row_id for i in range(4)] == [12, 14, 11, 13]
    observed = np.array(list(result.observed))
    assert result.reference_line is not None
    same = qq.render_with_results().results[0].value
    np.testing.assert_array_equal(list(same.observed), observed)
    assert same.reference_line == result.reference_line
    assert qq.reference_line("hidden").stat_result().reference_line is None


def test_fit_result_uses_actual_prediction_and_original_observation_domains(tmp_path):
    from lichtung_plot.stats import FitField

    plot = lp.regression(x=[0., 1., 2., 3., 4.],
                         y=[1., None, 5., float("nan"), 10.]).source_rows([10, 50, 30, 70, 60])
    result = plot.stat_result()
    assert isinstance(result, lp.stats.FitResult)
    assert result.get_model().name == "ols"
    group, = result.groups()
    assert group.group_key is None and group.layer_slot == lp.elements.LayerSlot.PRIMARY
    obs = group.observations
    assert obs.original_slots == (0, 1, 2, 3, 4)
    assert obs.source_rows == (10, 50, 30, 70, 60)
    assert list(obs.used) == [True, False, True, False, True]
    assert obs.original_y[1] is None
    assert obs.original_y[3] != obs.original_y[3]
    assert obs.fitted[1] is None and obs.residual[3] is None
    assert [obs.fitted[i] for i in (0, 2, 4)] == pytest.approx([5/6, 16/3, 59/6])
    assert [obs.residual[i] for i in (0, 2, 4)] == pytest.approx([1/6, -1/3, 1/6])
    assert group.diagnostics.rank == 2 and group.diagnostics.df == 1
    assert group.diagnostics.r_squared == pytest.approx(243/244)
    assert group.diagnostics.get_leverage()[1] is None
    coefficients = group.parameters.get_coefficients()
    assert coefficients.keys == ("intercept", "slope")
    assert list(coefficients.values) == pytest.approx([5/6, 2.25])
    pred = group.predictions
    assert len(pred.x) == 40
    assert pred.bounds is not None
    assert list(result.stat_fields().values(FitField.FITTED)) == list(pred.fitted)
    assert list(result.stat_fields().values(FitField.LOWER)) == list(pred.bounds.lower)
    assert result.domains()[0].shape == (5,)
    assert result.domains()[1].shape == (40,)
    assert result.domains()[2].shape == (2,)
    assert result.domains()[0].source_rows == obs.source_rows
    used_members = pred.members[0]
    assert all([m.row_id for m in entry.members] == [10, 30, 60] for entry in used_members.entries)
    rel = result.members(lp.data.MemberAddress.row_id(50), domain=result.domains()[0].reference)
    assert {m.row_id for entry in rel.entries for m in entry.members} == {50}
    same = plot.render_with_results()
    actual = same.results[0].value
    assert list(actual.groups()[0].predictions.fitted) == list(pred.fitted)
    assert_automatic_height(plot, same.output, 687)
    plot.svg(tmp_path / "plain-fit", preserve_text=True)
    same.output.svg(tmp_path / "same-fit", preserve_text=True)
    assert (tmp_path / "plain-fit.svg").read_bytes() == (tmp_path / "same-fit.svg").read_bytes()
    lp.line(x=pred.x.value, y=pred.fitted).band(lower=pred.bounds.lower, upper=pred.bounds.upper).preflight()
    hidden = plot.band("hidden").stat_result()
    assert hidden.groups()[0].predictions.bounds is None
    assert list(hidden.stat_fields().values(FitField.X)) == [0., 4.]
    with pytest.raises(KeyError):
        hidden.stat_fields().values(FitField.LOWER)


def test_supplied_native_result_columns_preserve_complete_group_keys_and_source():
    import pandas as pd
    from lichtung_plot.stats import DensityField

    a, b = 2**80 + 1, ("sample", 2)
    table = pd.DataFrame({"x": [0., 1., 2.], a: [1., 2., 4.], b: [6., 8., 9.]})
    line = lp.line(table, x="x", y=lp.cols[a, b])
    original = line.data(lp.data.DataRole.Y)
    groups = line.data(lp.data.DataRole.GROUP).value
    plot = lp.density(value=original.value, group=groups)
    assert plot.data(lp.data.DataRole.VALUE).info.source == original.info.source
    entries = plot.render_with_results().results
    assert [entry.group.keys for entry in entries] == [(a,), (b,)]
    for entry, key in zip(entries, (a, b)):
        result = entry.value
        keys = result.fields.values(DensityField.GROUP)
        assert isinstance(keys, lp.data.RawKeyValues)
        assert list(keys) == [key] * len(keys)
        relation, = result.members(0).entries
        assert relation.field_key == key
        assert [member.address.value for member in relation.members] == [0, 1, 2]
        assert list(plot.stat_result(group=lp.data.GroupKey.single(key)).fields.values(DensityField.GROUP)) == list(keys)

def test_bar_summary_results_use_actual_reductions_and_explicit_intervals():
    from lichtung_plot.stats import SummaryField as F
    for factory in (lp.bar, lp.horizontal_bar):
        samples = factory(category=["A", "B", "A", "B"], samples=[1., 3., 5., 7.],
                          error_bar=lp.stats.StandardDeviation())
        samples.source_rows([10, 20, 30, 40])
        result = samples.stat_result()
        assert isinstance(result, lp.stats.StatResult)
        assert list(result.values(F.X)) == ["A", "B"]
        assert list(result.values(F.ESTIMATE)) == [3., 5.]
        assert list(result.values(F.N)) == [2, 2]
        assert list(result.values(F.LOWER)) == pytest.approx([3.-2**.5*2, 5.-2**.5*2])
        assert list(result.values(F.UPPER)) == pytest.approx([3.+2**.5*2, 5.+2**.5*2])
        same = samples.render_with_results().results[0].value
        assert list(same.values(F.ESTIMATE)) == list(result.values(F.ESTIMATE))
        for rel, ids in zip(result.members(F.N), ([10, 30], [20, 40])):
            assert all([m.row_id for m in entry.members] == ids for entry in rel.entries)
        given = factory(category=result.values(F.X), estimate=result.values(F.ESTIMATE),
                        lower=result.values(F.LOWER), upper=result.values(F.UPPER))
        result = given.stat_result()
        with pytest.raises(KeyError):
            result.values(F.N)
        assert list(result.values(F.ESTIMATE)) == [3., 5.]
        assert result.members(F.ESTIMATE)[0].entries
    # A tiny scientific contribution must not be reconstructed by subtracting
    # rounded cumulative stack endpoints.
    for factory in (lp.stacked_bar, lp.stacked_horizontal_bar):
        result = factory(category=["A", "A", "A"], series=["base", "small", "small"],
                         value=[1e16, .5, .5]).stat_result()
        assert list(result.values(F.GROUP)) == ["base", "small"]
        assert list(result.values(F.ESTIMATE)) == [1e16, 1.]
        assert list(result.values(F.N)) == [1, 2]


def test_interaction_and_waterfall_results_have_real_domains():
    from lichtung_plot.stats import SummaryField as F, WaterfallField as W
    interaction = lp.interaction(condition=["A", "B", "A", "B"],
                                 group=["one", "one", "two", "two"],
                                 estimate=[1., 2., 3., 4.],
                                 lower=[0., 1., 2., 3.], upper=[2., 3., 4., 5.])
    r = interaction.render_with_results().results[0].value
    assert list(r.values(F.X)) == ["A", "B", "A", "B"]
    assert list(r.values(F.GROUP)) == ["one", "one", "two", "two"]
    assert list(r.values(F.LOWER)) == [0., 1., 2., 3.]
    with pytest.raises(KeyError):
        r.values(F.N)
    waterfall = lp.waterfall(category=["A", "B", "C"], delta=[2., -1., 4.],
                             base=10.).source_rows([50, 60, 70])
    run = waterfall.render_with_results()
    result = run.results[0].value
    assert list(result.values(W.DELTA)) == [2., -1., 4.]
    assert list(result.values(W.START)) == [10., 12., 11.]
    assert list(result.values(W.END)) == [12., 11., 15.]
    assert len(result.domains()) == 3
    starts, ends = result.members(W.START), result.members(W.END)
    assert starts[0].entries == ()
    assert [m.row_id for m in starts[2].entries[0].members] == [50, 60]
    assert [m.row_id for m in ends[2].entries[0].members] == [50, 60, 70]
    assert len(result.members(W.DELTA)[2].entries) == 2


def test_categorical_distribution_results_preserve_group_members_and_kde_before_display(tmp_path):
    from lichtung_plot.data import GroupKey, GroupKeys

    category = ["A"] * 5 + ["B"] * 3
    samples = [0., 1., 2., 3., 20., 4., 6., 8.]
    ids = [10, 11, 12, 13, 14, 21, 22, 23]
    plot = lp.boxplot(category=category, value=samples).source_rows(ids)
    box = plot.stat_result()
    assert isinstance(box, lp.plots.BoxSummary)
    assert box.groups.keys == (GroupKey.single("A"), GroupKey.single("B"))
    assert list(box.q1) == [1., 5.]
    assert list(box.median) == [2., 6.]
    assert list(box.q3) == [3., 7.]
    assert list(box.low) == [0., 4.]
    assert list(box.high) == [3., 8.]
    fences = box.get_fences()
    assert list(fences.lower) == [-2., 2.]
    assert list(fences.upper) == [6., 10.]
    outliers = box.get_outliers()
    assert outliers.source_rows == (14,)
    assert list(outliers.values) == [20.]
    assert outliers.groups[0] == GroupKey.single("A")
    assert [m.row_id for e in outliers.members(0).entries for m in e.members] == [14]
    assert box.domains()[0].shape == (2,)
    assert box.domains()[1].shape == (1,)
    assert box.groups.keys == GroupKeys(box.groups.dimensions, box.groups.columns).keys
    assert list(plot.render_with_results().results[0].value.median) == list(box.median)

    violin = lp.violin(category=category, value=samples).source_rows(ids)
    result = violin.stat_result()
    assert isinstance(result, lp.plots.DensityProfiles)
    assert len(result.coordinate) == 128
    assert all(d > 0. for d in (result.density[0], result.density[63]))
    assert result.normalized_width[0] == result.normalized_width[63] == 0.
    assert max(list(result.normalized_width)[:64]) == 1.
    for i in range(1, 63):
        assert result.normalized_width[i] == result.density[i] / result.display_maximum[i]
    count = result.get_counts()
    assert list(count.counts) == [5, 3]
    assert result.get_observations().source_rows == tuple(ids)
    assert list(result.get_summaries().median) == list(box.median)
    assert result.get_summaries().get_outliers() is None
    assert result.domains()[0].shape == (128,)
    curve_member = result.members(0, domain=result.domains()[0].reference)
    assert [m.row_id for e in curve_member.entries for m in e.members] == ids[:5]
    assert list(violin.render_with_results().results[0].value.density) == list(result.density)
    lp.line(x=result.coordinate, y=result.density, group=result.groups.columns[0]).render().svg(tmp_path / "profile.svg")
    assert (tmp_path / "profile.svg").stat().st_size > 0


def test_distribution_result_group_keys_are_original_wide_keys():
    import pandas as pd
    first, second = 2**80 + 1, ("group", 2)
    table = pd.DataFrame({"category": ["A", "A", "A"], first: [1., 2., 4.], second: [2., 3., 7.]})
    plot = lp.violin(table, category="category", value=lp.cols[first, second])
    result = plot.stat_result()
    assert result.get_counts().groups.dimensions == ("category", lp.data.GroupDimension.SERIES)
    assert [key.keys for key in result.get_counts().groups.keys] == [("A", first), ("A", second)]
    assert isinstance(result.groups.columns[1].value, lp.data.RawKeyValues)


def test_raincloud_geometry_from_actual_sample_preparation_can_be_supplied(tmp_path):
    plot = lp.raincloud(category=["A", "A", "A", "B", "B", "B"],
                        value=[1., 2., 4., 3., 5., 6.]).source_rows([40, 30, 20, 10, 50, 60])
    run = plot.render_with_results()
    geometry = run.results[0].value
    assert isinstance(geometry, lp.plots.RaincloudGeometry)
    assert [domain.shape for domain in geometry.domains()] == [(2,), (128,), (6,)]
    assert list(geometry.category) == ["A", "B"]
    assert list(geometry.median) == [2., 5.]
    assert geometry.domains()[2].source_rows == (40, 30, 20, 10, 50, 60)
    profiles = geometry.get_profiles()
    assert list(profiles.get_counts().counts) == [3, 3]
    assert list(geometry.density_y) == list(profiles.coordinate)
    assert list(geometry.normalized_width) == list(profiles.normalized_width)
    assert profiles.density[0] > 0.
    assert geometry.normalized_width[0] == 0.
    assert all(0. <= value <= 1. for value in geometry.normalized_strip)
    again = plot.stat_result()
    assert list(again.normalized_strip) == list(geometry.normalized_strip)
    supplied = lp.raincloud(geometry=geometry)
    assert list(supplied.get_geometry().point_y) == list(geometry.point_y)
    assert supplied.data(lp.data.DataRole.GEOMETRY).info.domains[2].source_rows == geometry.domains()[2].source_rows
    readback = supplied.stat_result()
    assert readback.domains()[0].reference != geometry.domains()[0].reference
    assert list(readback.normalized_width) == list(geometry.normalized_width)
    supplied.render().svg(tmp_path / "resupplied.svg")
    with pytest.raises(TypeError):
        lp.raincloud(geometry=geometry, category=["A"], value=[1.])


def test_raincloud_geometry_at_narrow_and_separated_finite_scales():
    for values in ([1., 2., 1e16, 1e16 + 2.],
                   [1e16, 1e16 + 2., 1e16 + 4., 1e16 + 6.]):
        plot = lp.raincloud(category=["A", "A", "B", "B"], value=values)
        geometry = plot.stat_result()
        for key in ("A", "B"):
            grid = [y for category, y in zip(geometry.density_category, geometry.density_y) if category == key]
            widths = [w for category, w in zip(geometry.density_category, geometry.normalized_width) if category == key]
            assert all(left < right for left, right in zip(grid, grid[1:]))
            assert widths[0] == widths[-1] == 0.
            assert max(widths) == 1.
        supplied = lp.raincloud(geometry=geometry).stat_result()
        assert tuple(supplied.density_y) == tuple(geometry.density_y)
        assert tuple(supplied.normalized_width) == tuple(geometry.normalized_width)
        assert tuple(supplied.point_y) == tuple(geometry.point_y)

    # No successful scientific result can report nonfinite computed fences.
    with pytest.raises(lp.DataError, match="Tukey fences"):
        lp.boxplot(category=["A", "A"], value=[-1.7e308, 1.7e308]).stat_result()


def test_supplied_raincloud_group_keys_join_independent_sources_without_estimation(tmp_path):
    import pandas as pd
    a, b = 2**80 + 1, ("group", 2)
    # Independently captured generated keys, deliberately in different orders.
    # Native RawKeyValues is the exact non-string categorical input protocol.
    def keys(order, rows):
        table = pd.DataFrame({"x": list(range(rows))})
        for key in order:
            table[key] = [float(i+1) for i in range(rows)]
        line = lp.line(table, x="x", y=lp.cols[order[0], order[1]])
        return line.data(lp.data.DataRole.GROUP).value

    main = keys((a, b), 1)
    density = keys((b, a), 3)
    points = keys((b, a), 1)
    plot = lp.raincloud(category=main, q1=[1., 3.], median=[2., 4.], q3=[3., 5.],
                        density_category=density, density_y=[2., 0., 4., 2., 6., 4.],
                        normalized_width=[0., 0., 1., 1., 0., 0.],
                        point_category=points, point_y=[4., 2.], normalized_strip=[.25, .75])
    geometry = plot.render_with_results().results[0].value
    assert list(geometry.category) == [a, b]
    assert list(geometry.density_category) == [b, a, b, a, b, a]
    assert isinstance(geometry.category, lp.data.RawKeyValues)
    assert geometry.get_profiles() is None
    original_value = plot.data(lp.data.DataRole.GEOMETRY)
    for actual, original in zip(geometry.domains(), original_value.info.domains):
        assert actual.reference != original.reference
        relation = geometry.members(0, domain=actual.reference)
        expected = original_value.members(0, domain=original.reference)
        assert {(entry.source.reference, entry.domain.reference, entry.field_key) for entry in relation.entries} == {
            (entry.source.reference, entry.domain.reference, entry.field_key) for entry in expected.entries
        }
    lp.raincloud(geometry=geometry).svg(tmp_path / "supplied.svg", preserve_text=True)
    labels = text_values(scene(tmp_path / "supplied"))
    assert str(a) in labels
    assert str(b) in labels


def test_raincloud_native_geometry_preserves_captured_temporal_and_unavailable_labels(tmp_path):
    import pandas as pd

    class ExternalKey:
        def __hash__(self):
            return 879

        def __str__(self):
            return "External key"

    stamp, external = pd.Timestamp("2022-01-02", tz="UTC"), ExternalKey()
    data = pd.DataFrame([[1., 4.], [2., 5.], [3., 7.]], columns=pd.Index([stamp, external], dtype="object"))
    original = lp.raincloud(data, value=lp.cols[stamp, external], by_column_name=True)
    result = original.stat_result()
    supplied = lp.raincloud(geometry=result).size(1000, 700)
    supplied.svg(tmp_path / "retained.svg", preserve_text=True)
    labels = text_values(scene(tmp_path / "retained"))
    assert str(stamp) in labels and str(external) in labels
    assert list(supplied.stat_result().category) == list(result.category)


def test_marginal_independent_region_keeps_representable_nodes_and_actual_bandwidth():
    from lichtung_plot.layout import MarginalRegion, PanelPath
    from lichtung_plot.stats import DensityField

    top = PanelPath.root().marginal(MarginalRegion.TOP)
    right = PanelPath.root().marginal(MarginalRegion.RIGHT)
    for values in ([1e16, 1e16 + 2.], [1e-300, 2e-300]):
        plot = lp.marginal(x=values, y=[1., 1.])
        result = plot.stat_result(panel=top)
        grid = tuple(result.fields.values(DensityField.X))
        assert all(left < right for left, right in zip(grid, grid[1:]))
        assert (grid[0], grid[-1]) == result.support
        assert result.display_divisor > 0.
        assert result.bandwidth > 0.
        with pytest.raises(lp.DataError, match="constant values"):
            plot.stat_result(panel=right)
    plot = lp.marginal(x=[0., 1.], y=[1., 2.]).x_limits(100., 101.)
    with pytest.raises(lp.DataError, match="no positive representable density"):
        plot.stat_result(panel=top)


def test_marginal_and_matrix_result_regions_and_original_variable_keys(tmp_path):
    import pandas as pd
    from lichtung_plot.layout import PanelPath, MarginalRegion
    from lichtung_plot.stats import DensityField as F

    a, b = 2**80 + 1, ("measurement", 2)
    table = pd.DataFrame({a: [0., 1., 3., 10., 12.], b: [3., 8., 9., 2., 4.], "arm": ["one", "one", "one", "two", "two"]})
    marginal = lp.marginal(table, x=lp.col[a], y=lp.col[b], group="arm").source_rows([10, 20, 30, 40, 50])
    top = PanelPath.root().marginal(MarginalRegion.TOP)
    right = PanelPath.root().marginal(MarginalRegion.RIGHT)
    run = marginal.render_with_results()
    from lichtung_plot.layout import RectRef
    report = run.output.layout_report()
    assert report.rect(RectRef.plot_area(top)).top < report.rect(RectRef.plot_area(PanelPath.root().marginal(MarginalRegion.JOINT))).top
    assert report.rect(RectRef.plot_area(right)).left > report.rect(RectRef.plot_area(PanelPath.root().marginal(MarginalRegion.JOINT))).left
    from collections import Counter
    repeated = Counter(batch.reference for batch in report.paint_order)
    assert all(repeated[boundary.behind] == 1 for boundary in report.boundaries if boundary.behind is not None)
    assert all(repeated[boundary.ahead] == 1 for boundary in report.boundaries if boundary.ahead is not None)
    assert [entry.panel for entry in run.results] == [top, top, right, right]
    for entry in run.results:
        result = entry.value
        assert result.group_weight is None
        assert result.display_divisor > 0.
        assert result.fields.values(F.DENSITY)[0] > 0.
        assert result.get_display_density()[0] == result.get_display_density()[-1] == 0.
        independent = marginal.stat_result(panel=entry.panel, group=entry.group)
        assert list(independent.fields.values(F.DENSITY)) == list(result.fields.values(F.DENSITY))
        assert independent.display_divisor == result.display_divisor
        relation, = result.members(0).entries
        assert relation.field_key == (a if entry.panel == top else b)
        assert [member.row_id for member in relation.members] == ([10, 20, 30] if entry.group.keys == ("one",) else [40, 50])
    with pytest.raises(lp.DataError):
        marginal.stat_result(panel=top)
    with pytest.raises(lp.DataError):
        marginal.stat_result(panel=PanelPath.root().marginal(MarginalRegion.JOINT))

    matrix = lp.matrix(table, variables=lp.cols[a, b], group="arm").source_rows([10, 20, 30, 40, 50])
    run = matrix.render_with_results()
    report = run.output.layout_report()
    assert report.rect(RectRef.plot_area(PanelPath.root().matrix(a, b))).height > 0.
    assert report.rect(RectRef.plot_area(PanelPath.root().matrix(a, a))) != report.rect(RectRef.plot_area(PanelPath.root().matrix(b, b)))
    expected_panels = [PanelPath.root().matrix(key, key) for key in (a, b)]
    assert [entry.panel for entry in run.results] == [expected_panels[0]] * 2 + [expected_panels[1]] * 2
    for entry in run.results:
        r = entry.value
        assert r.common_norm_count == 5
        assert r.group_weight == (0.6 if entry.group.keys == ("one",) else 0.4)
        assert list(r.get_display_density()) == [value * r.group_weight for value in r.fields.values(F.DENSITY)]
        assert r.display_divisor is None
        source, = r.members(0).entries
        assert source.field_key == (a if entry.panel == expected_panels[0] else b)
        standalone = matrix.stat_result(panel=entry.panel, group=entry.group)
        assert list(standalone.fields.values(F.DENSITY)) == list(r.fields.values(F.DENSITY))
    with pytest.raises(lp.DataError):
        matrix.stat_result(panel=PanelPath.root().matrix(a, b), group="one")
    ordinary = tmp_path / "matrix.svg"
    retained = tmp_path / "matrix-results.svg"
    matrix.render().svg(ordinary)
    run.output.svg(retained)
    assert ordinary.read_bytes() == retained.read_bytes()


def test_supplied_estimate_results_retain_original_values_order_and_unknown_rows():
    from lichtung_plot.stats import SummaryField as F
    from lichtung_plot.data import DataRole as R
    point = lp.point_interval(category=[" A ", "B"], estimate=[2., None],
                              lower=[1., None], upper=[4., None]).estimate_status(["estimated", "not_estimable"])
    point.source_rows([80, 40]).category_order(["B", "A"])
    result = point.stat_result()
    assert list(result.values(F.X)) == ["B", " A "]
    assert list(result.values(F.ESTIMATE)) == [None, 2.]
    assert list(result.values(F.LOWER)) == [None, 1.]
    assert result.domains()[0].source_rows == (40, 80)
    assert list(result.domains()[0].keys) == ["B", " A "]
    assert result.values(R.ESTIMATE_STATUS) == ("not_estimable", "estimated")
    replay = lp.point_interval(category=result.values(F.X), estimate=result.values(F.ESTIMATE),
                               lower=result.values(F.LOWER), upper=result.values(F.UPPER))
    replay.estimate_status(result.values(R.ESTIMATE_STATUS)).preflight()
    assert all([member.row_id for member in relation.members] == [40] for relation in result.members(F.ESTIMATE)[0].entries)
    assert list(point.render_with_results().results[0].value.values(F.ESTIMATE)) == [None, 2.]

    forest = lp.forest(term=["effect", "missing"], estimate=[2., None],
                       lower=[1., None], upper=[4., None], reference=1.).x_scale("log10")
    forest.estimate_status(["estimated", "not_estimable"])
    r = forest.render_with_results().results[0].value
    assert list(r.values(F.ESTIMATE)) == [2., None]
    assert list(r.values(F.LOWER)) == [1., None]
    assert list(r.values(F.UPPER)) == [4., None]
    assert r.values(R.ESTIMATE_STATUS) == ("estimated", "not_estimable")
    assert list(forest.stat_result().values(F.ESTIMATE)) == [2., None]
    for supplied in (forest, point, lp.coefficient(term=["effect"], estimate=[3.])):
        with pytest.raises(KeyError):
            supplied.stat_result().values(F.N)
    coefficient = lp.coefficient(term=["effect"], estimate=[3.])
    with pytest.raises(KeyError):
        coefficient.stat_result().values(F.LOWER)
    with pytest.raises(KeyError):
        coefficient.stat_result().values(R.ESTIMATE_STATUS)


def test_scientific_category_addresses_and_parent_group_orders():
    from lichtung_plot.stats import SummaryField as F, WaterfallField as W
    from lichtung_plot.layout import PanelPath

    bar = lp.bar(category=["A", "A", "B", "B"], estimate=[1., 2., 3., 4.],
                 series=["s1", "s2", "s1", "s2"]).category_order(["B", "A"])
    expected = [("B", "s1"), ("B", "s2"), ("A", "s1"), ("A", "s2")]
    for result in (bar.stat_result(), bar.render_with_results().results[0].value):
        assert list(zip(result.values(F.X), result.values(F.GROUP))) == expected
        assert list(result.domains()[0].keys) == expected
        assert list(result.values(F.ESTIMATE)) == [3., 4., 1., 2.]

    waterfall = lp.waterfall(category=["A", "B"], delta=[2., -1.], base=0.).stat_result()
    assert [list(domain.keys) for domain in waterfall.domains()] == [["A", "B"]] * 3
    assert list(waterfall.values(W.END)) == [2., 1.]

    plot = lp.interaction(condition=["X", "Y", "X", "Y"], group=["A", "A", "B", "B"],
                          estimate=[1., 2., 3., 4.], lower=[0., 1., 2., 3.],
                          upper=[2., 3., 4., 5.]).styles([
        lp.plots.InteractionStyle("A"), lp.plots.InteractionStyle("B"),
    ]).facet_column(["one", "one", "two", "two"]).size(1200, 600)
    panel = PanelPath.root().facet("two")
    standalone = plot.stat_result(panel=panel)
    assert list(standalone.domains()[0].keys) == [("X", "B"), ("Y", "B")]
    retained = next(entry.value for entry in plot.render_with_results().results if entry.panel == panel)
    assert list(retained.domains()[0].keys) == list(standalone.domains()[0].keys)

    import pandas as pd
    from lichtung_plot.data import GroupDimension
    frame = pd.DataFrame({"batch": ["A", "A", "B", "B"], "value": [1., 2., 3., 4.]})
    box = lp.boxplot(frame, category="batch", value="value").facet_wrap(
        pd.Series(["one", "one", "two", "two"], name="batch"), columns=2,
    )
    grouped = box.stat_result(panel=panel).groups
    assert grouped.dimensions == ("batch", GroupDimension.FACET_COLUMN)
    assert grouped.keys[0].keys == ("B", "two")


def test_bootstrap_uses_original_facet_and_sampling_unit_keys():
    pd = pytest.importorskip("pandas")
    from lichtung_plot.data import DataRole as R
    from lichtung_plot.stats import SummaryField as F

    field = ("subject", 2**80 + 1)
    facet = ("phase", 2**80 + 2)
    table = pd.DataFrame({"category": ["A"]*7, "samples": [1., 2., 3., 7., 9., 10., 20.],
                          facet: ["one"]*7})
    units = pd.DataFrame({field: ["u", "u", "v", "v", "w", "w", "w"]})
    interval = lp.stats.ConfidenceInterval(level=.9, bootstrap=lp.stats.Bootstrap(
        resamples=41, seed=11, units=lp.col[field], data=units))
    ids = [101, 103, 105, 107, 109, 111, 113]

    def make():
        return lp.bar(table, category="category", samples="samples",
                      error_bar=interval).source_rows(ids)

    def limits(result):
        return tuple(tuple(result.values(f)) for f in (F.ESTIMATE, F.LOWER, F.UPPER))

    ordinary = make()
    # The existing all-string seed/ordering contract remains intact.
    assert [values[0] for values in limits(ordinary.stat_result())] == pytest.approx(
        [7.428571428571429, 3., 14.333333333333334], abs=1e-12
    )
    unit_values = ordinary.data(R.SAMPLING_UNITS)
    assert list(unit_values.category()) == ["u", "u", "v", "v", "w", "w", "w"]
    assert unit_values.info.source != ordinary.data(R.SAMPLES).info.source
    panel = lp.layout.PanelPath.root().facet("one")
    expected = None
    for _ in range(3):
        plot = make().facet_row(lp.col[facet])
        standalone = plot.stat_result(panel=panel)
        simultaneous, = plot.render_with_results().results
        assert simultaneous.panel == panel
        result = simultaneous.value
        assert limits(standalone) == limits(result)
        if expected is None:
            expected = limits(result)
        assert limits(result) == expected
        assert list(result.values(F.N)) == [7]
        unit_entry, = [entry for entry in result.members(F.ESTIMATE)[0].entries
                       if entry.field_key == field]
        assert unit_entry.source.reference == unit_values.info.source
        assert [member.address.value for member in unit_entry.members] == list(range(7))
        assert [member.row_id for member in unit_entry.members] == ids

    # A generated raw-key unit column is grouped by its original keys, even
    # though each independent capture allocates different renderer tokens.
    first, second, third = 2**80 + 1, ("subject", 2), 3
    data = pd.DataFrame({"x": [0., 1.], first: [1., 2.], second: [3., 4.], third: [5., 6.]})
    expected = None
    for _ in range(3):
        wide = lp.line(data, x="x", y=lp.cols[first, second, third])
        keys = wide.data(R.GROUP).value
        config = lp.stats.ConfidenceInterval(bootstrap=lp.stats.Bootstrap(
            resamples=41, seed=11, units=keys))
        result = lp.bar(category=["A"]*6, samples=[1., 4., 20., 2., 5., 30.],
                        error_bar=config).stat_result()
        if expected is None:
            expected = limits(result)
        assert limits(result) == expected

    single_unit = lp.stats.ConfidenceInterval(bootstrap=lp.stats.Bootstrap(
        resamples=41, units=["one"]*2))
    result = lp.bar(category=["A", "A"], samples=[1., 3.], error_bar=single_unit).stat_result()
    assert list(result.values(F.N)) == [2] and tuple(result.values(F.LOWER)) == (None,)
