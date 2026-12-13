"""Actual owning data roles, declaration identities, and member relations."""

import gc
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.data import (
    DataRole as R, BindingGeneration, MemberAddress, RawKeyValues, Wide,
)
from lichtung_plot.elements import LayerSlot
from lichtung_plot.layout import FacetCell, PanelPath


def test_wide_roles_keep_original_keys_and_actual_member_relations():
    pd = pytest.importorskip("pandas")
    first = 2**80 + 1
    second = ("reading", first + 1)
    data = pd.DataFrame({"day": [10., 20.], first: [1., 5.], second: [4., 6.]})
    plot = lp.line(data, x="day", y=lp.cols[first, second])
    layer = plot.read_element(plot.element_ref(LayerSlot.PRIMARY))
    y, group = layer.values(R.Y), layer.values(R.GROUP)
    assert y.info.source == group.info.source
    assert y.info.selector.keys == (first, second)
    assert isinstance(group.value, RawKeyValues)
    assert list(group) == [first, second, first, second]
    entry, = y.members(1).entries
    assert entry.field_key == second
    assert entry.source.selected_keys == (first, second)
    assert entry.source.generation is BindingGeneration.WIDE_EXPANSION
    assert group.members(3).entries[0].members[0].key == second

    faceted = plot.copy().facet_column(Wide.columns())
    tuple_path = PanelPath.root().facet(FacetCell.single(second))
    assert faceted.data_roles(panel=tuple_path, role=R.Y)[0].reference == y.info.reference

    plot.source_rows(Wide.cells([[17, 18], [42, 43]]))
    fresh = plot.data(R.Y)
    # A cell ID addresses the expansion, not the repeated original row.
    entry, = fresh.members(MemberAddress.row_id(43)).entries
    member, = entry.members
    assert entry.field_key == second and member.address.value == 1
    assert member.row_id is None
    with pytest.raises(lp.DataError, match="no longer bound"):
        plot.data(y.info.reference)

    capture = weakref.ref(data)
    del data, plot, faceted
    gc.collect()
    assert capture() is None
    assert layer.values(y.info.reference)[2] == 5.
    assert layer.values(R.GROUP)[1] == second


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


def test_gathered_raincloud_geometry_retains_known_observation_ids():
    plot = lp.raincloud(category=["A", "B", "A", "B"], value=[1., 4., 2., 5.])
    plot.source_rows([10, 20, 30, 40])
    supplied = lp.raincloud(geometry=plot.stat_result())
    raw = supplied.data(R.GEOMETRY)
    domain = raw.info.domains[2]
    assert domain.source_rows == (10, 30, 20, 40)
    entries = raw.members(1, domain=domain.reference).entries
    observed, = (e for e in entries if e.domain.components[0].name == "value")
    member, = observed.members
    assert (member.address.value, member.row_id) == (2, 30)
