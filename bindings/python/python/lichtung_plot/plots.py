"""Exact plot-family handles and their specialized policies."""

from enum import Enum as _Enum

from .data import BooleanBinding, ErrorArms, IntervalBands, RangeErrors, WaterfallMeasure
from ._native import (
    BarSpacing,
    Baseline,
    Cell,
    CellStyle,
    MarkWidth,
    TableField,
    HeatmapNullRowAnnotation,
    WaterfallLabels,
    RaincloudGeometry,
    BoxSummary,
    LetterLevel,
    LetterValueCenters,
    LetterValueLayers,
    LetterValues,
    DensityProfiles,
    ProfileCounts,
    ProfileMeans,
    ProfileExtrema,
    ProfileQuantiles,
    HistogramBinsData,
    HistogramResult,
    DotplotResult,
    QuantileDotResult,
    DensityResult,
    EcdfResult,
    StackplotResult,
    StageFunnelResult,
    StackObservation,
    StackNode,
    StackSpan,
    ProbabilityPlotResult,
    HistogramGeometry,
    HistogramKde,
    HistogramRugData,
    InteractionStyle,
    Position,
    PositionContext,
    PositionItem,
    PositionPlacement,
    PositionOffset,
)
from ._owners import (
    Area,
    Bar,
    Beeswarm,
    Boxplot,
    Boxenplot,
    Coefficient,
    Density,
    Dotplot,
    Dumbbell,
    Ecdf,
    Errorbar,
    Eventplot,
    FillBetween,
    Forest,
    Heatmap,
    Histogram,
    HorizontalBar,
    Interaction,
    Line,
    Stackplot,
    LinePath,
    Marginal,
    Matrix,
    Ohlc,
    PointInterval,
    Qq,
    Raincloud,
    Regression,
    Ribbon,
    Ridgeline,
    Rugplot,
    Scatter,
    StackedBar,
    StackedHorizontalBar,
    StageFunnel,
    Step,
    Stairs,
    Stem,
    Strip,
    SummaryLine,
    Table,
    Timeline,
    Trajectory,
    Violin,
    Waterfall,
)

class WidthUnit(_Enum):
    """Unit of one declared full bar/body entity width."""

    SLOT = "slot"
    DATA = "data"
    DURATION = "duration"
    PX = "px"


class GapUnit(_Enum):
    """Unit of one declared net intra-group gap."""

    FRACTION = "fraction"
    DATA = "data"
    DURATION = "duration"
    PX = "px"


class CellSide(_Enum):
    """Physical edge of a table cell."""

    TOP = "top"
    RIGHT = "right"
    BOTTOM = "bottom"
    LEFT = "left"


class StageFunnelEncoding(str, _Enum):
    """Visual geometric encoding for a stage funnel plot."""

    WIDTH = "width"
    AREA = "area"


class StageFunnelDenominator(str, _Enum):
    """Per-series percentage denominator for stage funnel labels."""

    INITIAL = "initial"
    PREVIOUS = "previous"
    TOTAL = "total"


class PlotKind(_Enum):
    SCATTER = "scatter"
    HISTOGRAM = "histogram"
    DENSITY = "density"
    ECDF = "ecdf"
    RUGPLOT = "rugplot"
    EVENTPLOT = "eventplot"
    DOTPLOT = "dotplot"
    TIMELINE = "timeline"
    OHLC = "ohlc"
    QQ = "qq"
    POINT_INTERVAL = "point_interval"
    ERRORBAR = "errorbar"
    LINE = "line"
    STEP = "step"
    STAIRS = "stairs"
    SUMMARY_LINE = "summary_line"
    TRAJECTORY = "trajectory"
    STACKPLOT = "stackplot"
    AREA = "area"
    RIBBON = "ribbon"
    FILL_BETWEEN = "fill_between"
    LINE_PATH = "line_path"
    STEM = "stem"
    STRIP = "strip"
    INTERACTION = "interaction"
    COEFFICIENT = "coefficient"
    FOREST = "forest"
    DUMBBELL = "dumbbell"
    HEATMAP = "heatmap"
    BAR = "bar"
    HORIZONTAL_BAR = "horizontal_bar"
    STACKED_BAR = "stacked_bar"
    STACKED_HORIZONTAL_BAR = "stacked_horizontal_bar"
    BOXPLOT = "boxplot"
    BOXENPLOT = "boxenplot"
    VIOLIN = "violin"
    RIDGELINE = "ridgeline"
    RAINCLOUD = "raincloud"
    REGRESSION = "regression"
    MARGINAL = "marginal"
    MATRIX = "matrix"
    BEESWARM = "beeswarm"
    WATERFALL = "waterfall"
    STAGE_FUNNEL = "stage_funnel"
    DRAWING = "drawing"
    TABLE = "table"


__all__ = [
    "BarSpacing",
    "Baseline",
    "BooleanBinding",
    "ErrorArms",
    "Errorbar",
    "GapUnit",
    "MarkWidth",
    "RangeErrors",
    "WidthUnit",
    "Cell",
    "CellSide",
    "CellStyle",
    "TableField",
    "HeatmapNullRowAnnotation",
    "WaterfallLabels",
    "WaterfallMeasure",
    "PlotKind",
    "RaincloudGeometry",
    "BoxSummary",
    "LetterLevel",
    "LetterValueCenters",
    "LetterValueLayers",
    "LetterValues",
    "DensityProfiles",
    "ProfileCounts",
    "ProfileMeans",
    "ProfileExtrema",
    "ProfileQuantiles",
    "Area",
    "Bar",
    "Beeswarm",
    "Boxenplot",
    "Boxplot",
    "Coefficient",
    "Density",
    "Dotplot",
    "DotplotResult",
    "Dumbbell",
    "Ecdf",
    "Eventplot",
    "FillBetween",
    "Forest",
    "Heatmap",
    "Histogram",
    "HistogramBinsData",
    "HistogramResult",
    "DensityResult",
    "EcdfResult",
    "StackplotResult",
    "StageFunnelResult",
    "StageFunnelEncoding",
    "StageFunnelDenominator",
    "StackObservation",
    "StackNode",
    "StackSpan",
    "Stackplot",
    "ProbabilityPlotResult",
    "QuantileDotResult",
    "HistogramGeometry",
    "HistogramKde",
    "HistogramRugData",
    "HorizontalBar",
    "Interaction",
    "InteractionStyle",
    "IntervalBands",
    "Position",
    "PositionContext",
    "PositionItem",
    "PositionPlacement",
    "PositionOffset",
    "Line",
    "LinePath",
    "Marginal",
    "Matrix",
    "Ohlc",
    "PointInterval",
    "Qq",
    "Raincloud",
    "Regression",
    "Ribbon",
    "Ridgeline",
    "Rugplot",
    "Scatter",
    "StackedBar",
    "StackedHorizontalBar",
    "StageFunnel",
    "Step",
    "Stairs",
    "Stem",
    "Strip",
    "SummaryLine",
    "Table",
    "Timeline",
    "Trajectory",
    "Violin",
    "Waterfall",
]
