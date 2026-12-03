from collections.abc import Callable, Hashable, Sequence
from os import PathLike
from typing import Literal, NoReturn, final, overload

from ._owners import _CategoryInput, _DataSource

__all__: list[str] = [
    "DataError",
    "RenderError",
    "ColumnSelector",
    "ColumnsSelector",
    "_ColumnEntry",
    "_ColumnsEntry",
    "col",
    "cols",
    "Labels",
    "_CallbackHolder",
    "NumericValueContext",
    "NumericSetContext",
    "TickContext",
    "NumericOwner",
    "_FacetCellView",
    "NumericValue",
    "NumericOperand",
    "NumericIdentity",
    "NumericDomain",
    "NumericFactors",
    "_NumericFactorView",
    "_NumericUnitView",
    "_NumericLocaleView",
    "_NumericGroupingView",
    "_NumericSymbolsView",
    "_NumericCurrencyView",
    "_PlotOwner",
    "_CanvasOwner",
    "Output",
    "PhysicalSize",
    "Theme",
    "TextTheme",
    "Color",
    "OpaqueColor",
    "FontFamily",
    "FontStack",
    "RelativeSpacing",
    "RootTextRoles",
    "AxisTextRoles",
    "GuideTextRoles",
    "CompositionTextRoles",
    "ContrastTextRoles",
    "AnnotationTextRoles",
    "TypographyTheme",
    "SurfaceTheme",
    "AxisTheme",
    "FrameSides",
    "FrameTheme",
    "TickTheme",
    "AxisSpacing",
    "LegendTheme",
    "LegendSpacing",
    "GradientLengths",
    "LegendFrameTheme",
    "CompositionTheme",
    "RootTitleSpacing",
    "RootPadding",
    "TextPanelSpacing",
    "HeaderSpacing",
    "FacetStripSpacing",
    "StrokeTheme",
    "SolidStrokeTheme",
    "OutlineTheme",
    "PointOutlineTheme",
    "DataOutlineTheme",
    "DataFillTheme",
    "FixedFillTheme",
    "PointTheme",
    "DataLineTheme",
    "MarkTheme",
    "PointRoles",
    "SizedPointTheme",
    "SupplementalPointTheme",
    "PointRadii",
    "FillRoles",
    "BodyFillRoles",
    "BandFillRoles",
    "DensityFillRoles",
    "DataLineRoles",
    "NeutralPaintRoles",
    "StrokeRoles",
    "ReferenceStrokeRoles",
    "ConnectorStrokeRoles",
    "SummaryStrokeRoles",
    "CurveStrokeRoles",
    "CellMarkRoles",
    "CategoryMarkGeometry",
    "MarkExtentTheme",
    "AnnotationTheme",
    "SignificanceGeometry",
    "CellAnnotationGeometry",
    "EstimateAnnotationGeometry",
    "ValueShelfSpacing",
    "AccentPalette",
    "QualitativePalette",
    "ColorStop",
    "SequentialGradient",
    "DivergingGradient",
    "ColorScales",
    "Text",
    "TextLayout",
    "TextOffset",
    "TextBounds",
    "TextFit",
    "TextRotation",
    "DataCoordinate",
    "DataPosition",
    "TextOrientation",
    "TextAnchor",
    "TextEllipsis",
    "TextOverflow",
    "TextVisibility",
    "NumericFormat",
    "NumericPrecision",
    "NumericField",
    "NumericGrouping",
    "NumericSymbols",
    "NumericCurrency",
    "NumericLocale",
    "SiPrefix",
    "NumericCompactRule",
    "NumericFactor",
    "NumericPrefixes",
    "NumericUnit",
    "NumericExplanation",
    "TickGeneration",
    "TickPositions",
    "NumericLabels",
    "StandardDeviation",
    "StandardError",
    "PercentileInterval",
    "Bootstrap",
    "ConfidenceInterval",
    "CategoricalColorMap",
    "CategoricalColorScale",
    "ColorDomain",
    "ContinuousColorScale",
    "InteractionStyle",
    "SignificanceMarkStyle",
    "TextCoordinate",
    "TextPosition",
]

_Path = str | bytes | PathLike[str] | PathLike[bytes]
_Text = str | Text
_Alignment = Literal["start", "center", "end"]
_Weight = Literal["normal", "semibold", "bold"]
_GenericFamily = Literal["serif", "sans_serif", "monospace"]
_Direction = Literal["auto", "left_to_right", "right_to_left"]
_FitPriority = Literal["content_first", "preferred_size_first"]
_RotationMode = Literal["rotate_about_anchor", "align_after_rotation"]
_Wrapping = Literal["legal", "no_soft_wrap"]
_Overlap = Literal["require_non_overlap", "allow"]
_StrokePattern = Literal["solid", "short_dash", "medium_dash", "long_dash"]
_PointShape = Literal["circle", "triangle_up"]
_PaletteCapacity = Literal["fixed", "extendable"]
_FitGrouping = Literal["independent", "uniform"]
_Elision = Literal["start", "middle", "end", "left", "right"]
_Failure = Literal["error", "hide", "clip", "visible"]
_Endpoints = Literal["none", "first", "last", "both"]
_NumericNotation = Literal[
    "decimal", "scientific", "engineering", "general", "integer_decimal",
    "integer_binary", "integer_octal", "integer_hex_lower", "integer_hex_upper",
]
_NegativeZero = Literal["preserve", "normalize"]
_TrailingZeros = Literal["keep", "trim"]
_NumericRounding = Literal[
    "nearest_even", "nearest_away", "nearest_toward_zero", "toward_zero",
    "away_from_zero", "floor", "ceiling",
]
_NumericRate = Literal["value", "percent", "per_mille"]
_NumericSign = Literal["negative_only", "always", "space", "accounting"]
_NumericSymbol = Literal["none", "currency", "radix_prefix"]
_NumericAlignment = Literal["left", "right", "center", "after_sign"]
_NumericGroupRepeat = Literal["cycle", "last", "stop"]
_NumericSelection = Literal["per_value", "whole_set"]
_NumericPromotion = Literal["keep_threshold", "promote_on_rounding"]
_NumericUnitPlacement = Literal["per_label", "shared"]
_TickSpace = Literal["data", "scale"]
_TickRequirement = Literal["fixed", "preferred"]
_TickSingleton = Literal["lower", "midpoint", "upper"] | float

class DataError(ValueError): ...
class RenderError(RuntimeError): ...

@final
class ColumnSelector:
    def __new__(cls, _unavailable: NoReturn, /) -> ColumnSelector: ...

@final
class ColumnsSelector:
    def __new__(cls, _unavailable: NoReturn, /) -> ColumnsSelector: ...

@final
class _ColumnEntry:
    def __new__(cls, _unavailable: NoReturn, /) -> _ColumnEntry: ...
    def __getitem__(self, key: Hashable, /) -> ColumnSelector: ...

@final
class _ColumnsEntry:
    def __new__(cls, _unavailable: NoReturn, /) -> _ColumnsEntry: ...
    def __getitem__(
        self, key: Hashable | tuple[Hashable, ...] | slice, /
    ) -> ColumnsSelector: ...

col: _ColumnEntry
cols: _ColumnsEntry

@final
class Labels:
    def __new__(
        cls,
        *,
        mode: Literal["humanized", "raw"] = "humanized",
        aliases: Sequence[tuple[str, str]] | None = None,
    ) -> Labels: ...
    @property
    def mode(self) -> Literal["humanized", "raw"]: ...
    @property
    def aliases(self) -> tuple[tuple[str, str], ...] | None: ...
    def copy_with(
        self,
        *,
        mode: Literal["humanized", "raw"] = ...,
        aliases: Sequence[tuple[str, str]] | None = ...,
    ) -> Labels: ...
    def resolve(self, raw: str) -> str: ...

@final
class _CallbackHolder:
    def __new__(cls, _unavailable: NoReturn, /) -> _CallbackHolder: ...

@final
class Color:
    def __new__(cls, red: int, green: int, blue: int, *, alpha: int = 255) -> Color: ...
    @staticmethod
    def hex(value: str) -> Color: ...
    @property
    def red(self) -> int: ...
    @property
    def green(self) -> int: ...
    @property
    def blue(self) -> int: ...
    @property
    def alpha(self) -> int: ...
    def copy_with(
        self, *, red: int = ..., green: int = ..., blue: int = ..., alpha: int = ...
    ) -> Color: ...

@final
class OpaqueColor:
    def __new__(cls, red: int, green: int, blue: int) -> OpaqueColor: ...
    @staticmethod
    def hex(value: str) -> OpaqueColor: ...
    @property
    def red(self) -> int: ...
    @property
    def green(self) -> int: ...
    @property
    def blue(self) -> int: ...
    def copy_with(
        self, *, red: int = ..., green: int = ..., blue: int = ...
    ) -> OpaqueColor: ...

@final
class FontFamily:
    @overload
    def __new__(cls, name: str, *, generic_family: None = None) -> FontFamily: ...
    @overload
    def __new__(
        cls, name: None = None, *, generic_family: _GenericFamily
    ) -> FontFamily: ...
    @property
    def name(self) -> str | None: ...
    @property
    def generic_family(self) -> _GenericFamily | None: ...
    def copy_with(
        self, *, name: str | None = ..., generic_family: _GenericFamily | None = ...
    ) -> FontFamily: ...

@final
class FontStack:
    def __new__(cls, families: Sequence[FontFamily]) -> FontStack: ...
    @property
    def families(self) -> tuple[FontFamily, ...]: ...
    def copy_with(self, *, families: Sequence[FontFamily] = ...) -> FontStack: ...

@final
class RelativeSpacing:
    def __new__(cls, value: float) -> RelativeSpacing: ...
    @staticmethod
    def ratio(numerator: int, denominator: int) -> RelativeSpacing: ...
    @property
    def value(self) -> float: ...
    def copy_with(self, *, value: float = ...) -> RelativeSpacing: ...

@final
class TextTheme:
    def __new__(
        cls,
        *,
        stack: FontStack,
        color: Color,
        font_size: float,
        weight: _Weight,
        line_height: float,
    ) -> TextTheme: ...
    @property
    def stack(self) -> FontStack: ...
    @property
    def color(self) -> Color: ...
    @property
    def font_size(self) -> float: ...
    @property
    def weight(self) -> _Weight: ...
    @property
    def line_height(self) -> float: ...
    def copy_with(
        self,
        *,
        stack: FontStack = ...,
        color: Color = ...,
        font_size: float = ...,
        weight: _Weight = ...,
        line_height: float = ...,
    ) -> TextTheme: ...

@final
class RootTextRoles:
    def __new__(
        cls, *, title: TextTheme, subtitle: TextTheme, caption: TextTheme
    ) -> RootTextRoles: ...
    @property
    def title(self) -> TextTheme: ...
    @property
    def subtitle(self) -> TextTheme: ...
    @property
    def caption(self) -> TextTheme: ...
    def copy_with(
        self, *, title: TextTheme = ..., subtitle: TextTheme = ..., caption: TextTheme = ...
    ) -> RootTextRoles: ...

@final
class AxisTextRoles:
    def __new__(cls, *, axis_title: TextTheme, tick_label: TextTheme) -> AxisTextRoles: ...
    @property
    def axis_title(self) -> TextTheme: ...
    @property
    def tick_label(self) -> TextTheme: ...
    def copy_with(
        self, *, axis_title: TextTheme = ..., tick_label: TextTheme = ...
    ) -> AxisTextRoles: ...

@final
class GuideTextRoles:
    def __new__(cls, *, legend_title: TextTheme, legend_label: TextTheme) -> GuideTextRoles: ...
    @property
    def legend_title(self) -> TextTheme: ...
    @property
    def legend_label(self) -> TextTheme: ...
    def copy_with(
        self, *, legend_title: TextTheme = ..., legend_label: TextTheme = ...
    ) -> GuideTextRoles: ...

@final
class CompositionTextRoles:
    def __new__(
        cls,
        *,
        facet_header: TextTheme,
        composition_header: TextTheme,
        text_panel_title: TextTheme,
        body: TextTheme,
    ) -> CompositionTextRoles: ...
    @property
    def facet_header(self) -> TextTheme: ...
    @property
    def composition_header(self) -> TextTheme: ...
    @property
    def text_panel_title(self) -> TextTheme: ...
    @property
    def body(self) -> TextTheme: ...
    def copy_with(
        self,
        *,
        facet_header: TextTheme = ...,
        composition_header: TextTheme = ...,
        text_panel_title: TextTheme = ...,
        body: TextTheme = ...,
    ) -> CompositionTextRoles: ...

@final
class ContrastTextRoles:
    def __new__(cls, *, light: TextTheme, dark: TextTheme) -> ContrastTextRoles: ...
    @property
    def light(self) -> TextTheme: ...
    @property
    def dark(self) -> TextTheme: ...
    def copy_with(
        self, *, light: TextTheme = ..., dark: TextTheme = ...
    ) -> ContrastTextRoles: ...

@final
class AnnotationTextRoles:
    def __new__(
        cls,
        *,
        significance_label: TextTheme,
        estimate_detail: TextTheme,
        waterfall_total: TextTheme,
        point_layer_label: TextTheme,
        panel_text: TextTheme,
        contrast: ContrastTextRoles,
    ) -> AnnotationTextRoles: ...
    @property
    def significance_label(self) -> TextTheme: ...
    @property
    def estimate_detail(self) -> TextTheme: ...
    @property
    def waterfall_total(self) -> TextTheme: ...
    @property
    def point_layer_label(self) -> TextTheme: ...
    @property
    def panel_text(self) -> TextTheme: ...
    @property
    def contrast(self) -> ContrastTextRoles: ...
    def copy_with(
        self,
        *,
        significance_label: TextTheme = ...,
        estimate_detail: TextTheme = ...,
        waterfall_total: TextTheme = ...,
        point_layer_label: TextTheme = ...,
        panel_text: TextTheme = ...,
        contrast: ContrastTextRoles = ...,
    ) -> AnnotationTextRoles: ...

@final
class TypographyTheme:
    def __new__(
        cls,
        *,
        root: RootTextRoles,
        axes: AxisTextRoles,
        guides: GuideTextRoles,
        composition: CompositionTextRoles,
        annotations: AnnotationTextRoles,
    ) -> TypographyTheme: ...
    @property
    def root(self) -> RootTextRoles: ...
    @property
    def axes(self) -> AxisTextRoles: ...
    @property
    def guides(self) -> GuideTextRoles: ...
    @property
    def composition(self) -> CompositionTextRoles: ...
    @property
    def annotations(self) -> AnnotationTextRoles: ...
    def copy_with(
        self,
        *,
        root: RootTextRoles = ...,
        axes: AxisTextRoles = ...,
        guides: GuideTextRoles = ...,
        composition: CompositionTextRoles = ...,
        annotations: AnnotationTextRoles = ...,
    ) -> TypographyTheme: ...

@final
class SurfaceTheme:
    def __new__(cls, *, canvas_root: Color, plot_panel: Color) -> SurfaceTheme: ...
    @property
    def canvas_root(self) -> Color: ...
    @property
    def plot_panel(self) -> Color: ...
    def copy_with(
        self, *, canvas_root: Color = ..., plot_panel: Color = ...
    ) -> SurfaceTheme: ...

@final
class Theme:
    def __new__(
        cls,
        *,
        typography: TypographyTheme = ...,
        surfaces: SurfaceTheme = ...,
        axes: AxisTheme = ...,
        legend: LegendTheme = ...,
        composition: CompositionTheme = ...,
        marks: MarkTheme = ...,
        annotations: AnnotationTheme = ...,
        color_scales: ColorScales = ...,
    ) -> Theme: ...
    @staticmethod
    def publication() -> Theme: ...
    @staticmethod
    def nature() -> Theme: ...
    @staticmethod
    def science() -> Theme: ...
    @staticmethod
    def chi() -> Theme: ...
    @property
    def typography(self) -> TypographyTheme: ...
    @property
    def surfaces(self) -> SurfaceTheme: ...
    @property
    def axes(self) -> AxisTheme: ...
    @property
    def legend(self) -> LegendTheme: ...
    @property
    def composition(self) -> CompositionTheme: ...
    @property
    def marks(self) -> MarkTheme: ...
    @property
    def annotations(self) -> AnnotationTheme: ...
    @property
    def color_scales(self) -> ColorScales: ...
    def copy_with(
        self,
        *,
        typography: TypographyTheme = ...,
        surfaces: SurfaceTheme = ...,
        axes: AxisTheme = ...,
        legend: LegendTheme = ...,
        composition: CompositionTheme = ...,
        marks: MarkTheme = ...,
        annotations: AnnotationTheme = ...,
        color_scales: ColorScales = ...,
    ) -> Theme: ...

@final
class AxisTheme:
    def __new__(
        cls,
        *,
        frame: FrameTheme | None = None,
        cell_frame: FrameTheme | None = None,
        ticks: TickTheme | None = None,
        grid: StrokeTheme | None = None,
        spacing: AxisSpacing,
    ) -> AxisTheme: ...
    @property
    def frame(self) -> FrameTheme | None: ...
    @property
    def cell_frame(self) -> FrameTheme | None: ...
    @property
    def ticks(self) -> TickTheme | None: ...
    @property
    def grid(self) -> StrokeTheme | None: ...
    @property
    def spacing(self) -> AxisSpacing: ...
    def copy_with(
        self,
        *,
        frame: FrameTheme | None = ...,
        cell_frame: FrameTheme | None = ...,
        ticks: TickTheme | None = ...,
        grid: StrokeTheme | None = ...,
        spacing: AxisSpacing = ...,
    ) -> AxisTheme: ...

@final
class FrameSides:
    def __new__(
        cls, *, top: bool, right: bool, bottom: bool, left: bool
    ) -> FrameSides: ...
    @property
    def top(self) -> bool: ...
    @property
    def right(self) -> bool: ...
    @property
    def bottom(self) -> bool: ...
    @property
    def left(self) -> bool: ...
    def copy_with(
        self,
        *,
        top: bool = ...,
        right: bool = ...,
        bottom: bool = ...,
        left: bool = ...,
    ) -> FrameSides: ...

@final
class FrameTheme:
    def __new__(cls, *, sides: FrameSides, stroke: StrokeTheme) -> FrameTheme: ...
    @property
    def sides(self) -> FrameSides: ...
    @property
    def stroke(self) -> StrokeTheme: ...
    def copy_with(
        self, *, sides: FrameSides = ..., stroke: StrokeTheme = ...
    ) -> FrameTheme: ...

@final
class TickTheme:
    def __new__(cls, *, stroke: StrokeTheme, length: int) -> TickTheme: ...
    @property
    def stroke(self) -> StrokeTheme: ...
    @property
    def length(self) -> int: ...
    def copy_with(
        self, *, stroke: StrokeTheme = ..., length: int = ...
    ) -> TickTheme: ...

@final
class AxisSpacing:
    def __new__(
        cls,
        *,
        x_tick_label_gap: RelativeSpacing,
        y_tick_label_gap: RelativeSpacing,
        x_title_tick_label_gap: RelativeSpacing,
        x_title_without_tick_labels_gap: RelativeSpacing,
        y_title_tick_label_gap: RelativeSpacing,
        y_title_edge_padding: RelativeSpacing,
    ) -> AxisSpacing: ...
    @property
    def x_tick_label_gap(self) -> RelativeSpacing: ...
    @property
    def y_tick_label_gap(self) -> RelativeSpacing: ...
    @property
    def x_title_tick_label_gap(self) -> RelativeSpacing: ...
    @property
    def x_title_without_tick_labels_gap(self) -> RelativeSpacing: ...
    @property
    def y_title_tick_label_gap(self) -> RelativeSpacing: ...
    @property
    def y_title_edge_padding(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        x_tick_label_gap: RelativeSpacing = ...,
        y_tick_label_gap: RelativeSpacing = ...,
        x_title_tick_label_gap: RelativeSpacing = ...,
        x_title_without_tick_labels_gap: RelativeSpacing = ...,
        y_title_tick_label_gap: RelativeSpacing = ...,
        y_title_edge_padding: RelativeSpacing = ...,
    ) -> AxisSpacing: ...

@final
class LegendTheme:
    def __new__(
        cls,
        *,
        spacing: LegendSpacing,
        gradient_lengths: GradientLengths,
        frame: LegendFrameTheme | None = None,
    ) -> LegendTheme: ...
    @property
    def spacing(self) -> LegendSpacing: ...
    @property
    def gradient_lengths(self) -> GradientLengths: ...
    @property
    def frame(self) -> LegendFrameTheme | None: ...
    def copy_with(
        self,
        *,
        spacing: LegendSpacing = ...,
        gradient_lengths: GradientLengths = ...,
        frame: LegendFrameTheme | None = ...,
    ) -> LegendTheme: ...

@final
class LegendSpacing:
    def __new__(
        cls,
        *,
        padding: RelativeSpacing,
        key_width: RelativeSpacing,
        key_label_gap: RelativeSpacing,
        outside_gap: RelativeSpacing,
        shared_gap: RelativeSpacing,
        row_gap: RelativeSpacing,
        column_gap: RelativeSpacing,
        title_gap: RelativeSpacing,
        glyph_edge_padding: RelativeSpacing,
    ) -> LegendSpacing: ...
    @property
    def padding(self) -> RelativeSpacing: ...
    @property
    def key_width(self) -> RelativeSpacing: ...
    @property
    def key_label_gap(self) -> RelativeSpacing: ...
    @property
    def outside_gap(self) -> RelativeSpacing: ...
    @property
    def shared_gap(self) -> RelativeSpacing: ...
    @property
    def row_gap(self) -> RelativeSpacing: ...
    @property
    def column_gap(self) -> RelativeSpacing: ...
    @property
    def title_gap(self) -> RelativeSpacing: ...
    @property
    def glyph_edge_padding(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        padding: RelativeSpacing = ...,
        key_width: RelativeSpacing = ...,
        key_label_gap: RelativeSpacing = ...,
        outside_gap: RelativeSpacing = ...,
        shared_gap: RelativeSpacing = ...,
        row_gap: RelativeSpacing = ...,
        column_gap: RelativeSpacing = ...,
        title_gap: RelativeSpacing = ...,
        glyph_edge_padding: RelativeSpacing = ...,
    ) -> LegendSpacing: ...

@final
class GradientLengths:
    def __new__(
        cls, *, minimum: RelativeSpacing, preferred: RelativeSpacing
    ) -> GradientLengths: ...
    @property
    def minimum(self) -> RelativeSpacing: ...
    @property
    def preferred(self) -> RelativeSpacing: ...
    def copy_with(
        self, *, minimum: RelativeSpacing = ..., preferred: RelativeSpacing = ...
    ) -> GradientLengths: ...

@final
class LegendFrameTheme:
    def __new__(
        cls,
        *,
        fill: Color,
        outline: OutlineTheme | None = None,
        radius: RelativeSpacing,
    ) -> LegendFrameTheme: ...
    @property
    def fill(self) -> Color: ...
    @property
    def outline(self) -> OutlineTheme | None: ...
    @property
    def radius(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        fill: Color = ...,
        outline: OutlineTheme | None = ...,
        radius: RelativeSpacing = ...,
    ) -> LegendFrameTheme: ...

@final
class CompositionTheme:
    def __new__(
        cls,
        *,
        root_title_alignment: _Alignment,
        root_subtitle_alignment: _Alignment | None = None,
        root_caption_alignment: _Alignment,
        root_title_block: RootTitleSpacing,
        root_padding: RootPadding,
        panel_edge_clearance: RelativeSpacing,
        text_panel: TextPanelSpacing,
        facet_gap: RelativeSpacing,
        canvas_grid_gap: RelativeSpacing,
        headers: HeaderSpacing,
        facet_strip: FacetStripSpacing,
    ) -> CompositionTheme: ...
    @property
    def root_title_alignment(self) -> _Alignment: ...
    @property
    def root_subtitle_alignment(self) -> _Alignment | None: ...
    @property
    def root_caption_alignment(self) -> _Alignment: ...
    @property
    def root_title_block(self) -> RootTitleSpacing: ...
    @property
    def root_padding(self) -> RootPadding: ...
    @property
    def panel_edge_clearance(self) -> RelativeSpacing: ...
    @property
    def text_panel(self) -> TextPanelSpacing: ...
    @property
    def facet_gap(self) -> RelativeSpacing: ...
    @property
    def canvas_grid_gap(self) -> RelativeSpacing: ...
    @property
    def headers(self) -> HeaderSpacing: ...
    @property
    def facet_strip(self) -> FacetStripSpacing: ...
    def copy_with(
        self,
        *,
        root_title_alignment: _Alignment = ...,
        root_subtitle_alignment: _Alignment | None = ...,
        root_caption_alignment: _Alignment = ...,
        root_title_block: RootTitleSpacing = ...,
        root_padding: RootPadding = ...,
        panel_edge_clearance: RelativeSpacing = ...,
        text_panel: TextPanelSpacing = ...,
        facet_gap: RelativeSpacing = ...,
        canvas_grid_gap: RelativeSpacing = ...,
        headers: HeaderSpacing = ...,
        facet_strip: FacetStripSpacing = ...,
    ) -> CompositionTheme: ...

@final
class RootTitleSpacing:
    def __new__(
        cls,
        *,
        title_subtitle_gap: RelativeSpacing,
        title_block_to_content_clearance: RelativeSpacing,
        caption_to_content_clearance: RelativeSpacing,
    ) -> RootTitleSpacing: ...
    @property
    def title_subtitle_gap(self) -> RelativeSpacing: ...
    @property
    def title_block_to_content_clearance(self) -> RelativeSpacing: ...
    @property
    def caption_to_content_clearance(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        title_subtitle_gap: RelativeSpacing = ...,
        title_block_to_content_clearance: RelativeSpacing = ...,
        caption_to_content_clearance: RelativeSpacing = ...,
    ) -> RootTitleSpacing: ...

@final
class RootPadding:
    def __new__(
        cls,
        *,
        left: RelativeSpacing,
        right: RelativeSpacing,
        bottom: RelativeSpacing,
        top: RelativeSpacing,
    ) -> RootPadding: ...
    @property
    def left(self) -> RelativeSpacing: ...
    @property
    def right(self) -> RelativeSpacing: ...
    @property
    def bottom(self) -> RelativeSpacing: ...
    @property
    def top(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        left: RelativeSpacing = ...,
        right: RelativeSpacing = ...,
        bottom: RelativeSpacing = ...,
        top: RelativeSpacing = ...,
    ) -> RootPadding: ...

@final
class TextPanelSpacing:
    def __new__(
        cls, *, inset: RelativeSpacing, gap: RelativeSpacing
    ) -> TextPanelSpacing: ...
    @property
    def inset(self) -> RelativeSpacing: ...
    @property
    def gap(self) -> RelativeSpacing: ...
    def copy_with(
        self, *, inset: RelativeSpacing = ..., gap: RelativeSpacing = ...
    ) -> TextPanelSpacing: ...

@final
class HeaderSpacing:
    def __new__(
        cls,
        *,
        column_header_padding: RelativeSpacing,
        row_header_padding: RelativeSpacing,
        row_title_horizontal_padding: RelativeSpacing,
        row_title_vertical_padding: RelativeSpacing,
    ) -> HeaderSpacing: ...
    @property
    def column_header_padding(self) -> RelativeSpacing: ...
    @property
    def row_header_padding(self) -> RelativeSpacing: ...
    @property
    def row_title_horizontal_padding(self) -> RelativeSpacing: ...
    @property
    def row_title_vertical_padding(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        column_header_padding: RelativeSpacing = ...,
        row_header_padding: RelativeSpacing = ...,
        row_title_horizontal_padding: RelativeSpacing = ...,
        row_title_vertical_padding: RelativeSpacing = ...,
    ) -> HeaderSpacing: ...

@final
class FacetStripSpacing:
    def __new__(
        cls, *, horizontal_inset: RelativeSpacing, content_clearance: RelativeSpacing
    ) -> FacetStripSpacing: ...
    @property
    def horizontal_inset(self) -> RelativeSpacing: ...
    @property
    def content_clearance(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        horizontal_inset: RelativeSpacing = ...,
        content_clearance: RelativeSpacing = ...,
    ) -> FacetStripSpacing: ...

@final
class StrokeTheme:
    def __new__(
        cls, *, color: Color, width: float, pattern: _StrokePattern
    ) -> StrokeTheme: ...
    @property
    def color(self) -> Color: ...
    @property
    def width(self) -> float: ...
    @property
    def pattern(self) -> _StrokePattern: ...
    def copy_with(
        self, *, color: Color = ..., width: float = ..., pattern: _StrokePattern = ...
    ) -> StrokeTheme: ...

@final
class SolidStrokeTheme:
    def __new__(cls, *, color: Color, width: float) -> SolidStrokeTheme: ...
    @property
    def color(self) -> Color: ...
    @property
    def width(self) -> float: ...
    def copy_with(
        self, *, color: Color = ..., width: float = ...
    ) -> SolidStrokeTheme: ...

@final
class OutlineTheme:
    def __new__(cls, *, color: Color, width: float) -> OutlineTheme: ...
    @property
    def color(self) -> Color: ...
    @property
    def width(self) -> float: ...
    def copy_with(self, *, color: Color = ..., width: float = ...) -> OutlineTheme: ...

@final
class PointOutlineTheme:
    def __new__(
        cls, *, color: Color, width_ratio: RelativeSpacing
    ) -> PointOutlineTheme: ...
    @property
    def color(self) -> Color: ...
    @property
    def width_ratio(self) -> RelativeSpacing: ...
    def copy_with(
        self, *, color: Color = ..., width_ratio: RelativeSpacing = ...
    ) -> PointOutlineTheme: ...

@final
class DataOutlineTheme:
    def __new__(cls, _unavailable: NoReturn, /) -> DataOutlineTheme: ...
    @staticmethod
    def fixed(stroke: OutlineTheme) -> DataOutlineTheme: ...
    @staticmethod
    def mapped(width: float, alpha: int) -> DataOutlineTheme: ...
    @property
    def kind(self) -> Literal["fixed", "mapped"]: ...
    @property
    def fixed_stroke(self) -> OutlineTheme | None: ...
    @property
    def mapped_width(self) -> float | None: ...
    @property
    def mapped_alpha(self) -> int | None: ...
    def copy_with(
        self,
        *,
        fixed_stroke: OutlineTheme = ...,
        mapped_width: float = ...,
        mapped_alpha: int = ...,
    ) -> DataOutlineTheme: ...

@final
class DataFillTheme:
    def __new__(
        cls, *, fill_alpha: int, outline: DataOutlineTheme | None = None
    ) -> DataFillTheme: ...
    @property
    def fill_alpha(self) -> int: ...
    @property
    def outline(self) -> DataOutlineTheme | None: ...
    def copy_with(
        self, *, fill_alpha: int = ..., outline: DataOutlineTheme | None = ...
    ) -> DataFillTheme: ...

@final
class FixedFillTheme:
    def __new__(
        cls, *, color: Color, outline: OutlineTheme | None = None
    ) -> FixedFillTheme: ...
    @property
    def color(self) -> Color: ...
    @property
    def outline(self) -> OutlineTheme | None: ...
    def copy_with(
        self, *, color: Color = ..., outline: OutlineTheme | None = ...
    ) -> FixedFillTheme: ...

@final
class PointTheme:
    def __new__(
        cls,
        *,
        fill_alpha: int,
        shape: _PointShape,
        outline: PointOutlineTheme | None = None,
    ) -> PointTheme: ...
    @property
    def fill_alpha(self) -> int: ...
    @property
    def shape(self) -> _PointShape: ...
    @property
    def outline(self) -> PointOutlineTheme | None: ...
    def copy_with(
        self,
        *,
        fill_alpha: int = ...,
        shape: _PointShape = ...,
        outline: PointOutlineTheme | None = ...,
    ) -> PointTheme: ...

@final
class DataLineTheme:
    def __new__(
        cls, *, width: float, alpha: int, pattern: _StrokePattern
    ) -> DataLineTheme: ...
    @property
    def width(self) -> float: ...
    @property
    def alpha(self) -> int: ...
    @property
    def pattern(self) -> _StrokePattern: ...
    def copy_with(
        self, *, width: float = ..., alpha: int = ..., pattern: _StrokePattern = ...
    ) -> DataLineTheme: ...

@final
class MarkTheme:
    def __new__(
        cls,
        *,
        accents: AccentPalette,
        points: PointRoles,
        fills: FillRoles,
        data_lines: DataLineRoles,
        neutral_paints: NeutralPaintRoles,
        strokes: StrokeRoles,
        cells: CellMarkRoles,
        extents: MarkExtentTheme,
    ) -> MarkTheme: ...
    @property
    def accents(self) -> AccentPalette: ...
    @property
    def points(self) -> PointRoles: ...
    @property
    def fills(self) -> FillRoles: ...
    @property
    def data_lines(self) -> DataLineRoles: ...
    @property
    def neutral_paints(self) -> NeutralPaintRoles: ...
    @property
    def strokes(self) -> StrokeRoles: ...
    @property
    def cells(self) -> CellMarkRoles: ...
    @property
    def extents(self) -> MarkExtentTheme: ...
    def copy_with(
        self,
        *,
        accents: AccentPalette = ...,
        points: PointRoles = ...,
        fills: FillRoles = ...,
        data_lines: DataLineRoles = ...,
        neutral_paints: NeutralPaintRoles = ...,
        strokes: StrokeRoles = ...,
        cells: CellMarkRoles = ...,
        extents: MarkExtentTheme = ...,
    ) -> MarkTheme: ...

@final
class PointRoles:
    def __new__(
        cls,
        *,
        primary: PointTheme,
        raw_overlay: SizedPointTheme,
        mandatory_strip: SizedPointTheme,
        radii: PointRadii,
        supplemental: SupplementalPointTheme,
    ) -> PointRoles: ...
    @property
    def primary(self) -> PointTheme: ...
    @property
    def raw_overlay(self) -> SizedPointTheme: ...
    @property
    def mandatory_strip(self) -> SizedPointTheme: ...
    @property
    def radii(self) -> PointRadii: ...
    @property
    def supplemental(self) -> SupplementalPointTheme: ...
    def copy_with(
        self,
        *,
        primary: PointTheme = ...,
        raw_overlay: SizedPointTheme = ...,
        mandatory_strip: SizedPointTheme = ...,
        radii: PointRadii = ...,
        supplemental: SupplementalPointTheme = ...,
    ) -> PointRoles: ...

@final
class SizedPointTheme:
    def __new__(cls, *, appearance: PointTheme, radius: int) -> SizedPointTheme: ...
    @property
    def appearance(self) -> PointTheme: ...
    @property
    def radius(self) -> int: ...
    def copy_with(
        self, *, appearance: PointTheme = ..., radius: int = ...
    ) -> SizedPointTheme: ...

@final
class SupplementalPointTheme:
    def __new__(cls, *, radius: int, fill_alpha: int) -> SupplementalPointTheme: ...
    @property
    def radius(self) -> int: ...
    @property
    def fill_alpha(self) -> int: ...
    def copy_with(
        self, *, radius: int = ..., fill_alpha: int = ...
    ) -> SupplementalPointTheme: ...

@final
class PointRadii:
    def __new__(
        cls,
        *,
        scatter: int,
        path: int,
        trajectory: int,
        regression: int,
        qq: int,
        marginal: int,
        matrix: int,
        interval_estimate: int,
        dumbbell: int,
        interaction: int,
        beeswarm: int,
        box_flier: int,
    ) -> PointRadii: ...
    @property
    def scatter(self) -> int: ...
    @property
    def path(self) -> int: ...
    @property
    def trajectory(self) -> int: ...
    @property
    def regression(self) -> int: ...
    @property
    def qq(self) -> int: ...
    @property
    def marginal(self) -> int: ...
    @property
    def matrix(self) -> int: ...
    @property
    def interval_estimate(self) -> int: ...
    @property
    def dumbbell(self) -> int: ...
    @property
    def interaction(self) -> int: ...
    @property
    def beeswarm(self) -> int: ...
    @property
    def box_flier(self) -> int: ...
    def copy_with(
        self,
        *,
        scatter: int = ...,
        path: int = ...,
        trajectory: int = ...,
        regression: int = ...,
        qq: int = ...,
        marginal: int = ...,
        matrix: int = ...,
        interval_estimate: int = ...,
        dumbbell: int = ...,
        interaction: int = ...,
        beeswarm: int = ...,
        box_flier: int = ...,
    ) -> PointRadii: ...

@final
class FillRoles:
    def __new__(
        cls, *, bodies: BodyFillRoles, bands: BandFillRoles, densities: DensityFillRoles
    ) -> FillRoles: ...
    @property
    def bodies(self) -> BodyFillRoles: ...
    @property
    def bands(self) -> BandFillRoles: ...
    @property
    def densities(self) -> DensityFillRoles: ...
    def copy_with(
        self,
        *,
        bodies: BodyFillRoles = ...,
        bands: BandFillRoles = ...,
        densities: DensityFillRoles = ...,
    ) -> FillRoles: ...

@final
class BodyFillRoles:
    def __new__(
        cls,
        *,
        bar_body: DataFillTheme,
        box_body: DataFillTheme,
        violin_body: DataFillTheme,
        inner_summary: FixedFillTheme,
        histogram_bin: DataFillTheme,
        waterfall_bar: DataFillTheme,
    ) -> BodyFillRoles: ...
    @property
    def bar_body(self) -> DataFillTheme: ...
    @property
    def box_body(self) -> DataFillTheme: ...
    @property
    def violin_body(self) -> DataFillTheme: ...
    @property
    def inner_summary(self) -> FixedFillTheme: ...
    @property
    def histogram_bin(self) -> DataFillTheme: ...
    @property
    def waterfall_bar(self) -> DataFillTheme: ...
    def copy_with(
        self,
        *,
        bar_body: DataFillTheme = ...,
        box_body: DataFillTheme = ...,
        violin_body: DataFillTheme = ...,
        inner_summary: FixedFillTheme = ...,
        histogram_bin: DataFillTheme = ...,
        waterfall_bar: DataFillTheme = ...,
    ) -> BodyFillRoles: ...

@final
class BandFillRoles:
    def __new__(
        cls, *, line_band: DataFillTheme, regression_band: DataFillTheme
    ) -> BandFillRoles: ...
    @property
    def line_band(self) -> DataFillTheme: ...
    @property
    def regression_band(self) -> DataFillTheme: ...
    def copy_with(
        self, *, line_band: DataFillTheme = ..., regression_band: DataFillTheme = ...
    ) -> BandFillRoles: ...

@final
class DensityFillRoles:
    def __new__(
        cls,
        *,
        density_area: DataFillTheme,
        marginal_density: DataFillTheme,
        matrix_density: DataFillTheme,
    ) -> DensityFillRoles: ...
    @property
    def density_area(self) -> DataFillTheme: ...
    @property
    def marginal_density(self) -> DataFillTheme: ...
    @property
    def matrix_density(self) -> DataFillTheme: ...
    def copy_with(
        self,
        *,
        density_area: DataFillTheme = ...,
        marginal_density: DataFillTheme = ...,
        matrix_density: DataFillTheme = ...,
    ) -> DensityFillRoles: ...

@final
class DataLineRoles:
    def __new__(
        cls,
        *,
        series_line: DataLineTheme,
        path_line: DataLineTheme,
        density_line: DataLineTheme,
        interaction_interval: DataLineTheme,
        interaction_connector: DataLineTheme,
    ) -> DataLineRoles: ...
    @property
    def series_line(self) -> DataLineTheme: ...
    @property
    def path_line(self) -> DataLineTheme: ...
    @property
    def density_line(self) -> DataLineTheme: ...
    @property
    def interaction_interval(self) -> DataLineTheme: ...
    @property
    def interaction_connector(self) -> DataLineTheme: ...
    def copy_with(
        self,
        *,
        series_line: DataLineTheme = ...,
        path_line: DataLineTheme = ...,
        density_line: DataLineTheme = ...,
        interaction_interval: DataLineTheme = ...,
        interaction_connector: DataLineTheme = ...,
    ) -> DataLineRoles: ...

@final
class NeutralPaintRoles:
    def __new__(
        cls, *, path: OpaqueColor, box_flier: OpaqueColor
    ) -> NeutralPaintRoles: ...
    @property
    def path(self) -> OpaqueColor: ...
    @property
    def box_flier(self) -> OpaqueColor: ...
    def copy_with(
        self, *, path: OpaqueColor = ..., box_flier: OpaqueColor = ...
    ) -> NeutralPaintRoles: ...

@final
class StrokeRoles:
    def __new__(
        cls,
        *,
        references: ReferenceStrokeRoles,
        connectors: ConnectorStrokeRoles,
        summaries: SummaryStrokeRoles,
        curves: CurveStrokeRoles,
    ) -> StrokeRoles: ...
    @property
    def references(self) -> ReferenceStrokeRoles: ...
    @property
    def connectors(self) -> ConnectorStrokeRoles: ...
    @property
    def summaries(self) -> SummaryStrokeRoles: ...
    @property
    def curves(self) -> CurveStrokeRoles: ...
    def copy_with(
        self,
        *,
        references: ReferenceStrokeRoles = ...,
        connectors: ConnectorStrokeRoles = ...,
        summaries: SummaryStrokeRoles = ...,
        curves: CurveStrokeRoles = ...,
    ) -> StrokeRoles: ...

@final
class ReferenceStrokeRoles:
    def __new__(
        cls,
        *,
        bar_zero: StrokeTheme,
        waterfall_reference: StrokeTheme,
        beeswarm_reference: StrokeTheme,
        point_interval_reference: StrokeTheme,
        estimate_reference: StrokeTheme,
        qq_reference: StrokeTheme,
    ) -> ReferenceStrokeRoles: ...
    @property
    def bar_zero(self) -> StrokeTheme: ...
    @property
    def waterfall_reference(self) -> StrokeTheme: ...
    @property
    def beeswarm_reference(self) -> StrokeTheme: ...
    @property
    def point_interval_reference(self) -> StrokeTheme: ...
    @property
    def estimate_reference(self) -> StrokeTheme: ...
    @property
    def qq_reference(self) -> StrokeTheme: ...
    def copy_with(
        self,
        *,
        bar_zero: StrokeTheme = ...,
        waterfall_reference: StrokeTheme = ...,
        beeswarm_reference: StrokeTheme = ...,
        point_interval_reference: StrokeTheme = ...,
        estimate_reference: StrokeTheme = ...,
        qq_reference: StrokeTheme = ...,
    ) -> ReferenceStrokeRoles: ...

@final
class ConnectorStrokeRoles:
    def __new__(
        cls, *, waterfall_connector: StrokeTheme, dumbbell_connector: StrokeTheme
    ) -> ConnectorStrokeRoles: ...
    @property
    def waterfall_connector(self) -> StrokeTheme: ...
    @property
    def dumbbell_connector(self) -> StrokeTheme: ...
    def copy_with(
        self,
        *,
        waterfall_connector: StrokeTheme = ...,
        dumbbell_connector: StrokeTheme = ...,
    ) -> ConnectorStrokeRoles: ...

@final
class SummaryStrokeRoles:
    def __new__(
        cls,
        *,
        uncertainty: StrokeTheme,
        summary: StrokeTheme,
        estimate_interval: StrokeTheme,
        median: StrokeTheme,
    ) -> SummaryStrokeRoles: ...
    @property
    def uncertainty(self) -> StrokeTheme: ...
    @property
    def summary(self) -> StrokeTheme: ...
    @property
    def estimate_interval(self) -> StrokeTheme: ...
    @property
    def median(self) -> StrokeTheme: ...
    def copy_with(
        self,
        *,
        uncertainty: StrokeTheme = ...,
        summary: StrokeTheme = ...,
        estimate_interval: StrokeTheme = ...,
        median: StrokeTheme = ...,
    ) -> SummaryStrokeRoles: ...

@final
class CurveStrokeRoles:
    def __new__(
        cls,
        *,
        histogram_curve: StrokeTheme,
        histogram_rug: StrokeTheme,
        regression_fit: StrokeTheme,
    ) -> CurveStrokeRoles: ...
    @property
    def histogram_curve(self) -> StrokeTheme: ...
    @property
    def histogram_rug(self) -> StrokeTheme: ...
    @property
    def regression_fit(self) -> StrokeTheme: ...
    def copy_with(
        self,
        *,
        histogram_curve: StrokeTheme = ...,
        histogram_rug: StrokeTheme = ...,
        regression_fit: StrokeTheme = ...,
    ) -> CurveStrokeRoles: ...

@final
class CellMarkRoles:
    def __new__(
        cls,
        *,
        fill_alpha: int,
        cell_outline: OutlineTheme | None = None,
        missing_fill: Color,
        missing_row_outline: OutlineTheme | None = None,
        missing_key_outline: OutlineTheme | None = None,
        missing_cross: StrokeTheme,
        missing_cross_inset: RelativeSpacing,
    ) -> CellMarkRoles: ...
    @property
    def fill_alpha(self) -> int: ...
    @property
    def cell_outline(self) -> OutlineTheme | None: ...
    @property
    def missing_fill(self) -> Color: ...
    @property
    def missing_row_outline(self) -> OutlineTheme | None: ...
    @property
    def missing_key_outline(self) -> OutlineTheme | None: ...
    @property
    def missing_cross(self) -> StrokeTheme: ...
    @property
    def missing_cross_inset(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        fill_alpha: int = ...,
        cell_outline: OutlineTheme | None = ...,
        missing_fill: Color = ...,
        missing_row_outline: OutlineTheme | None = ...,
        missing_key_outline: OutlineTheme | None = ...,
        missing_cross: StrokeTheme = ...,
        missing_cross_inset: RelativeSpacing = ...,
    ) -> CellMarkRoles: ...

@final
class CategoryMarkGeometry:
    def __new__(
        cls,
        *,
        vertical_body_breadth: RelativeSpacing,
        horizontal_body_breadth: RelativeSpacing,
        vertical_group_span: RelativeSpacing,
        horizontal_group_span: RelativeSpacing,
        uncertainty_cap_ratio: RelativeSpacing,
    ) -> CategoryMarkGeometry: ...
    @property
    def vertical_body_breadth(self) -> RelativeSpacing: ...
    @property
    def horizontal_body_breadth(self) -> RelativeSpacing: ...
    @property
    def vertical_group_span(self) -> RelativeSpacing: ...
    @property
    def horizontal_group_span(self) -> RelativeSpacing: ...
    @property
    def uncertainty_cap_ratio(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        vertical_body_breadth: RelativeSpacing = ...,
        horizontal_body_breadth: RelativeSpacing = ...,
        vertical_group_span: RelativeSpacing = ...,
        horizontal_group_span: RelativeSpacing = ...,
        uncertainty_cap_ratio: RelativeSpacing = ...,
    ) -> CategoryMarkGeometry: ...

@final
class MarkExtentTheme:
    def __new__(
        cls,
        *,
        categories: CategoryMarkGeometry,
        waterfall_body_category_breadth: RelativeSpacing,
        point_interval_cap_half_height: int,
        sampled_rug_height: RelativeSpacing,
        marginal_density_fraction: RelativeSpacing,
        matrix_density_fraction: RelativeSpacing,
    ) -> MarkExtentTheme: ...
    @property
    def categories(self) -> CategoryMarkGeometry: ...
    @property
    def waterfall_body_category_breadth(self) -> RelativeSpacing: ...
    @property
    def point_interval_cap_half_height(self) -> int: ...
    @property
    def sampled_rug_height(self) -> RelativeSpacing: ...
    @property
    def marginal_density_fraction(self) -> RelativeSpacing: ...
    @property
    def matrix_density_fraction(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        categories: CategoryMarkGeometry = ...,
        waterfall_body_category_breadth: RelativeSpacing = ...,
        point_interval_cap_half_height: int = ...,
        sampled_rug_height: RelativeSpacing = ...,
        marginal_density_fraction: RelativeSpacing = ...,
        matrix_density_fraction: RelativeSpacing = ...,
    ) -> MarkExtentTheme: ...

@final
class AnnotationTheme:
    def __new__(
        cls,
        *,
        significance: SignificanceGeometry,
        cells: CellAnnotationGeometry,
        estimates: EstimateAnnotationGeometry,
        point_label_gap: RelativeSpacing,
        panel_text_padding: RelativeSpacing,
        waterfall_shelf: ValueShelfSpacing,
        planning_backdrop: OpaqueColor,
    ) -> AnnotationTheme: ...
    @property
    def significance(self) -> SignificanceGeometry: ...
    @property
    def cells(self) -> CellAnnotationGeometry: ...
    @property
    def estimates(self) -> EstimateAnnotationGeometry: ...
    @property
    def point_label_gap(self) -> RelativeSpacing: ...
    @property
    def panel_text_padding(self) -> RelativeSpacing: ...
    @property
    def waterfall_shelf(self) -> ValueShelfSpacing: ...
    @property
    def planning_backdrop(self) -> OpaqueColor: ...
    def copy_with(
        self,
        *,
        significance: SignificanceGeometry = ...,
        cells: CellAnnotationGeometry = ...,
        estimates: EstimateAnnotationGeometry = ...,
        point_label_gap: RelativeSpacing = ...,
        panel_text_padding: RelativeSpacing = ...,
        waterfall_shelf: ValueShelfSpacing = ...,
        planning_backdrop: OpaqueColor = ...,
    ) -> AnnotationTheme: ...

@final
class SignificanceGeometry:
    def __new__(
        cls,
        *,
        bracket_stroke: SolidStrokeTheme,
        label_gap: RelativeSpacing,
        tick_height: RelativeSpacing,
        data_gap: RelativeSpacing,
        level_step: RelativeSpacing,
        panel_padding: RelativeSpacing,
        attached_extra_clearance: RelativeSpacing,
    ) -> SignificanceGeometry: ...
    @property
    def bracket_stroke(self) -> SolidStrokeTheme: ...
    @property
    def label_gap(self) -> RelativeSpacing: ...
    @property
    def tick_height(self) -> RelativeSpacing: ...
    @property
    def data_gap(self) -> RelativeSpacing: ...
    @property
    def level_step(self) -> RelativeSpacing: ...
    @property
    def panel_padding(self) -> RelativeSpacing: ...
    @property
    def attached_extra_clearance(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        bracket_stroke: SolidStrokeTheme = ...,
        label_gap: RelativeSpacing = ...,
        tick_height: RelativeSpacing = ...,
        data_gap: RelativeSpacing = ...,
        level_step: RelativeSpacing = ...,
        panel_padding: RelativeSpacing = ...,
        attached_extra_clearance: RelativeSpacing = ...,
    ) -> SignificanceGeometry: ...

@final
class CellAnnotationGeometry:
    def __new__(
        cls,
        *,
        highlight_outline: OutlineTheme,
        value_horizontal_padding: RelativeSpacing,
        value_vertical_padding: RelativeSpacing,
        null_row_horizontal_padding: RelativeSpacing,
        null_row_vertical_padding: RelativeSpacing,
    ) -> CellAnnotationGeometry: ...
    @property
    def highlight_outline(self) -> OutlineTheme: ...
    @property
    def value_horizontal_padding(self) -> RelativeSpacing: ...
    @property
    def value_vertical_padding(self) -> RelativeSpacing: ...
    @property
    def null_row_horizontal_padding(self) -> RelativeSpacing: ...
    @property
    def null_row_vertical_padding(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        highlight_outline: OutlineTheme = ...,
        value_horizontal_padding: RelativeSpacing = ...,
        value_vertical_padding: RelativeSpacing = ...,
        null_row_horizontal_padding: RelativeSpacing = ...,
        null_row_vertical_padding: RelativeSpacing = ...,
    ) -> CellAnnotationGeometry: ...

@final
class EstimateAnnotationGeometry:
    def __new__(
        cls,
        *,
        panel_inset: RelativeSpacing,
        guide_clearance: RelativeSpacing,
        numeric_label_gap: RelativeSpacing,
    ) -> EstimateAnnotationGeometry: ...
    @property
    def panel_inset(self) -> RelativeSpacing: ...
    @property
    def guide_clearance(self) -> RelativeSpacing: ...
    @property
    def numeric_label_gap(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        panel_inset: RelativeSpacing = ...,
        guide_clearance: RelativeSpacing = ...,
        numeric_label_gap: RelativeSpacing = ...,
    ) -> EstimateAnnotationGeometry: ...

@final
class ValueShelfSpacing:
    def __new__(
        cls, *, padding: RelativeSpacing, gap: RelativeSpacing, row_gap: RelativeSpacing
    ) -> ValueShelfSpacing: ...
    @property
    def padding(self) -> RelativeSpacing: ...
    @property
    def gap(self) -> RelativeSpacing: ...
    @property
    def row_gap(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        padding: RelativeSpacing = ...,
        gap: RelativeSpacing = ...,
        row_gap: RelativeSpacing = ...,
    ) -> ValueShelfSpacing: ...

@final
class AccentPalette:
    def __new__(cls, seeds: Sequence[OpaqueColor]) -> AccentPalette: ...
    @property
    def seeds(self) -> tuple[OpaqueColor, ...]: ...
    def copy_with(self, *, seeds: Sequence[OpaqueColor] = ...) -> AccentPalette: ...

@final
class QualitativePalette:
    def __new__(cls, _unavailable: NoReturn, /) -> QualitativePalette: ...
    @staticmethod
    def fixed(colors: Sequence[OpaqueColor]) -> QualitativePalette: ...
    @staticmethod
    def extendable(colors: Sequence[OpaqueColor]) -> QualitativePalette: ...
    @property
    def colors(self) -> tuple[OpaqueColor, ...]: ...
    @property
    def capacity(self) -> _PaletteCapacity: ...
    def copy_with(
        self, *, colors: Sequence[OpaqueColor] = ..., capacity: _PaletteCapacity = ...
    ) -> QualitativePalette: ...

@final
class ColorStop:
    def __new__(cls, offset: float, color: OpaqueColor) -> ColorStop: ...
    @property
    def offset(self) -> float: ...
    @property
    def color(self) -> OpaqueColor: ...
    def copy_with(
        self, *, offset: float = ..., color: OpaqueColor = ...
    ) -> ColorStop: ...

@final
class SequentialGradient:
    def __new__(cls, stops: Sequence[ColorStop]) -> SequentialGradient: ...
    @property
    def stops(self) -> tuple[ColorStop, ...]: ...
    def copy_with(
        self, *, stops: Sequence[ColorStop] = ...
    ) -> SequentialGradient: ...

@final
class DivergingGradient:
    def __new__(cls, stops: Sequence[ColorStop]) -> DivergingGradient: ...
    @property
    def stops(self) -> tuple[ColorStop, ...]: ...
    @property
    def neutral(self) -> OpaqueColor: ...
    def copy_with(
        self, *, stops: Sequence[ColorStop] = ...
    ) -> DivergingGradient: ...

@final
class ColorScales:
    def __new__(
        cls,
        *,
        qualitative: QualitativePalette,
        sequential: SequentialGradient,
        diverging: DivergingGradient,
    ) -> ColorScales: ...
    @property
    def qualitative(self) -> QualitativePalette: ...
    @property
    def sequential(self) -> SequentialGradient: ...
    @property
    def diverging(self) -> DivergingGradient: ...
    def copy_with(
        self,
        *,
        qualitative: QualitativePalette = ...,
        sequential: SequentialGradient = ...,
        diverging: DivergingGradient = ...,
    ) -> ColorScales: ...

@final
class Text:
    def __new__(
        cls, source: str, *, style: TextTheme | None = None, layout: TextLayout | None = None
    ) -> Text: ...
    @property
    def source(self) -> str: ...
    @property
    def style(self) -> TextTheme | None: ...
    @property
    def layout(self) -> TextLayout | None: ...
    def copy_with(
        self,
        *,
        source: str = ...,
        style: TextTheme | None = ...,
        layout: TextLayout | None = ...,
    ) -> Text: ...

@final
class TextOffset:
    def __new__(
        cls, dx: float, dy: float, *, frame: Literal["screen", "text_local"] = "screen"
    ) -> TextOffset: ...
    @property
    def dx(self) -> float: ...
    @property
    def dy(self) -> float: ...
    @property
    def frame(self) -> Literal["screen", "text_local"]: ...
    def copy_with(
        self,
        *,
        dx: float = ...,
        dy: float = ...,
        frame: Literal["screen", "text_local"] = ...,
    ) -> TextOffset: ...

@final
class TextBounds:
    def __new__(
        cls,
        *,
        max_width: float | None = None,
        max_height: float | None = None,
        max_lines: int | None = None,
    ) -> TextBounds: ...
    @property
    def max_width(self) -> float | None: ...
    @property
    def max_height(self) -> float | None: ...
    @property
    def max_lines(self) -> int | None: ...
    def copy_with(
        self,
        *,
        max_width: float | None = ...,
        max_height: float | None = ...,
        max_lines: int | None = ...,
    ) -> TextBounds: ...

@final
class TextLayout:
    def __new__(
        cls,
        *,
        alignment: _Alignment | None = None,
        fit_priority: _FitPriority | None = None,
        direction: _Direction | None = None,
        rotation_mode: _RotationMode | None = None,
        offset: TextOffset | None = None,
        bounds: TextBounds | None = None,
        wrapping: _Wrapping | None = None,
        overlap: _Overlap | None = None,
        fit: TextFit | None = None,
        orientation: TextOrientation | None = None,
        anchor: TextAnchor | None = None,
        overflow: TextOverflow | None = None,
        visibility: TextVisibility | None = None,
    ) -> TextLayout: ...
    @property
    def alignment(self) -> _Alignment | None: ...
    @property
    def fit_priority(self) -> _FitPriority | None: ...
    @property
    def direction(self) -> _Direction | None: ...
    @property
    def rotation_mode(self) -> _RotationMode | None: ...
    @property
    def offset(self) -> TextOffset | None: ...
    @property
    def bounds(self) -> TextBounds | None: ...
    @property
    def wrapping(self) -> _Wrapping | None: ...
    @property
    def overlap(self) -> _Overlap | None: ...
    @property
    def fit(self) -> TextFit | None: ...
    @property
    def orientation(self) -> TextOrientation | None: ...
    @property
    def anchor(self) -> TextAnchor | None: ...
    @property
    def overflow(self) -> TextOverflow | None: ...
    @property
    def visibility(self) -> TextVisibility | None: ...
    def copy_with(
        self,
        *,
        alignment: _Alignment | None = ...,
        fit_priority: _FitPriority | None = ...,
        direction: _Direction | None = ...,
        rotation_mode: _RotationMode | None = ...,
        offset: TextOffset | None = ...,
        bounds: TextBounds | None = ...,
        wrapping: _Wrapping | None = ...,
        overlap: _Overlap | None = ...,
        fit: TextFit | None = ...,
        orientation: TextOrientation | None = ...,
        anchor: TextAnchor | None = ...,
        overflow: TextOverflow | None = ...,
        visibility: TextVisibility | None = ...,
    ) -> TextLayout: ...

@final
class TextFit:
    def __new__(cls, _unavailable: NoReturn, /) -> TextFit: ...
    @staticmethod
    def fixed(*, grouping: _FitGrouping = "independent") -> TextFit: ...
    @staticmethod
    def shrink_to(
        minimum: float, *, grouping: _FitGrouping = "independent"
    ) -> TextFit: ...
    @staticmethod
    def range(
        minimum: float, maximum: float, *, grouping: _FitGrouping = "independent"
    ) -> TextFit: ...
    @property
    def minimum(self) -> float | None: ...
    @property
    def maximum(self) -> float | None: ...
    @property
    def grouping(self) -> _FitGrouping: ...
    def copy_with(self, *, grouping: _FitGrouping = ...) -> TextFit: ...

@final
class TextRotation:
    def __new__(cls, degrees: float) -> TextRotation: ...
    @staticmethod
    def horizontal() -> TextRotation: ...
    @staticmethod
    def tilt_up() -> TextRotation: ...
    @staticmethod
    def tilt_down() -> TextRotation: ...
    @staticmethod
    def vertical_up() -> TextRotation: ...
    @staticmethod
    def vertical_down() -> TextRotation: ...
    @property
    def degrees(self) -> float: ...
    def copy_with(self, *, degrees: float = ...) -> TextRotation: ...

@final
class DataCoordinate:
    def __new__(cls, _unavailable: NoReturn, /) -> DataCoordinate: ...
    @staticmethod
    def numeric(value: float) -> DataCoordinate: ...
    @staticmethod
    def category(raw: str) -> DataCoordinate: ...
    @staticmethod
    def category_series(category: str, series: str) -> DataCoordinate: ...
    @property
    def kind(self) -> Literal["numeric", "category", "category_series"]: ...
    @property
    def value(self) -> float | str | tuple[str, str]: ...
    def copy_with(
        self, *, value: float | str | tuple[str, str] = ...
    ) -> DataCoordinate: ...

@final
class DataPosition:
    def __new__(cls, *, x: DataCoordinate, y: DataCoordinate) -> DataPosition: ...
    @property
    def x(self) -> DataCoordinate: ...
    @property
    def y(self) -> DataCoordinate: ...
    def copy_with(
        self, *, x: DataCoordinate = ..., y: DataCoordinate = ...
    ) -> DataPosition: ...

@final
class TextOrientation:
    def __new__(cls, _unavailable: NoReturn, /) -> TextOrientation: ...
    @staticmethod
    def fixed(rotation: TextRotation) -> TextOrientation: ...
    @staticmethod
    def data_direction(from_: DataPosition, to: DataPosition) -> TextOrientation: ...
    @staticmethod
    def automatic_ticks(angles: Sequence[TextRotation]) -> TextOrientation: ...
    @property
    def rotation(self) -> TextRotation | None: ...
    @property
    def data_from(self) -> DataPosition | None: ...
    @property
    def data_to(self) -> DataPosition | None: ...
    @property
    def angles(self) -> tuple[TextRotation, ...] | None: ...
    def copy_with(
        self,
        *,
        rotation: TextRotation = ...,
        data_from: DataPosition = ...,
        data_to: DataPosition = ...,
        angles: Sequence[TextRotation] = ...,
    ) -> TextOrientation: ...

@final
class TextAnchor:
    def __new__(cls, _unavailable: NoReturn, /) -> TextAnchor: ...
    @staticmethod
    def fractions(horizontal: float, vertical: float) -> TextAnchor: ...
    @staticmethod
    def first_baseline(horizontal: float) -> TextAnchor: ...
    @staticmethod
    def center_baseline(horizontal: float) -> TextAnchor: ...
    @staticmethod
    def top_left() -> TextAnchor: ...
    @staticmethod
    def top_center() -> TextAnchor: ...
    @staticmethod
    def top_right() -> TextAnchor: ...
    @staticmethod
    def center_left() -> TextAnchor: ...
    @staticmethod
    def center() -> TextAnchor: ...
    @staticmethod
    def center_right() -> TextAnchor: ...
    @staticmethod
    def bottom_left() -> TextAnchor: ...
    @staticmethod
    def bottom_center() -> TextAnchor: ...
    @staticmethod
    def bottom_right() -> TextAnchor: ...
    @property
    def horizontal(self) -> float: ...
    @property
    def vertical_fraction(self) -> float | None: ...
    @property
    def baseline(self) -> Literal["first", "center"] | None: ...
    def copy_with(self, *, horizontal: float = ...) -> TextAnchor: ...

@final
class TextEllipsis:
    def __new__(
        cls,
        position: _Elision,
        *,
        marker: str = "…",
        max_lines: int | None = 1,
        distinct: bool | None = None,
    ) -> TextEllipsis: ...
    @property
    def position(self) -> _Elision: ...
    @property
    def marker(self) -> str: ...
    @property
    def max_lines(self) -> int | None: ...
    @property
    def distinct(self) -> bool | None: ...
    def copy_with(
        self,
        *,
        position: _Elision = ...,
        marker: str = ...,
        max_lines: int | None = ...,
        distinct: bool | None = ...,
    ) -> TextEllipsis: ...

@final
class TextOverflow:
    def __new__(
        cls, *, failure: _Failure = "error", ellipsis: TextEllipsis | None = None
    ) -> TextOverflow: ...
    @property
    def failure(self) -> _Failure: ...
    @property
    def ellipsis(self) -> TextEllipsis | None: ...
    def copy_with(
        self, *, failure: _Failure = ..., ellipsis: TextEllipsis | None = ...
    ) -> TextOverflow: ...

@final
class TextVisibility:
    def __new__(cls, _unavailable: NoReturn, /) -> TextVisibility: ...
    @staticmethod
    def all(*, boundary_tolerance: float | None = None) -> TextVisibility: ...
    @staticmethod
    def hidden(*, boundary_tolerance: float | None = None) -> TextVisibility: ...
    @staticmethod
    def every(
        stride: int,
        offset: int,
        *,
        endpoints: _Endpoints,
        boundary_tolerance: float | None = None,
    ) -> TextVisibility: ...
    @staticmethod
    def greedy(
        *,
        endpoints: _Endpoints,
        separation: float = 0.0,
        boundary_tolerance: float | None = None,
    ) -> TextVisibility: ...
    @staticmethod
    def parity(
        *,
        endpoints: _Endpoints,
        separation: float = 0.0,
        boundary_tolerance: float | None = None,
    ) -> TextVisibility: ...
    @property
    def kind(self) -> Literal["all", "hidden", "every", "greedy", "parity"]: ...
    @property
    def stride(self) -> int | None: ...
    @property
    def offset(self) -> int | None: ...
    @property
    def endpoints(self) -> _Endpoints: ...
    @property
    def separation(self) -> float: ...
    @property
    def boundary_tolerance(self) -> float | None: ...
    def copy_with(
        self,
        *,
        separation: float = ...,
        boundary_tolerance: float | None = ...,
    ) -> TextVisibility: ...

_ValueFunction = Callable[[NumericValueContext], str]
_SetFunction = Callable[[NumericSetContext], NumericLabels | Sequence[str]]
_TickFunction = Callable[[TickContext], TickPositions | Sequence[float]]

@final
class NumericPrecision:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericPrecision: ...
    @staticmethod
    def fractional(digits: int) -> NumericPrecision: ...
    @staticmethod
    def significant(digits: int) -> NumericPrecision: ...
    @staticmethod
    def adaptive_fractional(minimum: int, maximum: int) -> NumericPrecision: ...
    @staticmethod
    def adaptive_significant(minimum: int, maximum: int) -> NumericPrecision: ...
    @property
    def kind(
        self,
    ) -> Literal[
        "fractional", "significant", "adaptive_fractional", "adaptive_significant"
    ]: ...
    @property
    def digits(self) -> int | None: ...
    @property
    def minimum(self) -> int | None: ...
    @property
    def maximum(self) -> int | None: ...
    def copy_with(
        self, *, digits: int = ..., minimum: int = ..., maximum: int = ...
    ) -> NumericPrecision: ...

@final
class NumericField:
    def __new__(
        cls, width: int, *, fill: str = " ", alignment: _NumericAlignment = "right"
    ) -> NumericField: ...

@final
class NumericGrouping:
    def __new__(
        cls, separator: str, sizes: Sequence[int], *, repeat: _NumericGroupRepeat
    ) -> NumericGrouping: ...
    @property
    def separator(self) -> str: ...
    @property
    def sizes(self) -> tuple[int, ...]: ...
    @property
    def repeat(self) -> _NumericGroupRepeat: ...
    def copy_with(
        self,
        *,
        separator: str = ...,
        sizes: Sequence[int] = ...,
        repeat: _NumericGroupRepeat = ...,
    ) -> NumericGrouping: ...

@final
class NumericSymbols:
    def __new__(
        cls, positive: str, negative: str, percent: str, per_mille: str
    ) -> NumericSymbols: ...
    @property
    def positive(self) -> str: ...
    @property
    def negative(self) -> str: ...
    @property
    def percent(self) -> str: ...
    @property
    def per_mille(self) -> str: ...
    def copy_with(
        self,
        *,
        positive: str = ...,
        negative: str = ...,
        percent: str = ...,
        per_mille: str = ...,
    ) -> NumericSymbols: ...

@final
class NumericCurrency:
    def __new__(cls, prefix: str, suffix: str) -> NumericCurrency: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...
    def copy_with(
        self, *, prefix: str = ..., suffix: str = ...
    ) -> NumericCurrency: ...

@final
class NumericLocale:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericLocale: ...
    @staticmethod
    def invariant() -> NumericLocale: ...
    @staticmethod
    def named(id: str) -> NumericLocale: ...
    @staticmethod
    def named_ids() -> tuple[str, ...]: ...
    @staticmethod
    def custom(
        decimal: str,
        digits: Sequence[str],
        *,
        grouping: NumericGrouping | None,
        symbols: NumericSymbols,
        currency: NumericCurrency,
    ) -> NumericLocale: ...
    @property
    def decimal(self) -> str: ...
    @property
    def digits(self) -> tuple[str, ...]: ...
    @property
    def grouping(self) -> NumericGrouping | None: ...
    @property
    def symbols(self) -> NumericSymbols: ...
    @property
    def currency(self) -> NumericCurrency: ...
    def copy_with(
        self,
        *,
        decimal: str = ...,
        digits: Sequence[str] = ...,
        grouping: NumericGrouping | None = ...,
        symbols: NumericSymbols = ...,
        currency: NumericCurrency = ...,
    ) -> NumericLocale: ...

@final
class SiPrefix:
    def __new__(cls, _unavailable: NoReturn, /) -> SiPrefix: ...
    @staticmethod
    def from_exponent(exponent: int) -> SiPrefix: ...
    @property
    def exponent(self) -> int: ...
    @property
    def symbol(self) -> str: ...

@final
class NumericCompactRule:
    def __new__(
        cls, threshold: float, divisor: float, *, prefix: str, suffix: str
    ) -> NumericCompactRule: ...
    @property
    def threshold(self) -> float: ...
    @property
    def divisor(self) -> float: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...
    def copy_with(
        self,
        *,
        threshold: float = ...,
        divisor: float = ...,
        prefix: str = ...,
        suffix: str = ...,
    ) -> NumericCompactRule: ...

@final
class NumericFactor:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericFactor: ...
    @staticmethod
    def automatic_decimal() -> NumericFactor: ...
    @staticmethod
    def from_value(value: float) -> NumericFactor: ...
    @staticmethod
    def power_of_ten(exponent: str) -> NumericFactor: ...
    @property
    def kind(self) -> Literal["automatic_decimal", "value", "power_of_ten"]: ...
    @property
    def value(self) -> float | None: ...
    @property
    def exponent(self) -> str | None: ...
    def copy_with(
        self, *, value: float = ..., exponent: str = ...
    ) -> NumericFactor: ...

@final
class NumericPrefixes:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericPrefixes: ...
    @staticmethod
    def none() -> NumericPrefixes: ...
    @staticmethod
    def si(
        selection: _NumericSelection | SiPrefix, *, promotion: _NumericPromotion
    ) -> NumericPrefixes: ...
    @staticmethod
    def decimal_compact(
        selection: _NumericSelection | int, *, promotion: _NumericPromotion
    ) -> NumericPrefixes: ...
    @staticmethod
    def compact(
        rules: Sequence[NumericCompactRule],
        *,
        selection: _NumericSelection | int,
        promotion: _NumericPromotion,
    ) -> NumericPrefixes: ...
    @staticmethod
    def factor(factor: NumericFactor) -> NumericPrefixes: ...

@final
class NumericUnit:
    def __new__(
        cls,
        text: str,
        *,
        placement: _NumericUnitPlacement,
        separator: str = " ",
    ) -> NumericUnit: ...
    @property
    def text(self) -> str: ...
    @property
    def placement(self) -> _NumericUnitPlacement: ...
    @property
    def separator(self) -> str: ...
    def copy_with(
        self,
        *,
        text: str = ...,
        placement: _NumericUnitPlacement = ...,
        separator: str = ...,
    ) -> NumericUnit: ...

@final
class NumericExplanation:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericExplanation: ...
    @staticmethod
    def automatic(
        *, style: TextTheme | None = ..., layout: TextLayout | None = ...
    ) -> NumericExplanation: ...
    @staticmethod
    def text(
        value: str | Text,
        *,
        style: TextTheme | None = ...,
        layout: TextLayout | None = ...,
    ) -> NumericExplanation: ...
    def copy_with(
        self, *, style: TextTheme | None = ..., layout: TextLayout | None = ...
    ) -> NumericExplanation: ...

@final
class NumericFormat:
    @overload
    def __new__(
        cls,
        *,
        notation: _NumericNotation = "decimal",
        precision: NumericPrecision = ...,
        decimal_scale: int = 0,
        prefix: str | None = None,
        suffix: str | None = None,
        negative_zero: _NegativeZero = "preserve",
        trailing_zeros: _TrailingZeros = "keep",
        rounding: _NumericRounding = "nearest_even",
        multiplier: float = 1.0,
        rate: _NumericRate = "value",
        locale: NumericLocale = ...,
        grouping: bool = False,
        sign: _NumericSign = "negative_only",
        symbol: _NumericSymbol = "none",
        field: NumericField | None = None,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = None,
        explanation: NumericExplanation = ...,
        value_function: _ValueFunction | None = None,
        set_function: None = None,
    ) -> NumericFormat: ...
    @overload
    def __new__(
        cls,
        *,
        notation: _NumericNotation = "decimal",
        precision: NumericPrecision = ...,
        decimal_scale: int = 0,
        prefix: str | None = None,
        suffix: str | None = None,
        negative_zero: _NegativeZero = "preserve",
        trailing_zeros: _TrailingZeros = "keep",
        rounding: _NumericRounding = "nearest_even",
        multiplier: float = 1.0,
        rate: _NumericRate = "value",
        locale: NumericLocale = ...,
        grouping: bool = False,
        sign: _NumericSign = "negative_only",
        symbol: _NumericSymbol = "none",
        field: NumericField | None = None,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = None,
        explanation: NumericExplanation = ...,
        value_function: None = None,
        set_function: _SetFunction,
    ) -> NumericFormat: ...
    @staticmethod
    def from_specifier(specifier: str) -> NumericFormat: ...
    @staticmethod
    def value_function(
        callback: _ValueFunction,
        *,
        notation: _NumericNotation = "decimal",
        precision: NumericPrecision = ...,
        decimal_scale: int = 0,
        prefix: str | None = None,
        suffix: str | None = None,
        negative_zero: _NegativeZero = "preserve",
        trailing_zeros: _TrailingZeros = "keep",
        rounding: _NumericRounding = "nearest_even",
        multiplier: float = 1.0,
        rate: _NumericRate = "value",
        locale: NumericLocale = ...,
        grouping: bool = False,
        sign: _NumericSign = "negative_only",
        symbol: _NumericSymbol = "none",
        field: NumericField | None = None,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = None,
        explanation: NumericExplanation = ...,
    ) -> NumericFormat: ...
    @staticmethod
    def set_function(
        callback: _SetFunction,
        *,
        notation: _NumericNotation = "decimal",
        precision: NumericPrecision = ...,
        decimal_scale: int = 0,
        prefix: str | None = None,
        suffix: str | None = None,
        negative_zero: _NegativeZero = "preserve",
        trailing_zeros: _TrailingZeros = "keep",
        rounding: _NumericRounding = "nearest_even",
        multiplier: float = 1.0,
        rate: _NumericRate = "value",
        locale: NumericLocale = ...,
        grouping: bool = False,
        sign: _NumericSign = "negative_only",
        symbol: _NumericSymbol = "none",
        field: NumericField | None = None,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = None,
        explanation: NumericExplanation = ...,
    ) -> NumericFormat: ...
    @property
    def notation(self) -> _NumericNotation: ...
    @property
    def precision(self) -> NumericPrecision: ...
    @property
    def decimal_scale(self) -> int: ...
    @property
    def prefix(self) -> str | None: ...
    @property
    def suffix(self) -> str | None: ...
    @property
    def negative_zero(self) -> _NegativeZero: ...
    @property
    def trailing_zeros(self) -> _TrailingZeros: ...
    @overload
    def copy_with(
        self,
        *,
        notation: _NumericNotation = ...,
        precision: NumericPrecision = ...,
        decimal_scale: int = ...,
        prefix: str = ...,
        suffix: str = ...,
        negative_zero: _NegativeZero = ...,
        trailing_zeros: _TrailingZeros = ...,
        rounding: _NumericRounding = ...,
        multiplier: float = ...,
        rate: _NumericRate = ...,
        locale: NumericLocale = ...,
        grouping: bool = ...,
        sign: _NumericSign = ...,
        symbol: _NumericSymbol = ...,
        field: NumericField | None = ...,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = ...,
        explanation: NumericExplanation = ...,
    ) -> NumericFormat: ...
    @overload
    def copy_with(
        self,
        *,
        notation: _NumericNotation = ...,
        precision: NumericPrecision = ...,
        decimal_scale: int = ...,
        prefix: str = ...,
        suffix: str = ...,
        negative_zero: _NegativeZero = ...,
        trailing_zeros: _TrailingZeros = ...,
        rounding: _NumericRounding = ...,
        multiplier: float = ...,
        rate: _NumericRate = ...,
        locale: NumericLocale = ...,
        grouping: bool = ...,
        sign: _NumericSign = ...,
        symbol: _NumericSymbol = ...,
        field: NumericField | None = ...,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = ...,
        explanation: NumericExplanation = ...,
        value_function: _ValueFunction | None,
    ) -> NumericFormat: ...
    @overload
    def copy_with(
        self,
        *,
        notation: _NumericNotation = ...,
        precision: NumericPrecision = ...,
        decimal_scale: int = ...,
        prefix: str = ...,
        suffix: str = ...,
        negative_zero: _NegativeZero = ...,
        trailing_zeros: _TrailingZeros = ...,
        rounding: _NumericRounding = ...,
        multiplier: float = ...,
        rate: _NumericRate = ...,
        locale: NumericLocale = ...,
        grouping: bool = ...,
        sign: _NumericSign = ...,
        symbol: _NumericSymbol = ...,
        field: NumericField | None = ...,
        prefixes: NumericPrefixes = ...,
        unit: NumericUnit | None = ...,
        explanation: NumericExplanation = ...,
        set_function: _SetFunction | None,
    ) -> NumericFormat: ...

@final
class TickGeneration:
    def __new__(cls) -> TickGeneration: ...
    @staticmethod
    def automatic() -> TickGeneration: ...
    @staticmethod
    def additive(step: float) -> TickGeneration: ...
    @staticmethod
    def log10_decades(decades: int) -> TickGeneration: ...
    @staticmethod
    def interval(
        step: float, origin: float, *, space: _TickSpace, requirement: _TickRequirement
    ) -> TickGeneration: ...
    @staticmethod
    def multiplicative(
        anchor: float, ratio: float, *, requirement: _TickRequirement
    ) -> TickGeneration: ...
    @staticmethod
    def target(count: int) -> TickGeneration: ...
    @staticmethod
    def maximum(count: int) -> TickGeneration: ...
    @staticmethod
    def exact_count(
        count: int, *, space: _TickSpace = "data", singleton: _TickSingleton = "lower"
    ) -> TickGeneration: ...
    @staticmethod
    def function(callback: _TickFunction) -> TickGeneration: ...
    @property
    def is_automatic(self) -> bool: ...
    @property
    def target_count(self) -> int | None: ...
    @property
    def maximum_count(self) -> int | None: ...
    @property
    def additive_step(self) -> float | None: ...
    @property
    def decade_step(self) -> int | None: ...
    @property
    def interval_parameters(
        self,
    ) -> tuple[float, float, _TickSpace, _TickRequirement] | None: ...
    @property
    def multiplicative_parameters(
        self,
    ) -> tuple[float, float, _TickRequirement] | None: ...
    def copy_with(
        self, *, singleton: _TickSingleton = ..., maximum_count: int | None = ...
    ) -> TickGeneration: ...

@final
class TickPositions:
    def __new__(cls, _unavailable: NoReturn, /) -> TickPositions: ...
    @staticmethod
    def data(values: Sequence[float]) -> TickPositions: ...
    @staticmethod
    def log10_exponents(values: Sequence[float]) -> TickPositions: ...
    @property
    def kind(self) -> Literal["data", "log10_exponents"]: ...
    @property
    def positions(self) -> tuple[float, ...]: ...
    def copy_with(self, *, positions: Sequence[float] = ...) -> TickPositions: ...

@final
class NumericLabels:
    def __new__(
        cls,
        labels: Sequence[str],
        *,
        explanation: str | Text | None = None,
        style: TextTheme | None = ...,
        layout: TextLayout | None = ...,
    ) -> NumericLabels: ...
    @property
    def labels(self) -> tuple[str, ...]: ...
    @property
    def explanation(self) -> Text | None: ...
    def copy_with(
        self,
        *,
        labels: Sequence[str] = ...,
        explanation: str | Text | None = ...,
        style: TextTheme | None = ...,
        layout: TextLayout | None = ...,
    ) -> NumericLabels: ...

@final
class NumericValueContext:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericValueContext: ...
    @property
    def set(self) -> NumericSetContext: ...
    @property
    def index(self) -> int: ...
    @property
    def value(self) -> NumericValue: ...
    @property
    def factors(self) -> NumericFactors: ...
    def format_builtin(self) -> str: ...

@final
class NumericSetContext:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericSetContext: ...
    @property
    def owner(self) -> NumericOwner: ...
    @property
    def role(
        self,
    ) -> Literal[
        "x_axis", "y_axis", "continuous_color", "heatmap_values",
        "coefficient_labels", "waterfall_totals"
    ]: ...
    @property
    def purpose(self) -> Literal["intrinsic_probe", "actual_set"]: ...
    @property
    def values(self) -> tuple[NumericValue, ...]: ...
    @property
    def domain(self) -> NumericDomain | None: ...
    @property
    def locale(self) -> _NumericLocaleView: ...
    @property
    def common_factors(self) -> NumericFactors | None: ...
    def format_builtin(self) -> NumericLabels: ...

@final
class TickContext:
    def __new__(cls, _unavailable: NoReturn, /) -> TickContext: ...
    @property
    def axis(self) -> Literal["x", "y"]: ...
    @property
    def span(self) -> float: ...
    @property
    def owner(self) -> NumericOwner: ...
    @property
    def domain(self) -> NumericDomain: ...

@final
class NumericOwner:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericOwner: ...
    @property
    def plot_kind(self) -> str | None: ...
    @property
    def canvas_cell(self) -> tuple[int, int] | None: ...
    @property
    def is_shared(self) -> bool: ...
    @property
    def facet_cell(self) -> _FacetCellView | None: ...

@final
class _FacetCellView:
    def __new__(cls, _unavailable: NoReturn, /) -> _FacetCellView: ...
    @property
    def single_level(self) -> str | None: ...
    @property
    def grid_levels(self) -> tuple[str, str] | None: ...

@final
class NumericValue:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericValue: ...
    @property
    def operand(self) -> NumericOperand: ...
    @property
    def identity(self) -> NumericIdentity: ...

@final
class NumericOperand:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericOperand: ...
    @property
    def kind(self) -> Literal["binary64", "power_of_ten", "multiplicative"]: ...
    @property
    def binary64(self) -> float | None: ...
    @property
    def exponent(self) -> float | None: ...
    @property
    def anchor(self) -> float | None: ...
    @property
    def ratio(self) -> float | None: ...
    @property
    def index(self) -> str | None: ...

@final
class NumericIdentity:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericIdentity: ...
    @property
    def kind(
        self,
    ) -> Literal[
        "tick", "guide_tick", "heatmap_cell", "estimate_row",
        "waterfall_base", "waterfall_terminal", "probe"
    ]: ...
    @property
    def axis(self) -> Literal["x", "y"] | None: ...
    @property
    def source_index(self) -> int | None: ...
    @property
    def row(self) -> str | None: ...
    @property
    def column(self) -> str | None: ...
    @property
    def category(self) -> str | None: ...
    @property
    def index(self) -> int | None: ...

@final
class NumericDomain:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericDomain: ...
    @property
    def lower(self) -> NumericOperand: ...
    @property
    def upper(self) -> NumericOperand: ...
    @property
    def data_limits(self) -> tuple[float, float] | None: ...
    @property
    def scale_limits(self) -> tuple[float, float]: ...
    @property
    def scale(self) -> Literal["linear", "log10"]: ...
    @property
    def origin(self) -> Literal["automatic", "explicit", "parent_resolved"]: ...

@final
class NumericFactors:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericFactors: ...
    @property
    def multiplier(self) -> float: ...
    @property
    def decimal_scale(self) -> int: ...
    @property
    def rate(self) -> Literal["value", "percent", "per_mille"]: ...
    @property
    def divisor(self) -> _NumericFactorView: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...
    @property
    def unit(self) -> _NumericUnitView | None: ...

@final
class _NumericFactorView:
    def __new__(cls, _unavailable: NoReturn, /) -> _NumericFactorView: ...
    @property
    def kind(self) -> Literal["automatic_decimal", "value", "power_of_ten"]: ...
    @property
    def value(self) -> float | None: ...
    @property
    def exponent(self) -> str | None: ...

@final
class _NumericUnitView:
    def __new__(cls, _unavailable: NoReturn, /) -> _NumericUnitView: ...
    @property
    def text(self) -> str: ...
    @property
    def separator(self) -> str: ...
    @property
    def placement(self) -> Literal["per_label", "shared"]: ...

@final
class _NumericLocaleView:
    def __new__(cls, _unavailable: NoReturn, /) -> _NumericLocaleView: ...
    @property
    def decimal(self) -> str: ...
    @property
    def digits(self) -> tuple[str, ...]: ...
    @property
    def grouping(self) -> _NumericGroupingView | None: ...
    @property
    def symbols(self) -> _NumericSymbolsView: ...
    @property
    def currency(self) -> _NumericCurrencyView: ...

@final
class _NumericGroupingView:
    def __new__(cls, _unavailable: NoReturn, /) -> _NumericGroupingView: ...
    @property
    def separator(self) -> str: ...
    @property
    def sizes(self) -> tuple[int, ...]: ...
    @property
    def repeat(self) -> Literal["cycle", "last", "stop"]: ...

@final
class _NumericSymbolsView:
    def __new__(cls, _unavailable: NoReturn, /) -> _NumericSymbolsView: ...
    @property
    def positive(self) -> str: ...
    @property
    def negative(self) -> str: ...
    @property
    def percent(self) -> str: ...
    @property
    def per_mille(self) -> str: ...

@final
class _NumericCurrencyView:
    def __new__(cls, _unavailable: NoReturn, /) -> _NumericCurrencyView: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...

@final
class StandardDeviation:
    def __new__(cls, *, scale: float = 1.0) -> StandardDeviation: ...
    @property
    def scale(self) -> float: ...
    def copy_with(self, *, scale: float = ...) -> StandardDeviation: ...

@final
class StandardError:
    def __new__(cls, *, scale: float = 1.0) -> StandardError: ...
    @property
    def scale(self) -> float: ...
    def copy_with(self, *, scale: float = ...) -> StandardError: ...

@final
class PercentileInterval:
    def __new__(cls, *, level: float = 0.95) -> PercentileInterval: ...
    @property
    def level(self) -> float: ...
    def copy_with(self, *, level: float = ...) -> PercentileInterval: ...

@final
class Bootstrap:
    def __new__(
        cls, *, resamples: int = 1000, seed: int = 0,
        units: _CategoryInput | None = None, data: _DataSource | None = None,
    ) -> Bootstrap: ...
    @property
    def resamples(self) -> int: ...
    @property
    def seed(self) -> int: ...
    def copy_with(
        self, *, resamples: int = ..., seed: int = ...,
        units: _CategoryInput | None = ..., data: _DataSource | None = None,
    ) -> Bootstrap: ...

@final
class ConfidenceInterval:
    def __new__(
        cls, *, level: float = 0.95, bootstrap: Bootstrap | None = ...,
    ) -> ConfidenceInterval: ...
    @property
    def level(self) -> float: ...
    @property
    def bootstrap(self) -> Bootstrap | None: ...
    def copy_with(
        self, *, level: float = ..., bootstrap: Bootstrap | None = ...,
    ) -> ConfidenceInterval: ...

@final
class CategoricalColorMap:
    def __new__(cls, entries: Sequence[tuple[str, OpaqueColor]]) -> CategoricalColorMap: ...
    @property
    def entries(self) -> tuple[tuple[str, OpaqueColor], ...]: ...
    def color(self, raw: str) -> OpaqueColor | None: ...
    def copy_with(
        self, *, entries: Sequence[tuple[str, OpaqueColor]] = ...,
    ) -> CategoricalColorMap: ...

@final
class CategoricalColorScale:
    def __new__(cls, _unavailable: NoReturn, /) -> CategoricalColorScale: ...
    @staticmethod
    def from_palette(palette: QualitativePalette) -> CategoricalColorScale: ...
    @staticmethod
    def from_map(map: CategoricalColorMap) -> CategoricalColorScale: ...
    @property
    def kind(self) -> Literal["palette", "map"]: ...
    @property
    def palette(self) -> QualitativePalette | None: ...
    @property
    def map(self) -> CategoricalColorMap | None: ...
    def copy_with(
        self, *, palette: QualitativePalette = ..., map: CategoricalColorMap = ...,
    ) -> CategoricalColorScale: ...

@final
class ColorDomain:
    def __new__(cls, minimum: float, maximum: float) -> ColorDomain: ...
    @property
    def minimum(self) -> float: ...
    @property
    def maximum(self) -> float: ...
    def copy_with(
        self, *, minimum: float = ..., maximum: float = ...,
    ) -> ColorDomain: ...

@final
class ContinuousColorScale:
    def __new__(cls, _unavailable: NoReturn, /) -> ContinuousColorScale: ...
    @staticmethod
    def sequential(
        *, gradient: SequentialGradient | None = None, domain: ColorDomain | None = None,
    ) -> ContinuousColorScale: ...
    @staticmethod
    def diverging(
        center: float, *, gradient: DivergingGradient | None = None,
        domain: ColorDomain | None = None,
    ) -> ContinuousColorScale: ...
    @property
    def kind(self) -> Literal["sequential", "diverging"]: ...
    @property
    def domain(self) -> ColorDomain | None: ...
    @property
    def center(self) -> float | None: ...
    @property
    def sequential_gradient(self) -> SequentialGradient | None: ...
    @property
    def diverging_gradient(self) -> DivergingGradient | None: ...
    def copy_with(
        self, *, domain: ColorDomain | None = ..., center: float = ...,
        sequential_gradient: SequentialGradient | None = ...,
        diverging_gradient: DivergingGradient | None = ...,
    ) -> ContinuousColorScale: ...

@final
class InteractionStyle:
    def __new__(
        cls, group: str, *, point_shape: _PointShape = "circle",
        line_pattern: Literal["solid", "dashed"] = "solid",
    ) -> InteractionStyle: ...
    @property
    def group(self) -> str: ...
    @property
    def point_shape(self) -> _PointShape: ...
    @property
    def line_pattern(self) -> Literal["solid", "dashed"]: ...
    def copy_with(
        self, *, group: str = ..., point_shape: _PointShape = ...,
        line_pattern: Literal["solid", "dashed"] = ...,
    ) -> InteractionStyle: ...

@final
class SignificanceMarkStyle:
    def __new__(
        cls, *, font_size: float = 16.0, weight: _Weight = "normal", gap: float = 8.0,
    ) -> SignificanceMarkStyle: ...
    @property
    def font_size(self) -> float: ...
    @property
    def weight(self) -> _Weight: ...
    @property
    def gap(self) -> float: ...
    def copy_with(
        self, *, font_size: float = ..., weight: _Weight = ..., gap: float = ...,
    ) -> SignificanceMarkStyle: ...

@final
class TextCoordinate:
    def __new__(cls, _unavailable: NoReturn, /) -> TextCoordinate: ...
    @staticmethod
    def data(value: DataCoordinate) -> TextCoordinate: ...
    @staticmethod
    def data_area_fraction(value: float) -> TextCoordinate: ...
    @staticmethod
    def figure_fraction(value: float) -> TextCoordinate: ...

@final
class TextPosition:
    def __new__(cls, _unavailable: NoReturn, /) -> TextPosition: ...
    @staticmethod
    def coordinates(*, x: TextCoordinate, y: TextCoordinate) -> TextPosition: ...
    @staticmethod
    def corner(
        value: Literal["top_left", "top_right", "bottom_left", "bottom_right"],
    ) -> TextPosition: ...

@final
class PhysicalSize:
    def __new__(cls, _unavailable: NoReturn, /) -> PhysicalSize: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def unit(self) -> Literal["in", "cm", "mm", "pt"]: ...

@final
class Output:
    def __new__(cls, _unavailable: NoReturn, /) -> Output: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def physical_size(self) -> PhysicalSize | None: ...
    def copy(self) -> Output: ...
    def svg(self, path: _Path, *, preserve_text: bool = False) -> Output: ...
    def png(
        self,
        path: _Path,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
    ) -> Output: ...
    def png_preview(self, path: _Path) -> Output: ...

@final
class _PlotOwner:
    def __new__(cls, _unavailable: NoReturn, /) -> _PlotOwner: ...
    @staticmethod
    def scatter(
        data: object = None,
        *,
        x: object,
        y: object,
        hue: object = None,
        by_row_position: bool = False,
        numeric_only: bool = False,
        unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def histogram(
        data: object = None, *,
        samples: object, bin_lower: object, bin_upper: object, bin_density: object,
        kde_x: object, kde_y: object, rug_x: object,
        rug_baseline: object, rug_top: object,
        kde_data: object, rug_data: object,
        value_label: object, density_label: object, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def density(
        data: object = None, *, value: object, hue: object = None, group: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def qq(data: object = None, *, value: object) -> _PlotOwner: ...
    @staticmethod
    def point_interval(
        data: object = None, *, category: object, estimate: object,
        lower: object, upper: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def line(
        data: object = None, *, x: object, y: object,
        hue: object = None, group: object = None,
        by_row_position: bool = False, numeric_only: bool = False, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def trajectory(
        data: object = None, *, x: object, y: object, group: object, hue: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def line_path(
        data: object = None, *, x: object, y: object, group: object, hue: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def interaction(
        data: object = None, *, condition: object, estimate: object,
        group: object, lower: object, upper: object, hue: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def coefficient(
        data: object = None, *, term: object, estimate: object,
        lower: object, upper: object, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def forest(
        data: object = None, *, term: object, estimate: object,
        lower: object, upper: object, reference: float,
    ) -> _PlotOwner: ...
    @staticmethod
    def dumbbell(
        data: object = None, *, category: object, left: object, right: object,
        left_label: str, left_color: Color, right_label: str, right_color: Color,
        group: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def heatmap(
        data: object = None, *, grid: object, x: object, y: object,
        fill: object, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def bar(
        data: object = None, *, category: object, samples: object, estimate: object,
        lower: object, upper: object, error_bar: object, series: object = None,
        unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def horizontal_bar(
        data: object = None, *, category: object, samples: object, estimate: object,
        lower: object, upper: object, error_bar: object, series: object = None,
        unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def stacked_bar(
        data: object = None, *, category: object, value: object, series: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def stacked_horizontal_bar(
        data: object = None, *, category: object, value: object, series: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def boxplot(
        data: object = None, *, category: object, value: object,
        series: object = None, by_column_name: bool = False,
        numeric_only: bool = False, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def violin(
        data: object = None, *, category: object, value: object,
        series: object = None, by_column_name: bool = False,
        numeric_only: bool = False, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def raincloud(
        data: object = None, *, category: object, value: object,
        series: object = None, by_column_name: bool = False,
        numeric_only: bool = False, q1: object, median: object, q3: object,
        density_category: object, density_y: object, normalized_width: object,
        point_category: object, point_y: object, normalized_strip: object,
        hue: object = None, density_hue: object = None, point_hue: object = None,
        density_data: object, point_data: object,
        category_label: object, value_label: object, hue_label: object, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def regression(data: object = None, *, x: object, y: object) -> _PlotOwner: ...
    @staticmethod
    def marginal(
        data: object = None, *, x: object, y: object, hue: object = None, group: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def matrix(
        data: object = None, *, variables: object, hue: object = None, group: object = None,
        numeric_only: bool = False, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def beeswarm(
        data: object = None, *, category: object, value: object, color: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def waterfall(
        data: object = None, *, category: object, delta: object, base: float,
    ) -> _PlotOwner: ...
    def copy(self) -> _PlotOwner: ...
    def source_rows(self, values: object) -> None: ...
    def source_rows_cells(self, values: object) -> None: ...
    def column_labels(self, labels: list[str] | tuple[str, ...]) -> None: ...
    def labels(self, labels: Labels) -> None: ...
    def title(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def subtitle(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def caption(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def x_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def y_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def color_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def hue_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def clear_title_style(self) -> None: ...
    def clear_title_layout(self) -> None: ...
    def clear_subtitle_style(self) -> None: ...
    def clear_subtitle_layout(self) -> None: ...
    def clear_caption_style(self) -> None: ...
    def clear_caption_layout(self) -> None: ...
    def clear_x_label_style(self) -> None: ...
    def clear_x_label_layout(self) -> None: ...
    def clear_y_label_style(self) -> None: ...
    def clear_y_label_layout(self) -> None: ...
    def clear_color_label_style(self) -> None: ...
    def clear_color_label_layout(self) -> None: ...
    def clear_hue_label_style(self) -> None: ...
    def clear_hue_label_layout(self) -> None: ...
    def theme(self, theme: Theme) -> None: ...
    def width(self, width: int) -> None: ...
    def max_width(self, maximum: int) -> None: ...
    def size(self, width: int, height: int) -> None: ...
    def size_with_unit(self, width: float, height: float, unit: Literal["in", "cm", "mm", "pt"]) -> None: ...
    def hue(self, values: object) -> None: ...
    def hue_cells(self, values: object) -> None: ...
    def hue_columns(self) -> None: ...
    def group(self, values: object) -> None: ...
    def group_cells(self, values: object) -> None: ...
    def group_columns(self) -> None: ...
    def series(self, values: object) -> None: ...
    def series_cells(self, values: object) -> None: ...
    def series_columns(self) -> None: ...
    def facet_row(self, values: object) -> None: ...
    def facet_column(self, values: object) -> None: ...
    def facet_grid(self, row: object, column: object) -> None: ...
    def facet_wrap(self, values: object, columns: int) -> None: ...
    def facet_row_cells(self, values: object) -> None: ...
    def facet_column_cells(self, values: object) -> None: ...
    def facet_wrap_cells(self, values: object, columns: int) -> None: ...
    def facet_grid_cells(self, row: object, column: object) -> None: ...
    def facet_grid_row_cells(self, row: object, column: object) -> None: ...
    def facet_grid_column_cells(self, row: object, column: object) -> None: ...
    def facet_columns_row(self) -> None: ...
    def facet_columns_column(self) -> None: ...
    def facet_columns_wrap(self, columns: int) -> None: ...
    def facet_grid_columns_row(self, column: object) -> None: ...
    def facet_grid_columns_column(self, row: object) -> None: ...
    def facet_grid_columns_row_cells(self, column: object) -> None: ...
    def facet_grid_columns_column_cells(self, row: object) -> None: ...
    def facet_scales(self, scales: Literal["fixed", "free_x", "free_y", "free"]) -> None: ...
    def x_limits(self, minimum: float, maximum: float) -> None: ...
    def y_limits(self, minimum: float, maximum: float) -> None: ...
    def x_ticks(self, ticks: object) -> None: ...
    def y_ticks(self, ticks: object) -> None: ...
    def x_tick_format(self, format: NumericFormat) -> None: ...
    def y_tick_format(self, format: NumericFormat) -> None: ...
    def color_label_format(self, format: NumericFormat) -> None: ...
    def estimate_labels(self, format: NumericFormat) -> None: ...
    def total_format(self, format: NumericFormat) -> None: ...
    def x_tick_generation(self, generation: TickGeneration) -> None: ...
    def y_tick_generation(self, generation: TickGeneration) -> None: ...
    def title_alignment(self, alignment: _Alignment) -> None: ...
    def subtitle_alignment(self, alignment: _Alignment) -> None: ...
    def x_tick_text_layout(self, layout: TextLayout) -> None: ...
    def y_tick_text_layout(self, layout: TextLayout) -> None: ...
    def facet_row_text_layout(self, layout: TextLayout) -> None: ...
    def facet_column_text_layout(self, layout: TextLayout) -> None: ...
    def estimate_detail_text_layout(self, layout: TextLayout) -> None: ...
    def significance_text_layout(self, layout: TextLayout) -> None: ...
    def matrix_row_text_layout(self, layout: TextLayout) -> None: ...
    def matrix_column_text_layout(self, layout: TextLayout) -> None: ...
    def value_text_layout(self, layout: TextLayout) -> None: ...
    def null_row_text_layout(self, layout: TextLayout) -> None: ...
    def total_text_layout(self, layout: TextLayout) -> None: ...
    def guide_text_layout(self, role: Literal["title", "entry", "number"], layout: TextLayout) -> None: ...
    def legend(self, policy: str, position: object, unset: object) -> None: ...
    def legend_composition(self, composition: Literal["combined", "separate"]) -> None: ...
    def category_order(self, order: object) -> None: ...
    def x_category_order(self, order: object) -> None: ...
    def y_category_order(self, order: object) -> None: ...
    def x_category_labels(
        self, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none",
    ) -> None: ...
    def y_category_labels(
        self, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none",
    ) -> None: ...
    def categorical_color_scale(self, scale: CategoricalColorScale) -> None: ...
    def continuous_color_scale(self, scale: ContinuousColorScale) -> None: ...
    def significance_mark_style(self, style: SignificanceMarkStyle) -> None: ...
    def styles(self, entries: Sequence[InteractionStyle]) -> None: ...
    def raw_overlay(self, overlay: Literal["hidden", "points", "jittered"]) -> None: ...
    def spacing(self, spacing: Literal["comfort", "compact"]) -> None: ...
    def markers(self, visible: bool) -> None: ...
    def connectors(self, visible: bool) -> None: ...
    def color_by_sign(self) -> None: ...
    def zero_line(self) -> None: ...
    def hide_point_outline(self) -> None: ...
    def bins(self, count: object, width: object, unset: object) -> None: ...
    def stat(self, stat: Literal["count", "probability", "density"]) -> None: ...
    def composite(self, composite: Literal["histogram_only", "kde_and_rug"]) -> None: ...
    def composite_precomputed_kde(self, x: object, y: object) -> None: ...
    def composite_precomputed_kde_from_data(self, data: object, x: object, y: object) -> None: ...
    def qq_reference_line(self, line: Literal["quartiles", "identity", "hidden"]) -> None: ...
    def coefficient_reference_line(self, value: float) -> None: ...
    def regression_band(self, band: Literal["pointwise_mean_95", "hidden"]) -> None: ...
    def line_band(self, lower: object, upper: object) -> None: ...
    def style(self, style: Literal["neutral", "hue"]) -> None: ...
    def scale(self, scale: Literal["linear", "log10"]) -> None: ...
    def estimate_status(self, values: object) -> None: ...
    def estimate_status_boolean(self, values: object) -> None: ...
    def estimate_status_categorical(self, values: object, mapping: object) -> None: ...
    def layout(self, layout: str, diagonal: object, unset: object) -> None: ...
    def annotations(self, annotations: NumericFormat | Literal["hidden"]) -> None: ...
    def heatmap_highlight(self, values: object) -> None: ...
    def heatmap_highlight_cells(self, values: object) -> None: ...
    def x_labels(self, labels: list[str] | tuple[str, ...]) -> None: ...
    def y_labels(self, labels: list[str] | tuple[str, ...]) -> None: ...
    def row_labels(self, values: object) -> None: ...
    def heatmap_null_row_annotation(
        self, row_label: str, text: _Text, style: object, layout: object, unset: object,
    ) -> None: ...
    def total_labels(self, base: _Text, terminal: _Text, unset: object) -> None: ...
    def guide_horizontal(
        self, y: float, color: Color, width: float, pattern: Literal["solid", "dashed"],
    ) -> None: ...
    def guide_vertical(
        self, x: float, color: Color, width: float, pattern: Literal["solid", "dashed"],
    ) -> None: ...
    def guide_segment(
        self, x_start: float, y_start: float, x_end: float, y_end: float,
        color: Color, width: float, pattern: Literal["solid", "dashed"],
    ) -> None: ...
    def text_annotation(
        self, position: TextPosition, text: _Text, style: object, layout: object, unset: object,
    ) -> None: ...
    def line_point_layer(
        self, data: object, x: object, y: object, labels: object, color: object,
        radius: object, alpha: object, legend_label: object, legend_label_style: object,
        legend_label_layout: object, label_text_layout: object, unset: object,
    ) -> None: ...
    def bar_point_layer(
        self, data: object, category: object, value: object, color: object,
        radius: object, series: object,
    ) -> None: ...
    def significance_attached(
        self, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object, unset: object,
    ) -> None: ...
    def significance_attached_from_data(
        self, data: object, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object, unset: object,
    ) -> None: ...
    def significance_attached_in_facet(
        self, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object,
        facet: object, facet_value: object, unset: object,
    ) -> None: ...
    def significance_attached_in_facet_from_data(
        self, data: object, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object,
        facet: object, facet_value: object, unset: object,
    ) -> None: ...
    def significance_attached_in_grid(
        self, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object, facet_row: object,
        facet_column: object, facet_value: object, unset: object,
    ) -> None: ...
    def significance_attached_in_grid_from_data(
        self, data: object, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object, facet_row: object,
        facet_column: object, facet_value: object, unset: object,
    ) -> None: ...
    def significance_pairwise(
        self, left: object, right: object, left_value: object, right_value: object,
        left_series: object, right_series: object, marks: object,
        mapping: object, mark: object, unset: object,
    ) -> None: ...
    def significance_pairwise_from_data(
        self, data: object, left: object, right: object, left_value: object,
        right_value: object, left_series: object, right_series: object,
        marks: object, mapping: object, mark: object, unset: object,
    ) -> None: ...
    def significance_pairwise_in_facet(
        self, left: object, right: object, left_value: object, right_value: object,
        left_series: object, right_series: object, marks: object, mapping: object,
        mark: object, facet: object, facet_value: object, unset: object,
    ) -> None: ...
    def significance_pairwise_in_facet_from_data(
        self, data: object, left: object, right: object, left_value: object,
        right_value: object, left_series: object, right_series: object,
        marks: object, mapping: object, mark: object,
        facet: object, facet_value: object, unset: object,
    ) -> None: ...
    def significance_pairwise_in_grid(
        self, left: object, right: object, left_value: object, right_value: object,
        left_series: object, right_series: object, marks: object, mapping: object,
        mark: object, facet_row: object, facet_column: object,
        facet_value: object, unset: object,
    ) -> None: ...
    def significance_pairwise_in_grid_from_data(
        self, data: object, left: object, right: object, left_value: object,
        right_value: object, left_series: object, right_series: object,
        marks: object, mapping: object, mark: object,
        facet_row: object, facet_column: object, facet_value: object, unset: object,
    ) -> None: ...
    def point_alpha(self, input: object) -> None: ...
    def point_alpha_cells(self, input: object) -> None: ...
    def point_alpha_linear(
        self, input: object, domain: tuple[float, float], range: tuple[int, int],
    ) -> None: ...
    def point_alpha_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_cells_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_cells_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_single(self, value: object, input: object, unset: object) -> None: ...
    def point_alpha_single_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_single_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_keyed(self, input: object, keys: object) -> None: ...
    def point_alpha_keyed_map(
        self, input: object, keys: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_keyed_map_categories(
        self, input: object, keys: object, mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_keyed_from_data(
        self, data: object, input: object, keys: object,
    ) -> None: ...
    def point_alpha_keyed_map_from_data(
        self, data: object, input: object, keys: object, linear: object,
        log10: object, threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_keyed_map_categories_from_data(
        self, data: object, input: object, keys: object, mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_columns(
        self, input: object, column_key: object, other_keys: object,
    ) -> None: ...
    def point_alpha_columns_map(
        self, input: object, column_key: object, other_keys: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def point_alpha_columns_map_categories(
        self, input: object, column_key: object, other_keys: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_columns_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
    ) -> None: ...
    def point_alpha_columns_map_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def point_alpha_columns_map_categories_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def point_alpha_theme(self) -> None: ...
    def line_alpha(self, input: object) -> None: ...
    def line_alpha_cells(self, input: object) -> None: ...
    def line_alpha_linear(
        self, input: object, domain: tuple[float, float], range: tuple[int, int],
    ) -> None: ...
    def line_alpha_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_cells_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_cells_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_single(self, value: object, input: object, unset: object) -> None: ...
    def line_alpha_single_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_single_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_keyed(self, input: object, keys: object) -> None: ...
    def line_alpha_keyed_map(
        self, input: object, keys: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_keyed_map_categories(
        self, input: object, keys: object, mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_keyed_from_data(
        self, data: object, input: object, keys: object,
    ) -> None: ...
    def line_alpha_keyed_map_from_data(
        self, data: object, input: object, keys: object, linear: object,
        log10: object, threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_keyed_map_categories_from_data(
        self, data: object, input: object, keys: object, mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_columns(
        self, input: object, column_key: object, other_keys: object,
    ) -> None: ...
    def line_alpha_columns_map(
        self, input: object, column_key: object, other_keys: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def line_alpha_columns_map_categories(
        self, input: object, column_key: object, other_keys: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_columns_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
    ) -> None: ...
    def line_alpha_columns_map_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def line_alpha_columns_map_categories_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def line_alpha_theme(self) -> None: ...
    def fill_alpha(self, input: object) -> None: ...
    def fill_alpha_cells(self, input: object) -> None: ...
    def fill_alpha_linear(
        self, input: object, domain: tuple[float, float], range: tuple[int, int],
    ) -> None: ...
    def fill_alpha_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_cells_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_cells_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_single(self, value: object, input: object, unset: object) -> None: ...
    def fill_alpha_single_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_single_map_categories(
        self, input: object, mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_keyed(self, input: object, keys: object) -> None: ...
    def fill_alpha_keyed_map(
        self, input: object, keys: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_keyed_map_categories(
        self, input: object, keys: object, mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_keyed_from_data(
        self, data: object, input: object, keys: object,
    ) -> None: ...
    def fill_alpha_keyed_map_from_data(
        self, data: object, input: object, keys: object, linear: object,
        log10: object, threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_keyed_map_categories_from_data(
        self, data: object, input: object, keys: object, mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_columns(
        self, input: object, column_key: object, other_keys: object,
    ) -> None: ...
    def fill_alpha_columns_map(
        self, input: object, column_key: object, other_keys: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def fill_alpha_columns_map_categories(
        self, input: object, column_key: object, other_keys: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_columns_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
    ) -> None: ...
    def fill_alpha_columns_map_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def fill_alpha_columns_map_categories_from_data(
        self, data: object, input: object, column_key: object, other_keys: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_theme(self) -> None: ...
    def fill_alpha_bins(
        self, input: object, lower: object, upper: object, facets: object,
    ) -> None: ...
    def fill_alpha_bins_map(
        self, input: object, lower: object, upper: object, facets: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def fill_alpha_bins_map_categories(
        self, input: object, lower: object, upper: object, facets: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def fill_alpha_bins_from_data(
        self, data: object, input: object, lower: object, upper: object, facets: object,
    ) -> None: ...
    def fill_alpha_bins_map_from_data(
        self, data: object, input: object, lower: object, upper: object, facets: object,
        linear: object, log10: object, threshold: object, continuous: object,
        unset: object,
    ) -> None: ...
    def fill_alpha_bins_map_categories_from_data(
        self, data: object, input: object, lower: object, upper: object, facets: object,
        mapper: Callable[[str], int],
    ) -> None: ...
    def preflight(self) -> None: ...
    def render(self) -> Output: ...
    def svg(self, path: _Path, *, preserve_text: bool = False) -> Output: ...
    def png(
        self,
        path: _Path,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
    ) -> Output: ...
    def png_preview(self, path: _Path) -> Output: ...

@final
class _CanvasOwner:
    def __new__(cls, _unavailable: NoReturn, /) -> _CanvasOwner: ...
    @staticmethod
    def grid(rows: int, columns: int) -> _CanvasOwner: ...
    def copy(self) -> _CanvasOwner: ...
    def labels(self, labels: Labels) -> None: ...
    def panel(
        self,
        row: int,
        column: int,
        plot: _PlotOwner,
        *,
        row_span: int = 1,
        column_span: int = 1,
        overwrite: bool = False,
    ) -> None: ...
    def text_panel(
        self, row: int, column: int, title: _Text, body: _Text, unset: object,
    ) -> None: ...
    def title(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def subtitle(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def caption(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def column_header(
        self, start_column: int, span: int, text: _Text,
        style: object, layout: object, unset: object
    ) -> None: ...
    def row_header(
        self, start_row: int, span: int, text: _Text,
        style: object, layout: object, unset: object
    ) -> None: ...
    def row_title(
        self, row: int, text: _Text, style: object, layout: object, unset: object
    ) -> None: ...
    def theme(self, theme: Theme) -> None: ...
    def width(self, width: int) -> None: ...
    def max_width(self, maximum: int) -> None: ...
    def size(self, width: int, height: int) -> None: ...
    def size_with_unit(self, width: float, height: float, unit: Literal["in", "cm", "mm", "pt"]) -> None: ...
    def legend_policy(self, policy: Literal["per_plot", "shared", "hidden"]) -> None: ...
    def legend_composition(self, composition: Literal["combined", "separate"]) -> None: ...
    def guide_text_layout(self, role: Literal["title", "entry", "number"], layout: TextLayout) -> None: ...
    def panel_title_alignment(self, alignment: _Alignment) -> None: ...
    def panel_subtitle_alignment(self, alignment: _Alignment) -> None: ...
    def category_labels(self, policy: Literal["every_plot", "first_column_per_row"]) -> None: ...
    def x_range_group(self, cells: Sequence[tuple[int, int]]) -> None: ...
    def clear_title_style(self) -> None: ...
    def clear_title_layout(self) -> None: ...
    def clear_subtitle_style(self) -> None: ...
    def clear_subtitle_layout(self) -> None: ...
    def clear_caption_style(self) -> None: ...
    def clear_caption_layout(self) -> None: ...
    def preflight(self) -> None: ...
    def render(self) -> Output: ...
    def svg(self, path: _Path, *, preserve_text: bool = False) -> Output: ...
    def png(
        self,
        path: _Path,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
    ) -> Output: ...
    def png_preview(self, path: _Path) -> Output: ...
