"""Text layout and font values."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import (
    FontFamilyReport,
    FontVariantReport,
    FontSourceIssue,
    check_fonts,
    font_families,
    TextAnchor,
    TextBounds,
    TextCoordinate,
    TextEllipsis,
    TextFit,
    TextLayout,
    TextOffset,
    TextOrientation,
    TextOverflow,
    TextPosition,
    TextRotation,
    TextVisibility,
)

FontDiscovery: _TypeAlias = _Literal["found", "not_found", "undetermined"]
FontSupport: _TypeAlias = _Literal["full", "partial", "none", "not_checked"]
FontStyle: _TypeAlias = _Literal["normal", "oblique", "italic"]

__all__ = [
    "FontFamilyReport",
    "FontVariantReport",
    "FontSourceIssue",
    "FontDiscovery",
    "FontSupport",
    "FontStyle",
    "font_families",
    "check_fonts",
    "TextAnchor",
    "TextBounds",
    "TextCoordinate",
    "TextEllipsis",
    "TextFit",
    "TextLayout",
    "TextOffset",
    "TextOrientation",
    "TextOverflow",
    "TextPosition",
    "TextRotation",
    "TextVisibility",
]
