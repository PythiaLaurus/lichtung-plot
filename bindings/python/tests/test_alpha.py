"""Alpha declarations, original scopes and borrow-free binding-time mappers."""

import math
import xml.etree.ElementTree as ET

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.scales import Alpha

SVG = "{http://www.w3.org/2000/svg}"


def strokes(plot):
    root = ET.fromstring(plot.encode("svg"))
    return [
        float(node.get("stroke-opacity"))
        for node in root.iter(f"{SVG}polyline") if node.get("stroke-opacity") is not None
    ]


def test_alpha_mapping_preserves_raw_keys_and_dispatches_continuous_forms():
    from lichtung_plot.scales import AlphaMapping

    categorical = AlphaMapping.categorical([(True, .1), (1, .2), ("1", .3)])
    assert [(type(key), key, alpha) for key, alpha in categorical.get_categorical()] == [
        (bool, True, .1), (int, 1, .2), (str, "1", .3),
    ]
    table = [(0., 0.), (.25, .25), (.5, .5), (.75, .75), (1., 1.)]
    assert AlphaMapping.continuous((0, 1), table).get_continuous() == (
        (0., 1.), tuple(table),
    )
    with pytest.raises(TypeError):
        AlphaMapping.continuous((0, 1), table, samples=())
    calls = []
    AlphaMapping.continuous((0, 1), lambda value: calls.append(value) or value)
    assert calls

    # A zero-opacity sample keeps the mapped fill. Only its legend slot
    # receives a visible, unfilled frame.
    plot = lp.scatter(x=[0., 1., 2.], y=[1., 3., 2.]).point_alpha(
        [0., .5, 1.], continuous=((0., 1.), lambda value: value),
    ).legend("visible", position="outside_bottom_left").size(780, 420)
    root = ET.fromstring(plot.encode("svg"))
    zero = [n for n in root.iter(f"{SVG}circle") if float(n.get("fill-opacity", 1)) == 0]
    assert len(zero) == 2
    frame, = [
        n for n in root.iter(f"{SVG}polygon")
        if float(n.get("fill-opacity", 1)) == 0 and float(n.get("stroke-width", 0)) > 0
    ]
    assert float(frame.get("stroke-opacity", 1)) > 0
    sample = max(zero, key=lambda n: float(n.get("cy")))
    corners = [tuple(map(float, pair.split(","))) for pair in frame.get("points").split()]
    for name, coords in zip(("cx", "cy"), zip(*corners)):
        assert min(coords) < float(sample.get(name)) < max(coords)


def test_alpha_mapping_continuous_mapper_lifetime_and_original_exception():
    import gc
    import weakref
    from lichtung_plot.scales import AlphaMapping

    class Mapper:
        def __call__(self, value):
            return value

    mapper = Mapper()
    mapping = AlphaMapping.continuous((0, 1), mapper, samples=[.125])
    assert mapping.get_continuous() is not None
    ref = weakref.ref(mapper)
    del mapper
    gc.collect()
    assert ref() is None

    original = LookupError("mapper failed")

    def fail(value):
        raise original

    with pytest.raises(LookupError) as raised:
        AlphaMapping.continuous((0, 1), fail)
    assert raised.value is original


def test_mappers_see_owned_inputs_and_original_errors_precede_native_and_stale_errors():
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    plot = lp.line(
        x=[0.0, 1.0], y=[1.0, 2.0], hue=["h", "h"], group=["g", "g"],
    ).legend("hidden")
    selector = pd.DataFrame({"hk": ["h"], "gk": ["g"]})
    q = np.array([0.5])

    def mutate_sources(value):
        q[:] = 0.9
        selector["hk"] = ["changed"]
        selector["gk"] = ["changed"]
        return 83 / 255 if value <= 0.5 else 171 / 255

    plot.line_alpha(
        Alpha.keyed(q, keys=[("hue", "hk"), ("group", "gk")], data=selector),
        continuous=((0.0, 1.0), mutate_sources),
    )
    assert strokes(plot) == [83 / 255]
    keys, values = plot.get_line_alpha().get_keyed()
    assert tuple(column.key for column in keys.columns) == ("hue", "group")
    assert tuple(keys.get("hue")) == ("h",)
    assert tuple(keys.get("group")) == ("g",)
    assert tuple(values.get_numeric_source()) == (0.5,)

    owner = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).legend("hidden")
    owner.point_alpha(fixed=71 / 255)
    original = LookupError("original mapper exception")
    failed_calls = []

    def fail(value):
        failed_calls.append(value)
        owner.title("Inner edit survives failure")
        raise original

    with pytest.raises(LookupError) as raised:
        # Missing expansion is a later producer error; it must not mask the PyErr.
        owner.point_alpha(
            Alpha.columns([0.5], column_key=[0]), continuous=((0.0, 1.0), fail),
        )
    assert raised.value is original and len(failed_calls) == 1
    assert owner.get_title() == lp.Text("Inner edit survives failure")

    def reenter(value):
        owner.title("Inner edit survives stale candidate")
        return 200 / 255

    with pytest.raises(RuntimeError, match="stale"):
        owner.point_alpha([0.5, 0.5], continuous=((0.0, 1.0), reenter))
    assert owner.get_title() == lp.Text("Inner edit survives stale candidate")
    assert owner.get_point_alpha().get_fixed() == 71 / 255


def test_alpha_columns_bind_original_named_keys_and_independent_source_once():
    pd = pytest.importorskip("pandas")
    # Distinguish an exact large integer and a tuple key from display aliases
    # and from the positions of those keys in either source.
    a, b = 2**180 + 1, ("group", "B")
    frame = pd.DataFrame({"x": [0., 1.], a: [1., 2.], b: [3., 4.]})
    plot = lp.line(frame, x="x", y=lp.cols[b, a]).legend("hidden")
    supplied = pd.DataFrame({"quality": [0.25, 0.75], "keys": [a, b]})
    calls = []

    def map_alpha(value):
        calls.append(value)
        return value

    plot.line_alpha(
        Alpha.columns("quality", column_key="keys", data=supplied),
        continuous=((0., 1.), map_alpha),
    )
    samples = [0., 0.25, 0.5, 0.75, 1.]
    assert calls == samples
    # Explicit None must not fall back to the host's valid numeric x column.
    with pytest.raises(TypeError, match="requires a data source"):
        plot.line_alpha(Alpha.columns("x", column_key=[a, b], data=None))
    supplied["keys"] = ["different", "keys"]
    supplied["quality"] = [0., 0.]
    frame.columns = ["x", "different", "keys"]
    saved = plot.get_line_alpha()
    keys, values = saved.get_keyed()
    assert tuple(keys.columns[0].values) == (a, b)
    assert keys.columns[0].values.name == "keys"
    assert values.values == (0.25, 0.75)
    assert values.name == values.get_numeric_source().name == "quality"
    assert values.get_mapping().get_continuous() == (
        (0., 1.), tuple((value, value) for value in samples)
    )
    assert strokes(plot) == [0.75, 0.25]

    # The same captured mapping must follow the keys on a differently ordered plot.
    fresh = pd.DataFrame({"x": [0., 1.], a: [1., 2.], b: [3., 4.]})
    independent = lp.line(fresh, x="x", y=lp.cols[a, b]).legend("hidden").line_alpha(saved)
    assert strokes(independent) == [0.25, 0.75]
    assert calls == samples


def test_direct_named_wide_and_independent_positional_selectors():
    pd = pytest.importorskip("pandas")
    np = pytest.importorskip("numpy")
    pl = pytest.importorskip("polars")
    a, b = 2**80 + 1, ("group", "B")
    frame = pd.DataFrame([[1., 3.], [2., 4.]], columns=pd.Index([a, b], dtype="object"))
    supplier = pd.DataFrame({"target": [b, a], "opacity": [.25, .75]})
    plot = lp.line(x=pl.Series("x", [0., 1.]), y=frame).legend("hidden")
    assert list(plot.data(DataRole.GROUP)) == [a, b, a, b]
    assert plot.data(DataRole.Y).members(1).entries[0].field_key == b
    plot.line_alpha(Alpha.columns("opacity", column_key="target", data=supplier))
    assert strokes(plot) == [.75, .25]

    # The selector table is much narrower and has its own unrelated names.
    matrix = np.array([[0., 0., 1., 3.], [1., 0., 2., 4.]])
    plot = lp.line(matrix, x=0, y=lp.cols[3, 2]).legend("hidden")
    supplier = pd.DataFrame({"target": [2, 3], "opacity": [.25, .75]})
    plot.line_alpha(Alpha.columns("opacity", column_key="target", data=supplier))
    keys, _ = plot.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [2, 3]
    assert strokes(plot) == [.75, .25]


def test_independent_alpha_keeps_main_capture_and_actual_supplier_fields():
    pd = pytest.importorskip("pandas")
    field = ("treatment", 2**80 + 1)
    main = pd.DataFrame([[0., 1., "A"], [1., 2., "A"], [0., 3., "B"], [1., 4., "B"]],
                        columns=pd.Index([17, "y", field], dtype="object"))
    aux = pd.DataFrame([[.75, "B"], [.25, "A"]], columns=pd.Index([17.0, "hk"], dtype="object"))
    plot = lp.line(main, x=lp.col[17], y="y", group=lp.col[field]).size(1000, 700)
    plot.line_alpha(Alpha.keyed(lp.col[17.0], keys=[(lp.col[field], "hk")], data=aux))

    # Python equality alone cannot distinguish the two tables' 17 and 17.0.
    main_key = plot.data(DataRole.X).members(0).entries[0].field_key
    assert type(main_key) is int and main_key == 17
    coefficient, key = plot.data(DataRole.LINE_ALPHA).members(0).entries
    assert type(coefficient.field_key) is float and coefficient.field_key == 17.0
    assert key.field_key == "hk"
    keys, values = plot.get_line_alpha().get_keyed()
    assert keys.columns[0].key == field
    assert tuple(keys.columns[0].values) == ("B", "A") and values.values == (.75, .25)
    root = ET.fromstring(plot.encode("svg", preserve_text=True))
    labels = {"".join(node.itertext()) for node in root.iter(f"{SVG}text")}
    assert "17" in labels and "17.0" not in labels


def test_direct_coefficients_preserve_current_exact_field_and_old_capture():
    pd = pytest.importorskip("pandas")
    table = pd.DataFrame(
        [[0., 1., 2., -0.], [1., 3., 4., 0.75]],
        columns=pd.Index(["x", "B", "A", 17], dtype=object),
    )
    plot = lp.scatter(table, x="x", y=lp.cols["B", "A"])
    plot.point_alpha(lp.col[17])
    previous = plot.get_point_alpha().values
    assert previous.values == (0., 0., 0.75, 0.75)
    original = previous.get_numeric_source()
    assert original.name == "17"
    assert math.copysign(1., original[1]) == -1.
    assert original[2] == 0.75
    table.columns = pd.Index(["x", "B", "A", 17.0], dtype=object)
    plot.point_alpha(lp.col[17.0])
    assert plot.get_point_alpha().values.get_numeric_source().name == "17.0"
    assert previous.get_numeric_source().name == "17"


def test_generated_column_keys_preserve_nested_unavailable_identity():
    pd = pytest.importorskip("pandas")

    class Key:
        def __hash__(self):
            return 27

        def __eq__(self, other):
            return isinstance(other, Key)

        def __str__(self):
            return "custom"

    key = ("nested", Key())
    table = pd.DataFrame({"x": [0., 1.], key: [1., 2.], "other": [3., 4.]})
    plot = lp.line(table, x="x", y=lp.cols[key, "other"])
    plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=[key, "other"], data=None))
    plot.preflight()
    captured = plot.get_line_alpha().get_keyed()[0].columns[0].values[0]
    assert captured == plot.data(DataRole.GROUP)[0]
    assert captured[0] == "nested" and captured[1].reason
    # The same reason and Python equality cannot confer a captured identity
    # on a different unavailable key.
    different = plot.copy().line_alpha(
        Alpha.columns([0.25, 0.75], column_key=[("nested", Key()), "other"], data=None)
    )
    with pytest.raises(lp.DataError, match="no value for actual raw unit"):
        different.preflight()

    # A newly boxed NaN can identify a selected slot during pandas schema
    # verification. Independent supplied keys do not have that slot relation.
    missing = float("nan")
    source = pd.DataFrame([[0., 1., 3.], [1., 2., 4.]],
                          columns=pd.Index(["x", ("nested", missing), "other"], dtype=object))
    plot = lp.line(source, x="x", y=lp.cols[("nested", missing), "other"])
    captured = plot.data(DataRole.GROUP)[0]
    plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=[captured, "other"], data=None))
    plot.preflight()
    plot.line_alpha(Alpha.columns(
        [0.25, 0.75], column_key=[("nested", float("nan")), "other"], data=None
    ))
    with pytest.raises(lp.DataError, match="no value for actual raw unit"):
        plot.preflight()


def test_alpha_retains_actual_field_names_without_authoring_name_validation():
    pd = pytest.importorskip("pandas")
    table = pd.DataFrame({"x": [0., 1.], "y": [1., 2.], "": [.25, .75]})
    plot = lp.scatter(table, x="x", y="y").point_alpha(lp.col[""])
    numeric = plot.get_point_alpha().values
    assert numeric.name == numeric.get_numeric_source().name == ""
