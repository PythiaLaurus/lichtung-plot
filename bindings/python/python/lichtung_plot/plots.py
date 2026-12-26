"""Exact plot-family handles and their specialized policies."""

from enum import Enum as _Enum

from .data import BooleanBinding, CountMode, ErrorArms, IntervalBands, RangeErrors, SetMembership, SetMembershipKind, WaterfallMeasure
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
    EulerResult,
    UpsetResult,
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


class PlotKind(_Enum):
    SCATTER = "scatter"
    HISTOGRAM = "histogram"
    DENSITY = "density"
    ECDF = "ecdf"
    RUGPLOT = "rugplot"
    EVENTPLOT = "eventplot"
    DOTPLOT = "dotplot"
    TIMELINE = "timeline"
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
    EULER = "euler"
    UPSET = "upset"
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
    "Euler",
    "EulerResult",
    "EulerStatus",
    "EulerMode",
    "EulerShape",
    "UpsetResult",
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
    "Marginal",
    "Matrix",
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
    "Waterfall",
]
