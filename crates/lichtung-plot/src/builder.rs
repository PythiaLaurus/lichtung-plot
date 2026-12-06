//! `lichtung-plot::builder` — the native `Plot` builder API.
//!
//! Semantic constructors accept immutable Rust-native values. Configuration is
//! chained before `.svg(path)` or `.png(path)` borrows the configured plot.
//!
//! Significance annotations are caller-owned display inputs. The renderer never
//! performs hypothesis tests or adjusts p-values.

use std::marker::PhantomData;
use std::sync::Arc;

mod accessors;
mod alpha;
mod configuration;
mod facets;
mod layout;
mod text_clear;
mod text_layout;

pub(crate) use layout::{measure_root_frame, RootFrameDomainInput};

use crate::formatting::Labels;
use crate::input::{AxisValues, PlotInput};
use crate::layers::{BarPointLayer, GuideSpec, PointLayer};
use crate::layout::AuthoredAxisSpec;
use crate::spec::{
    BarSpacing, CategoryOrder, DumbbellEndpoints, FacetSpec, HeatmapLayout,
    HeatmapNullRowAnnotation, HistogramBins, HistogramComposite, HistogramStat, LegendPolicy,
    LinePathStyle, PlotKind, PlotTextAnnotation, QqLine, RawOverlay, RegressionBand,
    WaterfallLabels,
};
use crate::theme::Theme;
use crate::{
    data::{Bounds, SourceRows},
    plots::{BarInput, CoefficientInput, HistogramInput, RaincloudInput},
    BooleanValues, CategoryValues, NumericFormat, NumericValues,
};

/// One configured semantic plot backed by immutable Rust-native values.
///
/// `K` is a zero-sized plot-family marker from [`crate::kind`]. Omitting it
/// means [`crate::kind::Any`], the erased form used by heterogeneous storage.
/// Family-specific methods are available only through exact-marker inherent
/// implementations or a corresponding sealed capability.
/// Without a sizing call, dimensions derive from content. [`Self::width`] fixes
/// width with content-derived height; [`Self::size`] fixes both dimensions.
/// The latest sizing call replaces the complete request. Final dimensions are
/// inspected on [`crate::Output`], after the scene has been frozen.
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn removed_width_getter(plot: &Plot<kind::Scatter>) {
///     let _ = plot.width();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn removed_height_getter(plot: &Plot<kind::Scatter>) {
///     let _ = plot.height();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn removed_identity_alias(plot: &Plot<kind::Scatter>) {
///     let _ = plot.plot_kind();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn internal_family_options(plot: &Plot<kind::Histogram>) {
///     let _ = plot.histogram_bins_spec();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn internal_renderer_configuration(plot: &Plot<kind::Scatter>) {
///     let _ = plot.x_axis_spec();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn internal_palette(plot: &Plot<kind::Scatter>) {
///     let _ = plot.palette();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{kind, Plot};
/// fn internal_layout(plot: &Plot<kind::Scatter>) {
///     let _ = plot.canvas_layout();
/// }
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot};
/// let plot = Plot::scatter(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let _ = plot.x_tick_count(3);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot};
/// let plot = Plot::scatter(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let _ = plot.y_tick_count(3);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, stats::HistogramBins};
/// let plot = Plot::scatter(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let _ = plot.bins(HistogramBins::Count(4));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, plots::HistogramInput, stats::HistogramBins};
/// let plot = Plot::histogram(HistogramInput::samples(
///     NumericValues::new("value", [1.0]),
/// )).erase();
/// let _ = plot.bins(HistogramBins::Count(4));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, plots::BarInput, scales::ContinuousColorScale};
/// let plot = Plot::bar(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     BarInput::estimates(NumericValues::new("value", [1.0])),
/// );
/// let _ = plot.continuous_color_scale(ContinuousColorScale::sequential(None, None).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, plots::{HistogramInput, RawOverlay}};
/// let plot = Plot::histogram(HistogramInput::samples(NumericValues::new("value", [1.0])));
/// let _ = plot.raw_overlay(RawOverlay::Points);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, data::Bounds};
/// let plot = Plot::regression(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let bounds = Bounds::new(
///     NumericValues::new("lower", [0.0]),
///     NumericValues::new("upper", [3.0]),
/// );
/// let _ = plot.band(bounds);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, elements::{Significance, SignificanceMark}};
/// let plot = Plot::scatter(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let _ = plot.significance([
///     Significance::at("a", SignificanceMark::OneStar),
/// ]);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, elements::{Significance, SignificanceMark}};
/// let plot = Plot::scatter(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let _ = plot.significance([
///     Significance::between("a", "b", SignificanceMark::OneStar),
/// ]);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, elements::{Significance, SignificanceMark}};
/// let plot = Plot::boxplot(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("value", [1.0]),
/// );
/// let _ = plot.significance([
///     Significance::at("a", SignificanceMark::OneStar),
/// ]);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{
///     CategoryValues,
///     NumericValues,
///     Plot,
///     elements::{Significance, SignificanceMark},
///     plots::CoefficientInput,
/// };
/// let plot = Plot::coefficient(
///     CategoryValues::new("term", ["a", "b"]).unwrap(),
///     CoefficientInput::estimates(NumericValues::new("estimate", [1.0, 2.0])),
/// );
/// let _ = plot.significance([
///     Significance::between("a", "b", SignificanceMark::OneStar),
/// ]);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, plots::CoefficientInput};
/// struct Wrapped(CoefficientInput);
/// impl Into<CoefficientInput> for Wrapped {
///     fn into(self) -> CoefficientInput { self.0 }
/// }
/// let _ = Plot::coefficient(
///     CategoryValues::new("term", ["a"]).unwrap(),
///     Wrapped(CoefficientInput::estimates(NumericValues::new("estimate", [1.0]))),
/// );
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, data::Bounds};
/// let plot = Plot::trajectory(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
///     CategoryValues::new("subject", ["a", "a"]).unwrap(),
/// );
/// let _ = plot.band(Bounds::new(
///     NumericValues::new("lower", [1.0, 2.0]),
///     NumericValues::new("upper", [3.0, 4.0]),
/// ));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::trajectory(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
///     CategoryValues::new("subject", ["a", "a"]).unwrap(),
/// );
/// let _ = plot.show_markers(false);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::trajectory(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
///     CategoryValues::new("subject", ["a", "a"]).unwrap(),
/// );
/// let _ = plot.group(CategoryValues::new("replacement", ["b", "b"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, data::Bounds};
/// let plot = Plot::line_path_grouped(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
///     CategoryValues::new("path", ["a", "a"]).unwrap(),
/// );
/// let _ = plot.band(Bounds::new(
///     NumericValues::new("lower", [1.0, 2.0]),
///     NumericValues::new("upper", [3.0, 4.0]),
/// ));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, elements::PointLayer};
/// let plot = Plot::line_path_grouped(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
///     CategoryValues::new("path", ["a", "a"]).unwrap(),
/// );
/// let layer = PointLayer::new(
///     NumericValues::new("x", [1.5]),
///     NumericValues::new("y", [2.5]),
/// );
/// let _ = plot.point_layer(layer);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::line_path_grouped(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
///     CategoryValues::new("path", ["a", "a"]).unwrap(),
/// );
/// let _ = plot.group(CategoryValues::new("replacement", ["b", "b"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, data::Bounds};
/// let plot = Plot::interaction(
///     CategoryValues::new("condition", ["before", "after"]).unwrap(),
///     NumericValues::new("estimate", [1.0, 2.0]),
///     CategoryValues::new("group", ["a", "a"]).unwrap(),
///     Bounds::new(
///         NumericValues::new("lower", [0.5, 1.5]),
///         NumericValues::new("upper", [1.5, 2.5]),
///     ),
/// );
/// let _ = plot.group(CategoryValues::new("replacement", ["b", "b"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{NumericValues, Plot, plots::LinePathStyle};
/// let plot = Plot::line(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
/// );
/// let _ = plot.style(LinePathStyle::Hue);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let _ = Plot::line(
///     CategoryValues::new("x", ["before", "after"]).unwrap(),
///     NumericValues::new("y", [1.0, 2.0]),
/// );
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let _ = Plot::dumbbell(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("left", [1.0]),
///     NumericValues::new("right", [2.0]),
/// );
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, plots::BarSpacing};
/// let plot = Plot::stacked_bar(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("value", [1.0]),
///     CategoryValues::new("group", ["g"]).unwrap(),
/// );
/// let _ = plot.spacing(BarSpacing::Compact);
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::stacked_bar(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("value", [1.0]),
///     CategoryValues::new("series", ["g"]).unwrap(),
/// );
/// let _ = plot.series(CategoryValues::new("replacement", ["h"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::stacked_horizontal_bar(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("value", [1.0]),
///     CategoryValues::new("series", ["g"]).unwrap(),
/// );
/// let _ = plot.series(CategoryValues::new("replacement", ["h"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, plots::BarInput};
/// let plot = Plot::bar(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     BarInput::estimates(NumericValues::new("value", [1.0])),
/// );
/// let _ = plot.group(CategoryValues::new("series", ["g"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::horizontal_bar(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     lichtung_plot::plots::BarInput::estimates(NumericValues::new("value", [1.0])),
/// );
/// let _ = plot.hue(CategoryValues::new("series", ["g"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::boxplot(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("value", [1.0]),
/// );
/// let _ = plot.group(CategoryValues::new("series", ["g"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::violin(
///     CategoryValues::new("category", ["a", "a"]).unwrap(),
///     NumericValues::new("value", [1.0, 2.0]),
/// );
/// let _ = plot.hue(CategoryValues::new("series", ["g", "g"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, plots::RaincloudInput};
/// let plot = Plot::raincloud(RaincloudInput::samples(
///     CategoryValues::new("category", ["a", "a"]).unwrap(),
///     NumericValues::new("value", [1.0, 2.0]),
/// ));
/// let _ = plot.hue(CategoryValues::new("series", ["g", "g"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::line(
///     NumericValues::new("x", [1.0, 2.0]),
///     NumericValues::new("y", [2.0, 3.0]),
/// );
/// let _ = plot.series(CategoryValues::new("series", ["g", "g"]).unwrap());
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::heatmap(
///     CategoryValues::new("x", ["a"]).unwrap(),
///     CategoryValues::new("y", ["b"]).unwrap(),
///     NumericValues::new("fill", [1.0]),
/// );
/// let _ = plot.color(NumericValues::new("replacement", [2.0]));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot};
/// let plot = Plot::beeswarm_colored(
///     CategoryValues::new("category", ["a"]).unwrap(),
///     NumericValues::new("value", [1.0]),
///     NumericValues::new("color", [2.0]),
/// );
/// let _ = plot.color(NumericValues::new("replacement", [3.0]));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, layout::FacetSpec};
/// let plot = Plot::matrix(vec![
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// ]);
/// let _ = plot.facet(FacetSpec::column(
///     CategoryValues::new("panel", ["a"]).unwrap(),
/// ));
/// ```
///
/// ```compile_fail
/// use lichtung_plot::{CategoryValues, NumericValues, Plot, layout::FacetSpec};
/// let plot = Plot::marginal(
///     NumericValues::new("x", [1.0]),
///     NumericValues::new("y", [2.0]),
/// );
/// let _ = plot.facet(FacetSpec::column(
///     CategoryValues::new("panel", ["a"]).unwrap(),
/// ));
/// ```
#[derive(Clone)]
pub struct Plot<K: crate::kind::Marker = crate::kind::Any> {
    description: PlotDescription,
    marker: PhantomData<K>,
}

pub(crate) mod data_access;
mod description;
pub(crate) mod recipe;
pub(crate) use description::{AddedLayerEntry, PlotDescription};

#[derive(Clone, Default)]
struct CategoryOrders {
    primary: CategoryOrder,
    x: CategoryOrder,
    y: CategoryOrder,
}

/// Coordinated replacements and complete numeric policies for a fixed child owner.
#[expect(
    clippy::type_complexity,
    reason = "the original narrow axis snapshots retain only comparison values, not authored or working axis owners"
)]
pub(crate) struct ComposedInputs {
    output_dimensions: Option<(f64, f64)>,
    text_layouts: crate::text::roles::TextRoles,
    prose: [crate::Text; 3],
    axis_titles: [crate::Text; 2],
    x_axis_spec: (
        Option<(f64, f64)>,
        crate::layout::RangeProvenance,
        crate::coordinates::TickGeneration,
        crate::coordinates::CategoryLabelSelection,
        Option<Arc<NumericFormat>>,
        Option<Vec<crate::coordinates::AxisTick>>,
    ),
    y_axis_spec: (
        Option<(f64, f64)>,
        crate::layout::RangeProvenance,
        crate::coordinates::TickGeneration,
        crate::coordinates::CategoryLabelSelection,
        Option<Arc<NumericFormat>>,
        Option<Vec<crate::coordinates::AxisTick>>,
    ),
    resolved_facet_x_range: Option<(f64, f64)>,
    global_hue_levels: Option<Vec<String>>,
    global_group_levels: Option<Vec<String>>,
    global_collective_pairs: Option<Vec<crate::data::CollectivePair>>,
    global_line_condition_levels: Option<Vec<String>>,
    axis_gutter_owner: crate::orchestrator::registration::GutterOwner,
    y_tick_labels_visible: bool,
    render_scope: Option<String>,
    legend_policy: LegendPolicy,
    suppress_continuous_guide: bool,
    root_size: crate::layout::RootSize,
    numeric: crate::numeric::inputs::NumericInputs,
    alpha: crate::alpha::AlphaInputs,
    pub(crate) guides: crate::decorations::legend::discrete::scoped::ScopedGuideInputs,
}

impl Plot<crate::kind::Any> {
    fn new<K: crate::kind::Marker>(input: PlotInput, kind: PlotKind) -> Plot<K> {
        Plot {
            description: PlotDescription::new(input, kind),
            marker: PhantomData,
        }
    }

    /// Construct a scatter plot accepting numeric or exact temporal axes.
    #[must_use]
    pub fn scatter(
        x: impl crate::data::QuantitativeAxis,
        y: impl crate::data::QuantitativeAxis,
    ) -> Plot<crate::kind::Scatter> {
        Self::new(
            PlotInput::Scatter {
                x: x.into(),
                y: y.into(),
            },
            PlotKind::Scatter,
        )
    }

    /// Construct a histogram.
    #[must_use]
    pub fn histogram(input: HistogramInput) -> Plot<crate::kind::Histogram> {
        Self::new(PlotInput::Histogram { input }, PlotKind::Histogram)
    }

    /// Construct a Gaussian density plot.
    #[must_use]
    pub fn density(values: NumericValues) -> Plot<crate::kind::Density> {
        Self::new(PlotInput::Density { values }, PlotKind::Density)
    }

    /// Construct a normal Q-Q plot.
    #[must_use]
    pub fn qq(values: NumericValues) -> Plot<crate::kind::Qq> {
        Self::new(PlotInput::Qq { values }, PlotKind::Qq)
    }

    /// Construct a point-interval plot.
    #[must_use]
    pub fn point_interval(
        category: CategoryValues,
        estimate: NumericValues,
        bounds: Bounds,
    ) -> Plot<crate::kind::PointInterval> {
        Self::new(
            PlotInput::PointInterval {
                estimate,
                category,
                bounds,
            },
            PlotKind::PointInterval,
        )
    }

    /// Construct an ordered line plot accepting numeric or exact temporal axes.
    #[must_use]
    pub fn line(
        x: impl crate::data::QuantitativeAxis,
        y: impl crate::data::QuantitativeAxis,
    ) -> Plot<crate::kind::Line> {
        Self::new(
            PlotInput::Line {
                x: x.into(),
                y: y.into(),
            },
            PlotKind::Line,
        )
    }

    /// Construct explicit-group repeated trajectories.
    #[must_use]
    pub fn trajectory(
        x: impl Into<AxisValues>,
        y: impl crate::data::QuantitativeAxis,
        group: CategoryValues,
    ) -> Plot<crate::kind::Trajectory> {
        Self::new(
            PlotInput::Trajectory {
                x: x.into(),
                y: y.into(),
                group,
            },
            PlotKind::Trajectory,
        )
    }

    /// Construct a single path in source-row order, with no group key.
    #[must_use]
    pub fn line_path(
        x: impl crate::data::QuantitativeAxis,
        y: impl crate::data::QuantitativeAxis,
    ) -> Plot<crate::kind::LinePath> {
        Self::new(
            PlotInput::LinePath {
                x: x.into(),
                y: y.into(),
                group: None,
            },
            PlotKind::LinePath,
        )
    }

    /// Construct separately connected paths using explicit group keys.
    #[must_use]
    pub fn line_path_grouped(
        x: impl crate::data::QuantitativeAxis,
        y: impl crate::data::QuantitativeAxis,
        group: CategoryValues,
    ) -> Plot<crate::kind::LinePath> {
        Self::new(
            PlotInput::LinePath {
                x: x.into(),
                y: y.into(),
                group: Some(group),
            },
            PlotKind::LinePath,
        )
    }

    /// Construct a precomputed interaction-profile plot.
    #[must_use]
    pub fn interaction(
        condition: CategoryValues,
        estimate: NumericValues,
        group: CategoryValues,
        bounds: Bounds,
    ) -> Plot<crate::kind::Interaction> {
        Self::new(
            PlotInput::Interaction {
                condition,
                estimate,
                group,
                bounds,
            },
            PlotKind::Interaction,
        )
    }

    /// Construct a model-coefficient plot.
    #[must_use]
    pub fn coefficient(
        term: CategoryValues,
        input: CoefficientInput,
    ) -> Plot<crate::kind::Coefficient> {
        Self::new(
            PlotInput::Coefficient { input, term },
            PlotKind::Coefficient,
        )
    }

    /// Construct a forest plot with complete bounds and a scientific reference.
    #[must_use]
    pub fn forest(
        term: CategoryValues,
        estimate: NumericValues,
        bounds: Bounds,
        reference: f64,
    ) -> Plot<crate::kind::Forest> {
        Self::new(
            PlotInput::Forest {
                estimate,
                term,
                bounds,
                reference,
            },
            PlotKind::Forest,
        )
    }

    /// Construct a horizontal paired-endpoint dumbbell plot.
    #[must_use]
    pub fn dumbbell(
        category: CategoryValues,
        left: NumericValues,
        right: NumericValues,
        endpoints: DumbbellEndpoints,
    ) -> Plot<crate::kind::Dumbbell> {
        Self::new(
            PlotInput::Dumbbell {
                category,
                left,
                right,
                endpoints,
            },
            PlotKind::Dumbbell,
        )
    }

    /// Construct a categorical heatmap.
    #[must_use]
    pub fn heatmap(
        x: CategoryValues,
        y: CategoryValues,
        fill: NumericValues,
    ) -> Plot<crate::kind::Heatmap> {
        Self::new(PlotInput::Heatmap { x, y, fill }, PlotKind::Heatmap)
    }

    /// Construct a vertical bar plot.
    #[must_use]
    pub fn bar(category: CategoryValues, input: impl Into<BarInput>) -> Plot<crate::kind::Bar> {
        Self::new(
            PlotInput::Bar {
                category,
                input: input.into(),
            },
            PlotKind::Bar,
        )
    }

    /// Construct a horizontal bar plot.
    #[must_use]
    pub fn horizontal_bar(
        category: CategoryValues,
        input: impl Into<BarInput>,
    ) -> Plot<crate::kind::HorizontalBar> {
        Self::new(
            PlotInput::HorizontalBar {
                category,
                input: input.into(),
            },
            PlotKind::HorizontalBar,
        )
    }

    /// Construct a stacked vertical bar plot.
    #[must_use]
    pub fn stacked_bar(
        category: CategoryValues,
        value: NumericValues,
        series: CategoryValues,
    ) -> Plot<crate::kind::StackedBar> {
        Self::new(
            PlotInput::StackedBar {
                category,
                value,
                series,
            },
            PlotKind::StackedBar,
        )
    }

    /// Construct a stacked horizontal bar plot.
    #[must_use]
    pub fn stacked_horizontal_bar(
        category: CategoryValues,
        value: NumericValues,
        series: CategoryValues,
    ) -> Plot<crate::kind::StackedHorizontalBar> {
        Self::new(
            PlotInput::StackedHorizontalBar {
                category,
                value,
                series,
            },
            PlotKind::StackedHorizontalBar,
        )
    }

    /// Construct a box-and-whisker plot.
    #[must_use]
    pub fn boxplot(category: CategoryValues, value: NumericValues) -> Plot<crate::kind::Boxplot> {
        Self::new(PlotInput::Boxplot { category, value }, PlotKind::Boxplot)
    }

    /// Construct a violin plot.
    #[must_use]
    pub fn violin(category: CategoryValues, value: NumericValues) -> Plot<crate::kind::Violin> {
        Self::new(PlotInput::Violin { category, value }, PlotKind::Violin)
    }

    /// Construct a raincloud plot.
    #[must_use]
    pub fn raincloud(input: RaincloudInput) -> Plot<crate::kind::Raincloud> {
        Self::new(PlotInput::Raincloud { input }, PlotKind::Raincloud)
    }

    /// Construct a regression plot.
    #[must_use]
    pub fn regression(x: NumericValues, y: NumericValues) -> Plot<crate::kind::Regression> {
        Self::new(PlotInput::Regression { x, y }, PlotKind::Regression)
    }

    /// Construct a marginal plot.
    #[must_use]
    pub fn marginal(x: NumericValues, y: NumericValues) -> Plot<crate::kind::Marginal> {
        Self::new(PlotInput::Marginal { x, y }, PlotKind::Marginal)
    }

    /// Construct a scatter matrix from ordered named numeric variables.
    #[must_use]
    pub fn matrix(variables: Vec<NumericValues>) -> Plot<crate::kind::Matrix> {
        Self::new(
            PlotInput::Matrix {
                variables: crate::data::VariableValues::from_columns(variables),
            },
            PlotKind::Matrix,
        )
    }

    /// Construct a categorical beeswarm with the theme's default point color.
    #[must_use]
    pub fn beeswarm(category: CategoryValues, value: NumericValues) -> Plot<crate::kind::Beeswarm> {
        Self::new(
            PlotInput::Beeswarm {
                value,
                category,
                color: None,
            },
            PlotKind::Beeswarm,
        )
    }

    /// Construct a beeswarm with aligned numeric colors or a complete fixed color.
    #[must_use]
    pub fn beeswarm_colored(
        category: CategoryValues,
        value: NumericValues,
        color: impl Into<crate::scales::ColorSource>,
    ) -> Plot<crate::kind::Beeswarm> {
        Self::new(
            PlotInput::Beeswarm {
                value,
                category,
                color: Some(color.into()),
            },
            PlotKind::Beeswarm,
        )
    }

    /// Construct a cumulative signed-delta waterfall plot.
    #[must_use]
    pub fn waterfall(
        labels: CategoryValues,
        deltas: NumericValues,
        base: f64,
    ) -> Plot<crate::kind::Waterfall> {
        Self::new(
            PlotInput::Waterfall {
                labels,
                deltas,
                base,
            },
            PlotKind::Waterfall,
        )
    }

    /// Construct a blank authorable 2D drawing area with zero default axes (`01`).
    #[must_use]
    pub fn drawing() -> Plot<crate::kind::Drawing> {
        Self::new(PlotInput::Drawing, PlotKind::Drawing)
    }
}

impl Plot<crate::kind::Drawing> {
    /// Construct a blank authorable 2D drawing area with zero default axes (`01`).
    ///
    /// Directly callable as `Drawing::new()`.
    #[must_use]
    pub fn new() -> Self {
        Plot::<crate::kind::Any>::drawing()
    }

    /// Declare which scientific axes render visible spines, ticks, and gutters (`01`).
    ///
    /// Requesting `AxisRef::X` or `AxisRef::Y` requires either an explicit window
    /// (`x_limits`/`y_limits`) or trainable data from an added layer.
    pub fn axes(
        mut self,
        axes: impl IntoIterator<Item = crate::coordinates::AxisRef>,
    ) -> crate::Result<Self> {
        let mut list = Vec::new();
        for axis in axes {
            if !list.contains(&axis) {
                list.push(axis);
            }
        }
        self.description.payload_mut().drawing_axes = list;
        Ok(self)
    }

    /// Inspect currently declared visible axes on this `Drawing`.
    #[must_use]
    pub fn get_axes(&self) -> &[crate::coordinates::AxisRef] {
        self.description.drawing_axes_spec()
    }
}

impl Default for Plot<crate::kind::Drawing> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: crate::kind::ExactFamily> Plot<K> {
    /// Consume this plot and erase its compile-time family marker.
    ///
    /// Every owned input and configuration field is moved unchanged.
    ///
    /// An erased plot cannot be erased a second time:
    ///
    /// ```compile_fail
    /// use lichtung_plot::{NumericValues, Plot};
    /// let erased: Plot = Plot::scatter(
    ///     NumericValues::new("x", [1.0]),
    ///     NumericValues::new("y", [2.0]),
    /// ).erase();
    /// let _ = erased.erase();
    /// ```
    #[must_use]
    pub fn erase(self) -> Plot<crate::kind::Any> {
        Plot {
            description: self.description,
            marker: PhantomData,
        }
    }

    /// Convert this exact-family plot into a [`crate::Drawing`] while retaining its
    /// actual primary scientific layer and all configuration (`01`).
    #[must_use]
    pub fn into_drawing(mut self) -> Plot<crate::kind::Drawing> {
        self.description.payload_mut().drawing_editable = true;
        Plot {
            description: self.description,
            marker: PhantomData,
        }
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Attach a native [`crate::Element`], [`crate::Layer`], [`crate::elements::Path2D`],
    /// [`crate::elements::Polygon`], [`crate::elements::MultiPolygon`], or
    /// [`crate::elements::Geometry2D`] as the next monotonically indexed `Added(slot)` layer (`01`).
    #[allow(
        clippy::should_implement_trait,
        reason = "DF16 public builder method Plot::add(layer_or_element)"
    )]
    pub fn add(
        mut self,
        content: impl Into<crate::elements::ElementSnapshot>,
    ) -> crate::Result<Self> {
        let layer = content.into().into_authored_layer()?.with_fresh_identity();
        self.description.push_added_layer(layer)?;
        Ok(self)
    }

    /// Attach a native element or layer with an explicit sibling `name`.
    pub fn add_named(
        mut self,
        content: impl Into<crate::elements::ElementSnapshot>,
        name: impl Into<String>,
    ) -> crate::Result<Self> {
        let name = name.into();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(crate::Error::Data(
                "layer name must be nonempty and contain no control characters".into(),
            ));
        }
        let mut layer = content.into().into_authored_layer()?.with_fresh_identity();
        layer.name = Some(name);
        self.description.push_added_layer(layer)?;
        Ok(self)
    }

    /// Attach a native [`crate::Element`], [`crate::Layer`], geometry primitive, or frozen
    /// [`crate::elements::DrawnElement`] with full [`crate::elements::Overlay`] targeting,
    /// splitting, axis assignment, ordering, domain, key, clip, and name options (`B04` / `01a`).
    pub fn add_with(
        mut self,
        content: impl Into<crate::elements::ElementSnapshot>,
        options: crate::elements::Overlay,
    ) -> crate::Result<Self> {
        let layer = content.into().into_authored_layer()?.with_fresh_identity();
        self.description
            .apply_overlay_and_push(layer, options, None, None)?;
        Ok(self)
    }

    /// Overlay another exact scientific plot onto this plot using default targeting (`B04`).
    pub fn overlay<L: crate::kind::ExactFamily>(self, other: Plot<L>) -> crate::Result<Self> {
        self.overlay_with(other, crate::elements::Overlay::default())
    }

    /// Overlay another exact scientific plot with explicit [`crate::elements::Overlay`]
    /// facet/target/split/source_view/axis/order/domain/key/clip/name options (`B04` / `B08`).
    ///
    /// Assigning a missing secondary axis side automatically creates an independent
    /// secondary axis inheriting the overlaid plot's axis title. Assigning an existing
    /// *converted* secondary axis fails atomically without modifying `self`.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "DF16 public consuming Plot::overlay_with signature takes Plot<L> by value"
    )]
    pub fn overlay_with<L: crate::kind::ExactFamily>(
        mut self,
        other: Plot<L>,
        options: crate::elements::Overlay,
    ) -> crate::Result<Self> {
        let ordinal = self.description.added_layers_spec().len();
        let other_desc = other.description();
        let layer = crate::elements::overlay::plot_to_authored_layer(
            other_desc,
            options.source_view.as_ref(),
            ordinal,
        )?;
        let inherited_x = other_desc.x_label_provided().map(str::to_owned);
        let inherited_y = other_desc.y_label_provided().map(str::to_owned);
        self.description.apply_overlay_and_push(
            layer,
            options,
            inherited_x.as_deref(),
            inherited_y.as_deref(),
        )?;
        Ok(self)
    }

    /// Configure local axis overrides on selected facet panel(s) (`B04` / `B08`).
    ///
    /// Literal `ViewTarget::facet("all")` targets an actual facet key named `"all"` and
    /// fails with `UnknownKey` when absent; use `ViewTarget::each()` to target every panel.
    pub fn axis_in(
        mut self,
        target: crate::elements::ViewTarget,
        axis: crate::coordinates::AxisRef,
        edit: crate::coordinates::AxisOptions,
    ) -> crate::Result<Self> {
        crate::elements::overlay::validate_view_target_against_host(
            self.description.facet_spec(),
            &target,
            "axis_in",
        )?;
        if let Some((lo, hi)) = edit.window {
            if !lo.is_finite() || !hi.is_finite() || lo >= hi {
                return Err(crate::Error::Data(
                    format!("axis_in window requires finite lo < hi; got ({lo}, {hi})").into(),
                ));
            }
        }
        if let crate::coordinates::AxisRef::Secondary { side, index } = &axis {
            let exists = self
                .description
                .secondary_axes_spec()
                .iter()
                .filter(|s| s.side() == *side)
                .nth(*index)
                .is_some();
            if !exists {
                return Err(crate::Error::Data(
                    format!("axis_in references undeclared secondary axis {side:?}[{index}]")
                        .into(),
                ));
            }
        }
        self.description
            .payload_mut()
            .local_axis_overrides
            .push((target, axis, edit));
        Ok(self)
    }

    /// Inspect a declared secondary axis with any local [`Self::axis_in`] overrides resolved
    /// for `panel` (`B08`).
    pub fn get_secondary_axis_in(
        &self,
        panel: &crate::layout::PanelPath,
        axis: &crate::coordinates::AxisRef,
    ) -> crate::Result<crate::coordinates::SecondaryAxis> {
        let base = self
            .get_secondary_axis(axis)
            .ok_or_else(|| {
                crate::Error::Data(format!("undeclared secondary axis {axis:?}").into())
            })?
            .clone();
        let mut opts = base.get_options().clone();
        for (target, ov_axis, edit) in self.description.local_axis_overrides_spec() {
            if ov_axis == axis && target.matches_panel(None, panel) {
                merge_axis_options(&mut opts, edit);
            }
        }
        base.options(opts)
    }

    /// Override the primary marker shape (including custom [`crate::style::PointShape::path`], `03`).
    #[must_use]
    pub fn point_shape(mut self, shape: crate::style::PointShape) -> Self {
        self.description.payload_mut().point_shape_override = Some(shape);
        self
    }

    /// Clear any explicit primary marker shape override so the plot inherits its theme default.
    #[must_use]
    pub fn clear_point_shape(mut self) -> Self {
        self.description.payload_mut().point_shape_override = None;
        self
    }

    /// Inspect explicit primary point shape override, if set.
    #[must_use]
    pub fn get_point_shape(&self) -> Option<&crate::style::PointShape> {
        self.description.point_shape_override_spec()
    }

    /// Set a complete vector [`crate::style::Stroke`] (or `StyleOverride::Disabled`) for primary point outlines (`03`).
    #[must_use]
    pub fn point_outline_stroke(
        mut self,
        stroke: impl Into<crate::style::StyleOverride<crate::style::Stroke>>,
    ) -> Self {
        let stroke = stroke.into();
        if matches!(stroke, crate::style::StyleOverride::Disabled) {
            self.description.payload_mut().point_outline_visible = false;
        }
        self.description.payload_mut().point_outline_stroke = stroke;
        self
    }

    /// Inspect explicit primary point outline stroke directive.
    #[must_use]
    pub fn get_point_outline_stroke(&self) -> &crate::style::StyleOverride<crate::style::Stroke> {
        self.description.point_outline_stroke_spec()
    }

    /// Set ordered pass-major [`crate::style::PathEffect`] passes on the primary layer (`03a`).
    #[must_use]
    pub fn primary_path_effects(
        mut self,
        effects: impl IntoIterator<Item = crate::style::PathEffect>,
    ) -> Self {
        self.description.payload_mut().primary_path_effects = effects.into_iter().collect();
        self
    }

    /// Inspect primary layer path effects.
    #[must_use]
    pub fn get_primary_path_effects(&self) -> &[crate::style::PathEffect] {
        self.description.primary_path_effects_spec()
    }
}

pub(crate) fn merge_axis_options(
    dst: &mut crate::coordinates::AxisOptions,
    src: &crate::coordinates::AxisOptions,
) {
    if src.label.is_some() {
        dst.label.clone_from(&src.label);
    }
    if src.window.is_some() {
        dst.window = src.window;
    }
    if src.scale != crate::coordinates::AxisScale::Linear {
        dst.scale = src.scale.clone();
    }
    if src.reversed {
        dst.reversed = true;
    }
    if !src.breaks.is_empty() {
        dst.breaks.clone_from(&src.breaks);
    }
    if src.exact_ticks.is_some() {
        dst.exact_ticks.clone_from(&src.exact_ticks);
    }
    if src.format.is_some() {
        dst.format.clone_from(&src.format);
    }
    if src.minor_ticks != crate::coordinates::MinorTicks::none() {
        dst.minor_ticks = src.minor_ticks.clone();
    }
    if !src.visible {
        dst.visible = false;
    }
    if src.result_unit.is_some() {
        dst.result_unit.clone_from(&src.result_unit);
    }
}
