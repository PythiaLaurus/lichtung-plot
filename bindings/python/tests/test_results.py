"""Independent supplemental observations and caller-supplied display results."""

import gc
import weakref
import xml.etree.ElementTree as ET

import pytest

import lichtung_plot as lp


def test_supplied_histogram_errors_axis_names_and_snapshots():
    pd = pytest.importorskip("pandas")
    bins = pd.DataFrame({"lo": [0., 1., 3.], "hi": [1., 3., 4.], "h": [0.25] * 3, "d": [9.] * 3})
    curve = pd.DataFrame({"x": [0., 1., 2., 3., 4.]})
    args = {"bin_lower": "lo", "bin_upper": "hi", "bin_height": "h", "bin_stat": "density"}
    with pytest.raises(KeyError):
        lp.histogram(bins, **args, kde_data=curve, kde_x="x", kde_y="d")
    with pytest.raises(TypeError):
        lp.histogram(bins, **args, kde_x="lo", kde_y="d")
    with pytest.raises(TypeError):
        lp.histogram(samples=[0., 1.], **args)

    curve["d"] = [0.1, 0.2, 0.4, 0.2, 0.1]
    plot = lp.histogram(
        bins, **args, kde_data=curve, kde_x="x", kde_y="d",
        height_dimension="scientific_height", value_label="Displayed X", density_label="Displayed Y",
    )
    captured = plot.get_geometry()
    assert captured.get_bins().bin_height.name == "h"
    assert captured.height_dimension == "scientific_height"
    assert plot.get_x_label() == lp.Text("Displayed X")
    assert plot.get_y_label() == lp.Text("Displayed Y")
    curve_ref = weakref.ref(curve)
    bins["h"] = [999.] * 3
    curve["x"] = [10.] * 5
    del curve
    gc.collect()
    assert curve_ref() is None
    assert tuple(captured.get_bins().bin_height) == (0.25,) * 3
    assert tuple(captured.get_kde().get_precomputed()[0]) == (0., 1., 2., 3., 4.)


def test_grid_results_use_vector_cells_and_literal_grid_scalar_without_manual_broadcast():
    pd = pytest.importorskip("pandas")
    plot = lp.bar(category=["A", "B", "B"], estimate=[2., 3., 4.]).facet_grid(
        ["Before", "Before", "After"], ["One", "One", "Two"],
    )
    results = pd.DataFrame({"r": ["Before", "After"], "c": ["One", "Two"], "p": [0.03, 0.1]})
    plot.significance_attached(
        results, target_value="B", marks="p", split_row="r", split_column="c",
    ).significance_attached(target_value="A", mark="****", facet=("Before", "One"))
    assert [(a.facet_cell.get_grid(), a.mark) for a in plot.get_significance()] == [
        (("Before", "One"), 0.03), (("After", "Two"), 0.1), (("Before", "One"), "****"),
    ]


def test_result_scope_and_independent_lookup_use_raw_facet_keys():
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({
        "category": ["A", "B", "C"] * 2,
        "estimate": [1., 2., 3., 1., 2., 3.],
        "site": ["all"] * 3 + ["Other"] * 3,
        "p": [0.049] * 3 + [0.05] * 3,
    })
    plot = lp.bar(frame, category="category", estimate="estimate").facet_column("site")
    supplied = pd.DataFrame({"end": ["B", "B"], "where": ["all", "Other"], "p": [0.03, 0.1]})
    plot.significance_pairwise(supplied, left_value="A", right="end", marks="p", split="where")
    plot.significance_pairwise(left_value="A", right_value="C", mark="**", facet="all")
    supplied["where"] = ["unknown", "unknown"]
    supplied["p"] = [0.00001, 0.00001]
    # Only the host has "site". Neither direct nor independent input can use it.
    with pytest.raises(TypeError, match="requires a data source"):
        plot.significance_pairwise(data=None, left_value="A", right_value="B", marks="p", split="site")
    with pytest.raises(KeyError, match="site"):
        plot.significance_pairwise(supplied, left_value="A", right_value="B", mark="*", split="site")
    with pytest.raises(TypeError, match="exclusively"):
        plot.significance_pairwise(left_value="B", right_value="C", mark="*", facet="all", split=["all"])
    assert [(a.facet_cell.get_single(), a.mark) for a in plot.get_significance()] == [
        ("all", 0.03), ("Other", 0.1), ("all", "**"),
    ]


def test_original_significance_declarations_keep_result_sources_and_mapping():
    from lichtung_plot.data import DataRole
    from lichtung_plot.elements import SignificanceTarget
    from lichtung_plot.layout import FacetCell

    pd = pytest.importorskip("pandas")
    main = pd.DataFrame({"category": ["A", "B"], "estimate": [2., 3.],
                         "panel": ["one", "two"], "p": [0.04, 0.1]})
    plot = lp.bar(main, category="category", estimate="estimate").facet_column("panel")
    plot.significance_attached(target="category", marks="p", split="panel")
    original = plot.get_significance()
    assert [a.binding_row for a in original] == [0, 1]
    binding = original[0].binding
    split = original[0].get_significance_split()
    source = binding.get_attached().sources[0].reference
    assert source == binding.marks.sources[0].reference == split.sources[0].reference
    host = plot.data(DataRole.CATEGORY).info.source
    assert source.same_source(host) and source != host

    supplied = pd.DataFrame({"target": ["A", "B"], "grade": ["pass", "fail"], "where": ["one", "two"]})
    supplied_ref = weakref.ref(supplied)
    mapping = [("unused", "****"), ("pass", "*"), ("fail", 0.15)]
    plot.significance_attached(supplied, target="target", marks="grade", mapping=mapping, split="where")
    with pytest.raises(lp.DataError, match="unmapped key"):
        plot.significance_attached(supplied, target="target", marks="grade", mapping=[("pass", "*")], split="where")
    del supplied
    gc.collect()
    assert supplied_ref() is None
    saved = plot.get_significance()
    assert [a.mark for a in saved] == [0.04, 0.1, "*", 0.15]
    new = saved[2].binding
    marks, authored = new.marks.get_categories()
    assert marks.name == "grade" and list(marks) == ["pass", "fail"]
    assert authored == tuple(mapping)
    split_source = saved[2].get_significance_split().sources[0]
    assert split_source.selected_keys == ("where",)
    assert new.marks.sources[0].reference == new.get_attached().sources[0].reference == split_source.reference
    assert not split_source.reference.same_source(source)

    # Generated facet keys keep their actual identity, including a complete tuple.
    a, b = 2**80 + 1, ("sample", 2)
    values = pd.DataFrame({"category": ["A", "B"], a: [1., 2.], b: [3., 4.]})
    plot = lp.boxplot(values, category="category", value=lp.cols[a, b]).facet_column(lp.data.Wide.columns())
    literal = plot.copy().significance_pairwise(left_value="A", right_value="B", mark="*", facet=FacetCell.single(b))
    results = pd.DataFrame({"panel": [b]})
    plot.significance_pairwise(results, left_value="A", right=["B"], mark="*", split="panel")
    literal.preflight()
    bound, = plot.get_significance()
    assert literal.get_significance()[0].facet_cell.get_single() == bound.facet_cell.get_single() == b
    assert list(bound.get_significance_split().get_wrap()) == [b]
    plot.preflight()

    comparison = lp.boxplot(values, value=lp.cols[a, b], by_column_name=True)
    comparison.significance_pairwise(left_value=a, right_value=SignificanceTarget.category(b), mark="**")
    left, right = comparison.get_significance()[0].endpoints()
    assert left.get_category() == a and right.get_category() == b
    comparison.preflight()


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
        if context.purpose == "actual_set":
            facet = context.owner.facet_cell
            seen.add((facet.single_level, facet.grid_levels))
        return context.format_builtin()

    formatter = lp.NumericFormat.set_function(format_ticks)
    entries = plot.y_tick_format(formatter).render_with_results().results
    assert [entry.panel for entry in entries] == [PanelPath.root().facet(FacetCell.single(key)) for key in (a, b)]
    assert seen == {(a, None), (b, None)}
    for entry, key in zip(entries, (a, b)):
        assert entry.layers == (plot.element_ref(LayerSlot.PRIMARY, panel=entry.panel),)
        independent = plot.stat_result(panel=entry.panel)
        for result in (entry.value, independent):
            members = result.members(0, domain=result.domains()[0].reference)
            assert {relation.field_key for relation in members.entries} == {key}

    # Only actual cells of the sparse grid own ticks and results.
    wide = lp.line(table.assign(x=[0., 1.]), x="x", y=lp.cols[a, b])
    rows = wide.data(R.GROUP).value
    crossed = lp.boxplot(category=["A", "A", "B", "B"], value=[1., 3., 2., 4.]).source_rows([11, 21, 31, 41])
    crossed.facet_grid(rows, ["left", "right", "left", "right"]).size(1200, 900)
    paths = [PanelPath.root().facet(FacetCell.grid(a, "left")), PanelPath.root().facet(FacetCell.grid(b, "right"))]
    seen.clear()
    entries = crossed.y_tick_format(formatter).render_with_results().results
    assert seen == {(None, (a, "left")), (None, (b, "right"))}
    assert [entry.panel for entry in entries] == paths
    for entry, expected in zip(entries, (11, 21)):
        for result in (entry.value, crossed.stat_result(panel=entry.panel)):
            relation, = result.members(0, domain=result.domains()[0].reference).entries
            assert relation.members[0].row_id == expected
    with pytest.raises(lp.DataError, match="no actual panel"):
        crossed.element_ref(LayerSlot.PRIMARY, panel=PanelPath.root().facet(FacetCell.grid(a, "right")))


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
        assert keys[0] == key
        relation, = result.members(0).entries
        assert relation.field_key == key
        assert [member.address.value for member in relation.members] == [0, 1, 2]
        # A tuple passed as a raw group is one key, not two dimensions.
        assert plot.stat_result(group=key).fields.values(DensityField.GROUP)[0] == key


def test_distribution_result_group_keys_are_original_wide_keys():
    import pandas as pd
    first, second = 2**80 + 1, ("group", 2)
    table = pd.DataFrame({"category": ["A", "A", "A"], first: [1., 2., 4.], second: [2., 3., 7.]})
    plot = lp.violin(table, category="category", value=lp.cols[first, second])
    result = plot.stat_result()
    assert result.get_counts().groups.dimensions == ("category", lp.data.GroupDimension.SERIES)
    assert [key.keys for key in result.get_counts().groups.keys] == [("A", first), ("A", second)]
    assert isinstance(result.groups.columns[1].value, lp.data.RawKeyValues)


def test_supplied_raincloud_group_keys_join_independent_sources_without_estimation():
    import pandas as pd
    a, b = 2**80 + 1, ("group", 2)

    def keys(order, rows):
        table = pd.DataFrame({key: list(range(rows)) for key in order})
        line = lp.line(table, by_row_position=True, y=lp.cols[:])
        return line.data(lp.data.DataRole.GROUP)

    main = keys((a, b), 1)
    density = keys((b, a), 3)
    points = keys((b, a), 1)
    plot = lp.raincloud(category=main.value, q1=[1., 3.], median=[2., 4.], q3=[3., 5.],
                        density_category=density.value, density_y=[2., 0., 4., 2., 6., 4.],
                        normalized_width=[0., 0., 1., 1., 0., 0.],
                        point_category=points.value, point_y=[4., 2.], normalized_strip=[.25, .75])
    geometry = plot.stat_result()
    # The two child captures even have the same key order, but distinct origins.
    summary, curve, strip = geometry.domains()
    for domain, original in ((summary, main), (curve, density), (strip, points)):
        entries = geometry.members(0, domain=domain.reference).entries
        source, = (e for e in entries if e.source.reference == original.info.source)
        assert source.members[0].key == original[0]


def test_raincloud_native_geometry_preserves_captured_temporal_and_unavailable_labels():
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
    root = ET.fromstring(supplied.encode("svg", preserve_text=True))
    labels = {"".join(node.itertext()) for node in root.findall(".//{*}text")}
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
    entries = marginal.render_with_results().results
    assert [entry.panel for entry in entries] == [top, top, right, right]
    rows = {("one",): [10, 20, 30], ("two",): [40, 50]}
    for entry in entries:
        relation, = entry.value.members(0).entries
        assert relation.field_key == (a if entry.panel == top else b)
        assert [m.row_id for m in relation.members] == rows[entry.group.keys]

    # The closed display curve must not replace the original density.
    selected = marginal.stat_result(panel=right, group="two")
    assert selected.fields.values(F.DENSITY)[0] > 0.
    assert selected.get_display_density()[0] == selected.get_display_density()[-1] == 0.
    relation, = selected.members(0).entries
    assert relation.field_key == b and [m.row_id for m in relation.members] == [40, 50]

    matrix = lp.matrix(table, variables=lp.cols[a, b], group="arm")
    entries = matrix.render_with_results().results
    diagonal = [PanelPath.root().matrix(key, key) for key in (a, b)]
    assert [(e.panel, e.value.members(0).entries[0].field_key) for e in entries] == [
        (diagonal[0], a), (diagonal[0], a), (diagonal[1], b), (diagonal[1], b),
    ]
    selected = matrix.stat_result(panel=diagonal[1], group="two")
    source, = selected.members(0).entries
    assert source.field_key == b and [m.address.value for m in source.members] == [3, 4]
    assert selected.group_weight == 0.4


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

    def limits(result):
        bounds = result.values(F.LOWER)[0], result.values(F.UPPER)[0]
        assert None not in bounds
        return bounds

    def capture():
        return lp.bar(table, category="category", samples="samples",
                      error_bar=interval).source_rows(ids).facet_row(lp.col[facet])

    plot = capture()
    unit_values = plot.data(R.SAMPLING_UNITS)
    assert unit_values.info.source != plot.data(R.SAMPLES).info.source
    panel = lp.layout.PanelPath.root().facet("one")
    result = plot.stat_result(panel=panel)
    unit_entry, = (e for e in result.members(F.ESTIMATE)[0].entries if e.field_key == field)
    assert unit_entry.source.reference == unit_values.info.source
    assert [member.row_id for member in unit_entry.members] == ids
    # A fresh capture can allocate a different token for the same facet field.
    assert limits(capture().stat_result(panel=panel)) == limits(result)

    first, second, third = 2**80 + 1, ("subject", 2), 3
    data = pd.DataFrame({"x": [0., 1.], first: [1., 2.], second: [3., 4.], third: [5., 6.]})

    def with_generated_units():
        wide = lp.line(data, x="x", y=lp.cols[first, second, third])
        keys = wide.data(R.GROUP).value
        config = lp.stats.ConfidenceInterval(bootstrap=lp.stats.Bootstrap(
            resamples=41, seed=11, units=keys))
        return lp.bar(category=["A"]*6, samples=[1., 4., 20., 2., 5., 30.],
                      error_bar=config).stat_result()

    assert limits(with_generated_units()) == limits(with_generated_units())
