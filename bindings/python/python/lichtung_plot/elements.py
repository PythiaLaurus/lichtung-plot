"""Plot annotation and element policies."""

from enum import Enum as _Enum
from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import (
    CurveShape,
    CustomElementContext,
    ElementRef,
    Geometry2D,
    MultiPolygon,
    Path2D,
    PixelData,
    Polygon,
    SignificanceMarkStyle,
    SignificanceTarget,
    SignificanceAnnotation,
    SignificanceBinding,
    SignificanceTargetInput,
    SignificanceMarkInput,
    SignificanceFacetInput,
)

class LayerSlot(_Enum):
    PRIMARY = "primary"


AngleUnitValue: _TypeAlias = _Literal["degree", "radian"]
ImageOriginValue: _TypeAlias = _Literal["upper", "lower"]
ImageSamplingValue: _TypeAlias = _Literal["nearest", "bilinear"]
InterpolationStageValue: _TypeAlias = _Literal["rgba", "values"]
CustomScopeValue: _TypeAlias = _Literal["row", "group"]
SignificanceMark: _TypeAlias = float | _Literal["ns", "*", "**", "***", "****"]

__all__ = [
    "AngleUnitValue",
    "CurveShape",
    "CustomElementContext",
    "CustomScopeValue",
    "Geometry2D",
    "ImageOriginValue",
    "ImageSamplingValue",
    "InterpolationStageValue",
    "MultiPolygon",
    "Path2D",
    "PixelData",
    "Polygon",
    "SignificanceMark",
    "SignificanceTarget",
    "SignificanceAnnotation",
    "SignificanceBinding",
    "SignificanceTargetInput",
    "SignificanceMarkInput",
    "SignificanceFacetInput",
    "LayerSlot",
    "ElementRef",
    "SignificanceMarkStyle",
]
