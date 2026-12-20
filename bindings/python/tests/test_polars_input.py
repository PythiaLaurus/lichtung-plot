"""Installed-wheel consumers of genuine Polars C streams and exact row IDs."""

import gc
import math
from pathlib import Path
import weakref
from xml.etree import ElementTree

import polars as pl
import pytest

from lichtung_plot import DataError, scatter
from lichtung_plot.data import DataRole


def test_chunked_slice_snapshot_survives_series_release_and_keeps_aligned_domain():
    x = pl.concat(
        [
            pl.Series("Exposure", [-7.0, None, float("nan"), -0.0]),
            pl.Series("Exposure", [0.0, 2.5, None, 9.0]),
        ],
        rechunk=False,
    ).slice(1, 6)
    y = pl.Series("Response", [0.0, 1.0, 2.0, 3.0, 4.0, 5.0])
    assert x.n_chunks() >= 2
    x_ref, y_ref = weakref.ref(x), weakref.ref(y)
    plot = scatter(x=x, y=y).size(640, 480)
    del x, y
    gc.collect()
    assert x_ref() is None and y_ref() is None

    captured_x = plot.data(DataRole.X)
    captured_y = plot.data(DataRole.Y)
    assert captured_x.info.domain == captured_y.info.domain
    assert captured_x[0] is None and not captured_x.is_valid(0)
    assert math.isnan(captured_x[1]) and captured_x.is_valid(1)
    assert math.copysign(1.0, captured_x[2]) == -1.0 and captured_x.is_valid(2)
    assert math.copysign(1.0, captured_x[3]) == 1.0 and captured_x.is_valid(3)
    assert captured_x[4] == 2.5
    assert captured_x[5] is None and not captured_x.is_valid(5)
    assert list(captured_y) == [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]

    native = scatter(
        x=[None, float("nan"), -0.0, +0.0, 2.5, None],
        y=[0, 1, 2, 3, 4, 5],
    ).x_label("Exposure").y_label("Response").size(640, 480)
    svg = plot.encode("svg", preserve_text=True)
    assert svg == native.encode("svg", preserve_text=True)
    assert b">Exposure</text>" in svg and b">Response</text>" in svg

    for categories, expected in [
        (pl.Series(["A", "B"]), "K"),
        (pl.Series("Cohort", ["A", "B"]), "Cohort"),
    ]:
        chart = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).point_color(
            categories=categories, name="K"
        )
        props = chart.element_properties(chart.element_ref()).point_color
        assert props.category_values.name == expected
        assert expected in [
            "".join(node.itertext())
            for node in ElementTree.fromstring(
                chart.encode("svg", preserve_text=True)
            ).iter("{http://www.w3.org/2000/svg}text")
        ]


def test_uint64_ids_are_not_rounded_and_uint128_overflow_is_atomic(tmp_path: Path):
    plot = scatter(
        x=pl.Series("Exposure", [0.0, float("inf")]),
        y=pl.Series("Response", [2.0, 3.0]),
    )
    # These become duplicates if an importer rounds through binary64 first.
    exact = pl.Series("identity", [2**53, 2**53 + 1], dtype=pl.UInt64)
    assert plot.source_rows(exact) is plot
    for invalid in [
        pl.Series("identity", [2**53 + 1, 2**53 + 1], dtype=pl.UInt64),
        pl.Series("identity", [2**100, 1], dtype=pl.UInt128),
    ]:
        with pytest.raises(DataError):
            plot.source_rows(invalid)
    # After both rejected replacements, the original native diagnostic identity
    # must still be the exact second ID, not the positional slot or a rounded ID.
    with pytest.raises(DataError, match=rf"source row {2**53 + 1}\b"):
        plot.svg(tmp_path / "exact-diagnostic")
    assert not (tmp_path / "exact-diagnostic.svg").exists()
