//! Plot-family identities, scientific inputs and plot-specific configuration.

pub(crate) mod bar;
pub(crate) mod bar_data;
pub(crate) mod connection;
pub use connection::ConnectionTemplate;
pub(crate) mod beeswarm;
pub(crate) mod boxenplot;
pub use boxenplot::{LetterLevel, LetterValueCenters, LetterValueLayers, LetterValues};
pub(crate) mod boxplot;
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
pub use fills::{FillCondition, FillInterpolate};
pub(crate) mod heatmap;
pub(crate) mod histogram;
pub use histogram::HistogramResult;
pub(crate) mod horizontal_bar;
pub(crate) mod interaction;
pub(crate) mod interval_estimate;
mod kde;
mod kde_units;
pub(crate) mod line;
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
pub use stack::StackNorm;
pub use stackplot::{
    StackAlignment, StackBaseline, StackNode, StackObservation, StackSpan, StackplotResult,
};
pub(crate) mod stairs;
pub(crate) mod stem;
pub(crate) mod table;
pub(crate) mod ticks;
pub(crate) mod timeline;
pub(crate) mod upset;
pub use table::{
    Cell, CellEdit, CellSide, CellStyle, CellValue, TableColumn, TableField, TimeOfDay,
};
pub use upset::UpsetResult;
pub(crate) mod violin;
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
pub use crate::input::{HistogramInput, RaincloudInput};
pub use crate::spec::{
    BarAlign, BarInput, BarLabelAnchor, BarLabelPaddingValues, BarLabelText, BarLabelValue,
    BarLabels, BarSamples, BarSpacing, Baseline, BoxFliers, BoxMeanStyle, BoxNotch, BoxWhiskers,
    BoxenWidthMethod, CoefficientInput, DumbbellEndpoints, EcdfStat, EcdfTail, ErrorbarArmOrder,
    ErrorbarCaps, ErrorbarCenter, GapPolicy, GapUnit, HeatmapLayout, HeatmapNullRowAnnotation,
    HistogramComposite, HistogramElement, HistogramKde, InteractionStyle, KDepth, KdeOverlay,
    LabelEndpoints, LinePathStyle, MarkWidth, OhlcStyle, PlotKind, QqLine, QuartileMethod,
    RawOverlay, RugBaseline, Side, StemHead, StepWhere, TimelineOverlap, ViolinInner,
    ViolinNormalization, ViolinSide, ViolinSpine, WaterfallLabels, WaterfallMeasure, WidthUnit,
};
