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
    plot.svg(path, preserve_text=True)
    texts = text_values(scene(path))
    assert "Displayed X" in texts and "Displayed Y" in texts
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

def test_histogram_same_preparation_results_and_supply():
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


def test_distribution_result_group_keys_are_original_wide_keys():
    import pandas as pd
    first, second = 2**80 + 1, ("group", 2)
    table = pd.DataFrame({"category": ["A", "A", "A"], first: [1., 2., 4.], second: [2., 3., 7.]})
    plot = lp.violin(table, category="category", value=lp.cols[first, second])
    result = plot.stat_result()
    assert result.get_counts().groups.dimensions == ("category", lp.data.GroupDimension.SERIES)
    assert [key.keys for key in result.get_counts().groups.keys] == [("A", first), ("A", second)]
    assert isinstance(result.groups.columns[1].value, lp.data.RawKeyValues)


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


def test_marginal_and_matrix_result_regions_and_original_variable_keys():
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
