"""Source selection and data-binding values."""

from __future__ import annotations as _annotations

from dataclasses import dataclass as _dataclass
from datetime import date as _date
from enum import Enum as _Enum
from typing import Generic as _Generic, Literal as _Literal, NoReturn as _NoReturn, TypeVar as _TypeVar, TypeAlias as _TypeAlias

from ._native import (
    NumericValues,
    CategoryValues,
    BooleanValues,
    IntegerValues,
    EstimateStatusBinding,
    BindingSelector,
    DataSourceInfo,
    DataSourceRef,
    RawKeyValues,
    DateValues,
    TimeValues,
    DurationValues,
    NdArray,
    ArrayValueType,
    Bounds,
    NamedKeyValues,
    KeyColumns,
    Duration,
    TimeZone,
    Timestamp,
    LocalTimestamp,
    IntervalKey,
    UnavailableKey,
    ColumnSelector,
    ColumnsSelector,
)

class BindingSelectorKind(_Enum):
    KEY = "key"
    KEYS = "keys"
    INDEX = "index"
    INDICES = "indices"
    SLICE = "slice"
    ALL = "all"
    NUMERIC_ONLY = "numeric_only"
    WHOLE = "whole"


class BindingGeneration(_Enum):
    ROW_POSITION = "row_position"
    COLUMN_NAMES = "column_names"
    GRID_POSITION = "grid_position"
    WIDE_EXPANSION = "wide_expansion"


class ArrayElementType(_Enum):
    F64 = "f64"
    U8 = "u8"
    INTEGER = "integer"
    BOOL = "bool"
    RAW_KEY = "raw_key"
    COLOR = "color"
    TEXT = "text"
    DATE = "date"
    INSTANT = "instant"
    DURATION = "duration"
    INDEX = "index"
    POINT_SHAPE = "point_shape"
    LINE_PATTERN = "line_pattern"
    PAINT = "paint"


class DurationUnit(_Enum):
    NANOSECOND = "nanosecond"
    MICROSECOND = "microsecond"
    MILLISECOND = "millisecond"
    SECOND = "second"
    MINUTE = "minute"
    HOUR = "hour"
    DAY = "day"
    WEEK = "week"


RawKey: _TypeAlias = str | int | bool | float | tuple["RawKey", ...] | _date | Timestamp | LocalTimestamp | Duration | IntervalKey | UnavailableKey
EstimateStatus: _TypeAlias = _Literal["estimated", "not_estimable"]
KeyValues: _TypeAlias = CategoryValues | RawKeyValues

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
    "NumericValues",
    "CategoryValues",
    "BooleanValues",
    "IntegerValues",
    "EstimateStatusBinding",
    "BindingSelector",
    "BindingSelectorKind",
    "BindingGeneration",
    "DataSourceInfo",
    "DataSourceRef",
    "EstimateStatus",
    "RawKeyValues",
    "DateValues",
    "TimeValues",
    "DurationValues",
    "DurationUnit",
    "NdArray",
    "ArrayElementType",
    "ArrayValueType",
    "Bounds",
    "NamedKeyValues",
    "KeyColumns",
    "Duration",
    "TimeZone",
    "Timestamp",
    "LocalTimestamp",
    "IntervalKey",
    "UnavailableKey",
    "RawKey",
    "KeyValues",
    "ColumnSelector",
    "ColumnsSelector",
    "Wide",
]
