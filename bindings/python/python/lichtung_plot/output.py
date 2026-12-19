"""Publication formats, frozen pages and immutable color pixel buffers.

Page coordinates are CSS pixels measured from the top left. Initially clip to
the viewport. Each push lasts through its matching pop. A tile's items belong
to its cell. Glyph spans and clusters are UTF-8 byte offsets in the run source;
apply each glyph's transform to its design outline and fill it with nonzero
winding. Font embedding flags do not replace the publisher's licence checks."""

from typing import Literal as _Literal, Protocol as _Protocol, TypeAlias as _TypeAlias

from ._native import (
    ExportRegion,
    PixelBuffer,
    PublicationPage,
    PublicationFont,
    PublicationImage,
    PublicationPath,
    PublicationGlyph,
    PublicationStroke,
    PublicationSolid,
    PublicationLinear,
    PublicationRadial,
    PublicationHatch,
    PublicationTile,
    PublicationPushTransform,
    PublicationPushClip,
    PublicationPushGroup,
    PublicationPop,
    PublicationFill,
    PublicationStrokeItem,
    PublicationImageItem,
    PublicationGlyphRun,
)
from .layout import Insets as _Insets, Rect as _Rect, RectRef as _RectRef

PathVerb: _TypeAlias = (
    tuple[_Literal["M", "L"], float, float]
    | tuple[_Literal["Q"], float, float, float, float]
    | tuple[_Literal["C"], float, float, float, float, float, float]
    | tuple[_Literal["A"], float, float, float, float, _Literal["stop", "sweep"], float, _Literal["degree", "radian"]]
    | tuple[_Literal["Z"]]
)
PublicationPaint: _TypeAlias = (
    PublicationSolid
    | PublicationLinear
    | PublicationRadial
    | PublicationHatch
    | PublicationTile
)
PublicationItem: _TypeAlias = (
    PublicationPushTransform
    | PublicationPushClip
    | PublicationPushGroup
    | PublicationPop
    | PublicationFill
    | PublicationStrokeItem
    | PublicationImageItem
    | PublicationGlyphRun
)

FormatName: _TypeAlias = _Literal["svg", "png"]
PngCompression: _TypeAlias = _Literal["none", "fast", "balanced", "high"]
PixelFormat: _TypeAlias = _Literal["rgba8", "rgb8", "premultiplied_rgba8", "premultiplied_bgra8"]
RowOrder: _TypeAlias = _Literal["top_down", "bottom_up"]
RegionInput: _TypeAlias = _Rect | _RectRef | ExportRegion | _Literal["tight"] | None
Padding: _TypeAlias = float | _Insets | _Literal["layout"] | None


class BinaryWriter(_Protocol):
    """A synchronous binary sink, borrowed only for a publication."""

    def write(self, data: bytes, /) -> int: ...


__all__ = [
    "FormatName",
    "PngCompression",
    "PixelBuffer",
    "PixelFormat",
    "RowOrder",
    "BinaryWriter",
    "ExportRegion",
    "RegionInput",
    "Padding",
    "PathVerb",
    "PublicationItem",
    "PublicationPaint",
    "PublicationPage",
    "PublicationFont",
    "PublicationImage",
    "PublicationPath",
    "PublicationGlyph",
    "PublicationStroke",
    "PublicationSolid",
    "PublicationLinear",
    "PublicationRadial",
    "PublicationHatch",
    "PublicationTile",
    "PublicationPushTransform",
    "PublicationPushClip",
    "PublicationPushGroup",
    "PublicationPop",
    "PublicationFill",
    "PublicationStrokeItem",
    "PublicationImageItem",
    "PublicationGlyphRun",
]
