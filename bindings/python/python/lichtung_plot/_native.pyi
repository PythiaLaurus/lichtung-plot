from ._owners import _SizeRequest
from builtins import tuple as _tuple
from collections.abc import Callable, Hashable, Iterable, Iterator, Mapping, Sequence
from datetime import date as _date, datetime, time as _time, timedelta
from decimal import Decimal
from fractions import Fraction
from os import PathLike
from pathlib import Path
from typing import ClassVar, ContextManager, Generic, Literal, NoReturn, Protocol, SupportsIndex, TypeAlias, TypeVar, final, overload

from . import _composite
from .units import LogKind, QuantityKind
from ._publication import _SinglePublication
from ._owners import (
    _Array,
    _CategoryInput,
    _DataSource,
    _DirectNumericColumn,
    _NativeCategoryColumn,
    _NativeNumericRectangle,
    _NativeTemporalColumn,
    _NativePanelInput,
    _NumericColumnInput,
    _Series,
    _TemporalValues,
    _Tick,
    Canvas as _Canvas,
    ExactTicks as _ExactTicks,
    Faceted as _Faceted,
    Plot as _Plot,
)
from .errors import DiagnosticKind, DiagnosticDetails, DiagnosticReference, OperationPhase, BudgetResource, NonConvergenceReason, AddressRole, FitKind, GlyphPaint, ResourceKind
from .data import (GroupDimension, ArrayElementType, DurationUnit, EstimateStatus, BindingSelectorKind, BindingGeneration, RawKey,
    DataRole, DataSelector, DataValueType, AxisValueType, DataScalar, NativeDataValue, MemberAddressKind, ComponentPathKind)
from .layout import AxisCollectionKind, CollectAxes, ComponentLayout, GridCellState, LabelHideReason, LayoutRole, MarginalRegion, PaintRole, ReadingDirection, TagNesting
from .composition import AnchorName, ObjectFit, ImageRendering, PositionInput
from .output import _OtherFormatName, PathVerb, PublicationItem, PublicationPaint, BinaryWriter, FormatName, Graphics, PublicationDevice, PixelFormat, PngCompression, RowOrder, RegionInput, Padding
from .elements import (
    CellRole,
    ElementAttachment,
    ElementEditField,
    ElementRole,
    ElementSelectionKind,
    ElementSide,
    GeometryKind,
    LayerMoveTarget,
    LayerSlot,
    MemberKind,
    SignificanceMark,
)
from .coordinates import AxisSide, CalendarAmbiguous, CalendarNonexistent, CalendarUnit
from .formatting import NumericTarget, TimeGranularity
from .text import (
    FontDiscovery, FontStyle, FontSupport, MathBreaks, MathDirection, MathStyle, TextRunKind, TextSyntax,
)
from .plots import CellSide, PlotKind, Table
from .scales import Alpha, ScaleChannel
from .stats import StatFieldRef, ScientificResult, Kernel, FitResponse
from .style import BlendValue, FillRuleValue, IsolationValue, LineCapValue, LineJoinValue, SpreadModeValue

def _cli_main(arguments: list[str]) -> int: ...

__all__: list[str] = [
    "CancelToken",
    "Diagnostic",
    "ErrorContext",
    "TextSpan",
    "Parse",
    "UnknownKey",
    "IndexOutOfBounds",
    "WrongType",
    "Ambiguous",
    "InvalidValue",
    "ShapeMismatch",
    "StaleReference",
    "ReentrantOperation",
    "NonConvergence",
    "BudgetExceeded",
    "LayoutConflict",
    "AddressSegment",
    "MissingResource",
    "Unrepresentable",
    "MemberReference",
    "Unchanged",
    "StreamPrefix",
    "PixelTargetIndeterminate",
    "SequencePartial",
    "DevicePartial",
    "DataError",
    "PanelPath",
    "ZoomRegion",
    "PanelSelection",
    "ColorChannel",
    "Affine2D",
    "ArrowStyle",
    "BracketSpec",
    "ColorExtremes",
    "ComponentColorScale",
    "CompositionPlan",
    "ConnectorSpec",
    "CurveShape",
    "CustomElementContext",
    "DataClip",
    "DrawnElement",
    "DrawnSelector",
    "Element",
    "Geometry2D",
    "HistogramBinsData",
    "HistogramGeometry",
    "HistogramKde",
    "HistogramRugData",
    "LinePattern",
    "MultiPolygon",
    "Normalization",
    "Paint",
    "PaintStop",
    "Path2D",
    "PathText",
    "PathEffect",
    "PixelData",
    "PointShape",
    "Polygon",
    "Stroke",
    "Transform2D",
    "ElementInfo",
    "ElementMapping",
    "MappingExpression",
    "after_stat",
    "ElementProperties",
    "ElementSelection",
    "CellHit",
    "CellRole",
    "FrameId",
    "Hit",
    "GuideHit",
    "MemberKey",
    "PickFrame",
    "PickedElement",
    "PickedPart",
    "PanelSlot",
    "LayoutRect",
    "FreePanel",
    "Rect",
    "RectRef",
    "Anchor",
    "BoxTarget",
    "PlacePoint",
    "RectAxisPosition",
    "Placement",
    "Composite",
    "DeviceCapabilities",
    "DeviceTarget",
    "DeviceWriter",
    "JobInfo",
    "PageInfo",
    "PointFrame",
    "PageSnapshot",
    "Pages",
    "PdfBookmark",
    "PublicationJob",
    "PixelBuffer",
    "AccessibilityReport",
    "AccessibilityNode",
    "AccessibilitySummary",
    "PublicationSpec",
    "PublicationReport",
    "PublicationFinding",
    "PublicationSite",
    "PublicationCoverage",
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
    "ExportRegion",
    "LayoutTarget",
    "Recipe",
    "BindingInfo",
    "BindingRequirement",
    "BindingSource",
    "RecipeIssue",
    "ImageAsset",
    "ImageFontSubstitution",
    "ObjectPosition",
    "PositionComponent",
    "InkExtent",
    "LayoutNode",
    "AxisCollection",
    "PanelTagSequence",
    "SignificanceComparison",
    "LabelConflict",
    "LabelRepelReport",
    "GridCellReport",
    "PaintBatchRef",
    "PaintBatch",
    "BoundaryRef",
    "LayoutReport",
    "FacetKey",
    "FacetMargin",
    "FacetCell",
    "ElementRef",
    "Layer",
    "AxisValues",
    "DataRoleRef",
    "DataDomainRef",
    "GroupKey",
    "GroupKeys",
    "GroupedObservations",
    "BoxSummary",
    "DensityProfiles",
    "ProfileCounts",
    "StatResult",
    "Stat",
    "StatGroup",
    "StatField",
    "StatFieldInfo",
    "RenderWithResults",
    "ScientificResultEntry",
    "HistogramResult",
    "DensityResult",
    "ProbabilityPlotResult",
    "Fit",
    "FitResult",
    "FitGroupResult",
    "FitObservationRows",
    "FitPredictionRows",
    "FitParameters",
    "FitCoefficients",
    "FitDiagnostics",
    "DataRoleInfo",
    "DataDomainInfo",
    "ComponentPathPart",
    "DataComponentInfo",
    "MemberAddress",
    "SourceMembers",
    "SourceMembersEntry",
    "SourceMember",
    "DataValue",
    "PanelData",
    "NamedNumericValues",
    "VariableValues",
    "RaincloudGeometry",
    "RenderError",
    "ColumnSelector",
    "ColumnsSelector",
    "_ColumnEntry",
    "_ColumnsEntry",
    "col",
    "cols",
    "Labels",
    "Cell",
    "TableField",
    "_CallbackHolder",
    "NumericValueContext",
    "NumericSetContext",
    "TickContext",
    "Requirements",
    "Constraints",
    "ComponentPlan",
    "ComponentPlacement",
    "ComponentFitMiss",
    "ComponentIntrinsicContext",
    "ComponentMeasureContext",
    "BadgeLayout",
    "Axis",
    "AxisOptions",
    "Ticks",
    "GridLines",
    "PlotComponent",
    "CategoryLabelSelection",
    "AxisScale",
    "AxisInterval",
    "AxisRef",
    "AxisWindow2D",
    "UnitTransform",
    "SecondaryAxis",
    "Domain2D",
    "Inverse2D",
    "Coordinates",
    "ScaleRef",
    "SizeScale",
    "WidthScale",
    "MinorTicks",
    "NumericOwner",
    "FacetCellView",
    "NumericValue",
    "NumericOperand",
    "NumericIdentity",
    "NumericDomain",
    "NumericFactors",
    "NumericFactorView",
    "NumericUnitView",
    "NumericLocaleView",
    "NumericGroupingView",
    "NumericSymbolsView",
    "NumericCurrencyView",
    "_PlotOwner",
    "_CanvasOwner",
    "Output",
    "PhysicalSize",
    "Theme",
    "TextTheme",
    "Color",
    "Measurement",
    "Unit",
    "Quantity",
    "UnitTarget",
    "UnitRegistry",
    "Converter",
    "Equivalency",
    "NumericValues",
    "CategoryValues",
    "TextValues",
    "BooleanValues",
    "IntegerValues",
    "EstimateStatusBinding",
    "BindingSelector",
    "DataSourceInfo",
    "DataSourceRef",
    "RawKeyValues",
    "Date",
    "DateValues",
    "CfTimeReference",
    "TimeValues",
    "DurationValues",
    "NdArray",
    "ArrayValueType",
    "Bounds",
    "NamedKeyValues",
    "KeyColumns",
    "Duration",
    "TimeZone",
    "Timestamp",
    "LocalTimestamp",
    "IntervalKey",
    "UnavailableKey",
    "AlphaMapping",
    "AlphaValues",
    "_AlphaEncoding",
    "OpaqueColor",
    "FontFamilyReport",
    "FontVariantReport",
    "FontSourceIssue",
    "font_families",
    "check_fonts",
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
    "Length",
    "Insets",
    "GridGap",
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
    "TextFrameTheme",
    "SignificanceGeometry",
    "CellAnnotationGeometry",
    "EstimateAnnotationGeometry",
    "ValueShelfSpacing",
    "AccentPalette",
    "CvdSpec",
    "contrast_ratio",
    "QualitativePalette",
    "ColorStop",
    "SequentialGradient",
    "DivergingGradient",
    "ColorScales",
    "Text",
    "FormulaBox",
    "LocalLatex",
    "TextRun",
    "TextRunStyle",
    "TextTarget",
    "TextMetrics",
    "TextLineMetrics",
    "PathFraction",
    "PathTextMetrics",
    "PathTextUnit",
    "TextPanel",
    "Legend",
    "LegendRef",
    "LegendAnchor",
    "LegendEdit",
    "LegendSymbol",
    "LegendEntry",
    "LegendGroup",
    "LegendContent",
    "PlotTextAnnotation",
    "PointLabels",
    "HeatmapNullRowAnnotation",
    "WaterfallLabels",
    "TextFrame",
    "LabelRepel",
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
    "TimeFormat",
    "TimeTickContext",
    "TimeTicks",
    "TickPositions",
    "NumericLabels",
    "Bandwidth",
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
    "SignificanceLayout",
    "SignificanceTarget",
    "SignificanceAnnotation",
    "SignificanceBinding",
    "SignificanceTargetInput",
    "SignificanceMarkInput",
    "SignificanceFacetInput",
    "FacetBinding",
    "TextCoordinate",
    "TextPosition",
]

_Path = str | bytes | PathLike[str] | PathLike[bytes]
_Text = str | Text
_Alignment = Literal["start", "center", "end"]
_CellSide = CellSide | Literal["top", "right", "bottom", "left"]
_Weight = Literal["normal", "semibold", "bold"]
_Direction = Literal["auto", "left_to_right", "right_to_left"]
_FitPriority = Literal["content_first", "preferred_size_first"]
_RotationMode = Literal["rotate_about_anchor", "align_after_rotation"]
_Wrapping = Literal["legal", "no_soft_wrap"]
_Overlap = Literal["require_non_overlap", "allow"]
_LinePattern = Literal["solid", "short_dash", "medium_dash", "dashed"]
_PointShape = Literal[
    "circle",
    "square",
    "diamond",
    "triangle_up",
    "triangle_down",
    "plus",
    "cross",
    "asterisk",
    "hollow_circle",
    "hollow_square",
    "hollow_triangle_up",
    "hollow_diamond",
]
_KeySize = Literal["native", "intrinsic"] | tuple[float, float]
_PaletteCapacity = Literal["fixed", "extendable"]
_FitGrouping = Literal["independent", "uniform"]
_Elision = Literal["start", "middle", "end", "left", "right"]
_Failure = Literal["error", "hide", "clip", "visible"]
_Endpoints = Literal["none", "first", "last", "both"]
_SignificancePlacement = Literal["inside", "outside"]
_SignificanceOrder = Literal["anchor", "span_ascending"]
_RepelDirection = Literal["both", "x", "y"]
_RepelFailure = Literal["error", "hide"]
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

class DataError(ValueError):
    @property
    def diagnostic(self) -> Diagnostic | None: ...

class RenderError(RuntimeError):
    @property
    def diagnostic(self) -> Diagnostic | None: ...

@final
class Diagnostic:
    def __new__(cls, _unavailable: NoReturn, /) -> Diagnostic: ...
    @property
    def kind(self) -> DiagnosticKind: ...
    @property
    def context(self) -> ErrorContext: ...
    @property
    def message(self) -> str: ...
    @property
    def details(self) -> DiagnosticDetails: ...

@final
class ErrorContext:
    def __new__(cls, _unavailable: NoReturn, /) -> ErrorContext: ...
    @property
    def frame(self) -> int | None: ...
    @property
    def operation(self) -> OperationPhase | None: ...
    @property
    def panel(self) -> PanelPath | None: ...
    @property
    def layer(self) -> LayerSlot | int | None: ...
    @property
    def element(self) -> ElementRef | None: ...
    @property
    def role(self) -> DataRole | None: ...
    @property
    def member(self) -> MemberAddress | None: ...
    @property
    def binding(self) -> RawKey | None: ...
    @property
    def path(self) -> _Path | None: ...
    @property
    def span(self) -> TextSpan | None: ...

@final
class TextSpan:
    def __new__(cls, _unavailable: NoReturn, /) -> TextSpan: ...
    @property
    def start(self) -> int: ...
    @property
    def end(self) -> int: ...
    @property
    def line(self) -> int: ...
    @property
    def column(self) -> int: ...

@final
class Parse:
    def __new__(cls, _unavailable: NoReturn, /) -> Parse: ...
    @property
    def syntax(self) -> str: ...
    @property
    def span(self) -> TextSpan: ...

@final
class UnknownKey:
    def __new__(cls, _unavailable: NoReturn, /) -> UnknownKey: ...
    @property
    def key(self) -> RawKey | None: ...

@final
class IndexOutOfBounds:
    def __new__(cls, _unavailable: NoReturn, /) -> IndexOutOfBounds: ...
    @property
    def index(self) -> tuple[int, ...]: ...
    @property
    def shape(self) -> tuple[int, ...] | None: ...

@final
class WrongType:
    def __new__(cls, _unavailable: NoReturn, /) -> WrongType: ...
    @property
    def expected(self) -> DataValueType: ...
    @property
    def actual(self) -> DataValueType: ...

@final
class Ambiguous:
    def __new__(cls, _unavailable: NoReturn, /) -> Ambiguous: ...
    @property
    def candidates(self) -> tuple[DiagnosticReference, ...]: ...

@final
class InvalidValue:
    def __new__(cls, _unavailable: NoReturn, /) -> InvalidValue: ...
    @property
    def value(self) -> RawKey | None: ...
    @property
    def constraint(self) -> str: ...

@final
class ShapeMismatch:
    def __new__(cls, _unavailable: NoReturn, /) -> ShapeMismatch: ...
    @property
    def expected(self) -> tuple[int, ...]: ...
    @property
    def actual(self) -> tuple[int, ...]: ...

@final
class StaleReference:
    def __new__(cls, _unavailable: NoReturn, /) -> StaleReference: ...
    @property
    def reference(self) -> DiagnosticReference: ...
    @property
    def current(self) -> DiagnosticReference | None: ...

@final
class ReentrantOperation:
    def __new__(cls, _unavailable: NoReturn, /) -> ReentrantOperation: ...
    @property
    def active(self) -> OperationPhase: ...
    @property
    def attempted(self) -> OperationPhase: ...

@final
class NonConvergence:
    def __new__(cls, _unavailable: NoReturn, /) -> NonConvergence: ...
    @property
    def algorithm(self) -> str: ...
    @property
    def iterations(self) -> int: ...
    @property
    def reason(self) -> NonConvergenceReason: ...

@final
class BudgetExceeded:
    def __new__(cls, _unavailable: NoReturn, /) -> BudgetExceeded: ...
    @property
    def resource(self) -> BudgetResource: ...
    @property
    def required(self) -> int: ...
    @property
    def limit(self) -> int: ...

@final
class LayoutConflict:
    def __new__(cls, _unavailable: NoReturn, /) -> LayoutConflict: ...
    @property
    def kind(self) -> FitKind: ...
    @property
    def address(self) -> tuple[AddressSegment, ...]: ...
    @property
    def ordinal(self) -> int: ...

@final
class AddressSegment:
    def __new__(cls, _unavailable: NoReturn, /) -> AddressSegment: ...
    @property
    def role(self) -> AddressRole: ...
    @property
    def slot_index(self) -> int: ...

@final
class Unrepresentable:
    def __new__(cls, _unavailable: NoReturn, /) -> Unrepresentable: ...
    @property
    def face_sha256(self) -> bytes: ...
    @property
    def face_index(self) -> int: ...
    @property
    def glyph_id(self) -> int: ...
    @property
    def paint(self) -> GlyphPaint: ...

@final
class MissingResource:
    def __new__(cls, _unavailable: NoReturn, /) -> MissingResource: ...
    @property
    def kind(self) -> ResourceKind: ...
    @property
    def pair_ordinal(self) -> int: ...
    @property
    def scalar(self) -> int | None: ...
    @property
    def requested(self) -> tuple[str, ...] | None: ...

@final
class MemberReference:
    def __new__(cls, _unavailable: NoReturn, /) -> MemberReference: ...
    @property
    def domain(self) -> DataDomainRef | None: ...
    @property
    def address(self) -> MemberAddress: ...

@final
class Unchanged:
    def __new__(cls, _unavailable: NoReturn, /) -> Unchanged: ...

@final
class StreamPrefix:
    def __new__(cls, _unavailable: NoReturn, /) -> StreamPrefix: ...
    @property
    def confirmed_bytes(self) -> int: ...
    @property
    def may_have_more(self) -> bool: ...

@final
class PixelTargetIndeterminate:
    def __new__(cls, _unavailable: NoReturn, /) -> PixelTargetIndeterminate: ...

@final
class SequencePartial:
    def __new__(cls, _unavailable: NoReturn, /) -> SequencePartial: ...
    @property
    def installed(self) -> tuple[Path, ...]: ...
    @property
    def failed_index(self) -> int: ...
    @property
    def failed_path(self) -> Path: ...

@final
class DevicePartial:
    def __new__(cls, _unavailable: NoReturn, /) -> DevicePartial: ...
    @property
    def completed_pages(self) -> int: ...
    @property
    def active_page(self) -> int | None: ...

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
class Measurement:
    def __new__(cls, _unavailable: NoReturn, /) -> Measurement: ...
    @property
    def unit(self) -> str: ...
    @property
    def nominal(self) -> str: ...
    @property
    def standard_uncertainty(self) -> str: ...
    @property
    def exponent(self) -> tuple[int, int]: ...

@final
class Unit:
    def __new__(cls, expression: str, *, syntax: Literal["scientific", "ucum"] = ...) -> Unit: ...
    @property
    def expression(self) -> str: ...
    @property
    def syntax(self) -> Literal["scientific", "ucum"]: ...
    @property
    def canonical_expression(self) -> str: ...
    @property
    def definition_identity(self) -> str: ...
    def to_arrow_metadata(self) -> str: ...
    @staticmethod
    def from_arrow_metadata(value: str) -> Unit: ...
    @property
    def dimension(self) -> dict[str, tuple[int, int]]: ...
    @property
    def family(self) -> str | None: ...
    @property
    def symbolic_factors(self) -> dict[str, tuple[int, int]]: ...
    @property
    def contexts(self) -> dict[str, str]: ...
    @property
    def measurements(self) -> dict[str, Measurement]: ...
    @staticmethod
    def log_ratio(expression: str, kind: LogKind) -> Unit: ...
    @staticmethod
    def log_level(expression: str, reference: Quantity, kind: LogKind) -> Unit: ...
    @property
    def log_kind(self) -> LogKind | None: ...
    @property
    def reference(self) -> Quantity | None: ...
    @property
    def kind(self) -> QuantityKind: ...
    def with_kind(self, kind: QuantityKind) -> Unit: ...
    def format(self, format: Literal["unicode", "ascii", "ucum", "latex"]) -> str: ...
    def is_compatible(self, other: Unit | str) -> bool: ...
    def same_representation(self, other: Unit | str) -> bool: ...
    def delta(self) -> Unit: ...
    def mul(self, other: Unit | str) -> Unit: ...
    def div(self, other: Unit | str) -> Unit: ...
    def pow(self, power: int | tuple[int, int]) -> Unit: ...
    def converter_to(self, target: Unit | str, *, equivalency: Equivalency | None = ...) -> Converter: ...

@final
class Quantity:
    def to_duration(self) -> Duration: ...
    def __new__(cls, value: float, unit: Unit | str) -> Quantity: ...
    @property
    def value(self) -> float: ...
    @property
    def unit(self) -> Unit: ...
    def to(self, target: Unit | str, *, equivalency: Equivalency | None = ...) -> Quantity: ...

@final
class UnitRegistry:
    def __new__(cls, _unavailable: NoReturn, /) -> UnitRegistry: ...
    @staticmethod
    def standard() -> UnitRegistry: ...
    def parse(self, expression: str, *, syntax: Literal["scientific", "ucum"] = ...) -> Unit: ...
    def define(self, name: str, quantity: Quantity, *, aliases: Sequence[str] | None = ..., prefixes: bool = ...) -> UnitRegistry: ...

@final
class UnitTarget:
    def __new__(cls, _unavailable: NoReturn, /) -> UnitTarget: ...
    @staticmethod
    def fixed(unit: Unit | str) -> UnitTarget: ...
    @staticmethod
    def automatic(*, domain: Literal["training", "visible"] = ...) -> UnitTarget: ...
    @property
    def domain(self) -> Literal["training", "visible"] | None: ...
    @property
    def fixed_unit(self) -> Unit | None: ...
    def resolve(self, source: Unit | str, domain: tuple[float, float]) -> Unit: ...

@final
class Equivalency:
    def __new__(cls, _unavailable: NoReturn, /) -> Equivalency: ...
    @staticmethod
    def spectral() -> Equivalency: ...
    @staticmethod
    def frequency_angular_frequency() -> Equivalency: ...
    @staticmethod
    def period_frequency() -> Equivalency: ...
    @staticmethod
    def mass_energy() -> Equivalency: ...

@final
class Converter:
    def __new__(cls, _unavailable: NoReturn, /) -> Converter: ...
    @property
    def source(self) -> Unit: ...
    @property
    def target(self) -> Unit: ...
    @property
    def is_affine(self) -> bool: ...
    @property
    def is_decreasing(self) -> bool: ...
    def inverse(self) -> Converter: ...
    def convert(self, value: float) -> float: ...
    def derivative(self, at: float) -> float: ...
    def propagate_uncertainty(self, at: float, uncertainty: float) -> float: ...
    def convert_density(self, at: float, density: float) -> float: ...
    def convert_bin_density(self, interval: tuple[float, float], density: float) -> float: ...
    def convert_interval(self, interval: tuple[float, float]) -> tuple[float, float]: ...

@final
class NumericValues:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericValues: ...
    @staticmethod
    def measured(values: _DirectNumericColumn, unit: Unit | str, *, name: str = "") -> NumericValues: ...
    def converted(self, target: Unit | str, *, equivalency: Equivalency | None = ...) -> NumericValues: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def unit_declaration(self) -> str | None: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> float | None: ...
    def __iter__(self) -> Iterator[float | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class TextValues:
    """Nullable native text column, reusable for a recipe's text_values binding."""
    def __new__(cls, _unavailable: NoReturn, /) -> TextValues: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> Text | None: ...
    def __iter__(self) -> Iterator[Text | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class CategoryValues:
    def __new__(cls, name: str, values: _NativeCategoryColumn) -> CategoryValues: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> str | None: ...
    def __iter__(self) -> Iterator[str | None]: ...
    def is_valid(self, index: int) -> bool: ...
    @property
    def levels(self) -> tuple[str, ...]: ...
    def key_values(self) -> CategoryValues | RawKeyValues: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class BooleanValues:
    def __new__(cls, _unavailable: NoReturn, /) -> BooleanValues: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> bool | None: ...
    def __iter__(self) -> Iterator[bool | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class IntegerValues:
    def __new__(cls, _unavailable: NoReturn, /) -> IntegerValues: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> int | None: ...
    def __iter__(self) -> Iterator[int | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class RawKeyValues:
    @overload
    def __new__(
        cls, name: str, values: list[_RawKey | None] | tuple[_RawKey | None, ...],
    ) -> RawKeyValues: ...
    @overload
    def __new__(cls, name: str, values: list[_KeyCell]) -> RawKeyValues: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> _RawKey | None: ...
    def __iter__(self) -> Iterator[_RawKey | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def source_slot(self, index: int, /) -> int | None: ...
    def row_slot(self, index: int, /) -> int | None: ...
    @property
    def levels(self) -> tuple[_RawKey, ...]: ...

@final
class Duration:
    def __new__(cls, nanoseconds: int) -> Duration: ...
    @staticmethod
    def from_units(count: int, unit: DurationUnit) -> Duration: ...
    @staticmethod
    def from_unit(value: int, unit: Unit | str) -> Duration: ...
    @staticmethod
    def from_ratio(numerator: int, denominator: int, unit: Unit | str) -> Duration: ...
    def whole_units(self, unit: Unit | str) -> int: ...
    def to_quantity(self, unit: Unit | str) -> Quantity: ...
    @property
    def nanoseconds(self) -> int: ...

@final
class TimeZone:
    def __new__(cls, _unavailable: NoReturn, /) -> TimeZone: ...
    @staticmethod
    def utc() -> TimeZone: ...
    @staticmethod
    def iana(name: str) -> TimeZone: ...
    @staticmethod
    def fixed_offset(seconds: int) -> TimeZone: ...
    def get_iana(self) -> str | None: ...
    def get_fixed_offset(self) -> int | None: ...

@final
class Timestamp:
    def __new__(
        cls,
        seconds: int,
        nanos: int = 0,
        *,
        zone: TimeZone | None = None,
        offset_seconds: int | None = None,
        fold: int | None = None,
    ) -> Timestamp: ...
    @staticmethod
    def from_unix(seconds: int, nanos: int = 0) -> Timestamp: ...
    @staticmethod
    def from_unix_ns(total_nanos: int) -> Timestamp: ...
    def with_zone(self, zone: TimeZone | None) -> Timestamp: ...
    @property
    def seconds(self) -> int: ...
    @property
    def nanos(self) -> int: ...
    @property
    def unix_ns(self) -> int: ...
    @property
    def zone(self) -> TimeZone | None: ...
    @property
    def offset_seconds(self) -> int | None: ...
    @property
    def fold(self) -> int | None: ...

@final
class Date:
    def __new__(cls, year: int, month: int, day: int) -> Date: ...
    @staticmethod
    def fromisoformat(text: str) -> Date: ...
    @property
    def year(self) -> int: ...
    @property
    def month(self) -> int: ...
    @property
    def day(self) -> int: ...
    def isoformat(self) -> str: ...
    def __hash__(self) -> int: ...

_CalendarDate: TypeAlias = _date | Date

@final
class LocalTimestamp:
    def __new__(
        cls,
        date: _CalendarDate,
        hour: int = 0,
        minute: int = 0,
        second: int = 0,
        nanos: int = 0,
    ) -> LocalTimestamp: ...
    @property
    def date(self) -> _CalendarDate: ...
    @property
    def hour(self) -> int: ...
    @property
    def minute(self) -> int: ...
    @property
    def second(self) -> int: ...
    @property
    def nanos(self) -> int: ...

_IntervalClosed: TypeAlias = Literal["left", "right", "both", "neither"]

@final
class IntervalKey:
    def __new__(cls, _unavailable: NoReturn, /) -> IntervalKey: ...
    @property
    def left(self) -> _RawKey: ...
    @property
    def right(self) -> _RawKey: ...
    @property
    def closed(self) -> _IntervalClosed: ...

@final
class UnavailableKey:
    def __new__(cls, _unavailable: NoReturn, /) -> UnavailableKey: ...
    @property
    def reason(self) -> str: ...

_RawKey: TypeAlias = str | int | bool | float | tuple["_RawKey", ...] | _CalendarDate | Timestamp | LocalTimestamp | Duration | IntervalKey | UnavailableKey
_CellInput: TypeAlias = (
    bool | int | float | str | Decimal | _CalendarDate | _time | datetime | timedelta
    | Timestamp | LocalTimestamp | Duration | None
)
_CellValue: TypeAlias = _CellInput | _RawKey
_KeyCell = TypeVar("_KeyCell", bound=_RawKey | None)
_KeyValues: TypeAlias = CategoryValues | RawKeyValues

@final
class DateValues:
    def __new__(cls, name: str, values: Iterable[_CalendarDate | None]) -> DateValues: ...
    @staticmethod
    def ymd(name: str, values: Iterable[tuple[int, int, int] | None]) -> DateValues: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> _CalendarDate | None: ...
    def __iter__(self) -> Iterator[_CalendarDate | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class CfTimeReference:
    def __new__(cls, units: str, *, calendar: str | None = ..., time_scale: str | None = ...) -> CfTimeReference: ...
    @property
    def units(self) -> str: ...
    @property
    def calendar(self) -> str: ...
    @property
    def time_scale(self) -> str: ...
    @property
    def unit(self) -> Unit: ...
    @property
    def epoch(self) -> Timestamp: ...
    def decode_integer(self, value: int) -> Timestamp: ...
    def decode(self, value: int | float) -> Timestamp: ...
    def decode_ratio(self, numerator: int, denominator: int) -> Timestamp: ...
    def encode_integer(self, value: Timestamp) -> int: ...
    def encode(self, value: Timestamp) -> float: ...

@final
class TimeValues:
    def __new__(cls, name: str, values: Iterable[Timestamp | datetime | None]) -> TimeValues: ...
    @overload
    @staticmethod
    def from_cf(name: str, offsets: Iterable[int | float | None], units: str, *, calendar: str | None = ..., time_scale: str | None = ...) -> TimeValues: ...
    @overload
    @staticmethod
    def from_cf(name: str, offsets: Iterable[int | float | None], units: CfTimeReference, *, calendar: None = ..., time_scale: None = ...) -> TimeValues: ...
    @property
    def cf_reference(self) -> CfTimeReference | None: ...
    @staticmethod
    def unix(
        name: str,
        seconds: Iterable[int | tuple[int, int] | None],
        nanos: Iterable[int | None] | None = None,
    ) -> TimeValues: ...
    @staticmethod
    def unix_ns(name: str, values: Iterable[int | None]) -> TimeValues: ...
    @staticmethod
    def local(
        name: str,
        times: Iterable[LocalTimestamp | datetime | None],
        zone: TimeZone,
    ) -> TimeValues: ...
    @staticmethod
    def local_with_folds(
        name: str,
        times: Iterable[LocalTimestamp | datetime | None],
        zone: TimeZone,
        folds: Iterable[int | None],
    ) -> TimeValues: ...
    @property
    def default_display_zone(self) -> TimeZone: ...
    @property
    def name(self) -> str: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> Timestamp | None: ...
    def __iter__(self) -> Iterator[Timestamp | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class DurationValues:
    def __new__(cls, name: str, values: Iterable[int | Duration | timedelta | None], *, unit: DurationUnit) -> DurationValues: ...
    @property
    def name(self) -> str: ...
    @property
    def unit(self) -> DurationUnit: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> Duration | None: ...
    def __iter__(self) -> Iterator[Duration | None]: ...
    def is_valid(self, index: int) -> bool: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...

@final
class ArrayValueType:
    def __new__(cls, _unavailable: NoReturn, /) -> ArrayValueType: ...
    @property
    def element(self) -> ArrayElementType: ...
    @property
    def rank(self) -> int: ...

_ArrayT = TypeVar("_ArrayT", covariant=True)

@final
class NdArray(Generic[_ArrayT]):
    def __new__(cls, shape: Sequence[int], values: Iterable[_ArrayT | None], *, element: ArrayElementType) -> NdArray[_ArrayT]: ...
    @property
    def shape(self) -> tuple[int, ...]: ...
    @property
    def array_type(self) -> ArrayValueType: ...
    def __getitem__(self, index: tuple[int, ...], /) -> _ArrayT | None: ...
    def __iter__(self) -> Iterator[_ArrayT | None]: ...
    def is_valid(self, index: tuple[int, ...]) -> bool: ...

@final
class DataSourceRef:
    def __new__(cls, _unavailable: NoReturn, /) -> DataSourceRef: ...
    def same_source(self, other: DataSourceRef, /) -> bool: ...

@final
class BindingSelector:
    def __new__(cls, _unavailable: NoReturn, /) -> BindingSelector: ...
    @property
    def kind(self) -> BindingSelectorKind: ...
    @property
    def key(self) -> RawKey | None: ...
    @property
    def keys(self) -> tuple[RawKey, ...] | None: ...
    @property
    def index(self) -> int | None: ...
    @property
    def indices(self) -> tuple[int, ...] | None: ...
    @property
    def slice(self) -> slice | None: ...

@final
class DataSourceInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> DataSourceInfo: ...
    @property
    def reference(self) -> DataSourceRef: ...
    @property
    def binding_name(self) -> str | None: ...
    @property
    def selector(self) -> BindingSelector | None: ...
    @property
    def selected_keys(self) -> tuple[RawKey, ...] | None: ...
    @property
    def logical_keys(self) -> tuple[RawKey, ...] | None: ...
    @property
    def selected_indices(self) -> tuple[int, ...] | None: ...
    @property
    def source_shape(self) -> tuple[int, ...]: ...
    @property
    def selected_shape(self) -> tuple[int, ...]: ...
    @property
    def generation(self) -> BindingGeneration | None: ...

@final
class EstimateStatusBinding:
    def __new__(cls, _unavailable: NoReturn, /) -> EstimateStatusBinding: ...
    @property
    def statuses(self) -> tuple[EstimateStatus, ...]: ...
    @property
    def source(self) -> DataSourceInfo: ...
    def row_slot(self, index: int, /) -> int | None: ...
    def source_slot(self, index: int, /) -> int | None: ...
    def get_boolean(self) -> BooleanValues | None: ...
    def get_categorical(self) -> tuple[CategoryValues, tuple[tuple[str, EstimateStatus], ...]] | None: ...

@final
class SignificanceLayout:
    def __new__(
        cls, *, placement: _SignificancePlacement = "inside",
        order: _SignificanceOrder = "anchor", hide_ns: bool = False,
        step_px: float | None = None, tick_height_px: float | None = None,
    ) -> SignificanceLayout: ...
    def get_placement(self) -> _SignificancePlacement: ...
    def get_order(self) -> _SignificanceOrder: ...
    def get_hide_ns(self) -> bool: ...
    def get_step_px(self) -> float | None: ...
    def get_tick_height_px(self) -> float | None: ...
    def copy_with(
        self, *, placement: _SignificancePlacement = ...,
        order: _SignificanceOrder = ..., hide_ns: bool = ...,
        step_px: float | None = ..., tick_height_px: float | None = ...,
    ) -> SignificanceLayout: ...

@final
class SignificanceTarget:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceTarget: ...
    @staticmethod
    def category(key: RawKey) -> SignificanceTarget: ...
    @staticmethod
    def category_series(category: RawKey, series: RawKey) -> SignificanceTarget: ...
    def get_category(self) -> RawKey: ...
    def get_series(self) -> RawKey | None: ...

@final
class SignificanceAnnotation:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceAnnotation: ...
    @property
    def mark(self) -> SignificanceMark: ...
    def at_target(self) -> SignificanceTarget | None: ...
    def endpoints(self) -> tuple[SignificanceTarget, SignificanceTarget] | None: ...
    @property
    def facet_cell(self) -> FacetCell | None: ...
    @property
    def binding(self) -> SignificanceBinding | None: ...
    @property
    def binding_row(self) -> int | None: ...
    def get_significance_split(self) -> FacetBinding | None: ...

@final
class SignificanceBinding:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceBinding: ...
    def get_attached(self) -> SignificanceTargetInput | None: ...
    def get_pairwise(self) -> tuple[SignificanceTargetInput, SignificanceTargetInput] | None: ...
    @property
    def marks(self) -> SignificanceMarkInput: ...
    @property
    def facets(self) -> SignificanceFacetInput: ...

@final
class SignificanceTargetInput:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceTargetInput: ...
    def get_column(self) -> CategoryValues | RawKeyValues | None: ...
    def get_category_series(self) -> tuple[CategoryValues | RawKeyValues, CategoryValues | RawKeyValues] | None: ...
    def get_fixed(self) -> SignificanceTarget | None: ...
    def get_values(self) -> tuple[SignificanceTarget, ...] | None: ...
    @property
    def sources(self) -> tuple[DataSourceInfo, ...]: ...

@final
class SignificanceMarkInput:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceMarkInput: ...
    def get_p_values(self) -> NumericValues | None: ...
    def get_categories(self) -> tuple[CategoryValues, tuple[tuple[str, SignificanceMark], ...]] | None: ...
    def get_fixed(self) -> SignificanceMark | None: ...
    def get_values(self) -> tuple[SignificanceMark, ...] | None: ...
    @property
    def sources(self) -> tuple[DataSourceInfo, ...]: ...

@final
class SignificanceFacetInput:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceFacetInput: ...
    def get_fixed(self) -> FacetCell | None: ...
    def get_values(self) -> tuple[FacetCell, ...] | None: ...
    def get_split(self) -> FacetBinding | None: ...

@final
class FacetBinding:
    def __new__(cls, _unavailable: NoReturn, /) -> FacetBinding: ...
    def get_wrap(self) -> CategoryValues | RawKeyValues | None: ...
    def get_grid(self) -> tuple[CategoryValues | RawKeyValues, CategoryValues | RawKeyValues] | None: ...
    @property
    def sources(self) -> tuple[DataSourceInfo, ...]: ...

@final
class FacetKey:
    def __new__(cls, _unavailable: NoReturn, /) -> FacetKey: ...
    @staticmethod
    def raw(key: RawKey) -> FacetKey: ...
    @staticmethod
    def nested(*levels: FacetKey | RawKey) -> FacetKey: ...
    @property
    def kind(self) -> Literal["raw", "total", "nested"]: ...
    def get_raw(self) -> RawKey | None: ...
    def get_nested(self) -> tuple[FacetKey, ...] | None: ...
    def is_total(self) -> bool: ...

@final
class FacetMargin:
    def __new__(cls, _unavailable: NoReturn, /) -> FacetMargin: ...
    @staticmethod
    def total() -> FacetKey: ...

@final
class FacetLayout:
    def __new__(cls, _unavailable: NoReturn, /) -> FacetLayout: ...
    @staticmethod
    def row() -> FacetLayout: ...
    @staticmethod
    def column() -> FacetLayout: ...
    @staticmethod
    def grid() -> FacetLayout: ...
    @staticmethod
    def wrap(columns: SupportsIndex) -> FacetLayout: ...

_FacetLevel: TypeAlias = RawKey | FacetKey

@final
class FacetCell:
    def __new__(cls, _unavailable: NoReturn, /) -> FacetCell: ...
    @staticmethod
    def single(level: _FacetLevel) -> FacetCell: ...
    @staticmethod
    def grid(row: _FacetLevel, column: _FacetLevel) -> FacetCell: ...
    @property
    def single_level(self) -> FacetKey | None: ...
    @property
    def grid_levels(self) -> tuple[FacetKey, FacetKey] | None: ...

_FacetAddress: TypeAlias = _FacetLevel | FacetCell | tuple[_FacetLevel] | tuple[_FacetLevel, _FacetLevel]

@final
class PanelPath:
    def __new__(cls, _unavailable: NoReturn, /) -> PanelPath: ...
    @staticmethod
    def root() -> PanelPath: ...
    def is_root(self) -> bool: ...
    @overload
    def panel(self, row: int, column: int) -> PanelPath: ...
    @overload
    def panel(self, row: str) -> PanelPath: ...
    @overload
    def facet(self, level: _FacetLevel | FacetCell | tuple[_FacetLevel] | tuple[_FacetLevel, _FacetLevel]) -> PanelPath: ...
    @overload
    def facet(self, row: _FacetLevel, column: _FacetLevel) -> PanelPath: ...
    def matrix(self, x: RawKey, y: RawKey) -> PanelPath: ...
    def marginal(self, region: MarginalRegion) -> PanelPath: ...
    def inset(self, index: SupportsIndex) -> PanelPath: ...

@final
class PanelSelection:
    def __new__(cls, _unavailable: NoReturn, /) -> PanelSelection: ...

@final
class PanelSlot:
    def __new__(cls, _unavailable: NoReturn, /) -> PanelSlot: ...
    @property
    def name(self) -> str | None: ...
    @property
    def row(self) -> int: ...
    @property
    def column(self) -> int: ...
    @property
    def row_span(self) -> int: ...
    @property
    def column_span(self) -> int: ...
    @property
    def is_filled(self) -> bool: ...
    @property
    def reservation(self) -> tuple[float, float] | None: ...

@final
class LayoutRect:
    def __new__(cls, _unavailable: NoReturn, /) -> LayoutRect: ...
    @staticmethod
    def fraction(left: float, top: float, width: float, height: float) -> LayoutRect: ...
    @staticmethod
    def pixels(left: float, top: float, width: float, height: float) -> LayoutRect: ...
    @property
    def left(self) -> float: ...
    @property
    def top(self) -> float: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def is_fraction(self) -> bool: ...
    @property
    def is_pixels(self) -> bool: ...
    def __eq__(self, other: object) -> bool: ...

@final
class FreePanel:
    def __new__(cls, _unavailable: NoReturn, /) -> FreePanel: ...
    @property
    def path(self) -> PanelPath: ...
    @property
    def name(self) -> str | None: ...
    @property
    def rect(self) -> LayoutRect | None: ...
    def __eq__(self, other: object) -> bool: ...

@final
class Rect:
    def __new__(cls, left: float, top: float, width: float, height: float) -> Rect: ...
    @property
    def left(self) -> float: ...
    @property
    def top(self) -> float: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...

@final
class RectRef:
    def __new__(cls, _unavailable: NoReturn, /) -> RectRef: ...
    @staticmethod
    def viewport() -> RectRef: ...
    @staticmethod
    def slot(
        row: int,
        column: int,
        *,
        owner: PanelPath | tuple[int, int] | str | None = None,
    ) -> RectRef: ...
    @staticmethod
    def panel(path: PanelPath | tuple[int, int] | str) -> RectRef: ...
    @staticmethod
    def plot_area(path: PanelPath | tuple[int, int] | str) -> RectRef: ...
    def x(self, fraction: float) -> RectAxisPosition: ...
    def y(self, fraction: float) -> RectAxisPosition: ...

@final
class Anchor:
    """Placement anchor point on a layout box.

    Methods accepting an anchor also accept any of the 13 ``AnchorName`` strings:
    ``"top_left"``, ``"top"``, ``"top_center"``, ``"top_right"``, ``"left"``,
    ``"center_left"``, ``"center"``, ``"right"``, ``"center_right"``,
    ``"bottom_left"``, ``"bottom"``, ``"bottom_center"``, ``"bottom_right"``.
    """
    def __new__(cls, _unavailable: NoReturn, /) -> Anchor: ...
    @staticmethod
    def local(x: float, y: float) -> Anchor: ...

_AnchorInput: TypeAlias = Anchor | AnchorName

@final
class RectAxisPosition:
    def __new__(cls, _unavailable: NoReturn, /) -> RectAxisPosition: ...

_ProjectedCoordinate: TypeAlias = (
    DataCoordinate | Quantity | float | str | _CalendarDate | datetime | Timestamp | Duration | timedelta
)

@final
class PlacePoint:
    def __new__(cls, _unavailable: NoReturn, /) -> PlacePoint: ...
    @staticmethod
    def xy(x: float, y: float) -> PlacePoint: ...
    @staticmethod
    def on(reference: RectRef, anchor: _AnchorInput, dx: float = 0., dy: float = 0.) -> PlacePoint:
        """Place a point on ``reference`` at ``anchor`` (``Anchor`` or ``AnchorName`` literal)."""
        ...
    @staticmethod
    def axes(x: RectAxisPosition | float, y: RectAxisPosition | float) -> PlacePoint: ...
    @staticmethod
    def project(
        point: DataPosition | TextPosition | tuple[_ProjectedCoordinate, _ProjectedCoordinate],
        *,
        panel: PanelPath | None = None,
        x_axis: Literal["x", "y"] | AxisRef | None = None,
        y_axis: Literal["x", "y"] | AxisRef | None = None,
    ) -> PlacePoint: ...
    @property
    def x_axis(self) -> AxisRef | None: ...
    @property
    def y_axis(self) -> AxisRef | None: ...
    @property
    def projected_target(self) -> tuple[TextPosition | DataPosition, PanelPath | None] | None: ...
    @property
    def projected_units(self) -> tuple[Unit | None, Unit | None]: ...
    def get_offset(self) -> tuple[float, float]: ...
    def offset(self, dx: float, dy: float) -> PlacePoint: ...

@final
class BoxTarget:
    def __new__(cls, target: Rect | RectRef | BoxTarget | tuple[float, float, float, float]) -> BoxTarget: ...
    @staticmethod
    def corners(first: PlacePoint | tuple[float, float], second: PlacePoint | tuple[float, float]) -> BoxTarget: ...
    def inset(self, insets: Insets) -> BoxTarget: ...
@final
class InkExtent:
    def __new__(cls, _unavailable: NoReturn, /) -> InkExtent: ...
    @property
    def kind(self) -> Literal["empty", "bounds", "unknown"]: ...
    @property
    def bounds(self) -> Rect | None: ...

@final
class Requirements:
    def __new__(
        cls,
        hard: tuple[float, float],
        preferred: tuple[float, float],
        width_dependent: bool = False,
    ) -> Requirements: ...
    @property
    def hard(self) -> tuple[float, float]: ...
    @property
    def preferred(self) -> tuple[float, float]: ...
    @property
    def width_dependent(self) -> bool: ...

@final
class Constraints:
    def __new__(
        cls,
        min_width: float = 0.0,
        max_width: float | None = None,
        min_height: float = 0.0,
        max_height: float | None = None,
    ) -> Constraints: ...
    @property
    def min_width(self) -> float: ...
    @property
    def max_width(self) -> float | None: ...
    @property
    def min_height(self) -> float: ...
    @property
    def max_height(self) -> float | None: ...

@final
class ComponentPlan:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentPlan: ...
    @property
    def size(self) -> tuple[float, float]: ...
    @property
    def baseline(self) -> float | None: ...
    @property
    def ink(self) -> InkExtent: ...
    @property
    def clips(self) -> tuple[Rect, ...]: ...

@final
class ComponentPlacement:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentPlacement: ...

@final
class ComponentFitMiss:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentFitMiss: ...
    @property
    def kind(self) -> FitKind: ...
    @property
    def address(self) -> tuple[AddressSegment, ...]: ...
    @property
    def message(self) -> str: ...

@final
class ComponentIntrinsicContext:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentIntrinsicContext: ...
    def __len__(self) -> int: ...
    def child(self, index: int) -> Requirements: ...

@final
class ComponentMeasureContext:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentMeasureContext: ...
    def __len__(self) -> int: ...
    def child(self, index: int) -> Requirements: ...
    def measure_child(self, index: int, constraints: Constraints) -> ComponentPlan | ComponentFitMiss: ...
    def place(self, index: int, position: tuple[float, float]) -> ComponentPlacement: ...
    def miss(self, kind: FitKind, message: str) -> ComponentFitMiss: ...
    def miss_child(self, index: int, kind: FitKind, message: str) -> ComponentFitMiss: ...
    def check_size(self, size: tuple[float, float]) -> ComponentFitMiss | None: ...
    def finish(
        self,
        size: tuple[float, float],
        placements: Iterable[ComponentPlacement],
    ) -> ComponentPlan | ComponentFitMiss: ...

@final
class BadgeLayout:
    def __new__(cls) -> BadgeLayout: ...
    def intrinsic(self, ctx: ComponentIntrinsicContext, /) -> Requirements: ...
    def measure(
        self,
        ctx: ComponentMeasureContext,
        constraints: Constraints,
        /,
    ) -> ComponentPlan | ComponentFitMiss: ...

@final
class PanelTagSequence:
    def __new__(cls, _unavailable: NoReturn, /) -> PanelTagSequence: ...
    @staticmethod
    def lower_alpha(prefix: str = "", suffix: str = "", start: int = 1, direction: ReadingDirection | Literal["left_to_right", "right_to_left"] = ..., nested: TagNesting | Literal["flatten", "restart"] = ...) -> PanelTagSequence: ...
    @staticmethod
    def upper_alpha(prefix: str = "", suffix: str = "", start: int = 1, direction: ReadingDirection | Literal["left_to_right", "right_to_left"] = ..., nested: TagNesting | Literal["flatten", "restart"] = ...) -> PanelTagSequence: ...
    @staticmethod
    def decimal(prefix: str = "", suffix: str = "", start: int = 1, direction: ReadingDirection | Literal["left_to_right", "right_to_left"] = ..., nested: TagNesting | Literal["flatten", "restart"] = ...) -> PanelTagSequence: ...
    @staticmethod
    def lower_roman(prefix: str = "", suffix: str = "", start: int = 1, direction: ReadingDirection | Literal["left_to_right", "right_to_left"] = ..., nested: TagNesting | Literal["flatten", "restart"] = ...) -> PanelTagSequence: ...
    @staticmethod
    def upper_roman(prefix: str = "", suffix: str = "", start: int = 1, direction: ReadingDirection | Literal["left_to_right", "right_to_left"] = ..., nested: TagNesting | Literal["flatten", "restart"] = ...) -> PanelTagSequence: ...
    @property
    def kind(self) -> Literal["lower_alpha", "upper_alpha", "decimal", "lower_roman", "upper_roman"]: ...
    @property
    def start(self) -> int: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...
    @property
    def direction(self) -> ReadingDirection: ...
    @property
    def nested(self) -> TagNesting: ...
    def __eq__(self, other: object) -> bool: ...

@final
class AxisCollection:
    def __new__(cls, _unavailable: NoReturn, /) -> AxisCollection: ...
    @property
    def axis(self) -> AxisRef: ...
    @property
    def kind(self) -> AxisCollectionKind: ...
    @property
    def owner(self) -> PanelPath: ...
    @property
    def members(self) -> tuple[PanelPath, ...]: ...
    def __eq__(self, other: object) -> bool: ...

@final
class LayoutNode:
    def __new__(cls, _unavailable: NoReturn, /) -> LayoutNode: ...
    @property
    def x_unit(self) -> Unit | None: ...
    @property
    def y_unit(self) -> Unit | None: ...
    @property
    def x_physical_limits(self) -> tuple[float, float] | None: ...
    @property
    def y_physical_limits(self) -> tuple[float, float] | None: ...
    @property
    def owner(self) -> PanelPath: ...
    @property
    def role(self) -> LayoutRole: ...
    @property
    def measured(self) -> tuple[float, float] | None: ...
    @property
    def allocated(self) -> Rect: ...
    @property
    def ink(self) -> InkExtent: ...
    @property
    def clips(self) -> tuple[Rect, ...]: ...
    @property
    def rect_ref(self) -> RectRef | None: ...
    @property
    def panel_tag(self) -> Text | None: ...
    @property
    def significance(self) -> tuple[SignificanceComparison, ...]: ...
    @property
    def children(self) -> tuple[LayoutNode, ...]: ...

@final
class SignificanceComparison:
    def __new__(cls, _unavailable: NoReturn, /) -> SignificanceComparison: ...
    @property
    def source_index(self) -> int: ...
    @property
    def placement(self) -> _SignificancePlacement: ...
    @property
    def is_hidden(self) -> bool: ...
    @property
    def level(self) -> int | None: ...
    @property
    def line(self) -> tuple[tuple[float, float], tuple[float, float]] | None: ...
    @property
    def tips(self) -> tuple[tuple[float, float], tuple[float, float]] | None: ...

@final
class GridCellReport:
    def __new__(cls, _unavailable: NoReturn, /) -> GridCellReport: ...
    @property
    def row(self) -> int: ...
    @property
    def column(self) -> int: ...
    @property
    def anchor(self) -> tuple[int, int] | None: ...
    @property
    def state(self) -> GridCellState: ...
    @property
    def slot(self) -> PanelSlot | None: ...
    @property
    def allocated(self) -> Rect: ...

@final
class PaintBatchRef:
    def __new__(cls, _unavailable: NoReturn, /) -> PaintBatchRef: ...
    @property
    def owner(self) -> PanelPath: ...
    @property
    def role(self) -> PaintRole: ...
    @property
    def layer(self) -> LayerSlot | int | None: ...

@final
class PaintBatch:
    def __new__(cls, _unavailable: NoReturn, /) -> PaintBatch: ...
    @property
    def reference(self) -> PaintBatchRef: ...
    @property
    def owner(self) -> PanelPath: ...
    @property
    def role(self) -> PaintRole: ...
    @property
    def clips(self) -> tuple[Rect, ...]: ...
    @property
    def ink(self) -> InkExtent: ...

@final
class BoundaryRef:
    def __new__(cls, _unavailable: NoReturn, /) -> BoundaryRef: ...
    @property
    def owner(self) -> PanelPath: ...
    @property
    def behind(self) -> PaintBatchRef | None: ...
    @property
    def ahead(self) -> PaintBatchRef | None: ...

@final
class LabelConflict:
    def __new__(cls, _unavailable: NoReturn, /) -> LabelConflict: ...
    @property
    def reference(self) -> ElementRef | None: ...
    @property
    def obstacle_rect(self) -> Rect: ...
    @property
    def overlap(self) -> Rect: ...

@final
class LabelRepelReport:
    def __new__(cls, _unavailable: NoReturn, /) -> LabelRepelReport: ...
    @property
    def reference(self) -> ElementRef: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def row_slot(self) -> int: ...
    @property
    def row_id(self) -> int | None: ...
    @property
    def anchor(self) -> tuple[float, float]: ...
    @property
    def box_rect(self) -> Rect | None: ...
    @property
    def offset(self) -> tuple[float, float] | None: ...
    @property
    def leader(self) -> Path2D | None: ...
    @property
    def hidden(self) -> bool: ...
    @property
    def hide_reason(self) -> LabelHideReason | None: ...
    @property
    def conflicts(self) -> tuple[LabelConflict, ...]: ...

@final
class LayoutReport:
    def __new__(cls, _unavailable: NoReturn, /) -> LayoutReport: ...
    @property
    def viewport(self) -> Rect: ...
    @property
    def nodes(self) -> tuple[LayoutNode, ...]: ...
    @property
    def label_repels(self) -> tuple[LabelRepelReport, ...]: ...
    @property
    def axis_collections(self) -> tuple[AxisCollection, ...]: ...
    @property
    def grid_cells(self) -> tuple[GridCellReport, ...]: ...
    @property
    def paint_order(self) -> tuple[PaintBatch, ...]: ...
    @property
    def boundaries(self) -> tuple[BoundaryRef, ...]: ...
    def rect(self, reference: RectRef) -> Rect: ...
    def to_json(self) -> str: ...
@final
class ColorChannel:
    def __new__(cls, _unavailable: NoReturn, /) -> ColorChannel: ...
    @staticmethod
    def fixed(color: Color | OpaqueColor | str) -> ColorChannel: ...
    @staticmethod
    def literal(colors: Sequence[Color | OpaqueColor | str]) -> ColorChannel: ...
    @staticmethod
    def numeric(values: _DirectNumericColumn, *, unit: Unit | str | None = None, name: str = "") -> ColorChannel: ...
    @staticmethod
    def categorical(values: CategoryValues | Sequence[str | None], *, name: str = "") -> ColorChannel: ...
    @staticmethod
    def components(values: Sequence[_DirectNumericColumn], scale: ComponentColorScale, *, units: Sequence[Unit | str | None] | None = None, names: Sequence[str] | None = None) -> ColorChannel: ...
    @property
    def kind(self) -> Literal["fixed", "literal", "numeric", "categorical", "components"]: ...
    @property
    def component_scale(self) -> ComponentColorScale | None: ...
    @property
    def color(self) -> Color | None: ...
    @property
    def colors(self) -> tuple[Color, ...] | None: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def component_units(self) -> tuple[Unit | None, ...] | None: ...
    @property
    def numeric_values(self) -> NumericValues | None: ...
    @property
    def category_values(self) -> CategoryValues | RawKeyValues | None: ...

@final
class MemberKey:
    def __new__(cls, _unavailable: NoReturn, /) -> MemberKey: ...
    @staticmethod
    def cell(row: RawKey, column: RawKey) -> MemberKey: ...
    @staticmethod
    def aggregate(group: GroupKey | RawKey | tuple[RawKey, ...]) -> MemberKey: ...
    @staticmethod
    def bin(lower: RawKey, upper: RawKey) -> MemberKey: ...
    @staticmethod
    def interval(lower: RawKey, upper: RawKey) -> MemberKey: ...
    @staticmethod
    def index(indices: Sequence[int]) -> MemberKey: ...
    @staticmethod
    def segment(start: RawKey, end: RawKey) -> MemberKey: ...
    @staticmethod
    def path(key: RawKey) -> MemberKey: ...
    @staticmethod
    def stage(key: RawKey) -> MemberKey: ...
    @staticmethod
    def level(key: RawKey) -> MemberKey: ...
    def group(self, key: GroupKey | RawKey | tuple[RawKey, ...]) -> MemberKey: ...
    @property
    def kind(self) -> MemberKind: ...
    @property
    def group_key(self) -> GroupKey | None: ...
    @property
    def value(self) -> object: ...

@final
class ElementSelection:
    def __new__(cls, _unavailable: NoReturn, /) -> ElementSelection: ...
    @property
    def kind(self) -> ElementSelectionKind: ...
    @property
    def row_id(self) -> int | None: ...
    @property
    def row_slot(self) -> int | None: ...
    @property
    def group(self) -> GroupKey | None: ...
    @property
    def member(self) -> MemberKey | None: ...

@final
class ElementInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> ElementInfo: ...
    @property
    def reference(self) -> ElementRef: ...
    @property
    def parent(self) -> ElementRef | None: ...
    @property
    def role(self) -> ElementRole: ...
    @property
    def name(self) -> str | None: ...
    @property
    def layer_slot(self) -> LayerSlot | int | None: ...
    @property
    def order(self) -> int: ...
    @property
    def attachment(self) -> ElementAttachment: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def occurrence(self) -> PanelPath | None: ...
    @property
    def geometry_kinds(self) -> tuple[GeometryKind, ...]: ...
    @property
    def axis(self) -> AxisRef | None: ...
    @property
    def side(self) -> ElementSide | None: ...
    @property
    def visible(self) -> bool: ...
    @property
    def selection(self) -> ElementSelection | None: ...
    @property
    def group_keys(self) -> tuple[GroupKey, ...]: ...
    @property
    def group_dimensions(self) -> tuple[GroupDimension | RawKey, ...]: ...
    @property
    def member_kinds(self) -> tuple[MemberKind, ...]: ...
    @property
    def editable_fields(self) -> tuple[ElementEditField, ...]: ...
    @property
    def data_roles(self) -> tuple[DataRoleInfo, ...]: ...

@final
class ElementProperties:
    def __new__(cls, _unavailable: NoReturn, /) -> ElementProperties: ...
    @property
    def supported_fields(self) -> tuple[ElementEditField, ...]: ...
    @property
    def point_color(self) -> ColorChannel | None: ...
    @property
    def point_size(self) -> float | tuple[NumericValues, SizeScale] | None: ...
    @property
    def point_shape(self) -> PointShape | None: ...
    @property
    def point_alpha(self) -> Alpha | None: ...
    @property
    def point_outline(self) -> Stroke | Literal[False] | None: ...
    @property
    def stroke(self) -> Stroke | Literal[False] | None: ...
    @property
    def line_color(self) -> ColorChannel | None: ...
    @property
    def line_width(self) -> float | tuple[NumericValues, WidthScale] | None: ...
    @property
    def line_pattern(self) -> LinePattern | None: ...
    @property
    def line_alpha(self) -> Alpha | None: ...
    @property
    def fill(self) -> Paint | Literal[False] | None: ...
    @property
    def fill_color(self) -> ColorChannel | None: ...
    @property
    def fill_pattern(self) -> Paint | None: ...
    @property
    def fill_alpha(self) -> Alpha | None: ...
    @property
    def outline(self) -> Stroke | Literal[False] | None: ...
    @property
    def edge_color(self) -> ColorChannel | None: ...
    @property
    def edge_width(self) -> float | None: ...
    @property
    def edge_alpha(self) -> Alpha | None: ...
    @property
    def text_color(self) -> ColorChannel | None: ...
    @property
    def text_alpha(self) -> Alpha | None: ...
    @property
    def font_size(self) -> float | None: ...
    @property
    def rotation(self) -> float | None: ...
    @property
    def hatch_spacing(self) -> float | None: ...
    @property
    def visible(self) -> bool | None: ...
    @property
    def line_cap(self) -> Literal["butt", "round", "square"] | None: ...
    @property
    def line_join(self) -> Literal["miter", "round", "bevel"] | None: ...
    @property
    def miter_limit(self) -> float | None: ...
    @property
    def fill_rule(self) -> Literal["nonzero", "evenodd"] | None: ...
    @property
    def path_effects(self) -> tuple[PathEffect, ...] | None: ...
    @property
    def opacity(self) -> float | None: ...
    @property
    def blend(self) -> BlendValue | None: ...
    @property
    def isolation(self) -> Literal["auto", "isolate"] | None: ...
    @property
    def text_style(self) -> TextTheme | None: ...
    @property
    def family(self) -> list[str] | None: ...
    @property
    def weight(self) -> Literal["normal", "semibold", "bold"] | None: ...
    @property
    def line_height(self) -> float | None: ...
    @property
    def text_layout(self) -> TextLayout | None: ...
    @property
    def point_layer_color(self) -> Color | None: ...
    @property
    def point_layer_radius(self) -> int | None: ...
    @property
    def point_layer_alpha(self) -> float | None: ...
    @property
    def significance_mark_style(self) -> SignificanceMarkStyle | None: ...
    @property
    def bar_width(self) -> float | None: ...
    @property
    def body_width(self) -> float | None: ...
    @property
    def arrow(self) -> ArrowStyle | None: ...
    @property
    def bracket_depth_px(self) -> float | None: ...
    @property
    def bracket_offset_px(self) -> float | None: ...
    @property
    def text(self) -> Text | None: ...
    @property
    def text_anchor(self) -> str | Anchor | None: ...
    @property
    def text_offset(self) -> tuple[float, float] | None: ...
    @property
    def transform(self) -> Transform2D | None: ...
    @property
    def placement_anchor(self) -> str | Anchor | None: ...
    @property
    def placement_offset(self) -> tuple[float, float] | None: ...
    @property
    def clip(self) -> DataClip | None: ...

@final
class FrameId:
    def __new__(cls, _unavailable: NoReturn, /) -> FrameId: ...

@final
class PickedPart:
    def __new__(cls, _unavailable: NoReturn, /) -> PickedPart: ...
    @property
    def kind(self) -> GeometryKind: ...
    @property
    def member_key(self) -> MemberKey | None: ...
    @property
    def axis(self) -> AxisRef | None: ...
    @property
    def side(self) -> ElementSide | None: ...
    @property
    def ink_bounds(self) -> Rect | None: ...
    @property
    def visible_bounds(self) -> Rect | None: ...

@final
class PickedElement:
    def __new__(cls, _unavailable: NoReturn, /) -> PickedElement: ...
    @property
    def placement_index(self) -> int | None: ...
    @property
    def frame_id(self) -> FrameId: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def layer_slot(self) -> LayerSlot | int | None: ...
    @property
    def role(self) -> ElementRole: ...
    @property
    def geometry_kinds(self) -> tuple[GeometryKind, ...]: ...
    @property
    def declaration(self) -> ElementRef | None: ...
    @property
    def reference(self) -> ElementRef | None: ...
    @property
    def member_key(self) -> MemberKey | None: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    @property
    def source_members(self) -> SourceMembers | None: ...
    @property
    def data_position(self) -> DataPosition | None: ...
    @property
    def draw_order(self) -> int: ...
    @property
    def ink_bounds(self) -> Rect | None: ...
    @property
    def visible_bounds(self) -> Rect | None: ...
    @property
    def parts(self) -> tuple[PickedPart, ...]: ...

@final
class Hit:
    def __new__(cls, _unavailable: NoReturn, /) -> Hit: ...
    @property
    def placement_index(self) -> int | None: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def layer_slot(self) -> LayerSlot | int | None: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    @property
    def source_members(self) -> SourceMembers | None: ...
    @property
    def data_position(self) -> DataPosition | None: ...
    @property
    def element(self) -> PickedElement | None: ...
    @property
    def guide(self) -> GuideHit | None: ...
    @property
    def cell(self) -> CellHit | None: ...
    @property
    def css_position(self) -> tuple[float, float]: ...

@final
class CellHit:
    def __new__(cls, _unavailable: NoReturn, /) -> CellHit: ...
    @property
    def role(self) -> CellRole: ...
    @property
    def row_slot(self) -> int | None: ...
    @property
    def column_slot(self) -> int | None: ...
    @property
    def row_id(self) -> int | None: ...
    @property
    def column_key(self) -> _RawKey | None: ...
    @property
    def cell(self) -> Cell: ...

@final
class PickFrame:
    def __new__(cls, _unavailable: NoReturn, /) -> PickFrame: ...
    @property
    def frame_id(self) -> FrameId: ...
    @property
    def output(self) -> Output: ...
    @property
    def elements(self) -> tuple[PickedElement, ...]: ...
    def hit_test(self, x: float, y: float, *, radius: float = 0.0) -> tuple[Hit, ...]: ...
    @overload
    def project(
        self,
        position: DataPosition,
        /,
        *,
        panel: PanelPath | None = None,
    ) -> tuple[float, float] | None: ...
    @overload
    def project(
        self,
        x: DataCoordinate | Quantity | float | _CalendarDate | datetime | Timestamp | Duration | timedelta | RawKey,
        y: DataCoordinate | Quantity | float | _CalendarDate | datetime | Timestamp | Duration | timedelta | RawKey,
        *,
        panel: PanelPath | None = None,
    ) -> tuple[float, float] | None: ...
    def unproject(self, x: float, y: float, *, panel: PanelPath | None = None) -> Inverse2D: ...

@final
class DrawnElement:
    def __new__(cls, _unavailable: NoReturn, /) -> DrawnElement: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def layer_slot(self) -> LayerSlot | int | None: ...
    @property
    def role(self) -> ElementRole: ...
    @property
    def name(self) -> str | None: ...
    @property
    def origin(self) -> tuple[float, float]: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def ink_bounds(self) -> Rect | None: ...
    @property
    def is_empty(self) -> bool: ...

@final
class DrawnSelector:
    def __new__(
        cls,
        *,
        panel: PanelPath | _tuple[int, int] | str | None = None,
        slot: LayerSlot | Literal["primary"] | int | None = None,
        name: str | None = None,
        role: ElementRole | str | None = None,
        side: ElementSide | str | None = None,
        axis: AxisRef | Literal["x", "y"] | str | None = None,
        element_path: Sequence[int] | None = None,
        row_id: int | None = None,
        row_slot: int | None = None,
        group: GroupKey | RawKey | _tuple[RawKey, ...] | None = None,
        member: MemberKey | None = None,
    ) -> DrawnSelector: ...
    @property
    def name(self) -> str | None: ...
    @property
    def role(self) -> ElementRole | None: ...
    @property
    def side(self) -> Literal["lower", "upper", "left", "right"] | None: ...
    @property
    def element_path(self) -> list[int]: ...
    @property
    def row_id(self) -> int | None: ...
    @property
    def row_slot(self) -> int | None: ...
    @property
    def is_non_empty(self) -> bool: ...

@final
class ElementRef:
    def __new__(cls, _unavailable: NoReturn, /) -> ElementRef: ...
    @property
    def layer_slot(self) -> LayerSlot | int | None: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def role(self) -> ElementRole: ...
    @property
    def side(self) -> ElementSide | None: ...
    @property
    def selection(self) -> ElementSelection | None: ...
    def row_id(self, id: int, /) -> ElementRef: ...
    def row_slot(self, slot: int, /) -> ElementRef: ...
    def group(self, key: GroupKey | RawKey | tuple[RawKey, ...], /) -> ElementRef: ...
    def member(self, key: MemberKey, /) -> ElementRef: ...
    def declaration(self) -> ElementRef: ...

@final
class Path2D:
    def __new__(cls, points: Sequence[tuple[float, float]] | None = None, *, closed: bool = False) -> Path2D: ...
    @staticmethod
    def rect(x: float, y: float, width: float, height: float) -> Path2D: ...
    @staticmethod
    def circle(cx: float, cy: float, radius: float) -> Path2D: ...
    @staticmethod
    def ellipse(cx: float, cy: float, rx: float, ry: float) -> Path2D: ...
    @staticmethod
    def arc(center: tuple[float, float], radius: float, start: float, *, stop: float | None = None, sweep: float | None = None, angle_unit: Literal["degree", "radian"] = "degree") -> Path2D: ...
    def move_to(self, x: float, y: float) -> Path2D: ...
    def line_to(self, x: float, y: float) -> Path2D: ...
    def quad_to(self, cx: float, cy: float, x: float, y: float) -> Path2D: ...
    def cubic_to(self, cx1: float, cy1: float, cx2: float, cy2: float, x: float, y: float) -> Path2D: ...
    def append_arc(self, center: tuple[float, float], radius: float, start: float, *, stop: float | None = None, sweep: float | None = None, angle_unit: Literal["degree", "radian"] = "degree") -> Path2D: ...
    def close(self) -> Path2D: ...
    def extend_path(self, other: Path2D) -> Path2D: ...
    def fill_rule(self, rule: Literal["nonzero", "evenodd"]) -> Path2D: ...
    def reference_area(self, area: float) -> Path2D: ...
    @property
    def arc_length(self) -> float: ...
    def offset_arc_length(self, radial_offset: float) -> float: ...
    @property
    def sweep(self) -> float | None: ...
    @property
    def stop(self) -> float | None: ...
    @property
    def bounds(self) -> tuple[float, float, float, float] | None: ...
    @property
    def filled_area(self) -> float: ...
    @property
    def has_closed_contour(self) -> bool: ...
    @property
    def is_empty(self) -> bool: ...
    def to_svg_d(self) -> str: ...

@final
class Polygon:
    def __new__(cls, exterior: Sequence[tuple[float, float]], *, holes: Sequence[Sequence[tuple[float, float]]] | None = None, fill_rule: Literal["nonzero", "evenodd"] = "evenodd") -> Polygon: ...
    def hole(self, ring: Sequence[tuple[float, float]]) -> Polygon: ...
    def fill_rule(self, rule: Literal["nonzero", "evenodd"]) -> Polygon: ...
    @property
    def exterior(self) -> list[tuple[float, float]]: ...
    @property
    def holes(self) -> list[list[tuple[float, float]]]: ...
    def to_path2d(self) -> Path2D: ...

@final
class MultiPolygon:
    def __new__(cls, polygons: Sequence[Polygon], *, fill_rule: Literal["nonzero", "evenodd"] = "evenodd") -> MultiPolygon: ...
    @property
    def is_empty(self) -> bool: ...
    def __len__(self) -> int: ...
    def to_path2d(self) -> Path2D: ...

@final
class Geometry2D:
    @staticmethod
    def path(path: Path2D) -> Geometry2D: ...
    @staticmethod
    def polygon(polygon: Polygon) -> Geometry2D: ...
    @staticmethod
    def multi_polygon(multi_polygon: MultiPolygon) -> Geometry2D: ...
    @property
    def is_empty(self) -> bool: ...
    def to_path2d(self) -> Path2D: ...

@final
class CurveShape:
    def __new__(cls, *, curvature: float = 0.5, angle: float = 90.0, control_point_count: int = 5, square: bool = False, inflect: bool = False, space: Literal["data", "projected"] = "projected") -> CurveShape: ...
    @property
    def curvature(self) -> float: ...
    @property
    def angle(self) -> float: ...
    @property
    def control_point_count(self) -> int: ...
    @property
    def space(self) -> Literal["data", "projected"]: ...
    def sample_points(self, start: tuple[float, float], end: tuple[float, float]) -> list[tuple[float, float]]: ...

@final
class ConnectorSpec:
    def __new__(cls, _unavailable: NoReturn, /) -> ConnectorSpec: ...
    @property
    def start(self) -> PlacePoint: ...
    @property
    def end(self) -> PlacePoint: ...
    @property
    def shrink_start_px(self) -> float: ...
    @property
    def shrink_end_px(self) -> float: ...
    @property
    def curve(self) -> CurveShape | None: ...
    @property
    def arrow(self) -> ArrowStyle | None: ...

@final
class Affine2D:
    @staticmethod
    def identity() -> Affine2D: ...
    @staticmethod
    def matrix(a: float, b: float, c: float, d: float, tx: float, ty: float) -> Affine2D: ...
    @staticmethod
    def translate(tx: float, ty: float) -> Affine2D: ...
    @staticmethod
    def scale(sx: float, sy: float | None = None) -> Affine2D: ...
    @staticmethod
    def rotate(degrees: float) -> Affine2D: ...
    @staticmethod
    def rotate_radians(radians: float) -> Affine2D: ...
    @staticmethod
    def skew(x_degrees: float, y_degrees: float = 0.0) -> Affine2D: ...
    def then(self, next: Affine2D) -> Affine2D: ...
    def apply(self, point: tuple[float, float]) -> tuple[float, float]: ...
    def inverse(self) -> Affine2D | None: ...
    @property
    def coeffs(self) -> tuple[float, float, float, float, float, float]: ...
    @property
    def is_identity(self) -> bool: ...
    @property
    def mixes_axes(self) -> bool: ...

_TransformInput: TypeAlias = Transform2D | Literal["data", "panel", "figure", "panel_px", "figure_px", "local"]
_ClipInput: TypeAlias = DataClip | Literal["panel", "visible"]
_ColorInput: TypeAlias = Color | OpaqueColor | str
_OpaqueColorInput: TypeAlias = OpaqueColor | str
_PaintInput: TypeAlias = Paint | Color | OpaqueColor | str
_StrokeInput: TypeAlias = Stroke | _PaintInput
_NumericFormatInput: TypeAlias = NumericFormat | str
_ColorDomainInput: TypeAlias = ColorDomain | tuple[float | Quantity, float | Quantity]
_QualitativePaletteName: TypeAlias = Literal[
    "seaborn:deep",
    "seaborn:muted",
    "seaborn:pastel",
    "seaborn:colorblind",
    "okabe_ito",
    "tableau10",
]
_BlendLiteral: TypeAlias = Literal[
    "normal", "multiply", "screen", "overlay", "darken", "lighten",
    "color_dodge", "color_burn", "hard_light", "soft_light",
    "difference", "exclusion", "hue", "saturation", "color", "luminosity",
]

@final
class Transform2D:
    @staticmethod
    def data() -> Transform2D: ...
    @staticmethod
    def panel() -> Transform2D: ...
    @staticmethod
    def figure() -> Transform2D: ...
    @staticmethod
    def panel_px() -> Transform2D: ...
    @staticmethod
    def figure_px() -> Transform2D: ...
    @staticmethod
    def local() -> Transform2D: ...
    @staticmethod
    def blend(x: _TransformInput, y: _TransformInput) -> Transform2D: ...
    def before(self, affine: Affine2D) -> Transform2D: ...
    def after(self, affine: Affine2D) -> Transform2D: ...
    def x_axis(self, axis: Literal["x", "y"] | AxisRef) -> Transform2D: ...
    def y_axis(self, axis: Literal["x", "y"] | AxisRef) -> Transform2D: ...

@final
class DataClip:
    @staticmethod
    def panel() -> DataClip: ...
    @staticmethod
    def visible() -> DataClip: ...
    @staticmethod
    def path(shape: Path2D | Polygon | MultiPolygon | Geometry2D, *, transform: _TransformInput | None = None) -> DataClip: ...

@final
class LinePattern:
    @staticmethod
    def solid() -> LinePattern: ...
    @staticmethod
    def short_dash() -> LinePattern: ...
    @staticmethod
    def medium_dash() -> LinePattern: ...
    @staticmethod
    def dashed() -> LinePattern: ...
    @staticmethod
    def dashes(lengths: Sequence[float], *, offset: float = 0.0, unit: Literal["px", "line_width"] = "px", gap_paint: _PaintInput | None = None) -> LinePattern: ...
    @property
    def kind(self) -> Literal["solid", "short_dash", "medium_dash", "dashed", "dashes"]: ...
    @property
    def lengths(self) -> list[float] | None: ...
    @property
    def offset(self) -> float: ...
    @property
    def unit(self) -> Literal["px", "line_width"]: ...

@final
class PointShape:
    @staticmethod
    def circle() -> PointShape: ...
    @staticmethod
    def square() -> PointShape: ...
    @staticmethod
    def diamond() -> PointShape: ...
    @staticmethod
    def triangle_up() -> PointShape: ...
    @staticmethod
    def triangle_down() -> PointShape: ...
    @staticmethod
    def plus() -> PointShape: ...
    @staticmethod
    def cross() -> PointShape: ...
    @staticmethod
    def asterisk() -> PointShape: ...
    @staticmethod
    def hollow_circle() -> PointShape: ...
    @staticmethod
    def hollow_square() -> PointShape: ...
    @staticmethod
    def hollow_triangle_up() -> PointShape: ...
    @staticmethod
    def hollow_diamond() -> PointShape: ...
    @staticmethod
    def path(path: Path2D) -> PointShape: ...
    @property
    def kind(self) -> Literal[
        "circle",
        "square",
        "diamond",
        "triangle_up",
        "triangle_down",
        "plus",
        "cross",
        "asterisk",
        "hollow_circle",
        "hollow_square",
        "hollow_triangle_up",
        "hollow_diamond",
        "path",
    ]: ...

@final
class PaintStop:
    def __new__(cls, offset: float, color: _ColorInput) -> PaintStop:
        """Create one paint gradient stop.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def offset(self) -> float: ...
    @property
    def color(self) -> Color: ...

@final
class Paint:
    @staticmethod
    def solid(color: _ColorInput) -> Paint:
        """Create a solid paint from ``Color``, ``OpaqueColor``, hex ``#RRGGBB[AA]``, or namespaced color string."""
        ...
    @staticmethod
    def linear(
        start: tuple[float, float],
        end: tuple[float, float],
        stops: Sequence[PaintStop | tuple[float, _ColorInput]],
        *,
        spread: Literal["pad", "reflect", "repeat"] = "pad",
        space: Literal["object", "object_bounding_box"] | _TransformInput | None = None,
        transform: Affine2D | None = None,
    ) -> Paint:
        """Create a linear gradient paint.

        ``stops`` accepts ``PaintStop`` or ``(offset, color)`` tuples where
        ``color`` is ``Color``, ``OpaqueColor``, hex ``#RRGGBB[AA]``, or a
        namespaced color string (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def radial(
        center: tuple[float, float],
        radius: float,
        stops: Sequence[PaintStop | tuple[float, _ColorInput]],
        *,
        focal: tuple[float, float] | None = None,
        spread: Literal["pad", "reflect", "repeat"] = "pad",
        space: Literal["object", "object_bounding_box"] | _TransformInput | None = None,
        transform: Affine2D | None = None,
    ) -> Paint:
        """Create a radial gradient paint.

        ``stops`` accepts ``PaintStop`` or ``(offset, color)`` tuples where
        ``color`` is ``Color``, ``OpaqueColor``, hex ``#RRGGBB[AA]``, or a
        namespaced color string (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def hatch(
        angle: float,
        spacing: float,
        width: float,
        color: _ColorInput,
        *,
        background: _ColorInput | None = None,
        origin: tuple[float, float] | None = None,
    ) -> Paint:
        """Create a hatch pattern paint.

        ``color`` and ``background`` accept ``Color``, ``OpaqueColor``, hex
        ``#RRGGBB[AA]``, or a namespaced color string (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        ...
    @staticmethod
    def tile(source: ImageAsset | Element, size: tuple[float, float], *, origin: tuple[float, float] | None = None, transform: Affine2D | None = None) -> Paint: ...
    def spread(self, spread: Literal["pad", "reflect", "repeat"]) -> Paint: ...
    def space(self, space: Literal["object", "object_bounding_box"] | _TransformInput) -> Paint: ...
    def transform(self, affine: Affine2D) -> Paint: ...
    def background(self, color: _ColorInput) -> Paint:
        """Set hatch background color (``Color``, ``OpaqueColor``, hex ``#RRGGBB[AA]``, or namespaced color string)."""
        ...
    def origin(self, origin: tuple[float, float]) -> Paint: ...

@final
class Stroke:
    def __new__(
        cls,
        paint: _PaintInput,
        width: float = 1.0,
        *,
        pattern: LinePattern | Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        cap: Literal["butt", "round", "square"] = "butt",
        join: Literal["miter", "round", "bevel"] = "miter",
        miter_limit: float = 4.0,
        space: Literal["screen", "local"] = "screen",
    ) -> Stroke:
        """Create a stroke specification.

        ``paint`` accepts ``Paint``, ``Color``, ``OpaqueColor``, hex
        ``#RRGGBB[AA]``, or a namespaced color string (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        ...
    @property
    def width(self) -> float: ...
    @property
    def cap(self) -> Literal["butt", "round", "square"]: ...
    @property
    def join(self) -> Literal["miter", "round", "bevel"]: ...
    @property
    def miter_limit(self) -> float: ...
    @property
    def space(self) -> Literal["screen", "local"]: ...
    @property
    def pattern(self) -> LinePattern: ...
    @property
    def paint(self) -> Paint: ...

@final
class PathEffect:
    @staticmethod
    def normal() -> PathEffect: ...
    @staticmethod
    def shadow(color: _ColorInput, offset: tuple[float, float] = (0.0, 0.0)) -> PathEffect:
        """Create a drop-shadow effect.

        ``color`` accepts ``Color``, ``OpaqueColor``, hex ``#RRGGBB[AA]``, or a
        namespaced color string (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def stroke(stroke: Stroke, *, offset: tuple[float, float] = (0.0, 0.0)) -> PathEffect: ...
    @staticmethod
    def paint(*, fill: _PaintInput | None = None, stroke: Stroke | None = None, offset: tuple[float, float] = (0.0, 0.0)) -> PathEffect: ...
    def offset(self, dx: float, dy: float) -> PathEffect: ...

@final
class ArrowStyle:
    def __new__(cls, head: Literal["open", "filled"] = "open", ends: Literal["first", "last", "both"] = "last", length: float = 8.0, width: float = 6.0) -> ArrowStyle: ...
    @staticmethod
    def open() -> ArrowStyle: ...
    @staticmethod
    def filled() -> ArrowStyle: ...
    def ends(self, ends: Literal["first", "last", "both"]) -> ArrowStyle: ...

@final
class PixelData:
    @staticmethod
    def scalar(
        values: object,
        *,
        extent: tuple[float, float, float, float] | None = None,
        origin: Literal["upper", "lower"] = "upper",
        sampling: Literal["nearest", "bilinear"] = "nearest",
        stage: Literal["rgba", "values"] = "rgba",
        color_scale: ContinuousColorScale | SequentialGradient | None = None,
        missing_color: _ColorInput | None = None,
    ) -> PixelData:
        """Create scalar raster pixel data.

        ``color_scale`` accepts ``ContinuousColorScale``, ``SequentialGradient``
        (wrapped via ``ContinuousColorScale.sequential(gradient=...)``), or
        ``None``. For a ``DivergingGradient``, wrap explicitly with
        ``ContinuousColorScale.diverging(center, gradient=...)``.
        ``missing_color`` accepts ``Color``, ``OpaqueColor``, hex
        ``#RRGGBB[AA]``, a namespaced color string (``css:``, ``xkcd:``,
        ``crayon:``), or ``None``.
        """
        ...
    @staticmethod
    def rgba8(pixels: object, *, extent: tuple[float, float, float, float] | None = None, origin: Literal["upper", "lower"] = "upper", sampling: Literal["nearest", "bilinear"] = "nearest") -> PixelData: ...
    @staticmethod
    def components(grids: Sequence[_NativeNumericRectangle | _Array], scale: ComponentColorScale, *, extent: tuple[float, float, float, float] | None = None, origin: Literal["upper", "lower"] = "upper", sampling: Literal["nearest", "bilinear"] = "nearest") -> PixelData: ...
    @property
    def width(self) -> int: ...
    @property
    def height(self) -> int: ...
    @property
    def extent(self) -> tuple[float, float, float, float]: ...

@final
class CustomElementContext:
    def __new__(cls, _unavailable: NoReturn, /) -> CustomElementContext: ...
    @property
    def scope(self) -> Literal["row", "group"]: ...
    @property
    def row_slots(self) -> tuple[int, ...]: ...
    @property
    def source_rows(self) -> tuple[int, ...]: ...
    @property
    def group(self) -> RawKey | None: ...
    @property
    def x(self) -> tuple[float | None, ...]: ...
    @property
    def y(self) -> tuple[float | None, ...]: ...
    @property
    def x_keys(self) -> tuple[RawKey | None, ...]: ...
    @property
    def y_keys(self) -> tuple[RawKey | None, ...]: ...
    @property
    def text(self) -> tuple[str | None, ...]: ...

@final
class PointLabels:
    def __new__(cls, _unavailable: NoReturn, /) -> PointLabels: ...
    @property
    def layout(self) -> TextLayout | None: ...
    @property
    def color(self) -> Color | None: ...
    @property
    def alpha(self) -> float | None: ...
    @property
    def syntax(self) -> TextSyntax | None: ...
    @property
    def repel(self) -> LabelRepel | None: ...

@final
class BracketSpec:
    def __new__(cls, _unavailable: NoReturn, /) -> BracketSpec: ...
    @property
    def endpoints(self) -> tuple[DataPosition, DataPosition] | None: ...
    @property
    def shape(self) -> Literal["curly", "square"]: ...
    @property
    def side(self) -> Literal["left", "right"]: ...
    @property
    def bracket_depth_px(self) -> float | None: ...
    @property
    def bracket_offset_px(self) -> float | None: ...
    @property
    def text(self) -> Text | None: ...

@final
class PathFraction:
    def __new__(cls, value: float) -> PathFraction: ...
    @property
    def value(self) -> float: ...

@final
class PathText:
    def __new__(cls, _unavailable: NoReturn, /) -> PathText: ...
    @property
    def carrier(self) -> Path2D | ElementRef | Literal["layer_xy"]: ...
    @property
    def text(self) -> Text: ...
    @property
    def transform(self) -> Transform2D | None: ...
    @property
    def align(self) -> Literal["start", "center", "end"]: ...
    @property
    def at(self) -> float | PathFraction | None: ...
    @property
    def part(self) -> int: ...
    @property
    def continue_parts(self) -> bool: ...
    @property
    def line_parts(self) -> tuple[int, ...] | None: ...
    @property
    def visible_only(self) -> bool: ...
    @property
    def reverse(self) -> bool: ...
    @property
    def normal_offset(self) -> float: ...
    @property
    def upright(self) -> bool: ...
    @property
    def bend(self) -> bool: ...
    @property
    def repeat_groups(self) -> bool: ...
    @property
    def gap(self) -> float | None: ...

def after_stat(field: StatFieldRef, /) -> MappingExpression: ...

@final
class MappingExpression:
    def __new__(cls, _unavailable: NoReturn, /) -> MappingExpression: ...
    def get_stat(self) -> StatFieldRef | None: ...

@final
class ElementMapping:
    def __new__(cls, _unavailable: NoReturn, /) -> ElementMapping: ...
    @property
    def target(self) -> DataRole: ...
    @property
    def expression(self) -> MappingExpression: ...
    @property
    def stat_field(self) -> StatFieldRef | None: ...
    @property
    def size_scale(self) -> SizeScale | None: ...

@final
class Element:
    def get_mappings(self) -> tuple[ElementMapping, ...]: ...
    def get_point_labels(self) -> PointLabels | None: ...
    @staticmethod
    def point(*, x: float | Quantity | Sequence[float] | MappingExpression | None = None, y: float | Quantity | Sequence[float] | MappingExpression | None = None) -> Element: ...
    @staticmethod
    def line(*, x: Sequence[float] | MappingExpression | None = None, y: Sequence[float] | MappingExpression | None = None) -> Element: ...
    @staticmethod
    def segment(start: tuple[float | Quantity, float | Quantity] | None = None, end: tuple[float | Quantity, float | Quantity] | None = None, *, x0: float | Quantity | Sequence[float] | None = None, y0: float | Quantity | Sequence[float] | None = None, x1: float | Quantity | Sequence[float] | None = None, y1: float | Quantity | Sequence[float] | None = None) -> Element: ...
    @staticmethod
    def path(path: Path2D) -> Element: ...
    @staticmethod
    def arc(center: tuple[float, float] | None = None, radius: float | None = None, start: float | None = None, *, stop: float | None = None, sweep: float | None = None, angle_unit: Literal["degree", "radian"] = "degree") -> Element: ...
    @staticmethod
    def bracket(start: DataPosition | tuple[_ProjectedCoordinate, _ProjectedCoordinate], end: DataPosition | tuple[_ProjectedCoordinate, _ProjectedCoordinate], *, text: str | Text | None = None, shape: Literal["curly", "square"] = "curly", side: Literal["left", "right"] = "left", bracket_depth_px: float | None = None, bracket_offset_px: float | None = None) -> Element: ...
    @staticmethod
    def bracket_template() -> Element: ...
    @staticmethod
    def curve(start: tuple[float | Quantity, float | Quantity] | None = None, end: tuple[float | Quantity, float | Quantity] | None = None, *, curvature: float = 0.5, angle: float = 90.0, control_point_count: int = 5, square: bool = False, inflect: bool = False, space: Literal["data", "projected"] = "projected", shape: CurveShape | None = None, x0: Sequence[float] | None = None, y0: Sequence[float] | None = None, x1: Sequence[float] | None = None, y1: Sequence[float] | None = None) -> Element: ...
    @staticmethod
    def connector(
        start: PlacePoint, end: PlacePoint, *,
        shrink_start_px: float = 0.0, shrink_end_px: float = 0.0,
        curve: CurveShape | None = None, arrow: ArrowStyle | None = None,
        stroke: _StrokeInput | Literal[False] | None = None, name: str | None = None,
    ) -> Element: ...
    @staticmethod
    def rect(x: float | Quantity, y: float | Quantity, width: float | Quantity, height: float | Quantity) -> Element: ...
    @staticmethod
    def polygon(geometry: Polygon | MultiPolygon | Geometry2D | Path2D | Sequence[tuple[float, float]]) -> Element: ...
    @staticmethod
    def ribbon(*, x: Sequence[float] | MappingExpression | None = None, lower: Sequence[float] | MappingExpression | None = None, upper: Sequence[float] | MappingExpression | None = None) -> Element: ...
    @staticmethod
    def text(text: str | Text) -> Element: ...
    @staticmethod
    def pathtext(
        path: Path2D | ElementRef | Literal["layer_xy"], text: str | Text, *,
        align: Literal["start", "center", "end"] = "start", at: float | PathFraction | None = None,
        part: int = 0, continue_parts: bool = False, line_parts: Sequence[int] | None = None,
        visible_only: bool = False, reverse: bool = False, normal_offset: float = 0.0,
        upright: bool = False, bend: bool = False, repeat_groups: bool = False, gap: float | None = None,
        transform: _TransformInput | None = None,
    ) -> Element: ...
    @staticmethod
    def image(source: ImageAsset | PixelData, *, width: float | None = None, height: float | None = None, rendering: Literal["auto", "crisp_edges"] = "auto") -> Element: ...
    @staticmethod
    def frozen(fragment: DrawnElement) -> Element: ...
    @staticmethod
    def group(children: Sequence[Element]) -> Element: ...
    @staticmethod
    def markers(x: object, y: object, symbol: Element, *, source_rows: object | None = None) -> Element: ...
    @staticmethod
    def custom(*, per: Literal["row", "group"] = "row", build: Callable[[CustomElementContext], Element | Sequence[Element] | None]) -> Element: ...
    def layout(self, layout: ComponentLayout) -> Element: ...
    def name(self, name: str) -> Element: ...
    def visible(self, visible: bool) -> Element: ...
    def transform(self, transform: _TransformInput) -> Element: ...
    def at(self, point: tuple[float | Quantity, float | Quantity], *, transform: _TransformInput | None = None) -> Element: ...
    def anchor(self, anchor: _AnchorInput) -> Element:
        """Set placement anchor (``Anchor`` or one of the 13 ``AnchorName`` literals)."""
        ...
    def offset(self, dx: float, dy: float) -> Element: ...
    def clip(self, clip: _ClipInput) -> Element: ...
    def composite(self, *, opacity: float = 1.0, blend: _BlendLiteral = "normal") -> Element: ...
    def opacity(self, opacity: float) -> Element: ...
    def blend(self, blend: _BlendLiteral) -> Element: ...
    def isolation(self, isolation: Literal["auto", "isolate"]) -> Element: ...
    def path_effects(self, effects: Sequence[PathEffect]) -> Element: ...
    def fill(self, fill: _PaintInput | Literal[False] | None) -> Element:
        """Set, disable (``False``), or inherit (``None``) element fill.

        Accepts ``Paint``, ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, a namespaced color string (``css:``, ``xkcd:``,
        ``crayon:``), ``False``, or ``None``.
        """
        ...
    def fill_rule(self, rule: Literal["nonzero", "evenodd"]) -> Element: ...
    def stroke(self, stroke: _StrokeInput | Literal[False] | None) -> Element:
        """Set, disable (``False``), or inherit (``None``) element stroke.

        Accepts ``Stroke``, or a 1 px shorthand via ``Paint``, ``Color``,
        ``OpaqueColor``, ASCII hex ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced
        color string (``css:``, ``xkcd:``, ``crayon:``), plus ``False`` or ``None``.
        """
        ...
    def point_shape(self, shape: PointShape | _PointShape) -> Element: ...
    def point_size(self, expression: MappingExpression, /, *, scale: SizeScale) -> Element: ...
    def point_radius(self, radius: float) -> Element: ...
    def point_outline(self, stroke: _StrokeInput | Literal[False] | None) -> Element:
        """Set, disable (``False``), or inherit (``None``) point outline stroke.

        Accepts ``Stroke``, or a 1 px shorthand via ``Paint``, ``Color``,
        ``OpaqueColor``, ASCII hex ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced
        color string (``css:``, ``xkcd:``, ``crayon:``), plus ``False`` or ``None``.
        """
        ...
    def arrow(self, arrow: ArrowStyle) -> Element: ...
    def bracket_text(self, text: str | Text) -> Element: ...
    def bracket_shape(self, shape: Literal["curly", "square"]) -> Element: ...
    def bracket_side(self, side: Literal["left", "right"]) -> Element: ...
    def bracket_depth_px(self, depth: float) -> Element: ...
    def bracket_offset_px(self, offset: float) -> Element: ...
    def viewport(self, rect: Rect | tuple[float, float, float, float]) -> Element: ...
    def range_effect(self, effect: Literal["exclude", "include"]) -> Element: ...
    def width(self, width: float) -> Element: ...
    def height(self, height: float) -> Element: ...
    @property
    def local_ink_bounds(self) -> InkExtent: ...
    @property
    def get_name(self) -> str | None: ...
    @property
    def has_custom_callback(self) -> bool: ...
    @property
    def role(self) -> ElementRole: ...
    def get_elements(self) -> tuple[Element, ...] | None: ...
    def get_symbol(self) -> Element | None: ...
    def get_path(self) -> Path2D | None: ...
    def get_path_text(self) -> PathText | None: ...
    def get_text(self) -> Text | None: ...
    def get_connector(self) -> ConnectorSpec | None: ...
    def get_at(self) -> TextPosition | None: ...
    def get_scale_bar(self) -> tuple[float, Unit | None, str] | None: ...
    def get_bracket(self) -> BracketSpec | None: ...
    def get_bracket_depth_px(self) -> float | None: ...
    def get_bracket_offset_px(self) -> float | None: ...
    def with_path(self, path: Path2D, /) -> Element: ...
    def with_endpoints(self, start: PlacePoint, end: PlacePoint) -> Element: ...
    def with_curve(self, curve: CurveShape) -> Element: ...
    def shrink_px(self, start: float, end: float) -> Element: ...
    def properties(self) -> ElementProperties: ...
    def data_roles(self, *, role: DataRole | None = None) -> tuple[DataRoleInfo, ...]: ...
    def values(self, role: DataSelector, /) -> DataValue: ...
    def numeric(self, role: DataSelector, /) -> NumericValues: ...
    def category(self, role: DataSelector, /) -> CategoryValues: ...
    def boolean(self, role: DataSelector, /) -> BooleanValues: ...
    def axis(self, role: DataSelector, /) -> AxisValues: ...

@final
class Layer:
    def get_point_labels(self) -> PointLabels | None: ...
    def get_point_target(self) -> FacetCell | Literal["all"] | tuple[PanelPath, ...] | None: ...
    def get_annotation_target(self) -> FacetCell | Literal["all"] | tuple[PanelPath, ...] | None: ...
    def get_point_split(self) -> FacetBinding | None: ...
    def __new__(
        cls,
        elements: Element | Sequence[Element],
        *,
        stat: Stat | None = None,
        weights: object | None = None,
        compare_key: object | None = None,
        data: object | None = None,
        x: object | None = None,
        y: object | None = None,
        hue: object | None = None,
        group: object | None = None,
        source_rows: object | None = None,
        x0: object | None = None,
        y0: object | None = None,
        x1: object | None = None,
        y1: object | None = None,
        lower: object | None = None,
        upper: object | None = None,
        text: object | None = None,
        cx: object | None = None,
        cy: object | None = None,
        radius: object | None = None,
        start: object | None = None,
        stop: object | None = None,
        sweep: object | None = None,
        angle_unit: Literal["degree", "radian"] = "degree",
        name: str | None = None,
        clip: _ClipInput | None = None,
        transform: _TransformInput | None = None,
        x_axis: Literal["x", "y"] | AxisRef | None = None,
        y_axis: Literal["x", "y"] | AxisRef | None = None,
        point_color: ColorChannel | Color | str | None = None,
        point_size: tuple[object, SizeScale] | None = None,
        line_width: tuple[object, WidthScale] | None = None,
        include_in_domain: bool = True,
        visible: bool = True,
    ) -> Layer: ...
    def copy(self) -> Layer: ...
    def get_stat(self) -> Stat | None: ...
    def stat(self, stat: Stat) -> Layer: ...
    def stat_result(self, *, cancel: CancelToken | None = None) -> tuple[StatResult, ...]: ...
    def set_elements(self, elements: Element | Sequence[Element]) -> Layer: ...
    @property
    def get_name(self) -> str | None: ...
    def get_elements(self) -> tuple[Element, ...] | None: ...
    def properties(self) -> ElementProperties: ...
    @property
    def reference(self) -> ElementRef: ...
    def get_significance(self) -> tuple[SignificanceAnnotation, ...] | None: ...
    def get_significance_layout(self) -> SignificanceLayout | None: ...
    def data_roles(self, *, role: DataRole | None = None) -> tuple[DataRoleInfo, ...]: ...
    def values(self, role: DataSelector, /) -> DataValue: ...
    def numeric(self, role: DataSelector, /) -> NumericValues: ...
    def category(self, role: DataSelector, /) -> CategoryValues: ...
    def boolean(self, role: DataSelector, /) -> BooleanValues: ...
    def axis(self, role: DataSelector, /) -> AxisValues: ...

@final
class AxisValues:
    def __new__(cls, _unavailable: NoReturn, /) -> AxisValues: ...
    @property
    def value(self) -> NumericValues | CategoryValues | RawKeyValues | DateValues | TimeValues | DurationValues: ...
    def get_numeric(self) -> NumericValues | None: ...
    def get_category(self) -> CategoryValues | None: ...
    def get_keys(self) -> RawKeyValues | None: ...
    def get_date(self) -> DateValues | None: ...
    def get_instant(self) -> TimeValues | None: ...
    def get_duration(self) -> DurationValues | None: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> float | RawKey | None: ...
    def __iter__(self) -> Iterator[float | RawKey | None]: ...
    def is_valid(self, index: int, /) -> bool: ...

@final
class DataRoleRef:
    def __new__(cls, _unavailable: NoReturn, /) -> DataRoleRef: ...
    @property
    def role(self) -> DataRole | None: ...
    @property
    def owner(self) -> ElementRef | None: ...
    @property
    def domain(self) -> DataDomainRef | None: ...

@final
class GroupKey:
    def __new__(cls, _unavailable: NoReturn, /) -> GroupKey: ...
    @staticmethod
    def single(key: RawKey, /) -> GroupKey: ...
    @staticmethod
    def tuple(keys: Sequence[RawKey], /) -> GroupKey: ...
    @property
    def keys(self) -> _tuple[RawKey, ...]: ...
    def get_single(self) -> RawKey | None: ...
    def get_tuple(self) -> _tuple[RawKey, ...] | None: ...

@final
class GroupKeys:
    def __new__(cls, dimensions: Sequence[GroupDimension | RawKey], columns: Sequence[AxisValues | NumericValues | CategoryValues | RawKeyValues]) -> GroupKeys: ...
    @property
    def dimensions(self) -> tuple[GroupDimension | RawKey, ...]: ...
    @property
    def columns(self) -> tuple[AxisValues, ...]: ...
    @property
    def keys(self) -> tuple[GroupKey, ...]: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int, /) -> GroupKey: ...

@final
class DataDomainRef:
    def __new__(cls, _unavailable: NoReturn, /) -> DataDomainRef: ...
    @property
    def owner(self) -> ElementRef | None: ...
    @property
    def group_key(self) -> GroupKey | None: ...


@final
class DataRoleInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> DataRoleInfo: ...
    @property
    def cf_reference(self) -> CfTimeReference | None: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def unit_declaration(self) -> str | None: ...
    @property
    def reference(self) -> DataRoleRef: ...
    @property
    def role(self) -> DataRole | None: ...
    @property
    def plot_kind(self) -> PlotKind | None: ...
    @property
    def value_type(self) -> DataValueType: ...
    @property
    def array_type(self) -> ArrayValueType | None: ...
    @property
    def axis_type(self) -> AxisValueType | None: ...
    @property
    def shape(self) -> tuple[int, ...] | None: ...
    @property
    def name(self) -> str | None: ...
    @property
    def domain(self) -> DataDomainRef | None: ...
    @property
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    @property
    def source(self) -> DataSourceRef | None: ...
    @property
    def selector(self) -> BindingSelector | None: ...

@final
class DataDomainInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> DataDomainInfo: ...
    @property
    def reference(self) -> DataDomainRef: ...
    @property
    def shape(self) -> tuple[int, ...]: ...
    @property
    def keys(self) -> RawKeyValues | None: ...
    @property
    def axis_keys(self) -> tuple[RawKeyValues, ...] | None: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    @property
    def components(self) -> tuple[DataComponentInfo, ...]: ...

@final
class ComponentPathPart:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentPathPart: ...
    @property
    def kind(self) -> ComponentPathKind: ...
    @property
    def value(self) -> str | int | RawKey: ...

@final
class DataComponentInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> DataComponentInfo: ...
    @property
    def cf_reference(self) -> CfTimeReference | None: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def unit_declaration(self) -> str | None: ...
    @property
    def path(self) -> tuple[ComponentPathPart, ...]: ...
    @property
    def name(self) -> str | None: ...
    @property
    def value_type(self) -> DataValueType | None: ...
    @property
    def array_type(self) -> ArrayValueType | None: ...
    @property
    def axis_type(self) -> AxisValueType | None: ...
    @property
    def shape(self) -> tuple[int, ...] | None: ...
    @property
    def nullable(self) -> bool: ...
    @property
    def has_nulls(self) -> bool: ...
    @property
    def sources(self) -> tuple[DataSourceInfo, ...]: ...

@final
class MemberAddress:
    def __new__(cls, _unavailable: NoReturn, /) -> MemberAddress: ...
    @staticmethod
    def slot(value: int) -> MemberAddress: ...
    @staticmethod
    def index(value: tuple[int, ...]) -> MemberAddress: ...
    @staticmethod
    def row_id(value: int) -> MemberAddress: ...
    @staticmethod
    def key(value: RawKey) -> MemberAddress: ...
    @property
    def kind(self) -> MemberAddressKind: ...
    @property
    def value(self) -> int | tuple[int, ...] | RawKey: ...

@final
class SourceMembers:
    def __new__(cls, _unavailable: NoReturn, /) -> SourceMembers: ...
    @property
    def entries(self) -> tuple[SourceMembersEntry, ...]: ...

@final
class SourceMembersEntry:
    def __new__(cls, _unavailable: NoReturn, /) -> SourceMembersEntry: ...
    @property
    def source(self) -> DataSourceInfo: ...
    @property
    def domain(self) -> DataDomainInfo: ...
    @property
    def field_key(self) -> RawKey | None: ...
    @property
    def members(self) -> tuple[SourceMember, ...] | None: ...

@final
class SourceMember:
    def __new__(cls, _unavailable: NoReturn, /) -> SourceMember: ...
    @property
    def address(self) -> MemberAddress: ...
    @property
    def key(self) -> RawKey | None: ...
    @property
    def row_id(self) -> int | None: ...

@final
class DataValue:
    def __new__(cls, _unavailable: NoReturn, /) -> DataValue: ...
    @property
    def info(self) -> DataRoleInfo: ...
    @property
    def value(self) -> NativeDataValue: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    def numeric(self) -> NumericValues: ...
    def category(self) -> CategoryValues: ...
    def boolean(self) -> BooleanValues: ...
    def axis(self) -> AxisValues: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int | tuple[int, ...], /) -> DataScalar | None: ...
    def __iter__(self) -> Iterator[DataScalar | None]: ...
    def is_valid(self, index: int | tuple[int, ...], /) -> bool: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...

@final
class PanelData:
    def __new__(cls, _unavailable: NoReturn, /) -> PanelData: ...
    @property
    def path(self) -> PanelPath: ...
    @property
    def slots(self) -> tuple[int, ...]: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    @property
    def x(self) -> NumericValues: ...
    @property
    def y(self) -> NumericValues: ...
    @property
    def value(self) -> NumericValues: ...
    @property
    def data(self) -> Mapping[DataRole | str, NativeDataValue]: ...
    def __len__(self) -> int: ...
    def data_roles(self, *, role: DataRole | None = None) -> tuple[DataRoleInfo, ...]: ...
    def values(self, selector: DataSelector, /) -> DataValue: ...
    def numeric(self, selector: DataSelector, /) -> NumericValues: ...
    def category(self, selector: DataSelector, /) -> CategoryValues: ...
    def boolean(self, selector: DataSelector, /) -> BooleanValues: ...
    def text_values(self, selector: DataSelector, /) -> TextValues: ...
    def estimate_status(self, selector: DataSelector, /) -> EstimateStatusBinding: ...
    def id(self, selector: DataSelector, /) -> IntegerValues: ...
    def key(self, selector: DataSelector, /) -> RawKey: ...

@final
class NamedNumericValues:
    def __new__(cls, _unavailable: NoReturn, /) -> NamedNumericValues: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def unit_declaration(self) -> str | None: ...
    @property
    def key(self) -> RawKey: ...
    @property
    def values(self) -> NumericValues: ...

@final
class VariableValues:
    def __new__(cls, _unavailable: NoReturn, /) -> VariableValues: ...
    @property
    def variables(self) -> tuple[NamedNumericValues, ...]: ...
    @property
    def x_variables(self) -> tuple[NamedNumericValues, ...]: ...
    @property
    def y_variables(self) -> tuple[NamedNumericValues, ...]: ...
    @property
    def is_corner(self) -> bool: ...
    def __len__(self) -> int: ...
    def get(self, key: RawKey, /) -> NumericValues: ...
    def get_at(self, index: int, /) -> NamedNumericValues: ...

@final
class Bounds:
    def __new__(cls, _unavailable: NoReturn, /) -> Bounds: ...
    @property
    def lower(self) -> NumericValues: ...
    @property
    def upper(self) -> NumericValues: ...

@final
class NamedKeyValues:
    def __new__(cls, _unavailable: NoReturn, /) -> NamedKeyValues: ...
    @property
    def key(self) -> _RawKey: ...
    @property
    def values(self) -> _KeyValues: ...

@final
class KeyColumns:
    def __new__(cls, _unavailable: NoReturn, /) -> KeyColumns: ...
    @property
    def columns(self) -> tuple[NamedKeyValues, ...]: ...
    def __len__(self) -> int: ...
    def get(self, key: _RawKey) -> _KeyValues: ...

@final
class AlphaMapping:
    def __new__(cls, _unavailable: NoReturn, /) -> AlphaMapping: ...
    @staticmethod
    def linear(domain: Sequence[float], range: Sequence[float]) -> AlphaMapping: ...
    @staticmethod
    def log10(domain: Sequence[float], range: Sequence[float]) -> AlphaMapping: ...
    @staticmethod
    def categorical(entries: Sequence[tuple[_RawKey, float]]) -> AlphaMapping: ...
    @staticmethod
    def threshold(boundaries: Sequence[float], alphas: Sequence[float]) -> AlphaMapping: ...
    @overload
    @staticmethod
    def continuous(
        domain: Sequence[float],
        evaluated_or_mapper: Sequence[tuple[float, float]],
    ) -> AlphaMapping: ...
    @overload
    @staticmethod
    def continuous(
        domain: Sequence[float],
        evaluated_or_mapper: Callable[[float], float],
        *,
        samples: Sequence[float] = (),
    ) -> AlphaMapping: ...
    def get_linear(self) -> tuple[tuple[float, float], tuple[float, float]] | None: ...
    def get_log10(self) -> tuple[tuple[float, float], tuple[float, float]] | None: ...
    def get_continuous(self) -> tuple[tuple[float, float], tuple[tuple[float, float], ...]] | None: ...
    def get_categorical(self) -> tuple[tuple[_RawKey, float], ...] | None: ...
    def get_threshold(self) -> tuple[tuple[float, ...], tuple[float, ...]] | None: ...

@final
class AlphaValues:
    def __new__(cls, name: str, values: list[float] | list[int] | tuple[float, ...]) -> AlphaValues: ...
    @property
    def name(self) -> str: ...
    @property
    def values(self) -> tuple[float, ...]: ...
    @property
    def semantics(self) -> Literal["undeclared", "continuous", "categorical", "threshold"]: ...
    def __len__(self) -> int: ...
    def __getitem__(self, index: int) -> float: ...
    def __iter__(self) -> Iterator[float]: ...
    def get(self, index: int) -> float | None: ...
    def select(self, indices: Sequence[int]) -> AlphaValues: ...
    def get_numeric_source(self) -> NumericValues | None: ...
    def get_category_source(self) -> _KeyValues | None: ...
    def get_threshold_indices(self) -> tuple[int, ...] | None: ...
    def get_mapping(self) -> AlphaMapping: ...
    def examples(self) -> tuple[tuple[float, float], ...]: ...

@final
class _AlphaEncoding:
    @staticmethod
    def theme() -> _AlphaEncoding: ...
    @staticmethod
    def fixed(alpha: float) -> _AlphaEncoding: ...
    @staticmethod
    def observations(values: AlphaValues) -> _AlphaEncoding: ...
    @staticmethod
    def single(values: AlphaValues) -> _AlphaEncoding: ...
    @property
    def values(self) -> AlphaValues | None: ...
    def is_theme(self) -> bool: ...
    def get_fixed(self) -> float | None: ...
    def get_observations(self) -> AlphaValues | None: ...
    def get_single(self) -> AlphaValues | None: ...
    def get_keyed(self) -> tuple[KeyColumns, AlphaValues] | None: ...
    def get_bins(self) -> tuple[Bounds, KeyColumns, AlphaValues] | None: ...

_ColorSpaceLiteral = Literal[
    "srgb", "srgb_linear", "hsl", "hsv", "hsluv", "oklab", "oklch", "cielab", "cielch", "display_p3",
]
_HueDirLiteral = Literal["shorter", "longer", "increasing", "decreasing"]
_GamutLiteral = Literal["reduce_chroma", "clip_rgb", "error"]

@final
class Color:
    def __new__(cls, red: int, green: int, blue: int, *, alpha: float = 1.0) -> Color: ...
    @staticmethod
    def hex(value: str) -> Color:
        """Parse ASCII ``#RRGGBB`` (opaque) or ``#RRGGBBAA`` hex color."""
        ...
    @staticmethod
    def named(spec: str) -> Color:
        """Look up a vetted static opaque named color with an explicit namespace prefix.

        Accepted namespaces (no cross-catalog fallback):
        - ``"css:<name>"`` — 148 W3C CSS Color 4 named colors, ASCII case-insensitive
          (e.g. ``"css:steelblue"``, ``"css:green"`` = ``#008000``).
        - ``"xkcd:<name>"`` — 949 exact-spelling XKCD color survey entries
          (e.g. ``"xkcd:sky blue"``, ``"xkcd:green"`` = ``#15b01a``).
        - ``"crayon:<name>"`` — 120 exact-spelling Seaborn/Crayola crayon entries
          (e.g. ``"crayon:Green"`` = ``#1CAC78``).
        """
        ...
    @staticmethod
    def from_components(space: _ColorSpaceLiteral, components: tuple[float, float, float], *, alpha: float = 1.0, gamut: _GamutLiteral = "reduce_chroma") -> Color: ...
    def components(self, space: _ColorSpaceLiteral) -> tuple[float, float, float]: ...
    def mix(self, other: Color, t: float, *, space: _ColorSpaceLiteral = "oklab", hue_direction: _HueDirLiteral = "shorter", gamut: _GamutLiteral = "reduce_chroma") -> Color: ...
    def desaturate(self, proportion: float) -> Color: ...
    def saturate(self, factor: float) -> Color: ...
    @property
    def red(self) -> int: ...
    @property
    def green(self) -> int: ...
    @property
    def blue(self) -> int: ...
    @property
    def alpha(self) -> float: ...
    def copy_with(
        self, *, red: int = ..., green: int = ..., blue: int = ..., alpha: float = ...
    ) -> Color: ...

@final
class OpaqueColor:
    def __new__(cls, red: int, green: int, blue: int) -> OpaqueColor: ...
    @staticmethod
    def hex(value: str) -> OpaqueColor:
        """Parse strictly opaque ASCII ``#RRGGBB`` hex color (rejects 8-digit alpha hex)."""
        ...
    @staticmethod
    def named(spec: str) -> OpaqueColor:
        """Look up a vetted static opaque named color with an explicit namespace prefix.

        Accepted namespaces (no cross-catalog fallback):
        - ``"css:<name>"`` — 148 W3C CSS Color 4 named colors, ASCII case-insensitive
          (e.g. ``"css:steelblue"``, ``"css:green"`` = ``#008000``).
        - ``"xkcd:<name>"`` — 949 exact-spelling XKCD color survey entries
          (e.g. ``"xkcd:sky blue"``, ``"xkcd:green"`` = ``#15b01a``).
        - ``"crayon:<name>"`` — 120 exact-spelling Seaborn/Crayola crayon entries
          (e.g. ``"crayon:Green"`` = ``#1CAC78``).
        """
        ...
    @staticmethod
    def from_components(space: _ColorSpaceLiteral, components: tuple[float, float, float], *, gamut: _GamutLiteral = "reduce_chroma") -> OpaqueColor: ...
    def components(self, space: _ColorSpaceLiteral) -> tuple[float, float, float]: ...
    def mix(self, other: OpaqueColor, t: float, *, space: _ColorSpaceLiteral = "oklab", hue_direction: _HueDirLiteral = "shorter", gamut: _GamutLiteral = "reduce_chroma") -> OpaqueColor: ...
    def desaturate(self, proportion: float) -> OpaqueColor: ...
    def saturate(self, factor: float) -> OpaqueColor: ...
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
class FontFamilyReport:
    def __new__(cls, _unavailable: NoReturn, /) -> FontFamilyReport: ...
    @property
    def requested(self) -> str: ...
    @property
    def family(self) -> str | None: ...
    @property
    def discovery(self) -> FontDiscovery: ...
    @property
    def support(self) -> FontSupport: ...
    @property
    def variants(self) -> list[FontVariantReport]: ...
    @property
    def source_issues(self) -> list[FontSourceIssue]: ...
    @property
    def reason(self) -> str | None: ...

@final
class FontVariantReport:
    def __new__(cls, _unavailable: NoReturn, /) -> FontVariantReport: ...
    @property
    def style(self) -> FontStyle: ...
    @property
    def weight(self) -> int: ...
    @property
    def width(self) -> int: ...
    @property
    def name(self) -> str | None: ...
    @property
    def supported(self) -> bool: ...
    @property
    def reason(self) -> str | None: ...

@final
class FontSourceIssue:
    def __new__(cls, _unavailable: NoReturn, /) -> FontSourceIssue: ...
    @property
    def path(self) -> Path: ...
    @property
    def face_index(self) -> int | None: ...
    @property
    def reason(self) -> str: ...

def font_families(*, cancel: CancelToken | None = None) -> list[str]: ...
@overload
def check_fonts(families: str | list[str], *, all: Literal[False] = False, cancel: CancelToken | None = None) -> list[FontFamilyReport]: ...
@overload
def check_fonts(*, all: Literal[True], cancel: CancelToken | None = None) -> list[FontFamilyReport]: ...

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
        family: str | list[str],
        color: _ColorInput,
        font_size: float,
        weight: _Weight,
        line_height: float,
    ) -> TextTheme:
        """Create a complete text theme role.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def family(self) -> list[str]: ...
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
        family: str | list[str] = ...,
        color: _ColorInput = ...,
        font_size: float = ...,
        weight: _Weight = ...,
        line_height: float = ...,
    ) -> TextTheme:
        """Return a derived text theme. ``color`` accepts ``Color | OpaqueColor | str``."""
        ...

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
        panel_tag: TextTheme | None = None,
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
    def panel_tag(self) -> TextTheme: ...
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
        panel_tag: TextTheme = ...,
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
    def __new__(cls, *, canvas_root: _ColorInput, plot_panel: _ColorInput) -> SurfaceTheme:
        """Create a surface color theme.

        ``canvas_root`` and ``plot_panel`` accept ``Color``, ``OpaqueColor``,
        ASCII hex ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced named color
        (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def canvas_root(self) -> Color: ...
    @property
    def plot_panel(self) -> Color: ...
    def copy_with(
        self, *, canvas_root: _ColorInput = ..., plot_panel: _ColorInput = ...
    ) -> SurfaceTheme:
        """Return a derived surface theme. Color arguments accept ``Color | OpaqueColor | str``."""
        ...

@final
class Theme:
    def get_recipe(self, *, cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, cancel: CancelToken | None = None) -> Recipe: ...
    def with_font_family(self, family: str | list[str]) -> Theme: ...
    @staticmethod
    def context(theme: Theme) -> ContextManager[None]: ...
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
    def for_reading(self, context: Literal["paper", "screen", "presentation", "poster"]) -> Theme: ...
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
class _PanelRecipe:
    def __init__(self, recipe: Recipe, bindings: list[tuple[str, str]]) -> None: ...

@final
class LayoutTarget:
    def __new__(cls, _unavailable: NoReturn, /) -> LayoutTarget: ...
    @staticmethod
    def page(selector: str | int) -> LayoutTarget: ...
    @staticmethod
    def frame(selector: str | int) -> LayoutTarget: ...

_SchemaColumn = TypeVar("_SchemaColumn", bound=str | int)
_NullColumn = TypeVar("_NullColumn", bound=str | int)
_NullTokens = TypeVar("_NullTokens", bound=Sequence[str])

@final
class Recipe:
    def __new__(cls, _unavailable: NoReturn, /) -> Recipe: ...
    @staticmethod
    def schema() -> str: ...
    @staticmethod
    def template(task: str, *, input_mode: str | None = None) -> str: ...
    @staticmethod
    def template_tasks() -> list[str]: ...
    @staticmethod
    def template_modes(task: str) -> list[str]: ...
    @staticmethod
    def read(path: _Path, *, cancel: CancelToken | None = None) -> Recipe: ...
    def write(self, path: _Path, *, cancel: CancelToken | None = None) -> None: ...
    def theme(self) -> Theme: ...
    def style(self, *, owner: PanelPath | str | tuple[int, int] | None = None, cancel: CancelToken | None = None) -> Recipe: ...
    def build(self, bindings: Mapping[str, object] | None = None, *, cancel: CancelToken | None = None) -> Theme | _Plot | _Canvas | _Faceted | CompositionPlan | Pages | Frames: ...
    def composition(self, bindings: Mapping[str, object] | None = None, *, cancel: CancelToken | None = None) -> CompositionPlan: ...
    def placements(self, bindings: Mapping[str, object] | None = None, *, cancel: CancelToken | None = None) -> list[Placement]: ...
    def check(self, bindings: Mapping[str, object] | None = None, *, cancel: CancelToken | None = None) -> None: ...
    def run(
        self, *, bindings: Mapping[str, object] | None = None,
        action: Literal["image", "pages", "animation", "layout"] | None = None, output: _Path | None = None,
        cancel: CancelToken | None = None,
        layout_target: LayoutTarget | None = None,
    ) -> Output | LayoutReport | None: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["apng"] | None = None,
        loop_count: int = 1, compression: PngCompression | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["gif"] | None = None,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: None = None, matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["gif"] | None = None,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: float | None = None, matte: None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["webp"] | None = None,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["webp"] | None = None,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["avif"] | None = None,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None, full_range: bool = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["avif"] | None = None,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        chroma: Literal["444"] | None = None, full_range: Literal[True] = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["mp4"] | None = None,
        codec: Literal["h264"] = "h264", matte: OpaqueColor | Color | None = None,
        fps: int | Fraction | None = None, sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["webm"] | None = None,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["webm"] | None = None,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: Literal["preserve"],
        matte: None = None, fps: int | Fraction | None = None, sizing: Literal["source"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["mkv"] | None = None,
        codec: Literal["ffv1"] = "ffv1", pixel_format: Literal["bgra8"] = "bgra8",
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["mov"] | None = None,
        codec: Literal["prores"] = "prores",
        profile: Literal["prores_422_hq", "prores_4444"] = "prores_422_hq", alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["mov"] | None = None,
        codec: Literal["prores"] = "prores", profile: Literal["prores_4444"],
        alpha: Literal["preserve"], matte: None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["html"] | None = None,
        playback: Literal["frames"] = "frames", loop_count: int = 1, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path,
        device: Literal["html"] | None = None,
        playback: Literal["video"], video: Literal["webm", "mp4"], loop_count: int = 1,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['html'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['svg'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['svgz'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['rgba'], width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['pict'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['png'] = "png", dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['avif'], quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['jp2'], lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['jpeg'], quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['webp'], lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['bmp'], dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['ppm'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["pages"], output: _Path, device: Literal["zip"], image: Literal['sgi'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['html'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['svg'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['svgz'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['rgba'], width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['pict'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['png'] = "png", dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['avif'], quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['jp2'], lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['jpeg'], quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['webp'], lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['bmp'], dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['ppm'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["animation"], output: _Path, device: Literal["zip"], image: Literal['sgi'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,

    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["image"], output: _Path,
        device: Literal["pgf", "pgf_bundle"] | None = None,
        text: Literal["outline", "document"] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: Color | OpaqueColor | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["image", "pages"], output: _Path,
        device: Literal["pictex"] | None = None,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: Color | OpaqueColor | None = None,
    ) -> Recipe: ...
    @overload
    def set_output(
        self, *, action: Literal["image", "pages", "layout"], output: _Path | None = None,
        layout_target: LayoutTarget | None = None,
        primary: int | None = None, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool | None = None, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None,
        alpha: bool | None = None, icc: bytes | None = None, ratio: float | None = None,
        layers: Literal["merged", "native"] | None = None,
        units_per_inch: int | None = None,
        device: _OtherFormatName | None = None, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        preserve_text: bool | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, compression: PngCompression | Literal["rle", "deflate", "lzw"] | None = None,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None,
        threshold: float | None = None, comment: str | None = None,
        lossless: bool | None = None, quality: int | None = None,
        bit_depth: Literal[24, 32] | None = None, encoding: Literal["p3", "p6"] | None = None,
        maxval: int | None = None, transfer: Literal["bt709", "srgb"] | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: Color | OpaqueColor | None = None,
    ) -> Recipe: ...
    def bindings(self) -> list[BindingInfo]: ...
    def warnings(self) -> list[RecipeIssue]: ...
    def rename_binding(self, old: str, new: str) -> Recipe: ...
    def set_selector(
        self, role: str, selector: object = None, *, key: object = None, keys: Sequence[object] | None = None,
        index: int | None = None, indices: Sequence[int] | slice | Mapping[str, int] | None = None,
        all: bool = False, numeric_only: bool = False,
    ) -> Recipe: ...
    @overload
    def set_binding_source(
        self, name: str, path: _Path | None = None, *, binding: str | None = None, key: object = None,
        keys: Sequence[object] | None = None, index: int | None = None,
        indices: Sequence[int] | slice | Mapping[str, int] | None = None,
        format: str | None = None, delimiter: str | None = None, encoding: str | None = None,
        has_header: bool | None = None, schema: dict[str | int, str] | None = None,
        null_values: Sequence[str] | dict[str | int, _NullTokens] | None = None, key_map: dict[Hashable, object] | None = None,
    ) -> Recipe: ...
    @overload
    def set_binding_source(
        self, name: str, path: _Path | None = None, *, binding: str | None = None, key: object = None,
        keys: Sequence[object] | None = None, index: int | None = None,
        indices: Sequence[int] | slice | Mapping[str, int] | None = None,
        format: str | None = None, delimiter: str | None = None, encoding: str | None = None,
        has_header: bool | None = None, schema: dict[_SchemaColumn, str] | None = None,
        null_values: Sequence[str] | dict[_NullColumn, _NullTokens] | None = None, key_map: dict[Hashable, object] | None = None,
    ) -> Recipe: ...
    @overload
    def add_binding(
        self, name: str, path: _Path | None = None, *, binding: str | None = None, key: object = None,
        keys: Sequence[object] | None = None, index: int | None = None,
        indices: Sequence[int] | slice | Mapping[str, int] | None = None,
        format: str | None = None, delimiter: str | None = None, encoding: str | None = None,
        has_header: bool | None = None, schema: dict[str | int, str] | None = None,
        null_values: Sequence[str] | dict[str | int, _NullTokens] | None = None, key_map: dict[Hashable, object] | None = None,
    ) -> Recipe: ...
    @overload
    def add_binding(
        self, name: str, path: _Path | None = None, *, binding: str | None = None, key: object = None,
        keys: Sequence[object] | None = None, index: int | None = None,
        indices: Sequence[int] | slice | Mapping[str, int] | None = None,
        format: str | None = None, delimiter: str | None = None, encoding: str | None = None,
        has_header: bool | None = None, schema: dict[_SchemaColumn, str] | None = None,
        null_values: Sequence[str] | dict[_NullColumn, _NullTokens] | None = None, key_map: dict[Hashable, object] | None = None,
    ) -> Recipe: ...

@final
class BindingSource:
    def __new__(cls, _unavailable: NoReturn, /) -> BindingSource: ...
    @property
    def path(self) -> Path | None: ...
    @property
    def binding(self) -> str | None: ...
    @property
    def selector(self) -> BindingSelector | None: ...

@final
class BindingRequirement:
    @property
    def source_unit(self) -> Unit | None: ...
    @property
    def target_unit(self) -> UnitTarget | None: ...
    @property
    def equivalency(self) -> Equivalency | None: ...
    @property
    def observed_unit(self) -> Unit | None: ...
    @property
    def observed_column_units(self) -> list[tuple[BindingSelector, Unit]]: ...
    def __new__(cls, _unavailable: NoReturn, /) -> BindingRequirement: ...
    @property
    def temporal_type(self) -> AxisValueType | None: ...
    @property
    def cf_reference(self) -> CfTimeReference | None: ...
    @property
    def role(self) -> str: ...
    @property
    def selector(self) -> BindingSelector: ...
    @property
    def binding_path(self) -> list[str]: ...
    @property
    def selectors(self) -> list[BindingSelector]: ...
    @property
    def value_type(self) -> Literal["numeric", "category", "text_values", "table_rows", "table_columns", "table_column", "cell_value", "key", "column_index", "boolean", "record_id", "numeric_variables", "rgba8", "estimate_status", "significance_targets", "significance_marks", "facet_cells", "asset", "formula_box", "raincloud_geometry", "path2d", "frozen", "native"]: ...
    @property
    def shape(self) -> list[str]: ...

@final
class BindingInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> BindingInfo: ...
    @property
    def name(self) -> str: ...
    @property
    def source(self) -> BindingSource | None: ...
    @property
    def requirements(self) -> list[BindingRequirement]: ...

@final
class RecipeIssue:
    def __new__(cls, _unavailable: NoReturn, /) -> RecipeIssue: ...
    @property
    def field(self) -> str: ...
    @property
    def binding(self) -> str: ...
    @property
    def reason(self) -> str: ...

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
    def __new__(
        cls,
        *,
        stroke: StrokeTheme,
        length: int,
        x_major_direction: Literal["outward", "inward", "both"] = "outward",
        x_minor_direction: Literal["outward", "inward", "both"] = "outward",
        y_major_direction: Literal["outward", "inward", "both"] = "outward",
        y_minor_direction: Literal["outward", "inward", "both"] = "outward",
    ) -> TickTheme: ...
    @property
    def stroke(self) -> StrokeTheme: ...
    @property
    def length(self) -> int: ...
    @property
    def x_major_direction(self) -> Literal["outward", "inward", "both"]: ...
    @property
    def x_minor_direction(self) -> Literal["outward", "inward", "both"]: ...
    @property
    def y_major_direction(self) -> Literal["outward", "inward", "both"]: ...
    @property
    def y_minor_direction(self) -> Literal["outward", "inward", "both"]: ...
    def copy_with(
        self,
        *,
        stroke: StrokeTheme = ...,
        length: int = ...,
        x_major_direction: Literal["outward", "inward", "both"] = ...,
        x_minor_direction: Literal["outward", "inward", "both"] = ...,
        y_major_direction: Literal["outward", "inward", "both"] = ...,
        y_minor_direction: Literal["outward", "inward", "both"] = ...,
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
        colorbar_tick_direction: Literal["outward", "inward", "both"] | None = "outward",
    ) -> LegendTheme: ...
    @property
    def spacing(self) -> LegendSpacing: ...
    @property
    def gradient_lengths(self) -> GradientLengths: ...
    @property
    def frame(self) -> LegendFrameTheme | None: ...
    @property
    def colorbar_tick_direction(self) -> Literal["outward", "inward", "both"] | None: ...
    def copy_with(
        self,
        *,
        spacing: LegendSpacing = ...,
        gradient_lengths: GradientLengths = ...,
        frame: LegendFrameTheme | None = ...,
        colorbar_tick_direction: Literal["outward", "inward", "both"] | None = ...,
    ) -> LegendTheme: ...

@final
class LegendSpacing:
    def __new__(
        cls,
        *,
        padding: Insets | _LengthInput,
        key_width: RelativeSpacing,
        key_label_gap: RelativeSpacing,
        outside_gap: RelativeSpacing,
        shared_gap: RelativeSpacing,
        entry_gap: GridGap | _LengthInput,
        title_gap: RelativeSpacing,
        glyph_edge_padding: RelativeSpacing,
        inside_inset: Insets | _LengthInput,
        outside_inset: Insets | _LengthInput,
        section_gap: RelativeSpacing | None = None,
    ) -> LegendSpacing: ...
    @property
    def padding(self) -> Insets: ...
    @property
    def key_width(self) -> RelativeSpacing: ...
    @property
    def key_label_gap(self) -> RelativeSpacing: ...
    @property
    def outside_gap(self) -> RelativeSpacing: ...
    @property
    def shared_gap(self) -> RelativeSpacing: ...
    @property
    def entry_gap(self) -> GridGap: ...
    @property
    def title_gap(self) -> RelativeSpacing: ...
    @property
    def section_gap(self) -> RelativeSpacing: ...
    @property
    def glyph_edge_padding(self) -> RelativeSpacing: ...
    @property
    def inside_inset(self) -> Insets: ...
    @property
    def outside_inset(self) -> Insets: ...
    def copy_with(
        self,
        *,
        padding: Insets | _LengthInput = ...,
        key_width: RelativeSpacing = ...,
        key_label_gap: RelativeSpacing = ...,
        outside_gap: RelativeSpacing = ...,
        shared_gap: RelativeSpacing = ...,
        entry_gap: GridGap | _LengthInput = ...,
        title_gap: RelativeSpacing = ...,
        section_gap: RelativeSpacing = ...,
        glyph_edge_padding: RelativeSpacing = ...,
        inside_inset: Insets | _LengthInput = ...,
        outside_inset: Insets | _LengthInput = ...,
    ) -> LegendSpacing: ...

@final
class GradientLengths:
    def __new__(
        cls, *, minimum: RelativeSpacing, preferred: RelativeSpacing,
        thickness: RelativeSpacing | None = None, heatmap_fraction: float | None = 1.0,
    ) -> GradientLengths: ...
    @property
    def minimum(self) -> RelativeSpacing: ...
    @property
    def preferred(self) -> RelativeSpacing: ...
    @property
    def thickness(self) -> RelativeSpacing | None: ...
    @property
    def heatmap_fraction(self) -> float | None: ...
    def copy_with(
        self, *, minimum: RelativeSpacing = ..., preferred: RelativeSpacing = ...,
        thickness: RelativeSpacing | None = ..., heatmap_fraction: float | None = ...,
    ) -> GradientLengths: ...

@final
class LegendFrameTheme:
    def __new__(
        cls,
        *,
        fill: _ColorInput,
        outline: OutlineTheme | None = None,
        radius: RelativeSpacing,
    ) -> LegendFrameTheme:
        """Create a legend frame theme. ``fill`` accepts ``Color | OpaqueColor | str``."""
        ...
    @property
    def fill(self) -> Color: ...
    @property
    def outline(self) -> OutlineTheme | None: ...
    @property
    def radius(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        fill: _ColorInput = ...,
        outline: OutlineTheme | None = ...,
        radius: RelativeSpacing = ...,
    ) -> LegendFrameTheme:
        """Return a derived legend frame theme. ``fill`` accepts ``Color | OpaqueColor | str``."""
        ...

@final
class CompositionTheme:
    def __new__(
        cls,
        *,
        root_title_alignment: _Alignment,
        root_subtitle_alignment: _Alignment | None = None,
        root_caption_alignment: _Alignment,
        root_title_block: RootTitleSpacing,
        root_padding: Insets | _LengthInput,
        panel_edge_clearance: Insets | _LengthInput,
        text_panel: TextPanelSpacing,
        facet_gap: GridGap | _LengthInput,
        canvas_grid_gap: GridGap | _LengthInput,
        matrix_gap: GridGap | _LengthInput,
        marginal_gap: GridGap | _LengthInput,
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
    def root_padding(self) -> Insets: ...
    @property
    def panel_edge_clearance(self) -> Insets: ...
    @property
    def text_panel(self) -> TextPanelSpacing: ...
    @property
    def facet_gap(self) -> GridGap: ...
    @property
    def canvas_grid_gap(self) -> GridGap: ...
    @property
    def matrix_gap(self) -> GridGap: ...
    @property
    def marginal_gap(self) -> GridGap: ...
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
        root_padding: Insets | _LengthInput = ...,
        panel_edge_clearance: Insets | _LengthInput = ...,
        text_panel: TextPanelSpacing = ...,
        facet_gap: GridGap | _LengthInput = ...,
        canvas_grid_gap: GridGap | _LengthInput = ...,
        matrix_gap: GridGap | _LengthInput = ...,
        marginal_gap: GridGap | _LengthInput = ...,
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
class Length:
    def __new__(cls, _unavailable: NoReturn, /) -> Length: ...
    @staticmethod
    def em(value: float | RelativeSpacing) -> Length: ...
    @staticmethod
    def px(value: float | RelativeSpacing) -> Length: ...
    @staticmethod
    def short_side(value: float | RelativeSpacing) -> Length: ...
    @property
    def unit(self) -> Literal["em", "px", "short_side"]: ...
    @property
    def value(self) -> RelativeSpacing: ...

_LengthInput = Length | RelativeSpacing | float

@final
class Insets:
    def __new__(
        cls, *, left: _LengthInput = ..., right: _LengthInput = ...,
        bottom: _LengthInput = ..., top: _LengthInput = ...
    ) -> Insets: ...
    @staticmethod
    def all(value: _LengthInput) -> Insets: ...
    @staticmethod
    def symmetric(horizontal: _LengthInput, vertical: _LengthInput) -> Insets: ...
    @property
    def left(self) -> Length: ...
    @property
    def right(self) -> Length: ...
    @property
    def bottom(self) -> Length: ...
    @property
    def top(self) -> Length: ...

@final
class GridGap:
    def __new__(cls, *, row: _LengthInput = ..., column: _LengthInput = ...) -> GridGap: ...
    @staticmethod
    def all(value: _LengthInput) -> GridGap: ...
    @property
    def row(self) -> Length: ...
    @property
    def column(self) -> Length: ...

@final
class TrackSize:
    def __new__(cls, _unavailable: NoReturn, /) -> TrackSize: ...
    @staticmethod
    def natural() -> TrackSize: ...
    @staticmethod
    def fixed(css_px: float) -> TrackSize: ...
    @staticmethod
    def weight(w: float) -> TrackSize: ...
    @staticmethod
    def minmax(min_px: float, max_px: float) -> TrackSize: ...
    @staticmethod
    def aspect(opposite_index: SupportsIndex, width_per_height: float) -> TrackSize: ...

@final
class TextPanelSpacing:
    def __new__(
        cls, *, padding: Insets | _LengthInput, gap: RelativeSpacing
    ) -> TextPanelSpacing: ...
    @property
    def padding(self) -> Insets: ...
    @property
    def gap(self) -> RelativeSpacing: ...
    def copy_with(
        self, *, padding: Insets | _LengthInput = ..., gap: RelativeSpacing = ...
    ) -> TextPanelSpacing: ...

@final
class HeaderSpacing:
    def __new__(
        cls,
        *,
        column_header_padding: Insets | _LengthInput,
        row_header_padding: Insets | _LengthInput,
        row_title_padding: Insets | _LengthInput,
    ) -> HeaderSpacing: ...
    @property
    def column_header_padding(self) -> Insets: ...
    @property
    def row_header_padding(self) -> Insets: ...
    @property
    def row_title_padding(self) -> Insets: ...
    def copy_with(
        self,
        *,
        column_header_padding: Insets | _LengthInput = ...,
        row_header_padding: Insets | _LengthInput = ...,
        row_title_padding: Insets | _LengthInput = ...,
    ) -> HeaderSpacing: ...

@final
class FacetStripSpacing:
    def __new__(
        cls, *, padding: Insets | _LengthInput, content_clearance: RelativeSpacing
    ) -> FacetStripSpacing: ...
    @property
    def padding(self) -> Insets: ...
    @property
    def content_clearance(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        padding: Insets | _LengthInput = ...,
        content_clearance: RelativeSpacing = ...,
    ) -> FacetStripSpacing: ...

@final
class StrokeTheme:
    def __new__(
        cls, *, color: _ColorInput, width: float, pattern: _LinePattern
    ) -> StrokeTheme:
        """Create a themed stroke.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def color(self) -> Color: ...
    @property
    def width(self) -> float: ...
    @property
    def pattern(self) -> _LinePattern: ...
    def copy_with(
        self, *, color: _ColorInput = ..., width: float = ..., pattern: _LinePattern = ...
    ) -> StrokeTheme:
        """Return a derived stroke theme. ``color`` accepts ``Color | OpaqueColor | str``."""
        ...

@final
class SolidStrokeTheme:
    def __new__(cls, *, color: _ColorInput, width: float) -> SolidStrokeTheme:
        """Create a solid themed stroke.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def color(self) -> Color: ...
    @property
    def width(self) -> float: ...
    def copy_with(
        self, *, color: _ColorInput = ..., width: float = ...
    ) -> SolidStrokeTheme:
        """Return a derived solid stroke theme. ``color`` accepts ``Color | OpaqueColor | str``."""
        ...

@final
class OutlineTheme:
    def __new__(cls, *, color: _ColorInput, width: float) -> OutlineTheme:
        """Create an outline stroke theme.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def color(self) -> Color: ...
    @property
    def width(self) -> float: ...
    def copy_with(self, *, color: _ColorInput = ..., width: float = ...) -> OutlineTheme:
        """Return a derived outline theme. ``color`` accepts ``Color | OpaqueColor | str``."""
        ...

@final
class PointOutlineTheme:
    def __new__(
        cls, *, color: _ColorInput, width_ratio: RelativeSpacing
    ) -> PointOutlineTheme:
        """Create a point-outline theme.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def color(self) -> Color: ...
    @property
    def width_ratio(self) -> RelativeSpacing: ...
    def copy_with(
        self, *, color: _ColorInput = ..., width_ratio: RelativeSpacing = ...
    ) -> PointOutlineTheme:
        """Return a derived point-outline theme. ``color`` accepts ``Color | OpaqueColor | str``."""
        ...

@final
class DataOutlineTheme:
    def __new__(cls, _unavailable: NoReturn, /) -> DataOutlineTheme: ...
    @staticmethod
    def fixed(stroke: OutlineTheme) -> DataOutlineTheme: ...
    @staticmethod
    def mapped(width: float, alpha: float) -> DataOutlineTheme: ...
    @property
    def kind(self) -> Literal["fixed", "mapped"]: ...
    @property
    def fixed_stroke(self) -> OutlineTheme | None: ...
    @property
    def mapped_width(self) -> float | None: ...
    @property
    def mapped_alpha(self) -> float | None: ...
    def copy_with(
        self,
        *,
        fixed_stroke: OutlineTheme = ...,
        mapped_width: float = ...,
        mapped_alpha: float = ...,
    ) -> DataOutlineTheme: ...

@final
class DataFillTheme:
    def __new__(
        cls, *, fill_alpha: float, outline: DataOutlineTheme | None = None
    ) -> DataFillTheme: ...
    @property
    def fill_alpha(self) -> float: ...
    @property
    def outline(self) -> DataOutlineTheme | None: ...
    def copy_with(
        self, *, fill_alpha: float = ..., outline: DataOutlineTheme | None = ...
    ) -> DataFillTheme: ...

@final
class FixedFillTheme:
    def __new__(
        cls, *, color: _ColorInput, outline: OutlineTheme | None = None
    ) -> FixedFillTheme:
        """Create a fixed fill theme. ``color`` accepts ``Color | OpaqueColor | str``."""
        ...
    @property
    def color(self) -> Color: ...
    @property
    def outline(self) -> OutlineTheme | None: ...
    def copy_with(
        self, *, color: _ColorInput = ..., outline: OutlineTheme | None = ...
    ) -> FixedFillTheme: ...

@final
class PointTheme:
    def __new__(
        cls,
        *,
        fill_alpha: float,
        shape: _PointShape,
        outline: PointOutlineTheme | None = None,
    ) -> PointTheme: ...
    @property
    def fill_alpha(self) -> float: ...
    @property
    def shape(self) -> _PointShape: ...
    @property
    def outline(self) -> PointOutlineTheme | None: ...
    def copy_with(
        self,
        *,
        fill_alpha: float = ...,
        shape: _PointShape = ...,
        outline: PointOutlineTheme | None = ...,
    ) -> PointTheme: ...

@final
class DataLineTheme:
    def __new__(
        cls, *, width: float, alpha: float, pattern: _LinePattern
    ) -> DataLineTheme: ...
    @property
    def width(self) -> float: ...
    @property
    def alpha(self) -> float: ...
    @property
    def pattern(self) -> _LinePattern: ...
    def copy_with(
        self, *, width: float = ..., alpha: float = ..., pattern: _LinePattern = ...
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
    def __new__(cls, *, radius: int, fill_alpha: float) -> SupplementalPointTheme: ...
    @property
    def radius(self) -> int: ...
    @property
    def fill_alpha(self) -> float: ...
    def copy_with(
        self, *, radius: int = ..., fill_alpha: float = ...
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
        cls, *, path: _OpaqueColorInput, box_flier: _OpaqueColorInput
    ) -> NeutralPaintRoles:
        """Create neutral opaque paint roles.

        ``path`` and ``box_flier`` accept ``OpaqueColor``, opaque hex
        ``#RRGGBB``, or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def path(self) -> OpaqueColor: ...
    @property
    def box_flier(self) -> OpaqueColor: ...
    def copy_with(
        self, *, path: _OpaqueColorInput = ..., box_flier: _OpaqueColorInput = ...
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
        fill_alpha: float,
        cell_outline: OutlineTheme | None = None,
        missing_fill: _ColorInput,
        missing_row_outline: OutlineTheme | None = None,
        missing_key_outline: OutlineTheme | None = None,
        missing_cross: StrokeTheme,
        missing_cross_inset: RelativeSpacing,
    ) -> CellMarkRoles:
        """Create cell mark roles. ``missing_fill`` accepts ``Color | OpaqueColor | str``."""
        ...
    @property
    def fill_alpha(self) -> float: ...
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
        fill_alpha: float = ...,
        cell_outline: OutlineTheme | None = ...,
        missing_fill: _ColorInput = ...,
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
class TextFrameTheme:
    def __new__(
        cls,
        *,
        padding: Insets | _LengthInput,
        fill: _PaintInput | None = None,
        stroke: Stroke | None = None,
    ) -> TextFrameTheme: ...
    @property
    def padding(self) -> Insets: ...
    @property
    def fill(self) -> Paint | None: ...
    @property
    def stroke(self) -> Stroke | None: ...
    def copy_with(
        self,
        *,
        padding: Insets | _LengthInput = ...,
        fill: _PaintInput | None = ...,
        stroke: Stroke | None = ...,
    ) -> TextFrameTheme: ...

@final
class AnnotationTheme:
    def __new__(
        cls,
        *,
        significance: SignificanceGeometry,
        cells: CellAnnotationGeometry,
        estimates: EstimateAnnotationGeometry,
        point_label_gap: RelativeSpacing,
        panel_text_padding: Insets | _LengthInput,
        waterfall_shelf: ValueShelfSpacing,
        planning_backdrop: _OpaqueColorInput,
        text_frame: TextFrameTheme,
        label_leader: Stroke,
    ) -> AnnotationTheme:
        """Create annotation theme. ``planning_backdrop`` accepts ``OpaqueColor`` or opaque hex/namespaced ``str``."""
        ...
    @property
    def significance(self) -> SignificanceGeometry: ...
    @property
    def cells(self) -> CellAnnotationGeometry: ...
    @property
    def estimates(self) -> EstimateAnnotationGeometry: ...
    @property
    def point_label_gap(self) -> RelativeSpacing: ...
    @property
    def panel_text_padding(self) -> Insets: ...
    @property
    def waterfall_shelf(self) -> ValueShelfSpacing: ...
    @property
    def planning_backdrop(self) -> OpaqueColor: ...
    @property
    def text_frame(self) -> TextFrameTheme: ...
    @property
    def label_leader(self) -> Stroke: ...
    def copy_with(
        self,
        *,
        significance: SignificanceGeometry = ...,
        cells: CellAnnotationGeometry = ...,
        estimates: EstimateAnnotationGeometry = ...,
        point_label_gap: RelativeSpacing = ...,
        panel_text_padding: Insets | _LengthInput = ...,
        waterfall_shelf: ValueShelfSpacing = ...,
        planning_backdrop: _OpaqueColorInput = ...,
        text_frame: TextFrameTheme = ...,
        label_leader: Stroke = ...,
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
        value_padding: Insets | _LengthInput,
        null_row_padding: Insets | _LengthInput,
    ) -> CellAnnotationGeometry: ...
    @property
    def highlight_outline(self) -> OutlineTheme: ...
    @property
    def value_padding(self) -> Insets: ...
    @property
    def null_row_padding(self) -> Insets: ...
    def copy_with(
        self,
        *,
        highlight_outline: OutlineTheme = ...,
        value_padding: Insets | _LengthInput = ...,
        null_row_padding: Insets | _LengthInput = ...,
    ) -> CellAnnotationGeometry: ...

@final
class EstimateAnnotationGeometry:
    def __new__(
        cls,
        *,
        panel_inset: Insets | _LengthInput,
        guide_clearance: RelativeSpacing,
        numeric_label_gap: RelativeSpacing,
    ) -> EstimateAnnotationGeometry: ...
    @property
    def panel_inset(self) -> Insets: ...
    @property
    def guide_clearance(self) -> RelativeSpacing: ...
    @property
    def numeric_label_gap(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        panel_inset: Insets | _LengthInput = ...,
        guide_clearance: RelativeSpacing = ...,
        numeric_label_gap: RelativeSpacing = ...,
    ) -> EstimateAnnotationGeometry: ...

@final
class ValueShelfSpacing:
    def __new__(
        cls, *, padding: Insets | _LengthInput, gap: RelativeSpacing, row_gap: RelativeSpacing
    ) -> ValueShelfSpacing: ...
    @property
    def padding(self) -> Insets: ...
    @property
    def gap(self) -> RelativeSpacing: ...
    @property
    def row_gap(self) -> RelativeSpacing: ...
    def copy_with(
        self,
        *,
        padding: Insets | _LengthInput = ...,
        gap: RelativeSpacing = ...,
        row_gap: RelativeSpacing = ...,
    ) -> ValueShelfSpacing: ...

@final
class AccentPalette:
    def __new__(cls, seeds: Sequence[_OpaqueColorInput]) -> AccentPalette:
        """Create mark-accent seeds from ``OpaqueColor`` or opaque hex ``#RRGGBB`` / namespaced (``css:``, ``xkcd:``, ``crayon:``) strings."""
        ...
    @property
    def seeds(self) -> tuple[OpaqueColor, ...]: ...
    def copy_with(self, *, seeds: Sequence[_OpaqueColorInput] = ...) -> AccentPalette:
        """Return a derived accent palette. ``seeds`` accepts ``Sequence[OpaqueColor | str]``."""
        ...

_CvdModel: TypeAlias = Literal["protan", "deutan", "tritan"]
_CvdMode: TypeAlias = Literal["protan", "deutan", "tritan", "grayscale"]

@final
class CvdSpec:
    def __new__(cls, _unavailable: NoReturn, /) -> CvdSpec: ...
    @staticmethod
    def protan(severity: float = 1.0) -> CvdSpec: ...
    @staticmethod
    def deutan(severity: float = 1.0) -> CvdSpec: ...
    @staticmethod
    def tritan(severity: float = 1.0) -> CvdSpec: ...
    @staticmethod
    def grayscale() -> CvdSpec: ...
    @property
    def mode(self) -> _CvdMode: ...
    @property
    def severity(self) -> float | None: ...

def contrast_ratio(
    foreground: Color | OpaqueColor, background: Color | OpaqueColor,
    *, backdrop: OpaqueColor | Color | None = None,
) -> float: ...

@final
class QualitativePalette:
    def __new__(cls, _unavailable: NoReturn, /) -> QualitativePalette: ...
    @staticmethod
    def fixed(colors: Sequence[_OpaqueColorInput]) -> QualitativePalette:
        """Create a fixed qualitative palette.

        Each color accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``
        (rejecting translucent alpha), or a namespaced named color (``css:``,
        ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def extendable(colors: Sequence[_OpaqueColorInput]) -> QualitativePalette:
        """Create an extendable qualitative palette.

        Each color accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``
        (rejecting translucent alpha), or a namespaced named color (``css:``,
        ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def hls(n: int, *, hue: float = 0.0, saturation: float = 0.7, lightness: float = 0.55) -> QualitativePalette: ...
    @staticmethod
    def husl(n: int, *, hue: float = 0.0, saturation: float = 0.7, lightness: float = 0.55) -> QualitativePalette: ...
    @staticmethod
    def named(name: _QualitativePaletteName | str) -> QualitativePalette:
        """Load a vetted built-in named qualitative palette by exact identifier.

        Accepted names (see ``QualitativePalette.named_ids()``):
        - ``"seaborn:deep"`` (10 colors)
        - ``"seaborn:muted"`` (10 colors)
        - ``"seaborn:pastel"`` (10 colors)
        - ``"seaborn:colorblind"`` (10 colors)
        - ``"okabe_ito"`` (8 colors, Okabe & Ito 2008 colorblind-safe palette)
        - ``"tableau10"`` (10 colors)
        """
        ...
    @staticmethod
    def named_ids() -> tuple[str, ...]:
        """Return the complete tuple of built-in qualitative palette names accepted by ``named(...)``."""
        ...
    def sample(self, n: int) -> QualitativePalette: ...
    @overload
    def simulate_cvd(self, mode: _CvdModel, *, severity: float = 1.0) -> QualitativePalette: ...
    @overload
    def simulate_cvd(self, mode: _CvdMode | CvdSpec) -> QualitativePalette: ...
    def min_perceptual_distance(self, *, cvd: _CvdMode | CvdSpec | None = None) -> tuple[float, int, int] | None: ...
    @property
    def colors(self) -> tuple[OpaqueColor, ...]: ...
    @property
    def capacity(self) -> _PaletteCapacity: ...
    def copy_with(
        self, *, colors: Sequence[_OpaqueColorInput] = ..., capacity: _PaletteCapacity = ...
    ) -> QualitativePalette:
        """Return a derived palette. ``colors`` accepts ``Sequence[OpaqueColor | str]`` (opaque hex ``#RRGGBB`` or namespaced)."""
        ...

@final
class ColorStop:
    def __new__(cls, offset: float, color: _OpaqueColorInput) -> ColorStop:
        """Create an opaque gradient stop.

        ``color`` accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``
        (rejecting translucent alpha), or a namespaced named color (``css:``,
        ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def offset(self) -> float: ...
    @property
    def color(self) -> OpaqueColor: ...
    def copy_with(
        self, *, offset: float = ..., color: _OpaqueColorInput = ...
    ) -> ColorStop:
        """Return a derived stop. ``color`` accepts ``OpaqueColor | str`` (opaque hex ``#RRGGBB`` or namespaced)."""
        ...

_ColorStopInput: TypeAlias = ColorStop | tuple[float, _OpaqueColorInput]

@final
class SequentialGradient:
    def __new__(
        cls,
        stops: Sequence[_ColorStopInput],
        *,
        space: _ColorSpaceLiteral = "oklab",
        hue_direction: _HueDirLiteral = "shorter",
        gamut: _GamutLiteral = "reduce_chroma",
        cyclic: bool = False,
    ) -> SequentialGradient:
        """Create a sequential gradient from ordered opaque stops.

        Each item in ``stops`` accepts a ``ColorStop`` or an ``(offset, color)``
        tuple where ``color`` is ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``,
        or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def light(color: _OpaqueColorInput) -> SequentialGradient:
        """Create a light-to-``color`` sequential gradient.

        ``color`` accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``, or a
        namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def dark(color: _OpaqueColorInput) -> SequentialGradient:
        """Create a dark-to-``color`` sequential gradient.

        ``color`` accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``, or a
        namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def blend(colors: Sequence[_OpaqueColorInput], *, space: _ColorSpaceLiteral = "oklab") -> SequentialGradient:
        """Create an evenly spaced sequential gradient through ``colors``.

        Each color accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``, or a
        namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def cubehelix(*, start: float = 0.0, rot: float = 0.4, gamma: float = 1.0, hue: float = 0.8, light: float = 0.85, dark: float = 0.15, reverse: bool = False, stops: int = 16) -> SequentialGradient: ...
    @staticmethod
    def concat(segments: Sequence[tuple[float, float, SequentialGradient]]) -> SequentialGradient: ...
    @property
    def stops(self) -> tuple[ColorStop, ...]: ...
    @property
    def space(self) -> _ColorSpaceLiteral: ...
    @property
    def hue_direction(self) -> _HueDirLiteral: ...
    @property
    def gamut(self) -> _GamutLiteral: ...
    @property
    def cyclic(self) -> bool: ...
    def at(self, t: float) -> OpaqueColor: ...
    def sample(self, n: int) -> QualitativePalette: ...
    def reversed(self) -> SequentialGradient: ...
    def truncated(self, lo: float, hi: float) -> SequentialGradient: ...
    def copy_with(
        self,
        *,
        stops: Sequence[_ColorStopInput] = ...,
        space: _ColorSpaceLiteral = ...,
        hue_direction: _HueDirLiteral = ...,
        gamut: _GamutLiteral = ...,
        cyclic: bool = ...,
    ) -> SequentialGradient:
        """Return a derived sequential gradient. ``stops`` accepts ``Sequence[ColorStop | tuple[float, OpaqueColor | str]]``."""
        ...

@final
class DivergingGradient:
    def __new__(
        cls,
        stops: Sequence[_ColorStopInput],
        *,
        space: _ColorSpaceLiteral = "oklab",
        hue_direction: _HueDirLiteral = "shorter",
        gamut: _GamutLiteral = "reduce_chroma",
    ) -> DivergingGradient:
        """Create a diverging gradient from ordered opaque stops (must include a neutral stop at 0.5).

        Each item in ``stops`` accepts a ``ColorStop`` or an ``(offset, color)``
        tuple where ``color`` is ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``,
        or a namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @staticmethod
    def from_hues(neg: float, pos: float, *, saturation: float = 0.75, lightness: float = 0.50, center_light: bool = True, space: _ColorSpaceLiteral = "oklab") -> DivergingGradient: ...
    @property
    def stops(self) -> tuple[ColorStop, ...]: ...
    @property
    def neutral(self) -> OpaqueColor: ...
    @property
    def space(self) -> _ColorSpaceLiteral: ...
    @property
    def hue_direction(self) -> _HueDirLiteral: ...
    @property
    def gamut(self) -> _GamutLiteral: ...
    def at(self, t: float) -> OpaqueColor: ...
    def sample(self, n: int) -> QualitativePalette: ...
    def reversed(self) -> DivergingGradient: ...
    def to_sequential(self) -> SequentialGradient: ...
    def truncated(self, lo: float, hi: float) -> DivergingGradient | SequentialGradient: ...
    def copy_with(
        self,
        *,
        stops: Sequence[_ColorStopInput] = ...,
        space: _ColorSpaceLiteral = ...,
        hue_direction: _HueDirLiteral = ...,
        gamut: _GamutLiteral = ...,
    ) -> DivergingGradient:
        """Return a derived diverging gradient. ``stops`` accepts ``Sequence[ColorStop | tuple[float, OpaqueColor | str]]``."""
        ...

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

_RunInput = str | TextRun
_ScriptInput = _RunInput | Sequence[_RunInput]
_Features = Mapping[str, int] | Sequence[tuple[str, int]]

@final
class TextRunStyle:
    def __new__(
        cls, *,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRunStyle: ...
    def copy_with(
        self, *,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRunStyle: ...
    @property
    def family(self) -> list[str] | None: ...
    @property
    def math_family(self) -> list[str] | None: ...
    @property
    def font_style(self) -> FontStyle | None: ...
    @property
    def weight(self) -> _Weight | None: ...
    @property
    def color(self) -> Color | None: ...
    @property
    def font_size(self) -> float | None: ...
    @property
    def relative_size(self) -> float | None: ...
    @property
    def underline(self) -> bool | None: ...
    @property
    def strikethrough(self) -> bool | None: ...
    @property
    def offset(self) -> tuple[float, float] | None: ...
    @property
    def language(self) -> str | None: ...
    @property
    def features(self) -> tuple[tuple[str, int], ...] | None: ...

class _ScriptSlot:
    @overload
    def __get__(self, instance: None, owner: type[TextRun]) -> _ScriptSlot: ...
    @overload
    def __get__(self, instance: TextRun, owner: type[TextRun]) -> TextRun | None: ...
    def __set__(self, instance: TextRun, value: NoReturn) -> None: ...
    def __call__(
        self, value: _ScriptInput, *, alt: str | None = None, style: TextRunStyle | None = None,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...

@final
class LocalLatex:
    def __new__(
        cls, *, preamble: str = "", tectonic: _Path | None = None, ghostscript: _Path | None = None,
    ) -> LocalLatex: ...
    def math(self, source: str, *, size_px: float) -> FormulaBox: ...

@final
class FormulaBox:
    def __new__(cls, _unavailable: NoReturn, /) -> FormulaBox: ...
    @overload
    @staticmethod
    def from_asset(
        asset: ImageAsset, *, baseline: float, width: float | None = None, height: None = None,
    ) -> FormulaBox: ...
    @overload
    @staticmethod
    def from_asset(
        asset: ImageAsset, *, baseline: float, width: None = None, height: float | None = None,
    ) -> FormulaBox: ...
    @staticmethod
    def with_metrics(
        asset: ImageAsset, *, advance: float, ascent: float, descent: float, viewport: Rect,
    ) -> FormulaBox: ...
    @property
    def asset(self) -> ImageAsset: ...
    @property
    def advance(self) -> float: ...
    @property
    def ascent(self) -> float: ...
    @property
    def descent(self) -> float: ...
    @property
    def viewport(self) -> Rect: ...

@final
class TextRun:
    def __new__(cls, _unavailable: NoReturn, /) -> TextRun: ...
    @staticmethod
    def plain(
        source: str, *, alt: str | None = None, style: TextRunStyle | None = None,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...
    @staticmethod
    def math(
        source: str, *, display: bool = False, math_breaks: MathBreaks = "explicit",
        math_direction: MathDirection = "left_to_right", macros: Mapping[str, str] | None = None,
        alt: str | None = None, style: TextRunStyle | None = None,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...
    @staticmethod
    def formula(
        box: FormulaBox, *, alt: str | None = None, style: TextRunStyle | None = None,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...
    @staticmethod
    def span(
        children: Sequence[_RunInput], *, alt: str | None = None, style: TextRunStyle | None = None,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...
    subscript: _ScriptSlot
    superscript: _ScriptSlot
    @staticmethod
    def scripts(
        base: _ScriptInput, *,
        left_subscript: _ScriptInput | None = None, left_superscript: _ScriptInput | None = None,
        subscript: _ScriptInput | None = None, superscript: _ScriptInput | None = None,
        alt: str | None = None, style: TextRunStyle | None = None,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...
    def copy_with(
        self, *, alt: str | None = ..., style: TextRunStyle | None = ...,
        display: bool = ..., math_breaks: MathBreaks = ..., math_direction: MathDirection = ...,
        macros: Mapping[str, str] = ...,
        family: str | list[str] | None = ..., math_family: str | list[str] | None = ...,
        weight: _Weight | None = ..., font_style: FontStyle | None = ..., color: Color | None = ...,
        font_size: float | None = ..., relative_size: float | None = ...,
        underline: bool | None = ..., strikethrough: bool | None = ...,
        offset: tuple[float, float] | None = ..., language: str | None = ..., features: _Features | None = ...,
    ) -> TextRun: ...
    @property
    def kind(self) -> TextRunKind: ...
    @property
    def source(self) -> str | None: ...
    @property
    def formula_box(self) -> FormulaBox | None: ...
    @property
    def syntax(self) -> Literal["math", "mathml"] | None: ...
    @property
    def math_style(self) -> MathStyle | None: ...
    @property
    def math_breaks(self) -> MathBreaks | None: ...
    @property
    def math_direction(self) -> MathDirection | None: ...
    @property
    def display(self) -> bool | None: ...
    @property
    def macros(self) -> Mapping[str, str] | None: ...
    @property
    def style(self) -> TextRunStyle | None: ...
    @property
    def alt(self) -> str | None: ...
    @property
    def children(self) -> tuple[TextRun, ...]: ...
    @property
    def base(self) -> TextRun | None: ...
    @property
    def left_subscript(self) -> TextRun | None: ...
    @property
    def left_superscript(self) -> TextRun | None: ...
    def semantic_text(self) -> str: ...

@final
class Text:
    def __new__(
        cls, source: str, *, alt: str | None = None,
        style: TextTheme | None = None, layout: TextLayout | None = None,
    ) -> Text: ...
    @staticmethod
    def math(
        source: str, *, display: bool = False, math_breaks: MathBreaks = "explicit",
        math_direction: MathDirection = "left_to_right", macros: Mapping[str, str] | None = None,
        alt: str | None = None, style: TextTheme | None = None, layout: TextLayout | None = None,
    ) -> Text: ...
    @staticmethod
    def runs(
        parts: Sequence[_RunInput], *, alt: str | None = None,
        style: TextTheme | None = None, layout: TextLayout | None = None,
    ) -> Text: ...
    @staticmethod
    def from_markup(
        source: str, *, syntax: TextSyntax, alt: str | None = None,
        style: TextTheme | None = None, layout: TextLayout | None = None,
    ) -> Text: ...
    @property
    def source(self) -> str: ...
    @property
    def parts(self) -> tuple[TextRun, ...]: ...
    @property
    def style(self) -> TextTheme | None: ...
    @property
    def layout(self) -> TextLayout | None: ...
    @property
    def alt(self) -> str | None: ...
    @property
    def math_style(self) -> MathStyle | None: ...
    @property
    def math_breaks(self) -> MathBreaks | None: ...
    @property
    def math_direction(self) -> MathDirection | None: ...
    @property
    def display(self) -> bool | None: ...
    @property
    def macros(self) -> Mapping[str, str] | None: ...
    @property
    def markup_source(self) -> tuple[TextSyntax, str] | None: ...
    def get_markup_span(self, path: Sequence[int]) -> TextSpan | None: ...
    def get_character_span(self, path: Sequence[int], byte: int) -> TextSpan | None: ...
    def replace_run(self, path: Sequence[int], run: _RunInput) -> Text: ...
    def semantic_text(self) -> str: ...
    def measure(
        self, *, style: TextTheme | None = None, bounds: TextBounds | None = None,
        cancel: CancelToken | None = None,
    ) -> TextMetrics: ...
    def outline(
        self, *, style: TextTheme | None = None, bounds: TextBounds | None = None,
        cancel: CancelToken | None = None,
    ) -> Path2D: ...
    def copy_with(
        self, *, source: str = ..., alt: str | None = ...,
        style: TextTheme | None = ..., layout: TextLayout | None = ...,
        display: bool = ..., math_breaks: MathBreaks = ..., math_direction: MathDirection = ...,
        macros: Mapping[str, str] = ...,
    ) -> Text: ...

@final
class TextTarget:
    def __new__(cls, _unavailable: NoReturn, /) -> TextTarget: ...
    @staticmethod
    def element(reference: ElementRef) -> TextTarget: ...
    @staticmethod
    def title() -> TextTarget: ...
    @staticmethod
    def subtitle() -> TextTarget: ...
    @staticmethod
    def caption() -> TextTarget: ...
    @staticmethod
    def facet_strip(index: int) -> TextTarget: ...
    @staticmethod
    def axis_title(axis: AxisRef) -> TextTarget: ...
    @staticmethod
    def tick_label(axis: AxisRef, index: int) -> TextTarget: ...
    @staticmethod
    def minor_tick_label(axis: AxisRef, index: int) -> TextTarget: ...
    @staticmethod
    def axis_explanation(axis: AxisRef) -> TextTarget: ...
    @staticmethod
    def minor_tick_explanation(axis: AxisRef) -> TextTarget: ...
    @staticmethod
    def time_context(axis: AxisRef) -> TextTarget: ...
    @staticmethod
    def guide_title(section: int) -> TextTarget: ...
    @staticmethod
    def guide_entry(section: int, entry: int) -> TextTarget: ...
    @staticmethod
    def guide_number(section: int, index: int) -> TextTarget: ...
    @staticmethod
    def guide_explanation(section: int) -> TextTarget: ...
    @staticmethod
    def guide_missing(section: int) -> TextTarget: ...
    @staticmethod
    def scale_title(scale: ScaleRef) -> TextTarget: ...
    @staticmethod
    def scale_entry(scale: ScaleRef, index: int) -> TextTarget: ...
    @staticmethod
    def scale_number(scale: ScaleRef, index: int) -> TextTarget: ...
    @staticmethod
    def scale_explanation(scale: ScaleRef) -> TextTarget: ...
    @staticmethod
    def scale_combination(scale: ScaleRef) -> TextTarget: ...
    @staticmethod
    def panel_annotation(index: int) -> TextTarget: ...
    @staticmethod
    def value_explanation() -> TextTarget: ...
    @staticmethod
    def column_header(start_column: int) -> TextTarget: ...
    @staticmethod
    def row_header(start_row: int) -> TextTarget: ...
    @staticmethod
    def row_title(row: int) -> TextTarget: ...
    @staticmethod
    def text_panel_title() -> TextTarget: ...
    @staticmethod
    def text_panel_body() -> TextTarget: ...

@final
class PathTextUnit:
    def __new__(cls, _unavailable: NoReturn, /) -> PathTextUnit: ...
    @property
    def advance(self) -> float: ...
    @property
    def interval(self) -> tuple[float, float]: ...
    @property
    def tangent(self) -> tuple[float, float]: ...
    @property
    def page_baseline(self) -> tuple[tuple[float, float], tuple[float, float]]: ...

@final
class PathTextMetrics:
    def __new__(cls, _unavailable: NoReturn, /) -> PathTextMetrics: ...
    @property
    def part(self) -> int: ...
    @property
    def source_contour(self) -> int: ...
    @property
    def length(self) -> float: ...
    @property
    def is_closed(self) -> bool: ...
    @property
    def interval(self) -> tuple[float, float]: ...
    @property
    def page_samples(self) -> tuple[tuple[float, float], tuple[float, float], tuple[float, float]]: ...
    @property
    def tangent(self) -> tuple[float, float]: ...
    @property
    def is_flipped(self) -> bool: ...
    @property
    def units(self) -> tuple[PathTextUnit, ...]: ...

@final
class TextMetrics:
    def __new__(cls, _unavailable: NoReturn, /) -> TextMetrics: ...
    @property
    def path(self) -> PathTextMetrics | None: ...
    @property
    def lines(self) -> tuple[TextLineMetrics, ...]: ...
    @property
    def line_count(self) -> int: ...
    @property
    def is_hidden(self) -> bool: ...
    @property
    def logical_bounds(self) -> Rect: ...
    @property
    def text_ink_bounds(self) -> Rect | None: ...
    @property
    def frame_bounds(self) -> Rect | None: ...
    @property
    def ink_bounds(self) -> Rect | None: ...
    @property
    def page_logical_bounds(self) -> Rect | None: ...
    @property
    def page_text_ink_bounds(self) -> Rect | None: ...
    @property
    def page_ink_bounds(self) -> Rect | None: ...
    @property
    def visible_bounds(self) -> Rect | None: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def first_baseline(self) -> float | None: ...
    @property
    def last_baseline(self) -> float | None: ...
    @property
    def font_size(self) -> float: ...

@final
class TextLineMetrics:
    def __new__(cls, _unavailable: NoReturn, /) -> TextLineMetrics: ...
    @property
    def path(self) -> PathTextMetrics | None: ...
    @property
    def advance(self) -> float: ...
    @property
    def logical_bounds(self) -> Rect: ...
    @property
    def ink_bounds(self) -> Rect | None: ...
    @property
    def baseline(self) -> float: ...
    @property
    def page_baseline(self) -> tuple[tuple[float, float], tuple[float, float]] | None: ...

@final
class GuideHit:
    def __new__(cls, _unavailable: NoReturn, /) -> GuideHit: ...
    @property
    def kind(
        self,
    ) -> Literal["swatch", "symbol", "image", "custom", "colorbar_tick", "colorbar_bin", "axis_tick"]: ...
    @property
    def section(self) -> int | None: ...
    @property
    def index(self) -> int: ...
    @property
    def axis(self) -> AxisRef | None: ...
    @property
    def is_minor(self) -> bool | None: ...
    @property
    def part(self) -> int | None: ...
    @property
    def outline(self) -> Color | None: ...
    @property
    def value(self) -> float | _CalendarDate | Timestamp | Duration | None: ...
    @property
    def numeric_operand(self) -> NumericOperand | None: ...
    @property
    def category_key(self) -> RawKey | None: ...
    @property
    def lower(self) -> float | None: ...
    @property
    def upper(self) -> float | None: ...
    @property
    def closed(self) -> _IntervalClosed | None: ...
    @property
    def color(self) -> Color | None: ...

@final
class Legend:
    def __new__(cls, _unavailable: NoReturn, /) -> Legend: ...
    @staticmethod
    def shared() -> Legend: ...
    @staticmethod
    def from_panel(path: PanelPath | str | tuple[int, int]) -> Legend: ...
    @staticmethod
    def groups(groups: Sequence[LegendGroup]) -> Legend: ...
    @property
    def source(self) -> Literal["shared"] | PanelPath | tuple[LegendGroup, ...]: ...

@final
class LegendRef:
    def __new__(cls, _unavailable: NoReturn, /) -> LegendRef: ...
    @staticmethod
    def group(
        kind: Literal["entries", "swatches", "colorbar", "alpha"], *,
        field: RawKey | None = None, fields: Sequence[RawKey] | None = None,
        channel: ScaleChannel | None = None,
        target: Literal["point", "line", "fill"] | None = None,
        unit: Literal["observation", "series", "aggregate", "bin", "single"] | None = None,
        domain: tuple[float, float] | None = None,
        owner: PanelPath | str | tuple[SupportsIndex, SupportsIndex] | None = None,
    ) -> LegendRef: ...
    def entry(self, value: RawKey) -> LegendRef: ...
    def entry_pair(self, pairs: Sequence[tuple[RawKey, RawKey]]) -> LegendRef: ...
    def alpha_sample(self, raw: RawKey) -> LegendRef: ...
    def alpha_interval(self, lo: float | None, hi: float | None) -> LegendRef: ...
    @property
    def kind(self) -> Literal["entries", "swatches", "colorbar", "alpha"]: ...
    @property
    def field_key(self) -> RawKey | None: ...
    @property
    def fields_keys(self) -> tuple[RawKey, ...] | None: ...
    @property
    def channel_value(self) -> ScaleChannel | None: ...
    @property
    def target_value(self) -> Literal["point", "line", "fill"] | None: ...
    @property
    def unit_value(self) -> Literal["observation", "series", "aggregate", "bin", "single"] | None: ...
    @property
    def domain_bounds(self) -> tuple[float, float] | None: ...
    @property
    def owner_path(self) -> PanelPath | None: ...
    @property
    def entry_value(self) -> RawKey | None: ...
    @property
    def entry_pairs(self) -> tuple[tuple[RawKey, RawKey], ...] | None: ...
    @property
    def alpha_sample_value(self) -> RawKey | None: ...
    @property
    def alpha_interval_bounds(self) -> tuple[float | None, float | None] | None: ...

@final
class LegendAnchor:
    def __new__(cls, _unavailable: NoReturn, /) -> LegendAnchor: ...
    @staticmethod
    def before(reference: LegendRef) -> LegendAnchor: ...
    @staticmethod
    def after(reference: LegendRef) -> LegendAnchor: ...
    @property
    def reference(self) -> LegendRef: ...
    @property
    def is_before(self) -> bool: ...
    @property
    def is_after(self) -> bool: ...

@final
class LegendEdit:
    def __new__(cls, _unavailable: NoReturn, /) -> LegendEdit: ...
    @staticmethod
    def insert(
        anchor: LegendAnchor,
        items: Sequence[LegendGroup | LegendEntry | LegendRef],
    ) -> LegendEdit: ...
    @staticmethod
    def remove(target: LegendRef) -> LegendEdit: ...
    @staticmethod
    def move_to(target: LegendRef, anchor: LegendAnchor) -> LegendEdit: ...
    @overload
    @staticmethod
    def update(
        target: LegendRef, *, label: _Text, symbol: LegendSymbol | None = None,
    ) -> LegendEdit: ...
    @overload
    @staticmethod
    def update(
        target: LegendRef, *, label: _Text | None = None, symbol: LegendSymbol,
    ) -> LegendEdit: ...
    @staticmethod
    def replace(
        target: LegendRef,
        item: LegendGroup | LegendEntry | LegendRef,
    ) -> LegendEdit: ...
    @property
    def kind(self) -> Literal["insert", "remove", "move_to", "update", "replace"]: ...
    @property
    def target(self) -> LegendRef | None: ...
    @property
    def anchor(self) -> LegendAnchor | None: ...
    @property
    def items(self) -> tuple[LegendGroup | LegendEntry | LegendRef, ...] | None: ...
    @property
    def item(self) -> LegendGroup | LegendEntry | LegendRef | None: ...
    @property
    def label(self) -> Text | None: ...
    @property
    def symbol(self) -> LegendSymbol | None: ...

@final
class LegendSymbol:
    def __new__(cls, _unavailable: NoReturn, /) -> LegendSymbol: ...
    @staticmethod
    def point(
        color: _ColorInput | None = None, *, shape: PointShape | _PointShape | None = None,
        radius: int | None = None, outline: PointOutlineTheme | None = ...,
    ) -> LegendSymbol:
        """Create a point legend symbol.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``), or ``None`` to inherit from the theme.
        """
        ...
    @staticmethod
    def line(
        color: _ColorInput | None = None, *, width: float | None = None,
        pattern: LinePattern | _LinePattern | None = None,
    ) -> LegendSymbol:
        """Create a line legend symbol.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``), or ``None`` to inherit from the theme.
        """
        ...
    @staticmethod
    def fill(color: _ColorInput | None = None, *, outline: OutlineTheme | None = ...) -> LegendSymbol:
        """Create a swatch/fill legend symbol.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``), or ``None`` to inherit from the theme.
        """
        ...
    @staticmethod
    def image(
        asset: ImageAsset, *, fit: ObjectFit = "contain",
        position: PositionInput = "center", key_size: _KeySize = "native",
    ) -> LegendSymbol: ...
    @staticmethod
    def build(
        callback: Callable[[], Element], *, fit: ObjectFit = "contain",
        position: PositionInput = "center", key_size: _KeySize = "native",
    ) -> LegendSymbol: ...
    @staticmethod
    def combine(parts: Sequence[LegendSymbol]) -> LegendSymbol: ...

@final
class LegendEntry:
    def __new__(cls, label: _Text, symbol: LegendSymbol) -> LegendEntry: ...

@final
class LegendGroup:
    def __new__(cls, _unavailable: NoReturn, /) -> LegendGroup: ...
    @staticmethod
    def entries(entries: Sequence[LegendEntry | LegendRef], *, title: _Text | None = None) -> LegendGroup: ...
    @staticmethod
    def swatches(
        palette: QualitativePalette | Sequence[_ColorInput], *,
        labels: Sequence[_Text] | None = None,
        title: _Text | None = None,
        orientation: Literal["horizontal", "vertical"] = "horizontal",
        cell_size: float | None = None,
    ) -> LegendGroup: ...
    @staticmethod
    def colorbar(
        scale: ContinuousColorScale, *, domain: _ColorDomainInput | None = None,
        title: _Text | None = None, format: _NumericFormatInput | None = None,
        orientation: Literal["vertical", "horizontal"] = "vertical",
    ) -> LegendGroup:
        """Explain a continuous color scale as a standalone colorbar group.

        ``domain`` accepts ``ColorDomain``, a ``(minimum, maximum)`` 2-tuple of
        ``float | Quantity``, or ``None``.
        ``format`` accepts ``NumericFormat``, a format specifier ``str`` (via
        ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        ...
    @staticmethod
    def alpha(
        mapping: AlphaMapping, symbol: LegendSymbol, *, component: int | None = None,
        title: _Text | None = None, examples: Sequence[float] | None = None,
        format: _NumericFormatInput | None = None,
    ) -> LegendGroup:
        """Explain an opacity mapping as a standalone legend group.

        ``format`` accepts ``NumericFormat``, a format specifier ``str`` (via
        ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        ...

@final
class LegendContent:
    def __new__(cls, _unavailable: NoReturn, /) -> LegendContent: ...
    @property
    def is_auto(self) -> bool: ...
    @property
    def is_replace(self) -> bool: ...
    @property
    def prepend_groups(self) -> tuple[LegendGroup, ...]: ...
    @property
    def append_groups(self) -> tuple[LegendGroup, ...]: ...
    @property
    def edits(self) -> tuple[LegendEdit, ...]: ...
    @property
    def replace_groups(self) -> tuple[LegendGroup | LegendRef, ...] | None: ...

@final
class TextPanel:
    def __new__(cls, title: _Text, body: _Text) -> TextPanel: ...
    def get_title(self) -> Text: ...
    def get_body(self) -> Text: ...

@final
class PlotTextAnnotation:
    def __new__(
        cls, position: TextPosition, text: _Text, *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> PlotTextAnnotation: ...
    @property
    def position(self) -> TextPosition: ...
    def get_text(self) -> Text: ...
    def get_target(self) -> FacetCell | Literal["all"] | tuple[PanelPath, ...] | PanelSelection | None: ...
    def _as_panel_tag(self) -> PlotTextAnnotation: ...
    def facet(self, cell: _FacetAddress) -> PlotTextAnnotation: ...
    def target(self, target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath]) -> PlotTextAnnotation: ...

@final
class HeatmapNullRowAnnotation:
    def __new__(cls, row_label: str, text: _Text) -> HeatmapNullRowAnnotation: ...
    @property
    def row_label(self) -> str: ...
    def get_text(self) -> Text: ...

@final
class WaterfallLabels:
    def __new__(cls, base: _Text, terminal: _Text) -> WaterfallLabels: ...
    def get_base(self) -> Text: ...
    def get_terminal(self) -> Text: ...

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
class TextFrame:
    def __new__(
        cls,
        *,
        shape: Literal["square", "round", "pill"] = "square",
        radius_px: float | None = None,
        padding: Insets | _LengthInput | None = None,
        fill: _PaintInput | Literal[False] | None = None,
        stroke: Stroke | Literal[False] | None = None,
    ) -> TextFrame: ...
    @property
    def shape(self) -> Literal["square", "round", "pill"]: ...
    @property
    def radius_px(self) -> float | None: ...
    @property
    def padding(self) -> Insets | None: ...
    @property
    def fill(self) -> Paint | Literal[False] | None: ...
    @property
    def stroke(self) -> Stroke | Literal[False] | None: ...
    def copy_with(
        self,
        *,
        shape: Literal["square", "round", "pill"] = ...,
        radius_px: float | None = ...,
        padding: Insets | _LengthInput | None = ...,
        fill: _PaintInput | Literal[False] | None = ...,
        stroke: Stroke | Literal[False] | None = ...,
    ) -> TextFrame: ...

@final
class LabelRepel:
    def __new__(
        cls,
        *,
        direction: _RepelDirection = "both",
        box_padding_px: float = 3.0,
        point_padding_px: float = 2.0,
        min_leader_px: float = 6.0,
        max_iterations: int = 2000,
        seed: int = 0,
        max_overlaps: int | None = None,
        failure: _RepelFailure = "error",
        leader: Stroke | Literal[False] | None = None,
        leader_arrow: ArrowStyle | None = None,
    ) -> LabelRepel: ...
    @property
    def direction(self) -> _RepelDirection: ...
    @property
    def box_padding_px(self) -> float: ...
    @property
    def point_padding_px(self) -> float: ...
    @property
    def min_leader_px(self) -> float: ...
    @property
    def max_iterations(self) -> int: ...
    @property
    def seed(self) -> int: ...
    @property
    def max_overlaps(self) -> int | None: ...
    @property
    def failure(self) -> _RepelFailure: ...
    @property
    def leader(self) -> Stroke | Literal[False] | None: ...
    @property
    def leader_arrow(self) -> ArrowStyle | None: ...
    def copy_with(
        self,
        *,
        direction: _RepelDirection = ...,
        box_padding_px: float = ...,
        point_padding_px: float = ...,
        min_leader_px: float = ...,
        max_iterations: int = ...,
        seed: int = ...,
        max_overlaps: int | None = ...,
        failure: _RepelFailure = ...,
        leader: Stroke | Literal[False] | None = ...,
        leader_arrow: ArrowStyle | None = ...,
    ) -> LabelRepel: ...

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
        frame: TextFrame | None = None,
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
    @property
    def frame(self) -> TextFrame | None: ...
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
        frame: TextFrame | None = ...,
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
    def numeric(value: float | Quantity) -> DataCoordinate: ...
    @staticmethod
    def category(raw: str) -> DataCoordinate: ...
    @staticmethod
    def key(raw: RawKey) -> DataCoordinate: ...
    @staticmethod
    def category_series(category: str, series: str) -> DataCoordinate: ...
    @staticmethod
    def key_series(category: RawKey, series: RawKey) -> DataCoordinate: ...
    @staticmethod
    def date(value: _CalendarDate) -> DataCoordinate: ...
    @staticmethod
    def instant(value: Timestamp | datetime) -> DataCoordinate: ...
    @staticmethod
    def duration(value: Duration | timedelta) -> DataCoordinate: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def kind(
        self,
    ) -> Literal[
        "numeric",
        "category",
        "key",
        "category_series",
        "key_series",
        "date",
        "instant",
        "duration",
    ]: ...
    @property
    def value(self) -> float | _CalendarDate | Timestamp | Duration | RawKey | tuple[RawKey, RawKey]: ...
    def copy_with(
        self,
        *,
        value: float | Quantity | _CalendarDate | datetime | Timestamp | Duration | timedelta | RawKey | tuple[RawKey, RawKey] = ...,
    ) -> DataCoordinate: ...

@final
class DataPosition:
    def __new__(cls, *, x: DataCoordinate | Quantity, y: DataCoordinate | Quantity) -> DataPosition: ...
    @property
    def x(self) -> DataCoordinate: ...
    @property
    def y(self) -> DataCoordinate: ...
    def copy_with(
        self, *, x: DataCoordinate | Quantity = ..., y: DataCoordinate | Quantity = ...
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
    def named(id: str) -> NumericLocale:
        """Look up a built-in named numeric locale by exact identifier.

        Call ``NumericLocale.named_ids()`` to inspect all supported locale IDs.
        """
        ...
    @staticmethod
    def named_ids() -> tuple[str, ...]:
        """Return the complete tuple of built-in numeric locale IDs accepted by ``named(...)``."""
        ...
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
    def get_text(self) -> Text | None: ...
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
class CellStyle:
    def __new__(
        cls,
        *,
        text_style: TextTheme | None = None,
        alignment: _Alignment | None = None,
        padding: Insets | _LengthInput | None = None,
        fill: _PaintInput | Literal[False] | None = None,
        border: Stroke | Literal[False] | None = None,
        top: Stroke | Literal[False] | None = None,
        right: Stroke | Literal[False] | None = None,
        bottom: Stroke | Literal[False] | None = None,
        left: Stroke | Literal[False] | None = None,
        edges: Mapping[_CellSide, Stroke | Literal[False] | None]
            | Sequence[Stroke | Literal[False] | None] | None = None,
    ) -> CellStyle: ...
    @property
    def text_style(self) -> TextTheme | None: ...
    @property
    def alignment(self) -> _Alignment | None: ...
    @property
    def padding(self) -> Insets | None: ...
    @property
    def fill(self) -> Paint | Literal[False] | None: ...
    @property
    def top(self) -> Stroke | Literal[False] | None: ...
    @property
    def right(self) -> Stroke | Literal[False] | None: ...
    @property
    def bottom(self) -> Stroke | Literal[False] | None: ...
    @property
    def left(self) -> Stroke | Literal[False] | None: ...
    def get_edge(self, side: _CellSide) -> Stroke | Literal[False] | None: ...
    def border(self, stroke: Stroke | Literal[False] | None) -> CellStyle: ...
    def edge(
        self, side: _CellSide, stroke: Stroke | Literal[False] | None
    ) -> CellStyle: ...
    def copy_with(
        self,
        *,
        text_style: TextTheme | None = ...,
        alignment: _Alignment | None = ...,
        padding: Insets | _LengthInput | None = ...,
        fill: _PaintInput | Literal[False] | None = ...,
        border: Stroke | Literal[False] | None = ...,
        top: Stroke | Literal[False] | None = ...,
        right: Stroke | Literal[False] | None = ...,
        bottom: Stroke | Literal[False] | None = ...,
        left: Stroke | Literal[False] | None = ...,
        edges: Mapping[_CellSide, Stroke | Literal[False] | None]
            | Sequence[Stroke | Literal[False] | None] | None = ...,
    ) -> CellStyle: ...

@final
class Cell:
    def __new__(
        cls,
        value: _CellInput,
        *,
        display: _Text | None = None,
        style: CellStyle | None = None,
        row_span: SupportsIndex = 1,
        column_span: SupportsIndex = 1,
        padding: Insets | _LengthInput | None = None,
    ) -> Cell: ...
    @staticmethod
    def missing() -> Cell: ...
    @staticmethod
    def category(key: _RawKey) -> Cell: ...
    @property
    def value(self) -> _CellValue: ...
    @property
    def display(self) -> Text | None: ...
    @property
    def display_text(self) -> Text: ...
    @property
    def row_span(self) -> int: ...
    @property
    def column_span(self) -> int: ...
    @property
    def padding(self) -> Insets | None: ...
    @property
    def style(self) -> CellStyle | None: ...
    @property
    def source(self) -> DataSourceInfo: ...
    @property
    def row_slot(self) -> int | None: ...
    @property
    def source_slot(self) -> int | None: ...
    @property
    def source_field(self) -> TableField | None: ...
    @property
    def is_valid(self) -> bool: ...
    def get_span(self) -> tuple[int, int]: ...
    def with_value(self, value: _CellInput) -> Cell: ...
    def with_display(self, text: _Text) -> Cell: ...
    def span(self, row_span: SupportsIndex, column_span: SupportsIndex) -> Cell: ...
    def copy_with(
        self,
        *,
        value: _CellInput = ...,
        display: _Text | None = ...,
        style: CellStyle | None = ...,
        row_span: SupportsIndex | None = ...,
        column_span: SupportsIndex | None = ...,
        padding: Insets | _LengthInput | None = ...,
    ) -> Cell: ...

@final
class TableField:
    def __new__(cls, _unavailable: NoReturn, /) -> TableField: ...
    @property
    def key(self) -> _RawKey: ...
    @property
    def name(self) -> str | None: ...
    @property
    def dtype(self) -> str | None: ...
    @property
    def unit(self) -> str | None: ...
    @property
    def measurement_unit(self) -> Unit | None: ...
    @property
    def cf_reference(self) -> CfTimeReference | None: ...
    @property
    def source(self) -> DataSourceInfo: ...
    @property
    def source_field(self) -> int | None: ...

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

_TimePatterns: TypeAlias = Mapping[TimeGranularity, str]
_TimeInput: TypeAlias = _CalendarDate | datetime | Timestamp | timedelta | Duration
_AxisValueInput: TypeAlias = float | _TimeInput
_TimeDomain: TypeAlias = tuple[_CalendarDate, _CalendarDate] | tuple[Timestamp, Timestamp] | tuple[Duration, Duration]
_TimeTickFunction: TypeAlias = Callable[[TimeTickContext], Sequence[_TimeInput]]

@final
class TimeFormat:
    def __new__(cls, pattern: str) -> TimeFormat: ...
    @staticmethod
    def pattern(pattern: str) -> TimeFormat: ...
    @staticmethod
    def concise(
        *,
        locale: str | None = None,
        show_context: bool = True,
        formats: _TimePatterns | None = None,
        zero_formats: _TimePatterns | None = None,
        context_formats: _TimePatterns | None = None,
    ) -> TimeFormat: ...
    def get_pattern(self) -> str | None: ...
    @property
    def is_concise(self) -> bool: ...
    @property
    def locale(self) -> str | None: ...
    @property
    def show_context(self) -> bool | None: ...
    @property
    def formats(self) -> _TimePatterns | None: ...
    @property
    def zero_formats(self) -> _TimePatterns | None: ...
    @property
    def context_formats(self) -> _TimePatterns | None: ...

@final
class TimeTickContext:
    def __new__(cls, _unavailable: NoReturn, /) -> TimeTickContext: ...
    @property
    def axis(self) -> str: ...
    @property
    def span_pixels(self) -> float: ...
    @property
    def display_zone(self) -> TimeZone | None: ...
    @property
    def lower(self) -> _CalendarDate | Timestamp | Duration: ...
    @property
    def upper(self) -> _CalendarDate | Timestamp | Duration: ...
    @property
    def domain(self) -> _TimeDomain: ...
    @property
    def is_shared(self) -> bool: ...
    @property
    def layer_slot(self) -> LayerSlot | int: ...
    @property
    def canvas_cell(self) -> tuple[int, int] | None: ...

@final
class TimeTicks:
    def __new__(cls, *, zone: TimeZone | None = None, format: TimeFormat | str | None = None) -> TimeTicks: ...
    @staticmethod
    def automatic(*, zone: TimeZone | None = None, format: TimeFormat | str | None = None) -> TimeTicks: ...
    @staticmethod
    def calendar(
        unit: CalendarUnit,
        *,
        step: int = 1,
        ambiguous: CalendarAmbiguous = "both",
        nonexistent: CalendarNonexistent | None = None,
        week_anchor: _CalendarDate | None = None,
        zone: TimeZone | None = None,
        format: TimeFormat | str | None = None,
    ) -> TimeTicks: ...
    @staticmethod
    def elapsed(
        step: Duration | timedelta,
        *,
        zone: TimeZone | None = None,
        format: TimeFormat | str | None = None,
    ) -> TimeTicks: ...
    @staticmethod
    def function(
        callback: _TimeTickFunction,
        *,
        zone: TimeZone | None = None,
        format: TimeFormat | str | None = None,
    ) -> TimeTicks: ...
    def with_step(self, step: int) -> TimeTicks: ...
    def with_ambiguous(self, ambiguous: CalendarAmbiguous) -> TimeTicks: ...
    def with_nonexistent(self, nonexistent: CalendarNonexistent) -> TimeTicks: ...
    def with_week_anchor(self, week_anchor: _CalendarDate) -> TimeTicks: ...
    def with_zone(self, zone: TimeZone) -> TimeTicks: ...
    def with_format(self, format: TimeFormat | str) -> TimeTicks: ...
    @property
    def is_automatic(self) -> bool: ...
    @property
    def is_function(self) -> bool: ...
    @property
    def unit(self) -> CalendarUnit | None: ...
    @property
    def step(self) -> int | None: ...
    @property
    def ambiguous(self) -> CalendarAmbiguous | None: ...
    @property
    def nonexistent(self) -> CalendarNonexistent | None: ...
    @property
    def week_anchor(self) -> _CalendarDate | None: ...
    @property
    def elapsed_step(self) -> Duration | None: ...
    @property
    def zone(self) -> TimeZone | None: ...
    @property
    def format(self) -> TimeFormat | None: ...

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
    def is_function(self) -> bool: ...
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
        "x_axis", "y_axis", "continuous_color", "heatmap_values", "table_values",
        "coefficient_labels", "waterfall_totals",
        "point_alpha_labels", "line_alpha_labels", "fill_alpha_labels",
        "x_minor_axis", "y_minor_axis",
        "secondary_axis", "secondary_minor_axis",
        "floating_axis", "floating_minor_axis",
        "point_size_labels", "line_width_labels",
    ]: ...
    @property
    def purpose(self) -> Literal["intrinsic_probe", "actual_set"]: ...
    @property
    def values(self) -> tuple[NumericValue, ...]: ...
    @property
    def domain(self) -> NumericDomain | None: ...
    @property
    def locale(self) -> NumericLocaleView: ...
    @property
    def common_factors(self) -> NumericFactors | None: ...
    def format_builtin(self) -> NumericLabels: ...

@final
class TickContext:
    def __new__(cls, _unavailable: NoReturn, /) -> TickContext: ...
    @property
    def axis(self) -> str: ...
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
    def layer_slot(self) -> LayerSlot | int: ...
    @property
    def facet_cell(self) -> FacetCellView | None: ...
    @property
    def matrix_variable(self) -> _RawKey | None: ...

@final
class FacetCellView:
    def __new__(cls, _unavailable: NoReturn, /) -> FacetCellView: ...
    @property
    def single_level(self) -> FacetKey | None: ...
    @property
    def grid_levels(self) -> tuple[FacetKey, FacetKey] | None: ...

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
    def kind(self) -> Literal["binary64", "power_of_ten", "multiplicative", "integer", "decimal"]: ...
    @property
    def binary64(self) -> float | None: ...
    @property
    def integer(self) -> int | None: ...
    @property
    def decimal(self) -> Decimal | None: ...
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
        "tick", "guide_tick", "heatmap_cell", "table_cell", "estimate_row",
        "waterfall_base", "waterfall_terminal", "probe"
    ]: ...
    @property
    def axis(self) -> str | None: ...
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
    @property
    def row_slot(self) -> int | None: ...
    @property
    def row_id(self) -> int | None: ...
    @property
    def column_key(self) -> _RawKey | None: ...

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
    def scale(self) -> Literal["linear", "log10", "log", "symlog", "asinh", "logit", "function"]: ...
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
    def divisor(self) -> NumericFactorView: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...
    @property
    def unit(self) -> NumericUnitView | None: ...

@final
class NumericFactorView:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericFactorView: ...
    @property
    def kind(self) -> Literal["automatic_decimal", "value", "power_of_ten"]: ...
    @property
    def value(self) -> float | None: ...
    @property
    def exponent(self) -> str | None: ...

@final
class NumericUnitView:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericUnitView: ...
    @property
    def text(self) -> str: ...
    @property
    def separator(self) -> str: ...
    @property
    def placement(self) -> Literal["per_label", "shared"]: ...

@final
class NumericLocaleView:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericLocaleView: ...
    @property
    def decimal(self) -> str: ...
    @property
    def digits(self) -> tuple[str, ...]: ...
    @property
    def grouping(self) -> NumericGroupingView | None: ...
    @property
    def symbols(self) -> NumericSymbolsView: ...
    @property
    def currency(self) -> NumericCurrencyView: ...

@final
class NumericGroupingView:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericGroupingView: ...
    @property
    def separator(self) -> str: ...
    @property
    def sizes(self) -> tuple[int, ...]: ...
    @property
    def repeat(self) -> Literal["cycle", "last", "stop"]: ...

@final
class NumericSymbolsView:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericSymbolsView: ...
    @property
    def positive(self) -> str: ...
    @property
    def negative(self) -> str: ...
    @property
    def percent(self) -> str: ...
    @property
    def per_mille(self) -> str: ...

@final
class NumericCurrencyView:
    def __new__(cls, _unavailable: NoReturn, /) -> NumericCurrencyView: ...
    @property
    def prefix(self) -> str: ...
    @property
    def suffix(self) -> str: ...

@final
class Bandwidth:
    def __new__(cls, _unavailable: NoReturn, /) -> Bandwidth: ...
    @staticmethod
    def scott() -> Bandwidth: ...
    @staticmethod
    def silverman() -> Bandwidth: ...
    @staticmethod
    def absolute(h: float) -> Bandwidth: ...
    @property
    def kind(self) -> Literal["scott", "silverman", "absolute"]: ...
    @property
    def h(self) -> float | None: ...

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
    @property
    def _sampling_units(self) -> CategoryValues | None: ...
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
    def __new__(cls, entries: Sequence[tuple[str, _OpaqueColorInput]]) -> CategoricalColorMap:
        """Create an exact raw-key-to-color mapping.

        Each color accepts ``OpaqueColor``, opaque ASCII hex ``#RRGGBB``, or a
        namespaced named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        ...
    @property
    def entries(self) -> tuple[tuple[str, OpaqueColor], ...]: ...
    def color(self, raw: str) -> OpaqueColor | None: ...
    def copy_with(
        self, *, entries: Sequence[tuple[str, _OpaqueColorInput]] = ...,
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
    def __new__(cls, minimum: float | Quantity, maximum: float | Quantity) -> ColorDomain: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def minimum(self) -> float: ...
    @property
    def maximum(self) -> float: ...
    def copy_with(
        self, *, minimum: float | Quantity = ..., maximum: float | Quantity = ...,
    ) -> ColorDomain: ...

@final
class Normalization:
    def __new__(cls, _unavailable: NoReturn, /) -> Normalization: ...
    @staticmethod
    def linear() -> Normalization: ...
    @staticmethod
    def log(base: float = 10.0) -> Normalization: ...
    @staticmethod
    def symlog(linthresh: float, *, linscale: float = 1.0, base: float = 10.0) -> Normalization: ...
    @staticmethod
    def asinh(linear_width: float = 1.0) -> Normalization: ...
    @staticmethod
    def power(gamma: float) -> Normalization: ...
    @staticmethod
    def two_slope(vcenter: float) -> Normalization: ...
    @staticmethod
    def control_points(points: Sequence[tuple[float, float]]) -> Normalization: ...
    @staticmethod
    def cyclic(start: float, period: float) -> Normalization: ...
    @staticmethod
    def binned(boundaries: Sequence[float], *, right_closed: bool = False) -> Normalization: ...
    @staticmethod
    def function(forward: Callable[[float], float], inverse: Callable[[float], float]) -> Normalization: ...
    @property
    def kind(self) -> Literal["linear", "log", "symlog", "asinh", "power", "two_slope", "control_points", "cyclic", "binned", "function"]: ...
    @property
    def is_portable(self) -> bool: ...
    @property
    def base(self) -> float | None: ...
    @property
    def linthresh(self) -> float | None: ...
    @property
    def linscale(self) -> float | None: ...
    @property
    def linear_width(self) -> float | None: ...
    @property
    def gamma(self) -> float | None: ...
    @property
    def vcenter(self) -> float | None: ...
    @property
    def points(self) -> list[tuple[float, float]] | None: ...
    @property
    def start(self) -> float | None: ...
    @property
    def period(self) -> float | None: ...
    @property
    def boundaries(self) -> list[float] | None: ...
    @property
    def right_closed(self) -> bool | None: ...
    @property
    def closed(self) -> Literal["left", "right"] | None: ...
    def forward(self, x: float) -> float: ...
    def inverse(self, domain: tuple[float, float], t: float) -> float: ...

@final
class ColorExtremes:
    def __new__(cls, *, under: Color | OpaqueColor | str | None = None, over: Color | OpaqueColor | str | None = None, missing: Color | OpaqueColor | str | None = None) -> ColorExtremes: ...
    @property
    def under(self) -> Color | None: ...
    @property
    def over(self) -> Color | None: ...
    @property
    def missing(self) -> Color | None: ...

@final
class ComponentColorScale:
    def __new__(cls, _unavailable: NoReturn, /) -> ComponentColorScale: ...
    @staticmethod
    def table(
        lut: object,
        *,
        sampling: Literal["cells", "bilinear"] = "cells",
        space: _ColorSpaceLiteral = "oklab",
        hue_direction: _HueDirLiteral = "shorter",
        gamut: _GamutLiteral = "reduce_chroma",
        shape: Literal["square", "circle"] = "square",
        outside: Literal["clamp"] | _ColorInput | None = None,
        missing: _ColorInput | None = None,
        domains: tuple[_ColorDomainInput | None, _ColorDomainInput | None] | None = None,
        normalizations: tuple[Normalization | None, Normalization | None] | None = None,
        labels: tuple[str | None, str | None] | None = None,
    ) -> ComponentColorScale:
        """Create a 2D bivariate table color scale.

        Each element of ``domains`` accepts ``ColorDomain``, a ``(minimum,
        maximum)`` 2-tuple of ``float | Quantity``, or ``None``.
        """
        ...
    @staticmethod
    def combine(
        scales: Sequence[ContinuousColorScale],
        *,
        mode: Literal["srgb_add", "srgb_sub"] = "srgb_add",
        missing: Color | OpaqueColor | str | None = None,
        labels: Sequence[str | None] | None = None,
    ) -> ComponentColorScale: ...
    @property
    def kind(self) -> Literal["table", "combine"]: ...
    @property
    def arity(self) -> int: ...
    @property
    def sampling(self) -> Literal["cells", "bilinear"] | None: ...
    @property
    def space(self) -> _ColorSpaceLiteral | None: ...
    @property
    def hue_direction(self) -> _HueDirLiteral | None: ...
    @property
    def gamut(self) -> _GamutLiteral | None: ...
    @property
    def shape(self) -> Literal["square", "circle"] | None: ...
    @property
    def combination(self) -> Literal["srgb_add", "srgb_sub"] | None: ...
    @property
    def missing(self) -> Color | None: ...
    @property
    def labels(self) -> list[str | None]: ...
    @property
    def lut_shape(self) -> tuple[int, int] | None: ...
    @property
    def outside(self) -> Literal["clamp"] | Color | None: ...
    @property
    def domains(self) -> list[ColorDomain | None]: ...
    @property
    def normalizations(self) -> list[Normalization]: ...
    @property
    def scales(self) -> list[ContinuousColorScale] | None: ...
    @property
    def entries(self) -> list[list[Color]] | None: ...
    def copy_with(
        self,
        *,
        sampling: Literal["cells", "bilinear"] | None = None,
        space: _ColorSpaceLiteral | None = None,
        hue_direction: _HueDirLiteral | None = None,
        gamut: _GamutLiteral | None = None,
        shape: Literal["square", "circle"] | None = None,
        outside: Literal["clamp"] | _ColorInput | None = None,
        missing: _ColorInput | None = None,
        domains: tuple[_ColorDomainInput | None, _ColorDomainInput | None] | None = None,
        normalizations: tuple[Normalization | None, Normalization | None] | None = None,
        labels: Sequence[str | None] | None = None,
    ) -> ComponentColorScale:
        """Return a derived component color scale. Each domain accepts ``ColorDomain | tuple[float | Quantity, float | Quantity] | None``."""
        ...
    @property
    def is_portable(self) -> bool: ...
    @property
    def has_transparency(self) -> bool: ...
    def at_index(self, i: int, j: int) -> Color: ...
    def at(self, values: Sequence[float | None]) -> Color: ...
    def train_domains(self, columns: Sequence[Sequence[float | None]]) -> tuple[tuple[float, float], ...]: ...

@final
class ContinuousColorScale:
    @overload
    def with_ticks(self, positions: Sequence[float]) -> ContinuousColorScale: ...
    @overload
    def with_ticks(self, *, count: int) -> ContinuousColorScale: ...
    @property
    def tick_positions(self) -> list[float] | None: ...
    @property
    def tick_count(self) -> int | None: ...
    def with_reference_unit(self, unit: Unit | str) -> ContinuousColorScale: ...
    @property
    def reference_unit(self) -> Unit | None: ...
    def __new__(cls, _unavailable: NoReturn, /) -> ContinuousColorScale: ...
    @staticmethod
    def sequential(
        *, gradient: SequentialGradient | None = None, domain: _ColorDomainInput | None = None,
        normalization: Normalization | None = None, extremes: ColorExtremes | None = None,
        alpha_range: tuple[float, float] | None = None,
    ) -> ContinuousColorScale:
        """Create a sequential continuous color scale.

        ``domain`` accepts ``ColorDomain``, a ``(minimum, maximum)`` 2-tuple of
        ``float | Quantity``, or ``None``.
        """
        ...
    @staticmethod
    def diverging(
        center: float, *, gradient: DivergingGradient | None = None,
        domain: _ColorDomainInput | None = None,
        normalization: Normalization | None = None, extremes: ColorExtremes | None = None,
        alpha_range: tuple[float, float] | None = None,
    ) -> ContinuousColorScale:
        """Create a diverging continuous color scale anchored at ``center``.

        ``domain`` accepts ``ColorDomain``, a ``(minimum, maximum)`` 2-tuple of
        ``float | Quantity``, or ``None``.
        """
        ...
    @staticmethod
    def cyclic(
        start: float, period: float, *, gradient: SequentialGradient | None = None,
        extremes: ColorExtremes | None = None, alpha_range: tuple[float, float] | None = None,
    ) -> ContinuousColorScale: ...
    @staticmethod
    def binned(
        boundaries: Sequence[float], *, right_closed: bool = False,
        gradient: SequentialGradient | None = None, extremes: ColorExtremes | None = None,
        alpha_range: tuple[float, float] | None = None,
    ) -> ContinuousColorScale: ...
    @property
    def kind(self) -> Literal["sequential", "diverging", "cyclic", "binned"]: ...
    @property
    def domain(self) -> ColorDomain | None: ...
    @property
    def center(self) -> float | None: ...
    @property
    def sequential_gradient(self) -> SequentialGradient | None: ...
    @property
    def diverging_gradient(self) -> DivergingGradient | None: ...
    @property
    def normalization(self) -> Normalization: ...
    @property
    def extremes(self) -> ColorExtremes: ...
    @property
    def alpha_range(self) -> tuple[float, float] | None: ...
    @property
    def is_portable(self) -> bool: ...
    def with_extremes(self, *, under: Color | OpaqueColor | str | None = None, over: Color | OpaqueColor | str | None = None, missing: Color | OpaqueColor | str | None = None) -> ContinuousColorScale: ...
    def map_value(self, value: float | None) -> Color: ...
    def copy_with(
        self, *, domain: _ColorDomainInput | None = ..., center: float = ...,
        sequential_gradient: SequentialGradient | None = ...,
        diverging_gradient: DivergingGradient | None = ...,
        normalization: Normalization = ...,
        extremes: ColorExtremes | None = ...,
        alpha_range: tuple[float, float] | None = ...,
    ) -> ContinuousColorScale:
        """Return a derived continuous color scale. ``domain`` accepts ``ColorDomain | tuple[float | Quantity, float | Quantity] | None``."""
        ...

@final
class RaincloudGeometry:
    def __new__(cls, _unavailable: NoReturn, /) -> RaincloudGeometry: ...
    @property
    def category_dimension(self) -> str: ...
    @property
    def value_dimension(self) -> str: ...
    @property
    def hue_dimension(self) -> str | None: ...
    @property
    def category(self) -> CategoryValues | RawKeyValues: ...
    @property
    def density_category(self) -> CategoryValues | RawKeyValues: ...
    @property
    def point_category(self) -> CategoryValues | RawKeyValues: ...
    @property
    def hue(self) -> CategoryValues | RawKeyValues | None: ...
    @property
    def density_hue(self) -> CategoryValues | RawKeyValues | None: ...
    @property
    def point_hue(self) -> CategoryValues | RawKeyValues | None: ...
    @property
    def q1(self) -> NumericValues: ...
    @property
    def median(self) -> NumericValues: ...
    @property
    def q3(self) -> NumericValues: ...
    @property
    def density_y(self) -> NumericValues: ...
    @property
    def normalized_width(self) -> NumericValues: ...
    @property
    def point_y(self) -> NumericValues: ...
    @property
    def normalized_strip(self) -> NumericValues: ...
    def get_profiles(self) -> DensityProfiles | None: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...


@final
class StatField:
    def __new__(cls, _unavailable: NoReturn, /) -> StatField: ...
    @staticmethod
    def numeric(name: str, *, unit: str | Unit | None = None) -> StatField: ...
    @staticmethod
    def integer(name: str) -> StatField: ...
    @staticmethod
    def category(name: str) -> StatField: ...
    @staticmethod
    def boolean(name: str) -> StatField: ...
    @staticmethod
    def raw_keys(name: str) -> StatField: ...
    @staticmethod
    def date(name: str) -> StatField: ...
    @staticmethod
    def instant(name: str) -> StatField: ...
    @staticmethod
    def duration(name: str) -> StatField: ...
    @property
    def name(self) -> str: ...

@final
class StatGroup:
    def __new__(cls, _unavailable: NoReturn, /) -> StatGroup: ...
    @property
    def slots(self) -> tuple[int, ...]: ...
    @property
    def key(self) -> GroupKey | None: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    def values(self, role: DataRole) -> NumericValues | CategoryValues | RawKeyValues | DateValues | TimeValues | DurationValues: ...
    def take(self, indices: Iterable[int]) -> SourceMembers: ...
    def result(self, columns: dict[StatField, object], /, *, members: Sequence[SourceMembers | None]) -> StatResult: ...

@final
class Stat:
    def __new__(cls, _unavailable: NoReturn, /) -> Stat: ...
    @staticmethod
    def count_points(*, missing: Literal["error", "omit_null"] = "error") -> Stat: ...
    @staticmethod
    def unique_rows() -> Stat: ...
    @staticmethod
    def function(outputs: Sequence[StatField], function: Callable[[StatGroup], StatResult]) -> Stat: ...
    def outputs(self) -> tuple[StatFieldInfo, ...]: ...
    def compute(self, layer: Layer, /, *, cancel: CancelToken | None = None) -> tuple[StatResult, ...]: ...

@final
class StatFieldInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> StatFieldInfo: ...
    def get_unit(self) -> Unit | None: ...
    @property
    def field(self) -> StatFieldRef: ...
    @property
    def name(self) -> str: ...
    @property
    def domain(self) -> DataDomainRef | None: ...
    @property
    def value_type(self) -> DataValueType: ...

@final
class StatResult:
    def __new__(cls, _unavailable: NoReturn, /) -> StatResult: ...
    @property
    def representative_slots(self) -> tuple[int, ...] | None: ...
    def fields(self) -> tuple[StatFieldInfo, ...]: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def values(self, field: StatFieldRef, /) -> NativeDataValue: ...
    def members(self, field: StatFieldRef, /) -> tuple[SourceMembers | None, ...]: ...

@final
class ScientificResultEntry:
    def __new__(cls, _unavailable: NoReturn, /) -> ScientificResultEntry: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def layers(self) -> tuple[ElementRef, ...]: ...
    @property
    def group(self) -> GroupKey | None: ...
    @property
    def value(self) -> ScientificResult: ...

@final
class RenderWithResults:
    def __new__(cls, _unavailable: NoReturn, /) -> RenderWithResults: ...
    @property
    def output(self) -> Output: ...
    @property
    def results(self) -> tuple[ScientificResultEntry, ...]: ...

@final
class BoxSummary:
    def __new__(cls, _unavailable: NoReturn, /) -> BoxSummary: ...
    @property
    def groups(self) -> GroupKeys: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...
    @property
    def category(self) -> AxisValues: ...
    @property
    def q1(self) -> NumericValues: ...
    @property
    def median(self) -> NumericValues: ...
    @property
    def q3(self) -> NumericValues: ...
    @property
    def low(self) -> NumericValues: ...
    @property
    def high(self) -> NumericValues: ...
    def get_fences(self) -> Bounds | None: ...
    def get_outliers(self) -> GroupedObservations | None: ...

@final
class DensityProfiles:
    def __new__(cls, _unavailable: NoReturn, /) -> DensityProfiles: ...
    @property
    def groups(self) -> GroupKeys: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...
    @property
    def coordinate(self) -> NumericValues: ...
    @property
    def density(self) -> NumericValues: ...
    @property
    def normalized_width(self) -> NumericValues: ...
    @property
    def bandwidth(self) -> NumericValues: ...
    @property
    def display_maximum(self) -> NumericValues: ...
    def get_summaries(self) -> BoxSummary | None: ...
    def get_observations(self) -> GroupedObservations | None: ...
    def get_counts(self) -> ProfileCounts | None: ...

@final
class ProfileCounts:
    def __new__(cls, _unavailable: NoReturn, /) -> ProfileCounts: ...
    @property
    def groups(self) -> GroupKeys: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...
    @property
    def counts(self) -> IntegerValues: ...

@final
class GroupedObservations:
    def __new__(cls, _unavailable: NoReturn, /) -> GroupedObservations: ...
    @property
    def groups(self) -> GroupKeys: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...
    @property
    def values(self) -> NumericValues: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...

@final
class DensityResult:
    def __new__(cls, _unavailable: NoReturn, /) -> DensityResult: ...
    @property
    def fields(self) -> StatResult: ...
    def get_display_density(self) -> NumericValues | None: ...
    @property
    def display_divisor(self) -> float | None: ...
    @property
    def group_weight(self) -> float | None: ...
    @property
    def common_norm_count(self) -> int | None: ...
    @property
    def bandwidth(self) -> float | None: ...
    @property
    def bandwidth_unit(self) -> Unit | None: ...
    @property
    def bandwidth_reference(self) -> Unit | None: ...
    @property
    def display_bandwidth(self) -> float | None: ...
    @property
    def denominator(self) -> int | None: ...
    @property
    def kernel(self) -> Kernel: ...
    @property
    def support(self) -> tuple[float, float]: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...

@final
class ProbabilityPlotResult:
    def __new__(cls, _unavailable: NoReturn, /) -> ProbabilityPlotResult: ...
    @property
    def plotting_positions(self) -> NumericValues: ...
    @property
    def theoretical(self) -> NumericValues: ...
    @property
    def observed(self) -> NumericValues: ...
    @property
    def reference_line(self) -> tuple[float, float] | None: ...
    @property
    def reference_mode(self) -> Literal["quartiles", "identity", "hidden"]: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...

@final
class Fit:
    def __new__(cls, _unavailable: NoReturn, /) -> Fit: ...
    @staticmethod
    def ols() -> Fit: ...
    @property
    def name(self) -> Literal["ols"]: ...

@final
class FitResult:
    def __new__(cls, _unavailable: NoReturn, /) -> FitResult: ...
    def get_model(self) -> Fit: ...
    def groups(self) -> tuple[FitGroupResult, ...]: ...
    def stat_fields(self) -> StatResult: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...

@final
class FitGroupResult:
    def __new__(cls, _unavailable: NoReturn, /) -> FitGroupResult: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def layer_slot(self) -> LayerSlot | int: ...
    @property
    def group_key(self) -> GroupKey | None: ...
    @property
    def observations(self) -> FitObservationRows: ...
    @property
    def predictions(self) -> FitPredictionRows: ...
    @property
    def parameters(self) -> FitParameters: ...
    @property
    def diagnostics(self) -> FitDiagnostics: ...

@final
class FitObservationRows:
    def __new__(cls, _unavailable: NoReturn, /) -> FitObservationRows: ...
    @property
    def original_x(self) -> AxisValues: ...
    @property
    def original_y(self) -> FitResponse: ...
    @property
    def used(self) -> BooleanValues: ...
    @property
    def fitted(self) -> NumericValues: ...
    @property
    def residual(self) -> NumericValues: ...
    @property
    def original_slots(self) -> tuple[int, ...]: ...
    @property
    def source_rows(self) -> tuple[int, ...] | None: ...
    @property
    def members(self) -> tuple[SourceMembers | None, ...]: ...

@final
class FitPredictionRows:
    def __new__(cls, _unavailable: NoReturn, /) -> FitPredictionRows: ...
    @property
    def x(self) -> AxisValues: ...
    @property
    def fitted(self) -> NumericValues: ...
    @property
    def bounds(self) -> Bounds | None: ...
    @property
    def members(self) -> tuple[SourceMembers | None, ...]: ...

@final
class FitParameters:
    def __new__(cls, _unavailable: NoReturn, /) -> FitParameters: ...
    def get_coefficients(self) -> FitCoefficients | None: ...

@final
class FitCoefficients:
    def __new__(cls, _unavailable: NoReturn, /) -> FitCoefficients: ...
    @property
    def keys(self) -> tuple[RawKey, ...]: ...
    @property
    def values(self) -> NumericValues: ...

@final
class FitDiagnostics:
    def __new__(cls, _unavailable: NoReturn, /) -> FitDiagnostics: ...
    @property
    def rank(self) -> int | None: ...
    @property
    def df(self) -> int | None: ...
    @property
    def r_squared(self) -> float | None: ...
    @property
    def residual_sum_squares(self) -> float | None: ...
    def get_leverage(self) -> NumericValues | None: ...

@final
class HistogramResult:
    def __new__(cls, _unavailable: NoReturn, /) -> HistogramResult: ...
    @property
    def geometry(self) -> HistogramGeometry: ...
    @property
    def bins(self) -> StatResult: ...
    @property
    def bin_stat(self) -> Literal["count", "probability", "density"]: ...
    @property
    def denominator(self) -> int | None: ...
    @property
    def kde_bandwidth(self) -> float | None: ...
    @property
    def kde_bandwidth_unit(self) -> Unit | None: ...
    def domains(self) -> tuple[DataDomainInfo, ...]: ...
    def members(self, at: int | tuple[int, ...] | MemberAddress, /, *, domain: DataDomainRef | None = None) -> SourceMembers | None: ...

@final
class HistogramBinsData:
    @property
    def bin_lower(self) -> NumericValues: ...
    @property
    def bin_upper(self) -> NumericValues: ...
    @property
    def bin_height(self) -> NumericValues: ...
    @property
    def bin_stat(self) -> Literal["count", "probability", "density"]: ...

@final
class HistogramKde:
    def get_precomputed(self) -> tuple[NumericValues, NumericValues] | None: ...

@final
class HistogramRugData:
    @property
    def rug_x(self) -> NumericValues: ...
    @property
    def rug_baseline(self) -> NumericValues: ...
    @property
    def rug_top(self) -> NumericValues: ...

@final
class HistogramGeometry:
    @property
    def value_dimension(self) -> str: ...
    @property
    def height_dimension(self) -> str: ...
    def get_bins(self) -> HistogramBinsData: ...
    def get_kde(self) -> HistogramKde | None: ...
    def get_rug(self) -> HistogramRugData | None: ...

@final
class InteractionStyle:
    def __new__(
        cls, group: str, *, point_shape: _PointShape = "circle",
        line_pattern: _LinePattern = "solid",
    ) -> InteractionStyle: ...
    @property
    def group(self) -> str: ...
    @property
    def point_shape(self) -> _PointShape: ...
    @property
    def line_pattern(self) -> _LinePattern: ...
    def copy_with(
        self, *, group: str = ..., point_shape: _PointShape = ...,
        line_pattern: _LinePattern = ...,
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
    def data(value: DataCoordinate | Quantity) -> TextCoordinate: ...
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
    def axes(x: float, y: float) -> TextPosition: ...
    @staticmethod
    def corner(
        value: Literal["top_left", "top_right", "bottom_left", "bottom_right"],
    ) -> TextPosition: ...

@final
class DocumentMetadata:
    def __new__(
        cls, *, title: str | None = None, author: str | None = None,
        subject: str | None = None, keywords: list[str] | tuple[str, ...] | None = None,
        creator: str | None = None, creation_time: Timestamp | None = None,
    ) -> DocumentMetadata: ...
    @property
    def title(self) -> str | None: ...
    @property
    def author(self) -> str | None: ...
    @property
    def subject(self) -> str | None: ...
    @property
    def creator(self) -> str | None: ...
    @property
    def keywords(self) -> tuple[str, ...]: ...
    @property
    def creation_time(self) -> Timestamp | None: ...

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
class CancelToken:
    def __new__(cls) -> CancelToken: ...
    def cancel(self) -> None: ...
    @property
    def is_cancelled(self) -> bool: ...

_ComposeSource: TypeAlias = (
    _Canvas | _Plot | Cell | ImageAsset | Output | Composite | Text | TextPanel | Axis | Ticks
    | Legend | LegendGroup | LegendEntry | LegendSymbol
    | Layer | Element | Path2D | Polygon | MultiPolygon | Geometry2D | DrawnElement | ElementRef
    | str | PathLike[str] | PathLike[bytes]
)
_ComposeBase: TypeAlias = _ComposeSource | _Faceted
_ComposeItems: TypeAlias = _ComposeSource | Placement | Sequence[Placement]
_ComposeSlot: TypeAlias = tuple[int, int] | RectRef
_ComposeBox: TypeAlias = Rect | RectRef | BoxTarget | tuple[float, float, float, float]
_ComposePoint: TypeAlias = PlacePoint | tuple[float, float]
_ComposeProjectionFrom: TypeAlias = PanelPath | tuple[Output, PanelPath]

@final
class Placement:
    def __new__(
        cls, asset: _ComposeSource, *,
        slot: _ComposeSlot | None = None, box: _ComposeBox | None = None,
        at: _ComposePoint | None = None, fit: ObjectFit | None = None,
        position: PositionInput | None = None, anchor: _AnchorInput | None = None,
        width: float | None = None, height: float | None = None,
        boundary: BoundaryRef | None = None, projection_from: _ComposeProjectionFrom | None = None,
        x_axis: Literal["x", "y"] | AxisRef | None = None,
        y_axis: Literal["x", "y"] | AxisRef | None = None,
        image_rendering: ImageRendering | None = None,
        cancel: CancelToken | None = None,
    ) -> Placement:
        """Create a fixed placement.

        ``anchor`` accepts ``Anchor`` or any ``AnchorName`` literal;
        ``position`` accepts ``ObjectPosition``, ``(x, y)`` of
        ``PositionComponent | float``, anchor keywords, or CSS percentage/px
        strings (e.g. ``"25% 75%"``).
        """
        ...
    @staticmethod
    def connector(link: Element, *, boundary: BoundaryRef | None = None) -> Placement: ...
    def get_connector(self) -> Element | None: ...
    def get_recipe(self, *, cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, cancel: CancelToken | None = None) -> Recipe: ...

@final
class CompositionPlan:
    def __new__(
        cls, base: _ComposeBase, items: Sequence[Placement], *,
        expand_canvas: bool = False, cancel: CancelToken | None = None,
    ) -> CompositionPlan: ...
    def then(self, items: Sequence[Placement], *, expand_canvas: bool = False, cancel: CancelToken | None = None) -> CompositionPlan: ...
    def compose(self, *, cancel: CancelToken | None = None) -> Composite: ...
    def render_for_picking(self, *, cancel: CancelToken | None = None) -> PickFrame: ...
    def get_recipe(self, *, cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, cancel: CancelToken | None = None) -> Recipe: ...

@final
class ExportRegion:
    def __new__(cls, _unavailable: NoReturn, /) -> ExportRegion: ...
    @staticmethod
    def full() -> ExportRegion: ...
    @staticmethod
    def rect(value: Rect | RectRef) -> ExportRegion: ...
    @staticmethod
    def tight() -> ExportRegion: ...
    def pad(self, value: float | Insets | Literal["layout"]) -> ExportRegion: ...
    def include(self, reference: RectRef) -> ExportRegion: ...
    def exclude(self, reference: PaintBatchRef) -> ExportRegion: ...
    def within(self, value: Rect | RectRef) -> ExportRegion: ...
    def pixel_coverage(
        self, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
    ) -> ExportRegion: ...

@final
class AccessibilityReport:
    def __new__(cls, _unavailable: NoReturn, /) -> AccessibilityReport: ...
    @property
    def root(self) -> AccessibilityNode: ...
    @property
    def nodes(self) -> tuple[AccessibilityNode, ...]: ...
    @property
    def has_text(self) -> bool: ...
    def node(self, index: int) -> AccessibilityNode | None: ...
    def cell_headers(self, index: int) -> tuple[int, ...]: ...

@final
class PublicationSpec:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationSpec: ...
    @staticmethod
    def nature(columns: int) -> PublicationSpec: ...
    @staticmethod
    def science(columns: int) -> PublicationSpec: ...
    @staticmethod
    def chi(columns: int) -> PublicationSpec: ...
    @staticmethod
    def custom(width_mm: float) -> PublicationSpec: ...
    @overload
    def copy_with(
        self, *, dpi: float | None = ..., raster_width_px: None = ...,
        transparent: bool = ..., matte: OpaqueColor | Color | None = ...,
    ) -> PublicationSpec: ...
    @overload
    def copy_with(
        self, *, dpi: None = ..., raster_width_px: int | None = ...,
        transparent: bool = ..., matte: OpaqueColor | Color | None = ...,
    ) -> PublicationSpec: ...
    @property
    def dpi(self) -> float | None: ...
    @property
    def raster_width_px(self) -> int | None: ...
    @property
    def transparent(self) -> bool: ...
    @property
    def matte(self) -> OpaqueColor | None: ...
    @property
    def preset(self) -> Literal["nature", "science", "chi", "custom"]: ...
    @property
    def columns(self) -> int | None: ...
    @property
    def width_mm(self) -> float: ...
    @property
    def width_in(self) -> float: ...
    @property
    def max_height_mm(self) -> float | None: ...

_AccessibilityRole: TypeAlias = Literal[
    "figure", "panel", "heading", "subtitle", "caption", "header", "axis",
    "axis_title", "tick", "guide", "guide_title", "guide_entry", "explanation",
    "series", "overlay", "annotation", "text", "image", "table", "column_header",
    "row_header", "cell", "unknown",
]

@final
class PublicationSite:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationSite: ...
    @property
    def panel(self) -> PanelPath | None: ...
    @property
    def role(self) -> _AccessibilityRole | None: ...
    @property
    def layer(self) -> LayerSlot | int | None: ...
    @property
    def placement(self) -> int | None: ...
    @property
    def owner(self) -> int | None: ...
    @property
    def item(self) -> int: ...
    @property
    def position_css_px(self) -> tuple[float, float]: ...

@final
class PublicationScaleScope:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationScaleScope: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def layer(self) -> LayerSlot | int | None: ...
    @property
    def channel(self) -> str: ...
    @property
    def placement(self) -> int | None: ...
    @property
    def owner(self) -> int | None: ...
@final
class PublicationCoverage:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationCoverage: ...
    @property
    def measured(self) -> int: ...
    @property
    def partial(self) -> int: ...
    @property
    def unknown(self) -> int: ...
    @property
    def disabled(self) -> int: ...
    @property
    def invisible(self) -> int: ...
    @property
    def attempted_sites(self) -> int: ...
    @property
    def measured_sites(self) -> int: ...
    @property
    def weak_sites(self) -> int: ...

@final
class PublicationFinding:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationFinding: ...
    @property
    def severity(self) -> Literal["warning", "advisory", "limitation"]: ...
    @property
    def check(self) -> Literal[
        "height",
        "text_size",
        "panel_tag",
        "math_text",
        "stroke_width",
        "marker_size",
        "text_contrast",
        "mark_contrast",
        "mark_visibility",
        "color_scale",
        "color_separation",
        "guide_match",
        "raster_resolution",
        "font_embedding",
        "transform",
        "clipping",
        "path_classification",
        "unknown_role",
        "external_svg",
    ]: ...
    @property
    def measured(self) -> float | None: ...
    @property
    def unit(self) -> Literal["mm", "pt", "ppi", "ratio", "oklab"] | None: ...
    @property
    def message(self) -> str: ...
    @property
    def site(self) -> PublicationSite | None: ...
    @property
    def scale_scope(self) -> PublicationScaleScope | None: ...
    @property
    def affected(self) -> int | None: ...
    @property
    def checked(self) -> int | None: ...
    @property
    def reason(self) -> str | None: ...

@final
class PublicationReport:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationReport: ...
    @property
    def spec(self) -> PublicationSpec: ...
    @property
    def sample_width_px(self) -> int | None: ...
    @property
    def sample_height_px(self) -> int | None: ...
    @property
    def non_opaque_pixel_count(self) -> int | None: ...
    @property
    def max_pixel_contrast(self) -> float | None: ...
    def local_coverage(self, check: str) -> PublicationCoverage | None: ...
    @property
    def source_width_mm(self) -> float: ...
    @property
    def source_height_mm(self) -> float: ...
    @property
    def final_height_mm(self) -> float: ...
    @property
    def scale(self) -> float: ...
    @property
    def min_text_pt(self) -> float | None: ...
    @property
    def max_text_pt(self) -> float | None: ...
    @property
    def text_run_count(self) -> int: ...
    @property
    def ordinary_text_min_pt(self) -> float | None: ...
    @property
    def ordinary_text_max_pt(self) -> float | None: ...
    @property
    def panel_tag_min_pt(self) -> float | None: ...
    @property
    def panel_tag_max_pt(self) -> float | None: ...
    @property
    def panel_tag_count(self) -> int: ...
    @property
    def math_run_count(self) -> int: ...
    @property
    def min_stroke_pt(self) -> float | None: ...
    @property
    def max_stroke_pt(self) -> float | None: ...
    @property
    def stroke_count(self) -> int: ...
    @property
    def min_raster_dpi(self) -> float | None: ...
    @property
    def max_raster_dpi(self) -> float | None: ...
    @property
    def raster_image_count(self) -> int: ...
    @property
    def external_svg_count(self) -> int: ...
    @property
    def min_marker_pt(self) -> float | None: ...
    @property
    def max_marker_pt(self) -> float | None: ...
    @property
    def marker_count(self) -> int: ...
    @property
    def font_count(self) -> int: ...
    @property
    def embeddable_font_count(self) -> int: ...
    @property
    def subsettable_font_count(self) -> int: ...
    @property
    def findings(self) -> tuple[PublicationFinding, ...]: ...
    @property
    def has_warnings(self) -> bool: ...
    @property
    def has_limitations(self) -> bool: ...

@final
class AccessibilityNode:
    def __new__(cls, _unavailable: NoReturn, /) -> AccessibilityNode: ...
    @property
    def index(self) -> int: ...
    @property
    def parent(self) -> int | None: ...
    @property
    def children(self) -> tuple[int, ...]: ...
    @property
    def role(self) -> _AccessibilityRole: ...
    @property
    def panel(self) -> PanelPath: ...
    @property
    def batch(self) -> PaintBatchRef | None: ...
    @property
    def layer(self) -> LayerSlot | int | None: ...
    @property
    def axis(self) -> AxisRef | None: ...
    @property
    def guide_section(self) -> int | None: ...
    @property
    def scale(self) -> ScaleRef | None: ...
    @property
    def label(self) -> str | None: ...
    @property
    def alt_text(self) -> str | None: ...
    @property
    def issue(self) -> Literal[
        "unlabelled_image", "unlabelled_formula", "empty_description", "unknown",
    ] | None: ...
    @property
    def placement(self) -> int | None: ...
    @property
    def omitted_markers(self) -> int: ...
    @property
    def summaries(self) -> tuple[AccessibilitySummary, ...]: ...
    @property
    def row(self) -> int | None: ...
    @property
    def column(self) -> int | None: ...
    @property
    def span(self) -> tuple[int, int]: ...

@final
class AccessibilitySummary:
    def __new__(cls, _unavailable: NoReturn, /) -> AccessibilitySummary: ...
    @property
    def statistic(self) -> Literal[
        "histogram", "density", "probability_plot", "fit", "stat", "box", "profiles",
        "raincloud", "unknown",
    ]: ...
    @property
    def bin_stat(self) -> Literal["count", "probability", "density"] | None: ...
    @property
    def result(self) -> int: ...
    @property
    def domain(self) -> int: ...
    @property
    def shape(self) -> tuple[int, ...]: ...
    @property
    def group(self) -> GroupKey | None: ...

@final
class PublicationPage:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationPage: ...
    def accessibility(self) -> AccessibilityReport: ...
    def item_node(self, index: int) -> int | None: ...
    @property
    def size_css_px(self) -> tuple[float, float]: ...
    @property
    def physical_size(self) -> PhysicalSize | None: ...
    @property
    def description(self) -> str: ...
    @property
    def items(self) -> tuple[PublicationItem, ...]: ...
    @property
    def fonts(self) -> tuple[PublicationFont, ...]: ...
    @property
    def images(self) -> tuple[PublicationImage, ...]: ...

@final
class PublicationFont:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationFont: ...
    @property
    def file_digest(self) -> bytes: ...
    @property
    def face_index(self) -> int: ...
    @property
    def embedding_bytes(self) -> bytes | None: ...
    @property
    def allows_subsetting(self) -> bool: ...

@final
class PublicationImage:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationImage: ...
    @property
    def mime_type(self) -> str: ...
    @property
    def requires_viewer_fonts(self) -> bool: ...
    @property
    def has_pixel_field(self) -> bool: ...
    def as_bytes(self) -> bytes: ...
    def decode_srgba8(self) -> tuple[int, int, bytes]: ...
    def sample_local(self, point: tuple[float, float], footprint: tuple[float, float, float, float]) -> tuple[float, float, float, float] | None: ...

@final
class PublicationPath:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationPath: ...
    def verbs(self) -> tuple[PathVerb, ...]: ...

@final
class PublicationGlyph:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationGlyph: ...
    @property
    def glyph_id(self) -> int: ...
    @property
    def cluster(self) -> int: ...
    @property
    def transform(self) -> Affine2D: ...
    @property
    def position(self) -> tuple[float, float]: ...
    @property
    def outline(self) -> PublicationPath: ...

@final
class PublicationStroke:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationStroke: ...
    @property
    def width(self) -> float: ...
    @property
    def cap(self) -> LineCapValue: ...
    @property
    def join(self) -> LineJoinValue: ...
    @property
    def miter_limit(self) -> float: ...
    @property
    def dashes(self) -> tuple[float, ...]: ...
    @property
    def dash_offset(self) -> float: ...

@final
class PublicationSolid:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationSolid: ...
    @property
    def kind(self) -> Literal["solid"]: ...
    @property
    def color(self) -> Color: ...
    @property
    def opaque_srgb8(self) -> tuple[int, int, int] | None: ...

@final
class PublicationLinear:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationLinear: ...
    @property
    def kind(self) -> Literal["linear"]: ...
    @property
    def start(self) -> tuple[float, float]: ...
    @property
    def end(self) -> tuple[float, float]: ...
    @property
    def user_space(self) -> bool: ...
    @property
    def spread(self) -> SpreadModeValue: ...
    @property
    def stops(self) -> tuple[PaintStop, ...]: ...
    @property
    def transform(self) -> Affine2D | None: ...
    @property
    def opaque_srgb8(self) -> tuple[int, int, int] | None: ...

@final
class PublicationRadial:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationRadial: ...
    @property
    def kind(self) -> Literal["radial"]: ...
    @property
    def center(self) -> tuple[float, float]: ...
    @property
    def radius(self) -> float: ...
    @property
    def focus(self) -> tuple[float, float] | None: ...
    @property
    def user_space(self) -> bool: ...
    @property
    def spread(self) -> SpreadModeValue: ...
    @property
    def stops(self) -> tuple[PaintStop, ...]: ...
    @property
    def transform(self) -> Affine2D | None: ...
    @property
    def opaque_srgb8(self) -> tuple[int, int, int] | None: ...

@final
class PublicationHatch:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationHatch: ...
    @property
    def kind(self) -> Literal["hatch"]: ...
    @property
    def angle(self) -> float: ...
    @property
    def spacing(self) -> float: ...
    @property
    def width(self) -> float: ...
    @property
    def color(self) -> Color: ...
    @property
    def background(self) -> Color | None: ...
    @property
    def origin(self) -> tuple[float, float]: ...
    @property
    def transform(self) -> Affine2D | None: ...
    @property
    def opaque_srgb8(self) -> tuple[int, int, int] | None: ...

@final
class PublicationTile:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationTile: ...
    @property
    def kind(self) -> Literal["tile"]: ...
    @property
    def size(self) -> tuple[float, float]: ...
    @property
    def origin(self) -> tuple[float, float]: ...
    @property
    def transform(self) -> Affine2D | None: ...
    @property
    def items(self) -> tuple[PublicationItem, ...]: ...
    @property
    def opaque_srgb8(self) -> tuple[int, int, int] | None: ...

@final
class PublicationPushTransform:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationPushTransform: ...
    @property
    def kind(self) -> Literal["push_transform"]: ...
    @property
    def transform(self) -> Affine2D: ...

@final
class PublicationPushClip:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationPushClip: ...
    @property
    def kind(self) -> Literal["push_clip"]: ...
    @property
    def path(self) -> PublicationPath: ...
    @property
    def rule(self) -> FillRuleValue: ...

@final
class PublicationPushGroup:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationPushGroup: ...
    @property
    def kind(self) -> Literal["push_group"]: ...
    @property
    def opacity(self) -> float: ...
    @property
    def blend(self) -> BlendValue: ...
    @property
    def isolation(self) -> IsolationValue: ...

@final
class PublicationPop:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationPop: ...
    @property
    def kind(self) -> Literal["pop"]: ...

@final
class PublicationFill:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationFill: ...
    @property
    def kind(self) -> Literal["fill"]: ...
    @property
    def path(self) -> PublicationPath: ...
    @property
    def paint(self) -> PublicationPaint: ...
    @property
    def rule(self) -> FillRuleValue: ...
    @property
    def crisp_edges(self) -> bool: ...
    @property
    def layer(self) -> str | None: ...

@final
class PublicationStrokeItem:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationStrokeItem: ...
    @property
    def kind(self) -> Literal["stroke"]: ...
    @property
    def path(self) -> PublicationPath: ...
    @property
    def paint(self) -> PublicationPaint: ...
    @property
    def style(self) -> PublicationStroke: ...
    @property
    def layer(self) -> str | None: ...

@final
class PublicationImageItem:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationImageItem: ...
    @property
    def kind(self) -> Literal["image"]: ...
    @property
    def image(self) -> PublicationImage: ...
    @property
    def rect(self) -> Rect: ...
    @property
    def sampling(self) -> ImageRendering: ...
    @property
    def layer(self) -> str | None: ...

@final
class PublicationGlyphRun:
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationGlyphRun: ...
    @property
    def kind(self) -> Literal["glyph_run"]: ...
    @property
    def font(self) -> PublicationFont: ...
    @property
    def glyphs(self) -> tuple[PublicationGlyph, ...]: ...
    @property
    def source(self) -> str: ...
    @property
    def span(self) -> tuple[int, int]: ...
    @property
    def font_size(self) -> float: ...
    @property
    def paint(self) -> Color: ...
    @property
    def bidi_level(self) -> int: ...
    @property
    def construction_part(self) -> bool: ...
    @property
    def layer(self) -> str | None: ...

@final
class DeviceCapabilities:
    def __new__(cls, _unavailable: NoReturn, /) -> DeviceCapabilities: ...
    @staticmethod
    def byte_page(suffix: str, mime_type: str) -> DeviceCapabilities: ...
    @staticmethod
    def byte_pages(suffix: str, mime_type: str) -> DeviceCapabilities: ...
    @staticmethod
    def native_page() -> DeviceCapabilities: ...
    @staticmethod
    def native_pages() -> DeviceCapabilities: ...
    def bookmarks(self, enabled: bool) -> DeviceCapabilities: ...
    @property
    def supports_bookmarks(self) -> bool: ...
    def polygon_fills(self, colors: Iterable[tuple[int, int, int]]) -> DeviceCapabilities: ...
    @property
    def suffix(self) -> str | None: ...
    @property
    def mime_type(self) -> str | None: ...
    @property
    def supports_multiple_pages(self) -> bool: ...

@final
class DeviceWriter:
    def __new__(cls, _unavailable: NoReturn, /) -> DeviceWriter: ...
    def write_all(self, data: bytes, /) -> None: ...

@final
class DeviceTarget:
    def __new__(cls, _unavailable: NoReturn, /) -> DeviceTarget: ...
    @property
    def writer(self) -> DeviceWriter | None: ...
    def defer(self) -> Callable[[], None]: ...

@final
class JobInfo:
    @property
    def bookmarks(self) -> tuple[PdfBookmark, ...]: ...
    def __new__(cls, _unavailable: NoReturn, /) -> JobInfo: ...
    @property
    def page_count(self) -> int: ...

@final
class PageInfo:
    def __new__(cls, _unavailable: NoReturn, /) -> PageInfo: ...
    @property
    def index(self) -> int: ...
    @property
    def size_css_px(self) -> tuple[float, float]: ...
    def point_frame(self) -> PointFrame: ...

@final
class PointFrame:
    def __new__(cls, _unavailable: NoReturn, /) -> PointFrame: ...
    @property
    def page_box(self) -> tuple[float, float, float, float]: ...
    @property
    def css_to_pt(self) -> tuple[float, float, float, float, float, float]: ...
    @property
    def clip_css_px(self) -> Rect | None: ...

@final
class PublicationJob:
    @property
    def bookmarks(self) -> tuple[PdfBookmark, ...]: ...
    def __new__(cls, _unavailable: NoReturn, /) -> PublicationJob: ...
    @property
    def pages(self) -> tuple[PublicationPage, ...]: ...
    @property
    def page_info(self) -> tuple[PageInfo, ...]: ...

@final
class PdfBookmark:
    def __new__(cls, _unavailable: NoReturn, /) -> PdfBookmark: ...
    @property
    def page(self) -> int: ...
    @property
    def title(self) -> Text: ...
    @property
    def logical_title(self) -> str: ...

@final
class PageSnapshot:
    def __new__(cls, _unavailable: NoReturn, /) -> PageSnapshot: ...
    @property
    def name(self) -> str | None: ...
    def render(self, *, cancel: CancelToken | None = None) -> Output: ...

_FrameFigure = _Plot | _Canvas | _Faceted
_FrameSource = _FrameFigure | Output | Composite | PageSnapshot
_FrameDuration = int | float | Fraction | Duration

@final
class TimedOutput:
    def __new__(cls, output: Output, duration: _FrameDuration) -> TimedOutput: ...
    @property
    def name(self) -> str | None: ...
    @property
    def output(self) -> Output: ...
    @property
    def duration(self) -> float: ...
    @property
    def duration_ns(self) -> int: ...
    @property
    def duration_fraction(self) -> Fraction: ...

@final
class ConfiguredFrame:
    def __new__(cls, _unavailable: NoReturn, /) -> ConfiguredFrame: ...
    @property
    def name(self) -> str | None: ...
    @property
    def figure(self) -> _FrameFigure: ...
    @property
    def duration(self) -> float: ...
    @property
    def duration_ns(self) -> int: ...
    @property
    def duration_fraction(self) -> Fraction: ...

@final
class Frames:
    def __new__(cls, frames: Iterable[tuple[_FrameSource, _FrameDuration] | TimedOutput | ConfiguredFrame], /) -> Frames: ...
    def __len__(self) -> int: ...
    def frame(self, selector: str | int) -> TimedOutput | ConfiguredFrame: ...
    @overload
    def push(self, figure: TimedOutput | ConfiguredFrame, *, name: str | None = None) -> Frames: ...
    @overload
    def push(self, figure: _FrameSource, duration: _FrameDuration, *, name: str | None = None) -> Frames: ...
    @overload
    def replace(self, selector: str | int, figure: TimedOutput | ConfiguredFrame) -> Frames: ...
    @overload
    def replace(self, selector: str | int, figure: _FrameSource, *, duration: _FrameDuration | None = None) -> Frames: ...
    def domains(self, policy: Literal["shared", "per_frame"]) -> Frames: ...
    def layout(self, policy: Literal["fixed", "per_frame"]) -> Frames: ...
    def render(self, *, cancel: CancelToken | None = None) -> tuple[TimedOutput, ...]: ...
    def get_recipe(self, *, cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, cancel: CancelToken | None = None) -> Recipe: ...
    def apng(
        self, path: _Path, *,
        loop_count: int = 1, compression: PngCompression | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def gif(
        self, path: _Path, *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: None = None, matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def gif(
        self, path: _Path, *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: float | None = None, matte: None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def webp(
        self, path: _Path, *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def webp(
        self, path: _Path, *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def avif(
        self, path: _Path, *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None, full_range: bool = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def avif(
        self, path: _Path, *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        chroma: Literal["444"] | None = None, full_range: Literal[True] = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    def mp4(
        self, path: _Path, *,
        codec: Literal["h264"] = "h264", matte: OpaqueColor | Color | None = None,
        fps: int | Fraction | None = None, sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def webm(
        self, path: _Path, *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def webm(
        self, path: _Path, *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: Literal["preserve"],
        matte: None = None, fps: int | Fraction | None = None, sizing: Literal["source"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    def mkv(
        self, path: _Path, *,
        codec: Literal["ffv1"] = "ffv1", pixel_format: Literal["bgra8"] = "bgra8",
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def mov(
        self, path: _Path, *,
        codec: Literal["prores"] = "prores",
        profile: Literal["prores_422_hq", "prores_4444"] = "prores_422_hq", alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def mov(
        self, path: _Path, *,
        codec: Literal["prores"] = "prores", profile: Literal["prores_4444"],
        alpha: Literal["preserve"], matte: None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def html(
        self, path: _Path, *,
        playback: Literal["frames"] = "frames", loop_count: int = 1, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def html(
        self, path: _Path, *,
        playback: Literal["video"], video: Literal["webm", "mp4"], loop_count: int = 1,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['html'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['svg'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['svgz'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['rgba'], width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pict'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['png'] = "png", dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['avif'], quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['jp2'], lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['jpeg'], quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['webp'], lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['bmp'], dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['ppm'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['sgi'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["apng"], *,
        loop_count: int = 1, compression: PngCompression | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["gif"], *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: None = None, matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["gif"], *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: float | None = None, matte: None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["webp"], *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["webp"], *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["avif"], *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None, full_range: bool = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["avif"], *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        chroma: Literal["444"] | None = None, full_range: Literal[True] = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["mp4"], *,
        codec: Literal["h264"] = "h264", matte: OpaqueColor | Color | None = None,
        fps: int | Fraction | None = None, sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["webm"], *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["webm"], *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: Literal["preserve"],
        matte: None = None, fps: int | Fraction | None = None, sizing: Literal["source"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["mkv"], *,
        codec: Literal["ffv1"] = "ffv1", pixel_format: Literal["bgra8"] = "bgra8",
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["mov"], *,
        codec: Literal["prores"] = "prores",
        profile: Literal["prores_422_hq", "prores_4444"] = "prores_422_hq", alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["mov"], *,
        codec: Literal["prores"] = "prores", profile: Literal["prores_4444"],
        alpha: Literal["preserve"], matte: None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["html"], *,
        playback: Literal["frames"] = "frames", loop_count: int = 1, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["html"], *,
        playback: Literal["video"], video: Literal["webm", "mp4"], loop_count: int = 1,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['html'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['svg'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['svgz'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['rgba'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pict'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['png'] = "png",
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['avif'],
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['jp2'],
        lossless: bool | None = None, ratio: float | None = None, alpha: bool = True,
        icc: bytes | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['jpeg'],
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['webp'],
        lossless: bool = False, quality: int | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['bmp'],
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['ppm'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['sgi'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["apng"], *,
        loop_count: int = 1, compression: PngCompression | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["gif"], *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: None = None, matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["gif"], *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: float | None = None, matte: None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["webp"], *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["webp"], *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["avif"], *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None, full_range: bool = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["avif"], *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        chroma: Literal["444"] | None = None, full_range: Literal[True] = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["mp4"], *,
        codec: Literal["h264"] = "h264", matte: OpaqueColor | Color | None = None,
        fps: int | Fraction | None = None, sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["webm"], *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["webm"], *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: Literal["preserve"],
        matte: None = None, fps: int | Fraction | None = None, sizing: Literal["source"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["mkv"], *,
        codec: Literal["ffv1"] = "ffv1", pixel_format: Literal["bgra8"] = "bgra8",
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["mov"], *,
        codec: Literal["prores"] = "prores",
        profile: Literal["prores_422_hq", "prores_4444"] = "prores_422_hq", alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["mov"], *,
        codec: Literal["prores"] = "prores", profile: Literal["prores_4444"],
        alpha: Literal["preserve"], matte: None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["html"], *,
        playback: Literal["frames"] = "frames", loop_count: int = 1, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["html"], *,
        playback: Literal["video"], video: Literal["webm", "mp4"], loop_count: int = 1,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['html'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['svg'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['svgz'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['rgba'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pict'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['png'] = "png",
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['avif'],
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['jp2'],
        lossless: bool | None = None, ratio: float | None = None, alpha: bool = True,
        icc: bytes | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['jpeg'],
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['webp'],
        lossless: bool = False, quality: int | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['bmp'],
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['ppm'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['sgi'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["apng"], *,
        loop_count: int = 1, compression: PngCompression | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["gif"], *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: None = None, matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["gif"], *,
        loop_count: int = 1,
        palette: Literal["auto", "exact"] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal["none", "floyd_steinberg"] | None = None, comment: str | None = None,
        threshold: float | None = None, matte: None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["webp"], *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["webp"], *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["avif"], *,
        loop_count: int = 1, lossless: Literal[False] = False, quality: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None, full_range: bool = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["avif"], *,
        loop_count: int = 1, lossless: bool = False, quality: None = None,
        chroma: Literal["444"] | None = None, full_range: Literal[True] = True,
        speed: int | None = None, alpha: bool = True, pasp: tuple[int, int] | None = None,
        icc: bytes | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["mp4"], *,
        codec: Literal["h264"] = "h264", matte: OpaqueColor | Color | None = None,
        fps: int | Fraction | None = None, sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["webm"], *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["webm"], *,
        codec: Literal["vp9"] = "vp9", crf: int | None = None, alpha: Literal["preserve"],
        matte: None = None, fps: int | Fraction | None = None, sizing: Literal["source"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["mkv"], *,
        codec: Literal["ffv1"] = "ffv1", pixel_format: Literal["bgra8"] = "bgra8",
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["mov"], *,
        codec: Literal["prores"] = "prores",
        profile: Literal["prores_422_hq", "prores_4444"] = "prores_422_hq", alpha: None = None,
        matte: OpaqueColor | Color | None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["mov"], *,
        codec: Literal["prores"] = "prores", profile: Literal["prores_4444"],
        alpha: Literal["preserve"], matte: None = None, fps: int | Fraction | None = None,
        sizing: Literal["source"] | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["html"], *,
        playback: Literal["frames"] = "frames", loop_count: int = 1, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["html"], *,
        playback: Literal["video"], video: Literal["webm", "mp4"], loop_count: int = 1,
        dpi: float | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...

    @overload
    def archive(
        self, path: _Path, *, format: Literal['html'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['svg'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['svgz'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['rgba'], width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['emf'], text: Literal['outline'] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['wmf'], text: Literal['outline'] | None = None,
        units_per_inch: int = 1440, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pict'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['png'] = "png", dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['avif'], quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['jp2'], lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['jpeg'], quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['webp'], lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['bmp'], dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['ppm'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['sgi'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['html'], *, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['svg'], *, preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['svgz'], *, preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['rgba'], *, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['emf'], *,
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['wmf'], *,
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pictex'], *,
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pict'], *, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pgf', 'pgf_bundle'], *,
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['ps', 'eps'], *,
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pdf'], *,
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['png'], *, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['avif'], *, quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['jp2'], *, lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['gif'], *,
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['jpeg'], *, quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['webp'], *, lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['tiff'], *,
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['bmp'], *, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['ppm'], *, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['psd'], *,
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['sgi'], *, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...

@final
class Pages:
    # Pages image delivery: write_sequence
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['html'], *, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['svg'], *, preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['svgz'], *, preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['rgba'], *, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['emf'], *,
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['wmf'], *,
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pictex'], *,
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pict'], *, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pgf', 'pgf_bundle'], *,
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['ps', 'eps'], *,
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['pdf'], *,
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['png'], *, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['avif'], *, quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['jp2'], *, lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['gif'], *,
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['jpeg'], *, quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['webp'], *, lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['tiff'], *,
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['bmp'], *, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['ppm'], *, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['psd'], *,
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_sequence(
        self, paths: Iterable[_Path], format: Literal['sgi'], *, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    # End Pages image delivery: write_sequence
    # Pages image delivery: archive
    @overload
    def archive(
        self, path: _Path, *, format: Literal['html'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['svg'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['svgz'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['rgba'], width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['emf'], text: Literal['outline'] | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['wmf'], text: Literal['outline'] | None = None,
        units_per_inch: int = 1440, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pict'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['png'] = "png", dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['avif'], quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['jp2'], lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['jpeg'], quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['webp'], lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['bmp'], dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['ppm'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def archive(
        self, path: _Path, *, format: Literal['sgi'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    # End Pages image delivery: archive
    def page(self, selector: str | int) -> PageSnapshot: ...
    def replace(self, selector: str | int, figure: _Plot | _Canvas | _Faceted | Output | Composite | PageSnapshot) -> Pages: ...
    def get_recipe(self, *, cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, cancel: CancelToken | None = None) -> Recipe: ...
    def bookmark(self, page: int, title: str | Text) -> Pages: ...
    def bookmarks(self) -> tuple[PdfBookmark, ...]: ...
    def clear_bookmarks(self) -> Pages: ...
    def __new__(cls, pages: Iterable[_Plot | _Canvas | _Faceted | Output | Composite | PageSnapshot], /) -> Pages: ...
    def tiff(
        self, path: _Path, *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    def avif(self, path: _Path, *,
        primary: int | None = None,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    def ps(self, path: _Path, *, text: Literal["outline", "embedded"] | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> None: ...
    def pdf(self, path: _Path, *, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> None: ...
    # Pages image delivery: encode
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['html'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['svg'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['svgz'], preserve_text: bool | None = None,
        emit_element_ids: bool | None = None, compression_level: int | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['rgba'], width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pict'], graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['png'] = "png", dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: PngCompression | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['avif'], quality: int | None = None,
        lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['jp2'], lossless: bool | None = None,
        ratio: float | None = None, alpha: bool = True, icc: bytes | None = None,
        dpi: float | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['jpeg'], quality: int | None = None,
        matte: OpaqueColor | Color | None = None, dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['webp'], lossless: bool = False,
        quality: int | None = None, dpi: float | None = None, width: int | None = None,
        matte: OpaqueColor | Color | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['bmp'], dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        bit_depth: Literal[24, 32] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['ppm'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["zip"], *, image: Literal['sgi'], width: int | None = None,
        height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> bytes: ...
    # End Pages image delivery: encode
    @overload
    def encode(self, format: PublicationDevice, *, cancel: CancelToken | None = None) -> bytes: ...
    @overload
    def encode(self, format: Literal["avif"], *,
        primary: int | None = None,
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
        self, format: Literal["pictex"], *,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> bytes: ...
    @overload
    def encode(self, format: Literal["ps"], *, text: Literal["outline", "embedded"] | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> bytes: ...
    @overload
    def encode(self, format: Literal["pdf"], *, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> bytes: ...
    @overload
    def encode(
        self, format: Literal["tiff"], *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> bytes: ...
    # Pages image delivery: save_with
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['html'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['svg'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['svgz'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['rgba'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pict'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['png'] = "png",
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['avif'],
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['jp2'],
        lossless: bool | None = None, ratio: float | None = None, alpha: bool = True,
        icc: bytes | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['jpeg'],
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['webp'],
        lossless: bool = False, quality: int | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['bmp'],
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['ppm'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["zip"], *, image: Literal['sgi'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    # End Pages image delivery: save_with
    @overload
    def save_with(self, path: _Path, format: PublicationDevice, *, cancel: CancelToken | None = None) -> None: ...
    @overload
    def save_with(self, path: _Path, format: Literal["avif"], *,
        primary: int | None = None,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["pictex"], *,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def save_with(self, path: _Path, format: Literal["ps"], *, text: Literal["outline", "embedded"] | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> None: ...
    @overload
    def save_with(self, path: _Path, format: Literal["pdf"], *, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> None: ...
    @overload
    def save_with(
        self, path: _Path, format: Literal["tiff"], *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    # Pages image delivery: write_to
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['html'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['svg'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['svgz'],
        preserve_text: bool | None = None, emit_element_ids: bool | None = None,
        compression_level: int | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['rgba'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['emf'],
        text: Literal['outline'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['wmf'],
        text: Literal['outline'] | None = None, units_per_inch: int = 1440,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pictex'],
        mode: Literal['pure', 'color_package'] | None = None,
        text: Literal['document'] | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pict'],
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pgf', 'pgf_bundle'],
        text: Literal['outline', 'document'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['ps', 'eps'],
        text: Literal['outline', 'embedded'] | None = None, graphics: Graphics | None = None,
        raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['pdf'],
        text: Literal['outline', 'embedded'] | None = None,
        metadata: DocumentMetadata | None = None, tagged: bool | None = None,
        graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['png'] = "png",
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, compression: PngCompression | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['avif'],
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal['444', '422', '420', '400'] | None = None, full_range: bool = True,
        pasp: tuple[int, int] | None = None, exif: bytes | None = None, xmp: str | None = None,
        dpi: float | None = None, alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['jp2'],
        lossless: bool | None = None, ratio: float | None = None, alpha: bool = True,
        icc: bytes | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['gif'],
        palette: Literal['auto', 'exact'] | Iterable[OpaqueColor | Color] | None = None,
        dither: Literal['none', 'floyd_steinberg'] | None = None, threshold: float | None = None,
        comment: str | None = None, matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['jpeg'],
        quality: int | None = None, matte: OpaqueColor | Color | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['webp'],
        lossless: bool = False, quality: int | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['tiff'],
        compression: Literal['none', 'deflate', 'lzw'] | None = None, dpi: float | None = None,
        matte: OpaqueColor | Color | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['bmp'],
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None, bit_depth: Literal[24, 32] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['ppm'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        encoding: Literal['p3', 'p6'] | None = None, maxval: int | None = None,
        transfer: Literal['bt709', 'srgb'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['psd'],
        layers: Literal['merged', 'native'] = 'merged', dpi: float | None = None,
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["zip"], *, image: Literal['sgi'],
        width: int | None = None, height: int | None = None, scale: float | None = None,
        compression: Literal['none', 'rle'] | None = None, region: RegionInput = None,
        pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> None: ...
    # End Pages image delivery: write_to
    @overload
    def write_to(self, writer: BinaryWriter, format: PublicationDevice, *, cancel: CancelToken | None = None) -> None: ...
    @overload
    def write_to(self, writer: BinaryWriter, format: Literal["avif"], *,
        primary: int | None = None,
        quality: int | None = None, lossless: bool = False, speed: int | None = None,
        chroma: Literal["444", "422", "420", "400"] | None = None,
        full_range: bool = True, pasp: tuple[int, int] | None = None,
        exif: bytes | None = None, xmp: str | None = None, dpi: float | None = None,
        alpha: bool = True, icc: bytes | None = None,
        matte: OpaqueColor | Color | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["pictex"], *,
        mode: Literal["pure", "color_package"] | None = None,
        text: Literal["document"] | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...
    @overload
    def write_to(self, writer: BinaryWriter, format: Literal["ps"], *, text: Literal["outline", "embedded"] | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> None: ...
    @overload
    def write_to(self, writer: BinaryWriter, format: Literal["pdf"], *, text: Literal["outline", "embedded"] | None = None, metadata: DocumentMetadata | None = None, tagged: bool | None = None, graphics: Graphics | None = None, raster_dpi: float | None = None, region: RegionInput = None, pad: Padding = None, transparent: bool = False, matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None) -> None: ...
    @overload
    def write_to(
        self, writer: BinaryWriter, format: Literal["tiff"], *,
        compression: Literal["none", "deflate", "lzw"] | None = None,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        matte: OpaqueColor | Color | None = None,
        scale: float | None = None, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, cancel: CancelToken | None = None,
    ) -> None: ...
    def draw_to(self, device: PublicationDevice, *, cancel: CancelToken | None = None) -> None: ...

@final
class PixelBuffer:
    def __new__(cls, _unavailable: NoReturn, /) -> PixelBuffer: ...
    @property
    def width(self) -> int: ...
    @property
    def height(self) -> int: ...
    @property
    def stride(self) -> int: ...
    @property
    def pixel_format(self) -> PixelFormat: ...
    @property
    def row_order(self) -> RowOrder: ...
    @property
    def color_space(self) -> Literal["srgb"]: ...
    @property
    def dpi(self) -> float | None: ...
    @property
    def view(self) -> memoryview: ...

@final
class Composite(_SinglePublication):
    def __new__(cls, _unavailable: NoReturn, /) -> Composite: ...
    def draw_to(self, device: PublicationDevice, *, cancel: CancelToken | None = None) -> Output: ...
    def pixels(
        self, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer: ...

    def pixels_into(
        self, dst: object, *, width: int | None = None, height: int | None = None,
        stride: int | None = None, dpi: float | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...

    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def base_origin_in_output(self) -> tuple[float, float]: ...
    @property
    def output(self) -> Output: ...
    def layout_report(self) -> LayoutReport: ...
    def png(
        self, path: _Path, *,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def png_preview(
        self, path: _Path, *, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...
    def drawn_element(self, reference: ElementRef, *, panel: PanelPath | None = None) -> DrawnElement: ...
    def select_drawn(self, selector: DrawnSelector) -> DrawnElement: ...
    def compose(
        self, asset: _ComposeItems, *,
        slot: _ComposeSlot | None = None, box: _ComposeBox | None = None,
        at: _ComposePoint | None = None, fit: ObjectFit | None = None,
        position: PositionInput | None = None, anchor: _AnchorInput | None = None,
        width: float | None = None, height: float | None = None,
        boundary: BoundaryRef | None = None, projection_from: _ComposeProjectionFrom | None = None,
        x_axis: Literal["x", "y"] | AxisRef | None = None,
        y_axis: Literal["x", "y"] | AxisRef | None = None,
        image_rendering: ImageRendering | None = None,
        expand_canvas: bool = False, cancel: CancelToken | None = None,
    ) -> Composite: ...

def _compose(base: _ComposeBase, items: Sequence[Placement], *, expand_canvas: bool = False, cancel: CancelToken | None = None) -> Composite: ...

@final
class ImageAsset:
    def __new__(cls, _unavailable: NoReturn, /) -> ImageAsset: ...
    def compose(
        self, asset: _ComposeItems, *,
        slot: _ComposeSlot | None = None, box: _ComposeBox | None = None,
        at: _ComposePoint | None = None, fit: ObjectFit | None = None,
        position: PositionInput | None = None, anchor: _AnchorInput | None = None,
        width: float | None = None, height: float | None = None,
        boundary: BoundaryRef | None = None,
        projection_from: _ComposeProjectionFrom | None = None,
        x_axis: Literal["x", "y"] | AxisRef | None = None,
        y_axis: Literal["x", "y"] | AxisRef | None = None,
        image_rendering: ImageRendering | None = None,
        expand_canvas: bool = False, cancel: CancelToken | None = None,
    ) -> Composite: ...
    @staticmethod
    def from_path(path: _Path, *, cancel: CancelToken | None = None) -> ImageAsset: ...
    @staticmethod
    def from_png_bytes(bytes: bytes, *, cancel: CancelToken | None = None) -> ImageAsset: ...
    @staticmethod
    def from_pixels(pixels: PixelBuffer, *, cancel: CancelToken | None = None) -> ImageAsset: ...
    @staticmethod
    def from_svg_bytes(bytes: bytes, *, cancel: CancelToken | None = None) -> ImageAsset: ...
    @property
    def width(self) -> float | None: ...
    @property
    def height(self) -> float | None: ...
    @property
    def aspect_ratio(self) -> float | None: ...

@final
class ImageFontSubstitution:
    def __new__(cls, _unavailable: NoReturn, /) -> ImageFontSubstitution: ...
    @property
    def requested(self) -> str: ...
    @property
    def selected(self) -> str: ...
    @property
    def scalar(self) -> str | None: ...

@final
class PositionComponent:
    def __new__(cls, fraction: float, offset: float = 0.0) -> PositionComponent: ...
    @staticmethod
    def fraction(value: float) -> PositionComponent: ...
    @staticmethod
    def percent(value: float) -> PositionComponent: ...
    @staticmethod
    def px(value: float) -> PositionComponent: ...
    def get_fraction(self) -> float: ...
    def get_offset(self) -> float: ...

@final
class ObjectPosition:
    def __new__(cls, x: PositionComponent, y: PositionComponent) -> ObjectPosition: ...
    @staticmethod
    def center() -> ObjectPosition: ...
    @staticmethod
    def bottom() -> ObjectPosition: ...

@final
class Output(_SinglePublication):
    def html(
        self, path: _Path, *, graphics: Graphics | None = None, raster_dpi: float | None = None,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def __new__(cls, _unavailable: NoReturn, /) -> Output: ...
    def accessibility(self) -> AccessibilityReport: ...
    def publication_page(self) -> PublicationPage: ...
    def publication_report(
        self, spec: PublicationSpec, *, cancel: CancelToken | None = None,
    ) -> PublicationReport: ...
    def draw_to(self, device: PublicationDevice, *, cancel: CancelToken | None = None) -> Output: ...
    @overload
    def simulate_cvd(
        self, mode: _CvdModel, *, severity: float = 1.0, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer: ...
    @overload
    def simulate_cvd(
        self, mode: _CvdMode | CvdSpec, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer: ...

    def pixels(
        self, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer: ...

    def pixels_into(
        self, dst: object, *, width: int | None = None, height: int | None = None,
        stride: int | None = None, dpi: float | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None: ...

    def drawn_element(self, reference: ElementRef, *, panel: PanelPath | None = None) -> DrawnElement: ...
    def select_drawn(self, selector: DrawnSelector) -> DrawnElement: ...
    def compose(
        self, asset: _ComposeItems, *,
        slot: _ComposeSlot | None = None, box: _ComposeBox | None = None,
        at: _ComposePoint | None = None, fit: ObjectFit | None = None,
        position: PositionInput | None = None, anchor: _AnchorInput | None = None,
        width: float | None = None, height: float | None = None,
        boundary: BoundaryRef | None = None, projection_from: _ComposeProjectionFrom | None = None,
        x_axis: Literal["x", "y"] | AxisRef | None = None,
        y_axis: Literal["x", "y"] | AxisRef | None = None,
        image_rendering: ImageRendering | None = None,
        expand_canvas: bool = False, cancel: CancelToken | None = None,
    ) -> Composite: ...
    @property
    def width(self) -> float: ...
    @property
    def height(self) -> float: ...
    @property
    def physical_size(self) -> PhysicalSize | None: ...
    def copy(self) -> Output: ...
    def text_metrics(
        self, target: TextTarget | ElementRef, *, panel: PanelPath | None = None,
    ) -> TextMetrics: ...
    def text_outline(
        self, target: TextTarget | ElementRef, *, panel: PanelPath | None = None,
        space: Literal["page", "local"] = "page", cancel: CancelToken | None = None,
    ) -> Path2D: ...
    def layout_report(self) -> LayoutReport: ...
    def image_font_substitutions(self) -> list[ImageFontSubstitution]: ...
    def png(
        self,
        path: _Path,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def png_preview(
        self, path: _Path, *, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...

@final
class _PlotOwner:
    def get_recipe(self, *, scope: Literal["full", "style"] = "full", cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, scope: Literal["full", "style"] = "full", cancel: CancelToken | None = None) -> Recipe: ...
    def apply_style(self, source: Recipe | _Path, *, cancel: CancelToken | None = None) -> None: ...
    def elements(self, *, slot: LayerSlot | int | None = None, panel: PanelPath | None = None, parent: ElementRef | None = None, name: str | None = None, role: ElementRole | None = None, axis: AxisRef | None = None, side: ElementSide | None = None) -> tuple[ElementRef, ...]: ...
    def element_ref(self, target: LayerSlot | int | str | None = None, /, *, panel: PanelPath | None = None, parent: ElementRef | None = None, name: str | None = None, role: ElementRole | None = None, axis: AxisRef | None = None, side: ElementSide | None = None) -> ElementRef: ...
    def element_info(self, reference: ElementRef, /) -> ElementInfo: ...
    def element_properties(self, reference: ElementRef, /) -> ElementProperties: ...
    def read_element(self, reference: ElementRef, /) -> Layer | Element: ...
    def edit_elements_dict(self, targets: ElementRef | Iterable[ElementRef], edits: Mapping[str, object], /) -> None: ...
    def replace_element(self, reference: ElementRef, replacement: Layer | Element | DrawnElement, /) -> None: ...
    def move_elements(self, targets: ElementRef | Iterable[ElementRef], /, *, before: ElementRef | LayerSlot | int | None = None, after: ElementRef | LayerSlot | int | None = None, to: LayerMoveTarget | None = None) -> None: ...
    def remove_elements(self, targets: ElementRef | Iterable[ElementRef], /) -> None: ...
    def render_for_picking(self, *, cancel: CancelToken | None = None) -> PickFrame: ...
    def data_roles(self, *, target: ElementRef | None = None, panel: PanelPath | None = None, role: DataRole | None = None) -> tuple[DataRoleInfo, ...]: ...
    def data(self, role: DataSelector, /) -> DataValue: ...
    def __new__(cls, _unavailable: NoReturn, /) -> _PlotOwner: ...
    @staticmethod
    def drawing(*, axes: Sequence[Literal["x", "y"] | AxisRef] | None = None) -> _PlotOwner: ...
    @staticmethod
    def table(*, rows: object) -> _PlotOwner: ...
    @staticmethod
    def table_columns(data: object, columns: object = None) -> _PlotOwner: ...
    @staticmethod
    def table_empty(rows: SupportsIndex, columns: SupportsIndex) -> _PlotOwner: ...
    def table_shape(self) -> tuple[int, int]: ...
    def table_field(self, slot: SupportsIndex) -> TableField | None: ...
    def column_key(self, slot: SupportsIndex) -> _RawKey: ...
    def row_slot(self, row_id: SupportsIndex) -> int: ...
    def get_source_rows(self) -> tuple[int, ...] | None: ...
    def cell_by_key(self, row_id: SupportsIndex, column_key: _RawKey) -> Cell: ...
    def cell(self, row: SupportsIndex, column: SupportsIndex) -> Cell: ...
    def set_cell(
        self, row: SupportsIndex, column: SupportsIndex,
        cell: _CellInput | Cell,
    ) -> None: ...
    def set_cell_value(
        self, row: SupportsIndex, column: SupportsIndex,
        value: _CellInput,
    ) -> None: ...
    def column_headers(
        self, values: Sequence[_CellInput | Cell],
    ) -> None: ...
    def row_headers(
        self, values: Sequence[_CellInput | Cell],
    ) -> None: ...
    def set_column_header(
        self, column: SupportsIndex, cell: _CellInput | Cell,
    ) -> None: ...
    def set_row_header(
        self, row: SupportsIndex, cell: _CellInput | Cell,
    ) -> None: ...
    def column_header(self, column: SupportsIndex) -> Cell: ...
    def row_header(self, row: SupportsIndex) -> Cell: ...
    def column_track(self, column: SupportsIndex, size: TrackSize) -> None: ...
    def get_column_track(self, column: SupportsIndex) -> TrackSize | None: ...
    def row_track(self, row: SupportsIndex, size: TrackSize) -> None: ...
    def get_row_track(self, row: SupportsIndex) -> TrackSize | None: ...
    def table_style(self, style: CellStyle) -> None: ...
    def get_table_style(self) -> CellStyle | None: ...
    def row_style(self, row: SupportsIndex, style: CellStyle) -> None: ...
    def get_row_style(self, row: SupportsIndex) -> CellStyle | None: ...
    def column_style(self, column: SupportsIndex, style: CellStyle) -> None: ...
    def get_column_style(self, column: SupportsIndex) -> CellStyle | None: ...
    def align_columns(
        self, path: PanelPath | str | tuple[int, int],
        axis: AxisRef | Literal["x"],
        positions: Sequence[_AxisValueInput | Quantity],
    ) -> None: ...
    def get_column_alignment(
        self,
    ) -> tuple[PanelPath, AxisRef, tuple[_AxisValueInput, ...]] | None: ...
    def column_position_reference(self, unit: Unit | str) -> None: ...
    def get_column_position_references(self) -> tuple[Unit, ...] | None: ...
    def column_position_unit(self, unit: Unit | str) -> None: ...
    def get_column_position_unit(self) -> str | None: ...
    def set_drawing_axes(self, axes: Sequence[Literal["x", "y"] | AxisRef]) -> None: ...
    def get_drawing_axes(self) -> list[AxisRef]: ...
    def as_drawing(self) -> _PlotOwner: ...
    def add_content(
        self,
        prepare: Callable[[], Layer | Element | Path2D | Polygon | MultiPolygon | Geometry2D | DrawnElement],
        *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: object | None = None,
        split_row: object | None = None,
        split_column: object | None = None,
        source_view: _FacetAddress | PanelPath | None = None,
        x_axis: Literal["x", "top", "bottom"] | AxisRef | None = None,
        y_axis: Literal["y", "left", "right"] | AxisRef | None = None,
        order: Literal["above", "below"] | None = None,
        before: ElementRef | LayerSlot | int | None = None,
        after: ElementRef | LayerSlot | int | None = None,
        domain: Literal["include", "ignore", "x_only", "y_only"] | None = None,
        key: Literal[False] | str | Text | None = ...,
        clip: Literal["panel", "visible"] | DataClip | None = None,
        name: str | None = None,
    ) -> None: ...
    def series_key(self, key: str | Text | Literal[False] | None) -> None: ...
    def get_series_key(self) -> Text | Literal[False] | None: ...
    def overlay_plot(
        self,
        other: _PlotOwner,
        *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: object | None = None,
        split_row: object | None = None,
        split_column: object | None = None,
        source_view: _FacetAddress | PanelPath | None = None,
        x_axis: Literal["x", "top", "bottom"] | AxisRef | None = None,
        y_axis: Literal["y", "left", "right"] | AxisRef | None = None,
        order: Literal["above", "below"] | None = None,
        before: ElementRef | LayerSlot | int | None = None,
        after: ElementRef | LayerSlot | int | None = None,
        domain: Literal["include", "ignore", "x_only", "y_only"] | None = None,
        key: Literal[False] | str | Text | None = ...,
        clip: Literal["panel", "visible"] | DataClip | None = None,
        name: str | None = None,
    ) -> None: ...
    def axis_in(
        self,
        axis: Literal["x", "y", "top", "bottom", "left", "right"] | AxisRef,
        *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        window: tuple[object, object] | Literal["auto"] | None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | TimeTicks | Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        ticks: Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        minor: MinorTicks | None = None,
        minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None,
        clear_format: bool = False,
        minor_format: _NumericFormatInput | None = None,
        clear_minor_format: bool = False,
        title: str | Text | None = None,
        visible: bool | None = None,
        unit: Unit | str | None = None,
        target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
        clear_units: tuple[bool, bool] = ...,
        result_unit: Unit | str | None = None,
        clear_result_unit: bool = False,
    ) -> None: ...
    def set_point_shape(self, shape: PointShape | _PointShape | None) -> None: ...
    def set_point_outline_stroke(self, stroke: _StrokeInput | Literal[False] | None) -> None: ...
    def set_primary_path_effects(self, effects: Sequence[PathEffect]) -> None: ...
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
        prepare_points: Callable[[], tuple[list[float], list[float]]] | None = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def histogram(
        data: object = None, *,
        geometry: HistogramGeometry | None = None,
        samples: object, bin_lower: object, bin_upper: object, bin_height: object, bin_stat: object,
        kde_x: object, kde_y: object, rug_x: object,
        rug_baseline: object, rug_top: object,
        kde_data: object, rug_data: object,
        value_dimension: str | None, height_dimension: str | None,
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
        data: object = None, *, x: object, y: object, group: object = None, hue: object = None,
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
        left_label: str, left_color: _ColorInput, right_label: str, right_color: _ColorInput,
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
        lower: object, upper: object, interval: object, error_bar: object, statistic: object,
        series: object = None, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def horizontal_bar(
        data: object = None, *, category: object, samples: object, estimate: object,
        lower: object, upper: object, interval: object, error_bar: object, statistic: object,
        series: object = None, unset: object,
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
        data: object = None, *, geometry: RaincloudGeometry | None = None, category: object, value: object,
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
        numeric_only: bool = False, x_vars: object, y_vars: object, corner: bool = False, unset: object,
    ) -> _PlotOwner: ...
    @staticmethod
    def beeswarm(
        data: object = None, *, category: object, value: object, color: object = None,
    ) -> _PlotOwner: ...
    @staticmethod
    def waterfall(
        data: object = None, *, category: object, delta: object, base: float,
    ) -> _PlotOwner: ...
    def copy(self) -> _PlotOwner: ...
    def inset(
        self,
        child: _PlotOwner,
        *,
        rect: LayoutRect | tuple[float, float, float, float],
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        connectors: bool = False,
        source_window: AxisWindow2D | None = None,
    ) -> None: ...
    def source_rows(self, values: object) -> None: ...
    def source_rows_cells(self, values: object) -> None: ...
    def column_labels(self, labels: list[str] | tuple[str, ...]) -> None: ...
    def labels(self, labels: Labels) -> None: ...
    def get_title(self) -> Text | None: ...
    def title(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_subtitle(self) -> Text | None: ...
    def subtitle(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_alt_text(self) -> Text | None: ...
    def alt_text(self, text: _Text) -> None: ...
    def get_caption(self) -> Text | None: ...
    def caption(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_x_label(self) -> Text | None: ...
    def x_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_y_label(self) -> Text | None: ...
    def y_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_color_label(self) -> Text | None: ...
    def color_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_hue_label(self) -> Text | None: ...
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
    def theme(self, theme: Theme | None) -> None: ...
    def default_theme(self, theme: Theme | None) -> None: ...
    def get_theme(self) -> Theme | None: ...
    def get_default_theme(self) -> Theme | None: ...
    def width(self, width: int) -> None: ...
    def height(self, height: int) -> None: ...
    def get_size(self) -> _SizeRequest | None: ...
    def clear_size(self) -> None: ...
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
    def matrix_draws(self, requests: tuple[tuple[str | tuple[RawKey, RawKey], _DrawRequest | str], ...]) -> None: ...
    def clear_pair_mark(self, x: RawKey, y: RawKey) -> None: ...
    def marginal_draws(self, requests: tuple[tuple[str, _DrawRequest], ...]) -> None: ...
    def get_panel(self, path: PanelPath) -> _Plot: ...
    def map_facets(self, request: _DrawRequest) -> _FacetedOwner: ...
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
    def facet_empty(self, mode: Literal["drop", "keep"]) -> None: ...
    def get_facet_empty(self) -> Literal["drop", "keep"]: ...
    def facet_scales(self, scales: Literal["fixed", "free_x", "free_y", "free"]) -> None: ...
    def facet_space(
        self, space: Literal["equal", "by_x_span", "by_y_span", "by_both"],
    ) -> None: ...
    def get_facet_space(self) -> Literal["equal", "by_x_span", "by_y_span", "by_both"]: ...
    def facet_shrink(self, shrink: bool) -> None: ...
    def get_facet_shrink(self) -> bool | None: ...
    def facet_axes(
        self, mode: Literal["all", "outer"],
        labels: Literal["all", "outer"] | None = None,
    ) -> None: ...
    def select_panels(
        self, *, row: _FacetLevel | None = None,
        column: _FacetLevel | None = None, margins: bool = True,
    ) -> PanelSelection: ...
    def facet_order(
        self, *, rows: Iterable[_FacetLevel] | None = None,
        columns: Iterable[_FacetLevel] | None = None,
    ) -> None: ...
    def theme_in(
        self, theme: Theme | None, *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def get_theme_in(self, path: PanelPath) -> Theme | None: ...
    def matrix_unit(self, variable: RawKey, unit: Unit | str | None) -> None: ...
    def get_matrix_unit(self, variable: RawKey) -> Unit | None: ...
    def matrix_target_unit(self, variable: RawKey, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = ...) -> None: ...
    def get_matrix_target_unit(self, variable: RawKey) -> UnitTarget | None: ...
    def get_matrix_equivalency(self, variable: RawKey) -> Equivalency | None: ...
    def x_unit(self, unit: Unit | str | None) -> None: ...
    def get_x_unit(self) -> Unit | None: ...
    def get_x_unit_declaration(self) -> str | None: ...
    def x_target_unit(self, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = ...) -> None: ...
    def get_x_equivalency(self) -> Equivalency | None: ...
    def get_x_target_unit(self) -> UnitTarget | None: ...
    def get_x_physical_limits(self) -> tuple[tuple[float, Unit | None], tuple[float, Unit | None]] | None: ...
    def y_unit(self, unit: Unit | str | None) -> None: ...
    def get_y_unit(self) -> Unit | None: ...
    def get_y_unit_declaration(self) -> str | None: ...
    def y_target_unit(self, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = ...) -> None: ...
    def get_y_equivalency(self) -> Equivalency | None: ...
    def get_y_target_unit(self) -> UnitTarget | None: ...
    def get_y_physical_limits(self) -> tuple[tuple[float, Unit | None], tuple[float, Unit | None]] | None: ...
    def x_limits(self, minimum: _AxisValueInput | Quantity, maximum: _AxisValueInput | Quantity) -> None: ...
    def y_limits(self, minimum: _AxisValueInput | Quantity, maximum: _AxisValueInput | Quantity) -> None: ...
    @overload
    def x_ticks(self, ticks: _ExactTicks) -> None: ...
    @overload
    def x_ticks(self, ticks: list[_Tick]) -> None: ...
    @overload
    def y_ticks(self, ticks: _ExactTicks) -> None: ...
    @overload
    def y_ticks(self, ticks: list[_Tick]) -> None: ...
    def numeric_format(
        self, format: _NumericFormatInput | None, *, target: NumericTarget,
        variable: _RawKey | None = None, owner: AxisRef | ScaleRef | str | _RawKey | None = None,
    ) -> None: ...
    def get_numeric_format(
        self, *, target: NumericTarget,
        variable: _RawKey | None = None, owner: AxisRef | ScaleRef | str | _RawKey | None = None,
    ) -> NumericFormat | None: ...
    def x_tick_format(self, format: _NumericFormatInput | None) -> None: ...
    def y_tick_format(self, format: _NumericFormatInput | None) -> None: ...
    def color_label_format(self, format: _NumericFormatInput | None) -> None: ...
    def estimate_labels(self, visible: bool) -> None: ...
    def estimate_label_format(self, format: _NumericFormatInput | None) -> None: ...
    def cell_value_format(self, format: _NumericFormatInput | None) -> None: ...
    def total_format(self, format: _NumericFormatInput | None) -> None: ...
    def point_alpha_label_format(self, format: _NumericFormatInput | None) -> None: ...
    def line_alpha_label_format(self, format: _NumericFormatInput | None) -> None: ...
    def fill_alpha_label_format(self, format: _NumericFormatInput | None) -> None: ...
    def get_x_tick_generation(self) -> TickGeneration | TimeTicks: ...
    def x_tick_generation(self, generation: TickGeneration | TimeTicks) -> None: ...
    def get_y_tick_generation(self) -> TickGeneration | TimeTicks: ...
    def y_tick_generation(self, generation: TickGeneration | TimeTicks) -> None: ...
    def x_minor_tick_format(self, format: _NumericFormatInput | None) -> None: ...
    def y_minor_tick_format(self, format: _NumericFormatInput | None) -> None: ...
    def x_scale(self, scale: Literal["linear", "log10", "logit"] | AxisScale) -> None: ...
    def y_scale(self, scale: Literal["linear", "log10", "logit"] | AxisScale) -> None: ...
    def x_reversed(self, reversed: bool) -> None: ...
    def y_reversed(self, reversed: bool) -> None: ...
    def x_breaks(self, breaks: Sequence[AxisInterval]) -> None: ...
    def y_breaks(self, breaks: Sequence[AxisInterval]) -> None: ...
    def x_minor_ticks(self, minor: MinorTicks) -> None: ...
    def y_minor_ticks(self, minor: MinorTicks) -> None: ...
    def aspect(self, aspect: Literal["auto", "equal"] | float) -> None: ...
    def secondary_axis(self, axis: SecondaryAxis) -> None: ...
    def get_secondary_axis(
        self,
        axis: Literal["x", "y"] | AxisRef,
        panel: PanelPath | None = None,
    ) -> SecondaryAxis: ...
    def coordinates(self, coords: Coordinates) -> None: ...
    def get_coordinates(self) -> Coordinates: ...
    def component(
        self,
        item: (
            Placement | GridLines | Axis | Ticks | Element | Path2D | Polygon | MultiPolygon
            | Geometry2D | ImageAsset | Output | Composite | DrawnElement
            | Text | TextPanel | Table | Cell | Legend | LegendGroup | LegendEntry | LegendSymbol
            | PlotComponent | str | PathLike[str]
        ),
        *,
        side: AxisSide | None = None,
        gap: float | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def component_placement(
        self,
        prepare: Callable[[], Placement],
        *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def add_connector(self, link: Element, *, name: str | None = None) -> None: ...
    def get_components(self) -> tuple[PlotComponent, ...]: ...
    def get_grid_lines(self) -> tuple[GridLines, ...]: ...
    def coordinate_grid(
        self, coordinates: Coordinates, name: str | None,
        frame: Literal["panel", "domain"] | None, u_count: int, v_count: int,
        color: _ColorInput | None, width: float | None, visible: bool,
    ) -> None: ...
    def floating_axis(
        self,
        fixed: Literal["x", "y"],
        at: float,
        name: str | None = None,
        grid: str | None = None,
        extent: tuple[float, float] | None = None,
        label: str | Text | None = None,
        format: _NumericFormatInput | None = None,
        visible: bool = True,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        ticks: Sequence[tuple[float, str]] | None = None,
        generation: TickGeneration | None = None,
        minor_ticks: MinorTicks | None = None,
        tick_side: Literal["positive", "negative"] | None = None,
        label_side: Literal["positive", "negative"] | None = None,
    ) -> None: ...
    def unproject_coordinates(self, x: float, y: float) -> Inverse2D: ...
    def scale_group(self, members: list[ScaleRef], mode: Literal["full", "domain"]) -> None: ...
    def scale_target_unit(self, reference: ScaleRef, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = ...) -> None: ...
    def get_scale_unit(self, reference: ScaleRef) -> Unit | None: ...
    def get_scale_target_unit(self, reference: ScaleRef) -> UnitTarget | None: ...
    def get_effective_scale_unit(self, reference: ScaleRef) -> Unit | None: ...
    def get_scale_equivalency(self, reference: ScaleRef) -> Equivalency | None: ...
    def get_scale_physical_domain(self, reference: ScaleRef) -> tuple[tuple[float, float], Unit | None] | None: ...
    def get_scale(self, reference: ScaleRef) -> tuple[float, float] | None: ...
    def scale_groups(self) -> list[tuple[Literal["full", "domain"], list[ScaleRef]]]: ...
    def clear_scale_group(self, index: int | None = None) -> None: ...
    def point_size(self, values: _NumericColumnInput, scale: SizeScale | None, name: str) -> None: ...
    def point_size_legend(self, visible: bool) -> None: ...
    def get_point_size_label(self) -> Text | None: ...
    def point_size_label(self, label: _Text) -> None: ...
    def point_color(
        self,
        *,
        fixed: _ColorInput | None = None,
        numeric: _NumericColumnInput | None = None,
        categories: _CategoryInput | None = None,
        colors: list[_ColorInput] | None = None,
        components: Sequence[_NumericColumnInput] | None = None,
        scale: ComponentColorScale | None = None,
        unit: Unit | str | None = None,
        units: list[Unit | str | None] | None = None,
        name: str = "",
    ) -> None: ...
    def line_width(self, values: _NumericColumnInput, scale: WidthScale | None, name: str) -> None: ...
    def line_width_legend(self, visible: bool) -> None: ...
    def get_line_width_label(self) -> Text | None: ...
    def line_width_label(self, label: _Text) -> None: ...
    def title_alignment(self, alignment: _Alignment) -> None: ...
    def subtitle_alignment(self, alignment: _Alignment) -> None: ...
    def x_tick_text_layout(self, layout: TextLayout) -> None: ...
    def y_tick_text_layout(self, layout: TextLayout) -> None: ...
    def facet_row_text_layout(self, layout: TextLayout) -> None: ...
    def facet_column_text_layout(self, layout: TextLayout) -> None: ...
    def estimate_detail_text_layout(self, layout: TextLayout) -> None: ...
    def significance_text_layout(self, layout: TextLayout) -> None: ...
    def corner(self, enabled: bool) -> None: ...
    def matrix_row_text_layout(self, layout: TextLayout) -> None: ...
    def matrix_column_text_layout(self, layout: TextLayout) -> None: ...
    def value_text_layout(self, layout: TextLayout) -> None: ...
    def null_row_text_layout(self, layout: TextLayout) -> None: ...
    def total_text_layout(self, layout: TextLayout) -> None: ...
    def guide_text_layout(self, role: Literal["title", "entry", "number"], layout: TextLayout) -> None: ...
    def legend(self, policy: str, position: object, unset: object) -> None: ...
    def legend_composition(self, composition: Literal["combined", "separate"]) -> None: ...
    def legend_content(self, prepend: object, append: object, edit: object, replace: object, unset: object) -> None: ...
    def get_legend_content(self) -> LegendContent: ...
    def category_order(self, order: object) -> None: ...
    def x_category_order(self, order: object) -> None: ...
    def y_category_order(self, order: object) -> None: ...
    def x_category_labels(
        self, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none",
    ) -> None: ...
    def y_category_labels(
        self, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none",
    ) -> None: ...
    def categorical_color_scale(self, scale: CategoricalColorScale | QualitativePalette | CategoricalColorMap) -> None: ...
    def continuous_color_scale(self, scale: ContinuousColorScale | SequentialGradient) -> None: ...
    def significance_mark_style(self, style: SignificanceMarkStyle) -> None: ...
    def significance_layout(self, layout: SignificanceLayout | None) -> None: ...
    def styles(self, entries: Sequence[InteractionStyle]) -> None: ...
    def raw_overlay(self, overlay: Literal["hidden", "points", "jittered"]) -> None: ...
    def spacing(self, spacing: Literal["comfort", "compact"]) -> None: ...
    def statistic(self, statistic: object) -> None: ...
    def get_statistic(self) -> str | tuple[str, float] | None: ...
    def show_markers(self, visible: bool) -> None: ...
    def connectors(self, visible: bool) -> None: ...
    def color_by_sign(self) -> None: ...
    def zero_line(self) -> None: ...
    def hide_point_outline(self) -> None: ...
    def bins(self, count: object, width: object, unset: object) -> None: ...
    def stat(self, stat: Literal["count", "probability", "density"]) -> None: ...
    def kernel(self, kernel: Literal["gaussian", "epanechnikov", "triangular", "uniform"]) -> None: ...
    def bandwidth(self, bandwidth: Literal["scott", "silverman"] | float | Bandwidth) -> None: ...
    def adjust(self, adjust: float) -> None: ...
    def get_kernel(self) -> Kernel: ...
    def get_bandwidth(self) -> Bandwidth: ...
    def get_adjust(self) -> float: ...
    def composite(self, composite: Literal["histogram_only", "kde_and_rug"]) -> None: ...
    def composite_precomputed_kde(self, x: object, y: object) -> None: ...
    def composite_precomputed_kde_from_data(self, data: object, x: object, y: object) -> None: ...
    def qq_reference_line(self, line: Literal["quartiles", "identity", "hidden"]) -> None: ...
    def coefficient_reference_line(self, value: float) -> None: ...
    def regression_band(self, band: Literal["pointwise_mean_95", "hidden"]) -> None: ...
    def line_band(self, lower: object, upper: object) -> None: ...
    def style(self, style: Literal["neutral", "hue"]) -> None: ...
    def get_significance(self) -> tuple[SignificanceAnnotation, ...] | None: ...
    def get_significance_layout(self) -> SignificanceLayout | None: ...
    def get_estimate_status(self) -> EstimateStatusBinding | None: ...
    def with_estimate_status(self, binding: EstimateStatusBinding) -> None: ...
    def estimate_status(self, values: object) -> None: ...
    def estimate_status_boolean(self, values: object) -> None: ...
    def estimate_status_categorical(self, values: object, mapping: object) -> None: ...
    def layout(self, layout: str, diagonal: object, unset: object) -> None: ...
    def annotations(self, visible: bool) -> None: ...
    def highlight_cells(self, values: object) -> None: ...
    def x_labels(self, labels: list[str] | tuple[str, ...]) -> None: ...
    def y_labels(self, labels: object) -> None: ...
    def heatmap_null_row_annotation(
        self, row_label: str | HeatmapNullRowAnnotation, text: _Text, style: object, layout: object, unset: object,
    ) -> None: ...
    def total_labels(self, base: _Text | WaterfallLabels, terminal: _Text, unset: object) -> None: ...
    def scale_bar(
        self, length: float | Quantity, *, unit: Unit | str | None = ...,
        anchor: Literal["bottom_left", "bottom_right", "top_left", "top_right"] = ...,
        axis: Literal["x"] = ..., facet: object | None = ..., target: object | None = ...,
    ) -> None: ...
    def guide_horizontal(
        self, y: float | Quantity, color: _ColorInput | None, width: float | None, pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_vertical(
        self, x: float | Quantity, color: _ColorInput | None, width: float | None, pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_segment(
        self, x_start: float | Quantity, y_start: float | Quantity, x_end: float | Quantity, y_end: float | Quantity,
        color: _ColorInput | None, width: float | None, pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_line(
        self,
        anchor: tuple[float | Quantity, float | Quantity],
        second: tuple[float | Quantity, float | Quantity] | None,
        slope: float | None,
        direction: tuple[float | Quantity, float | Quantity] | None,
        space: Literal["data", "projected"] | None,
        color: _ColorInput | None,
        width: float | None,
        pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_x_band(
        self,
        lower: float | Quantity,
        upper: float | Quantity,
        fill: _ColorInput | None,
        color: _ColorInput | None,
        width: float | None,
        pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_y_band(
        self,
        lower: float | Quantity,
        upper: float | Quantity,
        fill: _ColorInput | None,
        color: _ColorInput | None,
        width: float | None,
        pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def text_annotation(
        self, position: TextPosition | PlotTextAnnotation, text: _Text, style: object, layout: object, unset: object,
        facet: object, target: object,
    ) -> None: ...
    def labels_at(
        self, values: object, layout: TextLayout | None, color: _ColorInput | None,
        alpha: float | None, syntax: TextSyntax | None, repel: LabelRepel | None,
    ) -> None: ...
    def line_point_layer(
        self, data: object, x: object, y: object, labels: object, color: object,
        radius: object, alpha: object, legend_label: object, legend_label_style: object,
        legend_label_layout: object, label_text_layout: object, unset: object,
        labels_at: object, label_layout: object, label_color: object, label_alpha: object, label_syntax: object,
        label_repel: LabelRepel | None, facet: object, target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None, split: object, split_row: object, split_column: object,
    ) -> None: ...
    def bar_point_layer(
        self, data: object, category: object, value: object, color: object,
        radius: object, series: object, facet: object, target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None, split: object,
        split_row: object, split_column: object,
    ) -> None: ...
    def significance_attached(
        self, data: object, target: object, target_value: object, target_series: object,
        marks: object, mapping: object, mark: object, facet: object, split: object,
        split_row: object, split_column: object, unset: object,
    ) -> None: ...
    def significance_pairwise(
        self, data: object, left: object, right: object, left_value: object, right_value: object,
        left_series: object, right_series: object, marks: object, mapping: object,
        mark: object, facet: object, split: object, split_row: object,
        split_column: object, unset: object,
    ) -> None: ...
    def point_alpha(self, input: object) -> None: ...
    def point_alpha_cells(self, input: object) -> None: ...
    def point_alpha_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def point_alpha_cells_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_cells_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def point_alpha_single(self, input: object) -> None: ...
    def point_alpha_single_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_single_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def point_alpha_keyed(self, input: object, keys: object) -> None: ...
    def point_alpha_keyed_map(
        self, input: object, keys: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_keyed_map_categories(
        self, input: object, keys: object, mapper: Callable[[str], float],
    ) -> None: ...
    def point_alpha_keyed_from_data(
        self, data: object, input: object, keys: object,
    ) -> None: ...
    def point_alpha_keyed_map_from_data(
        self, data: object, input: object, keys: object, linear: object,
        log10: object, threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def point_alpha_keyed_map_categories_from_data(
        self, data: object, input: object, keys: object, mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
    ) -> None: ...
    def point_alpha_encoding(self, encoding: _AlphaEncoding) -> None: ...
    def get_point_alpha(self) -> _AlphaEncoding: ...
    def line_alpha(self, input: object) -> None: ...
    def line_alpha_cells(self, input: object) -> None: ...
    def line_alpha_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def line_alpha_cells_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_cells_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def line_alpha_single(self, input: object) -> None: ...
    def line_alpha_single_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_single_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def line_alpha_keyed(self, input: object, keys: object) -> None: ...
    def line_alpha_keyed_map(
        self, input: object, keys: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_keyed_map_categories(
        self, input: object, keys: object, mapper: Callable[[str], float],
    ) -> None: ...
    def line_alpha_keyed_from_data(
        self, data: object, input: object, keys: object,
    ) -> None: ...
    def line_alpha_keyed_map_from_data(
        self, data: object, input: object, keys: object, linear: object,
        log10: object, threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def line_alpha_keyed_map_categories_from_data(
        self, data: object, input: object, keys: object, mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
    ) -> None: ...
    def line_alpha_encoding(self, encoding: _AlphaEncoding) -> None: ...
    def get_line_alpha(self) -> _AlphaEncoding: ...
    def fill_alpha(self, input: object) -> None: ...
    def fill_alpha_cells(self, input: object) -> None: ...
    def fill_alpha_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def fill_alpha_cells_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_cells_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def fill_alpha_single(self, input: object) -> None: ...
    def fill_alpha_single_map(
        self, input: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_single_map_categories(
        self, input: object, mapper: Callable[[str], float],
    ) -> None: ...
    def fill_alpha_keyed(self, input: object, keys: object) -> None: ...
    def fill_alpha_keyed_map(
        self, input: object, keys: object, linear: object, log10: object,
        threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_keyed_map_categories(
        self, input: object, keys: object, mapper: Callable[[str], float],
    ) -> None: ...
    def fill_alpha_keyed_from_data(
        self, data: object, input: object, keys: object,
    ) -> None: ...
    def fill_alpha_keyed_map_from_data(
        self, data: object, input: object, keys: object, linear: object,
        log10: object, threshold: object, continuous: object, unset: object,
    ) -> None: ...
    def fill_alpha_keyed_map_categories_from_data(
        self, data: object, input: object, keys: object, mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
    ) -> None: ...
    def fill_alpha_encoding(self, encoding: _AlphaEncoding) -> None: ...
    def get_fill_alpha(self) -> _AlphaEncoding: ...
    def stat_result(self, *, panel: PanelPath | None = None, group: GroupKey | None = None, cancel: CancelToken | None = None) -> ScientificResult: ...
    def get_histogram_geometry(self) -> HistogramGeometry | None: ...
    def get_raincloud_geometry(self) -> RaincloudGeometry | None: ...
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
        mapper: Callable[[str], float],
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
        mapper: Callable[[str], float],
    ) -> None: ...
    def preflight(self, *, cancel: CancelToken | None = None) -> None: ...
    def layout_report(self, *, cancel: CancelToken | None = None) -> LayoutReport: ...
    def render(self, *, cancel: CancelToken | None = None) -> Output: ...
    def render_with_results(self, *, cancel: CancelToken | None = None) -> RenderWithResults: ...
    def png(
        self,
        path: _Path,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def png_preview(
        self, path: _Path, *, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...

_DrawRequest: TypeAlias = Callable[[], tuple[
    Callable[[PanelData], _Plot] | _PanelRecipe | _Plot | _composite._Bind,
    tuple[tuple[str, str, object], ...],
    Literal["function", "constructor", "plot"] | _composite._Mode,
]]

@final
class _FacetedOwner:
    @staticmethod
    def facet_map(data: object, rows: tuple[object, ...], columns: tuple[object, ...], request: _DrawRequest) -> _FacetedOwner: ...
    def source_rows(self, value: object) -> None: ...
    def facet_shrink(self, shrink: bool) -> None: ...
    def get_facet_shrink(self) -> bool | None: ...
    def facet_margins(self, over: Iterable[RawKey], mode: str, request: _DrawRequest | None = None) -> None: ...
    def map_facets(self, request: _DrawRequest, mode: str, *, facet: _FacetAddress | None = None, target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None) -> None: ...
    @staticmethod
    def facet_series(panels: Iterable[tuple[_FacetAddress, _Plot]], layout: FacetLayout) -> _FacetedOwner: ...
    def copy(self) -> _FacetedOwner: ...
    def elements(self, *, slot: LayerSlot | int | None = None, panel: PanelPath | None = None, parent: ElementRef | None = None, name: str | None = None, role: ElementRole | None = None, axis: AxisRef | None = None, side: ElementSide | None = None) -> tuple[ElementRef, ...]: ...
    def element_ref(self, target: LayerSlot | int | str | None = None, /, *, panel: PanelPath | None = None, parent: ElementRef | None = None, name: str | None = None, role: ElementRole | None = None, axis: AxisRef | None = None, side: ElementSide | None = None) -> ElementRef: ...
    def element_info(self, reference: ElementRef, /) -> ElementInfo: ...
    def element_properties(self, reference: ElementRef, /) -> ElementProperties: ...
    def read_element(self, reference: ElementRef, /) -> Layer | Element: ...
    def edit_elements_dict(self, targets: ElementRef | Iterable[ElementRef], edits: Mapping[str, object], /) -> None: ...
    def replace_element(self, reference: ElementRef, replacement: Layer | Element | DrawnElement, /) -> None: ...
    def move_elements(self, targets: ElementRef | Iterable[ElementRef], /, *, before: ElementRef | LayerSlot | int | None = None, after: ElementRef | LayerSlot | int | None = None, to: LayerMoveTarget | None = None) -> None: ...
    def remove_elements(self, targets: ElementRef | Iterable[ElementRef], /) -> None: ...
    def data_roles(self, *, target: ElementRef | None = None, panel: PanelPath | None = None, role: DataRole | None = None) -> tuple[DataRoleInfo, ...]: ...
    def data(self, role: DataSelector, /) -> DataValue: ...
    def width(self, width: int) -> None: ...
    def height(self, height: int) -> None: ...
    def get_size(self) -> _SizeRequest | None: ...
    def clear_size(self) -> None: ...
    def max_width(self, maximum: int) -> None: ...
    def size(self, width: int, height: int) -> None: ...
    def size_with_unit(self, width: float, height: float, unit: Literal["in", "cm", "mm", "pt"]) -> None: ...
    def theme(self, theme: Theme | None) -> None: ...
    def default_theme(self, theme: Theme | None) -> None: ...
    def legend_policy(self, policy: Literal["per_plot", "shared", "hidden"]) -> None: ...
    def legend_composition(self, composition: Literal["combined", "separate"]) -> None: ...
    def get_theme(self) -> Theme | None: ...
    def get_default_theme(self) -> Theme | None: ...
    def theme_in(
        self, theme: Theme | None, *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def scale_bar(
        self, length: float | Quantity, *, unit: Unit | str | None = ...,
        anchor: Literal["bottom_left", "bottom_right", "top_left", "top_right"] = ...,
        axis: Literal["x"] = ..., facet: object | None = ..., target: object | None = ...,
    ) -> None: ...
    def guide_horizontal(
        self, y: float | Quantity, color: _ColorInput | None, width: float | None, pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_vertical(
        self, x: float | Quantity, color: _ColorInput | None, width: float | None, pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_segment(
        self, x_start: float | Quantity, y_start: float | Quantity, x_end: float | Quantity, y_end: float | Quantity,
        color: _ColorInput | None, width: float | None, pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_line(
        self,
        anchor: tuple[float | Quantity, float | Quantity],
        second: tuple[float | Quantity, float | Quantity] | None,
        slope: float | None,
        direction: tuple[float | Quantity, float | Quantity] | None,
        space: Literal["data", "projected"] | None,
        color: _ColorInput | None,
        width: float | None,
        pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_x_band(
        self,
        lower: float | Quantity,
        upper: float | Quantity,
        fill: _ColorInput | None,
        color: _ColorInput | None,
        width: float | None,
        pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def guide_y_band(
        self,
        lower: float | Quantity,
        upper: float | Quantity,
        fill: _ColorInput | None,
        color: _ColorInput | None,
        width: float | None,
        pattern: _LinePattern | None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> None: ...
    def text_annotation(
        self, position: TextPosition | PlotTextAnnotation, text: _Text, style: object, layout: object,
        unset: object, facet: object, target: object,
    ) -> None: ...
    def select_panels(
        self, *, row: _FacetLevel | None = None,
        column: _FacetLevel | None = None, margins: bool = True,
    ) -> PanelSelection: ...
    def facet_empty(self, mode: Literal["drop", "keep"]) -> None: ...
    def get_facet_empty(self) -> Literal["drop", "keep"]: ...
    def facet_space(
        self, space: Literal["equal", "by_x_span", "by_y_span", "by_both"],
    ) -> None: ...
    def get_facet_space(self) -> Literal["equal", "by_x_span", "by_y_span", "by_both"]: ...
    def facet_axes(
        self, mode: Literal["all", "outer"],
        labels: Literal["all", "outer"] | None = None,
    ) -> None: ...
    def axis_in(
        self,
        axis: Literal["x", "y", "top", "bottom", "left", "right"] | AxisRef,
        *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        window: tuple[object, object] | Literal["auto"] | None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | TimeTicks | Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        ticks: Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        minor: MinorTicks | None = None,
        minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None,
        clear_format: bool = False,
        minor_format: _NumericFormatInput | None = None,
        clear_minor_format: bool = False,
        title: str | Text | None = None,
        visible: bool | None = None,
        unit: Unit | str | None = None,
        target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
        clear_units: tuple[bool, bool] = ...,
        result_unit: Unit | str | None = None,
        clear_result_unit: bool = False,
    ) -> None: ...
    def facet_scales(self, scales: Literal["fixed", "free_x", "free_y", "free"]) -> None: ...
    def facet_order(
        self, *, rows: Iterable[_FacetLevel] | None = None,
        columns: Iterable[_FacetLevel] | None = None,
    ) -> None: ...
    def get_panel(self, path: PanelPath) -> _Plot: ...
    def replace_panel(self, path: PanelPath, plot: _PlotOwner) -> None: ...
    def preflight(self, *, cancel: CancelToken | None = None) -> None: ...
    def layout_report(self, *, cancel: CancelToken | None = None) -> LayoutReport: ...
    def render(self, *, cancel: CancelToken | None = None) -> Output: ...
    def render_for_picking(self, *, cancel: CancelToken | None = None) -> PickFrame: ...
    def render_with_results(self, *, cancel: CancelToken | None = None) -> RenderWithResults: ...
    def get_recipe(
        self, *, scope: Literal["full", "style"] = "full", cancel: CancelToken | None = None,
    ) -> Recipe: ...
    def recipe(
        self, path: _Path, *, scope: Literal["full", "style"] = "full",
        cancel: CancelToken | None = None,
    ) -> Recipe: ...
    def apply_style(self, source: Recipe | _Path, *, cancel: CancelToken | None = None) -> None: ...
    def png(
        self, path: _Path, *,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def png_preview(
        self, path: _Path, *, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...

@final
class _CanvasOwner:
    def elements(self, *, slot: LayerSlot | int | None = None, panel: PanelPath | None = None, parent: ElementRef | None = None, name: str | None = None, role: ElementRole | None = None, axis: AxisRef | None = None, side: ElementSide | None = None) -> tuple[ElementRef, ...]: ...
    def element_ref(self, target: LayerSlot | int | str | None = None, /, *, panel: PanelPath | None = None, parent: ElementRef | None = None, name: str | None = None, role: ElementRole | None = None, axis: AxisRef | None = None, side: ElementSide | None = None) -> ElementRef: ...
    def element_info(self, reference: ElementRef, /) -> ElementInfo: ...
    def element_properties(self, reference: ElementRef, /) -> ElementProperties: ...
    def read_element(self, reference: ElementRef, /) -> Layer | Element: ...
    def edit_elements_dict(self, targets: ElementRef | Iterable[ElementRef], edits: Mapping[str, object], /) -> None: ...
    def replace_element(self, reference: ElementRef, replacement: Layer | Element | DrawnElement, /) -> None: ...
    def move_elements(self, targets: ElementRef | Iterable[ElementRef], /, *, before: ElementRef | LayerSlot | int | None = None, after: ElementRef | LayerSlot | int | None = None, to: LayerMoveTarget | None = None) -> None: ...
    def remove_elements(self, targets: ElementRef | Iterable[ElementRef], /) -> None: ...
    def render_for_picking(self, *, cancel: CancelToken | None = None) -> PickFrame: ...
    def data_roles(self, *, target: ElementRef | None = None, panel: PanelPath | None = None, role: DataRole | None = None) -> tuple[DataRoleInfo, ...]: ...
    def data(self, role: DataSelector, /) -> DataValue: ...
    def __new__(cls, _unavailable: NoReturn, /) -> _CanvasOwner: ...
    @staticmethod
    def facet_zoom(
        p: _Plot, *, x_limits: _AxisWindowInput | None = None,
        y_limits: _AxisWindowInput | None = None,
        side: Literal["left", "right", "top", "bottom"],
        zoom_ratio: float, show_region: bool, connectors: bool,
    ) -> _CanvasOwner: ...
    def get_zoom_regions(self) -> tuple[ZoomRegion, ...]: ...
    def set_zoom_region(self, region: ZoomRegion) -> None: ...
    def remove_zoom_region(self, context: _CanvasPanel, zoom: _CanvasPanel) -> None: ...
    def get_panel(self, panel: _CanvasPanel) -> _Plot: ...
    def axis_in(
        self, panel: _CanvasPanel,
        axis: Literal["x", "y", "top", "bottom", "left", "right"] | AxisRef,
        *,
        window: tuple[object, object] | Literal["auto"] | None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | TimeTicks | Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        ticks: Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        minor: MinorTicks | None = None,
        minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None,
        clear_format: bool = False,
        minor_format: _NumericFormatInput | None = None,
        clear_minor_format: bool = False,
        title: str | Text | None = None,
        visible: bool | None = None,
        unit: Unit | str | None = None,
        target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
        clear_units: tuple[bool, bool] = ...,
        result_unit: Unit | str | None = None,
        clear_result_unit: bool = False,
    ) -> None: ...
    @staticmethod
    def grid(rows: int, columns: int) -> _CanvasOwner: ...
    @staticmethod
    def mosaic(rows: Sequence[Sequence[str]], *, empty: str = ".") -> _CanvasOwner: ...
    @staticmethod
    def free() -> _CanvasOwner: ...
    @staticmethod
    def split(
        *, x_cuts: Sequence[PositionComponent | float],
        y_cuts: Sequence[PositionComponent | float],
    ) -> _CanvasOwner: ...
    def get_x_cuts(self) -> tuple[PositionComponent, ...]: ...
    def get_y_cuts(self) -> tuple[PositionComponent, ...]: ...
    def get_recipe(self, *, scope: Literal["full", "style", "layout"] = "full", cancel: CancelToken | None = None) -> Recipe: ...
    def recipe(self, path: _Path, *, scope: Literal["full", "style", "layout"] = "full", cancel: CancelToken | None = None) -> Recipe: ...
    def apply_style(self, source: Recipe | _Path, *, cancel: CancelToken | None = None) -> None: ...
    def copy(self) -> _CanvasOwner: ...
    def labels(self, labels: Labels) -> None: ...
    def panel(
        self,
        target: tuple[int, int, str | None] | str | PanelPath,
        plot: _PlotOwner,
        *,
        row_span: int = 1,
        column_span: int = 1,
        overwrite: bool = False,
    ) -> None: ...
    def panel_canvas(
        self,
        target: tuple[int, int, str | None] | str | PanelPath,
        canvas: _CanvasOwner,
        *,
        row_span: int,
        column_span: int,
        overwrite: bool = False,
    ) -> None: ...
    def panel_faceted(
        self,
        target: tuple[int, int, str | None] | str | PanelPath,
        faceted: _FacetedOwner,
        *,
        row_span: int,
        column_span: int,
        overwrite: bool = False,
    ) -> None: ...
    def panel_text(
        self, target: tuple[int, int, str | None] | str | PanelPath, title: _Text, body: _Text, unset: object, *,
        row_span: int = 1, column_span: int = 1, overwrite: bool = False,
    ) -> None: ...
    def panel_native_content(
        self,
        target: tuple[int, int, str | None] | str | PanelPath,
        content: _NativePanelInput,
        *,
        row_span: int = 1,
        column_span: int = 1,
        overwrite: bool = False,
    ) -> None: ...
    def panel_fixed(
        self, target: tuple[int, int, str | None] | str | PanelPath, source: ImageAsset | Output | Composite | _Path, *,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit, position: PositionInput, image_rendering: ImageRendering,
        row_span: int = 1, column_span: int = 1, overwrite: bool = False,
    ) -> None: ...
    def panel_free(
        self, plot: _PlotOwner, rect: LayoutRect | tuple[float, float, float, float],
        name: str | None = None,
    ) -> None: ...
    def panel_free_canvas(
        self, canvas: _CanvasOwner, rect: LayoutRect | tuple[float, float, float, float],
        name: str | None = None,
    ) -> None: ...
    def panel_free_faceted(
        self, faceted: _FacetedOwner, rect: LayoutRect | tuple[float, float, float, float],
        name: str | None = None,
    ) -> None: ...
    def panel_free_native_content(
        self, content: _NativePanelInput, rect: LayoutRect | tuple[float, float, float, float],
        name: str | None = None,
    ) -> None: ...
    def panel_free_fixed(
        self, source: ImageAsset | Output | Composite | _Path, *,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit, position: PositionInput, image_rendering: ImageRendering,
        rect: LayoutRect | tuple[float, float, float, float], name: str | None = None,
    ) -> None: ...
    def panel_placement(self, placement: Placement, name: str | None = None) -> None: ...
    def panel_placement_prepare(
        self, prepare: Callable[[], Placement], name: str | None = None,
    ) -> None: ...
    def name_panel(self, row: int, column: int, name: str) -> None: ...
    def add_connector(self, link: Element, *, name: str | None = None) -> None: ...
    def slots(self) -> list[PanelSlot]: ...
    def free_panels(self) -> list[FreePanel]: ...
    def get_rect(self, path: PanelPath | tuple[int, int] | str) -> LayoutRect | None: ...
    def set_rect(
        self, path: PanelPath | tuple[int, int] | str,
        new_rect: LayoutRect | tuple[float, float, float, float],
    ) -> None: ...
    def move_free_panels(
        self, targets: PanelPath | str | Iterable[PanelPath | str], /, *,
        before: PanelPath | str | None = None, after: PanelPath | str | None = None,
        to: LayerMoveTarget | None = None,
    ) -> None: ...
    def remove_free_panels(
        self, targets: PanelPath | str | Iterable[PanelPath | str], /,
    ) -> None: ...
    def replace_free_panel_plot(self, path: PanelPath | str, plot: _PlotOwner, /) -> None: ...
    def replace_free_panel_canvas(self, path: PanelPath | str, canvas: _CanvasOwner, /) -> None: ...
    def replace_free_panel_faceted(self, path: PanelPath | str, faceted: _FacetedOwner, /) -> None: ...
    def replace_free_panel_native_content(
        self, path: PanelPath | str, content: _NativePanelInput | ElementRef, /,
    ) -> None: ...
    def replace_free_panel_placement(
        self, path: PanelPath | str, placement: Placement, /,
    ) -> None: ...
    def replace_free_panel_fixed(
        self, path: PanelPath | str, source: ImageAsset | Output | Composite | _Path, /,
    ) -> None: ...
    def reserve(self, row: int, column: int, *, min_width: float, min_height: float,
                name: str | None = None, row_span: int = 1, column_span: int = 1) -> None: ...
    def get_column_track(self, index: SupportsIndex) -> TrackSize | None: ...
    def column_track(self, index: SupportsIndex, size: TrackSize) -> None: ...
    def clear_column_track(self, index: SupportsIndex) -> None: ...
    def get_row_track(self, index: SupportsIndex) -> TrackSize | None: ...
    def row_track(self, index: SupportsIndex, size: TrackSize) -> None: ...
    def clear_row_track(self, index: SupportsIndex) -> None: ...
    def get_title(self) -> Text | None: ...
    def title(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_subtitle(self) -> Text | None: ...
    def subtitle(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_alt_text(self) -> Text | None: ...
    def alt_text(self, text: _Text) -> None: ...
    def get_caption(self) -> Text | None: ...
    def caption(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_x_label(self) -> Text | None: ...
    def x_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_y_label(self) -> Text | None: ...
    def y_label(self, text: _Text, style: object, layout: object, unset: object) -> None: ...
    def get_column_header(self, start_column: int) -> Text | None: ...
    def column_header(
        self, start_column: int, span: int, text: _Text,
        style: object, layout: object, unset: object
    ) -> None: ...
    def get_row_header(self, start_row: int) -> Text | None: ...
    def row_header(
        self, start_row: int, span: int, text: _Text,
        style: object, layout: object, unset: object
    ) -> None: ...
    def get_row_title(self, row: int) -> Text | None: ...
    def row_title(
        self, row: int, text: _Text, style: object, layout: object, unset: object
    ) -> None: ...
    def theme(self, theme: Theme | None) -> None: ...
    def default_theme(self, theme: Theme | None) -> None: ...
    def get_theme(self) -> Theme | None: ...
    def get_default_theme(self) -> Theme | None: ...
    def width(self, width: int) -> None: ...
    def height(self, height: int) -> None: ...
    def get_size(self) -> _SizeRequest | None: ...
    def clear_size(self) -> None: ...
    def max_width(self, maximum: int) -> None: ...
    def size(self, width: int, height: int) -> None: ...
    def size_with_unit(self, width: float, height: float, unit: Literal["in", "cm", "mm", "pt"]) -> None: ...
    def legend_policy(self, policy: Literal["per_plot", "shared", "hidden"]) -> None: ...
    def legend_composition(self, composition: Literal["combined", "separate"]) -> None: ...
    def legend_content(self, prepend: object, append: object, edit: object, replace: object, unset: object) -> None: ...
    def get_legend_content(self) -> LegendContent: ...
    def guide_text_layout(self, role: Literal["title", "entry", "number"], layout: TextLayout) -> None: ...
    def panel_title_alignment(self, alignment: _Alignment) -> None: ...
    def panel_subtitle_alignment(self, alignment: _Alignment) -> None: ...
    def category_labels(self, policy: Literal["every_plot", "first_column_per_row"]) -> None: ...
    def auto_panel_tags(self, sequence: PanelTagSequence | None) -> None: ...
    def get_auto_panel_tags(self) -> PanelTagSequence | None: ...
    def collect_axes(self, axes: CollectAxes | Literal["none", "x", "y", "both"]) -> None: ...
    def get_collect_axes(self) -> CollectAxes: ...
    def collect_axis_titles(self, axes: CollectAxes | Literal["none", "x", "y", "both"]) -> None: ...
    def get_collect_axis_titles(self) -> CollectAxes: ...
    def align(
        self, axis: Literal["x", "y"] | AxisRef,
        panels: Iterable[tuple[SupportsIndex, SupportsIndex] | str | PanelPath],
        *, box: Literal["plot_area", "allocated"] = "plot_area",
        edges: Literal["both", "start", "end", "center", "baseline"] = "both",
    ) -> None: ...
    def alignments(
        self,
    ) -> list[tuple[
        Literal["x", "y"],
        list[PanelPath],
        Literal["plot_area", "allocated"],
        Literal["both", "start", "end", "center", "baseline"],
    ]]: ...
    def clear_alignments(self) -> None: ...
    def clear_alignment(self, axis: Literal["x", "y"] | AxisRef) -> None: ...
    def range_group(
        self, axis: Literal["x", "y"] | AxisRef,
        panels: Iterable[tuple[SupportsIndex, SupportsIndex] | str | PanelPath],
        *, mode: Literal["domain", "ticks"] = "domain",
    ) -> None: ...
    def scale_group_channel(
        self, channel: object, panels: list[tuple[int, int] | str | PanelPath],
        *, mode: Literal["full", "domain"] = "full",
    ) -> None: ...
    def scale_group_refs(
        self, members: list[ScaleRef], *, mode: Literal["full", "domain"] = "full",
    ) -> None: ...
    def scale_target_unit(self, reference: ScaleRef, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = ...) -> None: ...
    def get_scale_unit(self, reference: ScaleRef) -> Unit | None: ...
    def get_scale_target_unit(self, reference: ScaleRef) -> UnitTarget | None: ...
    def get_effective_scale_unit(self, reference: ScaleRef) -> Unit | None: ...
    def get_scale_equivalency(self, reference: ScaleRef) -> Equivalency | None: ...
    def get_scale_physical_domain(self, reference: ScaleRef) -> tuple[tuple[float, float], Unit | None] | None: ...
    def get_scale(self, reference: ScaleRef) -> tuple[float, float] | None: ...
    def scale_groups(self) -> list[tuple[Literal["full", "domain"], list[ScaleRef]]]: ...
    def clear_scale_group(self, index: int | None = None) -> None: ...
    def clear_range_group(self, axis: Literal["x", "y"] | AxisRef | None = None) -> None: ...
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
    def preflight(self, *, cancel: CancelToken | None = None) -> None: ...
    def layout_report(self, *, cancel: CancelToken | None = None) -> LayoutReport: ...
    def render(self, *, cancel: CancelToken | None = None) -> Output: ...
    def render_with_results(self, *, cancel: CancelToken | None = None) -> RenderWithResults: ...
    def png(
        self,
        path: _Path,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output: ...
    def png_preview(
        self, path: _Path, *, region: RegionInput = None, pad: Padding = None,
        transparent: bool = False, matte: OpaqueColor | Color | None = None,
        cancel: CancelToken | None = None,
    ) -> Output: ...

def _save_with(
    receiver: _PlotOwner | _CanvasOwner | _FacetedOwner, path: _Path, format: FormatName | PublicationDevice,
    **options: object,
) -> Output: ...

def _encode(
    receiver: _PlotOwner | _CanvasOwner | _FacetedOwner, format: FormatName | PublicationDevice,
    **options: object,
) -> bytes: ...

def _write_to(
    receiver: _PlotOwner | _CanvasOwner | _FacetedOwner, writer: BinaryWriter, format: FormatName | PublicationDevice,
    **options: object,
) -> Output: ...

def _pixels(
    receiver: _PlotOwner | _CanvasOwner | _FacetedOwner, *, dpi: float | None = None, width: int | None = None,
    height: int | None = None, scale: float | None = None,
    pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
    region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
) -> PixelBuffer: ...

def _pixels_into(
    receiver: _PlotOwner | _CanvasOwner | _FacetedOwner, dst: object, *, width: int | None = None, height: int | None = None,
    stride: int | None = None, dpi: float | None = None, scale: float | None = None,
    pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
    region: RegionInput = None, pad: Padding = None, transparent: bool = False,
    matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
) -> None: ...

_AxisTickPair: TypeAlias = tuple[float, str | Text]
_AxisTick = TypeVar("_AxisTick", bound=_AxisTickPair)
_AxisTicks: TypeAlias = list[_AxisTickPair] | tuple[_AxisTickPair, ...] | Literal["auto"]

_TimeWindow: TypeAlias = (
    tuple[_CalendarDate, _CalendarDate] | tuple[datetime | Timestamp, datetime | Timestamp]
    | tuple[timedelta | Duration, timedelta | Duration]
)
_TimeColumn: TypeAlias = _NativeTemporalColumn | _TemporalValues | _Array | _Series | AxisValues
_TimePosition: TypeAlias = _CalendarDate | Timestamp | Duration
_TimeTickPair: TypeAlias = tuple[_TimeInput, str | Text]
_TimeTick = TypeVar("_TimeTick", bound=_TimeTickPair)
_TimeTicksInput: TypeAlias = list[_TimeTickPair] | tuple[_TimeTickPair, ...] | Literal["auto"]

# A bare Axis accepts any domain; factories preserve the types needed
# to reuse a captured window and ticks without widening numeric calls.
_AxisDomain = TypeVar("_AxisDomain", covariant=True, default=tuple[float, float] | _TimeDomain | None)
_AxisPosition = TypeVar("_AxisPosition", covariant=True, default=float | _TimePosition)
_AxisPolicy = TypeVar("_AxisPolicy", covariant=True, default=TickGeneration | TimeTicks)
_TicksDomain = TypeVar("_TicksDomain", covariant=True, default=tuple[float, float] | _TimeDomain | None)
_TicksPosition = TypeVar("_TicksPosition", covariant=True, default=float | _TimePosition)
_TicksPolicy = TypeVar("_TicksPolicy", covariant=True, default=TickGeneration | TimeTicks)

_CategoryColumn: TypeAlias = _NativeCategoryColumn | _KeyValues | AxisValues | _Array | _Series
_CategoryKey = TypeVar("_CategoryKey", bound=_RawKey)

@final
class CategoryLabelSelection:
    def __new__(
        cls, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none",
    ) -> CategoryLabelSelection: ...

@final
class AxisOptions(Generic[_AxisDomain, _AxisPosition, _AxisPolicy]):
    def __new__(
        cls, *, window: tuple[float | Quantity, float | Quantity] | _TimeWindow | Literal["auto"] | None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | TimeTicks | Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        ticks: Sequence[tuple[object, str]] | Literal["auto"] | None = None,
        minor: MinorTicks | None = None, minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None, minor_format: _NumericFormatInput | None = None,
        title: str | Text | None = None, visible: bool | None = None,
        unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None, result_unit: Unit | str | None = None,
    ) -> AxisOptions:
        """Create immutable axis options.

        ``format`` and ``minor_format`` accept ``NumericFormat``, a format
        specifier ``str`` (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def unit_declaration(self) -> str | None: ...
    @property
    def target_unit(self) -> UnitTarget | None: ...
    @property
    def equivalency(self) -> Equivalency | None: ...
    @property
    def physical_limits(self) -> tuple[tuple[float, Unit | None], tuple[float, Unit | None]] | None: ...
    @property
    def window(self) -> _AxisDomain: ...
    @property
    def scale(self) -> AxisScale: ...
    @property
    def reversed(self) -> bool: ...
    @property
    def breaks(self) -> tuple[AxisInterval, ...]: ...
    @property
    def exact_ticks(self) -> tuple[tuple[_AxisPosition, Text], ...] | None: ...
    @property
    def generation(self) -> _AxisPolicy: ...
    @property
    def format(self) -> NumericFormat | None: ...
    @property
    def minor_ticks(self) -> MinorTicks: ...
    @property
    def title(self) -> Text | None: ...
    @property
    def visible(self) -> bool: ...
    @property
    def result_unit(self) -> Unit | None: ...

# The four native factories have the same keyword-only call signature.
# Contextualize mixed literals first, then accept invariant lists of narrower pairs.
class _AxisFactory(Protocol):
    @overload
    def __call__(
        self, *, window: tuple[float | Quantity, float | Quantity], values: _DirectNumericColumn | None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | _AxisTicks | None = None,
        ticks: _AxisTicks | None = None,
        minor: MinorTicks | None = None, minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None, minor_format: _NumericFormatInput | None = ...,
        title: str | Text | None = None, visible: bool | None = None,
        unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
    ) -> Axis[tuple[float, float], float, TickGeneration]: ...
    @overload
    def __call__(
        self, *, window: tuple[float | Quantity, float | Quantity], values: _DirectNumericColumn | None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | list[_AxisTick] | None = None,
        ticks: list[_AxisTick] | None = None,
        minor: MinorTicks | None = None, minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None, minor_format: _NumericFormatInput | None = ...,
        title: str | Text | None = None, visible: bool | None = None,
        unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
    ) -> Axis[tuple[float, float], float, TickGeneration]: ...
    @overload
    def __call__(
        self, *, window: _TimeWindow, values: _TimeColumn | None = None,
        major: TimeTicks, ticks: None = None,
        reversed: bool | None = None, title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[_TimeDomain, _TimePosition, TimeTicks]: ...
    @overload
    def __call__(
        self, *, window: _TimeWindow, values: _TimeColumn | None = None,
        reversed: bool | None = None,
        major: _TimeTicksInput | None = None, ticks: _TimeTicksInput | None = None,
        title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[_TimeDomain, _TimePosition, TickGeneration]: ...
    @overload
    def __call__(
        self, *, window: _TimeWindow, values: _TimeColumn | None = None,
        reversed: bool | None = None,
        major: list[_TimeTick] | None = None, ticks: list[_TimeTick] | None = None,
        title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[_TimeDomain, _TimePosition, TickGeneration]: ...
    @overload
    def __call__(
        self, *, values: _DirectNumericColumn, window: None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | _AxisTicks | None = None,
        ticks: _AxisTicks | None = None,
        minor: MinorTicks | None = None, minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None, minor_format: _NumericFormatInput | None = ...,
        title: str | Text | None = None, visible: bool | None = None,
        unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
    ) -> Axis[None, float, TickGeneration]: ...
    @overload
    def __call__(
        self, *, values: _DirectNumericColumn, window: None = None,
        scale: AxisScale | Literal["linear", "log10", "logit"] | None = None,
        reversed: bool | None = None,
        major: TickGeneration | list[_AxisTick] | None = None,
        ticks: list[_AxisTick] | None = None,
        minor: MinorTicks | None = None, minor_ticks: MinorTicks | None = None,
        breaks: Sequence[AxisInterval | tuple[float, float]] | None = None,
        format: _NumericFormatInput | None = None, minor_format: _NumericFormatInput | None = ...,
        title: str | Text | None = None, visible: bool | None = None,
        unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
    ) -> Axis[None, float, TickGeneration]: ...
    @overload
    def __call__(
        self, *, values: _TimeColumn, window: None = None, major: TimeTicks, ticks: None = None,
        reversed: bool | None = None, title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[None, _TimePosition, TimeTicks]: ...
    @overload
    def __call__(
        self, *, values: _TimeColumn, window: None = None, reversed: bool | None = None,
        major: _TimeTicksInput | None = None, ticks: _TimeTicksInput | None = None,
        title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[None, float | _TimePosition, TickGeneration]: ...
    @overload
    def __call__(
        self, *, values: _TimeColumn, window: None = None, reversed: bool | None = None,
        major: list[_TimeTick] | None = None, ticks: list[_TimeTick] | None = None,
        title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[None, float | _TimePosition, TickGeneration]: ...
    @overload
    def __call__(
        self, *, values: _CategoryColumn, window: None = None,
        category_order: list[_CategoryKey] | tuple[_RawKey, ...] | None = None,
        category_label: Sequence[tuple[_RawKey, str | Text]] | None = None,
        category_labels: CategoryLabelSelection | None = None, labels: Labels | None = None,
        major: TickGeneration | Literal["auto"] | None = None, ticks: Literal["auto"] | None = None,
        reversed: bool | None = None, title: str | Text | None = None, visible: bool | None = None,
    ) -> Axis[None, float | _TimePosition, TickGeneration]: ...

@final
class Axis(Generic[_AxisDomain, _AxisPosition, _AxisPolicy]):
    def __new__(cls, _unavailable: NoReturn, /) -> Axis: ...
    @property
    def side(self) -> AxisSide: ...
    @property
    def labels_visible(self) -> bool: ...
    @property
    def ticks_visible(self) -> bool: ...
    @property
    def spine_visible(self) -> bool: ...
    @property
    def title_visible(self) -> bool: ...
    @staticmethod
    def from_panel(
        path: PanelPath | str | tuple[int, int],
        axis: AxisRef | Literal["x", "y"],
    ) -> Axis[None, float, TickGeneration]: ...
    def get_values(self) -> NumericValues | _TemporalValues | _KeyValues | None: ...
    def get_category_keys(self) -> tuple[_RawKey, ...] | None: ...
    def get_category_label(self, key: _RawKey) -> Text | None: ...
    def get_source(self) -> tuple[PanelPath, AxisRef] | None: ...
    def get_options(self) -> AxisOptions[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    def show_labels(self, visible: bool) -> Axis[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    def show_ticks(self, visible: bool) -> Axis[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    def show_spine(self, visible: bool) -> Axis[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    def show_title(self, visible: bool) -> Axis[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    bottom: ClassVar[_AxisFactory]
    top: ClassVar[_AxisFactory]
    left: ClassVar[_AxisFactory]
    right: ClassVar[_AxisFactory]

@final
class Ticks(Generic[_AxisDomain, _AxisPosition, _AxisPolicy]):
    def __new__(cls, _unavailable: NoReturn, /) -> Ticks: ...
    @staticmethod
    def major(
        axis: Axis[_TicksDomain, _TicksPosition, _TicksPolicy],
    ) -> Ticks[_TicksDomain, _TicksPosition, _TicksPolicy]: ...
    @staticmethod
    def minor(
        axis: Axis[_TicksDomain, _TicksPosition, _TicksPolicy],
    ) -> Ticks[_TicksDomain, _TicksPosition, _TicksPolicy]: ...
    def show_labels(
        self, visible: bool,
    ) -> Ticks[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    @property
    def labels_visible(self) -> bool: ...
    @property
    def is_minor(self) -> bool: ...
    def get_axis(self) -> Axis[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    def __eq__(self, other: object) -> bool: ...

@final
class GridLines(Generic[_AxisDomain, _AxisPosition, _AxisPolicy]):
    def __new__(cls, _unavailable: NoReturn, /) -> GridLines: ...
    @staticmethod
    def major(
        axis: Axis[_TicksDomain, _TicksPosition, _TicksPolicy],
    ) -> GridLines[_TicksDomain, _TicksPosition, _TicksPolicy]: ...
    @staticmethod
    def minor(
        axis: Axis[_TicksDomain, _TicksPosition, _TicksPolicy],
    ) -> GridLines[_TicksDomain, _TicksPosition, _TicksPolicy]: ...
    @property
    def is_minor(self) -> bool: ...
    def get_axis(self) -> Axis[_AxisDomain, _AxisPosition, _AxisPolicy]: ...
    def __eq__(self, other: object) -> bool: ...

@final
class PlotComponent:
    def __new__(cls, _unavailable: NoReturn, /) -> PlotComponent: ...
    @property
    def side(self) -> AxisSide | None: ...
    @property
    def gap(self) -> float: ...
    def get_target(self) -> FacetCell | Literal["all"] | tuple[PanelPath, ...] | None: ...
    def get_element(self) -> Element | None: ...
    def get_image_asset(self) -> ImageAsset | None: ...
    def get_output(self) -> Output | None: ...
    def get_composite(self) -> Composite | None: ...
    def get_drawn_element(self) -> DrawnElement | None: ...
    def get_axis(self) -> Axis | None: ...
    def get_ticks(self) -> Ticks | None: ...
    def get_grid_lines(self) -> GridLines | None: ...
    def get_placement(self) -> Placement | None: ...
    def get_table(self) -> Table | None: ...
    def get_text(self) -> Text | None: ...
    def get_text_panel(self) -> TextPanel | None: ...
    def get_legend(self) -> Legend | None: ...
    def get_legend_group(self) -> LegendGroup | None: ...
    def get_legend_entry(self) -> LegendEntry | None: ...
    def get_legend_symbol(self) -> LegendSymbol | None: ...

@final
class AxisScale:
    def __new__(cls, _unavailable: NoReturn, /) -> AxisScale: ...
    @staticmethod
    def linear() -> AxisScale: ...
    @staticmethod
    def log10() -> AxisScale: ...
    @staticmethod
    def log(base: float) -> AxisScale: ...
    @staticmethod
    def symlog(linthresh: float, *, linscale: float = 1.0, base: float = 10.0) -> AxisScale: ...
    @staticmethod
    def asinh(linear_width: float) -> AxisScale: ...
    @staticmethod
    def logit() -> AxisScale: ...
    @staticmethod
    def function(
        forward: Callable[[float], float],
        inverse: Callable[[float], float],
    ) -> AxisScale: ...
    @property
    def kind(self) -> Literal["linear", "log10", "log", "symlog", "asinh", "logit", "function"]: ...
    @property
    def base(self) -> float | None: ...
    @property
    def linthresh(self) -> float | None: ...
    @property
    def linscale(self) -> float | None: ...
    @property
    def linear_width(self) -> float | None: ...
    def __eq__(self, other: object) -> bool: ...
    def __repr__(self) -> str: ...

_AxisWindowInput: TypeAlias = tuple[float, float] | _TimeWindow
_AxisWindow: TypeAlias = tuple[float, float] | _TimeDomain

_CanvasPanel: TypeAlias = PanelPath | tuple[int, int] | str

@final
class ZoomRegion:
    def __new__(
        cls, context: _CanvasPanel, zoom: _CanvasPanel, *,
        inherit_axes: Iterable[Literal["x", "y"] | AxisRef] = (),
        source_window: AxisWindow2D | None = None,
        show_region: bool = True, connectors: bool = True,
    ) -> ZoomRegion: ...
    @property
    def context(self) -> PanelPath: ...
    @property
    def zoom(self) -> PanelPath: ...
    @property
    def inherit_axes(self) -> tuple[AxisRef, ...]: ...
    @property
    def source_window(self) -> AxisWindow2D | None: ...
    @property
    def show_region(self) -> bool: ...
    @property
    def connectors(self) -> bool: ...
    def __eq__(self, other: object) -> bool: ...

@final
class AxisWindow2D:
    def __new__(cls, x: _AxisWindowInput, y: _AxisWindowInput) -> AxisWindow2D: ...
    @property
    def x(self) -> _AxisWindow: ...
    @property
    def y(self) -> _AxisWindow: ...
    def __eq__(self, other: object) -> bool: ...

@final
class AxisInterval:
    def __new__(cls, _unavailable: NoReturn, /) -> AxisInterval: ...
    @staticmethod
    def open(lower: float, upper: float) -> AxisInterval: ...
    @property
    def lower(self) -> float: ...
    @property
    def upper(self) -> float: ...
    def contains_open(self, value: float) -> bool: ...
    def __eq__(self, other: object) -> bool: ...
    def __repr__(self) -> str: ...

@final
class MinorTicks:
    def __new__(cls, _unavailable: NoReturn, /) -> MinorTicks: ...
    @staticmethod
    def none() -> MinorTicks: ...
    @staticmethod
    def automatic() -> MinorTicks: ...
    @staticmethod
    def subdivisions(count: int) -> MinorTicks: ...
    @staticmethod
    def log_subdivisions() -> MinorTicks: ...
    @staticmethod
    def positions(values: Sequence[float]) -> MinorTicks: ...
    def show_labels(self, visible: bool) -> MinorTicks: ...
    def format(self, format: _NumericFormatInput | None) -> MinorTicks:
        """Set or clear minor tick formatting (``NumericFormat``, format specifier ``str``, or ``None``)."""
        ...
    @property
    def is_enabled(self) -> bool: ...
    @property
    def labels_visible(self) -> bool: ...
    def get_format(self) -> NumericFormat | None: ...
    def __eq__(self, other: object) -> bool: ...

@final
class AxisRef:
    def __new__(cls, _unavailable: NoReturn, /) -> AxisRef: ...
    @staticmethod
    def x() -> AxisRef: ...
    @staticmethod
    def y() -> AxisRef: ...
    @staticmethod
    def secondary(side: Literal["bottom", "left", "top", "right"], index: int = 0) -> AxisRef: ...
    @staticmethod
    def floating(name: str) -> AxisRef: ...
    @property
    def kind(self) -> Literal["x", "y", "secondary", "floating"]: ...
    @property
    def side(self) -> Literal["bottom", "left", "top", "right"] | None: ...
    @property
    def index(self) -> int | None: ...
    @property
    def name(self) -> str | None: ...
    def __eq__(self, other: object) -> bool: ...
    def __hash__(self) -> int: ...

@final
class UnitTransform:
    def forward(self, value: float) -> float: ...
    def inverse(self, value: float) -> float: ...
    def __new__(cls, _unavailable: NoReturn, /) -> UnitTransform: ...
    @staticmethod
    def affine(scale: float, offset: float = 0.0) -> UnitTransform: ...
    @staticmethod
    def reciprocal(constant: float) -> UnitTransform: ...
    @staticmethod
    def function(
        forward: Callable[[float], float], inverse: Callable[[float], float],
    ) -> UnitTransform: ...

class _IndependentAxis:
    @overload
    def __get__(self, instance: None, owner: type[SecondaryAxis]) -> _IndependentAxis: ...
    @overload
    def __get__(self, instance: SecondaryAxis, owner: type[SecondaryAxis]) -> AxisOptions | None: ...
    def __set__(self, instance: SecondaryAxis, value: NoReturn) -> None: ...
    def __call__(
        self, side: Literal["bottom", "left", "top", "right"], options: AxisOptions | None = None, *,
        limits: tuple[float | Quantity, float | Quantity] | _TimeWindow | None = None,
        scale: Literal["linear", "log10", "logit"] | AxisScale | None = None,
        reversed: bool | None = None, label: str | Text | None = None, visible: bool | None = None,
        unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
        equivalency: Equivalency | None = None,
    ) -> SecondaryAxis: ...

@final
class SecondaryAxis:
    def __new__(cls, _unavailable: NoReturn, /) -> SecondaryAxis: ...
    independent: _IndependentAxis
    @staticmethod
    def converted(
        side: Literal["bottom", "left", "top", "right"], transform: UnitTransform, *,
        label: str | Text | None = None, result_unit: Unit | str | None = None,
        visible: bool = True,
    ) -> SecondaryAxis: ...
    @staticmethod
    def converted_unit(
        side: Literal["bottom", "left", "top", "right"], unit: Unit | str, *,
        equivalency: Equivalency | None = None, label: str | Text | None = None,
        visible: bool = True,
    ) -> SecondaryAxis: ...
    @property
    def unit(self) -> Unit | None: ...
    @property
    def input_unit(self) -> Unit | None: ...
    @property
    def equivalency(self) -> Equivalency | None: ...
    @property
    def transform(self) -> UnitTransform | None: ...
    def format(self, format: _NumericFormatInput | None) -> SecondaryAxis:
        """Set or clear secondary axis tick formatting (``NumericFormat``, format specifier ``str``, or ``None``)."""
        ...
    def minor_ticks(self, minor: MinorTicks) -> SecondaryAxis: ...
    def breaks(self, breaks: Sequence[AxisInterval | tuple[float, float]]) -> SecondaryAxis: ...
    @overload
    def ticks(self, ticks: _ExactTicks) -> SecondaryAxis: ...
    @overload
    def ticks(self, ticks: list[_Tick]) -> SecondaryAxis: ...
    def generation(self, generation: TickGeneration | TimeTicks) -> SecondaryAxis: ...
    @property
    def label(self) -> Text | None: ...
    @property
    def window(self) -> tuple[float, float] | _TimeDomain | None: ...
    @property
    def is_reversed(self) -> bool: ...
    @property
    def side(self) -> Literal["bottom", "left", "top", "right"]: ...
    @property
    def kind(self) -> Literal["converted", "independent"]: ...
    @property
    def result_unit(self) -> Unit | None: ...
    @property
    def visible(self) -> bool: ...

@final
class Domain2D:
    def __new__(cls, _unavailable: NoReturn, /) -> Domain2D: ...
    @staticmethod
    def rect(u: tuple[float, float], v: tuple[float, float]) -> Domain2D: ...
    @staticmethod
    def polygon(
        outer: Sequence[Sequence[float]],
        holes: Sequence[Sequence[Sequence[float]]] | None = None,
    ) -> Domain2D: ...
    @staticmethod
    def branches(branches: Sequence[Domain2D]) -> Domain2D: ...
    def contains(self, u: float, v: float) -> bool: ...
    @property
    def bounds(self) -> tuple[tuple[float, float], tuple[float, float]]: ...

@final
class Inverse2D:
    def __new__(cls, _unavailable: NoReturn, /) -> Inverse2D: ...
    @staticmethod
    def unique(u: float, v: float) -> Inverse2D: ...
    @staticmethod
    def multiple(points: Sequence[Sequence[float]]) -> Inverse2D: ...
    @staticmethod
    def continuous() -> Inverse2D: ...
    @staticmethod
    def none() -> Inverse2D: ...
    @staticmethod
    def unsupported() -> Inverse2D: ...
    @property
    def kind(self) -> Literal["unique", "multiple", "continuous", "none", "unsupported"]: ...
    @property
    def point(
        self,
    ) -> (
        tuple[
            float | _CalendarDate | Timestamp | Duration | RawKey | tuple[RawKey, RawKey],
            float | _CalendarDate | Timestamp | Duration | RawKey | tuple[RawKey, RawKey],
        ]
        | None
    ): ...
    @property
    def points(
        self,
    ) -> tuple[
        tuple[
            float | _CalendarDate | Timestamp | Duration | RawKey | tuple[RawKey, RawKey],
            float | _CalendarDate | Timestamp | Duration | RawKey | tuple[RawKey, RawKey],
        ],
        ...,
    ]: ...
    @property
    def position(self) -> DataPosition | None: ...
    @property
    def positions(self) -> tuple[DataPosition, ...]: ...
    def __eq__(self, other: object) -> bool: ...

@final
class Coordinates:
    def __new__(cls, _unavailable: NoReturn, /) -> Coordinates: ...
    @staticmethod
    def cartesian() -> Coordinates: ...
    @staticmethod
    def affine(
        matrix: Sequence[Sequence[float]],
        translation: tuple[float, float] = (0.0, 0.0),
        *,
        domain: Domain2D | None = None,
        frame: Literal["panel", "domain"] = "panel",
    ) -> Coordinates: ...
    @staticmethod
    def curvilinear(
        *,
        domain: Domain2D,
        forward: Callable[[float, float], tuple[float, float]],
        inverse: Callable[[float, float], Inverse2D | tuple[float, float] | Sequence[tuple[float, float]] | None] | None = None,
        frame: Literal["panel", "domain"] = "panel",
    ) -> Coordinates: ...
    @staticmethod
    def triangulated(
        *,
        u: Sequence[float],
        v: Sequence[float],
        triangles: Sequence[Sequence[int]],
        x: Sequence[float],
        y: Sequence[float],
        frame: Literal["panel", "domain"] = "panel",
    ) -> Coordinates: ...
    def forward(self, u: float, v: float) -> tuple[float, float]: ...
    def inverse(self, x: float, y: float) -> Inverse2D: ...
    @property
    def kind(self) -> Literal["cartesian", "affine", "triangulated", "curvilinear"]: ...
    @property
    def frame(self) -> Literal["panel", "domain"]: ...

@final
class ScaleRef:
    def __new__(cls, _unavailable: NoReturn, /) -> ScaleRef: ...
    @staticmethod
    def at(
        panel: PanelPath | str | tuple[int, int],
        *,
        channel: ScaleChannel,
        layer: LayerSlot | int | None = None,
    ) -> ScaleRef: ...
    def component(self, index: int) -> ScaleRef: ...
    @property
    def channel_name(self) -> str: ...
    @property
    def component_index(self) -> int | None: ...
    def __eq__(self, other: object) -> bool: ...
    def __hash__(self) -> int: ...

@final
class SizeScale:
    @property
    def domain(self) -> tuple[float, float] | None: ...
    @property
    def domain_unit(self) -> Unit | None: ...
    def __new__(cls, _unavailable: NoReturn, /) -> SizeScale: ...
    @staticmethod
    def area(
        min_radius: float, max_radius: float, *, domain: tuple[float | Quantity, float | Quantity] | None = None,
    ) -> SizeScale: ...
    @staticmethod
    def radius(
        min_radius: float, max_radius: float, *, domain: tuple[float | Quantity, float | Quantity] | None = None,
    ) -> SizeScale: ...
    @property
    def mode(self) -> Literal["area", "radius"]: ...
    @property
    def radius_range(self) -> tuple[float, float]: ...

@final
class WidthScale:
    @property
    def domain(self) -> tuple[float, float] | None: ...
    @property
    def domain_unit(self) -> Unit | None: ...
    def __new__(cls, _unavailable: NoReturn, /) -> WidthScale: ...
    @staticmethod
    def linear(
        min_width: float, max_width: float, *, domain: tuple[float | Quantity, float | Quantity] | None = None,
    ) -> WidthScale: ...
    @property
    def width_range(self) -> tuple[float, float]: ...

def _draw_to(receiver: _PlotOwner | _CanvasOwner | _FacetedOwner, device: PublicationDevice, *, cancel: CancelToken | None = None) -> Output: ...
