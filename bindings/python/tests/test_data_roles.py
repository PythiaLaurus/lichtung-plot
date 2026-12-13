"""Actual owning data roles, declaration identities, and member relations."""

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.data import (
    DataRole as R, BindingSelectorKind, BindingGeneration,
    MemberAddress, MemberAddressKind, RawKeyValues, Wide,
)
from lichtung_plot.elements import LayerSlot
from lichtung_plot.layout import FacetCell, PanelPath
from lichtung_plot.plots import PlotKind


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
    with pytest.raises(KeyError):
        layer.values("x")
    with pytest.raises(TypeError):
        layer.data_roles(role="x")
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
