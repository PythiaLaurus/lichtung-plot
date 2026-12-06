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
    line = lp.line(x=[0., 1., 2.], y=[1., 3., 2.]).line_alpha(
        single=[200.], linear=((100., 300.), (0.25, 0.75)),
    )
    fill = lp.heatmap(x=["a", "b", "a", "b"], y=["c", "c", "d", "d"], fill=[1., 2., 3., 4.])
    fill.fill_alpha([100., 200., 300., 400.], threshold=([150., 250.], [0.25, 0.5, 0.75]))
    format = lp.NumericFormat.set_function(formatter, prefix="raw:")
    for plot, target, expected in [
        (point, "point_alpha_label", (100., 150., 200., 250., 300.)),
        (line, "line_alpha_label", (100., 150., 200., 250., 300.)),
        (fill, "fill_alpha_label", (150., 250.)),
    ]:
        plot.size(1000, 650).legend("visible", position="outside_right")
        assert plot.numeric_format(format, target=target) is plot
        reached.clear()
        frozen = plot.render()
        assert reached == [(target + "s", expected)]
        svg = ET.fromstring(frozen.encode("svg", preserve_text=True))
        labels = ["".join(node.itertext()) for node in svg.iter(f"{SVG}text")]
        assert "Original source quantity" in labels
        assert any("raw:" + f"{value:.2f}" in label for label in labels for value in expected)
        reached.clear()
        frozen.encode("png", width=320)
        assert reached == []
        plot.legend("hidden").render()
        assert reached == []
        plot.get_recipe(scope="style")
        plot.legend("visible")
        with pytest.raises(lp.DataError, match="callback"):
            plot.get_recipe(scope="style")
        plot.numeric_format(None, target=target)
        assert plot.get_numeric_format(target=target) is None
    assert mapped == original_calls


def test_shared_alpha_guides_materialize_only_final_numeric_sets():
    pd = pytest.importorskip("pandas")

    calls = []

    def formatter(view):
        calls.append((view.owner.is_shared, view.owner.canvas_cell, view.role))
        return view.format_builtin()

    data = pd.DataFrame({"x": [0., 1., 2.], "y": [1., 3., 2.],
                         "mass": [100., 200., 300.], "length": [100., 200., 300.]})
    spec = lp.NumericFormat.set_function(formatter)

    def plot(field):
        return (lp.scatter(data, x="x", y="y")
                .point_alpha(field, linear=((100., 300.), (0.25, 0.75)))
                .point_alpha_label_format(spec))

    first, second = plot("mass"), plot("length")
    page = (lp.Canvas.grid(1, 3).size(1800, 650)
            .panel(0, 0, first).panel(0, 1, first.copy()).panel(0, 2, second)
            .legend_policy("shared"))
    frozen = page.render()
    assert calls == [(True, None, "point_alpha_labels")] * 2
    svg = ET.fromstring(frozen.encode("svg", preserve_text=True))
    labels = ["".join(node.itertext()) for node in svg.iter(f"{SVG}text")]
    assert labels.count("100.00") == 2
    calls.clear()
    page.legend_policy("hidden").render()
    assert calls == []

    facets = lp.scatter(
        x=[0., 1., 0., 1.], y=[1., 2., 1., 2.],
    ).facet_column(["a", "a", "b", "b"]).point_alpha(
        [100., 300., 100., 300.], linear=((100., 300.), (0.25, 0.75)),
    ).point_alpha_label_format(spec).size(1300, 600)
    facets.render()
    assert calls == [(True, None, "point_alpha_labels")]
    calls.clear()

    for inactive in (
        first.copy().point_alpha(fixed=0.5),
        first.copy().point_alpha([0.25, 0.5, 0.75]),
        first.copy().point_alpha(["a", "b", "a"], categories=lambda key: 0.5),
        first.copy().point_alpha([100., 200., 300.], threshold=([], [0.5])),
    ):
        inactive.render()
        inactive.get_recipe(scope="style")
    assert calls == []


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


def test_opacity_coefficients_remain_exact_in_all_input_routes(tmp_path):
    np = pytest.importorskip("numpy")
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    from lichtung_plot.theme import DataFillTheme, DataOutlineTheme

    half = lp.Color(18, 52, 86, alpha=0.5)
    encoded = lp.Color.hex("#12345680")
    assert half.alpha == 0.5 and encoded.alpha == 128 / 255
    assert half != encoded
    assert lp.Color(18, 52, 86).alpha == 1.0
    assert half.copy_with(alpha=0).alpha == 0.0
    outline = DataOutlineTheme.mapped(1.0, 0.5)
    fill = DataFillTheme(fill_alpha=128 / 255, outline=outline)
    assert fill.fill_alpha == 128 / 255 and fill.outline == outline
    assert outline.mapped_alpha == 0.5
    for bad in (-0.1, 1.01, 195, float("nan"), float("inf"), True):
        with pytest.raises((TypeError, lp.DataError)):
            lp.Color(18, 52, 86, alpha=bad)
        with pytest.raises((TypeError, lp.DataError)):
            fill.copy_with(fill_alpha=bad)

    values = [0.0, 0.5, 128 / 255, 1.0]
    x, y = [0., 1., 2., 3.], [0., 2., 1., 3.]
    matrix = np.column_stack([x, y, values])
    frame = pd.DataFrame({"x": x, "y": y, "alpha": values})
    polars = pl.DataFrame(frame.to_dict(orient="list"))
    routes = (
        (lp.scatter(x=x, y=y), values),
        (lp.scatter(matrix, x=0, y=1), 2),
        (lp.scatter(frame, x="x", y="y"), "alpha"),
        (lp.scatter(polars, x="x", y="y"), "alpha"),
    )
    for index, (plot, value) in enumerate(routes):
        plot.legend("hidden").point_alpha(value)
        path = tmp_path / f"coefficients-{index}"
        plot.svg(path, preserve_text=True)
        assert alphas(path, "fill", "circle") == values
        for bad in ([0.0, 0.5, 195, 1.0], [0.0, None, 0.5, 1.0], [True] * 4):
            with pytest.raises((TypeError, lp.DataError)):
                plot.point_alpha(bad)
        plot.svg(path, preserve_text=True)
        assert alphas(path, "fill", "circle") == values
        plot.point_alpha(fixed=0.5)
        plot.svg(path, preserve_text=True)
        assert alphas(path, "fill", "circle") == [0.5] * 4
        fixed = plot.get_point_alpha()
        assert fixed.get_fixed() == 0.5 and fixed.values is None
        plot.point_alpha(single=[0.5])
        single = plot.get_point_alpha()
        assert single.get_fixed() is None
        assert single.get_single().values == (0.5,)
        assert single.values.values == (0.5,)
        plot.point_alpha(np.array([0, 1, 0, 1], dtype=np.uint8))
        plot.svg(path, preserve_text=True)
        assert alphas(path, "fill", "circle") == [0.0, 1.0, 0.0, 1.0]
        plot.point_alpha(fixed)
        assert plot.get_point_alpha() == fixed
        plot.point_alpha(None)
        assert plot.get_point_alpha().is_theme()
        with pytest.raises(TypeError):
            plot.point_alpha(fixed=0.5, single=[0.5])
        with pytest.raises(TypeError):
            plot.point_alpha(fixed=0.5, linear=((0, 1), (0, 1)))
        assert plot.get_point_alpha().is_theme()


def test_wide_row_cell_and_column_bindings_use_real_expanded_members(tmp_path):
    pd = pytest.importorskip("pandas")
    pl = pytest.importorskip("polars")
    np = pytest.importorskip("numpy")
    frame = pd.DataFrame({"t": [0., 1.], "A": [1., 2.], "B": [3., 4.]})
    polars = pl.DataFrame(frame.to_dict(orient="list"))
    matrix = frame.to_numpy()
    for index, (data, x, ys, column_keys) in enumerate((
        (frame, "t", lp.cols["A", "B"], ["A", "B"]),
        (polars, "t", lp.cols["A", "B"], ["A", "B"]),
        (matrix, 0, lp.cols[1, 2], [1, 2]),
    )):
        plot = lp.scatter(data, x=x, y=ys).legend("hidden").size(800, 500)
        path = tmp_path / f"wide-{index}"

        def points():
            plot.svg(path, preserve_text=True)
            root = ET.parse(path.with_suffix(".svg")).getroot()
            return sorted(
                list(root.iter(f"{SVG}circle")),
                key=lambda node: (float(node.get("cx")), -float(node.get("cy"))),
            )

        plot.hue(["wet", "dry"]).point_alpha([0.25, 0.75])
        original = points()
        colors = [node.get("fill") for node in original]
        assert len(colors) == 4 and colors[0] == colors[1] != colors[2] == colors[3]
        assert [float(node.get("fill-opacity", "1")) for node in original] == [0.25, 0.25, 0.75, 0.75]
        assert plot.get_point_alpha().values.values == (0.25, 0.25, 0.75, 0.75)

        owned_x = plot.data(DataRole.X)
        plot.point_alpha(owned_x.numeric(), linear=((0., 1.), (.25, .75)))
        assert plot.get_point_alpha().values.values == (.25, .25, .75, .75)
        assert plot.data(DataRole.POINT_ALPHA).info.source == owned_x.info.source
        plot.point_alpha(owned_x.numeric())
        assert plot.get_point_alpha().values.values == (0., 0., 1., 1.)

        plot.hue(Wide.cells(["wet", "dry", "dry", "wet"])).point_alpha(
            Wide.cells([0.0, 0.5, 0.75, 1.0])
        )
        expanded = points()
        colors = [node.get("fill") for node in expanded]
        assert colors[0] == colors[3] != colors[1] == colors[2]
        assert [float(node.get("fill-opacity", "1")) for node in expanded] == [0.0, 0.5, 0.75, 1.0]
        native_hue = plot.data(DataRole.HUE).category()
        plot.point_alpha(native_hue, categories=lambda level: .25 if level == "wet" else .75)
        assert plot.get_point_alpha().values.values == (.25, .75, .75, .25)

        plot.hue(Wide.columns()).source_rows(Wide.cells([100, 101, 200, 201]))
        colors = [node.get("fill") for node in points()]
        assert colors[0] == colors[2] != colors[1] == colors[3]
        assert not hasattr(plot, "hue_cells")
        with pytest.raises((lp.DataError, TypeError)):
            plot.facet_grid(Wide.columns(), Wide.columns())

        path_plot = lp.line(data, x=x, y=ys).group(Wide.columns()).legend("hidden")
        path_plot.line_alpha(Alpha.columns([0.25, 0.75], column_key=column_keys))
        line_path = tmp_path / f"column-alpha-{index}"
        path_plot.svg(line_path, preserve_text=True)
        assert {0.25, 0.75}.issubset(alphas(line_path, "stroke", "polyline"))
        assert path_plot.get_line_alpha().values.values == (0.25, 0.75)

    plain = lp.scatter(x=[0., 1.], y=[0., 1.])
    with pytest.raises(lp.DataError, match="generated"):
        plain.hue(Wide.columns())
    prepared = Alpha.observations(AlphaValues("opacity", [0.5, 128 / 255]))
    plain.point_alpha(prepared)
    assert plain.get_point_alpha().values.values == (0.5, 128 / 255)
    with pytest.raises(TypeError):
        plain.point_alpha(prepared, linear=((0, 1), (0, 1)))
    rectangle = lp.scatter(x=[0., 1.], y=[[.1, .2], [.3, .4]])
    native = rectangle.data(DataRole.Y).numeric()
    rectangle.point_alpha(native, linear=((0., 1.), (0., 1.)))
    assert rectangle.get_point_alpha().values.values == (.1, .2, .3, .4)
    rectangle.preflight()


def test_wide_facet_axes_choose_scopes_independently(tmp_path):
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({"t": [0., 1.], "A": [1., 2.], "B": [3., 4.]})
    rows = ["R0", "R1"]
    columns = ["C0", "C1"]
    row_cells = Wide.cells(["R0", "R1", "R1", "R0"])
    column_cells = Wide.cells(["C0", "C1", "C1", "C0"])
    generated = Wide.columns()
    for row, column, expected in (
        (rows, generated, [[0.1], [0.2], [0.3], [0.4]]),
        (generated, rows, [[0.1], [0.3], [0.2], [0.4]]),
        (row_cells, generated, [[0.1], [0.4], [0.3], [0.2]]),
        (generated, row_cells, [[0.1], [0.3], [0.4], [0.2]]),
        (row_cells, columns, [[0.1], [0.4], [0.2], [0.3]]),
        (rows, column_cells, [[0.1], [0.2], [0.4], [0.3]]),
        (row_cells, Wide.cells(["C0", "C0", "C1", "C1"]), [[0.1], [0.4], [0.2], [0.3]]),
        (rows, columns, [[0.1, 0.2], [0.3, 0.4]]),
    ):
        plot = lp.scatter(frame, x="t", y=lp.cols["A", "B"]).legend("hidden").size(1000, 800)
        path = tmp_path / "facets"
        plot.facet_grid(row, column).point_alpha(Wide.cells([0.1, 0.2, 0.3, 0.4]))
        plot.svg(path, preserve_text=True)
        root = ET.parse(path.with_suffix(".svg")).getroot()
        frames = sorted(
            (tuple(float(node.get(key)) for key in ("x", "y", "width", "height"))
             for node in root.findall(f"{SVG}rect") if node.get("x") is not None),
            key=lambda frame: (frame[1], frame[0]),
        )
        actual = [
            sorted(float(node.get("fill-opacity"))
                   for node in root.iter(f"{SVG}circle")
                   if x <= float(node.get("cx")) <= x + w and y <= float(node.get("cy")) <= y + h)
            for x, y, w, h in frames
        ]
        assert actual == expected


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


def test_alpha_readback_owns_original_values_mapping_examples_and_bin_bounds(tmp_path):
    plot = lp.scatter(x=[0., 1., 2., 3.], y=[0., 1., 2., 3.])
    plot.point_alpha([-0., -2., 0.5, 2.], linear=((-0., 1.), (0.25, 1.)))
    values = plot.get_point_alpha().get_observations()
    raw = values.get_numeric_source()
    assert tuple(raw) == (-0., -2., 0.5, 2.)
    assert math.copysign(1., raw[0]) == -1.
    assert raw[-1] == 2. and raw.is_valid(0)
    with pytest.raises(IndexError):
        raw[4]
    with pytest.raises(TypeError):
        raw[True]
    assert values.values == (0.25, 0.25, 0.625, 1.)
    domain, output = values.get_mapping().get_linear()
    assert math.copysign(1., domain[0]) == -1.
    assert output == (0.25, 1.)
    assert values.select([0, 2, 0]).get_mapping() == values.get_mapping()
    selected = values.select([0, 2, 0]).get_numeric_source()
    assert tuple(selected) == (-0., 0.5, -0.)
    assert math.copysign(1., selected[2]) == -1.
    assert values.examples() == tuple(zip((0., 0.25, 0.5, 0.75, 1.), (0.25, 0.4375, 0.625, 0.8125, 1.)))

    plot.point_alpha([-1., -0., 1., 2.], threshold=([-0., 1.], [0.1, 0.5, 0.9]))
    threshold = plot.get_point_alpha().values
    assert threshold.get_threshold_indices() == (0, 1, 2, 2)
    boundaries, threshold_alphas = threshold.get_mapping().get_threshold()
    assert math.copysign(1., boundaries[0]) == -1. and threshold_alphas == (0.1, 0.5, 0.9)
    assert tuple(threshold.get_numeric_source()) == (-1., -0., 1., 2.)
    plot.point_alpha([0.1, 1., 10., 100.], log10=((1., 100.), (0., 1.)))
    assert plot.get_point_alpha().values.get_mapping().get_log10() == ((1., 100.), (0., 1.))
    plot.point_alpha(["é", "e\u0301", "", "é"], categories=lambda level: 0.25 if level else 0.)
    categories = plot.get_point_alpha().values
    assert tuple(categories.get_category_source()) == ("é", "e\u0301", "", "é")
    assert categories.get_category_source().levels == ("é", "e\u0301", "")
    assert categories.get_mapping().get_categorical() == (("é", 0.25), ("e\u0301", 0.25), ("", 0.))
    assert categories.get_numeric_source() is None

    histogram = lp.histogram(samples=[0., 0.5, 1., 1.5, 2.]).bins(count=2).legend("hidden")
    histogram.fill_alpha(Alpha.bins([0.75, 0.25], lower=[1., -0.], upper=[2., 1.], data=None))
    encoding = histogram.get_fill_alpha()
    bounds, facets, coefficients = encoding.get_bins()
    assert tuple(bounds.lower) == (1., -0.)
    assert math.copysign(1., bounds.lower[1]) == -1.
    assert tuple(bounds.upper) == (2., 1.)
    assert len(facets) == 0 and coefficients.values == (0.75, 0.25)
    histogram.svg(tmp_path / "raw-bins", preserve_text=True)
    assert alphas(tmp_path / "raw-bins", "fill", "polygon") == [0.25, 0.75]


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


def test_mapped_alpha_reads_original_bound_field_before_and_after_selection(tmp_path):
    pd = pytest.importorskip("pandas")
    key = ("quality", 2**120 + 1)
    table = pd.DataFrame({"x": [0., 1., 2.], "y": [1., 2., 3.],
                          key: [-0., 0.5, 1.], "grade": ["A", "B", "A"]})
    plot = lp.scatter(table, x="x", y="y").legend("hidden")
    plot.point_alpha(lp.col[key], linear=((0., 1.), (0.25, 1.)))
    values = plot.get_point_alpha().get_observations()
    assert values.name == str(key)
    raw = values.get_numeric_source()
    assert raw.name == str(key)
    assert values.select([2, 0]).get_numeric_source().name == str(key)
    table[key] = [0.1, 0.2, 0.3]
    assert tuple(raw) == (-0., 0.5, 1.)
    assert math.copysign(1., raw[0]) == -1.
    plot.svg(tmp_path / "original-quality", preserve_text=True)
    assert alphas(tmp_path / "original-quality", "fill", "circle") == [0.25, 0.625, 1.]
    plot.point_alpha("grade", categories=lambda level: 0.25 if level == "A" else 0.75)
    category = plot.get_point_alpha().get_observations().get_category_source()
    assert category.name == "grade"
    assert tuple(category) == ("A", "B", "A")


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
    from lichtung_plot.data import DataRole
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
