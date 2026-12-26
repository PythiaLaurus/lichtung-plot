//! Plot-family identities, scientific inputs and plot-specific configuration.

pub(crate) mod bar;
pub(crate) mod bar_data;
pub(crate) mod connection;
pub use connection::ConnectionTemplate;
pub(crate) mod beeswarm;
pub(crate) mod boxenplot;
pub use boxenplot::{LetterLevel, LetterValueCenters, LetterValueLayers, LetterValues};
pub(crate) mod boxplot;
pub(crate) mod calendar_heatmap;
pub use calendar_heatmap::{
    CalendarCellState, CalendarMonthBorder, CalendarResult, CalendarYearBounds,
};
pub(crate) mod categorical_distribution;
pub use categorical_distribution::result::BoxSummary;
pub use violin::result::{
    DensityProfiles, ProfileCounts, ProfileExtrema, ProfileMeans, ProfileQuantiles,
};
pub(crate) mod density;
pub use density::DensityResult;
pub(crate) mod dotplot;
pub use dotplot::{DotplotResult, QuantileDotResult};
pub(crate) mod ecdf;
pub use ecdf::result::EcdfResult;
pub(crate) mod distribution_sample;
mod distribution_units;
pub(crate) mod drawing;
pub(crate) mod dumbbell;
pub(crate) mod errorbar;
pub(crate) mod eventplot;
pub(crate) mod fills;
pub use crate::{
    ConfusionAnnotation, ConfusionDenominator, ConfusionInput, ConfusionNormalization,
    ConfusionResult,
};
pub use fills::{
    FillCondition, FillInterpolate, HorizonNegative, HorizonObservation, HorizonResult,
};
pub(crate) mod heatmap;
pub(crate) mod histogram;
pub use histogram::HistogramResult;
mod dependence;
pub(crate) mod ellipse;
pub(crate) mod horizontal_bar;
pub(crate) mod indicator;
pub use indicator::{IndicatorDeltaStatus, IndicatorResult};
pub(crate) mod interaction;
pub(crate) mod interval_estimate;
mod kde;
mod kde_units;
pub use dependence::{DependenceDisplay, DependenceInput, DependenceResult, LabeledMatrix};
pub(crate) mod line;
pub use line::normal_band::NormalMetric;
pub(crate) mod marginal;
pub(crate) mod matrix;
pub(crate) mod ohlc;
pub(crate) mod summary_line;
pub use matrix::regions::MatrixMark;
#[doc(hidden)]
pub use matrix::regions::MatrixRegion;
pub(crate) mod point_interval;
pub(crate) mod point_labels;
pub(crate) mod position;
pub use position::{
    Position, PositionAxis, PositionContext, PositionDeltas, PositionItem, PositionKind,
    PositionOffset, PositionPlacement, PositionProjection, PositionSpace, Positions,
};
pub(crate) mod qq;
pub use qq::ProbabilityPlotResult;
pub(crate) mod regression;
pub(crate) mod ridgeline;
pub(crate) mod rugplot;
pub(crate) mod scatter;
pub(crate) mod shared_x;
pub(crate) mod stack;
pub(crate) mod stackplot;
pub(crate) mod stage_funnel;
pub use stack::StackNorm;
pub use stackplot::{
    StackAlignment, StackBaseline, StackNode, StackObservation, StackSpan, StackplotResult,
};
pub(crate) mod euler;
pub use stage_funnel::StageFunnelResult;
pub(crate) mod stairs;
pub(crate) mod stem;
pub(crate) mod table;
pub(crate) mod ticks;
pub(crate) mod timeline;
pub use euler::{EulerMode, EulerResult, EulerShape, EulerStatus};
pub(crate) mod upset;
pub use table::{
    Cell, CellEdit, CellSide, CellStyle, CellValue, TableColumn, TableField, TimeOfDay,
};
pub use upset::UpsetResult;
pub(crate) mod violin;
pub(crate) mod waffle;
pub use crate::input::waffle::{WaffleInput, WaffleOrder, WaffleRounding, WaffleStart};
pub use waffle::{WaffleCell, WaffleResult};
pub(crate) mod waterfall;

pub use crate::data::{
    BooleanBinding, CountMode, ErrorArms, IntersectionMode, IntersectionSort, IntervalBands,
    IntoBooleanBinding, RangeErrors, SetMembership, SetMembershipKind, SetMissingPolicy,
    SetThreshold,
};
pub use crate::geometry::{
    HistogramBinsData, HistogramGeometry, HistogramRugData, RaincloudGeometry,
};
pub use crate::input::dotplot::{DotplotBinning, QuantileDotLayout, StackDirection};
pub use crate::input::indicator::{
    Delta, IndicatorNumberValue, IndicatorReduction, IndicatorScalar,
};
pub use crate::input::{HistogramInput, RaincloudInput};
pub use crate::spec::{
    BarAlign, BarCounts, BarInput, BarLabelAnchor, BarLabelPaddingValues, BarLabelText,
    BarLabelValue, BarLabels, BarSamples, BarSpacing, Baseline, BoxFliers, BoxMeanStyle, BoxNotch,
    BoxWhiskers, BoxenWidthMethod, CalendarAggregate, CoefficientInput, DumbbellEndpoints,
    EcdfStat, EcdfTail, ErrorbarArmOrder, ErrorbarCaps, ErrorbarCenter, GapPolicy, GapUnit,
    HeatmapLayout, HeatmapNullRowAnnotation, HistogramComposite, HistogramElement, HistogramKde,
    InteractionStyle, KDepth, KdeOverlay, LabelEndpoints, LinePathStyle, MarkWidth, OhlcStyle,
    PlotKind, QqLine, QuartileMethod, RawOverlay, RugBaseline, Side, StageFunnelDenominator,
    StageFunnelEncoding, StemHead, StepWhere, TimelineOverlap, ViolinInner, ViolinNormalization,
    ViolinSide, ViolinSpine, WaterfallLabels, WaterfallMeasure, WeekStart, WidthUnit,
};

pub use ellipse::EllipseSpec;
