//! Scientific object-model roles, member keys, atomic edit values, metadata, and local property readback (`02`).

use std::collections::HashMap;

use crate::{
    alpha::AlphaEncoding,
    coordinates::{AxisRef, DataClip, Transform2D},
    data::{DataRoleInfo, GroupDimensionRef, GroupKey, InstanceId, RawKey},
    elements::{ElementRef, LayerSlot, SignificanceMarkStyle},
    layout::{Anchor, PanelPath},
    scales::{ColorChannel, SizeScale, WidthScale},
    spec::TextWeight,
    style::{
        ArrowStyle, BlendMode, FillRule, Isolation, LineCap, LineJoin, LinePattern, Paint,
        PathEffect, PointShape, Stroke, StyleOverride,
    },
    text::{FontStack, TextLayout},
    theme::TextTheme,
    Color, Error, Result, Text,
};

/// Active `0.4.0` semantic roles of declared layers, groups, and scientific mark elements (`02`).
///
/// Only roles actually produced by scientific families and `0.4.0` native
/// `Drawing`/`Element` declarations are included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ElementRole {
    /// Scientific layer container (primary or added slot).
    Layer,
    /// Explicit ordered composite group (`Element::group`).
    Group,
    /// Point marker declaration.
    Point,
    /// Connected line/curve series declaration.
    Line,
    /// Two-endpoint segment declaration.
    Segment,
    /// Bracket joining projected scientific endpoints.
    Bracket,
    /// General vector path declaration (including `27bk` arcs and `27cb` curves).
    Path,
    /// Axis-aligned rectangle declaration.
    Rectangle,
    /// Filled polygon or multi-polygon declaration.
    Polygon,
    /// Explicit author text declaration.
    Text,
    /// An explicitly authored identifier at a panel corner.
    PanelTag,
    /// Rigid text positioned along an explicit carrier.
    PathText,
    /// Local image asset or scientific pixel grid declaration.
    Image,
    /// Preparation-time custom builder declaration (`Element::custom`).
    Custom,
    /// Filled area of an interval or a supported series.
    Area,
    /// A supplied or estimated band.
    Band,
    /// Histogram bin rectangle/bar.
    Bin,
    /// Continuous density / KDE curve.
    DensityCurve,
    /// Filled density / KDE area.
    DensityFill,
    /// Observation rug tick marks.
    Rug,
    /// Event raster tick marks (`eventplot`).
    Event,
    /// Timeline interval span bar or instantaneous tick (`timeline`).
    TimelineSpan,
    /// OHLC candlestick body (`open`..`close` rectangle or flat crossbar).
    CandleBody,
    /// Paired scatter contour or its degenerate geometry.
    Ellipse,
    /// OHLC high-low vertical wick segment.
    Wick,
    /// OHLC ticks-mode opening price horizontal tick.
    OpenTick,
    /// OHLC ticks-mode closing price horizontal tick.
    CloseTick,
    /// Boxplot interquartile box body.
    BoxBody,
    /// Boxplot whisker stem.
    Whisker,
    /// Boxplot whisker cap tick.
    WhiskerCap,
    /// Boxplot or violin median mark.
    Median,
    /// Crossbar supplied middle line mark.
    MiddleLine,
    /// Mean of a group, drawn as a point or line.
    Mean,
    /// Boxplot outlier marker.
    Outlier,
    /// Violin or raincloud kernel body.
    ViolinBody,
    /// A real observation shown inside a violin.
    InnerPoint,
    /// A cross-section at a real violin observation.
    InnerStick,
    /// A requested quantile or inner quartile mark.
    Quantile,
    /// The minimum and maximum extent of a distribution.
    Extrema,
    /// Raw observation overlay points on distributions or estimates.
    RawPoint,
    /// Mandatory observation or supplied strip points on raincloud plots.
    StripPoint,
    /// Bar / stacked bar / waterfall bar rectangle.
    Bar,
    /// Stage funnel geometric stage mark (`stage_funnel`).
    FunnelStage,
    /// Uncertainty error bar arm.
    ErrorBar,
    /// Uncertainty error bar cap.
    ErrorCap,
    /// Directional scientific limit marker (e.g. lower/upper limit arrow).
    LimitMarker,
    /// Infinite or segment reference guide line.
    ReferenceLine,
    /// Shaded reference band guide.
    ReferenceBand,
    /// A measured local x difference and its label.
    ScaleBar,
    /// Series/stage connector line (dumbbell, interaction, waterfall).
    Connector,
    /// Dumbbell endpoint marker.
    Endpoint,
    /// Stem segment from baseline to value.
    Stem,
    /// Stem endpoint head marker.
    StemHead,
    /// Regression fitted line.
    FitLine,
    /// Value / estimate / terminal data label.
    DataLabel,
    /// Estimate availability status label.
    StatusLabel,
    /// Missing-value cell mark on a heatmap.
    MissingMark,
    /// Missing-row annotation on a heatmap.
    MissingRow,
    /// Attached or pairwise significance annotation.
    Significance,
    /// Heatmap cell rectangle.
    Cell,
    /// Single-metric indicator primary numeric value display.
    IndicatorNumber,
    /// Single-metric indicator absolute or relative delta display.
    IndicatorDelta,
    /// Immutable frozen native vector fragment extracted from an [`crate::Output`] (`01a`).
    Frozen,
}

impl ElementRole {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Layer => "layer",
            Self::Group => "group",
            Self::Point => "point",
            Self::Line => "line",
            Self::Segment => "segment",
            Self::Bracket => "bracket",
            Self::Path => "path",
            Self::Rectangle => "rectangle",
            Self::Polygon => "polygon",
            Self::Text => "text",
            Self::PanelTag => "panel_tag",
            Self::PathText => "path_text",
            Self::Image => "image",
            Self::Custom => "custom",
            Self::Band => "band",
            Self::Area => "area",
            Self::Bin => "bin",
            Self::DensityCurve => "density_curve",
            Self::DensityFill => "density_fill",
            Self::Rug => "rug",
            Self::Event => "event",
            Self::TimelineSpan => "timeline_span",
            Self::Ellipse => "ellipse",
            Self::CandleBody => "candle_body",
            Self::Wick => "wick",
            Self::OpenTick => "open_tick",
            Self::CloseTick => "close_tick",
            Self::BoxBody => "box_body",
            Self::Whisker => "whisker",
            Self::WhiskerCap => "whisker_cap",
            Self::Median => "median",
            Self::MiddleLine => "middle_line",
            Self::Mean => "mean",
            Self::Outlier => "outlier",
            Self::ViolinBody => "violin_body",
            Self::InnerPoint => "inner_point",
            Self::InnerStick => "inner_stick",
            Self::Quantile => "quantile",
            Self::Extrema => "extrema",
            Self::RawPoint => "raw_point",
            Self::StripPoint => "strip_point",
            Self::Bar => "bar",
            Self::FunnelStage => "funnel_stage",
            Self::ErrorBar => "error_bar",
            Self::ErrorCap => "error_cap",
            Self::LimitMarker => "limit_marker",
            Self::ReferenceLine => "reference_line",
            Self::ReferenceBand => "reference_band",
            Self::ScaleBar => "scale_bar",
            Self::Connector => "connector",
            Self::Endpoint => "endpoint",
            Self::Stem => "stem",
            Self::StemHead => "stem_head",
            Self::FitLine => "fit_line",
            Self::DataLabel => "data_label",
            Self::StatusLabel => "status_label",
            Self::MissingMark => "missing_mark",
            Self::MissingRow => "missing_row",
            Self::Significance => "significance",
            Self::Cell => "cell",
            Self::IndicatorNumber => "indicator_number",
            Self::IndicatorDelta => "indicator_delta",
            Self::Frozen => "frozen",
        }
    }

    /// Parse canonical lowercase `snake_case` name for any [`ElementRole`] variant
    /// (see [`Self::as_str`] for the exact spelling of every variant, e.g. `"layer"`, `"point"`,
    /// `"line"`, `"bar"`, `"funnel_stage"`, `"box_body"`, `"cell"`, `"frozen"`).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "layer" => Self::Layer,
            "group" => Self::Group,
            "point" => Self::Point,
            "line" => Self::Line,
            "segment" => Self::Segment,
            "bracket" => Self::Bracket,
            "path" => Self::Path,
            "rectangle" => Self::Rectangle,
            "polygon" => Self::Polygon,
            "text" => Self::Text,
            "panel_tag" => Self::PanelTag,
            "path_text" => Self::PathText,
            "image" => Self::Image,
            "custom" => Self::Custom,
            "band" => Self::Band,
            "area" => Self::Area,
            "bin" => Self::Bin,
            "density_curve" => Self::DensityCurve,
            "density_fill" => Self::DensityFill,
            "rug" => Self::Rug,
            "event" => Self::Event,
            "timeline_span" => Self::TimelineSpan,
            "ellipse" => Self::Ellipse,
            "candle_body" => Self::CandleBody,
            "wick" => Self::Wick,
            "open_tick" => Self::OpenTick,
            "close_tick" => Self::CloseTick,
            "box_body" => Self::BoxBody,
            "whisker" => Self::Whisker,
            "whisker_cap" => Self::WhiskerCap,
            "median" => Self::Median,
            "middle_line" => Self::MiddleLine,
            "mean" => Self::Mean,
            "outlier" => Self::Outlier,
            "violin_body" => Self::ViolinBody,
            "inner_point" => Self::InnerPoint,
            "inner_stick" => Self::InnerStick,
            "quantile" => Self::Quantile,
            "extrema" => Self::Extrema,
            "raw_point" => Self::RawPoint,
            "strip_point" => Self::StripPoint,
            "bar" => Self::Bar,
            "funnel_stage" => Self::FunnelStage,
            "error_bar" => Self::ErrorBar,
            "error_cap" => Self::ErrorCap,
            "limit_marker" => Self::LimitMarker,
            "reference_line" => Self::ReferenceLine,
            "reference_band" => Self::ReferenceBand,
            "scale_bar" => Self::ScaleBar,
            "connector" => Self::Connector,
            "endpoint" => Self::Endpoint,
            "stem" => Self::Stem,
            "stem_head" => Self::StemHead,
            "fit_line" => Self::FitLine,
            "data_label" => Self::DataLabel,
            "status_label" => Self::StatusLabel,
            "missing_mark" => Self::MissingMark,
            "missing_row" => Self::MissingRow,
            "significance" => Self::Significance,
            "cell" => Self::Cell,
            "indicator_number" => Self::IndicatorNumber,
            "indicator_delta" => Self::IndicatorDelta,
            "frozen" => Self::Frozen,
            _ => return None,
        })
    }
}

/// Scientific side qualifier for distinct endpoints/bounds (`02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElementSide {
    /// Scientific lower side (e.g. lower whisker/bound).
    Lower,
    /// Scientific upper side (e.g. upper whisker/bound).
    Upper,
    /// Scientific left endpoint (e.g. dumbbell start).
    Left,
    /// Scientific right endpoint (e.g. dumbbell end).
    Right,
}

impl ElementSide {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lower => "lower",
            Self::Upper => "upper",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Parse canonical lowercase spelling: `"lower"`, `"upper"`, `"left"`, or `"right"`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "lower" => Self::Lower,
            "upper" => Self::Upper,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => return None,
        })
    }
}

/// Owning attachment domain of a declaration root (`02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ElementAttachment {
    /// Attached as a scientific layer inside a plot or drawing.
    Scientific,
    /// Attached as an explicit layout component.
    Component,
    /// Placed directly as panel content inside a canvas.
    Panel,
}

impl ElementAttachment {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scientific => "scientific",
            Self::Component => "component",
            Self::Panel => "panel",
        }
    }
}

/// Coarse geometry kind reported by declarations and `PickFrame` records (`02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GeometryKind {
    /// Point marker geometry.
    Point,
    /// Polyline geometry.
    Line,
    /// Single segment geometry.
    Segment,
    /// General curve/arc/compound path geometry.
    Path,
    /// Rectangle geometry.
    Rectangle,
    /// Filled polygon geometry (possibly with holes).
    Polygon,
    /// Text glyph geometry.
    Text,
    /// Raster or embedded image geometry.
    Image,
}

impl GeometryKind {
    /// Canonical lowercase spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Line => "line",
            Self::Segment => "segment",
            Self::Path => "path",
            Self::Rectangle => "rectangle",
            Self::Polygon => "polygon",
            Self::Text => "text",
            Self::Image => "image",
        }
    }
}

/// Active `0.4.0` scientific member key categories (`02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MemberKind {
    /// Matrix or heatmap cell `(row_key, column_key)`.
    Cell,
    /// Aggregated statistical group unit.
    Aggregate,
    /// One-dimensional histogram bin `(lower, upper)`.
    Bin,
    /// Explicit interval or band `(lower, upper)`.
    Interval,
    /// Explicit ranked logical index tuple.
    Index,
    /// Ordered adjacent endpoint pair `(start_key, end_key)`.
    Segment,
    /// Named or keyed path unit.
    Path,
    /// Waterfall stage key.
    Stage,
    /// Numeric quantile or guide level key.
    Level,
    /// Repeated mark ordinal for an integer frequency row or supplied bin/category key.
    Repeat,
}

impl MemberKind {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cell => "cell",
            Self::Aggregate => "aggregate",
            Self::Bin => "bin",
            Self::Interval => "interval",
            Self::Index => "index",
            Self::Segment => "segment",
            Self::Path => "path",
            Self::Stage => "stage",
            Self::Level => "level",
            Self::Repeat => "repeat",
        }
    }
}

/// Base scientific identity for a [`MemberKeyValue::Repeat`] mark.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RepeatBase {
    /// Explicit stable source row identity (`SourceRows`).
    RowId(usize),
    /// Another scientific member key (for example a supplied bin or index key).
    Member(Box<MemberKey>),
}

impl From<usize> for RepeatBase {
    fn from(id: usize) -> Self {
        Self::RowId(id)
    }
}

impl From<MemberKey> for RepeatBase {
    fn from(member: MemberKey) -> Self {
        Self::Member(Box::new(member))
    }
}

/// Typed payload stored inside a [`MemberKey`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MemberKeyValue {
    /// Heatmap/matrix cell `(row, column)`.
    Cell(RawKey, RawKey),
    /// Statistical aggregate group key.
    Aggregate(GroupKey),
    /// Histogram bin `(lower, upper)`.
    Bin(RawKey, RawKey),
    /// Explicit interval `(lower, upper)`.
    Interval(RawKey, RawKey),
    /// Explicit logical index tuple.
    Index(Vec<usize>),
    /// Ordered endpoint pair `(start, end)`.
    Segment(RawKey, RawKey),
    /// Keyed path.
    Path(RawKey),
    /// Waterfall stage.
    Stage(RawKey),
    /// Level / reference value.
    Level(RawKey),
    /// Repeated mark `(base, ordinal)` for integer frequency rows or supplied bin counts.
    Repeat(RepeatBase, usize),
}

/// Strongly typed scientific member key (`02`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MemberKey {
    value: MemberKeyValue,
    group: Option<GroupKey>,
}

impl MemberKey {
    /// Cell key `(row_key, column_key)`.
    pub fn cell(row_key: impl Into<RawKey>, column_key: impl Into<RawKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Cell(row_key.into(), column_key.into()),
            group: None,
        })
    }

    /// Aggregate summary unit key.
    pub fn aggregate(group_key: impl Into<GroupKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Aggregate(group_key.into()),
            group: None,
        })
    }

    /// One-dimensional bin key `(lower, upper)`. The two floating-point zeros
    /// identify the same numerical edge, independent of raw grouping keys.
    pub fn bin(lower: impl Into<RawKey>, upper: impl Into<RawKey>) -> Result<Self> {
        let edge = |key| match key {
            RawKey::Float(0.0) => RawKey::Float(0.0),
            other => other,
        };
        Ok(Self {
            value: MemberKeyValue::Bin(edge(lower.into()), edge(upper.into())),
            group: None,
        })
    }

    /// Explicit interval key `(lower, upper)`.
    pub fn interval(lower: impl Into<RawKey>, upper: impl Into<RawKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Interval(lower.into(), upper.into()),
            group: None,
        })
    }

    /// Explicit non-empty logical index key.
    pub fn index(indices: impl IntoIterator<Item = usize>) -> Result<Self> {
        let list: Vec<usize> = indices.into_iter().collect();
        if list.is_empty() {
            return Err(Error::Data(
                "MemberKey::index requires at least one axis index".into(),
            ));
        }
        Ok(Self {
            value: MemberKeyValue::Index(list),
            group: None,
        })
    }

    /// Ordered segment key `(start_key, end_key)`.
    pub fn segment(start_key: impl Into<RawKey>, end_key: impl Into<RawKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Segment(start_key.into(), end_key.into()),
            group: None,
        })
    }

    /// Path unit key.
    pub fn path(key: impl Into<RawKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Path(key.into()),
            group: None,
        })
    }

    /// Waterfall stage key.
    pub fn stage(key: impl Into<RawKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Stage(key.into()),
            group: None,
        })
    }

    /// Level key.
    pub fn level(key: impl Into<RawKey>) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Level(key.into()),
            group: None,
        })
    }

    /// Repeated mark key `(base, ordinal)` for integer frequency observations or supplied bin counts.
    pub fn repeat(base: impl Into<RepeatBase>, ordinal: usize) -> Result<Self> {
        Ok(Self {
            value: MemberKeyValue::Repeat(base.into(), ordinal),
            group: None,
        })
    }

    /// Attach an explicit owning group key qualifier.
    #[must_use]
    pub fn group(mut self, group_key: impl Into<GroupKey>) -> Self {
        self.group = Some(group_key.into());
        self
    }

    /// Category of this member key.
    #[must_use]
    pub const fn kind(&self) -> MemberKind {
        match self.value {
            MemberKeyValue::Cell(_, _) => MemberKind::Cell,
            MemberKeyValue::Aggregate(_) => MemberKind::Aggregate,
            MemberKeyValue::Bin(_, _) => MemberKind::Bin,
            MemberKeyValue::Interval(_, _) => MemberKind::Interval,
            MemberKeyValue::Index(_) => MemberKind::Index,
            MemberKeyValue::Segment(_, _) => MemberKind::Segment,
            MemberKeyValue::Path(_) => MemberKind::Path,
            MemberKeyValue::Stage(_) => MemberKind::Stage,
            MemberKeyValue::Level(_) => MemberKind::Level,
            MemberKeyValue::Repeat(_, _) => MemberKind::Repeat,
        }
    }

    /// Optional owning group key qualifier.
    #[must_use]
    pub const fn group_key(&self) -> Option<&GroupKey> {
        self.group.as_ref()
    }

    /// Borrow the typed key payload.
    #[must_use]
    pub const fn value(&self) -> &MemberKeyValue {
        &self.value
    }
}

/// Optional sub-declaration member restriction carried on an [`ElementRef`] (`02`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ElementSelection {
    /// Stable original `SourceRows` record identity.
    RowId(usize),
    /// Zero-based positional row slot (checked against the binding revision captured on the ref).
    RowSlot(usize),
    /// Original scientific group key.
    Group(GroupKey),
    /// Typed scientific member key.
    Member(MemberKey),
}

/// Sibling anchor used by [`LayerOrder::Before`] and [`LayerOrder::After`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerAnchor {
    /// Anchor identified by an explicit sibling [`ElementRef`].
    Ref(ElementRef),
    /// Root layer anchor identified by its [`LayerSlot`].
    Slot(LayerSlot),
}

impl From<ElementRef> for LayerAnchor {
    fn from(reference: ElementRef) -> Self {
        Self::Ref(reference)
    }
}

impl From<&ElementRef> for LayerAnchor {
    fn from(reference: &ElementRef) -> Self {
        Self::Ref(reference.clone())
    }
}

impl From<LayerSlot> for LayerAnchor {
    fn from(slot: LayerSlot) -> Self {
        Self::Slot(slot)
    }
}

/// Relative draw-order target for `move_elements` and `Overlay::order` (`02` / `B04`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LayerOrder {
    /// Place at the top (end) of the sibling draw order.
    #[default]
    Above,
    /// Place at the bottom (start) of the sibling draw order.
    Below,
    /// Place immediately behind (before) the anchored sibling.
    Before(LayerAnchor),
    /// Place immediately in front of (after) the anchored sibling.
    After(LayerAnchor),
}

impl LayerOrder {
    /// Place immediately before `anchor` (drawn behind it).
    #[must_use]
    pub fn before(anchor: impl Into<LayerAnchor>) -> Self {
        Self::Before(anchor.into())
    }

    /// Place immediately after `anchor` (drawn on top of it).
    #[must_use]
    pub fn after(anchor: impl Into<LayerAnchor>) -> Self {
        Self::After(anchor.into())
    }
}

/// Complete read-only enum of the 53 editable element fields.
///
/// Exact variant ordering is normative for [`ElementInfo::editable_fields`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ElementEditField {
    /// Point fill color or mapped `ColorChannel`.
    PointColor,
    /// Point size (radius in px or mapped size channel).
    PointSize,
    /// Point marker shape (`circle`, `square`, `diamond`, `triangle_up`,
    /// `triangle_down`, `plus`, `cross`, `asterisk`, `hollow_circle`,
    /// `hollow_square`, `hollow_triangle_up`, `hollow_diamond`, or custom `Path2D`).
    PointShape,
    /// Independent point opacity encoding (`AlphaEncoding`).
    PointAlpha,
    /// Full independent point outline `Stroke` (`Inherited` / `Disabled` / `Set`).
    PointOutline,
    /// Complete line/path `Stroke` (`Inherited` / `Disabled` / `Set`).
    Stroke,
    /// Line stroke color or mapped `ColorChannel`.
    LineColor,
    /// Line stroke width in CSS px or mapped width channel.
    LineWidth,
    /// Line dash pattern (`LinePattern`).
    LinePattern,
    /// Independent line opacity encoding.
    LineAlpha,
    /// Complete fill `Paint` (`Inherited` / `Disabled` / `Set`).
    Fill,
    /// Solid fill color or mapped `ColorChannel`.
    FillColor,
    /// Hatch fill pattern `Paint`.
    FillPattern,
    /// Independent fill opacity encoding.
    FillAlpha,
    /// Complete independent area/bar edge `Stroke`.
    Outline,
    /// Independent edge stroke color.
    EdgeColor,
    /// Independent edge stroke width in CSS px.
    EdgeWidth,
    /// Independent edge opacity encoding.
    EdgeAlpha,
    /// Text fill color.
    TextColor,
    /// Independent text opacity encoding.
    TextAlpha,
    /// Text font size in CSS px.
    FontSize,
    /// Fixed clockwise screen text rotation in degrees.
    Rotation,
    /// Hatch spacing in CSS px.
    HatchSpacing,
    /// Pure display visibility gate (preserves data, domain, and stats).
    Visible,
    /// Stroke end cap style.
    LineCap,
    /// Stroke corner join style.
    LineJoin,
    /// Stroke miter limit ratio (`>= 1`).
    MiterLimit,
    /// Closed-path interior fill rule (`nonzero` or `evenodd`).
    FillRule,
    /// Pass-major multi-pass `PathEffect` list (`03a`).
    PathEffects,
    /// Isolated group/element compositing opacity in `[0, 1]`.
    Opacity,
    /// W3C blend mode (`03`).
    Blend,
    /// Group isolation policy (`auto` or `isolate`).
    Isolation,
    /// Complete `TextTheme` style block.
    TextStyle,
    /// Ordered font-family stack.
    Family,
    /// Font weight (`normal`, `semibold`, `bold`).
    Weight,
    /// Text line-height multiplier.
    LineHeight,
    /// Complete `TextLayout` policy.
    TextLayout,
    /// Legacy `PointLayer` / `BarPointLayer` fixed RGBA color.
    PointLayerColor,
    /// Legacy `PointLayer` / `BarPointLayer` fixed radius in CSS px.
    PointLayerRadius,
    /// Legacy `PointLayer` fixed alpha coefficient.
    PointLayerAlpha,
    /// Significance annotation typography style.
    SignificanceMarkStyle,
    /// Bar entity width.
    BarWidth,
    /// Box/violin body width.
    BodyWidth,
    /// Open-path/segment/curve arrowhead style.
    Arrow,
    /// Bracket normal depth in CSS px.
    BracketDepthPx,
    /// Bracket normal offset in CSS px.
    BracketOffsetPx,
    /// Explicit authored `Text` content.
    Text,
    /// Text alignment/placement anchor.
    TextAnchor,
    /// Text pixel offset `(dx, dy)`.
    TextOffset,
    /// Complete `Transform2D` coordinate mapping.
    Transform,
    /// Anchored element placement anchor.
    PlacementAnchor,
    /// Anchored element placement offset `(dx, dy)` in CSS px.
    PlacementOffset,
    /// Visual clipping region (`DataClip`).
    Clip,
}

impl ElementEditField {
    /// All 53 editable element fields in canonical order.
    pub(crate) const ALL: [Self; 53] = [
        Self::PointColor,
        Self::PointSize,
        Self::PointShape,
        Self::PointAlpha,
        Self::PointOutline,
        Self::Stroke,
        Self::LineColor,
        Self::LineWidth,
        Self::LinePattern,
        Self::LineAlpha,
        Self::Fill,
        Self::FillColor,
        Self::FillPattern,
        Self::FillAlpha,
        Self::Outline,
        Self::EdgeColor,
        Self::EdgeWidth,
        Self::EdgeAlpha,
        Self::TextColor,
        Self::TextAlpha,
        Self::FontSize,
        Self::Rotation,
        Self::HatchSpacing,
        Self::Visible,
        Self::LineCap,
        Self::LineJoin,
        Self::MiterLimit,
        Self::FillRule,
        Self::PathEffects,
        Self::Opacity,
        Self::Blend,
        Self::Isolation,
        Self::TextStyle,
        Self::Family,
        Self::Weight,
        Self::LineHeight,
        Self::TextLayout,
        Self::PointLayerColor,
        Self::PointLayerRadius,
        Self::PointLayerAlpha,
        Self::SignificanceMarkStyle,
        Self::BarWidth,
        Self::BodyWidth,
        Self::Arrow,
        Self::BracketDepthPx,
        Self::BracketOffsetPx,
        Self::Text,
        Self::TextAnchor,
        Self::TextOffset,
        Self::Transform,
        Self::PlacementAnchor,
        Self::PlacementOffset,
        Self::Clip,
    ];

    /// Canonical lowercase snake_case spelling matching Python keyword names.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PointColor => "point_color",
            Self::PointSize => "point_size",
            Self::PointShape => "point_shape",
            Self::PointAlpha => "point_alpha",
            Self::PointOutline => "point_outline",
            Self::Stroke => "stroke",
            Self::LineColor => "line_color",
            Self::LineWidth => "line_width",
            Self::LinePattern => "line_pattern",
            Self::LineAlpha => "line_alpha",
            Self::Fill => "fill",
            Self::FillColor => "fill_color",
            Self::FillPattern => "fill_pattern",
            Self::FillAlpha => "fill_alpha",
            Self::Outline => "outline",
            Self::EdgeColor => "edge_color",
            Self::EdgeWidth => "edge_width",
            Self::EdgeAlpha => "edge_alpha",
            Self::TextColor => "text_color",
            Self::TextAlpha => "text_alpha",
            Self::FontSize => "font_size",
            Self::Rotation => "rotation",
            Self::HatchSpacing => "hatch_spacing",
            Self::Visible => "visible",
            Self::LineCap => "line_cap",
            Self::LineJoin => "line_join",
            Self::MiterLimit => "miter_limit",
            Self::FillRule => "fill_rule",
            Self::PathEffects => "path_effects",
            Self::Opacity => "opacity",
            Self::Blend => "blend",
            Self::Isolation => "isolation",
            Self::TextStyle => "text_style",
            Self::Family => "family",
            Self::Weight => "weight",
            Self::LineHeight => "line_height",
            Self::TextLayout => "text_layout",
            Self::PointLayerColor => "point_layer_color",
            Self::PointLayerRadius => "point_layer_radius",
            Self::PointLayerAlpha => "point_layer_alpha",
            Self::SignificanceMarkStyle => "significance_mark_style",
            Self::BarWidth => "bar_width",
            Self::BodyWidth => "body_width",
            Self::Arrow => "arrow",
            Self::BracketDepthPx => "bracket_depth_px",
            Self::BracketOffsetPx => "bracket_offset_px",
            Self::Text => "text",
            Self::TextAnchor => "text_anchor",
            Self::TextOffset => "text_offset",
            Self::Transform => "transform",
            Self::PlacementAnchor => "placement_anchor",
            Self::PlacementOffset => "placement_offset",
            Self::Clip => "clip",
        }
    }

    /// Sort rank in normative §2.3 order.
    pub(crate) fn rank(self) -> usize {
        Self::ALL
            .iter()
            .position(|&f| f == self)
            .expect("all ElementEditField variants listed")
    }

    /// Whether two distinct edit fields conflict when submitted in the same atomic batch.
    pub(crate) const fn conflicts_with(self, other: Self) -> bool {
        use ElementEditField::{
            EdgeColor, EdgeWidth, Family, Fill, FillColor, FillPattern, FontSize, HatchSpacing,
            LineCap, LineColor, LineHeight, LineJoin, LinePattern, LineWidth, MiterLimit, Outline,
            PlacementOffset, PointOutline, Rotation, Stroke, TextAnchor, TextColor, TextLayout,
            TextOffset, TextStyle, Transform, Weight,
        };
        let pair = (self, other);
        matches!(
            pair,
            (
                Stroke,
                LineColor | LineWidth | LinePattern | LineCap | LineJoin | MiterLimit
            ) | (
                LineColor | LineWidth | LinePattern | LineCap | LineJoin | MiterLimit,
                Stroke
            ) | (Outline | PointOutline, EdgeColor | EdgeWidth)
                | (EdgeColor | EdgeWidth, Outline | PointOutline)
                | (Fill, FillColor | FillPattern | HatchSpacing)
                | (FillColor | FillPattern | HatchSpacing, Fill)
                | (FillColor, FillPattern | HatchSpacing)
                | (FillPattern | HatchSpacing, FillColor)
                | (FillPattern, HatchSpacing)
                | (HatchSpacing, FillPattern)
                | (
                    TextStyle,
                    TextColor | FontSize | Family | Weight | LineHeight
                )
                | (
                    TextColor | FontSize | Family | Weight | LineHeight,
                    TextStyle
                )
                | (TextLayout, Rotation | TextAnchor | TextOffset)
                | (Rotation | TextAnchor | TextOffset, TextLayout)
                | (Transform, PlacementOffset)
                | (PlacementOffset, Transform)
        )
    }
}

/// Typed value payload for an [`ElementEdit`].
#[derive(Debug, Clone)]
pub(crate) enum ElementEditValue {
    Clear,
    ColorChannel(ColorChannel),
    Color(Color),
    Float(f64),
    SizeMapped(crate::NumericValues, SizeScale),
    WidthMapped(crate::NumericValues, WidthScale),
    U32(u32),
    Bool(bool),
    PointShape(PointShape),
    LinePattern(LinePattern),
    Alpha(AlphaEncoding),
    StrokeOverride(StyleOverride<Stroke>),
    PaintOverride(StyleOverride<Paint>),
    Paint(Paint),
    LineCap(LineCap),
    LineJoin(LineJoin),
    FillRule(FillRule),
    PathEffects(Vec<PathEffect>),
    Blend(BlendMode),
    Isolation(Isolation),
    TextStyle(TextTheme),
    Family(FontStack),
    Weight(TextWeight),
    TextLayout(TextLayout),
    SignificanceMarkStyle(SignificanceMarkStyle),
    Arrow(ArrowStyle),
    Text(Text),
    Anchor(Anchor),
    Offset((f64, f64)),
    Transform(Transform2D),
    Clip(DataClip),
}

/// One typed atomic property edit accepted by `Plot::edit_elements` (`02`).
///
/// Implements [`IntoIterator`] yielding itself so callers can pass either a single
/// `ElementEdit` or a sequence `[ElementEdit::..., ...]`.
#[derive(Debug, Clone)]
pub struct ElementEdit {
    pub(crate) field: ElementEditField,
    pub(crate) value: ElementEditValue,
}

impl IntoIterator for ElementEdit {
    type Item = Self;
    type IntoIter = std::iter::Once<Self>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self)
    }
}

fn check_positive(v: f64, label: &str) -> Result<f64> {
    if !v.is_finite() || v <= 0.0 {
        return Err(Error::Data(
            format!("{label} must be positive and finite; got {v}").into(),
        ));
    }
    Ok(v)
}

fn check_non_negative(v: f64, label: &str) -> Result<f64> {
    if !v.is_finite() || v < 0.0 {
        return Err(Error::Data(
            format!("{label} must be non-negative and finite; got {v}").into(),
        ));
    }
    Ok(v)
}

fn check_finite_offset(off: (f64, f64), label: &str) -> Result<(f64, f64)> {
    if !off.0.is_finite() || !off.1.is_finite() {
        return Err(Error::Data(format!("{label} must be finite").into()));
    }
    Ok(off)
}

impl ElementEdit {
    /// Inspect which [`ElementEditField`] this edit targets.
    #[must_use]
    pub const fn field(&self) -> ElementEditField {
        self.field
    }

    /// Clear any local directive for `field`, restoring inheritance from parent/theme.
    #[must_use]
    pub const fn clear(field: ElementEditField) -> Self {
        Self {
            field,
            value: ElementEditValue::Clear,
        }
    }

    /// Set or clear `point_color` using a [`ColorChannel`].
    ///
    /// Accepts [`ColorChannel`], `Some(ColorChannel)`, or `None` (clears the local override).
    #[must_use]
    pub fn point_color(value: impl Into<Option<ColorChannel>>) -> Self {
        match value.into() {
            Some(ch) => Self {
                field: ElementEditField::PointColor,
                value: ElementEditValue::ColorChannel(ch),
            },
            None => Self::clear(ElementEditField::PointColor),
        }
    }

    /// Set fixed RGBA `point_color`.
    #[must_use]
    pub fn point_color_fixed(color: Color) -> Self {
        Self::point_color(ColorChannel::fixed(color))
    }

    /// Set fixed non-negative `point_size` (CSS px radius).
    pub fn point_size(radius_px: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::PointSize,
            value: ElementEditValue::Float(check_non_negative(radius_px, "point_size")?),
        })
    }

    /// Set mapped `point_size` channel.
    #[must_use]
    pub fn point_size_mapped(values: crate::NumericValues, scale: SizeScale) -> Self {
        Self {
            field: ElementEditField::PointSize,
            value: ElementEditValue::SizeMapped(values, scale),
        }
    }

    /// Set or clear `point_shape`.
    ///
    /// Accepts [`PointShape`], `Some(PointShape)`, or `None` (clears the local override).
    #[must_use]
    pub fn point_shape(shape: impl Into<Option<PointShape>>) -> Self {
        match shape.into() {
            Some(s) => Self {
                field: ElementEditField::PointShape,
                value: ElementEditValue::PointShape(s),
            },
            None => Self::clear(ElementEditField::PointShape),
        }
    }

    /// Set or clear `point_alpha`.
    ///
    /// Accepts [`AlphaEncoding`], `Some(AlphaEncoding)`, or `None` (clears the local override).
    #[must_use]
    pub fn point_alpha(alpha: impl Into<Option<AlphaEncoding>>) -> Self {
        match alpha.into() {
            Some(a) => Self {
                field: ElementEditField::PointAlpha,
                value: ElementEditValue::Alpha(a),
            },
            None => Self::clear(ElementEditField::PointAlpha),
        }
    }

    /// Set, disable (`StyleOverride::Disabled`), or clear (`StyleOverride::Inherited`) `point_outline`.
    ///
    /// Accepts [`Stroke`] or [`StyleOverride<Stroke>`].
    #[must_use]
    pub fn point_outline(stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        Self {
            field: ElementEditField::PointOutline,
            value: ElementEditValue::StrokeOverride(stroke.into()),
        }
    }

    /// Set, disable, or clear complete `stroke`.
    ///
    /// Accepts [`Stroke`] or [`StyleOverride<Stroke>`].
    #[must_use]
    pub fn stroke(stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        Self {
            field: ElementEditField::Stroke,
            value: ElementEditValue::StrokeOverride(stroke.into()),
        }
    }

    /// Set or clear `line_color`.
    ///
    /// Accepts [`ColorChannel`], `Some(ColorChannel)`, or `None` (clears the local override).
    #[must_use]
    pub fn line_color(color: impl Into<Option<ColorChannel>>) -> Self {
        match color.into() {
            Some(c) => Self {
                field: ElementEditField::LineColor,
                value: ElementEditValue::ColorChannel(c),
            },
            None => Self::clear(ElementEditField::LineColor),
        }
    }

    /// Set fixed positive `line_width` in CSS px.
    pub fn line_width(width_px: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::LineWidth,
            value: ElementEditValue::Float(check_positive(width_px, "line_width")?),
        })
    }

    /// Set mapped `line_width` channel.
    #[must_use]
    pub fn line_width_mapped(values: crate::NumericValues, scale: WidthScale) -> Self {
        Self {
            field: ElementEditField::LineWidth,
            value: ElementEditValue::WidthMapped(values, scale),
        }
    }

    /// Set or clear `line_pattern`.
    ///
    /// Accepts [`LinePattern`], `Some(LinePattern)`, or `None` (clears the local override).
    #[must_use]
    pub fn line_pattern(pattern: impl Into<Option<LinePattern>>) -> Self {
        match pattern.into() {
            Some(p) => Self {
                field: ElementEditField::LinePattern,
                value: ElementEditValue::LinePattern(p),
            },
            None => Self::clear(ElementEditField::LinePattern),
        }
    }

    /// Set or clear `line_alpha`.
    ///
    /// Accepts [`AlphaEncoding`], `Some(AlphaEncoding)`, or `None` (clears the local override).
    #[must_use]
    pub fn line_alpha(alpha: impl Into<Option<AlphaEncoding>>) -> Self {
        match alpha.into() {
            Some(a) => Self {
                field: ElementEditField::LineAlpha,
                value: ElementEditValue::Alpha(a),
            },
            None => Self::clear(ElementEditField::LineAlpha),
        }
    }

    /// Set, disable, or clear complete `fill`.
    ///
    /// Accepts [`Paint`] or [`StyleOverride<Paint>`].
    #[must_use]
    pub fn fill(paint: impl Into<StyleOverride<Paint>>) -> Self {
        Self {
            field: ElementEditField::Fill,
            value: ElementEditValue::PaintOverride(paint.into()),
        }
    }

    /// Set or clear `fill_color`.
    ///
    /// Accepts [`ColorChannel`], `Some(ColorChannel)`, or `None` (clears the local override).
    #[must_use]
    pub fn fill_color(color: impl Into<Option<ColorChannel>>) -> Self {
        match color.into() {
            Some(c) => Self {
                field: ElementEditField::FillColor,
                value: ElementEditValue::ColorChannel(c),
            },
            None => Self::clear(ElementEditField::FillColor),
        }
    }

    /// Set or clear hatch/tile `fill_pattern`.
    ///
    /// Accepts [`Paint`], `Some(Paint)`, or `None` (clears the local override).
    #[must_use]
    pub fn fill_pattern(pattern: impl Into<Option<Paint>>) -> Self {
        match pattern.into() {
            Some(p) => Self {
                field: ElementEditField::FillPattern,
                value: ElementEditValue::Paint(p),
            },
            None => Self::clear(ElementEditField::FillPattern),
        }
    }

    /// Set or clear `fill_alpha`.
    ///
    /// Accepts [`AlphaEncoding`], `Some(AlphaEncoding)`, or `None` (clears the local override).
    #[must_use]
    pub fn fill_alpha(alpha: impl Into<Option<AlphaEncoding>>) -> Self {
        match alpha.into() {
            Some(a) => Self {
                field: ElementEditField::FillAlpha,
                value: ElementEditValue::Alpha(a),
            },
            None => Self::clear(ElementEditField::FillAlpha),
        }
    }

    /// Set, disable, or clear complete `outline`.
    ///
    /// Accepts [`Stroke`] or [`StyleOverride<Stroke>`].
    #[must_use]
    pub fn outline(stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        Self {
            field: ElementEditField::Outline,
            value: ElementEditValue::StrokeOverride(stroke.into()),
        }
    }

    /// Set or clear `edge_color`.
    ///
    /// Accepts [`ColorChannel`], `Some(ColorChannel)`, or `None` (clears the local override).
    #[must_use]
    pub fn edge_color(color: impl Into<Option<ColorChannel>>) -> Self {
        match color.into() {
            Some(c) => Self {
                field: ElementEditField::EdgeColor,
                value: ElementEditValue::ColorChannel(c),
            },
            None => Self::clear(ElementEditField::EdgeColor),
        }
    }

    /// Set fixed positive `edge_width` in CSS px.
    pub fn edge_width(width_px: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::EdgeWidth,
            value: ElementEditValue::Float(check_positive(width_px, "edge_width")?),
        })
    }

    /// Set or clear `edge_alpha`.
    ///
    /// Accepts [`AlphaEncoding`], `Some(AlphaEncoding)`, or `None` (clears the local override).
    #[must_use]
    pub fn edge_alpha(alpha: impl Into<Option<AlphaEncoding>>) -> Self {
        match alpha.into() {
            Some(a) => Self {
                field: ElementEditField::EdgeAlpha,
                value: ElementEditValue::Alpha(a),
            },
            None => Self::clear(ElementEditField::EdgeAlpha),
        }
    }

    /// Set or clear `text_color`.
    ///
    /// Accepts [`ColorChannel`], `Some(ColorChannel)`, or `None` (clears the local override).
    #[must_use]
    pub fn text_color(color: impl Into<Option<ColorChannel>>) -> Self {
        match color.into() {
            Some(c) => Self {
                field: ElementEditField::TextColor,
                value: ElementEditValue::ColorChannel(c),
            },
            None => Self::clear(ElementEditField::TextColor),
        }
    }

    /// Set or clear `text_alpha`.
    ///
    /// Accepts [`AlphaEncoding`], `Some(AlphaEncoding)`, or `None` (clears the local override).
    #[must_use]
    pub fn text_alpha(alpha: impl Into<Option<AlphaEncoding>>) -> Self {
        match alpha.into() {
            Some(a) => Self {
                field: ElementEditField::TextAlpha,
                value: ElementEditValue::Alpha(a),
            },
            None => Self::clear(ElementEditField::TextAlpha),
        }
    }

    /// Set positive `font_size` in CSS px.
    pub fn font_size(size_px: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::FontSize,
            value: ElementEditValue::Float(check_positive(size_px, "font_size")?),
        })
    }

    /// Set finite `rotation` in degrees, normalized to `[-180, 180)`.
    pub fn rotation(degrees: f64) -> Result<Self> {
        if !degrees.is_finite() {
            return Err(Error::Data("rotation must be finite".into()));
        }
        let mut norm = (degrees + 180.0).rem_euclid(360.0) - 180.0;
        if norm == 0.0 {
            norm = 0.0;
        }
        Ok(Self {
            field: ElementEditField::Rotation,
            value: ElementEditValue::Float(norm),
        })
    }

    /// Set positive `hatch_spacing` in CSS px.
    pub fn hatch_spacing(spacing_px: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::HatchSpacing,
            value: ElementEditValue::Float(check_positive(spacing_px, "hatch_spacing")?),
        })
    }

    /// Set pure display `visible` gate.
    #[must_use]
    pub const fn visible(visible: bool) -> Self {
        Self {
            field: ElementEditField::Visible,
            value: ElementEditValue::Bool(visible),
        }
    }

    /// Set `line_cap`.
    #[must_use]
    pub const fn line_cap(cap: LineCap) -> Self {
        Self {
            field: ElementEditField::LineCap,
            value: ElementEditValue::LineCap(cap),
        }
    }

    /// Set `line_join`.
    #[must_use]
    pub const fn line_join(join: LineJoin) -> Self {
        Self {
            field: ElementEditField::LineJoin,
            value: ElementEditValue::LineJoin(join),
        }
    }

    /// Set `miter_limit` (`>= 1.0`).
    pub fn miter_limit(limit: f64) -> Result<Self> {
        if !limit.is_finite() || limit < 1.0 {
            return Err(Error::Data(
                format!("miter_limit must be finite and >= 1; got {limit}").into(),
            ));
        }
        Ok(Self {
            field: ElementEditField::MiterLimit,
            value: ElementEditValue::Float(limit),
        })
    }

    /// Set `fill_rule`.
    #[must_use]
    pub const fn fill_rule(rule: FillRule) -> Self {
        Self {
            field: ElementEditField::FillRule,
            value: ElementEditValue::FillRule(rule),
        }
    }

    /// Set `path_effects` (empty clears to inherited).
    #[must_use]
    pub fn path_effects(effects: impl IntoIterator<Item = PathEffect>) -> Self {
        let list: Vec<PathEffect> = effects.into_iter().collect();
        if list.is_empty() {
            Self::clear(ElementEditField::PathEffects)
        } else {
            Self {
                field: ElementEditField::PathEffects,
                value: ElementEditValue::PathEffects(list),
            }
        }
    }

    /// Set isolated compositing `opacity` in `[0, 1]`.
    pub fn opacity(opacity: f64) -> Result<Self> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(Error::Data(
                format!("opacity must be finite within [0, 1]; got {opacity}").into(),
            ));
        }
        Ok(Self {
            field: ElementEditField::Opacity,
            value: ElementEditValue::Float(opacity),
        })
    }

    /// Set W3C `blend` mode.
    #[must_use]
    pub const fn blend(mode: BlendMode) -> Self {
        Self {
            field: ElementEditField::Blend,
            value: ElementEditValue::Blend(mode),
        }
    }

    /// Set group `isolation`.
    #[must_use]
    pub const fn isolation(isolation: Isolation) -> Self {
        Self {
            field: ElementEditField::Isolation,
            value: ElementEditValue::Isolation(isolation),
        }
    }

    /// Set complete `text_style`.
    #[must_use]
    pub fn text_style(style: TextTheme) -> Self {
        Self {
            field: ElementEditField::TextStyle,
            value: ElementEditValue::TextStyle(style),
        }
    }

    /// Set font `family` stack.
    #[must_use]
    pub fn family(stack: FontStack) -> Self {
        Self {
            field: ElementEditField::Family,
            value: ElementEditValue::Family(stack),
        }
    }

    /// Set text `weight`.
    #[must_use]
    pub const fn weight(weight: TextWeight) -> Self {
        Self {
            field: ElementEditField::Weight,
            value: ElementEditValue::Weight(weight),
        }
    }

    /// Set positive `line_height`.
    pub fn line_height(height: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::LineHeight,
            value: ElementEditValue::Float(check_positive(height, "line_height")?),
        })
    }

    /// Set complete `text_layout`.
    #[must_use]
    pub fn text_layout(layout: TextLayout) -> Self {
        Self {
            field: ElementEditField::TextLayout,
            value: ElementEditValue::TextLayout(layout),
        }
    }

    /// Set legacy `point_layer_color`.
    #[must_use]
    pub const fn point_layer_color(color: Color) -> Self {
        Self {
            field: ElementEditField::PointLayerColor,
            value: ElementEditValue::Color(color),
        }
    }

    /// Set legacy `point_layer_radius` (positive px).
    pub fn point_layer_radius(radius: u32) -> Result<Self> {
        if radius == 0 {
            return Err(Error::Data("point_layer_radius must be positive".into()));
        }
        Ok(Self {
            field: ElementEditField::PointLayerRadius,
            value: ElementEditValue::U32(radius),
        })
    }

    /// Set legacy `point_layer_alpha` in `[0, 1]`.
    pub fn point_layer_alpha(alpha: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::PointLayerAlpha,
            value: ElementEditValue::Float(crate::alpha::validated_alpha(alpha)?),
        })
    }

    /// Set `significance_mark_style`.
    #[must_use]
    pub fn significance_mark_style(style: SignificanceMarkStyle) -> Self {
        Self {
            field: ElementEditField::SignificanceMarkStyle,
            value: ElementEditValue::SignificanceMarkStyle(style),
        }
    }

    /// Set positive `bar_width`.
    pub fn bar_width(width: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::BarWidth,
            value: ElementEditValue::Float(check_positive(width, "bar_width")?),
        })
    }

    /// Set positive `body_width`.
    pub fn body_width(width: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::BodyWidth,
            value: ElementEditValue::Float(check_positive(width, "body_width")?),
        })
    }

    /// Set `arrow` style.
    #[must_use]
    pub const fn arrow(arrow: ArrowStyle) -> Self {
        Self {
            field: ElementEditField::Arrow,
            value: ElementEditValue::Arrow(arrow),
        }
    }

    /// Set `bracket_depth_px`.
    pub fn bracket_depth_px(depth: f64) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::BracketDepthPx,
            value: ElementEditValue::Float(check_positive(depth, "bracket_depth_px")?),
        })
    }

    /// Set signed finite `bracket_offset_px`.
    pub fn bracket_offset_px(offset: f64) -> Result<Self> {
        if !offset.is_finite() {
            return Err(Error::Data(
                format!("bracket_offset_px must be finite; got {offset}").into(),
            ));
        }
        Ok(Self {
            field: ElementEditField::BracketOffsetPx,
            value: ElementEditValue::Float(offset),
        })
    }

    /// Set authored `text`.
    #[must_use]
    pub fn text(text: impl Into<Text>) -> Self {
        Self {
            field: ElementEditField::Text,
            value: ElementEditValue::Text(text.into()),
        }
    }

    /// Set `text_anchor`.
    #[must_use]
    pub const fn text_anchor(anchor: Anchor) -> Self {
        Self {
            field: ElementEditField::TextAnchor,
            value: ElementEditValue::Anchor(anchor),
        }
    }

    /// Set `text_offset` in CSS px.
    pub fn text_offset(offset: (f64, f64)) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::TextOffset,
            value: ElementEditValue::Offset(check_finite_offset(offset, "text_offset")?),
        })
    }

    /// Set complete `transform`.
    #[must_use]
    pub fn transform(transform: Transform2D) -> Self {
        Self {
            field: ElementEditField::Transform,
            value: ElementEditValue::Transform(transform),
        }
    }

    /// Set `placement_anchor`.
    #[must_use]
    pub const fn placement_anchor(anchor: Anchor) -> Self {
        Self {
            field: ElementEditField::PlacementAnchor,
            value: ElementEditValue::Anchor(anchor),
        }
    }

    /// Set `placement_offset` in CSS px.
    pub fn placement_offset(offset: (f64, f64)) -> Result<Self> {
        Ok(Self {
            field: ElementEditField::PlacementOffset,
            value: ElementEditValue::Offset(check_finite_offset(offset, "placement_offset")?),
        })
    }

    /// Set visual `clip`.
    #[must_use]
    pub fn clip(clip: DataClip) -> Self {
        Self {
            field: ElementEditField::Clip,
            value: ElementEditValue::Clip(clip),
        }
    }
}

/// Key addressing a local role, member, or facet-occurrence override on `PlotDescription`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct OverrideKey {
    pub(crate) instance: InstanceId,
    pub(crate) occurrence: Option<PanelPath>,
    pub(crate) selection: Option<ElementSelection>,
}

/// Local sparse property record stored for one declaration or member override.
#[derive(Debug, Clone, Default)]
pub(crate) struct LocalEditRecord {
    pub(crate) point_color: Option<ColorChannel>,
    pub(crate) point_size: Option<f64>,
    pub(crate) point_size_mapped: Option<(crate::NumericValues, SizeScale)>,
    pub(crate) point_shape: Option<PointShape>,
    pub(crate) point_alpha: Option<AlphaEncoding>,
    pub(crate) point_outline: StyleOverride<Stroke>,
    pub(crate) stroke: StyleOverride<Stroke>,
    pub(crate) line_color: Option<ColorChannel>,
    pub(crate) line_width: Option<f64>,
    pub(crate) line_width_mapped: Option<(crate::NumericValues, WidthScale)>,
    pub(crate) line_pattern: Option<LinePattern>,
    pub(crate) line_alpha: Option<AlphaEncoding>,
    pub(crate) fill: StyleOverride<Paint>,
    pub(crate) fill_color: Option<ColorChannel>,
    pub(crate) fill_pattern: Option<Paint>,
    pub(crate) fill_alpha: Option<AlphaEncoding>,
    pub(crate) outline: StyleOverride<Stroke>,
    pub(crate) edge_color: Option<ColorChannel>,
    pub(crate) edge_width: Option<f64>,
    pub(crate) edge_alpha: Option<AlphaEncoding>,
    pub(crate) text_color: Option<ColorChannel>,
    pub(crate) text_alpha: Option<AlphaEncoding>,
    pub(crate) font_size: Option<f64>,
    pub(crate) rotation: Option<f64>,
    pub(crate) hatch_spacing: Option<f64>,
    pub(crate) visible: Option<bool>,
    pub(crate) line_cap: Option<LineCap>,
    pub(crate) line_join: Option<LineJoin>,
    pub(crate) miter_limit: Option<f64>,
    pub(crate) fill_rule: Option<FillRule>,
    pub(crate) path_effects: Option<Vec<PathEffect>>,
    pub(crate) opacity: Option<f64>,
    pub(crate) blend: Option<BlendMode>,
    pub(crate) isolation: Option<Isolation>,
    pub(crate) text_style: Option<TextTheme>,
    pub(crate) family: Option<FontStack>,
    pub(crate) weight: Option<TextWeight>,
    pub(crate) line_height: Option<f64>,
    pub(crate) text_layout: Option<TextLayout>,
    pub(crate) point_layer_color: Option<Color>,
    pub(crate) point_layer_radius: Option<u32>,
    pub(crate) point_layer_alpha: Option<f64>,
    pub(crate) significance_mark_style: Option<SignificanceMarkStyle>,
    pub(crate) bar_width: Option<f64>,
    pub(crate) body_width: Option<f64>,
    pub(crate) arrow: Option<ArrowStyle>,
    pub(crate) bracket_depth_px: Option<f64>,
    pub(crate) bracket_offset_px: Option<f64>,
    pub(crate) text: Option<Text>,
    pub(crate) text_anchor: Option<Anchor>,
    pub(crate) text_offset: Option<(f64, f64)>,
    pub(crate) transform: Option<Transform2D>,
    pub(crate) placement_anchor: Option<Anchor>,
    pub(crate) placement_offset: Option<(f64, f64)>,
    pub(crate) clip: Option<DataClip>,
}

impl LocalEditRecord {
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches all 53 ElementEditField local directives with exact clear/replace rules"
    )]
    pub(crate) fn apply(&mut self, edit: &ElementEdit) {
        use ElementEditField as F;
        use ElementEditValue as V;
        match (edit.field, &edit.value) {
            (F::PointColor, V::Clear) => self.point_color = None,
            (F::PointColor, V::ColorChannel(c)) => self.point_color = Some(c.clone()),
            (F::PointSize, V::Clear) => {
                self.point_size = None;
                self.point_size_mapped = None;
            }
            (F::PointSize, V::Float(v)) => {
                self.point_size = Some(*v);
                self.point_size_mapped = None;
            }
            (F::PointSize, V::SizeMapped(vals, sc)) => {
                self.point_size = None;
                self.point_size_mapped = Some((vals.clone(), sc.clone()));
            }
            (F::PointShape, V::Clear) => self.point_shape = None,
            (F::PointShape, V::PointShape(s)) => self.point_shape = Some(s.clone()),
            (F::PointAlpha, V::Clear) => self.point_alpha = None,
            (F::PointAlpha, V::Alpha(a)) => {
                self.point_alpha = if a.is_theme() { None } else { Some(a.clone()) };
            }
            (F::PointOutline, V::Clear) => {
                self.point_outline = StyleOverride::Inherited;
                self.edge_color = None;
                self.edge_width = None;
            }
            (F::PointOutline, V::StrokeOverride(s)) => {
                self.point_outline = s.clone();
                self.edge_color = None;
                self.edge_width = None;
            }
            (F::Stroke, V::Clear) => {
                self.stroke = StyleOverride::Inherited;
                self.clear_stroke_subfields();
            }
            (F::Stroke, V::StrokeOverride(s)) => {
                self.stroke = s.clone();
                self.clear_stroke_subfields();
            }
            (F::LineColor, V::Clear) => self.line_color = None,
            (F::LineColor, V::ColorChannel(c)) => self.line_color = Some(c.clone()),
            (F::LineWidth, V::Clear) => {
                self.line_width = None;
                self.line_width_mapped = None;
            }
            (F::LineWidth, V::Float(v)) => {
                self.line_width = Some(*v);
                self.line_width_mapped = None;
            }
            (F::LineWidth, V::WidthMapped(vals, sc)) => {
                self.line_width = None;
                self.line_width_mapped = Some((vals.clone(), sc.clone()));
            }
            (F::LinePattern, V::Clear) => self.line_pattern = None,
            (F::LinePattern, V::LinePattern(p)) => self.line_pattern = Some(p.clone()),
            (F::LineAlpha, V::Clear) => self.line_alpha = None,
            (F::LineAlpha, V::Alpha(a)) => {
                self.line_alpha = if a.is_theme() { None } else { Some(a.clone()) };
            }
            (F::Fill, V::Clear) => {
                self.fill = StyleOverride::Inherited;
                self.fill_color = None;
                self.fill_pattern = None;
                self.hatch_spacing = None;
            }
            (F::Fill, V::PaintOverride(p)) => {
                self.fill = p.clone();
                self.fill_color = None;
                self.fill_pattern = None;
                self.hatch_spacing = None;
            }
            (F::FillColor, V::Clear) => self.fill_color = None,
            (F::FillColor, V::ColorChannel(c)) => {
                self.fill_color = Some(c.clone());
                self.fill_pattern = None;
                self.hatch_spacing = None;
            }
            (F::FillPattern, V::Clear) => {
                self.fill_pattern = None;
                self.hatch_spacing = None;
            }
            (F::FillPattern, V::Paint(p)) => {
                self.fill_pattern = Some(p.clone());
                self.fill_color = None;
                self.hatch_spacing = None;
            }
            (F::FillAlpha, V::Clear) => self.fill_alpha = None,
            (F::FillAlpha, V::Alpha(a)) => {
                self.fill_alpha = if a.is_theme() { None } else { Some(a.clone()) };
            }
            (F::Outline, V::Clear) => {
                self.outline = StyleOverride::Inherited;
                self.edge_color = None;
                self.edge_width = None;
            }
            (F::Outline, V::StrokeOverride(s)) => {
                self.outline = s.clone();
                self.edge_color = None;
                self.edge_width = None;
            }
            (F::EdgeColor, V::Clear) => self.edge_color = None,
            (F::EdgeColor, V::ColorChannel(c)) => self.edge_color = Some(c.clone()),
            (F::EdgeWidth, V::Clear) => self.edge_width = None,
            (F::EdgeWidth, V::Float(v)) => self.edge_width = Some(*v),
            (F::EdgeAlpha, V::Clear) => self.edge_alpha = None,
            (F::EdgeAlpha, V::Alpha(a)) => {
                self.edge_alpha = if a.is_theme() { None } else { Some(a.clone()) };
            }
            (F::TextColor, V::Clear) => self.text_color = None,
            (F::TextColor, V::ColorChannel(c)) => self.text_color = Some(c.clone()),
            (F::TextAlpha, V::Clear) => self.text_alpha = None,
            (F::TextAlpha, V::Alpha(a)) => {
                self.text_alpha = if a.is_theme() { None } else { Some(a.clone()) };
            }
            (F::FontSize, V::Clear) => self.font_size = None,
            (F::FontSize, V::Float(v)) => self.font_size = Some(*v),
            (F::Rotation, V::Clear) => self.rotation = None,
            (F::Rotation, V::Float(v)) => self.rotation = Some(*v),
            (F::HatchSpacing, V::Clear) => self.hatch_spacing = None,
            (F::HatchSpacing, V::Float(v)) => self.hatch_spacing = Some(*v),
            (F::Visible, V::Clear) => self.visible = None,
            (F::Visible, V::Bool(v)) => self.visible = Some(*v),
            (F::LineCap, V::Clear) => self.line_cap = None,
            (F::LineCap, V::LineCap(c)) => self.line_cap = Some(*c),
            (F::LineJoin, V::Clear) => self.line_join = None,
            (F::LineJoin, V::LineJoin(j)) => self.line_join = Some(*j),
            (F::MiterLimit, V::Clear) => self.miter_limit = None,
            (F::MiterLimit, V::Float(v)) => self.miter_limit = Some(*v),
            (F::FillRule, V::Clear) => self.fill_rule = None,
            (F::FillRule, V::FillRule(r)) => self.fill_rule = Some(*r),
            (F::PathEffects, V::Clear) => self.path_effects = None,
            (F::PathEffects, V::PathEffects(list)) => {
                self.path_effects = (!list.is_empty()).then(|| list.clone());
            }
            (F::Opacity, V::Clear) => self.opacity = None,
            (F::Opacity, V::Float(v)) => self.opacity = Some(*v),
            (F::Blend, V::Clear) => self.blend = None,
            (F::Blend, V::Blend(b)) => self.blend = Some(*b),
            (F::Isolation, V::Clear) => self.isolation = None,
            (F::Isolation, V::Isolation(i)) => self.isolation = Some(*i),
            (F::TextStyle, V::Clear) => {
                self.text_style = None;
                self.text_color = None;
                self.font_size = None;
                self.family = None;
                self.weight = None;
                self.line_height = None;
            }
            (F::TextStyle, V::TextStyle(s)) => {
                self.text_style = Some(s.clone());
                self.text_color = None;
                self.font_size = None;
                self.family = None;
                self.weight = None;
                self.line_height = None;
            }
            (F::Family, V::Clear) => self.family = None,
            (F::Family, V::Family(f)) => self.family = Some(f.clone()),
            (F::Weight, V::Clear) => self.weight = None,
            (F::Weight, V::Weight(w)) => self.weight = Some(*w),
            (F::LineHeight, V::Clear) => self.line_height = None,
            (F::LineHeight, V::Float(v)) => self.line_height = Some(*v),
            (F::TextLayout, V::Clear) => {
                self.text_layout = None;
                self.rotation = None;
                self.text_anchor = None;
                self.text_offset = None;
            }
            (F::TextLayout, V::TextLayout(l)) => {
                self.text_layout = Some(l.clone());
                self.rotation = None;
                self.text_anchor = None;
                self.text_offset = None;
            }
            (F::PointLayerColor, V::Clear) => self.point_layer_color = None,
            (F::PointLayerColor, V::Color(c)) => self.point_layer_color = Some(*c),
            (F::PointLayerRadius, V::Clear) => self.point_layer_radius = None,
            (F::PointLayerRadius, V::U32(r)) => self.point_layer_radius = Some(*r),
            (F::PointLayerAlpha, V::Clear) => self.point_layer_alpha = None,
            (F::PointLayerAlpha, V::Float(a)) => self.point_layer_alpha = Some(*a),
            (F::SignificanceMarkStyle, V::Clear) => self.significance_mark_style = None,
            (F::SignificanceMarkStyle, V::SignificanceMarkStyle(s)) => {
                self.significance_mark_style = Some(*s);
            }
            (F::BarWidth, V::Clear) => self.bar_width = None,
            (F::BarWidth, V::Float(v)) => self.bar_width = Some(*v),
            (F::BodyWidth, V::Clear) => self.body_width = None,
            (F::BodyWidth, V::Float(v)) => self.body_width = Some(*v),
            (F::Arrow, V::Clear) => self.arrow = None,
            (F::Arrow, V::Arrow(a)) => self.arrow = Some(*a),
            (F::BracketDepthPx, V::Clear) => self.bracket_depth_px = None,
            (F::BracketDepthPx, V::Float(v)) => self.bracket_depth_px = Some(*v),
            (F::BracketOffsetPx, V::Clear) => self.bracket_offset_px = None,
            (F::BracketOffsetPx, V::Float(v)) => self.bracket_offset_px = Some(*v),
            (F::Text, V::Clear) => self.text = None,
            (F::Text, V::Text(t)) => {
                if let Some(style) = t.get_style() {
                    self.apply(&ElementEdit::text_style(style.clone()));
                }
                if let Some(layout) = t.get_layout() {
                    self.apply(&ElementEdit::text_layout(layout.clone()));
                }
                self.text = Some(t.clone());
            }
            (F::TextAnchor, V::Clear) => self.text_anchor = None,
            (F::TextAnchor, V::Anchor(a)) => self.text_anchor = Some(*a),
            (F::TextOffset, V::Clear) => self.text_offset = None,
            (F::TextOffset, V::Offset(o)) => self.text_offset = Some(*o),
            (F::Transform, V::Clear) => {
                self.transform = None;
                self.placement_offset = None;
            }
            (F::Transform, V::Transform(t)) => {
                self.transform = Some(t.clone());
                self.placement_offset = None;
            }
            (F::PlacementAnchor, V::Clear) => self.placement_anchor = None,
            (F::PlacementAnchor, V::Anchor(a)) => self.placement_anchor = Some(*a),
            (F::PlacementOffset, V::Clear) => self.placement_offset = None,
            (F::PlacementOffset, V::Offset(o)) => self.placement_offset = Some(*o),
            (F::Clip, V::Clear) => self.clip = None,
            (F::Clip, V::Clip(c)) => self.clip = Some(c.clone()),
            _ => {}
        }
    }

    fn clear_stroke_subfields(&mut self) {
        self.line_color = None;
        self.line_width = None;
        self.line_width_mapped = None;
        self.line_pattern = None;
        self.line_cap = None;
        self.line_join = None;
        self.miter_limit = None;
    }

    /// True when no local directive is set in this sparse record.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.point_color.is_none()
            && self.point_size.is_none()
            && self.point_size_mapped.is_none()
            && self.point_shape.is_none()
            && self.point_alpha.is_none()
            && matches!(self.point_outline, StyleOverride::Inherited)
            && matches!(self.stroke, StyleOverride::Inherited)
            && self.line_color.is_none()
            && self.line_width.is_none()
            && self.line_width_mapped.is_none()
            && self.line_pattern.is_none()
            && self.line_alpha.is_none()
            && matches!(self.fill, StyleOverride::Inherited)
            && self.fill_color.is_none()
            && self.fill_pattern.is_none()
            && self.fill_alpha.is_none()
            && matches!(self.outline, StyleOverride::Inherited)
            && self.edge_color.is_none()
            && self.edge_width.is_none()
            && self.edge_alpha.is_none()
            && self.text_color.is_none()
            && self.text_alpha.is_none()
            && self.font_size.is_none()
            && self.rotation.is_none()
            && self.hatch_spacing.is_none()
            && self.visible.is_none()
            && self.line_cap.is_none()
            && self.line_join.is_none()
            && self.miter_limit.is_none()
            && self.fill_rule.is_none()
            && self.path_effects.is_none()
            && self.opacity.is_none()
            && self.blend.is_none()
            && self.isolation.is_none()
            && self.text_style.is_none()
            && self.family.is_none()
            && self.weight.is_none()
            && self.line_height.is_none()
            && self.text_layout.is_none()
            && self.point_layer_color.is_none()
            && self.point_layer_radius.is_none()
            && self.point_layer_alpha.is_none()
            && self.significance_mark_style.is_none()
            && self.bar_width.is_none()
            && self.body_width.is_none()
            && self.arrow.is_none()
            && self.bracket_depth_px.is_none()
            && self.bracket_offset_px.is_none()
            && self.text.is_none()
            && self.text_anchor.is_none()
            && self.text_offset.is_none()
            && self.transform.is_none()
            && self.placement_anchor.is_none()
            && self.placement_offset.is_none()
            && self.clip.is_none()
    }

    /// Overlay another sparse record onto `self` (more-specific override wins).
    #[expect(
        clippy::too_many_lines,
        reason = "merges all 53 ElementEditField local directives with block-level supersession"
    )]
    pub(crate) fn merge_from(&mut self, other: &Self) {
        if other.point_color.is_some() {
            self.point_color.clone_from(&other.point_color);
        }
        if other.point_size.is_some() {
            self.point_size = other.point_size;
            self.point_size_mapped = None;
        }
        if other.point_size_mapped.is_some() {
            self.point_size = None;
            self.point_size_mapped.clone_from(&other.point_size_mapped);
        }
        if other.point_shape.is_some() {
            self.point_shape.clone_from(&other.point_shape);
        }
        if other.point_alpha.is_some() {
            self.point_alpha.clone_from(&other.point_alpha);
        }
        if !matches!(other.point_outline, StyleOverride::Inherited) {
            self.point_outline.clone_from(&other.point_outline);
            self.edge_color = None;
            self.edge_width = None;
        }
        if !matches!(other.stroke, StyleOverride::Inherited) {
            self.stroke.clone_from(&other.stroke);
            self.clear_stroke_subfields();
        }
        if other.line_color.is_some() {
            self.line_color.clone_from(&other.line_color);
        }
        if other.line_width.is_some() {
            self.line_width = other.line_width;
            self.line_width_mapped = None;
        }
        if other.line_width_mapped.is_some() {
            self.line_width = None;
            self.line_width_mapped.clone_from(&other.line_width_mapped);
        }
        if other.line_pattern.is_some() {
            self.line_pattern.clone_from(&other.line_pattern);
        }
        if other.line_alpha.is_some() {
            self.line_alpha.clone_from(&other.line_alpha);
        }
        if other.line_cap.is_some() {
            self.line_cap = other.line_cap;
        }
        if other.line_join.is_some() {
            self.line_join = other.line_join;
        }
        if other.miter_limit.is_some() {
            self.miter_limit = other.miter_limit;
        }
        if !matches!(other.fill, StyleOverride::Inherited) {
            self.fill.clone_from(&other.fill);
            self.fill_color = None;
            self.fill_pattern = None;
            self.hatch_spacing = None;
        }
        if other.fill_color.is_some() {
            self.fill_color.clone_from(&other.fill_color);
            self.fill_pattern = None;
            self.hatch_spacing = None;
        }
        if other.fill_pattern.is_some() {
            self.fill_pattern.clone_from(&other.fill_pattern);
            self.fill_color = None;
            self.hatch_spacing = None;
        }
        if other.hatch_spacing.is_some() {
            self.hatch_spacing = other.hatch_spacing;
        }
        if other.fill_alpha.is_some() {
            self.fill_alpha.clone_from(&other.fill_alpha);
        }
        if other.fill_rule.is_some() {
            self.fill_rule = other.fill_rule;
        }
        if !matches!(other.outline, StyleOverride::Inherited) {
            self.outline.clone_from(&other.outline);
            self.edge_color = None;
            self.edge_width = None;
        }
        if other.edge_color.is_some() {
            self.edge_color.clone_from(&other.edge_color);
        }
        if other.edge_width.is_some() {
            self.edge_width = other.edge_width;
        }
        if other.edge_alpha.is_some() {
            self.edge_alpha.clone_from(&other.edge_alpha);
        }
        if other.text_style.is_some() {
            self.text_style.clone_from(&other.text_style);
            self.text_color = None;
            self.font_size = None;
            self.family = None;
            self.weight = None;
            self.line_height = None;
        }
        if other.text_color.is_some() {
            self.text_color.clone_from(&other.text_color);
        }
        if other.text_alpha.is_some() {
            self.text_alpha.clone_from(&other.text_alpha);
        }
        if other.font_size.is_some() {
            self.font_size = other.font_size;
        }
        if other.family.is_some() {
            self.family.clone_from(&other.family);
        }
        if other.weight.is_some() {
            self.weight = other.weight;
        }
        if other.line_height.is_some() {
            self.line_height = other.line_height;
        }
        if other.text_layout.is_some() {
            self.text_layout.clone_from(&other.text_layout);
            self.rotation = None;
            self.text_anchor = None;
            self.text_offset = None;
        }
        if other.rotation.is_some() {
            self.rotation = other.rotation;
        }
        if other.text_anchor.is_some() {
            self.text_anchor = other.text_anchor;
        }
        if other.text_offset.is_some() {
            self.text_offset = other.text_offset;
        }
        if other.visible.is_some() {
            self.visible = other.visible;
        }
        if other.path_effects.is_some() {
            self.path_effects.clone_from(&other.path_effects);
        }
        if other.opacity.is_some() {
            self.opacity = other.opacity;
        }
        if other.blend.is_some() {
            self.blend = other.blend;
        }
        if other.isolation.is_some() {
            self.isolation = other.isolation;
        }
        if other.point_layer_color.is_some() {
            self.point_layer_color = other.point_layer_color;
        }
        if other.point_layer_radius.is_some() {
            self.point_layer_radius = other.point_layer_radius;
        }
        if other.point_layer_alpha.is_some() {
            self.point_layer_alpha = other.point_layer_alpha;
        }
        if other.significance_mark_style.is_some() {
            self.significance_mark_style = other.significance_mark_style;
        }
        if other.bar_width.is_some() {
            self.bar_width = other.bar_width;
        }
        if other.body_width.is_some() {
            self.body_width = other.body_width;
        }
        if other.arrow.is_some() {
            self.arrow = other.arrow;
        }
        if other.bracket_depth_px.is_some() {
            self.bracket_depth_px = other.bracket_depth_px;
        }
        if other.bracket_offset_px.is_some() {
            self.bracket_offset_px = other.bracket_offset_px;
        }
        if other.text.is_some() {
            self.text.clone_from(&other.text);
        }
        if other.transform.is_some() {
            self.transform.clone_from(&other.transform);
            self.placement_offset = None;
        }
        if other.placement_anchor.is_some() {
            self.placement_anchor = other.placement_anchor;
        }
        if other.placement_offset.is_some() {
            self.placement_offset = other.placement_offset;
        }
        if other.clip.is_some() {
            self.clip.clone_from(&other.clip);
        }
    }
}

/// Stable pre-fork birth identities for primary scientific child declarations.
#[derive(Debug, Clone)]
pub(crate) struct PrimaryChildIds {
    ids: HashMap<(ElementRole, Option<ElementSide>, usize), InstanceId>,
}

impl Default for PrimaryChildIds {
    fn default() -> Self {
        Self::new()
    }
}

impl PrimaryChildIds {
    pub(crate) fn new() -> Self {
        Self {
            ids: HashMap::new(),
        }
    }

    pub(crate) fn iter_all(
        &self,
    ) -> impl Iterator<Item = (ElementRole, Option<ElementSide>, &InstanceId)> {
        self.ids
            .iter()
            .map(|(&(role, side, _), id)| (role, side, id))
    }

    pub(crate) fn iter_all_entries(
        &self,
    ) -> impl Iterator<Item = (ElementRole, Option<ElementSide>, usize, &InstanceId)> {
        self.ids
            .iter()
            .map(|(&(role, side, ord), id)| (role, side, ord, id))
    }

    pub(crate) fn ensure_role(
        &mut self,
        role: ElementRole,
        side: Option<ElementSide>,
        ordinal: usize,
    ) -> InstanceId {
        self.ids
            .entry((role, side, ordinal))
            .or_insert_with(InstanceId::new)
            .clone()
    }

    pub(crate) fn get(
        &self,
        role: ElementRole,
        side: Option<ElementSide>,
        ordinal: usize,
    ) -> Option<&InstanceId> {
        self.ids.get(&(role, side, ordinal))
    }

    pub(crate) fn all_ids(&self) -> impl Iterator<Item = InstanceId> + '_ {
        self.ids.values().cloned()
    }

    /// Generate fresh birth identities for every child role, returning the mapping from old to new IDs
    /// so `element_overrides` entries travel intact across `overlay` and `read_element -> add`.
    pub(crate) fn remap_fresh(&self) -> (Self, HashMap<InstanceId, InstanceId>) {
        let mut fresh = HashMap::with_capacity(self.ids.len());
        let mut map = HashMap::with_capacity(self.ids.len());
        for (&key, old_id) in &self.ids {
            let new_id = InstanceId::new();
            map.insert(old_id.clone(), new_id.clone());
            fresh.insert(key, new_id);
        }
        (Self { ids: fresh }, map)
    }

    pub(crate) fn seed_for_kind(kind: crate::spec::PlotKind) -> Self {
        let mut table = Self::new();
        for &(role, side, ordinal) in primary_role_slots_for_kind(kind) {
            table.ensure_role(role, side, ordinal);
        }
        table
    }
}

/// Resolve the logical coordinate axis for an ordinal-disambiguated primary child slot.
pub(crate) const fn primary_child_axis(
    kind: crate::spec::PlotKind,
    role: ElementRole,
    ordinal: usize,
) -> Option<AxisRef> {
    if matches!(kind, crate::spec::PlotKind::Errorbar)
        && matches!(
            role,
            ElementRole::ErrorBar | ElementRole::ErrorCap | ElementRole::LimitMarker
        )
    {
        match ordinal {
            0 => Some(AxisRef::X),
            1 => Some(AxisRef::Y),
            _ => None,
        }
    } else {
        None
    }
}

/// Map a logical coordinate axis onto its `PrimaryChildIds` ordinal for `kind`.
pub(crate) const fn primary_child_ordinal(
    kind: crate::spec::PlotKind,
    role: ElementRole,
    axis: Option<&AxisRef>,
    grouped: bool,
) -> usize {
    if matches!(kind, crate::spec::PlotKind::PartialDependence)
        && matches!(role, ElementRole::Line)
        && !grouped
    {
        1
    } else if matches!(kind, crate::spec::PlotKind::Errorbar)
        && matches!(
            role,
            ElementRole::ErrorBar | ElementRole::ErrorCap | ElementRole::LimitMarker
        )
    {
        match axis {
            Some(AxisRef::Y) => 1,
            _ => 0,
        }
    } else {
        0
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "maps every active 0.4.0 PlotKind to its seeded declaration child role slots"
)]
pub(crate) fn primary_role_slots_for_kind(
    kind: crate::spec::PlotKind,
) -> &'static [(ElementRole, Option<ElementSide>, usize)] {
    use crate::spec::PlotKind as K;
    use ElementRole as R;
    use ElementSide as S;
    match kind {
        K::Scatter | K::Strip => &[(R::Point, None, 0), (R::DataLabel, None, 0)],
        K::Beeswarm | K::Qq => &[(R::Point, None, 0), (R::ReferenceLine, None, 0)],
        K::Histogram => &[
            (R::Bin, None, 0),
            (R::DensityCurve, None, 0),
            (R::Rug, None, 0),
        ],
        K::Density => &[(R::DensityCurve, None, 0), (R::DensityFill, None, 0)],
        K::Ecdf => &[(R::Line, None, 0)],
        K::Rugplot => &[(R::Rug, None, 0)],
        K::Eventplot => &[(R::Event, None, 0)],
        K::Dotplot => &[(R::Point, None, 0)],
        K::Timeline => &[(R::TimelineSpan, None, 0)],
        K::DataEllipse | K::CovarianceEllipse => &[(R::Ellipse, None, 0)],
        K::Ohlc => &[
            (R::Wick, None, 0),
            (R::CandleBody, None, 0),
            (R::OpenTick, None, 0),
            (R::CloseTick, None, 0),
        ],
        K::PointInterval => &[
            (R::Point, None, 0),
            (R::ErrorBar, None, 0),
            (R::ErrorCap, None, 0),
            (R::ReferenceLine, None, 0),
            (R::StatusLabel, None, 0),
        ],
        K::Errorbar => &[
            (R::Point, None, 0),
            (R::Line, None, 0),
            (R::ErrorBar, None, 0),
            (R::ErrorBar, None, 1),
            (R::ErrorCap, Some(S::Lower), 0),
            (R::ErrorCap, Some(S::Upper), 0),
            (R::ErrorCap, Some(S::Lower), 1),
            (R::ErrorCap, Some(S::Upper), 1),
            (R::LimitMarker, Some(S::Lower), 0),
            (R::LimitMarker, Some(S::Upper), 0),
            (R::LimitMarker, Some(S::Lower), 1),
            (R::LimitMarker, Some(S::Upper), 1),
        ],
        K::Horizon => &[(R::Area, None, 0), (R::ReferenceLine, None, 0)],
        K::Stackplot | K::Area | K::FillBetween => &[(R::Area, None, 0)],
        K::Ribbon => &[(R::Band, None, 0)],
        K::PartialDependence => &[(R::Line, None, 0), (R::Line, None, 1), (R::Rug, None, 0)],
        K::Line | K::SummaryLine | K::LinePath => {
            &[(R::Line, None, 0), (R::Point, None, 0), (R::Band, None, 0)]
        }
        K::Step | K::Trajectory => &[(R::Line, None, 0), (R::Point, None, 0)],
        K::Stairs => &[(R::Line, None, 0), (R::Area, None, 0)],
        K::Stem => &[
            (R::Stem, None, 0),
            (R::StemHead, None, 0),
            (R::ReferenceLine, None, 0),
        ],
        K::Interaction => &[
            (R::Line, None, 0),
            (R::Point, None, 0),
            (R::ErrorBar, None, 0),
        ],
        K::Coefficient => &[
            (R::Point, None, 0),
            (R::ErrorBar, None, 0),
            (R::ReferenceLine, None, 0),
            (R::DataLabel, None, 0),
            (R::StatusLabel, None, 0),
            (R::Significance, None, 0),
        ],
        K::Forest => &[
            (R::Point, None, 0),
            (R::ErrorBar, None, 0),
            (R::ReferenceLine, None, 0),
            (R::StatusLabel, None, 0),
        ],
        K::Dumbbell => &[
            (R::Connector, None, 0),
            (R::Endpoint, Some(S::Left), 0),
            (R::Endpoint, Some(S::Right), 0),
        ],
        K::Heatmap | K::ConfusionMatrix => &[
            (R::Cell, None, 0),
            (R::DataLabel, None, 0),
            (R::MissingMark, None, 0),
            (R::MissingRow, None, 0),
        ],
        K::Bar => &[
            (R::Bar, None, 0),
            (R::ErrorBar, None, 0),
            (R::ErrorCap, None, 0),
            (R::DataLabel, None, 0),
            (R::Significance, None, 0),
        ],
        K::HorizontalBar => &[
            (R::Bar, None, 0),
            (R::ErrorBar, None, 0),
            (R::ErrorCap, None, 0),
            (R::ReferenceLine, None, 0),
            (R::DataLabel, None, 0),
            (R::Significance, None, 0),
        ],
        K::StackedBar => &[
            (R::Bar, None, 0),
            (R::DataLabel, None, 0),
            (R::Significance, None, 0),
        ],
        K::StackedHorizontalBar => &[
            (R::Bar, None, 0),
            (R::ReferenceLine, None, 0),
            (R::DataLabel, None, 0),
            (R::Significance, None, 0),
        ],
        K::Boxplot => &[
            (R::BoxBody, None, 0),
            (R::Whisker, Some(S::Lower), 0),
            (R::Whisker, Some(S::Upper), 0),
            (R::WhiskerCap, Some(S::Lower), 0),
            (R::WhiskerCap, Some(S::Upper), 0),
            (R::Median, None, 0),
            (R::Mean, None, 0),
            (R::Outlier, None, 0),
            (R::RawPoint, None, 0),
            (R::Significance, None, 0),
        ],
        K::Boxenplot => &[
            (R::BoxBody, None, 0),
            (R::Median, None, 0),
            (R::Outlier, None, 0),
            (R::Significance, None, 0),
        ],
        K::Violin => &[
            (R::Mean, None, 0),
            (R::InnerPoint, None, 0),
            (R::InnerStick, None, 0),
            (R::Quantile, None, 0),
            (R::Extrema, None, 0),
            (R::Extrema, Some(S::Lower), 0),
            (R::Extrema, Some(S::Upper), 0),
            (R::ViolinBody, None, 0),
            (R::Whisker, None, 0),
            (R::WhiskerCap, Some(S::Lower), 0),
            (R::WhiskerCap, Some(S::Upper), 0),
            (R::BoxBody, None, 0),
            (R::Median, None, 0),
            (R::RawPoint, None, 0),
            (R::Significance, None, 0),
        ],
        K::Ridgeline => &[(R::DensityFill, None, 0)],
        K::Raincloud => &[
            (R::ViolinBody, None, 0),
            (R::BoxBody, None, 0),
            (R::Median, None, 0),
            (R::StripPoint, None, 0),
            (R::Significance, None, 0),
        ],
        K::Regression => &[
            (R::Point, None, 0),
            (R::FitLine, None, 0),
            (R::Band, None, 0),
        ],
        K::Marginal | K::Matrix => &[(R::Point, None, 0), (R::DensityFill, None, 0)],
        K::Waffle => &[(R::Cell, None, 0)],
        K::Waterfall => &[
            (R::Bar, None, 0),
            (R::Connector, None, 0),
            (R::ReferenceLine, None, 0),
            (R::DataLabel, None, 0),
        ],
        K::Euler => &[
            (R::Polygon, None, 0),
            (R::Path, None, 0),
            (R::DataLabel, None, 0),
        ],
        K::Upset => &[
            (R::Bar, Some(S::Upper), 0),
            (R::Bar, Some(S::Left), 0),
            (R::Point, None, 0),
            (R::Connector, None, 0),
        ],
        K::CalendarHeatmap => &[
            (R::Cell, None, 0),
            (R::DataLabel, None, 0),
            (R::Path, None, 0),
        ],
        K::StageFunnel => &[
            (R::FunnelStage, None, 0),
            (R::Connector, None, 0),
            (R::DataLabel, None, 0),
        ],
        K::Indicator => &[(R::IndicatorNumber, None, 0), (R::IndicatorDelta, None, 0)],
        K::Drawing | K::Table => &[],
    }
}

/// Read-only owned declaration metadata snapshot returned by `element_info` (`02`).
#[derive(Debug, Clone)]
pub struct ElementInfo {
    pub(crate) reference: ElementRef,
    pub(crate) parent: Option<ElementRef>,
    pub(crate) role: ElementRole,
    pub(crate) name: Option<String>,
    pub(crate) order: usize,
    pub(crate) panel: PanelPath,
    pub(crate) occurrence: Option<PanelPath>,
    pub(crate) geometry_kinds: Vec<GeometryKind>,
    pub(crate) axis: Option<AxisRef>,
    pub(crate) side: Option<ElementSide>,
    pub(crate) visible: bool,
    pub(crate) selection: Option<ElementSelection>,
    pub(crate) group_keys: Vec<GroupKey>,
    pub(crate) group_dimensions: Vec<GroupDimensionRef>,
    pub(crate) member_kinds: Vec<MemberKind>,
    pub(crate) editable_fields: Vec<ElementEditField>,
    pub(crate) data_roles: Vec<DataRoleInfo>,
}

impl ElementInfo {
    /// Actual queried reference.
    #[must_use]
    pub const fn reference(&self) -> &ElementRef {
        &self.reference
    }

    /// Declaring parent reference (`None` for roots).
    #[must_use]
    pub const fn parent(&self) -> Option<&ElementRef> {
        self.parent.as_ref()
    }

    /// Active semantic role of this declaration.
    #[must_use]
    pub const fn role(&self) -> ElementRole {
        self.role
    }

    /// Author-assigned local name, if any.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Owning scientific layer slot, if this declaration belongs to a scientific root.
    #[must_use]
    pub const fn layer_slot(&self) -> Option<LayerSlot> {
        self.reference.layer_slot()
    }

    /// Current zero-based sibling order inside its immediate parent domain (not an identity key).
    #[must_use]
    pub const fn order(&self) -> usize {
        self.order
    }

    /// Owning attachment domain.
    #[must_use]
    pub const fn attachment(&self) -> ElementAttachment {
        self.reference.attachment()
    }

    /// Canonical owning declaration panel path.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }

    /// Local panel occurrence restriction when narrowed to one shared facet panel.
    #[must_use]
    pub const fn occurrence(&self) -> Option<&PanelPath> {
        self.occurrence.as_ref()
    }

    /// Statically known geometry kinds for this declaration.
    #[must_use]
    pub fn geometry_kinds(&self) -> &[GeometryKind] {
        &self.geometry_kinds
    }

    /// Axis qualifier when this component belongs to one specific coordinate axis.
    #[must_use]
    pub const fn axis(&self) -> Option<&AxisRef> {
        self.axis.as_ref()
    }

    /// Scientific side qualifier, if any (e.g. dumbbell left/right endpoint).
    #[must_use]
    pub const fn side(&self) -> Option<ElementSide> {
        self.side
    }

    /// Configured display visibility flag (does not guarantee painted ink).
    #[must_use]
    pub const fn visible(&self) -> bool {
        self.visible
    }

    /// Member/row/group selection restriction carried on [`Self::reference`], if any.
    #[must_use]
    pub const fn selection(&self) -> Option<&ElementSelection> {
        self.selection.as_ref()
    }

    /// Configuration-known scientific group keys in first-seen order.
    #[must_use]
    pub fn group_keys(&self) -> &[GroupKey] {
        &self.group_keys
    }

    /// Group dimensions matching the ordering of [`Self::group_keys`].
    #[must_use]
    pub fn group_dimensions(&self) -> &[GroupDimensionRef] {
        &self.group_dimensions
    }

    /// Scientific member key kinds admitted by this declaration.
    #[must_use]
    pub fn member_kinds(&self) -> &[MemberKind] {
        &self.member_kinds
    }

    /// Editable keywords admitted at this exact reference in normative §2.3 order.
    #[must_use]
    pub fn editable_fields(&self) -> &[ElementEditField] {
        &self.editable_fields
    }

    /// Actually bound original input role descriptors for this declaration.
    #[must_use]
    pub fn data_roles(&self) -> &[DataRoleInfo] {
        &self.data_roles
    }
}

/// Read-only owned snapshot of local property directives at one declaration or member (`02`).
#[derive(Debug, Clone)]
pub struct ElementProperties {
    pub(crate) label: String,
    pub(crate) supported: Vec<ElementEditField>,
    pub(crate) ambiguous: HashMap<ElementEditField, Vec<ElementRole>>,
    pub(crate) record: LocalEditRecord,
}

impl ElementProperties {
    pub(crate) fn check(&self, field: ElementEditField) -> Result<()> {
        if let Some(roles) = self.ambiguous.get(&field) {
            let names: Vec<_> = roles.iter().map(|r| r.as_str()).collect();
            return Err(Error::Data(
                format!(
                    "property '{}' is ambiguous on {} across distinct child owners [{}]; select a specific child element",
                    field.as_str(),
                    self.label,
                    names.join(", ")
                )
                .into(),
            ));
        }
        if !self.supported.contains(&field) {
            return Err(Error::Data(
                format!(
                    "property '{}' is not applicable to {}",
                    field.as_str(),
                    self.label
                )
                .into(),
            ));
        }
        Ok(())
    }

    /// Supported fields on this snapshot in normative §2.3 order.
    #[must_use]
    pub fn supported_fields(&self) -> &[ElementEditField] {
        &self.supported
    }

    /// Local `point_color` directive.
    pub fn point_color(&self) -> Result<Option<ColorChannel>> {
        self.check(ElementEditField::PointColor)?;
        Ok(self.record.point_color.clone())
    }

    /// Local fixed `point_size` directive (CSS px radius).
    pub fn point_size(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::PointSize)?;
        Ok(self.record.point_size)
    }

    /// Local mapped `point_size` channel, if present.
    pub fn point_size_mapped(&self) -> Result<Option<(crate::NumericValues, SizeScale)>> {
        self.check(ElementEditField::PointSize)?;
        Ok(self.record.point_size_mapped.clone())
    }

    /// Local `point_shape` directive.
    pub fn point_shape(&self) -> Result<Option<PointShape>> {
        self.check(ElementEditField::PointShape)?;
        Ok(self.record.point_shape.clone())
    }

    /// Local `point_alpha` directive.
    pub fn point_alpha(&self) -> Result<Option<AlphaEncoding>> {
        self.check(ElementEditField::PointAlpha)?;
        Ok(self.record.point_alpha.clone())
    }

    /// Local complete `point_outline` directive (`Inherited` / `Disabled` / `Set`).
    pub fn point_outline(&self) -> Result<StyleOverride<Stroke>> {
        self.check(ElementEditField::PointOutline)?;
        Ok(self.record.point_outline.clone())
    }

    /// Local complete `stroke` directive (`Inherited` / `Disabled` / `Set`).
    pub fn stroke(&self) -> Result<StyleOverride<Stroke>> {
        self.check(ElementEditField::Stroke)?;
        Ok(self.record.stroke.clone())
    }

    /// Local `line_color` directive (projects solid color from local complete `stroke` if unset).
    pub fn line_color(&self) -> Result<Option<ColorChannel>> {
        self.check(ElementEditField::LineColor)?;
        if let Some(c) = &self.record.line_color {
            return Ok(Some(c.clone()));
        }
        if let StyleOverride::Set(st) = &self.record.stroke {
            if let Some(c) = st.get_paint().as_solid() {
                return Ok(Some(ColorChannel::fixed(c)));
            }
        }
        Ok(None)
    }

    /// Local fixed `line_width` directive (projects from local complete `stroke` if unset).
    pub fn line_width(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::LineWidth)?;
        if let Some(w) = self.record.line_width {
            return Ok(Some(w));
        }
        if let StyleOverride::Set(st) = &self.record.stroke {
            return Ok(Some(st.get_width()));
        }
        Ok(None)
    }

    /// Local mapped `line_width` channel, if present.
    pub fn line_width_mapped(&self) -> Result<Option<(crate::NumericValues, WidthScale)>> {
        self.check(ElementEditField::LineWidth)?;
        Ok(self.record.line_width_mapped.clone())
    }

    /// Local `line_pattern` directive (projects from local complete `stroke` if unset).
    pub fn line_pattern(&self) -> Result<Option<LinePattern>> {
        self.check(ElementEditField::LinePattern)?;
        if let Some(p) = &self.record.line_pattern {
            return Ok(Some(p.clone()));
        }
        if let StyleOverride::Set(st) = &self.record.stroke {
            return Ok(Some(st.get_pattern().clone()));
        }
        Ok(None)
    }

    /// Local `line_alpha` directive.
    pub fn line_alpha(&self) -> Result<Option<AlphaEncoding>> {
        self.check(ElementEditField::LineAlpha)?;
        Ok(self.record.line_alpha.clone())
    }

    /// Local complete `fill` directive (`Inherited` / `Disabled` / `Set`).
    pub fn fill(&self) -> Result<StyleOverride<Paint>> {
        self.check(ElementEditField::Fill)?;
        Ok(self.record.fill.clone())
    }

    /// Local `fill_color` directive (projects solid color from local complete `fill` if unset).
    pub fn fill_color(&self) -> Result<Option<ColorChannel>> {
        self.check(ElementEditField::FillColor)?;
        if let Some(c) = &self.record.fill_color {
            return Ok(Some(c.clone()));
        }
        if let StyleOverride::Set(p) = &self.record.fill {
            if let Some(c) = p.as_solid() {
                return Ok(Some(ColorChannel::fixed(c)));
            }
        }
        Ok(None)
    }

    /// Local `fill_pattern` directive (projects hatch from local complete `fill` if unset).
    pub fn fill_pattern(&self) -> Result<Option<Paint>> {
        self.check(ElementEditField::FillPattern)?;
        if let Some(p) = &self.record.fill_pattern {
            return Ok(Some(p.clone()));
        }
        if let StyleOverride::Set(p @ Paint::Hatch(_)) = &self.record.fill {
            return Ok(Some(p.clone()));
        }
        Ok(None)
    }

    /// Local `fill_alpha` directive.
    pub fn fill_alpha(&self) -> Result<Option<AlphaEncoding>> {
        self.check(ElementEditField::FillAlpha)?;
        Ok(self.record.fill_alpha.clone())
    }

    /// Local complete `outline` directive (`Inherited` / `Disabled` / `Set`).
    pub fn outline(&self) -> Result<StyleOverride<Stroke>> {
        self.check(ElementEditField::Outline)?;
        Ok(self.record.outline.clone())
    }

    /// Local `edge_color` directive.
    pub fn edge_color(&self) -> Result<Option<ColorChannel>> {
        self.check(ElementEditField::EdgeColor)?;
        if let Some(c) = &self.record.edge_color {
            return Ok(Some(c.clone()));
        }
        if let StyleOverride::Set(st) = &self.record.outline {
            if let Some(c) = st.get_paint().as_solid() {
                return Ok(Some(ColorChannel::fixed(c)));
            }
        }
        if let StyleOverride::Set(st) = &self.record.point_outline {
            if let Some(c) = st.get_paint().as_solid() {
                return Ok(Some(ColorChannel::fixed(c)));
            }
        }
        Ok(None)
    }

    /// Local `edge_width` directive.
    pub fn edge_width(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::EdgeWidth)?;
        if let Some(w) = self.record.edge_width {
            return Ok(Some(w));
        }
        if let StyleOverride::Set(st) = &self.record.outline {
            return Ok(Some(st.get_width()));
        }
        if let StyleOverride::Set(st) = &self.record.point_outline {
            return Ok(Some(st.get_width()));
        }
        Ok(None)
    }

    /// Local `edge_alpha` directive.
    pub fn edge_alpha(&self) -> Result<Option<AlphaEncoding>> {
        self.check(ElementEditField::EdgeAlpha)?;
        Ok(self.record.edge_alpha.clone())
    }

    /// Local `text_color` directive (projects paint from local complete `text_style` if unset).
    pub fn text_color(&self) -> Result<Option<ColorChannel>> {
        self.check(ElementEditField::TextColor)?;
        if let Some(c) = &self.record.text_color {
            return Ok(Some(c.clone()));
        }
        if let Some(ts) = &self.record.text_style {
            return Ok(Some(ColorChannel::fixed(ts.paint)));
        }
        Ok(None)
    }

    /// Local `text_alpha` directive.
    pub fn text_alpha(&self) -> Result<Option<AlphaEncoding>> {
        self.check(ElementEditField::TextAlpha)?;
        Ok(self.record.text_alpha.clone())
    }

    /// Local `font_size` directive (projects size from local complete `text_style` if unset).
    pub fn font_size(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::FontSize)?;
        if let Some(s) = self.record.font_size {
            return Ok(Some(s));
        }
        Ok(self.record.text_style.as_ref().map(|ts| ts.font_size))
    }

    /// Local `rotation` directive in degrees (projects fixed orientation from `text_layout` if unset).
    pub fn rotation(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::Rotation)?;
        if let Some(r) = self.record.rotation {
            return Ok(Some(r));
        }
        if let Some(tl) = &self.record.text_layout {
            if let Some(angle) = tl
                .instructions()
                .orientation
                .as_ref()
                .and_then(crate::text::TextOrientation::get_fixed_rotation)
            {
                return Ok(Some(angle.get_degrees()));
            }
        }
        Ok(None)
    }

    /// Local `hatch_spacing` directive in CSS px (projects from `fill_pattern` or `fill` if unset).
    pub fn hatch_spacing(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::HatchSpacing)?;
        if let Some(s) = self.record.hatch_spacing {
            return Ok(Some(s));
        }
        if let Some(Paint::Hatch(h)) = &self.record.fill_pattern {
            return Ok(Some(h.spacing));
        }
        if let StyleOverride::Set(Paint::Hatch(h)) = &self.record.fill {
            return Ok(Some(h.spacing));
        }
        Ok(None)
    }

    /// Local `visible` directive (`None` when inherited).
    pub fn visible(&self) -> Result<Option<bool>> {
        self.check(ElementEditField::Visible)?;
        Ok(self.record.visible)
    }

    /// Local `line_cap` directive.
    pub fn line_cap(&self) -> Result<Option<LineCap>> {
        self.check(ElementEditField::LineCap)?;
        if let Some(c) = self.record.line_cap {
            return Ok(Some(c));
        }
        if let StyleOverride::Set(st) = &self.record.stroke {
            return Ok(Some(st.get_cap()));
        }
        Ok(None)
    }

    /// Local `line_join` directive.
    pub fn line_join(&self) -> Result<Option<LineJoin>> {
        self.check(ElementEditField::LineJoin)?;
        if let Some(j) = self.record.line_join {
            return Ok(Some(j));
        }
        if let StyleOverride::Set(st) = &self.record.stroke {
            return Ok(Some(st.get_join()));
        }
        Ok(None)
    }

    /// Local `miter_limit` directive.
    pub fn miter_limit(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::MiterLimit)?;
        if let Some(m) = self.record.miter_limit {
            return Ok(Some(m));
        }
        if let StyleOverride::Set(st) = &self.record.stroke {
            return Ok(Some(st.get_miter_limit()));
        }
        Ok(None)
    }

    /// Local `fill_rule` directive.
    pub fn fill_rule(&self) -> Result<Option<FillRule>> {
        self.check(ElementEditField::FillRule)?;
        Ok(self.record.fill_rule)
    }

    /// Local non-empty `path_effects` directive (`None` when cleared/inherited).
    pub fn path_effects(&self) -> Result<Option<Vec<PathEffect>>> {
        self.check(ElementEditField::PathEffects)?;
        Ok(self
            .record
            .path_effects
            .as_ref()
            .filter(|v| !v.is_empty())
            .cloned())
    }

    /// Local isolated compositing `opacity` directive.
    pub fn opacity(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::Opacity)?;
        Ok(self.record.opacity)
    }

    /// Local W3C `blend` directive.
    pub fn blend(&self) -> Result<Option<BlendMode>> {
        self.check(ElementEditField::Blend)?;
        Ok(self.record.blend)
    }

    /// Local group `isolation` directive.
    pub fn isolation(&self) -> Result<Option<Isolation>> {
        self.check(ElementEditField::Isolation)?;
        Ok(self.record.isolation)
    }

    /// Local complete `text_style` directive.
    pub fn text_style(&self) -> Result<Option<TextTheme>> {
        self.check(ElementEditField::TextStyle)?;
        Ok(self.record.text_style.clone())
    }

    /// Local font `family` stack directive (projects from local complete `text_style` if unset).
    pub fn family(&self) -> Result<Option<FontStack>> {
        self.check(ElementEditField::Family)?;
        if let Some(f) = &self.record.family {
            return Ok(Some(f.clone()));
        }
        Ok(self.record.text_style.as_ref().map(|ts| ts.stack.clone()))
    }

    /// Local text `weight` directive (projects from local complete `text_style` if unset).
    pub fn weight(&self) -> Result<Option<TextWeight>> {
        self.check(ElementEditField::Weight)?;
        if let Some(w) = self.record.weight {
            return Ok(Some(w));
        }
        Ok(self.record.text_style.as_ref().map(|ts| ts.weight))
    }

    /// Local `line_height` directive (projects from local complete `text_style` if unset).
    pub fn line_height(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::LineHeight)?;
        if let Some(h) = self.record.line_height {
            return Ok(Some(h));
        }
        Ok(self
            .record
            .text_style
            .as_ref()
            .map(|ts| ts.line_height_multiplier))
    }

    /// Local complete `text_layout` directive.
    pub fn text_layout(&self) -> Result<Option<TextLayout>> {
        self.check(ElementEditField::TextLayout)?;
        Ok(self.record.text_layout.clone())
    }

    /// Local legacy `point_layer_color` directive.
    pub fn point_layer_color(&self) -> Result<Option<Color>> {
        self.check(ElementEditField::PointLayerColor)?;
        Ok(self.record.point_layer_color)
    }

    /// Local legacy `point_layer_radius` directive.
    pub fn point_layer_radius(&self) -> Result<Option<u32>> {
        self.check(ElementEditField::PointLayerRadius)?;
        Ok(self.record.point_layer_radius)
    }

    /// Local legacy `point_layer_alpha` directive.
    pub fn point_layer_alpha(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::PointLayerAlpha)?;
        Ok(self.record.point_layer_alpha)
    }

    /// Local `significance_mark_style` directive.
    pub fn significance_mark_style(&self) -> Result<Option<SignificanceMarkStyle>> {
        self.check(ElementEditField::SignificanceMarkStyle)?;
        Ok(self.record.significance_mark_style)
    }

    /// Local `bar_width` directive.
    pub fn bar_width(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::BarWidth)?;
        Ok(self.record.bar_width)
    }

    /// Local `body_width` directive.
    pub fn body_width(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::BodyWidth)?;
        Ok(self.record.body_width)
    }

    /// Local `arrow` directive.
    pub fn arrow(&self) -> Result<Option<ArrowStyle>> {
        self.check(ElementEditField::Arrow)?;
        Ok(self.record.arrow)
    }

    /// Local `bracket_depth_px` directive.
    pub fn bracket_depth_px(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::BracketDepthPx)?;
        Ok(self.record.bracket_depth_px)
    }

    /// Local `bracket_offset_px` directive.
    pub fn bracket_offset_px(&self) -> Result<Option<f64>> {
        self.check(ElementEditField::BracketOffsetPx)?;
        Ok(self.record.bracket_offset_px)
    }

    /// Local authored `text` directive.
    pub fn text(&self) -> Result<Option<Text>> {
        self.check(ElementEditField::Text)?;
        Ok(self.record.text.clone())
    }

    /// Local `text_anchor` directive.
    pub fn text_anchor(&self) -> Result<Option<Anchor>> {
        self.check(ElementEditField::TextAnchor)?;
        Ok(self.record.text_anchor)
    }

    /// Local `text_offset` directive (projects offset from local `text_layout` if unset).
    pub fn text_offset(&self) -> Result<Option<(f64, f64)>> {
        self.check(ElementEditField::TextOffset)?;
        if let Some(o) = self.record.text_offset {
            return Ok(Some(o));
        }
        if let Some(tl) = &self.record.text_layout {
            if let Some(off) = tl.instructions().offset {
                return Ok(Some((off.get_dx(), off.get_dy())));
            }
        }
        Ok(None)
    }

    /// Local complete `transform` directive.
    pub fn transform(&self) -> Result<Option<Transform2D>> {
        self.check(ElementEditField::Transform)?;
        Ok(self.record.transform.clone())
    }

    /// Local `placement_anchor` directive.
    pub fn placement_anchor(&self) -> Result<Option<Anchor>> {
        self.check(ElementEditField::PlacementAnchor)?;
        Ok(self.record.placement_anchor)
    }

    /// Local `placement_offset` directive.
    pub fn placement_offset(&self) -> Result<Option<(f64, f64)>> {
        self.check(ElementEditField::PlacementOffset)?;
        Ok(self.record.placement_offset)
    }

    /// Local visual `clip` directive.
    pub fn clip(&self) -> Result<Option<DataClip>> {
        self.check(ElementEditField::Clip)?;
        Ok(self.record.clip.clone())
    }
}
