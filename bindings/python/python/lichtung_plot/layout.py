"""Layout values and borrowed facet references."""

from dataclasses import dataclass as _dataclass
from enum import Enum as _Enum
from typing import Literal as _Literal, NamedTuple as _NamedTuple, Protocol as _Protocol

from ._native import (
    BadgeLayout,
    ComponentFitMiss,
    PlotComponent,
    ComponentIntrinsicContext,
    ComponentMeasureContext,
    ComponentPlacement,
    ComponentPlan,
    Constraints,
    Requirements,
    TextPanel,
    PanelPath,
    ZoomRegion,
    PanelSelection,
    PanelSlot,
    LayoutRect,
    FreePanel,
    Rect,
    RectRef,
    InkExtent,
    LabelConflict,
    LabelRepelReport,
    LayoutNode,
    AxisCollection,
    PanelTagSequence,
    SignificanceComparison,
    GridCellReport,
    PaintBatchRef,
    PaintBatch,
    BoundaryRef,
    LayoutReport,
    FacetCell,
    FacetLayout,
    FacetBinding,
    FacetCellView,
    FacetKey,
    FacetMargin,
    PhysicalSize,
    RelativeSpacing,
    Length,
    Insets,
    GridGap,
    TrackSize,
    PositionComponent,
    Anchor,
    BoxTarget,
    PlacePoint,
    RectAxisPosition,
)

@_dataclass(frozen=True, slots=True, eq=False)
class FacetVars:
    """An ordered set of actual grouping fields on one facet axis."""

    fields: tuple[object, ...]

    def __post_init__(self) -> None:
        if type(self.fields) is not tuple or len(self.fields) < 2:
            raise ValueError("nested facets require at least two fields")
        if any(isinstance(item, FacetVars) for item in self.fields):
            raise TypeError("nested fields must be single variables")

    @staticmethod
    def nested(first: object, second: object, *inner: object) -> "FacetVars":
        return FacetVars((first, second, *inner))


class MarginalRegion(_Enum):
    JOINT = "joint"
    TOP = "top"
    RIGHT = "right"


class LayoutRole(_Enum):
    VIEWPORT = "viewport"
    GRID = "grid"
    PANEL = "panel"
    PLOT_AREA = "plot_area"
    AXIS_PANEL = "axis_panel"
    AXIS_SPINE = "axis_spine"
    TEXT_PANEL = "text_panel"
    IMAGE_PANEL = "image_panel"
    FROZEN_PANEL = "frozen_panel"
    OBJECT_FRAME = "object_frame"
    RESERVED_SLOT = "reserved_slot"
    VACANT_SLOT = "vacant_slot"
    TITLE = "title"
    SUBTITLE = "subtitle"
    CAPTION = "caption"
    LEGEND = "legend"
    SHARED_LEGEND = "shared_legend"
    COLUMN_HEADER = "column_header"
    ROW_HEADER = "row_header"
    PANEL_TAG = "panel_tag"
    X_LABEL = "x_label"
    Y_LABEL = "y_label"
    ROW_TITLE = "row_title"
    FACET_STRIP = "facet_strip"
    COMPONENT_RAIL = "component_rail"

class GridCellState(_Enum):
    EMPTY = "empty"
    FILLED = "filled"
    RESERVED = "reserved"
    VACANT = "vacant"
    COVERED = "covered"

class LabelHideReason(_Enum):
    VISIBILITY = "visibility"
    OVERLAP_LIMIT = "overlap_limit"
    UNRESOLVED_CONFLICT = "unresolved_conflict"

class ReadingDirection(_Enum):
    LEFT_TO_RIGHT = "left_to_right"
    RIGHT_TO_LEFT = "right_to_left"

class TagNesting(_Enum):
    FLATTEN = "flatten"
    RESTART = "restart"

class CollectAxes(_Enum):
    NONE = "none"
    X = "x"
    Y = "y"
    BOTH = "both"

class AxisCollectionKind(_Enum):
    TICKS = "ticks"
    TITLE = "title"

class AlignmentGroup(_NamedTuple):
    """Immutable declared Canvas alignment group."""

    axis: _Literal["x", "y"]
    panels: tuple[PanelPath, ...]
    box: _Literal["plot_area", "allocated"]
    edges: _Literal["both", "start", "end", "center", "baseline"]

class PaintRole(_Enum):
    ROOT_SURFACE = "root_surface"
    PANEL_SURFACE = "panel_surface"
    GRID = "grid"
    BODY = "body"
    PRIMARY = "primary"
    OVERLAY = "overlay"
    ANNOTATION = "annotation"
    SIGNIFICANCE = "significance"
    AXES = "axes"
    LEGEND = "legend"
    PROSE = "prose"
    TEXT_PANEL = "text_panel"
    IMAGE_PANEL = "image_panel"
    FROZEN_PANEL = "frozen_panel"
    HEADERS = "headers"
    ROW_TITLES = "row_titles"
    FACET_STRIP = "facet_strip"
    SHARED_AXES = "shared_axes"
    SHARED_LEGEND = "shared_legend"
    ROOT_PROSE = "root_prose"

class ComponentLayout(_Protocol):
    """Protocol for responsive local Element.group layouts."""

    def intrinsic(self, ctx: ComponentIntrinsicContext, /) -> Requirements: ...

    def measure(
        self,
        ctx: ComponentMeasureContext,
        constraints: Constraints,
        /,
    ) -> ComponentPlan | ComponentFitMiss: ...


__all__ = [
    "BadgeLayout",
    "ComponentFitMiss",
    "PlotComponent",
    "ComponentIntrinsicContext",
    "ComponentLayout",
    "ComponentMeasureContext",
    "ComponentPlacement",
    "ComponentPlan",
    "Constraints",
    "Requirements",
    "TextPanel",
    "AlignmentGroup",
    "PanelPath",
    "ZoomRegion",
    "PanelSelection",
    "PanelSlot",
    "LayoutRect",
    "FreePanel",
    "Rect",
    "RectRef",
    "Anchor",
    "BoxTarget",
    "PlacePoint",
    "RectAxisPosition",
    "InkExtent",
    "LabelConflict",
    "LabelHideReason",
    "LabelRepelReport",
    "LayoutNode",
    "AxisCollection",
    "PanelTagSequence",
    "SignificanceComparison",
    "GridCellReport",
    "PaintBatchRef",
    "PaintBatch",
    "BoundaryRef",
    "LayoutReport",
    "LayoutRole",
    "GridCellState",
    "ReadingDirection",
    "TagNesting",
    "CollectAxes",
    "AxisCollectionKind",
    "PaintRole",
    "FacetCell",
    "FacetLayout",
    "FacetVars",
    "FacetBinding",
    "FacetKey",
    "FacetMargin",
    "MarginalRegion",
    "FacetCellView",
    "PhysicalSize",
    "RelativeSpacing",
    "Length",
    "Insets",
    "GridGap",
    "TrackSize",
    "PositionComponent",
]
