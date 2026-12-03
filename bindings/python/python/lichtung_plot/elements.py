"""Plot annotation and element policies."""

from enum import Enum as _Enum
from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import (
    ElementRef,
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


SignificanceMark: _TypeAlias = float | _Literal["ns", "*", "**", "***", "****"]

__all__ = [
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
