"""Single-image publication formats and immutable color pixel buffers."""

from typing import Literal as _Literal, Protocol as _Protocol, TypeAlias as _TypeAlias

from ._native import PixelBuffer

FormatName: _TypeAlias = _Literal["svg", "png"]
PngCompression: _TypeAlias = _Literal["none", "fast", "balanced", "high"]
PixelFormat: _TypeAlias = _Literal["rgba8", "rgb8", "premultiplied_rgba8", "premultiplied_bgra8"]
RowOrder: _TypeAlias = _Literal["top_down", "bottom_up"]


class BinaryWriter(_Protocol):
    """A synchronous binary sink, borrowed only for a publication."""

    def write(self, data: bytes, /) -> int: ...


__all__ = ["FormatName", "PngCompression", "PixelBuffer", "PixelFormat", "RowOrder", "BinaryWriter"]