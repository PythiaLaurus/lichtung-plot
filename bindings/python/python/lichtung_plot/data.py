"""Source selection and data-binding values."""

from __future__ import annotations as _annotations

from dataclasses import dataclass as _dataclass
from datetime import date as _date
from enum import Enum as _Enum
from collections.abc import Callable as _Callable, Mapping as _Mapping
from typing import Union as _Union, TYPE_CHECKING as _TYPE_CHECKING, Generic as _Generic, Literal as _Literal, NoReturn as _NoReturn, TypeVar as _TypeVar, TypeAlias as _TypeAlias

from ._native import (
    NumericValues,
    DataRoleRef,
    GroupKey,
    GroupKeys,
    CellValues,
    EvaluationGrid,
    GroupedObservations,
    DataDomainRef,
    DataRoleInfo,
    DataDomainInfo,
    DataComponentInfo,
    DataValue,
    PanelData,
    Recipe as _Recipe,
    _PanelRecipe,
    MemberAddress,
    ComponentPathPart,
    SourceMembers,
    SourceMembersEntry,
    SourceMember,
    AxisValues,
    BooleanBinding,
    ErrorArms,
    IntervalBands,
    SetMembership,
    RangeErrors,
    VariableValues,
    NamedNumericValues,

    CategoryValues,
    TextValues,
    BooleanValues,
    IntegerValues,
    EstimateStatusBinding,
    BindingSelector,
    DataSourceInfo,
    DataSourceRef,
    RawKeyValues,
    Date,
    DateValues,
    CfTimeReference,
    TimeValues,
    DurationValues,
    LabeledMatrix,
    NdArray,
    ArrayValueType,
    Bounds,
    NamedKeyValues,
    KeyColumns,
    Duration,
    TimeZone,
    Timestamp,
    LocalTimestamp,
    IntervalKey,
    UnavailableKey,
    ColumnSelector,
    ColumnsSelector,
)

class GroupDimension(_Enum):
    FACET_ROW = "facet_row"
    FACET_COLUMN = "facet_column"
    HUE = "hue"
    GROUP = "group"
    SERIES = "series"


class DataRole(_Enum):
    X = "x"
    Y = "y"
    Z = "z"
    CATEGORY = "category"
    VALUE = "value"
    SAMPLES = "samples"
    ESTIMATE = "estimate"
    LOWER = "lower"
    UPPER = "upper"
    CONDITION = "condition"
    TERM = "term"
    LEFT = "left"
    RIGHT = "right"
    DELTA = "delta"
    ESTIMATE_STATUS = "estimate_status"
    GROUP = "group"
    HUE = "hue"
    SERIES = "series"
    FACET_ROW = "facet_row"
    FACET_COLUMN = "facet_column"
    FACET_WRAP = "facet_wrap"
    SAMPLING_UNITS = "sampling_units"
    WEIGHTS = "weights"
    COMPARE_KEY = "compare_key"
    SPLIT = "split"
    FILL = "fill"
    COLOR = "color"
    ANNOTATION_VALUES = "annotation_values"
    DISPLAY_MASK = "display_mask"
    HIGHLIGHT_CELLS = "highlight_cells"
    LABELS = "labels"
    TEXT = "text"
    PADDING = "padding"
    POSITION = "position"
    EDGES = "edges"
    HEIGHT = "height"
    BASELINE = "baseline"
    BAR_WIDTH = "bar_width"
    BODY_WIDTH = "body_width"
    GAP = "gap"
    START = "start"
    END = "end"
    DURATION = "duration"
    FIRST = "first"
    SECOND = "second"
    WHERE = "where"
    MIDDLE = "middle"
    ERROR_ARMS = "error_arms"
    DENSITY = "density"
    CENTER = "center"
    COUNT = "count"
    KDE = "kde"
    EVALUATION_GRID = "evaluation_grid"
    GEOMETRY = "geometry"
    SUMMARY = "summary"
    CURVES = "curves"
    VARIABLES = "variables"
    TIME = "time"
    LANE = "lane"
    LINE_OFFSETS = "line_offsets"
    LINE_LENGTHS = "line_lengths"
    LANE_LOWER = "lane_lower"
    LANE_HEIGHT = "lane_height"
    DECAY_TIME = "decay_time"
    OPEN = "open"
    HIGH = "high"
    LOW = "low"
    CLOSE = "close"
    SIGNAL = "signal"
    FREQUENCY = "frequency"
    OTHER = "other"
    LAG = "lag"
    FIELD = "field"
    MESH = "mesh"
    PIXELS = "pixels"
    GRID = "grid"
    SPARSITY = "sparsity"
    ROW_COLORS = "row_colors"
    COLUMN_COLORS = "column_colors"
    ROW_ORDER = "row_order"
    COLUMN_ORDER = "column_order"
    OBSERVED = "observed"
    THEORETICAL = "theoretical"
    PLOTTING_POSITIONS = "plotting_positions"
    REFERENCE = "reference"
    COVARIANCE = "covariance"
    FIT_RESULT = "fit_result"
    FITTED = "fitted"
    RESIDUAL = "residual"
    SUCCESSES = "successes"
    TRIALS = "trials"
    JOINT_PREDICTOR = "joint_predictor"
    COVARIATE_ADJUSTMENT = "covariate_adjustment"
    PREDICTION_GRID = "prediction_grid"
    QUANTILE_LEVEL = "quantile_level"
    OFFSET = "offset"
    EXPOSURE = "exposure"
    SCORES = "scores"
    THRESHOLDS = "thresholds"
    FPR = "fpr"
    TPR = "tpr"
    RECALL = "recall"
    PRECISION = "precision"
    MEAN_PROBABILITY = "mean_probability"
    FRACTION_POSITIVE = "fraction_positive"
    PROBABILITY = "probability"
    EVENT = "event"
    ENTRY = "entry"
    CENSORS = "censors"
    RISK_TABLE = "risk_table"
    EFFECT = "effect"
    P_VALUES = "p_values"
    ADJUSTED_P_VALUES = "adjusted_p_values"
    NEGATIVE_LOG10 = "negative_log10"
    MEAN = "mean"
    DIFFERENCE = "difference"
    BIAS = "bias"
    DELTA_VALUE = "delta_value"
    THETA = "theta"
    R = "r"
    ANGULAR_WIDTH = "angular_width"
    EXPLODE = "explode"
    DIRECTION = "direction"
    SPEED = "speed"
    ANGULAR_EDGES = "angular_edges"
    SPEED_EDGES = "speed_edges"
    MASS = "mass"
    CALM_MASS = "calm_mass"
    SECTOR_MASS = "sector_mass"
    WEIBULL_SCALE = "weibull_scale"
    WEIBULL_SHAPE = "weibull_shape"
    FLAGS = "flags"
    FULL = "full"
    HALF = "half"
    COMPOSITION = "composition"
    DIMENSIONS = "dimensions"
    STAGES = "stages"
    GRAPH = "graph"
    TREE = "tree"
    PROCESS = "process"
    PORT = "port"
    FLOW = "flow"
    CONNECTIONS = "connections"
    STAGE = "stage"
    FEATURES = "features"
    TILES = "tiles"
    LON = "lon"
    LAT = "lat"
    RADIUS = "radius"
    LABEL_POSITIONS = "label_positions"
    DX = "dx"
    DY = "dy"
    DZ = "dz"
    VERTICES = "vertices"
    VERTEX_VALUES = "vertex_values"
    FACE_VALUES = "face_values"
    OCCUPIED = "occupied"
    X_EDGES = "x_edges"
    Y_EDGES = "y_edges"
    Z_EDGES = "z_edges"
    X_CORNERS = "x_corners"
    Y_CORNERS = "y_corners"
    Z_CORNERS = "z_corners"
    SEEDS = "seeds"
    PATHS = "paths"
    MESH_MARKER = "mesh_marker"
    MARKER_ROTATION = "marker_rotation"
    MARKER_SCALE = "marker_scale"
    X0 = "x0"
    Y0 = "y0"
    X1 = "x1"
    Y1 = "y1"
    STOP = "stop"
    SWEEP = "sweep"
    NOTCH_LOWER = "notch_lower"
    NOTCH_UPPER = "notch_upper"
    NORMAL_ERROR = "normal_error"
    NORMALS = "normals"
    MEASURE = "measure"
    POINT_COLOR = "point_color"
    LINE_COLOR = "line_color"
    FILL_COLOR = "fill_color"
    EDGE_COLOR = "edge_color"
    TEXT_COLOR = "text_color"
    POINT_SIZE = "point_size"
    POINT_SHAPE = "point_shape"
    LINE_WIDTH = "line_width"
    LINE_PATTERN = "line_pattern"
    FILL_PATTERN = "fill_pattern"
    EDGE_WIDTH = "edge_width"
    FONT_SIZE = "font_size"
    ROTATION = "rotation"
    HATCH_SPACING = "hatch_spacing"
    VECTOR_LENGTH = "vector_length"
    TUBE_RADIUS = "tube_radius"
    FLOW_WIDTH = "flow_width"
    POINT_ALPHA = "point_alpha"
    LINE_ALPHA = "line_alpha"
    FILL_ALPHA = "fill_alpha"
    EDGE_ALPHA = "edge_alpha"
    TEXT_ALPHA = "text_alpha"
    SET_MEMBERSHIP = "set_membership"
    SEGMENT_RANGES = "segment_ranges"
    SECTOR = "sector"
    CIRCULAR_LINKS = "circular_links"
    STANDARD_ERROR = "standard_error"
    VARIANCE = "variance"
    INTERVALS = "intervals"
    QUANTILE_PROBABILITIES = "quantile_probabilities"
    QUANTILE_VALUES = "quantile_values"
    STANDARD_DEVIATION = "standard_deviation"
    CORRELATION = "correlation"
    CENTERED_RMSE = "centered_rmse"
    LOADINGS = "loadings"
    SINGULAR_VALUES = "singular_values"
    EXPLAINED_VARIANCE = "explained_variance"
    CHROMOSOME = "chromosome"
    RESPONSE = "response"
    TRUE_LABELS = "true_labels"
    PREDICTED_LABELS = "predicted_labels"
    INDIVIDUAL = "individual"
    RUG_VALUES = "rug_values"
    EVENT_CODE = "event_code"
    CUMULATIVE_HAZARD = "cumulative_hazard"
    CUMULATIVE_INCIDENCE = "cumulative_incidence"


class DataValueType(_Enum):
    COLORS = "colors"
    LABELED_MATRIX = "labeled_matrix"
    TEXT_VALUES = "text_values"
    NUMERIC_SCALAR = "numeric_scalar"
    INTEGER_SCALAR = "integer_scalar"
    NUMERIC = "numeric"
    CATEGORY = "category"
    RAW_KEYS = "raw_keys"
    BOOLEAN = "boolean"
    INTEGER = "integer"
    DATE = "date"
    INSTANT = "instant"
    DURATION = "duration"
    AXIS = "axis"
    ARRAY = "array"
    ESTIMATE_STATUSES = "estimate_statuses"
    MEASURES = "measures"
    EVALUATION_GRID = "evaluation_grid"
    HISTOGRAM_KDE = "histogram_kde"
    HISTOGRAM_GEOMETRY = "histogram_geometry"
    GEOMETRY_2D = "geometry_2d"
    PATH_2D = "path_2d"
    MULTI_POLYGON = "multi_polygon"
    RAINCLOUD_GEOMETRY = "raincloud_geometry"
    BOX_SUMMARY = "box_summary"
    LETTER_VALUES = "letter_values"
    DENSITY_PROFILES = "density_profiles"
    VARIABLES = "variables"
    KEY_COLUMNS = "key_columns"
    ALPHA_ENCODING = "alpha_encoding"
    MARK_WIDTH = "mark_width"
    BASELINE = "baseline"
    BAR_SPACING = "bar_spacing"
    INTERVAL_BANDS = "interval_bands"
    SET_MEMBERSHIP = "set_membership"
    ERROR_ARMS = "error_arms"


class SetMembershipKind(_Enum):
    INDICATORS = "indicators"
    COUNTS = "counts"
    MASS = "mass"


class CountMode(_Enum):
    EXCLUSIVE = "exclusive"
    INCLUSIVE = "inclusive"


class AxisValueType(_Enum):
    NUMERIC = "numeric"
    CATEGORY = "category"
    KEYS = "keys"
    DATE = "date"
    INSTANT = "instant"
    DURATION = "duration"


class MemberAddressKind(_Enum):
    SLOT = "slot"
    INDEX = "index"
    ROW_ID = "row_id"
    KEY = "key"


class ComponentPathKind(_Enum):
    FIELD = "field"
    INDEX = "index"
    KEY = "key"


class BindingSelectorKind(_Enum):
    KEY = "key"
    KEYS = "keys"
    INDEX = "index"
    INDICES = "indices"
    SLICE = "slice"
    ALL = "all"
    NUMERIC_ONLY = "numeric_only"
    WHOLE = "whole"


class BindingGeneration(_Enum):
    ROW_POSITION = "row_position"
    COLUMN_NAMES = "column_names"
    GRID_POSITION = "grid_position"
    WIDE_EXPANSION = "wide_expansion"


class ArrayElementType(_Enum):
    F64 = "f64"
    U8 = "u8"
    INTEGER = "integer"
    BOOL = "bool"
    RAW_KEY = "raw_key"
    COLOR = "color"
    TEXT = "text"
    DATE = "date"
    INSTANT = "instant"
    DURATION = "duration"
    INDEX = "index"
    POINT_SHAPE = "point_shape"
    LINE_PATTERN = "line_pattern"
    PAINT = "paint"


class DurationUnit(_Enum):
    NANOSECOND = "nanosecond"
    MICROSECOND = "microsecond"
    MILLISECOND = "millisecond"
    SECOND = "second"
    MINUTE = "minute"
    HOUR = "hour"
    DAY = "day"
    WEEK = "week"


RawKey: _TypeAlias = str | int | bool | float | tuple["RawKey", ...] | _date | Date | Timestamp | LocalTimestamp | Duration | IntervalKey | UnavailableKey
EstimateStatus: _TypeAlias = _Literal["estimated", "not_estimable"]
WaterfallMeasure: _TypeAlias = _Literal["relative", "absolute", "total"]
KeyValues: _TypeAlias = CategoryValues | RawKeyValues

DataSelector: _TypeAlias = DataRole | DataRoleRef | str

if _TYPE_CHECKING:
    from ._owners import Plot as _Plot
    from .scales import Alpha
    from .plots import BarSpacing, Baseline, BoxSummary, DensityProfiles, HistogramGeometry, HistogramKde, LetterValues, MarkWidth, RaincloudGeometry
    from ._native import Color, Text
    from .elements import Geometry2D, MultiPolygon, Path2D

DataScalar: _TypeAlias = _Union[float, int, bool, str, _date, Date, Timestamp, Duration, RawKey, "Color", "Text", EstimateStatus, WaterfallMeasure]
NativeDataValue: _TypeAlias = _Union[
    "tuple[Color, ...]",
    float, int,
    NumericValues, CategoryValues, TextValues, RawKeyValues, BooleanValues, IntegerValues,
    DateValues, TimeValues, DurationValues, AxisValues, NdArray[DataScalar], LabeledMatrix,
    tuple[EstimateStatus, ...], tuple[WaterfallMeasure, ...], VariableValues, KeyColumns, EvaluationGrid,
    "Geometry2D", "MultiPolygon", "Path2D",
    "HistogramGeometry", "HistogramKde", "RaincloudGeometry", "BoxSummary", "LetterValues", "DensityProfiles", "Alpha",
    "MarkWidth", "Baseline", "BarSpacing", IntervalBands, SetMembership, ErrorArms,
]

_UNSET: object = object()
_V = _TypeVar("_V")
_V_co = _TypeVar("_V_co", covariant=True)


@_dataclass(frozen=True, slots=True, eq=False)
class Wide(_Generic[_V_co]):
    """Choose the actual expanded cell domain or generated column identities."""

    _mode: _Literal["cells", "columns"]
    _value: _V_co | None

    @staticmethod
    def cells(values: _V) -> Wide[_V]:
        return Wide("cells", values)

    @staticmethod
    def columns() -> Wide[_NoReturn]:
        return Wide("columns", None)


class PanelRole(_Enum):
    """Source supplied to one named binding of a panel recipe."""

    X = "x"
    Y = "y"
    VALUE = "value"
    DATA = "data"


@_dataclass(frozen=True, slots=True, eq=False)
class PanelDraw:
    """A native recipe or a function over explicitly projected panel fields."""

    _draw: _Callable[[PanelData], _Plot] | _PanelRecipe
    _fields: tuple[tuple[str, str, object], ...]

    @staticmethod
    def recipe(recipe: _Recipe, *, bind: _Mapping[str, PanelRole]) -> PanelDraw:
        """Snapshot a Full Plot and map its bindings to actual panel sources.

        DATA selects only the columns required by the recipe. X and Y accept
        numeric or temporal parent axis roles; VALUE requires a numeric parent
        role, never column names.
        """
        if not isinstance(bind, _Mapping):
            raise TypeError("bind must map recipe binding names to PanelRole")
        bindings = []
        for name, role in bind.items():
            if not isinstance(name, str) or type(role) is not PanelRole:
                raise TypeError("bind must map recipe binding names to PanelRole")
            bindings.append((name, role.value))
        return PanelDraw(_PanelRecipe(recipe, bindings), ())

    @staticmethod
    def function(
        f: _Callable[[PanelData], _Plot], *,
        numeric: _Mapping[str, object] | None = None,
        category: _Mapping[str, object] | None = None,
        boolean: _Mapping[str, object] | None = None,
        id: _Mapping[str, object] | None = None,
        text_values: _Mapping[str, object] | None = None,
        estimate_status: _Mapping[str, object] | None = None,
    ) -> PanelDraw:
        if not callable(f):
            raise TypeError("panel draw must be callable")
        fields: list[tuple[str, str, object]] = []
        for kind, group in (("numeric", numeric), ("category", category),
                            ("boolean", boolean), ("id", id),
                            ("text_values", text_values),
                            ("estimate_status", estimate_status)):
            if group is not None:
                if not isinstance(group, _Mapping):
                    raise TypeError(f"{kind} must map aliases to input columns")
                fields.extend((kind, key, value) for key, value in group.items())
        return PanelDraw(f, tuple(fields))


__all__ = [
    "PanelDraw",
    "PanelRole",
    "NumericValues",
    "DataRoleRef",
    "GroupKey",
    "GroupDimension",
    "GroupKeys",
    "CellValues",
    "EvaluationGrid",
    "GroupedObservations",
    "DataDomainRef",
    "DataRoleInfo",
    "DataDomainInfo",
    "DataComponentInfo",
    "DataValue",
    "PanelData",
    "MemberAddress",
    "ComponentPathPart",
    "SourceMembers",
    "SourceMembersEntry",
    "SourceMember",
    "AxisValues",
    "VariableValues",
    "NamedNumericValues",
    "DataRole",
    "DataValueType",
    "AxisValueType",
    "MemberAddressKind",
    "ComponentPathKind",
    "DataSelector",
    "NativeDataValue",
    "DataScalar",

    "CategoryValues",
    "TextValues",
    "BooleanValues",
    "IntegerValues",
    "EstimateStatusBinding",
    "BindingSelector",
    "BindingSelectorKind",
    "BindingGeneration",
    "DataSourceInfo",
    "DataSourceRef",
    "EstimateStatus",
    "WaterfallMeasure",
    "RawKeyValues",
    "Date",
    "DateValues",
    "CfTimeReference",
    "TimeValues",
    "DurationValues",
    "DurationUnit",
    "LabeledMatrix",
    "NdArray",
    "ArrayElementType",
    "ArrayValueType",
    "Bounds",
    "BooleanBinding",
    "ErrorArms",
    "IntervalBands",
    "SetMembership",
    "SetMembershipKind",
    "CountMode",
    "RangeErrors",
    "NamedKeyValues",
    "KeyColumns",
    "Duration",
    "TimeZone",
    "Timestamp",
    "LocalTimestamp",
    "IntervalKey",
    "UnavailableKey",
    "RawKey",
    "KeyValues",
    "ColumnSelector",
    "ColumnsSelector",
    "Wide",
]
