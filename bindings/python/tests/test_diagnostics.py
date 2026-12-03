"""Typed errors at the installed scientific and publication boundaries."""

import pytest
import lichtung_plot as lp
from lichtung_plot.data import DataRole, DataValueType, MemberAddressKind
from lichtung_plot.errors import (
    DiagnosticKind as Kind, OperationPhase, UnknownKey, IndexOutOfBounds,
    ShapeMismatch, WrongType, StaleReference, InvalidValue, MissingResource,
    LayoutConflict, ResourceKind,
)
from lichtung_plot.elements import LayerSlot
from lichtung_plot.layout import PanelPath


def test_original_lookup_and_member_diagnostics():
    plot = lp.scatter(x=[0., 1.], y=[2., 3.])
    primary = plot.element_ref(LayerSlot.PRIMARY)

    with pytest.raises(KeyError) as error:
        plot.data(DataRole.FILL)
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.UNKNOWN_KEY
    assert isinstance(diagnostic.details, UnknownKey)
    assert diagnostic.details.key is None
    assert diagnostic.context.role is DataRole.FILL
    assert diagnostic.context.element == primary

    values = plot.data(DataRole.Y)
    with pytest.raises(TypeError) as error:
        values.category()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.WRONG_TYPE
    assert isinstance(diagnostic.details, WrongType)
    assert diagnostic.details.expected is DataValueType.CATEGORY
    assert diagnostic.details.actual is DataValueType.NUMERIC
    assert diagnostic.context.role is DataRole.Y

    with pytest.raises(IndexError) as error:
        values.members(2)
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.INDEX_OUT_OF_BOUNDS
    assert isinstance(diagnostic.details, IndexOutOfBounds)
    assert diagnostic.details.index == (2,)
    assert diagnostic.details.shape == (2,)
    assert diagnostic.context.member.kind is MemberAddressKind.SLOT
    assert diagnostic.context.member.value == 2

    with pytest.raises(IndexError) as error:
        values[2**120 + 1]
    assert error.value.diagnostic.details.index == (2**120 + 1,)
    assert error.value.diagnostic.details.shape == (2,)

    plot.point_alpha([.1, .2])
    old = plot.data(DataRole.POINT_ALPHA).info.reference
    plot.point_alpha([.3, .4])
    current = plot.data(DataRole.POINT_ALPHA).info.reference
    with pytest.raises(lp.DataError) as error:
        plot.data(old)
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.STALE_REFERENCE
    assert isinstance(diagnostic.details, StaleReference)
    assert diagnostic.details.reference == old
    assert diagnostic.details.current == current
    assert diagnostic.context.element == primary
    with pytest.raises(AttributeError):
        error.value.diagnostic = None
    with pytest.raises(AttributeError):
        diagnostic.details.current = None

    with pytest.raises(lp.DataError) as error:
        plot.copy().point_alpha([.5]).preflight()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.SHAPE_MISMATCH
    assert isinstance(diagnostic.details, ShapeMismatch)
    assert diagnostic.details.expected == (2,)
    assert diagnostic.details.actual == (1,)


def test_original_external_key_and_index_diagnostics():
    pd = pytest.importorskip("pandas")
    np = pytest.importorskip("numpy")
    missing = ("measurement", 2**100 + 1)
    with pytest.raises(KeyError) as error:
        lp.scatter(pd.DataFrame({"x": [1.], "y": [2.]}), x=lp.col[missing], y="y")
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.UNKNOWN_KEY
    assert diagnostic.details.key == missing
    assert diagnostic.context.operation is OperationPhase.BIND
    with pytest.raises(IndexError) as error:
        lp.scatter(np.array([[1., 2.]]), x=lp.col[2**120], y=1)
    assert error.value.diagnostic.details.index == (2**120,)
    assert error.value.diagnostic.details.shape == (2,)


def test_invalid_science_preserves_original_field_and_row():
    plot = lp.line(x=[0., 1., 2.], y=[2., float("inf"), 3.]).source_rows([10, 40, 70])
    with pytest.raises(lp.DataError) as error:
        plot.preflight()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.INVALID_VALUE
    assert isinstance(diagnostic.details, InvalidValue)
    assert diagnostic.details.value == float("inf")
    assert diagnostic.context.role is DataRole.Y
    assert diagnostic.context.member.kind is MemberAddressKind.ROW_ID
    assert diagnostic.context.member.value == 40
    assert diagnostic.context.panel == PanelPath.root()
    assert diagnostic.context.operation is OperationPhase.PREPARE


def test_layout_and_font_diagnostics_have_actual_addresses():
    plot = lp.scatter(x=[0., 1.], y=[1., 2.])
    with pytest.raises(lp.RenderError) as error:
        plot.copy().size(1, 1).preflight()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.LAYOUT_CONFLICT
    assert isinstance(diagnostic.details, LayoutConflict)
    assert diagnostic.details.address[0].role.value == "root"
    assert diagnostic.context.operation is OperationPhase.LAYOUT

    family = "Lichtung Diagnostic Family That Is Not Installed"
    with pytest.raises(lp.RenderError) as error:
        plot.copy().theme(lp.Theme.publication().with_font_family(family)).preflight()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.MISSING_RESOURCE
    assert isinstance(diagnostic.details, MissingResource)
    assert diagnostic.details.kind in (ResourceKind.FONT_FAMILY, ResourceKind.FONT_GLYPH)
    assert diagnostic.details.requested == (family,)


def test_text_diagnostic_locates_original_utf8_byte_span():
    plot = lp.scatter(x=[0., 1.], y=[1., 2.]).title("温\n度\x01")
    with pytest.raises(lp.DataError) as error:
        plot.preflight()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.INVALID_VALUE
    span = diagnostic.context.span
    assert (span.start, span.end, span.line, span.column) == (7, 8, 2, 2)
    assert diagnostic.details.value == "\x01"
