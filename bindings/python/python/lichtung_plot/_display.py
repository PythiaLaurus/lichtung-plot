"""Static notebook display from a single frozen figure."""

from __future__ import annotations

from typing import TYPE_CHECKING, Iterable, Literal

from ._native import Composite, Output

if TYPE_CHECKING:
    from ._owners import Canvas, Faceted, Plot

_SVG = "image/svg+xml"
_PNG = "image/png"
_TEXT = "text/plain"
_SVG_LIMIT = 2 * 1024 * 1024


def mime_bundle(
    figure: Plot | Canvas | Faceted | Output | Composite,
    include: Iterable[str] | None = None,
    exclude: Iterable[str] | None = None,
    *,
    png_scale: Literal[1, 2] = 1,
) -> tuple[dict[str, str | bytes], dict[str, dict[str, object]]]:
    """Return the data and metadata for a static notebook display.

    Choose one image from the formats allowed by the host. Setting
    ``png_scale=2`` doubles the pixel density of a PNG without changing
    its displayed size. Request only ``image/png`` to force a raster preview.
    """
    if type(png_scale) is not int or png_scale not in (1, 2):
        raise ValueError("png_scale must be 1 or 2")
    allowed = {_TEXT, _SVG, _PNG}
    if include is not None:
        allowed.intersection_update(include)
    if exclude is not None:
        allowed.difference_update(exclude)
    data: dict[str, str | bytes] = {}
    if _TEXT in allowed:
        data[_TEXT] = f"Lichtung Plot {type(figure).__name__}"
    if not allowed.intersection((_SVG, _PNG)):
        return data, {}

    if isinstance(figure, Composite):
        out = figure.output
    elif isinstance(figure, Output):
        out = figure
    else:
        out = figure.render()

    root = out.accessibility().root
    description = root.alt_text or root.label or f"Figure, {out.width:g} × {out.height:g} CSS pixels"
    if _TEXT in allowed:
        data[_TEXT] = description
    metadata: dict[str, object] = {
        "width": out.width,
        "height": out.height,
        "alt": description,
    }
    if _SVG in allowed:
        svg = out.encode("svg")
        if _PNG not in allowed or len(svg) <= _SVG_LIMIT:
            data[_SVG] = svg.decode("utf-8")
            return data, {_SVG: metadata}
        del svg
    data[_PNG] = out.encode("png", scale=png_scale)
    return data, {_PNG: metadata}
