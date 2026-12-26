"""Python value identity and ownership at the alpha binding boundary."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole, UnavailableKey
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


def _wide_line(key):
    pd = pytest.importorskip("pandas")
    source = pd.DataFrame(
        [[0.0, 1.0, 2.0]], columns=pd.Index(["x", key, "B"], dtype=object)
    )
    return lp.line(source, x="x", y=lp.cols[key, "B"])


def test_independent_nan_cannot_match_a_captured_nested_key():
    plot = _wide_line(("site", float("nan")))
    captured = plot.data(DataRole.GROUP)[0]
    assert isinstance(captured[1], UnavailableKey)

    def supplied(key):
        plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=[key, "B"]))
        return plot.get_line_alpha().get_keyed()[0].columns[0].values[0]

    assert supplied(captured) == captured
    other = supplied(("site", float("nan")))
    assert isinstance(other[1], UnavailableKey) and other != captured
    # A captured column identity cannot serve as a discrete plotting category.
    with pytest.raises(lp.DataError, match="unavailable category key"):
        plot.preflight()


def test_column_alpha_matches_typed_tuple_keys_even_when_python_equates_them():
    plot = _wide_line(("site", 1))
    plot.line_alpha(
        Alpha.columns([0.25, 0.75], column_key=[("site", 1), "B"])
    ).preflight()
    plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=[("site", 1.0), "B"]))
    with pytest.raises(lp.DataError, match="no value for actual raw unit"):
        plot.preflight()
