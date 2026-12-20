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
from lichtung_plot.text import TextTarget


def test_22a_bivariate_lut_circle_combine_alpha_and_2d_guide() -> None:
    lut_2x3 = [
        [(0, 0, 0), (255, 0, 0), (255, 255, 0)],
        [(0, 0, 255), (255, 0, 255), (255, 255, 255)],
    ]
    bi_df = ComponentColorScale.table(lut_2x3, sampling="cells", shape="circle")

    # Present float64 NaN (not a true null mask) MUST fail validation rather than masquerading as missing!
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

    # Nullable Float64 column with true null mask trains joint valid-tuple domains [0, 1] x [0, 1]
    # and independent second-axis guide formatting (`owner=ScaleRef.component(1)`)!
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
    assert ">temperature</text>" in svg_guide and ">humidity</text>" in svg_guide
    # First axis must NOT get the RH= formatter!
    assert svg_guide.count("RH=") == 2

    # The chosen interior tick belongs to the first component only, on
    # either a square key or three separate ramps.
    from lichtung_plot.scales import ContinuousColorScale

    base = ContinuousColorScale.sequential()
    for n in (2, 3):
        combined = ComponentColorScale.combine(
            [base.with_ticks([0., 0.375, 1.])] + [base] * (n - 1)
        )
        plot = lp.scatter(x=[1., 2.], y=[2., 4.]).size(790, 500)
        plot.point_color(components=[[0., 1.]] * n, scale=combined)
        root = ElementTree.fromstring(plot.encode("svg", preserve_text=True))
        assert [node.text for node in root.findall(".//{*}text")].count("0.375") == 1
        if n == 3:
            assert len(root.findall(".//{*}linearGradient")) == 3
        # Both the square key and the separate ramps preserve narrow bins.
        bins = ContinuousColorScale.binned([0., 0.25, 0.28, 1.]).with_ticks([0., 1.])
        plot.point_color(
            components=[[0., 1.]] * n,
            scale=ComponentColorScale.combine([bins] + [base] * (n - 1)),
        )
        root = ElementTree.fromstring(plot.encode("svg", preserve_text=True))
        intervals = set()
        for tile in root.findall(".//{*}polygon"):
            xs = [float(pt.split(",")[0]) for pt in tile.get("points").split()]
            intervals.add((min(xs), max(xs)))
        widths = [b - a for a, b in sorted(intervals)]
        assert [w / sum(widths) for w in widths] == pytest.approx([0.25, 0.03, 0.72], abs=0.0001)

    # An authored color title reaches each component heading; None hides all
    # headings and releases their rows, while an empty string keeps a blank line.
    titled = p.copy().color_label("Configured")
    assert titled.encode("svg", preserve_text=True).decode("utf-8").count(
        ">Configured</text>"
    ) == 2
    omitted = p.copy().color_label(None)
    omitted_svg = omitted.encode("svg", preserve_text=True).decode("utf-8")
    assert ">Configured</text>" not in omitted_svg
    assert ">temperature</text>" not in omitted_svg and ">humidity</text>" not in omitted_svg
    assert omitted.get_color_label() is not None
    hidden_metrics = omitted.render().text_metrics(TextTarget.scale_title(ref.component(0)))
    assert hidden_metrics.is_hidden and hidden_metrics.visible_bounds is None
    blank_metrics = p.copy().color_label("").render().text_metrics(
        TextTarget.scale_title(ref.component(0))
    )
    assert not blank_metrics.is_hidden and blank_metrics.line_count == 1

    # Python point_color naming: unnamed array inputs use name=, while named
    # CategoryValues, Series and selected table columns retain their own names.
    frame = pd.DataFrame({
        "east": [0.0, 1.0], "north": [2.0, 3.0], "site": ["A", "B"],
    })
    cases = [
        (lp.scatter(x=[0.0, 1.0], y=[2.0, 3.0]), ["A", "B"], "K", "K"),
        (lp.scatter(x=[0.0, 1.0], y=[2.0, 3.0]), np.array(["A", "B"]), "K", "K"),
        (
            lp.scatter(x=[0.0, 1.0], y=[2.0, 3.0]),
            pd.Series(["A", "B"]),
            "K",
            "K",
        ),
        (
            lp.scatter(x=[0.0, 1.0], y=[2.0, 3.0]),
            pd.Series(["A", "B"], name="Cohort"),
            "Cohort",
            "Cohort",
        ),
        (
            lp.scatter(x=[0.0, 1.0], y=[2.0, 3.0]),
            CategoryValues("Material", ["A", "B"]),
            "Material",
            "Material",
        ),
        (lp.scatter(frame, x="east", y="north"), "site", "site", "Site"),
    ]
    for chart, categories, expected, title in cases:
        chart.point_color(categories=categories, name="K")
        props = chart.element_properties(chart.element_ref()).point_color
        assert props.kind == "categorical"
        assert props.category_values.name == expected
        texts = [
            "".join(node.itertext())
            for node in ElementTree.fromstring(
                chart.encode("svg", preserve_text=True)
            ).iter("{http://www.w3.org/2000/svg}text")
        ]
        assert title in texts, (title, texts)

    rebuilt = lp.scatter(x=[0.0, 1.0], y=[2.0, 3.0]).point_color(
        categories=["A", "B"], name="K"
    ).get_recipe().build({"x": [0.0, 1.0], "y": [2.0, 3.0], "point_color": ["A", "B"]})
    rebuilt_texts = [
        "".join(node.itertext())
        for node in ElementTree.fromstring(
            rebuilt.encode("svg", preserve_text=True)
        ).iter("{http://www.w3.org/2000/svg}text")
    ]
    assert "K" in rebuilt_texts
