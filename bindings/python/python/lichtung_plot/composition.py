"""Local resources, fixed placement and immutable final composition."""

from __future__ import annotations as _annotations

from collections.abc import Sequence as _Sequence
from os import PathLike as _PathLike
from typing import Literal as _Literal, TypeAlias as _TypeAlias, TYPE_CHECKING as _TYPE_CHECKING

from ._native import (
    Composite, CompositionPlan, ImageAsset, ImageFontSubstitution, ObjectPosition, Placement,
    Output as _Output, _compose as _compose_native,
)
from .layout import (
    Anchor as _Anchor, BoxTarget as _BoxTarget, BoundaryRef as _BoundaryRef,
    PanelPath as _PanelPath, PlacePoint as _PlacePoint,
    PositionComponent as _PositionComponent, Rect as _Rect, RectRef as _RectRef,
)
from .operation import CancelToken as _CancelToken

AnchorName: _TypeAlias = _Literal[
    "top_left",
    "top",
    "top_center",
    "top_right",
    "left",
    "center_left",
    "center",
    "right",
    "center_right",
    "bottom_left",
    "bottom",
    "bottom_center",
    "bottom_right",
]
ObjectFit: _TypeAlias = _Literal["contain", "cover", "fill", "none", "scale-down"]
ImageRendering: _TypeAlias = _Literal["auto", "crisp-edges"]
PositionInput: _TypeAlias = (
    AnchorName
    | str
    | ObjectPosition
    | tuple[_PositionComponent | float, _PositionComponent | float]
)

if _TYPE_CHECKING:
    from ._native import Cell as _Cell, Element as _Element, Layer as _Layer, Text as _Text, TextPanel as _TextPanel
    from .coordinates import Axis as _Axis, AxisRef as _AxisRef, Ticks as _Ticks
    _AxisInput: _TypeAlias = _Literal["x", "y"] | _AxisRef
    from .guides import (
        Legend as _Legend, LegendEntry as _LegendEntry, LegendGroup as _LegendGroup,
        LegendSymbol as _LegendSymbol,
    )
    from ._owners import Canvas as _Canvas, Faceted as _Faceted, Plot as _Plot
    from .elements import (
        DrawnElement as _DrawnElement,
        ElementRef as _ElementRef,
        Geometry2D as _Geometry2D,
        MultiPolygon as _MultiPolygon,
        Path2D as _Path2D,
        Polygon as _Polygon,
    )
    _PlacementSource: _TypeAlias = (
        _Canvas | _Plot | _Output | Composite | ImageAsset | _Text | _TextPanel | _Axis | _Ticks
        | _Legend | _LegendGroup | _LegendEntry | _LegendSymbol | _Cell
        | _Layer | _Element | _Path2D | _Polygon | _MultiPolygon | _Geometry2D
        | _DrawnElement
        | str | _PathLike[str] | _PathLike[bytes]
    )
    _Source: _TypeAlias = _PlacementSource | _ElementRef
    _ComposeBase: _TypeAlias = _Source | _Faceted
    _CompositionInput: _TypeAlias = _Source | Placement | _Sequence[Placement]

_Slot: _TypeAlias = tuple[int, int] | _RectRef
_Box: _TypeAlias = _Rect | _RectRef | _BoxTarget | tuple[float, float, float, float]
_Point: _TypeAlias = _PlacePoint | tuple[float, float]
_AnchorInput: _TypeAlias = _Anchor | AnchorName
_ProjectionFrom: _TypeAlias = _PanelPath | tuple[_Output, _PanelPath]


def compose(
    base: _ComposeBase,
    asset: _CompositionInput,
    *,
    slot: _Slot | None = None,
    box: _Box | None = None,
    at: _Point | None = None,
    fit: ObjectFit | None = None,
    position: PositionInput | None = None,
    anchor: _AnchorInput | None = None,
    width: float | None = None,
    height: float | None = None,
    boundary: _BoundaryRef | None = None,
    projection_from: _ProjectionFrom | None = None,
    x_axis: _AxisInput | None = None,
    y_axis: _AxisInput | None = None,
    image_rendering: ImageRendering | None = None,
    expand_canvas: bool = False,
    cancel: _CancelToken | None = None,
) -> Composite:
    """Freeze ordered placements in the first base's CSS-pixel coordinate frame.

    ``anchor`` accepts an ``Anchor`` or one of the 13 anchor names:
    ``"top_left"``, ``"top"``, ``"top_center"``, ``"top_right"``, ``"left"``,
    ``"center_left"``, ``"center"``, ``"right"``, ``"center_right"``,
    ``"bottom_left"``, ``"bottom"``, ``"bottom_center"``, ``"bottom_right"``.
    ``position`` accepts an ``ObjectPosition``, a ``(x, y)`` pair of
    ``PositionComponent | float`` (bare numbers are CSS pixels), an anchor
    keyword string (e.g. ``"center"``, ``"top_left"``, ``"top left"``), or CSS
    percentage/px coordinates (e.g. ``"25% 75%"``, ``"10px 20px"``).
    """
    single_options = (slot, box, at, fit, position, anchor, width, height,
                      boundary, projection_from, x_axis, y_axis, image_rendering)
    items: _Sequence[Placement]
    if type(asset) is Placement:
        items = (asset,)
    elif isinstance(asset, _Sequence) and not isinstance(asset, (str, bytes)):
        if not all(type(item) is Placement for item in asset):
            raise TypeError("composition items must be Placement values")
        items = asset
    else:
        return _compose_native(
            base, [Placement(asset, slot=slot, box=box, at=at, fit=fit,
                             position=position, anchor=anchor, width=width,
                             height=height, boundary=boundary,
                             projection_from=projection_from,
                             x_axis=x_axis, y_axis=y_axis,
                             image_rendering=image_rendering, cancel=cancel)],
            expand_canvas=expand_canvas, cancel=cancel,
        )
    if any(option is not None for option in single_options):
        raise TypeError("a Placement or sequence already specifies its placement options")
    return _compose_native(base, items, expand_canvas=expand_canvas, cancel=cancel)


__all__ = [
    "AnchorName",
    "ImageAsset",
    "ImageFontSubstitution",
    "ObjectPosition",
    "ObjectFit",
    "ImageRendering",
    "PositionInput",
    "Placement",
    "Composite",
    "CompositionPlan",
    "compose",
]
