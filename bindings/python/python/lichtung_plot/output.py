"""Publication formats, frozen pages and immutable color pixel buffers.

Page coordinates are CSS pixels measured from the top left. Initially clip to
the viewport. Each push lasts through its matching pop. A tile's items belong
to its cell. Glyph spans and clusters are UTF-8 byte offsets in the run source;
apply each glyph's transform to its design outline and fill it with nonzero
winding. Font embedding flags do not replace the publisher's licence checks."""

from typing import Literal as _Literal, Protocol as _Protocol, TypeAlias as _TypeAlias

from ._native import (
    DeviceCapabilities, DeviceWriter, DeviceTarget, JobInfo, PageInfo, PointFrame, PageSnapshot, Pages, PdfBookmark, PublicationJob,
    DocumentMetadata,
    ExportRegion,
    PixelBuffer,
    AccessibilityReport,
    AccessibilityNode,
    AccessibilitySummary,
    PublicationSpec,
    PublicationReport,
    PublicationFinding,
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
from ._display import mime_bundle as mime_bundle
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

Graphics: _TypeAlias = _Literal["mixed", "vector_only"]
PublicationVenue: _TypeAlias = _Literal["nature", "science", "chi", "custom"]
PublicationSeverity: _TypeAlias = _Literal["warning", "advisory", "limitation"]
PublicationCheck: _TypeAlias = _Literal[
    "height",
    "text_size",
    "panel_tag",
    "math_text",
    "stroke_width",
    "marker_size",
    "raster_resolution",
    "font_embedding",
    "transform",
    "clipping",
    "path_classification",
    "unknown_role",
    "external_svg",
]
PublicationUnit: _TypeAlias = _Literal["mm", "pt", "dpi"]
_OtherFormatName: _TypeAlias = _Literal["svg", "html", "png", "pdf", "avif", "jp2", "ps", "eps", "emf", "wmf", "pict", "bmp", "ppm", "sgi", "psd", "svgz", "rgba", "gif", "jpeg", "webp", "tiff"]
FormatName: _TypeAlias = _OtherFormatName | _Literal["pictex", "pgf", "pgf_bundle"]
PngCompression: _TypeAlias = _Literal["none", "fast", "balanced", "high"]
PixelFormat: _TypeAlias = _Literal["rgba8", "bgra8", "rgb8", "premultiplied_rgba8", "premultiplied_bgra8"]
RowOrder: _TypeAlias = _Literal["top_down", "bottom_up"]
RegionInput: _TypeAlias = _Rect | _RectRef | ExportRegion | _Literal["tight"] | None
Padding: _TypeAlias = float | _Insets | _Literal["layout"] | None


class BinaryWriter(_Protocol):
    """A synchronous binary sink, borrowed only for a publication."""

    def write(self, data: bytes, /) -> int: ...


class DeviceSession(_Protocol):
    """One job's ordered page callbacks. An optional abort() cleans up on failure."""

    def begin_page(self, page: PageInfo, /) -> None: ...
    def draw_items(self, items: tuple[PublicationItem, ...], /) -> None: ...
    def end_page(self) -> None: ...
    def finish(self) -> None: ...


class PublicationDevice(_Protocol):
    """A session factory. Optional check(job: PublicationJob) runs before begin."""

    def capabilities(self) -> DeviceCapabilities: ...
    def begin(self, target: DeviceTarget, job: JobInfo, /) -> DeviceSession: ...


__all__ = [
    "mime_bundle",
    "DeviceCapabilities", "DeviceWriter", "DeviceTarget", "DeviceSession",
    "JobInfo", "PageInfo", "PointFrame", "PageSnapshot", "Pages", "PdfBookmark", "PublicationDevice", "PublicationJob",
    "DocumentMetadata",
    "FormatName", "Graphics",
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
    "AccessibilityReport",
    "AccessibilityNode",
    "AccessibilitySummary",
    "PublicationSpec",
    "PublicationReport",
    "PublicationFinding",
    "PublicationVenue",
    "PublicationSeverity",
    "PublicationCheck",
    "PublicationUnit",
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
