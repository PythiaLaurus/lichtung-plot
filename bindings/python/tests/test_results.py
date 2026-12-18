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


def test_original_significance_declarations_keep_result_sources_and_mapping(tmp_path):
    from lichtung_plot.data import DataRole
    from lichtung_plot.elements import SignificanceLayout, SignificanceTarget
    from lichtung_plot.layout import FacetCell
    from lichtung_plot.recipe import Recipe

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
    assert literal.get_significance()[0].facet_cell.single_level.get_raw() == bound.facet_cell.single_level.get_raw() == b
    assert list(bound.get_significance_split().get_wrap()) == [b]
    plot.preflight()

    comparison = lp.boxplot(values, value=lp.cols[a, b], by_column_name=True)
    comparison.significance_pairwise(left_value=a, right_value=SignificanceTarget.category(b), mark="**")
    left, right = comparison.get_significance()[0].endpoints()
    assert left.get_category() == a and right.get_category() == b
    comparison.preflight()

    # Python boundary for the local pairwise layout policy and its native report.
    layout = SignificanceLayout(
        placement="outside", order="span_ascending", hide_ns=True,
        step_px=14, tick_height_px=4,
    )
    assert layout.get_placement() == "outside"
    assert layout.get_order() == "span_ascending"
    assert layout.get_hide_ns() is True
    assert layout.get_step_px() == 14.0 and layout.get_tick_height_px() == 4.0
    assert layout == SignificanceLayout(
        placement="outside", order="span_ascending", hide_ns=True,
        step_px=14.0, tick_height_px=4.0,
    )
    derived = layout.copy_with(step_px=None)
    assert derived.get_step_px() is None and derived.get_tick_height_px() == 4.0
    assert layout.get_step_px() == 14.0
    with pytest.raises(AttributeError):
        layout.extra = True
    for malformed, error in (
        ({"placement": "middle"}, ValueError),
        ({"order": "ascending"}, ValueError),
        ({"step_px": -1.0}, ValueError),
        ({"tick_height_px": float("inf")}, ValueError),
        ({"step_px": True}, TypeError),
    ):
        with pytest.raises(error):
            SignificanceLayout(**malformed)

    groups, series_names = ["A", "B", "C", "D"], ["x", "y"]
    category = [group for group in groups for _ in series_names]
    values = [2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5]
    positioned = [name for _ in groups for name in series_names]
    pair_table = pd.DataFrame({
        "a": ["A", "A", "B", "B", "C", "A"],
        "b": ["B", "C", "C", "D", "D", "D"],
        "sa": ["x", "y", "x", "y", "x", "y"],
        "sb": ["x", "y", "y", "x", "x", "y"],
        "p_adj": [0.20, 0.04, 0.00001, 0.003, 0.01, 0.02],
    })
    layout_plot = lp.bar(category=category, estimate=values, series=positioned)
    layout_plot.significance_pairwise(
        pair_table, left="a", right="b", left_series="sa", right_series="sb",
        marks="p_adj",
    )
    assert layout_plot.significance_layout(layout) is layout_plot
    assert layout_plot.get_significance_layout() == layout
    plain = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    assert plain.get_significance_layout() is None
    assert not hasattr(plain, "significance_layout")
    assert not hasattr(lp.coefficient(term=["A"], estimate=[1.0]), "significance_layout")

    original = layout_plot.get_significance()
    assert len(original) == 6
    assert [entry.mark for entry in original] == list(pair_table["p_adj"])
    assert [entry.binding_row for entry in original] == list(range(6))
    assert [(entry.endpoints()[0].get_category(), entry.endpoints()[0].get_series(),
             entry.endpoints()[1].get_category(), entry.endpoints()[1].get_series())
            for entry in original] == list(zip(pair_table["a"], pair_table["sa"],
                                               pair_table["b"], pair_table["sb"]))
    layer = layout_plot.read_element(layout_plot.element_ref(lp.elements.LayerSlot.PRIMARY))
    assert layer.get_significance_layout() == layout
    assert [entry.mark for entry in layer.get_significance()] == list(pair_table["p_adj"])

    out = layout_plot.size(1200, 760).render()
    pending = list(out.layout_report().nodes)
    while pending:
        node = pending.pop()
        if node.significance:
            break
        pending.extend(node.children)
    else:
        pytest.fail("expected accepted significance comparisons")
    records = node.significance
    assert [record.source_index for record in records] == list(range(6))
    assert [record.placement for record in records] == ["outside"] * 6
    assert [record.is_hidden for record in records] == [True, False, False, False, False, False]
    assert records[0].level is None and records[0].line is None and records[0].tips is None
    assert all(record.level is not None and isinstance(record.level, int)
               and record.line is not None and len(record.line) == 2
               and record.tips is not None and len(record.tips) == 2
               for record in records[1:])

    recipe = layout_plot.get_recipe()
    path = tmp_path / "significance-layout.toml"
    recipe.write(path)
    assert "[plot.significance_layout]" in path.read_text()
    bindings = {
        "category": category, "value": values, "series": positioned, "results": pair_table,
    }
    built = Recipe.read(path).build(bindings)
    assert built.get_significance_layout() == layout
    assert [entry.mark for entry in built.get_significance()] == list(pair_table["p_adj"])
    assert [entry.binding_row for entry in built.get_significance()] == list(range(6))
    styled = lp.bar(category=category, estimate=values, series=positioned)
    styled.significance_pairwise(
        pair_table, left="a", right="b", left_series="sa", right_series="sb",
        marks="p_adj",
    )
    styled.apply_style(layout_plot.get_recipe(scope="style"))
    assert styled.get_significance_layout() == layout
    assert [entry.mark for entry in styled.get_significance()] == list(pair_table["p_adj"])

    cleared = built.copy().significance_layout(None)
    assert built.get_significance_layout() == layout
    assert cleared.get_significance_layout() is None
    assert [entry.mark for entry in cleared.get_significance()] == list(pair_table["p_adj"])
    assert [entry.binding_row for entry in cleared.get_significance()] == list(range(6))
    cleared_layer = cleared.read_element(cleared.element_ref(lp.elements.LayerSlot.PRIMARY))
    assert cleared_layer.get_significance_layout() is None
    restored = cleared.size(1200, 760).render().layout_report()
    pending = list(restored.nodes)
    while pending:
        node = pending.pop()
        if node.significance:
            break
        pending.extend(node.children)
    else:
        pytest.fail("expected cleared significance comparisons")
    assert [record.source_index for record in node.significance] == list(range(6))
    assert [record.placement for record in node.significance] == ["inside"] * 6
    assert not any(record.is_hidden for record in node.significance)


def test_scientific_results_and_callbacks_use_original_facet_cells():
    import pandas as pd
    from lichtung_plot.data import DataRole as R, Wide
    from lichtung_plot.elements import LayerSlot
    from lichtung_plot.layout import FacetCell, FacetKey, PanelPath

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
    assert seen == {(FacetKey.raw(a), None), (FacetKey.raw(b), None)}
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
    assert seen == {(None, (FacetKey.raw(a), FacetKey.raw("left"))), (None, (FacetKey.raw(b), FacetKey.raw("right")))}
    assert [entry.panel for entry in entries] == paths
    for entry, expected in zip(entries, (11, 21)):
        for result in (entry.value, crossed.stat_result(panel=entry.panel)):
            relation, = result.members(0, domain=result.domains()[0].reference).entries
            assert relation.members[0].row_id == expected
    with pytest.raises(lp.DataError, match="no actual panel"):
        crossed.element_ref(LayerSlot.PRIMARY, panel=PanelPath.root().facet(FacetCell.grid(a, "right")))


def test_facet_keys_preserve_native_level_identity_and_panel_path_forms():
    from lichtung_plot.layout import FacetCell, FacetKey, FacetMargin, PanelPath

    total = FacetMargin.total()
    raw = FacetKey.raw(("N", "all"))
    nested = FacetKey.nested("N", total)
    assert (raw.kind, total.kind, nested.kind) == ("raw", "total", "nested")
    assert raw.get_raw() == ("N", "all") and raw.get_nested() is None and not raw.is_total()
    assert nested.get_nested() == (FacetKey.raw("N"), total) and nested.get_raw() is None
    assert total.is_total()
    assert len({FacetKey.raw(True), FacetKey.raw(1), FacetKey.raw(1.0),
                FacetKey.raw(-0.0), FacetKey.raw(0.0), FacetKey.raw(("N", "all")),
                FacetKey.raw("all"), total, nested, FacetKey.nested("N", "all")}) == 10
    assert FacetCell.single(raw).single_level == raw and FacetCell.single(raw).grid_levels is None
    assert FacetCell.grid(raw, nested).grid_levels == (raw, nested)
    single = PanelPath.root().facet(FacetCell.single(("N", "all")))
    grid = PanelPath.root().facet(("N", "all"))
    assert single != grid
    assert PanelPath.root().facet(raw) == single
    assert PanelPath.root().facet(level=raw) == single
    assert PanelPath.root().facet((raw,)) == single
    assert (PanelPath.root().facet("N", total)
            == PanelPath.root().facet(row="N", column=total)
            == PanelPath.root().facet(FacetCell.grid("N", total))
            != grid)
    assert PanelPath.root().facet((nested, total)) == PanelPath.root().facet(FacetCell.grid(nested, total))
    for values in [(), (2,), ("S", nested)]:
        with pytest.raises((TypeError, ValueError, lp.DataError)):
            FacetKey.nested(*values)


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
