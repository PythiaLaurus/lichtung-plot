"""Facet assignments on independently supplied observations."""

import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot import DataError


def test_overlay_split_resolves_columns_on_the_overlay_source() -> None:
    pred = pd.DataFrame(
        {
            "site": ["A", "A", "A", "B", "B", "B"],
            "t": [0.0, 1.0, 2.0, 0.0, 1.0, 2.0],
            "y": [10.0, 15.0, 20.0, 18.0, 22.0, 28.0],
        }
    )
    obs = pd.DataFrame(
        {
            "obs_site": ["A", "A", "B"],
            "t": [0.5, 1.5, 1.0],
            "y": [12.0, 16.0, 24.0],
        }
    )
    p = lp.line(data=pred, x="t", y="y").facet_column("site")
    q = lp.scatter(data=obs, x="t", y="y")
    with pytest.raises(DataError, match="overlaid plot"):
        p.copy().overlay(q, split="site")
    p.overlay(q, split="obs_site")
