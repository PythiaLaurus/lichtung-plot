"""Typed errors for data lookups and host column selection."""

import lichtung_plot as lp
import pytest
from lichtung_plot.data import DataRole, DataValueType
from lichtung_plot.errors import OperationPhase, StaleReference, WrongType


def test_stale_role_identifies_the_replacement_after_an_edit():
    plot = lp.scatter(x=[0., 1.], y=[2., 3.]).point_alpha([.1, .2])
    old = plot.data(DataRole.POINT_ALPHA).info.reference
    plot.point_alpha([.3, .4])
    current = plot.data(DataRole.POINT_ALPHA).info.reference
    assert old != current
    with pytest.raises(lp.DataError) as error:
        plot.data(old)
    details = error.value.diagnostic.details
    assert isinstance(details, StaleReference)
    assert details.reference == old
    assert details.current == current
    with pytest.raises(AttributeError):
        error.value.diagnostic = None
    with pytest.raises(AttributeError):
        details.current = None


def test_wrong_accessor_reports_requested_and_actual_data_types():
    values = lp.scatter(x=[0.], y=[2.]).data(DataRole.Y)
    with pytest.raises(TypeError) as error:
        values.category()
    diagnostic = error.value.diagnostic
    assert diagnostic.context.role is DataRole.Y
    assert isinstance(diagnostic.details, WrongType)
    assert diagnostic.details.expected is DataValueType.CATEGORY
    assert diagnostic.details.actual is DataValueType.NUMERIC


def test_missing_tuple_is_one_key_error_argument():
    pd = pytest.importorskip("pandas")
    missing = ("measurement", 2**100 + 1)
    with pytest.raises(KeyError) as error:
        lp.scatter(pd.DataFrame({"y": [1.]}), x=lp.col[missing], y="y")
    assert error.value.args == (missing,)


def test_pandas_ambiguous_tuple_identifies_nonadjacent_columns():
    pd = pytest.importorskip("pandas")
    key = ("measurement", 2**100 + 1)
    columns = pd.MultiIndex.from_tuples([key, ("y", 0), key])
    table = pd.DataFrame([[1., 2., 3.]], columns=columns)
    with pytest.raises(lp.DataError) as error:
        lp.scatter(table, x=lp.col[key], y=[2.])
    diagnostic = error.value.diagnostic
    assert diagnostic.context.binding == key
    assert diagnostic.context.operation is OperationPhase.BIND
    assert [c.address.value for c in diagnostic.details.candidates] == [0, 2]


def test_member_lookup_preserves_oversized_signed_index_and_domain_shape():
    result = lp.qq(value=[1., 2., 3.]).stat_result()
    domain, = result.domains()
    index = (0, -(2**180 + 1))
    with pytest.raises(IndexError) as error:
        result.members(index, domain=domain.reference)
    details = error.value.diagnostic.details
    assert details.index == index
    assert details.shape == domain.shape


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
