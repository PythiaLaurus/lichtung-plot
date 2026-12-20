"""Coordinate positions and tick policies."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

CalendarAmbiguous: _TypeAlias = _Literal["both", "earlier", "later", "error"]
CalendarNonexistent: _TypeAlias = _Literal["skip", "next_valid", "error"]
CalendarUnit: _TypeAlias = _Literal[
    "year", "quarter", "month", "week", "day", "hour", "minute", "second"
]
LineSpace: _TypeAlias = _Literal["data", "projected"]
GuideRangeEffect: _TypeAlias = _Literal["exclude", "include"]
AspectInput: _TypeAlias = _Literal["auto", "equal"] | float
AxisSide: _TypeAlias = _Literal["bottom", "left", "top", "right"]
CoordinateFrame: _TypeAlias = _Literal["panel", "domain"]
CoordSpaceName: _TypeAlias = _Literal["data", "panel", "figure", "panel_px", "figure_px", "local"]
ClipName: _TypeAlias = _Literal["panel", "visible"]

from ._native import (
    Affine2D,
    Axis,
    AxisInterval,
    AxisOptions,
    AxisRef,
    AxisScale,
    AxisWindow2D,
    CategoryLabelSelection,
    Coordinates,
    DataClip,
    DataCoordinate,
    DataPosition,
    Domain2D,
    GridLines,
    Inverse2D,
    MinorTicks,
    SecondaryAxis,
    TickContext,
    TickGeneration,
    TickPositions,
    Ticks,
    TimeTickContext,
    TimeTicks,
    Transform2D,
    UnitTransform,
)

__all__ = [
    "Affine2D",
    "AspectInput",
    "Axis",
    "AxisInterval",
    "AxisOptions",
    "AxisRef",
    "AxisScale",
    "AxisSide",
    "AxisWindow2D",
    "CalendarAmbiguous",
    "CalendarNonexistent",
    "CalendarUnit",
    "CategoryLabelSelection",
    "ClipName",
    "CoordSpaceName",
    "CoordinateFrame",
    "Coordinates",
    "DataClip",
    "DataCoordinate",
    "DataPosition",
    "Domain2D",
    "GridLines",
    "GuideRangeEffect",
    "Inverse2D",
    "LineSpace",
    "MinorTicks",
    "SecondaryAxis",
    "TickContext",
    "TickGeneration",
    "TickPositions",
    "Ticks",
    "TimeTickContext",
    "TimeTicks",
    "Transform2D",
    "UnitTransform",
]
