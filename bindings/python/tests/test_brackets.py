"""Python bracket declarations, template binding and native readback."""

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import DataCoordinate, DataPosition
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole


def test_bracket_declaration_typed_endpoints_edit_readback_and_failures():
    start = DataPosition(x=DataCoordinate.numeric(10.0), y=DataCoordinate.numeric(2.0))
    end = DataPosition(x=DataCoordinate.category("B"), y=DataCoordinate.numeric(8.0))
    span = (
        lp.Element.bracket(start, end)
        .bracket_shape("square")
        .bracket_side("right")
        .bracket_text(lp.Text("span", alt="span"))
        .bracket_depth_px(15.0)
        .bracket_offset_px(-3.0)
    )
    assert span.role == ElementRole.BRACKET
    spec = span.get_bracket()
    assert spec is not None
    assert spec.endpoints == (start, end)
    assert (spec.shape, spec.side) == ("square", "right")
    assert (spec.bracket_depth_px, spec.bracket_offset_px) == (15.0, -3.0)
    assert spec.text == lp.Text("span", alt="span")
    assert (span.get_bracket_depth_px(), span.get_bracket_offset_px()) == (15.0, -3.0)

    plot = lp.scatter(x=[0.0, 4.0], y=[0.0, 10.0]).add(
        lp.Element.bracket((1.0, 2.0), (3.0, 8.0)).bracket_text("initial"),
    )
    ref = plot.element_ref(parent=plot.element_ref(0), role=ElementRole.BRACKET)
    plot.edit_elements(ref, bracket_depth_px=None, bracket_offset_px=4.0, text="edited")
    props = plot.element_properties(ref)
    assert props.bracket_depth_px is None and props.bracket_offset_px == 4.0
    assert props.text == lp.Text("edited")
    edited = plot.read_element(ref).get_bracket()
    assert edited is not None and edited.text == lp.Text("edited")
    assert edited.endpoints is not None and edited.endpoints[0] == DataPosition(
        x=DataCoordinate.numeric(1.0), y=DataCoordinate.numeric(2.0)
    )
    assert plot.render().width > 0

    with pytest.raises(ValueError, match="bracket side"):
        span.bracket_side("above")
    with pytest.raises(TypeError):
        lp.Element.bracket((1.0, 2.0))


def test_bracket_template_binds_layer_columns_row_ids_and_readback():
    rows = {
        "x0": [0.0, 1.0], "y0": [2.0, 3.0], "x1": [3.0, 4.0], "y1": [4.0, 5.0],
        "label": ["A vs B", "C vs D"], "id": [40, 11],
    }
    layer = lp.Layer(
        [lp.Element.bracket_template()],
        data=rows,
        x0="x0", y0="y0", x1="x1", y1="y1", text="label", source_rows="id",
    )
    plot = lp.scatter(x=[0.0, 4.0], y=[1.0, 6.0]).add(layer, name="spans")
    root = plot.element_ref("spans")
    bracket = plot.element_ref(parent=root, role=ElementRole.BRACKET)
    snapshot = plot.read_element(root)
    template = snapshot.get_elements()[0].get_bracket()
    assert template is not None and template.endpoints is None
    x0 = snapshot.values(DataRole.X0)
    text = snapshot.values(DataRole.TEXT)
    assert list(x0) == [0.0, 1.0] and x0.source_rows == (40, 11)
    assert list(text) == ["A vs B", "C vs D"] and text.source_rows == (40, 11)
    plot.edit_elements(bracket.row_id(11), bracket_offset_px=5.0)
    assert plot.element_properties(bracket.row_id(11)).bracket_offset_px == 5.0
    assert plot.element_properties(bracket.row_id(40)).bracket_offset_px is None
    assert plot.preflight() is None
