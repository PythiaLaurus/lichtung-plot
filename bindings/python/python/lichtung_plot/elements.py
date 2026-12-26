"""Plot annotation, vector geometry, scientific object model, and picking policies."""

from enum import Enum as _Enum
from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import (
    BracketSpec,
    PlotTextAnnotation,
    PointLabels,
    ConnectorSpec,
    CurveShape,
    CustomElementContext,
    DrawnElement,
    DrawnSelector,
    ElementInfo,
    ElementMapping,
    MappingExpression,
    after_scale,
    after_stat,
    stage,
    ElementProperties,
    ElementRef,
    CellHit,
    ElementSelection,
    IntervalSelection,
    FrameId,
    Geometry2D,
    KeyedEllipses,
    KeyedPolygons,
    Hit,
    MemberKey,
    MultiPolygon,
    Path2D,
    PathText,
    PickFrame,
    PickedElement,
    PickedPart,
    PixelData,
    Polygon,
    SignificanceAnnotation,
    SignificanceBinding,
    SignificanceFacetInput,
    SignificanceLayout,
    SignificanceMarkInput,
    SignificanceMarkStyle,
    SignificanceTarget,
    SignificanceTargetInput,
)


class MappingExpressionKind(_Enum):
    INPUT = "input"
    STAT = "stat"
    LITERAL = "literal"
    PROPERTY = "property"
    BINARY = "binary"
    FUNCTION = "function"
    NORMALIZE_MAX = "normalize_max"
    WITH_ALPHA = "with_alpha"
    MIX = "mix"
    STAGE = "stage"


class AestheticProperty(_Enum):
    """Native base visual properties readable at the after_scale stage."""

    STROKE_PAINT = "stroke_paint"
    FILL_PAINT = "fill_paint"
    POINT_COLOR = "point_color"
    POINT_SIZE = "point_size"
    POINT_SHAPE = "point_shape"
    POINT_ALPHA = "point_alpha"
    POINT_OUTLINE = "point_outline"
    LINE_WIDTH = "line_width"
    LINE_PATTERN = "line_pattern"
    LINE_ALPHA = "line_alpha"
    FILL_PATTERN = "fill_pattern"
    FILL_ALPHA = "fill_alpha"
    EDGE_COLOR = "edge_color"
    EDGE_WIDTH = "edge_width"
    EDGE_ALPHA = "edge_alpha"
    TEXT_COLOR = "text_color"
    TEXT_ALPHA = "text_alpha"
    FONT_SIZE = "font_size"
    ROTATION = "rotation"
    HATCH_SPACING = "hatch_spacing"
    VECTOR_LENGTH = "vector_length"
    TUBE_RADIUS = "tube_radius"
    FLOW_WIDTH = "flow_width"


class MappingOp(str, _Enum):
    ADD = "add"
    SUBTRACT = "subtract"
    MULTIPLY = "multiply"
    DIVIDE = "divide"


class LayerSlot(_Enum):
    PRIMARY = "primary"


class ElementRole(_Enum):
    """Semantic roles of declared layers, groups and marks."""

    LAYER = "layer"
    GROUP = "group"
    POINT = "point"
    LINE = "line"
    SEGMENT = "segment"
    BRACKET = "bracket"
    PATH = "path"
    RECTANGLE = "rectangle"
    POLYGON = "polygon"
    TEXT = "text"
    PANEL_TAG = "panel_tag"
    PATH_TEXT = "path_text"
    IMAGE = "image"
    CUSTOM = "custom"
    BAND = "band"
    AREA = "area"
    BIN = "bin"
    DENSITY_CURVE = "density_curve"
    DENSITY_FILL = "density_fill"
    RUG = "rug"
    EVENT = "event"
    TIMELINE_SPAN = "timeline_span"
    ELLIPSE = "ellipse"
    CANDLE_BODY = "candle_body"
    WICK = "wick"
    OPEN_TICK = "open_tick"
    CLOSE_TICK = "close_tick"
    BOX_BODY = "box_body"
    WHISKER = "whisker"
    WHISKER_CAP = "whisker_cap"
    MEDIAN = "median"
    MIDDLE_LINE = "middle_line"
    MEAN = "mean"
    OUTLIER = "outlier"
    VIOLIN_BODY = "violin_body"
    INNER_POINT = "inner_point"
    INNER_STICK = "inner_stick"
    QUANTILE = "quantile"
    EXTREMA = "extrema"
    RAW_POINT = "raw_point"
    STRIP_POINT = "strip_point"
    BAR = "bar"
    FUNNEL_STAGE = "funnel_stage"
    ERROR_BAR = "error_bar"
    ERROR_CAP = "error_cap"
    LIMIT_MARKER = "limit_marker"
    REFERENCE_LINE = "reference_line"
    REFERENCE_BAND = "reference_band"
    SCALE_BAR = "scale_bar"
    CONNECTOR = "connector"
    ENDPOINT = "endpoint"
    STEM = "stem"
    STEM_HEAD = "stem_head"
    FIT_LINE = "fit_line"
    DATA_LABEL = "data_label"
    INDICATOR_NUMBER = "indicator_number"
    INDICATOR_DELTA = "indicator_delta"
    STATUS_LABEL = "status_label"
    MISSING_MARK = "missing_mark"
    MISSING_ROW = "missing_row"
    SIGNIFICANCE = "significance"
    CELL = "cell"
    FROZEN = "frozen"


class ElementSide(_Enum):
    """Scientific side qualifier for distinct endpoints or bounds."""

    LOWER = "lower"
    UPPER = "upper"
    LEFT = "left"
    RIGHT = "right"


class ElementAttachment(_Enum):
    """Owning attachment domain of a declaration root."""

    SCIENTIFIC = "scientific"
    COMPONENT = "component"
    PANEL = "panel"


class CellRole(_Enum):
    """Painted part of a native table cell hit."""

    BODY = "body"
    ROW_HEADER = "row_header"
    COLUMN_HEADER = "column_header"


class GeometryKind(_Enum):
    """Coarse geometry kind reported by declarations and PickFrame records."""

    POINT = "point"
    LINE = "line"
    SEGMENT = "segment"
    PATH = "path"
    RECTANGLE = "rectangle"
    POLYGON = "polygon"
    TEXT = "text"
    IMAGE = "image"


class ElementSelectionKind(_Enum):
    """Discriminator for sub-declaration member selections on ElementRef."""

    ROW_ID = "row_id"
    ROW_SLOT = "row_slot"
    GROUP = "group"
    MEMBER = "member"


class MemberKind(_Enum):
    """Scientific member key categories."""

    CELL = "cell"
    AGGREGATE = "aggregate"
    BIN = "bin"
    INTERVAL = "interval"
    INDEX = "index"
    SEGMENT = "segment"
    PATH = "path"
    STAGE = "stage"
    LEVEL = "level"
    REPEAT = "repeat"


class ElementEditField(_Enum):
    """Keywords accepted by edit_elements."""

    POINT_COLOR = "point_color"
    POINT_SIZE = "point_size"
    POINT_SHAPE = "point_shape"
    POINT_ALPHA = "point_alpha"
    POINT_OUTLINE = "point_outline"
    STROKE = "stroke"
    LINE_COLOR = "line_color"
    LINE_WIDTH = "line_width"
    LINE_PATTERN = "line_pattern"
    LINE_ALPHA = "line_alpha"
    FILL = "fill"
    FILL_COLOR = "fill_color"
    FILL_PATTERN = "fill_pattern"
    FILL_ALPHA = "fill_alpha"
    OUTLINE = "outline"
    EDGE_COLOR = "edge_color"
    EDGE_WIDTH = "edge_width"
    EDGE_ALPHA = "edge_alpha"
    TEXT_COLOR = "text_color"
    TEXT_ALPHA = "text_alpha"
    FONT_SIZE = "font_size"
    ROTATION = "rotation"
    HATCH_SPACING = "hatch_spacing"
    VISIBLE = "visible"
    LINE_CAP = "line_cap"
    LINE_JOIN = "line_join"
    MITER_LIMIT = "miter_limit"
    FILL_RULE = "fill_rule"
    PATH_EFFECTS = "path_effects"
    OPACITY = "opacity"
    BLEND = "blend"
    ISOLATION = "isolation"
    TEXT_STYLE = "text_style"
    FAMILY = "family"
    WEIGHT = "weight"
    LINE_HEIGHT = "line_height"
    TEXT_LAYOUT = "text_layout"
    POINT_LAYER_COLOR = "point_layer_color"
    POINT_LAYER_RADIUS = "point_layer_radius"
    POINT_LAYER_ALPHA = "point_layer_alpha"
    SIGNIFICANCE_MARK_STYLE = "significance_mark_style"
    BAR_WIDTH = "bar_width"
    BODY_WIDTH = "body_width"
    ARROW = "arrow"
    BRACKET_DEPTH_PX = "bracket_depth_px"
    BRACKET_OFFSET_PX = "bracket_offset_px"
    TEXT = "text"
    TEXT_ANCHOR = "text_anchor"
    TEXT_OFFSET = "text_offset"
    TRANSFORM = "transform"
    PLACEMENT_ANCHOR = "placement_anchor"
    PLACEMENT_OFFSET = "placement_offset"
    CLIP = "clip"


AngleUnitValue: _TypeAlias = _Literal["degree", "radian"]
BracketShapeValue: _TypeAlias = _Literal["curly", "square"]
BracketSideValue: _TypeAlias = _Literal["left", "right"]
ImageOriginValue: _TypeAlias = _Literal["upper", "lower"]
ImageSamplingValue: _TypeAlias = _Literal["nearest", "bilinear"]
InterpolationStageValue: _TypeAlias = _Literal["rgba", "values"]
CustomScopeValue: _TypeAlias = _Literal["row", "group"]
LayerMoveTarget: _TypeAlias = _Literal["above", "below"]
DomainUseValue: _TypeAlias = _Literal["include", "ignore", "x_only", "y_only"]
SignificanceMark: _TypeAlias = float | _Literal["ns", "*", "**", "***", "****"]

__all__ = [
    "BracketSpec",
    "PlotTextAnnotation",
    "PointLabels",
    "AngleUnitValue",
    "ConnectorSpec",
    "BracketShapeValue",
    "BracketSideValue",
    "CurveShape",
    "CustomElementContext",
    "CustomScopeValue",
    "DomainUseValue",
    "DrawnElement",
    "DrawnSelector",
    "CellHit",
    "CellRole",
    "ElementAttachment",
    "ElementEditField",
    "ElementInfo",
    "ElementMapping",
    "MappingExpression",
    "MappingExpressionKind",
    "AestheticProperty",
    "MappingOp",
    "after_stat",
    "after_scale",
    "stage",
    "ElementProperties",
    "ElementRef",
    "ElementRole",
    "ElementSelection",
    "IntervalSelection",
    "ElementSelectionKind",
    "ElementSide",
    "FrameId",
    "Geometry2D",
    "KeyedEllipses",
    "KeyedPolygons",
    "GeometryKind",
    "Hit",
    "ImageOriginValue",
    "ImageSamplingValue",
    "InterpolationStageValue",
    "LayerMoveTarget",
    "LayerSlot",
    "MemberKey",
    "MemberKind",
    "MultiPolygon",
    "Path2D",
    "PathText",
    "PickFrame",
    "PickedElement",
    "PickedPart",
    "PixelData",
    "Polygon",
    "SignificanceAnnotation",
    "SignificanceBinding",
    "SignificanceFacetInput",
    "SignificanceLayout",
    "SignificanceMark",
    "SignificanceMarkInput",
    "SignificanceMarkStyle",
    "SignificanceTarget",
    "SignificanceTargetInput",
]
