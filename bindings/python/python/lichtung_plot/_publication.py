"""Forward a configurable figure to the same device as a frozen Output."""

from __future__ import annotations

from typing import Iterable, TYPE_CHECKING, Literal

from . import _native

if TYPE_CHECKING:
    from ._owners import PathInput
    from ._native import Color, DocumentMetadata, OpaqueColor, Output
    from .operation import CancelToken
    from .output import BinaryWriter, FormatName, Graphics, Padding, PublicationDevice, RegionInput


class _SinglePublication:
    __slots__ = ()
    _owner: _native._PlotOwner | _native._FacetedOwner | _native._CanvasOwner

    def _repr_mimebundle_(
        self, include: Iterable[str] | None = None, exclude: Iterable[str] | None = None,
    ) -> tuple[dict[str, str | bytes], dict[str, dict[str, object]]]:
        from ._display import mime_bundle
        return mime_bundle(self, include, exclude)

    def svg(
        self, path: PathInput, *, preserve_text: bool = False, emit_element_ids: bool = False,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        """Write an SVG and return the frozen figure."""
        return self.save_with(
            path, "svg", preserve_text=preserve_text, emit_element_ids=emit_element_ids,
            graphics=graphics, raster_dpi=raster_dpi, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def svgz(
        self, path: PathInput, *, preserve_text: bool = False, emit_element_ids: bool = False,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        compression_level: int | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        """Write a gzip-compressed SVG and return the frozen figure."""
        return self.save_with(
            path, "svgz", preserve_text=preserve_text, emit_element_ids=emit_element_ids,
            graphics=graphics, raster_dpi=raster_dpi, region=region, pad=pad,
            compression_level=compression_level,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def avif(
        self, path: PathInput, *,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output:
        """Save one AVIF image with optional Exif, XMP and an RGB profile."""
        return self.save_with(
            path, "avif", quality=quality, lossless=lossless, speed=speed, chroma=chroma,
            full_range=full_range, pasp=pasp, exif=exif, xmp=xmp, dpi=dpi, alpha=alpha,
            icc=icc, matte=matte, width=width, height=height, scale=scale, region=region,
            pad=pad, transparent=transparent, cancel=cancel,
        )

    def gif(
        self, path: PathInput, *,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None,
        threshold: float | None = None, comment: str | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output:
        """Save a single GIF with an automatic, exact or supplied palette."""
        return self.save_with(
            path, "gif", palette=palette, dither=dither, threshold=threshold, comment=comment,
            matte=matte, width=width, height=height, scale=scale,
            region=region, pad=pad, transparent=transparent, cancel=cancel,
        )

    def jpeg(
        self, path: PathInput, *,
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output:
        """Write a JPEG with an opaque background and return the frozen figure."""
        return self.save_with(
            path, "jpeg", quality=quality, matte=matte,
            dpi=dpi, width=width, height=height, scale=scale, region=region, pad=pad,
            transparent=transparent, cancel=cancel,
        )

    def webp(
        self, path: PathInput, *,
        lossless: bool = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output:
        """Write a static WebP image and return the frozen figure."""
        return self.save_with(
            path, "webp", lossless=lossless, quality=quality, matte=matte,
            dpi=dpi, width=width, height=height, scale=scale, region=region, pad=pad,
            transparent=transparent, cancel=cancel,
        )

    def tiff(
        self, path: PathInput, *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> Output:
        """Write a single-page TIFF and return the frozen figure."""
        return self.save_with(
            path, "tiff", compression=compression, matte=matte,
            dpi=dpi, width=width, height=height, scale=scale, region=region, pad=pad,
            transparent=transparent, cancel=cancel,
        )

    def pgf(
        self, path: PathInput, *, text: Literal["outline", "document"] = "outline",
        graphics: Graphics = "mixed", raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output:
        """Write one PGF picture. Use pgf_bundle for separate image resources."""
        return self.save_with(
            path, "pgf", text=text, graphics=graphics, raster_dpi=raster_dpi,
            region=region, pad=pad, transparent=transparent, matte=matte, cancel=cancel,
        )

    def pgf_bundle(
        self, path: PathInput, *, text: Literal["outline", "document"] = "outline",
        graphics: Graphics = "mixed", raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output:
        """Write figure.pgf and its relative image resources in one ZIP."""
        return self.save_with(
            path, "pgf_bundle", text=text, graphics=graphics, raster_dpi=raster_dpi,
            region=region, pad=pad, transparent=transparent, matte=matte, cancel=cancel,
        )

    def ps(
        self, path: PathInput, *, text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output:
        """Write a PostScript figure and return the frozen figure."""
        return self.save_with(path, "ps", text=text, graphics=graphics, raster_dpi=raster_dpi,
                              region=region, pad=pad, transparent=transparent,
                              matte=matte, cancel=cancel)

    def eps(
        self, path: PathInput, *, text: Literal["outline", "embedded"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output:
        """Write an encapsulated PostScript figure and return the frozen figure."""
        return self.save_with(path, "eps", text=text, graphics=graphics, raster_dpi=raster_dpi,
                              region=region, pad=pad, transparent=transparent,
                              matte=matte, cancel=cancel)

    def pdf(
        self, path: PathInput, *, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output:
        """Write a PDF and return the frozen figure.

        Text defaults to outlines. Use text="embedded" for searchable text
        and tagged=True for a reading order.
        """
        return self.save_with(path, "pdf", text=text, metadata=metadata, tagged=tagged, graphics=graphics, raster_dpi=raster_dpi,
                              region=region, pad=pad, transparent=transparent,
                              matte=matte, cancel=cancel)

    def save_with(
        self, path: PathInput, format: FormatName | PublicationDevice, **options: object,
    ) -> _native.Output:
        """Save using the selected device and return the finished figure."""
        return _native._save_with(self._owner, path, format, **options)

    def encode(self, format: FormatName | PublicationDevice, **options: object) -> bytes:
        """Encode one figure in memory, for example encode("png", width=1200)."""
        return _native._encode(self._owner, format, **options)

    def write_to(
        self, writer: BinaryWriter, format: FormatName | PublicationDevice, **options: object,
    ) -> _native.Output:
        """Write one figure to a binary stream and leave the stream open."""
        return _native._write_to(self._owner, writer, format, **options)
