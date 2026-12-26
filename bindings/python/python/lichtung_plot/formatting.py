"""Label, numeric and temporal presentation values and borrowed formatter views."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

_FixedNumericTarget: _TypeAlias = _Literal[
    "x_tick", "y_tick", "x_minor_tick", "y_minor_tick",
    "color_label", "point_size_label", "line_width_label",
    "cell_value", "confusion_proportion", "estimate_label", "bar_label", "total", "stage_value", "stage_percent", "indicator_number", "indicator_delta",
    "point_alpha_label", "line_alpha_label", "fill_alpha_label",
]
_OwnedAxisTarget: _TypeAlias = _Literal[
    "secondary_tick", "secondary_minor_tick",
    "floating_tick", "floating_minor_tick",
]
_TableTarget: _TypeAlias = _Literal["table_value"]
NumericTarget: _TypeAlias = (
    _FixedNumericTarget | _OwnedAxisTarget | _TableTarget | _Literal["matrix_tick"]
)
TimeGranularity: _TypeAlias = _Literal[
    "year", "month", "day", "hour", "minute", "second", "subsecond"
]

from ._native import (
    Labels,
    NumericCompactRule,
    NumericCurrency,
    NumericCurrencyView,
    NumericDomain,
    NumericExplanation,
    NumericFactor,
    NumericFactorView,
    NumericFactors,
    NumericField,
    NumericGrouping,
    NumericGroupingView,
    NumericIdentity,
    NumericLabels,
    NumericLocale,
    NumericLocaleView,
    NumericOperand,
    NumericOwner,
    NumericPrecision,
    NumericPrefixes,
    NumericSetContext,
    NumericSymbols,
    NumericSymbolsView,
    NumericUnit,
    NumericUnitView,
    NumericValue,
    NumericValueContext,
    SiPrefix,
    TimeFormat,
)

__all__ = [
    "Labels",
    "NumericCompactRule",
    "NumericCurrency",
    "NumericCurrencyView",
    "NumericDomain",
    "NumericExplanation",
    "NumericFactor",
    "NumericFactorView",
    "NumericFactors",
    "NumericField",
    "NumericGrouping",
    "NumericGroupingView",
    "NumericIdentity",
    "NumericLabels",
    "NumericLocale",
    "NumericLocaleView",
    "NumericOperand",
    "NumericOwner",
    "NumericPrecision",
    "NumericPrefixes",
    "NumericSetContext",
    "NumericSymbols",
    "NumericSymbolsView",
    "NumericTarget",
    "NumericUnit",
    "NumericUnitView",
    "NumericValue",
    "NumericValueContext",
    "SiPrefix",
    "TimeFormat",
    "TimeGranularity",
]
