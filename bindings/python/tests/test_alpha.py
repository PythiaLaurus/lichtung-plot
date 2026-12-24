"""Python value identity and ownership at the alpha binding boundary."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole
from lichtung_plot.scales import Alpha, AlphaMapping


def test_categorical_alpha_separates_python_equal_keys():
    mapping = AlphaMapping.categorical([(True, 0.25), (1, 0.75)])
    assert [(type(k), a) for k, a in mapping.get_categorical()] == [
        (bool, 0.25),
        (int, 0.75),
    ]


def test_alpha_owns_coefficients_before_calling_the_mapper():
    np = pytest.importorskip("numpy")
    quality = np.array([0.25])

    def change_source(value):
        quality[0] = 0.75
        return value

    plot = lp.scatter(x=[0.0], y=[1.0])
    plot.point_alpha(quality, continuous=((0.0, 1.0), change_source))
    assert quality[0] == 0.75
    assert plot.get_point_alpha().values.values == (0.25,)


def test_mapper_exception_survives_reentry_and_invalid_column_scope():
    plot = lp.scatter(x=[0.0], y=[1.0])
    original = LookupError("mapper failed")

    def fail(value):
        plot.title("Inner edit")
        raise original

    with pytest.raises(LookupError) as raised:
        plot.point_alpha(
            Alpha.columns([0.5], column_key=[0]), continuous=((0.0, 1.0), fail)
        )
    assert raised.value is original
    assert plot.get_title() == lp.Text("Inner edit")


def test_equal_supplier_header_does_not_replace_the_main_field():
    pd = pytest.importorskip("pandas")
    main = pd.DataFrame({17: [0.0], "y": [2.0], "arm": ["A"]})
    aux = pd.DataFrame({17.0: [0.3], "id": ["A"]})
    plot = lp.line(main, x=lp.col[17], y="y", group="arm")
    plot.line_alpha(Alpha.keyed(lp.col[17.0], keys=[("group", "id")], data=aux))
    (x,) = plot.data(DataRole.X).members(0).entries
    coefficient, _ = plot.data(DataRole.LINE_ALPHA).members(0).entries
    assert type(x.field_key) is int and x.field_key == 17
    assert type(coefficient.field_key) is float and coefficient.field_key == 17.0


def test_independent_nan_cannot_match_a_captured_nested_key():
    pd = pytest.importorskip("pandas")
    key = ("site", float("nan"))
    source = pd.DataFrame(
        [[0.0, 1.0, 2.0]], columns=pd.Index(["x", key, "B"], dtype=object)
    )
    plot = lp.line(source, x="x", y=lp.cols[key, "B"])
    captured = plot.data(DataRole.GROUP)[0]
    plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=[captured, "B"])).preflight()
    plot.line_alpha(
        Alpha.columns([0.25, 0.75], column_key=[("site", float("nan")), "B"])
    )
    with pytest.raises(lp.DataError, match="no value for actual raw unit"):
        plot.preflight()
