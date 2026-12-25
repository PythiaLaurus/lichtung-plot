"""Actual owning data roles, declaration identities, and member relations."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole as R
from lichtung_plot.data import MemberAddress, Wide


def test_wide_cell_id_selects_an_original_field_and_row():
    pd = pytest.importorskip("pandas")
    key = ("reading", 2**80 + 1)
    data = pd.DataFrame({"day": [10., 20.], key: [4., 6.], "other": [1., 5.]})
    plot = lp.line(data, x="day", y=lp.cols["other", key])
    plot.source_rows(Wide.cells([[17, 18], [42, 43]]))

    entry, = plot.data(R.Y).members(MemberAddress.row_id(43)).entries
    member, = entry.members
    assert entry.field_key == key
    assert member.address.value == 1
    assert member.row_id is None


def test_wide_nulls_follow_fields_after_reordering():
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({
        "A": pd.array([1., 2.], dtype="Float64"),
        "B": pd.array([3., None], dtype="Float64"),
    })
    y = lp.line(frame, by_row_position=True, y=lp.cols["B", "A"]).data(R.Y)
    missing, = y.members(0).entries
    complete, = y.members(1).entries
    assert missing.field_key == "B" and missing.domain.components[0].has_nulls
    assert complete.field_key == "A" and not complete.domain.components[0].has_nulls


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
