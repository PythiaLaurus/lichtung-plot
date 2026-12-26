"""Python selector identity, deferred errors and reentrant edits in native recipes."""

import pytest
from lichtung_plot import DataError
from lichtung_plot.recipe import Recipe


def test_adopted_recipe_io_error_retains_original_errno_and_actual_path(tmp_path):
    import errno
    from pathlib import Path

    recipe_path = tmp_path / "input.toml"
    recipe_path.write_text(
        'recipe_version="0.7.0"\n[bindings.data]\npath="missing.csv"\n'
        '[plot]\nkind="line"\ninput.xy={binding="data",x="day",y="mean"}\n',
        encoding="utf-8",
    )
    recipe = Recipe.read(recipe_path)
    with pytest.raises(FileNotFoundError) as failure:
        recipe.check()
    assert failure.value.errno == errno.ENOENT
    assert Path(failure.value.filename) == tmp_path / "missing.csv"
    assert "plot.input.xy.x" in failure.value.recipe_context


def test_derived_default_source_and_python_errors_are_lazy():
    import pandas as pd
    from lichtung_plot import line
    from lichtung_plot.data import DataRole

    original = ValueError("deferred table access")

    class BrokenTable(pd.DataFrame):
        @property
        def shape(self):
            raise original

    recipe = line(x=[0, 2], y=[21, 24]).get_recipe()
    recipe.add_binding("shared", None)
    recipe.set_binding_source("x", binding="shared", key="time")
    recipe.set_binding_source("y", binding="shared", key="mean")
    failed = BrokenTable({"time": [0, 2], "mean": [21, 24]})
    fig = recipe.build({"shared": failed, "x": [0, 2], "y": [20, 23]})
    assert list(fig.data(DataRole.Y)) == [20.0, 23.0]
    with pytest.raises(ValueError) as error:
        recipe.build({"shared": failed})
    assert error.value is original


def test_recipe_adopts_typed_target_and_facet_sequences(tmp_path):
    from lichtung_plot.elements import SignificanceTarget
    from lichtung_plot.layout import FacetCell

    path = tmp_path / "typed.toml"
    path.write_text("""
recipe_version="0.7.0"
[bindings.data]
[bindings.targets]
[bindings.marks]
[bindings.cells]
[plot]
kind="bar"
binding="data"
facet={column="site",scales="free_x"}
significance=[{kind="attached_batch", target={values={binding="targets"}}, marks={values={binding="marks"}}, facets={values={binding="cells"}}}]
[plot.input.estimates]
category="category"
value="value"
""")
    inputs = {
        "data": {
            "category": ["A", "B"],
            "value": [2.0, 3.0],
            "site": ["north", "south"],
        },
        "targets": [SignificanceTarget.category("A"), SignificanceTarget.category("B")],
        "marks": ["**", 0.04],
        "cells": [FacetCell.single("north"), FacetCell.single("south")],
    }
    annotations = Recipe.read(path).build(inputs).get_significance()
    assert list(annotations[0].binding.marks.get_values()) == ["**", 0.04]
    assert [a.at_target().get_category() for a in annotations] == ["A", "B"]
    assert [a.facet_cell.single_level.get_raw() for a in annotations] == [
        "north",
        "south",
    ]


def test_generated_column_selector_keeps_exact_integer_supply_and_new_named_keys():
    import lichtung_plot as lp
    import numpy as np
    import pandas as pd
    from lichtung_plot.scales import Alpha

    data = np.array([[0.0, 2.0, 4.0], [1.0, 3.0, 5.0]])
    selectors = pd.DataFrame({"target": [1, 2], "quality": [0.25, 0.75]})
    plot = lp.line(data, x=0, y=lp.cols[2, 1]).line_alpha(
        Alpha.columns("quality", column_key="target", data=selectors)
    )
    recipe = plot.get_recipe()
    named = pd.DataFrame(data, columns=["day", "left", "right"])
    rebound = recipe.build({"data": named, "line_alpha": selectors})
    keys, values = rebound.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == ["left", "right"]
    assert values.values == (0.25, 0.75)
    with pytest.raises(DataError, match="exact integers"):
        recipe.build({"data": named, "line_alpha": selectors.assign(target=[1.0, 2.0])})


def test_text_fields_keep_numeric_headers_separate_from_positions(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.data import DataRole

    data = tmp_path / "values.csv"
    data.write_text("t,0\n0,16777217\n1,NA\n", encoding="utf-8")
    recipe = lp.line(x=[0, 1], y=[3, 4]).get_recipe()
    recipe.add_binding(
        "raw", data, schema={0: "u8", "0": "f32"}, null_values={"0": ["NA"]}
    )
    recipe.set_binding_source("x", binding="raw", key="t")
    recipe.set_binding_source("y", binding="raw", key="0")
    assert list(recipe.build().data(DataRole.Y)) == [16777216.0, None]


def test_boolean_schema_key_cannot_select_column_one(tmp_path):
    import lichtung_plot as lp

    recipe = lp.line(x=[0, 1], y=[3, 4]).get_recipe()
    with pytest.raises(TypeError, match="plain str"):
        recipe.add_binding("raw", tmp_path / "values.csv", schema={True: "f64"})


def test_reverse_slice_replays_explicit_stop_against_each_width():
    import lichtung_plot as lp
    import numpy as np
    from lichtung_plot.data import DataRole

    data = np.array([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]])
    recipe = lp.scatter(data, by_row_position=True, y=lp.cols[2:-4:-1]).get_recipe()
    # On the original width -4 is indistinguishable from an omitted stop.
    wider = np.column_stack((data, [7.0, 8.0]))
    assert list(recipe.build({"data": wider}).data(DataRole.Y)) == [3.0, 2.0, 6.0, 5.0]


def test_recipe_wide_float_keys_do_not_alias_rounded_numeric_values():
    import math

    import lichtung_plot as lp
    import numpy as np
    import pandas as pd
    from lichtung_plot.data import UnavailableKey
    from lichtung_plot.scales import Alpha

    frame = pd.DataFrame({"x": [0.0, 1.0], 1.0: [5.0, 6.0], 2.0: [7.0, 8.0]})
    plot = lp.line(frame, x="x", y=lp.cols[1.0, 2.0]).line_alpha(
        Alpha.columns([0.25, 0.75], column_key=[1.0, 2.0])
    )
    recipe = plot.get_recipe()
    recipe.set_binding_source("line_alpha", binding="line_alpha_key")

    # Exercise binary64 even on hosts with extended precision. Approach 1 from
    # below so both adjacent values are in the allowed alpha range.
    for scalar in (np.float64, np.longdouble):
        one = scalar(1)
        near = np.nextafter(one, scalar(0))
        built = recipe.build({"data": frame, "line_alpha_key": [one, near]})
        keys, values = built.get_line_alpha().get_keyed()
        first, second = keys.columns[0].values
        if np.finfo(scalar).nmant > np.finfo(np.float64).nmant:
            assert isinstance(first, UnavailableKey)
            assert isinstance(second, UnavailableKey)
            assert first != second
            assert values.values == (1.0, 1.0)
        else:
            expected = (1.0, math.nextafter(1.0, 0.0))
            assert (first, second) == expected
            assert values.values == expected


def test_recipe_tuple_key_vectors_do_not_become_rectangles():
    import lichtung_plot as lp
    import pandas as pd
    from lichtung_plot.scales import Alpha

    a, b = ("site", "A"), ("site", "B")
    original = pd.DataFrame(
        {"time": [0.0, 2.0, 4.0], a: [1.0, 2.0, 3.0], b: [3.0, 4.0, 5.0]}
    )
    plot = lp.line(original, x="time", y=lp.cols[b, a]).line_alpha(
        Alpha.columns([0.25, 0.75], column_key=[b, a])
    )
    recipe = plot.get_recipe()
    built = recipe.build(
        {"data": original, "line_alpha_key": [b, a], "line_alpha": [0.25, 0.75]}
    )
    keys, values = built.get_line_alpha().get_keyed()
    assert list(keys.columns[0].values) == [b, a]
    assert values.values == (0.25, 0.75)


def test_recipe_path_conversion_rejects_a_stale_style(tmp_path):
    import lichtung_plot as lp
    from lichtung_plot.plots import CellStyle

    target = lp.table(rows=[[1]])
    style_path = tmp_path / "style.toml"
    lp.table(rows=[[2]]).table_style(CellStyle(alignment="end")).recipe(
        style_path, scope="style"
    )

    class Source:
        def __fspath__(self):
            target.set_cell_value(0, 0, 77)
            return str(style_path)

    with pytest.raises(RuntimeError, match="stale edit"):
        target.apply_style(Source())
    assert target.cell(0, 0).value == 77 and target.get_table_style() is None
