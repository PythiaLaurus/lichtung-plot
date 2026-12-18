"""Immutable text declarations, layout, metrics and font values."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import (
    FontFamilyReport,
    FontVariantReport,
    FontSourceIssue,
    FormulaBox,
    LabelRepel,
    LocalLatex,
    PathFraction,
    PathTextMetrics,
    PathTextUnit,
    check_fonts,
    font_families,
    TextAnchor,
    TextBounds,
    TextCoordinate,
    TextEllipsis,
    TextFit,
    TextFrame,
    TextLayout,
    TextLineMetrics,
    TextMetrics,
    TextOffset,
    TextOrientation,
    TextOverflow,
    TextPosition,
    TextRotation,
    TextRun,
    TextRunStyle,
    TextTarget,
    TextVisibility,
)

FontDiscovery: _TypeAlias = _Literal["found", "not_found", "undetermined"]
FontSupport: _TypeAlias = _Literal["full", "partial", "none", "not_checked"]
FontStyle: _TypeAlias = _Literal["normal", "oblique", "italic"]
TextSyntax: _TypeAlias = _Literal["math", "mathml", "mathtext", "markdown", "html"]
TextRunKind: _TypeAlias = _Literal["plain", "math", "formula", "span", "subscript", "superscript", "scripts"]
MathStyle: _TypeAlias = _Literal["inline", "display", "script", "script_script"]
MathBreaks: _TypeAlias = _Literal["explicit", "relations", "binary", "relations_and_binary"]
MathDirection: _TypeAlias = _Literal["left_to_right", "right_to_left"]

__all__ = [
    "FontFamilyReport",
    "FontVariantReport",
    "FontSourceIssue",
    "FormulaBox",
    "LabelRepel",
    "LocalLatex",
    "PathFraction",
    "PathTextMetrics",
    "PathTextUnit",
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
    "TextFrame",
    "TextLayout",
    "TextLineMetrics",
    "TextMetrics",
    "TextOffset",
    "TextOrientation",
    "TextOverflow",
    "TextPosition",
    "TextRotation",
    "TextRun",
    "TextRunStyle",
    "TextTarget",
    "TextSyntax",
    "TextRunKind",
    "MathStyle",
    "MathBreaks",
    "MathDirection",
    "TextVisibility",
]
