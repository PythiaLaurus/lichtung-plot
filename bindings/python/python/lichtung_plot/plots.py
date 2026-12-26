"""Exact plot-family handles and their specialized policies."""

from enum import Enum as _Enum

from .data import BooleanBinding, CountMode, ErrorArms, IntervalBands, RangeErrors, SetMembership, SetMembershipKind, WaterfallMeasure
from ._native import (
    BarLabels,
    BarSpacing,
    Baseline,
    Cell,
    CellStyle,
    MarkWidth,
    NormalMetric,
    TableField,
    ConfusionResult,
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
    IndicatorResult,
    WaffleCell,
    WaffleResult,
    DotplotResult,
    QuantileDotResult,
    DensityResult,
    EcdfResult,
    HorizonObservation,
    HorizonResult,
    DependenceResult,
    StackplotResult,
    EulerResult,
    UpsetResult,
    StageFunnelResult,
    StackObservation,
    StackNode,
    StackSpan,
    CalendarResult,
    CalendarMonthBorder,
    CalendarYearBounds,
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
    Horizon,
    Bar,
    Beeswarm,
    Boxplot,
    Boxenplot,
    Coefficient,
    Density,
    Waffle,
    Dotplot,
    Dumbbell,
    Ecdf,
    Errorbar,
    Eventplot,
    FillBetween,
    Forest,
    ConfusionAnnotation,
    ConfusionMatrix,
    ConfusionNormalization,
    Heatmap,
    CalendarHeatmap,
    Histogram,
    HorizontalBar,
    Interaction,
    Line,
    PartialDependence,
    Stackplot,
    LinePath,
    Marginal,
    Matrix,
    Ohlc,
    PointInterval,
    Qq,
    Raincloud,
    DataEllipse,
    CovarianceEllipse,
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
    Euler,
    Upset,
    Violin,
    Indicator,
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


class BarLabelValue(_Enum):
    """Prepared scientific value displayed by a numeric bar label."""

    ENDPOINT = "endpoint"
    SEGMENT = "segment"


class BarLabelAnchor(_Enum):
    """Anchor along each prepared bar for an attached bar label."""

    CENTER = "center"
    EDGE = "edge"
    ERROR_END = "error_end"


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


class WaffleOrder(_Enum):
    ROW_MAJOR = "row_major"
    COLUMN_MAJOR = "column_major"


class WaffleStart(_Enum):
    TOP_LEFT = "top_left"
    TOP_RIGHT = "top_right"
    BOTTOM_LEFT = "bottom_left"
    BOTTOM_RIGHT = "bottom_right"


class WaffleRounding(_Enum):
    LARGEST_REMAINDER = "largest_remainder"
    NEAREST = "nearest"
    FLOOR = "floor"
    CEIL = "ceil"


class PlotKind(_Enum):
    SCATTER = "scatter"
    HISTOGRAM = "histogram"
    DENSITY = "density"
    ECDF = "ecdf"
    RUGPLOT = "rugplot"
    EVENTPLOT = "eventplot"
    WAFFLE = "waffle"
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
    PARTIAL_DEPENDENCE = "partial_dependence"
    STACKPLOT = "stackplot"
    AREA = "area"
    HORIZON = "horizon"
    RIBBON = "ribbon"
    FILL_BETWEEN = "fill_between"
    LINE_PATH = "line_path"
    STEM = "stem"
    STRIP = "strip"
    INTERACTION = "interaction"
    COEFFICIENT = "coefficient"
    FOREST = "forest"
    DUMBBELL = "dumbbell"
    CONFUSION_MATRIX = "confusion_matrix"
    HEATMAP = "heatmap"
    CALENDAR_HEATMAP = "calendar_heatmap"
    BAR = "bar"
    HORIZONTAL_BAR = "horizontal_bar"
    STACKED_BAR = "stacked_bar"
    STACKED_HORIZONTAL_BAR = "stacked_horizontal_bar"
    BOXPLOT = "boxplot"
    BOXENPLOT = "boxenplot"
    VIOLIN = "violin"
    RIDGELINE = "ridgeline"
    RAINCLOUD = "raincloud"
    DATA_ELLIPSE = "data_ellipse"
    COVARIANCE_ELLIPSE = "covariance_ellipse"
    REGRESSION = "regression"
    MARGINAL = "marginal"
    MATRIX = "matrix"
    BEESWARM = "beeswarm"
    INDICATOR = "indicator"
    WATERFALL = "waterfall"
    EULER = "euler"
    UPSET = "upset"
    STAGE_FUNNEL = "stage_funnel"
    DRAWING = "drawing"
    TABLE = "table"


class EulerMode(_Enum):
    """Area fitting or schematic set relationships."""

    EULER = "euler"
    VENN = "venn"


class EulerShape(_Enum):
    """Shape family for generated sets."""

    CIRCLE = "circle"
    ELLIPSE = "ellipse"


class EulerStatus(_Enum):
    """Reason diagram construction stopped."""

    SUPPLIED = "supplied"
    SCHEMATIC = "schematic"
    TOLERANCE = "tolerance"
    ITERATION_LIMIT = "iteration_limit"
    STALLED = "stalled"
    INFEASIBLE = "infeasible"


class IntersectionMode(_Enum):
    """How UpSet intersections are aggregated and displayed."""

    EXCLUSIVE = "exclusive"
    INCLUSIVE = "inclusive"


class IntersectionSort(_Enum):
    """Display ordering of intersections in an UpSet plot."""

    INPUT = "input"
    CARDINALITY = "cardinality"
    DEGREE = "degree"


class SetMissingPolicy(_Enum):
    """Policy for rows with null indicator or weight values."""

    REJECT = "reject"
    OMIT_NULL = "omit_null"


__all__ = [
    "BarLabelAnchor",
    "BarLabelValue",
    "BarLabels",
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
    "Horizon",
    "HorizonObservation",
    "HorizonResult",
    "Bar",
    "Beeswarm",
    "Boxenplot",
    "Boxplot",
    "Coefficient",
    "Density",
    "Waffle",
    "WaffleCell",
    "WaffleResult",
    "WaffleOrder",
    "WaffleStart",
    "WaffleRounding",
    "Dotplot",
    "DotplotResult",
    "Dumbbell",
    "Ecdf",
    "Eventplot",
    "FillBetween",
    "Forest",
    "ConfusionMatrix",
    "ConfusionNormalization",
    "ConfusionAnnotation",
    "ConfusionResult",
    "Heatmap",
    "CalendarHeatmap",
    "CalendarResult",
    "CalendarMonthBorder",
    "CalendarYearBounds",
    "Histogram",
    "HistogramBinsData",
    "HistogramResult",
    "DensityResult",
    "EcdfResult",
    "DependenceResult",
    "StackplotResult",
    "Euler",
    "EulerResult",
    "EulerStatus",
    "EulerMode",
    "EulerShape",
    "UpsetResult",
    "StageFunnelResult",
    "StageFunnelEncoding",
    "StageFunnelDenominator",
    "StackObservation",
    "StackNode",
    "StackSpan",
    "PartialDependence",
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
    "SetMembership",
    "SetMembershipKind",
    "CountMode",
    "IntersectionMode",
    "IntersectionSort",
    "SetMissingPolicy",
    "Position",
    "PositionContext",
    "PositionItem",
    "PositionPlacement",
    "PositionOffset",
    "Line",
    "LinePath",
    "NormalMetric",
    "Marginal",
    "Matrix",
    "Ohlc",
    "PointInterval",
    "Qq",
    "Raincloud",
    "DataEllipse",
    "CovarianceEllipse",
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
    "Upset",
    "Violin",
    "Indicator",
    "IndicatorResult",
    "Waterfall",
]
