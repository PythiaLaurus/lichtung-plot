//! Closed semantic inputs for supported plot families.

pub(crate) mod calendar;
pub(crate) mod dotplot;
pub(crate) mod events;
pub(crate) mod indicator;
pub(crate) mod ohlc;
pub(crate) mod paired;
mod position;
pub(crate) mod samples;
pub(crate) mod series;
pub(crate) mod stage_funnel;
pub(crate) mod timeline;
pub(crate) mod waffle;
pub(crate) use position::PositionLookup;
pub(crate) use position::Positions;

use crate::{
    data::{Bounds, VariableValues},
    plots::{BarInput, CoefficientInput, DumbbellEndpoints, HistogramGeometry, RaincloudGeometry},
    scales::ColorSource,
    CategoryValues, NumericValues,
};

/// Baseline specification for staged waterfall plots.
#[derive(Debug, Clone)]
pub(crate) enum WaterfallBase {
    Scalar(f64),
    Column(NumericValues),
}

/// Closed semantic input for waterfall plots.
#[derive(Debug, Clone)]
pub(crate) enum WaterfallInput {
    Deltas {
        labels: CategoryValues,
        deltas: NumericValues,
        base: f64,
    },
    Stages {
        category: CategoryValues,
        value: NumericValues,
        measure: std::sync::Arc<[crate::spec::WaterfallMeasure]>,
        measure_source: Option<CategoryValues>,
        base: WaterfallBase,
    },
}

impl WaterfallInput {
    pub(crate) const fn category(&self) -> &CategoryValues {
        match self {
            Self::Deltas { labels, .. } => labels,
            Self::Stages { category, .. } => category,
        }
    }

    pub(crate) const fn numeric(&self) -> &NumericValues {
        match self {
            Self::Deltas { deltas, .. } => deltas,
            Self::Stages { value, .. } => value,
        }
    }

    pub(crate) const fn is_stages(&self) -> bool {
        matches!(self, Self::Stages { .. })
    }

    pub(crate) const fn base_column(&self) -> Option<&NumericValues> {
        match self {
            Self::Stages {
                base: WaterfallBase::Column(column),
                ..
            } => Some(column),
            _ => None,
        }
    }
}

/// Closed owned source for a histogram.
#[derive(Debug, Clone)]
pub struct HistogramInput {
    source: HistogramSource,
}

#[derive(Debug, Clone)]
enum HistogramSource {
    Samples {
        values: NumericValues,
        weights: Option<NumericValues>,
        sets: Option<(samples::Sets, std::sync::Arc<CategoryValues>)>,
    },
    Geometry(std::sync::Arc<HistogramGeometry>),
}

impl HistogramInput {
    /// Compute histogram geometry from one numeric sample.
    #[must_use]
    pub fn samples(values: NumericValues) -> Self {
        Self {
            source: HistogramSource::Samples {
                values,
                weights: None,
                sets: None,
            },
        }
    }

    /// Render caller-computed bins and any independently supplied KDE/rug.
    ///
    /// Result geometry from an active KDE overlay contains a displayed curve
    /// and is rejected as raw density input; reconstruct it from the bins and
    /// the result's raw KDE columns to reapply an overlay.
    #[must_use]
    pub fn geometry(input: HistogramGeometry) -> Self {
        Self {
            source: HistogramSource::Geometry(std::sync::Arc::new(input)),
        }
    }

    pub(crate) const fn samples_input(&self) -> Option<&NumericValues> {
        match &self.source {
            HistogramSource::Samples { values, .. } => Some(values),
            HistogramSource::Geometry(_) => None,
        }
    }

    pub(crate) fn weights(&self) -> Option<&NumericValues> {
        match &self.source {
            HistogramSource::Samples { weights, .. } => weights.as_ref(),
            HistogramSource::Geometry(_) => None,
        }
    }

    pub(crate) fn bind_weights(
        &mut self,
        column: NumericValues,
        rows: Option<&crate::data::SourceRows>,
    ) -> crate::Result<()> {
        let HistogramSource::Samples {
            values,
            weights,
            sets,
        } = &mut self.source
        else {
            return Err(crate::Error::Data(
                "histogram: mass weights require samples; supplied geometry has its own heights"
                    .into(),
            ));
        };
        if sets.is_some() {
            return Err(crate::Error::Data(
                "histogram: use sample_weights to bind weights by sample set".into(),
            ));
        }
        samples::validate_weights(&column, values.len(), rows)?;
        *weights = Some(column);
        Ok(())
    }

    pub(crate) fn clear_weights(&mut self) {
        if let HistogramSource::Samples { weights, sets, .. } = &mut self.source {
            *weights = None;
            if let Some((parts, _)) = sets {
                for set in std::sync::Arc::make_mut(parts) {
                    set.weights = None;
                }
            }
        }
    }

    /// Borrow the original supplied geometry, if this is a geometry input.
    pub fn get_geometry(&self) -> Option<&HistogramGeometry> {
        match &self.source {
            HistogramSource::Samples { .. } => None,
            HistogramSource::Geometry(input) => Some(input),
        }
    }

    pub(crate) fn geometry_mut(&mut self) -> Option<&mut HistogramGeometry> {
        match &mut self.source {
            HistogramSource::Samples { .. } => None,
            HistogramSource::Geometry(input) => Some(std::sync::Arc::make_mut(input)),
        }
    }
}

/// Closed owned source for a raincloud plot.
#[derive(Debug, Clone)]
pub struct RaincloudInput {
    source: RaincloudSource,
}

#[derive(Debug, Clone)]
enum RaincloudSource {
    Samples {
        category: Box<Positions>,
        values: NumericValues,
    },
    Geometry(std::sync::Arc<RaincloudGeometry>),
}

impl RaincloudInput {
    /// Compute raincloud geometry from aligned categories and numeric samples.
    #[must_use]
    pub fn samples(category: impl Into<AxisValues>, values: NumericValues) -> Self {
        Self {
            source: RaincloudSource::Samples {
                category: Box::new(Positions::new(category)),
                values,
            },
        }
    }

    /// Render complete caller-computed raincloud geometry.
    #[must_use]
    pub fn geometry(input: RaincloudGeometry) -> Self {
        Self {
            source: RaincloudSource::Geometry(std::sync::Arc::new(input)),
        }
    }

    pub(crate) const fn samples_input(&self) -> Option<(&Positions, &NumericValues)> {
        match &self.source {
            RaincloudSource::Samples { category, values } => Some((category, values)),
            RaincloudSource::Geometry(_) => None,
        }
    }

    pub(crate) fn geometry_input(&self) -> Option<&RaincloudGeometry> {
        match &self.source {
            RaincloudSource::Samples { .. } => None,
            RaincloudSource::Geometry(input) => Some(input),
        }
    }
}

/// Build the flattened row domain and retained matrix axes for bar matrices.
pub(crate) fn bar_matrix_inputs(
    categories: AxisValues,
    series: AxisValues,
    values: crate::data::NdArray<f64, 2>,
    heights: bool,
) -> (AxisValues, BarInput) {
    let flat = crate::NumericValues::nullable(
        if heights { "height" } else { "estimate" },
        values.iter().map(Option::<&f64>::copied),
    );
    matrix_inputs(categories, series, values, flat, heights)
}

pub(crate) fn captured_bar_matrix(
    categories: AxisValues,
    series: AxisValues,
    flat: NumericValues,
    heights: bool,
) -> crate::Result<(AxisValues, BarInput)> {
    let values = crate::spec::BarMatrix::captured(&flat)?;
    let flat = flat.with_value_name(if heights { "height" } else { "estimate" });
    Ok(matrix_inputs(categories, series, values, flat, heights))
}

fn matrix_inputs(
    categories: AxisValues,
    series: AxisValues,
    values: crate::data::NdArray<f64, 2>,
    flat: NumericValues,
    heights: bool,
) -> (AxisValues, BarInput) {
    let category_count = categories.len();
    let series_count = series.len();
    let expanded_series_values = Positions::new(series.clone())
        .groups(false)
        .cloned()
        .unwrap_or_else(|_| {
            crate::CategoryValues::new("series", Vec::<String>::new())
                .expect("empty category vector")
        });
    let mut category_indices = Vec::with_capacity(category_count.saturating_mul(series_count));
    let mut series_indices = Vec::with_capacity(category_count.saturating_mul(series_count));
    for category in 0..category_count {
        for series_index in 0..series_count {
            category_indices.push(category);
            series_indices.push(series_index);
        }
    }
    let expanded_categories = categories
        .select_positions(&category_indices)
        .unwrap_or_else(|_| categories.clone());
    let expanded_series = expanded_series_values
        .select(&series_indices)
        .unwrap_or_else(|_| expanded_series_values.clone());
    let source = if heights {
        crate::spec::BarSource::Heights {
            values: AxisValues::Numeric(flat),
            error: None,
        }
    } else {
        crate::spec::BarSource::Estimates {
            values: flat,
            error: None,
        }
    };
    let input = BarInput {
        source,
        matrix: Some(crate::spec::BarMatrix {
            categories,
            series,
            values,
            heights,
            errors: None,
            expanded_series,
        }),
    };
    (expanded_categories, input)
}

/// Native values accepted by continuous, categorical or temporal plot axes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AxisValues {
    /// Continuous numeric axis values.
    Numeric(NumericValues),
    /// Ordered categorical axis values.
    Category(CategoryValues),
    /// Original non-string category keys.
    Keys(crate::data::RawKeyValues),
    /// Exact proleptic Gregorian calendar dates.
    Date(crate::data::DateValues),
    /// Exact UTC instants with optional source timezone metadata.
    Instant(crate::data::TimeValues),
    /// Exact signed elapsed durations.
    Duration(crate::data::DurationValues),
}

pub(crate) fn axis_value_present(values: &AxisValues, index: usize) -> bool {
    match values {
        AxisValues::Numeric(v) => v.get(index).flatten().is_some_and(f64::is_finite),
        AxisValues::Category(v) => v.get(index).flatten().is_some(),
        AxisValues::Keys(v) => v.get(index).flatten().is_some(),
        AxisValues::Date(v) => v.get(index).flatten().is_some(),
        AxisValues::Instant(v) => v.get(index).flatten().is_some(),
        AxisValues::Duration(v) => v.get(index).flatten().is_some(),
    }
}

impl AxisValues {
    pub(crate) const fn as_numeric(&self) -> Option<&NumericValues> {
        match self {
            Self::Numeric(v) => Some(v),
            _ => None,
        }
    }

    pub(crate) const fn as_category(&self) -> Option<&CategoryValues> {
        match self {
            Self::Category(v) => Some(v),
            _ => None,
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// Sealed trait for ordered quantitative axis values (numeric or exact temporal).
///
/// Rejects [`CategoryValues`] at compile time on plot constructors whose axes
/// must be numeric or temporal, while still admitting pre-constructed
/// [`AxisValues`] for dynamic frontends.
pub trait QuantitativeAxis: sealed::Sealed + Into<AxisValues> {}

impl sealed::Sealed for NumericValues {}
impl QuantitativeAxis for NumericValues {}

impl sealed::Sealed for crate::data::DateValues {}
impl QuantitativeAxis for crate::data::DateValues {}

impl sealed::Sealed for crate::data::TimeValues {}
impl QuantitativeAxis for crate::data::TimeValues {}

impl sealed::Sealed for crate::data::DurationValues {}
impl QuantitativeAxis for crate::data::DurationValues {}

impl sealed::Sealed for AxisValues {}
impl QuantitativeAxis for AxisValues {}

impl From<NumericValues> for AxisValues {
    fn from(values: NumericValues) -> Self {
        Self::Numeric(values)
    }
}

impl From<CategoryValues> for AxisValues {
    fn from(values: CategoryValues) -> Self {
        Self::Category(values)
    }
}

impl From<crate::data::RawKeyValues> for AxisValues {
    fn from(values: crate::data::RawKeyValues) -> Self {
        Self::Keys(values)
    }
}

impl From<crate::data::DateValues> for AxisValues {
    fn from(values: crate::data::DateValues) -> Self {
        Self::Date(values)
    }
}

impl From<crate::data::TimeValues> for AxisValues {
    fn from(values: crate::data::TimeValues) -> Self {
        Self::Instant(values)
    }
}

impl From<crate::data::DurationValues> for AxisValues {
    fn from(values: crate::data::DurationValues) -> Self {
        Self::Duration(values)
    }
}

impl AxisValues {
    /// Semantic value name used for inferred labels.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Numeric(values) => values.name(),
            Self::Category(values) => values.original_name(),
            Self::Keys(values) => values.name(),
            Self::Date(values) => values.name(),
            Self::Instant(values) => values.name(),
            Self::Duration(values) => values.name(),
        }
    }

    pub(crate) fn raw_name(&self) -> &str {
        match self {
            Self::Numeric(values) => values.raw_name(),
            Self::Category(values) => values.name(),
            Self::Keys(values) => values.name(),
            Self::Date(values) => values.name(),
            Self::Instant(values) => values.name(),
            Self::Duration(values) => values.name(),
        }
    }

    /// Number of original slots.
    pub fn len(&self) -> usize {
        match self {
            Self::Numeric(values) => values.len(),
            Self::Category(values) => values.len(),
            Self::Keys(values) => values.len(),
            Self::Date(values) => values.len(),
            Self::Instant(values) => values.len(),
            Self::Duration(values) => values.len(),
        }
    }

    /// Whether there are no original slots.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Actual original numeric axis.
    pub const fn get_numeric(&self) -> Option<&NumericValues> {
        match self {
            Self::Numeric(values) => Some(values),
            _ => None,
        }
    }

    /// Actual original string category axis.
    pub const fn get_category(&self) -> Option<&CategoryValues> {
        match self {
            Self::Category(values) => Some(values),
            _ => None,
        }
    }

    /// Actual original non-string category keys.
    pub const fn get_keys(&self) -> Option<&crate::data::RawKeyValues> {
        match self {
            Self::Keys(values) => Some(values),
            _ => None,
        }
    }

    /// Actual original Gregorian date axis.
    pub const fn get_date(&self) -> Option<&crate::data::DateValues> {
        match self {
            Self::Date(values) => Some(values),
            _ => None,
        }
    }

    /// Actual original UTC instant axis.
    pub const fn get_instant(&self) -> Option<&crate::data::TimeValues> {
        match self {
            Self::Instant(values) => Some(values),
            _ => None,
        }
    }

    /// Actual original elapsed duration axis.
    pub const fn get_duration(&self) -> Option<&crate::data::DurationValues> {
        match self {
            Self::Duration(values) => Some(values),
            _ => None,
        }
    }

    pub(crate) const fn temporal_kind(&self) -> Option<crate::coordinates::time::TemporalKind> {
        use crate::coordinates::time::TemporalKind;
        match self {
            Self::Date(_) => Some(TemporalKind::Date),
            Self::Instant(_) => Some(TemporalKind::Instant),
            Self::Duration(_) => Some(TemporalKind::Duration),
            Self::Numeric(_) | Self::Category(_) | Self::Keys(_) => None,
        }
    }

    /// Reject duplicate original keys on one matrix axis.
    pub fn validate_unique_keys(&self, axis: &str) -> crate::Result<()> {
        let mut seen = std::collections::HashSet::new();
        for slot in 0..self.len() {
            crate::operation::check()?;
            let Some(key) = self.position_key(slot) else {
                continue;
            };
            if !seen.insert(key.clone()) {
                return Err(crate::Error::Data(
                    format!(
                        "bar matrix {axis} axis: duplicate key {}",
                        crate::labels::format_raw_key_identity(&key)
                    )
                    .into(),
                ));
            }
        }
        Ok(())
    }

    /// Original slot validity, independent of finite range.
    pub fn is_valid(&self, index: usize) -> Option<bool> {
        match self {
            Self::Numeric(values) => values.is_valid(index),
            Self::Category(values) => values.is_valid(index),
            Self::Keys(values) => values.is_valid(index),
            Self::Date(values) => values.is_valid(index),
            Self::Instant(values) => values.is_valid(index),
            Self::Duration(values) => values.is_valid(index),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SuppliedIntervals {
    Single(Bounds),
    Levels(crate::data::IntervalBands),
}

impl SuppliedIntervals {
    pub(crate) const fn as_single(&self) -> Option<&Bounds> {
        match self {
            Self::Single(bounds) => Some(bounds),
            Self::Levels(_) => None,
        }
    }

    pub(crate) const fn as_levels(&self) -> Option<&crate::data::IntervalBands> {
        match self {
            Self::Single(_) => None,
            Self::Levels(bands) => Some(bands),
        }
    }
}

/// Owned declaration for a univariate function line (`PlotKind::Line`).
#[derive(Debug, Clone)]
pub(crate) struct LineFunctionInput {
    pub(crate) function: crate::stats::Function,
    pub(crate) domain: crate::stats::CurveDomain,
    pub(crate) sampling: crate::stats::CurveSampling,
}

/// Owned declaration for a normal-direction error band on [`crate::kind::LinePath`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NormalBandInput {
    pub(crate) error: NumericValues,
    pub(crate) metric: crate::plots::NormalMetric,
    pub(crate) normals: Option<crate::data::NdArray<f64, 2>>,
}

/// Owned declaration for a 2D parametric curve (`PlotKind::LinePath`).
#[derive(Debug, Clone)]
pub(crate) struct LinePathFunctionInput {
    pub(crate) function: crate::stats::ParametricFunction,
    pub(crate) domain: crate::stats::CurveDomain,
    pub(crate) sampling: crate::stats::CurveSampling,
}

#[derive(Debug, Clone)]
pub(crate) enum PlotInput {
    Scatter {
        cells: bool,
        x: AxisValues,
        y: AxisValues,
    },
    Histogram {
        input: HistogramInput,
    },
    Density {
        grid: Option<crate::data::EvaluationGrid>,
        values: NumericValues,
        weights: Option<NumericValues>,
    },
    DensityCurve {
        x: NumericValues,
        density: NumericValues,
    },
    Ecdf {
        values: NumericValues,
        weights: Option<NumericValues>,
    },
    Rugplot {
        values: AxisValues,
        side: crate::coordinates::AxisSide,
    },
    Qq {
        values: NumericValues,
    },
    PointInterval {
        estimate: NumericValues,
        category: Positions,
        bounds: SuppliedIntervals,
    },
    Errorbar {
        x: AxisValues,
        y: AxisValues,
        arms: Box<crate::data::ErrorArms>,
    },
    Line {
        x: AxisValues,
        y: AxisValues,
    },
    LineFunction(Box<LineFunctionInput>),
    Step {
        x: AxisValues,
        y: NumericValues,
    },
    Stairs {
        edges: AxisValues,
        values: NumericValues,
        indexed: bool,
    },
    PartialDependence(Box<crate::plots::DependenceInput>),
    SummaryLine {
        x: AxisValues,
        value: NumericValues,
        weights: Option<crate::stats::FitWeights>,
        sampling_units: Option<CategoryValues>,
    },
    Trajectory {
        x: AxisValues,
        y: AxisValues,
        group: CategoryValues,
    },
    Stackplot(Box<crate::plots::stackplot::StackInput>),
    Horizon {
        x: AxisValues,
        value: NumericValues,
    },
    Area {
        x: AxisValues,
        value: NumericValues,
    },
    Ribbon {
        x: AxisValues,
        lower: NumericValues,
        upper: NumericValues,
        mask: Option<crate::BooleanValues>,
    },
    FillBetween {
        x: AxisValues,
        first: NumericValues,
        second: NumericValues,
        condition: Option<crate::plots::FillCondition>,
    },
    LinePath {
        layout: series::PathLayout,
        x: AxisValues,
        y: AxisValues,
        group: Option<CategoryValues>,
    },
    LinePathFunction(Box<LinePathFunctionInput>),
    Stem {
        position: AxisValues,
        value: NumericValues,
        orientation: crate::coordinates::Orientation,
    },
    Strip {
        category: Positions,
        value: NumericValues,
        orientation: crate::coordinates::Orientation,
    },
    Eventplot {
        times: AxisValues,
        layout: events::EventLayout,
        line_offsets: Option<AxisValues>,
        line_lengths: Option<AxisValues>,
        orientation: crate::coordinates::Orientation,
    },
    Dotplot(dotplot::DotplotInput),
    Timeline {
        start: AxisValues,
        span: timeline::TimelineSpanInput,
        lanes: Option<CategoryValues>,
        lane_extent: Option<timeline::TimelineLaneExtent>,
        overlap: crate::plots::TimelineOverlap,
    },
    Euler {
        membership: crate::data::SetMembership,
        weights: Option<NumericValues>,
        spec: crate::plots::euler::EulerSpec,
    },
    Upset {
        membership: crate::data::SetMembership,
        weights: Option<NumericValues>,
        spec: crate::plots::upset::UpsetSpec,
    },
    Ohlc {
        time: AxisValues,
        open: NumericValues,
        high: NumericValues,
        low: NumericValues,
        close: NumericValues,
        style: crate::plots::OhlcStyle,
    },
    Interaction {
        condition: CategoryValues,
        estimate: NumericValues,
        group: CategoryValues,
        bounds: Bounds,
    },
    Coefficient {
        input: CoefficientInput,
        term: CategoryValues,
    },
    Forest {
        estimate: NumericValues,
        term: CategoryValues,
        bounds: Bounds,
        reference: f64,
    },
    Dumbbell {
        category: Positions,
        left: NumericValues,
        right: NumericValues,
        endpoints: DumbbellEndpoints,
    },
    Heatmap {
        confusion: Option<std::sync::Arc<crate::ConfusionInput>>,
        x: CategoryValues,
        y: CategoryValues,
        fill: NumericValues,
    },
    CalendarHeatmap {
        dates: AxisValues,
        values: NumericValues,
    },
    Bar {
        category: Positions,
        input: BarInput,
    },
    HorizontalBar {
        category: Positions,
        input: BarInput,
    },
    StackedBar {
        category: Positions,
        value: NumericValues,
        series: CategoryValues,
    },
    StackedHorizontalBar {
        category: Positions,
        value: NumericValues,
        series: CategoryValues,
    },
    Boxplot {
        category: Positions,
        value: NumericValues,
        sets: Option<samples::Sets>,
    },
    BoxplotSummary {
        summary: crate::plots::BoxSummary,
        category: Positions,
        series: Option<Positions>,
    },
    Boxenplot {
        category: Positions,
        value: NumericValues,
    },
    BoxenplotSummary {
        summary: crate::plots::LetterValues,
        category: Positions,
        series: Option<Positions>,
    },
    Violin {
        category: Positions,
        value: NumericValues,
        sets: Option<samples::Sets>,
    },
    ViolinCurves {
        profiles: crate::plots::DensityProfiles,
        category: Positions,
        series: Option<Positions>,
    },
    Ridgeline {
        category: Positions,
        value: NumericValues,
    },
    RidgelineCurves {
        profiles: crate::plots::DensityProfiles,
        category: Positions,
        series: Option<Positions>,
    },
    Raincloud {
        input: RaincloudInput,
    },
    EllipseSamples {
        x: NumericValues,
        y: NumericValues,
        weights: Option<NumericValues>,
        mode: crate::plots::ellipse::EllipseMode,
    },
    SuppliedEllipse {
        center: [f64; 2],
        covariance: [[f64; 2]; 2],
        n_std: f64,
        weights: Option<NumericValues>,
    },
    Regression {
        x: NumericValues,
        y: NumericValues,
    },
    Marginal {
        x: NumericValues,
        y: NumericValues,
    },
    Matrix {
        variables: VariableValues,
    },
    Beeswarm {
        value: NumericValues,
        category: Positions,
        color: Option<ColorSource>,
    },
    Waffle(crate::input::waffle::WaffleInput),
    Waterfall {
        input: WaterfallInput,
    },
    StageFunnel {
        stage: CategoryValues,
        value: NumericValues,
        series: Option<CategoryValues>,
    },
    Indicator(indicator::IndicatorInput),
    Drawing,
    Table(crate::plots::table::TableData),
}

impl PlotInput {
    // Keep both axes of the grouping key in their original representation.
    // Project them only for the categorical renderer and row selectors.
    fn summary_positions(groups: &crate::data::GroupKeys) -> (Positions, Option<Positions>) {
        let series = crate::plots::violin::curves::series_dim_index(groups.dimensions())
            .map(|i| Positions::new(groups.columns()[i].clone()));
        (Positions::new(groups.columns()[0].clone()), series)
    }

    pub(crate) fn supplied_series(&self) -> Option<&Positions> {
        match self {
            Self::BoxplotSummary { series, .. }
            | Self::BoxenplotSummary { series, .. }
            | Self::ViolinCurves { series, .. }
            | Self::RidgelineCurves { series, .. } => series.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn boxplot_summary(summary: crate::plots::BoxSummary) -> Self {
        let (category, series) = Self::summary_positions(summary.groups());
        Self::BoxplotSummary {
            summary,
            category,
            series,
        }
    }

    pub(crate) fn boxenplot_summary(summary: crate::plots::LetterValues) -> Self {
        let (category, series) = Self::summary_positions(summary.get_centers().groups());
        Self::BoxenplotSummary {
            summary,
            category,
            series,
        }
    }

    pub(crate) fn violin_curves(profiles: crate::plots::DensityProfiles) -> Self {
        let (category, series) = Self::summary_positions(profiles.groups());
        Self::ViolinCurves {
            profiles,
            category,
            series,
        }
    }

    pub(crate) fn ridgeline_curves(profiles: crate::plots::DensityProfiles) -> Self {
        let (category, series) = Self::summary_positions(profiles.groups());
        Self::RidgelineCurves {
            profiles,
            category,
            series,
        }
    }

    pub(crate) fn line_indexed(y: NumericValues) -> Self {
        Self::Line {
            x: y.row_positions().into(),
            y: y.into(),
        }
    }

    /// Grouping positions and their logical axis, before display orientation.
    pub(crate) fn positions(&self) -> Option<(&Positions, usize)> {
        match self {
            Self::Bar { category, .. }
            | Self::StackedBar { category, .. }
            | Self::Boxplot { category, .. }
            | Self::BoxplotSummary { category, .. }
            | Self::Boxenplot { category, .. }
            | Self::BoxenplotSummary { category, .. }
            | Self::Violin { category, .. }
            | Self::ViolinCurves { category, .. } => Some((category, 0)),
            Self::HorizontalBar { category, .. }
            | Self::StackedHorizontalBar { category, .. }
            | Self::Dumbbell { category, .. }
            | Self::PointInterval { category, .. }
            | Self::Beeswarm { category, .. }
            | Self::Ridgeline { category, .. }
            | Self::RidgelineCurves { category, .. } => Some((category, 1)),
            Self::Raincloud { input } => input
                .samples_input()
                .map(|(category, _)| (category, 0))
                .or_else(|| input.geometry_input().map(|g| (&g.data.category, 0))),
            Self::Strip {
                category,
                orientation,
                ..
            } => Some((
                category,
                usize::from(*orientation == crate::coordinates::Orientation::Horizontal),
            )),
            _ => None,
        }
    }

    pub(crate) fn distribution_weights(&self) -> Option<&NumericValues> {
        match self {
            Self::Density { weights, .. } | Self::Ecdf { weights, .. } => weights.as_ref(),
            Self::Histogram { input } => input.weights(),
            _ => None,
        }
    }

    /// Samples whose statistical reduction precedes display conversion.
    pub(crate) fn reduction_samples(&mut self, logical: usize) -> Option<&mut NumericValues> {
        use crate::spec::BarSource;
        if self
            .positions()
            .is_some_and(|(_, position)| position == logical)
        {
            return None;
        }
        match self {
            Self::EllipseSamples { x, y, .. }
            | Self::Regression { x, y }
            | Self::Marginal { x, y } => Some(if logical == 0 { x } else { y }),
            Self::Dotplot(dotplot::DotplotInput::Samples { values, .. })
            | Self::Density { values, .. }
            | Self::Ecdf { values, .. }
            | Self::Qq { values }
            | Self::Boxplot { value: values, .. }
            | Self::Boxenplot { value: values, .. }
            | Self::Ridgeline { value: values, .. }
            | Self::Violin { value: values, .. }
            | Self::StackedBar { value: values, .. }
            | Self::StackedHorizontalBar { value: values, .. } => Some(values),
            Self::SummaryLine { value, .. } if logical == 1 => Some(value),
            Self::Histogram { input } => match &mut input.source {
                HistogramSource::Samples { values, .. } => Some(values),
                HistogramSource::Geometry(_) => None,
            },
            Self::Raincloud { input } => match &mut input.source {
                RaincloudSource::Samples { values, .. } => Some(values),
                RaincloudSource::Geometry(_) => None,
            },
            Self::Bar { input, .. } | Self::HorizontalBar { input, .. } => {
                match &mut input.source {
                    BarSource::Samples { values, .. } => Some(values),
                    BarSource::Estimates { .. }
                    | BarSource::Intervals { .. }
                    | BarSource::Heights { .. }
                    | BarSource::Spans { .. }
                    | BarSource::Counts { .. } => None,
                }
            }
            _ => None,
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::PartialDependence(input) => input.grid.len(),
            Self::Stackplot(input) => input.x.len(),
            Self::EllipseSamples { x, .. }
            | Self::Regression { x, .. }
            | Self::Marginal { x, .. }
            | Self::DensityCurve { x, .. } => x.len(),
            Self::Histogram { input } => input.samples_input().map_or(0, NumericValues::len),
            Self::Density { values, .. }
            | Self::Ecdf { values, .. }
            | Self::Qq { values }
            | Self::Stairs { values, .. } => values.len(),
            Self::PointInterval { estimate, .. }
            | Self::Interaction { estimate, .. }
            | Self::Forest { estimate, .. } => estimate.len(),
            Self::Coefficient { input, .. } => input.values().len(),
            Self::Scatter { x, .. }
            | Self::Horizon { x, .. }
            | Self::Area { x, .. }
            | Self::Ribbon { x, .. }
            | Self::FillBetween { x, .. }
            | Self::Errorbar { x, .. }
            | Self::Line { x, .. }
            | Self::Step { x, .. }
            | Self::SummaryLine { x, .. }
            | Self::Trajectory { x, .. }
            | Self::LinePath { x, .. } => x.len(),
            Self::Stem { position, .. } => position.len(),
            Self::Rugplot { values, .. } => values.len(),
            Self::Strip { category, .. } => category.values().len(),
            Self::Eventplot { times, .. } => times.len(),
            Self::Dotplot(input) => input.row_len(),
            Self::Timeline { start, .. } => start.len(),
            Self::Euler { membership, .. } | Self::Upset { membership, .. } => membership
                .observation_count()
                .or_else(|| membership.entry_count())
                .unwrap_or(0),
            Self::Ohlc { time, .. } => time.len(),
            Self::Dumbbell { left, .. } => left.len(),
            Self::Heatmap { x, .. } => x.len(),
            Self::CalendarHeatmap { dates, .. } => dates.len(),
            Self::Bar { category: x, .. }
            | Self::HorizontalBar { category: x, .. }
            | Self::StackedBar { category: x, .. }
            | Self::StackedHorizontalBar { category: x, .. }
            | Self::Boxplot { category: x, .. }
            | Self::Boxenplot { category: x, .. }
            | Self::Violin { category: x, .. }
            | Self::Ridgeline { category: x, .. }
            | Self::Beeswarm { category: x, .. } => x.values().len(),
            Self::Raincloud { input } => input
                .samples_input()
                .map_or(0, |(category, _)| category.values().len()),
            Self::Matrix { variables } => variables
                .get_at(0)
                .map_or(0, |variable| variable.values.len()),
            Self::Waffle(input) => input.len(),
            Self::Waterfall { input } => input.category().len(),
            Self::StageFunnel { stage, .. } => stage.len(),
            Self::Indicator(input) => input.row_len(),
            Self::ViolinCurves { profiles, .. } | Self::RidgelineCurves { profiles, .. } => {
                profiles.groups().len()
            }
            Self::BoxplotSummary { summary, .. } => summary.groups().len(),
            Self::BoxenplotSummary { summary, .. } => summary.get_centers().len(),
            Self::SuppliedEllipse { .. }
            | Self::Drawing
            | Self::LineFunction(_)
            | Self::LinePathFunction(_) => 0,
            Self::Table(table) => table.shape.0,
        }
    }

    pub(crate) fn rug_axis(&self, axis: usize) -> Option<&AxisValues> {
        let Self::Rugplot { values, side } = self else {
            return None;
        };
        (crate::plots::rugplot::value_axis_index(*side) == axis).then_some(values)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive plot-input x-name dispatch"
    )]
    pub(crate) fn x_name(&self) -> Option<&str> {
        match self {
            Self::PartialDependence(input) => Some(input.grid.raw_name()),
            Self::Stackplot(input) => Some(input.x.raw_name()),
            Self::EllipseSamples { x, .. }
            | Self::Regression { x, .. }
            | Self::Marginal { x, .. }
            | Self::DensityCurve { x, .. } => Some(x.raw_name()),
            Self::Histogram { input } => input.samples_input().map(NumericValues::raw_name),
            Self::Density { values, .. } | Self::Ecdf { values, .. } | Self::Qq { values } => {
                Some(values.raw_name())
            }
            Self::PointInterval { estimate, .. } | Self::Forest { estimate, .. } => {
                Some(estimate.raw_name())
            }
            Self::Coefficient { input, .. } => Some(input.values().raw_name()),
            Self::Scatter { x, .. }
            | Self::Horizon { x, .. }
            | Self::Area { x, .. }
            | Self::Ribbon { x, .. }
            | Self::FillBetween { x, .. }
            | Self::Errorbar { x, .. }
            | Self::Line { x, .. }
            | Self::Step { x, .. }
            | Self::SummaryLine { x, .. }
            | Self::Trajectory { x, .. }
            | Self::LinePath { x, .. } => Some(x.raw_name()),
            Self::Stairs { edges, .. } => Some(edges.raw_name()),
            Self::Interaction { condition, .. } | Self::Heatmap { x: condition, .. } => {
                Some(condition.name())
            }
            Self::CalendarHeatmap { dates, .. } => Some(dates.raw_name()),
            Self::Waterfall { input } => Some(input.category().name()),
            Self::Stem {
                position,
                value,
                orientation,
            } => Some(match orientation {
                crate::coordinates::Orientation::Vertical => position.raw_name(),
                crate::coordinates::Orientation::Horizontal => value.raw_name(),
            }),
            Self::Rugplot { .. } => self.rug_axis(0).map(AxisValues::raw_name),
            Self::Strip {
                category,
                value,
                orientation,
            } => Some(match orientation {
                crate::coordinates::Orientation::Vertical => category.values().raw_name(),
                crate::coordinates::Orientation::Horizontal => value.raw_name(),
            }),
            Self::Eventplot { .. } => self.event_axis_name(0),
            Self::Dotplot(input) => Some(input.measurement().raw_name()),
            Self::Timeline { .. } => self.timeline_axis_name(0),
            Self::Ohlc { time, .. } => Some(time.raw_name()),
            Self::Dumbbell {
                category: condition,
                ..
            }
            | Self::Bar {
                category: condition,
                ..
            }
            | Self::HorizontalBar {
                category: condition,
                ..
            }
            | Self::StackedBar {
                category: condition,
                ..
            }
            | Self::StackedHorizontalBar {
                category: condition,
                ..
            }
            | Self::Boxplot {
                category: condition,
                ..
            }
            | Self::BoxplotSummary {
                category: condition,
                ..
            }
            | Self::Boxenplot {
                category: condition,
                ..
            }
            | Self::BoxenplotSummary {
                category: condition,
                ..
            }
            | Self::Violin {
                category: condition,
                ..
            }
            | Self::ViolinCurves {
                category: condition,
                ..
            }
            | Self::Ridgeline {
                category: condition,
                ..
            }
            | Self::RidgelineCurves {
                category: condition,
                ..
            } => Some(condition.values().raw_name()),
            Self::Raincloud { input } => input
                .samples_input()
                .map(|(category, _)| category.values().raw_name()),
            Self::StageFunnel { value, .. } | Self::Beeswarm { value, .. } => {
                Some(value.raw_name())
            }
            Self::LineFunction(input) => input
                .domain
                .get_nodes()
                .map(NumericValues::raw_name)
                .or(Some("x")),
            Self::LinePathFunction(_) => Some("x"),
            Self::SuppliedEllipse { .. }
            | Self::Matrix { .. }
            | Self::Euler { .. }
            | Self::Upset { .. }
            | Self::Indicator(_)
            | Self::Waffle(_)
            | Self::Drawing
            | Self::Table(_) => None,
        }
    }

    pub(crate) fn y_name(&self) -> Option<&str> {
        match self {
            Self::Scatter { y, .. }
            | Self::Errorbar { y, .. }
            | Self::Line { y, .. }
            | Self::Trajectory { y, .. }
            | Self::LinePath { y, .. } => Some(y.raw_name()),
            Self::PartialDependence(input) => Some(input.response().raw_name()),
            Self::Stackplot(input) => Some(input.value.raw_name()),
            Self::Horizon { value, .. } | Self::Area { value, .. } => Some(value.raw_name()),
            Self::Ribbon { upper, .. } => Some(upper.raw_name()),
            Self::FillBetween { first, .. } => Some(first.raw_name()),
            Self::Step { y, .. }
            | Self::EllipseSamples { y, .. }
            | Self::Regression { y, .. }
            | Self::Marginal { y, .. } => Some(y.raw_name()),
            Self::Stem {
                position,
                value,
                orientation,
            } => Some(match orientation {
                crate::coordinates::Orientation::Vertical => value.raw_name(),
                crate::coordinates::Orientation::Horizontal => position.raw_name(),
            }),
            Self::Rugplot { .. } => self.rug_axis(1).map(AxisValues::raw_name),
            Self::Strip {
                category,
                value,
                orientation,
            } => Some(match orientation {
                crate::coordinates::Orientation::Vertical => value.raw_name(),
                crate::coordinates::Orientation::Horizontal => category.values().raw_name(),
            }),
            Self::Eventplot { .. } => self.event_axis_name(1),
            Self::Timeline { .. } => self.timeline_axis_name(1),
            Self::Ohlc { close, .. } => Some(close.raw_name()),
            Self::DensityCurve { density, .. } => Some(density.raw_name()),
            Self::Stairs { values, .. } | Self::CalendarHeatmap { values, .. } => {
                Some(values.raw_name())
            }
            Self::PointInterval { category, .. } | Self::Beeswarm { category, .. } => {
                Some(category.values().raw_name())
            }
            Self::Coefficient { term: category, .. } | Self::Forest { term: category, .. } => {
                Some(category.name())
            }
            Self::Interaction { estimate, .. }
            | Self::SummaryLine {
                value: estimate, ..
            }
            | Self::Dumbbell { left: estimate, .. }
            | Self::StackedBar {
                value: estimate, ..
            }
            | Self::StackedHorizontalBar {
                value: estimate, ..
            }
            | Self::Boxplot {
                value: estimate, ..
            }
            | Self::Boxenplot {
                value: estimate, ..
            }
            | Self::Violin {
                value: estimate, ..
            }
            | Self::Ridgeline {
                value: estimate, ..
            } => Some(estimate.raw_name()),
            Self::Waterfall { input } => Some(input.numeric().raw_name()),
            Self::StageFunnel { stage, .. } => Some(stage.name()),
            Self::ViolinCurves { profiles, .. } | Self::RidgelineCurves { profiles, .. } => {
                Some(profiles.coordinate().raw_name())
            }
            Self::BoxplotSummary { summary, .. } => Some(summary.median().raw_name()),
            Self::BoxenplotSummary { summary, .. } => {
                Some(summary.get_centers().median().raw_name())
            }
            Self::Raincloud { input } => input.samples_input().map(|(_, values)| values.raw_name()),
            Self::Bar { input, .. } | Self::HorizontalBar { input, .. } => Some(input.value_name()),
            Self::Heatmap { y, .. } => Some(y.name()),
            Self::LineFunction(_) | Self::LinePathFunction(_) => Some("y"),
            Self::Histogram { .. }
            | Self::Dotplot(_)
            | Self::Density { .. }
            | Self::Ecdf { .. }
            | Self::Qq { .. }
            | Self::Matrix { .. }
            | Self::Euler { .. }
            | Self::Upset { .. }
            | Self::Indicator(_)
            | Self::Drawing
            | Self::Waffle(_)
            | Self::SuppliedEllipse { .. }
            | Self::Table(_) => None,
        }
    }

    pub(crate) fn required_group(&self) -> Option<&CategoryValues> {
        match self {
            Self::Trajectory { group, .. } | Self::Interaction { group, .. } => Some(group),
            Self::LinePath { group, .. } => group.as_ref(),
            Self::Histogram { input } => input.independent().map(|(_, group)| group.as_ref()),
            _ => None,
        }
    }

    pub(crate) const fn required_series(&self) -> Option<&CategoryValues> {
        match self {
            Self::Stackplot(input) => Some(&input.series),
            Self::StackedBar { series, .. } | Self::StackedHorizontalBar { series, .. } => {
                Some(series)
            }
            Self::StageFunnel { series, .. } => series.as_ref(),
            _ => None,
        }
    }

    pub(crate) const fn continuous_color(&self) -> Option<&NumericValues> {
        match self {
            Self::Heatmap { fill, .. } => Some(fill),
            Self::CalendarHeatmap { values, .. } => Some(values),
            Self::Beeswarm {
                color: Some(ColorSource::Numeric(color)),
                ..
            } => Some(color),
            _ => None,
        }
    }
}
