"""Local image resources and fixed-source placement values."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import ImageAsset, ImageFontSubstitution, ObjectPosition
from .layout import PositionComponent as _PositionComponent

ObjectFit: _TypeAlias = _Literal["contain", "cover", "fill", "none", "scale-down"]
ImageRendering: _TypeAlias = _Literal["auto", "crisp-edges"]
PositionInput: _TypeAlias = str | ObjectPosition | tuple[_PositionComponent | float, _PositionComponent | float]

__all__ = [
    "ImageAsset",
    "ImageFontSubstitution",
    "ObjectPosition",
    "ObjectFit",
    "ImageRendering",
    "PositionInput",
]
