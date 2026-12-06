"""Canonical native numeric policies and existing Scatter callback consumers."""

import gc
from xml.etree import ElementTree

import pytest

import lichtung_plot as lp

SVG = "{http://www.w3.org/2000/svg}"


def texts(path):
    return [
        "".join(node.itertext())
        for node in ElementTree.parse(path).getroot().iter(f"{SVG}text")
    ]


def holders(policy):
    return [
        value
        for value in gc.get_referents(policy)
        if type(value).__name__ == "_CallbackHolder"
    ]


def test_matrix_formats_follow_raw_variables_directions_and_frozen_output(tmp_path):
    pd = pytest.importorskip("pandas")
    from lichtung_plot.data import DataRole

    keys = [7, "7", ("rain", 2)]
    frame = pd.DataFrame([[1., 1., 2.], [4., 4., 5.], [2., 2., 4.], [6., 6., 8.]], columns=keys)
    plot = lp.matrix(frame, variables=lp.cols[7, "7", ("rain", 2)]).column_labels(
        ["Integer key", "String key", "Tuple key"]).size(1500, 1200)
    baseline = plot.render().encode("svg", preserve_text=True)
    first = lp.NumericFormat(prefix="I:")
    second = lp.NumericFormat(prefix="S:")
    assert plot.matrix_tick_format(7, first) is plot
    assert plot.numeric_format(second, target="matrix_tick", variable="7") is plot
    assert plot.get_numeric_format(target="matrix_tick", variable=7).prefix == "I:"
    assert plot.get_numeric_format(target="matrix_tick", variable="7").prefix == "S:"
    assert plot.get_numeric_format(target="matrix_tick", variable=("rain", 2)) is None
    for invalid in ("Integer key", 0, ("rain", 3)):
        with pytest.raises(KeyError):
            plot.matrix_tick_format(invalid, None)
    with pytest.raises(ValueError):
        plot.numeric_format(first, target="matrix_tick")
    with pytest.raises(ValueError):
        plot.get_numeric_format(target="x_tick", variable=7)
    serialized = plot.render().encode("svg", preserve_text=True)
    assert b"I:" in serialized and b"S:" in serialized
    recipe = plot.recipe(tmp_path / "matrix.toml")
    rebuilt = recipe.build({"data": frame})
    assert rebuilt.get_numeric_format(target="matrix_tick", variable=7).prefix == "I:"
    assert rebuilt.get_numeric_format(target="matrix_tick", variable="7").prefix == "S:"
    assert rebuilt.render().encode("svg", preserve_text=True) == serialized
    style = plot.get_recipe(scope="style")
    reordered = lp.matrix(frame, variables=lp.cols["7", 7, ("rain", 2)]).column_labels(
        ["Target string", "Target integer", "Target tuple"]).size(1500, 1200)
    reordered.apply_style(style)
    assert [v.key for v in reordered.data(DataRole.VARIABLES).value.variables] == ["7", 7, ("rain", 2)]
    assert reordered.get_numeric_format(target="matrix_tick", variable=7).prefix == "I:"
    assert reordered.get_numeric_format(target="matrix_tick", variable="7").prefix == "S:"

    plot.matrix_tick_format(7, None).numeric_format(None, target="matrix_tick", variable="7")
    assert plot.render().encode("svg", preserve_text=True) == baseline
    reached = set()
    def format_set(view):
        if view.purpose == "actual_set":
            key = view.owner.matrix_variable
            axis = view.role
            assert all(value.identity.axis == axis.removesuffix("_axis") for value in view.values)
            reached.add((key, axis))
        return view.format_builtin().copy_with(explanation="Source units")
    callback = lp.NumericFormat.set_function(format_set)
    plot.matrix_tick_format(7, callback).matrix_tick_format("7", callback)
    output = plot.render()
    assert reached == {(key, axis) for key in (7, "7") for axis in ("x_axis", "y_axis")}
    labels = ["".join(node.itertext()) for node in ElementTree.fromstring(
        output.encode("svg", preserve_text=True)).iter(f"{SVG}text")]
    assert labels.count("Source units") == 4
    reached.clear()
    output.encode("png", width=320)
    assert not reached
    with pytest.raises(lp.DataError, match="callback"):
        plot.get_recipe()


def test_matrix_natural_sizing_accommodates_formatted_labels_and_explanations():
    pd = pytest.importorskip("pandas")
    frame = pd.DataFrame({
        "rain": [1., 2., 4., 6., 3.],
        "temperature": [10., 12., 15., 11., 14.],
    })
    scenarios = [
        (None, None),
        ("rain: ", None),
        ("calibrated value: ", None),
        ("precipitation: ", None),
        ("precipitation (mm): ", None),
        ("Daily precipitation (mm): ", None),
        (None, "Millimetres of precipitation"),
        (None, "Temperature anomaly relative to the 1991-2020 reference period"),
        ("calibrated: ", "Millimetres of precipitation"),
    ]
    default_size = None
    for prefix, explanation in scenarios:
        plot = lp.matrix(frame, variables=lp.cols["rain", "temperature"])
        if prefix or explanation:
            fmt = lp.NumericFormat(
                prefix=prefix,
                precision=lp.formatting.NumericPrecision.fractional(2),
                **(
                    {
                        "unit": lp.formatting.NumericUnit("mm", placement="shared"),
                        "explanation": lp.formatting.NumericExplanation.text(explanation),
                    }
                    if explanation
                    else {}
                ),
            )
            plot.matrix_tick_format("rain", fmt)
        out = plot.render()
        labels = [
            "".join(node.itertext())
            for node in ElementTree.fromstring(
                out.encode("svg", preserve_text=True)
            ).iter(f"{SVG}text")
        ]
        if prefix is None and explanation is None:
            default_size = (out.width, out.height)
        else:
            assert out.width > default_size[0]
        if prefix:
            assert any(label.startswith(prefix) for label in labels)
        if explanation:
            collapsed = " ".join(" ".join(labels).split())
            assert collapsed.count(explanation) == 2


def test_compiled_coupled_copy_keeps_opaque_policy_and_one_callback_holder(tmp_path):
    reached = []

    def labels(view):
        result = view.format_builtin()
        if view.purpose == "actual_set":
            reached.append((result.labels, view.locale.decimal))
        return result

    original = lp.NumericFormat.from_specifier("+010.3g").copy_with(
        prefix="[",
        suffix="]",
        locale=lp.formatting.NumericLocale.named("fr-FR"),
        unit=lp.formatting.NumericUnit("W", placement="per_label"),
        set_function=labels,
    )
    derived = original.copy_with(
        notation="integer_hex_upper",
        precision=lp.formatting.NumericPrecision.fractional(0),
        symbol="radix_prefix",
    )
    assert len(holders(original)) == len(holders(derived)) == 1
    assert holders(derived)[0] is holders(original)[0]
    with pytest.raises(lp.DataError):
        derived.copy_with(
            notation="general", precision=lp.formatting.NumericPrecision.significant(3)
        )
    builtin = derived.copy_with(
        notation="general",
        precision=lp.formatting.NumericPrecision.significant(3),
        symbol="none",
        set_function=None,
    )
    assert not holders(builtin) and len(holders(derived)) == 1
    assert builtin.prefix == "[" and builtin.suffix == "]"
    assert builtin.precision.digits == 3
    with pytest.raises(TypeError):
        derived.copy_with(prefix=None)
    with pytest.raises(lp.DataError):
        derived.copy_with(suffix="")

    plot = (
        lp.scatter(x=[15, 16], y=[0, 1])
        .size(1000, 700)
        .x_limits(15, 16)
        # A finite singleton on n>=2 is retained but unused, even outside domain.
        .x_tick_generation(lp.coordinates.TickGeneration.exact_count(2, singleton=100))
        .x_tick_format(derived)
        .y_ticks([(0, "low"), (1, "high")])
    )
    plot.svg(tmp_path / "compiled-copy", preserve_text=True)
    assert reached
    assert all(
        values == ("[+0x00F W]", "[+0x010 W]") and decimal == ","
        for values, decimal in reached
    )
    rendered = texts(tmp_path / "compiled-copy.svg")
    assert "[+0x00F W]" in rendered and "[+0x010 W]" in rendered
