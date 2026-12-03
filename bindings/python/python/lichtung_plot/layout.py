"""Layout values and borrowed facet references."""

from enum import Enum as _Enum

from ._native import (
    PanelPath,
    FacetCell,
    FacetBinding,
    FacetCellView,
    PhysicalSize,
    RelativeSpacing,
    Length,
    Insets,
    GridGap,
)

class MarginalRegion(_Enum):
    JOINT = "joint"
    TOP = "top"
    RIGHT = "right"


__all__ = [
    "PanelPath",
    "FacetCell",
    "FacetBinding",
    "MarginalRegion",
    "FacetCellView",
    "PhysicalSize",
    "RelativeSpacing",
    "Length",
    "Insets",
    "GridGap",
]
