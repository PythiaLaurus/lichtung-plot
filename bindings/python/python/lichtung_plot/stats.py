"""Native statistical policies and owning scientific results."""

from collections.abc import Callable as _Callable
from enum import Enum as _Enum
from typing import TypeAlias as _TypeAlias
from .data import DataRole as _DataRole


from ._native import (
    Bandwidth,
    DisplayInterval,
    KernelFunction,
    Bootstrap,
    ConfidenceInterval,
    CurveDomain,
    CurveSampling,
    Function,
    ParametricFunction,
    PercentileInterval,
    SampleResult,
    SampleSegment,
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
    IndicatorResult as _IndicatorResult,
    WaffleResult as _WaffleResult,
    DotplotResult as _DotplotResult,
    QuantileDotResult as _QuantileDotResult,
    BoxSummary as _BoxSummary,
    LetterValues as _LetterValues,
    RaincloudGeometry as _RaincloudGeometry,
    DensityProfiles as _DensityProfiles,
    DensityResult as _DensityResult,
    EcdfResult as _EcdfResult,
    HorizonResult as _HorizonResult,
    DependenceResult as _DependenceResult,
    StackplotResult as _StackplotResult,
    UpsetResult as _UpsetResult,
    EulerResult as _EulerResult,
    CalendarResult as _CalendarResult,
    StageFunnelResult as _StageFunnelResult,
    ProbabilityPlotResult as _ProbabilityPlotResult,
    NumericValues as _NumericValues,
    Fit,
    DataEllipseResult,
    CovarianceEllipseResult,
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
    CUMULATIVE_MASS = "cumulative_mass"
    CUMULATIVE_PROBABILITY = "cumulative_probability"
    CUMULATIVE_PERCENT = "cumulative_percent"
    GROUP = "group"
    HUE = "hue"


class DensityField(_Enum):
    X = "x"
    DENSITY = "density"
    CUMULATIVE = "cumulative"
    GROUP = "group"
    HUE = "hue"


class EcdfField(_Enum):
    X = "x"
    MASS = "mass"
    VALUES = "values"
    GROUP = "group"
    HUE = "hue"


class RankField(_Enum):
    """Observed position, group, input score and calculated place."""

    X = "x"
    GROUP = "group"
    SCORE = "score"
    RANK = "rank"


class FitField(_Enum):
    X = "x"
    FITTED = "fitted"
    LOWER = "lower"
    UPPER = "upper"


class IntervalField(_Enum):
    X = "x"
    GROUP = "group"
    HUE = "hue"
    LEVEL = "level"
    LOWER = "lower"
    UPPER = "upper"


class PercentileField(_Enum):
    PERCENTILE = "percentile"
    Y = "y"
    GROUP = "group"
    HUE = "hue"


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
    SERIES = "series"
    MEASURE = "measure"
    VALUE = "value"
    DELTA = "delta"
    BASELINE = "baseline"
    START = "start"
    END = "end"
    BALANCE = "balance"


class Kernel(_Enum):
    GAUSSIAN = "gaussian"
    EPANECHNIKOV = "epanechnikov"
    TRIANGULAR = "triangular"
    UNIFORM = "uniform"
    FUNCTION = "function"

    @staticmethod
    def function(
        shape: _Callable[[float], float], *,
        support: tuple[float, float] | None = None,
        integral: float | None = None,
        cdf: _Callable[[float], float] | None = None,
        atol: float = 1e-11, rtol: float = 1e-9, max_evals: int = 16_384,
    ) -> KernelFunction:
        """Declare a nonnegative shape and optionally its normalized CDF."""
        return KernelFunction(shape, support=support, integral=integral, cdf=cdf,
                              atol=atol, rtol=rtol, max_evals=max_evals)


StatFieldRef: _TypeAlias = StatField | CountPointsField | BinField | DensityField | EcdfField | RankField | FitField | SummaryField | IntervalField | PercentileField | WaterfallField | _DataRole
FitResponse: _TypeAlias = _NumericValues
ScientificResult: _TypeAlias = _WaffleResult | _HistogramResult | _IndicatorResult | _DotplotResult | _QuantileDotResult | _DensityResult | _EcdfResult | _ProbabilityPlotResult | _HorizonResult | _StageFunnelResult | _DependenceResult | _StackplotResult | DataEllipseResult | CovarianceEllipseResult | _CalendarResult | _EulerResult | _UpsetResult | FitResult | StatResult | _BoxSummary | _LetterValues | _DensityProfiles | _RaincloudGeometry | SampleResult


__all__ = [
    "SummaryField",
    "IntervalField",
    "PercentileField",
    "DisplayInterval",
    "WaterfallField",
    "DensityField",
    "EcdfField",
    "RankField",
    "FitField",
    "Kernel",
    "KernelFunction",
    "Bandwidth",
    "Fit",
    "DataEllipseResult",
    "CovarianceEllipseResult",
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
    "CurveDomain",
    "CurveSampling",
    "Function",
    "ParametricFunction",
    "PercentileInterval",
    "SampleResult",
    "SampleSegment",
    "StandardDeviation",
    "StandardError",
]
