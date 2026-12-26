//! Shared plot specification and render-result types.

use crate::layout::Layout;
use crate::significance::SignificancePlan;
use crate::NumericValues;

mod bar;
mod bar_extent;
mod bar_labels;
mod boxenplot;
mod boxplot;
mod categorical;
mod errorbar;
mod estimate;
mod facet;
mod output;
pub(crate) mod ridgeline;
pub(crate) mod ticks;
mod violin;

pub use bar::{
    BarCounts, BarInput, BarSamples, Bootstrap, ConfidenceInterval, ErrorBar, ErrorBarKind,
    PercentileInterval, StandardDeviation, StandardError,
};
pub(crate) use bar::{BarErrorSpec, BarMatrix, BarSource, ConfidenceIntervalAlgorithm};
pub use bar_extent::{BarAlign, Baseline, GapUnit, MarkWidth, WidthUnit};
pub use bar_labels::{
    BarLabelAnchor, BarLabelPaddingValues, BarLabelText, BarLabelValue, BarLabels,
};
pub use boxenplot::{BoxenWidthMethod, KDepth, DEFAULT_OUTLIER_PROPORTION, DEFAULT_TRUST_ALPHA};
pub(crate) use boxenplot::{BoxenplotSpec, MAX_BOXEN_DEPTH};
pub(crate) use boxplot::BoxplotSpec;
pub use boxplot::{BoxFliers, BoxMeanStyle, BoxNotch, BoxWhiskers, QuartileMethod};
pub use categorical::{CategoricalColorMap, CategoryOrder, ValueSort};
pub(crate) use errorbar::ErrorbarSpec;
pub use errorbar::{ErrorbarArmOrder, ErrorbarCaps, ErrorbarCenter};
pub use estimate::{
    AxisScale, Bounds, CoefficientInput, EstimateStatus, InteractionStyle, LinePathStyle,
    PointShape, QqLine, RegressionBand, SignificanceMarkStyle, TextWeight,
};
pub(crate) use estimate::{BuiltinOpenStrokeShape, BuiltinPolygonShape};
pub(crate) use facet::{Dimensions as FacetDimensions, Members as FacetMembers};
pub use facet::{
    FacetAxes, FacetDimension, FacetEmpty, FacetMarginMode, FacetScales, FacetSpace, FacetSpec,
    FacetVars,
};
pub use output::{PngCompression, PngOptions, PngSizing};
pub(crate) use ridgeline::RidgelineSpec;
pub use ticks::{
    TickContext, TickGeneration, TickPositions, TickRequirement, TickSingleton, TickSpace,
};
pub(crate) use violin::ViolinSpec;
pub use violin::{Side, ViolinInner, ViolinNormalization, ViolinSide, ViolinSpine};
mod category_labels;
pub use category_labels::{CategoryLabelSelection, LabelEndpoints};

/// Starting day of the week for Gregorian calendar heatmaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WeekStart {
    /// Weeks begin on Monday (row 0 = Monday .. row 6 = Sunday).
    #[default]
    Monday,
    /// Weeks begin on Sunday (row 0 = Sunday .. row 6 = Saturday).
    Sunday,
}

impl WeekStart {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Monday => "monday",
            Self::Sunday => "sunday",
        }
    }

    /// Parse a canonical week-start spelling (`"monday"` or `"sunday"`).
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "monday" => Ok(Self::Monday),
            "sunday" => Ok(Self::Sunday),
            _ => Err(crate::Error::Data(
                format!("unknown week_start {name:?}; expected \"monday\" or \"sunday\"").into(),
            )),
        }
    }

    /// Day offset relative to Monday (`0` for Monday, `6` for Sunday).
    #[must_use]
    pub const fn offset_from_monday(self) -> i64 {
        match self {
            Self::Monday => 0,
            Self::Sunday => 6,
        }
    }
}

/// Daily aggregation rule when multiple observations share one calendar date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarAggregate {
    /// Sum finite observations on each date.
    Sum,
    /// Arithmetic mean of finite observations on each date.
    Mean,
    /// Minimum finite observation on each date.
    Min,
    /// Maximum finite observation on each date.
    Max,
    /// Count valid (finite) observations on each date (dimensionless).
    Count,
}

impl CalendarAggregate {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Mean => "mean",
            Self::Min => "min",
            Self::Max => "max",
            Self::Count => "count",
        }
    }

    /// Parse a canonical daily aggregation spelling.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "sum" => Ok(Self::Sum),
            "mean" => Ok(Self::Mean),
            "min" => Ok(Self::Min),
            "max" => Ok(Self::Max),
            "count" => Ok(Self::Count),
            _ => Err(crate::Error::Data(
                format!(
                    "unknown calendar aggregate {name:?}; expected \"sum\", \"mean\", \"min\", \"max\", or \"count\""
                )
                .into(),
            )),
        }
    }
}

/// Overlap placement policy for categorical timeline lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TimelineOverlap {
    /// Draw all spans in a lane on the same band in source order (default).
    #[default]
    Overlay,
    /// Assign non-overlapping sub-rows independently within each categorical lane without altering times.
    Pack,
}

impl TimelineOverlap {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Overlay => "overlay",
            Self::Pack => "pack",
        }
    }

    /// Parse a canonical overlap placement spelling.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "overlay" => Ok(Self::Overlay),
            "pack" => Ok(Self::Pack),
            _ => Err(crate::Error::Data(
                format!("unknown timeline overlap mode {name:?}; expected \"overlay\" or \"pack\"")
                    .into(),
            )),
        }
    }
}

/// Visual representation for an OHLC plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OhlcStyle {
    /// Candlestick body (`open`..`close`) with high/low wicks (default).
    #[default]
    Candle,
    /// High/low vertical wick with earlier-side open tick and later-side close tick.
    Ticks,
}

impl OhlcStyle {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Candle => "candle",
            Self::Ticks => "ticks",
        }
    }

    /// Parse a canonical OHLC style spelling.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "candle" => Ok(Self::Candle),
            "ticks" => Ok(Self::Ticks),
            _ => Err(crate::Error::Data(
                format!("unknown ohlc style {name:?}; expected \"candle\" or \"ticks\"").into(),
            )),
        }
    }
}

/// Visual geometric encoding for a [`crate::Plot::stage_funnel`] plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StageFunnelEncoding {
    /// Horizontal stage width is strictly proportional to stage quantity (default).
    #[default]
    Width,
    /// Two-dimensional polygon area is solved geometrically to be proportional to stage quantity.
    Area,
}

impl StageFunnelEncoding {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Width => "width",
            Self::Area => "area",
        }
    }

    /// Parse a canonical stage-funnel encoding spelling.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "width" => Ok(Self::Width),
            "area" => Ok(Self::Area),
            _ => Err(crate::Error::Data(
                format!("unknown stage_funnel encoding {name:?}; expected \"width\" or \"area\"")
                    .into(),
            )),
        }
    }
}

/// Percentage denominator for [`crate::Plot::stage_funnel`] stage labels, evaluated within the same series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StageFunnelDenominator {
    /// Share relative to the first (initial) stage of the same series (`value / initial`).
    Initial,
    /// Share relative to the immediately preceding stage of the same series (`value / previous`;
    /// absent at the first stage of a series or when the preceding stage value is zero).
    Previous,
    /// Share of the sum of all stage values in the same series (`value / total`).
    Total,
}

impl StageFunnelDenominator {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Previous => "previous",
            Self::Total => "total",
        }
    }

    pub(crate) const fn short_label(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Previous => "prev",
            Self::Total => "total",
        }
    }

    /// Parse a canonical stage-funnel denominator spelling.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "initial" => Ok(Self::Initial),
            "previous" => Ok(Self::Previous),
            "total" => Ok(Self::Total),
            _ => Err(crate::Error::Data(
                format!(
                    "unknown stage_funnel percent denominator {name:?}; expected \"initial\", \"previous\", or \"total\""
                )
                .into(),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct StageFunnelDisplayOptions {
    pub(crate) encoding: StageFunnelEncoding,
    pub(crate) connectors: bool,
    pub(crate) show_values: bool,
    pub(crate) percent_labels: Vec<StageFunnelDenominator>,
}

/// Endpoint marker rendered at each stem value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StemHead {
    /// Render a scientific circular point marker at each value.
    #[default]
    Circle,
    /// Render only the stem segment, without an endpoint marker.
    None,
}

/// Baseline anchor along the perpendicular axis for a standalone rugplot.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum RugBaseline {
    /// Anchor each tick on the chosen panel edge (`side`), extending inward by `length`.
    #[default]
    Edge,
    /// Anchor each tick at an explicit coordinate on the perpendicular axis, extending inward
    /// from `side` by `length`.
    Coordinate(f64),
}

impl RugBaseline {
    /// Validate that an explicit coordinate baseline is finite.
    pub fn validate(self) -> crate::Result<()> {
        match self {
            Self::Edge => Ok(()),
            Self::Coordinate(value) => {
                if value.is_finite() {
                    Ok(())
                } else {
                    Err(crate::Error::Data(
                        "rugplot baseline coordinate must be finite".into(),
                    ))
                }
            }
        }
    }
}

impl StemHead {
    /// Canonical serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::None => "none",
        }
    }

    /// Parse canonical lowercase spelling (`"circle"` or `"none"`).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "circle" => Some(Self::Circle),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Spacing policy for multiple series within one bar category.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BarSpacing {
    /// Keep visible space between series bars inside each category.
    #[default]
    Comfort,
    /// Make series bars within each category touch side-by-side.
    Compact,
    /// Declared net gap between series inside each category.
    Gap {
        /// Unit of the declared gap.
        unit: GapUnit,
        /// Original scalar, vector, matrix or keyed gap values.
        value: crate::data::QuantityValues,
    },
}

impl BarSpacing {
    /// Declare a gap as a fraction of each assigned series sub-slot.
    pub fn gap_fraction(value: impl Into<crate::data::QuantityValues>) -> crate::Result<Self> {
        let value = value.into();
        crate::spec::bar_extent::validate_gap_values(GapUnit::Fraction, &value)?;
        Ok(Self::Gap {
            unit: GapUnit::Fraction,
            value,
        })
    }
    /// Declare a gap in original category-axis units.
    pub fn gap_data(value: impl Into<crate::data::QuantityValues>) -> crate::Result<Self> {
        let value = value.into();
        crate::spec::bar_extent::validate_gap_values(GapUnit::Data, &value)?;
        Ok(Self::Gap {
            unit: GapUnit::Data,
            value,
        })
    }
    /// Declare a gap as an exact elapsed duration.
    pub fn gap_duration(value: impl Into<crate::data::QuantityValues>) -> crate::Result<Self> {
        let value = value.into();
        crate::spec::bar_extent::validate_gap_values(GapUnit::Duration, &value)?;
        Ok(Self::Gap {
            unit: GapUnit::Duration,
            value,
        })
    }
    /// Declare a gap as a constant CSS pixel width.
    pub fn gap_px(value: impl Into<crate::data::QuantityValues>) -> crate::Result<Self> {
        let value = value.into();
        crate::spec::bar_extent::validate_gap_values(GapUnit::Px, &value)?;
        Ok(Self::Gap {
            unit: GapUnit::Px,
            value,
        })
    }
    /// Borrow the explicit gap declaration, when present.
    #[must_use]
    pub const fn get_gap(&self) -> Option<(GapUnit, &crate::data::QuantityValues)> {
        match self {
            Self::Gap { unit, value } => Some((*unit, value)),
            Self::Comfort | Self::Compact => None,
        }
    }
}

/// Analysis coordinate used to learn histogram boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BinSpace {
    /// Work in the original measurement unit.
    #[default]
    Data,
    /// Use log10(x / reference). The reference is in the original sample unit.
    Log10 {
        /// One finite, positive reference measurement.
        reference: f64,
    },
}

/// Width used to convert probability or mass to a histogram rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BinMeasure {
    /// Divide by the width on the original variable, converted to display units.
    #[default]
    Data,
    /// Divide by the width in the selected transformed bin coordinate.
    Transformed,
}

/// Which bin owns a sample exactly on an interior boundary.
/// The two outermost edges are included with either rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BinClosure {
    /// Left-closed bins; the last bin includes its upper edge.
    #[default]
    Left,
    /// Right-closed bins; the first bin includes its lower edge.
    Right,
}

/// Histogram bin-selection strategy.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum HistogramBins {
    /// Select a width with the Freedman-Diaconis rule, falling back to Sturges.
    /// Automatic selection is capped at 512 bins; constant data uses one
    /// centered bin.
    #[default]
    Auto,
    /// Render exactly this many centered equal-width bins, including for
    /// constant data, up to the safety limit of 1,000,000 bins.
    Count(usize),
    /// Render bins with this data-space width, provided the resulting count
    /// does not exceed the 1,000,000-bin safety limit. Constant data uses one
    /// bin centered on the value and rejects widths that are not representable.
    Width(f64),
    /// Select a positive width through a process-local function of one bin
    /// scope's observations. The width is in the sample unit in data space,
    /// and follows fixed-width semantics in decades for `BinSpace::Log10`.
    WidthFunction(crate::stats::HistogramWidthFunction),
    /// One unit-wide bin per integer, including unobserved intervening integers.
    Integers,
    /// Equal-width bins aligned to a chosen center or boundary.
    Anchored {
        /// Distance between adjacent bin boundaries.
        width: f64,
        /// A point on the infinite lattice of centers or boundaries.
        anchor: HistogramAnchor,
    },
    /// Fixed increasing edges, in the sample unit. See [`HistogramBins::edges`].
    Edges(HistogramEdges),
    /// Select original-unit increasing edges through a process-local function
    /// of one bin scope's observations.
    EdgesFunction(crate::stats::HistogramEdgesFunction),
}

/// Alignment of an equal-width histogram lattice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HistogramAnchor {
    /// Place one bin center at this value.
    Center(f64),
    /// Place one boundary at this value.
    Boundary(f64),
}

impl HistogramAnchor {
    pub(crate) const fn value(self) -> f64 {
        match self {
            Self::Center(v) | Self::Boundary(v) => v,
        }
    }
}

/// A requested bin width awaiting optional alignment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistogramWidth(f64);

impl HistogramWidth {
    /// Align the lattice so that one bin is centered at the given value.
    #[must_use]
    pub const fn center(self, value: f64) -> HistogramBins {
        HistogramBins::Anchored {
            width: self.0,
            anchor: HistogramAnchor::Center(value),
        }
    }
    /// Align the lattice so that the given value is a bin boundary.
    #[must_use]
    pub const fn boundary(self, value: f64) -> HistogramBins {
        HistogramBins::Anchored {
            width: self.0,
            anchor: HistogramAnchor::Boundary(value),
        }
    }
}
impl From<HistogramWidth> for HistogramBins {
    fn from(width: HistogramWidth) -> Self {
        Self::Width(width.0)
    }
}

/// Validate the shared edge admission used by static and callback rules.
pub(crate) fn validate_histogram_edges(edges: &[f64]) -> crate::Result<()> {
    if !(2..=HistogramBins::MAX_BINS + 1).contains(&edges.len()) {
        return Err(crate::Error::Data(
            format!(
                "histogram: expected between 2 and {} edges, got {}",
                HistogramBins::MAX_BINS + 1,
                edges.len()
            )
            .into(),
        ));
    }
    for (i, pair) in edges.windows(2).enumerate() {
        if !pair[0].is_finite() || !pair[1].is_finite() || pair[0] >= pair[1] {
            return Err(crate::Error::Data(
                format!(
                    "histogram: edges must be finite and strictly increasing; bin {i} has endpoints {} and {}",
                    pair[0], pair[1]
                )
                .into(),
            ));
        }
    }
    Ok(())
}

/// Validated numeric edges in the original sample unit.
#[derive(Debug, Clone, PartialEq)]
pub struct HistogramEdges(std::sync::Arc<Vec<f64>>);

impl HistogramEdges {
    /// Borrow the authored edges, including the last upper endpoint.
    #[must_use]
    pub fn as_slice(&self) -> &[f64] {
        self.0.as_slice()
    }
}

impl HistogramBins {
    /// Maximum number of bins for an explicit selection.
    pub const MAX_BINS: usize = 1_000_000;

    /// Use integer centers with exact half-integer boundaries.
    #[must_use]
    pub const fn integers() -> Self {
        Self::Integers
    }

    /// Choose a width, optionally followed by `.center(x)` or `.boundary(x)`.
    #[must_use]
    pub const fn width(value: f64) -> HistogramWidth {
        HistogramWidth(value)
    }

    /// Fixed bin edges in the original unit. The last bin includes its
    /// upper endpoint. Samples outside these limits do not contribute.
    pub fn edges(edges: Vec<f64>) -> crate::Result<Self> {
        validate_histogram_edges(&edges)?;
        Ok(Self::Edges(HistogramEdges(
            crate::data::source::source_arc(edges)?,
        )))
    }

    /// Select a positive bin width from one actual bin-scope population.
    ///
    /// The callback receives the population's observations in original order
    /// with their true slots, IDs, weights, unit and partition keys. It is
    /// invoked once per needed scope range, including for zero-weight rows.
    #[must_use]
    pub fn width_function<F>(function: F) -> Self
    where
        F: Fn(&crate::stats::SampleView<'_>) -> crate::Result<f64>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self::WidthFunction(crate::stats::HistogramWidthFunction::new(function))
    }

    /// Select original-unit edges from one actual bin-scope population.
    ///
    /// The callback returns finite strictly increasing edges subject to the
    /// same limits as [`HistogramBins::edges`]. Logarithmic bins also require
    /// positive edges.
    #[must_use]
    pub fn edges_function<F>(function: F) -> Self
    where
        F: Fn(&crate::stats::SampleView<'_>) -> crate::Result<Vec<f64>>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self::EdgesFunction(crate::stats::HistogramEdgesFunction::new(function))
    }

    pub(crate) const fn function_rule(&self) -> bool {
        matches!(self, Self::WidthFunction(_) | Self::EdgesFunction(_))
    }
}

/// Inclusive accumulation in the original histogram coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cumulative {
    /// Retain each bin's own height.
    #[default]
    Off,
    /// Include this bin and all preceding bins.
    Forward,
    /// Include this bin and all following bins.
    Reverse,
}

impl Cumulative {
    /// Canonical spelling in plot declarations.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Forward => "forward",
            Self::Reverse => "reverse",
        }
    }

    pub(crate) fn height(self, stat: HistogramStat) -> HistogramStat {
        if self == Self::Off {
            return stat;
        }
        match stat {
            HistogramStat::Frequency => HistogramStat::Count,
            HistogramStat::Density => HistogramStat::Probability,
            _ => stat,
        }
    }
}

/// Histogram vertical-axis normalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistogramStat {
    /// Mass per bin; each unweighted row has mass one.
    #[default]
    Count,
    /// Mass per unit of the sample coordinate.
    Frequency,
    /// Percentage of the admitted mass per bin.
    Percent,
    /// Fraction of the admitted mass per bin.
    Probability,
    /// Probability density; bin area integrates to one.
    Density,
}

impl HistogramStat {
    /// Canonical scientific name of the statistic.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Frequency => "frequency",
            Self::Percent => "percent",
            Self::Probability => "probability",
            Self::Density => "density",
        }
    }
}

/// Treatment of missing observations within a line, trajectory or path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GapPolicy {
    /// Require complete coordinates, preserving the family's original validation.
    #[default]
    FamilyDefault,
    /// End the current run at a missing observation.
    Break,
    /// Connect the retained observations on either side of a missing observation.
    Connect,
}

impl GapPolicy {
    /// Canonical spelling in plot declarations and recipes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::FamilyDefault => "family_default",
            Self::Break => "break",
            Self::Connect => "connect",
        }
    }
}

/// Where vertical transitions occur between adjacent observations in [`crate::Plot::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StepWhere {
    /// Transition vertically at the left endpoint, then hold the right value across the interval.
    Pre,
    /// Hold the left value across the interval, then transition vertically at the right endpoint.
    #[default]
    Post,
    /// Transition vertically at the midpoint between adjacent endpoints in the original x coordinate.
    Mid,
}

impl StepWhere {
    /// Canonical spelling in plot declarations and recipes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pre => "pre",
            Self::Post => "post",
            Self::Mid => "mid",
        }
    }

    pub(crate) const fn connection_template(self) -> &'static crate::plots::ConnectionTemplate {
        static PRE: crate::plots::ConnectionTemplate = crate::plots::ConnectionTemplate::vh();
        static POST: crate::plots::ConnectionTemplate = crate::plots::ConnectionTemplate::hv();
        static MID: crate::plots::ConnectionTemplate = crate::plots::ConnectionTemplate::mid();
        match self {
            Self::Pre => &PRE,
            Self::Post => &POST,
            Self::Mid => &MID,
        }
    }
}

/// How a histogram KDE overlay is scaled to share the displayed histogram axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KdeOverlay {
    /// Scale the continuous KDE (or cumulative integral) to the histogram's area
    /// or maximum cumulative height in display coordinates.
    MatchArea,
    /// Integrate the KDE over each bin and multiply by the population to show
    /// expected per-bin mass in the histogram's displayed statistic.
    ExpectedBinMass,
}

impl KdeOverlay {
    /// Canonical spelling in plot declarations.
    pub const fn name(self) -> &'static str {
        match self {
            Self::MatchArea => "match_area",
            Self::ExpectedBinMass => "expected_bin_mass",
        }
    }
}

/// Empirical cumulative distribution step direction and endpoint inclusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EcdfTail {
    /// Ordinary cumulative share through the current observation (`X <= x`).
    #[default]
    AtOrBelow,
    /// Strict reverse tail above the current observation (`X > x`).
    Above,
    /// Inclusive reverse tail at or above the current observation (`X >= x`).
    AtOrAbove,
}

impl EcdfTail {
    /// Canonical spelling in plot declarations.
    pub const fn name(self) -> &'static str {
        match self {
            Self::AtOrBelow => "at_or_below",
            Self::Above => "above",
            Self::AtOrAbove => "at_or_above",
        }
    }
}

/// Vertical statistic of an empirical cumulative distribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EcdfStat {
    /// Share of the selected population denominator.
    #[default]
    Proportion,
    /// Exact count or sum of supplied weights.
    Count,
    /// Share of the selected population denominator times one hundred.
    Percent,
}

impl EcdfStat {
    /// Canonical spelling in plot declarations.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Proportion => "proportion",
            Self::Count => "count",
            Self::Percent => "percent",
        }
    }
}

/// Visual representation of histogram bins without changing the underlying statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HistogramElement {
    /// Filled rectangles spanning each bin's edges and height range.
    #[default]
    Bars,
    /// Continuous stepped outline tracing bin edges without redundant vertical drops
    /// between adjacent bins that share an edge.
    Step,
    /// Polyline connecting bin centers at their displayed heights.
    FrequencyPolygon,
}

impl HistogramElement {
    /// Canonical spelling in plot declarations.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::Step => "step",
            Self::FrequencyPolygon => "frequency_polygon",
        }
    }
}

/// Density-curve source for an opt-in composite over sample-owned histogram input.
#[derive(Debug, Clone)]
pub enum HistogramKde {
    /// Compute a KDE from the histogram sample, using Gaussian and Scott by default.
    Internal,
    /// Draw caller-computed aligned x/y columns in supplied order.
    ///
    /// ```
    /// use lichtung_plot::{NumericValues, plots::HistogramKde};
    ///
    /// let kde = HistogramKde::Precomputed {
    ///     x: NumericValues::new("x", [0.0, 1.0]),
    ///     y: NumericValues::new("density", [0.1, 0.2]),
    /// };
    /// # let _ = kde;
    /// ```
    Precomputed {
        /// Strictly increasing x coordinates within the sample-owned bin support.
        x: NumericValues,
        /// Nonnegative densities aligned with x.
        y: NumericValues,
    },
}

impl HistogramKde {
    /// Borrow the original supplied curve columns, if this is a supplied curve.
    pub const fn get_precomputed(&self) -> Option<(&NumericValues, &NumericValues)> {
        match self {
            Self::Internal => None,
            Self::Precomputed { x, y } => Some((x, y)),
        }
    }
}

impl PartialEq for HistogramKde {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Internal, Self::Internal) => true,
            (
                Self::Precomputed { x, y },
                Self::Precomputed {
                    x: other_x,
                    y: other_y,
                },
            ) => {
                crate::geometry::numeric_equal(x, other_x)
                    && crate::geometry::numeric_equal(y, other_y)
            }
            _ => false,
        }
    }
}

/// Optional layers composed on a histogram density axis.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum HistogramComposite {
    /// Draw only histogram bars. This is the byte-inert default.
    #[default]
    HistogramOnly,
    /// Draw a thin KDE density curve and one rug mark per admitted observation.
    KdeAndRug(HistogramKde),
}

impl HistogramComposite {
    pub(crate) const fn is_enabled(&self) -> bool {
        matches!(self, Self::KdeAndRug(_))
    }
}

/// A corner inside one chart's resolved mark panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataAreaCorner {
    /// Top-left corner.
    TopLeft,
    /// Top-right corner.
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
}

/// Corner and optional view selection for an explicit panel identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelTagOptions {
    pub(crate) corner: DataAreaCorner,
    pub(crate) target: Option<crate::elements::ViewTarget>,
}

impl Default for PanelTagOptions {
    fn default() -> Self {
        Self {
            corner: DataAreaCorner::TopLeft,
            target: None,
        }
    }
}

impl PanelTagOptions {
    /// Select a corner in the resolved mark panel.
    #[must_use]
    pub const fn corner(mut self, corner: DataAreaCorner) -> Self {
        self.corner = corner;
        self
    }

    /// Select a facet by its original key.
    #[must_use]
    pub fn facet(self, cell: impl Into<crate::layout::FacetCell>) -> Self {
        self.target(crate::elements::ViewTarget::facet(cell))
    }

    /// Select the destination views using the ordinary panel-note rules.
    #[must_use]
    pub fn target(mut self, target: impl Into<crate::elements::ViewTarget>) -> Self {
        self.target = Some(target.into());
        self
    }
}

/// Caller-owned text block anchored inside a chart panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlotTextAnnotation {
    panel_tag: bool,
    target: Option<crate::elements::ViewTarget>,
    position: crate::text::TextPosition,
    text: crate::Text,
}

pub(crate) fn validate_empty_note(
    cell: &crate::layout::FacetCell,
    position: &crate::text::TextPosition,
    text: &crate::Text,
) -> crate::Result<()> {
    if position.panel_fractions().is_none()
        || text
            .get_layout()
            .and_then(crate::text::TextLayout::get_orientation)
            .is_some_and(|orientation| orientation.get_data_direction().is_some())
    {
        return Err(crate::Error::Data(format!("panel annotation: empty facet {cell:?} has no scientific projection; use TextPosition::axes without a data direction").into()));
    }
    Ok(())
}

/// Only an explicitly addressed panel-relative note may use a layout-only cell.
pub(crate) fn validate_note_target(
    host: &crate::builder::PlotDescription,
    target: Option<&crate::elements::ViewTarget>,
    mounted: Option<&crate::layout::FacetCell>,
    position: &crate::text::TextPosition,
    text: &crate::Text,
) -> crate::Result<()> {
    use crate::elements::{overlay, ViewTarget};
    const CONTEXT: &str = "panel annotation";
    let ordinary = || overlay::validate_annotation_target(host, target, mounted, CONTEXT);
    let Some(spec) = host
        .facet_spec()
        .filter(|spec| mounted.is_none() && spec.get_empty() == FacetEmpty::Keep)
    else {
        return ordinary();
    };
    let check = |cell: &crate::layout::FacetCell| {
        if !spec.contains_panel(cell) {
            return overlay::validate_facet_cell_exists(spec, cell, CONTEXT);
        }
        if !spec.contains_cell(cell) {
            validate_empty_note(cell, position, text)?;
        }
        Ok(())
    };
    match target {
        Some(ViewTarget::Facet(cell)) => check(cell),
        Some(ViewTarget::Members(paths)) if !paths.is_empty() => {
            for path in paths {
                let [crate::layout::PanelStep::Facet(cell)] = path.steps() else {
                    return ordinary();
                };
                check(cell)?;
            }
            Ok(())
        }
        _ => ordinary(),
    }
}

impl PlotTextAnnotation {
    /// Construct one validated panel-corner annotation from plain or styled text.
    ///
    /// Local appearance replaces the complete panel-text role. Alignment applies
    /// within the text block; the selected corner continues to place that block.
    pub fn new(corner: DataAreaCorner, text: impl Into<crate::Text>) -> Result<Self, crate::Error> {
        Self::at(crate::text::TextPosition::corner(corner), text)
    }

    /// Attach authored text to independent typed data, panel or figure references.
    pub fn at(
        position: crate::text::TextPosition,
        text: impl Into<crate::Text>,
    ) -> Result<Self, crate::Error> {
        let text = text.into();
        text.validate_content("panel text")?;
        Ok(Self {
            position,
            text,
            panel_tag: false,
            target: None,
        })
    }

    /// Identify this corner annotation as an explicit panel tag.
    pub fn into_panel_tag(mut self) -> crate::Result<Self> {
        if self.position.as_corner().is_none() {
            return Err(crate::Error::Data(
                "panel_tag requires a panel corner".into(),
            ));
        }
        self.panel_tag = true;
        Ok(self)
    }

    /// Whether this annotation owns the explicit identifier of a panel.
    #[must_use]
    pub const fn is_panel_tag(&self) -> bool {
        self.panel_tag
    }

    /// Select one original facet key (or crossed pair), including a literal "all".
    #[must_use]
    pub fn facet(self, cell: impl Into<crate::layout::FacetCell>) -> Self {
        self.target(crate::elements::ViewTarget::facet(cell))
    }

    /// Address one or more plot panels, or explicitly repeat on every facet.
    #[must_use]
    pub fn target(mut self, target: impl Into<crate::elements::ViewTarget>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// Borrow the requested target, before selection of individual occurrences.
    #[must_use]
    pub const fn get_target(&self) -> Option<&crate::elements::ViewTarget> {
        self.target.as_ref()
    }

    pub(crate) fn take_target(&mut self) -> Option<crate::elements::ViewTarget> {
        self.target.take()
    }

    /// Validate the destination without measuring text or preparing the plot.
    pub fn validate_target<K: crate::kind::Marker>(
        &self,
        host: &crate::Plot<K>,
    ) -> crate::Result<()> {
        validate_note_target(
            host.description(),
            self.get_target(),
            None,
            self.position(),
            self.get_text(),
        )
    }

    /// Semantic reference that owns this annotation's placement.
    #[must_use]
    pub const fn position(&self) -> &crate::text::TextPosition {
        &self.position
    }

    /// Borrow the complete authored annotation.
    pub const fn get_text(&self) -> &crate::Text {
        &self.text
    }

    /// Caller-owned annotation's source view.
    #[must_use]
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    pub(crate) const fn content(&self) -> &crate::Text {
        &self.text
    }

    pub(crate) fn into_layer(self) -> crate::elements::AuthoredLayer {
        let Self {
            position,
            text,
            target,
            panel_tag,
        } = self;
        let mut layer =
            crate::elements::AuthoredLayer::new(vec![crate::elements::Element::panel_annotation(
                position, text, panel_tag,
            )]);
        layer.facet_target = target;
        // The selected annotation batch owns the panel or figure clip.
        layer.clip = crate::coordinates::DataClip::Visible;
        layer
    }
}

/// Original-observation overlay for boxplots and violin plots.
///
/// Visible modes draw one fixed-style point for every observation in the same
/// strict sample used by the summary. They do not filter, transform, aggregate,
/// resample, or create a legend identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RawOverlay {
    /// Draw no raw observations. This is the inert default.
    #[default]
    Hidden,
    /// Draw every observation at its exact category or dodge center.
    Points,
    /// Deterministically displace every observation from its center using its
    /// plot-level source-row identity.
    Jittered,
}

impl RawOverlay {
    /// Whether the overlay draws original observations.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        !matches!(self, Self::Hidden)
    }
}

/// Coordinate layout for a categorical heatmap grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeatmapLayout {
    /// Draw every cell in the Cartesian product of observed x and y levels.
    #[default]
    Cartesian,
    /// Draw the lower triangle of one shared family order.
    LowerTriangle {
        /// Whether diagonal coordinates are active cells.
        diagonal: bool,
    },
    /// Draw the upper triangle of one shared family order.
    UpperTriangle {
        /// Whether diagonal coordinates are active cells.
        diagonal: bool,
    },
}

/// Caller-owned annotation for one fully-null Cartesian heatmap row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeatmapNullRowAnnotation {
    row_label: String,
    text: crate::Text,
}

impl HeatmapNullRowAnnotation {
    /// Construct an annotation targeting one normalized heatmap y-category.
    /// Text can replace the complete selected contrast style and line alignment;
    /// row identity remains a semantic string and is validated independently.
    pub fn new(
        row_label: impl Into<String>,
        text: impl Into<crate::Text>,
    ) -> Result<Self, crate::Error> {
        let annotation = Self {
            row_label: row_label.into(),
            text: text.into(),
        };
        Self::validate_row_label(&annotation.row_label)?;
        annotation
            .text
            .validate_content("heatmap fully-null row annotation text")?;
        Ok(annotation)
    }

    /// Normalized y-category targeted by this annotation.
    #[must_use]
    pub fn row_label(&self) -> &str {
        &self.row_label
    }

    /// Borrow the complete text declaration for the merged row.
    pub const fn get_text(&self) -> &crate::Text {
        &self.text
    }

    /// Source view of the text wrapped inside the merged row.
    #[must_use]
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    pub(crate) const fn content(&self) -> &crate::Text {
        &self.text
    }

    pub(crate) fn content_mut(&mut self) -> &mut crate::Text {
        &mut self.text
    }

    pub(crate) fn validate_row_label(value: &str) -> Result<(), crate::Error> {
        if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
            return Err(crate::Error::Data(
                "heatmap fully-null row annotation row label must be nonempty, trimmed, and contain no control characters".into()
            ));
        }
        Ok(())
    }
}

/// Explicit endpoint identities and colors for a dumbbell plot.
///
/// Each exact Color replaces the entire endpoint fill and its literal guide
/// paint. Theme marker geometry and the independent outline still apply.
/// ```
/// use lichtung_plot::{Color, plots::DumbbellEndpoints};
/// let endpoints = DumbbellEndpoints::new(
///     "Before", Color::rgba(20, 80, 140, 128.0 / 255.0)?, "After", Color::rgb(180, 60, 40),
/// )?;
/// assert_eq!(endpoints.left_color().get_alpha(), 128.0 / 255.0);
/// assert_eq!(endpoints.right_color().get_alpha(), 1.0);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// ```compile_fail
/// use lichtung_plot::plots::DumbbellEndpoints;
/// let _ = DumbbellEndpoints::new("Before", (20, 80, 140), "After", (180, 60, 40));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumbbellEndpoints {
    left_label: String,
    left_color: crate::Color,
    right_label: String,
    right_color: crate::Color,
}

impl DumbbellEndpoints {
    /// Construct two explicitly labeled and colored endpoint identities.
    pub fn new(
        left_label: impl Into<String>,
        left_color: crate::Color,
        right_label: impl Into<String>,
        right_color: crate::Color,
    ) -> Result<Self, crate::Error> {
        let endpoints = Self {
            left_label: left_label.into(),
            left_color,
            right_label: right_label.into(),
            right_color,
        };
        if endpoints.left_label.trim().is_empty() || endpoints.right_label.trim().is_empty() {
            return Err(crate::Error::Data(
                "dumbbell endpoint labels must not be empty".into(),
            ));
        }
        if endpoints.left_label.trim() != endpoints.left_label
            || endpoints.right_label.trim() != endpoints.right_label
            || endpoints.left_label.chars().any(char::is_control)
            || endpoints.right_label.chars().any(char::is_control)
        {
            return Err(crate::Error::Data(
                "dumbbell endpoint labels must contain no surrounding whitespace or control characters"
                    .into(),
            ));
        }
        if endpoints.left_label == endpoints.right_label {
            return Err(crate::Error::Data(
                "dumbbell endpoint labels must be distinct".into(),
            ));
        }
        Ok(endpoints)
    }

    /// Verbatim label for the left-value endpoint.
    #[must_use]
    pub fn left_label(&self) -> &str {
        &self.left_label
    }

    /// Complete exact RGBA paint for the left-value endpoint and its guide key.
    #[must_use]
    pub const fn left_color(&self) -> crate::Color {
        self.left_color
    }

    /// Verbatim label for the right-value endpoint.
    #[must_use]
    pub fn right_label(&self) -> &str {
        &self.right_label
    }

    /// Complete exact RGBA paint for the right-value endpoint and its guide key.
    #[must_use]
    pub const fn right_color(&self) -> crate::Color {
        self.right_color
    }

    pub(crate) const fn set_left_color(&mut self, color: crate::Color) {
        self.left_color = color;
    }

    pub(crate) const fn set_right_color(&mut self, color: crate::Color) {
        self.right_color = color;
    }
}

/// Per-stage measurement mode for staged waterfall plots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaterfallMeasure {
    /// Add value to the running series balance (`b + s` to `b + s + v`).
    Relative,
    /// Reset the running series balance to value (`b` to `b + v`, `s = v`).
    Absolute,
    /// Display the current running series balance (`b` to `b + s`) without adding to it.
    Total,
}

impl WaterfallMeasure {
    /// Canonical lowercase name of this measure mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Relative => "relative",
            Self::Absolute => "absolute",
            Self::Total => "total",
        }
    }

    /// Parse a canonical measure spelling (`"relative"`, `"absolute"`, or `"total"`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "relative" => Some(Self::Relative),
            "absolute" => Some(Self::Absolute),
            "total" => Some(Self::Total),
            _ => None,
        }
    }
}

impl std::fmt::Display for WaterfallMeasure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Explicit display options for waterfall plots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct WaterfallDisplayOptions {
    pub(crate) connectors: Option<bool>,
    pub(crate) terminal_total: Option<bool>,
    pub(crate) direction_cues: Option<bool>,
}

/// Caller-owned labels for waterfall base and terminal annotations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaterfallLabels {
    base: crate::Text,
    terminal: crate::Text,
}

impl WaterfallLabels {
    /// Construct verbatim display labels for the base and terminal values.
    /// Each Text retains independent complete appearance and line alignment for
    /// the displayed name plus formatted numeric value. Readers borrow the name.
    pub fn new(
        base: impl Into<crate::Text>,
        terminal: impl Into<crate::Text>,
    ) -> Result<Self, crate::Error> {
        let labels = Self {
            base: base.into(),
            terminal: terminal.into(),
        };
        labels.base.validate_content("waterfall base label")?;
        labels
            .terminal
            .validate_content("waterfall terminal label")?;
        Ok(labels)
    }

    /// Complete declaration for the base or expected output.
    pub const fn get_base(&self) -> &crate::Text {
        &self.base
    }

    /// Complete declaration for the terminal value.
    pub const fn get_terminal(&self) -> &crate::Text {
        &self.terminal
    }

    /// Source view of the label for the base or expected output.
    #[must_use]
    pub fn base(&self) -> &str {
        self.base.as_str()
    }

    /// Verbatim label for the terminal value or final prediction.
    #[must_use]
    pub fn terminal(&self) -> &str {
        self.terminal.as_str()
    }

    pub(crate) fn contents_mut(&mut self) -> [&mut crate::Text; 2] {
        [&mut self.base, &mut self.terminal]
    }

    pub(crate) const fn contents(&self) -> [&crate::Text; 2] {
        [&self.base, &self.terminal]
    }
}

/// Legend policy for a heterogeneous composed canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasLegendPolicy {
    /// Render each panel's own legend.
    #[default]
    PerPlot,
    /// Render one legend after validating that panel legends are compatible.
    Shared,
    /// Suppress Plot legends. Independently placed legend groups remain visible.
    Hidden,
}

/// Semantic composition of one discrete legend, independently of its appearance.
///
/// Standalone plots and facets use their Plot's selection. Canvas PerPlot uses
/// each Plot's selection; Shared uses the Canvas selection for every contributor
/// without changing the stored Plot values. Hidden skips guide-only composition.
/// Continuous color guides keep their own representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendComposition {
    /// Preserve observed identities and complete mark keys in one section.
    #[default]
    Combined,
    /// Explain independent mapped channels in ordered sections within one frame.
    ///
    /// Independent group/hue pairs require an explicitly configured group-style
    /// channel, currently Interaction styles. Unsupported decompositions refuse
    /// before fonts. Same-field channels remain one complete joint section.
    Separate,
}

/// Requested legend placement.
///
/// Inside positions are limited to plot edges so layout can reserve data space
/// without placing the legend in the middle of the main graphic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendPosition {
    /// Use the plot-type default placement.
    #[default]
    Auto,
    /// Inside the axes at the top-left edge.
    InsideTopLeft,
    /// Inside the axes at the top edge.
    InsideTop,
    /// Inside the axes at the top-right edge.
    InsideTopRight,
    /// Inside the axes at the right-top edge.
    InsideRightTop,
    /// Inside the axes at the right edge.
    InsideRight,
    /// Inside the axes at the right-bottom edge.
    InsideRightBottom,
    /// Inside the axes at the bottom-left edge.
    InsideBottomLeft,
    /// Inside the axes at the bottom edge.
    InsideBottom,
    /// Inside the axes at the bottom-right edge.
    InsideBottomRight,
    /// Inside the axes at the left-top edge.
    InsideLeftTop,
    /// Inside the axes at the left edge.
    InsideLeft,
    /// Inside the axes at the left-bottom edge.
    InsideLeftBottom,
    /// Outside the axes in right-side whitespace, aligned to panel top.
    OutsideRightTop,
    /// Outside the axes in right-side whitespace, aligned to panel center.
    OutsideRight,
    /// Outside the axes in right-side whitespace, aligned to panel bottom.
    OutsideRightBottom,
    /// Outside the axes in top whitespace, aligned to panel left.
    OutsideTopLeft,
    /// Outside the axes in top whitespace, aligned to panel center.
    OutsideTop,
    /// Outside the axes in top whitespace, aligned to panel right.
    OutsideTopRight,
    /// Outside the axes in bottom whitespace, aligned to panel left.
    OutsideBottomLeft,
    /// Outside the axes in bottom whitespace, aligned to panel center.
    OutsideBottom,
    /// Outside the axes in bottom whitespace, aligned to panel right.
    OutsideBottomRight,
    /// Outside the axes in left-side whitespace, aligned to panel top.
    OutsideLeftTop,
    /// Outside the axes in left-side whitespace, aligned to panel center.
    OutsideLeft,
    /// Outside the axes in left-side whitespace, aligned to panel bottom.
    OutsideLeftBottom,
}

/// Visibility and placement policy for a plot legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendPolicy {
    /// Use the plot-type default visibility and automatic placement.
    #[default]
    Automatic,
    /// Do not draw a legend.
    Hidden,
    /// Draw the legend at the requested placement.
    Visible(LegendPosition),
}

impl LegendPolicy {
    pub(crate) const fn position(self) -> LegendPosition {
        match self {
            Self::Visible(position) => position,
            Self::Automatic | Self::Hidden => LegendPosition::Auto,
        }
    }
}

impl From<LegendPosition> for LegendPolicy {
    fn from(position: LegendPosition) -> Self {
        Self::Visible(position)
    }
}

macro_rules! define_plot_kinds {
    ($($variant:ident => $documentation:literal),+ $(,)?) => {
        /// Which plot type a [`crate::Plot`] will produce.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum PlotKind {
            $(
                #[doc = $documentation]
                $variant,
            )+
        }
    };
}

define_plot_kinds! {
    Scatter => "Scatter plot.",
    Histogram => "Single-series numeric histogram with an optional KDE-and-rug density composite.",
    Density => "One-dimensional kernel density estimate.",
    Ecdf => "One-dimensional empirical cumulative distribution function.",
    Rugplot => "One-dimensional marginal tick marks placed at each original observation.",
    Eventplot => "Event raster tick marks placed at observed times across one or more lanes.",
    Dotplot => "Binned dot-stack and equal-probability quantile dotplot.",
    Timeline => "Interval spans across categorical lanes or per-entity horizontal bar extents.",
    DataEllipse => "Weighted t or normal ellipse, or a data-distance circle.",
    CovarianceEllipse => "Paired observations or supplied covariance scatter.",
    Ohlc => "Open-high-low-close candlestick or tick bars at observed continuous or temporal coordinates.",
    Qq => "Quantile-quantile plot against a standard normal distribution.",
    PointInterval => "Point estimates with explicit lower and upper interval bounds.",
    Errorbar => "Two-dimensional Cartesian errorbar plot with horizontal, vertical, or dual-axis error arms.",
    Line => "Grouped ordered numeric series with optional precomputed ribbons.",
    Step => "Ordered observation step plot with pre, post, or mid transitions.",
    Stairs => "Stepped interval plot defined by n+1 monotonic edges and n supplied values.",
    PartialDependence => "Supplied individual and population response paths.",
    SummaryLine => "Grouped repeated-observation summary series with optional interval bands.",
    Trajectory => "Explicit-group repeated trajectories with neutral connectors.",
    Stackplot => "Stacked areas on ordered quantitative support.",
    Horizon => "Signed, folded bands on shared predictor strips.",
    Area => "Filled area between a curve and a constant or per-observation baseline.",
    Ribbon => "Ordered lower-to-upper filled band with optional endpoint mask and orientation.",
    FillBetween => "Filled region between two potentially crossing curves with optional condition or mask.",
    LinePath => "Numeric paths in source-row order with optional group keys.",
    Stem => "Two-dimensional stem/lollipop plot with explicit baseline, segment stems, and optional point heads.",
    Strip => "Individual observation strip plot on a categorical or native-scale axis with composable position adjustments.",
    Interaction => "Precomputed interaction profiles with explicit bounds and optional closed trace styles.",
    Coefficient => "Named model coefficients with optional drawable bounds.",
    Forest => "Complete interval estimates with an explicit scientific null.",
    Dumbbell => "Horizontal paired endpoint estimates with optional replicate identity.",
    ConfusionMatrix => "Actual by predicted classification matrix.",
    Heatmap => "Categorical grid with a continuous numeric fill.",
    CalendarHeatmap => "Gregorian calendar grid organized by year, week column, and weekday row.",
    Bar => "Bar plot with CI error bars.",
    HorizontalBar => "Horizontal bar plot.",
    StackedBar => "Stacked vertical bar plot using one categorical series.",
    StackedHorizontalBar => "Stacked horizontal bar plot using one categorical series.",
    Boxplot => "Box-and-whisker plot.",
    Boxenplot => "Deep-quantile letter-value plot (boxenplot).",
    Violin => "Sample or supplied violin profiles with mirrored, single-sided or split bodies.",
    Ridgeline => "Stacked density profiles along horizontal measurement x and vertical category baselines.",
    Raincloud => "One-sided KDE clouds with separated summaries and complete observation strips.",
    Regression => "Regression plot (scatter + fit line).",
    Marginal => "Marginal plot (marginal histograms + central scatter).",
    Matrix => "Scatter matrix (small multiples).",
    Beeswarm => "Categorical rows of collision-separated points with continuous x and color values.",
    Waffle => "Exact counts or apportioned mass on a grid.",
    Waterfall => "Cumulative changes, resets and totals by stage and series.",
    Euler => "Area-fitted Euler and schematic Venn diagrams.",
    Upset => "Set-intersection plot with intersection bars, set-size bars, membership matrix, and optional attribute panels.",
    StageFunnel => "Ordered stage retention and volume funnel with width or area encoding.",
    Indicator => "Single-metric indicator displaying a scalar or explicitly reduced value and optional absolute or relative delta.",
    Table => "Native table of independently editable cells.",
    Drawing => "Blank authorable 2D drawing area with opt-in scientific axes.",
}

impl PlotKind {
    pub(crate) const fn markers_visible_by_default(self) -> bool {
        !matches!(self, Self::Step | Self::PartialDependence)
    }

    pub(crate) const fn uses_heatmap(self) -> bool {
        matches!(self, Self::Heatmap | Self::ConfusionMatrix)
    }

    /// Families whose native continuous guide has its own outside track.
    pub(crate) const fn has_colorbar_track(self) -> bool {
        matches!(
            self,
            Self::Heatmap | Self::ConfusionMatrix | Self::CalendarHeatmap | Self::Beeswarm
        )
    }

    /// Channel used by a scalar primary color guide and its format binding.
    pub(crate) const fn primary_color_channel(self) -> crate::scales::ScaleChannel {
        use crate::scales::ScaleChannel;
        match self {
            Self::Heatmap | Self::ConfusionMatrix | Self::CalendarHeatmap => {
                ScaleChannel::FillColor
            }
            _ => ScaleChannel::PointColor,
        }
    }

    /// The canonical name of the actual plot family.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scatter => "scatter",
            Self::Histogram => "histogram",
            Self::Density => "density",
            Self::Ecdf => "ecdf",
            Self::Rugplot => "rugplot",
            Self::Eventplot => "eventplot",
            Self::Dotplot => "dotplot",
            Self::Timeline => "timeline",
            Self::DataEllipse => "data_ellipse",
            Self::CovarianceEllipse => "covariance_ellipse",
            Self::Ohlc => "ohlc",
            Self::Qq => "qq",
            Self::PointInterval => "point_interval",
            Self::Errorbar => "errorbar",
            Self::Line => "line",
            Self::Step => "step",
            Self::Stairs => "stairs",
            Self::PartialDependence => "partial_dependence",
            Self::SummaryLine => "summary_line",
            Self::Trajectory => "trajectory",
            Self::Stackplot => "stackplot",
            Self::Horizon => "horizon",
            Self::Area => "area",
            Self::Ribbon => "ribbon",
            Self::FillBetween => "fill_between",
            Self::LinePath => "line_path",
            Self::Stem => "stem",
            Self::Strip => "strip",
            Self::Interaction => "interaction",
            Self::Coefficient => "coefficient",
            Self::Forest => "forest",
            Self::Dumbbell => "dumbbell",
            Self::ConfusionMatrix => "confusion_matrix",
            Self::Heatmap => "heatmap",
            Self::CalendarHeatmap => "calendar_heatmap",
            Self::Bar => "bar",
            Self::HorizontalBar => "horizontal_bar",
            Self::StackedBar => "stacked_bar",
            Self::StackedHorizontalBar => "stacked_horizontal_bar",
            Self::Boxplot => "boxplot",
            Self::Boxenplot => "boxenplot",
            Self::Violin => "violin",
            Self::Ridgeline => "ridgeline",
            Self::Raincloud => "raincloud",
            Self::Regression => "regression",
            Self::Marginal => "marginal",
            Self::Matrix => "matrix",
            Self::Beeswarm => "beeswarm",
            Self::Waffle => "waffle",
            Self::Waterfall => "waterfall",
            Self::Euler => "euler",
            Self::Upset => "upset",
            Self::StageFunnel => "stage_funnel",
            Self::Indicator => "indicator",
            Self::Drawing => "drawing",
            Self::Table => "table",
        }
    }

    pub(crate) const fn uses_unified_series(self) -> bool {
        matches!(
            self,
            Self::Bar
                | Self::HorizontalBar
                | Self::Stackplot
                | Self::StackedBar
                | Self::StackedHorizontalBar
                | Self::Boxplot
                | Self::Boxenplot
                | Self::Violin
                | Self::Ridgeline
                | Self::Raincloud
                | Self::Waterfall
                | Self::StageFunnel
        )
    }

    pub(crate) const fn supports_significance_annotations(self) -> bool {
        self.admits_attached_significance() || self.admits_pairwise_significance()
    }

    pub(crate) const fn legend_default(self, explicit_y_limits: bool) -> LegendDefault {
        match self {
            Self::HorizontalBar | Self::StackedHorizontalBar | Self::Dumbbell => {
                LegendDefault::TopRight(LegendClearance::HorizontalMaximum)
            }
            Self::Bar
            | Self::StackedBar
            | Self::Line
            | Self::PartialDependence
            | Self::SummaryLine
            | Self::Trajectory
            | Self::Stackplot
            | Self::LinePath
            | Self::Stem
            | Self::Interaction
            | Self::Boxplot
            | Self::Violin
            | Self::Raincloud
            | Self::Regression => LegendDefault::TopRight(LegendClearance::VerticalMaximum),
            Self::Scatter | Self::Marginal if !explicit_y_limits => {
                LegendDefault::TopRight(LegendClearance::VerticalMaximum)
            }
            Self::Matrix => LegendDefault::SelfManaged,
            _ => LegendDefault::LowestOverlap,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LegendDefault {
    LowestOverlap,
    TopRight(LegendClearance),
    SelfManaged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LegendClearance {
    HorizontalMaximum,
    VerticalMaximum,
}

use crate::Error;

/// A short borrow of one root-issued allocation and its canonical occurrence.
/// Geometry, domains and dimensions have exactly one owner: the allocation.
pub(crate) struct PlotMeasureContext<'v, 'src> {
    pub(crate) registered: &'v crate::orchestrator::registration::PlotRegistration<'src>,
    pub(crate) assignment: crate::orchestrator::assignment::RootPlotAssignmentRef<'v>,
    pub(crate) canvas: Option<&'src crate::Canvas>,
    pub(crate) text: &'v crate::text::TextService,
    pub(crate) operation: &'v crate::font::canonical::OperationContext,
    pub(crate) intrinsic: &'v crate::orchestrator::root::PlotIntrinsics,
    pub(crate) guides: crate::decorations::legend::discrete::scoped::GuideConsumption<'v>,
    pub(crate) fit_scope: &'v crate::layout::fit::FitScope,
}

impl<'v, 'src> PlotMeasureContext<'v, 'src> {
    pub(crate) const fn fit_scope(&self) -> &'v crate::layout::fit::FitScope {
        self.fit_scope
    }

    pub(crate) const fn intrinsic(&self) -> &'v crate::orchestrator::root::PlotIntrinsics {
        self.intrinsic
    }

    pub(crate) fn family(&self) -> Result<crate::orchestrator::registration::FamilyRef<'v>, Error> {
        crate::layout::interior::InteriorRoute::classify(self.registered.family.kind())
            .validate(self.registered.source)?;
        self.registered.family()
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the fixed fallible axis-pair interface projects prepared operands without adding validation"
    )]
    pub(crate) fn axis_pair(
        &self,
        scope: crate::orchestrator::assignment::AxisPairScope,
    ) -> Result<crate::orchestrator::assignment::AxisPairRef<'v>, Error> {
        use crate::layout::AxisSide::{Bottom, Left};
        use crate::orchestrator::assignment::{AssignedAxisRef, AxisDomainAssignments as D};
        use crate::orchestrator::assignment::{AxisPairRef, AxisPairScope as S};
        use crate::orchestrator::registration::{AxisSlot as A, MarginalStrip};
        let axes = &self.registered.axes;
        let source = self.registered.source;
        let pair = match (scope, &self.assignment.local.domains) {
            (S::Pair, D::Pair(domains)) => {
                [(A::Pair(Bottom), &domains[0]), (A::Pair(Left), &domains[1])]
            }
            (S::MarginalCentral, D::Marginal { central, .. }) => [
                (A::MarginalCentral(Bottom), &central[0]),
                (A::MarginalCentral(Left), &central[1]),
            ],
            (
                S::MarginalTop,
                D::Marginal {
                    central,
                    strip_density,
                    ..
                },
            ) => [
                (A::MarginalCentral(Bottom), &central[0]),
                (
                    A::MarginalStripDensity(MarginalStrip::Top),
                    strip_density[0]
                        .as_ref()
                        .expect("native Marginal density axis"),
                ),
            ],
            (
                S::MarginalRight,
                D::Marginal {
                    central,
                    strip_density,
                    ..
                },
            ) => [
                (
                    A::MarginalStripDensity(MarginalStrip::Right),
                    strip_density[1]
                        .as_ref()
                        .expect("native Marginal density axis"),
                ),
                (A::MarginalCentral(Left), &central[1]),
            ],
            (S::MatrixCell { x, y }, D::Matrix { variables, .. }) => [x, y].map(|slot| {
                (
                    A::MatrixVariable(slot),
                    variables[slot].as_ref().expect("active Matrix variable"),
                )
            }),
            (
                S::MatrixDiagonalDensity { variable },
                D::Matrix {
                    variables,
                    diagonal_density,
                    ..
                },
            ) => [
                (
                    A::MatrixVariable(variable),
                    variables[variable]
                        .as_ref()
                        .expect("active Matrix variable"),
                ),
                (
                    A::MatrixDiagonalDensity(variable),
                    diagonal_density[variable]
                        .as_ref()
                        .expect("active Matrix diagonal"),
                ),
            ],
            _ => unreachable!("axis pair belongs to the selected interior route"),
        };
        Ok(AxisPairRef {
            axes: pair.map(|(slot, domain)| AssignedAxisRef {
                base: axes.axis_at(source, slot),
                domain,
            }),
        })
    }

    pub(crate) fn data(&self) -> Result<crate::data::PlotData<'src, 'v>, Error> {
        self.registered.data(self.operation)
    }

    pub(crate) fn request(&self) -> crate::text::TextRequestContext<'v, 'src> {
        crate::text::TextRequestContext::new(&self.registered.appearance, self.text)
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "native measurements share the existing fallible range-reader interface"
    )]
    pub(crate) fn axis_range(&self, side: crate::layout::AxisSide) -> Result<(f64, f64), Error> {
        use crate::orchestrator::assignment::AxisDomainAssignments;
        let index = usize::from(side == crate::layout::AxisSide::Left);
        let pair = match &self.assignment.local.domains {
            AxisDomainAssignments::Pair(pair) => pair,
            AxisDomainAssignments::Marginal { central, .. } => central,
            AxisDomainAssignments::Matrix { .. } => {
                unreachable!("Matrix selects an indexed axis pair")
            }
        };
        Ok(pair[index].extent.pair())
    }

    pub(crate) fn prepared_category_labels(
        &self,
        side: usize,
    ) -> Option<&'v [crate::layout::AxisTick]> {
        Some(&self.registered.axes.coordinate()?.categories(side)?.ticks)
    }

    pub(crate) fn semantic_inputs(
        &self,
        scope: crate::orchestrator::assignment::AxisPairScope,
    ) -> Result<[crate::layout::AxisSemanticInputs; 2], Error> {
        use crate::orchestrator::assignment::AssignedAxisRef;

        let mut inputs = self
            .axis_pair(scope)?
            .axes
            .map(AssignedAxisRef::semantic_inputs);
        for (side, input) in inputs.iter_mut().enumerate() {
            input
                .text_layout
                .clone_from(&self.registered.appearance.text_layouts.ticks[side]);
        }
        Ok(inputs)
    }
}

/// Current constrained interior result. FitOutcome/PlanError distinguish measured,
/// terminal fit and fatal outcomes; provisional misses belong to FeedbackRound.
/// Point/path families retain selected marks and annotations; other marks remain combined.
#[derive(Debug)]
pub(crate) struct PlotRenderResult {
    pub(crate) layout: Layout,
    pub(crate) axes: Option<crate::layout::AxisSystemPlan>,
    pub(crate) grid_axis_gutters: Option<[f64; 4]>,
    pub(crate) x_domain: AxisDomain,
    pub(crate) y_domain: AxisDomain,
    pub(crate) significance: Option<SignificancePlan>,
    pub(crate) discrete_guide:
        Option<std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
    pub(crate) decoration_mode: DecorationMode,
    pub(crate) x_tick_keys: Option<Vec<String>>,
    pub(crate) y_tick_keys: Option<Vec<String>>,
    pub(crate) deferred_annotation_text: Vec<crate::layout::DeferredAnnotationTextPlan>,
    pub(crate) producer_text: Vec<crate::render::backend::PlacedText>,
    pub(crate) panel_text: Vec<crate::decorations::panel_text::PlotTextAnnotationPlan>,
    pub(crate) self_managed_legend: Option<std::sync::Arc<crate::decorations::legend::Legend>>,
    pub(crate) matrix_axes: Option<std::sync::Arc<crate::plots::matrix::MatrixAxisPlan>>,
    pub(crate) marks: Option<std::sync::Arc<crate::layout::interior::SelectedMarkPlan>>,
    pub(crate) annotations: Option<std::sync::Arc<crate::layout::interior::SelectedAnnotationPlan>>,
    pub(crate) numeric_presentation:
        Option<std::sync::Arc<crate::numeric::set::NumericPresentation>>,
    pub(crate) primary_context: Option<crate::elements::primary_emit::PrimaryRenderContext>,
    pub(crate) borrowed_axes: Option<Box<[Option<crate::layout::panel::BorrowedAxisSource>; 2]>>,
    /// Pre-evaluated nonlinear primary tick coordinates retained for frozen
    /// finalized borrowing even when no live Canvas axis referenced this panel.
    pub(crate) frozen_primary_scaled: [Option<crate::layout::panel::CapturedAxisScaled>; 2],
    pub(crate) secondary_axes:
        Option<std::sync::Arc<Vec<crate::elements::projection::CapturedSecondaryAxis>>>,
    pub(crate) upset_attribute_rects: Vec<crate::layout::PixelRect>,
}

/// Semantic kind of one renderer-resolved axis domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AxisDomain {
    Continuous,
    Categorical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecorationMode {
    Standard,
    /// The panel owns its surface and guides but has no scientific axes.
    Axisless,
    /// A linked scientific child paints the panel and axes. The parent
    /// still owns guides for its remaining native marks.
    ChildAxes,
    SelfManaged,
}

impl PlotRenderResult {
    pub(crate) fn draw_body(
        &self,
        owner: &crate::layout::PanelPath,
        source: &crate::builder::PlotDescription,
        backend: &mut dyn crate::render::backend::Backend,
        significance_visible: bool,
    ) -> Result<DecorationMode, Error> {
        let annotations = self
            .annotations
            .as_ref()
            .ok_or_else(|| Error::Render("selected annotation payload is missing".into()))?;
        if let Some(extras) = &annotations.extras {
            if extras.has_grids() {
                crate::render::backend::with_paint(
                    backend,
                    owner,
                    crate::layout::PaintRole::Annotation,
                    None,
                    |backend| extras.draw_grids(backend),
                )?;
            }
        }
        if let Some(authored) = &annotations.authored {
            if !authored.before_primary.is_empty() {
                crate::render::backend::with_paint(
                    backend,
                    owner,
                    crate::layout::PaintRole::Annotation,
                    None,
                    |backend| {
                        crate::orchestrator::elements_draw::replay_added_ops(
                            &authored.before_primary,
                            backend,
                            annotations,
                        )
                    },
                )?;
            }
        }
        // Line and Bar prepare independent point layers in the same mark
        // plan. Removing the primary retires only its part of that plan.
        let primary = source.primary_present_spec();
        if primary || !source.point_layers().is_empty() || !source.bar_point_layers().is_empty() {
            let marks = self
                .marks
                .as_ref()
                .ok_or_else(|| Error::Render("selected mark payload is missing".into()))?;
            let domain_clip = annotations
                .extras
                .as_ref()
                .and_then(|extras| extras.host_domain_clip());
            if let Some(pctx) = &self.primary_context {
                let mut wrapped = crate::elements::primary_emit::PrimaryOverrideBackend::new(
                    backend, source, pctx,
                )
                .with_domain_clip(domain_clip)
                .with_line_gaps(
                    annotations
                        .authored
                        .as_ref()
                        .and_then(|a| a.primary_gaps.as_ref()),
                );
                if let Some(plan) = self.significance.as_ref().filter(|_| primary) {
                    wrapped.bind_brackets(plan, significance_visible)?;
                }
                marks.draw(owner, source, &mut wrapped)?;
                wrapped.finish();
            } else if !primary || source.primary_visible_spec() {
                marks.draw(owner, source, backend)?;
            }
        }
        crate::render::backend::with_paint(
            backend,
            owner,
            crate::layout::PaintRole::Annotation,
            None,
            |backend| annotations.draw_after(backend),
        )?;
        Ok(self.decoration_mode)
    }

    pub(crate) fn new(
        layout: Layout,
        discrete_guide: Option<std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
    ) -> Self {
        Self {
            layout,
            axes: None,
            grid_axis_gutters: None,
            x_domain: AxisDomain::Continuous,
            y_domain: AxisDomain::Continuous,
            significance: None,
            discrete_guide,
            decoration_mode: DecorationMode::Standard,
            x_tick_keys: None,
            y_tick_keys: None,
            deferred_annotation_text: Vec::new(),
            producer_text: Vec::new(),
            panel_text: Vec::new(),
            self_managed_legend: None,
            matrix_axes: None,
            marks: None,
            annotations: None,
            numeric_presentation: None,
            primary_context: None,
            borrowed_axes: None,
            frozen_primary_scaled: [None, None],
            secondary_axes: None,
            upset_attribute_rects: Vec::new(),
        }
    }

    pub(crate) fn with_self_managed_decorations(mut self) -> Self {
        self.decoration_mode = DecorationMode::SelfManaged;
        self
    }

    pub(crate) fn with_resolved_axis_keys(
        mut self,
        x_keys: Vec<String>,
        y_keys: Vec<String>,
    ) -> Self {
        self.x_tick_keys = Some(x_keys);
        self.y_tick_keys = Some(y_keys);
        self
    }
}
