"""Public constructor consumers, not a family-by-container transport matrix."""

import lichtung_plot as lp
import pytest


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


def test_beeswarm_distinguishes_a_hex_column_name_from_a_fixed_color():
    from lichtung_plot.data import DataRole
    from lichtung_plot.elements import ElementRole

    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({"group": ["A", "B"], "y": [0, 1], "#1D4579": [8, 13]})
    mapped = lp.beeswarm(frame, category="group", value="y", color="#1D4579")
    assert list(mapped.data(DataRole.COLOR).numeric()) == [8, 13]

    ink = lp.Color.hex("#1D457980")
    fixed = lp.beeswarm(frame, category="group", value="y", color=ink)
    (points,) = fixed.elements(parent=fixed.elements()[0], role=ElementRole.POINT)
    assert fixed.element_properties(points).point_color.color == ink
    assert all(r.role != DataRole.COLOR for r in fixed.data_roles())
