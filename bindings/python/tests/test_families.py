"""Public constructor consumers, not a family-by-container transport matrix."""

import xml.etree.ElementTree as ET

import lichtung_plot as lp
import pytest

SVG = "{http://www.w3.org/2000/svg}"


def test_numeric_looking_conditions_keep_the_input_category_order():
    from lichtung_plot.elements import ElementRole

    np = pytest.importorskip("numpy")
    plot = lp.trajectory(
        x=np.array(["30", "10", "20"]),
        y=[2, 1, 3],
        group=["g"] * 3,
        gaps="break",
    ).source_rows([8, 5, 9])
    frame = plot.render_for_picking()
    (line,) = (e for e in frame.elements if e.role == ElementRole.LINE)
    assert line.source_rows == (8, 5, 9)


def test_beeswarm_optional_and_fixed_colors_do_not_train_color_guides(tmp_path):
    pd = pytest.importorskip("pandas")
    fixed = lp.Color.hex("#1D457980")
    frame = pd.DataFrame({
        "category": ["A", "A", "B"],
        "value": [0., 1., 2.],
        "#1D4579": [0., 50., 100.],
    })

    def marks(owner, name, mapped=False):
        assert isinstance(owner, lp.plots.Beeswarm)
        path = tmp_path / name
        owner.size(800, 500).svg(path, preserve_text=True)
        root = ET.parse(path.with_suffix(".svg")).getroot()
        assert len(list(root.iter(f"{SVG}linearGradient"))) == int(mapped)
        points = list(root.iter(f"{SVG}circle"))
        assert len(points) == 3
        return points

    plain = lp.beeswarm(frame, category="category", value="value", color=None)
    colored = lp.beeswarm(frame, category="category", value="value", color=fixed)
    numeric = lp.beeswarm(frame, category="category", value="value", color="#1D4579")
    assert len({p.get("fill") for p in marks(plain, "plain")}) == 1
    for point in marks(colored, "fixed"):
        assert point.get("fill") == "#1D4579"
        assert float(point.get("fill-opacity")) == 128 / 255
    assert len({p.get("fill") for p in marks(numeric, "numeric", True)}) == 3
    with pytest.raises(lp.DataError, match="numeric color binding"):
        plain.color_label("Undefined").preflight()
    with pytest.raises((KeyError, lp.DataError)):
        lp.beeswarm(frame, category="category", value="value", color="#123456")
