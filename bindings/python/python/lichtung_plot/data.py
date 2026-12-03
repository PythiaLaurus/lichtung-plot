"""Source selection and data-binding values."""

from __future__ import annotations as _annotations

from dataclasses import dataclass as _dataclass
from typing import Generic as _Generic, Literal as _Literal, NoReturn as _NoReturn, TypeVar as _TypeVar

from ._native import (
    ColumnSelector,
    ColumnsSelector,
)

_UNSET: object = object()
_V = _TypeVar("_V")
_V_co = _TypeVar("_V_co", covariant=True)


@_dataclass(frozen=True, slots=True, eq=False)
class Wide(_Generic[_V_co]):
    """Choose the actual expanded cell domain or generated column identities."""

    _mode: _Literal["cells", "columns"]
    _value: _V_co | None

    @staticmethod
    def cells(values: _V) -> Wide[_V]:
        return Wide("cells", values)

    @staticmethod
    def columns() -> Wide[_NoReturn]:
        return Wide("columns", None)


__all__ = [
    "ColumnSelector",
    "ColumnsSelector",
    "Wide",
]
