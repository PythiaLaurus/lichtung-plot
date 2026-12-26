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
    assert literal.get_significance()[0].facet_cell.single_level.get_raw() == bound.facet_cell.single_level.get_raw() == b
    assert list(bound.get_significance_split().get_wrap()) == [b]
    plot.preflight()

    comparison = lp.boxplot(values, value=lp.cols[a, b], by_column_name=True)
    comparison.significance_pairwise(left_value=a, right_value=SignificanceTarget.category(b), mark="**")
    left, right = comparison.get_significance()[0].endpoints()
    assert left.get_category() == a and right.get_category() == b
    comparison.preflight()


def test_scientific_results_and_callbacks_use_original_facet_cells():
    import pandas as pd
    from lichtung_plot.data import Wide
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


def test_clearing_significance_step_keeps_the_explicit_tick_height():
    from lichtung_plot.elements import SignificanceLayout

    layout = SignificanceLayout(step_px=14, tick_height_px=4)
    changed = layout.copy_with(step_px=None)
    assert (changed.get_step_px(), changed.get_tick_height_px()) == (None, 4.0)
    assert layout.get_step_px() == 14.0


def test_supplied_bar_intervals_are_independent_of_the_estimate():
    from lichtung_plot.stats import SummaryField as F
    from lichtung_plot.units import Equivalency

    result = lp.bar(category=["a"], estimate=[20.], interval=([1.], [3.])).stat_result()
    assert [result.values(f)[0] for f in (F.ESTIMATE, F.LOWER, F.UPPER)] == [20., 1., 3.]
    with pytest.raises(ValueError, match="lower <= value <= upper"):
        lp.bar(category=["a"], estimate=[20.], lower=[1.], upper=[3.]).stat_result()

    with pytest.raises(lp.DataError, match="collapses to center"):
        lp.bar(category=["a"], height=[1.], minus=[0.], plus=[1e-20]).stat_result()

    axes = dict(categories=["z", "a"], series_keys=[3, 1, 2], baseline=10.)
    values = [[-3., 2., 3.], [4., 5., 6.]]
    lower, upper = [[5., 11., 12.], [13., 12., 15.]], [[8., 13., 14.], [15., 19., 17.]]
    with pytest.raises(ValueError, match="categories, series"):
        lp.bar(**axes, heights=values, lower=lower, upper=[list(row) for row in zip(*upper)])
    result = lp.bar(**axes, heights=values, lower=lower, upper=upper).stat_result()
    assert [result.values(f)[0] for f in (F.ESTIMATE, F.LOWER, F.UPPER)] == [7., 5., 8.]
    plot = lp.bar(
        **axes, estimates=[[3., 2., 3.], [4., 5., 6.]],
        minus=[[1.] * 3, [1., 3., 1.]], plus=[[2.] * 3, [2., 4., 2.]],
    )
    result = plot.stat_result()
    assert [result.values(f)[4] for f in (F.X, F.GROUP, F.ESTIMATE, F.LOWER, F.UPPER)] == [
        "a", 1, 5., 2., 9.,
    ]
    # A decreasing conversion swaps the ends of the interval [2 s, 9 s].
    plot.y_unit("s").y_target_unit("Hz", equivalency=Equivalency.period_frequency())
    result = plot.stat_result()
    assert [result.values(f)[4] for f in (F.ESTIMATE, F.LOWER, F.UPPER)] == [1 / 5, 1 / 9, 1 / 2]
    members = result.members(F.LOWER)[5].entries
    addresses = [entry.members[0].address.value for entry in members]
    assert addresses.count((1, 2)) == 3
    assert 1 in addresses and 2 in addresses
    paths = {tuple(part.value for part in entry.domain.components[0].path) for entry in members}
    assert {("y", "minus"), ("y", "plus")} <= paths


def test_span_errors_follow_the_rebound_end(tmp_path):
    from lichtung_plot.data import NumericValues as N
    from lichtung_plot.stats import SummaryField as F
    from lichtung_plot.units import Equivalency

    data = dict(category=["a"], start=N.measured([1.], "s"), end=N.measured([2.], "s"))
    plot = lp.horizontal_bar(**data, minus=N.measured([500.], "ms"), plus=[1.])
    plot.x_target_unit("Hz", equivalency=Equivalency.period_frequency())
    recipe = plot.recipe(tmp_path / "span.toml")
    # A bare arm still denotes seconds when the new end is in milliseconds.
    data.update(end=N.measured([3000.], "ms"), error_plus=[3.])

    def rebound(ms):
        return recipe.build(dict(data, error_minus=N.measured([ms], "ms"))).stat_result()

    result = rebound(1000.)
    assert [result.values(f)[0] for f in (F.ESTIMATE, F.LOWER, F.UPPER)] == [1 / 3, 1 / 6, 1 / 2]
    entries = result.members(F.LOWER)[0].entries
    paths = {tuple(part.value for part in e.domain.components[0].path) for e in entries}
    assert {("x", "minus"), ("x", "plus")} <= paths
    for invalid in (-1., 3000.):  # Negative distance or zero-second endpoint.
        with pytest.raises(lp.DataError):
            rebound(invalid)


def test_constant_ols_retains_fit_with_undefined_r_squared():
    plot = lp.regression(x=[0., 1., 2.], y=[5., 5., 5.])
    for fit in (plot.stat_result(), plot.render_with_results().results[0].value):
        group, = fit.groups()
        assert group.diagnostics.r_squared is None
        assert group.diagnostics.residual_sum_squares == 0.
        assert group.diagnostics.df == 1
        assert list(group.parameters.get_coefficients().values) == [5., 0.]
        assert list(group.observations.residual) == [0., 0., 0.]
        assert set(group.predictions.fitted) == {5.}
        assert group.predictions.bounds is not None
    for values, expected in [([-1e-200, 0., 1e-200], 1.), ([1e-200, 0., 1e-200], 0.)]:
        fit = lp.regression(x=[-1., 0., 1.], y=values).stat_result()
        assert fit.groups()[0].diagnostics.r_squared == pytest.approx(expected)


def test_interval_selection_distinguishes_the_estimate_from_its_supplied_endpoints():
    from lichtung_plot.elements import ElementRole

    plot = lp.bar(category=["a"], estimate=[20.], interval=([1.], [3.]))

    def has_arm():
        return any(e.role == ElementRole.ERROR_BAR for e in plot.render_for_picking().elements)

    plot.interval_selection(intersects=(2., 3.))
    assert has_arm()
    plot.interval_selection(center=(2., 3.))
    assert not has_arm()
