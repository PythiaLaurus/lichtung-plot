"""Exact plot-family handles and their specialized policies."""

from enum import Enum as _Enum

from ._native import (
    Cell,
    CellStyle,
    TableField,
    HeatmapNullRowAnnotation,
    WaterfallLabels,
    RaincloudGeometry,
    BoxSummary,
    DensityProfiles,
    ProfileCounts,
    HistogramBinsData,
    HistogramResult,
    DensityResult,
    EcdfResult,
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
    Bar,
    Beeswarm,
    Boxplot,
    Coefficient,
    Density,
    Dumbbell,
    Ecdf,
    Forest,
    Heatmap,
    Histogram,
    HorizontalBar,
    Interaction,
    Line,
    LinePath,
    Marginal,
    Matrix,
    PointInterval,
    Qq,
    Raincloud,
    Regression,
    Scatter,
    StackedBar,
    StackedHorizontalBar,
    Table,
    Trajectory,
    Violin,
    Waterfall,
)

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
    QQ = "qq"
    POINT_INTERVAL = "point_interval"
    LINE = "line"
    TRAJECTORY = "trajectory"
    LINE_PATH = "line_path"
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
    VIOLIN = "violin"
    RAINCLOUD = "raincloud"
    REGRESSION = "regression"
    MARGINAL = "marginal"
    MATRIX = "matrix"
    BEESWARM = "beeswarm"
    WATERFALL = "waterfall"
    DRAWING = "drawing"
    TABLE = "table"


__all__ = [
    "Cell",
    "CellSide",
    "CellStyle",
    "TableField",
    "HeatmapNullRowAnnotation",
    "WaterfallLabels",
    "PlotKind",
    "RaincloudGeometry",
    "BoxSummary",
    "DensityProfiles",
    "ProfileCounts",
    "Bar",
    "Beeswarm",
    "Boxplot",
    "Coefficient",
    "Density",
    "Dumbbell",
    "Ecdf",
    "Forest",
    "Heatmap",
    "Histogram",
    "HistogramBinsData",
    "HistogramResult",
    "DensityResult",
    "EcdfResult",
    "ProbabilityPlotResult",
    "HistogramGeometry",
    "HistogramKde",
    "HistogramRugData",
    "HorizontalBar",
    "Interaction",
    "InteractionStyle",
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
    "Scatter",
    "StackedBar",
    "StackedHorizontalBar",
    "Table",
    "Trajectory",
    "Violin",
    "Waterfall",
]
