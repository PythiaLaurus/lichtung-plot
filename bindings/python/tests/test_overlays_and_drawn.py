"""Facet assignments on independently supplied observations."""

import lichtung_plot as lp
import pandas as pd
import pytest
from lichtung_plot import DataError
from lichtung_plot.layout import PanelPath


def test_overlay_split_resolves_columns_on_the_overlay_source() -> None:
    pred = pd.DataFrame(
        {"site": ["A", "A", "B", "B"], "t": [0.0, 1.0] * 2, "y": [1.0, 3.0] * 2}
    )
    obs = pd.DataFrame({"obs_site": ["B", "A"], "t": [0.5, 0.5], "y": [2.4, 1.6]})
    p = lp.line(pred, x="t", y="y").facet_column("site")
    q = lp.scatter(obs, x="t", y="y").source_rows([17, 42])
    with pytest.raises(DataError, match="overlaid plot"):
        p.copy().overlay(q, split="site")
    frame = p.overlay(q, split="obs_site").render_for_picking()
    points = [e for e in frame.elements if e.source_rows is not None]
    assert len(points) == 2
    for site, row in [("A", 42), ("B", 17)]:
        (point,) = [e for e in points if e.panel == PanelPath.root().facet(site)]
        assert point.source_rows == (row,)
