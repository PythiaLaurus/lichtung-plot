"""Shared mark appearance values."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import (
    ArrowStyle,
    LinePattern,
    OpaqueColor,
    Paint,
    PaintStop,
    PathEffect,
    PointShape,
    Stroke,
)

BlendValue: _TypeAlias = _Literal[
    "normal",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color_dodge",
    "color_burn",
    "hard_light",
    "soft_light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
]
IsolationValue: _TypeAlias = _Literal["auto", "isolate"]
LineCapValue: _TypeAlias = _Literal["butt", "round", "square"]
LineJoinValue: _TypeAlias = _Literal["miter", "round", "bevel"]
FillRuleValue: _TypeAlias = _Literal["nonzero", "evenodd"]
SpreadModeValue: _TypeAlias = _Literal["pad", "reflect", "repeat"]
DashUnitValue: _TypeAlias = _Literal["px", "line_width"]
StrokeSpaceValue: _TypeAlias = _Literal["screen", "local"]
ArrowHeadValue: _TypeAlias = _Literal["open", "filled"]
ArrowEndsValue: _TypeAlias = _Literal["first", "last", "both"]

__all__ = [
    "ArrowEndsValue",
    "ArrowHeadValue",
    "ArrowStyle",
    "BlendValue",
    "DashUnitValue",
    "FillRuleValue",
    "IsolationValue",
    "LineCapValue",
    "LineJoinValue",
    "LinePattern",
    "OpaqueColor",
    "Paint",
    "PaintStop",
    "PathEffect",
    "PointShape",
    "SpreadModeValue",
    "Stroke",
    "StrokeSpaceValue",
]
