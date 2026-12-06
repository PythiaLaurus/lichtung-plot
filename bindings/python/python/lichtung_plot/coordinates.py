"""Coordinate positions and tick policies."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

CalendarUnit: _TypeAlias = _Literal[
    "year", "quarter", "month", "week", "day", "hour", "minute", "second"
]
LineSpace: _TypeAlias = _Literal["data", "projected"]
GuideRangeEffect: _TypeAlias = _Literal["exclude", "include"]
AspectInput: _TypeAlias = _Literal["auto", "equal"] | float
AxisSide: _TypeAlias = _Literal["bottom", "left", "top", "right"]
CoordinateFrame: _TypeAlias = _Literal["panel", "domain"]

from ._native import (
    AxisInterval,
    AxisRef,
    AxisScale,
    Coordinates,
    DataCoordinate,
    DataPosition,
    Domain2D,
    Inverse2D,
    MinorTicks,
    SecondaryAxis,
    TickContext,
    TickGeneration,
    TickPositions,
    TimeTickContext,
    TimeTicks,
    UnitTransform,
)

__all__ = [
    "AspectInput",
    "AxisInterval",
    "AxisRef",
    "AxisScale",
    "AxisSide",
    "CalendarUnit",
    "CoordinateFrame",
    "Coordinates",
    "DataCoordinate",
    "DataPosition",
    "Domain2D",
    "GuideRangeEffect",
    "Inverse2D",
    "LineSpace",
    "MinorTicks",
    "SecondaryAxis",
    "TickContext",
    "TickGeneration",
    "TickPositions",
    "TimeTickContext",
    "TimeTicks",
    "UnitTransform",
]
