"""Alpha declarations, original scopes and borrow-free binding-time mappers."""

import xml.etree.ElementTree as ET
import math

import pytest

import lichtung_plot as lp
from lichtung_plot.data import DataRole, Wide
from lichtung_plot.scales import Alpha, AlphaValues

SVG = "{http://www.w3.org/2000/svg}"


def texts(path):
    return [
        "".join(node.itertext())
        for node in ET.parse(path.with_suffix(".svg")).getroot().iter(f"{SVG}text")
    ]


def alphas(path, paint, tag=None):
    root = ET.parse(path.with_suffix(".svg")).getroot()
    nodes = root.iter(f"{SVG}{tag}") if tag else root.iter()
    return [
        float(node.get(f"{paint}-opacity", "1"))
        for node in nodes
        if node.get(paint) not in (None, "none")
    ]


def test_numeric_alpha_guides_format_original_operands_without_remapping():
    reached = []
    mapped = []

    def mapping(value):
        mapped.append(value)
        return 0.25 + (value - 100.) / 400.

    def formatter(view):
        reached.append((view.role, tuple(value.operand.binary64 for value in view.values)))
        assert view.purpose == "actual_set"
        return view.format_builtin().copy_with(explanation="Original source quantity")

    point = lp.scatter(x=[0., 1., 2.], y=[1., 3., 2.]).point_alpha(
        [100., 200., 300.], continuous=((100., 300.), mapping),
    )
    original_calls = list(mapped)
    fmt = lp.NumericFormat.set_function(formatter, prefix="raw:")
    point.size(1000, 650).legend("visible", position="outside_right")
    assert point.numeric_format(fmt, target="point_alpha_label") is point
    expected = (100., 150., 200., 250., 300.)
    frozen = point.render()
    assert reached == [("point_alpha_labels", expected)]
    svg = ET.fromstring(frozen.encode("svg", preserve_text=True))
    labels = ["".join(node.itertext()) for node in svg.iter(f"{SVG}text")]
    assert "Original source quantity" in labels
    assert any("raw:100.00" in label for label in labels)
    reached.clear()
    frozen.encode("png", width=320)
    assert reached == []
    point.legend("hidden").render()
    assert reached == []
    point.get_recipe(scope="style")
    point.legend("visible")
    with pytest.raises(lp.DataError, match="callback"):
        point.get_recipe(scope="style")
    point.numeric_format(None, target="point_alpha_label")
    assert point.get_numeric_format(target="point_alpha_label") is None
    assert mapped == original_calls


def test_mappers_see_owned_inputs_and_original_errors_precede_native_and_stale_errors(tmp_path):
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
    plot.svg(tmp_path / "owned-before-mapper", preserve_text=True)
    assert 83 / 255 in alphas(tmp_path / "owned-before-mapper", "stroke")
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

    def reenter(value):
        owner.title("Inner edit survives stale candidate")
        return 200 / 255

    with pytest.raises(RuntimeError, match="stale"):
        owner.point_alpha([0.5, 0.5], continuous=((0.0, 1.0), reenter))
    owner.svg(tmp_path / "stale-safe-alpha", preserve_text=True)
    assert "Inner edit survives stale candidate" in texts(tmp_path / "stale-safe-alpha")
    assert alphas(tmp_path / "stale-safe-alpha", "fill", "circle") == [71 / 255, 71 / 255]


def test_opacity_coefficients_remain_exact_in_all_input_routes():
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")

    with pytest.raises(TypeError):
        lp.Color(18, 52, 86, alpha=True)

    values = [0.0, 0.5, 128 / 255, 1.0]
    x, y = [0., 1., 2., 3.], [0., 2., 1., 3.]
    matrix = np.column_stack([x, y, values])
    frame = pd.DataFrame({"x": x, "y": y, "alpha": values})
    polars = pl.DataFrame(frame.to_dict(orient="list"))
    for plot, value in (
        (lp.scatter(x=x, y=y), values),
        (lp.scatter(matrix, x=0, y=1), 2),
        (lp.scatter(frame, x="x", y="y"), "alpha"),
        (lp.scatter(polars, x="x", y="y"), "alpha"),
    ):
        plot.point_alpha(value)
        assert plot.get_point_alpha().values.values == tuple(values)

    plot = lp.scatter(x=x, y=y).point_alpha(values)
    for bad in ([0.0, 0.5, 195, 1.0], [0.0, None, 0.5, 1.0], [True] * 4):
        with pytest.raises((TypeError, lp.DataError)):
            plot.point_alpha(bad)
    assert plot.get_point_alpha().values.values == tuple(values)

    plot.point_alpha(np.array([0, 1, 0, 1], dtype=np.uint8))
    assert plot.get_point_alpha().values.values == (0.0, 1.0, 0.0, 1.0)
    plot.point_alpha(fixed=0.5)
    fixed = plot.get_point_alpha()
    assert fixed.get_fixed() == 0.5 and fixed.values is None
    plot.point_alpha(single=[0.5])
    assert plot.get_point_alpha().get_fixed() is None
    assert plot.get_point_alpha().get_single().values == (0.5,)
    plot.point_alpha(None)
    assert plot.get_point_alpha().is_theme()
    for kwargs in ({"fixed": 0.5, "single": [0.5]}, {"fixed": 0.5, "linear": ((0, 1), (0, 1))}):
        with pytest.raises(TypeError):
            plot.point_alpha(**kwargs)
    assert plot.get_point_alpha().is_theme()


def test_wide_row_cell_and_column_bindings_use_real_expanded_members():
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({"t": [0., 1.], "A": [1., 2.], "B": [3., 4.]})
    plot = lp.scatter(frame, x="t", y=lp.cols["A", "B"]).legend("hidden")

    plot.hue(["wet", "dry"]).point_alpha([0.25, 0.75])
    assert plot.get_point_alpha().values.values == (0.25, 0.25, 0.75, 0.75)

    owned_x = plot.data(DataRole.X)
    plot.point_alpha(owned_x.numeric(), linear=((0., 1.), (.25, .75)))
    assert plot.get_point_alpha().values.values == (.25, .25, .75, .75)
    assert plot.data(DataRole.POINT_ALPHA).info.source == owned_x.info.source

    plot.hue(Wide.cells(["wet", "dry", "dry", "wet"])).point_alpha(
        Wide.cells([0.0, 0.5, 0.75, 1.0])
    )
    assert plot.get_point_alpha().values.values == (0.0, 0.5, 0.75, 1.0)
    native_hue = plot.data(DataRole.HUE).category()
    plot.point_alpha(native_hue, categories=lambda level: .25 if level == "wet" else .75)
    assert plot.get_point_alpha().values.values == (.25, .75, .75, .25)

    plot.hue(Wide.columns()).source_rows(Wide.cells([100, 101, 200, 201]))
    with pytest.raises((lp.DataError, TypeError)):
        plot.facet_grid(Wide.columns(), Wide.columns())
    plot.preflight()

    plain = lp.scatter(x=[0., 1.], y=[0., 1.])
    with pytest.raises(lp.DataError, match="generated"):
        plain.hue(Wide.columns())
    prepared = Alpha.observations(AlphaValues("opacity", [0.5, 128 / 255]))
    plain.point_alpha(prepared)
    assert plain.get_point_alpha().values.values == (0.5, 128 / 255)
    with pytest.raises(TypeError):
        plain.point_alpha(prepared, linear=((0, 1), (0, 1)))
    rectangle = lp.scatter(x=[0., 1.], y=[[.1, .2], [.3, .4]])
    rectangle.point_alpha(rectangle.data(DataRole.Y).numeric(), linear=((0., 1.), (0., 1.)))
    assert rectangle.get_point_alpha().values.values == (.1, .2, .3, .4)
    rectangle.preflight()


def test_alpha_columns_bind_original_named_keys_and_independent_source_once(tmp_path):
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
    assert calls == [0., 0.25, 0.5, 0.75, 1.]
    assert plot.get_line_alpha().values.values == (0.25, 0.75)
    supplied["keys"] = ["different", "keys"]
    supplied["quality"] = [0., 0.]
    # The keys were resolved against the actual generated identities.
    # Reordering the host's source must not change an existing binding.
    frame.columns = ["x", "different", "keys"]
    saved = plot.get_line_alpha()
    keys, values = saved.get_keyed()
    assert tuple(keys.columns[0].values) == (a, b)
    assert keys.columns[0].values.name == "keys"
    assert keys.columns[0].values.levels == (a, b)
    assert values.values == (0.25, 0.75)
    assert values.name == values.get_numeric_source().name == "quality"
    assert values.select([1, 0]).get_numeric_source().name == "quality"
    assert values.get_mapping().get_continuous() == (
        (0., 1.), tuple((value, value) for value in (0., 0.25, 0.5, 0.75, 1.))
    )
    path = tmp_path / "named-columns"

    def strokes(owner):
        owner.svg(path, preserve_text=True)
        root = ET.parse(path.with_suffix(".svg")).getroot()
        return [
            float(node.get("stroke-opacity"))
            for node in root.iter(f"{SVG}polyline") if node.get("stroke-opacity") is not None
        ]

    assert strokes(plot) == [0.75, 0.25]
    assert strokes(plot.copy().line_alpha(saved)) == [0.75, 0.25]
    fresh = pd.DataFrame({"x": [0., 1.], a: [1., 2.], b: [3., 4.]})
    independent = lp.line(fresh, x="x", y=lp.cols[a, b]).legend("hidden").line_alpha(saved)
    assert strokes(independent) == [0.25, 0.75]
    assert calls == [0., 0.25, 0.5, 0.75, 1.]
    with pytest.raises((TypeError, lp.DataError, KeyError)):
        plot.line_alpha(Alpha.columns("quality", column_key=[a, b], data=None))
    assert plot.get_line_alpha() == saved
    plot.line_alpha(Alpha.columns([0.5, 0.25], column_key=[b, a], data=None))
    assert strokes(plot) == [0.5, 0.25]


def test_direct_named_wide_and_independent_positional_selectors(tmp_path):
    pd = pytest.importorskip("pandas")
    np = pytest.importorskip("numpy")
    pl = pytest.importorskip("polars")
    a, b = 2**80 + 1, ("group", "B")
    frame = pd.DataFrame([[1., 3.], [2., 4.]], columns=pd.Index([a, b], dtype="object"))
    supplier = pd.DataFrame({"target": [b, a], "opacity": [.25, .75]})
    for x in ([0., 1.], pl.Series("x", [0., 1.])):
        plot = lp.line(x=x, y=frame).legend("hidden")
        assert list(plot.data(DataRole.GROUP)) == [a, b, a, b]
        assert plot.data(DataRole.Y).members(1).entries[0].field_key == b
        plot.line_alpha(Alpha.columns("opacity", column_key="target", data=supplier))
        keys, values = plot.get_line_alpha().get_keyed()
        assert list(keys.columns[0].values) == [b, a]
        assert values.values == (.25, .75)
        path = tmp_path / "direct-named"
        plot.svg(path, preserve_text=True)
        assert [alpha for alpha in alphas(path, "stroke", "polyline") if alpha != 1.] == [.75, .25]

    # The selector table is much narrower and has its own unrelated names.
    matrix = np.array([[0., 0., 1., 3.], [1., 0., 2., 4.]])
    plot = lp.line(matrix, x=0, y=lp.cols[3, 2]).legend("hidden")
    supplier = pd.DataFrame({"target": [2, 3], "opacity": [.25, .75]})
    plot.line_alpha(Alpha.columns("opacity", column_key="target", data=supplier))
    keys, _ = plot.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [2, 3]
    path = tmp_path / "positional-columns"
    plot.svg(path, preserve_text=True)
    assert [alpha for alpha in alphas(path, "stroke", "polyline") if alpha != 1.] == [.75, .25]


def test_independent_alpha_keeps_main_capture_and_actual_supplier_fields(tmp_path):
    pd = pytest.importorskip("pandas")
    field = ("treatment", 2**80 + 1)
    main = pd.DataFrame([[0., 1., "A"], [1., 2., "A"], [0., 3., "B"], [1., 4., "B"]],
                        columns=pd.Index([17, "y", field], dtype="object"))
    aux = pd.DataFrame([[.75, "B"], [.25, "A"]], columns=pd.Index([17.0, "hk"], dtype="object"))
    plot = lp.line(main, x=lp.col[17], y="y", group=lp.col[field]).size(1000, 700)
    path = tmp_path / "independent-alpha"
    plot.svg(path, preserve_text=True)
    assert "17" in texts(path)
    plot.line_alpha(Alpha.keyed(lp.col[17.0], keys=[(lp.col[field], "hk")], data=aux))
    plot.svg(path, preserve_text=True)
    assert "17" in texts(path) and "17.0" not in texts(path)
    keys, values = plot.get_line_alpha().get_keyed()
    assert keys.columns[0].key == field
    assert tuple(keys.columns[0].values) == ("B", "A")
    entries = plot.data(DataRole.LINE_ALPHA).members(0).entries
    assert [(entry.source.selected_keys, entry.field_key) for entry in entries] == [((17.0,), 17.0), (("hk",), "hk")]
    assert plot.data(DataRole.X).members(0).entries[0].field_key == 17
    other = lp.line(main.copy(), x=lp.col[17], y="y", group=lp.col[field]).size(1000, 700)
    other.line_alpha(plot.get_line_alpha()).svg(path, preserve_text=True)
    assert {0.25, 0.75}.issubset(alphas(path, "stroke", "polyline"))


def test_named_alpha_keys_preserve_exact_temporal_and_interval_identities():
    pd = pytest.importorskip("pandas")
    from datetime import date
    from lichtung_plot.data import Duration, IntervalKey, LocalTimestamp, Timestamp
    instant = pd.Timestamp("1969-12-31T23:59:59.999999999Z")
    local = pd.Timestamp("2024-04-03T01:02:03.000000007")
    duration = pd.Timedelta(-17, unit="ns")
    interval = pd.Interval(1, 3, closed="left")
    names = (instant, local, duration, interval, date(2024, 4, 3))
    frame = pd.DataFrame({"x": [0., 1.], **{name: [float(i), float(i+1)] for i, name in enumerate(names)}})
    plot = lp.line(frame, x="x", y=lp.cols[names]).legend("hidden")
    plot.line_alpha(Alpha.columns([0.2] * len(names), column_key=list(names), data=None))
    plot.preflight()
    keys, _ = plot.get_line_alpha().get_keyed()
    raw = tuple(keys.columns[0].values)
    assert isinstance(raw[0], Timestamp) and raw[0].unix_ns == -1
    assert raw[0].seconds == -1 and raw[0].nanos == 999_999_999
    assert isinstance(raw[1], LocalTimestamp) and raw[1].nanos == 7
    assert raw[1].date == date(2024, 4, 3)
    assert isinstance(raw[2], Duration) and raw[2].nanoseconds == -17
    assert isinstance(raw[3], IntervalKey)
    assert (raw[3].left, raw[3].right, raw[3].closed) == (1, 3, "left")
    assert raw[4] == date(2024, 4, 3)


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
    for _ in range(2):
        plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=[key, "other"], data=None))
        plot.preflight()
        captured = plot.get_line_alpha().get_keyed()[0].columns[0].values[0]
        if _ == 0:
            original = captured
        else:
            assert captured == original
    assert captured[0] == "nested"
    assert captured[1].reason
    # The same reason and Python equality cannot confer a captured identity
    # on a different unavailable key.
    different = plot.copy().line_alpha(
        Alpha.columns([0.25, 0.75], column_key=[("nested", Key()), "other"], data=None)
    )
    with pytest.raises(lp.DataError):
        different.preflight()

    # A newly boxed NaN can identify a selected slot during pandas schema
    # verification. Independent supplied keys do not have that slot relation.
    missing = float("nan")
    source = pd.DataFrame([[0., 1., 3.], [1., 2., 4.]],
                          columns=pd.Index(["x", ("nested", missing), "other"], dtype=object))
    plot = lp.line(source, x="x", y=lp.cols[("nested", missing), "other"])
    captured = plot.data(DataRole.GROUP)[0]
    for equivalent in (("nested", missing), captured):
        plot.copy().line_alpha(
            Alpha.columns([0.25, 0.75], column_key=[equivalent, "other"], data=None)
        ).preflight()
    with pytest.raises(lp.DataError):
        plot.copy().line_alpha(
            Alpha.columns([0.25, 0.75], column_key=[("nested", float("nan")), "other"], data=None)
        ).preflight()


def test_alpha_retains_actual_field_names_without_authoring_name_validation():
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    for constructor in (pd.DataFrame, pl.DataFrame):
        for name in ("", " untrimmed ", "a\tb"):
            table = constructor({"x": [0., 1.], "y": [1., 2.], name: [.25, .75]})
            plot = lp.scatter(table, x="x", y="y").legend("hidden")
            plot.point_alpha(lp.col[name])
            original = plot.get_point_alpha().values
            assert original.name == original.get_numeric_source().name == name
            plot.point_alpha(original.get_numeric_source(), linear=((0., 1.), (0., 1.)))
            assert plot.get_point_alpha().values.name == name
            plot.preflight()
            table = constructor({"x": [0., 1.], "y": [1., 2.], name: ["A", "B"]})
            plot = lp.scatter(table, x="x", y="y").legend("hidden")
            plot.point_alpha(lp.col[name], categories=lambda value: .25 if value == "A" else .75)
            original = plot.get_point_alpha().values
            assert original.name == original.get_category_source().name == name
            plot.point_alpha(original.get_category_source(), categories=lambda value: .25 if value == "A" else .75)
            assert plot.get_point_alpha().values.name == name
            plot.preflight()
