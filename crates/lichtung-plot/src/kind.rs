//! Plot-family markers and sealed configuration capabilities.
//!
//! Constructors return `Plot` values carrying one of these zero-sized markers.
//! [`crate::kind::Any`] is the explicit erased marker used by heterogeneous storage.

mod sealed {
    pub trait Sealed: Clone {
        fn into_erased(plot: crate::Plot<Self>) -> crate::Plot<super::Any>
        where
            Self: super::Marker;
    }
}

/// A marker admitted as the family parameter of [`crate::Plot`].
///
/// This trait is sealed; callers can use its bound but cannot add plot families.
pub trait Marker: sealed::Sealed + Clone {
    // Distinguish the independent-series constructor from the optional
    // series setter in downstream adapters without a second family list.
    #[doc(hidden)]
    type SeriesMode: Clone;
}

/// An exact plot-family marker that can cross the explicit erasure boundary.
///
/// This trait is sealed. It is implemented by every concrete plot-family marker
/// and is deliberately not implemented by [`Any`].
pub trait ExactFamily: Marker {
    /// Semantic family selected by this marker's constructors.
    const KIND: crate::plots::PlotKind;
    /// Whether member edits require synchronous regeneration of mounted drawings.
    #[doc(hidden)]
    const MAPPED: bool = false;
}

/// Exact families that can become a Drawing with infallible member edits.
/// A mounted drawing with a fallible factory cannot use that editing contract.
pub trait IntoDrawing: ExactFamily {}

/// The erased plot-family marker used by heterogeneous storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Any;

impl sealed::Sealed for Any {
    fn into_erased(plot: crate::Plot<Self>) -> crate::Plot<Self> {
        plot
    }
}
impl Marker for Any {
    type SeriesMode = ();
}

/// A native table owns layout cells, without scientific layers or axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Table;

impl sealed::Sealed for Table {
    fn into_erased(plot: crate::Plot<Self>) -> crate::Plot<Any> {
        plot.erase()
    }
}
impl Marker for Table {
    type SeriesMode = ();
}
impl ExactFamily for Table {
    const KIND: crate::plots::PlotKind = crate::plots::PlotKind::Table;
}

macro_rules! markers {
    (@series_mode Stackplot) => { Stackplot };
    (@series_mode LinePath) => { LinePath };
    (@series_mode StageFunnel) => { StageFunnel };
    (@series_mode $other:ident) => { () };
    ($($name:ident => $documentation:literal),+ $(,)?) => {
        $(
            #[doc = $documentation]
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name;

            impl sealed::Sealed for $name {
                fn into_erased(plot: crate::Plot<Self>) -> crate::Plot<Any> {
                    plot.erase()
                }
            }
            impl Marker for $name { type SeriesMode = markers!(@series_mode $name); }
            impl IntoDrawing for $name {}
            impl ExactFamily for $name {
                const KIND: crate::plots::PlotKind = crate::plots::PlotKind::$name;
            }
        )+

        impl crate::spec::PlotKind {
            // Project the same IntoDrawing implementations across erasure.
            // The semantic kind alone cannot distinguish a mounted family.
            pub(crate) const fn admits_into_drawing(self, mapped: bool) -> bool {
                matches!((self, mapped), $((<$name as ExactFamily>::KIND, <$name as ExactFamily>::MAPPED))|+)
            }
        }
    };
}

markers! {
    Scatter => "Scatter-plot family marker.",
    Histogram => "Histogram family marker for sample-derived or caller-computed geometry.",
    Density => "Density-plot family marker.",
    Ecdf => "Empirical cumulative distribution family marker.",
    Rugplot => "Standalone one-dimensional rugplot family marker.",
    Eventplot => "Event raster (eventplot) family marker.",
    Dotplot => "Dotplot and equal-probability quantile dotplot family marker.",
    Timeline => "Timeline interval-span family marker.",
    DataEllipse => "Statistical ellipse or data-distance circle.",
    CovarianceEllipse => "Paired scatter or supplied covariance ellipse.",
    Ohlc => "Open-high-low-close candlestick and tick-bar family marker.",
    Qq => "Normal Q-Q plot family marker.",
    PointInterval => "Point-interval family marker.",
    Errorbar => "Two-dimensional Cartesian errorbar family marker.",
    Line => "Ordinary line-series family marker.",
    Step => "Ordered observation step-plot family marker.",
    Stairs => "Stepped-interval family marker.",
    PartialDependence => "Partial dependence and individual conditional expectation paths.",
    SummaryLine => "Sample-derived grouped summary-line family marker.",
    Trajectory => "Repeated-trajectory family marker.",
    Stackplot => "Stacked areas on ordered quantitative support.",
    Horizon => "Signed, folded bands on shared predictor strips.",
    Area => "Filled area plot marker.",
    Ribbon => "Ordered ribbon band plot marker.",
    FillBetween => "Two-curve fill-between plot marker.",
    LinePath => "Source-ordered line-path family marker.",
    Stem => "Two-dimensional stem/lollipop family marker.",
    Strip => "Individual observation strip-plot family marker.",
    Interaction => "Interaction-profile family marker.",
    Coefficient => "Coefficient-plot family marker.",
    Forest => "Forest-plot family marker.",
    Dumbbell => "Dumbbell-plot family marker.",
    ConfusionMatrix => "Classification confusion matrix family marker.",
    Heatmap => "Heatmap family marker.",
    CalendarHeatmap => "Gregorian calendar heatmap family marker.",
    Bar => "Vertical ordinary-bar family marker.",
    HorizontalBar => "Horizontal ordinary-bar family marker.",
    StackedBar => "Vertical stacked-bar family marker.",
    StackedHorizontalBar => "Horizontal stacked-bar family marker.",
    Boxplot => "Boxplot family marker.",
    Boxenplot => "Deep-quantile boxenplot family marker.",
    Violin => "Mirrored-violin family marker.",
    Ridgeline => "Stacked ridgeline density-profile family marker.",
    Raincloud => "Raincloud family marker for sample-derived or caller-computed geometry.",
    Regression => "Regression-plot family marker.",
    Marginal => "Marginal-plot family marker.",
    Matrix => "Scatter-matrix family marker.",
    Beeswarm => "Beeswarm-plot family marker.",
    Waffle => "Integer-grid composition plot.",
    Waterfall => "Waterfall-plot family marker.",
    Euler => "Euler and Venn diagram family marker.",
    Upset => "UpSet set-intersection family marker.",
    StageFunnel => "Stage-funnel family marker.",
    Indicator => "Single-metric indicator family marker.",
    Drawing => "Blank authorable 2D drawing area marker (`01`).",
}

/// Sample distributions that accept nonnegative mass weights.
pub trait DistributionSamples: Marker {}

impl DistributionSamples for Histogram {}
impl DistributionSamples for Density {}
impl DistributionSamples for Ecdf {}

macro_rules! capabilities {
    ($($name:ident $(<$assoc:ident = $ty:ty>)?, $documentation:literal => [$($marker:ident),* $(,)?]);+ $(;)?) => {
        $(
            #[doc = $documentation]
            pub trait $name: Marker $(<$assoc = $ty>)? {}
            $(impl $name for $marker {})*
        )+

        #[derive(Clone, Copy)]
        pub(crate) enum Capability {
            $($name),+
        }

        impl Capability {
            pub(crate) const fn admits(self, kind: crate::spec::PlotKind) -> bool {
                match self {
                    $(Self::$name => matches!(kind, $(crate::spec::PlotKind::$marker)|*)),+
                }
            }
        }
    };
}

capabilities! {
    SourceRows, "Plots that accept aligned source-row identities." => [
        Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, PointInterval, Errorbar, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest,
        Dumbbell, Heatmap, ConfusionMatrix, CalendarHeatmap, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline,
        Raincloud, Regression, Marginal, Matrix, Beeswarm, Waffle, Waterfall, StageFunnel, Upset, Euler, Indicator, Drawing, Table,
    ];
    Positioned, "Plots that support position adjustments on prepared marks." => [Scatter, Strip, Errorbar, Histogram, Density, Dotplot, Bar, HorizontalBar, Violin];
    ObservationPoints, "Observation-point plots with per-point size, color, and label channels." => [Scatter, Strip];
    KernelDensity, "Plots with native one-dimensional sample density estimation." => [
        Density, Histogram, Violin, Ridgeline, Raincloud, Marginal, Matrix,
    ];
    Hue, "Plots that accept categorical color identity." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Area, Ribbon, FillBetween, Timeline, Line, SummaryLine, Step, Trajectory, LinePath, Stem, Interaction, Marginal, Matrix, Drawing,
    ];
    Group, "Plots that accept graphical grouping identity." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Stackplot, Horizon, Area, Ribbon, FillBetween, Line, SummaryLine, Step, Stem, Marginal, Matrix, Dumbbell, Drawing,
    ];
    Series, "Plot markers that expose one optional positioned categorical series; precomputed raincloud geometry and legacy delta waterfalls reject it during preflight." => [
        Bar, HorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Waterfall, StageFunnel,
    ];
    ContinuousColor, "Plots that configure a continuous color channel." => [
        Heatmap, ConfusionMatrix, CalendarHeatmap, Beeswarm, Scatter, Strip, Drawing, Line, LinePath,
    ];
    NumericX, "Plots that can expose a numeric horizontal axis." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, PointInterval, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Coefficient, Forest, Dumbbell,
        HorizontalBar, StackedHorizontalBar, Regression, Marginal, Beeswarm, Waterfall, StageFunnel, Drawing,
        Bar, StackedBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud,
    ];
    NumericY, "Plots that can expose a numeric vertical axis." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Interaction, Bar, StackedBar,
        Boxplot, Boxenplot, Violin, Raincloud, Regression, Marginal, Drawing,
        HorizontalBar, StackedHorizontalBar, PointInterval, Dumbbell, Beeswarm, Ridgeline,
    ];
    CategoricalX, "Plots that can select horizontal categorical labels; Trajectory, Step and SummaryLine check their actual axis." => [
        Errorbar, Rugplot, Eventplot, Horizon, Area, Ribbon, FillBetween, Step, SummaryLine, Trajectory, Stem, Strip, Interaction, Heatmap, ConfusionMatrix, Bar, StackedBar, Boxplot, Boxenplot, Violin, Raincloud, Drawing,
    ];
    XAxisText,"Exact families with actual horizontal coordinate-axis text." => [Scatter, Strip,Errorbar, Histogram,Density,Ecdf,Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween,Qq,PointInterval,Line, PartialDependence, SummaryLine, Step, Stairs,Trajectory,LinePath, Stem,Interaction,Coefficient,Forest,Dumbbell,Heatmap, ConfusionMatrix,CalendarHeatmap,Bar,HorizontalBar,StackedBar,StackedHorizontalBar,Boxplot,Boxenplot,Violin,Ridgeline,Raincloud,Regression,Marginal,Matrix,Beeswarm,Waterfall,StageFunnel,Upset,Euler,Drawing];
    YAxisText,"Exact families with actual vertical coordinate-axis text." => [Scatter, Strip,Errorbar, Histogram,Density,Ecdf,Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween,Qq,PointInterval,Line, PartialDependence, SummaryLine, Step, Stairs,Trajectory,LinePath, Stem,Interaction,Coefficient,Forest,Dumbbell,Heatmap, ConfusionMatrix,CalendarHeatmap,Bar,HorizontalBar,StackedBar,StackedHorizontalBar,Boxplot,Boxenplot,Violin,Ridgeline,Raincloud,Regression,Marginal,Matrix,Beeswarm,Waterfall,StageFunnel,Upset,Euler,Drawing];
    EstimateDetailText,"Estimate families with unavailable-row or adjacent-detail text." => [PointInterval,Coefficient,Forest];
    CategoricalY, "Plots that can select vertical categorical labels." => [
        Errorbar, Rugplot, Eventplot, Area, Ribbon, FillBetween, Timeline, Stem, Strip, PointInterval, Coefficient, Forest, Dumbbell, Heatmap, ConfusionMatrix, HorizontalBar, StackedHorizontalBar, Beeswarm, Ridgeline, Waterfall, StageFunnel, Drawing,
    ];
    Guides, "Plots with at least one numeric axis that accept explicit guides." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, PointInterval, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest,
        Dumbbell, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline, Regression,
        Raincloud, Marginal, Beeswarm, Waterfall, StageFunnel, Drawing,
    ];
    CellOptions, "Heatmap cell presentation and visibility." => [Heatmap, ConfusionMatrix];
    HeatmapOptions, "Heatmap-specific configuration." => [Heatmap];
    NativeScale, "Plots that can position groups at original measured or temporal coordinates." => [
        Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline,
        Raincloud, Beeswarm, Strip, PointInterval, Dumbbell,
    ];
    CategoryOrder, "Plots that consume one primary categorical order." => [
        PointInterval, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, StageFunnel,
    ];
    SignedBars, "Bar plots that consume sign-based coloring." => [HorizontalBar];
    ZeroLine, "Plots that consume an explicit zero reference line." => [
        Stem, PointInterval, HorizontalBar, StackedHorizontalBar, Beeswarm,
    ];
    IntervalArms, "Plots with selectable discrete interval strokes." => [
        PointInterval, Errorbar, Forest, Coefficient, Interaction, Bar, HorizontalBar,
    ];
    EstimateStatus, "Estimate displays that accept availability status." => [
        PointInterval, Coefficient, Forest,
    ];
    Gaps, "Paths with an explicit missing-observation policy." => [Line, Trajectory, LinePath, Errorbar];
    PathStroke, "Observation paths supporting vertex and segment colors." => [Line, LinePath];
    Markers, "Line-like plots with configurable estimate markers." => [Line, SummaryLine, Step, LinePath, Interaction];
    CoefficientOptions, "Coefficient-specific estimate-label configuration." => [
        Coefficient,
    ];
    CategoricalScale, "Plots that consume a complete caller-owned categorical scale." => [
        Scatter, Strip, Errorbar, Line, SummaryLine, Step, Trajectory, LinePath, Stem, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Stackplot, Area, Ribbon, FillBetween, Bar, HorizontalBar, StackedBar,
        StackedHorizontalBar, Boxplot, Boxenplot, Interaction, Violin, Ridgeline, Raincloud, Marginal, Matrix, Waffle, Waterfall, StageFunnel,
        Drawing,
    ];
    TextAnnotation, "Plots with one standard panel that accept corner text." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, PointInterval, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest,
        Dumbbell, Heatmap, ConfusionMatrix, CalendarHeatmap, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline,
        Raincloud, Regression, Marginal, Beeswarm, Waterfall, StageFunnel, Drawing,
    ];
    PointOutline, "Point-rendering families with a configurable outline." => [
        Scatter, Strip, Errorbar, Density, Dotplot, Qq, PointInterval, Line, SummaryLine, Step, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest,
        Dumbbell, Boxplot, Boxenplot, Violin, Raincloud, Regression, Marginal, Matrix, Beeswarm, Drawing,
    ];
    SignificanceStyle, "Plots with configurable significance-mark typography." => [
        Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Raincloud, Coefficient,
    ];

    SeriesKey, "Families with a native whole-series legend symbol." => [Scatter, Strip, Errorbar, Line, SummaryLine, Step, Stem];
    Legend, "Plot families that can produce a configurable legend." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, PointInterval, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Interaction,
        Coefficient, Forest, Dumbbell, Heatmap, ConfusionMatrix, CalendarHeatmap, Bar, HorizontalBar, StackedBar,
        StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Regression, Marginal, Matrix,
        Beeswarm, Waffle, Waterfall, StageFunnel, Upset, Euler, Drawing,
    ];
    PointAlpha, "Plots that accept explicit observation alpha for actual point fills, independently of outlines and supplemental layers." => [
        Scatter, Strip, Dotplot, Errorbar, Qq, PointInterval, Line, SummaryLine, Step, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest,
        Dumbbell, Boxplot, Boxenplot, Violin, Raincloud, Regression, Marginal, Matrix, Beeswarm, Drawing,
    ];
    LineAlpha, "Plots that accept explicit alpha for their admitted scientific strokes, using actual record, Single, series or aggregate units." => [
        PartialDependence, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Timeline, Ohlc, Qq, PointInterval, Line, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Interaction,
        Coefficient, Forest, Dumbbell, Bar, HorizontalBar, Boxplot, Boxenplot, Violin, Raincloud, Regression, Drawing,
    ];
    FillAlpha, "Plots that accept explicit alpha for admitted area/body/cell fills, independently of outlines and supplemental layers." => [
        Histogram, Density, Horizon, Area, Ribbon, FillBetween, Line, SummaryLine, LinePath, Stairs, Heatmap, ConfusionMatrix, CalendarHeatmap, Bar, HorizontalBar, StackedBar, StackedHorizontalBar,
        Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Regression, Marginal, Matrix, Waterfall, StageFunnel, Timeline, Ohlc, Drawing,
    ];
    RawOverlay, "Distribution plots that accept raw-observation overlays." => [
        Boxplot, Violin,
    ];
    Facet, "Plot families supported by generic faceting." => [
        Scatter, Strip, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, PointInterval, Line, SummaryLine, Step, Trajectory, LinePath, Stem, Interaction, Coefficient, Forest,
        Dumbbell, Heatmap, CalendarHeatmap, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline,
        Raincloud, Regression, Beeswarm, Waterfall, StageFunnel, Drawing,
    ];
}

/// Plot families that accept significance annotations with placement `P`.
///
/// This trait is sealed; its implementations are the exact supported
/// plot-family and placement combinations.
pub trait Significance<P>: Marker {}

macro_rules! significance_capability {
    ($placement:ident, $method:ident => [$($marker:ident),+]) => {
        $(impl Significance<crate::elements::$placement> for $marker {})+
        impl crate::spec::PlotKind {
            pub(crate) const fn $method(self) -> bool {
                matches!(self, $(Self::$marker)|+)
            }
        }
    };
}
significance_capability!(Attached, admits_attached_significance => [Bar, HorizontalBar, Coefficient]);
significance_capability!(Pairwise, admits_pairwise_significance => [
    Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Raincloud
]);

/// Marginal with at least one mounted scientific drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MappedMarginal;

impl sealed::Sealed for MappedMarginal {
    fn into_erased(plot: crate::Plot<Self>) -> crate::Plot<Any> {
        plot.erase()
    }
}
impl Marker for MappedMarginal {
    type SeriesMode = ();
}
impl ExactFamily for MappedMarginal {
    const KIND: crate::plots::PlotKind = crate::plots::PlotKind::Marginal;
    const MAPPED: bool = true;
}

/// Marginal plots with native or explicitly mounted scientific regions.
pub trait MarginalFamily: ExactFamily {}
impl MarginalFamily for Marginal {}
impl MarginalFamily for MappedMarginal {}

impl NumericX for MappedMarginal {}
impl NumericY for MappedMarginal {}
impl XAxisText for MappedMarginal {}
impl YAxisText for MappedMarginal {}
impl Guides for MappedMarginal {}
impl CategoricalScale for MappedMarginal {}
impl TextAnnotation for MappedMarginal {}
impl PointOutline for MappedMarginal {}
impl Legend for MappedMarginal {}
impl PointAlpha for MappedMarginal {}
impl FillAlpha for MappedMarginal {}
impl KernelDensity for MappedMarginal {}

/// Matrix with regional rules and fallible member edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MappedMatrix;

impl sealed::Sealed for MappedMatrix {
    fn into_erased(plot: crate::Plot<Self>) -> crate::Plot<Any> {
        plot.erase()
    }
}
impl Marker for MappedMatrix {
    type SeriesMode = ();
}
impl ExactFamily for MappedMatrix {
    const KIND: crate::plots::PlotKind = crate::plots::PlotKind::Matrix;
    const MAPPED: bool = true;
}

/// Matrix plots with either native or explicitly mounted drawings.
pub trait MatrixFamily: ExactFamily {}
impl MatrixFamily for Matrix {}
impl MatrixFamily for MappedMatrix {}

impl XAxisText for MappedMatrix {}
impl YAxisText for MappedMatrix {}
impl CategoricalScale for MappedMatrix {}
impl PointOutline for MappedMatrix {}
impl Legend for MappedMatrix {}
impl PointAlpha for MappedMatrix {}
impl FillAlpha for MappedMatrix {}
impl KernelDensity for MappedMatrix {}

// Adapter inputs are already fallible. Preserve the ordinary generic capability
// bounds while allowing a mounted family to run its factories synchronously.
macro_rules! member_binding {
    ($binding:ident, $apply:ident, $capability:ident, $setter:ident, $input:ty) => {
        #[doc(hidden)]
        pub trait $binding: Marker {
            fn $apply(plot: crate::Plot<Self>, values: $input) -> crate::Result<crate::Plot<Self>>;
        }
        impl<K: $capability> $binding for K {
            fn $apply(plot: crate::Plot<Self>, values: $input) -> crate::Result<crate::Plot<Self>> {
                Ok(plot.$setter(values))
            }
        }
        impl $binding for MappedMarginal {
            fn $apply(plot: crate::Plot<Self>, values: $input) -> crate::Result<crate::Plot<Self>> {
                plot.$setter(values)
            }
        }
        impl $binding for MappedMatrix {
            fn $apply(plot: crate::Plot<Self>, values: $input) -> crate::Result<crate::Plot<Self>> {
                plot.$setter(values)
            }
        }
    };
}
member_binding!(BindHue, bind_hue, Hue, hue, crate::CategoryValues);
member_binding!(BindGroup, bind_group, Group, group, crate::CategoryValues);
member_binding!(
    BindSourceRows,
    bind_source_rows,
    SourceRows,
    source_rows,
    crate::data::SourceRows
);
