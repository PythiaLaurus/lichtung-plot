"""Typed errors at the installed scientific and publication boundaries."""

import pytest
import lichtung_plot as lp
from lichtung_plot.data import DataRole, DataValueType, MemberAddressKind
from lichtung_plot.errors import (
    DiagnosticKind as Kind, OperationPhase, UnknownKey, IndexOutOfBounds,
    ShapeMismatch, WrongType, StaleReference, InvalidValue, MissingResource,
    LayoutConflict, ResourceKind, Parse, TextSpan,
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


def test_parse_diagnostic_keeps_original_pattern_and_override_context():
    from lichtung_plot.formatting import TimeFormat

    pattern = "温%%Q%F\nα+%Q tail"
    with pytest.raises(lp.DataError) as error:
        TimeFormat.concise(context_formats={"day": pattern})
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.PARSE
    assert diagnostic.message == str(error.value)
    assert "time format context_formats.day" in diagnostic.message
    assert "温%%Q%F\\nα+%Q tail" in diagnostic.message
    details = diagnostic.details
    assert isinstance(details, Parse)
    assert details.syntax == "strftime"
    span = details.span
    assert isinstance(span, TextSpan)
    assert span == diagnostic.context.span
    assert (span.start, span.end, span.line, span.column) == (12, 14, 2, 3)
    assert pattern.encode()[span.start:span.end] == b"%Q"
    with pytest.raises(AttributeError):
        details.syntax = "other"
    with pytest.raises(AttributeError):
        details.span = None
    with pytest.raises(AttributeError):
        span.start = 0
    with pytest.raises(TypeError):
        Parse()


def test_late_numeric_text_keeps_missing_glyph_and_actual_phase():
    from lichtung_plot.formatting import NumericLabels
    missing = "\U0010FFFD"
    for explanation in (False, True):
        def labels(context):
            if context.purpose == "intrinsic_probe":
                return context.format_builtin()
            if explanation:
                return NumericLabels(["1"] * len(context.values), explanation=lp.Text(missing))
            return [missing] * len(context.values)

        plot = lp.scatter(x=[0., 1., 2.], y=[2., 1., 3.]).size(800, 600)
        plot.x_tick_format(lp.NumericFormat.set_function(labels))
        with pytest.raises(lp.RenderError) as error:
            plot.preflight()
        diagnostic = error.value.diagnostic
        assert diagnostic.kind is Kind.MISSING_RESOURCE
        assert diagnostic.details.kind is ResourceKind.FONT_GLYPH
        assert diagnostic.details.scalar == ord(missing)
        assert diagnostic.context.operation is OperationPhase.LAYOUT


def test_shared_guide_conflict_retains_the_actual_raw_identity():
    from lichtung_plot.formatting import Labels
    first = lp.scatter(x=[0., 1.], y=[1., 2.]).hue(["a", "a"]).labels(Labels(mode="raw"))
    second = first.copy().labels(Labels(mode="raw", aliases=[("a", "different")]))
    canvas = lp.Canvas.grid(1, 2).panel(0, 0, first).panel(0, 1, second).legend_policy("shared")
    with pytest.raises(lp.RenderError) as error:
        canvas.preflight()
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is Kind.INVALID_VALUE
    assert diagnostic.details.value == "a"
    assert diagnostic.context.operation is OperationPhase.PREPARE


def test_pandas_complete_duplicate_labels_report_actual_candidates():
    pd = pytest.importorskip("pandas")
    from lichtung_plot.errors import Ambiguous, MemberReference

    large = 2**100 + 1
    for labels, key, slots in (
        ([large, large, "y", "other"], large, [0, 1]),
        ([large, "y", large, "other"], large, [0, 2]),
        (pd.MultiIndex.from_tuples([("m", large), ("y", 0), ("m", large), ("o", 0)]),
         ("m", large), [0, 2]),
    ):
        table = pd.DataFrame([[1., 2., 3., 4.], [2., 3., 4., 5.]], columns=labels)
        with pytest.raises(lp.DataError) as error:
            lp.scatter(table, x=lp.col[key], y=[2., 3.])
        diagnostic = error.value.diagnostic
        assert diagnostic.kind is Kind.AMBIGUOUS
        assert diagnostic.context.binding == key
        assert diagnostic.context.operation is OperationPhase.BIND
        assert isinstance(diagnostic.details, Ambiguous)
        assert all(isinstance(member, MemberReference) and member.domain is None
                   and member.address.kind is MemberAddressKind.SLOT
                   for member in diagnostic.details.candidates)
        assert [member.address.value for member in diagnostic.details.candidates] == slots

        # Unselected duplicate keys must not invalidate unique columns.
        others = [label for index, label in enumerate(labels) if index not in slots]
        chart = lp.scatter(table, x=lp.col[others[0]], y=lp.col[others[1]])
        chart.preflight()
        with pytest.raises(KeyError) as missing:
            lp.scatter(table, x=lp.col[("missing", large)], y=[2., 3.])
        assert missing.value.diagnostic.details.key == ("missing", large)


def test_invalid_member_positions_preserve_exact_index_and_known_domain_shape():
    from lichtung_plot.data import MemberAddress
    values = lp.scatter(x=[0., 1.], y=[2., 3.]).data(DataRole.Y)
    result = lp.qq(value=[1., 2., 3.]).stat_result()
    domain, = result.domains()

    for owner, shape, kwargs in (
        (values, (2,), {}),
        (result, domain.shape, {"domain": domain.reference}),
    ):
        for at, index in ((-1, (-1,)), (2**180 + 1, (2**180 + 1,)),
                          ((0, -2**180), (0, -2**180))):
            with pytest.raises(IndexError) as error:
                owner.members(at, **kwargs)
            assert error.value.diagnostic.kind is Kind.INDEX_OUT_OF_BOUNDS
            assert error.value.diagnostic.details.index == index
            assert error.value.diagnostic.details.shape == shape
        with pytest.raises(TypeError):
            owner.members(True, **kwargs)
        with pytest.raises(TypeError):
            owner.members((0, False), **kwargs)

    for make, at, index in (
        (MemberAddress.slot, -1, (-1,)),
        (MemberAddress.row_id, 2**180 + 1, (2**180 + 1,)),
        (MemberAddress.index, (0, -2**180), (0, -2**180)),
    ):
        with pytest.raises(IndexError) as error:
            make(at)
        assert error.value.diagnostic.details.index == index
        assert error.value.diagnostic.details.shape is None

def test_pandas_user_key_exception_keeps_its_original_instance_and_cause():
    pd = pytest.importorskip("pandas")

    class Key:
        armed = False

        def __hash__(self):
            if self.armed:
                raise failure from cause
            return 731

    cause = ValueError("original cause")
    failure = ArithmeticError("original key failure")
    key = Key()
    table = pd.DataFrame([[1., 2.], [3., 4.]], columns=[key, "y"])
    key.armed = True
    with pytest.raises(ArithmeticError) as error:
        lp.scatter(table, x=lp.col[key], y="y")
    assert error.value is failure and error.value.__cause__ is cause
    assert any(frame.name == "__hash__" for frame in error.traceback)
