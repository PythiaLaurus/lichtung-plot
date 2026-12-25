"""Scientific units on source columns, fitted distributions and supplied geometry."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole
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


def test_categorical_samples_and_supplied_raincloud_keep_independent_units():
    values = lp.histogram(samples=[10., 11., 12., 13.]).x_unit("s").data(DataRole.SAMPLES).numeric()
    samples = {"category": ["a"] * 4, "value": values}
    box = lp.boxplot(**samples).y_target_unit("ms").stat_result()
    assert list(box.median) == [11500.]
    assert box.q1.unit == Unit("ms")
    violin = lp.violin(**samples).y_target_unit("ms").stat_result()
    assert violin.density.unit.same_representation("1/ms")
    assert violin.bandwidth.unit == violin.coordinate.unit == Unit("ms")
    assert violin.normalized_width.unit == Unit("1")
    rain = lp.raincloud(**samples).stat_result()
    assert rain.get_profiles().bandwidth.unit == Unit("s")
    supplied = lp.raincloud(
        category=rain.category, q1=rain.q1, median=rain.median, q3=rain.q3,
        density_category=rain.density_category, density_y=rain.density_y,
        normalized_width=rain.normalized_width, point_category=rain.point_category,
        point_y=rain.point_y, normalized_strip=rain.normalized_strip,
    ).y_target_unit("Hz", equivalency=Equivalency.period_frequency()).size(900, 700)
    result = supplied.render_with_results().results[0].value
    assert result.get_profiles() is None
    assert result.point_y.unit == result.density_y.unit == Unit("Hz")
    assert list(result.point_y) == pytest.approx([1 / p for p in values])
    assert list(result.q1) == pytest.approx([1 / rain.q3[0]])
    assert list(result.normalized_width) == list(rain.normalized_width)[::-1]
    assert result.normalized_strip.unit == Unit("1")
    assert list(result.normalized_strip) == list(rain.normalized_strip)


@pytest.mark.parametrize("provider", ["numpy", "polars"])
def test_selected_columns_keep_sample_units_and_separate_curve_sources(provider):
    if provider == "numpy":
        np = pytest.importorskip("numpy")
        samples = np.array([[1000.], [1100.], [1200.]])[::-1]
        curve = np.array([[1000., 0.002], [1100., 0.004], [1200., 0.003]])
        sample, grid, density = 0, 0, 1
    else:
        pl = pytest.importorskip("polars")
        samples = pl.DataFrame({"time": [1200., 1100., 1000.]})
        curve = pl.DataFrame({"time": [1000., 1100., 1200.], "density": [0.002, 0.004, 0.003]})
        sample, grid, density = "time", "time", "density"
    plot = (lp.histogram(samples, samples=sample).x_unit("ms").bins(count=2).stat("density")
            .composite_precomputed_kde_from_data(curve, x=grid, y=density).x_target_unit("s"))
    raw = plot.data(DataRole.SAMPLES).numeric()
    assert raw.unit == Unit("ms") and list(raw) == [1200., 1100., 1000.]
    result = plot.stat_result()
    assert result.kde_bandwidth is result.kde_bandwidth_unit is None
    x, y = result.geometry.get_kde().get_precomputed()
    assert x.unit == Unit("s") and y.unit.same_representation("1/s")
    assert list(x) == pytest.approx([1., 1.1, 1.2])
    assert list(y) == pytest.approx([2., 4., 3.])
