"""Color palettes, gradients, and scale configuration."""

from __future__ import annotations as _annotations

from dataclasses import dataclass as _dataclass
from enum import Enum as _Enum
from typing import (
    TYPE_CHECKING as _TYPE_CHECKING,
    Literal as _Literal,
    TypeAlias as _TypeAlias,
    TypeVar as _TypeVar,
    cast as _cast,
)

from .data import _UNSET, Bounds as _Bounds, KeyColumns as _KeyColumns, RawKey as _RawKey
from ._native import _AlphaEncoding, AlphaMapping, AlphaValues
from ._native import (
    AccentPalette,
    CategoricalColorMap,
    CategoricalColorScale,
    ColorChannel,
    ColorDomain,
    ColorRange,
    ColorExtremes,
    ColorStop,
    ComponentColorScale,
    ContinuousColorScale,
    CvdSpec,
    DivergingGradient,
    Normalization,
    QualitativePalette,
    ScaleRef,
    SequentialGradient,
    SizeScale,
    WidthScale,
    contrast_ratio,
)

ColorSpaceValue: _TypeAlias = _Literal[
    "srgb",
    "srgb_linear",
    "hsl",
    "hsv",
    "hsluv",
    "oklab",
    "oklch",
    "cielab",
    "cielch",
    "display_p3",
]
HueDirectionValue: _TypeAlias = _Literal["shorter", "longer", "increasing", "decreasing"]
GamutPolicyValue: _TypeAlias = _Literal["reduce_chroma", "clip_rgb", "error"]
TableSamplingValue: _TypeAlias = _Literal["cells", "bilinear"]
TableShapeValue: _TypeAlias = _Literal["square", "circle"]
ColorCombinationValue: _TypeAlias = _Literal["srgb_add", "srgb_sub"]


class ScaleChannel(_Enum):
    """Active aesthetic mapping channels for ``ScaleRef`` and ``scale_group``."""

    COLOR = "color"
    POINT_COLOR = "point_color"
    LINE_COLOR = "line_color"
    FILL_COLOR = "fill_color"
    EDGE_COLOR = "edge_color"
    TEXT_COLOR = "text_color"
    SIZE = "size"
    POINT_SIZE = "point_size"
    WIDTH = "width"
    LINE_WIDTH = "line_width"
    POINT_ALPHA = "point_alpha"
    LINE_ALPHA = "line_alpha"
    FILL_ALPHA = "fill_alpha"

if _TYPE_CHECKING:
    from ._owners import (
        _AlphaInput, _AlphaKeys, _CategoryInput, _DataSource, _IdInput,
        _K, _NumericInput,
    )


_RawKeyT = _TypeVar("_RawKeyT", bound=_RawKey)


@_dataclass(frozen=True, slots=True, eq=False)
class _AlphaBinding:
    scope: _Literal["keyed", "columns", "bins"]
    value: object
    keys: tuple[object, ...]
    source: object


@_dataclass(frozen=True, slots=True)
class Alpha:
    """An owned native opacity encoding, or a source binding to resolve at a setter.

    Independent selector declarations retain the distinction between an omitted
    source (the plot's main source) and explicit data=None (direct values only).
    The encoding returned by a plot's alpha getter is already fully materialized.
    """

    _declaration: _AlphaEncoding | _AlphaBinding

    @staticmethod
    def theme() -> Alpha:
        return Alpha(_AlphaEncoding.theme())

    @staticmethod
    def fixed(alpha: float) -> Alpha:
        return Alpha(_AlphaEncoding.fixed(alpha))

    @staticmethod
    def observations(values: AlphaValues | list[float] | list[int] | tuple[float, ...]) -> Alpha:
        native = values if isinstance(values, AlphaValues) else AlphaValues("Alpha", values)
        return Alpha(_AlphaEncoding.observations(native))

    @staticmethod
    def single(values: AlphaValues | list[float] | list[int] | tuple[float, ...]) -> Alpha:
        native = values if isinstance(values, AlphaValues) else AlphaValues("Alpha", values)
        return Alpha(_AlphaEncoding.single(native))

    @staticmethod
    def keyed(
        values: _NumericInput | _CategoryInput, *, keys: _AlphaKeys[_K],
        data: _DataSource | None = _cast("_DataSource | None", _UNSET),
    ) -> Alpha:
        return Alpha(_AlphaBinding("keyed", values, (keys,), data))

    @staticmethod
    def columns(
        values: _NumericInput | _CategoryInput, *,
        column_key: _IdInput | _CategoryInput | list[_RawKeyT] | tuple[_RawKey, ...], other_keys: _AlphaKeys[_K] = (),
        data: _DataSource | None = _cast("_DataSource | None", _UNSET),
    ) -> Alpha:
        return Alpha(_AlphaBinding("columns", values, (column_key, other_keys), data))

    @staticmethod
    def bins(
        values: _NumericInput | _CategoryInput, *,
        lower: _NumericInput, upper: _NumericInput, facets: _AlphaKeys[_K] = (),
        data: _DataSource | None = _cast("_DataSource | None", _UNSET),
    ) -> Alpha:
        return Alpha(_AlphaBinding("bins", values, (lower, upper, facets), data))

    @property
    def values(self) -> AlphaValues | None:
        if isinstance(self._declaration, _AlphaEncoding):
            return self._declaration.values
        return None

    def get_fixed(self) -> float | None:
        if isinstance(self._declaration, _AlphaEncoding):
            return self._declaration.get_fixed()
        return None

    def get_observations(self) -> AlphaValues | None:
        if isinstance(self._declaration, _AlphaEncoding):
            return self._declaration.get_observations()
        return None

    def get_single(self) -> AlphaValues | None:
        if isinstance(self._declaration, _AlphaEncoding):
            return self._declaration.get_single()
        return None

    def get_keyed(self) -> tuple[_KeyColumns, AlphaValues] | None:
        if isinstance(self._declaration, _AlphaEncoding):
            return self._declaration.get_keyed()
        return None

    def get_bins(self) -> tuple[_Bounds, _KeyColumns, AlphaValues] | None:
        if isinstance(self._declaration, _AlphaEncoding):
            return self._declaration.get_bins()
        return None

    def is_theme(self) -> bool:
        return isinstance(self._declaration, _AlphaEncoding) and self._declaration.is_theme()


__all__ = [
    "AccentPalette",
    "Alpha",
    "AlphaValues",
    "AlphaMapping",
    "CategoricalColorMap",
    "CategoricalColorScale",
    "ColorChannel",
    "ColorCombinationValue",
    "ColorDomain",
    "ColorRange",
    "ColorExtremes",
    "ColorSpaceValue",
    "ColorStop",
    "ComponentColorScale",
    "ContinuousColorScale",
    "CvdSpec",
    "DivergingGradient",
    "GamutPolicyValue",
    "HueDirectionValue",
    "Normalization",
    "QualitativePalette",
    "ScaleChannel",
    "ScaleRef",
    "SequentialGradient",
    "SizeScale",
    "TableSamplingValue",
    "TableShapeValue",
    "WidthScale",
    "contrast_ratio",
]
