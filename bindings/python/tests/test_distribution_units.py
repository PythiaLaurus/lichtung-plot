"""Scientific units on source columns, fitted distributions and supplied geometry."""

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole, NumericValues
from lichtung_plot.stats import Bandwidth, BinField, DensityField, Kernel
from lichtung_plot.units import Equivalency, Unit


def field_units(fields):
    return {info.field: info.get_unit() for info in fields.fields()}


def test_histogram_count_metadata_and_nonlinear_kernel_survive_render():
    plot = (lp.histogram(samples=[1., 1.5, 2., 4.]).source_rows([11, 18, 27, 34])
            .bins(count=3).stat("density").composite("kde_and_rug").size(900, 700))
    original = plot.stat_result()
    assert original.kde_bandwidth_unit is None
    assert all(unit is None for unit in field_units(original.bins).values())

    plot.x_unit("s").x_target_unit("Hz", equivalency=Equivalency.period_frequency())
    for result in (plot.stat_result(), plot.render_with_results().results[0].value):
        fields = result.bins
        units = field_units(fields)
        for key, expected in {
            BinField.LOWER: "Hz", BinField.UPPER: "Hz", BinField.CENTER: "Hz",
            BinField.WIDTH: "Hz", BinField.COUNT: "count", BinField.MASS: "count",
            BinField.PROBABILITY: "1", BinField.PERCENT: "%",
            BinField.FREQUENCY: "count/Hz", BinField.DENSITY: "1/Hz",
        }.items():
            assert units[key].same_representation(expected)
        assert list(fields.values(BinField.COUNT)) == [1, 1, 2]
        assert list(fields.values(BinField.DENSITY)) == pytest.approx([3., 1.5, 1.])
        assert fields.members(BinField.COUNT)[0].entries[0].members[0].row_id == 34
        assert result.kde_bandwidth == original.kde_bandwidth
        assert result.kde_bandwidth_unit == Unit("s")
    assert plot.data(DataRole.SAMPLES).numeric().unit == Unit("s")

    # Subsetting the support precedes the decreasing conversion. The bin
    # partition reverses; the rug still follows the accepted sample order.
    plot.bins(edges=[1.5, 2., 4.])
    assert plot.get_bins() == (1.5, 2., 4.)
    result = plot.render_with_results().results[0].value
    assert result.denominator == 3
    assert list(result.bins.values(BinField.COUNT)) == [2, 1]
    assert list(result.bins.values(BinField.DENSITY)) == pytest.approx([8/3, 2.])
    for domain, ids in zip(result.domains(), ([27, 34], [18, 27, 34], [18]), strict=True):
        rows = result.members(0, domain=domain.reference).entries[0].members
        assert [row.row_id for row in rows] == ids

    weights = NumericValues.measured([100., 1., 2., 3.], "kg")
    weighted = plot.weights(weights).render_with_results().results[0].value
    assert weighted.denominator == 6.
    assert list(weighted.bins.values(BinField.COUNT)) == [2, 1]
    assert list(weighted.bins.values(BinField.MASS)) == [5., 1.]
    assert list(weighted.bins.values(BinField.FREQUENCY)) == pytest.approx([20., 6.])
    assert field_units(weighted.bins)[BinField.FREQUENCY].same_representation("kg/Hz")
    assert field_units(weighted.bins)[BinField.COUNT] == Unit("count")
    assert list(weighted.bins.values(BinField.DENSITY)) == pytest.approx([10/3, 1.])


def test_supplied_histogram_maps_each_domain_and_rebinds_owned_columns():
    plot = lp.histogram(
        bin_lower=[1., 2.], bin_upper=[2., 4.], bin_height=[0.25, 0.375], bin_stat="density",
        kde_x=[1., 2., 4.], kde_y=[0.1, 0.2, 0.3],
        rug_x=[2., 1.], rug_baseline=[0.1, 0.], rug_top=[0.3, 0.2],
    ).x_unit("s").y_unit("1/s").x_target_unit("Hz", equivalency=Equivalency.period_frequency())
    result = plot.stat_result()
    assert result.denominator is result.kde_bandwidth is result.kde_bandwidth_unit is None
    bins = result.geometry.get_bins()
    assert list(bins.bin_height) == pytest.approx([3., 0.5])
    assert bins.bin_height.unit.same_representation("1/Hz")
    assert list(plot.get_geometry().get_bins().bin_height) == [0.25, 0.375]
    grid, curve = result.geometry.get_kde().get_precomputed()
    assert list(grid) == [0.25, 0.5, 1.]
    assert list(curve) == pytest.approx([4.8, 0.8, 0.1])
    assert curve.unit.same_representation("1/Hz")
    rug = result.geometry.get_rug()
    assert list(rug.rug_top) == pytest.approx([1.2, 0.2])
    assert rug.rug_x.unit == Unit("Hz")
    for domain, source in zip(result.domains(), (1, 2, 0), strict=True):
        assert result.members(0, domain=domain.reference).entries[0].members[0].address.value == source

    replay = lp.histogram(
        bin_lower=bins.bin_lower, bin_upper=bins.bin_upper, bin_height=bins.bin_height,
        bin_stat="density", kde_x=grid, kde_y=curve,
    ).x_target_unit("kHz").stat_result()
    assert list(replay.geometry.get_bins().bin_height) == pytest.approx([3000., 500.])
    assert field_units(replay.bins)[BinField.DENSITY].same_representation("1/kHz")
    assert lp.histogram(geometry=result.geometry).stat_result().kde_bandwidth is None


def test_selected_spectral_density_uses_original_bandwidth_and_group_members():
    wavelengths = [490., 510., 500., 520., 510., 530.]
    plot = lp.density(value=wavelengths, group=["a", "b"] * 3).x_unit("nm")
    before = plot.stat_result(group="a")
    scaled = plot.copy().x_target_unit("µm").stat_result(group="a")
    assert scaled.bandwidth == pytest.approx(before.bandwidth / 1000)
    assert scaled.bandwidth_unit.same_representation("µm")
    after = plot.x_target_unit("THz", equivalency=Equivalency.spectral()).stat_result(group="a")
    units = field_units(after.fields)
    assert units[DensityField.GROUP] is None
    assert units[DensityField.X] == Unit("THz")
    assert units[DensityField.DENSITY].same_representation("1/THz")
    assert after.bandwidth_unit == Unit("nm")
    assert after.bandwidth == before.bandwidth
    assert after.denominator == 3
    assert [m.address.value for m in after.members(0).entries[0].members] == [0, 2, 4]
    x = list(before.fields.values(DensityField.X))
    y = list(before.fields.values(DensityField.DENSITY))
    assert list(after.fields.values(DensityField.DENSITY)) == pytest.approx(
        [d * w * w / 299_792.458 for w, d in zip(x, y, strict=True)][::-1]
    )

    # An absolute bandwidth stays in the input measure across the same
    # nonlinear conversion. The frozen result must use that kernel too.
    fixed = plot.copy().kernel(Kernel.EPANECHNIKOV).bandwidth(Bandwidth.absolute(5.)).adjust(1.5)
    frozen = fixed.render_with_results().results
    assert len(frozen) == 2
    for entry in frozen:
        assert entry.value.kernel is Kernel.EPANECHNIKOV
        assert entry.value.bandwidth == pytest.approx(7.5)
        assert entry.value.bandwidth_unit == Unit("nm")
    assert plot.get_kernel() is Kernel.GAUSSIAN

    # Probability on a decreasing coordinate accumulates from the other end.
    native = lp.density(value=wavelengths, group=["a", "b"] * 3, bandwidth=8.,
                        support=(490., 505.), cumulative=True).x_unit("nm")
    cdf = DensityField.CUMULATIVE
    from lichtung_plot.data import EvaluationGrid
    nodes = [490., 492., 501., 505.]
    native.grid(EvaluationGrid.points(nodes))
    grid = native.data(DataRole.EVALUATION_GRID)
    assert list(grid.value.get_points()) == nodes
    assert grid.info.domains[0].reference != native.data(DataRole.VALUE).info.domains[0].reference
    with pytest.raises(lp.DataError):
        native.grid([490., 490.])
    assert native.data(grid.info.reference).info.domains[0].reference == grid.info.domains[0].reference
    source = native.stat_result(group="a").fields.values(cdf)
    assert len(source) == len(nodes)
    assert 0. < source[0] < source[-1] < 1.
    converted = native.x_target_unit("THz", equivalency=Equivalency.spectral())
    result = converted.stat_result(group="a")
    assert list(result.fields.values(cdf)) == pytest.approx([1. - v for v in reversed(list(source))])
    assert list(result.fields.values(DensityField.X)) == pytest.approx([299_792.458/v for v in reversed(nodes)])
    assert list(converted.get_grid().get_points()) == nodes
    assert result.fields.values(cdf).unit == Unit("1")
    assert result.fields.values(DensityField.DENSITY).unit.same_representation("1/THz")
    conditional = converted.support_norm("within_support").stat_result(group="a")
    values = list(conditional.fields.values(cdf))
    assert values[0] == 0. and values[-1] == 1.
    assert list(source)[0] > 0.

    # The two wavelengths with positive mass set the bandwidth. The third
    # remains an original group member, including after spectral conversion.
    weighted = native.copy().weights([1., 2., 3., 2., 0., 1.]).bandwidth("scott")
    result = weighted.stat_result(group="a")
    assert result.bandwidth == pytest.approx(50.**0.5 * 1.6**-0.2)
    assert result.denominator == 4.
    assert list(weighted.data(DataRole.WEIGHTS).numeric()) == list(weighted.get_weights())
    for entry in result.members(0).entries:
        assert [m.address.value for m in entry.members] == [0, 2, 4]
    with pytest.raises(lp.DataError):
        weighted.weights([1., 2., 3., 2., -1., 1.])
    assert weighted.stat_result(group="a").denominator == 4.
    assert weighted.weights(None).stat_result(group="a").denominator == 3


def test_categorical_samples_and_supplied_raincloud_keep_independent_units():
    values = lp.histogram(samples=[10., 11., 12., 13.]).x_unit("s").data(DataRole.SAMPLES).numeric()
    samples = dict(category=["a"] * 4, value=values)
    box = lp.boxplot(**samples).y_target_unit("ms").stat_result()
    assert list(box.median) == [11500.]
    assert box.q1.unit == Unit("ms")
    def width(cell):
        assert cell.category == "a" and cell.unit == Unit("s")
        return (max(cell) - min(cell)) / 2

    triangle = Kernel.function(lambda u: 1 - abs(u), support=(-1., 1.))
    violin = lp.violin(**samples, kernel=triangle, bandwidth=width).y_target_unit("ms").stat_result()
    assert set(violin.bandwidth) == {1500.}
    for x, density in zip(violin.coordinate, violin.density):
        expected = sum(max(1 - abs(x - 1000 * v) / 1500, 0) for v in values) / 6000
        assert density == pytest.approx(expected)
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
