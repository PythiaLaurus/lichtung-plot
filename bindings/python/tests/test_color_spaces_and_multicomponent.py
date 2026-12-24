"""Python-binding multi-component color extraction (pandas NaN vs nullable Float64)
and component-addressed guide callback formatting.
"""

from __future__ import annotations

from xml.etree import ElementTree

import numpy as np
import pandas as pd
import pytest

import lichtung_plot as lp
from lichtung_plot import DataError, NumericFormat
from lichtung_plot.data import CategoryValues
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ComponentColorScale, ScaleChannel, ScaleRef


def test_component_color_rejects_a_present_nan_but_excludes_a_masked_pair() -> None:
    lut_2x3 = [
        [(0, 0, 0), (255, 0, 0), (255, 255, 0)],
        [(0, 0, 255), (255, 0, 255), (255, 255, 255)],
    ]
    bi_df = ComponentColorScale.table(lut_2x3, sampling="cells", shape="circle")
    obs_nan = pd.DataFrame(
        {
            "east": [1.0, 2.0, 3.0],
            "north": [10.0, 20.0, 15.0],
            "temperature": [0.0, 1.0, 999.0],
            "humidity": [0.0, 1.0, float("nan")],
        }
    )
    with pytest.raises(DataError, match="finite"):
        lp.scatter(obs_nan, x="east", y="north").point_color(
            components=("temperature", "humidity"), scale=bi_df
        ).render()
    obs = pd.DataFrame(
        {
            "east": [1.0, 2.0, 3.0],
            "north": [10.0, 20.0, 15.0],
            "temperature": [0.0, 1.0, 999.0],
            "humidity": pd.Series([0.0, 1.0, None], dtype="Float64"),
        }
    )
    ref = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_COLOR)
    p = (
        lp.scatter(obs, x="east", y="north")
        .point_color(components=("temperature", "humidity"), scale=bi_df)
        .numeric_format(
            NumericFormat.value_function(lambda ctx: f"RH={ctx.format_builtin()}%"),
            target="color_label",
            owner=ref.component(1),
        )
    )
    svg_guide = p.encode("svg", preserve_text=True).decode("utf-8")
    assert "RH=0.00%" in svg_guide and "RH=1.00%" in svg_guide
    # Joint valid-tuple excluded (999.0, None): no guide label shows it.
    guide_texts = [
        "".join(node.itertext())
        for node in ElementTree.fromstring(svg_guide).iter("{http://www.w3.org/2000/svg}text")
    ]
    assert not any("999" in text for text in guide_texts)


def test_publish_categorical_color_keys_and_reuse_the_chart_with_new_groups(tmp_path) -> None:
    import polars as pl
    from lichtung_plot.recipe import Recipe

    def groups():
        return lp.scatter(x=[0., 1.], y=[2., 3.])

    frame = pd.DataFrame({"east": [0., 1.], "north": [2., 3.], "site": ["A", "B"]})
    cases = [
        (groups(), ["A", "B"], "K"),
        (groups(), np.array(["A", "B"]), "K"),
        (groups(), pd.Series(["A", "B"]), "K"),
        (groups(), pl.Series(["A", "B"]), "K"),
        (groups(), pd.Series(["A", "B"], name="Cohort"), "Cohort"),
        (groups(), pl.Series("Batch", ["A", "B"]), "Batch"),
        (groups(), CategoryValues("Material", ["A", "B"]), "Material"),
        (lp.scatter(frame, x="east", y="north"), "site", "site"),
    ]

    def publish(chart, stem):
        path = tmp_path / f"{stem}.svg"
        chart.svg(path, preserve_text=True)
        return {node.text for node in ElementTree.parse(path).findall(".//{*}text")}

    for i, (chart, categories, expected) in enumerate(cases):
        chart.point_color(categories=categories, name="K")
        assert chart.element_properties(chart.element_ref()).point_color.category_values.name == expected
        words = publish(chart, i)
        assert {expected, "A", "B"} <= words
        assert ("K" in words) == (expected == "K")

    recipe = tmp_path / "cohorts.toml"
    cases[0][0].recipe(recipe)
    rebuilt = Recipe.read(recipe).build(
        {"x": [1., 2.], "y": [3., 4.], "point_color": ["control", "treated"]}
    )
    words = publish(rebuilt, "rebound")
    assert {"K", "Control", "Treated"} <= words
    assert {"A", "B"}.isdisjoint(words)
