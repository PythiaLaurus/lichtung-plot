"""Optional producer snapshots: exercise the actual C capsule owners."""

import gc
import math
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole


@pytest.mark.parametrize("chunked", [False, True])
def test_arrow_offset_validity_copy_and_release(chunked):
    pa = pytest.importorskip("pyarrow")
    np = pytest.importorskip("numpy")
    payload = np.array([0., 1., 2., float("nan"), -0., 5.])
    ref = weakref.ref(payload)
    values = pa.array(payload, mask=np.array([False, False, True, False, False, False]))
    assert values.buffers()[1].address == payload.ctypes.data
    values = values.slice(1, 4)
    if chunked:
        values = pa.chunked_array([values.slice(0, 2), values.slice(2, 0), values.slice(2)])
    plot = lp.scatter(x=[1, 2, 3, 4], y=values)
    payload[:] = 99
    del values, payload
    gc.collect()
    assert ref() is None
    y = list(plot.data(DataRole.Y))
    assert y[:2] == [1., None] and math.isnan(y[2])
    assert math.copysign(1, y[3]) == -1


@pytest.mark.parametrize("batch", [False, True])
def test_arrow_table_original_identity_and_exact_time(batch):
    pa = pytest.importorskip("pyarrow")
    epoch = 1_800_000_000_000_000_000
    data = {
        "unused": pa.array([[1], [2]]),
        "t": pa.array([epoch, epoch + 1], type=pa.timestamp("ns", "UTC")),
        "distance (km)": [2, 3],
        "id": pa.array([2**53 + 1, 2**53 + 3], type=pa.uint64()),
    }
    source = pa.record_batch(data) if batch else pa.table(data)
    plot = lp.scatter(source, x="t", y="distance (km)").source_rows("id")
    assert list(plot.data(DataRole.Y)) == [2, 3]
    assert plot.data(DataRole.Y).source_rows == (2**53 + 1, 2**53 + 3)
    assert [v.unix_ns for v in plot.data(DataRole.X)] == [epoch, epoch + 1]
    assert lp.table(source, columns=["t"]).cell(1, 0).value.unix_ns == epoch + 1
    table = lp.table(source, columns=["id", "distance (km)"])
    assert table.cell(0, 0).value == 2**53 + 1
    assert table.table_field(0).source.selected_keys == ("id", "distance (km)")
    assert table.table_field(0).source.selected_indices == (3, 2)


def test_arrow_chunk_local_dictionaries_and_unsupported_types():
    pa = pytest.importorskip("pyarrow")
    groups = pa.chunked_array([
        pa.array(["z", "a", "b"]).dictionary_encode().slice(1),
        pa.array(["b", "a"]).dictionary_encode(),
    ])
    source = pa.table({"x": range(4), "y": range(4), "g": groups})
    plot = lp.scatter(source, x="x", y="y", hue="g")
    assert list(plot.data(DataRole.HUE)) == ["a", "b", "b", "a"]
    with pytest.raises(TypeError, match="Arrow logical type"):
        lp.scatter(x=[1], y=pa.array([[1]]))
    with pytest.raises(TypeError, match="naive"):
        lp.scatter(pa.table({"t": pa.array([1], type=pa.timestamp("ns"))}), x="t", y=[1])
    with pytest.raises(lp.DataError, match="duplicate"):
        lp.scatter(pa.Table.from_arrays([[1], [2]], names=["a", "a"]), x="a", y=[2])

@pytest.mark.parametrize("chunked", [False, True])
def test_arrow_release_after_unsupported_logical_type(chunked):
    pa = pytest.importorskip("pyarrow")
    np = pytest.importorskip("numpy")
    payload = np.array([2, 3], dtype="int64")
    ref = weakref.ref(payload)
    values = pa.ListArray.from_arrays([0, 2], pa.array(payload))
    if chunked:
        values = pa.chunked_array([values])
    with pytest.raises(TypeError, match="Arrow logical type"):
        lp.scatter(x=[1], y=values)
    del values, payload
    gc.collect()
    assert ref() is None
