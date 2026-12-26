"""Thin mutable handles; all scientific and style state lives in the extension."""

from __future__ import annotations

from datetime import date as _date, datetime as _datetime, time as _time, timedelta as _timedelta, tzinfo as _tzinfo
from decimal import Decimal as _Decimal
from enum import Enum as _Enum
from builtins import slice as _Slice
from numbers import Integral
from os import PathLike
from typing import (
    TYPE_CHECKING, Any,
    Callable,
    Iterable,
    Literal,
    Mapping,
    NoReturn,
    Sequence,
    SupportsIndex,
    TypeAlias,
    TypedDict,
    TypeVar,
    cast,
    overload,
)

from . import _native
from .composition import (ImageAsset, ImageRendering, ObjectFit, PositionInput,
                          Composite, Placement, compose as _compose,
                          _Slot, _Box, _Point, _AnchorInput)
from .coordinates import Axis, AxisOptions, UnitTransform, AxisSide, AxisWindow2D, DataClip, Ticks, Transform2D
from .data import CountMode, DataRole, DataSelector, GroupDimension, GroupKey, PanelData, PanelDraw, RawKey, SetMembership, Wide, _UNSET
from .elements import (
    DomainUseValue,
    DrawnElement,
    ElementInfo,
    ElementProperties,
    ElementRole,
    ElementSide,
    Geometry2D,
    LayerMoveTarget,
    LayerSlot,
    MultiPolygon,
    Path2D,
    PickFrame,
    Polygon,
    SignificanceLayout,
    SignificanceTarget,
)
from .formatting import NumericTarget, _FixedNumericTarget
from .guides import (
    Legend,
    LegendContent,
    LegendEdit,
    LegendEntry,
    LegendGroup,
    LegendRef,
    LegendSymbol,
)
from .layout import AlignmentGroup, BoundaryRef, CollectAxes, FacetCell, FacetKey, FacetLayout, FacetVars, FreePanel, LayoutRect, LayoutReport, PanelPath, PanelSelection, PanelSlot, PanelTagSequence, PlotComponent, PositionComponent, TextPanel, TrackSize, ZoomRegion
from .operation import CancelToken
from .units import Equivalency, Quantity, Unit, UnitTarget
from .output import Graphics, PublicationDevice, PixelBuffer, PixelFormat, RowOrder, RegionInput, Padding
from ._publication import _SinglePublication
from .style import (
    ArrowStyle,
    BlendValue,
    FillRuleValue,
    IsolationValue,
    LineCapValue,
    LineJoinValue,
    LinePattern,
    OpaqueColor,
    Paint,
    PathEffect,
    PointShape,
    Stroke,
)
from ._panel_options import prepare as _prepare_panel_options
from . import _composite
from .scales import Alpha, AlphaValues, ColorChannel, ScaleChannel
from .stats import (
    Bandwidth,
    CurveDomain,
    CurveSampling,
    Function,
    Kernel,
    KernelFunction,
    ParametricFunction,
    SampleResult,
    SampleView,
    Stat,
)
from ._native import (
    AxisInterval,
    AxisRef,
    AxisScale,
    BarLabels,
    BarSpacing,
    Baseline,
    BooleanBinding,
    CategoricalColorMap,
    CategoricalColorScale,
    Color,
    ColumnSelector,
    ColumnsSelector,
    ConfidenceInterval,
    ColorRange,
    ContinuousColorScale,
    Coordinates,
    Element,
    ErrorArms,
    GridLines,
    Inverse2D,
    HistogramGeometry,
    BoxSummary,
    LetterLevel,
    LetterValues,
    RaincloudGeometry,
    DensityProfiles,
    DisplayInterval,
    HistogramResult,
    DensityResult,
    EcdfResult,
    HorizonResult,
    IndicatorResult,
    WaffleResult,
    DependenceResult,
    StackplotResult,
    EulerResult,
    UpsetResult,
    CalendarResult,
    StageFunnelResult,
    ProbabilityPlotResult,
    FitResult,
    StatResult,
    RenderWithResults,
    InteractionStyle,
    Position,
    Labels,
    Layer,
    MarkWidth,
    RangeErrors,
    MinorTicks,
    NumericFormat,
    Output,
    PercentileInterval,
    QualitativePalette,
    ScaleRef,
    SecondaryAxis,
    SequentialGradient,
    SignificanceMarkStyle,
    SizeScale,
    StandardDeviation,
    StandardError,
    Text,
    TextLayout,
    TextPosition,
    TextTheme,
    Theme,
    TickGeneration,
    TimeTicks,
    WidthScale,
)

_NativePanelInput: TypeAlias = (
    Layer | Element | Path2D | Polygon | MultiPolygon | Geometry2D | DrawnElement
    | Text | _native.TextPanel | _native.Axis | _native.Ticks | _native.Legend | _native.LegendGroup
    | _native.LegendEntry | _native.LegendSymbol | _native.Cell
)
_LegendContentGroups: TypeAlias = LegendGroup | Sequence[LegendGroup]
_LegendEdits: TypeAlias = LegendEdit | Sequence[LegendEdit]
_LegendReplacement: TypeAlias = LegendGroup | LegendRef | Sequence[LegendGroup | LegendRef]
_ImageInput: TypeAlias = ImageAsset | Output | Composite | str | PathLike[str] | PathLike[bytes]
_RectInput: TypeAlias = LayoutRect | tuple[float, float, float, float]
_FreePanelTargets: TypeAlias = PanelPath | str | Iterable[PanelPath | str]
_TargetRefs: TypeAlias = _native.ElementRef | Iterable[_native.ElementRef]
_FacetLevel: TypeAlias = RawKey | FacetKey
_FacetAddress: TypeAlias = _FacetLevel | FacetCell | tuple[_FacetLevel] | tuple[_FacetLevel, _FacetLevel]
_PanelTarget: TypeAlias = Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None
_ColorInput: TypeAlias = Color | OpaqueColor | str
_NumericFormatInput: TypeAlias = NumericFormat | str
_ColorEdit: TypeAlias = ColorChannel | Color | OpaqueColor | str | None
_AlphaEdit: TypeAlias = Alpha | _native._AlphaEncoding | float | None
_StrokeEdit: TypeAlias = Stroke | Paint | Color | OpaqueColor | str | Literal[False] | None
_PaintEdit: TypeAlias = Paint | Color | OpaqueColor | str | Literal[False] | None
_PatternEdit: TypeAlias = LinePattern | Literal["solid", "short_dash", "medium_dash", "dashed"] | None
_ShapeEdit: TypeAlias = PointShape | Literal[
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
] | None
_WeightValue: TypeAlias = Literal["normal", "semibold", "bold"]
_SizeEdit: TypeAlias = float | tuple[_native.NumericValues | Sequence[float | None], SizeScale] | None
_WidthEdit: TypeAlias = float | tuple[_native.NumericValues | Sequence[float | None], WidthScale] | None
_TransformEdit: TypeAlias = Transform2D | Literal["data", "panel", "figure"] | None
_ClipEdit: TypeAlias = DataClip | Literal["panel", "visible"] | None
_ConnectionNamed: TypeAlias = Literal["linear", "hv", "vh", "mid", "smoothstep"]
_GapPolicy: TypeAlias = Literal["family_default", "break", "connect"]
_ConnectionInput: TypeAlias = _ConnectionNamed | Sequence[Sequence[float]]
_ConnectionReadback: TypeAlias = (
    _ConnectionNamed | tuple[tuple[float, float], ...] | None
)


def _pack_edits(entries: Sequence[tuple[str, object]]) -> dict[str, object]:
    return {k: v for k, v in entries if v is not _UNSET}

def _is_set(value: object) -> bool:
    return value is not _UNSET

AxisValueInput: TypeAlias = float | _date | _native.Date | _datetime | _native.Timestamp | _timedelta | _native.Duration

if TYPE_CHECKING:
    from typing_extensions import Self

    from .composition import _AxisInput, _CompositionInput, _PlacementSource, _ProjectionFrom
    from typing import Any
    from .plots import EulerMode, EulerShape, IntersectionMode, IntersectionSort, SetMissingPolicy, Table as _PlotTable
    from .plots import WaffleOrder, WaffleRounding, WaffleStart

    _WaffleOrder: TypeAlias = WaffleOrder | Literal["row_major", "column_major"]
    _WaffleRounding: TypeAlias = WaffleRounding | Literal["largest_remainder", "nearest", "floor", "ceil"]
    _WaffleStart: TypeAlias = WaffleStart | Literal["top_left", "top_right", "bottom_left", "bottom_right"]
    from .text import LabelRepel, TextSyntax

    _RailComponent: TypeAlias = (
        GridLines | Axis | Ticks | Element | Text | TextPanel | _PlotTable | _native.Cell
        | Legend | LegendGroup | LegendEntry | LegendSymbol | Path2D | Polygon
        | MultiPolygon | Geometry2D | ImageAsset | Output | Composite | DrawnElement
        | PlotComponent | str | PathLike[str]
    )
    _ComponentInput: TypeAlias = _RailComponent | Placement | _PlacementSource

    import numpy as _np
    import pandas as _pd
    import polars as _pl

    # Annotation-only aliases keep optional input providers out of runtime imports.
    # Rank, dtype, validity and source-dependent lookup remain native checks.
    _NativeNumericColumn: TypeAlias = (
        list[int]
        | list[float]
        | list[int | None]
        | list[float | None]
        | tuple[float | None, ...]
    )
    _NativeNumericRectangle: TypeAlias = (
        list[list[int]]
        | list[list[float]]
        | list[list[int | None]]
        | list[list[float | None]]
        | list[tuple[int, ...]]
        | list[tuple[float, ...]]
        | list[tuple[int | None, ...]]
        | list[tuple[float | None, ...]]
        | list[_NativeNumericColumn]
        | tuple[_NativeNumericColumn, ...]
    )
    _NativeCategoryColumn: TypeAlias = list[str] | list[str | None] | tuple[str | None, ...]
    _NativeBooleanColumn: TypeAlias = (
        list[bool] | list[bool | None] | tuple[bool | None, ...]
    )
    _NativeBooleanRectangle: TypeAlias = (
        list[list[bool]]
        | list[list[bool | None]]
        | list[tuple[bool, ...]]
        | list[tuple[bool | None, ...]]
        | list[_NativeBooleanColumn]
        | tuple[_NativeBooleanColumn, ...]
    )
    _NativeRowIds: TypeAlias = list[int] | tuple[int, ...]
    _NativeRowIdRectangle: TypeAlias = (
        list[list[int]]
        | list[tuple[int, ...]]
        | list[_NativeRowIds]
        | tuple[_NativeRowIds, ...]
    )
    _Array: TypeAlias = _np.ndarray[tuple[int, ...], _np.dtype[_np.generic]]
    _Table: TypeAlias = _pd.DataFrame | _pl.DataFrame
    _Series: TypeAlias = _pd.Series | _pl.Series
    _DataSource: TypeAlias = _Array | _Table
    _Track: TypeAlias = _DataSource | Mapping[str, object]
    # Bare str/int are shorthand. Complete keys use col[Hashable]; a structural
    # index protocol would also admit tables with dynamic __getattr__.
    _SingleColumn: TypeAlias = str | int | _np.integer[Any] | ColumnSelector
    _NativeTemporalColumn: TypeAlias = (
        list[_date]
        | list[_date | None]
        | list[_native.Date]
        | list[_native.Date | None]
        | list[_date | _native.Date]
        | list[_date | _native.Date | None]
        | tuple[_date | _native.Date | None, ...]
        | list[_datetime]
        | list[_datetime | None]
        | tuple[_datetime | None, ...]
        | list[_native.Timestamp]
        | list[_native.Timestamp | None]
        | tuple[_native.Timestamp | None, ...]
        | list[_timedelta]
        | list[_timedelta | None]
        | tuple[_timedelta | None, ...]
        | list[_native.Duration]
        | list[_native.Duration | None]
        | tuple[_native.Duration | None, ...]
    )
    _TemporalValues: TypeAlias = _native.DateValues | _native.TimeValues | _native.DurationValues
    _DirectNumericColumn: TypeAlias = (
        _NativeNumericColumn | _Array | _Series | _native.NumericValues | _native.AxisValues
    )
    _NumericColumnInput: TypeAlias = _DirectNumericColumn | _SingleColumn
    _SampleSets: TypeAlias = Iterable[
        tuple[RawKey, _DirectNumericColumn] | tuple[RawKey, _DataSource, _NumericColumnInput]
    ]
    _NumericInput: TypeAlias = _NumericColumnInput | _NativeTemporalColumn | _TemporalValues
    _NumericRectangle: TypeAlias = (
        _NativeNumericRectangle | _Array | _Table | ColumnsSelector
    )
    _BarQuantityInput: TypeAlias = (
        AxisValueInput | _NumericInput | _NumericRectangle | _native.CellValues
    )
    _BarBaselineInput: TypeAlias = Baseline | Quantity | _BarQuantityInput
    _BarMatrixInput: TypeAlias = _NumericRectangle | _native.NdArray[float]
    _CategoryInput: TypeAlias = _NativeCategoryColumn | _Array | _Series | _SingleColumn | _native.CategoryValues | _native.RawKeyValues | _native.AxisValues
    _DiscreteKeyInput: TypeAlias = (
        _CategoryInput
        | _NativeNumericColumn
        | _NativeBooleanColumn
        | _native.NumericValues
        | _native.IntegerValues
        | _native.BooleanValues
    )
    _WaterfallMeasure: TypeAlias = Literal["relative", "absolute", "total"]
    _MeasureInput: TypeAlias = str | Sequence[_WaterfallMeasure] | _Array | _Series | _SingleColumn | _native.CategoryValues | ColumnSelector
    from .plots import StageFunnelDenominator, StageFunnelEncoding
    _StageFunnelEncodingInput: TypeAlias = StageFunnelEncoding | Literal["width", "area"]
    _StageFunnelDenominatorInput: TypeAlias = StageFunnelDenominator | Literal["initial", "previous", "total"]
    _PositionColumn: TypeAlias = _CategoryInput | _NumericInput
    _DirectAxis: TypeAlias = _DirectNumericColumn | _NativeTemporalColumn | _TemporalValues
    _EventTimes: TypeAlias = (
        _DirectAxis | _NativeCategoryColumn | _native.CategoryValues | _native.RawKeyValues
    )
    _EventSets: TypeAlias = Mapping[Any, _EventTimes] | Iterable[
        tuple[RawKey, _EventTimes] | tuple[RawKey, _DataSource, _PositionColumn]
    ]
    _LabelInput: TypeAlias = (
        _CategoryInput | _native.TextValues | list[Text] | list[Text | None]
        | list[str | Text] | list[str | Text | None] | tuple[str | Text | None, ...]
    )
    from .plots import BarLabelAnchor as _BarLabelAnchor
    from .plots import BarLabelValue as _BarLabelValue

    _BarLabelValueInput: TypeAlias = Literal["endpoint", "segment"] | _BarLabelValue
    _BarLabelAnchorInput: TypeAlias = Literal["center", "edge", "error_end"] | _BarLabelAnchor
    _BarLabelTextInput: TypeAlias = _LabelInput | _native.CellValues
    _BarLabelPaddingInput: TypeAlias = float | int | _NumericColumnInput | _native.CellValues
    _BooleanColumnInput: TypeAlias = (
        _NativeBooleanColumn | _Array | _Series | _SingleColumn | _native.BooleanValues
    )
    _ErrorQuantityInput: TypeAlias = AxisValueInput | _NumericInput
    _ErrorBooleanInput: TypeAlias = bool | BooleanBinding | _BooleanColumnInput
    _ErrorAxis: TypeAlias = Literal["x", "y"] | AxisRef
    _BooleanInput: TypeAlias = (
        _BooleanColumnInput | _NativeBooleanRectangle | _Table | ColumnsSelector
    )
    _SourceRowsInput: TypeAlias = (
        _NativeRowIds
        | _NativeRowIdRectangle
        | _Array
        | _Series
        | _Table
        | _SingleColumn
        | ColumnsSelector
    )
    _AlphaInput: TypeAlias = (
        list[int] | list[float] | tuple[float, ...] | _Array | _Series | _SingleColumn | _native.NumericValues | _native.AxisValues
    )
    _IdInput: TypeAlias = (
        list[int] | tuple[int, ...] | _Array | _Series | _SingleColumn
    )
    _Frequencies: TypeAlias = _IdInput | _native.IntegerValues
    _SampleWeights: TypeAlias = _NumericColumnInput | _Frequencies
    _K = TypeVar("_K", bound=tuple[str | ColumnSelector, _CategoryInput])
    _AlphaKeys: TypeAlias = list[_K] | tuple[_K, ...]
    _AlphaLinear: TypeAlias = tuple[tuple[float, float], tuple[float, float]]
    _AlphaThreshold: TypeAlias = tuple[
        list[int] | list[float] | tuple[float, ...], list[int] | list[float] | tuple[float, ...]
    ]
    _AlphaContinuous: TypeAlias = tuple[tuple[float, float], Callable[[float], float]]
    _ResultTarget: TypeAlias = RawKey | SignificanceTarget
    _ResultKeys: TypeAlias = _CategoryInput | Sequence[RawKey | None] | _native.CategoryValues | _native.RawKeyValues
    _ResultMark: TypeAlias = float | Literal["ns", "*", "**", "***", "****"]
    _M = TypeVar("_M", bound=tuple[str, _ResultMark])
    _ResultMapping: TypeAlias = Mapping[str, _ResultMark] | list[_M] | tuple[_M, ...]
    _ScalarValue: TypeAlias = (
        bool | int | float | str | _Decimal | _date | _native.Date | _time | _datetime | _timedelta
        | _native.Timestamp | _native.LocalTimestamp | _native.Duration | None
    )
    _CellValue: TypeAlias = _ScalarValue | _native.Cell
    _TableRows: TypeAlias = Sequence[Sequence[_CellValue]]
    _TableColumns: TypeAlias = (
        ColumnsSelector | _SingleColumn | Sequence[str | int | _np.integer[Any]]
    )

PathInput: TypeAlias = str | bytes | PathLike[str] | PathLike[bytes]
TextInput: TypeAlias = str | Text
_LayerKey: TypeAlias = Literal[False] | TextInput | None
_TickPair: TypeAlias = tuple[AxisValueInput, TextInput]
ExactTicks: TypeAlias = list[_TickPair] | tuple[_TickPair, ...]
# Contextualize mixed literals, but also accept narrower, invariant list variables.
_Tick = TypeVar("_Tick", bound=_TickPair)
LegendPosition: TypeAlias = (
    Literal["auto"]
    | Literal["inside_top_left"]
    | Literal["inside_top"]
    | Literal["inside_top_right"]
    | Literal["inside_right_top"]
    | Literal["inside_right"]
    | Literal["inside_right_bottom"]
    | Literal["inside_bottom_left"]
    | Literal["inside_bottom"]
    | Literal["inside_bottom_right"]
    | Literal["inside_left_top"]
    | Literal["inside_left"]
    | Literal["inside_left_bottom"]
    | Literal["outside_right_top"]
    | Literal["outside_right"]
    | Literal["outside_right_bottom"]
    | Literal["outside_top_left"]
    | Literal["outside_top"]
    | Literal["outside_top_right"]
    | Literal["outside_bottom_left"]
    | Literal["outside_bottom"]
    | Literal["outside_bottom_right"]
    | Literal["outside_left_top"]
    | Literal["outside_left"]
    | Literal["outside_left_bottom"]
)
_Order: TypeAlias = (
    Literal["observed", "value_ascending", "value_descending"]
    | list[str] | tuple[str, ...]
)
_HeatmapOrder: TypeAlias = Literal["observed"] | list[str] | tuple[str, ...]
_Alignment: TypeAlias = Literal["start"] | Literal["center"] | Literal["end"]
_GuideRole: TypeAlias = Literal["title"] | Literal["entry"] | Literal["number"]
_Composition: TypeAlias = Literal["combined"] | Literal["separate"]
_Endpoints: TypeAlias = (
    Literal["none"] | Literal["first"] | Literal["last"] | Literal["both"]
)
_ErrorBar: TypeAlias = (
    StandardDeviation | StandardError | PercentileInterval | ConfidenceInterval
    | Literal["hidden"] | Callable[[SampleView], tuple[float, float] | None]
)
_BarStatistic: TypeAlias = (
    Literal["mean", "median", "sum"] | tuple[Literal["quantile"], float]
    | Callable[[SampleView], float]
)
_SummaryInterval: TypeAlias = (
    DisplayInterval | Literal["none", "sd", "se", "bootstrap"]
    | Callable[[SampleView], tuple[float, float] | None] | None
)
_KernelName: TypeAlias = Literal["gaussian", "epanechnikov", "triangular", "uniform"]
_KernelInput: TypeAlias = _KernelName | Kernel | KernelFunction
_BandwidthInput: TypeAlias = Literal["scott", "silverman"] | float | Bandwidth | Callable[[SampleView], float]
_BinWidthInput: TypeAlias = float | Callable[[SampleView], float]
_BinEdgesInput: TypeAlias = Sequence[float] | Callable[[SampleView], Sequence[float]]
_BinRuleReadback: TypeAlias = (
    Literal["auto", "integers"] | int | float | tuple[float, ...]
    | tuple[Literal["center", "boundary"], float, float]
    | Callable[[SampleView], float]
    | Callable[[SampleView], Sequence[float]]
)
_EstimateStatus: TypeAlias = Literal["estimated"] | Literal["not_estimable"]
_StatusMapping: TypeAlias = (
    Mapping[str, _EstimateStatus]
    | list[tuple[str, _EstimateStatus]]
    | tuple[tuple[str, _EstimateStatus], ...]
)


class _SizeRequest(TypedDict, total=False):
    width: float
    height: float
    max_width: int
    unit: Literal["in", "cm", "mm", "pt"]


class _KeyOption(TypedDict, total=False):
    key: _LayerKey


def _attachment_key(key: _LayerKey) -> _KeyOption:
    # Omission inherits the source declaration; explicit None requests Auto.
    return {} if key is _UNSET else {"key": key}


_AxisOwner = TypeVar("_AxisOwner", bound="_LocalAxes")


class _LocalAxes:
    __slots__ = ()
    _owner: _native._PlotOwner | _native._FacetedOwner

    def axis_in(
        self: _AxisOwner,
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
        format: _NumericFormatInput | None | object = _UNSET,
        minor_format: _NumericFormatInput | None | object = _UNSET,
        title: TextInput | None = None,
        visible: bool | None = None,
        unit: Unit | str | None | object = _UNSET,
        target_unit: UnitTarget | Unit | str | None | object = _UNSET,
        equivalency: Equivalency | None = None,
        result_unit: Unit | str | None | object = _UNSET,
    ) -> _AxisOwner:
        """Apply local axis overrides to selected panel(s).

        ``format`` and ``minor_format`` accept a ``NumericFormat``, a format
        specifier ``str`` (parsed via ``NumericFormat.from_specifier(...)``),
        or ``None`` to clear the override.
        """
        clear_format = format is None
        fmt_val = None if (format is _UNSET or format is None) else cast(_NumericFormatInput, format)
        clear_minor_format = minor_format is None
        mfmt_val = (
            None
            if (minor_format is _UNSET or minor_format is None)
            else cast(_NumericFormatInput, minor_format)
        )
        clear_result_unit = result_unit is None
        ru_val = None if (result_unit is _UNSET or result_unit is None) else cast(Unit | str, result_unit)
        self._owner.axis_in(
            axis,
            facet=facet,
            target=target,
            window=window,
            scale=scale,
            reversed=reversed,
            major=major,
            ticks=ticks,
            minor=minor,
            minor_ticks=minor_ticks,
            breaks=breaks,
            format=fmt_val,
            clear_format=clear_format,
            minor_format=mfmt_val,
            clear_minor_format=clear_minor_format,
            title=title,
            visible=visible,
            unit=None if unit is _UNSET else cast(Unit | str | None, unit),
            target_unit=None if target_unit is _UNSET else cast(UnitTarget | Unit | str | None, target_unit),
            equivalency=equivalency,
            clear_units=(unit is None, target_unit is None),
            result_unit=ru_val,
            clear_result_unit=clear_result_unit,
        )
        return self


_ElementSelf = TypeVar("_ElementSelf", bound="_Elements")


class _Elements(_SinglePublication):
    __slots__ = ()

    def _elements_owner(
        self,
    ) -> _native._PlotOwner | _native._CanvasOwner | _native._FacetedOwner:
        return cast(
            _native._PlotOwner | _native._CanvasOwner | _native._FacetedOwner,
            cast(Any, self)._owner,
        )

    def elements(
        self,
        *,
        slot: LayerSlot | int | None = None,
        panel: PanelPath | None = None,
        parent: _native.ElementRef | None = None,
        name: str | None = None,
        role: ElementRole | None = None,
        axis: AxisRef | None = None,
        side: ElementSide | None = None,
    ) -> tuple[_native.ElementRef, ...]:
        return self._elements_owner().elements(
            slot=slot, panel=panel, parent=parent, name=name, role=role, axis=axis, side=side,
        )

    def element_ref(
        self,
        target: LayerSlot | int | str | None = None,
        /,
        *,
        panel: PanelPath | None = None,
        parent: _native.ElementRef | None = None,
        name: str | None = None,
        role: ElementRole | None = None,
        axis: AxisRef | None = None,
        side: ElementSide | None = None,
    ) -> _native.ElementRef:
        return self._elements_owner().element_ref(
            target, panel=panel, parent=parent, name=name, role=role, axis=axis, side=side,
        )

    def element_info(self, reference: _native.ElementRef, /) -> ElementInfo:
        """Read immutable metadata for one live declaration or member selection."""
        return self._elements_owner().element_info(reference)

    def element_properties(self, reference: _native.ElementRef, /) -> ElementProperties:
        """Read an immutable snapshot of local property directives at one declaration or member."""
        return self._elements_owner().element_properties(reference)

    def read_element(self, reference: _native.ElementRef, /) -> Layer | Element:
        return self._elements_owner().read_element(reference)

    def edit_elements(
        self: _ElementSelf,
        targets: _TargetRefs,
        /,
        *,
        point_color: _ColorEdit = cast("_ColorEdit", _UNSET),
        point_size: _SizeEdit = cast("_SizeEdit", _UNSET),
        point_shape: _ShapeEdit = cast("_ShapeEdit", _UNSET),
        point_alpha: _AlphaEdit = cast("_AlphaEdit", _UNSET),
        point_outline: _StrokeEdit = cast("_StrokeEdit", _UNSET),
        stroke: _StrokeEdit = cast("_StrokeEdit", _UNSET),
        line_color: _ColorEdit = cast("_ColorEdit", _UNSET),
        line_width: _WidthEdit = cast("_WidthEdit", _UNSET),
        line_pattern: _PatternEdit = cast("_PatternEdit", _UNSET),
        line_alpha: _AlphaEdit = cast("_AlphaEdit", _UNSET),
        fill: _PaintEdit = cast("_PaintEdit", _UNSET),
        fill_color: _ColorEdit = cast("_ColorEdit", _UNSET),
        fill_pattern: Paint | None = cast("Paint | None", _UNSET),
        fill_alpha: _AlphaEdit = cast("_AlphaEdit", _UNSET),
        outline: _StrokeEdit = cast("_StrokeEdit", _UNSET),
        edge_color: _ColorEdit = cast("_ColorEdit", _UNSET),
        edge_width: float | None = cast("float | None", _UNSET),
        edge_alpha: _AlphaEdit = cast("_AlphaEdit", _UNSET),
        text_color: _ColorEdit = cast("_ColorEdit", _UNSET),
        text_alpha: _AlphaEdit = cast("_AlphaEdit", _UNSET),
        font_size: float | None = cast("float | None", _UNSET),
        rotation: float | None = cast("float | None", _UNSET),
        hatch_spacing: float | None = cast("float | None", _UNSET),
        visible: bool | None = cast("bool | None", _UNSET),
        line_cap: LineCapValue | None = cast("LineCapValue | None", _UNSET),
        line_join: LineJoinValue | None = cast("LineJoinValue | None", _UNSET),
        miter_limit: float | None = cast("float | None", _UNSET),
        fill_rule: FillRuleValue | None = cast("FillRuleValue | None", _UNSET),
        path_effects: Sequence[PathEffect] | None = cast("Sequence[PathEffect] | None", _UNSET),
        opacity: float | None = cast("float | None", _UNSET),
        blend: BlendValue | None = cast("BlendValue | None", _UNSET),
        isolation: IsolationValue | None = cast("IsolationValue | None", _UNSET),
        text_style: TextTheme | None = cast("TextTheme | None", _UNSET),
        family: str | Sequence[str] | None = cast("str | Sequence[str] | None", _UNSET),
        weight: _WeightValue | None = cast("_WeightValue | None", _UNSET),
        line_height: float | None = cast("float | None", _UNSET),
        text_layout: TextLayout | None = cast("TextLayout | None", _UNSET),
        point_layer_color: Color | OpaqueColor | str | None = cast("Color | OpaqueColor | str | None", _UNSET),
        point_layer_radius: int | None = cast("int | None", _UNSET),
        point_layer_alpha: float | None = cast("float | None", _UNSET),
        significance_mark_style: SignificanceMarkStyle | None = cast("SignificanceMarkStyle | None", _UNSET),
        bar_width: float | None = cast("float | None", _UNSET),
        body_width: float | None = cast("float | None", _UNSET),
        arrow: ArrowStyle | None = cast("ArrowStyle | None", _UNSET),
        bracket_depth_px: float | None = cast("float | None", _UNSET),
        bracket_offset_px: float | None = cast("float | None", _UNSET),
        text: Text | str | None = cast("Text | str | None", _UNSET),
        text_anchor: _AnchorInput | None = cast("_AnchorInput | None", _UNSET),
        text_offset: tuple[float, float] | None = cast("tuple[float, float] | None", _UNSET),
        transform: _TransformEdit = cast("_TransformEdit", _UNSET),
        placement_anchor: _AnchorInput | None = cast("_AnchorInput | None", _UNSET),
        placement_offset: tuple[float, float] | None = cast("tuple[float, float] | None", _UNSET),
        clip: _ClipEdit = cast("_ClipEdit", _UNSET),
    ) -> _ElementSelf:
        """Atomically apply local property directives to one or more references."""
        packed = _pack_edits((
            ("point_color", point_color),
            ("point_size", point_size),
            ("point_shape", point_shape),
            ("point_alpha", point_alpha),
            ("point_outline", point_outline),
            ("stroke", stroke),
            ("line_color", line_color),
            ("line_width", line_width),
            ("line_pattern", line_pattern),
            ("line_alpha", line_alpha),
            ("fill", fill),
            ("fill_color", fill_color),
            ("fill_pattern", fill_pattern),
            ("fill_alpha", fill_alpha),
            ("outline", outline),
            ("edge_color", edge_color),
            ("edge_width", edge_width),
            ("edge_alpha", edge_alpha),
            ("text_color", text_color),
            ("text_alpha", text_alpha),
            ("font_size", font_size),
            ("rotation", rotation),
            ("hatch_spacing", hatch_spacing),
            ("visible", visible),
            ("line_cap", line_cap),
            ("line_join", line_join),
            ("miter_limit", miter_limit),
            ("fill_rule", fill_rule),
            ("path_effects", path_effects),
            ("opacity", opacity),
            ("blend", blend),
            ("isolation", isolation),
            ("text_style", text_style),
            ("family", family),
            ("weight", weight),
            ("line_height", line_height),
            ("text_layout", text_layout),
            ("point_layer_color", point_layer_color),
            ("point_layer_radius", point_layer_radius),
            ("point_layer_alpha", point_layer_alpha),
            ("significance_mark_style", significance_mark_style),
            ("bar_width", bar_width),
            ("body_width", body_width),
            ("arrow", arrow),
            ("bracket_depth_px", bracket_depth_px),
            ("bracket_offset_px", bracket_offset_px),
            ("text", text),
            ("text_anchor", text_anchor),
            ("text_offset", text_offset),
            ("transform", transform),
            ("placement_anchor", placement_anchor),
            ("placement_offset", placement_offset),
            ("clip", clip),
        ))
        self._elements_owner().edit_elements_dict(targets, packed)
        return self

    def replace_element(self: _ElementSelf, reference: _native.ElementRef, replacement: Layer | Element | DrawnElement, /) -> _ElementSelf:
        """Atomically replace one declaration root or child element, invalidating its old reference."""
        self._elements_owner().replace_element(reference, replacement)
        return self

    def move_elements(
        self: _ElementSelf,
        targets: _TargetRefs,
        /,
        *,
        before: _native.ElementRef | LayerSlot | int | None = None,
        after: _native.ElementRef | LayerSlot | int | None = None,
        to: LayerMoveTarget | None = None,
    ) -> _ElementSelf:
        """Atomically reorder sibling declarations under the same immediate parent."""
        self._elements_owner().move_elements(targets, before=before, after=after, to=to)
        return self

    def remove_elements(self: _ElementSelf, targets: _TargetRefs, /) -> _ElementSelf:
        """Atomically remove one or more declaration-level layers or child elements."""
        self._elements_owner().remove_elements(targets)
        return self

    def render_for_picking(self, *, cancel: CancelToken | None = None) -> PickFrame:
        """Prepare and freeze one scene with its exact same-frame semantic picking index."""
        return self._elements_owner().render_for_picking(cancel=cancel)

    def data_roles(self, *, target: _native.ElementRef | None = None, panel: PanelPath | None = None,
                   role: DataRole | None = None) -> tuple[_native.DataRoleInfo, ...]:
        return self._elements_owner().data_roles(target=target, panel=panel, role=role)

    def data(self, role: DataSelector, /) -> _native.DataValue:
        return self._elements_owner().data(role)


class _Handle(_Elements, _LocalAxes):
    __slots__ = ()
    _owner: _native._PlotOwner


_P = TypeVar("_P", bound="Plot")
_H = TypeVar("_H", bound=_Handle)
_Self = TypeVar("_Self", bound="Plot | Canvas | Faceted")


def _scale_ref(scale: ScaleChannel | ScaleRef) -> ScaleRef:
    if isinstance(scale, ScaleChannel):
        return ScaleRef.at(PanelPath.root(), channel=scale)
    return scale


class Plot(_Handle):
    """Common configuration and output operations of exact plot families."""
    __module__ = "lichtung_plot"

    __slots__ = ("_owner", "__weakref__")
    _owner: _native._PlotOwner

    def __init__(self, _unavailable: NoReturn, /) -> None:
        raise TypeError("use a plot-family constructor such as scatter(...)")

    @classmethod
    def _from_owner(cls: type[_P], owner: _native._PlotOwner) -> _P:
        instance = object.__new__(cls)
        instance._owner = owner
        return instance

    def get_recipe(self, *, scope: Literal["full", "style"] = "full",
                   cancel: CancelToken | None = None) -> _native.Recipe:
        """Extract the complete declaration or visual requests."""
        return self._owner.get_recipe(scope=scope, cancel=cancel)

    def recipe(self, path: str | PathLike[str] | PathLike[bytes], *,
               scope: Literal["full", "style"] = "full",
               cancel: CancelToken | None = None) -> _native.Recipe:
        return self._owner.recipe(path, scope=scope, cancel=cancel)

    def apply_style(self: _P, source: _native.Recipe | str | PathLike[str] | PathLike[bytes], *,
                    cancel: CancelToken | None = None) -> _P:
        """Apply compatible visual requests while retaining this plot's data and text."""
        self._owner.apply_style(source, cancel=cancel)
        return self

    def copy(self: _P) -> _P:
        return type(self)._from_owner(self._owner.copy())

    def inset(
        self: _P,
        child: Plot,
        *,
        rect: LayoutRect | tuple[float, float, float, float],
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        connectors: bool = False,
        source_window: AxisWindow2D | None = None,
    ) -> _P:
        """Place a snapshotted child Plot inside this plot's scientific plot area.

        A four-tuple is a fraction of this parent's final plotting area; use
        ``LayoutRect.pixels(...)`` for fixed CSS pixels. A faceted parent
        requires an explicit `facet` (a literal original key, never `"all"`
        broadcast) or `target` (`"all"`, one PanelPath, a PanelSelection or a
        sequence of PanelPaths); `facet` and `target` are mutually exclusive.
        For Matrix or Marginal, pass a local cell or region path, or a nonempty
        sequence of them, as `target`. Each distinct region gets the same slot
        after existing insets on the host and selected drawings. For a faceted
        child, append `.facet(key)` to the inset path to address a panel.
        `source_window` marks a typed parent-data region without changing the
        child window; `connectors` joins its frame to the inset when coordinates
        correspond or a source window is supplied. The child configuration and
        its callback roots are captured at attach time for every selected
        occupied panel. Returns this parent.
        """
        if not isinstance(child, Plot):
            raise TypeError("inset() expects a Plot instance")
        self._owner.inset(
            child._owner, rect=rect, facet=facet, target=target,
            connectors=connectors, source_window=source_window,
        )
        return self

    @overload
    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *, target: _FixedNumericTarget,
        variable: None = None, owner: None = None,
    ) -> _P: ...

    @overload
    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *, target: Literal["matrix_tick"],
        variable: RawKey, owner: None = None,
    ) -> _P: ...

    @overload
    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *,
        target: Literal["secondary_tick", "secondary_minor_tick"],
        owner: AxisRef, variable: None = None,
    ) -> _P: ...

    @overload
    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *,
        target: Literal["floating_tick", "floating_minor_tick"],
        owner: str | AxisRef, variable: None = None,
    ) -> _P: ...

    @overload
    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *,
        target: Literal["table_value"],
        owner: RawKey, variable: None = None,
    ) -> _P: ...

    @overload
    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *,
        target: Literal["color_label"],
        owner: ScaleRef, variable: None = None,
    ) -> _P: ...

    def numeric_format(
        self: _P, format: _NumericFormatInput | None, *, target: NumericTarget,
        variable: RawKey | None = None, owner: AxisRef | ScaleRef | str | RawKey | None = None,
    ) -> _P:
        """Replace one actual numeric presentation policy; ``None`` restores its default.

        ``format`` accepts a ``NumericFormat``, a format specifier ``str``
        (parsed via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target=target, variable=variable, owner=owner)
        return self

    @overload
    def get_numeric_format(self, *, target: _FixedNumericTarget,
                           variable: None = None, owner: None = None) -> NumericFormat | None: ...

    @overload
    def get_numeric_format(self, *, target: Literal["matrix_tick"],
                           variable: RawKey, owner: None = None) -> NumericFormat | None: ...

    @overload
    def get_numeric_format(
        self, *, target: Literal["secondary_tick", "secondary_minor_tick"],
        owner: AxisRef, variable: None = None,
    ) -> NumericFormat | None: ...

    @overload
    def get_numeric_format(
        self, *, target: Literal["floating_tick", "floating_minor_tick"],
        owner: str | AxisRef, variable: None = None,
    ) -> NumericFormat | None: ...

    @overload
    def get_numeric_format(
        self, *, target: Literal["table_value"],
        owner: RawKey, variable: None = None,
    ) -> NumericFormat | None: ...

    @overload
    def get_numeric_format(
        self, *, target: Literal["color_label"],
        owner: ScaleRef, variable: None = None,
    ) -> NumericFormat | None: ...

    def get_numeric_format(
        self, *, target: NumericTarget,
        variable: RawKey | None = None, owner: AxisRef | ScaleRef | str | RawKey | None = None,
    ) -> NumericFormat | None:
        """Read the actual authored override without preparing the plot."""
        return self._owner.get_numeric_format(target=target, variable=variable, owner=owner)

    def get_significance(self) -> tuple[_native.SignificanceAnnotation, ...] | None:
        return self._owner.get_significance()

    def get_significance_layout(self) -> SignificanceLayout | None:
        return self._owner.get_significance_layout()

    def source_rows(self: _P, values: _SourceRowsInput | Wide[_SourceRowsInput]) -> _P:
        _apply_wide(self._owner, "source_rows", values)
        return self

    def column_labels(self: _P, labels: list[str] | tuple[str, ...]) -> _P:
        self._owner.column_labels(labels)
        return self

    def labels(self: _P, labels: Labels) -> _P:
        self._owner.labels(labels)
        return self

    def get_alt_text(self) -> Text | None:
        return self._owner.get_alt_text()

    def alt_text(self: _P, text: TextInput) -> _P:
        """Describe this figure independently of its visible title."""
        self._owner.alt_text(text)
        return self

    def get_title(self) -> Text | None:
        return self._owner.get_title()

    def title(
        self: _P,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _P:
        self._owner.title(text, style, layout, _UNSET)
        return self

    def get_subtitle(self) -> Text | None:
        return self._owner.get_subtitle()

    def subtitle(
        self: _P,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _P:
        self._owner.subtitle(text, style, layout, _UNSET)
        return self

    def get_caption(self) -> Text | None:
        return self._owner.get_caption()

    def caption(
        self: _P,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _P:
        self._owner.caption(text, style, layout, _UNSET)
        return self

    def get_x_label(self) -> Text | None:
        return self._owner.get_x_label()

    def x_label(
        self: _P,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _P:
        self._owner.x_label(text, style, layout, _UNSET)
        return self

    def get_y_label(self) -> Text | None:
        return self._owner.get_y_label()

    def y_label(
        self: _P,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _P:
        self._owner.y_label(text, style, layout, _UNSET)
        return self

    def theme(self: _P, theme: Theme | None) -> _P:
        self._owner.theme(theme)
        return self

    def default_theme(self: _P, theme: Theme | None) -> _P:
        self._owner.default_theme(theme)
        return self

    def get_theme(self) -> Theme | None:
        return self._owner.get_theme()

    def get_default_theme(self) -> Theme | None:
        return self._owner.get_default_theme()

    def width(self: _P, width: int) -> _P:
        self._owner.width(width)
        return self

    def height(self: _P, height: int) -> _P:
        """Use natural width and an exact outer height in CSS pixels."""
        self._owner.height(height)
        return self

    def get_size(self) -> _SizeRequest | None:
        """Return the authored page fields, or None for natural sizing."""
        return self._owner.get_size()

    def clear_size(self: _P) -> _P:
        """Restore natural width and measured height."""
        self._owner.clear_size()
        return self

    def max_width(self: _P, maximum: int) -> _P:
        self._owner.max_width(maximum)
        return self

    def aspect(self: _P, aspect: Literal["auto", "equal"] | float) -> _P:
        self._owner.aspect(aspect)
        return self

    def facet_shrink(self: _P, shrink: bool) -> _P:
        """Train automatic position ranges on outputs/geometry or raw samples."""
        self._owner.facet_shrink(shrink)
        return self

    def get_facet_shrink(self) -> bool | None:
        """Return the declared position-training policy, or None for family defaults."""
        return self._owner.get_facet_shrink()

    def secondary_axis(
        self: _P, axis: SecondaryAxis | AxisSide, *, unit: Unit | str | None = None,
        equivalency: Equivalency | None = None, independent: AxisOptions | None = None,
        factor: float | None = None, offset: float | None = None,
        transform: UnitTransform | None = None, result_unit: Unit | str | None = None,
        label: TextInput | None = None, visible: bool | None = None,
    ) -> _P:
        """Install a standard conversion, an explicit transform, or an independent axis."""
        if isinstance(axis, SecondaryAxis):
            if any(v is not None for v in (unit, equivalency, independent, factor, offset,
                                            transform, result_unit, label, visible)):
                raise TypeError("a complete SecondaryAxis takes no extra options")
        else:
            if sum(v is not None for v in (unit, independent, factor, transform)) != 1:
                raise TypeError("specify exactly one of unit, independent, factor or transform")
            if equivalency is not None and unit is None:
                raise TypeError("equivalency requires a standard unit conversion")
            if offset is not None and factor is None:
                raise TypeError("offset requires factor")
            if result_unit is not None and factor is None and transform is None:
                raise TypeError("result_unit requires a manual transform")
            show = True if visible is None else visible
            if independent is not None:
                if label is not None or visible is not None:
                    raise TypeError("set title and visible on the independent AxisOptions")
                axis = SecondaryAxis.independent(axis, independent)
            elif unit is not None:
                axis = SecondaryAxis.converted_unit(axis, unit, equivalency=equivalency, label=label, visible=show)
            else:
                if factor is not None:
                    transform = UnitTransform.affine(factor, 0.0 if offset is None else offset)
                assert transform is not None
                axis = SecondaryAxis.converted(axis, transform, result_unit=result_unit, label=label, visible=show)
        self._owner.secondary_axis(axis)
        return self

    def get_secondary_axis(
        self,
        axis: AxisRef,
        *,
        panel: PanelPath | None = None,
    ) -> SecondaryAxis:
        return self._owner.get_secondary_axis(axis, panel)

    def secondary_tick_format(self: _P, axis: AxisRef, format: _NumericFormatInput | None) -> _P:
        """Set or clear numeric formatting on one secondary axis's major ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target="secondary_tick", owner=axis)
        return self

    def secondary_minor_tick_format(self: _P, axis: AxisRef, format: _NumericFormatInput | None) -> _P:
        """Set or clear numeric formatting on one secondary axis's minor ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target="secondary_minor_tick", owner=axis)
        return self

    def coordinates(self: _P, coords: Coordinates) -> _P:
        self._owner.coordinates(coords)
        return self

    def get_coordinates(self) -> Coordinates:
        return self._owner.get_coordinates()

    @overload
    def component(
        self: _P,
        item: _RailComponent,
        *,
        side: AxisSide | None = None,
        gap: float | None = None,
        facet: _FacetAddress | None = None,
        target: _PanelTarget = None,
    ) -> _P: ...

    @overload
    def component(
        self: _P,
        item: Placement,
        *,
        facet: _FacetAddress | None = None,
        target: _PanelTarget = None,
    ) -> _P: ...

    @overload
    def component(
        self: _P,
        item: _PlacementSource,
        *,
        at: _Point,
        anchor: _AnchorInput | None = None,
        width: float | None = None,
        height: float | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None,
        y_axis: _AxisInput | None = None,
        image_rendering: ImageRendering | None = None,
        facet: _FacetAddress | None = None,
        target: _PanelTarget = None,
    ) -> _P: ...

    @overload
    def component(
        self: _P,
        item: _PlacementSource,
        *,
        box: _Box,
        fit: ObjectFit | None = None,
        position: PositionInput | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None,
        y_axis: _AxisInput | None = None,
        image_rendering: ImageRendering | None = None,
        facet: _FacetAddress | None = None,
        target: _PanelTarget = None,
    ) -> _P: ...

    def component(
        self: _P,
        item: _ComponentInput,
        *,
        side: AxisSide | None = None,
        gap: float | None = None,
        at: _Point | None = None,
        box: _Box | None = None,
        anchor: _AnchorInput | None = None,
        width: float | None = None,
        height: float | None = None,
        fit: ObjectFit | None = None,
        position: PositionInput | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None,
        y_axis: _AxisInput | None = None,
        image_rendering: ImageRendering | None = None,
        boundary: BoundaryRef | None = None,
        facet: _FacetAddress | None = None,
        target: _PanelTarget = None,
    ) -> _P:
        """Attach rail components or float a Placement, at= or box= item over this plot.

        Rail components use side= and gap=; a native Table or detached Cell fills
        its own measured rail, and a bare string or PathLike[str] names a local
        image file read once as a fixed image rail. facet= and target=
        select occupied panels on a faceted Plot; facet= keeps one literal
        original key (including "all" and tuple addresses) while target="all"
        broadcasts or accepts a PanelPath, path sequence or reusable
        PanelSelection. Untargeted GridLines still apply to every occupied
        panel; other faceted components require a target. A complete
        composition.Placement is reattached exactly with no other placement
        options, while facet=/target= may retarget it. at= and box= construct
        one real Placement with the applicable placement options and may also
        carry facet=/target=. at= and box= are mutually exclusive with each
        other and with side= and gap=.
        """
        placement_options = (
            anchor, width, height, fit, position, projection_from, x_axis, y_axis,
            image_rendering, boundary,
        )
        if type(item) is Placement:
            if (side is not None or gap is not None or at is not None or box is not None
                    or any(value is not None for value in placement_options)):
                raise TypeError(
                    "a Placement already specifies its placement; no other options are accepted"
                )
            self._owner.component(item, facet=facet, target=target)
            return self
        if at is not None or box is not None:
            if side is not None or gap is not None:
                raise TypeError("Plot floating placement is mutually exclusive with side= and gap=")
            if at is not None and box is not None:
                raise TypeError("Plot floating placement accepts only one of at= or box=")
            self._owner.component_placement(lambda: Placement(
                cast("_PlacementSource", item),
                at=at,
                box=box,
                width=width,
                height=height,
                fit=fit,
                position=position,
                anchor=anchor,
                boundary=boundary,
                projection_from=projection_from,
                x_axis=x_axis,
                y_axis=y_axis,
                image_rendering=image_rendering,
            ), facet=facet, target=target)
            return self
        if any(value is not None for value in placement_options):
            raise TypeError("Plot placement options require at= or box=")
        self._owner.component(
            cast("_RailComponent", item), side=side, gap=gap, facet=facet, target=target,
        )
        return self

    def add_connector(self: _P, link: Element, *, name: str | None = None) -> _P:
        """Attach a dual-target connector to this Plot's declaring layout."""
        self._owner.add_connector(link, name=name)
        return self

    def get_components(self) -> tuple[PlotComponent, ...]:
        """Read attached Plot components in declaration order."""
        return self._owner.get_components()

    def get_grid_lines(self) -> tuple[GridLines, ...]:
        """Read attached gridline components in declaration order."""
        return self._owner.get_grid_lines()

    def coordinate_grid(
        self: _P,
        coords: Coordinates,
        *,
        name: str | None = None,
        frame: Literal["panel", "domain"] | None = None,
        u_count: int = 5,
        v_count: int = 5,
        color: _ColorInput | None = None,
        width: float | None = None,
        visible: bool = True,
    ) -> _P:
        """Attach a coordinate grid overlay.

        ``color`` accepts ``Color``, ``OpaqueColor``, hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        self._owner.coordinate_grid(coords, name, frame, u_count, v_count, color, width, visible)
        return self

    def floating_axis(
        self: _P,
        *,
        fixed: Literal["x", "y"],
        at: float,
        name: str | None = None,
        grid: str | None = None,
        extent: tuple[float, float] | None = None,
        label: TextInput | None = None,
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
    ) -> _P:
        """Attach a floating axis.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.floating_axis(
            fixed,
            at,
            name,
            grid,
            extent,
            label,
            format,
            visible,
            scale=scale,
            reversed=reversed,
            breaks=breaks,
            ticks=ticks,
            generation=generation,
            minor_ticks=minor_ticks,
            tick_side=tick_side,
            label_side=label_side,
        )
        return self

    def floating_tick_format(self: _P, name: str | AxisRef, format: _NumericFormatInput | None) -> _P:
        """Set or clear numeric formatting on a floating axis's major ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target="floating_tick", owner=name)
        return self

    def floating_minor_tick_format(
        self: _P, name: str | AxisRef, format: _NumericFormatInput | None,
    ) -> _P:
        """Set or clear numeric formatting on a floating axis's minor ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target="floating_minor_tick", owner=name)
        return self

    def unproject_coordinates(self, x: float, y: float) -> Inverse2D:
        return self._owner.unproject_coordinates(x, y)

    def scale_group(
        self: _P,
        members: Sequence[ScaleRef],
        *,
        mode: Literal["full", "domain"] = "full",
    ) -> _P:
        self._owner.scale_group(list(members), mode)
        return self

    def scale_target_unit(
        self: _P, scale: ScaleChannel | ScaleRef, unit: UnitTarget | Unit | str | None,
        *, equivalency: Equivalency | None = None,
    ) -> _P:
        """Train the addressed numeric scale in this unit. None clears the target."""
        self._owner.scale_target_unit(_scale_ref(scale), unit, equivalency=equivalency)
        return self

    def clear_scale_target_unit(self: _P, scale: ScaleChannel | ScaleRef) -> _P:
        """Restore the source representation without changing physical bounds."""
        return self.scale_target_unit(scale, None)

    def get_scale_unit(self, scale: ScaleChannel | ScaleRef) -> Unit | None:
        """Read the source unit of the observations."""
        return self._owner.get_scale_unit(_scale_ref(scale))

    def get_scale_target_unit(self, scale: ScaleChannel | ScaleRef) -> UnitTarget | None:
        return self._owner.get_scale_target_unit(_scale_ref(scale))

    def get_effective_scale_unit(self, scale: ScaleChannel | ScaleRef) -> Unit | None:
        return self._owner.get_effective_scale_unit(_scale_ref(scale))

    def get_scale_equivalency(self, scale: ScaleChannel | ScaleRef) -> Equivalency | None:
        return self._owner.get_scale_equivalency(_scale_ref(scale))

    def get_scale_physical_domain(
        self, scale: ScaleChannel | ScaleRef,
    ) -> tuple[tuple[float, float], Unit | None] | None:
        """Read exact authored bounds and their captured unit."""
        return self._owner.get_scale_physical_domain(_scale_ref(scale))

    def get_scale(self, reference: ScaleChannel | ScaleRef) -> tuple[float, float] | None:
        """Read the trained domain in the effective display unit."""
        return self._owner.get_scale(_scale_ref(reference))

    def scale_groups(self) -> tuple[tuple[Literal["full", "domain"], tuple[ScaleRef, ...]], ...]:
        return tuple((mode, tuple(members)) for mode, members in self._owner.scale_groups())

    def clear_scale_group(self: _P, index: int | None = None) -> _P:
        self._owner.clear_scale_group(index)
        return self

    @overload
    def size(
        self: _P, width: int, height: int, *, unit: Literal["px"] = "px",
    ) -> _P: ...

    @overload
    def size(
        self: _P, width: float, height: float,
        *, unit: Literal["in", "cm", "mm", "pt"],
    ) -> _P: ...

    def size(
        self: _P, width: float, height: float,
        *, unit: Literal["px", "in", "cm", "mm", "pt"] = "px",
    ) -> _P:
        if unit == "px":
            self._owner.size(cast(int, width), cast(int, height))
        else:
            self._owner.size_with_unit(width, height, unit)
        return self

    def title_alignment(self: _P, alignment: _Alignment) -> _P:
        self._owner.title_alignment(alignment)
        return self

    def subtitle_alignment(self: _P, alignment: _Alignment) -> _P:
        self._owner.subtitle_alignment(alignment)
        return self

    def clear_title_style(self: _P) -> _P:
        self._owner.clear_title_style()
        return self

    def clear_title_layout(self: _P) -> _P:
        self._owner.clear_title_layout()
        return self

    def clear_subtitle_style(self: _P) -> _P:
        self._owner.clear_subtitle_style()
        return self

    def clear_subtitle_layout(self: _P) -> _P:
        self._owner.clear_subtitle_layout()
        return self

    def clear_caption_style(self: _P) -> _P:
        self._owner.clear_caption_style()
        return self

    def clear_caption_layout(self: _P) -> _P:
        self._owner.clear_caption_layout()
        return self

    def clear_x_label_style(self: _P) -> _P:
        self._owner.clear_x_label_style()
        return self

    def clear_x_label_layout(self: _P) -> _P:
        self._owner.clear_x_label_layout()
        return self

    def clear_y_label_style(self: _P) -> _P:
        self._owner.clear_y_label_style()
        return self

    def clear_y_label_layout(self: _P) -> _P:
        self._owner.clear_y_label_layout()
        return self

    def x_tick_text_layout(self: _P, layout: TextLayout) -> _P:
        self._owner.x_tick_text_layout(layout)
        return self

    def y_tick_text_layout(self: _P, layout: TextLayout) -> _P:
        self._owner.y_tick_text_layout(layout)
        return self

    def guide_text_layout(self: _P, role: _GuideRole, layout: TextLayout) -> _P:
        self._owner.guide_text_layout(role, layout)
        return self

    @overload
    def legend(self: _P, policy: Literal["automatic", "hidden"]) -> _P: ...

    @overload
    def legend(
        self: _P, policy: Literal["visible"], *, position: LegendPosition = "auto"
    ) -> _P: ...

    def legend(
        self: _P,
        policy: Literal["automatic", "hidden", "visible"],
        *,
        position: LegendPosition = cast(LegendPosition, _UNSET),
    ) -> _P:
        self._owner.legend(policy, position, _UNSET)
        return self

    def legend_composition(self: _P, composition: _Composition) -> _P:
        self._owner.legend_composition(composition)
        return self

    @overload
    def legend_content(
        self: _P, *,
        prepend: _LegendContentGroups = ...,
        append: _LegendContentGroups = ...,
        edit: _LegendEdits = ...,
    ) -> _P: ...

    @overload
    def legend_content(self: _P, *, replace: _LegendReplacement) -> _P: ...

    def legend_content(
        self: _P, *,
        prepend: _LegendContentGroups | object = _UNSET,
        append: _LegendContentGroups | object = _UNSET,
        edit: _LegendEdits | object = _UNSET,
        replace: _LegendReplacement | object = _UNSET,
    ) -> _P:
        """Prepend/append authored groups, apply incremental LegendEdit operations, or replace; no arguments restore auto."""
        if replace is not _UNSET and (
            prepend is not _UNSET or append is not _UNSET or edit is not _UNSET
        ):
            raise TypeError(
                "legend_content replace= is mutually exclusive with prepend=, append= and edit="
            )
        self._owner.legend_content(prepend, append, edit, replace, _UNSET)
        return self

    def get_legend_content(self) -> LegendContent:
        """Read the declared legend content plan without preparation."""
        return self._owner.get_legend_content()

    def preflight(self, *, cancel: CancelToken | None = None) -> None:
        """Validate preparation and layout without publishing a file."""
        self._owner.preflight(cancel=cancel)

    def layout_report(self, *, cancel: CancelToken | None = None) -> LayoutReport:
        """Prepare the actual native layout and read its assigned geometry."""
        return self._owner.layout_report(cancel=cancel)

    def compose(
        self, asset: _CompositionInput, *,
        slot: _Slot | None = None, box: _Box | None = None, at: _Point | None = None,
        fit: ObjectFit | None = None, position: PositionInput | None = None,
        anchor: _AnchorInput | None = None, width: float | None = None,
        height: float | None = None, boundary: BoundaryRef | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None, y_axis: _AxisInput | None = None,
        image_rendering: ImageRendering | None = None, expand_canvas: bool = False,
        cancel: CancelToken | None = None,
    ) -> Composite:
        """Freeze this base once and compose independently prepared items."""
        return _compose(
            self, asset, slot=slot, box=box, at=at, fit=fit, position=position,
            anchor=anchor, width=width, height=height, boundary=boundary,
            projection_from=projection_from, x_axis=x_axis, y_axis=y_axis,
            image_rendering=image_rendering,
            expand_canvas=expand_canvas, cancel=cancel,
        )
    def render(self, *, cancel: CancelToken | None = None) -> Output:
        """Freeze one complete scene for repeated publication."""
        return self._owner.render(cancel=cancel)

    def render_with_results(self, *, cancel: CancelToken | None = None) -> RenderWithResults:
        """Freeze the figure and retain its scientific values from the same preparation."""
        return self._owner.render_with_results(cancel=cancel)

    def draw_to(self, device: PublicationDevice, *, cancel: CancelToken | None = None) -> Output:
        return _native._draw_to(self._owner, device, cancel=cancel)

    def pixels(
        self, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer:
        return _native._pixels(
            self._owner, dpi=dpi, width=width, height=height, scale=scale,
            pixel_format=pixel_format, row_order=row_order, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def pixels_into(
        self, dst: object, *, width: int | None = None, height: int | None = None,
        stride: int | None = None, dpi: float | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None:
        _native._pixels_into(
            self._owner, dst, width=width, height=height, stride=stride,
            dpi=dpi, scale=scale, pixel_format=pixel_format,
            row_order=row_order, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def png(
        self,
        path: PathInput,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        return self._owner.png(
            path, dpi=dpi, width=width, height=height, scale=scale,
            compression=compression, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def png_preview(
        self, path: PathInput, *,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        return self._owner.png_preview(
            path, region=region, pad=pad, transparent=transparent, matte=matte, cancel=cancel,
        )

    def add(
        self: _H,
        content: Layer | Element | Sequence[Element] | Path2D | Polygon | MultiPolygon | Geometry2D | DrawnElement,
        *,
        stat: Stat | None = None,
        weights: object | None = None,
        weight_kind: Literal["case", "frequency"] = "case",
        sampling_units: object | None = None,
        compare_key: object | None = None,
        data: object | None = None,
        x: object | None = None,
        y: object | None = None,
        group: object | None = None,
        hue: object | None = None,
        source_rows: object | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: object | None = None,
        split_row: object | None = None,
        split_column: object | None = None,
        source_view: _FacetAddress | PanelPath | None = None,
        x_axis: Literal["x", "top", "bottom"] | AxisRef | None = None,
        y_axis: Literal["y", "left", "right"] | AxisRef | None = None,
        order: LayerMoveTarget | None = None,
        before: _native.ElementRef | LayerSlot | int | None = None,
        after: _native.ElementRef | LayerSlot | int | None = None,
        domain: DomainUseValue | None = None,
        key: _LayerKey = cast(_LayerKey, _UNSET),
        clip: Literal["panel", "visible"] | DataClip | None = None,
        name: str | None = None,
    ) -> _H:
        """Append one layer. Elements supplied together share their data and computation."""
        def prepare() -> Layer | Element | Path2D | Polygon | MultiPolygon | Geometry2D | DrawnElement:
            supplied = (
                any(v is not None for v in (stat, data, x, y, group, hue, source_rows, weights, sampling_units, compare_key))
                or weight_kind != "case"
            )
            if isinstance(content, Sequence) or (isinstance(content, Element) and supplied):
                return Layer(
                    content, stat=stat, data=data, x=x, y=y, group=group,
                    hue=hue, source_rows=source_rows, weights=weights,
                    weight_kind=weight_kind, sampling_units=sampling_units,
                    compare_key=compare_key,
                )
            if supplied:
                raise TypeError("add() data and stat keywords require an Element or a sequence of Elements")
            return content

        self._owner.add_content(
            prepare,
            facet=facet,
            target=target,
            split=split,
            split_row=split_row,
            split_column=split_column,
            source_view=source_view,
            x_axis=x_axis,
            y_axis=y_axis,
            order=order,
            before=before,
            after=after,
            domain=domain,
            clip=clip,
            name=name,
            **_attachment_key(key),
        )
        return self

    @overload
    def pathtext(
        self: _P, path: Path2D | _native.ElementRef, text: TextInput, *,
        align: Literal["start", "center", "end"] = ..., at: float | _native.PathFraction | None = ...,
        part: int = ..., continue_parts: bool = ..., line_parts: Sequence[int] | None = ...,
        visible_only: bool = ..., reverse: bool = ..., normal_offset: float = ...,
        upright: bool = ..., bend: bool = ..., repeat_groups: bool = ..., gap: float | None = ...,
        transform: _native._TransformInput | None = ..., name: str | None = ...,
    ) -> _P: ...

    @overload
    def pathtext(
        self: _P, *, text: TextInput, data: _Track, x: _SingleColumn, y: _SingleColumn,
        align: Literal["start", "center", "end"] = ..., at: float | _native.PathFraction | None = ...,
        part: int = ..., continue_parts: bool = ..., line_parts: Sequence[int] | None = ...,
        visible_only: bool = ..., reverse: bool = ..., normal_offset: float = ...,
        upright: bool = ..., bend: bool = ...,
        transform: _native._TransformInput | None = ..., name: str | None = ...,
    ) -> _P: ...

    def pathtext(
        self: _P, path: Path2D | _native.ElementRef | None = None,
        text: TextInput = cast(TextInput, _UNSET), *,
        data: _Track | None = None, x: _SingleColumn | None = None, y: _SingleColumn | None = None,
        align: Literal["start", "center", "end"] = "start", at: float | _native.PathFraction | None = None,
        part: int = 0, continue_parts: bool = False, line_parts: Sequence[int] | None = None,
        visible_only: bool = False, reverse: bool = False, normal_offset: float = 0.0,
        upright: bool = False, bend: bool = False, repeat_groups: bool = False, gap: float | None = None,
        transform: _native._TransformInput | None = None, name: str | None = None,
    ) -> _P:
        """Place text along a path, a live reference or an independent data/x/y track.

        Pass a Text with layout instructions for fitting and overflow. Distances
        are in CSS pixels; use text.PathFraction for a relative anchor.
        Set bend=True to curve outlines continuously instead of rotating rigid units.
        """
        def prepare() -> Layer | Element:
            if text is _UNSET:
                raise TypeError("pathtext requires text")
            if path is None:
                if data is None or x is None or y is None:
                    raise TypeError("pathtext requires a path or all of data, x and y")
                for field in (x, y):
                    if type(field) is bool or not issubclass(type(field), (str, Integral, ColumnSelector)):
                        raise TypeError("pathtext x and y must each select a column of data")
            elif data is not None or x is not None or y is not None:
                raise TypeError("pathtext cannot combine a path with data, x or y")
            label = Element.pathtext(
                "layer_xy" if path is None else path, text,
                align=align, at=at, part=part, continue_parts=continue_parts, line_parts=line_parts,
                visible_only=visible_only, reverse=reverse, normal_offset=normal_offset,
                upright=upright, bend=bend, repeat_groups=repeat_groups, gap=gap, transform=transform,
            )
            return Layer(label, data=data, x=x, y=y) if path is None else label

        self._owner.add_content(prepare, name=name)
        return self

    def overlay(
        self: _H,
        other: Plot,
        *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: object | None = None,
        split_row: object | None = None,
        split_column: object | None = None,
        source_view: _FacetAddress | PanelPath | None = None,
        x_axis: Literal["x", "top", "bottom"] | AxisRef | None = None,
        y_axis: Literal["y", "left", "right"] | AxisRef | None = None,
        order: LayerMoveTarget | None = None,
        before: _native.ElementRef | LayerSlot | int | None = None,
        after: _native.ElementRef | LayerSlot | int | None = None,
        domain: DomainUseValue | None = None,
        key: _LayerKey = cast(_LayerKey, _UNSET),
        clip: Literal["panel", "visible"] | DataClip | None = None,
        name: str | None = None,
    ) -> _H:
        """Overlay another exact scientific plot onto this plot with raw-key targeting."""
        if not isinstance(other, Plot):
            raise TypeError("overlay() expects a Plot instance")
        self._owner.overlay_plot(
            other._owner,
            facet=facet,
            target=target,
            split=split,
            split_row=split_row,
            split_column=split_column,
            source_view=source_view,
            x_axis=x_axis,
            y_axis=y_axis,
            order=order,
            before=before,
            after=after,
            domain=domain,
            clip=clip,
            name=name,
            **_attachment_key(key),
        )
        return self

    def as_drawing(self) -> Drawing:
        """Convert a copy of this exact plot into a general Drawing keeping its primary layer."""
        return Drawing._from_owner(self._owner.as_drawing())

    def point_shape(
        self: _H,
        shape: _ShapeEdit,
    ) -> _H:
        """Set the primary marker shape (including custom Path2D markers)."""
        self._owner.set_point_shape(shape)
        return self

    def point_outline(self: _H, stroke: Stroke | Literal[False] | None) -> _H:
        """Set, disable (`False`), or reset (`None`) the primary marker outline stroke."""
        self._owner.set_point_outline_stroke(stroke)
        return self

    def primary_path_effects(self: _H, effects: Sequence[PathEffect]) -> _H:
        """Set pass-major PathEffect passes on the primary data marks."""
        self._owner.set_primary_path_effects(effects)
        return self


_BarSelf = TypeVar("_BarSelf", bound="_ScaleBar")


class _ScaleBar:
    __slots__ = ()

    def scale_bar(
        self: _BarSelf,
        length: float | Quantity,
        *,
        unit: Unit | str | None = None,
        anchor: Literal["bottom_left", "bottom_right", "top_left", "top_right"] = "bottom_left",
        axis: Literal["x"] = "x",
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _BarSelf:
        """Add a local x distance. Bare lengths capture the fixed target or unique source.

        With x in km, scale_bar(5).x_target_unit("m") keeps a 5 km bar.
        Use a Quantity or unit= for a length independent of the current target.
        """
        cast(Any, self)._owner.scale_bar(
            length, unit=unit, anchor=anchor, axis=axis, facet=facet, target=target
        )
        return self


class _NumericX(_Handle, _ScaleBar):
    __slots__ = ()

    def x_unit(self: _H, unit: Unit | str | None) -> _H:
        """Declare the source unit of bare x values. None preserves column metadata."""
        self._owner.x_unit(unit)
        return self

    def get_x_unit(self) -> Unit | None:
        return self._owner.get_x_unit()

    def get_x_unit_declaration(self) -> str | None:
        return self._owner.get_x_unit_declaration()

    def x_target_unit(
        self: _H, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = None,
    ) -> _H:
        """Choose the x display unit. None restores inference.

        Limits set as 0–20 in mm display as 0–2 in cm. Bare limits set
        after choosing cm are interpreted in cm. An explicit equivalency
        requires a fixed unit. Omitting it clears the previous relation.
        """
        self._owner.x_target_unit(unit, equivalency=equivalency)
        return self

    def get_x_equivalency(self) -> Equivalency | None:
        return self._owner.get_x_equivalency()

    def get_x_target_unit(self) -> UnitTarget | None:
        return self._owner.get_x_target_unit()

    def get_x_physical_limits(self) -> tuple[tuple[float, Unit | None], tuple[float, Unit | None]] | None:
        """Return the original endpoints and their captured units."""
        return self._owner.get_x_physical_limits()

    def x_limits(self: _H, minimum: AxisValueInput | Quantity, maximum: AxisValueInput | Quantity) -> _H:
        """Capture bare limits in the current fixed target or source unit, or supply Quantity endpoints."""
        self._owner.x_limits(minimum, maximum)
        return self

    @overload
    def x_ticks(self: _H, ticks: ExactTicks) -> _H: ...

    @overload
    def x_ticks(self: _H, ticks: list[_Tick]) -> _H: ...

    def x_ticks(self: _H, ticks: ExactTicks | list[_Tick]) -> _H:
        self._owner.x_ticks(ticks)
        return self

    def x_tick_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on major X ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (parsed via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.x_tick_format(format)
        return self

    def get_x_tick_generation(self) -> TickGeneration | TimeTicks:
        return self._owner.get_x_tick_generation()

    def x_tick_generation(self: _H, generation: TickGeneration | TimeTicks) -> _H:
        self._owner.x_tick_generation(generation)
        return self

    def x_scale(self: _H, scale: Literal["linear", "log10", "logit"] | AxisScale) -> _H:
        self._owner.x_scale(scale)
        return self

    def x_reversed(self: _H, reversed: bool = True) -> _H:
        self._owner.x_reversed(reversed)
        return self

    def x_breaks(self: _H, breaks: Sequence[AxisInterval]) -> _H:
        self._owner.x_breaks(breaks)
        return self

    def x_minor_ticks(self: _H, minor: MinorTicks) -> _H:
        self._owner.x_minor_ticks(minor)
        return self

    def x_minor_tick_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on minor X ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (parsed via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.x_minor_tick_format(format)
        return self


class _NumericY(_Handle):
    __slots__ = ()

    def y_unit(self: _H, unit: Unit | str | None) -> _H:
        """Declare the source unit of bare y values. None preserves column metadata."""
        self._owner.y_unit(unit)
        return self

    def get_y_unit(self) -> Unit | None:
        return self._owner.get_y_unit()

    def get_y_unit_declaration(self) -> str | None:
        return self._owner.get_y_unit_declaration()

    def y_target_unit(
        self: _H, unit: UnitTarget | Unit | str | None, *, equivalency: Equivalency | None = None,
    ) -> _H:
        """Choose the y display unit. None restores inference.

        Limits set as 0–20 in mm display as 0–2 in cm. Bare limits set
        after choosing cm are interpreted in cm. An explicit equivalency
        requires a fixed unit. Omitting it clears the previous relation.
        """
        self._owner.y_target_unit(unit, equivalency=equivalency)
        return self

    def get_y_equivalency(self) -> Equivalency | None:
        return self._owner.get_y_equivalency()

    def get_y_target_unit(self) -> UnitTarget | None:
        return self._owner.get_y_target_unit()

    def get_y_physical_limits(self) -> tuple[tuple[float, Unit | None], tuple[float, Unit | None]] | None:
        """Return the original endpoints and their captured units."""
        return self._owner.get_y_physical_limits()

    def y_limits(self: _H, minimum: AxisValueInput | Quantity, maximum: AxisValueInput | Quantity) -> _H:
        """Capture bare limits in the current fixed target or source unit, or supply Quantity endpoints."""
        self._owner.y_limits(minimum, maximum)
        return self

    @overload
    def y_ticks(self: _H, ticks: ExactTicks) -> _H: ...

    @overload
    def y_ticks(self: _H, ticks: list[_Tick]) -> _H: ...

    def y_ticks(self: _H, ticks: ExactTicks | list[_Tick]) -> _H:
        self._owner.y_ticks(ticks)
        return self

    def y_tick_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on major Y ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (parsed via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.y_tick_format(format)
        return self

    def get_y_tick_generation(self) -> TickGeneration | TimeTicks:
        return self._owner.get_y_tick_generation()

    def y_tick_generation(self: _H, generation: TickGeneration | TimeTicks) -> _H:
        self._owner.y_tick_generation(generation)
        return self

    def y_scale(self: _H, scale: Literal["linear", "log10", "logit"] | AxisScale) -> _H:
        self._owner.y_scale(scale)
        return self

    def y_reversed(self: _H, reversed: bool = True) -> _H:
        self._owner.y_reversed(reversed)
        return self

    def y_breaks(self: _H, breaks: Sequence[AxisInterval]) -> _H:
        self._owner.y_breaks(breaks)
        return self

    def y_minor_ticks(self: _H, minor: MinorTicks) -> _H:
        self._owner.y_minor_ticks(minor)
        return self

    def y_minor_tick_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on minor Y ticks.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (parsed via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.y_minor_tick_format(format)
        return self


def _apply_wide(
    owner: _native._PlotOwner, method: str, values: object, *tail: object,
) -> None:
    if not isinstance(values, Wide):
        getattr(owner, method)(values, *tail)
    elif values._mode == "cells":
        getattr(owner, method + "_cells")(values._value, *tail)
    elif method == "source_rows":
        raise TypeError("source row IDs require actual unique members, not generated columns")
    else:
        name = (
            "facet_columns_" + method.removeprefix("facet_")
            if method.startswith("facet_") else method + "_columns"
        )
        getattr(owner, name)(*tail)


class _StatResult(_Handle):
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> StatResult:
        """Prepare the actual statistical fields without rendering."""
        return cast(StatResult, self._owner.stat_result(panel=panel, cancel=cancel))


class _Hue(_Handle):
    __slots__ = ()

    def hue(self: _H, values: _DiscreteKeyInput | Wide[_DiscreteKeyInput]) -> _H:
        _apply_wide(self._owner, "hue", values)
        return self


class _Group(_Handle):
    __slots__ = ()

    def group(self: _H, values: _DiscreteKeyInput | Wide[_DiscreteKeyInput]) -> _H:
        _apply_wide(self._owner, "group", values)
        return self


class _SeriesRole(_Handle):
    __slots__ = ()

    def series(self: _H, values: _CategoryInput | Wide[_CategoryInput]) -> _H:
        _apply_wide(self._owner, "series", values)
        return self


class _PanelThemes(_Handle):
    __slots__ = ()

    def theme_in(
        self: _H, theme: Theme | None, *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _H:
        self._owner.theme_in(theme, facet=facet, target=target)
        return self

    def get_theme_in(self, path: PanelPath) -> Theme | None:
        if not isinstance(path, PanelPath):
            raise TypeError("get_theme_in() expects a PanelPath")
        return self._owner.get_theme_in(path)


class _Facet(_PanelThemes):
    __slots__ = ()

    def map_facets(
        self, draw: _Draw, *, draw_options: Mapping[str, object] | None = None,
    ) -> Faceted:
        """Draw a new root from the current row split and captured observations."""
        return Faceted._from_owner(self._owner.map_facets(lambda: _draw_parts(draw, draw_options)))

    def facet_row(self: _H, values: _CategoryInput | Wide[_CategoryInput]) -> _H:
        _apply_wide(self._owner, "facet_row", values)
        return self

    def facet_column(self: _H, values: _CategoryInput | Wide[_CategoryInput]) -> _H:
        _apply_wide(self._owner, "facet_column", values)
        return self

    def facet_grid(
        self: _H, row: _CategoryInput | Wide[_CategoryInput],
        column: _CategoryInput | Wide[_CategoryInput],
    ) -> _H:
        row_mode = row._mode if isinstance(row, Wide) else "rows"
        column_mode = column._mode if isinstance(column, Wide) else "rows"
        row_values = row._value if isinstance(row, Wide) else row
        column_values = column._value if isinstance(column, Wide) else column
        if row_mode == "columns" and column_mode == "columns":
            raise TypeError("both facet axes cannot use the same generated column identity")
        if row_mode == "columns":
            if column_mode == "cells":
                self._owner.facet_grid_columns_row_cells(column_values)
            else:
                self._owner.facet_grid_columns_row(column_values)
        elif column_mode == "columns":
            if row_mode == "cells":
                self._owner.facet_grid_columns_column_cells(row_values)
            else:
                self._owner.facet_grid_columns_column(row_values)
        elif row_mode == "cells" and column_mode == "cells":
            self._owner.facet_grid_cells(row_values, column_values)
        elif row_mode == "cells":
            self._owner.facet_grid_row_cells(row_values, column_values)
        elif column_mode == "cells":
            self._owner.facet_grid_column_cells(row_values, column_values)
        else:
            self._owner.facet_grid(row_values, column_values)
        return self

    def facet_wrap(self: _H, values: _CategoryInput | Wide[_CategoryInput], columns: int) -> _H:
        _apply_wide(self._owner, "facet_wrap", values, columns)
        return self

    def facet_empty(self: _H, mode: Literal["drop", "keep"]) -> _H:
        """Keep or omit unobserved intersections of existing grid levels."""
        self._owner.facet_empty(mode)
        return self

    def get_facet_empty(self) -> Literal["drop", "keep"]:
        return self._owner.get_facet_empty()

    def facet_scales(self: _H, scales: Literal["fixed", "free_x", "free_y", "free"]) -> _H:
        self._owner.facet_scales(scales)
        return self

    def facet_space(
        self: _H,
        space: Literal["equal", "by_x_span", "by_y_span", "by_both"],
    ) -> _H:
        self._owner.facet_space(space)
        return self

    def get_facet_space(self) -> Literal["equal", "by_x_span", "by_y_span", "by_both"]:
        return self._owner.get_facet_space()

    def facet_axes(
        self: _H,
        mode: Literal["all", "outer"],
        labels: Literal["all", "outer"] | None = None,
    ) -> _H:
        self._owner.facet_axes(mode, labels=labels)
        return self

    def select_panels(
        self, *,
        row: _FacetLevel | None = None,
        column: _FacetLevel | None = None,
        margins: bool = True,
    ) -> PanelSelection:
        return self._owner.select_panels(row=row, column=column, margins=margins)

    def facet_order(
        self: _H, *,
        rows: Iterable[_FacetLevel] | None = None,
        columns: Iterable[_FacetLevel] | None = None,
    ) -> _H:
        self._owner.facet_order(rows=rows, columns=columns)
        return self

    def facet_row_text_layout(self: _H, layout: TextLayout) -> _H:
        self._owner.facet_row_text_layout(layout)
        return self

    def facet_column_text_layout(self: _H, layout: TextLayout) -> _H:
        self._owner.facet_column_text_layout(layout)
        return self


class _SeriesKey(_Handle):
    __slots__ = ()

    def series_key(self: _H, key: _LayerKey) -> _H:
        """Label this whole series, hide its entry with False, or restore Auto with None."""
        self._owner.series_key(key)
        return self

    def get_series_key(self) -> Text | Literal[False] | None:
        return self._owner.get_series_key()


_GuideSelf = TypeVar("_GuideSelf", bound="_Guides")


class _Guides:
    __slots__ = ()

    def guide_horizontal(
        self: _GuideSelf, y: float | Quantity, *, color: _ColorInput | None = None, width: float | None = None,
        pattern: Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _GuideSelf:
        """Add a horizontal reference line at ``y``.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        cast(Any, self)._owner.guide_horizontal(y, color, width, pattern, alpha, range_effect, facet, target)
        return self

    def guide_vertical(
        self: _GuideSelf, x: float | Quantity, *, color: _ColorInput | None = None, width: float | None = None,
        pattern: Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _GuideSelf:
        """Add a vertical reference line at ``x``.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        cast(Any, self)._owner.guide_vertical(x, color, width, pattern, alpha, range_effect, facet, target)
        return self

    def guide_segment(
        self: _GuideSelf, x_start: float | Quantity, y_start: float | Quantity, x_end: float | Quantity, y_end: float | Quantity,
        *, color: _ColorInput | None = None, width: float | None = None,
        pattern: Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _GuideSelf:
        """Add a finite reference segment from ``(x_start, y_start)`` to ``(x_end, y_end)``.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        cast(Any, self)._owner.guide_segment(
            x_start, y_start, x_end, y_end, color, width, pattern, alpha, range_effect, facet, target
        )
        return self

    def guide_line(
        self: _GuideSelf,
        anchor: tuple[float | Quantity, float | Quantity],
        second: tuple[float | Quantity, float | Quantity] | None = None,
        *,
        slope: float | None = None,
        direction: tuple[float | Quantity, float | Quantity] | None = None,
        space: Literal["data", "projected"] | None = None,
        color: _ColorInput | None = None,
        width: float | None = None,
        pattern: Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _GuideSelf:
        """Add an infinite reference line through ``anchor``.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        cast(Any, self)._owner.guide_line(
            anchor, second, slope, direction, space, color, width, pattern,
            alpha, range_effect, facet, target,
        )
        return self

    def guide_x_band(
        self: _GuideSelf,
        lower: float | Quantity,
        upper: float | Quantity,
        *,
        fill: _ColorInput | None = None,
        color: _ColorInput | None = None,
        width: float | None = None,
        pattern: Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _GuideSelf:
        """Add a vertical shaded reference band spanning ``[lower, upper]`` on X.

        ``fill`` and ``color`` accept ``Color``, ``OpaqueColor``, ASCII hex
        ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced named color (``css:``,
        ``xkcd:``, ``crayon:``).
        """
        cast(Any, self)._owner.guide_x_band(
            lower, upper, fill, color, width, pattern, alpha, range_effect, facet, target,
        )
        return self

    def guide_y_band(
        self: _GuideSelf,
        lower: float | Quantity,
        upper: float | Quantity,
        *,
        fill: _ColorInput | None = None,
        color: _ColorInput | None = None,
        width: float | None = None,
        pattern: Literal["solid", "short_dash", "medium_dash", "dashed"] | None = None,
        alpha: float | None = None,
        range_effect: Literal["exclude", "include"] | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _GuideSelf:
        """Add a horizontal shaded reference band spanning ``[lower, upper]`` on Y.

        ``fill`` and ``color`` accept ``Color``, ``OpaqueColor``, ASCII hex
        ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced named color (``css:``,
        ``xkcd:``, ``crayon:``).
        """
        cast(Any, self)._owner.guide_y_band(
            lower, upper, fill, color, width, pattern, alpha, range_effect, facet, target,
        )
        return self


_AnnotationSelf = TypeVar("_AnnotationSelf", bound="_Annotations")


class _Annotations:
    __slots__ = ()

    def panel_tag(
        self: _AnnotationSelf, text: TextInput, *,
        corner: Literal["top_left", "top_right", "bottom_left", "bottom_right"] = "top_left",
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> _AnnotationSelf:
        """Attach an explicit identifier to the selected panel corner."""
        note = _native.PlotTextAnnotation(TextPosition.corner(corner), text, facet=facet, target=target)
        return self.text_annotation(note._as_panel_tag())

    @overload
    def text_annotation(self: _AnnotationSelf, position: _native.PlotTextAnnotation) -> _AnnotationSelf: ...

    @overload
    def text_annotation(
        self: _AnnotationSelf, position: TextPosition, text: TextInput, *,
        facet: _FacetAddress | None = ...,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = ...,
        style: TextTheme | None = ..., layout: TextLayout | None = ...,
    ) -> _AnnotationSelf: ...

    def text_annotation(
        self: _AnnotationSelf, position: TextPosition | _native.PlotTextAnnotation,
        text: TextInput = cast(TextInput, _UNSET), *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _AnnotationSelf:
        cast(Any, self)._owner.text_annotation(position, text, style, layout, _UNSET, facet, target)
        return self


class _Outline(_Handle):
    __slots__ = ()

    def hide_point_outline(self: _H) -> _H:
        self._owner.hide_point_outline()
        return self


class _NativeScale(_Handle):
    __slots__ = ()

    def native_scale(self: _H, enabled: bool) -> _H:
        """Place groups at measured or temporal positions. Strings stay categorical."""
        self._owner.native_scale(enabled)
        return self

    def get_native_scale(self) -> bool:
        """Return the declared setting, independent of the input column type."""
        return self._owner.get_native_scale()


class _CategoryOrder(_Handle):
    __slots__ = ()

    def category_order(self: _H, order: _Order) -> _H:
        self._owner.category_order(order)
        return self


class _ZeroLine(_Handle):
    __slots__ = ()

    def zero_line(self: _H) -> _H:
        self._owner.zero_line()
        return self


class _Gaps(_Handle):
    __slots__ = ()

    def gaps(self, policy: _GapPolicy) -> Self:
        self._owner.gaps(policy)
        return self

    def get_gaps(self) -> _GapPolicy:
        return self._owner.get_gaps()


class _Markers(_Handle):
    __slots__ = ()

    def markers_at(
        self, selection: _native.IntervalSelection | Sequence[int] | _Slice | int | None = None, /, *,
        every: int | None = None, start: int | None = None,
        slice: _Slice | tuple[int, int, int] | None = None,
        indices: Sequence[int] | None = None, mask: _BooleanColumnInput | None = None,
        source_rows: Sequence[int] | None = None, distance: float | None = None,
        by: Literal["series"] | None = None,
    ) -> Self:
        """Select primary vertices by source slot, ID, mask, stride or projected CSS distance."""
        rules: list[tuple[str, object]] = [
            ("selection", selection), ("every", every), ("slice", slice),
            ("indices", indices), ("mask", mask), ("source_rows", source_rows),
            ("distance", distance),
        ]
        selected = [(name, arg) for name, arg in rules if arg is not None]
        if len(selected) > 1:
            raise TypeError("markers_at requires one rule at a time")
        rule, value = selected[0] if selected else ("clear", None)
        if selection is not None and not isinstance(selection, _native.IntervalSelection):
            if isinstance(selection, int):
                rule, every = "every", selection
            elif isinstance(selection, _Slice):
                rule, slice = "slice", selection
            elif all(isinstance(v, bool) for v in selection) and len(selection):
                rule = "mask"
            else:
                rule, indices = "indices", selection
        if start is not None and rule != "every":
            raise TypeError("markers_at start requires every")
        if by is not None and (by != "series" or rule not in ("indices", "slice", "every")):
            raise ValueError("markers_at by='series' requires a positional rule")
        def slot(item: object) -> int:
            if isinstance(item, bool) or not isinstance(item, Integral) or item < 0:
                raise ValueError(f"markers_at requires nonnegative integer slots, got {item!r}")
            return int(item)

        if every is not None:
            value = slot(every), slot(0 if start is None else start)
        elif slice is not None:
            if isinstance(slice, _Slice):
                first = slot(0 if slice.start is None else slice.start)
                step = slot(1 if slice.step is None else slice.step)
                if slice.stop is None:
                    rule, value = "every", (step, first)
                else:
                    value = first, slot(slice.stop), step
            else:
                value = tuple(slot(i) for i in slice)
        elif indices is not None or source_rows is not None:
            value = tuple(slot(i) for i in (indices if indices is not None else cast(Sequence[int], source_rows)))
        self._owner.markers_at(rule, value, by == "series")
        return self

    def get_markers_at(self) -> _native.IntervalSelection | float | None:
        """Return the source rule or projected spacing, independent of visibility."""
        return self._owner.get_markers_at()

    def show_markers(self: _H, visible: bool) -> _H:
        self._owner.show_markers(visible)
        return self


class _CategoricalScale(_Handle):
    __slots__ = ()

    def categorical_color_scale(
        self: _H,
        scale: CategoricalColorScale | QualitativePalette | CategoricalColorMap,
    ) -> _H:
        """Set the categorical color scale.

        Accepts ``CategoricalColorScale``, ``QualitativePalette`` (wrapped via
        ``CategoricalColorScale.from_palette(...)``), or ``CategoricalColorMap``
        (wrapped via ``CategoricalColorScale.from_map(...)``).
        """
        self._owner.categorical_color_scale(scale)
        return self


class _ContinuousColor(_Handle):
    __slots__ = ()

    def color_range(
        self: _H,
        rule: Literal["auto", "robust", "quantiles"] | ColorRange = "auto",
        *,
        quantiles: tuple[float, float] | None = None,
        lower: float | None = None,
        upper: float | None = None,
    ) -> _H:
        """Set automatic color limits or pin either endpoint in the scale unit.

        Robust limits use the 2nd and 98th percentiles of the active sample.
        Pass ``"quantiles"`` and a probability pair for other percentiles.
        """
        if isinstance(rule, ColorRange):
            if quantiles is not None or lower is not None or upper is not None:
                raise ValueError("a complete ColorRange takes no additional bounds")
            policy = rule
        else:
            policy = ColorRange(rule, quantiles=quantiles, lower=lower, upper=upper)
        self._owner.color_range(policy)
        return self

    def get_color_range(self) -> ColorRange:
        """Return the declared rule and fixed endpoints before training."""
        return self._owner.get_color_range()

    def continuous_color_scale(
        self: _H,
        scale: ContinuousColorScale | SequentialGradient,
    ) -> _H:
        """Set the continuous color scale.

        Accepts ``ContinuousColorScale`` or ``SequentialGradient`` (wrapped via
        ``ContinuousColorScale.sequential(gradient=...)``). For a
        ``DivergingGradient``, construct ``ContinuousColorScale.diverging(center,
        gradient=...)`` explicitly.
        """
        self._owner.continuous_color_scale(scale)
        return self

    def color_label_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on colorbar tick labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (parsed via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.color_label_format(format)
        return self

    def get_color_label(self) -> Text | None:
        return self._owner.get_color_label()

    def color_label(
        self: _H, text: TextInput | None, *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> _H:
        if text is None:
            from .text import TextLayout as _RuntimeTextLayout, TextVisibility

            if layout is _UNSET:
                current = self._owner.get_color_label()
                layout = current.layout if current is not None else None
            hidden = (layout if layout is not None else _RuntimeTextLayout()).copy_with(
                visibility=TextVisibility.hidden()
            )
            self._owner.color_label(Text(""), style, hidden, _UNSET)
        else:
            self._owner.color_label(text, style, layout, _UNSET)
        return self

    def clear_color_label_style(self: _H) -> _H:
        self._owner.clear_color_label_style()
        return self

    def clear_color_label_layout(self: _H) -> _H:
        self._owner.clear_color_label_layout()
        return self


class _RawOverlay(_Handle):
    __slots__ = ()

    def raw_overlay(self: _H, overlay: Literal["hidden", "points", "jittered"]) -> _H:
        self._owner.raw_overlay(overlay)
        return self


class _SignificanceStyle(_Handle):
    __slots__ = ()

    def significance_mark_style(self: _H, style: SignificanceMarkStyle) -> _H:
        self._owner.significance_mark_style(style)
        return self

    def significance_text_layout(self: _H, layout: TextLayout) -> _H:
        self._owner.significance_text_layout(layout)
        return self


class _EstimateDetails(_Handle):
    __slots__ = ()

    def estimate_detail_text_layout(self: _H, layout: TextLayout) -> _H:
        self._owner.estimate_detail_text_layout(layout)
        return self


class _CategoricalX(_Handle):
    __slots__ = ()

    def x_category_labels(
        self: _H, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none"
    ) -> _H:
        self._owner.x_category_labels(every=every, offset=offset, endpoints=endpoints)
        return self


class _CategoricalY(_Handle):
    __slots__ = ()

    def y_category_labels(
        self: _H, *, every: int = 1, offset: int = 0, endpoints: _Endpoints = "none"
    ) -> _H:
        self._owner.y_category_labels(every=every, offset=offset, endpoints=endpoints)
        return self


class _IntervalSelection(_Handle):
    __slots__ = ()

    def interval_selection(
        self: _H, selection: _native.IntervalSelection | None = None, /, *,
        every: int | None = None, start: int | None = None,
        slice: _Slice | tuple[int, int, int] | None = None,
        indices: Sequence[int] | None = None, mask: _BooleanColumnInput | None = None,
        source_rows: Sequence[int] | None = None,
        cells: Sequence[GroupKey | RawKey | tuple[RawKey, ...]] | None = None,
        center: tuple[float, float] | None = None,
        intersects: tuple[float, float] | None = None,
        by: Literal["series"] | None = None,
        domain: Literal["full", "drawn"] = "full",
    ) -> _H:
        """Select interval strokes by original slot, ID, cell or input coordinate.

        A true mask entry draws an arm. Only domain="drawn" removes omitted
        endpoints from automatic limits. Pass None to restore all arms.
        """
        rules: list[tuple[str, object]] = [
            ("selection", selection), ("every", every), ("slice", slice),
            ("indices", indices), ("mask", mask), ("source_rows", source_rows),
            ("cells", cells), ("center", center), ("intersects", intersects),
        ]
        selected = [(name, arg) for name, arg in rules if arg is not None]
        if len(selected) > 1:
            raise TypeError("interval_selection requires one rule at a time")
        rule, value = selected[0] if selected else ("clear", None)
        if start is not None and rule != "every":
            raise TypeError("interval_selection start requires every")
        if by not in (None, "series") or domain not in ("full", "drawn"):
            raise ValueError("interval_selection accepts by='series' and domain='full' or 'drawn'")
        if rule in ("clear", "selection") and (by is not None or domain != "full"):
            raise TypeError("interval_selection modifiers require an explicit rule")

        def slot(item: object) -> int:
            if isinstance(item, bool) or not isinstance(item, Integral) or item < 0:
                raise ValueError(f"interval_selection requires nonnegative integer slots, got {item!r}")
            return int(item)

        if every is not None:
            value = slot(every), slot(0 if start is None else start)
        elif slice is not None:
            if isinstance(slice, _Slice):
                first = slot(0 if slice.start is None else slice.start)
                step = slot(1 if slice.step is None else slice.step)
                if slice.stop is None:
                    rule, value = "every", (step, first)
                else:
                    value = first, slot(slice.stop), step
            else:
                value = tuple(slot(i) for i in slice)
        elif indices is not None or source_rows is not None:
            value = tuple(slot(i) for i in (indices if indices is not None else cast(Sequence[int], source_rows)))
        elif cells is not None:
            value = tuple(cells)
        self._owner.interval_selection(rule, value, by == "series", domain == "drawn")
        return self

    def get_interval_selection(self) -> _native.IntervalSelection | None:
        """Return the declared rule and any captured mask."""
        return self._owner.get_interval_selection()


class _EstimateStatusMethods(_Handle):
    __slots__ = ()

    def estimate_status(
        self: _H, values: list[_EstimateStatus] | tuple[_EstimateStatus, ...],
    ) -> _H:
        self._owner.estimate_status(values)
        return self

    def estimate_status_boolean(self: _H, values: _BooleanColumnInput) -> _H:
        self._owner.estimate_status_boolean(values)
        return self

    def estimate_status_categorical(
        self: _H, values: _CategoryInput, mapping: _StatusMapping,
    ) -> _H:
        self._owner.estimate_status_categorical(values, mapping)
        return self

    def with_estimate_status(self: _H, binding: _native.EstimateStatusBinding) -> _H:
        self._owner.with_estimate_status(binding)
        return self

    def get_estimate_status(self) -> _native.EstimateStatusBinding | None:
        return self._owner.get_estimate_status()


def _apply_alpha(
    owner: _native._PlotOwner, target: Literal["point", "line", "fill"],
    value: object, fixed: object, single: object,
    linear: object, log10: object, threshold: object, continuous: object,
    categories: object,
) -> None:
    if sum(item is not _UNSET for item in (value, fixed, single)) != 1:
        raise TypeError("supply exactly one of an alpha input, fixed= or single=")
    maps = (linear, log10, threshold, continuous, categories)
    mapping_count = sum(item is not _UNSET for item in maps)
    if mapping_count > 1:
        raise TypeError("supply at most one alpha mapping")
    method = target + "_alpha"
    scope = ""
    if fixed is not _UNSET:
        if mapping_count:
            raise TypeError("fixed alpha does not accept a mapping")
        value = Alpha.fixed(cast(float, fixed))
    elif single is not _UNSET:
        if isinstance(single, AlphaValues):
            value = Alpha.single(single)
        else:
            scope = "_single"
            value = single
            if value is None or isinstance(value, (Wide, Alpha)):
                raise TypeError("single= requires one actual bound alpha variable")
    elif value is None:
        value = Alpha.theme()
    elif isinstance(value, AlphaValues):
        value = Alpha.observations(value)

    independent = False
    source = _UNSET
    keys: tuple[object, ...] = ()
    if isinstance(value, Alpha):
        declaration = value._declaration
        if isinstance(declaration, _native._AlphaEncoding):
            if mapping_count:
                raise TypeError("an already materialized alpha encoding does not accept a mapping")
            getattr(owner, method + "_encoding")(declaration)
            return
        if declaration.scope == "bins" and target != "fill":
            raise TypeError("alpha bins belong to the Histogram fill target")
        scope = "_" + declaration.scope
        source = declaration.source
        independent = source is not _UNSET
        keys = declaration.keys
        value = declaration.value
    elif isinstance(value, Wide):
        if value._mode != "cells":
            raise TypeError("generated column alpha uses Alpha.columns(...)")
        scope = "_cells"
        value = value._value

    args = (value, *keys)
    suffix = scope
    if categories is not _UNSET:
        suffix += "_map_categories"
        args = (*args, categories)
    elif mapping_count:
        suffix += "_map"
        args = (*args, linear, log10, threshold, continuous, _UNSET)
    if independent:
        suffix += "_from_data"
        args = (source, *args)
    getattr(owner, method + suffix)(*args)


class _PointAlpha(_Handle):
    __slots__ = ()

    def point_alpha_label_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on point-alpha legend labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.point_alpha_label_format(format)
        return self

    @overload
    def point_alpha(self: _H, input: _AlphaInput | Wide[_AlphaInput] | Alpha | AlphaValues | None) -> _H: ...

    @overload
    def point_alpha(self: _H, *, fixed: float) -> _H: ...

    @overload
    def point_alpha(self: _H, *, single: _AlphaInput | AlphaValues) -> _H: ...

    @overload
    def point_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, linear: _AlphaLinear) -> _H: ...

    @overload
    def point_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, log10: _AlphaLinear) -> _H: ...

    @overload
    def point_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, threshold: _AlphaThreshold) -> _H: ...

    @overload
    def point_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, continuous: _AlphaContinuous) -> _H: ...

    @overload
    def point_alpha(self: _H, *, single: _NumericInput, linear: _AlphaLinear) -> _H: ...

    @overload
    def point_alpha(self: _H, *, single: _NumericInput, log10: _AlphaLinear) -> _H: ...

    @overload
    def point_alpha(self: _H, *, single: _NumericInput, threshold: _AlphaThreshold) -> _H: ...

    @overload
    def point_alpha(self: _H, *, single: _NumericInput, continuous: _AlphaContinuous) -> _H: ...

    @overload
    def point_alpha(self: _H, input: _CategoryInput | Wide[_CategoryInput] | Alpha, *, categories: Callable[[str], float]) -> _H: ...

    @overload
    def point_alpha(self: _H, *, single: _CategoryInput, categories: Callable[[str], float]) -> _H: ...

    def point_alpha(
        self: _H,
        input: _AlphaInput | _NumericInput | _CategoryInput | Wide[_NumericInput] | Wide[_CategoryInput] | Alpha | AlphaValues | None =
            cast("_AlphaInput", _UNSET),
        *,
        fixed: float = cast(float, _UNSET),
        single: _AlphaInput | _NumericInput | _CategoryInput | AlphaValues = cast("_AlphaInput", _UNSET),
        linear: _AlphaLinear = cast("_AlphaLinear", _UNSET),
        log10: _AlphaLinear = cast("_AlphaLinear", _UNSET),
        threshold: _AlphaThreshold = cast("_AlphaThreshold", _UNSET),
        continuous: _AlphaContinuous = cast("_AlphaContinuous", _UNSET),
        categories: Callable[[str], float] = cast("Callable[[str], float]", _UNSET),
    ) -> _H:
        _apply_alpha(
            self._owner, "point", input, fixed, single,
            linear, log10, threshold, continuous, categories,
        )
        return self

    def get_point_alpha(self) -> Alpha:
        return Alpha(self._owner.get_point_alpha())


class _LineAlpha(_Handle):
    __slots__ = ()

    def line_alpha_label_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on line-alpha legend labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.line_alpha_label_format(format)
        return self

    @overload
    def line_alpha(self: _H, input: _AlphaInput | Wide[_AlphaInput] | Alpha | AlphaValues | None) -> _H: ...

    @overload
    def line_alpha(self: _H, *, fixed: float) -> _H: ...

    @overload
    def line_alpha(self: _H, *, single: _AlphaInput | AlphaValues) -> _H: ...

    @overload
    def line_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, linear: _AlphaLinear) -> _H: ...

    @overload
    def line_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, log10: _AlphaLinear) -> _H: ...

    @overload
    def line_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, threshold: _AlphaThreshold) -> _H: ...

    @overload
    def line_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, continuous: _AlphaContinuous) -> _H: ...

    @overload
    def line_alpha(self: _H, *, single: _NumericInput, linear: _AlphaLinear) -> _H: ...

    @overload
    def line_alpha(self: _H, *, single: _NumericInput, log10: _AlphaLinear) -> _H: ...

    @overload
    def line_alpha(self: _H, *, single: _NumericInput, threshold: _AlphaThreshold) -> _H: ...

    @overload
    def line_alpha(self: _H, *, single: _NumericInput, continuous: _AlphaContinuous) -> _H: ...

    @overload
    def line_alpha(self: _H, input: _CategoryInput | Wide[_CategoryInput] | Alpha, *, categories: Callable[[str], float]) -> _H: ...

    @overload
    def line_alpha(self: _H, *, single: _CategoryInput, categories: Callable[[str], float]) -> _H: ...

    def line_alpha(
        self: _H,
        input: _AlphaInput | _NumericInput | _CategoryInput | Wide[_NumericInput] | Wide[_CategoryInput] | Alpha | AlphaValues | None =
            cast("_AlphaInput", _UNSET),
        *,
        fixed: float = cast(float, _UNSET),
        single: _AlphaInput | _NumericInput | _CategoryInput | AlphaValues = cast("_AlphaInput", _UNSET),
        linear: _AlphaLinear = cast("_AlphaLinear", _UNSET),
        log10: _AlphaLinear = cast("_AlphaLinear", _UNSET),
        threshold: _AlphaThreshold = cast("_AlphaThreshold", _UNSET),
        continuous: _AlphaContinuous = cast("_AlphaContinuous", _UNSET),
        categories: Callable[[str], float] = cast("Callable[[str], float]", _UNSET),
    ) -> _H:
        _apply_alpha(
            self._owner, "line", input, fixed, single,
            linear, log10, threshold, continuous, categories,
        )
        return self

    def get_line_alpha(self) -> Alpha:
        return Alpha(self._owner.get_line_alpha())


class _FillAlpha(_Handle):
    __slots__ = ()

    def fill_alpha_label_format(self: _H, format: _NumericFormatInput | None) -> _H:
        """Set or clear numeric formatting on fill-alpha legend labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.fill_alpha_label_format(format)
        return self

    @overload
    def fill_alpha(self: _H, input: _AlphaInput | Wide[_AlphaInput] | Alpha | AlphaValues | None) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, fixed: float) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, single: _AlphaInput | AlphaValues) -> _H: ...

    @overload
    def fill_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, linear: _AlphaLinear) -> _H: ...

    @overload
    def fill_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, log10: _AlphaLinear) -> _H: ...

    @overload
    def fill_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, threshold: _AlphaThreshold) -> _H: ...

    @overload
    def fill_alpha(self: _H, input: _NumericInput | Wide[_NumericInput] | Alpha, *, continuous: _AlphaContinuous) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, single: _NumericInput, linear: _AlphaLinear) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, single: _NumericInput, log10: _AlphaLinear) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, single: _NumericInput, threshold: _AlphaThreshold) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, single: _NumericInput, continuous: _AlphaContinuous) -> _H: ...

    @overload
    def fill_alpha(self: _H, input: _CategoryInput | Wide[_CategoryInput] | Alpha, *, categories: Callable[[str], float]) -> _H: ...

    @overload
    def fill_alpha(self: _H, *, single: _CategoryInput, categories: Callable[[str], float]) -> _H: ...

    def fill_alpha(
        self: _H,
        input: _AlphaInput | _NumericInput | _CategoryInput | Wide[_NumericInput] | Wide[_CategoryInput] | Alpha | AlphaValues | None =
            cast("_AlphaInput", _UNSET),
        *,
        fixed: float = cast(float, _UNSET),
        single: _AlphaInput | _NumericInput | _CategoryInput | AlphaValues = cast("_AlphaInput", _UNSET),
        linear: _AlphaLinear = cast("_AlphaLinear", _UNSET),
        log10: _AlphaLinear = cast("_AlphaLinear", _UNSET),
        threshold: _AlphaThreshold = cast("_AlphaThreshold", _UNSET),
        continuous: _AlphaContinuous = cast("_AlphaContinuous", _UNSET),
        categories: Callable[[str], float] = cast("Callable[[str], float]", _UNSET),
    ) -> _H:
        _apply_alpha(
            self._owner, "fill", input, fixed, single,
            linear, log10, threshold, continuous, categories,
        )
        return self

    def get_fill_alpha(self) -> Alpha:
        return Alpha(self._owner.get_fill_alpha())


class _BarPointLayer(_Handle):
    __slots__ = ()

    def point_layer(
        self: _H, data: _DataSource | None = None, *,
        category: _PositionColumn, value: _NumericInput,
        color: _ColorInput | None = None, radius: int | None = None,
        series: _CategoryInput | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: _ResultKeys | None = None,
        split_row: _ResultKeys | None = None,
        split_column: _ResultKeys | None = None,
    ) -> _H:
        """Append an independent point overlay layer on this bar plot.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        self._owner.bar_point_layer(
            data, category, value, color, radius, series,
            facet, target, split, split_row, split_column,
        )
        return self


class _AttachedSignificance(_Handle):
    __slots__ = ()

    @overload
    def significance_attached(
        self: _H, data: _DataSource | None = ..., *, target: _ResultKeys, marks: _NumericInput,
        target_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_attached(
        self: _H, data: _DataSource | None = ..., *, target: _ResultKeys, marks: _CategoryInput,
        mapping: _ResultMapping[_M], target_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_attached(
        self: _H, data: _DataSource | None = ..., *, target: _ResultKeys, mark: _ResultMark,
        target_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_attached(
        self: _H, data: _DataSource | None = ..., *, target_value: _ResultTarget, marks: _NumericInput,
        target_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_attached(
        self: _H, data: _DataSource | None = ..., *, target_value: _ResultTarget, marks: _CategoryInput,
        mapping: _ResultMapping[_M], target_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_attached(
        self: _H, data: _DataSource | None = ..., *, target_value: _ResultTarget, mark: _ResultMark,
        target_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    def significance_attached(
        self: _H, data: _DataSource | None = cast("_DataSource | None", _UNSET), *,
        target: _ResultKeys = cast("_ResultKeys", _UNSET),
        target_value: _ResultTarget = cast("_ResultTarget", _UNSET),
        target_series: _ResultKeys | None = None,
        marks: _NumericInput | _CategoryInput = cast("_NumericInput | _CategoryInput", _UNSET),
        mapping: _ResultMapping[_M] = cast("Mapping[str, _ResultMark]", _UNSET),
        mark: _ResultMark = cast("_ResultMark", _UNSET),
        facet: _FacetAddress = cast("_FacetAddress", _UNSET),
        split: _ResultKeys = cast("_ResultKeys", _UNSET),
        split_row: _ResultKeys = cast("_ResultKeys", _UNSET),
        split_column: _ResultKeys = cast("_ResultKeys", _UNSET),
    ) -> _H:
        self._owner.significance_attached(
            data, target, target_value, target_series, marks, mapping, mark,
            facet, split, split_row, split_column, _UNSET,
        )
        return self


class _PairwiseSignificance(_Handle):
    __slots__ = ()

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left: _ResultKeys, right: _ResultKeys, marks: _NumericInput,
        left_series: _ResultKeys | None = None,
        right_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left: _ResultKeys, right: _ResultKeys,
        marks: _CategoryInput, mapping: _ResultMapping[_M],
        left_series: _ResultKeys | None = None,
        right_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left: _ResultKeys, right: _ResultKeys, mark: _ResultMark,
        left_series: _ResultKeys | None = None,
        right_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left_value: _ResultTarget, right: _ResultKeys,
        marks: _NumericInput, left_series: None = None,
        right_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left_value: _ResultTarget, right: _ResultKeys,
        marks: _CategoryInput, mapping: _ResultMapping[_M],
        left_series: None = None, right_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left_value: _ResultTarget, right: _ResultKeys,
        mark: _ResultMark, left_series: None = None,
        right_series: _ResultKeys | None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left: _ResultKeys, right_value: _ResultTarget,
        marks: _NumericInput, left_series: _ResultKeys | None = None,
        right_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left: _ResultKeys, right_value: _ResultTarget,
        marks: _CategoryInput, mapping: _ResultMapping[_M],
        left_series: _ResultKeys | None = None, right_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left: _ResultKeys, right_value: _ResultTarget,
        mark: _ResultMark, left_series: _ResultKeys | None = None,
        right_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left_value: _ResultTarget, right_value: _ResultTarget,
        marks: _NumericInput, left_series: None = None, right_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left_value: _ResultTarget, right_value: _ResultTarget,
        marks: _CategoryInput, mapping: _ResultMapping[_M],
        left_series: None = None, right_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    @overload
    def significance_pairwise(
        self: _H, data: _DataSource | None = ..., *, left_value: _ResultTarget, right_value: _ResultTarget,
        mark: _ResultMark, left_series: None = None, right_series: None = None,
        facet: _FacetAddress = ..., split: _ResultKeys = ...,
        split_row: _ResultKeys = ..., split_column: _ResultKeys = ...,
    ) -> _H: ...

    def significance_pairwise(
        self: _H, data: _DataSource | None = cast("_DataSource | None", _UNSET), *,
        left: _ResultKeys = cast("_ResultKeys", _UNSET),
        right: _ResultKeys = cast("_ResultKeys", _UNSET),
        left_value: _ResultTarget = cast("_ResultTarget", _UNSET),
        right_value: _ResultTarget = cast("_ResultTarget", _UNSET),
        left_series: _ResultKeys | None = None,
        right_series: _ResultKeys | None = None,
        marks: _NumericInput | _CategoryInput = cast("_NumericInput | _CategoryInput", _UNSET),
        mapping: _ResultMapping[_M] = cast("Mapping[str, _ResultMark]", _UNSET),
        mark: _ResultMark = cast("_ResultMark", _UNSET),
        facet: _FacetAddress = cast("_FacetAddress", _UNSET),
        split: _ResultKeys = cast("_ResultKeys", _UNSET),
        split_row: _ResultKeys = cast("_ResultKeys", _UNSET),
        split_column: _ResultKeys = cast("_ResultKeys", _UNSET),
    ) -> _H:
        self._owner.significance_pairwise(
            data, left, right, left_value, right_value, left_series, right_series,
            marks, mapping, mark,
            facet, split, split_row, split_column, _UNSET,
        )
        return self

    def significance_layout(self: _H, layout: SignificanceLayout | None) -> _H:
        self._owner.significance_layout(layout)
        return self


class _ObservationPoints(_Handle):
    __slots__ = ()

    def get_position(self) -> Position | None:
        return self._owner.get_position()

    def labels_at(
        self, values: _LabelInput, *, layout: TextLayout | None = None,
        color: _ColorInput | None = None, alpha: float | None = None, syntax: TextSyntax | None = None,
        repel: LabelRepel | None = None,
    ) -> Self:
        """Bind one label per original point. Only strings use the explicit syntax.

        ``color`` accepts ``Color``, ``OpaqueColor``, ASCII hex ``#RRGGBB`` /
        ``#RRGGBBAA``, or a namespaced named color (``css:``, ``xkcd:``,
        ``crayon:``).
        """
        self._owner.labels_at(values, layout, color, alpha, syntax, repel)
        return self

    @overload
    def point_size(
        self,
        values: _NumericColumnInput,
        scale: SizeScale | None = None,
        *,
        name: str = "",
    ) -> Self: ...

    @overload
    def point_size(
        self,
        *,
        radius: float,
    ) -> Self: ...

    def point_size(
        self,
        values: _NumericColumnInput | None = None,
        scale: SizeScale | None = None,
        *,
        radius: float | None = None,
        name: str | None = None,
    ) -> Self:
        """Configure point marker size as either a mapped channel or a fixed CSS px radius."""
        self._owner.point_size(values, scale, radius=radius, name=name)
        return self

    def get_point_radius(self) -> float | None:
        """Return the fixed point marker radius in CSS px, if configured."""
        return self._owner.get_point_radius()

    def show_point_size_legend(self, visible: bool) -> Self:
        """Toggle whether the proportional point-size legend guide is rendered."""
        self._owner.show_point_size_legend(visible)
        return self

    def get_show_point_size_legend(self) -> bool:
        """Return whether the proportional point-size legend guide is enabled."""
        return self._owner.get_show_point_size_legend()

    def point_size_legend(
        self,
        values: _DirectNumericColumn | Iterable[float] | None = None,
        title: TextInput | None = None,
    ) -> Self:
        """Select explicit representative values (and optional title) for the
        mapped point-size legend guide.

        Pass ``values=None`` to restore automatic representative value selection.
        Omitting ``title`` (or passing ``title=None``) preserves any existing
        ``point_size_label``.
        """
        self._owner.point_size_legend(values, title)
        return self

    def clear_point_size_legend_values(self) -> Self:
        """Clear explicit representative values for the point-size legend guide."""
        self._owner.clear_point_size_legend_values()
        return self

    def get_point_size_legend_values(self) -> tuple[float, ...] | None:
        """Return explicit representative values for the point-size legend guide."""
        values = self._owner.get_point_size_legend_values()
        return None if values is None else tuple(values)

    def get_point_size_label(self) -> Text | None:
        return self._owner.get_point_size_label()

    def point_size_label(self, label: TextInput) -> Self:
        self._owner.point_size_label(label)
        return self

    def point_size_label_format(self, format: _NumericFormatInput | None) -> Self:
        """Set or clear numeric formatting on point-size legend labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target="point_size_label")
        return self

    def point_color(
        self,
        fixed: _ColorInput | None = None,
        *,
        numeric: _NumericColumnInput | None = None,
        categories: _CategoryInput | None = None,
        colors: Sequence[_ColorInput] | None = None,
        components: Sequence[_NumericColumnInput] | None = None,
        scale: _native.ComponentColorScale | None = None,
        unit: Unit | str | None = None,
        units: Sequence[Unit | str | None] | None = None,
        name: str = "",
    ) -> Self:
        """Configure point color as a fixed color, literal sequence, or mapped channel.

        ``fixed`` and each element of ``colors`` accept ``Color``,
        ``OpaqueColor``, ASCII hex ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced
        named color (``css:``, ``xkcd:``, ``crayon:``).
        """
        if isinstance(colors, (str, bytes)):
            raise TypeError("point_color colors= expects a sequence of colors, not str or bytes")
        self._owner.point_color(
            fixed=fixed,
            numeric=numeric,
            categories=categories,
            colors=list(colors) if colors is not None else None,
            components=components,
            scale=scale,
            unit=unit,
            units=list(units) if units is not None else None,
            name=name,
        )
        return self


class Scatter(
    _NumericX, _NumericY, _Hue, _Group, _Facet, _SeriesKey, _Guides, _Annotations, _Outline,
    _CategoricalScale, _ContinuousColor, _PointAlpha, _ObservationPoints, Plot,
):
    """Scatter plot with numeric, temporal or categorical coordinates on either axis."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def position(self, position: Position | None) -> Scatter:
        """Place points and their labels together. None restores default placement."""
        self._owner.position(position)
        return self


_StripPosition: TypeAlias = Position | Literal["identity", "jitter", "dodge", "jitter_dodge"]


def _strip_position(position: _StripPosition | None) -> Position | None:
    if position is None or isinstance(position, Position):
        return position
    if position == "identity":
        return Position.identity()
    if position == "jitter":
        return Position.jitter()
    if position == "dodge":
        return Position.dodge()
    if position == "jitter_dodge":
        return Position.jitter_dodge()
    raise ValueError(
        f"strip position must be Position, 'identity', 'jitter', 'dodge', 'jitter_dodge', or None, got {position!r}"
    )


class Strip(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _NativeScale, _Hue, _Group, _Facet,
    _SeriesKey, _Guides, _Annotations, _Outline, _CategoricalScale, _ContinuousColor, _PointAlpha,
    _ObservationPoints, Plot,
):
    """Individual-observation strip plot on a categorical or native-scale axis."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> Strip:
        """Select strip orientation (`'vertical'` or `'horizontal'`)."""
        self._owner.strip_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        """Read the authored strip orientation without preparing the plot."""
        return self._owner.get_strip_orientation()

    def position(self, position: _StripPosition | None) -> Strip:
        """Adjust displayed point positions without mutating observations."""
        self._owner.position(_strip_position(position))
        return self


class _KernelDensity(_Handle):
    __slots__ = ()

    def kernel(self: _H, kernel: _KernelInput) -> _H:
        """Select a built-in or custom kernel for the density."""
        name = kernel.value if isinstance(kernel, Kernel) else kernel
        self._owner.kernel(name)
        return self

    def bandwidth(self: _H, bandwidth: _BandwidthInput) -> _H:
        """Select an automatic rule, absolute width, or sample callback."""
        self._owner.bandwidth(bandwidth)
        return self

    def adjust(self: _H, adjust: float) -> _H:
        """Scale the selected bandwidth by a positive finite factor."""
        self._owner.adjust(adjust)
        return self

    def get_kernel(self) -> Kernel | KernelFunction:
        """Read the configured density kernel without fitting."""
        return self._owner.get_kernel()

    def get_bandwidth(self) -> Bandwidth:
        """Read the configured bandwidth policy without fitting."""
        return self._owner.get_bandwidth()

    def get_adjust(self) -> float:
        """Read the configured bandwidth adjustment factor without fitting."""
        return self._owner.get_adjust()


class _DistributionSamples(_Handle):
    __slots__ = ()

    def normalization(
        self: _H, scope: Literal["within_group", "within_panel", "pooled"] | None = None, *,
        by: Sequence[GroupDimension | str] | None = None,
    ) -> _H:
        """Choose the mass used to normalize probabilities and densities."""
        self._owner.distribution_normalization(scope, by)
        return self

    def get_normalization(self) -> Literal["within_group", "within_panel", "pooled"] | tuple[GroupDimension | str, ...]:
        """Return the denominator rule or the ordered grouping dimensions."""
        return self._owner.get_distribution_normalization()

    def weights(self: _H, values: _NumericInput | None) -> _H:
        """Assign nonnegative mass. None restores equal weights."""
        self._owner.distribution_weights(values)
        return self

    def get_weights(self) -> _native.NumericValues | None:
        """Return the bound mass column, including zero weights."""
        return self._owner.get_distribution_weights()


_DensityPosition: TypeAlias = Position | Literal["identity", "stack", "fill"]
_BinPosition: TypeAlias = _DensityPosition | Literal["dodge"]


def _distribution_position(position: _BinPosition | None, *, bins: bool = False) -> Position | None:
    if isinstance(position, str):
        if position == "identity":
            return Position.identity()
        if position == "stack":
            return Position.stack()
        if position == "fill":
            return Position.fill()
        if bins:
            if position == "dodge":
                return Position.dodge()
            raise ValueError("histogram position must be identity, dodge, stack or fill")
        raise ValueError("density position must be identity, stack or fill")
    return position


class Histogram(
    _KernelDensity, _DistributionSamples, _NumericX, _NumericY, _Hue, _Group, _Facet, _Guides, _Annotations,
    _CategoricalScale, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def sample_weights(self, weights: _SampleSets) -> Histogram:
        """Bind separate mass vectors by original sample-set key."""
        self._owner.histogram_set_weights(weights)
        return self

    def position(self, position: _BinPosition | None) -> Histogram:
        """Arrange completed bin heights. None restores overlapping bars."""
        self._owner.position(_distribution_position(position, bins=True))
        return self

    def get_position(self) -> Position | None:
        """Return the original position declaration before group layout."""
        return self._owner.get_position()

    def stat_result(self, *, panel: PanelPath | None = None, group: RawKey | GroupKey | None = None, cancel: CancelToken | None = None) -> HistogramResult:
        """Prepare the actual scientific result without rendering."""
        key = group if group is None or isinstance(group, GroupKey) else GroupKey.single(group)
        return cast(HistogramResult, self._owner.stat_result(panel=panel, group=key, cancel=cancel))

    def get_geometry(self) -> HistogramGeometry | None:
        """Return owned supplied components, if this histogram uses supplied bins."""
        return self._owner.get_histogram_geometry()

    @overload
    def bins(self) -> Histogram: ...

    @overload
    def bins(self, *, count: int) -> Histogram: ...

    @overload
    def bins(self, *, discrete: bool) -> Histogram: ...

    @overload
    def bins(self, *, width: float, center: float = ...) -> Histogram: ...

    @overload
    def bins(self, *, width: Callable[[SampleView], float]) -> Histogram: ...

    @overload
    def bins(self, *, width: float, boundary: float) -> Histogram: ...

    @overload
    def bins(self, *, edges: _BinEdgesInput) -> Histogram: ...

    def bins(
        self, *, count: int = cast(int, _UNSET),
        width: _BinWidthInput = cast(_BinWidthInput, _UNSET),
        edges: _BinEdgesInput = cast(_BinEdgesInput, _UNSET),
        discrete: bool = False, center: float = cast(float, _UNSET),
        boundary: float = cast(float, _UNSET),
    ) -> Histogram:
        """Choose integer bins, count, width with optional alignment, edges, or process-local functions."""
        self._owner.bins(count, width, edges, discrete, center, boundary, _UNSET)
        return self

    def get_bins(self) -> _BinRuleReadback:
        """Return the bin rule or its process-local selector for function rules."""
        return self._owner.get_histogram_bins()

    def stat(self, stat: Literal["count", "frequency", "probability", "percent", "density"]) -> Histogram:
        self._owner.stat(stat)
        return self

    @overload
    def bin_space(self, space: Literal["data"]) -> Histogram: ...

    @overload
    def bin_space(self, space: Literal["log10"], *, reference: float) -> Histogram: ...

    def bin_space(
        self, space: Literal["data", "log10"], *, reference: float | None = None,
    ) -> Histogram:
        """Train edges on x or log10(x/reference), with reference in the sample unit."""
        self._owner.histogram_bin_space(space, reference)
        return self

    def get_bin_space(self) -> tuple[Literal["data"], None] | tuple[Literal["log10"], float]:
        """Return the binning coordinate and its optional reference."""
        return self._owner.get_histogram_bin_space()

    def bin_measure(self, measure: Literal["data", "transformed"]) -> Histogram:
        """Choose which width divides probability or mass in rates."""
        self._owner.histogram_bin_measure(measure)
        return self

    def get_bin_measure(self) -> Literal["data", "transformed"]:
        """Return the rate measure, including widths supplied with geometry."""
        return self._owner.get_histogram_bin_measure()

    def bin_closure(self, closed: Literal["left", "right"]) -> Histogram:
        """Assign boundary ties to left-closed or right-closed bins."""
        self._owner.histogram_bin_closure(closed)
        return self

    def get_bin_closure(self) -> Literal["left", "right"]:
        """Read the tie rule in the original coordinate."""
        return self._owner.get_histogram_bin_closure()

    def bin_scope(
        self, scope: Literal["group", "panel", "plot"] | None = None, *,
        by: Sequence[GroupDimension | str] | None = None,
    ) -> Histogram:
        """Train bin boundaries from the selected population."""
        self._owner.distribution_scope(scope, by)
        return self

    def get_bin_scope(self) -> Literal["group", "panel", "plot"] | tuple[GroupDimension | str, ...]:
        """Return the chosen scope or the ordered grouping dimensions."""
        return self._owner.get_distribution_scope()

    def get_stat(self) -> Literal["count", "frequency", "probability", "percent", "density"]:
        """Return the original statistic before accumulation."""
        return self._owner.get_histogram_stat()

    def cumulative(self, direction: bool | Literal["off", "forward", "reverse"]) -> Histogram:
        """Include bins from the left (True or 'forward') or right ('reverse')."""
        if isinstance(direction, bool):
            direction = "forward" if direction else "off"
        self._owner.histogram_cumulative(direction)
        return self

    def get_cumulative(self) -> Literal["off", "forward", "reverse"]:
        """Return the original-coordinate accumulation direction."""
        return self._owner.get_histogram_cumulative()

    def composite(
        self, composite: Literal["histogram_only", "kde_and_rug"]
    ) -> Histogram:
        self._owner.composite(composite)
        return self

    def composite_precomputed_kde(
        self, *, x: _NumericInput, y: _NumericInput
    ) -> Histogram:
        self._owner.composite_precomputed_kde(x, y)
        return self

    def composite_precomputed_kde_from_data(
        self, data: _DataSource | None, *, x: _NumericInput, y: _NumericInput
    ) -> Histogram:
        self._owner.composite_precomputed_kde_from_data(data, x, y)
        return self

    def kde_overlay(
        self, mode: Literal["match_area", "expected_bin_mass"] | None
    ) -> Histogram:
        """Scale the KDE overlay to displayed histogram units. None clears it.

        Result geometry with an overlay is display readback and is rejected as
        raw density input; rebuild from the bins and kde_raw to apply a rule again.
        """
        self._owner.histogram_kde_overlay(mode)
        return self

    def get_kde_overlay(self) -> Literal["match_area", "expected_bin_mass"] | None:
        """Return the configured KDE overlay scaling rule."""
        return self._owner.get_histogram_kde_overlay()

    def element(
        self, element: Literal["bars", "step", "frequency_polygon"]
    ) -> Histogram:
        """Render histogram bins as bars, a step outline, or a frequency polygon."""
        self._owner.histogram_element(element)
        return self

    def get_element(self) -> Literal["bars", "step", "frequency_polygon"]:
        """Return the configured histogram bin rendering element."""
        return self._owner.get_histogram_element()



class Density(
    _KernelDensity, _DistributionSamples, _NumericX, _NumericY, _Hue, _Group, _Facet, _Guides, _Annotations,
    _Outline, _CategoricalScale, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def position(self, position: _DensityPosition | None) -> Density:
        """Arrange evaluated curves at matching nodes. None restores overlap."""
        self._owner.position(_distribution_position(position))
        return self

    def get_position(self) -> Position | None:
        """Return the declared curve placement."""
        return self._owner.get_position()

    def stat_result(self, *, panel: PanelPath | None = None, group: RawKey | GroupKey | None = None, cancel: CancelToken | None = None) -> DensityResult:
        """Prepare the actual scientific result without rendering."""
        key = group if group is None or isinstance(group, GroupKey) else GroupKey.single(group)
        return cast(DensityResult, self._owner.stat_result(panel=panel, group=key, cancel=cancel))

    def grid(self, points: _DirectNumericColumn | _native.EvaluationGrid | None) -> Density:
        """Evaluate at the supplied points. None restores automatic placement."""
        self._owner.density_grid(points)
        return self

    def grid_scope(
        self, scope: Literal["group", "panel", "plot"] | None = None, *,
        by: Sequence[GroupDimension | str] | None = None,
    ) -> Density:
        """Share evaluation points among groups with matching keys, retaining each fit."""
        self._owner.distribution_scope(scope, by)
        return self

    def get_grid_scope(self) -> Literal["group", "panel", "plot"] | tuple[GroupDimension | str, ...]:
        """Return the chosen scope or the ordered grouping dimensions."""
        return self._owner.get_distribution_scope()

    def get_grid(self) -> _native.EvaluationGrid | None:
        """Return the original explicit grid, if any."""
        return self._owner.get_density_grid()

    def support(self, bounds: tuple[float, float] | None) -> Density:
        """Evaluate on an interval in source units. None restores the natural support."""
        self._owner.density_support(bounds)
        return self

    def get_support(self) -> tuple[float, float] | None:
        return self._owner.get_density_support()

    def boundary(self, boundary: Literal["truncate", "reflect"]) -> Density:
        """Restrict evaluations or reflect kernels about physical boundaries."""
        self._owner.density_boundary(boundary)
        return self

    def get_boundary(self) -> Literal["truncate", "reflect"]:
        return self._owner.get_density_boundary()

    def support_norm(self, norm: Literal["whole_density", "within_support"]) -> Density:
        """Normalize by total mass or by mass inside the evaluation interval."""
        self._owner.density_support_norm(norm)
        return self

    def get_support_norm(self) -> Literal["whole_density", "within_support"]:
        return self._owner.get_density_support_norm()

    def cumulative(self, enabled: bool = True) -> Density:
        """Draw cumulative probability, retaining the density in the result."""
        self._owner.density_cumulative(enabled)
        return self

    def get_cumulative(self) -> bool:
        return self._owner.get_density_cumulative()


class Ecdf(
    _DistributionSamples, _NumericX, _NumericY, _Hue, _Group, _Facet, _Guides, _Annotations,
    _CategoricalScale, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, group: RawKey | GroupKey | None = None, cancel: CancelToken | None = None) -> EcdfResult:
        """Prepare the actual empirical jumps without rendering."""
        key = group if group is None or isinstance(group, GroupKey) else GroupKey.single(group)
        return cast(EcdfResult, self._owner.stat_result(panel=panel, group=key, cancel=cancel))

    def complementary(self, enabled: bool = True) -> Ecdf:
        """Use the strict complementary `X > x` tail instead of `X <= x`."""
        self._owner.ecdf_complementary(enabled)
        return self

    def tail(self, tail: Literal["at_or_below", "above", "at_or_above"]) -> Ecdf:
        """Select the endpoint-inclusive or strict empirical tail direction."""
        self._owner.ecdf_tail(tail)
        return self

    def stat(self, stat: Literal["proportion", "count", "percent"]) -> Ecdf:
        """Select the vertical cumulative statistic."""
        self._owner.ecdf_stat(stat)
        return self

    def get_tail(self) -> Literal["at_or_below", "above", "at_or_above"]:
        return self._owner.get_ecdf_tail()

    def get_complementary(self) -> bool:
        return self._owner.get_ecdf_complementary()

    def get_stat(self) -> Literal["proportion", "count", "percent"]:
        return self._owner.get_ecdf_stat()


class PartialDependence(_NumericX, _NumericY, _Guides, _Annotations, _LineAlpha, Plot):
    """Supplied ICE paths and supplied or column-wise average response."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(
        self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None,
    ) -> DependenceResult:
        """Return original responses, displayed values and actual reduction members."""
        return cast(DependenceResult, self._owner.stat_result(panel=panel, cancel=cancel))

    def missing(self, policy: Literal["error", "omit_null"]) -> PartialDependence:
        if policy not in ("error", "omit_null"):
            raise ValueError("missing requires error or omit_null")
        self._owner.dependence_omit_null(policy == "omit_null")
        return self

    def get_missing(self) -> Literal["error", "omit_null"]:
        return "omit_null" if self._owner.get_dependence_omit_null() else "error"

    def display_mode(self, value: Literal["individual", "average", "both"]) -> PartialDependence:
        self._owner.dependence_display_mode(value)
        return self

    def get_display_mode(self) -> Literal["individual", "average", "both"]:
        return self._owner.get_dependence_display_mode()

    def average_from_individual(self, value: bool) -> PartialDependence:
        self._owner.dependence_average_from_individual(value)
        return self

    def get_average_from_individual(self) -> bool | None:
        return self._owner.get_dependence_average_from_individual()

    def centered(self, value: bool) -> PartialDependence:
        self._owner.dependence_centered(value)
        return self

    def get_centered(self) -> bool:
        return self._owner.get_dependence_centered()

    def reference(self, value: int) -> PartialDependence:
        if isinstance(value, bool) or value < 0:
            raise ValueError("reference requires a nonnegative grid index")
        self._owner.dependence_reference(value)
        return self

    def get_reference(self) -> int | None:
        return self._owner.get_dependence_reference()

    def individual_name(self, value: str) -> PartialDependence:
        self._owner.dependence_individual_name(value)
        return self

    def get_individual_name(self) -> str:
        return self._owner.get_dependence_individual_name()

    def average_name(self, value: str) -> PartialDependence:
        self._owner.dependence_average_name(value)
        return self

    def get_average_name(self) -> str:
        return self._owner.get_dependence_average_name()

    def rug_quantiles(self, value: Sequence[float]) -> PartialDependence:
        self._owner.dependence_rug_quantiles(value)
        return self

    def get_rug_quantiles(self) -> list[float] | None:
        return self._owner.get_dependence_rug_quantiles()


class _StackNormalization(_Handle):
    __slots__ = ()

    def normalization(self, value: Literal["none", "total", "sign"]) -> Self:
        """Divide contributions by their total or by each signed side separately."""
        self._owner.stack_normalization(value)
        return self

    def get_normalization(self) -> Literal["none", "total", "sign"]:
        return self._owner.get_stack_normalization()


class Stackplot(
    _StackNormalization, _NumericX, _NumericY, _Group, _Facet, _Guides, _Annotations, _CategoricalScale, Plot,
):
    """Stack supplied contributions without extrapolating independent series."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> StackplotResult:
        """Return supported intervals, one-sided values and their source observations."""
        return cast(StackplotResult, self._owner.stat_result(panel=panel, cancel=cancel))

    def alignment(self, value: Literal["exact", "interpolate", "union_support"]) -> Stackplot:
        self._owner.stack_alignment(value)
        return self

    def get_alignment(self) -> Literal["exact", "interpolate", "union_support"]:
        return self._owner.get_stack_alignment()

    def baseline(self, value: Literal["zero", "sym", "wiggle", "weighted_wiggle"]) -> Stackplot:
        self._owner.stack_baseline(value)
        return self

    def get_baseline(self) -> Literal["zero", "sym", "wiggle", "weighted_wiggle"]:
        return self._owner.get_stack_baseline()


class Horizon(
    _NumericX, _NumericY, _CategoricalX, _Group, _Guides, _Annotations, _FillAlpha, Plot,
):
    """Signed, folded deviations with one shared-axis strip per group."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def baseline(self, baseline: _BarBaselineInput | None) -> Horizon:
        """Set a constant or per-observation baseline on the value axis."""
        if baseline is None:
            self._owner.clear_baseline()
        else:
            self._owner.baseline(baseline)
        return self

    def clear_baseline(self) -> Horizon:
        """Restore the default constant zero baseline."""
        self._owner.clear_baseline()
        return self

    def get_baseline(self) -> Baseline | None:
        """Read the authored baseline declaration without preparing the plot."""
        return self._owner.get_baseline()

    def interpolate(
        self, interpolate: Literal["linear", "step_pre", "step_post", "step_mid"],
    ) -> Horizon:
        """Select how adjacent observations are joined along the predictor axis."""
        self._owner.fill_interpolate(interpolate)
        return self

    def get_interpolate(self) -> Literal["linear", "step_pre", "step_post", "step_mid"]:
        """Read the authored interpolation rule without preparing the plot."""
        return self._owner.get_fill_interpolate()

    def bands(self, count: int) -> Horizon:
        """Set the number of bands per sign."""
        if isinstance(count, bool):
            raise TypeError("bands requires an integer")
        self._owner.horizon_bands(count)
        return self

    def get_bands(self) -> int:
        return self._owner.horizon_options()[0]

    def band_width(self, width: float | None) -> Horizon:
        """Supply a common difference width or restore automatic training."""
        if isinstance(width, bool):
            raise TypeError("band_width requires a number")
        self._owner.horizon_width(width)
        return self

    def get_band_width(self) -> float | None:
        return self._owner.horizon_options()[1]

    def negative(self, mode: Literal["mirror", "below"]) -> Horizon:
        """Reflect negative bands or place them below zero."""
        self._owner.horizon_negative(mode)
        return self

    def get_negative(self) -> Literal["mirror", "below"]:
        return self._owner.horizon_options()[2]

    def saturate(self, enabled: bool) -> Horizon:
        """Permit and mark observations beyond the supplied band coverage."""
        self._owner.horizon_saturate(enabled)
        return self

    def get_saturate(self) -> bool:
        return self._owner.horizon_options()[3]

    def stat_result(
        self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None,
    ) -> HorizonResult:
        """Evaluate all groups or one strip with the full-source band width."""
        return cast(HorizonResult, self._owner.stat_result(panel=panel, cancel=cancel))


class Area(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _CategoricalScale, _FillAlpha, Plot,
):
    """Filled region between `value` and a constant or per-observation baseline."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def baseline(self, baseline: _BarBaselineInput | None) -> Area:
        """Set a constant or per-observation baseline on the value axis."""
        if baseline is None:
            self._owner.clear_baseline()
        else:
            self._owner.baseline(baseline)
        return self

    def clear_baseline(self) -> Area:
        """Restore the default constant zero baseline."""
        self._owner.clear_baseline()
        return self

    def get_baseline(self) -> Baseline | None:
        """Read the authored baseline declaration without preparing the plot."""
        return self._owner.get_baseline()

    def interpolate(
        self, interpolate: Literal["linear", "step_pre", "step_post", "step_mid"],
    ) -> Area:
        """Select how adjacent observations are joined along the predictor axis."""
        self._owner.fill_interpolate(interpolate)
        return self

    def get_interpolate(self) -> Literal["linear", "step_pre", "step_post", "step_mid"]:
        """Read the authored interpolation rule without preparing the plot."""
        return self._owner.get_fill_interpolate()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> Area:
        """Select vertical (default) or horizontal display orientation."""
        self._owner.fill_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        """Read the authored display orientation without preparing the plot."""
        return self._owner.get_fill_orientation()


class Ribbon(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _CategoricalScale, _FillAlpha, Plot,
):
    """Ordered filled band (`lower <= upper`) with optional mask and orientation."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def where(self, mask: _BooleanInput | None) -> Ribbon:
        """Bind an observation-aligned boolean mask selecting active adjacent spans."""
        self._owner.fill_where(mask)
        return self

    def clear_where(self) -> Ribbon:
        """Clear any boolean mask, filling all valid adjacent spans."""
        self._owner.fill_where(None)
        return self

    def get_where(self) -> _native.BooleanValues | None:
        """Read the authored boolean mask without preparing the plot."""
        return self._owner.get_fill_where()

    def interpolate(
        self, interpolate: Literal["linear", "step_pre", "step_post", "step_mid"],
    ) -> Ribbon:
        """Select how adjacent observations are joined along the predictor axis."""
        self._owner.fill_interpolate(interpolate)
        return self

    def get_interpolate(self) -> Literal["linear", "step_pre", "step_post", "step_mid"]:
        """Read the authored interpolation rule without preparing the plot."""
        return self._owner.get_fill_interpolate()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> Ribbon:
        """Select vertical (default) or horizontal display orientation."""
        self._owner.fill_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        """Read the authored display orientation without preparing the plot."""
        return self._owner.get_fill_orientation()


class FillBetween(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _CategoricalScale, _FillAlpha, Plot,
):
    """Filled region between two potentially crossing curves with optional condition or mask."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def condition(self, condition: Literal["above", "below"] | None) -> FillBetween:
        """Select `'above'`, `'below'`, or `None` (fill all valid intervals)."""
        self._owner.fill_condition(condition)
        return self

    def clear_condition(self) -> FillBetween:
        """Clear any fill condition or mask, restoring full fill between curves."""
        self._owner.fill_condition(None)
        return self

    def get_condition(self) -> Literal["above", "below", "mask"] | None:
        """Read the authored fill condition without preparing the plot."""
        return self._owner.get_fill_condition()

    def where(self, mask: _BooleanInput | None) -> FillBetween:
        """Bind an observation-aligned boolean mask selecting active adjacent spans."""
        self._owner.fill_where(mask)
        return self

    def clear_where(self) -> FillBetween:
        """Clear any boolean mask or fill condition."""
        self._owner.fill_where(None)
        return self

    def get_where(self) -> _native.BooleanValues | None:
        """Read the bound boolean mask when mask selection is active."""
        return self._owner.get_fill_where()

    def interpolate(
        self, interpolate: Literal["linear", "step_pre", "step_post", "step_mid"],
    ) -> FillBetween:
        """Select how adjacent observations are joined along the predictor axis."""
        self._owner.fill_interpolate(interpolate)
        return self

    def get_interpolate(self) -> Literal["linear", "step_pre", "step_post", "step_mid"]:
        """Read the authored interpolation rule without preparing the plot."""
        return self._owner.get_fill_interpolate()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> FillBetween:
        """Select vertical (default) or horizontal display orientation."""
        self._owner.fill_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        """Read the authored display orientation without preparing the plot."""
        return self._owner.get_fill_orientation()


class Stem(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet, _SeriesKey,
    _Guides, _Annotations, _Outline, _CategoricalScale, _ZeroLine, _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def baseline(self, baseline: _BarBaselineInput | None) -> Stem:
        """Set a constant or per-point baseline on the value axis."""
        if baseline is None:
            self._owner.clear_baseline()
        else:
            self._owner.baseline(baseline)
        return self

    def clear_baseline(self) -> Stem:
        """Restore the default zero baseline."""
        self._owner.clear_baseline()
        return self

    def get_baseline(self) -> Baseline | None:
        """Read the authored baseline declaration without preparing the plot."""
        return self._owner.get_baseline()

    def head(self, head: Literal["circle", "none"]) -> Stem:
        """Select the stem endpoint head marker (`'circle'` or `'none'`)."""
        self._owner.stem_head(head)
        return self

    def get_head(self) -> Literal["circle", "none"]:
        """Read the authored stem head policy without preparing the plot."""
        return self._owner.get_stem_head()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> Stem:
        """Select stem orientation (`'vertical'` or `'horizontal'`)."""
        self._owner.stem_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        """Read the authored stem orientation without preparing the plot."""
        return self._owner.get_stem_orientation()


class Errorbar(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet, _SeriesKey,
    _Guides, _Annotations, _Outline, _CategoricalScale, _Gaps, _PointAlpha, _LineAlpha,
    _IntervalSelection, Plot,
):
    """Two-dimensional Cartesian errorbar plot with horizontal, vertical, or dual-axis arms."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def position(self, position: Position | None) -> Errorbar:
        """Apply position adjustments (such as dodge or nudge) across centers and arms."""
        self._owner.position(position)
        return self

    def center(self, center: Literal["point", "line", "line_points", "none"]) -> Errorbar:
        """Select the center representation (`'point'`, `'line'`, `'line_points'`, or `'none'`)."""
        self._owner.errorbar_center(center)
        return self

    def get_center(self) -> Literal["point", "line", "line_points", "none"]:
        """Read the authored center representation without preparing the plot."""
        return self._owner.get_errorbar_center()

    def caps(self, caps: Literal["theme", "none"] | float) -> Errorbar:
        """Select error-cap policy (`'theme'`, `'none'`, or explicit CSS pixel cap width)."""
        self._owner.errorbar_caps(caps)
        return self

    def get_caps(self) -> Literal["theme", "none"] | float:
        """Read the authored cap policy without preparing the plot."""
        return self._owner.get_errorbar_caps()

    def arm_order(self, order: Literal["below_center", "above_center"]) -> Errorbar:
        """Control whether error arms draw below or above center marks."""
        self._owner.errorbar_arm_order(order)
        return self

    def get_arm_order(self) -> Literal["below_center", "above_center"]:
        """Read the authored arm draw order."""
        return self._owner.get_errorbar_arm_order()

    def arm_color(self, color: Color | None) -> Errorbar:
        """Override the stroke color of error arms, caps, and limit markers."""
        self._owner.errorbar_arm_color(color)
        return self

    def clear_arm_color(self) -> Errorbar:
        """Restore series/theme-inherited arm color."""
        self._owner.errorbar_arm_color(None)
        return self

    def get_arm_color(self) -> Color | None:
        """Read the explicit arm color override, if any."""
        return self._owner.get_errorbar_arm_color()

    def arm_width(self, width_px: float | None) -> Errorbar:
        """Override the error arm stroke width in CSS pixels."""
        self._owner.errorbar_arm_width(width_px)
        return self

    def clear_arm_width(self) -> Errorbar:
        """Restore the theme arm stroke width."""
        self._owner.errorbar_arm_width(None)
        return self

    def get_arm_width(self) -> float | None:
        """Read the explicit arm stroke width override in CSS pixels, if any."""
        return self._owner.get_errorbar_arm_width()

    def arm_pattern(self, pattern: LinePattern | str | None) -> Errorbar:
        """Override the error arm dash pattern."""
        self._owner.errorbar_arm_pattern(pattern)
        return self

    def clear_arm_pattern(self) -> Errorbar:
        """Restore the theme arm dash pattern."""
        self._owner.errorbar_arm_pattern(None)
        return self

    def get_arm_pattern(self) -> LinePattern | None:
        """Read the explicit arm dash pattern override, if any."""
        return self._owner.get_errorbar_arm_pattern()

    def cap_width(self, width_px: float | None) -> Errorbar:
        """Override the cap and limit-marker stroke width in CSS pixels."""
        self._owner.errorbar_cap_width(width_px)
        return self

    def clear_cap_width(self) -> Errorbar:
        """Restore the cap stroke width to inherit the arm stroke width."""
        self._owner.errorbar_cap_width(None)
        return self

    def get_cap_width(self) -> float | None:
        """Read the explicit cap stroke width override in CSS pixels, if any."""
        return self._owner.get_errorbar_cap_width()

    def get_arms(self) -> ErrorArms:
        """Read the original composite ErrorArms declaration."""
        return self._owner.get_errorbar_arms()

    def interval_selection(
        self, selection: _native.IntervalSelection | None = None, /, *,
        axis: _ErrorAxis | None = None,
        every: int | None = None, start: int | None = None,
        slice: _Slice | tuple[int, int, int] | None = None,
        indices: Sequence[int] | None = None, mask: _BooleanColumnInput | None = None,
        source_rows: Sequence[int] | None = None,
        cells: Sequence[GroupKey | RawKey | tuple[RawKey, ...]] | None = None,
        center: tuple[float, float] | None = None,
        intersects: tuple[float, float] | None = None,
        by: Literal["series"] | None = None,
        domain: Literal["full", "drawn"] = "full",
    ) -> Errorbar:
        """Select error arms globally or independently on one axis (`axis='x'` or `axis='y'`)."""
        if axis is None:
            return super().interval_selection(
                selection,
                every=every,
                start=start,
                slice=slice,
                indices=indices,
                mask=mask,
                source_rows=source_rows,
                cells=cells,
                center=center,
                intersects=intersects,
                by=by,
                domain=domain,
            )
        rules: list[tuple[str, object]] = [
            ("selection", selection), ("every", every), ("slice", slice),
            ("indices", indices), ("mask", mask), ("source_rows", source_rows),
            ("cells", cells), ("center", center), ("intersects", intersects),
        ]
        selected = [(name, arg) for name, arg in rules if arg is not None]
        if len(selected) > 1:
            raise TypeError("interval_selection requires one rule at a time")
        rule, value = selected[0] if selected else ("clear", None)
        if start is not None and rule != "every":
            raise TypeError("interval_selection start requires every")
        if by not in (None, "series") or domain not in ("full", "drawn"):
            raise ValueError("interval_selection accepts by='series' and domain='full' or 'drawn'")
        if rule in ("clear", "selection") and (by is not None or domain != "full"):
            raise TypeError("interval_selection modifiers require an explicit rule")

        def slot(item: object) -> int:
            if isinstance(item, bool) or not isinstance(item, Integral) or item < 0:
                raise ValueError(f"interval_selection requires nonnegative integer slots, got {item!r}")
            return int(item)

        if every is not None:
            value = slot(every), slot(0 if start is None else start)
        elif slice is not None:
            if isinstance(slice, _Slice):
                first = slot(0 if slice.start is None else slice.start)
                step = slot(1 if slice.step is None else slice.step)
                if slice.stop is None:
                    rule, value = "every", (step, first)
                else:
                    value = first, slot(slice.stop), step
            else:
                value = tuple(slot(i) for i in slice)
        elif indices is not None or source_rows is not None:
            value = tuple(slot(i) for i in (indices if indices is not None else cast(Sequence[int], source_rows)))
        elif cells is not None:
            value = tuple(cells)
        self._owner.interval_selection_on(axis, rule, value, by == "series", domain == "drawn")
        return self

    def get_interval_selection(
        self, *, axis: _ErrorAxis | None = None,
    ) -> _native.IntervalSelection | None:
        """Read the declared interval selection, globally or for one axis (`'x'` or `'y'`)."""
        if axis is None:
            return super().get_interval_selection()
        return self._owner.get_interval_selection_on(axis)


class Rugplot(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _CategoricalScale, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def side(self, side: Literal["bottom", "top", "left", "right"]) -> Rugplot:
        """Select which panel edge hosts the rug ticks (`'bottom'` by default)."""
        self._owner.rug_side(side)
        return self

    def get_side(self) -> Literal["bottom", "top", "left", "right"]:
        """Read the authored rug edge without preparing the plot."""
        return self._owner.get_rug_side()

    def length(self, length: float | Literal["theme"] | None) -> Rugplot:
        """Set tick length as a fraction in `[0, 1]`, or `'theme'`/`None` for the theme default."""
        self._owner.rug_length(length)
        return self

    def get_length(self) -> float | None:
        """Read the explicit tick length fraction, or `None` when using the theme default."""
        return self._owner.get_rug_length()

    def clear_length(self) -> Rugplot:
        """Restore the theme default tick length."""
        self._owner.rug_length(None)
        return self

    def baseline(self, baseline: Literal["edge"] | float) -> Rugplot:
        """Set the perpendicular baseline anchor (`'edge'` or finite coordinate)."""
        self._owner.rug_baseline(baseline)
        return self

    def get_baseline(self) -> Literal["edge"] | float:
        """Read the authored rug baseline without preparing the plot."""
        return self._owner.get_rug_baseline()

    def clear_baseline(self) -> Rugplot:
        """Restore the default panel-edge baseline (`'edge'`)."""
        self._owner.rug_baseline("edge")
        return self


class Eventplot(
    _NumericX, _NumericY, _CategoricalX, _CategoricalY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _CategoricalScale, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def lane(self, lane: _CategoryInput) -> Eventplot:
        """Bind categorical lane identities on a flat `eventplot(time=...)` input."""
        self._owner.eventplot_lane(lane)
        return self

    def clear_lane(self) -> Eventplot:
        """Clear the optional categorical lane column."""
        self._owner.eventplot_lane(None)
        return self

    def line_offsets(self, offsets: _DirectAxis) -> Eventplot:
        """Set per-lane center coordinates (`DataRole.LINE_OFFSETS`) in the lane domain."""
        self._owner.eventplot_line_offsets(offsets)
        return self

    def clear_line_offsets(self) -> Eventplot:
        """Clear per-lane center coordinates, restoring categorical/default lane placement."""
        self._owner.eventplot_line_offsets(None)
        return self

    def line_lengths(self, lengths: _DirectAxis) -> Eventplot:
        """Set per-lane full tick lengths (`DataRole.LINE_LENGTHS`) in the lane domain."""
        self._owner.eventplot_line_lengths(lengths)
        return self

    def clear_line_lengths(self) -> Eventplot:
        """Clear per-lane full tick lengths, restoring fixed style length."""
        self._owner.eventplot_line_lengths(None)
        return self

    def orientation(self, orientation: Literal["horizontal", "vertical"]) -> Eventplot:
        """Select eventplot orientation (`'horizontal'` by default: time on X, lanes on Y)."""
        self._owner.eventplot_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["horizontal", "vertical"]:
        """Read the authored eventplot orientation without preparing the plot."""
        return self._owner.get_eventplot_orientation()

    def length(self, length: float | Literal["theme"] | None) -> Eventplot:
        """Set fixed style tick length fraction in `[0, 1]`, or `'theme'`/`None` for default."""
        self._owner.eventplot_length(length)
        return self

    def get_length(self) -> float | None:
        """Read the explicit fixed style tick length fraction, or `None` for the default."""
        return self._owner.get_eventplot_length()

    def clear_length(self) -> Eventplot:
        """Restore the default fixed style tick length."""
        self._owner.eventplot_length(None)
        return self


class Timeline(
    _NumericX, _NumericY, _CategoricalY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _CategoricalScale, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def lane(self, lane: _CategoryInput) -> Timeline:
        """Bind categorical lane identities (`DataRole.LANE`), mutually exclusive with `lane_extent`."""
        self._owner.timeline_lane(lane)
        return self

    def clear_lane(self) -> Timeline:
        """Clear the optional categorical lane column, returning to a single implicit lane."""
        self._owner.timeline_lane(None)
        return self

    def lane_extent(
        self,
        lane_lower: _NumericInput,
        lane_height: _NumericInput,
    ) -> Timeline:
        """Bind paired per-entity vertical lower bounds and positive full heights."""
        self._owner.timeline_lane_extent(lane_lower, lane_height)
        return self

    def clear_lane_extent(self) -> Timeline:
        """Clear per-entity `lane_lower`/`lane_height`, restoring categorical lane placement."""
        self._owner.timeline_lane_extent(None, None)
        return self

    def overlap(self, overlap: Literal["overlay", "pack"]) -> Timeline:
        """Select categorical overlap placement (`'overlay'` by default, or `'pack'`)."""
        self._owner.timeline_overlap(overlap)
        return self

    def get_overlap(self) -> Literal["overlay", "pack"]:
        """Read the authored timeline overlap placement without preparing the plot."""
        return self._owner.get_timeline_overlap()

    def clear_overlap(self) -> Timeline:
        """Restore the default `'overlay'` overlap placement."""
        self._owner.timeline_overlap("overlay")
        return self


class Euler(Plot):
    """Area-fitted Euler diagram or explicit schematic Venn diagram."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def weights(self, values: _NumericInput) -> Euler:
        """Attach observation weights and use the resulting exclusive masses."""
        self._owner.euler_weights(values)
        return self

    def mode(self, value: EulerMode | Literal["euler", "venn"]) -> Euler:
        """Set the diagram's mode."""
        self._owner.euler_mode(value)
        return self

    def get_mode(self) -> EulerMode:
        """Read the authored mode."""
        return self._owner.get_euler_mode()

    def shape(self, value: EulerShape | Literal["circle", "ellipse"]) -> Euler:
        """Set the diagram's shape."""
        self._owner.euler_shape(value)
        return self

    def get_shape(self) -> EulerShape:
        """Read the authored shape."""
        return self._owner.get_euler_shape()

    def seed(self, value: int) -> Euler:
        """Set the diagram's seed."""
        self._owner.euler_seed(value)
        return self

    def get_seed(self) -> int:
        """Read the authored seed."""
        return self._owner.get_euler_seed()

    def max_iterations(self, value: int) -> Euler:
        """Set the diagram's max iterations."""
        self._owner.euler_max_iterations(value)
        return self

    def get_max_iterations(self) -> int:
        """Read the authored max iterations."""
        return self._owner.get_euler_max_iterations()

    def area_tolerance(self, value: float) -> Euler:
        """Set the diagram's area tolerance."""
        self._owner.euler_area_tolerance(value)
        return self

    def get_area_tolerance(self) -> float:
        """Read the authored area tolerance."""
        return self._owner.get_euler_area_tolerance()

    def allow_approximate(self, value: bool) -> Euler:
        """Set the diagram's allow approximate."""
        self._owner.euler_allow_approximate(value)
        return self

    def get_allow_approximate(self) -> bool:
        """Read the authored allow approximate."""
        return self._owner.get_euler_allow_approximate()

    def region_labels(self, value: bool) -> Euler:
        """Set the diagram's region labels."""
        self._owner.euler_region_labels(value)
        return self

    def get_region_labels(self) -> bool:
        """Read the authored region labels."""
        return self._owner.get_euler_region_labels()

    def missing(self, value: SetMissingPolicy | Literal["reject", "omit_null"]) -> Euler:
        """Set the diagram's missing."""
        self._owner.euler_missing(value)
        return self

    def get_missing(self) -> SetMissingPolicy:
        """Read the authored missing."""
        return self._owner.get_euler_missing()

    def boundaries(self, value: Geometry2D) -> Euler:
        """Set the diagram's boundaries."""
        self._owner.euler_boundaries(value)
        return self

    def get_boundaries(self) -> Geometry2D | None:
        """Read the authored boundaries."""
        return self._owner.get_euler_boundaries()

    def stat_result(
        self,
        *,
        panel: PanelPath | None = None,
        cancel: CancelToken | None = None,
    ) -> EulerResult:
        """Compute the same exclusive region measurements used for drawing."""
        return cast(EulerResult, self._owner.stat_result(panel=panel, cancel=cancel))


class Upset(Plot):
    """UpSet plot for exact set-membership intersection analysis."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def weights(self, values: _NumericInput) -> Upset:
        """Attach nonnegative observation weights (switches indicator mode to mass)."""
        self._owner.upset_weights(values)
        return self

    def intersection_mode(self, mode: IntersectionMode | Literal["exclusive", "inclusive"]) -> Upset:
        """Choose exclusive or inclusive intersection aggregation."""
        self._owner.upset_intersection_mode(mode)
        return self

    def get_intersection_mode(self) -> IntersectionMode:
        """Read the authored intersection display mode."""
        return self._owner.get_upset_intersection_mode()

    def sort_by(self, sort: IntersectionSort | Literal["input", "cardinality", "degree"]) -> Upset:
        """Choose intersection display ordering."""
        self._owner.upset_sort_by(sort)
        return self

    def get_sort_by(self) -> IntersectionSort:
        """Read the authored intersection sort order."""
        return self._owner.get_upset_sort_by()

    def min_intersection(self, threshold: float) -> Upset:
        """Filter displayed intersections to those with count/mass at least `threshold`."""
        self._owner.upset_min_intersection(threshold)
        return self

    def clear_min_intersection(self) -> Upset:
        """Clear any `min_intersection` display filter."""
        self._owner.upset_clear_min_intersection()
        return self

    def get_min_intersection(self) -> int | float | None:
        """Read the authored `min_intersection` display filter."""
        return self._owner.get_upset_min_intersection()

    def max_intersections(self, limit: int | None) -> Upset:
        """Limit the number of displayed intersections (positive integer or `None`)."""
        self._owner.upset_max_intersections(limit)
        return self

    def get_max_intersections(self) -> int | None:
        """Read the authored `max_intersections` display cap."""
        return self._owner.get_upset_max_intersections()

    def include_outside(self, include: bool) -> Upset:
        """Choose whether the empty/outside (`()`) combination is included."""
        self._owner.upset_include_outside(include)
        return self

    def get_include_outside(self) -> bool:
        """Read whether the outside (`()`) combination is included."""
        return self._owner.get_upset_include_outside()

    def include_empty_subsets(self, include: bool) -> Upset:
        """Choose whether zero-valued non-empty subsets are included."""
        self._owner.upset_include_empty_subsets(include)
        return self

    def get_include_empty_subsets(self) -> bool:
        """Read whether zero-valued non-empty subsets are included."""
        return self._owner.get_upset_include_empty_subsets()

    def missing(self, policy: SetMissingPolicy | Literal["reject", "omit_null"]) -> Upset:
        """Select missing-indicator/missing-weight policy (`reject` or `omit_null`)."""
        self._owner.upset_missing(policy)
        return self

    def get_missing(self) -> SetMissingPolicy:
        """Read the authored missing-indicator policy."""
        return self._owner.get_upset_missing()

    def attribute_panel(
        self,
        draw: _Draw,
        *,
        draw_options: Mapping[str, object] | None = None,
    ) -> Upset:
        """Mount an attribute sub-panel aligned with the displayed intersections."""
        self._owner.upset_attribute_panel(_draw_request(draw, draw_options))
        return self

    def get_panel(self, path: PanelPath) -> Plot:
        """Snapshot an explicitly mounted attribute sub-panel."""
        return self._owner.get_panel(path)

    def stat_result(
        self,
        *,
        panel: PanelPath | None = None,
        cancel: CancelToken | None = None,
    ) -> UpsetResult:
        """Prepare the exact `UpsetResult` without rendering."""
        return cast(UpsetResult, self._owner.stat_result(panel=panel, cancel=cancel))


_NO_BAR_QUANTITY = cast("_BarQuantityInput", _UNSET)


class Ohlc(
    _NumericX, _NumericY, _Facet, _Guides, _Annotations, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def style(self, style: Literal["candle", "ticks"]) -> Ohlc:
        """Select the OHLC representation (`'candle'` by default, or `'ticks'`)."""
        self._owner.ohlc_style(style)
        return self

    def get_style(self) -> Literal["candle", "ticks"]:
        """Read the authored OHLC style without preparing the plot."""
        return self._owner.get_ohlc_style()

    def clear_style(self) -> Ohlc:
        """Restore the default `'candle'` representation."""
        self._owner.ohlc_style("candle")
        return self

    def bar_width(
        self,
        width: MarkWidth | None = None,
        *,
        data: _BarQuantityInput = _NO_BAR_QUANTITY,
        duration: _BarQuantityInput = _NO_BAR_QUANTITY,
        px: _BarQuantityInput = _NO_BAR_QUANTITY,
    ) -> Ohlc:
        """Set full OHLC entity width via `MarkWidth` or one of `data=`, `duration=`, or `px=`."""
        if width is not None:
            if any(value is not _UNSET for value in (data, duration, px)):
                raise TypeError("bar_width accepts either a MarkWidth or one unit keyword")
            self._owner.bar_width("native", width)
            return self
        choices = [("data", data), ("duration", duration), ("px", px)]
        present = [(unit, value) for unit, value in choices if value is not _UNSET]
        if len(present) != 1:
            raise TypeError("bar_width requires exactly one of data, duration or px")
        unit, value = present[0]
        self._owner.bar_width(unit, value)
        return self

    def get_bar_width(self) -> MarkWidth | None:
        """Read the authored OHLC width declaration without preparing the plot."""
        return self._owner.get_bar_width()

    def clear_bar_width(self) -> Ohlc:
        """Restore automatic local positive-spacing width."""
        self._owner.clear_bar_width()
        return self


class Qq(
    _NumericX, _NumericY, _Facet, _Guides, _Annotations, _Outline,
    _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> ProbabilityPlotResult:
        """Prepare the actual scientific result without rendering."""
        return cast(ProbabilityPlotResult, self._owner.stat_result(panel=panel, cancel=cancel))

    def reference_line(self, line: Literal["quartiles", "identity", "hidden"]) -> Qq:
        self._owner.qq_reference_line(line)
        return self


class PointInterval(
    _IntervalSelection, _StatResult,
    _NativeScale, _NumericX, _NumericY, _CategoricalY, _Facet, _Guides, _Annotations, _Outline,
    _CategoryOrder, _ZeroLine, _EstimateDetails, _EstimateStatusMethods,
    _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class _PathStroke(_ContinuousColor):
    __slots__ = ()

    def line_color(
        self, *,
        vertices: ColorChannel | _NumericColumnInput | _CategoryInput | Sequence[_ColorInput] | None = None,
        segments: ColorChannel | _NumericColumnInput | _CategoryInput | Sequence[_ColorInput] | None = None,
    ) -> Self:
        """Map a stroke to original vertices or to outgoing segments in source order."""
        if (vertices is None) == (segments is None):
            raise TypeError("line_color requires exactly one of vertices or segments")
        values = vertices if segments is None else segments
        if isinstance(values, (list, tuple)) and values and all(
            isinstance(v, (Color, OpaqueColor)) or (isinstance(v, str) and v.startswith("#"))
            for v in values
        ):
            values = ColorChannel.literal(cast(Sequence[_ColorInput], values))
        self._owner.line_color(segments is not None, values)
        return self

    def line_segments(self) -> tuple[tuple[int, int], ...]:
        """Return ordered original endpoint slots in compact segment color order."""
        return tuple(self._owner.line_segments())

    def clear_line_color(self) -> Self:
        self._owner.line_color(False, None)
        return self


class Line(
    _PathStroke, _Gaps, _NumericX, _NumericY, _Hue, _Group, _Facet, _SeriesKey, _Guides, _Annotations, _Outline,
    _CategoricalScale, _Markers, _PointAlpha, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def band(
        self, lower: _NumericInput | _NumericRectangle,
        upper: _NumericInput | _NumericRectangle,
    ) -> Line:
        self._owner.line_band(lower, upper)
        return self

    @overload
    def band_levels(
        self,
        bands: _native.IntervalBands,
        /,
        *,
        unit: Unit | str | None = None,
    ) -> Line: ...

    @overload
    def band_levels(
        self,
        *,
        levels: _DirectNumericColumn | Iterable[float],
        lower: _Array | _native.NdArray[float] | Iterable[_NumericColumnInput | Iterable[float | None]],
        upper: _Array | _native.NdArray[float] | Iterable[_NumericColumnInput | Iterable[float | None]],
        unit: Unit | str | None = None,
    ) -> Line: ...

    def band_levels(
        self,
        bands: _native.IntervalBands | None = None,
        *,
        levels: _DirectNumericColumn | Iterable[float] | None = None,
        lower: _Array | _native.NdArray[float] | Iterable[_NumericColumnInput | Iterable[float | None]] | None = None,
        upper: _Array | _native.NdArray[float] | Iterable[_NumericColumnInput | Iterable[float | None]] | None = None,
        unit: Unit | str | None = None,
    ) -> Line:
        self._owner.line_band_levels(
            bands, levels=levels, lower=lower, upper=upper, unit=unit,
        )
        return self

    def get_band_levels(self) -> _native.IntervalBands | None:
        return self._owner.get_band_levels()

    def line_width(
        self,
        values: _NumericColumnInput,
        scale: WidthScale | None = None,
        *,
        name: str = "Width",
    ) -> Line:
        self._owner.line_width(values, scale, name)
        return self

    def line_width_legend(self, visible: bool) -> Line:
        self._owner.line_width_legend(visible)
        return self

    def get_line_width_label(self) -> Text | None:
        return self._owner.get_line_width_label()

    def line_width_label(self, label: TextInput) -> Line:
        self._owner.line_width_label(label)
        return self

    def connection(self, connection: _ConnectionInput) -> Line:
        self._owner.connection(connection)
        return self

    def get_connection(self) -> _ConnectionReadback:
        return self._owner.get_connection()

    def sampling(self, sampling: CurveSampling) -> Line:
        self._owner.curve_sampling(sampling)
        return self

    def domain(
        self,
        domain: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain | Literal["host_axis"] | None = None,
        *,
        data: _DataSource | None = None,
        nodes: _NumericInput | None = None,
    ) -> Line:
        self._owner.curve_domain(domain, data=data, nodes=nodes)
        return self

    def get_domain(self) -> CurveDomain | None:
        return self._owner.get_curve_domain()

    def get_sampling(self) -> CurveSampling | None:
        return self._owner.get_curve_sampling()

    def get_function(self) -> Function | Callable[[float], float | None] | None:
        return cast(
            "Function | Callable[[float], float | None] | None",
            self._owner.get_curve_function(),
        )

    def sample_result(
        self,
        *,
        panel: PanelPath | None = None,
        cancel: CancelToken | None = None,
    ) -> SampleResult:
        return self._owner.sample_result(panel=panel, cancel=cancel)

    def line_width_label_format(self, format: _NumericFormatInput | None) -> Line:
        """Set or clear numeric formatting on line-width legend labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.numeric_format(format, target="line_width_label")
        return self

    @overload
    def point_layer(
        self, data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
        labels: _CategoryInput | None = None, color: _ColorInput | None = None,
        radius: int | None = None, alpha: float | None = None,
        legend_label: None = None, label_text_layout: TextLayout | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: _ResultKeys | None = None, split_row: _ResultKeys | None = None,
        split_column: _ResultKeys | None = None,
    ) -> Line: ...

    @overload
    def point_layer(
        self, data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
        labels: _CategoryInput | None = None, color: _ColorInput | None = None,
        radius: int | None = None, alpha: float | None = None,
        legend_label: TextInput,
        legend_label_style: TextTheme | None = ...,
        legend_label_layout: TextLayout | None = ...,
        label_text_layout: TextLayout | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: _ResultKeys | None = None, split_row: _ResultKeys | None = None,
        split_column: _ResultKeys | None = None,
    ) -> Line: ...

    @overload
    def point_layer(
        self, data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
        labels_at: _LabelInput, color: _ColorInput | None = None,
        radius: int | None = None, alpha: float | None = None,
        legend_label: None = None, label_text_layout: TextLayout | None = None,
        label_layout: TextLayout | None = None, label_color: _ColorInput | None = None,
        label_alpha: float | None = None, label_syntax: TextSyntax | None = None,
        label_repel: LabelRepel | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: _ResultKeys | None = None, split_row: _ResultKeys | None = None,
        split_column: _ResultKeys | None = None,
    ) -> Line: ...

    @overload
    def point_layer(
        self, data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
        labels_at: _LabelInput, color: _ColorInput | None = None,
        radius: int | None = None, alpha: float | None = None,
        legend_label: TextInput,
        legend_label_style: TextTheme | None = ...,
        legend_label_layout: TextLayout | None = ...,
        label_text_layout: TextLayout | None = None,
        label_layout: TextLayout | None = None, label_color: _ColorInput | None = None,
        label_alpha: float | None = None, label_syntax: TextSyntax | None = None,
        label_repel: LabelRepel | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: _ResultKeys | None = None, split_row: _ResultKeys | None = None,
        split_column: _ResultKeys | None = None,
    ) -> Line: ...

    def point_layer(
        self, data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
        labels: _CategoryInput | None = None, color: _ColorInput | None = None,
        radius: int | None = None, alpha: float | None = None,
        legend_label: TextInput | None = None,
        legend_label_style: TextTheme | None = cast(TextTheme | None, _UNSET),
        legend_label_layout: TextLayout | None = cast(TextLayout | None, _UNSET),
        label_text_layout: TextLayout | None = None,
        labels_at: _LabelInput | None = None,
        label_layout: TextLayout | None = None, label_color: _ColorInput | None = None,
        label_alpha: float | None = None, label_syntax: TextSyntax | None = None,
        label_repel: LabelRepel | None = None,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
        split: _ResultKeys | None = None,
        split_row: _ResultKeys | None = None,
        split_column: _ResultKeys | None = None,
    ) -> Line:
        """Append an independent point overlay layer on this line plot.

        ``color`` and ``label_color`` accept ``Color``, ``OpaqueColor``, ASCII
        hex ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced named color (``css:``,
        ``xkcd:``, ``crayon:``).
        """
        self._owner.line_point_layer(
            data, x, y, labels, color, radius, alpha, legend_label,
            legend_label_style, legend_label_layout, label_text_layout, _UNSET,
            labels_at, label_layout, label_color, label_alpha, label_syntax, label_repel,
            facet, target, split, split_row, split_column,
        )
        return self


class Step(
    _NumericX, _NumericY, _CategoricalX, _Hue, _Group, _Facet, _Guides, _Annotations,
    _Outline, _CategoricalScale, _Markers, _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def where(self, where: Literal["pre", "post", "mid"]) -> Step:
        self._owner.step_where(where)
        return self

    def get_where(self) -> Literal["pre", "post", "mid"]:
        return self._owner.get_step_where()


class Stairs(
    _NumericX, _NumericY, _Guides, _Annotations, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def baseline(self, baseline: _BarBaselineInput | None) -> Stairs:
        if baseline is None:
            self._owner.clear_baseline()
        else:
            self._owner.baseline(baseline)
        return self

    def clear_baseline(self) -> Stairs:
        self._owner.clear_baseline()
        return self

    def get_baseline(self) -> Baseline | None:
        return self._owner.get_baseline()

    def fill(self, enabled: bool = True) -> Stairs:
        self._owner.stairs_fill(enabled)
        return self

    def get_fill(self) -> bool:
        return self._owner.get_stairs_fill()

    def close_chord(self, enabled: bool = True) -> Stairs:
        self._owner.stairs_close_chord(enabled)
        return self

    def get_close_chord(self) -> bool:
        return self._owner.get_stairs_close_chord()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> Stairs:
        self._owner.stairs_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        return self._owner.get_stairs_orientation()


class Trajectory(
    _Gaps, _NumericX, _NumericY, _CategoricalX, _Hue, _Facet, _Guides, _Annotations,
    _Outline, _CategoricalScale, _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class LinePath(
    _PathStroke, _Gaps, _NumericX, _NumericY, _Hue, _Facet, _Guides, _Annotations, _Outline,
    _CategoricalScale, _Markers, _PointAlpha, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def style(self, style: Literal["neutral", "hue"]) -> LinePath:
        self._owner.style(style)
        return self

    def connection(self, connection: _ConnectionInput) -> LinePath:
        self._owner.connection(connection)
        return self

    def get_connection(self) -> _ConnectionReadback:
        return self._owner.get_connection()

    def normal_band(
        self,
        error: _NumericInput,
        metric: _native.NormalMetric | Literal["isotropic"] | tuple[float, float] | None = None,
        normals: object | None = None,
    ) -> LinePath:
        self._owner.normal_band(error, metric, normals)
        return self

    def normals(self, normals: object) -> LinePath:
        self._owner.normals(normals)
        return self

    def clear_normal_band(self) -> LinePath:
        self._owner.clear_normal_band()
        return self

    def clear_normals(self) -> LinePath:
        self._owner.clear_normals()
        return self

    def get_normal_metric(self) -> _native.NormalMetric | None:
        return self._owner.get_normal_metric()

    def sampling(self, sampling: CurveSampling) -> LinePath:
        self._owner.curve_sampling(sampling)
        return self

    def parameter(
        self,
        parameter: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain | None = None,
        *,
        data: _DataSource | None = None,
        nodes: _NumericInput | None = None,
    ) -> LinePath:
        self._owner.curve_parameter(parameter, data=data, nodes=nodes)
        return self

    def periodic(self, periodic: bool = True) -> LinePath:
        self._owner.curve_periodic(periodic)
        return self

    def parameter_unit(self, unit: Unit | str) -> LinePath:
        self._owner.curve_parameter_unit(unit)
        return self

    def get_domain(self) -> CurveDomain | None:
        return self._owner.get_curve_domain()

    def get_sampling(self) -> CurveSampling | None:
        return self._owner.get_curve_sampling()

    def get_function(
        self,
    ) -> ParametricFunction | Callable[[float], tuple[float, float] | None] | None:
        return cast(
            "ParametricFunction | Callable[[float], tuple[float, float] | None] | None",
            self._owner.get_curve_function(),
        )

    def get_periodic(self) -> bool | None:
        return self._owner.get_curve_periodic()

    def sample_result(
        self,
        *,
        panel: PanelPath | None = None,
        cancel: CancelToken | None = None,
    ) -> SampleResult:
        return self._owner.sample_result(panel=panel, cancel=cancel)


class Interaction(
    _IntervalSelection, _StatResult,
    _NumericY, _CategoricalX, _Hue, _Facet, _Guides, _Annotations, _Outline,
    _CategoricalScale, _Markers, _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def connectors(self, visible: bool) -> Interaction:
        self._owner.connectors(visible)
        return self

    def styles(self, entries: Sequence[InteractionStyle]) -> Interaction:
        self._owner.styles(entries)
        return self


class Coefficient(
    _IntervalSelection, _StatResult,
    _NumericX, _CategoricalY, _Facet, _Guides, _Annotations, _Outline,
    _EstimateDetails, _EstimateStatusMethods, _SignificanceStyle, _AttachedSignificance,
    _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def reference_line(self, value: float) -> Coefficient:
        self._owner.coefficient_reference_line(value)
        return self

    def estimate_labels(self, visible: bool) -> Coefficient:
        self._owner.estimate_labels(visible)
        return self

    def estimate_label_format(self, format: _NumericFormatInput | None) -> Coefficient:
        """Set or clear numeric formatting on estimate detail labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.estimate_label_format(format)
        return self


class Forest(
    _IntervalSelection, _StatResult,
    _NumericX, _CategoricalY, _Facet, _Guides, _Annotations, _Outline,
    _EstimateDetails, _EstimateStatusMethods, _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class Dumbbell(
    _NativeScale, _NumericX, _NumericY, _CategoricalY, _Group, _Facet, _Guides, _Annotations, _Outline,
    _PointAlpha, _LineAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class ConfusionNormalization(str, _Enum):
    __module__ = "lichtung_plot.plots"
    TRUE = "true"
    PRED = "pred"
    ALL = "all"


class ConfusionAnnotation(str, _Enum):
    __module__ = "lichtung_plot.plots"
    NONE = "none"
    COUNT = "count"
    MASS = "mass"
    PROPORTION = "proportion"
    BOTH = "both"


_ConfusionNorm: TypeAlias = Literal["true", "pred", "all"] | ConfusionNormalization
_ConfusionLabel: TypeAlias = (
    Literal["none", "count", "mass", "proportion", "both"] | ConfusionAnnotation
)


class ConfusionMatrix(
    _CategoricalX, _CategoricalY, _Annotations, _ContinuousColor, _FillAlpha, Plot,
):
    """One full original class domain, with true rows and predicted columns."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def confusion_result(self) -> _native.ConfusionResult:
        """Read unmasked quantities, original keys and pair membership."""
        return self._owner.confusion_result()

    def normalize(self, by: _ConfusionNorm | None) -> ConfusionMatrix:
        self._owner.confusion_normalize(by)
        return self

    def annotation(self, mode: _ConfusionLabel | None) -> ConfusionMatrix:
        self._owner.confusion_annotation(mode)
        return self

    def highlight_diagonal(self, enabled: bool) -> ConfusionMatrix:
        self._owner.highlight_diagonal(enabled)
        return self

    def display_mask(self, values: _BooleanInput | _native.CellValues | None) -> ConfusionMatrix:
        self._owner.confusion_display_mask(values)
        return self

    def get_display_mask(self) -> _native.BooleanValues | None:
        return self._owner.get_display_mask()

    def get_display_mask_table(self) -> _native.CellValues | None:
        return self._owner.get_display_mask_table()

    def cell_value_format(self, format: _NumericFormatInput | None) -> ConfusionMatrix:
        self._owner.cell_value_format(format)
        return self

    def proportion_format(self, format: _NumericFormatInput | None) -> ConfusionMatrix:
        self._owner.proportion_format(format)
        return self

    def value_text_layout(self, layout: TextLayout) -> ConfusionMatrix:
        self._owner.value_text_layout(layout)
        return self

    def x_category_order(self, order: _HeatmapOrder) -> ConfusionMatrix:
        self._owner.x_category_order(order)
        return self

    def y_category_order(self, order: _HeatmapOrder) -> ConfusionMatrix:
        self._owner.y_category_order(order)
        return self


class Heatmap(
    _CategoricalX, _CategoricalY, _Facet, _Annotations, _ContinuousColor, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    @overload
    def layout(self, layout: Literal["cartesian"]) -> Heatmap: ...

    @overload
    def layout(
        self, layout: Literal["lower_triangle", "upper_triangle"], *, diagonal: bool
    ) -> Heatmap: ...

    def layout(
        self, layout: Literal["cartesian", "lower_triangle", "upper_triangle"],
        *, diagonal: bool = cast(bool, _UNSET),
    ) -> Heatmap:
        self._owner.layout(layout, diagonal, _UNSET)
        return self

    def annotations(self, visible: bool) -> Heatmap:
        self._owner.annotations(visible)
        return self

    def cell_value_format(self, format: _NumericFormatInput | None) -> Heatmap:
        """Set or clear numeric formatting on heatmap cell annotations.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.cell_value_format(format)
        return self

    def x_category_order(self, order: _HeatmapOrder) -> Heatmap:
        self._owner.x_category_order(order)
        return self

    def y_category_order(self, order: _HeatmapOrder) -> Heatmap:
        self._owner.y_category_order(order)
        return self

    def x_labels(self, labels: list[str] | tuple[str, ...]) -> Heatmap:
        self._owner.x_labels(labels)
        return self

    def y_labels(self, labels: _CategoryInput) -> Heatmap:
        self._owner.y_labels(labels)
        return self

    def display_mask(self, values: _BooleanInput | _native.CellValues | None) -> Heatmap:
        """Hide true cells from rendering and automatic color limits. None reveals them."""
        self._owner.display_mask(values)
        return self

    def get_display_mask_table(self) -> _native.CellValues | None:
        """Read the keyed table in its original auxiliary order, if supplied."""
        return self._owner.get_display_mask_table()

    def get_annotation_values_table(self) -> _native.CellValues | None:
        """Read the keyed table in its original auxiliary order, if supplied."""
        return self._owner.get_annotation_values_table()

    def get_display_mask(self) -> _native.BooleanValues | None:
        """Read the original Boolean mask in input order."""
        return self._owner.get_display_mask()

    def annotation_values(
        self,
        values: _NativeNumericColumn | _NativeCategoryColumn | _NumericRectangle
        | Sequence[Sequence[str | Text | None]] | _Series | _SingleColumn
        | Sequence[str | Text | None] | _native.NumericValues | _native.CategoryValues
        | _native.TextValues | _native.CellValues | None,
    ) -> Heatmap:
        """Set independent numbers or literal text. None restores fill labels.

        Use annotations(True) to show labels. Cell formatting applies to numbers.
        """
        self._owner.annotation_values(values)
        return self

    def get_annotation_values(self) -> _native.NumericValues | _native.TextValues | None:
        """Read the captured annotation column before display masking."""
        return self._owner.get_annotation_values()

    def highlight_cells(self, values: _BooleanInput) -> Heatmap:
        self._owner.highlight_cells(values)
        return self

    def value_text_layout(self, layout: TextLayout) -> Heatmap:
        self._owner.value_text_layout(layout)
        return self

    def null_row_text_layout(self, layout: TextLayout) -> Heatmap:
        self._owner.null_row_text_layout(layout)
        return self

    @overload
    def heatmap_null_row_annotation(self, row_label: _native.HeatmapNullRowAnnotation) -> Heatmap: ...

    @overload
    def heatmap_null_row_annotation(
        self, row_label: str, text: TextInput, *,
        style: TextTheme | None = ..., layout: TextLayout | None = ...,
    ) -> Heatmap: ...

    def heatmap_null_row_annotation(
        self, row_label: str | _native.HeatmapNullRowAnnotation,
        text: TextInput = cast(TextInput, _UNSET), *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Heatmap:
        self._owner.heatmap_null_row_annotation(row_label, text, style, layout, _UNSET)
        return self


def _set_bar_spacing(
    owner: _native._PlotOwner,
    spacing: Literal["comfort", "compact"] | BarSpacing | None,
    *,
    gap: _BarQuantityInput,
    data: _BarQuantityInput,
    duration: _BarQuantityInput,
    px: _BarQuantityInput,
) -> None:
    if spacing is not None:
        if any(value is not _UNSET for value in (gap, data, duration, px)):
            raise TypeError("spacing accepts either a rule or one gap declaration")
        if isinstance(spacing, BarSpacing):
            owner.spacing_value("native", spacing)
        else:
            owner.spacing(spacing)
        return
    choices = [("fraction", gap), ("data", data), ("duration", duration), ("px", px)]
    present = [(unit, value) for unit, value in choices if value is not _UNSET]
    if len(present) != 1:
        raise TypeError("spacing requires one of gap, data, duration or px")
    unit, value = present[0]
    owner.spacing_value(unit, value)


class _WeightedSamples(_Handle):
    __slots__ = ()

    @overload
    def weights(
        self: _H, values: _NumericColumnInput | None, *, kind: Literal["case"] = "case",
    ) -> _H: ...

    @overload
    def weights(
        self: _H, values: _Frequencies, *, kind: Literal["frequency"],
    ) -> _H: ...

    def weights(
        self: _H, values: _SampleWeights | None, *, kind: Literal["case", "frequency"] = "case",
    ) -> _H:
        """Bind relative mass or integer repetition counts. Pass None to clear."""
        self._owner.sample_weights(values, kind)
        return self

    def get_weights(self) -> _native.NumericValues | _native.IntegerValues | None:
        return self._owner.get_sample_weights()

    def get_weight_kind(self) -> Literal["case", "frequency"] | None:
        weights = self.get_weights()
        if weights is None:
            return None
        return "frequency" if isinstance(weights, _native.IntegerValues) else "case"


class DotplotBinningInfo(TypedDict):
    method: Literal["dotdensity", "histodot"]
    bin_width: float | None
    bin_edges: tuple[float, ...] | None
    bin_closure: Literal["left", "right"] | None


class Dotplot(
    _WeightedSamples, _NumericX, _NumericY, _Hue, _Group, _Facet,
    _Guides, _Annotations, _Outline, _CategoricalScale, _PointAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def binning(
        self,
        method: Literal["dotdensity", "histodot"] = "dotdensity",
        *,
        bin_width: float | None = None,
        bin_edges: _BinEdgesInput | None = None,
        bin_closure: Literal["left", "right"] | None = None,
    ) -> Dotplot:
        """Select Wilkinson `'dotdensity'` or fixed-edge `'histodot'` sample binning."""
        self._owner.dotplot_binning(
            method,
            bin_width=bin_width,
            bin_edges=bin_edges,
            bin_closure=bin_closure,
        )
        return self

    def get_binning(self) -> DotplotBinningInfo:
        """Read the authored sample binning policy."""
        return cast(DotplotBinningInfo, self._owner.get_dotplot_binning())

    def bin_scope(
        self,
        scope: Literal["group", "panel", "plot"] | None = None,
        *,
        by: Sequence[GroupDimension | str] | None = None,
    ) -> Dotplot:
        """Train dotplot bin width/edges over the selected population (`'group'` by default)."""
        self._owner.distribution_scope(scope, by)
        return self

    def get_bin_scope(self) -> Literal["group", "panel", "plot"] | tuple[GroupDimension | str, ...]:
        """Return the chosen binning scope or ordered grouping dimensions."""
        return self._owner.get_distribution_scope()

    def quantiles(self, count: int) -> Dotplot:
        """Select equal-probability quantile dot mode with `count` dots at `(i + 0.5) / count`."""
        self._owner.dotplot_quantiles(count)
        return self

    def get_quantiles(self) -> int | None:
        """Read the configured equal-probability quantile dot count, if in sample quantile mode."""
        return self._owner.get_dotplot_quantiles()

    def layout(self, layout: Literal["stack", "weave", "swarm"]) -> Dotplot:
        """Select the equal-probability quantile dot layout (`'stack'`, `'weave'`, or `'swarm'`)."""
        self._owner.dotplot_layout(layout)
        return self

    def get_layout(self) -> Literal["stack", "weave", "swarm"]:
        """Read the authored quantile dot layout."""
        return self._owner.get_dotplot_layout()

    def stack_direction(
        self, direction: Literal["up", "down", "center", "center_whole", "centerwhole"],
    ) -> Dotplot:
        """Select dot stacking direction (`'up'`, `'down'`, `'center'`, or `'center_whole'`)."""
        self._owner.dotplot_stack_direction(direction)
        return self

    def get_stack_direction(self) -> Literal["up", "down", "center", "center_whole"]:
        """Read the authored dot stacking direction."""
        return self._owner.get_dotplot_stack_direction()

    def dot_size(self, size: float) -> Dotplot:
        """Set the positive finite dot diameter scale multiplier (default `1.0`)."""
        self._owner.dotplot_dot_size(size)
        return self

    def get_dot_size(self) -> float:
        """Read the authored dot diameter scale multiplier."""
        return self._owner.get_dotplot_dot_size()

    def stack_ratio(self, ratio: float) -> Dotplot:
        """Set the positive finite spacing ratio between stacked dots (default `1.0`)."""
        self._owner.dotplot_stack_ratio(ratio)
        return self

    def get_stack_ratio(self) -> float:
        """Read the authored stack spacing ratio."""
        return self._owner.get_dotplot_stack_ratio()

    def orientation(self, orientation: Literal["horizontal", "vertical"]) -> Dotplot:
        """Select dotplot orientation (`'horizontal'` by default: value on X, stack on Y)."""
        self._owner.dotplot_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["horizontal", "vertical"]:
        """Read the authored dotplot orientation."""
        return self._owner.get_dotplot_orientation()

    def position(self, position: _BinPosition | None) -> Dotplot:
        """Arrange stacked dot groups (`'identity'`, `'stack'`, `'dodge'`, or `Position`)."""
        self._owner.position(_distribution_position(position, bins=True))
        return self

    def get_position(self) -> Position | None:
        """Read the authored position declaration before group layout."""
        return self._owner.get_position()

    def clear_weights(self) -> Dotplot:
        """Clear bound sample weights, returning to unweighted observations."""
        self._owner.sample_weights(None, "case")
        return self


class SummaryLine(
    _WeightedSamples, _NumericX, _NumericY, _CategoricalX, _Hue, _Group, _Facet, _SeriesKey,
    _Guides, _Annotations, _Outline, _CategoricalScale, _Markers, _PointAlpha, _LineAlpha,
    _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(
        self, *, panel: PanelPath | None = None, group: RawKey | GroupKey | None = None,
        cancel: CancelToken | None = None,
    ) -> StatResult:
        """Compute the actual grouped summary result without rendering."""
        key = group if group is None or isinstance(group, GroupKey) else GroupKey.single(group)
        return cast(StatResult, self._owner.stat_result(panel=panel, group=key, cancel=cancel))

    def statistic(self, statistic: _BarStatistic) -> SummaryLine:
        """Select the per-position summary statistic."""
        self._owner.statistic(statistic)
        return self

    def get_statistic(self) -> _BarStatistic:
        return cast(_BarStatistic, self._owner.get_statistic())

    def interval(self, interval: _SummaryInterval) -> SummaryLine:
        """Select a single- or multi-level interval policy, or None to hide bands."""
        self._owner.summary_interval(interval)
        return self

    def get_interval(self) -> DisplayInterval | None:
        return self._owner.get_summary_interval()

    def missing(self, policy: Literal["error", "omit_null"]) -> SummaryLine:
        """Select whether rows with null numeric inputs error or are omitted."""
        if policy == "omit_null":
            self._owner.summary_omit_null(True)
        elif policy == "error":
            self._owner.summary_omit_null(False)
        else:
            raise ValueError("missing must be 'error' or 'omit_null'")
        return self

    def get_omit_null(self) -> bool:
        return self._owner.get_summary_omit_null()

    def output_unit(self, unit: str | Unit | None) -> SummaryLine:
        """Declare or clear a custom estimator's output unit."""
        self._owner.summary_output_unit(unit)
        return self

    def get_output_unit(self) -> Unit | None:
        return self._owner.get_summary_output_unit()

    def sampling_units(self, units: _CategoryInput | None) -> SummaryLine:
        """Bind or clear independent sampling-unit keys for clustered bootstrap."""
        self._owner.summary_sampling_units(units)
        return self

    def get_sampling_units(self) -> _native.CategoryValues | None:
        return self._owner.get_summary_sampling_units()


_NO_BAR_VALUE = cast("_NumericInput", _UNSET)
_NO_SERIES_KEYS = cast("_PositionColumn", _UNSET)
_NO_BAR_MATRIX = cast("_BarMatrixInput", _UNSET)
_NO_BAR_BASELINE = cast("_BarBaselineInput | None", _UNSET)


class _SeriesPlacement(_Handle):
    __slots__ = ()

    def position(self, position: Position | Literal["identity", "dodge"] | None) -> Self:
        """Position series at their common anchor or in adjacent slots."""
        if isinstance(position, str):
            if position == "identity":
                position = Position.identity()
            elif position == "dodge":
                position = Position.dodge()
            else:
                raise ValueError("position must be identity or dodge")
        self._owner.position(position)
        return self

    def get_position(self) -> Position | None:
        """Return the declared placement, or None for the family default."""
        return self._owner.get_position()


class _BarExtent(_Handle):
    __slots__ = ()

    def bar_width(
        self,
        width: MarkWidth | None = None,
        *,
        slot: _BarQuantityInput = _NO_BAR_QUANTITY,
        data: _BarQuantityInput = _NO_BAR_QUANTITY,
        duration: _BarQuantityInput = _NO_BAR_QUANTITY,
        px: _BarQuantityInput = _NO_BAR_QUANTITY,
    ) -> Self:
        if width is not None:
            if any(value is not _UNSET for value in (slot, data, duration, px)):
                raise TypeError("bar_width accepts either a MarkWidth or one unit keyword")
            self._owner.bar_width("native", width)
            return self
        choices = [
            ("slot", slot),
            ("data", data),
            ("duration", duration),
            ("px", px),
        ]
        present = [(unit, value) for unit, value in choices if value is not _UNSET]
        if len(present) != 1:
            raise TypeError("bar_width requires exactly one of slot, data, duration or px")
        unit, value = present[0]
        self._owner.bar_width(unit, value)
        return self

    def get_bar_width(self) -> MarkWidth | None:
        return self._owner.get_bar_width()

    def clear_bar_width(self) -> Self:
        self._owner.clear_bar_width()
        return self

    def baseline(self, baseline: _BarBaselineInput) -> Self:
        self._owner.baseline(baseline)
        return self

    def get_baseline(self) -> Baseline | None:
        return self._owner.get_baseline()

    def clear_baseline(self) -> Self:
        self._owner.clear_baseline()
        return self

    def bar_align(self, align: Literal["center", "start", "end"]) -> Self:
        self._owner.bar_align(align)
        return self

    def get_bar_align(self) -> Literal["center", "start", "end"]:
        return cast(Literal["center", "start", "end"], self._owner.get_bar_align())

    def get_spacing(self) -> BarSpacing:
        return self._owner.get_spacing()

    def bar_labels(
        self,
        labels: BarLabels | None = None,
        *,
        value: _BarLabelValueInput | None = None,
        anchor: _BarLabelAnchorInput | None = None,
        text: _BarLabelTextInput | None = None,
        padding: _BarLabelPaddingInput | None = None,
        layout: TextLayout | None = None,
        color: _ColorInput | None = None,
        alpha: float | None = None,
    ) -> Self:
        """Attach value or authored text labels to prepared bar entities.

        Omitting arguments defaults to ``value="endpoint"`` and ``anchor="edge"``.
        ``anchor="error_end"`` places labels at the directed outer end of each
        drawn error bar and falls back to ``"edge"`` when no error bar is drawn.
        """
        self._owner.bar_labels(
            labels,
            value=value,
            anchor=anchor,
            text=text,
            padding=padding,
            layout=layout,
            color=color,
            alpha=alpha,
        )
        return self

    def get_bar_labels(self) -> BarLabels | None:
        return self._owner.get_bar_labels()

    def clear_bar_labels(self) -> Self:
        self._owner.clear_bar_labels()
        return self

    def bar_label_format(self, format: _NumericFormatInput | None) -> Self:
        """Set or clear numeric formatting on numeric bar labels."""
        self._owner.bar_label_format(format)
        return self


class Bar(
    _SeriesPlacement, _BarExtent, _IntervalSelection, _StatResult, _WeightedSamples,
    _NativeScale, _NumericX, _NumericY, _CategoricalX, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoryOrder, _CategoricalScale, _SignificanceStyle, _LineAlpha, _FillAlpha,
    _BarPointLayer, _AttachedSignificance, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def spacing(
        self,
        spacing: Literal["comfort", "compact"] | BarSpacing | None = None,
        *,
        gap: _BarQuantityInput = _NO_BAR_QUANTITY,
        data: _BarQuantityInput = _NO_BAR_QUANTITY,
        duration: _BarQuantityInput = _NO_BAR_QUANTITY,
        px: _BarQuantityInput = _NO_BAR_QUANTITY,
    ) -> Bar:
        _set_bar_spacing(self._owner, spacing, gap=gap, data=data, duration=duration, px=px)
        return self

    def error_bar(self, policy: _ErrorBar) -> Bar:
        """Set the error policy for observed samples."""
        self._owner.error_bar(policy)
        return self

    def get_error_bar(self) -> _ErrorBar | None:
        """Read the current policy without computing any estimates."""
        return cast(_ErrorBar | None, self._owner.get_error_bar())

    def statistic(self, statistic: _BarStatistic) -> Bar:
        self._owner.statistic(statistic)
        return self

    def get_statistic(self) -> _BarStatistic | None:
        return cast(_BarStatistic | None, self._owner.get_statistic())


class HorizontalBar(
    _SeriesPlacement, _BarExtent, _IntervalSelection, _StatResult, _WeightedSamples,
    _NativeScale, _NumericX, _NumericY, _CategoricalY, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoryOrder, _CategoricalScale, _SignificanceStyle, _ZeroLine,
    _LineAlpha, _FillAlpha, _BarPointLayer, _AttachedSignificance, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def spacing(
        self,
        spacing: Literal["comfort", "compact"] | BarSpacing | None = None,
        *,
        gap: _BarQuantityInput = _NO_BAR_QUANTITY,
        data: _BarQuantityInput = _NO_BAR_QUANTITY,
        duration: _BarQuantityInput = _NO_BAR_QUANTITY,
        px: _BarQuantityInput = _NO_BAR_QUANTITY,
    ) -> HorizontalBar:
        _set_bar_spacing(self._owner, spacing, gap=gap, data=data, duration=duration, px=px)
        return self

    def error_bar(self, policy: _ErrorBar) -> HorizontalBar:
        """Set the error policy for observed samples."""
        self._owner.error_bar(policy)
        return self

    def get_error_bar(self) -> _ErrorBar | None:
        """Read the current policy without computing any estimates."""
        return cast(_ErrorBar | None, self._owner.get_error_bar())

    def statistic(self, statistic: _BarStatistic) -> HorizontalBar:
        self._owner.statistic(statistic)
        return self

    def get_statistic(self) -> _BarStatistic | None:
        return cast(_BarStatistic | None, self._owner.get_statistic())

    def color_by_sign(self) -> HorizontalBar:
        self._owner.color_by_sign()
        return self


class StackedBar(
    _StackNormalization, _BarExtent, _StatResult,
    _NativeScale, _NumericX, _NumericY, _CategoricalX, _Facet, _Guides, _Annotations, _CategoryOrder,
    _CategoricalScale, _SignificanceStyle, _FillAlpha, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class StackedHorizontalBar(
    _StackNormalization, _BarExtent, _StatResult,
    _NativeScale, _NumericX, _NumericY, _CategoricalY, _Facet, _Guides, _Annotations, _CategoryOrder,
    _CategoricalScale, _SignificanceStyle, _ZeroLine, _FillAlpha, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class Boxplot(
    _NativeScale, _NumericX, _NumericY, _CategoricalX, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoricalScale, _SignificanceStyle, _Outline, _RawOverlay,
    _PointAlpha, _LineAlpha, _FillAlpha, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> BoxSummary:
        """Prepare the actual scientific result without rendering."""
        return cast(BoxSummary, self._owner.stat_result(panel=panel, cancel=cancel))

    def quartile_method(
        self,
        method: Literal["linear", "plotly_linear", "inclusive", "exclusive"] = "linear",
    ) -> Boxplot:
        """Select the sample quartile estimation algorithm."""
        self._owner.boxplot_quartile_method(method)
        return self

    def get_quartile_method(self) -> Literal["linear", "plotly_linear", "inclusive", "exclusive"]:
        return self._owner.get_boxplot_quartile_method()

    def whiskers(
        self,
        whiskers: Literal["iqr", "theoretical_fences", "percentiles"]
        | tuple[Literal["iqr", "theoretical_fences"], float]
        | tuple[Literal["percentiles"], float, float] = "iqr",
        *,
        factor: float | None = None,
        lower: float | None = None,
        upper: float | None = None,
    ) -> Boxplot:
        """Configure the whisker extent policy (IQR observed, theoretical fences, or percentiles)."""
        self._owner.boxplot_whiskers(whiskers, factor=factor, lower=lower, upper=upper)
        return self

    def get_whiskers(self) -> str | dict[str, object]:
        return self._owner.get_boxplot_whiskers()

    def auto_range(self, enabled: bool = True) -> Boxplot:
        """Extend observed IQR whiskers across the full data range when IQR == 0."""
        self._owner.boxplot_auto_range(enabled)
        return self

    def get_auto_range(self) -> bool:
        return self._owner.get_boxplot_auto_range()

    def notch(
        self,
        notch: Literal["none", "asymptotic", "bootstrap", "supplied"] = "asymptotic",
        *,
        resamples: int = 1000,
        seed: int | None = None,
    ) -> Boxplot:
        """Configure the median confidence-interval notch policy."""
        self._owner.boxplot_notch(notch, resamples=resamples, seed=seed)
        return self

    def get_notch(self) -> str | dict[str, object]:
        return self._owner.get_boxplot_notch()

    def show_means(self, enabled: bool = True) -> Boxplot:
        """Toggle the independent group mean mark."""
        self._owner.boxplot_show_means(enabled)
        return self

    def get_show_means(self) -> bool:
        return self._owner.get_boxplot_show_means()

    def mean_style(self, style: Literal["point", "line"] = "point") -> Boxplot:
        """Select whether the independent group mean mark is rendered as a point or a line."""
        self._owner.boxplot_mean_style(style)
        return self

    def get_mean_style(self) -> Literal["point", "line"]:
        return self._owner.get_boxplot_mean_style()

    def show_fliers(self, enabled: bool = True) -> Boxplot:
        """Toggle outlier marker visibility independently of raw_overlay."""
        self._owner.boxplot_show_fliers(enabled)
        return self

    def get_show_fliers(self) -> bool:
        return self._owner.get_boxplot_show_fliers()

    def fliers(self, fliers: Literal["all", "classified", "none"] = "all") -> Boxplot:
        """Configure outlier display and 3-IQR severity classification."""
        self._owner.boxplot_fliers(fliers)
        return self

    def get_fliers(self) -> Literal["all", "classified", "none"]:
        return self._owner.get_boxplot_fliers()

    def get_summary(self) -> BoxSummary | None:
        """Return the caller-supplied BoxSummary when constructed in supplied-summary mode."""
        return self._owner.boxplot_get_summary()


class Boxenplot(
    _NativeScale, _NumericX, _NumericY, _CategoricalX, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoricalScale, _SignificanceStyle, _Outline,
    _PointAlpha, _LineAlpha, _FillAlpha, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> LetterValues:
        """Prepare the actual scientific letter-value result without rendering."""
        return cast(LetterValues, self._owner.stat_result(panel=panel, cancel=cancel))

    def k_depth(
        self,
        k_depth: Literal["tukey", "full", "proportion", "trustworthy"] | int = "tukey",
        *,
        outlier_prop: float | None = None,
        trust_alpha: float | None = None,
    ) -> Boxenplot:
        """Configure the sample letter-value depth rule."""
        self._owner.boxenplot_k_depth(k_depth, outlier_prop=outlier_prop, trust_alpha=trust_alpha)
        return self

    def get_k_depth(self) -> Literal["tukey", "full"] | int | tuple[Literal["proportion", "trustworthy"], float]:
        return self._owner.boxenplot_get_k_depth()

    def width_method(self, method: Literal["exponential", "linear", "area"] = "exponential") -> Boxenplot:
        """Select how nested box widths scale across depth levels."""
        self._owner.boxenplot_width_method(method)
        return self

    def get_width_method(self) -> Literal["exponential", "linear", "area"]:
        return self._owner.boxenplot_get_width_method()

    def show_fliers(self, enabled: bool = True) -> Boxenplot:
        """Show or hide outlier markers outside the outermost letter-value layer."""
        self._owner.boxenplot_show_fliers(enabled)
        return self

    def get_show_fliers(self) -> bool:
        return self._owner.boxenplot_get_show_fliers()

    def get_summary(self) -> LetterValues | None:
        """Return the caller-supplied LetterValues when constructed in supplied-summary mode."""
        return self._owner.boxenplot_get_summary()


class Violin(
    _SeriesPlacement, _KernelDensity, _NativeScale, _NumericX, _NumericY, _CategoricalX, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoricalScale, _SignificanceStyle, _Outline, _RawOverlay,
    _PointAlpha, _LineAlpha, _FillAlpha, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> DensityProfiles:
        """Prepare the actual scientific result without rendering."""
        return cast(DensityProfiles, self._owner.stat_result(panel=panel, cancel=cancel))

    def side(
        self,
        side: Literal["both", "left", "right", "split"] = "both",
        *,
        sides: Mapping[str, Literal["left", "right"]] | None = None,
        spine: Literal["slot_edge", "center"] | None = None,
    ) -> Violin:
        """Select mirrored, single-sided, or split violin geometry."""
        self._owner.violin_side(side, sides=dict(sides) if sides is not None else None, spine=spine)
        return self

    def get_side(self) -> str | dict[str, object]:
        return self._owner.get_violin_side()

    def inner(
        self,
        inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    ) -> Violin:
        """Select the inner mark drawn inside each violin body."""
        self._owner.violin_inner(inner)
        return self

    def get_inner(self) -> Literal["auto", "box", "quartiles", "points", "stick", "none"]:
        return self._owner.get_violin_inner()

    def normalization(
        self,
        normalization: Literal["width", "area", "count"] = "width",
    ) -> Violin:
        """Select how profile widths are scaled across the comparison set."""
        self._owner.violin_normalization(normalization)
        return self

    def get_normalization(self) -> Literal["width", "area", "count"]:
        return self._owner.get_violin_normalization()

    def profile_scope(
        self,
        scope: Literal["group", "panel", "plot"] | None = None,
        *,
        by: Sequence[str | GroupDimension] | None = None,
    ) -> Violin:
        """Select the comparison scope for area and count normalization."""
        self._owner.violin_profile_scope(scope, by)
        return self

    def get_profile_scope(self) -> Literal["group", "panel", "plot"] | tuple[str | GroupDimension, ...]:
        return self._owner.get_violin_profile_scope()

    def grid_scope(
        self,
        scope: Literal["group", "panel", "plot"] | None = None,
        *,
        by: Sequence[str | GroupDimension] | None = None,
    ) -> Violin:
        """Select the KDE evaluation grid scope for sampled violins."""
        self._owner.violin_grid_scope(scope, by)
        return self

    def get_grid_scope(self) -> Literal["group", "panel", "plot"] | tuple[str | GroupDimension, ...]:
        return self._owner.get_violin_grid_scope()

    def gap(self, gap: float) -> Violin:
        """Set the fractional subslot gap in [0, 1)."""
        self._owner.violin_gap(gap)
        return self

    def get_gap(self) -> float:
        return self._owner.get_violin_gap()

    def orientation(self, orientation: Literal["vertical", "horizontal"]) -> Violin:
        """Select vertical or horizontal violin orientation."""
        self._owner.violin_orientation(orientation)
        return self

    def get_orientation(self) -> Literal["vertical", "horizontal"]:
        return self._owner.get_violin_orientation()

    def series_order(self, order: Sequence[str] | None) -> Violin:
        """Set an explicit full series order for slot allocation and split alternation."""
        self._owner.violin_series_order(list(order) if order is not None else None)
        return self

    def get_series_order(self) -> tuple[str, ...] | None:
        return self._owner.get_violin_series_order()

    def show_means(self, enabled: bool = True) -> Violin:
        """Toggle independent mean cues per violin."""
        self._owner.violin_show_means(enabled)
        return self

    def get_show_means(self) -> bool:
        return self._owner.get_violin_show_means()

    def show_extrema(self, enabled: bool = True) -> Violin:
        """Toggle independent extrema cues per violin."""
        self._owner.violin_show_extrema(enabled)
        return self

    def get_show_extrema(self) -> bool:
        return self._owner.get_violin_show_extrema()

    def show_medians(self, enabled: bool = True) -> Violin:
        """Toggle independent median cues per violin."""
        self._owner.violin_show_medians(enabled)
        return self

    def get_show_medians(self) -> bool:
        return self._owner.get_violin_show_medians()

    def quantiles(self, probabilities: Sequence[float]) -> Violin:
        """Set arbitrary quantile probabilities in [0, 1] to draw across each violin profile."""
        self._owner.violin_quantiles(list(probabilities))
        return self

    def get_quantiles(self) -> tuple[float, ...]:
        return self._owner.get_violin_quantiles()

    def get_profiles(self) -> DensityProfiles | None:
        """Return caller-supplied DensityProfiles when constructed from curves."""
        return self._owner.violin_get_profiles()


class Ridgeline(
    _KernelDensity, _NativeScale, _NumericX, _NumericY, _CategoricalY, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoricalScale, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> DensityProfiles:
        """Prepare the actual scientific density profiles without rendering."""
        return cast(DensityProfiles, self._owner.stat_result(panel=panel, cancel=cancel))

    def overlap(self, overlap: float) -> Ridgeline:
        """Set the vertical overlap fraction between adjacent baselines (`0 <= overlap < 1`)."""
        self._owner.ridgeline_overlap(overlap)
        return self

    def get_overlap(self) -> float:
        return self._owner.get_ridgeline_overlap()

    def normalization(
        self,
        normalization: Literal["width", "area", "count"] = "area",
    ) -> Ridgeline:
        """Select how profile heights are scaled across the comparison set."""
        self._owner.ridgeline_normalization(normalization)
        return self

    def get_normalization(self) -> Literal["width", "area", "count"]:
        return self._owner.get_ridgeline_normalization()

    def profile_scope(
        self,
        scope: Literal["group", "panel", "plot"] | None = None,
        *,
        by: Sequence[str | GroupDimension] | None = None,
    ) -> Ridgeline:
        """Select the comparison scope for area and count normalization."""
        self._owner.ridgeline_profile_scope(scope, by)
        return self

    def get_profile_scope(self) -> Literal["group", "panel", "plot"] | tuple[str | GroupDimension, ...]:
        return self._owner.get_ridgeline_profile_scope()

    def grid_scope(
        self,
        scope: Literal["group", "panel", "plot"] | None = None,
        *,
        by: Sequence[str | GroupDimension] | None = None,
    ) -> Ridgeline:
        """Select the KDE evaluation grid scope for sampled ridgelines."""
        self._owner.ridgeline_grid_scope(scope, by)
        return self

    def get_grid_scope(self) -> Literal["group", "panel", "plot"] | tuple[str | GroupDimension, ...] | None:
        return self._owner.get_ridgeline_grid_scope()

    def series_order(self, order: Sequence[str] | None) -> Ridgeline:
        """Set an explicit full series order."""
        self._owner.ridgeline_series_order(list(order) if order is not None else None)
        return self

    def get_series_order(self) -> tuple[str, ...] | None:
        return self._owner.get_ridgeline_series_order()

    def get_profiles(self) -> DensityProfiles | None:
        """Return caller-supplied DensityProfiles when constructed from curves."""
        return self._owner.ridgeline_get_profiles()


class Raincloud(
    _KernelDensity, _NativeScale, _NumericX, _NumericY, _CategoricalX, _SeriesRole, _Facet, _Guides, _Annotations,
    _CategoricalScale, _SignificanceStyle, _Outline,
    _PointAlpha, _LineAlpha, _FillAlpha, _PairwiseSignificance, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> RaincloudGeometry:
        """Prepare the actual raincloud geometry without rendering."""
        return cast(RaincloudGeometry, self._owner.stat_result(panel=panel, cancel=cancel))

    def get_geometry(self) -> RaincloudGeometry | None:
        """Return the owned supplied geometry, if present."""
        return self._owner.get_raincloud_geometry()


    def get_hue_label(self) -> Text | None:
        return self._owner.get_hue_label()

    def hue_label(
        self, text: TextInput, *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Raincloud:
        self._owner.hue_label(text, style, layout, _UNSET)
        return self

    def clear_hue_label_style(self) -> Raincloud:
        self._owner.clear_hue_label_style()
        return self

    def clear_hue_label_layout(self) -> Raincloud:
        self._owner.clear_hue_label_layout()
        return self


class DataEllipse(_NumericX, _NumericY, _Facet, _Group, _Guides, _Annotations, Plot):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class CovarianceEllipse(_NumericX, _NumericY, _Facet, _Group, _Guides, _Annotations, Plot):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class Regression(
    _NumericX, _NumericY, _Facet, _Guides, _Annotations, _Outline,
    _PointAlpha, _LineAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> FitResult:
        """Prepare the actual scientific result without rendering."""
        return cast(FitResult, self._owner.stat_result(panel=panel, cancel=cancel))

    def band(self, band: Literal["pointwise_mean_95", "hidden"]) -> Regression:
        self._owner.regression_band(band)
        return self


class _RegionalDensity(_PanelThemes):
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath, group: RawKey | GroupKey | None = None, cancel: CancelToken | None = None) -> DensityResult:
        """Prepare density in the selected actual scientific region."""
        key = group if group is None or isinstance(group, GroupKey) else GroupKey.single(group)
        return cast(DensityResult, self._owner.stat_result(panel=panel, group=key, cancel=cancel))


class Marginal(
    _KernelDensity, _RegionalDensity,
    _NumericX, _NumericY, _Hue, _Group, _Guides, _Annotations, _Outline,
    _CategoricalScale, _PointAlpha, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def _region(
        self, side: str, draw: _Draw, options: Mapping[str, object] | None,
    ) -> Marginal:
        self._owner.marginal_draws(((side, _draw_request(draw, options)),))
        return self

    def joint(self, draw: _Draw, *, draw_options: Mapping[str, object] | None = None) -> Marginal:
        """Use the paired x and y observations in the central scientific region."""
        return self._region("joint", draw, draw_options)

    def top(self, draw: _Draw, *, draw_options: Mapping[str, object] | None = None) -> Marginal:
        """Use a child drawing of the paired x values above the joint plot."""
        return self._region("top", draw, draw_options)

    def right(self, draw: _Draw, *, draw_options: Mapping[str, object] | None = None) -> Marginal:
        """Use a child drawing of the paired y values with a horizontal statistic."""
        return self._region("right", draw, draw_options)

    def get_panel(self, path: PanelPath) -> Plot:
        """Snapshot an explicitly mounted scientific region."""
        return self._owner.get_panel(path)


_Draw: TypeAlias = PanelDraw | Plot | Callable[..., Plot]
_DrawMode: TypeAlias = Literal["function", "constructor", "plot"] | _composite._Mode
_MatrixMark: TypeAlias = _Draw | Literal["blank"]
_MatrixDiagonal: TypeAlias = _MatrixMark | Literal["pair"]


def _draw_request(
    draw: _Draw, options: Mapping[str, object] | None = None,
) -> _native._DrawRequest:
    return lambda: _draw_parts(draw, options)


def _matrix_request(
    draw: _MatrixDiagonal, options: Mapping[str, object] | None = None,
) -> _native._DrawRequest | str:
    if issubclass(type(draw), str):
        if options is not None:
            raise TypeError("draw_options requires a direct native constructor")
        return cast(str, draw)
    return _draw_request(cast(_Draw, draw), options)


class Matrix(_KernelDensity, _RegionalDensity, _Hue, _Group, _Outline, _CategoricalScale, _PointAlpha, _FillAlpha, Plot):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def diagonal(self, draw: _MatrixDiagonal, *, draw_options: Mapping[str, object] | None = None) -> Matrix:
        """Draw equal original keys, or select the general pair rule with 'pair'."""
        self._owner.matrix_draws((("diagonal", _matrix_request(draw, draw_options)),))
        return self

    def lower(self, draw: _MatrixMark, *, draw_options: Mapping[str, object] | None = None) -> Matrix:
        """Draw unequal keys below the positional diagonal."""
        self._owner.matrix_draws((("lower", _matrix_request(draw, draw_options)),))
        return self

    def upper(self, draw: _MatrixMark, *, draw_options: Mapping[str, object] | None = None) -> Matrix:
        """Draw unequal keys above the positional diagonal."""
        self._owner.matrix_draws((("upper", _matrix_request(draw, draw_options)),))
        return self

    def off_diagonal(self, draw: _MatrixMark, *, draw_options: Mapping[str, object] | None = None) -> Matrix:
        """Set the general bivariate drawing."""
        self._owner.matrix_draws((("off_diagonal", _matrix_request(draw, draw_options)),))
        return self

    def pair_mark(
        self, x: RawKey, y: RawKey, draw: _MatrixMark, *,
        draw_options: Mapping[str, object] | None = None,
    ) -> Matrix:
        """Override an occupied pair addressed by its original column and row keys."""
        self._owner.matrix_draws((((x, y), _matrix_request(draw, draw_options)),))
        return self

    def clear_pair_mark(self, x: RawKey, y: RawKey) -> Matrix:
        """Resume the regional drawing at an occupied pair."""
        self._owner.clear_pair_mark(x, y)
        return self

    def get_panel(self, path: PanelPath) -> Plot:
        """Return an independent snapshot of a mounted child, including local edits."""
        return self._owner.get_panel(path)

    def corner(self, enabled: bool) -> Matrix:
        """Remove cells above the positional diagonal, or restore the full grid."""
        self._owner.corner(enabled)
        return self

    def matrix_unit(self, variable: RawKey, unit: Unit | str | None) -> Matrix:
        """Declare a source by original key. None retains any column metadata."""
        self._owner.matrix_unit(variable, unit)
        return self

    def get_matrix_unit(self, variable: RawKey) -> Unit | None:
        return self._owner.get_matrix_unit(variable)

    def get_matrix_unit_declaration(self, variable: RawKey) -> str | None:
        unit = self.get_matrix_unit(variable)
        return None if unit is None else unit.expression

    def matrix_target_unit(
        self, variable: RawKey, unit: UnitTarget | Unit | str | None, *,
        equivalency: Equivalency | None = None,
    ) -> Matrix:
        """Set both display directions of one variable. None clears its target.

        The physical relation applies only to this key. A nonlinear change
        keeps the shared diagonal bandwidth in its original coordinates.
        """
        self._owner.matrix_target_unit(variable, unit, equivalency=equivalency)
        return self

    def get_matrix_target_unit(self, variable: RawKey) -> UnitTarget | None:
        return self._owner.get_matrix_target_unit(variable)

    def get_matrix_equivalency(self, variable: RawKey) -> Equivalency | None:
        return self._owner.get_matrix_equivalency(variable)

    def matrix_tick_format(self, variable: RawKey, format: _NumericFormatInput | None) -> Matrix:
        """Set or clear numeric ticks of both axes for the original variable key.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        return self.numeric_format(format, target="matrix_tick", variable=variable)

    def matrix_row_text_layout(self, layout: TextLayout) -> Matrix:
        self._owner.matrix_row_text_layout(layout)
        return self

    def matrix_column_text_layout(self, layout: TextLayout) -> Matrix:
        self._owner.matrix_column_text_layout(layout)
        return self


class Beeswarm(
    _NativeScale, _NumericX, _NumericY, _CategoricalY, _Facet, _Guides, _Annotations, _Outline,
    _ContinuousColor, _ZeroLine, _PointAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()


class Waffle(_CategoricalScale, Plot):
    """A grid of exact counts or integer allocations of mass."""

    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None) -> WaffleResult:
        """Compute quotas and placements without drawing the figure."""
        return cast(WaffleResult, self._owner.stat_result(panel=panel, cancel=cancel))

    def grid(self, rows: int, columns: int) -> Waffle:
        _waffle_dimensions(rows, columns)
        self._owner.waffle_options(rows=rows, columns=columns)
        return self

    def rows(self, rows: int) -> Waffle:
        _waffle_dimensions(rows, None)
        self._owner.waffle_options(rows=rows)
        return self

    def columns(self, columns: int) -> Waffle:
        _waffle_dimensions(None, columns)
        self._owner.waffle_options(columns=columns)
        return self

    def unit_value(self, value: float) -> Waffle:
        self._owner.waffle_options(unit_value=value)
        return self

    def gap(self, gap: float) -> Waffle:
        self._owner.waffle_options(gap=gap)
        return self

    def order(self, order: _WaffleOrder) -> Waffle:
        self._owner.waffle_options(order=order if isinstance(order, str) else order.value)
        return self

    def start(self, start: _WaffleStart) -> Waffle:
        self._owner.waffle_options(start=start if isinstance(start, str) else start.value)
        return self

    def rounding(self, rule: _WaffleRounding) -> Waffle:
        self._owner.waffle_options(rounding=rule if isinstance(rule, str) else rule.value)
        return self


def _waffle_dimensions(rows: int | None, columns: int | None) -> None:
    if rows is None and columns is None:
        raise TypeError("waffle requires rows or columns")
    if isinstance(rows, bool) or isinstance(columns, bool):
        raise TypeError("waffle dimensions must be positive integers")


class Waterfall(
    _StatResult,
    _SeriesRole, _CategoricalScale, _NumericX, _CategoricalY, _Facet, _Guides, _Annotations, _FillAlpha, Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def base(self, value: float | _NumericInput) -> Waterfall:
        """Set a uniform scalar baseline or bind a per-row baseline column (staged mode)."""
        self._owner.waterfall_base(value)
        return self

    def connectors(self, visible: bool = True) -> Waterfall:
        """Show or hide connector lines between consecutive stages of each series."""
        self._owner.connectors(visible)
        return self

    def terminal_total(self, visible: bool = True) -> Waterfall:
        """Show or hide extra terminal total annotations and reference lines."""
        self._owner.terminal_total(visible)
        return self

    def direction_cues(self, visible: bool = True) -> Waterfall:
        """Show or hide explicit direction cues on waterfall bars."""
        self._owner.direction_cues(visible)
        return self

    def get_connectors(self) -> bool:
        """Whether connector lines are shown."""
        return self._owner.get_connectors()

    def get_terminal_total(self) -> bool:
        """Whether extra terminal total annotations and reference lines are shown."""
        return self._owner.get_terminal_total()

    def get_direction_cues(self) -> bool:
        """Whether explicit direction cues are shown."""
        return self._owner.get_direction_cues()

    @overload
    def total_labels(self, base: _native.WaterfallLabels) -> Waterfall: ...

    @overload
    def total_labels(self, base: TextInput, terminal: TextInput) -> Waterfall: ...

    def total_labels(
        self, base: TextInput | _native.WaterfallLabels, terminal: TextInput = cast(TextInput, _UNSET),
    ) -> Waterfall:
        self._owner.total_labels(base, terminal, _UNSET)
        return self

    def total_format(self, format: _NumericFormatInput | None) -> Waterfall:
        """Set or clear numeric formatting on waterfall total labels.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        self._owner.total_format(format)
        return self

    def total_text_layout(self, layout: TextLayout) -> Waterfall:
        self._owner.total_text_layout(layout)
        return self


class StageFunnel(
    _CategoryOrder,
    _CategoricalScale,
    _NumericX,
    _CategoricalY,
    _Facet,
    _Guides,
    _Annotations,
    _FillAlpha,
    Plot,
):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def series(self, values: _DiscreteKeyInput) -> StageFunnel:
        """Bind a discrete series grouping column for per-series stacking and ratios."""
        self._owner.series(values)
        return self

    def encoding(self, encoding: _StageFunnelEncodingInput) -> StageFunnel:
        """Select the geometric stage encoding (``'width'`` by default, or ``'area'``)."""
        self._owner.stage_funnel_encoding(
            str(encoding.value) if isinstance(encoding, _Enum) else encoding
        )
        return self

    def get_encoding(self) -> Literal["width", "area"]:
        """Return the configured geometric stage encoding."""
        return self._owner.get_stage_funnel_encoding()

    def connectors(self, visible: bool = True) -> StageFunnel:
        """Show or hide connector bridges between adjacent stages of each series."""
        self._owner.connectors(visible)
        return self

    def get_connectors(self) -> bool:
        """Whether connector bridges between adjacent stages are shown."""
        return self._owner.get_connectors()

    def show_values(self, visible: bool = True) -> StageFunnel:
        """Show or hide stage quantity labels."""
        self._owner.show_values(visible)
        return self

    def get_show_values(self) -> bool:
        """Whether stage quantity labels are shown."""
        return self._owner.get_show_values()

    def percent_labels(
        self,
        denominators: _StageFunnelDenominatorInput | Sequence[_StageFunnelDenominatorInput] | None,
    ) -> StageFunnel:
        """Select per-series percentage denominators (``'initial'``, ``'previous'``, ``'total'``)."""
        self._owner.stage_funnel_percent_labels(denominators)
        return self

    def get_percent_labels(self) -> tuple[Literal["initial", "previous", "total"], ...]:
        """Return the configured per-series percentage denominators."""
        return tuple(self._owner.get_stage_funnel_percent_labels())

    def value_format(self, format: _NumericFormatInput | None) -> StageFunnel:
        """Set or clear numeric formatting on stage funnel quantity labels."""
        self._owner.value_format(format)
        return self

    def percent_format(self, format: _NumericFormatInput | None) -> StageFunnel:
        """Set or clear numeric formatting on stage funnel percentage labels."""
        self._owner.percent_format(format)
        return self

    def stat_result(
        self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None,
    ) -> StageFunnelResult:
        """Return actual prepared stage quantities, per-series ratios, and solved geometry."""
        return cast(StageFunnelResult, self._owner.stat_result(panel=panel, cancel=cancel))


def geometry(shapes: Geometry2D) -> Drawing:
    """Draw supplied shapes on two axes, with the geometry in added layer 0."""
    return Drawing._from_owner(_native._PlotOwner.geometry(shapes))


class Drawing(
    _StatResult, _NumericX, _NumericY, _CategoricalX, _CategoricalY, _ContinuousColor,
    _CategoricalScale, _Hue, _Group, _Facet, _Guides, _Annotations, _Outline,
    _PointAlpha, _LineAlpha, _FillAlpha, Plot,
):
    """Create a blank drawing or use plot.as_drawing() to keep the primary layer."""
    __module__ = "lichtung_plot"
    __slots__ = ()

    def __init__(
        self,
        *,
        axes: Sequence[Literal["x", "y"] | AxisRef] = (),
    ) -> None:
        self._owner = _native._PlotOwner.drawing(axes=axes)

    def axes(self, axes: Sequence[Literal["x", "y"] | AxisRef]) -> Drawing:
        """Declare which coordinate axes are visible and require real domains."""
        self._owner.set_drawing_axes(axes)
        return self

    def get_axes(self) -> tuple[AxisRef, ...]:
        """Return the declared visible axes on this Drawing."""
        return tuple(self._owner.get_drawing_axes())

class Indicator(Plot):
    """One measured value, a signed or relative change, or both."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def stat_result(
        self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None,
    ) -> IndicatorResult:
        """Prepare the number, delta, labels and contributing members together."""
        return cast(IndicatorResult, self._owner.stat_result(panel=panel, cancel=cancel))

    def number_format(self, format: _NumericFormatInput | None) -> Indicator:
        """Set or clear the primary number format."""
        return self.numeric_format(format, target="indicator_number")

    def delta_format(self, format: _NumericFormatInput | None) -> Indicator:
        """Set or clear the delta format."""
        return self.numeric_format(format, target="indicator_delta")


class Table(Plot):
    """Axis-free native table of independently editable exact cells."""
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    @staticmethod
    def empty(rows: SupportsIndex, columns: SupportsIndex) -> Table:
        """Declare a body topology of the given positive row and column counts."""
        return Table._from_owner(_native._PlotOwner.table_empty(rows, columns))

    def table_shape(self) -> tuple[int, int]:
        """Return body rows and columns, including holes and covered positions."""
        return self._owner.table_shape()

    def table_field(self, slot: SupportsIndex) -> _native.TableField | None:
        """Read the original column declaration at one zero-based slot."""
        return self._owner.table_field(slot)

    def column_key(self, slot: SupportsIndex) -> RawKey:
        """Read an original column key, or the integer key of a handwritten column."""
        return self._owner.column_key(slot)

    def row_slot(self, row_id: SupportsIndex) -> int:
        """Resolve an explicit source-row ID to its body slot."""
        return self._owner.row_slot(row_id)

    def get_source_rows(self) -> tuple[int, ...] | None:
        """Read explicit source-row IDs aligned to body rows, if bound."""
        return self._owner.get_source_rows()

    def cell_by_key(self, row_id: SupportsIndex, column_key: RawKey) -> _native.Cell:
        """Read an independent body cell by explicit row ID and original column key."""
        return self._owner.cell_by_key(row_id, column_key)

    def cell(self, row: SupportsIndex, column: SupportsIndex) -> _native.Cell:
        """Read an independent snapshot of a body anchor."""
        return self._owner.cell(row, column)

    def set_cell(self, row: SupportsIndex, column: SupportsIndex, cell: _CellValue) -> Table:
        """Insert or replace one body anchor without overwriting any other cell."""
        self._owner.set_cell(row, column, cell)
        return self

    def set_cell_value(self, row: SupportsIndex, column: SupportsIndex, value: _ScalarValue) -> Table:
        """Change only an existing body anchor's original scalar and value source."""
        self._owner.set_cell_value(row, column, value)
        return self

    def column_headers(self, values: Sequence[_CellValue]) -> Table:
        """Set one display cell per body column."""
        self._owner.column_headers(values)
        return self

    def row_headers(self, values: Sequence[_CellValue]) -> Table:
        """Set one display cell per body row."""
        self._owner.row_headers(values)
        return self

    def set_column_header(self, column: SupportsIndex, cell: _CellValue) -> Table:
        """Insert or replace a column header anchor, optionally spanning columns."""
        self._owner.set_column_header(column, cell)
        return self

    def set_row_header(self, row: SupportsIndex, cell: _CellValue) -> Table:
        """Insert or replace a row header anchor, optionally spanning rows."""
        self._owner.set_row_header(row, cell)
        return self

    def column_header(self, column: SupportsIndex) -> _native.Cell:
        return self._owner.column_header(column)

    def row_header(self, row: SupportsIndex) -> _native.Cell:
        return self._owner.row_header(row)

    def column_track(self, column: SupportsIndex, size: TrackSize) -> Table:
        """Declare a body column's Grid sizing policy, shared with its header."""
        self._owner.column_track(column, size)
        return self

    def get_column_track(self, column: SupportsIndex) -> TrackSize | None:
        return self._owner.get_column_track(column)

    def row_track(self, row: SupportsIndex, size: TrackSize) -> Table:
        """Declare a body row's Grid sizing policy, shared with its header."""
        self._owner.row_track(row, size)
        return self

    def get_row_track(self, row: SupportsIndex) -> TrackSize | None:
        return self._owner.get_row_track(row)

    def table_style(self, style: _native.CellStyle) -> Table:
        """Replace the table-wide cell style inherited by every table cell."""
        self._owner.table_style(style)
        return self

    def get_table_style(self) -> _native.CellStyle | None:
        return self._owner.get_table_style()

    def row_style(self, row: SupportsIndex, style: _native.CellStyle) -> Table:
        """Replace a body row's style, also inherited by its row header."""
        self._owner.row_style(row, style)
        return self

    def get_row_style(self, row: SupportsIndex) -> _native.CellStyle | None:
        return self._owner.get_row_style(row)

    def column_style(self, column: SupportsIndex, style: _native.CellStyle) -> Table:
        """Replace a body column's style, also inherited by its column header."""
        self._owner.column_style(column, style)
        return self

    def get_column_style(self, column: SupportsIndex) -> _native.CellStyle | None:
        return self._owner.get_column_style(column)

    def align_columns(
        self,
        path: PanelPath | str | tuple[int, int],
        *,
        axis: AxisRef | Literal["x"] = "x",
        positions: Sequence[AxisValueInput | Quantity],
    ) -> Table:
        """Anchor columns to a panel's primary X axis.

        Use a Quantity for every physical position, or supply bare numbers
        and set column_position_reference. Without a physical reference,
        numbers use the panel's current coordinates.
        """
        self._owner.align_columns(path, axis, positions)
        return self

    def get_column_alignment(
        self,
    ) -> tuple[PanelPath, AxisRef, tuple[AxisValueInput, ...]] | None:
        """Return the authored panel path, axis and exact column positions."""
        return self._owner.get_column_alignment()

    def column_position_reference(self, unit: Unit | str) -> Table:
        """Interpret bare numeric positions in this unit across target changes."""
        self._owner.column_position_reference(unit)
        return self

    def get_column_position_references(self) -> tuple[Unit, ...] | None:
        """Return each original physical unit in body column order, if declared."""
        return self._owner.get_column_position_references()

    def column_position_unit(self, unit: Unit | str) -> Table:
        """Declare the literal unit of numeric column alignment positions.

        Accepts a ``Unit`` (uses its expression string) or a literal unit ``str``.
        """
        self._owner.column_position_unit(unit)
        return self

    def get_column_position_unit(self) -> str | None:
        """Return the literal unit supplied for numeric column positions."""
        return self._owner.get_column_position_unit()

    def table_value_format(self, column_key: RawKey, format: _NumericFormatInput | None) -> Table:
        """Set or clear the numeric presentation policy of one original column.

        ``format`` accepts ``NumericFormat``, a format specifier ``str``
        (via ``NumericFormat.from_specifier(...)``), or ``None``.
        """
        return self.numeric_format(format, target="table_value", owner=column_key)


def _scatter_points(
    points: Sequence[object] | None, unpack: Callable[[Any], tuple[float, float]] | None,
    *, has_coordinates: bool,
) -> tuple[list[float], list[float]]:
    if points is None or unpack is None or has_coordinates:
        raise TypeError("scatter(points=..., unpack=...) cannot be combined with data/x/y")
    pairs = [unpack(item) for item in points]
    return [float(p[0]) for p in pairs], [float(p[1]) for p in pairs]


@overload
def scatter(
    data: _DataSource | None = None,
    *,
    x: _NumericInput | _CategoryInput,
    y: _NumericInput | _CategoryInput | _NumericRectangle,
    hue: _DiscreteKeyInput | None = None,
    by_row_position: Literal[False] = False,
    numeric_only: Literal[False] = False,
) -> Scatter: ...


@overload
def scatter(
    data: _DataSource | None = None,
    *,
    y: _NumericRectangle,
    by_row_position: Literal[True],
    hue: _DiscreteKeyInput | None = None,
    numeric_only: Literal[False] = False,
) -> Scatter: ...


@overload
def scatter(
    data: _DataSource,
    *,
    by_row_position: Literal[True],
    numeric_only: Literal[True],
    hue: _DiscreteKeyInput | None = None,
) -> Scatter: ...


@overload
def scatter(
    data: _DataSource | None = None, *, x_cells: _NumericRectangle, y_cells: _NumericRectangle,
    hue: _DiscreteKeyInput | None = None,
) -> Scatter: ...


@overload
def scatter(
    *,
    points: Sequence[object],
    unpack: Callable[[Any], tuple[float, float]],
    hue: _DiscreteKeyInput | None = None,
) -> Scatter: ...


def scatter(
    data: _DataSource | None = None,
    *,
    x: _NumericInput | _CategoryInput = cast("_NumericInput | _CategoryInput", _UNSET),
    y: _NumericInput | _CategoryInput | _NumericRectangle = cast(
        "_NumericInput | _CategoryInput | _NumericRectangle", _UNSET
    ),
    x_cells: _NumericRectangle | None = None,
    y_cells: _NumericRectangle | None = None,
    points: Sequence[object] | None = None,
    unpack: Callable[[Any], tuple[float, float]] | None = None,
    hue: _DiscreteKeyInput | None = None,
    by_row_position: bool = False,
    numeric_only: bool = False,
) -> Scatter:
    """Bind direct values, source columns, or unpacked domain point objects."""
    if x_cells is not None or y_cells is not None:
        if (x_cells is None or y_cells is None or x is not _UNSET or y is not _UNSET
                or points is not None or unpack is not None or by_row_position or numeric_only):
            raise TypeError("scatter requires both x_cells and y_cells, without other coordinate inputs")
        return Scatter._from_owner(_native._PlotOwner.scatter_cells(
            data, x=x_cells, y=y_cells, hue=hue,
        ))
    if points is not None or unpack is not None:
        return Scatter._from_owner(
            _native._PlotOwner.scatter(
                None, x=_UNSET, y=_UNSET, hue=hue, unset=_UNSET,
                prepare_points=lambda: _scatter_points(
                    points, unpack,
                    has_coordinates=data is not None or x is not _UNSET or y is not _UNSET,
                ),
            )
        )
    return Scatter._from_owner(
        _native._PlotOwner.scatter(
            data,
            x=x,
            y=y,
            hue=hue,
            by_row_position=by_row_position,
            numeric_only=numeric_only,
            unset=_UNSET,
        )
    )


@overload
def histogram(
    *, geometry: HistogramGeometry,
    position: _BinPosition | None = None,
    element: Literal["bars", "step", "frequency_polygon"] = "bars",
    cumulative: bool | Literal["off", "forward", "reverse"] = False,
    kde_overlay: Literal["match_area", "expected_bin_mass"] | None = None,
    value_label: TextInput = ..., density_label: TextInput = ...,
) -> Histogram: ...


@overload
def histogram(
    data: _DataSource | None = None, *, samples: _NumericInput,
    position: _BinPosition | None = None,
    element: Literal["bars", "step", "frequency_polygon"] = "bars",
    cumulative: bool | Literal["off", "forward", "reverse"] = False,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    bin_scope: Literal["group", "panel", "plot"] = "panel",
    normalization: Literal["within_group", "within_panel", "pooled"] = "within_group",
    weights: _NumericInput | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    kde_overlay: Literal["match_area", "expected_bin_mass"] | None = None,
) -> Histogram: ...


@overload
def histogram(
    *, sample_sets: _SampleSets,
    position: _BinPosition | None = None,
    element: Literal["bars", "step", "frequency_polygon"] = "bars",
    cumulative: bool | Literal["off", "forward", "reverse"] = False,
    hue: _DiscreteKeyInput | None = None,
    bin_scope: Literal["group", "panel", "plot"] = "panel",
    normalization: Literal["within_group", "within_panel", "pooled"] = "within_group",
    weights: _SampleSets | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    kde_overlay: Literal["match_area", "expected_bin_mass"] | None = None,
) -> Histogram: ...


@overload
def histogram(
    data: _DataSource | None = None, *,
    bin_lower: _NumericInput, bin_upper: _NumericInput, bin_height: _NumericInput,
    decade_widths: _NumericInput = ...,
    bin_stat: Literal["count", "frequency", "probability", "percent", "density"],
    kde_x: _NumericInput = ..., kde_y: _NumericInput = ...,
    rug_x: _NumericInput = ..., rug_baseline: _NumericInput = ..., rug_top: _NumericInput = ...,
    kde_data: _DataSource | None = None, rug_data: _DataSource | None = None,
    value_dimension: str | None = None, height_dimension: str | None = None,
    position: _BinPosition | None = None,
    element: Literal["bars", "step", "frequency_polygon"] = "bars",
    cumulative: bool | Literal["off", "forward", "reverse"] = False,
    kde_overlay: Literal["match_area", "expected_bin_mass"] | None = None,
    value_label: TextInput = ..., density_label: TextInput = ...,
) -> Histogram: ...


def histogram(
    data: _DataSource | None = None, *,
    geometry: HistogramGeometry | None = None,
    sample_sets: _SampleSets | None = None,
    samples: _NumericInput = cast("_NumericInput", _UNSET),
    bin_lower: _NumericInput = cast("_NumericInput", _UNSET),
    bin_upper: _NumericInput = cast("_NumericInput", _UNSET),
    bin_height: _NumericInput = cast("_NumericInput", _UNSET),
    decade_widths: _NumericInput = cast("_NumericInput", _UNSET),
    bin_stat: Literal["count", "frequency", "probability", "percent", "density"] = cast(
        'Literal["count", "frequency", "probability", "percent", "density"]', _UNSET
    ),
    kde_x: _NumericInput = cast("_NumericInput", _UNSET),
    kde_y: _NumericInput = cast("_NumericInput", _UNSET),
    rug_x: _NumericInput = cast("_NumericInput", _UNSET),
    rug_baseline: _NumericInput = cast("_NumericInput", _UNSET),
    rug_top: _NumericInput = cast("_NumericInput", _UNSET),
    kde_data: _DataSource | None = None, rug_data: _DataSource | None = None,
    value_dimension: str | None = None, height_dimension: str | None = None,
    position: _BinPosition | None = None,
    element: Literal["bars", "step", "frequency_polygon"] = "bars",
    cumulative: bool | Literal["off", "forward", "reverse"] = False,
    kde_overlay: Literal["match_area", "expected_bin_mass"] | None = None,
    value_label: TextInput = cast(TextInput, _UNSET),
    density_label: TextInput = cast(TextInput, _UNSET),
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    bin_scope: Literal["group", "panel", "plot"] = "panel",
    normalization: Literal["within_group", "within_panel", "pooled"] = "within_group",
    weights: _NumericInput | _SampleSets | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
) -> Histogram:
    if sample_sets is not None:
        if (data is not None or geometry is not None or group is not None
                or kde_data is not None or rug_data is not None
                or value_dimension is not None or height_dimension is not None
                or any(arg is not _UNSET for arg in (
                    samples, bin_lower, bin_upper, bin_height, decade_widths, bin_stat,
                    kde_x, kde_y, rug_x, rug_baseline, rug_top, value_label, density_label,
                ))):
            raise TypeError("sample_sets supplies its own samples and group keys")
        plot = Histogram._from_owner(
            _native._PlotOwner.histogram_sample_sets(sample_sets, weights)
        )
    else:
        plot = Histogram._from_owner(_native._PlotOwner.histogram(
            data, geometry=geometry, samples=samples, bin_lower=bin_lower, bin_upper=bin_upper,
            bin_height=bin_height, decade_widths=decade_widths, bin_stat=bin_stat, kde_x=kde_x, kde_y=kde_y, rug_x=rug_x,
            rug_baseline=rug_baseline, rug_top=rug_top, kde_data=kde_data,
            rug_data=rug_data, value_dimension=value_dimension, height_dimension=height_dimension,
            value_label=value_label, density_label=density_label, unset=_UNSET,
        ))
        if weights is not None:
            plot.weights(cast("_NumericInput", weights))
    if hue is not None:
        plot.hue(hue)
    if group is not None:
        plot.group(group)
    plot.bin_scope(bin_scope).normalization(normalization)
    if kde_overlay is not None:
        plot.kde_overlay(kde_overlay)
    plot.position(position).element(element)
    return plot.cumulative(cumulative).kernel(kernel).bandwidth(bandwidth).adjust(adjust)


def density(
    data: _DataSource | None = None, *, value: _NumericInput,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    grid: _DirectNumericColumn | _native.EvaluationGrid | None = None,
    grid_scope: Literal["group", "panel", "plot"] = "group",
    position: _DensityPosition | None = None,
    normalization: Literal["within_group", "within_panel", "pooled"] = "within_group",
    weights: _NumericInput | None = None,
    kernel: _KernelInput = "gaussian",
    bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    support: tuple[float, float] | None = None,
    boundary: Literal["truncate", "reflect"] = "truncate",
    support_norm: Literal["whole_density", "within_support"] = "whole_density",
    cumulative: bool = False,
) -> Density:
    plot = Density._from_owner(_native._PlotOwner.density(
        data, value=value, hue=hue, group=group,
    ))
    if weights is not None:
        plot.weights(weights)
    if grid is not None:
        plot.grid(grid)
    plot.grid_scope(grid_scope)
    plot.normalization(normalization)
    plot.kernel(kernel)
    plot.bandwidth(bandwidth)
    plot.adjust(adjust)
    if support is not None:
        plot.support(support)
    plot.boundary(boundary)
    plot.support_norm(support_norm)
    plot.cumulative(cumulative)
    plot.position(position)
    return plot


def density_curve(
    data: _DataSource | None = None, *, x: _NumericInput, density: _NumericInput,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    position: _DensityPosition | None = None,
) -> Density:
    plot = Density._from_owner(_native._PlotOwner.density_curve(
        data, x=x, density=density, hue=hue, group=group,
    ))
    plot.position(position)
    return plot


def ecdf(
    data: _DataSource | None = None, *, samples: _NumericInput,
    weights: _NumericInput | None = None,
    complementary: bool = cast(bool, _UNSET),
    tail: Literal["at_or_below", "above", "at_or_above"] | None = None,
    stat: Literal["proportion", "count", "percent"] = "proportion",
    normalization: Literal["within_group", "within_panel", "pooled"] = "within_group",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Ecdf:
    if complementary is not _UNSET and tail is not None:
        raise ValueError("complementary and tail are mutually exclusive tail declarations")
    plot = Ecdf._from_owner(
        _native._PlotOwner.ecdf(data, samples=samples, hue=hue, group=group)
    )
    if weights is not None:
        plot.weights(weights)
    if tail is not None:
        plot.tail(tail)
    if complementary is not _UNSET:
        plot.complementary(complementary)
    plot.stat(stat).normalization(normalization)
    return plot


def partial_dependence(
    data: _DataSource | None = None, *, grid: _NumericInput,
    individual: _NumericRectangle | None = None,
    individual_ids: _DiscreteKeyInput | None = None,
    average: _NumericColumnInput | None = None,
    weights: _NumericColumnInput | None = None,
    rug_values: _NumericInput | None = None,
    grid_data: _DataSource | None = None,
    average_data: _DataSource | None = None,
    rug_data: _DataSource | None = None,
    display_mode: Literal["individual", "average", "both"] | None = None,
    average_from_individual: bool | None = None,
    missing: Literal["error", "omit_null"] = "error",
    centered: bool = False, reference: int | None = None,
    rug_quantiles: Sequence[float] | None = None,
    individual_name: str = "Individual", average_name: str = "Average",
) -> PartialDependence:
    """Display supplied model responses on a strictly increasing feature grid.

    Rows of ``individual`` correspond to ``individual_ids``. Each grid point
    owns a column, and any supplied ``average`` is an independent response.
    The auxiliary data arguments resolve selectors against separate tables.
    """
    owner = _native._PlotOwner.partial_dependence(
        data, grid=grid, individual=individual, individual_ids=individual_ids,
        average=average, weights=weights, rug_values=rug_values, grid_data=grid_data,
        average_data=average_data, rug_data=rug_data,
    )
    plot = PartialDependence._from_owner(owner)
    if display_mode is not None:
        plot.display_mode(display_mode)
    if average_from_individual is not None:
        plot.average_from_individual(average_from_individual)
    if reference is not None:
        plot.reference(reference)
    if rug_quantiles is not None:
        plot.rug_quantiles(rug_quantiles)
    return plot.missing(missing).centered(centered).individual_name(individual_name).average_name(average_name)


@overload
def stackplot(
    data: _DataSource | None = None, *, x: _NumericInput, value: _NumericColumnInput, series: _CategoryInput,
    alignment: Literal["exact", "interpolate", "union_support"] = "exact",
    normalization: Literal["none", "total", "sign"] = "none",
    baseline: Literal["zero", "sym", "wiggle", "weighted_wiggle"] = "zero",
) -> Stackplot: ...


@overload
def stackplot(
    *, series: Iterable[tuple[RawKey, _NumericInput, _NumericColumnInput] | tuple[RawKey, _DataSource, _NumericInput, _NumericColumnInput]],
    alignment: Literal["exact", "interpolate", "union_support"] = "exact",
    normalization: Literal["none", "total", "sign"] = "none",
    baseline: Literal["zero", "sym", "wiggle", "weighted_wiggle"] = "zero",
) -> Stackplot: ...


@overload
def stackplot(
    data: _DataSource | None = None, *, x: _NumericInput, series_keys: Iterable[RawKey], thickness: _NumericRectangle,
    alignment: Literal["exact", "interpolate", "union_support"] = "exact",
    normalization: Literal["none", "total", "sign"] = "none",
    baseline: Literal["zero", "sym", "wiggle", "weighted_wiggle"] = "zero",
) -> Stackplot: ...


def stackplot(
    data: _DataSource | None = None, *, x: _NumericInput | None = None, value: _NumericColumnInput | None = None,
    series: object = None, series_keys: Iterable[RawKey] | None = None, thickness: _NumericRectangle | None = None,
    alignment: Literal["exact", "interpolate", "union_support"] = "exact",
    normalization: Literal["none", "total", "sign"] = "none",
    baseline: Literal["zero", "sym", "wiggle", "weighted_wiggle"] = "zero",
) -> Stackplot:
    """Stack a long table, independent series, or a [series, x] thickness matrix."""
    owner = _native._PlotOwner.stackplot(
        data, x=x, value=value, series=series, series_keys=series_keys, thickness=thickness,
    )
    return Stackplot._from_owner(owner).alignment(alignment).normalization(normalization).baseline(baseline)


def rugplot(
    data: _DataSource | None = None,
    *,
    value: _PositionColumn,
    side: Literal["bottom", "top", "left", "right"] = "bottom",
    length: float | Literal["theme"] | None = None,
    baseline: Literal["edge"] | float = "edge",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Rugplot:
    """Construct a standalone one-dimensional marginal rugplot."""
    plot = Rugplot._from_owner(
        _native._PlotOwner.rugplot(data, value=value, hue=hue, group=group)
    )
    plot.side(side).length(length).baseline(baseline)
    return plot


@overload
def eventplot(
    data: _DataSource | None = None,
    *,
    time: _PositionColumn,
    lane: _CategoryInput | None = None,
    line_offsets: _DirectAxis | None = None,
    line_lengths: _DirectAxis | None = None,
    orientation: Literal["horizontal", "vertical"] = "horizontal",
    length: float | Literal["theme"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Eventplot: ...
@overload
def eventplot(
    *,
    event_sets: _EventSets,
    line_offsets: _DirectAxis | None = None,
    line_lengths: _DirectAxis | None = None,
    orientation: Literal["horizontal", "vertical"] = "horizontal",
    length: float | Literal["theme"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Eventplot: ...
def eventplot(
    data: _DataSource | None = None,
    *,
    time: _PositionColumn | None = None,
    lane: _CategoryInput | None = None,
    event_sets: _EventSets | None = None,
    line_offsets: _DirectAxis | None = None,
    line_lengths: _DirectAxis | None = None,
    orientation: Literal["horizontal", "vertical"] = "horizontal",
    length: float | Literal["theme"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Eventplot:
    """Construct an eventplot from flat `time`/`lane` columns or ragged `event_sets`."""
    plot = Eventplot._from_owner(
        _native._PlotOwner.eventplot(
            data,
            time=time,
            lane=lane,
            event_sets=event_sets,
            line_offsets=line_offsets,
            line_lengths=line_lengths,
            hue=hue,
            group=group,
        )
    )
    plot.orientation(orientation).length(length)
    return plot


@overload
def timeline(
    data: _DataSource | None = None,
    *,
    start: _NumericInput,
    end: _NumericInput,
    lane: _CategoryInput | None = None,
    overlap: Literal["overlay", "pack"] = "overlay",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Timeline: ...
@overload
def timeline(
    data: _DataSource | None = None,
    *,
    start: _NumericInput,
    end: _NumericInput,
    lane_lower: _NumericInput,
    lane_height: _NumericInput,
    overlap: Literal["overlay"] = "overlay",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Timeline: ...
@overload
def timeline(
    data: _DataSource | None = None,
    *,
    start: _NumericInput,
    duration: _NumericInput,
    lane: _CategoryInput | None = None,
    overlap: Literal["overlay", "pack"] = "overlay",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Timeline: ...
@overload
def timeline(
    data: _DataSource | None = None,
    *,
    start: _NumericInput,
    duration: _NumericInput,
    lane_lower: _NumericInput,
    lane_height: _NumericInput,
    overlap: Literal["overlay"] = "overlay",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Timeline: ...
def timeline(
    data: _DataSource | None = None,
    *,
    start: _NumericInput,
    end: _NumericInput | None = None,
    duration: _NumericInput | None = None,
    lane: _CategoryInput | None = None,
    lane_lower: _NumericInput | None = None,
    lane_height: _NumericInput | None = None,
    overlap: Literal["overlay", "pack"] = "overlay",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Timeline:
    """Construct a timeline plot from `start` + `end` or `start` + `duration`."""
    return Timeline._from_owner(
        _native._PlotOwner.timeline(
            data,
            start=start,
            end=end,
            duration=duration,
            lane=lane,
            lane_lower=lane_lower,
            lane_height=lane_height,
            overlap=overlap,
            hue=hue,
            group=group,
        )
    )


_SubsetKeyT = TypeVar("_SubsetKeyT", bound=Sequence[RawKey])


@overload
def euler(
    data: SetMembership,
    /,
    *,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler: ...
@overload
def euler(
    *,
    membership: SetMembership,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler: ...
@overload
def euler(
    data: _DataSource,
    *,
    sets: ColumnsSelector | ColumnSelector | Sequence[RawKey] | None = None,
    set_keys: Sequence[RawKey] | None = None,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler: ...
@overload
def euler(
    *,
    set_keys: Sequence[RawKey],
    flags: object,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler: ...
@overload
def euler(
    *,
    set_keys: Sequence[RawKey],
    intersections: Mapping[_SubsetKeyT, int] | Iterable[tuple[Sequence[RawKey], int]],
    count_mode: CountMode | Literal["exclusive", "inclusive"] = "exclusive",
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler: ...
@overload
def euler(
    *,
    set_keys: Sequence[RawKey],
    intersection_mass: Mapping[_SubsetKeyT, float] | Iterable[tuple[Sequence[RawKey], float]],
    count_mode: CountMode | Literal["exclusive", "inclusive"] = "exclusive",
    unit: Unit | str | None = None,
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler: ...
def euler(
    data: _DataSource | SetMembership | None = None,
    *,
    membership: SetMembership | None = None,
    sets: ColumnsSelector | ColumnSelector | Sequence[RawKey] | None = None,
    set_keys: Sequence[RawKey] | None = None,
    flags: object | None = None,
    intersections: Mapping[Any, int] | Iterable[tuple[Sequence[RawKey], int]] | None = None,
    intersection_mass: Mapping[Any, float] | Iterable[tuple[Sequence[RawKey], float]] | None = None,
    count_mode: CountMode | Literal["exclusive", "inclusive"] | None = None,
    unit: Unit | str | None = None,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
    mode: EulerMode | Literal["euler", "venn"] = "euler",
    shape: EulerShape | Literal["circle", "ellipse"] = "circle",
    seed: int = 0,
    max_iterations: int = 2000,
    area_tolerance: float = 0.01,
    allow_approximate: bool = False,
    region_labels: bool = True,
    missing: SetMissingPolicy | Literal["reject", "omit_null"] = "reject",
    boundaries: Geometry2D | None = None,
) -> Euler:
    """Construct an Euler plot from a `SetMembership`, indicator table/matrix, supplied counts, or supplied mass."""
    plot = Euler._from_owner(
        _native._PlotOwner.euler(
            data,
            membership=membership,
            sets=sets,
            set_keys=set_keys,
            flags=flags,
            intersections=intersections,
            intersection_mass=intersection_mass,
            count_mode=count_mode,
            unit=unit,
            weights=weights,
            source_rows=source_rows,
        )
    )
    plot.mode(mode).shape(shape).seed(seed).max_iterations(max_iterations)
    plot.area_tolerance(area_tolerance).allow_approximate(allow_approximate)
    plot.region_labels(region_labels).missing(missing)
    if boundaries is not None:
        plot.boundaries(boundaries)
    return plot


@overload
def upset(
    data: SetMembership,
    /,
    *,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
) -> Upset: ...
@overload
def upset(
    *,
    membership: SetMembership,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
) -> Upset: ...
@overload
def upset(
    data: _DataSource,
    *,
    sets: ColumnsSelector | ColumnSelector | Sequence[RawKey] | None = None,
    set_keys: Sequence[RawKey] | None = None,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
) -> Upset: ...
@overload
def upset(
    *,
    set_keys: Sequence[RawKey],
    flags: object,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
) -> Upset: ...
@overload
def upset(
    *,
    set_keys: Sequence[RawKey],
    intersections: Mapping[_SubsetKeyT, int] | Iterable[tuple[Sequence[RawKey], int]],
    count_mode: CountMode | Literal["exclusive", "inclusive"] = "exclusive",
) -> Upset: ...
@overload
def upset(
    *,
    set_keys: Sequence[RawKey],
    intersection_mass: Mapping[_SubsetKeyT, float] | Iterable[tuple[Sequence[RawKey], float]],
    count_mode: CountMode | Literal["exclusive", "inclusive"] = "exclusive",
    unit: Unit | str | None = None,
) -> Upset: ...
def upset(
    data: _DataSource | SetMembership | None = None,
    *,
    membership: SetMembership | None = None,
    sets: ColumnsSelector | ColumnSelector | Sequence[RawKey] | None = None,
    set_keys: Sequence[RawKey] | None = None,
    flags: object | None = None,
    intersections: Mapping[Any, int] | Iterable[tuple[Sequence[RawKey], int]] | None = None,
    intersection_mass: Mapping[Any, float] | Iterable[tuple[Sequence[RawKey], float]] | None = None,
    count_mode: CountMode | Literal["exclusive", "inclusive"] | None = None,
    unit: Unit | str | None = None,
    weights: _NumericInput | None = None,
    source_rows: _IdInput | None = None,
) -> Upset:
    """Construct an UpSet plot from a `SetMembership`, indicator table/matrix, supplied counts, or supplied mass."""
    return Upset._from_owner(
        _native._PlotOwner.upset(
            data,
            membership=membership,
            sets=sets,
            set_keys=set_keys,
            flags=flags,
            intersections=intersections,
            intersection_mass=intersection_mass,
            count_mode=count_mode,
            unit=unit,
            weights=weights,
            source_rows=source_rows,
        )
    )


def ohlc(
    data: _DataSource | None = None,
    *,
    time: _NumericInput,
    open: _NumericColumnInput,
    high: _NumericColumnInput,
    low: _NumericColumnInput,
    close: _NumericColumnInput,
    style: Literal["candle", "ticks"] = "candle",
    bar_width: MarkWidth | None = None,
) -> Ohlc:
    """Construct an OHLC candlestick or tick-bar plot from aligned time and price columns."""
    return Ohlc._from_owner(
        _native._PlotOwner.ohlc(
            data,
            time=time,
            open=open,
            high=high,
            low=low,
            close=close,
            style=style,
            bar_width=bar_width,
        )
    )


@overload
def waffle(
    data: _DataSource | None = None,
    *,
    category: _DiscreteKeyInput,
    count: _Frequencies,
    rows: int | None = None,
    columns: int | None = None,
    order: _WaffleOrder = "row_major",
    start: _WaffleStart = "top_left",
    gap: float = 0.12,
) -> Waffle: ...
@overload
def waffle(
    data: _DataSource | None = None,
    *,
    category: _DiscreteKeyInput,
    mass: _NumericInput,
    unit_value: float | None = None,
    rounding: _WaffleRounding | None = None,
    rows: int | None = None,
    columns: int | None = None,
    order: _WaffleOrder = "row_major",
    start: _WaffleStart = "top_left",
    gap: float = 0.12,
) -> Waffle: ...
def waffle(
    data: _DataSource | None = None,
    *,
    category: _DiscreteKeyInput,
    count: _Frequencies | None = None,
    mass: _NumericInput | None = None,
    unit_value: float | None = None,
    rounding: _WaffleRounding | None = None,
    rows: int | None = None,
    columns: int | None = None,
    order: _WaffleOrder = "row_major",
    start: _WaffleStart = "top_left",
    gap: float = 0.12,
) -> Waffle:
    """Allocate one cell per supplied count or apportion nonnegative mass."""
    _waffle_dimensions(rows, columns)
    if count is not None and (rounding is not None or unit_value is not None):
        raise TypeError("waffle rounding and unit_value require mass")
    owner = _native._PlotOwner.waffle(data, category=category, count=count, mass=mass)
    owner.waffle_options(
        rows=rows, columns=columns, unit_value=unit_value, gap=gap,
        rounding=rounding if rounding is None or isinstance(rounding, str) else rounding.value,
        order=order if isinstance(order, str) else order.value,
        start=start if isinstance(start, str) else start.value,
    )
    return Waffle._from_owner(owner)


@overload
def dotplot(
    data: _DataSource | None = None,
    *,
    value: _NumericInput,
    binning: Literal["dotdensity", "histodot"] | None = None,
    bin_width: float | None = None,
    bin_edges: _BinEdgesInput | None = None,
    bin_closure: Literal["left", "right"] | None = None,
    bin_scope: Literal["group", "panel", "plot"] | Sequence[GroupDimension | str] | None = None,
    stack_direction: Literal["up", "down", "center", "center_whole", "centerwhole"] | None = None,
    dot_size: float | None = None,
    stack_ratio: float | None = None,
    orientation: Literal["horizontal", "vertical"] | None = None,
    weights: _SampleWeights | None = None,
    weight_kind: Literal["case", "frequency"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Dotplot: ...
@overload
def dotplot(
    data: _DataSource | None = None,
    *,
    value: _NumericInput,
    quantiles: int,
    layout: Literal["stack", "weave", "swarm"] | None = None,
    stack_direction: Literal["up", "down", "center", "center_whole", "centerwhole"] | None = None,
    dot_size: float | None = None,
    stack_ratio: float | None = None,
    orientation: Literal["horizontal", "vertical"] | None = None,
    weights: _SampleWeights | None = None,
    weight_kind: Literal["case", "frequency"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Dotplot: ...
@overload
def dotplot(
    data: _DataSource | None = None,
    *,
    centers: _NumericInput,
    counts: _Frequencies,
    stack_direction: Literal["up", "down", "center", "center_whole", "centerwhole"] | None = None,
    dot_size: float | None = None,
    stack_ratio: float | None = None,
    orientation: Literal["horizontal", "vertical"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Dotplot: ...
@overload
def dotplot(
    *,
    edges: _NumericInput,
    counts: _Frequencies,
    stack_direction: Literal["up", "down", "center", "center_whole", "centerwhole"] | None = None,
    dot_size: float | None = None,
    stack_ratio: float | None = None,
    orientation: Literal["horizontal", "vertical"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Dotplot: ...
@overload
def dotplot(
    data: _DataSource | None = None,
    *,
    quantile_values: _NumericInput,
    quantile_probabilities: _NumericInput,
    layout: Literal["stack", "weave", "swarm"] | None = None,
    stack_direction: Literal["up", "down", "center", "center_whole", "centerwhole"] | None = None,
    dot_size: float | None = None,
    stack_ratio: float | None = None,
    orientation: Literal["horizontal", "vertical"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Dotplot: ...
def dotplot(
    data: _DataSource | None = None,
    *,
    value: _NumericInput | None = None,
    centers: _NumericInput | None = None,
    edges: _NumericInput | None = None,
    counts: _Frequencies | None = None,
    quantile_values: _NumericInput | None = None,
    quantile_probabilities: _NumericInput | None = None,
    binning: Literal["dotdensity", "histodot"] | None = None,
    bin_width: float | None = None,
    bin_edges: _BinEdgesInput | None = None,
    bin_closure: Literal["left", "right"] | None = None,
    bin_scope: Literal["group", "panel", "plot"] | Sequence[GroupDimension | str] | None = None,
    quantiles: int | None = None,
    layout: Literal["stack", "weave", "swarm"] | None = None,
    stack_direction: Literal["up", "down", "center", "center_whole", "centerwhole"] | None = None,
    dot_size: float | None = None,
    stack_ratio: float | None = None,
    orientation: Literal["horizontal", "vertical"] | None = None,
    weights: _SampleWeights | None = None,
    weight_kind: Literal["case", "frequency"] | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Dotplot:
    """Construct a binned dotplot or equal-probability quantile dotplot."""
    plot = Dotplot._from_owner(
        _native._PlotOwner.dotplot(
            data,
            value=value,
            centers=centers,
            edges=edges,
            counts=counts,
            quantile_values=quantile_values,
            quantile_probabilities=quantile_probabilities,
            hue=hue,
            group=group,
        )
    )
    if binning is not None or bin_width is not None or bin_edges is not None or bin_closure is not None:
        method: Literal["dotdensity", "histodot"]
        if binning is not None:
            method = binning
        elif bin_edges is not None:
            method = "histodot"
        else:
            method = "dotdensity"
        plot.binning(
            method,
            bin_width=bin_width,
            bin_edges=bin_edges,
            bin_closure=bin_closure,
        )
    if bin_scope is not None:
        if isinstance(bin_scope, str):
            plot.bin_scope(cast(Literal["group", "panel", "plot"], bin_scope))
        else:
            plot.bin_scope(by=bin_scope)
    if quantiles is not None:
        plot.quantiles(quantiles)
    if layout is not None:
        plot.layout(layout)
    if stack_direction is not None:
        plot.stack_direction(stack_direction)
    if dot_size is not None:
        plot.dot_size(dot_size)
    if stack_ratio is not None:
        plot.stack_ratio(stack_ratio)
    if orientation is not None:
        plot.orientation(orientation)
    if weights is not None:
        resolved_kind: Literal["case", "frequency"]
        if weight_kind is not None:
            resolved_kind = weight_kind
        elif quantiles is not None:
            resolved_kind = "frequency" if isinstance(weights, _native.IntegerValues) else "case"
        else:
            resolved_kind = "frequency"
        plot._owner.sample_weights(weights, resolved_kind)
    elif weight_kind is not None:
        raise TypeError("dotplot: weight_kind requires weights=...")
    return plot


def stem(
    data: _DataSource | None = None,
    *,
    position: _PositionColumn,
    value: _NumericInput,
    baseline: _BarBaselineInput | None = None,
    head: Literal["circle", "none"] = "circle",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Stem:
    """Construct a two-dimensional stem (lollipop) plot."""
    plot = Stem._from_owner(
        _native._PlotOwner.stem(data, position=position, value=value, hue=hue, group=group)
    )
    if baseline is not None:
        plot.baseline(baseline)
    plot.head(head).orientation(orientation)
    return plot


def errorbar(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    y: _PositionColumn,
    arms: ErrorArms | None = None,
    xerr: _ErrorQuantityInput | RangeErrors | None = None,
    x_minus: _ErrorQuantityInput | None = None,
    x_plus: _ErrorQuantityInput | None = None,
    x_lower: _ErrorQuantityInput | None = None,
    x_upper: _ErrorQuantityInput | None = None,
    x_lower_only: _ErrorBooleanInput | None = None,
    x_upper_only: _ErrorBooleanInput | None = None,
    x_error_unit: Unit | str | None = None,
    yerr: _ErrorQuantityInput | RangeErrors | None = None,
    y_minus: _ErrorQuantityInput | None = None,
    y_plus: _ErrorQuantityInput | None = None,
    y_lower: _ErrorQuantityInput | None = None,
    y_upper: _ErrorQuantityInput | None = None,
    y_lower_only: _ErrorBooleanInput | None = None,
    y_upper_only: _ErrorBooleanInput | None = None,
    y_error_unit: Unit | str | None = None,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
    center: Literal["point", "line", "line_points", "none"] = "point",
    caps: Literal["theme", "none"] | float = "theme",
    arm_order: Literal["below_center", "above_center"] = "below_center",
    arm_color: Color | None = None,
    arm_width: float | None = None,
    arm_pattern: LinePattern | str | None = None,
    cap_width: float | None = None,
) -> Errorbar:
    """Construct a two-dimensional Cartesian errorbar plot."""
    plot = Errorbar._from_owner(
        _native._PlotOwner.errorbar(
            data,
            x=x,
            y=y,
            arms=arms,
            xerr=xerr,
            x_minus=x_minus,
            x_plus=x_plus,
            x_lower=x_lower,
            x_upper=x_upper,
            x_lower_only=x_lower_only,
            x_upper_only=x_upper_only,
            x_error_unit=x_error_unit,
            yerr=yerr,
            y_minus=y_minus,
            y_plus=y_plus,
            y_lower=y_lower,
            y_upper=y_upper,
            y_lower_only=y_lower_only,
            y_upper_only=y_upper_only,
            y_error_unit=y_error_unit,
            hue=hue,
            group=group,
        )
    )
    if center != "point":
        plot.center(center)
    if caps != "theme":
        plot.caps(caps)
    if arm_order != "below_center":
        plot.arm_order(arm_order)
    if arm_color is not None:
        plot.arm_color(arm_color)
    if arm_width is not None:
        plot.arm_width(arm_width)
    if arm_pattern is not None:
        plot.arm_pattern(arm_pattern)
    if cap_width is not None:
        plot.cap_width(cap_width)
    return plot


def horizon(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    value: _NumericInput,
    group: _DiscreteKeyInput | None = None,
    bands: int = 4,
    baseline: _BarBaselineInput | None = None,
    band_width: float | None = None,
    negative: Literal["mirror", "below"] = "mirror",
    saturate: bool = False,
    interpolate: Literal["linear", "step_pre", "step_post", "step_mid"] = "linear",
) -> Horizon:
    """Fold deviations into a common set of bands across aligned group strips."""
    plot = Horizon._from_owner(_native._PlotOwner.horizon(data, x=x, value=value, group=group))
    plot.bands(bands).negative(negative).saturate(saturate).interpolate(interpolate)
    if baseline is not None:
        plot.baseline(baseline)
    if band_width is not None:
        plot.band_width(band_width)
    return plot


def area(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    value: _NumericInput,
    baseline: _BarBaselineInput | None = None,
    interpolate: Literal["linear", "step_pre", "step_post", "step_mid"] = "linear",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Area:
    """Construct a filled area plot between `value` and a constant or per-observation baseline."""
    plot = Area._from_owner(
        _native._PlotOwner.area(data, x=x, value=value, hue=hue, group=group)
    )
    plot.orientation(orientation).interpolate(interpolate)
    if baseline is not None:
        plot.baseline(baseline)
    return plot


def ribbon(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    lower: _NumericInput,
    upper: _NumericInput,
    where: _BooleanInput | None = None,
    orientation: Literal["vertical", "horizontal"] = "vertical",
    interpolate: Literal["linear", "step_pre", "step_post", "step_mid"] = "linear",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Ribbon:
    """Construct an ordered ribbon band (`lower <= upper`) with optional mask and orientation."""
    plot = Ribbon._from_owner(
        _native._PlotOwner.ribbon(
            data, x=x, lower=lower, upper=upper, where=where, hue=hue, group=group,
        )
    )
    plot.orientation(orientation).interpolate(interpolate)
    return plot


@overload
def fill_between(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    first: _NumericInput,
    second: _NumericInput,
    condition: Literal["above", "below"] | None = None,
    where: None = None,
    orientation: Literal["vertical", "horizontal"] = "vertical",
    interpolate: Literal["linear", "step_pre", "step_post", "step_mid"] = "linear",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> FillBetween: ...


@overload
def fill_between(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    first: _NumericInput,
    second: _NumericInput,
    condition: None = None,
    where: _BooleanInput,
    orientation: Literal["vertical", "horizontal"] = "vertical",
    interpolate: Literal["linear", "step_pre", "step_post", "step_mid"] = "linear",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> FillBetween: ...


def fill_between(
    data: _DataSource | None = None,
    *,
    x: _PositionColumn,
    first: _NumericInput,
    second: _NumericInput,
    condition: Literal["above", "below"] | None = None,
    where: _BooleanInput | None = None,
    orientation: Literal["vertical", "horizontal"] = "vertical",
    interpolate: Literal["linear", "step_pre", "step_post", "step_mid"] = "linear",
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> FillBetween:
    """Construct a filled region between two potentially crossing curves `first` and `second`."""
    plot = FillBetween._from_owner(
        _native._PlotOwner.fill_between(
            data,
            x=x,
            first=first,
            second=second,
            condition=condition,
            where=where,
            hue=hue,
            group=group,
        )
    )
    plot.orientation(orientation).interpolate(interpolate)
    return plot


def strip(
    data: _DataSource | None = None,
    *,
    category: _PositionColumn,
    value: _NumericInput,
    position: _StripPosition | None = None,
    orientation: Literal["vertical", "horizontal"] = "vertical",
    native_scale: bool = False,
    hue: _DiscreteKeyInput | None = None,
    group: _DiscreteKeyInput | None = None,
) -> Strip:
    """Construct an individual-observation strip plot."""
    plot = Strip._from_owner(
        _native._PlotOwner.strip(data, category=category, value=value, hue=hue, group=group)
    )
    if native_scale:
        plot.native_scale(True)
    if position is not None:
        plot.position(position)
    plot.orientation(orientation)
    return plot


def qq(data: _DataSource | None = None, *, value: _NumericInput) -> Qq:
    return Qq._from_owner(_native._PlotOwner.qq(data, value=value))


@overload
def point_interval(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, lower: _NumericInput, upper: _NumericInput,
    native_scale: bool = False,
) -> PointInterval: ...


@overload
def point_interval(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, intervals: _native.IntervalBands,
    native_scale: bool = False,
) -> PointInterval: ...


def point_interval(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput,
    lower: _NumericInput | None = None,
    upper: _NumericInput | None = None,
    intervals: _native.IntervalBands | None = None,
    native_scale: bool = False,
) -> PointInterval:
    if intervals is not None:
        if lower is not None or upper is not None:
            raise _native.DataError(
                "point_interval: specify either (lower, upper) or intervals, not both"
            )
        return PointInterval._from_owner(_native._PlotOwner.point_interval_levels(
            data, category=category, estimate=estimate, intervals=intervals,
        )).native_scale(native_scale)
    if lower is None or upper is None:
        raise _native.DataError(
            "point_interval: lower and upper are required unless intervals is supplied"
        )
    return PointInterval._from_owner(_native._PlotOwner.point_interval(
        data, category=category, estimate=estimate, lower=lower, upper=upper,
    )).native_scale(native_scale)


@overload
def line(
    data: _DataSource | None = None, *, x: _NumericInput | _CategoryInput,
    y: _NumericInput | _NumericRectangle,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    by_row_position: Literal[False] = False,
    numeric_only: Literal[False] = False,
    gaps: _GapPolicy = "family_default",
) -> Line: ...


@overload
def line(
    data: _DataSource | None = None, *, y: _NumericInput | _NumericRectangle,
    by_row_position: Literal[True],
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    numeric_only: Literal[False] = False,
    gaps: _GapPolicy = "family_default",
) -> Line: ...


@overload
def line(
    data: _DataSource, *, by_row_position: Literal[True],
    numeric_only: Literal[True],
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    gaps: _GapPolicy = "family_default",
) -> Line: ...


@overload
def line(
    *,
    function: Function | Callable[[float], float | None],
    domain: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain | Literal["host_axis"],
    samples: int,
) -> Line: ...


@overload
def line(
    *,
    function: Function | Callable[[float], float | None],
    domain: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain | Literal["host_axis"],
    sampling: CurveSampling | None = None,
) -> Line: ...


@overload
def line(
    data: _DataSource | None = None,
    *,
    function: Function | Callable[[float], float | None],
    nodes: _NumericInput,
    sampling: CurveSampling | None = None,
) -> Line: ...


def line(
    data: _DataSource | None = None, *,
    x: _NumericInput | _CategoryInput = cast("_NumericInput | _CategoryInput", _UNSET),
    y: _NumericInput | _NumericRectangle = cast("_NumericInput | _NumericRectangle", _UNSET),
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    by_row_position: bool = False, numeric_only: bool = False,
    gaps: _GapPolicy = "family_default",
    function: Function | Callable[[float], float | None] | None = None,
    domain: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain | Literal["host_axis"] | None = None,
    nodes: _NumericInput | None = None,
    samples: int | None = None,
    sampling: CurveSampling | None = None,
) -> Line:
    if (
        function is not None
        or domain is not None
        or nodes is not None
        or samples is not None
        or sampling is not None
    ):
        if function is None:
            raise TypeError("line() function mode requires function=")
        if (
            x is not _UNSET
            or y is not _UNSET
            or hue is not None
            or group is not None
            or by_row_position
            or numeric_only
            or gaps != "family_default"
        ):
            raise TypeError(
                "line() function mode is mutually exclusive with x, y, hue, group, "
                "by_row_position, numeric_only, and gaps"
            )
        return Line._from_owner(
            _native._PlotOwner.line_function(
                data,
                function=function,
                domain=domain,
                nodes=nodes,
                samples=samples,
                sampling=sampling,
            )
        )
    return Line._from_owner(_native._PlotOwner.line(
        data, x=x, y=y, hue=hue, group=group, by_row_position=by_row_position,
        numeric_only=numeric_only, unset=_UNSET,
    )).gaps(gaps)


def step(
    data: _DataSource | None = None, *, x: _NumericInput | _CategoryInput,
    y: _NumericInput, where: Literal["pre", "post", "mid"] = "post",
    group: _DiscreteKeyInput | None = None, hue: _DiscreteKeyInput | None = None,
) -> Step:
    return Step._from_owner(_native._PlotOwner.step(
        data, x=x, y=y, where=where, group=group, hue=hue,
    ))


def stairs(
    data: _DataSource | None = None, *,
    edges: _NumericInput | _CategoryInput = _NO_BAR_VALUE,
    values: _NumericInput,
    baseline: _BarBaselineInput | None = None,
    fill: bool = False,
    close_chord: bool = False,
    orientation: Literal["vertical", "horizontal"] = "vertical",
    indexed: bool = False,
) -> Stairs:
    return Stairs._from_owner(_native._PlotOwner.stairs(
        data, edges=edges, values=values, baseline=baseline,
        fill=fill, close_chord=close_chord, orientation=orientation,
        indexed=indexed, unset=_UNSET,
    ))


@overload
def summary_line(
    data: _DataSource | None = None, *,
    x: _NumericInput | _CategoryInput, value: _NumericInput,
    statistic: _BarStatistic = "mean",
    interval: _SummaryInterval = None,
    group: _DiscreteKeyInput | None = None,
    hue: _DiscreteKeyInput | None = None,
    units: _CategoryInput | None = None,
    weights: _NumericColumnInput | None = None,
    weight_kind: Literal["case"] = "case",
    missing: Literal["error", "omit_null"] = "error",
    output_unit: str | Unit | None = None,
) -> SummaryLine: ...


@overload
def summary_line(
    data: _DataSource | None = None, *,
    x: _NumericInput | _CategoryInput, value: _NumericInput,
    statistic: _BarStatistic = "mean",
    interval: _SummaryInterval = None,
    group: _DiscreteKeyInput | None = None,
    hue: _DiscreteKeyInput | None = None,
    units: _CategoryInput | None = None,
    weights: _Frequencies,
    weight_kind: Literal["frequency"],
    missing: Literal["error", "omit_null"] = "error",
    output_unit: str | Unit | None = None,
) -> SummaryLine: ...


def summary_line(
    data: _DataSource | None = None, *,
    x: _NumericInput | _CategoryInput, value: _NumericInput,
    statistic: _BarStatistic = "mean",
    interval: _SummaryInterval = None,
    group: _DiscreteKeyInput | None = None,
    hue: _DiscreteKeyInput | None = None,
    units: _CategoryInput | None = None,
    weights: _SampleWeights | None = None,
    weight_kind: Literal["case", "frequency"] = "case",
    missing: Literal["error", "omit_null"] = "error",
    output_unit: str | Unit | None = None,
) -> SummaryLine:
    plot = SummaryLine._from_owner(
        _native._PlotOwner.summary_line(data, x=x, value=value, hue=hue, group=group)
    )
    if statistic != "mean":
        plot.statistic(statistic)
    if interval is not None and interval != "none":
        plot.interval(interval)
    if units is not None:
        plot.sampling_units(units)
    if weights is not None:
        plot._owner.sample_weights(weights, weight_kind)
    elif weight_kind != "case":
        raise ValueError("weight_kind requires weights")
    if missing != "error":
        plot.missing(missing)
    if output_unit is not None:
        plot.output_unit(output_unit)
    return plot


def trajectory(
    data: _DataSource | None = None, *, x: _NumericInput | _CategoryInput,
    y: _NumericInput, group: _DiscreteKeyInput, hue: _DiscreteKeyInput | None = None,
    gaps: _GapPolicy = "family_default",
) -> Trajectory:
    return Trajectory._from_owner(_native._PlotOwner.trajectory(
        data, x=x, y=y, group=group, hue=hue,
    )).gaps(gaps)


@overload
def line_path(
    data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
    group: _DiscreteKeyInput | None = None, hue: _DiscreteKeyInput | None = None,
    gaps: _GapPolicy = "family_default",
) -> LinePath: ...


@overload
def line_path(
    data: _DataSource | None = None, *,
    x_columns: _NumericRectangle, y_columns: _NumericRectangle | _NumericColumnInput,
    hue: _DiscreteKeyInput | None = None, gaps: _GapPolicy = "family_default",
) -> LinePath: ...


@overload
def line_path(
    data: _DataSource | None = None, *,
    x_columns: _NumericColumnInput, y_columns: _NumericRectangle,
    hue: _DiscreteKeyInput | None = None, gaps: _GapPolicy = "family_default",
) -> LinePath: ...


@overload
def line_path(
    *, series: Iterable[tuple[RawKey, _NumericInput, _NumericInput] | tuple[RawKey, _DataSource, _NumericInput, _NumericInput]],
    hue: _DiscreteKeyInput | None = None, gaps: _GapPolicy = "family_default",
) -> LinePath: ...


@overload
def line_path(
    *,
    function: ParametricFunction
    | tuple[Function | Callable[[float], float | None], Function | Callable[[float], float | None]]
    | Callable[[float], tuple[float, float] | None],
    parameter: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain,
    samples: int,
    periodic: bool = False,
    parameter_unit: Unit | str | None = None,
) -> LinePath: ...


@overload
def line_path(
    *,
    function: ParametricFunction
    | tuple[Function | Callable[[float], float | None], Function | Callable[[float], float | None]]
    | Callable[[float], tuple[float, float] | None],
    parameter: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain,
    sampling: CurveSampling | None = None,
    periodic: bool = False,
    parameter_unit: Unit | str | None = None,
) -> LinePath: ...


@overload
def line_path(
    data: _DataSource | None = None,
    *,
    function: ParametricFunction
    | tuple[Function | Callable[[float], float | None], Function | Callable[[float], float | None]]
    | Callable[[float], tuple[float, float] | None],
    nodes: _NumericInput,
    sampling: CurveSampling | None = None,
    periodic: bool = False,
    parameter_unit: Unit | str | None = None,
) -> LinePath: ...


def line_path(
    data: _DataSource | None = None, *, x: _NumericInput | None = None, y: _NumericInput | None = None,
    x_columns: _NumericRectangle | _NumericColumnInput | None = None,
    y_columns: _NumericRectangle | _NumericColumnInput | None = None,
    series: object = None, group: _DiscreteKeyInput | None = None, hue: _DiscreteKeyInput | None = None,
    gaps: _GapPolicy = "family_default",
    function: ParametricFunction
    | tuple[Function | Callable[[float], float | None], Function | Callable[[float], float | None]]
    | Callable[[float], tuple[float, float] | None]
    | None = None,
    parameter: tuple[float, float] | tuple[Quantity, Quantity] | CurveDomain | None = None,
    nodes: _NumericInput | None = None,
    samples: int | None = None,
    sampling: CurveSampling | None = None,
    periodic: bool = False,
    parameter_unit: Unit | str | None = None,
) -> LinePath:
    """Connect rows in source order, optionally in independent keyed series, or sample a 2D parametric curve."""
    if (
        function is not None
        or parameter is not None
        or nodes is not None
        or samples is not None
        or sampling is not None
        or periodic
        or parameter_unit is not None
    ):
        if function is None:
            raise TypeError("line_path() function mode requires function=")
        if (
            x is not None
            or y is not None
            or x_columns is not None
            or y_columns is not None
            or series is not None
            or group is not None
            or hue is not None
            or gaps != "family_default"
        ):
            raise TypeError(
                "line_path() function mode is mutually exclusive with x, y, x_columns, "
                "y_columns, series, group, hue, and gaps"
            )
        return LinePath._from_owner(
            _native._PlotOwner.line_path_function(
                data,
                function=function,
                parameter=parameter,
                nodes=nodes,
                samples=samples,
                sampling=sampling,
                periodic=periodic,
                parameter_unit=parameter_unit,
            )
        )
    if x_columns is not None or y_columns is not None:
        if (x_columns is None or y_columns is None or x is not None or y is not None
                or series is not None or group is not None):
            raise TypeError("line_path requires both x_columns and y_columns, without x, y, series or group")
        return LinePath._from_owner(_native._PlotOwner.line_path_columns(
            data, x=x_columns, y=y_columns, hue=hue,
        )).gaps(gaps)
    return LinePath._from_owner(_native._PlotOwner.line_path(
        data, x=x, y=y, series=series, group=group, hue=hue,
    )).gaps(gaps)


def interaction(
    data: _DataSource | None = None, *, condition: _CategoryInput,
    estimate: _NumericInput, group: _DiscreteKeyInput,
    lower: _NumericInput, upper: _NumericInput, hue: _DiscreteKeyInput | None = None,
) -> Interaction:
    return Interaction._from_owner(_native._PlotOwner.interaction(
        data, condition=condition, estimate=estimate, group=group,
        lower=lower, upper=upper, hue=hue,
    ))


@overload
def coefficient(
    data: _DataSource | None = None, *, term: _CategoryInput,
    estimate: _NumericInput,
) -> Coefficient: ...


@overload
def coefficient(
    data: _DataSource | None = None, *, term: _CategoryInput,
    estimate: _NumericInput, lower: _NumericInput, upper: _NumericInput,
) -> Coefficient: ...


def coefficient(
    data: _DataSource | None = None, *, term: _CategoryInput,
    estimate: _NumericInput,
    lower: _NumericInput = cast("_NumericInput", _UNSET),
    upper: _NumericInput = cast("_NumericInput", _UNSET),
) -> Coefficient:
    return Coefficient._from_owner(_native._PlotOwner.coefficient(
        data, term=term, estimate=estimate, lower=lower, upper=upper, unset=_UNSET,
    ))


def forest(
    data: _DataSource | None = None, *, term: _CategoryInput,
    estimate: _NumericInput, lower: _NumericInput, upper: _NumericInput,
    reference: float,
) -> Forest:
    return Forest._from_owner(_native._PlotOwner.forest(
        data, term=term, estimate=estimate, lower=lower, upper=upper,
        reference=reference,
    ))


def dumbbell(
    data: _DataSource | None = None, *, category: _PositionColumn,
    left: _NumericInput, right: _NumericInput,
    left_label: str, left_color: _ColorInput, right_label: str, right_color: _ColorInput,
    group: _DiscreteKeyInput | None = None,
    native_scale: bool = False,
) -> Dumbbell:
    """Create a horizontal dumbbell comparison plot.

    ``left_color`` and ``right_color`` accept ``Color``, ``OpaqueColor``, ASCII
    hex ``#RRGGBB`` / ``#RRGGBBAA``, or a namespaced named color (``css:``,
    ``xkcd:``, ``crayon:``).
    """
    return Dumbbell._from_owner(_native._PlotOwner.dumbbell(
        data, category=category, left=left, right=right,
        left_label=left_label, left_color=left_color,
        right_label=right_label, right_color=right_color, group=group,
    )).native_scale(native_scale)


def confusion_matrix(
    data: _DataSource | None = None, *,
    true_labels: _DiscreteKeyInput | None = None,
    predicted_labels: _DiscreteKeyInput | None = None,
    weights: _NumericColumnInput | None = None,
    labels: _DiscreteKeyInput | None = None,
    counts: _NumericRectangle | _native.NdArray[int] | None = None,
    mass: _NumericRectangle | _native.NdArray[float] | None = None,
    mass_unit: Unit | str | None = None,
    proportions: _NumericRectangle | _native.NdArray[float] | None = None,
    normalized_by: _ConfusionNorm | None = None,
    normalize: _ConfusionNorm | None = None,
    annotation: _ConfusionLabel | None = None,
    highlight_diagonal: bool = False,
    display_mask: _BooleanInput | _native.CellValues | None = None,
) -> ConfusionMatrix:
    """Reduce paired labels or display one supplied labeled square table."""
    plot = ConfusionMatrix._from_owner(_native._PlotOwner.confusion_matrix(
        data, true_labels=true_labels, predicted_labels=predicted_labels, weights=weights,
        labels=labels, counts=counts, mass=mass, mass_unit=mass_unit, proportions=proportions,
        normalized_by=normalized_by, normalize=normalize, annotation=annotation,
        highlight_diagonal=highlight_diagonal,
    ))
    if display_mask is not None:
        plot.display_mask(display_mask)
    return plot


@overload
def heatmap(
    data: _DataSource | None = None, *, grid: _NumericRectangle,
) -> Heatmap: ...


@overload
def heatmap(
    data: _DataSource | None = None, *, x: _CategoryInput,
    y: _CategoryInput, fill: _NumericInput,
) -> Heatmap: ...


def heatmap(
    data: _DataSource | None = None, *,
    grid: _NumericRectangle = cast("_NumericRectangle", _UNSET),
    x: _CategoryInput = cast("_CategoryInput", _UNSET),
    y: _CategoryInput = cast("_CategoryInput", _UNSET),
    fill: _NumericInput = cast("_NumericInput", _UNSET),
) -> Heatmap:
    return Heatmap._from_owner(_native._PlotOwner.heatmap(
        data, grid=grid, x=x, y=y, fill=fill, unset=_UNSET,
    ))


class CalendarHeatmap(_Facet, _Annotations, _ContinuousColor, _FillAlpha, Plot):
    __module__ = "lichtung_plot.plots"
    __slots__ = ()

    def week_start(self, week_start: Literal["monday", "sunday"]) -> CalendarHeatmap:
        """Select the Gregorian week start day (`"monday"` or `"sunday"`)."""
        self._owner.calendar_week_start(week_start)
        return self

    def get_week_start(self) -> Literal["monday", "sunday"]:
        """Read the authored week start day."""
        return self._owner.get_calendar_week_start()

    def clear_week_start(self) -> CalendarHeatmap:
        """Reset week start day to `"monday"`."""
        self._owner.calendar_week_start(None)
        return self

    def month_borders(self, visible: bool) -> CalendarHeatmap:
        """Show or hide stepped Gregorian month-boundary paths."""
        self._owner.calendar_month_borders(visible)
        return self

    def get_month_borders(self) -> bool:
        """Read whether stepped month-boundary paths are enabled."""
        return self._owner.get_calendar_month_borders()

    def clear_month_borders(self) -> CalendarHeatmap:
        """Reset month-boundary visibility to the default (`True`)."""
        self._owner.calendar_month_borders(None)
        return self

    def aggregate(
        self, aggregate: Literal["sum", "mean", "min", "max", "count"]
    ) -> CalendarHeatmap:
        """Select daily aggregation for duplicate civil dates."""
        self._owner.calendar_aggregate(aggregate)
        return self

    def get_aggregate(self) -> Literal["sum", "mean", "min", "max", "count"] | None:
        """Read the authored daily aggregation policy, or `None` when duplicates are rejected."""
        return self._owner.get_calendar_aggregate()

    def clear_aggregate(self) -> CalendarHeatmap:
        """Clear daily aggregation so duplicate civil dates are rejected."""
        self._owner.calendar_aggregate(None)
        return self

    def timezone(self, timezone: _native.TimeZone | str | _tzinfo) -> CalendarHeatmap:
        """Set the timezone used to map `TimeValues` instants to local Gregorian dates."""
        self._owner.calendar_timezone(timezone)
        return self

    def get_timezone(self) -> _native.TimeZone | None:
        """Read the authored timezone override, if any."""
        return self._owner.get_calendar_timezone()

    def clear_timezone(self) -> CalendarHeatmap:
        """Clear any explicit timezone override."""
        self._owner.calendar_timezone(None)
        return self

    def locale(self, locale: str) -> CalendarHeatmap:
        """Set the BCP 47 locale tag for Gregorian month and weekday labels."""
        self._owner.calendar_locale(locale)
        return self

    def get_locale(self) -> str | None:
        """Read the authored BCP 47 locale tag, if any."""
        return self._owner.get_calendar_locale()

    def clear_locale(self) -> CalendarHeatmap:
        """Clear any explicit locale override."""
        self._owner.calendar_locale(None)
        return self

    def show_values(self, visible: bool) -> CalendarHeatmap:
        """Show or hide per-cell numeric value labels."""
        self._owner.calendar_show_values(visible)
        return self

    def get_show_values(self) -> bool:
        """Read whether per-cell value labels are enabled."""
        return self._owner.get_calendar_show_values()

    def clear_show_values(self) -> CalendarHeatmap:
        """Reset per-cell value label visibility to `False`."""
        self._owner.calendar_show_values(None)
        return self

    def stat_result(
        self, *, panel: PanelPath | None = None, cancel: CancelToken | None = None
    ) -> CalendarResult:
        """Compute the calendar heatmap scientific result without rendering."""
        return cast(CalendarResult, self._owner.stat_result(panel=panel, cancel=cancel))


def calendar_heatmap(
    data: _DataSource | None = None,
    *,
    dates: _NumericInput,
    values: _NumericInput,
    week_start: Literal["monday", "sunday"] = "monday",
    month_borders: bool = True,
    aggregate: Literal["sum", "mean", "min", "max", "count"] | None = None,
    timezone: _native.TimeZone | str | _tzinfo | None = None,
    locale: str | None = None,
    show_values: bool = False,
) -> CalendarHeatmap:
    """Construct a Gregorian calendar heatmap from exact civil dates or instants and values."""
    return CalendarHeatmap._from_owner(
        _native._PlotOwner.calendar_heatmap(
            data,
            dates=dates,
            values=values,
            week_start=week_start,
            month_borders=month_borders,
            aggregate=aggregate,
            timezone=timezone,
            locale=locale,
            show_values=show_values,
        )
    )


def _construct_bar(
    plot_type: type[Bar | HorizontalBar],
    horizontal: bool,
    data: _DataSource | None,
    *,
    category: _PositionColumn | None,
    categories: _PositionColumn | None,
    count: bool,
    samples: object,
    estimate: object,
    height: object,
    start: object,
    end: object,
    lower: object,
    upper: object,
    minus: object,
    plus: object,
    interval: object,
    error_bar: object,
    statistic: object,
    weights: _SampleWeights | None,
    weight_kind: Literal["case", "frequency"],
    series: _CategoryInput | None,
    series_keys: _PositionColumn | None,
    heights: _BarMatrixInput | None,
    estimates: _BarMatrixInput | None,
    baseline: _BarBaselineInput | None,
    native_scale: bool,
) -> Bar | HorizontalBar:
    def reject_supplied(names: Sequence[str], values: Sequence[object], mode: str) -> None:
        for name, value in zip(names, values):
            if value is not _UNSET:
                raise TypeError(f"{mode} does not accept {name}")

    def reject_sample_only(mode: str) -> None:
        if error_bar is not _UNSET:
            raise TypeError("error_bar is sample-only; endpoints and matrices retain their values")
        if statistic is not _UNSET:
            raise TypeError("statistic is sample-only; endpoints and matrices retain their values")
        if weights is not None or weight_kind != "case":
            raise TypeError(f"weights are sample-only; {mode} does not accept them")

    if not isinstance(count, bool):
        raise TypeError("count must be a bool")

    matrix = heights is not _UNSET or estimates is not _UNSET
    if matrix:
        if count:
            raise TypeError("matrix bar does not accept count=True")
        if horizontal:
            raise TypeError("matrix bar input is only supported by bar")
        if heights is not _UNSET and estimates is not _UNSET:
            raise TypeError("heights and estimates are mutually exclusive")
        if category is not None:
            raise TypeError("matrix bar requires categories=, not category=")
        reject_supplied(
            ("samples", "estimate", "height", "start", "end", "interval"),
            (samples, estimate, height, start, end, interval),
            "matrix bar",
        )
        reject_sample_only("matrix bar")
        if series is not None:
            raise TypeError("matrix bar accepts series_keys, not series")
        if categories is None or series_keys is _UNSET or series_keys is None:
            raise TypeError("matrix bar requires categories and series_keys")
        values = cast(
            "_BarMatrixInput",
            heights if heights is not _UNSET else estimates,
        )
        owner = _native._PlotOwner.bar_matrix(
            data, categories=categories, series_keys=series_keys,
            values=values, estimates=estimates is not _UNSET, unset=_UNSET,
            lower=lower, upper=upper, minus=minus, plus=plus,
        )
        plot = plot_type._from_owner(owner)
        if baseline is not _UNSET and baseline is not None:
            plot.baseline(baseline)
        return plot.native_scale(native_scale)

    if series_keys is not _UNSET:
        raise TypeError("series_keys is only accepted with matrix heights= or estimates=")
    if category is not None and categories is not None:
        raise TypeError("supply either category or categories, not both")
    if categories is not None:
        raise TypeError("long-form bars require category=, not categories=")
    if category is None:
        raise TypeError("category is required")

    has_spans = start is not _UNSET or end is not _UNSET
    if has_spans and (start is _UNSET or end is _UNSET):
        raise TypeError("start and end must be supplied together")
    modes = sum([
        count,
        samples is not _UNSET,
        estimate is not _UNSET,
        height is not _UNSET,
        has_spans,
    ])
    if modes != 1:
        raise TypeError("supply exactly one of count=True, samples, estimate, height or start/end")

    native = _native._PlotOwner
    if count:
        reject_supplied(
            ("lower", "upper", "minus", "plus", "interval", "error_bar", "statistic"),
            (lower, upper, minus, plus, interval, error_bar, statistic),
            "count bars",
        )
        if weight_kind != "case":
            raise TypeError("count bars accept additive numeric weights, not frequency weights")
        name = "horizontal_bar_counts" if horizontal else "bar_counts"
        owner = getattr(native, name)(
            data, category=category, weights=weights, series=series,
        )
    elif samples is not _UNSET:
        reject_supplied(
            ("lower", "upper", "minus", "plus", "interval"),
            (lower, upper, minus, plus, interval),
            "sample bars",
        )
        prefix = "horizontal_bar" if horizontal else "bar"
        owner = getattr(native, prefix)(
            data, category=category, samples=samples, estimate=estimate, lower=lower,
            upper=upper, interval=interval, error_bar=error_bar, statistic=statistic,
            series=series, unset=_UNSET,
        )
    elif estimate is not _UNSET:
        if minus is not _UNSET or plus is not _UNSET:
            raise TypeError("minus/plus errors require height or start/end input")
        reject_sample_only("estimate bars")
        prefix = "horizontal_bar" if horizontal else "bar"
        owner = getattr(native, prefix)(
            data, category=category, samples=samples, estimate=estimate, lower=lower,
            upper=upper, interval=interval, error_bar=error_bar, statistic=statistic,
            series=series, unset=_UNSET,
        )
    elif height is not _UNSET:
        if interval is not _UNSET:
            raise TypeError("interval is estimate-only; height bars accept lower/upper or minus/plus")
        reject_sample_only("height bars")
        name = "horizontal_bar_heights" if horizontal else "bar_heights"
        owner = getattr(native, name)(
            data, category=category, height=height, lower=lower, upper=upper,
            minus=minus, plus=plus, series=series, unset=_UNSET,
        )
    else:
        if interval is not _UNSET:
            raise TypeError("interval is estimate-only; span bars accept lower/upper or minus/plus")
        if baseline is not _UNSET and baseline is not None:
            raise TypeError("span bars define both endpoints; baseline is not accepted")
        reject_sample_only("span bars")
        name = "horizontal_bar_spans" if horizontal else "bar_spans"
        owner = getattr(native, name)(
            data, category=category, start=start, end=end, lower=lower, upper=upper,
            minus=minus, plus=plus, series=series, unset=_UNSET,
        )
    plot = plot_type._from_owner(owner)
    if samples is not _UNSET and (weights is not None or weight_kind != "case"):
        plot._owner.sample_weights(weights, weight_kind)
    if baseline is not _UNSET and baseline is not None:
        plot.baseline(baseline)
    return plot.native_scale(native_scale)


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    count: Literal[True],
    weights: _NumericColumnInput | None = None,
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    samples: _NumericInput, error_bar: _ErrorBar = ...,
    statistic: _BarStatistic = ...,
    weights: _NumericColumnInput | None = None,
    weight_kind: Literal["case"] = "case",
    baseline: _BarBaselineInput = ...,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    samples: _NumericInput, error_bar: _ErrorBar = ...,
    statistic: _BarStatistic = ...,
    weights: _Frequencies,
    weight_kind: Literal["frequency"],
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, lower: _NumericInput, upper: _NumericInput,
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, interval: tuple[_NumericInput, _NumericInput],
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    height: _NumericInput, baseline: _BarBaselineInput = ...,
    lower: _NumericInput = ..., upper: _NumericInput = ...,
    minus: _NumericInput = ..., plus: _NumericInput = ...,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    start: _NumericInput, end: _NumericInput,
    lower: _NumericInput = ..., upper: _NumericInput = ...,
    minus: _NumericInput = ..., plus: _NumericInput = ...,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, categories: _PositionColumn,
    series_keys: _PositionColumn, heights: _BarMatrixInput, baseline: _BarBaselineInput = ...,
    lower: _BarMatrixInput = ..., upper: _BarMatrixInput = ...,
    minus: _BarMatrixInput = ..., plus: _BarMatrixInput = ...,
    native_scale: bool = False,
) -> Bar: ...


@overload
def bar(
    data: _DataSource | None = None, *, categories: _PositionColumn,
    series_keys: _PositionColumn, estimates: _BarMatrixInput, baseline: _BarBaselineInput = ...,
    lower: _BarMatrixInput = ..., upper: _BarMatrixInput = ...,
    minus: _BarMatrixInput = ..., plus: _BarMatrixInput = ...,
    native_scale: bool = False,
) -> Bar: ...


def bar(
    data: _DataSource | None = None, *,
    category: _PositionColumn | None = None,
    categories: _PositionColumn | None = None,
    count: bool = False,
    samples: _NumericInput = _NO_BAR_VALUE,
    estimate: _NumericInput = _NO_BAR_VALUE,
    height: _NumericInput = _NO_BAR_VALUE,
    start: _NumericInput = _NO_BAR_VALUE,
    end: _NumericInput = _NO_BAR_VALUE,
    lower: _NumericInput | _BarMatrixInput = _NO_BAR_VALUE,
    upper: _NumericInput | _BarMatrixInput = _NO_BAR_VALUE,
    minus: _NumericInput | _BarMatrixInput = _NO_BAR_VALUE,
    plus: _NumericInput | _BarMatrixInput = _NO_BAR_VALUE,
    interval: tuple[_NumericInput, _NumericInput] = cast("tuple[_NumericInput, _NumericInput]", _UNSET),
    error_bar: _ErrorBar = cast(_ErrorBar, _UNSET),
    statistic: _BarStatistic = cast(_BarStatistic, _UNSET),
    weights: _SampleWeights | None = None,
    weight_kind: Literal["case", "frequency"] = "case",
    series: _CategoryInput | None = None,
    series_keys: _PositionColumn = _NO_SERIES_KEYS,
    heights: _BarMatrixInput = _NO_BAR_MATRIX,
    estimates: _BarMatrixInput = _NO_BAR_MATRIX,
    baseline: _BarBaselineInput | None = _NO_BAR_BASELINE,
    native_scale: bool = False,
) -> Bar:
    return cast(Bar, _construct_bar(
        Bar, False, data,
        category=category, categories=categories, count=count, samples=samples, estimate=estimate,
        height=height, start=start, end=end, lower=lower, upper=upper, minus=minus,
        plus=plus, interval=interval,
        error_bar=error_bar, statistic=statistic, weights=weights, weight_kind=weight_kind,
        series=series, series_keys=series_keys, heights=heights, estimates=estimates,
        baseline=baseline, native_scale=native_scale,
    ))


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    count: Literal[True],
    weights: _NumericColumnInput | None = None,
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    samples: _NumericInput, error_bar: _ErrorBar = ...,
    statistic: _BarStatistic = ...,
    weights: _NumericColumnInput | None = None,
    weight_kind: Literal["case"] = "case",
    baseline: _BarBaselineInput = ...,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    samples: _NumericInput, error_bar: _ErrorBar = ...,
    statistic: _BarStatistic = ...,
    weights: _Frequencies,
    weight_kind: Literal["frequency"],
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, lower: _NumericInput, upper: _NumericInput,
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    estimate: _NumericInput, interval: tuple[_NumericInput, _NumericInput],
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput = ...,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    height: _NumericInput, baseline: _BarBaselineInput = ...,
    lower: _NumericInput = ..., upper: _NumericInput = ...,
    minus: _NumericInput = ..., plus: _NumericInput = ...,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
) -> HorizontalBar: ...


@overload
def horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    start: _NumericInput, end: _NumericInput,
    lower: _NumericInput = ..., upper: _NumericInput = ...,
    minus: _NumericInput = ..., plus: _NumericInput = ...,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
) -> HorizontalBar: ...


def horizontal_bar(
    data: _DataSource | None = None, *,
    category: _PositionColumn | None = None,
    categories: _PositionColumn | None = None,
    count: bool = False,
    samples: _NumericInput = _NO_BAR_VALUE,
    estimate: _NumericInput = _NO_BAR_VALUE,
    height: _NumericInput = _NO_BAR_VALUE,
    start: _NumericInput = _NO_BAR_VALUE,
    end: _NumericInput = _NO_BAR_VALUE,
    lower: _NumericInput = _NO_BAR_VALUE,
    upper: _NumericInput = _NO_BAR_VALUE,
    minus: _NumericInput = _NO_BAR_VALUE,
    plus: _NumericInput = _NO_BAR_VALUE,
    interval: tuple[_NumericInput, _NumericInput] = cast("tuple[_NumericInput, _NumericInput]", _UNSET),
    error_bar: _ErrorBar = cast(_ErrorBar, _UNSET),
    statistic: _BarStatistic = cast(_BarStatistic, _UNSET),
    weights: _SampleWeights | None = None,
    weight_kind: Literal["case", "frequency"] = "case",
    series: _CategoryInput | None = None,
    baseline: _BarBaselineInput | None = _NO_BAR_BASELINE,
    native_scale: bool = False,
) -> HorizontalBar:
    return cast(HorizontalBar, _construct_bar(
        HorizontalBar, True, data,
        category=category, categories=categories, count=count, samples=samples, estimate=estimate,
        height=height, start=start, end=end, lower=lower, upper=upper, minus=minus,
        plus=plus, interval=interval,
        error_bar=error_bar, statistic=statistic, weights=weights, weight_kind=weight_kind,
        series=series, series_keys=_NO_SERIES_KEYS,
        heights=_NO_BAR_MATRIX,
        estimates=_NO_BAR_MATRIX, baseline=baseline,
        native_scale=native_scale,
    ))

def stacked_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput, series: _CategoryInput,
    native_scale: bool = False,
) -> StackedBar:
    return StackedBar._from_owner(_native._PlotOwner.stacked_bar(
        data, category=category, value=value, series=series,
    )).native_scale(native_scale)


def stacked_horizontal_bar(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput, series: _CategoryInput,
    native_scale: bool = False,
) -> StackedHorizontalBar:
    return StackedHorizontalBar._from_owner(_native._PlotOwner.stacked_horizontal_bar(
        data, category=category, value=value, series=series,
    )).native_scale(native_scale)


@overload
def boxplot(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput | _NumericRectangle,
    series: _CategoryInput | None = None, by_column_name: Literal[False] = False,
    numeric_only: Literal[False] = False,
    native_scale: bool = False,
    quartile_method: Literal["linear", "plotly_linear", "inclusive", "exclusive"] = "linear",
    whiskers: Literal["iqr", "theoretical_fences", "percentiles"]
    | tuple[Literal["iqr", "theoretical_fences"], float]
    | tuple[Literal["percentiles"], float, float] = "iqr",
    auto_range: bool = False,
    notch: Literal["none", "asymptotic", "bootstrap"] | None = None,
    notch_resamples: int = 1000,
    notch_seed: int | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot: ...


@overload
def boxplot(
    *, summary: BoxSummary,
    native_scale: bool = False,
    notch: Literal["none", "supplied"] | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot: ...


@overload
def boxplot(
    data: _DataSource | None = None, *, category: _PositionColumn,
    q1: _NumericInput, median: _NumericInput, q3: _NumericInput,
    low: _NumericInput, high: _NumericInput,
    series: _CategoryInput | None = None,
    mean: _NumericInput | None = None,
    notch_lower: _NumericInput | None = None,
    notch_upper: _NumericInput | None = None,
    lower_fence: _NumericInput | None = None,
    upper_fence: _NumericInput | None = None,
    native_scale: bool = False,
    notch: Literal["none", "supplied"] | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot: ...


@overload
def boxplot(
    data: _DataSource | None = None, *, value: _NumericRectangle,
    by_column_name: Literal[True], series: _CategoryInput | None = None,
    numeric_only: Literal[False] = False,
    native_scale: bool = False,
    quartile_method: Literal["linear", "plotly_linear", "inclusive", "exclusive"] = "linear",
    whiskers: Literal["iqr", "theoretical_fences", "percentiles"]
    | tuple[Literal["iqr", "theoretical_fences"], float]
    | tuple[Literal["percentiles"], float, float] = "iqr",
    auto_range: bool = False,
    notch: Literal["none", "asymptotic", "bootstrap"] | None = None,
    notch_resamples: int = 1000,
    notch_seed: int | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot: ...


@overload
def boxplot(
    data: _DataSource, *, by_column_name: Literal[True], numeric_only: Literal[True],
    series: _CategoryInput | None = None,
    native_scale: bool = False,
    quartile_method: Literal["linear", "plotly_linear", "inclusive", "exclusive"] = "linear",
    whiskers: Literal["iqr", "theoretical_fences", "percentiles"]
    | tuple[Literal["iqr", "theoretical_fences"], float]
    | tuple[Literal["percentiles"], float, float] = "iqr",
    auto_range: bool = False,
    notch: Literal["none", "asymptotic", "bootstrap"] | None = None,
    notch_resamples: int = 1000,
    notch_seed: int | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot: ...


@overload
def boxplot(
    *, sample_sets: _SampleSets,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
    quartile_method: Literal["linear", "plotly_linear", "inclusive", "exclusive"] = "linear",
    whiskers: Literal["iqr", "theoretical_fences", "percentiles"]
    | tuple[Literal["iqr", "theoretical_fences"], float]
    | tuple[Literal["percentiles"], float, float] = "iqr",
    auto_range: bool = False,
    notch: Literal["none", "asymptotic", "bootstrap"] | None = None,
    notch_resamples: int = 1000,
    notch_seed: int | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot: ...


def boxplot(
    data: _DataSource | None = None, *,
    sample_sets: _SampleSets | None = None,
    category: _PositionColumn = cast("_PositionColumn", _UNSET),
    value: _NumericInput | _NumericRectangle = cast("_NumericInput | _NumericRectangle", _UNSET),
    series: _CategoryInput | None = None, by_column_name: bool = False,
    numeric_only: bool = False,
    summary: BoxSummary | None = None,
    q1: object = _UNSET,
    median: object = _UNSET,
    q3: object = _UNSET,
    low: object = _UNSET,
    high: object = _UNSET,
    mean: _NumericInput | None = None,
    notch_lower: _NumericInput | None = None,
    notch_upper: _NumericInput | None = None,
    lower_fence: _NumericInput | None = None,
    upper_fence: _NumericInput | None = None,
    native_scale: bool = False,
    quartile_method: Literal["linear", "plotly_linear", "inclusive", "exclusive"] = "linear",
    whiskers: Literal["iqr", "theoretical_fences", "percentiles"]
    | tuple[Literal["iqr", "theoretical_fences"], float]
    | tuple[Literal["percentiles"], float, float] = "iqr",
    auto_range: bool = False,
    notch: Literal["none", "asymptotic", "bootstrap", "supplied"] | None = None,
    notch_resamples: int = 1000,
    notch_seed: int | None = None,
    show_means: bool = False,
    mean_style: Literal["point", "line"] = "point",
    show_fliers: bool = True,
    fliers: Literal["all", "classified", "none"] | None = None,
) -> Boxplot:
    has_summary_cols = any(col is not _UNSET for col in (q1, median, q3, low, high))
    has_summary_aux = any(
        col is not None for col in (mean, notch_lower, notch_upper, lower_fence, upper_fence)
    )
    if not show_fliers and fliers is not None and fliers != "none":
        raise ValueError(
            f"boxplot: show_fliers=False conflicts with fliers={fliers!r}; "
            "pass fliers='none' or omit show_fliers=False"
        )
    if sample_sets is not None and (
        data is not None or category is not _UNSET or value is not _UNSET
        or by_column_name or numeric_only or summary is not None or has_summary_cols
    ):
        raise TypeError("sample_sets supplies both categories and observations")
    if summary is not None:
        if (
            data is not None
            or category is not _UNSET
            or value is not _UNSET
            or series is not None
            or by_column_name
            or numeric_only
            or has_summary_cols
            or has_summary_aux
        ):
            raise ValueError(
                "boxplot(summary=...) does not accept data, category, value, series, "
                "by_column_name, numeric_only, or flat summary column arguments"
            )
        if quartile_method != "linear" or whiskers != "iqr" or auto_range:
            raise ValueError(
                "boxplot(summary=...) does not accept sample quartile_method, whiskers, or auto_range"
            )
        if notch in ("asymptotic", "bootstrap") or notch_seed is not None or notch_resamples != 1000:
            raise ValueError(
                "boxplot(summary=...) does not estimate asymptotic or bootstrap notches; "
                "attach BoxSummary.notches and use notch='supplied' or notch='none'"
            )
        plot = Boxplot._from_owner(_native._PlotOwner.boxplot_summary(summary))
    elif has_summary_cols:
        if value is not _UNSET or by_column_name or numeric_only:
            raise ValueError(
                "boxplot summary columns do not accept value, by_column_name, or numeric_only"
            )
        if quartile_method != "linear" or whiskers != "iqr" or auto_range:
            raise ValueError(
                "boxplot summary columns do not accept sample quartile_method, whiskers, or auto_range"
            )
        if notch in ("asymptotic", "bootstrap") or notch_seed is not None or notch_resamples != 1000:
            raise ValueError(
                "boxplot summary columns do not estimate asymptotic or bootstrap notches; "
                "supply notch_lower/notch_upper and use notch='supplied' or notch='none'"
            )
        if any(col is _UNSET for col in (category, q1, median, q3, low, high)):
            raise ValueError(
                "boxplot summary columns require category, q1, median, q3, low, and high"
            )
        plot = Boxplot._from_owner(_native._PlotOwner.boxplot_summary_data(
            data, category=category, q1=q1, median=median, q3=q3, low=low, high=high,
            series=series, mean=mean, notch_lower=notch_lower, notch_upper=notch_upper,
            lower_fence=lower_fence, upper_fence=upper_fence,
        ))
    else:
        if has_summary_aux:
            raise ValueError(
                "boxplot sample mode does not accept summary-only column arguments "
                "(mean, notch_lower, notch_upper, lower_fence, upper_fence)"
            )
        if sample_sets is not None:
            plot = Boxplot._from_owner(_native._PlotOwner.boxplot_sample_sets(sample_sets))
            if series is not None:
                plot.series(series)
        else:
            plot = Boxplot._from_owner(_native._PlotOwner.boxplot(
                data, category=category, value=value, series=series,
                by_column_name=by_column_name, numeric_only=numeric_only, unset=_UNSET,
            ))
        if quartile_method != "linear":
            plot.quartile_method(quartile_method)
        if whiskers != "iqr":
            plot.whiskers(whiskers)
        if auto_range:
            plot.auto_range(True)
    plot.native_scale(native_scale)
    if notch is not None:
        plot.notch(notch, resamples=notch_resamples, seed=notch_seed)
    if show_means:
        plot.show_means(True)
    if mean_style != "point":
        plot.mean_style(mean_style)
    if fliers is not None:
        plot.fliers(fliers)
    elif not show_fliers:
        plot.show_fliers(False)
    return plot


@overload
def boxenplot(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput | _NumericRectangle,
    series: _CategoryInput | None = None, by_column_name: Literal[False] = False,
    numeric_only: Literal[False] = False,
    native_scale: bool = False,
    k_depth: Literal["tukey", "full", "proportion", "trustworthy"] | int = "tukey",
    outlier_prop: float | None = None,
    trust_alpha: float | None = None,
    width_method: Literal["exponential", "linear", "area"] = "exponential",
    show_fliers: bool = True,
) -> Boxenplot: ...


@overload
def boxenplot(
    *, summary: LetterValues,
    native_scale: bool = False,
    width_method: Literal["exponential", "linear", "area"] = "exponential",
    show_fliers: bool = True,
) -> Boxenplot: ...


@overload
def boxenplot(
    data: _DataSource | None = None, *, category: _PositionColumn,
    level: Sequence[LetterLevel | tuple[float, float]] | str,
    lower: _NumericInput, upper: _NumericInput, median: _NumericInput,
    native_scale: bool = False,
    width_method: Literal["exponential", "linear", "area"] = "exponential",
    show_fliers: bool = True,
) -> Boxenplot: ...


@overload
def boxenplot(
    data: _DataSource | None = None, *, value: _NumericRectangle,
    by_column_name: Literal[True], series: _CategoryInput | None = None,
    numeric_only: Literal[False] = False,
    native_scale: bool = False,
    k_depth: Literal["tukey", "full", "proportion", "trustworthy"] | int = "tukey",
    outlier_prop: float | None = None,
    trust_alpha: float | None = None,
    width_method: Literal["exponential", "linear", "area"] = "exponential",
    show_fliers: bool = True,
) -> Boxenplot: ...


@overload
def boxenplot(
    data: _DataSource, *, by_column_name: Literal[True], numeric_only: Literal[True],
    series: _CategoryInput | None = None,
    native_scale: bool = False,
    k_depth: Literal["tukey", "full", "proportion", "trustworthy"] | int = "tukey",
    outlier_prop: float | None = None,
    trust_alpha: float | None = None,
    width_method: Literal["exponential", "linear", "area"] = "exponential",
    show_fliers: bool = True,
) -> Boxenplot: ...


def boxenplot(
    data: _DataSource | None = None, *,
    category: object = _UNSET,
    value: object = _UNSET,
    series: _CategoryInput | None = None, by_column_name: bool = False,
    numeric_only: bool = False,
    summary: LetterValues | None = None,
    level: object = _UNSET,
    lower: object = _UNSET,
    upper: object = _UNSET,
    median: object = _UNSET,
    native_scale: bool = False,
    k_depth: object = _UNSET,
    outlier_prop: float | None = None,
    trust_alpha: float | None = None,
    width_method: Literal["exponential", "linear", "area"] = "exponential",
    show_fliers: bool = True,
) -> Boxenplot:
    has_summary_cols = any(col is not _UNSET for col in (level, lower, upper, median))
    has_sample_depth = k_depth is not _UNSET or outlier_prop is not None or trust_alpha is not None
    if (summary is not None or has_summary_cols) and (series is not None or by_column_name or numeric_only):
        raise ValueError("boxenplot summaries do not accept series, by_column_name, or numeric_only; supply series in LetterValues")
    if summary is not None:
        if data is not None or category is not _UNSET or value is not _UNSET or has_summary_cols:
            raise ValueError("boxenplot(summary=...) does not accept raw sample or flat summary column arguments")
        if has_sample_depth:
            raise ValueError("boxenplot(summary=...) does not accept sample k_depth, outlier_prop, or trust_alpha")
        plot = Boxenplot._from_owner(_native._PlotOwner.boxenplot_summary(summary))
    elif has_summary_cols:
        if value is not _UNSET:
            raise ValueError("boxenplot summary columns do not accept value")
        if has_sample_depth:
            raise ValueError("boxenplot summary columns do not accept sample k_depth, outlier_prop, or trust_alpha")
        if any(col is _UNSET for col in (category, level, lower, upper, median)):
            raise ValueError("boxenplot summary columns require category, level, lower, upper, and median")
        plot = Boxenplot._from_owner(_native._PlotOwner.boxenplot_summary_data(
            data, category=category, level=level, lower=lower, upper=upper, median=median,
        ))
    else:
        plot = Boxenplot._from_owner(_native._PlotOwner.boxenplot(
            data, category=category, value=value, series=series,
            by_column_name=by_column_name, numeric_only=numeric_only, unset=_UNSET,
        ))
        if has_sample_depth:
            depth = "tukey" if k_depth is _UNSET else cast('Literal["tukey", "full", "proportion", "trustworthy"] | int', k_depth)
            plot.k_depth(depth, outlier_prop=outlier_prop, trust_alpha=trust_alpha)
    plot.native_scale(native_scale)
    if width_method != "exponential":
        plot.width_method(width_method)
    if not show_fliers:
        plot.show_fliers(False)
    return plot


@overload
def violin(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput | _NumericRectangle,
    series: _CategoryInput | None = None, by_column_name: Literal[False] = False,
    numeric_only: Literal[False] = False,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin: ...


@overload
def violin(
    *, curves: DensityProfiles,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin: ...


@overload
def violin(
    data: _DataSource | None = None, *, category: _PositionColumn,
    coordinate: _NumericInput, density: _NumericInput,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin: ...


@overload
def violin(
    data: _DataSource | None = None, *, value: _NumericRectangle,
    by_column_name: Literal[True], series: _CategoryInput | None = None,
    numeric_only: Literal[False] = False,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin: ...


@overload
def violin(
    data: _DataSource, *, by_column_name: Literal[True], numeric_only: Literal[True],
    series: _CategoryInput | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin: ...


@overload
def violin(
    *, sample_sets: _SampleSets,
    series: _CategoryInput | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin: ...


def violin(
    data: _DataSource | None = None, *,
    sample_sets: _SampleSets | None = None,
    category: _PositionColumn = cast("_PositionColumn", _UNSET),
    value: _NumericInput | _NumericRectangle = cast("_NumericInput | _NumericRectangle", _UNSET),
    series: _CategoryInput | None = None, by_column_name: bool = False,
    numeric_only: bool = False,
    curves: DensityProfiles | None = None,
    coordinate: _NumericInput = _NO_BAR_VALUE,
    density: _NumericInput = _NO_BAR_VALUE,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    side: Literal["both", "left", "right", "split"] = "both",
    inner: Literal["auto", "box", "quartiles", "points", "stick", "none"] = "auto",
    normalization: Literal["width", "area", "count"] = "width",
    orientation: Literal["vertical", "horizontal"] = "vertical",
    gap: float = 0.0,
) -> Violin:
    if sample_sets is not None:
        if (data is not None or category is not _UNSET or value is not _UNSET
                or by_column_name or numeric_only or curves is not None
                or coordinate is not _UNSET or density is not _UNSET):
            raise TypeError("sample_sets supplies both categories and observations")
        plot = Violin._from_owner(_native._PlotOwner.violin_sample_sets(sample_sets))
        if series is not None:
            plot.series(series)
        plot.kernel(kernel).bandwidth(bandwidth).adjust(adjust)
    elif curves is not None:
        plot = Violin._from_owner(_native._PlotOwner.violin_curves(curves))
    elif coordinate is not _UNSET or density is not _UNSET:
        if coordinate is _UNSET or density is _UNSET or category is _UNSET:
            raise ValueError("violin curve input requires category, coordinate, and density")
        plot = Violin._from_owner(_native._PlotOwner.violin_curves_data(
            data, category=category, coordinate=coordinate, density=density, series=series,
        ))
    else:
        plot = Violin._from_owner(_native._PlotOwner.violin(
            data, category=category, value=value, series=series,
            by_column_name=by_column_name, numeric_only=numeric_only, unset=_UNSET,
        )).kernel(kernel).bandwidth(bandwidth).adjust(adjust)
    plot.native_scale(native_scale)
    if side != "both":
        plot.side(side)
    if inner != "auto":
        plot.inner(inner)
    if normalization != "width":
        plot.normalization(normalization)
    if orientation != "vertical":
        plot.orientation(orientation)
    if gap != 0.0:
        plot.gap(gap)
    return plot


@overload
def ridgeline(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput,
    series: _CategoryInput | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    overlap: float = 0.5,
    normalization: Literal["width", "area", "count"] = "area",
) -> Ridgeline: ...


@overload
def ridgeline(
    *, curves: DensityProfiles,
    native_scale: bool = False,
    overlap: float = 0.5,
    normalization: Literal["width", "area", "count"] = "area",
) -> Ridgeline: ...


@overload
def ridgeline(
    data: _DataSource | None = None, *, category: _PositionColumn,
    coordinate: _NumericInput, density: _NumericInput,
    series: _CategoryInput | None = None,
    native_scale: bool = False,
    overlap: float = 0.5,
    normalization: Literal["width", "area", "count"] = "area",
) -> Ridgeline: ...


def ridgeline(
    data: _DataSource | None = None, *,
    category: _PositionColumn = _NO_BAR_VALUE,
    value: _NumericInput = _NO_BAR_VALUE,
    series: _CategoryInput | None = None,
    curves: DensityProfiles | None = None,
    coordinate: _NumericInput = _NO_BAR_VALUE,
    density: _NumericInput = _NO_BAR_VALUE,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
    overlap: float = 0.5,
    normalization: Literal["width", "area", "count"] = "area",
) -> Ridgeline:
    if curves is not None:
        if (data is not None or category is not _UNSET or value is not _UNSET
                or series is not None or coordinate is not _UNSET or density is not _UNSET):
            raise TypeError("curves supplies complete DensityProfiles and cannot be combined with column inputs")
        if kernel != "gaussian" or bandwidth != "scott" or adjust != 1.0:
            raise ValueError("ridgeline curves: supplied density profiles do not accept kernel, bandwidth, or adjust")
        plot = Ridgeline._from_owner(_native._PlotOwner.ridgeline_curves(curves))
    elif coordinate is not _UNSET or density is not _UNSET:
        if value is not _UNSET:
            raise TypeError("ridgeline curve input (coordinate/density) cannot be combined with value")
        if coordinate is _UNSET or density is _UNSET or category is _UNSET:
            raise ValueError("ridgeline curve input requires category, coordinate, and density")
        if kernel != "gaussian" or bandwidth != "scott" or adjust != 1.0:
            raise ValueError("ridgeline curves: supplied density profiles do not accept kernel, bandwidth, or adjust")
        plot = Ridgeline._from_owner(_native._PlotOwner.ridgeline_curves_data(
            data, category=category, coordinate=coordinate, density=density, series=series,
        ))
    else:
        if category is _UNSET or value is _UNSET:
            raise TypeError("ridgeline requires category and value, curves, or category/coordinate/density")
        plot = Ridgeline._from_owner(_native._PlotOwner.ridgeline(
            data, category=category, value=value, series=series,
        )).kernel(kernel).bandwidth(bandwidth).adjust(adjust)
    if native_scale:
        plot.native_scale(True)
    if overlap != 0.5:
        plot.overlap(overlap)
    if normalization != "area":
        plot.normalization(normalization)
    return plot


@overload
def raincloud(
    *, geometry: RaincloudGeometry,
    category_label: TextInput = ..., value_label: TextInput = ...,
    hue_label: TextInput = ...,
    native_scale: bool = False,
) -> Raincloud: ...


@overload
def raincloud(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput | _NumericRectangle,
    series: _CategoryInput | None = None, by_column_name: Literal[False] = False,
    numeric_only: Literal[False] = False,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
) -> Raincloud: ...


@overload
def raincloud(
    data: _DataSource | None = None, *, value: _NumericRectangle,
    by_column_name: Literal[True], series: _CategoryInput | None = None,
    numeric_only: Literal[False] = False,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
) -> Raincloud: ...


@overload
def raincloud(
    data: _DataSource, *, by_column_name: Literal[True], numeric_only: Literal[True],
    series: _CategoryInput | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
) -> Raincloud: ...


@overload
def raincloud(
    data: _DataSource | None = None, *, category: _PositionColumn,
    q1: _NumericInput, median: _NumericInput, q3: _NumericInput,
    density_category: _PositionColumn, density_y: _NumericInput,
    normalized_width: _NumericInput, point_category: _PositionColumn,
    point_y: _NumericInput, normalized_strip: _NumericInput,
    density_data: _DataSource | None = None, point_data: _DataSource | None = None,
    hue: None = None, density_hue: None = None, point_hue: None = None,
    category_label: TextInput = ..., value_label: TextInput = ...,
    hue_label: TextInput = ...,
    native_scale: bool = False,
) -> Raincloud: ...


@overload
def raincloud(
    data: _DataSource | None = None, *, category: _PositionColumn,
    q1: _NumericInput, median: _NumericInput, q3: _NumericInput,
    density_category: _PositionColumn, density_y: _NumericInput,
    normalized_width: _NumericInput, point_category: _PositionColumn,
    point_y: _NumericInput, normalized_strip: _NumericInput,
    hue: _CategoryInput, density_hue: _CategoryInput, point_hue: _CategoryInput,
    density_data: _DataSource | None = None, point_data: _DataSource | None = None,
    category_label: TextInput = ..., value_label: TextInput = ...,
    hue_label: TextInput = ...,
    native_scale: bool = False,
) -> Raincloud: ...


def raincloud(
    data: _DataSource | None = None, *,
    geometry: RaincloudGeometry | None = None,
    category: _PositionColumn = cast("_PositionColumn", _UNSET),
    value: _NumericInput | _NumericRectangle = cast("_NumericInput | _NumericRectangle", _UNSET),
    series: _CategoryInput | None = None, by_column_name: bool = False,
    numeric_only: bool = False,
    q1: _NumericInput = cast("_NumericInput", _UNSET),
    median: _NumericInput = cast("_NumericInput", _UNSET),
    q3: _NumericInput = cast("_NumericInput", _UNSET),
    density_category: _PositionColumn = cast("_PositionColumn", _UNSET),
    density_y: _NumericInput = cast("_NumericInput", _UNSET),
    normalized_width: _NumericInput = cast("_NumericInput", _UNSET),
    point_category: _PositionColumn = cast("_PositionColumn", _UNSET),
    point_y: _NumericInput = cast("_NumericInput", _UNSET),
    normalized_strip: _NumericInput = cast("_NumericInput", _UNSET),
    hue: _CategoryInput | None = None, density_hue: _CategoryInput | None = None,
    point_hue: _CategoryInput | None = None,
    density_data: _DataSource | None = None, point_data: _DataSource | None = None,
    category_label: TextInput = cast(TextInput, _UNSET),
    value_label: TextInput = cast(TextInput, _UNSET),
    hue_label: TextInput = cast(TextInput, _UNSET),
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
    native_scale: bool = False,
) -> Raincloud:
    return Raincloud._from_owner(_native._PlotOwner.raincloud(
        data, geometry=geometry, category=category, value=value, series=series,
        by_column_name=by_column_name, numeric_only=numeric_only, q1=q1,
        median=median, q3=q3, density_category=density_category,
        density_y=density_y, normalized_width=normalized_width,
        point_category=point_category, point_y=point_y, normalized_strip=normalized_strip,
        hue=hue, density_hue=density_hue, point_hue=point_hue,
        density_data=density_data, point_data=point_data,
        category_label=category_label, value_label=value_label, hue_label=hue_label,
        unset=_UNSET,
    )).kernel(kernel).bandwidth(bandwidth).adjust(adjust).native_scale(native_scale)


def data_ellipse(
    data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
    weights: _NumericInput | None = None, group: _DiscreteKeyInput | None = None,
    method: Literal["t", "norm", "euclid"], level: float | None = None,
    radius: float | None = None, radius_unit: str | None = None,
    center: Sequence[float] | None = None, nu: float | None = None,
    tolerance: float | None = None, max_iterations: int | None = None,
) -> DataEllipse:
    """Fit paired t or normal contours, or use a Euclidean radius in data units."""
    return DataEllipse._from_owner(
        _native._PlotOwner.data_ellipse(
            data, x=x, y=y, weights=weights, group=group, method=method, level=level,
            radius=radius, radius_unit=radius_unit, center=center, nu=nu,
            tolerance=tolerance, max_iterations=max_iterations,
        )
    )


def covariance_ellipse(
    data: _DataSource | None = None, *, x: _NumericInput | None = None,
    y: _NumericInput | None = None, n_std: float = 2.0,
    center: Sequence[float] | None = None,
    covariance: Sequence[Sequence[float]] | None = None,
    group: _DiscreteKeyInput | None = None, weights: _NumericInput | None = None,
) -> CovarianceEllipse:
    """Draw paired scatter or a supplied covariance matrix at a standard deviation multiple."""
    if center is not None or covariance is not None:
        if center is None or covariance is None or any(
            v is not None for v in (data, x, y, weights, group)
        ):
            raise ValueError("center and covariance are exclusive with sample inputs")
        return CovarianceEllipse._from_owner(
            _native._PlotOwner.supplied_ellipse(center, covariance, n_std)
        )
    if x is None or y is None:
        raise ValueError("paired x and y are required")
    return CovarianceEllipse._from_owner(
        _native._PlotOwner.covariance_ellipse(
            data, x=x, y=y, n_std=n_std, weights=weights, group=group,
        )
    )


def regression(
    data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
) -> Regression:
    return Regression._from_owner(_native._PlotOwner.regression(data, x=x, y=y))


def marginal(
    data: _DataSource | None = None, *, x: _NumericInput, y: _NumericInput,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    joint: _Draw | None = None, top: _Draw | None = None,
    right: _Draw | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
) -> Marginal:
    plot = Marginal._from_owner(_native._PlotOwner.marginal(
        data, x=x, y=y, hue=hue, group=group,
    ))
    requests = tuple(
        (name, _draw_request(draw))
        for name, draw in (("joint", joint), ("top", top), ("right", right))
        if draw is not None
    )
    if requests:
        plot._owner.marginal_draws(requests)
    return plot.kernel(kernel).bandwidth(bandwidth).adjust(adjust)


@overload
def matrix(
    data: _DataSource | None = None, *, variables: _NumericRectangle,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    numeric_only: Literal[False] = False, corner: bool = False,
    diagonal: _MatrixDiagonal | None = None, lower: _MatrixMark | None = None,
    upper: _MatrixMark | None = None, off_diagonal: _MatrixMark | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
) -> Matrix: ...


@overload
def matrix(
    data: _DataSource, *, numeric_only: Literal[True], corner: bool = False,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    diagonal: _MatrixDiagonal | None = None, lower: _MatrixMark | None = None,
    upper: _MatrixMark | None = None, off_diagonal: _MatrixMark | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
) -> Matrix: ...


@overload
def matrix(
    data: _DataSource, *, x_vars: ColumnsSelector, y_vars: ColumnsSelector,
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    corner: bool = False,
    diagonal: _MatrixDiagonal | None = None, lower: _MatrixMark | None = None,
    upper: _MatrixMark | None = None, off_diagonal: _MatrixMark | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
) -> Matrix: ...


def matrix(
    data: _DataSource | None = None, *,
    variables: _NumericRectangle = cast("_NumericRectangle", _UNSET),
    hue: _DiscreteKeyInput | None = None, group: _DiscreteKeyInput | None = None,
    numeric_only: bool = False, corner: bool = False,
    x_vars: ColumnsSelector = cast("ColumnsSelector", _UNSET),
    y_vars: ColumnsSelector = cast("ColumnsSelector", _UNSET),
    diagonal: _MatrixDiagonal | None = None, lower: _MatrixMark | None = None,
    upper: _MatrixMark | None = None, off_diagonal: _MatrixMark | None = None,
    kernel: _KernelInput = "gaussian", bandwidth: _BandwidthInput = "scott",
    adjust: float = 1.0,
) -> Matrix:
    """Use one set of variables for a square grid or x_vars and y_vars for a rectangle."""
    plot = Matrix._from_owner(_native._PlotOwner.matrix(
        data, variables=variables, hue=hue, group=group,
        numeric_only=numeric_only, x_vars=x_vars, y_vars=y_vars, corner=corner, unset=_UNSET,
    ))
    requests = tuple(
        (name, _matrix_request(draw))
        for name, draw in (("diagonal", diagonal), ("lower", lower),
                           ("upper", upper), ("off_diagonal", off_diagonal))
        if draw is not None
    )
    if requests:
        plot._owner.matrix_draws(requests)
    return plot.kernel(kernel).bandwidth(bandwidth).adjust(adjust)


def beeswarm(
    data: _DataSource | None = None, *, category: _PositionColumn,
    value: _NumericInput, color: _NumericInput | Color | None = None,
    native_scale: bool = False,
) -> Beeswarm:
    return Beeswarm._from_owner(_native._PlotOwner.beeswarm(
        data, category=category, value=value, color=color,
    )).native_scale(native_scale)


_Delta: TypeAlias = Literal["absolute", "relative"]
_Reduction: TypeAlias = Literal["last_valid", "mean", "median", "sum"] | float
_IndicatorType: TypeAlias = Literal["numeric", "integer"]


@overload
def indicator(
    *, delta_value: float | Quantity, delta_kind: _Delta, unit: Unit | str | None = None,
    target_unit: UnitTarget | Unit | str | None = None, delta_format: _NumericFormatInput | None = None,
) -> Indicator: ...


@overload
def indicator(
    *, value: float | Quantity, delta: _Delta | None = None,
    unit: Unit | str | None = None, target_unit: UnitTarget | Unit | str | None = None,
    number_format: _NumericFormatInput | None = None, delta_format: _NumericFormatInput | None = None,
) -> Indicator: ...


@overload
def indicator(
    data: _DataSource | None = None, *, value: float | Quantity, delta: _Delta,
    reference: float | Quantity | _NumericColumnInput | _native.IntegerValues,
    reference_reduction: _Reduction | None = None, reference_type: _IndicatorType | None = None,
    unit: Unit | str | None = None, reference_unit: Unit | str | None = None,
    target_unit: UnitTarget | Unit | str | None = None, number_format: _NumericFormatInput | None = None,
    delta_format: _NumericFormatInput | None = None,
) -> Indicator: ...


@overload
def indicator(
    data: _DataSource | None = None, *, value: _NumericColumnInput | _native.IntegerValues,
    reduction: _Reduction, value_type: _IndicatorType | None = None,
    reference: float | Quantity | _NumericColumnInput | _native.IntegerValues | None = None,
    reference_reduction: _Reduction | None = None, reference_type: _IndicatorType | None = None,
    delta: _Delta | None = None, unit: Unit | str | None = None, reference_unit: Unit | str | None = None,
    target_unit: UnitTarget | Unit | str | None = None, number_format: _NumericFormatInput | None = None,
    delta_format: _NumericFormatInput | None = None,
) -> Indicator: ...


def indicator(
    data: _DataSource | None = None, *, value: object = None, reference: object = None,
    delta: _Delta | None = None, delta_value: float | Quantity | None = None, delta_kind: _Delta | None = None,
    reduction: _Reduction | None = None, reference_reduction: _Reduction | None = None,
    value_type: _IndicatorType | None = None, reference_type: _IndicatorType | None = None,
    unit: Unit | str | None = None, reference_unit: Unit | str | None = None,
    target_unit: UnitTarget | Unit | str | None = None, number_format: _NumericFormatInput | None = None,
    delta_format: _NumericFormatInput | None = None,
) -> Indicator:
    """Display a scalar or reduce a column explicitly. A numeric reduction is a quantile probability."""
    if delta_value is not None and number_format is not None:
        raise TypeError("number_format requires value")
    if delta is None and delta_kind is None and delta_format is not None:
        raise TypeError("delta_format requires delta or delta_kind")
    plot = Indicator._from_owner(_native._PlotOwner.indicator(
        data, value=value, reference=reference, delta=delta, delta_value=delta_value,
        delta_kind=delta_kind, reduction=reduction, reference_reduction=reference_reduction,
        value_type=value_type, reference_type=reference_type, unit=unit, reference_unit=reference_unit,
        target_unit=target_unit,
    ))
    if number_format is not None:
        plot.number_format(number_format)
    if delta_format is not None:
        plot.delta_format(delta_format)
    return plot


@overload
def waterfall(
    data: _DataSource | None = None, *, category: _CategoryInput,
    delta: _NumericInput, base: float,
) -> Waterfall: ...


@overload
def waterfall(
    data: _DataSource | None = None, *, category: _CategoryInput,
    value: _NumericInput, measure: _MeasureInput,
    series: _CategoryInput | None = None, base: float | _NumericInput = 0.0,
) -> Waterfall: ...


def waterfall(
    data: _DataSource | None = None, *, category: _CategoryInput,
    delta: _NumericInput | None = None,
    value: _NumericInput | None = None,
    measure: _MeasureInput | None = None,
    series: _CategoryInput | None = None,
    base: float | _NumericInput | None = None,
) -> Waterfall:
    return Waterfall._from_owner(_native._PlotOwner.waterfall(
        data,
        category=category,
        delta=delta,
        value=value,
        measure=measure,
        series=series,
        base=base,
    ))


def stage_funnel(
    data: _DataSource | None = None,
    *,
    stage: _DiscreteKeyInput,
    value: _NumericInput,
    series: _DiscreteKeyInput | None = None,
    encoding: _StageFunnelEncodingInput = "width",
    connectors: bool = False,
    show_values: bool = False,
    percent_labels: _StageFunnelDenominatorInput | Sequence[_StageFunnelDenominatorInput] | None = None,
) -> StageFunnel:
    """Create a standalone ordered stage funnel plot.

    Preserves supplied stage order, nonnegative quantities, and optional series
    grouping without merging distinct raw keys by display text. ``encoding`` selects
    horizontal width proportionality (``'width'``, default) or exact 2D polygon-area
    proportionality (``'area'``).
    """
    enc = str(encoding.value) if isinstance(encoding, _Enum) else encoding
    return StageFunnel._from_owner(
        _native._PlotOwner.stage_funnel(
            data,
            stage=stage,
            value=value,
            series=series,
            encoding=enc,
            connectors=connectors,
            show_values=show_values,
            percent_labels=percent_labels,
        )
    )


@overload
def table(*, rows: _TableRows) -> Table: ...
@overload
def table(
    data: _DataSource, *, columns: _TableColumns = ...,
) -> Table: ...
def table(
    data: object = _UNSET, *, columns: object = _UNSET, rows: object = _UNSET,
) -> Table:
    """Construct a native table from rows= or named columns of a table source."""
    if rows is not _UNSET:
        if data is not _UNSET or columns is not _UNSET:
            raise TypeError("table accepts either rows= or data with optional columns=")
        return Table._from_owner(_native._PlotOwner.table(rows=rows))
    if data is _UNSET:
        raise TypeError("table requires rows= or data")
    if columns is _UNSET:
        return Table._from_owner(_native._PlotOwner.table_columns(data, None))
    if columns is None:
        raise TypeError("columns cannot be None; omit columns to select all original columns")
    return Table._from_owner(_native._PlotOwner.table_columns(data, columns))


class Canvas(_Elements):
    """A mutable native composition with insertion-time Plot and Canvas captures."""
    __module__ = "lichtung_plot"

    __slots__ = ("_owner", "__weakref__")
    _owner: _native._CanvasOwner

    def __init__(self, _unavailable: NoReturn, /) -> None:
        raise TypeError("use Canvas.grid(rows, columns)")

    @staticmethod
    def _from_owner(owner: _native._CanvasOwner) -> Canvas:
        instance = object.__new__(Canvas)
        instance._owner = owner
        return instance

    @staticmethod
    def grid(rows: int, columns: int) -> Canvas:
        return Canvas._from_owner(_native._CanvasOwner.grid(rows, columns))

    @staticmethod
    def facet_zoom(
        p: Plot, *, x_limits: _native._AxisWindowInput | None = None,
        y_limits: _native._AxisWindowInput | None = None,
        side: Literal["left", "right", "top", "bottom"] = "right",
        zoom_ratio: float = 1.5, show_region: bool = True, connectors: bool = True,
    ) -> Canvas:
        """Snapshot p into context and zoom plots. Omitted axes follow the context."""
        return Canvas._from_owner(_native._CanvasOwner.facet_zoom(
            p, x_limits=x_limits, y_limits=y_limits, side=side,
            zoom_ratio=zoom_ratio, show_region=show_region, connectors=connectors,
        ))

    def get_zoom_regions(self) -> tuple[ZoomRegion, ...]:
        """Read the ordered relations declared on this Canvas."""
        return self._owner.get_zoom_regions()

    def set_zoom_region(self, region: ZoomRegion) -> Canvas:
        """Install or replace a relation between two existing plot panels."""
        self._owner.set_zoom_region(region)
        return self

    def remove_zoom_region(self, context: _native._CanvasPanel, zoom: _native._CanvasPanel) -> Canvas:
        """Remove the directed relation and retain both plots."""
        self._owner.remove_zoom_region(context, zoom)
        return self

    def get_panel(self, panel: _native._CanvasPanel) -> Plot:
        """Return an independent plot snapshot without Canvas-owned relations."""
        return self._owner.get_panel(panel)

    def axis_in(
        self, panel: _native._CanvasPanel,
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
        format: _NumericFormatInput | None | object = _UNSET,
        minor_format: _NumericFormatInput | None | object = _UNSET,
        title: TextInput | None = None,
        visible: bool | None = None,
        unit: Unit | str | None | object = _UNSET,
        target_unit: UnitTarget | Unit | str | None | object = _UNSET,
        equivalency: Equivalency | None = None,
        result_unit: Unit | str | None | object = _UNSET,
    ) -> Canvas:
        """Edit a mounted plot. Setting a window ends inheritance on this axis.

        ``format`` and ``minor_format`` accept a ``NumericFormat``, a format
        specifier ``str`` (via ``NumericFormat.from_specifier(...)``), or
        ``None`` to clear.
        """
        clear_format = format is None
        fmt_val = None if (format is _UNSET or format is None) else cast(_NumericFormatInput, format)
        clear_minor_format = minor_format is None
        mfmt_val = (
            None
            if (minor_format is _UNSET or minor_format is None)
            else cast(_NumericFormatInput, minor_format)
        )
        clear_result_unit = result_unit is None
        ru_val = None if (result_unit is _UNSET or result_unit is None) else cast(Unit | str, result_unit)
        self._owner.axis_in(
            panel, axis,
            window=window,
            scale=scale,
            reversed=reversed,
            major=major,
            ticks=ticks,
            minor=minor,
            minor_ticks=minor_ticks,
            breaks=breaks,
            format=fmt_val,
            clear_format=clear_format,
            minor_format=mfmt_val,
            clear_minor_format=clear_minor_format,
            title=title,
            visible=visible,
            unit=None if unit is _UNSET else cast(Unit | str | None, unit),
            target_unit=None if target_unit is _UNSET else cast(UnitTarget | Unit | str | None, target_unit),
            equivalency=equivalency,
            clear_units=(unit is None, target_unit is None),
            result_unit=ru_val,
            clear_result_unit=clear_result_unit,
        )
        return self

    @staticmethod
    def mosaic(rows: Sequence[Sequence[str]], *, empty: str = ".") -> Canvas:
        """Create a grid of named fillable vacant slots from rectangular name cells."""
        return Canvas._from_owner(_native._CanvasOwner.mosaic(rows, empty=empty))

    @staticmethod
    def free() -> Canvas:
        """Create a gridless canvas. Place panels with rect=, at=, box= or a Placement."""
        return Canvas._from_owner(_native._CanvasOwner.free())

    @staticmethod
    def split(
        *, x_cuts: Sequence[PositionComponent | float] = (),
        y_cuts: Sequence[PositionComponent | float] = (),
    ) -> Canvas:
        """Create a zero-based grid partitioned by explicit CSS-pixel or fraction cuts."""
        return Canvas._from_owner(
            _native._CanvasOwner.split(x_cuts=x_cuts, y_cuts=y_cuts)
        )

    def get_x_cuts(self) -> tuple[PositionComponent, ...]:
        """Read declared horizontal cuts in declaration order."""
        return self._owner.get_x_cuts()

    def get_y_cuts(self) -> tuple[PositionComponent, ...]:
        """Read declared vertical cuts in declaration order."""
        return self._owner.get_y_cuts()

    def get_recipe(self, *, scope: Literal["full", "style", "layout"] = "full",
                   cancel: CancelToken | None = None) -> _native.Recipe:
        """Extract the complete canvas, its style or a fillable layout."""
        return self._owner.get_recipe(scope=scope, cancel=cancel)

    def recipe(self, path: str | PathLike[str] | PathLike[bytes], *,
               scope: Literal["full", "style", "layout"] = "full",
               cancel: CancelToken | None = None) -> _native.Recipe:
        """Write a native declaration and return that same recipe."""
        return self._owner.recipe(path, scope=scope, cancel=cancel)

    def apply_style(self, source: _native.Recipe | str | PathLike[str] | PathLike[bytes], *,
                    cancel: CancelToken | None = None) -> Canvas:
        """Apply visual requests to the corresponding populated content owners."""
        self._owner.apply_style(source, cancel=cancel)
        return self

    def copy(self) -> Canvas:
        return Canvas._from_owner(self._owner.copy())

    def labels(self, labels: Labels) -> Canvas:
        self._owner.labels(labels)
        return self

    @overload
    def panel(self, row: Placement, /, *, name: str | None = None) -> Canvas: ...

    @overload
    def panel(
        self, row: int, column: int, plot: Plot | Canvas | Faceted | _NativePanelInput, *,
        name: str | None = None, row_span: int = 1, column_span: int = 1, overwrite: bool = False,
    ) -> Canvas: ...

    @overload
    def panel(self, row: str | PanelPath, column: Plot | Canvas | Faceted | _NativePanelInput, *, overwrite: bool = False) -> Canvas: ...

    @overload
    def panel(self, row: str | PanelPath, *, plot: Plot | Canvas | Faceted | _NativePanelInput, overwrite: bool = False) -> Canvas: ...

    @overload
    def panel(
        self, row: int, column: int, plot: _ImageInput, *,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit = "contain", position: PositionInput = "center",
        image_rendering: ImageRendering = "auto",
        name: str | None = None, row_span: int = 1, column_span: int = 1, overwrite: bool = False,
    ) -> Canvas: ...

    @overload
    def panel(
        self, row: str | PanelPath, column: _ImageInput, *,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit = "contain", position: PositionInput = "center",
        image_rendering: ImageRendering = "auto", overwrite: bool = False,
    ) -> Canvas: ...

    @overload
    def panel(
        self, row: str | PanelPath, *, plot: _ImageInput,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit = "contain", position: PositionInput = "center",
        image_rendering: ImageRendering = "auto", overwrite: bool = False,
    ) -> Canvas: ...

    @overload
    def panel(
        self, row: int, column: int, *, title: TextInput, body: TextInput,
        name: str | None = None, row_span: int = 1, column_span: int = 1, overwrite: bool = False,
    ) -> Canvas: ...

    @overload
    def panel(self, row: str | PanelPath, *, title: TextInput, body: TextInput, overwrite: bool = False) -> Canvas: ...

    @overload
    def panel(
        self, item: Plot | Canvas | Faceted | _NativePanelInput, /, *, rect: _RectInput, name: str | None = None,
    ) -> Canvas: ...

    @overload
    def panel(
        self, item: _ImageInput, /, *, rect: _RectInput, name: str | None = None,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit = "contain", position: PositionInput = "center",
        image_rendering: ImageRendering = "auto",
    ) -> Canvas: ...

    @overload
    def panel(
        self,
        item: Plot | Canvas | _NativePanelInput | _ImageInput | _native.ElementRef,
        /, *, at: _Point, name: str | None = None,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit | None = None, position: PositionInput | None = None,
        anchor: _AnchorInput | None = None,
        image_rendering: ImageRendering | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None, y_axis: _AxisInput | None = None,
        boundary: BoundaryRef | None = None,
    ) -> Canvas: ...

    @overload
    def panel(
        self,
        item: Plot | Canvas | _NativePanelInput | _ImageInput | _native.ElementRef,
        /, *, box: _Box, name: str | None = None,
        width: float | None = None, height: float | None = None,
        fit: ObjectFit | None = None, position: PositionInput | None = None,
        anchor: _AnchorInput | None = None,
        image_rendering: ImageRendering | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None, y_axis: _AxisInput | None = None,
        boundary: BoundaryRef | None = None,
    ) -> Canvas: ...

    def panel(
        self,
        row: (
            int | str | PanelPath | Placement | Plot | Canvas | Faceted | _NativePanelInput | _ImageInput
            | _native.ElementRef | None
        ),
        column: int | Plot | Canvas | Faceted | _NativePanelInput | _ImageInput | None = None,
        plot: Plot | Canvas | Faceted | _NativePanelInput | _ImageInput | None = None,
        *,
        title: TextInput = cast(TextInput, _UNSET),
        body: TextInput = cast(TextInput, _UNSET),
        rect: _RectInput = cast(_RectInput, _UNSET),
        at: _Point | None = cast(_Point | None, _UNSET),
        box: _Box | None = cast(_Box | None, _UNSET),
        name: str | None = cast(str | None, _UNSET),
        width: float | None = cast(float | None, _UNSET),
        height: float | None = cast(float | None, _UNSET),
        fit: ObjectFit | None = cast(ObjectFit | None, _UNSET),
        position: PositionInput | None = cast(PositionInput | None, _UNSET),
        anchor: _AnchorInput | None = cast(_AnchorInput | None, _UNSET),
        image_rendering: ImageRendering | None = cast(ImageRendering | None, _UNSET),
        projection_from: _ProjectionFrom | None = cast("_ProjectionFrom | None", _UNSET),
        x_axis: _AxisInput | None = cast("_AxisInput | None", _UNSET),
        y_axis: _AxisInput | None = cast("_AxisInput | None", _UNSET),
        boundary: BoundaryRef | None = cast(BoundaryRef | None, _UNSET),
        row_span: int = cast(int, _UNSET),
        column_span: int = cast(int, _UNSET),
        overwrite: bool = cast(bool, _UNSET),
    ) -> Canvas:
        """Place native content, a nested Canvas, a fixed source or a user panel.

        Use ``panel(0, 0, plot, name="trend")`` to place and name a grid
        panel in one edit. Use ``panel("trend", plot, overwrite=True)`` to
        replace its content without repeating the coordinates. A ``PanelPath``
        fills a vacant slot through nested grids without replacing a mount.
        Free placement uses
        ``Canvas.panel(item, rect=...)`` with a fractional four-tuple or an
        explicit ``layout.LayoutRect``, or ``Canvas.panel(item, at=... | box=...)``
        as the native ``Placement`` shorthand. A complete ``Placement`` is
        registered directly with ``Canvas.panel(placement, name=...)``. Pass a
        child ``Canvas`` to nest a subgrid or free canvas (captured at insertion
        without a live alias). Pass Text for a body alone, or TextPanel or both
        title= and body= for two roles. Use coordinates.Axis for a numeric,
        temporal or categorical axis, coordinates.Ticks for a tick band,
        guides.Legend to move a legend, guides.LegendGroup for independent keys,
        or guides.LegendEntry / guides.LegendSymbol for one authored key or
        symbol. A Cell fills one allocation with its own value, optional
        display and style. A bare string names a local image as item content.
        """
        if type(row) is Placement:
            if (column is not None or plot is not None
                    or any(_is_set(value) for value in (
                        title, body, rect, at, box, width, height, fit, position,
                        anchor, image_rendering, projection_from, x_axis, y_axis,
                        boundary, row_span, column_span, overwrite,
                    ))):
                raise TypeError(
                    "a Placement already specifies its placement; only name= is accepted"
                )
            name_value = name if _is_set(name) else None
            self._owner.panel_placement(row, name_value)
            return self
        target_count = sum(_is_set(value) for value in (rect, at, box))
        if target_count > 1:
            raise TypeError("free panel placement accepts only one of rect=, at= or box=")
        width_value = None if width is _UNSET else width
        height_value = None if height is _UNSET else height
        fit_value = "contain" if fit is _UNSET else cast(ObjectFit, fit)
        position_value = "center" if position is _UNSET else cast(PositionInput, position)
        image_rendering_value = (
            "auto" if image_rendering is _UNSET else cast(ImageRendering, image_rendering)
        )
        name_value = name if _is_set(name) else None
        if _is_set(at) or _is_set(box):
            if (column is not None or plot is not None
                    or any(_is_set(value) for value in (
                        title, body, row_span, column_span, overwrite,
                    ))):
                raise TypeError(
                    "free placement accepts only at= or box=, name and placement options"
                )
            if row is None:
                raise TypeError("panel requires content or both title and body")
            self._owner.panel_placement_prepare(lambda: Placement(
                cast("Plot | Canvas | _NativePanelInput | _ImageInput | _native.ElementRef", row),
                at=None if _is_set(box) else at,
                box=None if _is_set(at) else box,
                width=width_value,
                height=height_value,
                fit=None if fit is _UNSET else fit,
                position=None if position is _UNSET else position,
                anchor=None if anchor is _UNSET else anchor,
                image_rendering=None if image_rendering is _UNSET else image_rendering,
                projection_from=None if projection_from is _UNSET else projection_from,
                x_axis=None if x_axis is _UNSET else x_axis,
                y_axis=None if y_axis is _UNSET else y_axis,
                boundary=None if boundary is _UNSET else boundary,
            ), name_value)
            return self
        image_options = any(value is not _UNSET for value in (width, height, fit, position, image_rendering))
        if _is_set(rect):
            if (column is not None or plot is not None
                    or any(_is_set(value) for value in (
                        title, body, row_span, column_span, overwrite, anchor,
                        projection_from, x_axis, y_axis, boundary,
                    ))):
                raise TypeError(
                    "free panel placement accepts only rect, name and fixed-image options"
                )
            if isinstance(row, Plot):
                if image_options:
                    raise TypeError("fixed-image options require image or frozen output content")
                self._owner.panel_free(row._owner, rect, name_value)
            elif isinstance(row, Canvas):
                if image_options:
                    raise TypeError("fixed-image options require image or frozen output content")
                self._owner.panel_free_canvas(row._owner, rect, name_value)
            elif isinstance(row, Faceted):
                if image_options:
                    raise TypeError("fixed-image options require image or frozen output content")
                self._owner.panel_free_faceted(row._owner, rect, name_value)
            elif isinstance(row, _NativePanelInput):
                if image_options:
                    raise TypeError("fixed-image options require image or frozen output content")
                self._owner.panel_free_native_content(row, rect, name_value)
            elif row is not None:
                self._owner.panel_free_fixed(
                    cast(_ImageInput, row), width=width_value, height=height_value, fit=fit_value,
                    position=position_value, image_rendering=image_rendering_value,
                    rect=rect, name=name_value,
                )
            else:
                raise TypeError("panel requires content or both title and body")
            return self
        if any(_is_set(value) for value in (anchor, projection_from, x_axis, y_axis, boundary)):
            raise TypeError("placement options require at= or box= free placement")
        row_span_value = row_span if _is_set(row_span) else 1
        column_span_value = column_span if _is_set(column_span) else 1
        overwrite_value = overwrite if _is_set(overwrite) else False
        target: tuple[int, int, str | None] | str | PanelPath
        if isinstance(row, (str, PanelPath)):
            if _is_set(name):
                raise TypeError("name= cannot be combined with a named panel or PanelPath")
            target = row
            if column is not None:
                if plot is not None or isinstance(column, int):
                    raise TypeError("a named panel accepts one content item")
                plot = column
        else:
            if column is None or isinstance(column, (Plot, Canvas)):
                raise TypeError("a grid panel requires row and column")
            target = (cast(int, row), cast(int, column), name_value)
        if title is not _UNSET or body is not _UNSET:
            if plot is not None or title is _UNSET or body is _UNSET:
                raise TypeError("panel requires either content or both title and body")
            if image_options:
                raise TypeError("fixed-image options require image or frozen output content")
            self._owner.panel_text(
                target, title, body, _UNSET,
                row_span=row_span_value, column_span=column_span_value,
                overwrite=overwrite_value,
            )
        elif isinstance(plot, Plot):
            if image_options:
                raise TypeError("fixed-image options require image or frozen output content")
            self._owner.panel(
                target, plot._owner,
                row_span=row_span_value, column_span=column_span_value,
                overwrite=overwrite_value,
            )
        elif isinstance(plot, Canvas):
            if image_options:
                raise TypeError("fixed-image options require image or frozen output content")
            self._owner.panel_canvas(
                target, plot._owner,
                row_span=row_span_value, column_span=column_span_value,
                overwrite=overwrite_value,
            )
        elif isinstance(plot, Faceted):
            if image_options:
                raise TypeError("fixed-image options require image or frozen output content")
            self._owner.panel_faceted(
                target, plot._owner,
                row_span=row_span_value, column_span=column_span_value,
                overwrite=overwrite_value,
            )
        elif isinstance(plot, _NativePanelInput):
            if image_options:
                raise TypeError("fixed-image options require image or frozen output content")
            self._owner.panel_native_content(
                target, plot,
                row_span=row_span_value, column_span=column_span_value,
                overwrite=overwrite_value,
            )
        elif plot is not None:
            self._owner.panel_fixed(
                target, plot, width=width_value, height=height_value, fit=fit_value,
                position=position_value, image_rendering=image_rendering_value,
                row_span=row_span_value, column_span=column_span_value,
                overwrite=overwrite_value,
            )
        else:
            raise TypeError("panel requires content or both title and body")
        return self

    def subgrid(
        self,
        row: int,
        column: int,
        canvas: Canvas,
        *,
        row_span: int = 1,
        column_span: int = 1,
    ) -> Canvas:
        """Place a nested Canvas at a grid anchor, capturing its current declarations."""
        if not isinstance(canvas, Canvas):
            raise TypeError("subgrid() expects a Canvas instance")
        self._owner.panel_canvas(
            (row, column, None),
            canvas._owner,
            row_span=row_span,
            column_span=column_span,
            overwrite=False,
        )
        return self

    def name_panel(self, row: int, column: int, name: str) -> Canvas:
        """Name an existing grid anchor without changing its content."""
        self._owner.name_panel(row, column, name)
        return self

    def add_connector(self, link: Element, *, name: str | None = None) -> Canvas:
        """Attach a dual-target connector to this Canvas's declaring layout."""
        self._owner.add_connector(link, name=name)
        return self

    def slots(self) -> tuple[PanelSlot, ...]:
        """Read the declared anchors, footprints and reservation states."""
        return tuple(self._owner.slots())

    def free_panels(self) -> tuple[FreePanel, ...]:
        """Read declared free panels in declaration order with canonical paths."""
        return tuple(self._owner.free_panels())

    def get_rect(self, path: PanelPath | tuple[int, int] | str) -> LayoutRect | None:
        """Read a free panel's declared LayoutRect, not a frozen RectRef measurement."""
        return self._owner.get_rect(path)

    def set_rect(
        self, path: PanelPath | tuple[int, int] | str, new_rect: _RectInput,
    ) -> Canvas:
        """Replace a free panel's declared LayoutRect, preserving identity and order."""
        self._owner.set_rect(path, new_rect)
        return self

    def move_free_panels(
        self,
        targets: _FreePanelTargets,
        /,
        *,
        before: PanelPath | str | None = None,
        after: PanelPath | str | None = None,
        to: LayerMoveTarget | None = None,
    ) -> Canvas:
        """Atomically reorder free panels in stable paint order, returning this Canvas."""
        self._owner.move_free_panels(targets, before=before, after=after, to=to)
        return self

    def remove_free_panels(self, targets: _FreePanelTargets, /) -> Canvas:
        """Atomically remove free panels, returning this Canvas without reusing identities."""
        self._owner.remove_free_panels(targets)
        return self

    def replace_free_panel(
        self,
        path: PanelPath | str,
        item: Plot | Canvas | Faceted | _NativePanelInput | _ImageInput | _native.ElementRef | Placement,
        /,
    ) -> Canvas:
        """Replace one free panel's content or complete placement, preserving path and name."""
        if type(item) is Placement:
            self._owner.replace_free_panel_placement(path, item)
        elif isinstance(item, Plot):
            self._owner.replace_free_panel_plot(path, item._owner)
        elif isinstance(item, Canvas):
            self._owner.replace_free_panel_canvas(path, item._owner)
        elif isinstance(item, Faceted):
            self._owner.replace_free_panel_faceted(path, item._owner)
        elif isinstance(item, _NativePanelInput) or isinstance(item, _native.ElementRef):
            self._owner.replace_free_panel_native_content(path, item)
        else:
            self._owner.replace_free_panel_fixed(path, item)
        return self

    def reserve(
        self, row: int, column: int, *, min_width: float, min_height: float,
        name: str | None = None, row_span: int = 1, column_span: int = 1,
    ) -> Canvas:
        """Reserve space in CSS pixels. Set name to fill it later with panel(name, item)."""
        self._owner.reserve(
            row, column, min_width=min_width, min_height=min_height, name=name,
            row_span=row_span, column_span=column_span,
        )
        return self

    def get_column_track(self, index: SupportsIndex) -> TrackSize | None:
        """Read one declared column track, or None when ordinary allocation applies."""
        return self._owner.get_column_track(index)

    def column_track(self, index: SupportsIndex, size: TrackSize) -> Canvas:
        """Declare one zero-based column track's sizing policy."""
        self._owner.column_track(index, size)
        return self

    def clear_column_track(self, index: SupportsIndex) -> Canvas:
        """Clear one column track declaration, restoring ordinary allocation."""
        self._owner.clear_column_track(index)
        return self

    def get_row_track(self, index: SupportsIndex) -> TrackSize | None:
        """Read one declared row track, or None when ordinary allocation applies."""
        return self._owner.get_row_track(index)

    def row_track(self, index: SupportsIndex, size: TrackSize) -> Canvas:
        """Declare one zero-based row track's sizing policy."""
        self._owner.row_track(index, size)
        return self

    def clear_row_track(self, index: SupportsIndex) -> Canvas:
        """Clear one row track declaration, restoring ordinary allocation."""
        self._owner.clear_row_track(index)
        return self

    def get_alt_text(self) -> Text | None:
        return self._owner.get_alt_text()

    def alt_text(self, text: TextInput) -> Canvas:
        """Describe this figure independently of its visible title."""
        self._owner.alt_text(text)
        return self

    def get_title(self) -> Text | None:
        return self._owner.get_title()

    def title(
        self,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.title(text, style, layout, _UNSET)
        return self

    def get_subtitle(self) -> Text | None:
        return self._owner.get_subtitle()

    def subtitle(
        self,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.subtitle(text, style, layout, _UNSET)
        return self

    def get_caption(self) -> Text | None:
        return self._owner.get_caption()

    def caption(
        self,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.caption(text, style, layout, _UNSET)
        return self

    def get_x_label(self) -> Text | None:
        return self._owner.get_x_label()

    def x_label(
        self,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.x_label(text, style, layout, _UNSET)
        return self

    def get_y_label(self) -> Text | None:
        return self._owner.get_y_label()

    def y_label(
        self,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.y_label(text, style, layout, _UNSET)
        return self

    def get_column_header(self, start_column: int) -> Text | None:
        return self._owner.get_column_header(start_column)

    def column_header(
        self,
        start_column: int,
        span: int,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.column_header(start_column, span, text, style, layout, _UNSET)
        return self

    def get_row_header(self, start_row: int) -> Text | None:
        return self._owner.get_row_header(start_row)

    def row_header(
        self,
        start_row: int,
        span: int,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.row_header(start_row, span, text, style, layout, _UNSET)
        return self

    def get_row_title(self, row: int) -> Text | None:
        return self._owner.get_row_title(row)

    def row_title(
        self,
        row: int,
        text: TextInput,
        *,
        style: TextTheme | None = cast(TextTheme | None, _UNSET),
        layout: TextLayout | None = cast(TextLayout | None, _UNSET),
    ) -> Canvas:
        self._owner.row_title(row, text, style, layout, _UNSET)
        return self

    def theme(self, theme: Theme | None) -> Canvas:
        self._owner.theme(theme)
        return self

    def default_theme(self, theme: Theme | None) -> Canvas:
        self._owner.default_theme(theme)
        return self

    def get_theme(self) -> Theme | None:
        return self._owner.get_theme()

    def get_default_theme(self) -> Theme | None:
        return self._owner.get_default_theme()

    def width(self, width: int) -> Canvas:
        self._owner.width(width)
        return self

    def height(self, height: int) -> Canvas:
        """Use natural width and an exact outer height in CSS pixels."""
        self._owner.height(height)
        return self

    def get_size(self) -> _SizeRequest | None:
        """Return the authored page fields, or None for natural sizing."""
        return self._owner.get_size()

    def clear_size(self) -> Canvas:
        """Restore natural width and measured height."""
        self._owner.clear_size()
        return self

    def max_width(self, maximum: int) -> Canvas:
        self._owner.max_width(maximum)
        return self

    @overload
    def size(
        self, width: int, height: int, *, unit: Literal["px"] = "px",
    ) -> Canvas: ...

    @overload
    def size(
        self, width: float, height: float,
        *, unit: Literal["in", "cm", "mm", "pt"],
    ) -> Canvas: ...

    def size(
        self, width: float, height: float,
        *, unit: Literal["px", "in", "cm", "mm", "pt"] = "px",
    ) -> Canvas:
        if unit == "px":
            self._owner.size(cast(int, width), cast(int, height))
        else:
            self._owner.size_with_unit(width, height, unit)
        return self

    def legend_policy(self, policy: Literal["per_plot", "shared", "hidden"]) -> Canvas:
        self._owner.legend_policy(policy)
        return self

    def legend_composition(self, composition: _Composition) -> Canvas:
        self._owner.legend_composition(composition)
        return self

    @overload
    def legend_content(
        self, *,
        prepend: _LegendContentGroups = ...,
        append: _LegendContentGroups = ...,
        edit: _LegendEdits = ...,
    ) -> Canvas: ...

    @overload
    def legend_content(self, *, replace: _LegendReplacement) -> Canvas: ...

    def legend_content(
        self, *,
        prepend: _LegendContentGroups | object = _UNSET,
        append: _LegendContentGroups | object = _UNSET,
        edit: _LegendEdits | object = _UNSET,
        replace: _LegendReplacement | object = _UNSET,
    ) -> Canvas:
        """Prepare a Shared legend content plan; edit/replace resolve against the merged baseline and stay dormant under per_plot/hidden."""
        if replace is not _UNSET and (
            prepend is not _UNSET or append is not _UNSET or edit is not _UNSET
        ):
            raise TypeError(
                "legend_content replace= is mutually exclusive with prepend=, append= and edit="
            )
        self._owner.legend_content(prepend, append, edit, replace, _UNSET)
        return self

    def get_legend_content(self) -> LegendContent:
        """Read the declared Shared legend content plan without preparation."""
        return self._owner.get_legend_content()

    def guide_text_layout(self, role: _GuideRole, layout: TextLayout) -> Canvas:
        self._owner.guide_text_layout(role, layout)
        return self

    def panel_title_alignment(self, alignment: _Alignment) -> Canvas:
        self._owner.panel_title_alignment(alignment)
        return self

    def panel_subtitle_alignment(self, alignment: _Alignment) -> Canvas:
        self._owner.panel_subtitle_alignment(alignment)
        return self

    def category_labels(
        self, policy: Literal["every_plot", "first_column_per_row"]
    ) -> Canvas:
        self._owner.category_labels(policy)
        return self

    def auto_panel_tags(self, sequence: PanelTagSequence | None) -> Canvas:
        """Number occupied plot leaves, or clear automatic identifiers with None."""
        self._owner.auto_panel_tags(sequence)
        return self

    def get_auto_panel_tags(self) -> PanelTagSequence | None:
        """Read this Canvas's local automatic panel-tag sequence."""
        return self._owner.get_auto_panel_tags()

    def collect_axes(self, axes: CollectAxes | Literal["none", "x", "y", "both"]) -> Canvas:
        """Collect repeated primary ticks on adjacent shared axes."""
        self._owner.collect_axes(axes)
        return self

    def get_collect_axes(self) -> CollectAxes:
        """Read the requested primary tick collection policy."""
        return self._owner.get_collect_axes()

    def collect_axis_titles(
        self, axes: CollectAxes | Literal["none", "x", "y", "both"]
    ) -> Canvas:
        """Collect repeated primary titles on adjacent shared axes."""
        self._owner.collect_axis_titles(axes)
        return self

    def get_collect_axis_titles(self) -> CollectAxes:
        """Read the requested primary title collection policy."""
        return self._owner.get_collect_axis_titles()

    def align(
        self,
        axis: Literal["x", "y"] | AxisRef,
        panels: Iterable[tuple[SupportsIndex, SupportsIndex] | str | PanelPath],
        *,
        box: Literal["plot_area", "allocated"] = "plot_area",
        edges: Literal["both", "start", "end", "center", "baseline"] = "both",
    ) -> Canvas:
        """Align selected physical edges, centers, or Y text baselines of direct panels."""
        self._owner.align(axis, panels, box=box, edges=edges)
        return self

    def alignments(self) -> tuple[AlignmentGroup, ...]:
        """Read declared alignment groups in declaration order."""
        return tuple(
            AlignmentGroup(axis, tuple(panels), box, edges)
            for axis, panels, box, edges in self._owner.alignments()
        )

    def clear_alignments(self) -> Canvas:
        """Remove all declared alignment groups."""
        self._owner.clear_alignments()
        return self

    def clear_alignment(self, axis: Literal["x", "y"] | AxisRef) -> Canvas:
        """Remove declared alignment groups for a primary axis."""
        self._owner.clear_alignment(axis)
        return self

    def range_group(
        self,
        axis: Literal["x", "y"] | AxisRef,
        panels: Iterable[tuple[SupportsIndex, SupportsIndex] | str | PanelPath],
        *,
        mode: Literal["domain", "ticks"] = "domain",
    ) -> Canvas:
        """Share a scientific axis across direct anchors or nested ``PanelPath`` plots.

        ``panels`` accepts an iterable of local names, ``(row, column)``
        anchors or canonical ``PanelPath`` selectors; complete paths can
        descend through nested Grid, Split and Free mounts and repeated mounts
        stay independent unless explicitly grouped. ``mode="domain"`` shares one
        raw scientific window while each member retains its transform, direction
        and ticks; consistent explicit windows take priority. ``mode="ticks"``
        also requires compatible scales, breaks, direction, units and temporal
        display zones and shares major/minor tick positions and formatting.
        Conflicting explicit windows or tick declarations reject before
        callbacks; failed declarations commit nothing.
        """
        self._owner.range_group(axis, panels, mode=mode)
        return self

    @overload
    def scale_group(
        self,
        channel: ScaleChannel,
        panels: Sequence[tuple[int, int] | str | PanelPath],
        *,
        mode: Literal["full", "domain"] = "full",
    ) -> Canvas: ...

    @overload
    def scale_group(
        self,
        channel: Sequence[ScaleRef],
        panels: None = None,
        *,
        mode: Literal["full", "domain"] = "full",
    ) -> Canvas: ...

    def scale_group(
        self,
        channel: ScaleChannel | Sequence[ScaleRef],
        panels: Sequence[tuple[int, int] | str | PanelPath] | None = None,
        *,
        mode: Literal["full", "domain"] = "full",
    ) -> Canvas:
        """Share full scales or only numeric training domains across panels or explicit ScaleRefs."""
        if isinstance(channel, ScaleChannel):
            if panels is None:
                raise TypeError("scale_group(ScaleChannel, panels) requires a sequence of panels")
            self._owner.scale_group_channel(channel, list(panels), mode=mode)
        else:
            if panels is not None:
                raise TypeError("scale_group(members, mode=...) does not accept a second panels argument")
            self._owner.scale_group_refs(list(channel), mode=mode)
        return self

    def scale_target_unit(
        self, scale: ScaleRef, unit: UnitTarget | Unit | str | None,
        *, equivalency: Equivalency | None = None,
    ) -> Canvas:
        """Train the addressed numeric scale in this unit. None clears the target."""
        self._owner.scale_target_unit(scale, unit, equivalency=equivalency)
        return self

    def clear_scale_target_unit(self, scale: ScaleRef) -> Canvas:
        """Restore the source representation without changing physical bounds."""
        return self.scale_target_unit(scale, None)

    def get_scale_unit(self, scale: ScaleRef) -> Unit | None:
        """Read the source unit of the observations."""
        return self._owner.get_scale_unit(scale)

    def get_scale_target_unit(self, scale: ScaleRef) -> UnitTarget | None:
        return self._owner.get_scale_target_unit(scale)

    def get_effective_scale_unit(self, scale: ScaleRef) -> Unit | None:
        return self._owner.get_effective_scale_unit(scale)

    def get_scale_equivalency(self, scale: ScaleRef) -> Equivalency | None:
        return self._owner.get_scale_equivalency(scale)

    def get_scale_physical_domain(
        self, scale: ScaleRef,
    ) -> tuple[tuple[float, float], Unit | None] | None:
        """Read exact authored bounds and their captured unit."""
        return self._owner.get_scale_physical_domain(scale)

    def get_scale(self, reference: ScaleRef) -> tuple[float, float] | None:
        """Read the trained domain in the effective display unit."""
        return self._owner.get_scale(reference)

    def scale_groups(self) -> tuple[tuple[Literal["full", "domain"], tuple[ScaleRef, ...]], ...]:
        """Inspect declared scale sharing groups on this Canvas."""
        return tuple((mode, tuple(members)) for mode, members in self._owner.scale_groups())

    def clear_scale_group(self, index: int | None = None) -> Canvas:
        """Remove one Canvas scale sharing group by index, or all when index is None."""
        self._owner.clear_scale_group(index)
        return self

    def clear_range_group(self, axis: Literal["x", "y"] | AxisRef | None = None) -> Canvas:
        """Remove range groups declared by this Canvas for ``axis``, or all when None.

        Other axes and nested Canvas declarations are unaffected; invalid axes
        and failed clears leave this Canvas unchanged.
        """
        self._owner.clear_range_group(axis)
        return self

    def clear_title_style(self) -> Canvas:
        self._owner.clear_title_style()
        return self

    def clear_title_layout(self) -> Canvas:
        self._owner.clear_title_layout()
        return self

    def clear_subtitle_style(self) -> Canvas:
        self._owner.clear_subtitle_style()
        return self

    def clear_subtitle_layout(self) -> Canvas:
        self._owner.clear_subtitle_layout()
        return self

    def clear_caption_style(self) -> Canvas:
        self._owner.clear_caption_style()
        return self

    def clear_caption_layout(self) -> Canvas:
        self._owner.clear_caption_layout()
        return self

    def clear_x_label_style(self) -> Canvas:
        self._owner.clear_x_label_style()
        return self

    def clear_x_label_layout(self) -> Canvas:
        self._owner.clear_x_label_layout()
        return self

    def clear_y_label_style(self) -> Canvas:
        self._owner.clear_y_label_style()
        return self

    def clear_y_label_layout(self) -> Canvas:
        self._owner.clear_y_label_layout()
        return self

    def preflight(self, *, cancel: CancelToken | None = None) -> None:
        """Validate preparation and layout without publishing a file."""
        self._owner.preflight(cancel=cancel)

    def layout_report(self, *, cancel: CancelToken | None = None) -> LayoutReport:
        """Prepare the actual native layout and read its assigned geometry."""
        return self._owner.layout_report(cancel=cancel)

    def compose(
        self, asset: _CompositionInput, *,
        slot: _Slot | None = None, box: _Box | None = None, at: _Point | None = None,
        fit: ObjectFit | None = None, position: PositionInput | None = None,
        anchor: _AnchorInput | None = None, width: float | None = None,
        height: float | None = None, boundary: BoundaryRef | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None, y_axis: _AxisInput | None = None,
        image_rendering: ImageRendering | None = None, expand_canvas: bool = False,
        cancel: CancelToken | None = None,
    ) -> Composite:
        """Freeze this base once and compose independently prepared items."""
        return _compose(
            self, asset, slot=slot, box=box, at=at, fit=fit, position=position,
            anchor=anchor, width=width, height=height, boundary=boundary,
            projection_from=projection_from, x_axis=x_axis, y_axis=y_axis,
            image_rendering=image_rendering,
            expand_canvas=expand_canvas, cancel=cancel,
        )
    def render(self, *, cancel: CancelToken | None = None) -> Output:
        """Freeze one complete scene for repeated publication."""
        return self._owner.render(cancel=cancel)

    def render_with_results(self, *, cancel: CancelToken | None = None) -> RenderWithResults:
        """Freeze the figure and retain its scientific values from the same preparation."""
        return self._owner.render_with_results(cancel=cancel)

    def draw_to(self, device: PublicationDevice, *, cancel: CancelToken | None = None) -> Output:
        return _native._draw_to(self._owner, device, cancel=cancel)

    def pixels(
        self, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer:
        return _native._pixels(
            self._owner, dpi=dpi, width=width, height=height, scale=scale,
            pixel_format=pixel_format, row_order=row_order, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def pixels_into(
        self, dst: object, *, width: int | None = None, height: int | None = None,
        stride: int | None = None, dpi: float | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None:
        _native._pixels_into(
            self._owner, dst, width=width, height=height, stride=stride,
            dpi=dpi, scale=scale, pixel_format=pixel_format,
            row_order=row_order, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def png(
        self,
        path: PathInput,
        *,
        dpi: float | None = None,
        width: int | None = None,
        height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        return self._owner.png(
            path, dpi=dpi, width=width, height=height, scale=scale,
            compression=compression, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def png_preview(
        self, path: PathInput, *,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        return self._owner.png_preview(
            path, region=region, pad=pad, transparent=transparent, matte=matte, cancel=cancel,
        )


def _draw_parts(
    draw: _Draw, options: Mapping[str, object] | None,
) -> tuple[Callable[[PanelData], Plot] | _native._PanelRecipe | Plot | _composite._Bind,
           tuple[tuple[str, str, object], ...], _DrawMode]:
    if type(draw) is PanelDraw:
        if options is not None:
            raise TypeError("draw_options requires a direct native constructor")
        return draw._draw, draw._fields, "function"
    if isinstance(draw, Plot):
        if options is not None:
            raise TypeError("draw_options requires a direct native constructor")
        return draw, (), "plot"
    if draw is matrix or draw is marginal:
        return _composite.prepare(draw, options)
    prepared = _prepare_panel_options(draw, options)
    if isinstance(prepared, Plot):
        return prepared, (), "plot"
    if prepared is not None:
        return prepared[0], prepared[1], "constructor"
    return cast(Callable[[PanelData], Plot], draw), (), "function"


class Faceted(_Elements, _ScaleBar, _Guides, _Annotations, _LocalAxes):
    """Scientific panels generated from observations or supplied independently."""

    __module__ = "lichtung_plot"

    __slots__ = ("_owner", "__weakref__")
    _owner: _native._FacetedOwner

    def __init__(self, _unavailable: NoReturn, /) -> None:
        raise TypeError("use facet_map(data, ...) or facet_series(panels, layout=...)")

    @staticmethod
    def _from_owner(owner: _native._FacetedOwner) -> Faceted:
        instance = object.__new__(Faceted)
        instance._owner = owner
        return instance

    def copy(self) -> Faceted:
        return Faceted._from_owner(self._owner.copy())

    def width(self, width: int) -> Faceted:
        self._owner.width(width)
        return self

    def height(self, height: int) -> Faceted:
        """Use natural width and an exact outer height in CSS pixels."""
        self._owner.height(height)
        return self

    def get_size(self) -> _SizeRequest | None:
        """Return the authored page fields, or None for natural sizing."""
        return self._owner.get_size()

    def clear_size(self) -> Faceted:
        """Restore natural width and measured height."""
        self._owner.clear_size()
        return self

    def max_width(self, maximum: int) -> Faceted:
        self._owner.max_width(maximum)
        return self

    @overload
    def size(
        self, width: int, height: int, *, unit: Literal["px"] = "px",
    ) -> Faceted: ...

    @overload
    def size(
        self, width: float, height: float,
        *, unit: Literal["in", "cm", "mm", "pt"],
    ) -> Faceted: ...

    def size(
        self, width: float, height: float,
        *, unit: Literal["px", "in", "cm", "mm", "pt"] = "px",
    ) -> Faceted:
        if unit == "px":
            self._owner.size(cast(int, width), cast(int, height))
        else:
            self._owner.size_with_unit(width, height, unit)
        return self

    def theme(self, theme: Theme | None) -> Faceted:
        self._owner.theme(theme)
        return self

    def default_theme(self, theme: Theme | None) -> Faceted:
        self._owner.default_theme(theme)
        return self

    def legend_policy(self, policy: Literal["per_plot", "shared", "hidden"]) -> Faceted:
        """Choose per-panel, shared or hidden scientific legends."""
        self._owner.legend_policy(policy)
        return self

    def legend_composition(self, composition: _Composition) -> Faceted:
        """Combine keys or keep separate sections in a shared legend."""
        self._owner.legend_composition(composition)
        return self

    def get_theme(self) -> Theme | None:
        return self._owner.get_theme()

    def get_default_theme(self) -> Theme | None:
        return self._owner.get_default_theme()

    def theme_in(
        self, theme: Theme | None, *,
        facet: _FacetAddress | None = None,
        target: Literal["all"] | PanelPath | PanelSelection | Sequence[PanelPath] | None = None,
    ) -> Faceted:
        self._owner.theme_in(theme, facet=facet, target=target)
        return self

    def select_panels(
        self, *,
        row: _FacetLevel | None = None,
        column: _FacetLevel | None = None,
        margins: bool = True,
    ) -> PanelSelection:
        return self._owner.select_panels(row=row, column=column, margins=margins)

    def facet_empty(self, mode: Literal["drop", "keep"]) -> Faceted:
        self._owner.facet_empty(mode)
        return self

    def get_facet_empty(self) -> Literal["drop", "keep"]:
        return self._owner.get_facet_empty()

    def source_rows(self, values: object) -> Faceted:
        """Rebind the parent observation identities and redraw affected panels."""
        self._owner.source_rows(values)
        return self

    def facet_shrink(self, shrink: bool) -> Faceted:
        self._owner.facet_shrink(shrink)
        return self

    def get_facet_shrink(self) -> bool | None:
        return self._owner.get_facet_shrink()

    def facet_margins(
        self, *, over: Iterable[RawKey],
        mode: Literal["nested", "independent"] = "nested",
        draw: _Draw | None = None,
        draw_options: Mapping[str, object] | None = None,
    ) -> Faceted:
        """Pool original observations into new subtotal panels."""
        if draw is None:
            if draw_options is not None:
                raise TypeError("draw_options requires draw=...")
            self._owner.facet_margins(over, mode)
        else:
            self._owner.facet_margins(over, mode, lambda: _draw_parts(draw, draw_options))
        return self

    def map_facets(
        self, draw: _Draw, *, draw_options: Mapping[str, object] | None = None,
        facet: _FacetAddress | None = None, target: _PanelTarget = None,
        mode: Literal["replace", "overlay"] = "replace",
    ) -> Faceted:
        """Replace selected children or append layers from their actual rows."""
        self._owner.map_facets(
            lambda: _draw_parts(draw, draw_options), mode, facet=facet, target=target,
        )
        return self

    def facet_axes(
        self,
        mode: Literal["all", "outer"],
        labels: Literal["all", "outer"] | None = None,
    ) -> Faceted:
        self._owner.facet_axes(mode, labels=labels)
        return self

    def facet_space(
        self,
        space: Literal["equal", "by_x_span", "by_y_span", "by_both"],
    ) -> Faceted:
        self._owner.facet_space(space)
        return self

    def get_facet_space(self) -> Literal["equal", "by_x_span", "by_y_span", "by_both"]:
        return self._owner.get_facet_space()

    def facet_scales(
        self, scales: Literal["fixed", "free_x", "free_y", "free"],
    ) -> Faceted:
        self._owner.facet_scales(scales)
        return self

    def facet_order(
        self, *,
        rows: Iterable[_FacetLevel] | None = None,
        columns: Iterable[_FacetLevel] | None = None,
    ) -> Faceted:
        self._owner.facet_order(rows=rows, columns=columns)
        return self

    def get_panel(self, path: PanelPath) -> Plot:
        if not isinstance(path, PanelPath):
            raise TypeError("get_panel() expects a PanelPath")
        return self._owner.get_panel(path)

    def replace_panel(self, path: PanelPath, plot: Plot) -> Faceted:
        if not isinstance(path, PanelPath):
            raise TypeError("replace_panel() expects a PanelPath")
        if not isinstance(plot, Plot):
            raise TypeError("replace_panel() expects a Plot instance")
        self._owner.replace_panel(path, plot._owner)
        return self

    def compose(
        self, asset: _CompositionInput, *,
        slot: _Slot | None = None, box: _Box | None = None, at: _Point | None = None,
        fit: ObjectFit | None = None, position: PositionInput | None = None,
        anchor: _AnchorInput | None = None, width: float | None = None,
        height: float | None = None, boundary: BoundaryRef | None = None,
        projection_from: _ProjectionFrom | None = None,
        x_axis: _AxisInput | None = None, y_axis: _AxisInput | None = None,
        image_rendering: ImageRendering | None = None, expand_canvas: bool = False,
        cancel: CancelToken | None = None,
    ) -> Composite:
        """Freeze this base once and compose independently prepared items."""
        return _compose(
            self, asset, slot=slot, box=box, at=at, fit=fit, position=position,
            anchor=anchor, width=width, height=height, boundary=boundary,
            projection_from=projection_from, x_axis=x_axis, y_axis=y_axis,
            image_rendering=image_rendering,
            expand_canvas=expand_canvas, cancel=cancel,
        )

    def get_recipe(
        self, *, scope: Literal["full", "style"] = "full",
        cancel: CancelToken | None = None,
    ) -> _native.Recipe:
        return self._owner.get_recipe(scope=scope, cancel=cancel)

    def recipe(
        self, path: str | PathLike[str] | PathLike[bytes], *,
        scope: Literal["full", "style"] = "full",
        cancel: CancelToken | None = None,
    ) -> _native.Recipe:
        return self._owner.recipe(path, scope=scope, cancel=cancel)

    def apply_style(self, source: _native.Recipe | str | PathLike[str] | PathLike[bytes], *,
                    cancel: CancelToken | None = None) -> Faceted:
        """Apply visual requests to the matching original facet keys."""
        self._owner.apply_style(source, cancel=cancel)
        return self

    def preflight(self, *, cancel: CancelToken | None = None) -> None:
        self._owner.preflight(cancel=cancel)

    def layout_report(self, *, cancel: CancelToken | None = None) -> LayoutReport:
        return self._owner.layout_report(cancel=cancel)

    def render(self, *, cancel: CancelToken | None = None) -> Output:
        return self._owner.render(cancel=cancel)

    def render_for_picking(self, *, cancel: CancelToken | None = None) -> PickFrame:
        return self._owner.render_for_picking(cancel=cancel)

    def render_with_results(
        self, *, cancel: CancelToken | None = None,
    ) -> RenderWithResults:
        return self._owner.render_with_results(cancel=cancel)

    def draw_to(self, device: PublicationDevice, *, cancel: CancelToken | None = None) -> Output:
        return _native._draw_to(self._owner, device, cancel=cancel)

    def pixels(
        self, *, dpi: float | None = None, width: int | None = None,
        height: int | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> PixelBuffer:
        return _native._pixels(
            self._owner, dpi=dpi, width=width, height=height, scale=scale,
            pixel_format=pixel_format, row_order=row_order, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def pixels_into(
        self, dst: object, *, width: int | None = None, height: int | None = None,
        stride: int | None = None, dpi: float | None = None, scale: float | None = None,
        pixel_format: PixelFormat = "rgba8", row_order: RowOrder = "top_down",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> None:
        _native._pixels_into(
            self._owner, dst, width=width, height=height, stride=stride,
            dpi=dpi, scale=scale, pixel_format=pixel_format,
            row_order=row_order, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )


    def png(
        self, path: PathInput, *,
        dpi: float | None = None, width: int | None = None, height: int | None = None,
        scale: float | None = None,
        compression: Literal["none", "fast", "balanced", "high"] = "balanced",
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        return self._owner.png(
            path, dpi=dpi, width=width, height=height, scale=scale,
            compression=compression, region=region, pad=pad,
            transparent=transparent, matte=matte, cancel=cancel,
        )

    def png_preview(
        self, path: PathInput, *,
        region: RegionInput = None, pad: Padding = None, transparent: bool = False,
        matte: OpaqueColor | Color | None = None, cancel: CancelToken | None = None,
    ) -> Output:
        return self._owner.png_preview(
            path, region=region, pad=pad, transparent=transparent, matte=matte,
            cancel=cancel,
        )


def facet_map(
    data: _DataSource, *, row: _CategoryInput | FacetVars | None = None,
    column: _CategoryInput | FacetVars | None = None, draw: _Draw,
    draw_options: Mapping[str, object] | None = None,
) -> Faceted:
    """Draw a recipe, function or existing Plot once per occupied data facet."""
    def axis(value: object) -> tuple[object, ...]:
        if value is None:
            return ()
        return value.fields if type(value) is FacetVars else (value,)

    return Faceted._from_owner(_native._FacetedOwner.facet_map(
        data, axis(row), axis(column), lambda: _draw_parts(draw, draw_options),
    ))


def facet_series(
    panels: Iterable[tuple[_FacetAddress, Plot]], *, layout: FacetLayout,
) -> Faceted:
    """Acquire ordered independent scientific Plot snapshots at original facet keys."""
    if not isinstance(layout, FacetLayout):
        raise TypeError("facet_series() expects layout=FacetLayout")
    return Faceted._from_owner(_native._FacetedOwner.facet_series(panels, layout))
