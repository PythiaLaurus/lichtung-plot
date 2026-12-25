"""Scientific units on source columns, fitted distributions and supplied geometry."""

import lichtung_plot as lp
import pytest
from lichtung_plot.stats import BinField
from lichtung_plot.units import Equivalency, Unit


def test_histogram_render_distinguishes_count_from_reciprocal_density():
    plot = (
        lp.histogram(samples=[1., 1.5, 4.]).bins(count=3).stat("density")
        .x_unit("s").x_target_unit("Hz", equivalency=Equivalency.period_frequency())
    )
    bins = plot.render_with_results().results[0].value.bins
    counts = bins.values(BinField.COUNT)
    assert list(counts) == [1, 0, 2]
    count = next(f for f in bins.fields() if f.field == BinField.COUNT)
    assert count.get_unit() == Unit("count")
    # The first bin contains one sample but spans only 1/12 Hz.
    assert bins.values(BinField.DENSITY)[0] == pytest.approx(4.)


def test_supplied_histogram_addresses_bin_curve_and_rug_rows_by_domain():
    result = (
        lp.histogram(
            bin_lower=[1., 2.], bin_upper=[2., 4.], bin_height=[0.25, 0.375], bin_stat="density",
            kde_x=[1., 2., 4.], kde_y=[0.1, 0.2, 0.3],
            rug_x=[2., 1.], rug_baseline=[0.1, 0.], rug_top=[0.3, 0.2],
        ).x_unit("s").x_target_unit("Hz", equivalency=Equivalency.period_frequency()).stat_result()
    )
    # Bins and curve reverse independently; rug rows stay in observation order.
    first = {
        component.name: result.members(0, domain=domain.reference).entries[0].members[0].address.value
        for domain in result.domains()
        for component in domain.components
        if component.name in {"bin_lower", "kde_x", "rug_top"}
    }
    assert first == {"bin_lower": 1, "kde_x": 2, "rug_top": 0}


def test_spectral_density_group_selection_uses_the_original_noncontiguous_rows():
    result = (
        lp.density(value=[490., 610., 500., 620.], group=["a", "b", "a", "b"])
        .x_unit("nm").x_target_unit("THz", equivalency=Equivalency.spectral())
        .stat_result(group="b")
    )
    assert [m.address.value for m in result.members(0).entries[0].members] == [1, 3]


def test_supplied_raincloud_keeps_strip_offsets_on_their_original_points():
    # Curve nodes reverse under reciprocal conversion. Observations do not.
    plot = lp.raincloud(
        category=["a"], q1=[1.5], median=[2.], q3=[3.],
        density_category=["a"] * 3, density_y=[1., 2., 4.], normalized_width=[.1, 1., .6],
        point_category=["a", "a"], point_y=[2., 3.], normalized_strip=[.2, .8],
    ).y_unit("s").y_target_unit("Hz", equivalency=Equivalency.period_frequency())
    result = plot.stat_result()
    assert list(result.point_y) == pytest.approx([.5, 1 / 3])
    assert list(result.normalized_strip) == [.2, .8]


def test_histogram_curve_selectors_read_their_own_table_in_sample_units():
    np = pytest.importorskip("numpy")
    samples = np.array([[1000.], [2000.], [3000.]])
    curve = np.array([[1100., .002], [1800., .004]])
    result = (
        lp.histogram(samples, samples=0).x_unit("ms").bins(count=2).stat("density")
        .composite_precomputed_kde_from_data(curve, x=0, y=1).x_target_unit("s")
        .stat_result()
    )
    # Selector 0 denotes a different column in each source.
    assert list(result.geometry.get_bins().bin_lower) == [1., 2.]
    x, y = result.geometry.get_kde().get_precomputed()
    assert list(x) == pytest.approx([1.1, 1.8])
    assert list(y) == pytest.approx([2., 4.])
