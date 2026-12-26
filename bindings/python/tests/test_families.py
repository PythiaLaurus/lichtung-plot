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


def test_waterfall_break_splits_paint_without_splitting_the_contribution():
    from lichtung_plot.coordinates import AxisInterval
    from lichtung_plot.elements import ElementRole, MemberKey
    from lichtung_plot.stats import WaterfallField

    plot = (
        lp.waterfall(category=["a", "b", "c"], base=1.0, delta=[9.0, -5.0, 95.0])
        .source_rows([72, 83, 19])
        .terminal_total(False)
        .x_limits(0.8, 126.0)
        .x_scale("log10")
    )
    continuous = plot.render_for_picking()
    first, _, last = (
        e.visible_bounds for e in continuous.elements if e.role == ElementRole.BAR
    )
    assert 2 * first.width == pytest.approx(last.left + last.width - first.left, abs=0.002)

    frame = plot.x_breaks([AxisInterval.open(4.0, 6.0)]).render_for_picking()
    bars = [e for e in frame.elements if e.role == ElementRole.BAR]
    assert [e.source_rows for e in bars] == [(72,), (83,), (19,)]
    result = plot.stat_result()
    assert list(result.values(WaterfallField.END)) == [10.0, 5.0, 100.0]
    members = result.members(WaterfallField.END)[-1].entries[0].members
    assert [m.row_id for m in members] == [72, 83, 19]
    assert frame.project(5.0, "a") is None
    left, y = frame.project(4.0, "a")
    right, _ = frame.project(6.0, "a")
    assert not frame.hit_test((left + right) / 2, y)
    for value in (2.0, 8.0):
        (hit,) = frame.hit_test(*frame.project(value, "a"))
        assert hit.source_rows == (72,)
        assert hit.element.member_key == MemberKey.stage("a")
    (connector,) = (e for e in frame.elements if e.role == ElementRole.CONNECTOR)
    assert connector.source_rows == (72,)


@pytest.mark.parametrize("encoding", ["width", "area"])
def test_stage_funnel_requires_a_proportional_axis(encoding):
    from lichtung_plot.coordinates import AxisInterval, AxisScale

    def funnel():
        return lp.stage_funnel(stage=["a", "b"], value=[10.0, 4.0], encoding=encoding)

    for plot in (
        funnel().x_scale(AxisScale.asinh(0.2)),
        funnel().x_breaks([AxisInterval.open(-0.1, 0.1)]),
    ):
        with pytest.raises(lp.DataError, match="stage_funnel.*linear"):
            plot.render_for_picking()


def test_stage_funnel_zero_area_keeps_its_label_and_original_ratio():
    plot = lp.stage_funnel(
        stage=["first", "empty", "last"], value=[100.0, 0.0, 60.0], encoding="area"
    ).x_limits(-0.6, 0.6)
    result = plot.stat_result()
    assert list(result.area_shares) == [0.625, 0.0, 0.375]
    assert result.heights[1] == 0.0
    assert b">Empty<" in plot.render_for_picking().output.encode("svg", preserve_text=True)
