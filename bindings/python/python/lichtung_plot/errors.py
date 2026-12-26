"""Actual immutable native diagnostics and operation effects."""

from enum import Enum as _Enum
from typing import TypeAlias as _TypeAlias, Union as _Union

from ._native import (
    Diagnostic, ErrorContext, TextSpan, Parse, UnknownKey, IndexOutOfBounds,
    WrongType, Ambiguous, InvalidValue, ShapeMismatch, StaleReference,
    ReentrantOperation, NonConvergence, BudgetExceeded, LayoutConflict,
    Unrepresentable, MissingResource, AddressSegment, MemberReference, Unchanged, StreamPrefix,
    SequencePartial, PixelTargetIndeterminate, DevicePartial,
)
from .data import DataDomainRef as _DataDomainRef, DataRoleRef as _DataRoleRef
from .elements import ElementRef as _ElementRef

class DiagnosticKind(_Enum):
    MESSAGE = "message"
    PARSE = "parse"
    UNKNOWN_KEY = "unknown_key"
    INDEX_OUT_OF_BOUNDS = "index_out_of_bounds"
    WRONG_TYPE = "wrong_type"
    AMBIGUOUS = "ambiguous"
    INVALID_VALUE = "invalid_value"
    SHAPE_MISMATCH = "shape_mismatch"
    STALE_REFERENCE = "stale_reference"
    REENTRANT_OPERATION = "reentrant_operation"
    NON_CONVERGENCE = "non_convergence"
    BUDGET_EXCEEDED = "budget_exceeded"
    LAYOUT_CONFLICT = "layout_conflict"
    UNREPRESENTABLE = "unrepresentable"
    MISSING_RESOURCE = "missing_resource"


class OperationPhase(_Enum):
    BIND = "bind"
    CHECK = "check"
    PREPARE = "prepare"
    LAYOUT = "layout"
    FREEZE = "freeze"
    BEGIN = "begin"
    WRITE = "write"
    END_PAGE = "end_page"
    FINISH = "finish"
    INSTALL = "install"
    PUBLISH = "publish"
    PRESENT = "present"


class BudgetResource(_Enum):
    LAYOUT_ROUNDS = "layout_rounds"
    BYTES = "bytes"
    PIXELS = "pixels"
    RASTER_DIMENSION = "raster_dimension"
    RASTER_DASHES = "raster_dashes"
    FUNCTION_EVALUATIONS = "function_evaluations"


class NonConvergenceReason(_Enum):
    CYCLE = "cycle"
    ITERATION_LIMIT = "iteration_limit"


class AddressRole(_Enum):
    ROOT = "root"
    ROOT_TITLE = "root_title"
    ROOT_SUBTITLE = "root_subtitle"
    ROOT_BODY = "root_body"
    ROOT_CAPTION = "root_caption"
    PLOT_BODY = "plot_body"
    CANVAS_BODY = "canvas_body"
    CANVAS_GRID = "canvas_grid"
    FACET_GRID = "facet_grid"
    CANVAS_SHARED_LEGEND = "canvas_shared_legend"
    CANVAS_HEADER = "canvas_header"
    CANVAS_ROW_TITLE = "canvas_row_title"
    CANVAS_RANGE_GROUP = "canvas_range_group"
    CANVAS_CELL = "canvas_cell"
    CANVAS_FREE_PANEL = "canvas_free_panel"
    FACET_HEADER = "facet_header"
    FACET_ROW_TITLE = "facet_row_title"
    FACET_RANGE_GROUP = "facet_range_group"
    FACET_CELL = "facet_cell"
    DATA_PANEL = "data_panel"
    PANEL_INTERIOR = "panel_interior"
    SPECIALIZED_INTERIOR = "specialized_interior"
    MARK_LAYER = "mark_layer"
    MARK_ITEM = "mark_item"
    HEATMAP_CELL = "heatmap_cell"
    HEATMAP_MERGED_ROW = "heatmap_merged_row"
    HEATMAP_VALUE_LABEL = "heatmap_value_label"
    HEATMAP_HIGHLIGHT = "heatmap_highlight"
    BEESWARM_CATEGORY = "beeswarm_category"
    BEESWARM_POINT = "beeswarm_point"
    MARGINAL_CENTRAL = "marginal_central"
    MARGINAL_TOP = "marginal_top"
    MARGINAL_RIGHT = "marginal_right"
    MATRIX_CELL = "matrix_cell"
    MATRIX_MARK = "matrix_mark"
    CATEGORICAL_CATEGORY = "categorical_category"
    CATEGORICAL_SERIES_SLOT = "categorical_series_slot"
    CATEGORICAL_BODY_MARK = "categorical_body_mark"
    CATEGORICAL_INTERVAL = "categorical_interval"
    CATEGORICAL_VALUE_LABEL = "categorical_value_label"
    INDICATOR_NUMBER = "indicator_number"
    INDICATOR_DELTA = "indicator_delta"
    WATERFALL_BAR = "waterfall_bar"
    WATERFALL_CONNECTOR = "waterfall_connector"
    WATERFALL_BASE_LABEL = "waterfall_base_label"
    WATERFALL_TERMINAL_LABEL = "waterfall_terminal_label"
    LEGEND_SECTION = "legend_section"
    LEGEND_TITLE = "legend_title"
    LEGEND_ENTRY = "legend_entry"
    LEGEND_KEY = "legend_key"
    LEGEND_LABEL = "legend_label"
    GUIDE_TITLE = "guide_title"
    GUIDE_GRADIENT = "guide_gradient"
    GUIDE_LABEL = "guide_label"
    GUIDE_MISSING_BLOCK = "guide_missing_block"
    SURFACE = "surface"
    TEXT_PANEL_CONTENT = "text_panel_content"
    TEXT_PANEL_TITLE = "text_panel_title"
    TEXT_PANEL_BODY = "text_panel_body"
    INSIDE_GUIDE = "inside_guide"
    ANNOTATION = "annotation"
    ANNOTATION_TARGET = "annotation_target"
    OTHER_OVERLAY = "other_overlay"
    AXIS_TOP = "axis_top"
    AXIS_RIGHT = "axis_right"
    AXIS_BOTTOM = "axis_bottom"
    AXIS_LEFT = "axis_left"
    AXIS_TITLE = "axis_title"
    OUTSIDE_GUIDE_TOP = "outside_guide_top"
    OUTSIDE_GUIDE_RIGHT = "outside_guide_right"
    OUTSIDE_GUIDE_BOTTOM = "outside_guide_bottom"
    OUTSIDE_GUIDE_LEFT = "outside_guide_left"
    OUTSIDE_GUIDE_AUTO = "outside_guide_auto"
    PREFERENCE_METRIC = "preference_metric"
    TEXT = "text"
    GLYPH = "glyph"
    COMPONENT_CHILD = "component_child"


class FitKind(_Enum):
    CONSTRAINT = "constraint"
    TEXT = "text"
    TICK = "tick"
    LEGEND_OR_GUIDE = "legend_or_guide"
    TRACK_OR_RESIDUAL = "track_or_residual"
    OVERLAY_COLLISION = "overlay_collision"
    SPECIALIZED_GEOMETRY = "specialized_geometry"
    ASSIGNED_CHILD = "assigned_child"


class GlyphPaint(_Enum):
    RASTER_IMAGE = "raster_image"
    SVG_IMAGE = "svg_image"
    COLOR_LAYERS = "color_layers"


class ResourceKind(_Enum):
    FONT_FAMILY = "font_family"
    FONT_GLYPH = "font_glyph"


DiagnosticReference: _TypeAlias = _Union[_ElementRef, _DataRoleRef, _DataDomainRef, MemberReference]
DiagnosticDetails: _TypeAlias = _Union[
    Parse, UnknownKey, IndexOutOfBounds, WrongType, Ambiguous, InvalidValue, ShapeMismatch,
    StaleReference, ReentrantOperation, NonConvergence, BudgetExceeded,
    LayoutConflict, Unrepresentable, MissingResource, None,
]
OperationEffect: _TypeAlias = _Union[Unchanged, StreamPrefix, SequencePartial, PixelTargetIndeterminate, DevicePartial]


class CancelledError(RuntimeError):
    """The requested native operation was cancelled."""


class OperationError(RuntimeError):
    """A failed operation with a separately observable external effect."""

    def __init__(self, message: str, phase: OperationPhase, effect: OperationEffect,
                 context: ErrorContext, error: BaseException,
                 cleanup_error: BaseException | None = None) -> None:
        super().__init__(message)
        self._phase = phase
        self._effect = effect
        self._context = context
        self._error = error
        self._cleanup_error = cleanup_error
        self.__cause__ = error

    @property
    def phase(self) -> OperationPhase:
        return self._phase

    @property
    def effect(self) -> OperationEffect:
        return self._effect

    @property
    def context(self) -> ErrorContext:
        return self._context

    @property
    def cleanup_error(self) -> BaseException | None:
        """Secondary session abort error, if any."""
        return self._cleanup_error

    @property
    def error(self) -> BaseException:
        return self._error


__all__ = [
    "Diagnostic",
    "ErrorContext",
    "TextSpan",
    "Parse",
    "UnknownKey",
    "IndexOutOfBounds",
    "WrongType",
    "Ambiguous",
    "InvalidValue",
    "ShapeMismatch",
    "StaleReference",
    "ReentrantOperation",
    "NonConvergence",
    "BudgetExceeded",
    "LayoutConflict",
    "MissingResource",
    "Unrepresentable",
    "GlyphPaint",
    "AddressSegment",
    "MemberReference",
    "Unchanged",
    "StreamPrefix",
    "PixelTargetIndeterminate",
    "SequencePartial",
    "DevicePartial",
    "DiagnosticKind",
    "OperationPhase",
    "BudgetResource",
    "NonConvergenceReason",
    "AddressRole",
    "FitKind",
    "ResourceKind",
    "CancelledError",
    "OperationError",
    "DiagnosticReference",
    "DiagnosticDetails",
    "OperationEffect",
]
