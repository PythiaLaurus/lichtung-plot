"""Data and ownership at the optional Python provider boundary."""

import gc
import math
import weakref

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole


def test_arrow_slice_owns_its_values_and_validity_after_release():
    pa = pytest.importorskip("pyarrow")
    np = pytest.importorskip("numpy")
    payload = np.array([0., 1., 2.])
    ref = weakref.ref(payload)
    values = pa.array(payload, mask=np.array([False, False, True])).slice(1)
    assert values.buffers()[1].address == payload.ctypes.data
    plot = lp.scatter(x=[1, 2], y=values)
    payload[:] = 99
    del values, payload
    gc.collect()
    assert ref() is None
    assert list(plot.data(DataRole.Y)) == [1., None]


def test_arrow_stream_releases_rejected_buffers():
    pa = pytest.importorskip("pyarrow")
    np = pytest.importorskip("numpy")
    data = np.array([2], dtype="int64")
    ref = weakref.ref(data)
    values = pa.chunked_array([pa.ListArray.from_arrays([0, 1], pa.array(data))])
    with pytest.raises(TypeError, match="Arrow logical type"):
        lp.scatter(x=[1], y=values)
    del values, data
    gc.collect()
    assert ref() is None


def test_arrow_dictionaries_are_local_to_each_chunk():
    pa = pytest.importorskip("pyarrow")
    groups = pa.chunked_array([
        pa.array(["a", "b"]).dictionary_encode(),
        pa.array(["b"]).dictionary_encode(),
    ])
    source = pa.table({"x": [1, 2, 3], "g": groups})
    plot = lp.scatter(source, x="x", y="x", hue="g")
    assert list(plot.data(DataRole.HUE)) == ["a", "b", "b"]


def test_arrow_cf_time_preserves_integer_offsets_past_binary64_precision():
    pa = pytest.importorskip("pyarrow")
    schema = pa.schema([
        pa.field("time", pa.uint64(), metadata={"units": "ns since 1970-01-01"}),
        pa.field("y", pa.float64()),
    ], metadata={"Conventions": "CF-1.12"})
    source = pa.Table.from_arrays([[2**53 + 1], [2.]], schema=schema)
    plot = lp.scatter(source, x="time", y="y")
    assert plot.data(DataRole.X).axis().get_instant()[0].unix_ns == 2**53 + 1


def test_pint_redefined_parent_cannot_change_standard_length_into_time():
    pint = pytest.importorskip("pint")
    registry = pint.UnitRegistry()
    values = registry.Quantity([1], "mm")
    registry.define("meter = 2 * second = m")
    with pytest.raises(TypeError, match="unverified external unit"):
        lp.scatter(x=[0], y=values)


def test_pint_series_uses_stored_units_and_mask_instead_of_the_column_label():
    pd = pytest.importorskip("pandas")
    pytest.importorskip("pint_pandas")
    key = "distance (cm)"
    frame = pd.DataFrame({key: pd.Series([1, None], dtype="pint[mm][Int64]")})
    y = lp.scatter(frame, x=[0, 1], y=key).data(DataRole.Y).numeric()
    assert list(y.converted("mm")) == [1., None]


def test_astropy_mask_does_not_turn_a_valid_nan_into_a_missing_observation():
    u = pytest.importorskip("astropy.units")
    masked = pytest.importorskip("astropy.utils.masked")
    values = masked.Masked([1., float("nan")] * u.mm, mask=[True, False])
    y = lp.scatter(x=[0, 1], y=values).data(DataRole.Y).numeric()
    assert y[0] is None and math.isnan(y[1])
