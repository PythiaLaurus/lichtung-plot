"""Coordinate positions and tick policies."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

CalendarUnit: _TypeAlias = _Literal[
    "year", "quarter", "month", "week", "day", "hour", "minute", "second"
]
LineSpace: _TypeAlias = _Literal["data", "projected"]
GuideRangeEffect: _TypeAlias = _Literal["exclude", "include"]
AspectInput: _TypeAlias = _Literal["auto", "equal"] | float

from ._native import (
    AxisInterval,
    AxisScale,
    DataCoordinate,
    DataPosition,
    MinorTicks,
    TickContext,
    TickGeneration,
    TickPositions,
    TimeTickContext,
    TimeTicks,
)

__all__ = [
    "AspectInput",
    "AxisInterval",
    "AxisScale",
    "CalendarUnit",
    "DataCoordinate",
    "DataPosition",
    "GuideRangeEffect",
    "LineSpace",
    "MinorTicks",
    "TickContext",
    "TickGeneration",
    "TickPositions",
    "TimeTickContext",
    "TimeTicks",
]
