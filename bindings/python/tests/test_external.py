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
    with pytest.raises(lp.DataError, match="binary64"):
        lp.trajectory(source, x="id", y="distance (km)", group=["one", "one"])
    with pytest.raises(lp.DataError, match="binary64"):
        lp.line(x=[0, 1], y=[1, 2]).get_recipe().build({"x": source["id"], "y": [1, 2]})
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


@pytest.mark.parametrize("producer", ["pint", "astropy"])
def test_measured_direct_mask_and_snapshot(producer):
    np = pytest.importorskip("numpy")
    raw = np.array([10., 11., float("nan"), 20.])
    mask = np.array([False, True, False, False])
    if producer == "pint":
        u = pytest.importorskip("pint").UnitRegistry()
        values = u.Quantity(np.ma.array(raw, mask=mask), "mm")
    else:
        u = pytest.importorskip("astropy.units")
        masked = pytest.importorskip("astropy.utils.masked")
        values = masked.Masked(raw * u.mm, mask=mask)
    plot = lp.scatter(x=[0, 1, 2, 3], y=values)
    with pytest.raises(TypeError, match="one-dimensional"):
        lp.scatter(values.reshape((2, 2)), x=0, y=1)
    raw[:] = 50
    mask[:] = True
    y = plot.data(DataRole.Y).numeric()
    assert y.unit.expression == "mm"
    assert y[0] == 10 and not y.is_valid(1)
    assert y.is_valid(2) and math.isnan(y[2]) and y[3] == 20


def test_pint_definition_closure_and_redefined_standard_parent():
    pint = pytest.importorskip("pint")
    units = []
    for scale in (0.5, 2):
        registry = pint.UnitRegistry()
        registry.define(f"lab_step = {scale} * mm")
        registry.define("lab_mark = 2 * lab_step")
        plot = lp.scatter(x=[0, 1], y=registry.Quantity([2, 4], "lab_mark"))
        registry.define("lab_step = 100 * mm")
        units.append(plot.data(DataRole.Y).numeric().unit)
    assert units[0].expression == units[1].expression == "lab_mark"
    assert units[0] != units[1]
    registry = pint.UnitRegistry()
    energy = lp.scatter(x=[1, 2], y=registry.Quantity([1, 2], "keV"))
    assert list(energy.data(DataRole.Y).numeric().converted("J")) == [1.602176634e-16, 3.204353268e-16]
    registry.define("elementary_charge = 2 * coulomb = e")
    with pytest.raises(TypeError, match="unverified external unit"):
        lp.scatter(x=[1, 2], y=registry.Quantity([1, 2], "keV"))
    values = registry.Quantity([1, 2], "mm")
    registry.define("meter = 2 * second = m")
    with pytest.raises(TypeError, match="unverified external unit"):
        lp.scatter(x=[1, 2], y=values)


def test_external_identity_versions_and_producer_errors(monkeypatch):
    pint = pytest.importorskip("pint")
    u = pytest.importorskip("astropy.units")

    column = pytest.importorskip("astropy.table").Column([2**53 + 1, 2])
    with pytest.raises(lp.DataError, match="binary64"):
        lp.scatter(x=column, y=[1, 2])
    points = lp.scatter(x=[1, 2], y=[1, 2]).source_rows(column)
    assert points.data(DataRole.X).source_rows == (2**53 + 1, 2)

    class Impostor:
        @property
        def magnitude(self):
            raise AssertionError("impostor inspected")

        units = "mm"

    with pytest.raises(TypeError):
        lp.scatter(x=[0, 1], y=Impostor())
    with pytest.raises(TypeError, match="unverified external unit"):
        lp.scatter(x=[0, 1], y=[1, 2] * u.def_unit("mm", 2 * u.s))
    registry = pint.UnitRegistry()
    q = registry.Quantity([1, 2], "mm")
    with monkeypatch.context() as patch:
        patch.setattr(pint, "__version__", "0.0.0")
        with pytest.raises(TypeError, match=r"0\.24\.4 or 0\.26\.2"):
            lp.scatter(x=[0, 1], y=q)

    error = RuntimeError("producer failure")

    def fail(_):
        raise error

    monkeypatch.setattr(type(q), "magnitude", property(fail))
    with pytest.raises(RuntimeError) as raised:
        lp.scatter(x=[0, 1], y=q)
    assert raised.value is error


def test_pint_pandas_exact_key_storage_and_missing_values():
    pd = pytest.importorskip("pandas")
    pytest.importorskip("pint_pandas")
    key = ("run", "distance (cm)")
    frame = pd.DataFrame({
        ("run", "x"): [0, 1, 2],
        key: pd.Series([1, None, 3], dtype="pint[mm][Int64]"),
        ("run", "id"): pd.Series([2**53 + 1, None, 2], dtype="pint[m][UInt64]"),
    })
    y = lp.scatter(frame, x=lp.col["run", "x"], y=lp.col[key]).data(DataRole.Y)
    assert list(y) == [1., None, 3.]
    assert y.numeric().unit.expression == "mm"
    direct = lp.scatter(x=[1, 2, 3], y=frame[key].array)
    assert list(direct.data(DataRole.Y)) == [1., None, 3.]
    table = lp.table(frame, columns=[lp.col[key], lp.col["run", "id"]])
    assert table.table_field(0).source.selected_keys == (key, ("run", "id"))
    assert table.table_field(0).unit == "mm"
    assert table.table_field(0).measurement_unit == y.numeric().unit
    assert table.cell(0, 1).value == 2**53 + 1
    with pytest.raises(lp.DataError, match="binary64"):
        lp.scatter(frame, x=[1, 2, 3], y=lp.col["run", "id"])


@pytest.mark.parametrize("fmt", ["fits", "ascii.ecsv", "votable", "parquet"])
def test_astropy_real_serialized_units(tmp_path, fmt):
    u = pytest.importorskip("astropy.units")
    table = pytest.importorskip("astropy.table")
    if fmt == "parquet":
        pytest.importorskip("pyarrow")
    path = tmp_path / ("measurements." + fmt)
    table.QTable({
        "t": [1, 2], "distance": [10, 20] * u.mm,
        "flux": [1, 2] * u.mJy, "events": [3, 5] * u.ct, "orbit": [1, 2] * u.AU,
    }).write(path, format=fmt)
    for cls in (table.Table, table.QTable):
        actual = cls.read(path, format=fmt)
        plot = lp.scatter(actual, x="t", y="distance")
        y = plot.data(DataRole.Y).numeric()
        assert y.unit.expression == "mm" and list(y) == [10, 20]
        fields = lp.table(actual)
        assert fields.table_field(1).unit == "mm"
        assert fields.table_field(3).measurement_unit.same_representation("count")
        assert fields.table_field(4).measurement_unit.same_representation("au")
        flux = lp.scatter(actual, x="t", y="flux").data(DataRole.Y).numeric()
        assert list(flux.converted("W/m^2/Hz")) == [1e-29, 2e-29]


def test_arrow_parquet_field_metadata_and_unselected_columns(tmp_path):
    pa = pytest.importorskip("pyarrow")
    pq = pytest.importorskip("pyarrow.parquet")
    key = b"org.lichtung.plot.unit"
    schema = pa.schema([
        pa.field("t (s)", pa.int64(), metadata={b"units": b"kg"}),
        pa.field("distance", pa.float64(), metadata={key: b"v1:mm"}),
        pa.field("other", pa.float64(), metadata={key: b"v9:broken"}),
    ])
    source = pa.Table.from_arrays([[1, 2], [10, 20], [2, 4]], schema=schema)
    path = tmp_path / "measured.parquet"
    pq.write_table(source, path, row_group_size=1)
    for source in (source, pq.read_table(path)):
        plot = lp.scatter(source, x="t (s)", y="distance")
        assert plot.data(DataRole.Y).numeric().unit.expression == "mm"
        assert plot.data(DataRole.X).numeric().unit is None
        assert lp.table(source, columns=["distance"]).table_field(0).unit == "mm"
        matrix = lp.matrix(source, x_vars=lp.cols["t (s)", "distance"], y_vars=lp.cols["distance"])
        assert matrix.get_matrix_unit("distance").expression == "mm"
        assert matrix.get_matrix_unit("t (s)") is None
        recipe = matrix.get_recipe()
        rebound = recipe.build({recipe.bindings()[0].name: source})
        variables = rebound.data(DataRole.VARIABLES).value
        assert [v.key for v in variables.x_variables] == ["t (s)", "distance"]
        assert [v.key for v in variables.y_variables] == ["distance"]
        assert variables.y_variables[0].unit.expression == "mm"
        with pytest.raises(lp.DataError, match="other"):
            lp.scatter(source, x="t (s)", y="other")


def test_arrow_cf_epoch_precision_calendar_and_conflicts():
    pa = pytest.importorskip("pyarrow")

    def source(calendar, native=None):
        meta = {"units": "ns since 2000-01-01T01:00:00.000000001+01:00", "calendar": calendar}
        if native:
            meta["org.lichtung.plot.unit"] = native
        schema = pa.schema([
            pa.field("t", pa.int64(), metadata=meta),
            pa.field("p", pa.int64(), metadata={"units": "Pa"}),
        ], metadata={"Conventions": "CF-1.10"})
        return pa.Table.from_arrays([[0, 1], [2, 4]], schema=schema)

    plot = lp.scatter(source("proleptic_gregorian"), x="t", y="p")
    assert [t.unix_ns for t in plot.data(DataRole.X)] == [
        946684800000000001, 946684800000000002,
    ]
    assert plot.data(DataRole.Y).numeric().unit.expression == "Pa"
    with pytest.raises(lp.DataError, match="360_day"):
        lp.scatter(source("360_day"), x="t", y="p")
    with pytest.raises(lp.DataError, match="conflicting"):
        lp.scatter(source("gregorian", "v1:s"), x="t", y="p")


def test_arrow_cf_reference_and_closed_units_follow_selected_field_on_replay(tmp_path):
    pa = pytest.importorskip("pyarrow")
    pq = pytest.importorskip("pyarrow.parquet")
    from lichtung_plot.units import Quantity, UnitRegistry

    step = UnitRegistry.standard().define("gauge_step", Quantity(0.5, "mm")).parse("gauge_step")
    epoch = "ns since 2000-01-01T01:00:00.000000001+01:00"

    def series(ticks):
        fields = [
            pa.field("time", ticks.type, metadata={"units": epoch, "units_metadata": "leap_seconds: none"}),
            pa.field("gauge", pa.float64(), metadata={
                b"org.lichtung.plot.unit": step.to_arrow_metadata().encode(),
                b"third_party": b"\xff",
            }),
            pa.field("id", pa.uint64(), metadata={"org.lichtung.plot.unit": "v1:1"}),
            pa.field("unused", pa.int32(), metadata={"units": "clock"}),
        ]
        schema = pa.schema(fields, metadata={"Conventions": "ACDD-1.3, CF-1.12"})
        return pa.Table.from_arrays([ticks, [2., None, 6.], [1, 2**53 + 1, 3], [0, 1, 2]], schema=schema)

    source = series(pa.array([0., .5, 2.]))
    path = tmp_path / "gauge.parquet"
    pq.write_table(source, path, row_group_size=1)
    loaded = pq.read_table(path)
    table = lp.table(loaded, columns=["time", "gauge", "id"])
    assert table.table_field(0).cf_reference.units == epoch
    assert table.table_field(0).unit == epoch
    assert table.table_field(1).measurement_unit == step
    assert table.cell(1, 2).value == 2**53 + 1
    rebound = table.get_recipe().build({"data": loaded})
    assert rebound.table_field(0).cf_reference.units == epoch
    assert rebound.table_field(1).measurement_unit == step
    original = lp.scatter(loaded, x="time", y="gauge").source_rows("id")
    measured = loaded.append_column(
        pa.field("copy", pa.float64(), metadata={"org.lichtung.plot.unit": "v1:mm"}),
        loaded.column("gauge"),
    )
    wide = lp.scatter(measured, x="gauge", y=lp.cols["copy", "gauge"])
    x = wide.data(DataRole.X).numeric()
    assert x.unit == step and list(x) == [2., 2., None, None, 6., 6.]
    assert [x.source_slot(i) for i in range(6)] == [0, 0, 1, 1, 2, 2]
    assert original.data(DataRole.X).info.cf_reference.units == epoch
    assert original.data(DataRole.X).info.cf_reference.time_scale == "leap_seconds: none"
    assert original.data(DataRole.X).source_rows == (1, 2**53 + 1, 3)
    assert original.data(DataRole.X).axis().get_instant()[1].unix_ns == 946684800000000002
    assert list(original.data(DataRole.Y).numeric().converted("mm")) == [1., None, 3.]
    saved = original.get_recipe()
    replacement = series(pa.array([0, None, 2**53 + 1], type=pa.uint64()))
    restored = saved.build({saved.bindings()[0].name: replacement})
    assert restored.data(DataRole.Y).numeric().unit == step
    clock = restored.data(DataRole.X).axis().get_instant()
    assert clock.cf_reference.units == epoch
    assert clock[1] is None and clock[2].unix_ns == 946684800000000001 + 2**53 + 1
    assert restored.data(DataRole.X).source_rows == (1, 2**53 + 1, 3)


def test_shared_pint_parents_and_long_chains():
    pint = pytest.importorskip("pint")
    registry = pint.UnitRegistry()
    registry.define("lab_step = 2 * mm")
    registry.define("lab_left = 2 * lab_step")
    registry.define("lab_right = 3 * lab_step")

    def measured(name):
        values = registry.Quantity([1, 2], name)
        return lp.scatter(x=[0, 1], y=values).data(DataRole.Y).numeric()

    assert list(measured("lab_left*lab_right").converted("mm^2")) == [24, 48]
    parent = "lab_step"
    for i in range(65):
        name = "laboratory_" + "z" * 85 + str(i)
        registry.define(f"{name} = 1 * {parent}")
        parent = name
    assert list(measured(parent).converted("mm")) == [2, 4]
    registry.define("lab_step = 1 * lab_left")
    with pytest.raises(TypeError, match="unverified"):
        measured("lab_left")
