"""Native statistical policies and owning scientific results."""

from enum import Enum as _Enum
from typing import TypeAlias as _TypeAlias


from ._native import (
    Bootstrap,
    ConfidenceInterval,
    PercentileInterval,
    StandardDeviation,
    StandardError,
    RenderWithResults,
    ScientificResultEntry,
    StatFieldInfo,
    StatResult,
    HistogramResult as _HistogramResult,
)

class BinField(_Enum):
    LOWER = "lower"
    UPPER = "upper"
    CENTER = "center"
    WIDTH = "width"
    COUNT = "count"
    MASS = "mass"
    PROBABILITY = "probability"
    FREQUENCY = "frequency"
    PERCENT = "percent"
    DENSITY = "density"


StatField: _TypeAlias = BinField
ScientificResult: _TypeAlias = _HistogramResult


__all__ = [
    "BinField",
    "StatField",
    "StatFieldInfo",
    "StatResult",
    "ScientificResult",
    "ScientificResultEntry",
    "RenderWithResults",
    "Bootstrap",
    "ConfidenceInterval",
    "PercentileInterval",
    "StandardDeviation",
    "StandardError",
]
