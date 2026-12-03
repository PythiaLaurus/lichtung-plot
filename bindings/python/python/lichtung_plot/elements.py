"""Plot annotation and element policies."""

from enum import Enum as _Enum

from ._native import (
    ElementRef,
    SignificanceMarkStyle,
)

class LayerSlot(_Enum):
    PRIMARY = "primary"


__all__ = [
    "LayerSlot",
    "ElementRef",
    "SignificanceMarkStyle",
]
