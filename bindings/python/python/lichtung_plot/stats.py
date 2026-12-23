"""Native statistical policies and owning scientific results."""

from enum import Enum as _Enum
from typing import TypeAlias as _TypeAlias
from .data import DataRole as _DataRole


from ._native import (
    Bandwidth,
    Bootstrap,
    ConfidenceInterval,
    PercentileInterval,
    StandardDeviation,
    StandardError,
    RenderWithResults,
    ScientificResultEntry,
    Stat,
    StatGroup,
    SampleView,
    StatField,
    StatFieldInfo,
    StatResult,
    HistogramResult as _HistogramResult,
    BoxSummary as _BoxSummary,
    RaincloudGeometry as _RaincloudGeometry,
    DensityProfiles as _DensityProfiles,
    DensityResult as _DensityResult,
    ProbabilityPlotResult as _ProbabilityPlotResult,
    NumericValues as _NumericValues,
    Fit,
    FitResult,
    FitGroupResult,
    FitObservationRows,
    FitPredictionRows,
    FitParameters,
    FitCoefficients,
    FitDiagnostics,
)

class CountPointsField(_Enum):
    X = "x"
    Y = "y"
    HUE = "hue"
    GROUP = "group"
    COUNT = "count"
    WEIGHT_SUM = "weight_sum"
    PROP = "prop"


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


class DensityField(_Enum):
    X = "x"
    DENSITY = "density"
    CUMULATIVE = "cumulative"
    GROUP = "group"
    HUE = "hue"


class FitField(_Enum):
    X = "x"
    FITTED = "fitted"
    LOWER = "lower"
    UPPER = "upper"


class SummaryField(_Enum):
    X = "x"
    GROUP = "group"
    HUE = "hue"
    ESTIMATE = "estimate"
    LOWER = "lower"
    UPPER = "upper"
    N = "n"
    WEIGHT_SUM = "weight_sum"


class WaterfallField(_Enum):
    CATEGORY = "category"
    DELTA = "delta"
    START = "start"
    END = "end"


class Kernel(_Enum):
    GAUSSIAN = "gaussian"
    EPANECHNIKOV = "epanechnikov"
    TRIANGULAR = "triangular"
    UNIFORM = "uniform"


StatFieldRef: _TypeAlias = StatField | CountPointsField | BinField | DensityField | FitField | SummaryField | WaterfallField | _DataRole
FitResponse: _TypeAlias = _NumericValues
ScientificResult: _TypeAlias = _HistogramResult | _DensityResult | _ProbabilityPlotResult | FitResult | StatResult | _BoxSummary | _DensityProfiles | _RaincloudGeometry


__all__ = [
    "SummaryField",
    "WaterfallField",
    "DensityField",
    "FitField",
    "Kernel",
    "Bandwidth",
    "Fit",
    "FitResult",
    "FitResponse",
    "FitGroupResult",
    "FitObservationRows",
    "FitPredictionRows",
    "FitParameters",
    "FitCoefficients",
    "FitDiagnostics",

    "BinField",
    "CountPointsField",
    "Stat",
    "StatGroup",
    "SampleView",
    "StatField",
    "StatFieldRef",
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
