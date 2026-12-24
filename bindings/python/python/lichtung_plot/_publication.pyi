"""Device-specific options shared by configured, composed and frozen figures."""

from typing import Iterable, Literal, overload
from ._native import Color, DocumentMetadata, OpaqueColor, Output, _Path
from .operation import CancelToken
from .output import BinaryWriter, Graphics, Padding, PngCompression, PublicationDevice, RegionInput

class _SinglePublication:
    def _repr_mimebundle_(
        self, include: Iterable[str] | None = None, exclude: Iterable[str] | None = None,
    ) -> tuple[dict[str, str | bytes], dict[str, dict[str, object]]]: ...
    def svg(
        self, path: _Path, *, preserve_text: bool = False, emit_element_ids: bool = False,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def svgz(
        self, path: _Path, *, preserve_text: bool = False, emit_element_ids: bool = False,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        compression_level: int | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def avif(
        self, path: _Path, *,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    def gif(
        self, path: _Path, *,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None,
        threshold: float | None = None, comment: str | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    def jpeg(
        self, path: _Path, *,
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    def webp(
        self, path: _Path, *,
        lossless: bool = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    def tiff(
        self, path: _Path, *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    def pgf(
        self, path: _Path, *, text: Literal["outline", "document"] = "outline",
        graphics: Graphics = "mixed", raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...
    def pgf_bundle(
        self, path: _Path, *, text: Literal["outline", "document"] = "outline",
        graphics: Graphics = "mixed", raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...
    def ps(
        self, path: _Path, *, text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...
    def eps(
        self, path: _Path, *, text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...
    def pdf(
        self, path: _Path, *, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(self, path: _Path, format: PublicationDevice, *, cancel: CancelToken | None = None) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["html"], *,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["svg"], *,
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["svgz"], *,
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["rgba"], *,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["emf"], *,
        text: Literal["outline"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["wmf"], *,
        text: Literal["outline"] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["pictex"], *,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["pict"], *,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["pgf", "pgf_bundle"], *,
        text: Literal["outline", "document"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["ps","eps"], *,
        text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["pdf"], *,
        text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["png"], *,
        dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["avif"], *,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["jp2"], *,
        lossless: bool | None = None, ratio: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["gif"], *,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None,
        threshold: float | None = None, comment: str | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["jpeg"], *,
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["webp"], *,
        lossless: bool = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["tiff"], *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["bmp"], *,
        dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["ppm"], *,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal["p3", "p6"] | None = None, maxval: int | None = None,
        transfer: Literal["bt709", "srgb"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["psd"], *,
        layers: Literal["merged", "native"] = "merged", dpi: float | None = None,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal["none", "rle"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...

    @overload
    def save_with(
        self, path: _Path, format: Literal["sgi"], *,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal["none", "rle"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...

    @overload
    def encode(self, format: PublicationDevice, *, cancel: CancelToken | None = None) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["html"], *,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["svg"], *,
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["svgz"], *,
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["rgba"], *,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["emf"], *,
        text: Literal["outline"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["wmf"], *,
        text: Literal["outline"] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["pictex"], *,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["pict"], *,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["pgf", "pgf_bundle"], *,
        text: Literal["outline", "document"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["ps","eps"], *,
        text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["pdf"], *,
        text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["png"], *,
        dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["avif"], *,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["jp2"], *,
        lossless: bool | None = None, ratio: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["gif"], *,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None,
        threshold: float | None = None, comment: str | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["jpeg"], *,
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["webp"], *,
        lossless: bool = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["tiff"], *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["bmp"], *,
        dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["ppm"], *,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal["p3", "p6"] | None = None, maxval: int | None = None,
        transfer: Literal["bt709", "srgb"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["psd"], *,
        layers: Literal["merged", "native"] = "merged", dpi: float | None = None,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal["none", "rle"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...

    @overload
    def encode(
        self, format: Literal["sgi"], *,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal["none", "rle"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...

    @overload
    def write_to(self, writer: BinaryWriter, format: PublicationDevice, *, cancel: CancelToken | None = None) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["html"], *,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["svg"], *,
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["svgz"], *,
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["rgba"], *,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["emf"], *,
        text: Literal["outline"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["wmf"], *,
        text: Literal["outline"] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["pictex"], *,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["pict"], *,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["pgf", "pgf_bundle"], *,
        text: Literal["outline", "document"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["ps","eps"], *,
        text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["pdf"], *,
        text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["png"], *,
        dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["avif"], *,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["jp2"], *,
        lossless: bool | None = None, ratio: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["gif"], *,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None,
        threshold: float | None = None, comment: str | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["jpeg"], *,
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["webp"], *,
        lossless: bool = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["tiff"], *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["bmp"], *,
        dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["ppm"], *,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal["p3", "p6"] | None = None, maxval: int | None = None,
        transfer: Literal["bt709", "srgb"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["psd"], *,
        layers: Literal["merged", "native"] = "merged", dpi: float | None = None,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal["none", "rle"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["sgi"], *,
        width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal["none", "rle"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
