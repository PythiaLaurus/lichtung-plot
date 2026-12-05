"""Actual owning data roles, declaration identities, and member relations."""

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.data import (
    DataRole as R, DataValueType, BindingSelectorKind, BindingGeneration,
    MemberAddress, MemberAddressKind, RawKeyValues, Wide,
)
from lichtung_plot.elements import LayerSlot
from lichtung_plot.layout import FacetCell, PanelPath
from lichtung_plot.plots import HistogramGeometry, RaincloudGeometry, PlotKind


def test_wide_roles_keep_original_keys_and_actual_member_relations():
    pd = pytest.importorskip("pandas")
    first = 2**80 + 1
    second = ("reading", first + 1)
    data = pd.DataFrame({"day": [10., 20.], first: [-0., 5.], second: [4., 6.], "quality": [0.25, 0.75]})
    plot = lp.line(data, x="day", y=lp.cols[first, second])
    ref = plot.element_ref(LayerSlot.PRIMARY)
    layer = plot.read_element(ref)
    assert isinstance(layer, lp.Layer)
    assert {info.role for info in layer.data_roles()} == {R.X, R.Y, R.HUE, R.GROUP}
    assert layer.data_roles(role=R.FILL) == ()
    assert layer.values(R.X).info.plot_kind is PlotKind.LINE
    x, y, group = (layer.values(role) for role in (R.X, R.Y, R.GROUP))
    assert x.info.domain == y.info.domain == group.info.domain
    assert x.info.source == y.info.source == group.info.source
    assert y.info.selector.kind is BindingSelectorKind.KEYS
    assert y.info.selector.keys == (first, second)
    assert y.info.shape == (4,)
    assert list(x) == [10., 10., 20., 20.]
    assert list(y) == [-0., 4., 5., 6.]
    assert math.copysign(1., y[0]) == -1.
    assert isinstance(group.value, RawKeyValues)
    assert list(group) == [first, second, first, second]
    assert list(group.axis().get_keys()) == list(group)
    with pytest.raises(TypeError):
        group.category()
    with pytest.raises(KeyError):
        layer.values("x")
    with pytest.raises(KeyError):
        layer.values(R.FILL)
    with pytest.raises(TypeError):
        layer.data_roles(role="x")
    with pytest.raises(IndexError):
        y.members(4)
    with pytest.raises(TypeError):
        y.members(True)
    entry = y.members(1).entries[0]
    assert entry.field_key == second
    assert entry.source.selected_keys == (first, second)
    assert entry.source.source_shape == (2, 4)
    assert entry.source.selected_shape == (2, 2)
    assert entry.source.generation is BindingGeneration.WIDE_EXPANSION
    assert entry.members[0].address.kind is MemberAddressKind.SLOT
    assert entry.members[0].address.value == 0
    assert entry.members[0].row_id is None
    assert y.source_rows is None
    assert x.members(3).entries[0].members[0].address.value == 1
    assert group.members(3).entries[0].members[0].key == second

    faceted = plot.copy().facet_column(Wide.columns())
    path = PanelPath.root().facet(first)
    assert faceted.data_roles(panel=path, role=R.Y)[0].reference == y.info.reference
    tuple_path = PanelPath.root().facet(FacetCell.single(second))
    assert faceted.data_roles(panel=tuple_path, role=R.Y)[0].reference == y.info.reference
    del faceted

    plot.point_alpha("quality")
    alpha = plot.data(R.POINT_ALPHA)
    assert alpha.info.domain == x.info.domain
    assert alpha.info.source.same_source(x.info.source)
    assert alpha.info.source != x.info.source
    assert list(alpha) == [0.25, 0.25, 0.75, 0.75]
    plot.point_alpha("quality")
    with pytest.raises(lp.DataError):
        plot.data(alpha.info.reference)
    assert list(alpha) == [0.25, 0.25, 0.75, 0.75]
    assert plot.data(y.info.reference).info.reference == y.info.reference

    plot.source_rows(Wide.cells([[17, 18], [42, 43]]))
    fresh = plot.data(R.Y)
    assert fresh.source_rows == (17, 18, 42, 43)
    assert fresh.members(MemberAddress.row_id(43)).entries[0].members[0].address.value == 1
    assert fresh.members(MemberAddress.row_id(43)).entries[0].members[0].row_id is None
    with pytest.raises(lp.DataError):
        plot.data(y.info.reference)
    data[first] = [9., 9.]
    assert list(fresh) == [-0., 4., 5., 6.]
    capture = weakref.ref(data)
    del data, plot
    gc.collect()
    assert capture() is None
    assert layer.values(y.info.reference)[2] == 5.


def test_root_and_added_layers_have_actual_distinct_domains_and_addresses():
    plot = lp.line(x=[0., 1., 2.], y=[1., 2., 3.]).point_layer(
        x=[0., 1., 2.], y=[3., 2., 1.], labels=["a", "b", "c"],
    )
    primary = plot.element_ref(LayerSlot.PRIMARY)
    added = plot.element_ref(0)
    infos = plot.data_roles(role=R.Y)
    assert len(infos) == 2
    assert infos[0].reference.owner == primary
    assert infos[1].reference.owner == added
    assert infos[1].plot_kind is None
    assert infos[0].domain != infos[1].domain
    assert list(plot.data(R.Y)) == [1., 2., 3.]
    assert list(plot.data(infos[1].reference)) == [3., 2., 1.]
    assert list(plot.read_element(added).category(R.LABELS)) == ["a", "b", "c"]
    assert plot.data_roles(target=added, role=R.Y)[0].reference == infos[1].reference
    assert len(plot.elements()) == 2
    with pytest.raises(lp.DataError):
        plot.element_ref()
    with pytest.raises(TypeError):
        plot.element_ref(True)
    assert plot.data(R.Y).info.reference == plot.copy().title("Title").data(R.Y).info.reference

    canvas = lp.Canvas.grid(1, 2).panel(0, 0, plot).panel(0, 1, plot)
    left, right = PanelPath.root().panel(0, 0), PanelPath.root().panel(0, 1)
    infos = canvas.data_roles(role=R.Y)
    assert len(infos) == 4
    assert len({info.domain for info in infos}) == 4
    assert canvas.data_roles(panel=left, role=R.Y)[0].reference.owner.panel == left
    canvas.name_panel(0, 1, "observations")
    named = PanelPath.root().panel("observations")
    assert tuple(info.reference for info in canvas.data_roles(panel=named, role=R.Y)) == tuple(
        info.reference for info in canvas.data_roles(panel=right, role=R.Y)
    )
    old = canvas.data(canvas.data_roles(panel=right, role=R.Y)[1].reference)
    with pytest.raises(lp.DataError):
        canvas.data(R.Y)
    with pytest.raises(lp.DataError):
        canvas.read_element(primary)
    canvas.panel(0, 1, plot, overwrite=True)
    with pytest.raises(lp.DataError):
        canvas.data(old.info.reference)
    assert list(old) == [3., 2., 1.]
    assert list(canvas.data(infos[0].reference)) == [1., 2., 3.]

    facet = lp.scatter(x=[0., 1., 2., 3.], y=[4., 5., 6., 7.]).facet_column(["a", "b", "a", "b"])
    shared = facet.data(R.X)
    panel = PanelPath.root().facet("b")
    local = facet.element_ref(LayerSlot.PRIMARY, panel=panel)
    assert local.panel == panel
    assert local.declaration() == facet.element_ref(LayerSlot.PRIMARY)
    assert facet.read_element(local).values(R.X).info.reference == shared.info.reference
    assert list(facet.read_element(local).values(R.X)) == [0., 1., 2., 3.]
    with pytest.raises(lp.DataError):
        facet.data_roles(panel=PanelPath.root().facet("missing"))


def test_independent_composite_domains_and_original_values():
    pd = pytest.importorskip("pandas")
    bins = pd.DataFrame({"lo": [0., 1.], "hi": [1., 2.], "h": [0.5, 0.5]})
    kde = pd.DataFrame({"x": [0., 2.], "y": [0.5, 0.5]})
    rug = pd.DataFrame({"x": [0.5, 1.5], "base": [0., 0.], "top": [0.1, 0.1]})
    histogram = lp.histogram(bins, bin_lower="lo", bin_upper="hi", bin_height="h", bin_stat="density",
                             kde_data=kde, kde_x="x", kde_y="y", rug_data=rug,
                             rug_x="x", rug_baseline="base", rug_top="top")
    geometry = histogram.data(R.GEOMETRY)
    assert geometry.info.value_type is DataValueType.HISTOGRAM_GEOMETRY
    assert isinstance(geometry.value, HistogramGeometry)
    assert list(geometry.value.get_bins().bin_height) == [0.5, 0.5]
    assert geometry.info.shape is None and geometry.info.domain is None
    domains = geometry.info.domains
    assert [d.shape for d in domains] == [(2,), (2,), (2,)]
    assert len({d.reference for d in domains}) == 3
    assert geometry.info.source is None
    sources = [d.components[0].sources[0].reference for d in domains]
    assert len(set(sources)) == 3
    for domain, count in zip(domains, [3, 2, 3]):
        entries = geometry.members(1, domain=domain.reference).entries
        assert len(entries) == count
        assert {entry.source.reference for entry in entries} == {domain.components[0].sources[0].reference}
        assert all(entry.members[0].address.value == 1 for entry in entries)
    with pytest.raises(TypeError):
        list(geometry)
    with pytest.raises(lp.DataError):
        geometry.members(0)
    histogram.fill_alpha(lp.scales.Alpha.bins([0.25, 0.75], lower=[0., 1.], upper=[1., 2.], data=None))
    alpha = histogram.data(R.FILL_ALPHA)
    assert alpha.info.domain not in {d.reference for d in domains}
    assert alpha.value.get_bins()[2].get(1) == 0.75
    assert len(alpha.members(1).entries) == 3
    assert list(alpha.info.domains[0].keys) == [(0., 1.), (1., 2.)]
    assert alpha.members(MemberAddress.key((1., 2.))).entries[0].members[0].address.value == 1
    with pytest.raises(TypeError):
        alpha.numeric()

    rain = lp.raincloud(
        category=["A", "B"], q1=[1., 2.], median=[2., 3.], q3=[3., 4.],
        density_category=["A", "B"], density_y=[2., 3.], normalized_width=[1., 1.],
        point_category=["A", "B"], point_y=[2.5, 3.5], normalized_strip=[0., 0.],
    ).point_alpha([0.25, 0.75])
    raw = rain.data(R.GEOMETRY)
    assert isinstance(raw.value, RaincloudGeometry)
    assert raw.info.shape is None
    assert list(raw.value.point_y) == [2.5, 3.5]
    assert len({domain.reference for domain in raw.info.domains}) == 3
    assert rain.data(R.POINT_ALPHA).info.domain == raw.info.domains[2].reference
    assert rain.data_roles(role=R.VALUE) == ()


def test_wide_source_domains_describe_original_fields_and_validity():
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({
        "A": pd.array([1., 2.], dtype="Float64"),
        "B": pd.array([3., None], dtype="Float64"),
    })
    plot = lp.line(frame, by_row_position=True, y=lp.cols["B", "A"])
    y = plot.data(R.Y)
    assert y.info.shape == (4,)
    for slot, key, has_nulls in ((0, "B", True), (1, "A", False)):
        entry, = y.members(slot).entries
        component, = entry.domain.components
        assert entry.field_key == key
        assert entry.domain.shape == component.shape == (2,)
        assert component.name == key
        assert component.has_nulls is has_nulls
    generated = plot.data(R.GROUP)
    entry, = generated.members(0).entries
    assert entry.members[0].key == "B"
    assert entry.members[0].address.value == 1
    assert list(entry.domain.keys) == ["A", "B"]
    assert [list(axis) for axis in entry.domain.axis_keys] == [["A", "B"]]
    assert entry.domain.components[0].shape == (2,)


def test_gathered_raincloud_geometry_retains_known_observation_ids():
    plot = lp.raincloud(category=["A", "B", "A", "B"], value=[1., 4., 2., 5.])
    plot.source_rows([10, 20, 30, 40])
    geometry = plot.stat_result()
    assert geometry.domains()[2].source_rows == (10, 30, 20, 40)
    supplied = lp.raincloud(geometry=geometry)
    raw = supplied.data(R.GEOMETRY)
    domain = raw.info.domains[2]
    assert domain.source_rows == (10, 30, 20, 40)
    entries = raw.members(1, domain=domain.reference).entries
    observed = next(entry for entry in entries if entry.domain.components[0].name == "value")
    assert observed.members[0].address.value == 2
    assert observed.members[0].row_id == 30
    replay = supplied.stat_result()
    members = replay.members(1, domain=replay.domains()[2].reference)
    assert any(member.row_id == 30 for entry in members.entries for member in entry.members)


def test_matrix_and_grid_addresses_follow_original_members():
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    matrix = lp.matrix(np.array([[1., 2., 3.], [4., 5., 6.]]), variables=lp.cols[2, 0])
    bound = matrix.data(R.VARIABLES)
    assert bound.info.value_type is DataValueType.VARIABLES
    assert tuple(v.key for v in bound.value.variables) == (2, 0)
    assert list(bound.value.get(2)) == [3., 6.]
    assert bound.info.domains[0].shape == (2,)
    assert matrix.data_roles(role=R.X) == ()
    assert matrix.data_roles(panel=PanelPath.root().matrix(2, 0))[0].reference == bound.info.reference
    assert bound.members(1).entries[0].members[0].address.value == (1, 2)

    grid = lp.heatmap(grid=np.array([[-0., 2.], [3., 4.]]))
    x, y, fill = (grid.data(role) for role in (R.X, R.Y, R.FILL))
    assert list(x) == [0, 1, 0, 1] and list(y) == [0, 0, 1, 1]
    assert x.info.domain == y.info.domain == fill.info.domain
    assert x.members(1).entries[0].domain.reference != y.members(1).entries[0].domain.reference
    assert fill.members(3).entries[0].members[0].address.value == (1, 1)
    assert fill.members(3).entries[0].source.selected_shape == (2, 2)
    assert math.copysign(1., fill[0]) == -1.
    grid.highlight_cells([[False, True], [True, False]])
    assert list(grid.data(R.HIGHLIGHT_CELLS).boolean()) == [False, True, True, False]

    named = lp.matrix(pd.DataFrame({"b": [1., 2., 3.], "a": [4., 5., 6.]}), variables=lp.cols["a", "b"])
    values = named.data(R.VARIABLES)
    assert tuple(v.key for v in values.value.variables) == ("a", "b")
    assert values.members(0).entries[0].field_key == "a"
    assert values.members(0).entries[1].field_key == "b"
    named.preflight()
