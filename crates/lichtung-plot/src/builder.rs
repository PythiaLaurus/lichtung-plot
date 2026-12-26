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
mod axis_order;
pub(crate) use axis_order::AxisOrder;
pub(crate) mod alpha;
mod configuration;
mod facets;
mod inset;
pub(crate) mod intervals;
mod layout;
mod local_axis;
mod marginal;
mod matrix;
mod matrix_units;
pub(crate) mod measurements;
pub(crate) mod mount;
mod panel_selection;
mod panel_themes;
mod path_color;
mod scale_units;
mod secondary_units;
pub(crate) use scale_units::ScalePlan;
mod table;
mod text_clear;
mod text_layout;

pub use inset::InsetOptions;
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
    AnnotationValues, BooleanValues, CategoryValues, NumericFormat, NumericValues,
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
/// // Line accepts categories on x. Its y coordinate must be quantitative.
/// let _ = Plot::line(
///     NumericValues::new("x", [1.0, 2.0]),
///     CategoryValues::new("y", ["before", "after"]).unwrap(),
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

mod confusion;
pub(crate) mod data_access;
mod dependence;
pub(crate) mod description;
pub use description::{PlotComponent, PlotComponentIter, PlotComponentRef, PlotComponents};
pub(crate) mod recipe;
pub(crate) use description::{
    AddedLayerContent, AddedLayerEntry, PlotDescription, ScientificLayer,
};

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
        Option<Vec<crate::layout::DisplayTick>>,
        Option<Vec<crate::coordinates::time::TemporalExactTick>>,
    ),
    y_axis_spec: (
        Option<(f64, f64)>,
        crate::layout::RangeProvenance,
        crate::coordinates::TickGeneration,
        crate::coordinates::CategoryLabelSelection,
        Option<Arc<NumericFormat>>,
        Option<Vec<crate::layout::DisplayTick>>,
        Option<Vec<crate::coordinates::time::TemporalExactTick>>,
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
    fn new<K: crate::kind::ExactFamily>(input: PlotInput) -> Plot<K> {
        Plot {
            description: PlotDescription::new(input, K::KIND),
            marker: PhantomData,
        }
    }

    /// Whether exact family recovery requires a mounted-drawing marker.
    #[doc(hidden)]
    #[must_use]
    pub fn requires_mapped_family(&self) -> bool {
        self.description.payload.has_mounted_panels()
    }

    /// Recover the exact marker of an erased plot without preparing it.
    ///
    /// The requested family must match [`Self::kind`] and the member-editing
    /// contract. A Marginal with a mounted drawing requires
    /// [`crate::kind::MappedMarginal`]. In particular,
    /// converting a scientific plot with [`Plot::into_drawing`] enables
    /// editing but does not change its scientific family. The original
    /// inputs, bindings, element identities and configuration move together.
    pub fn try_into_family<K: crate::kind::ExactFamily>(self) -> crate::Result<Plot<K>> {
        let actual = self.kind();
        if actual != K::KIND {
            return Err(crate::Error::Data(
                format!("expected {} plot, got {}", K::KIND.name(), actual.name()).into(),
            ));
        }
        if self.requires_mapped_family() != K::MAPPED {
            if actual == crate::plots::PlotKind::Matrix {
                let expected = if K::MAPPED { "Matrix" } else { "MappedMatrix" };
                return Err(crate::Error::Data(
                    format!("this Matrix configuration requires kind::{expected}").into(),
                ));
            }
            let expected = if K::MAPPED {
                "Marginal"
            } else {
                "MappedMarginal"
            };
            return Err(crate::Error::Data(
                format!("this Marginal configuration requires kind::{expected}").into(),
            ));
        }
        Ok(Plot {
            description: self.description,
            marker: PhantomData,
        })
    }

    /// Draw one point per logical cell of two equal numeric matrices.
    /// Cell order is row-major; no column grouping or color is implied.
    pub fn scatter_cells(
        x: impl Into<crate::data::QuantityValues>,
        y: impl Into<crate::data::QuantityValues>,
    ) -> crate::Result<Plot<crate::kind::Scatter>> {
        Ok(Self::new(PlotInput::pair(x.into(), y.into(), false)?))
    }

    /// Construct a scatter plot accepting numeric, categorical, or exact temporal axes.
    #[must_use]
    pub fn scatter(
        x: impl Into<AxisValues>,
        y: impl Into<AxisValues>,
    ) -> Plot<crate::kind::Scatter> {
        Self::new(PlotInput::Scatter {
            cells: false,
            x: x.into(),
            y: y.into(),
        })
    }

    /// Construct a histogram.
    #[must_use]
    pub fn histogram(input: HistogramInput) -> Plot<crate::kind::Histogram> {
        Self::new(PlotInput::Histogram { input })
    }

    /// Construct a kernel density plot, defaulting to Gaussian with Scott bandwidth.
    #[must_use]
    pub fn density(values: NumericValues) -> Plot<crate::kind::Density> {
        Self::new(PlotInput::Density {
            grid: None,
            values,
            weights: None,
        })
    }

    /// Construct a density plot from precomputed `(x, density)` coordinates.
    #[must_use]
    pub fn density_curve(x: NumericValues, density: NumericValues) -> Plot<crate::kind::Density> {
        Self::new(PlotInput::DensityCurve { x, density })
    }

    /// Construct a one-dimensional empirical cumulative distribution plot.
    #[must_use]
    pub fn ecdf(values: NumericValues) -> Plot<crate::kind::Ecdf> {
        Self::new(PlotInput::Ecdf {
            values,
            weights: None,
        })
    }

    /// Construct a standalone one-dimensional rugplot with one marginal tick per observation.
    #[must_use]
    pub fn rugplot(value: impl Into<AxisValues>) -> Plot<crate::kind::Rugplot> {
        Self::new(PlotInput::Rugplot {
            values: value.into(),
            side: crate::coordinates::AxisSide::Bottom,
        })
    }

    /// Construct a flat eventplot (single lane by default; call `.lane(...)` for multi-lane tables).
    #[must_use]
    pub fn eventplot(time: impl Into<AxisValues>) -> Plot<crate::kind::Eventplot> {
        Self::new(PlotInput::Eventplot {
            times: time.into(),
            layout: crate::input::events::EventLayout::Rows { lanes: None },
            line_offsets: None,
            line_lengths: None,
            orientation: crate::coordinates::Orientation::Horizontal,
        })
    }

    /// Construct an eventplot from independent ragged event lanes, preserving empty lanes and original keys.
    pub fn eventplot_sets<K: Into<crate::data::RawKey>, T: Into<AxisValues>>(
        sets: impl IntoIterator<Item = (K, T)>,
    ) -> crate::Result<Plot<crate::kind::Eventplot>> {
        Ok(Self::new(PlotInput::eventplot_sets(sets)?))
    }

    /// Construct a sample dotplot (per-group dotdensity by default, upward stacking;
    /// also supports equal-probability quantile dots via `.quantiles(k)?`).
    #[must_use]
    pub fn dotplot(values: NumericValues) -> Plot<crate::kind::Dotplot> {
        Self::new(PlotInput::Dotplot(
            crate::input::dotplot::DotplotInput::Samples {
                values,
                weights: None,
            },
        ))
    }

    /// Construct a dotplot from supplied bin centers and nonnegative exact integer dot counts.
    #[must_use]
    pub fn dotplot_bins(
        centers: NumericValues,
        counts: crate::data::IntegerValues,
    ) -> Plot<crate::kind::Dotplot> {
        Self::new(PlotInput::Dotplot(
            crate::input::dotplot::DotplotInput::BinCenters { centers, counts },
        ))
    }

    /// Construct a dotplot from supplied monotonic bin edges (`b + 1`) and exact integer counts (`b`).
    #[must_use]
    pub fn dotplot_bin_edges(
        edges: NumericValues,
        counts: crate::data::IntegerValues,
    ) -> Plot<crate::kind::Dotplot> {
        Self::new(PlotInput::Dotplot(
            crate::input::dotplot::DotplotInput::BinEdges { edges, counts },
        ))
    }

    /// Construct an equal-probability quantile dotplot from supplied midpoint probabilities and values.
    pub fn dotplot_quantiles(
        probabilities: NumericValues,
        values: NumericValues,
    ) -> crate::Result<Plot<crate::kind::Dotplot>> {
        crate::input::dotplot::validate_supplied_quantiles_basic(&probabilities, &values)?;
        Ok(Self::new(PlotInput::Dotplot(
            crate::input::dotplot::DotplotInput::Quantiles {
                probabilities,
                values,
            },
        )))
    }

    /// Construct a timeline plot from aligned start and end coordinates.
    #[must_use]
    pub fn timeline(
        start: impl Into<AxisValues>,
        end: impl Into<AxisValues>,
    ) -> Plot<crate::kind::Timeline> {
        Self::new(PlotInput::Timeline {
            start: start.into(),
            span: crate::input::timeline::TimelineSpanInput::End(end.into()),
            lanes: None,
            lane_extent: None,
            overlap: crate::plots::TimelineOverlap::Overlay,
        })
    }

    /// Construct a timeline plot from aligned start coordinates and nonnegative durations.
    #[must_use]
    pub fn timeline_durations(
        start: impl Into<AxisValues>,
        duration: impl Into<AxisValues>,
    ) -> Plot<crate::kind::Timeline> {
        Self::new(PlotInput::Timeline {
            start: start.into(),
            span: crate::input::timeline::TimelineSpanInput::Duration(duration.into()),
            lanes: None,
            lane_extent: None,
            overlap: crate::plots::TimelineOverlap::Overlay,
        })
    }

    /// Construct an Euler set-intersection plot from an ordered [`crate::data::SetMembership`].
    #[must_use]
    pub fn euler(membership: crate::data::SetMembership) -> Plot<crate::kind::Euler> {
        Self::new(PlotInput::Euler {
            membership,
            weights: None,
            spec: crate::plots::euler::EulerSpec::default(),
        })
    }

    /// Construct an UpSet set-intersection plot from an ordered [`crate::data::SetMembership`].
    #[must_use]
    pub fn upset(membership: crate::data::SetMembership) -> Plot<crate::kind::Upset> {
        Self::new(PlotInput::Upset {
            membership,
            weights: None,
            spec: crate::plots::upset::UpsetSpec::default(),
        })
    }

    /// Construct an OHLC candlestick or tick-bar plot from aligned time and price columns.
    #[must_use]
    pub fn ohlc(
        time: impl Into<AxisValues>,
        open: NumericValues,
        high: NumericValues,
        low: NumericValues,
        close: NumericValues,
    ) -> Plot<crate::kind::Ohlc> {
        Self::new(PlotInput::Ohlc {
            time: time.into(),
            open,
            high,
            low,
            close,
            style: crate::plots::OhlcStyle::Candle,
        })
    }

    /// Construct a normal Q-Q plot.
    #[must_use]
    pub fn qq(values: NumericValues) -> Plot<crate::kind::Qq> {
        Self::new(PlotInput::Qq { values })
    }

    /// Construct a point-interval plot.
    #[must_use]
    pub fn point_interval(
        category: impl Into<AxisValues>,
        estimate: NumericValues,
        bounds: Bounds,
    ) -> Plot<crate::kind::PointInterval> {
        Self::new(PlotInput::PointInterval {
            estimate,
            category: crate::input::Positions::new(category),
            bounds: crate::input::SuppliedIntervals::Single(bounds),
        })
    }

    /// Construct a point-interval plot with supplied multi-level interval bands.
    #[must_use]
    pub fn point_interval_levels(
        category: impl Into<AxisValues>,
        estimate: NumericValues,
        intervals: crate::data::IntervalBands,
    ) -> Plot<crate::kind::PointInterval> {
        Self::new(PlotInput::PointInterval {
            estimate,
            category: crate::input::Positions::new(category),
            bounds: crate::input::SuppliedIntervals::Levels(intervals),
        })
    }

    /// Stack contributions in first-observed series order.
    #[must_use]
    pub fn stackplot(
        x: impl crate::data::QuantitativeAxis,
        value: NumericValues,
        series: CategoryValues,
    ) -> Plot<crate::kind::Stackplot> {
        Self::new(PlotInput::Stackplot(Box::new(
            crate::plots::stackplot::StackInput::long(x.into(), value, series),
        )))
    }

    /// Construct a filled area plot between `value` and a baseline (default constant `0.0`).
    #[must_use]
    pub fn area(x: impl Into<AxisValues>, value: NumericValues) -> Plot<crate::kind::Area> {
        Self::new(PlotInput::Area { x: x.into(), value })
    }
    /// Fold signed deviations into equal-width bands on one strip per group.
    #[must_use]
    pub fn horizon(x: impl Into<AxisValues>, value: NumericValues) -> Plot<crate::kind::Horizon> {
        Self::new(PlotInput::Horizon { x: x.into(), value })
    }

    /// Construct an ordered ribbon band between `lower` and `upper` (`lower <= upper`).
    #[must_use]
    pub fn ribbon(
        x: impl Into<AxisValues>,
        lower: NumericValues,
        upper: NumericValues,
    ) -> Plot<crate::kind::Ribbon> {
        Self::new(PlotInput::Ribbon {
            x: x.into(),
            lower,
            upper,
            mask: None,
        })
    }

    /// Construct a filled region between two potentially crossing curves `first` and `second`.
    #[must_use]
    pub fn fill_between(
        x: impl Into<AxisValues>,
        first: NumericValues,
        second: NumericValues,
    ) -> Plot<crate::kind::FillBetween> {
        Self::new(PlotInput::FillBetween {
            x: x.into(),
            first,
            second,
            condition: None,
        })
    }

    /// Stack independently sampled series in declaration order.
    pub fn stackplot_series<K: Into<crate::data::RawKey>, X: crate::data::QuantitativeAxis>(
        series: impl IntoIterator<Item = (K, X, NumericValues)>,
    ) -> crate::Result<Plot<crate::kind::Stackplot>> {
        let input = crate::plots::stackplot::StackInput::independent(
            series.into_iter().map(|(k, x, v)| (k.into(), x.into(), v)),
        )?;
        Ok(Self::new(PlotInput::Stackplot(Box::new(input))))
    }

    /// Stack one thickness row per original series, with one column per shared x.
    pub fn stackplot_matrix<K: Into<crate::data::RawKey>>(
        x: impl crate::data::QuantitativeAxis,
        keys: impl IntoIterator<Item = K>,
        thickness: crate::data::NdArray<f64, 2>,
    ) -> crate::Result<Plot<crate::kind::Stackplot>> {
        let input = crate::plots::stackplot::StackInput::matrix(
            x.into(),
            keys.into_iter().map(Into::into).collect(),
            thickness,
            Box::default(),
        )?;
        Ok(Self::new(PlotInput::Stackplot(Box::new(input))))
    }

    /// Retain measured matrix bindings supplied by adapters.
    #[doc(hidden)]
    pub fn captured_stackplot_matrix<K: Into<crate::data::RawKey>>(
        x: impl crate::data::QuantitativeAxis,
        keys: impl IntoIterator<Item = K>,
        thickness: NumericValues,
        series_columns: bool,
    ) -> crate::Result<Plot<crate::kind::Stackplot>> {
        let input = crate::plots::stackplot::StackInput::captured_matrix(
            x.into(),
            keys.into_iter().map(Into::into).collect(),
            thickness,
            series_columns,
        )?;
        Ok(Self::new(PlotInput::Stackplot(Box::new(input))))
    }

    /// Construct an ordered line plot accepting numeric, categorical, or exact temporal x-axis
    /// and numeric or exact temporal y-axis.
    #[must_use]
    pub fn line(
        x: impl Into<AxisValues>,
        y: impl crate::data::QuantitativeAxis,
    ) -> Plot<crate::kind::Line> {
        Self::new(PlotInput::Line {
            x: x.into(),
            y: y.into(),
        })
    }

    /// Plot a single response against its zero-based input positions.
    ///
    /// This does not infer a table index or generate a grouping channel.
    #[must_use]
    pub fn line_indexed(y: NumericValues) -> Plot<crate::kind::Line> {
        Self::new(PlotInput::line_indexed(y))
    }

    /// Construct a univariate function line (`y = f(x)`) without evaluating `function`.
    ///
    /// Accepts a continuous interval `(start, end)`, explicit
    /// [`crate::stats::CurveDomain::nodes`], or [`crate::stats::CurveDomain::host_axis`]
    /// when overlaid onto a host plot with an independent x-axis window.
    #[must_use]
    pub fn line_function<M>(
        domain: impl Into<crate::stats::CurveDomain>,
        function: impl crate::stats::IntoFunction<M>,
    ) -> Plot<crate::kind::Line> {
        Self::new(PlotInput::LineFunction(Box::new(
            crate::input::LineFunctionInput {
                function: function.into_function(),
                domain: domain.into(),
                sampling: crate::stats::CurveSampling::default(),
            },
        )))
    }

    /// Construct an ordered observation step plot (`pre`, `post`, or `mid`).
    #[must_use]
    pub fn step(x: impl Into<AxisValues>, y: NumericValues) -> Plot<crate::kind::Step> {
        Self::new(PlotInput::Step { x: x.into(), y })
    }

    /// Construct a stepped interval plot from `n + 1` monotonic edges and `n` values.
    #[must_use]
    pub fn stairs(
        edges: impl Into<AxisValues>,
        values: NumericValues,
    ) -> Plot<crate::kind::Stairs> {
        Self::new(PlotInput::Stairs {
            edges: edges.into(),
            values,
            indexed: false,
        })
    }

    /// Construct a stepped interval plot with explicitly generated `0..=n` edges.
    #[must_use]
    pub fn stairs_indexed(values: NumericValues) -> Plot<crate::kind::Stairs> {
        let n = values.len();
        #[allow(
            clippy::cast_precision_loss,
            reason = "indexed stairs edges represent exact interval boundary counts"
        )]
        let generated: Vec<f64> = (0..=n).map(|i| i as f64).collect();
        let origin = crate::data::DataSourceInfo::direct(vec![n + 1])
            .generated(crate::data::BindingGeneration::RowPosition, vec![n + 1]);
        let col = NumericValues::new("edges", generated)
            .with_source(origin)
            .expect("generated stairs edges shape matches n + 1");
        let edges = AxisValues::Numeric(col);
        Self::new(PlotInput::Stairs {
            edges,
            values,
            indexed: true,
        })
    }

    /// Construct a grouped summary-line plot from repeated observations at each `x`.
    ///
    /// Defaults to the arithmetic mean with no interval band. Select a summary
    /// statistic, single- or multi-level interval, weights, or sampling units
    /// on the returned [`Plot`].
    #[must_use]
    pub fn summary_line(
        x: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::SummaryLine> {
        Self::new(PlotInput::SummaryLine {
            x: x.into(),
            value,
            weights: None,
            sampling_units: None,
        })
    }

    /// Display supplied individual or population response paths.
    #[must_use]
    pub fn partial_dependence(
        input: crate::plots::DependenceInput,
    ) -> Plot<crate::kind::PartialDependence> {
        Self::new(PlotInput::PartialDependence(Box::new(input)))
    }

    /// Construct explicit-group repeated trajectories.
    #[must_use]
    pub fn trajectory(
        x: impl Into<AxisValues>,
        y: impl crate::data::QuantitativeAxis,
        group: CategoryValues,
    ) -> Plot<crate::kind::Trajectory> {
        Self::new(PlotInput::Trajectory {
            x: x.into(),
            y: y.into(),
            group,
        })
    }

    /// Pair numeric matrices column by column, following each column's row order.
    /// Either operand may instead be a vector shared by the other matrix's columns.
    pub fn line_path_columns(
        x: impl Into<crate::data::QuantityValues>,
        y: impl Into<crate::data::QuantityValues>,
    ) -> crate::Result<Plot<crate::kind::LinePath>> {
        Ok(Self::new(PlotInput::pair(x.into(), y.into(), true)?))
    }

    /// Connect each independently supplied pair in its original row order.
    /// Keys are unique and each pair has its own nonempty observation domain.
    pub fn line_path_series<
        K: Into<crate::data::RawKey>,
        X: crate::data::QuantitativeAxis,
        Y: crate::data::QuantitativeAxis,
    >(
        series: impl IntoIterator<Item = (K, X, Y)>,
    ) -> crate::Result<Plot<crate::kind::LinePath>> {
        Ok(Self::new(PlotInput::path_series(
            series
                .into_iter()
                .map(|(key, x, y)| (key.into(), x.into(), y.into())),
        )?))
    }

    /// Construct a single path in source-row order, with no group key.
    #[must_use]
    pub fn line_path(
        x: impl crate::data::QuantitativeAxis,
        y: impl crate::data::QuantitativeAxis,
    ) -> Plot<crate::kind::LinePath> {
        Self::new(PlotInput::LinePath {
            layout: crate::input::series::PathLayout::Rows,
            x: x.into(),
            y: y.into(),
            group: None,
        })
    }

    /// Construct separately connected paths using explicit group keys.
    #[must_use]
    pub fn line_path_grouped(
        x: impl crate::data::QuantitativeAxis,
        y: impl crate::data::QuantitativeAxis,
        group: CategoryValues,
    ) -> Plot<crate::kind::LinePath> {
        Self::new(PlotInput::LinePath {
            layout: crate::input::series::PathLayout::Rows,
            x: x.into(),
            y: y.into(),
            group: Some(group),
        })
    }

    /// Construct a 2D parametric curve `(x(t), y(t))` without evaluating `function`.
    ///
    /// Connects vertices in parameter `t` order rather than sorting by `x`,
    /// preserving fold-backs, self-intersections, explicit `None` gaps, and
    /// optional periodic seam closure.
    #[must_use]
    pub fn line_path_function<M>(
        parameter: impl Into<crate::stats::CurveDomain>,
        function: impl crate::stats::IntoParametricFunction<M>,
    ) -> Plot<crate::kind::LinePath> {
        Self::new(PlotInput::LinePathFunction(Box::new(
            crate::input::LinePathFunctionInput {
                function: function.into_parametric_function(),
                domain: parameter.into(),
                sampling: crate::stats::CurveSampling::default(),
            },
        )))
    }

    /// Construct a two-dimensional Cartesian errorbar plot with reusable horizontal, vertical, or
    /// dual-axis error arms.
    #[must_use]
    pub fn errorbar(
        x: impl Into<AxisValues>,
        y: impl Into<AxisValues>,
        mut arms: crate::data::ErrorArms,
    ) -> Plot<crate::kind::Errorbar> {
        let x = x.into();
        let y = y.into();
        arms.bind_scalar_units(
            x.as_numeric().and_then(NumericValues::get_unit),
            y.as_numeric().and_then(NumericValues::get_unit),
        );
        Self::new(PlotInput::Errorbar {
            x,
            y,
            arms: Box::new(arms),
        })
    }

    /// Construct a two-dimensional stem (lollipop) plot from positions and values.
    #[must_use]
    pub fn stem(position: impl Into<AxisValues>, value: NumericValues) -> Plot<crate::kind::Stem> {
        Self::new(PlotInput::Stem {
            position: position.into(),
            value,
            orientation: crate::coordinates::Orientation::Vertical,
        })
    }

    /// Construct an individual-observation strip plot from categories and numeric values.
    #[must_use]
    pub fn strip(
        category: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::Strip> {
        Self::new(PlotInput::Strip {
            category: crate::input::Positions::new(category),
            value,
            orientation: crate::coordinates::Orientation::Vertical,
        })
    }

    /// Construct a precomputed interaction-profile plot.
    #[must_use]
    pub fn interaction(
        condition: CategoryValues,
        estimate: NumericValues,
        group: CategoryValues,
        bounds: Bounds,
    ) -> Plot<crate::kind::Interaction> {
        Self::new(PlotInput::Interaction {
            condition,
            estimate,
            group,
            bounds,
        })
    }

    /// Construct a model-coefficient plot.
    #[must_use]
    pub fn coefficient(
        term: CategoryValues,
        input: CoefficientInput,
    ) -> Plot<crate::kind::Coefficient> {
        Self::new(PlotInput::Coefficient { input, term })
    }

    /// Construct a forest plot with complete bounds and a scientific reference.
    #[must_use]
    pub fn forest(
        term: CategoryValues,
        estimate: NumericValues,
        bounds: Bounds,
        reference: f64,
    ) -> Plot<crate::kind::Forest> {
        Self::new(PlotInput::Forest {
            estimate,
            term,
            bounds,
            reference,
        })
    }

    /// Construct a horizontal paired-endpoint dumbbell plot.
    #[must_use]
    pub fn dumbbell(
        category: impl Into<AxisValues>,
        left: NumericValues,
        right: NumericValues,
        endpoints: DumbbellEndpoints,
    ) -> Plot<crate::kind::Dumbbell> {
        Self::new(PlotInput::Dumbbell {
            category: crate::input::Positions::new(category),
            left,
            right,
            endpoints,
        })
    }

    /// Render a validated classification table with the native heatmap producer.
    #[must_use]
    pub fn confusion_matrix(input: crate::ConfusionInput) -> Plot<crate::kind::ConfusionMatrix> {
        Self::new(input.into_input())
    }

    /// Construct a categorical heatmap.
    #[must_use]
    pub fn heatmap(
        x: CategoryValues,
        y: CategoryValues,
        fill: NumericValues,
    ) -> Plot<crate::kind::Heatmap> {
        Self::new(PlotInput::Heatmap {
            x,
            y,
            fill,
            confusion: None,
        })
    }

    /// Construct a Gregorian calendar heatmap from civil dates or exact instants and numeric values.
    #[must_use]
    pub fn calendar_heatmap(
        dates: impl Into<AxisValues>,
        values: NumericValues,
    ) -> Plot<crate::kind::CalendarHeatmap> {
        Self::new(PlotInput::CalendarHeatmap {
            dates: dates.into(),
            values,
        })
    }

    /// Construct a vertical bar plot.
    #[must_use]
    pub fn bar(
        category: impl Into<AxisValues>,
        input: impl Into<BarInput>,
    ) -> Plot<crate::kind::Bar> {
        Self::new(PlotInput::Bar {
            category: crate::input::Positions::new(category),
            input: input.into(),
        })
    }

    /// Construct a grouped bar plot from `[category, series]` heights.
    ///
    /// Each cell draws from the resolved baseline to `baseline + height`.
    /// Both ordered axes retain their original keys; the matrix orientation
    /// is never transposed implicitly.
    #[must_use]
    pub fn bar_heights_matrix(
        categories: impl Into<AxisValues>,
        series_keys: impl Into<AxisValues>,
        heights: crate::data::NdArray<f64, 2>,
    ) -> Plot<crate::kind::Bar> {
        let (categories, input) =
            crate::input::bar_matrix_inputs(categories.into(), series_keys.into(), heights, true);
        Self::new(PlotInput::Bar {
            category: crate::input::Positions::new(categories),
            input,
        })
    }

    /// Construct a grouped bar plot from `[category, series]` absolute estimates.
    #[must_use]
    pub fn bar_estimates_matrix(
        categories: impl Into<AxisValues>,
        series_keys: impl Into<AxisValues>,
        estimates: crate::data::NdArray<f64, 2>,
    ) -> Plot<crate::kind::Bar> {
        let (categories, input) = crate::input::bar_matrix_inputs(
            categories.into(),
            series_keys.into(),
            estimates,
            false,
        );
        Self::new(PlotInput::Bar {
            category: crate::input::Positions::new(categories),
            input,
        })
    }

    /// Retain a measured rectangular selection from a host adapter.
    #[doc(hidden)]
    pub fn captured_bar_matrix(
        categories: impl Into<AxisValues>,
        series_keys: impl Into<AxisValues>,
        values: NumericValues,
        heights: bool,
    ) -> crate::Result<Plot<crate::kind::Bar>> {
        let (categories, input) = crate::input::captured_bar_matrix(
            categories.into(),
            series_keys.into(),
            values,
            heights,
        )?;
        Ok(Self::new(PlotInput::Bar {
            category: crate::input::Positions::new(categories),
            input,
        }))
    }

    /// Construct a horizontal bar plot.
    #[must_use]
    pub fn horizontal_bar(
        category: impl Into<AxisValues>,
        input: impl Into<BarInput>,
    ) -> Plot<crate::kind::HorizontalBar> {
        Self::new(PlotInput::HorizontalBar {
            category: crate::input::Positions::new(category),
            input: input.into(),
        })
    }

    /// Construct a stacked vertical bar plot.
    #[must_use]
    pub fn stacked_bar(
        category: impl Into<AxisValues>,
        value: NumericValues,
        series: CategoryValues,
    ) -> Plot<crate::kind::StackedBar> {
        Self::new(PlotInput::StackedBar {
            category: crate::input::Positions::new(category),
            value,
            series,
        })
    }

    /// Construct a stacked horizontal bar plot.
    #[must_use]
    pub fn stacked_horizontal_bar(
        category: impl Into<AxisValues>,
        value: NumericValues,
        series: CategoryValues,
    ) -> Plot<crate::kind::StackedHorizontalBar> {
        Self::new(PlotInput::StackedHorizontalBar {
            category: crate::input::Positions::new(category),
            value,
            series,
        })
    }

    /// Compute one boxplot per original key from independent sample vectors.
    pub fn boxplot_sample_sets<K: Into<crate::data::RawKey>>(
        samples: impl IntoIterator<Item = (K, NumericValues)>,
    ) -> crate::Result<Plot<crate::kind::Boxplot>> {
        Ok(Self::new(PlotInput::distribution_sets(
            samples,
            crate::plots::PlotKind::Boxplot,
        )?))
    }

    /// Compute one violin per original key from independent sample vectors.
    pub fn violin_sample_sets<K: Into<crate::data::RawKey>>(
        samples: impl IntoIterator<Item = (K, NumericValues)>,
    ) -> crate::Result<Plot<crate::kind::Violin>> {
        Ok(Self::new(PlotInput::distribution_sets(
            samples,
            crate::plots::PlotKind::Violin,
        )?))
    }

    /// Construct a box-and-whisker plot from raw samples.
    #[must_use]
    pub fn boxplot(
        category: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::Boxplot> {
        Self::new(PlotInput::Boxplot {
            sets: None,
            category: crate::input::Positions::new(category),
            value,
        })
    }

    /// Construct a box-and-whisker plot from caller-supplied or reused [`crate::plots::BoxSummary`].
    #[must_use]
    pub fn boxplot_summary(summary: crate::plots::BoxSummary) -> Plot<crate::kind::Boxplot> {
        Self::new(PlotInput::boxplot_summary(summary))
    }

    /// Construct a deep-quantile letter-value plot (boxenplot) from raw samples.
    #[must_use]
    pub fn boxenplot(
        category: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::Boxenplot> {
        Self::new(PlotInput::Boxenplot {
            category: crate::input::Positions::new(category),
            value,
        })
    }

    /// Construct a deep-quantile letter-value plot (boxenplot) from caller-supplied or reused [`crate::plots::LetterValues`].
    #[must_use]
    pub fn boxenplot_summary(summary: crate::plots::LetterValues) -> Plot<crate::kind::Boxenplot> {
        Self::new(PlotInput::boxenplot_summary(summary))
    }

    /// Construct a violin plot from raw samples.
    #[must_use]
    pub fn violin(
        category: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::Violin> {
        Self::new(PlotInput::Violin {
            sets: None,
            category: crate::input::Positions::new(category),
            value,
        })
    }

    /// Construct a violin plot from caller-supplied or reused [`crate::plots::DensityProfiles`].
    #[must_use]
    pub fn violin_curves(profiles: crate::plots::DensityProfiles) -> Plot<crate::kind::Violin> {
        Self::new(PlotInput::violin_curves(profiles))
    }

    /// Construct a ridgeline plot from raw samples, stacking density profiles along y category baselines.
    #[must_use]
    pub fn ridgeline(
        category: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::Ridgeline> {
        Self::new(PlotInput::Ridgeline {
            category: crate::input::Positions::new(category),
            value,
        })
    }

    /// Construct a ridgeline plot from caller-supplied or reused [`crate::plots::DensityProfiles`].
    #[must_use]
    pub fn ridgeline_curves(
        profiles: crate::plots::DensityProfiles,
    ) -> Plot<crate::kind::Ridgeline> {
        Self::new(PlotInput::ridgeline_curves(profiles))
    }

    /// Construct a raincloud plot.
    #[must_use]
    pub fn raincloud(input: RaincloudInput) -> Plot<crate::kind::Raincloud> {
        Self::new(PlotInput::Raincloud { input })
    }

    /// Fit an explicitly scaled statistical ellipse or draw a data-distance circle.
    #[must_use]
    pub fn data_ellipse(
        x: NumericValues,
        y: NumericValues,
        spec: crate::stats::EllipseSpec,
    ) -> Plot<crate::kind::DataEllipse> {
        Self::new(PlotInput::EllipseSamples {
            x,
            y,
            weights: None,
            mode: crate::plots::ellipse::EllipseMode::Data(spec),
        })
    }

    /// Draw n_std multiples of paired sample standard deviations along principal axes.
    #[must_use]
    pub fn covariance_ellipse(
        x: NumericValues,
        y: NumericValues,
        n_std: f64,
    ) -> Plot<crate::kind::CovarianceEllipse> {
        Self::new(PlotInput::EllipseSamples {
            x,
            y,
            weights: None,
            mode: crate::plots::ellipse::EllipseMode::Scatter(n_std),
        })
    }
    /// Draw a supplied covariance matrix without fitting observations.
    #[must_use]
    pub fn covariance_ellipse_from_covariance(
        center: [f64; 2],
        covariance: [[f64; 2]; 2],
        n_std: f64,
    ) -> Plot<crate::kind::CovarianceEllipse> {
        Self::new(PlotInput::SuppliedEllipse {
            center,
            covariance,
            n_std,
            weights: None,
        })
    }
    /// Construct a regression plot.
    #[must_use]
    pub fn regression(x: NumericValues, y: NumericValues) -> Plot<crate::kind::Regression> {
        Self::new(PlotInput::Regression { x, y })
    }

    /// Construct a marginal plot.
    #[must_use]
    pub fn marginal(x: NumericValues, y: NumericValues) -> Plot<crate::kind::Marginal> {
        Self::new(PlotInput::Marginal { x, y })
    }

    /// Construct a scatter matrix from ordered named numeric variables.
    #[must_use]
    pub fn matrix(variables: Vec<NumericValues>) -> Plot<crate::kind::Matrix> {
        Self::new(PlotInput::Matrix {
            variables: crate::data::VariableValues::from_columns(variables),
        })
    }

    /// Construct a rectangular matrix. X and Y must each be nonempty and
    /// unique by original key. Clone a column to share its binding across axes.
    /// Matching keys show a density, all other pairs show observations.
    #[must_use]
    pub fn matrix_pairs(
        xvars: Vec<NumericValues>,
        yvars: Vec<NumericValues>,
    ) -> Plot<crate::kind::Matrix> {
        Self::new(PlotInput::Matrix {
            variables: crate::data::VariableValues::new(xvars, Some(yvars), None),
        })
    }

    /// Adopt the two actual selection rules behind an adapter's variable grid.
    /// Shared columns have one capture but can have different selectors on each axis.
    #[doc(hidden)]
    pub fn captured_matrix_pairs(
        xvars: Vec<NumericValues>,
        yvars: Vec<NumericValues>,
        sources: [crate::data::DataSourceInfo; 2],
    ) -> crate::Result<Plot<crate::kind::Matrix>> {
        for (values, source) in [(&xvars, &sources[0]), (&yvars, &sources[1])] {
            let [rows, width] = source.selected_shape() else {
                return Err(crate::Error::Data(
                    "expected a rectangular Matrix selection".into(),
                ));
            };
            if values.len() != *width
                || values.iter().enumerate().any(|(i, v)| {
                    let key = source
                        .selected_keys()
                        .and_then(|keys| keys.get(i))
                        .cloned()
                        .or_else(|| {
                            source
                                .selected_indices()?
                                .get(i)
                                .copied()
                                .map(crate::data::RawKey::from)
                        });
                    v.len() != *rows
                        || v.get_source().reference() != source.reference()
                        || key.as_ref() != v.field_key()
                })
            {
                return Err(crate::Error::Data(
                    "Matrix variables do not match the captured axis".into(),
                ));
            }
        }
        let variables = crate::data::VariableValues::new(xvars, Some(yvars), Some(sources));
        variables.validate()?;
        Ok(Self::new(PlotInput::Matrix { variables }))
    }

    /// Construct a categorical beeswarm with the theme's default point color.
    #[must_use]
    pub fn beeswarm(
        category: impl Into<AxisValues>,
        value: NumericValues,
    ) -> Plot<crate::kind::Beeswarm> {
        Self::new(PlotInput::Beeswarm {
            value,
            category: crate::input::Positions::new(category),
            color: None,
        })
    }

    /// Construct a beeswarm with aligned numeric colors or a complete fixed color.
    #[must_use]
    pub fn beeswarm_colored(
        category: impl Into<AxisValues>,
        value: NumericValues,
        color: impl Into<crate::scales::ColorSource>,
    ) -> Plot<crate::kind::Beeswarm> {
        Self::new(PlotInput::Beeswarm {
            value,
            category: crate::input::Positions::new(category),
            color: Some(color.into()),
        })
    }

    /// Construct an integer grid from exact counts or a mass distribution.
    #[must_use]
    pub fn waffle(input: crate::plots::WaffleInput) -> Plot<crate::kind::Waffle> {
        Self::new(PlotInput::Waffle(input))
    }
    /// Construct a cumulative signed-delta waterfall plot.
    #[must_use]
    pub fn waterfall(
        labels: CategoryValues,
        deltas: NumericValues,
        base: f64,
    ) -> Plot<crate::kind::Waterfall> {
        Self::new(PlotInput::Waterfall {
            input: crate::input::WaterfallInput::Deltas {
                labels,
                deltas,
                base,
            },
        })
    }

    /// Construct a staged waterfall plot with per-stage `relative`, `absolute`, and `total`
    /// measures. Use `.series(...)` for independent per-series accumulation, and
    /// `.base(...)` or `.base_values(...)` for uniform or per-group baselines.
    #[must_use]
    pub fn waterfall_stages(
        category: CategoryValues,
        value: NumericValues,
        measure: Vec<crate::spec::WaterfallMeasure>,
    ) -> Plot<crate::kind::Waterfall> {
        Self::new(PlotInput::Waterfall {
            input: crate::input::WaterfallInput::Stages {
                category,
                value,
                measure: std::sync::Arc::from(measure),
                measure_source: None,
                base: crate::input::WaterfallBase::Scalar(0.0),
            },
        })
    }

    /// Construct a standalone ordered stage funnel plot.
    ///
    /// Preserves supplied stage order, nonnegative quantities, and optional `.series(...)`
    /// grouping without merging distinct raw keys by display text. Use
    /// `.encoding(StageFunnelEncoding::Area)` for polygon-area proportionality,
    /// `.connectors(true)` for adjacent stage bridges, `.show_values(true)` for quantity labels,
    /// and `.percent_labels(...)` for per-series retention or share percentages.
    #[must_use]
    pub fn stage_funnel(
        stage: CategoryValues,
        value: NumericValues,
    ) -> Plot<crate::kind::StageFunnel> {
        Self::new(PlotInput::StageFunnel {
            stage,
            value,
            series: None,
        })
    }

    /// Draw supplied geometry on a Cartesian pair of trained axes. The
    /// declaration is the first added layer; there is no statistical primary.
    pub fn geometry(
        shapes: crate::elements::Geometry2D,
    ) -> crate::Result<Plot<crate::kind::Drawing>> {
        use crate::coordinates::AxisRef;
        Self::drawing()
            .axes([AxisRef::X, AxisRef::Y])?
            .add(crate::Layer::geometry(shapes)?)
    }

    /// Construct a blank authorable 2D drawing area with zero default axes (`01`).
    #[must_use]
    pub fn drawing() -> Plot<crate::kind::Drawing> {
        Self::new(PlotInput::Drawing)
    }

    /// Construct a single-metric `Indicator` plot displaying a scalar primary value.
    ///
    /// Accepts `f64`, signed/unsigned integers, [`crate::data::ExactInteger`],
    /// [`crate::units::Quantity`], or [`crate::plots::IndicatorScalar`].
    #[must_use]
    pub fn indicator(
        value: impl Into<crate::plots::IndicatorScalar>,
    ) -> Plot<crate::kind::Indicator> {
        Self::new(PlotInput::Indicator(
            crate::input::indicator::IndicatorInput::Value {
                value: crate::input::indicator::IndicatorSource::Scalar(value.into()),
                reference: None,
                delta: None,
            },
        ))
    }

    /// Construct a single-metric `Indicator` plot from a precomputed supplied delta.
    ///
    /// Renders only `ElementRole::IndicatorDelta` without inventing or inverting a primary value.
    #[must_use]
    pub fn indicator_delta(
        delta: impl Into<crate::plots::IndicatorScalar>,
        kind: crate::plots::Delta,
    ) -> Plot<crate::kind::Indicator> {
        Self::new(PlotInput::Indicator(
            crate::input::indicator::IndicatorInput::DeltaValue {
                delta: delta.into(),
                kind,
                invalid_delta_edit: false,
            },
        ))
    }

    /// Construct a single-metric `Indicator` plot from a numeric observation column
    /// using an explicit [`crate::plots::IndicatorReduction`].
    #[must_use]
    pub fn indicator_values(
        values: NumericValues,
        reduction: crate::plots::IndicatorReduction,
    ) -> Plot<crate::kind::Indicator> {
        Self::new(PlotInput::Indicator(
            crate::input::indicator::IndicatorInput::Value {
                value: crate::input::indicator::IndicatorSource::NumericColumn {
                    values,
                    reduction,
                },
                reference: None,
                delta: None,
            },
        ))
    }

    /// Construct a single-metric `Indicator` plot from an exact integer observation column
    /// using an explicit [`crate::plots::IndicatorReduction`].
    #[must_use]
    pub fn indicator_integers(
        values: crate::data::IntegerValues,
        reduction: crate::plots::IndicatorReduction,
    ) -> Plot<crate::kind::Indicator> {
        Self::new(PlotInput::Indicator(
            crate::input::indicator::IndicatorInput::Value {
                value: crate::input::indicator::IndicatorSource::IntegerColumn {
                    values,
                    reduction,
                },
                reference: None,
                delta: None,
            },
        ))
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

impl<K: crate::kind::ExactFamily> From<Plot<K>> for Plot<crate::kind::Any> {
    fn from(plot: Plot<K>) -> Self {
        plot.erase()
    }
}

impl<K: crate::kind::Marker> From<&Plot<K>> for Plot<crate::kind::Any> {
    fn from(plot: &Plot<K>) -> Self {
        Plot {
            description: plot.description.clone(),
            marker: PhantomData,
        }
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
}

impl<K: crate::kind::IntoDrawing> Plot<K> {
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
    /// Place a snapshotted child plot inside this plot's scientific plotting area.
    ///
    /// `rect` is relative to the parent's final plotting-area top-left origin:
    /// use [`crate::layout::LayoutRect::fraction`] for shares of the parent plotting
    /// area or [`crate::layout::LayoutRect::pixels`] for fixed CSS pixels. Accepts an
    /// owned or borrowed child plot and snapshots its configuration at attach time.
    /// Child plots have independent axes, projection, clipping and text/picking
    /// ownership. Use [`Self::inset_with`] to select a parent facet or request
    /// a source frame and connectors.
    pub fn inset(
        self,
        child: impl Into<Plot>,
        rect: impl Into<crate::layout::LayoutRect>,
    ) -> crate::Result<Self> {
        self.inset_with(child, rect, InsetOptions::default())
    }

    /// Place a snapshotted child plot with explicit source-frame and connector options.
    ///
    /// An explicit [`InsetOptions::source_window`] marks that parent-data region
    /// without changing the child window or expanding the parent domain. With
    /// connectors enabled but no explicit window, the source frame uses the child's
    /// same-operation actual window only when both axes clearly correspond;
    /// otherwise preparation reports the missing explicit parent region.
    /// A row-faceted parent requires [`InsetOptions::facet`] or
    /// [`InsetOptions::target`]. For Matrix or Marginal, pass explicit local
    /// region paths with [`InsetOptions::target`] and [`crate::elements::ViewTarget::members`].
    /// Address a child by appending its original
    /// declaration slot to the occupied parent path. Row-faceted, Matrix and Marginal
    /// children retain their panel paths and require an explicit source window
    /// for connectors.
    pub fn inset_with(
        mut self,
        child: impl Into<Plot>,
        rect: impl Into<crate::layout::LayoutRect>,
        options: InsetOptions,
    ) -> crate::Result<Self> {
        let rect = rect.into();
        let child = child.into().into_description();
        self.description.push_inset(child, rect, options)?;
        Ok(self)
    }

    /// Attach a native [`crate::Element`], [`crate::Layer`], [`crate::elements::GuideSpec`],
    /// [`crate::elements::Path2D`],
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
        let content = content.into();
        if self.description.kind() == PlotKind::Line {
            if let crate::elements::ElementSnapshot::Layer(crate::elements::Layer {
                declaration: crate::elements::LayerDeclaration::Points(snapshot),
                ..
            }) = content
            {
                let layer = snapshot.attach(&mut self.description)?;
                self.description.push_point_layer(layer);
                return Ok(self);
            }
        }
        if matches!(
            self.description.kind(),
            PlotKind::Bar | PlotKind::HorizontalBar
        ) {
            if let crate::elements::ElementSnapshot::Layer(crate::elements::Layer {
                declaration: crate::elements::LayerDeclaration::BarPoints(snapshot),
                ..
            }) = content
            {
                let layer = snapshot.attach(&mut self.description)?;
                self.description.push_bar_point_layer(layer);
                return Ok(self);
            }
        }
        let ordinal = self.description.added_layers_spec().len();
        let item = content
            .into_added_layer_content(ordinal)?
            .with_fresh_identity();
        self.description.push_added_content(item)?;
        Ok(self)
    }

    /// Place one shaped line along a `Path2D`, a live native path or a primary or installed
    /// Line or LinePath route. Use `ElementRef::group` to select among routes.
    /// Use [`crate::Element::pathtext`] to customize the station or transform.
    /// For an independent coordinate table, attach a [layer with x and y](crate::elements::PathTextCarrier::LayerXY)
    /// via [`Self::add`] instead.
    pub fn pathtext(
        self,
        carrier: impl Into<crate::elements::PathTextCarrier>,
        text: impl Into<crate::Text>,
    ) -> crate::Result<Self> {
        self.add(crate::Element::pathtext(carrier, text))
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
        let ordinal = self.description.added_layers_spec().len();
        let mut item = content
            .into()
            .into_added_layer_content(ordinal)?
            .with_fresh_identity();
        item.set_name(Some(name));
        self.description.push_added_content(item)?;
        Ok(self)
    }

    /// Attach a native [`crate::Element`], [`crate::Layer`], geometry primitive, or frozen
    /// [`crate::elements::DrawnElement`] with full [`crate::elements::Overlay`] targeting,
    /// splitting, axis assignment, ordering, domain, key, clip, and name options (`B04` / `01a`).
    #[expect(
        clippy::needless_pass_by_value,
        reason = "public consuming Plot::add_with builder signature takes Overlay by value"
    )]
    pub fn add_with(
        mut self,
        content: impl Into<crate::elements::ElementSnapshot>,
        options: crate::elements::Overlay,
    ) -> crate::Result<Self> {
        if self.kind() == PlotKind::Table {
            return Err(crate::Error::Data(
                "Table cannot host scientific layers".into(),
            ));
        }
        let ordinal = self.description.added_layers_spec().len();
        let mut item = content
            .into()
            .into_added_layer_content(ordinal)?
            .with_fresh_identity();
        if let crate::builder::AddedLayerContent::Scientific(sci) = &mut item {
            if let Some(cell) = &options.source_view {
                if let Some(spec) = sci.source.facet_spec() {
                    crate::elements::overlay::validate_facet_cell_exists(
                        spec,
                        cell,
                        "add_with source_view",
                    )?;
                    sci.source_view = Some(cell.clone());
                } else {
                    return Err(crate::Error::Data(
                        "source_view requires a faceted source layer".into(),
                    ));
                }
            } else if sci.source_view.is_none() && sci.source.facet_spec().is_some() {
                return Err(crate::Error::Data(
                    "adding a faceted primary layer requires explicit source_view specifying one original facet cell".into(),
                ));
            }
            if let Some(region) = &options.source_region {
                let extracted =
                    crate::elements::overlay::extract_composite_source_view(&sci.source, region)?;
                sci.source = extracted;
                sci.source.refresh_scientific_identity();
                sci.source_region = Some(region.clone());
            } else if matches!(
                sci.source.kind(),
                crate::spec::PlotKind::Marginal | crate::spec::PlotKind::Matrix
            ) {
                return Err(crate::Error::Data(
                    format!(
                        "adding a composite {} primary layer requires explicit source_view selecting one sub-panel",
                        sci.source.kind().name()
                    )
                    .into(),
                ));
            }
        }
        self.description
            .apply_overlay_and_push_content(item, &options, None, None)?;
        Ok(self)
    }

    /// Overlay another exact scientific plot onto this plot using default targeting (`B04`).
    pub fn overlay<L: crate::kind::ExactFamily>(self, other: Plot<L>) -> crate::Result<Self> {
        self.overlay_with(other, crate::elements::Overlay::default())
    }

    /// Overlay another exact scientific plot with explicit [`crate::elements::Overlay`]
    /// facet/target/split/source_view/axis/order/domain/key/clip/name options (`B04` / `B08`).
    ///
    /// Preserves the source plot's actual native scientific preparation, roles, intervals,
    /// styling/explicit sub-theme, source member identities, and existing attached layers in
    /// true declaration order. Assigning a missing secondary axis side automatically creates
    /// an independent secondary axis inheriting the overlaid plot's axis options and title
    /// (including temporal specifications). Assigning an existing *converted* secondary axis
    /// fails atomically without modifying `self`.
    pub fn overlay_with<L: crate::kind::ExactFamily>(
        mut self,
        other: Plot<L>,
        mut options: crate::elements::Overlay,
    ) -> crate::Result<Self> {
        if self.kind() == PlotKind::Table || other.kind() == PlotKind::Table {
            return Err(crate::Error::Data(
                "Table cannot participate in scientific overlays".into(),
            ));
        }
        let mut source = other.into_description();
        if let Some(region) = &options.source_region {
            if let Some(cell) = source.matrix_child(region)? {
                source = cell.child.clone();
                options.source_region = None;
            }
        }
        if let Some(panel) = options
            .source_region
            .as_ref()
            .and_then(|path| source.mounted_strip(path))
        {
            source = panel.child.clone();
            options.source_region = None;
        }
        if !self.description.edit_regions(
            options.target.as_ref(),
            mount::RegionalEdit::Overlay(&source, &options),
        )? {
            self.description.apply_plot_overlay(&source, &options)?;
        }
        Ok(self)
    }

    /// Configure local axis overrides on selected panel(s) (`B04` / `B08`).
    ///
    /// Literal `ViewTarget::facet("all")` targets an actual facet key named `"all"` and
    /// fails with `UnknownKey` when absent; use `ViewTarget::each()` to target every panel.
    pub fn axis_in(
        mut self,
        target: crate::elements::ViewTarget,
        axis: crate::coordinates::AxisRef,
        mut edit: crate::coordinates::AxisOptions,
    ) -> crate::Result<Self> {
        if self
            .description
            .edit_regions(Some(&target), mount::RegionalEdit::Axis(&axis, &edit))?
        {
            return Ok(self);
        }
        validate_axis_in_entry(&self.description, &target, &axis, &edit)?;
        self.description
            .capture_local_units(&target, &axis, &mut edit)?;
        let overrides = &mut self.description.payload_mut().local_axis_overrides;
        let independent_source = match axis {
            crate::coordinates::AxisRef::Secondary { side, .. } if edit.get_unit().is_some() => {
                Some(usize::from(!side.is_horizontal()))
            }
            _ => None,
        };
        let secondary = matches!(axis, crate::coordinates::AxisRef::Secondary { .. });
        overrides.push((target, axis, edit));
        local_axis::retire_callbacks(overrides);
        if secondary {
            self.description.capture_secondary_coordinates();
        }
        if let Some(side) = independent_source {
            self.description.capture_layer_sources(side);
        }
        Ok(self)
    }

    /// Inspect a declared secondary axis with any local [`Self::axis_in`] overrides resolved
    /// for `panel` (`B08`).
    pub fn get_secondary_axis_in(
        &self,
        panel: &crate::layout::PanelPath,
        axis: &crate::coordinates::AxisRef,
    ) -> crate::Result<crate::coordinates::SecondaryAxis> {
        self.description
            .validate_axis_target(&crate::elements::ViewTarget::Members(vec![panel.clone()]))?;
        let base = self
            .get_secondary_axis(axis)
            .map_err(|e| e.with_prefix(&format!("panel {panel:?}")))?;
        let orig_facet = panel.steps().iter().rev().find_map(|step| match step {
            crate::layout::PanelStep::Facet(cell) => Some(cell),
            _ => None,
        });
        let mut opts = base.get_options().clone();
        for (target, ov_axis, edit) in self.description.local_axis_overrides_spec() {
            if ov_axis == axis && target.matches_panel(orig_facet, panel) {
                merge_axis_options(&mut opts, edit);
            }
        }
        base.with_effective_options(opts)
    }

    /// Override the primary marker shape (including custom [`crate::style::PointShape::path`], `03`).
    #[must_use]
    pub fn point_shape(mut self, shape: crate::style::PointShape) -> Self {
        self.description.set_primary_point_shape(Some(shape));
        self
    }

    /// Clear any explicit primary marker shape override so the plot inherits its theme default.
    #[must_use]
    pub fn clear_point_shape(mut self) -> Self {
        self.description.set_primary_point_shape(None);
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
        self.description.set_primary_point_outline(stroke.into());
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
        self.description
            .set_primary_path_effects(effects.into_iter().collect());
        self
    }

    /// Inspect primary layer path effects.
    #[must_use]
    pub fn get_primary_path_effects(&self) -> &[crate::style::PathEffect] {
        self.description.primary_path_effects_spec()
    }
}

/// Validate one `axis_in` entry against `description` (shared by `Plot::axis_in` and recipe decode).
#[expect(
    clippy::too_many_lines,
    reason = "validates target panel, axis existence, converted restrictions, scale/breaks/ticks, and temporal kind parity"
)]
pub(crate) fn validate_axis_in_entry(
    description: &PlotDescription,
    target: &crate::elements::ViewTarget,
    axis: &crate::coordinates::AxisRef,
    edit: &crate::coordinates::AxisOptions,
) -> crate::Result<()> {
    description.validate_axis_target(target)?;
    edit.validate_units()?;
    if !matches!(axis, crate::coordinates::AxisRef::Secondary { .. })
        && (edit.get_result_unit().is_some() || edit.patch.result_unit_clear)
    {
        return Err(crate::Error::Data(
            format!("{target:?} {axis:?}: result_unit requires a manual secondary axis").into(),
        ));
    }
    if let Some((lo, hi)) = edit.window.filter(|_| !edit.has_physical_window()) {
        if !lo.is_finite() || !hi.is_finite() || lo >= hi {
            return Err(crate::Error::Data(
                format!("axis_in window requires finite lo < hi; got ({lo}, {hi})").into(),
            ));
        }
    }
    if let Some(tw) = &edit.temporal_window {
        tw.validate("axis_in")?;
    }
    edit.scale.validate()?;
    if !edit.breaks.is_empty() {
        let _ = crate::coordinates::scale::normalize_breaks(&edit.breaks, "axis_in")?;
    }
    if let Some(win) = edit.window.filter(|_| !edit.has_physical_window()) {
        // Function scales need the actual panel and its resolved window.
        if !edit.scale.is_function() && (edit.patch.scale || edit.scale.is_nonlinear()) {
            let _ = edit.scale.validate_range(win, "axis_in")?;
        }
    }
    if let Some(ticks) = &edit.exact_ticks {
        if ticks.is_empty() {
            return Err(crate::Error::Data(
                "axis_in: explicit ticks must not be empty".into(),
            ));
        }
        let mut prev: Option<f64> = None;
        for (idx, t) in ticks.iter().enumerate() {
            if !t.position.is_finite() {
                return Err(crate::Error::Data(
                    format!("axis_in: explicit tick {idx} position must be finite").into(),
                ));
            }
            if let Some(p) = prev {
                if t.position <= p {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in: explicit ticks must be strictly ascending ({} after {p})",
                            t.position
                        )
                        .into(),
                    ));
                }
            }
            if let Some((lo, hi)) = edit.window.filter(|_| !edit.has_physical_window()) {
                let tol = 1e-12 * (hi - lo).abs().max(1.0);
                if t.position < lo - tol || t.position > hi + tol {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in: explicit tick {idx} position {} lies outside window [{lo}, {hi}]",
                            t.position
                        )
                        .into(),
                    ));
                }
            }
            prev = Some(t.position);
        }
    }
    match axis {
        crate::coordinates::AxisRef::X | crate::coordinates::AxisRef::Y => {
            let is_x = matches!(axis, crate::coordinates::AxisRef::X);
            let axis_name = if is_x { "x-axis" } else { "y-axis" };
            if let Some(temp_kind) = description.temporal_axis_kind(is_x) {
                if edit.has_numeric_only_fields() {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in on temporal {axis_name} ({}) cannot set numeric window, exact ticks, NumericFormat, nonlinear scale, breaks, or numeric TickGeneration",
                            temp_kind.label()
                        )
                        .into(),
                    ));
                }
                if let Some(tw) = &edit.temporal_window {
                    if tw.kind() != temp_kind {
                        return Err(crate::Error::Data(
                            format!(
                                "axis_in on {axis_name}: window type {} does not match axis type {}",
                                tw.kind().label(),
                                temp_kind.label()
                            )
                            .into(),
                        ));
                    }
                }
                if let Some(tt) = &edit.temporal_exact_ticks {
                    if tt.is_empty() {
                        return Err(crate::Error::Data(
                            format!(
                                "axis_in on {axis_name}: explicit temporal ticks must not be empty"
                            )
                            .into(),
                        ));
                    }
                    let mut prev: Option<i128> = None;
                    for (idx, t) in tt.iter().enumerate() {
                        let got_kind = t.position.temporal_kind();
                        if got_kind != Some(temp_kind) {
                            return Err(crate::Error::Data(
                                format!(
                                    "axis_in on {axis_name}: exact tick {idx} kind {:?} does not match axis type {}",
                                    got_kind.map(crate::coordinates::time::TemporalKind::label),
                                    temp_kind.label()
                                )
                                .into(),
                            ));
                        }
                        let raw = t.position.exact_temporal().ok_or_else(|| {
                            crate::Error::Data(
                                format!("axis_in on {axis_name}: tick {idx} is not temporal")
                                    .into(),
                            )
                        })?;
                        if let Some(p) = prev {
                            if raw <= p {
                                return Err(crate::Error::Data(
                                    format!(
                                        "axis_in on {axis_name}: explicit temporal ticks must be strictly ascending"
                                    )
                                    .into(),
                                ));
                            }
                        }
                        if let Some(tw) = &edit.temporal_window {
                            let (lo, hi) = tw.exact_pair();
                            if raw < lo || raw > hi {
                                return Err(crate::Error::Data(
                                    format!(
                                        "axis_in on {axis_name}: explicit temporal tick {idx} lies outside window"
                                    )
                                    .into(),
                                ));
                            }
                        }
                        prev = Some(raw);
                    }
                }
            } else if edit.has_temporal_fields() {
                return Err(crate::Error::Data(
                    format!(
                        "axis_in on numeric {axis_name}: temporal window, temporal ticks, or TimeTicks require a temporal axis"
                    )
                    .into(),
                ));
            }
        }
        crate::coordinates::AxisRef::Secondary { side, index } => {
            let found = description
                .secondary_axes_spec()
                .iter()
                .filter(|s| s.side() == *side)
                .nth(*index)
                .ok_or_else(|| {
                    crate::Error::Data(
                        format!("axis_in references undeclared secondary axis {side:?}[{index}]")
                            .into(),
                    )
                })?;
            found
                .check_unit_edit(edit)
                .map_err(|err| err.with_prefix(&format!("{target:?} {axis:?}")))?;
            let sec_temporal_kind = description.secondary_axis_temporal_kind(*side, *index);
            if sec_temporal_kind.is_some() && edit.edits_units() {
                return Err(crate::Error::Data(
                    format!("{target:?} {axis:?}: units require a numeric axis").into(),
                ));
            }
            if edit.has_temporal_fields() {
                let Some(temp_kind) = sec_temporal_kind else {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in on secondary axis {side:?}[{index}]: temporal overrides are not valid on numeric secondary axes"
                        )
                        .into(),
                    ));
                };
                let axis_name = format!("secondary axis {side:?}[{index}]");
                if let Some(tw) = &edit.temporal_window {
                    if tw.kind() != temp_kind {
                        return Err(crate::Error::Data(
                            format!(
                                "axis_in on {axis_name}: {} limits do not match {} axis",
                                tw.kind().label(),
                                temp_kind.label()
                            )
                            .into(),
                        ));
                    }
                    tw.validate(&axis_name)?;
                }
                if let Some(tg) = &edit.time_generation {
                    tg.validate_for(temp_kind, &axis_name)?;
                }
                if let Some(tt) = &edit.temporal_exact_ticks {
                    if tt.is_empty() {
                        return Err(crate::Error::Data(
                            format!(
                                "axis_in on {axis_name}: explicit temporal ticks cannot be empty"
                            )
                            .into(),
                        ));
                    }
                    let mut prev: Option<i128> = None;
                    for (idx, t) in tt.iter().enumerate() {
                        let got_kind = t.position.temporal_kind();
                        if got_kind != Some(temp_kind) {
                            return Err(crate::Error::Data(
                                format!(
                                    "axis_in on {axis_name}: exact tick {idx} kind {:?} does not match axis type {}",
                                    got_kind.map(crate::coordinates::time::TemporalKind::label),
                                    temp_kind.label()
                                )
                                .into(),
                            ));
                        }
                        let raw = t.position.exact_temporal().ok_or_else(|| {
                            crate::Error::Data(
                                format!("axis_in on {axis_name}: tick {idx} is not temporal")
                                    .into(),
                            )
                        })?;
                        if let Some(p) = prev {
                            if raw <= p {
                                return Err(crate::Error::Data(
                                    format!(
                                        "axis_in on {axis_name}: explicit temporal ticks must be strictly ascending"
                                    )
                                    .into(),
                                ));
                            }
                        }
                        if let Some(tw) = &edit.temporal_window {
                            let (lo, hi) = tw.exact_pair();
                            if raw < lo || raw > hi {
                                return Err(crate::Error::Data(
                                    format!(
                                        "axis_in on {axis_name}: explicit temporal tick {idx} lies outside window"
                                    )
                                    .into(),
                                ));
                            }
                        }
                        prev = Some(raw);
                    }
                }
            } else if let Some(temp_kind) = sec_temporal_kind {
                let axis_name = format!("secondary axis {side:?}[{index}]");
                if edit.window.is_some() {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in on {axis_name}: numeric limits cannot be applied to a {} axis",
                            temp_kind.label()
                        )
                        .into(),
                    ));
                }
                if edit.exact_ticks.is_some() {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in on {axis_name}: numeric exact ticks cannot be applied to a {} axis",
                            temp_kind.label()
                        )
                        .into(),
                    ));
                }
            }
            if found.is_converted() {
                if edit.window.is_some() || edit.patch.window_auto {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in: converted secondary axis {side:?}[{index}] cannot override window/limits"
                        )
                        .into(),
                    ));
                }
                if edit.scale.is_nonlinear() {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in: converted secondary axis {side:?}[{index}] cannot set a nonlinear scale"
                        )
                        .into(),
                    ));
                }
                if edit.reversed {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in: converted secondary axis {side:?}[{index}] cannot reverse direction"
                        )
                        .into(),
                    ));
                }
                if !edit.breaks.is_empty() {
                    return Err(crate::Error::Data(
                        format!(
                            "axis_in: converted secondary axis {side:?}[{index}] cannot set independent breaks"
                        )
                        .into(),
                    ));
                }
            }
        }
        crate::coordinates::AxisRef::Floating(name) => {
            if edit.edits_units() {
                return Err(crate::Error::Data(
                    format!("{target:?} {axis:?}: a floating axis has no independent unit").into(),
                ));
            }
            if edit.has_temporal_fields() {
                return Err(crate::Error::Data(
                    format!(
                        "axis_in on floating axis {name:?}: temporal overrides are not valid on numeric floating axes"
                    )
                    .into(),
                ));
            }
            let exists = description
                .floating_axes_spec()
                .iter()
                .any(|f| f.name.as_deref() == Some(name.as_str()));
            if !exists {
                return Err(crate::Error::Data(
                    format!("axis_in references undeclared floating axis {name:?}").into(),
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn merge_axis_options(
    dst: &mut crate::coordinates::AxisOptions,
    src: &crate::coordinates::AxisOptions,
) {
    if src.patch.label || src.label.is_some() {
        dst.label.clone_from(&src.label);
        dst.patch.label = true;
    }
    if src.patch.window_auto {
        dst.window = None;
        dst.temporal_window = None;
        dst.patch.window_auto = true;
    } else if src.window.is_some() {
        dst.window = src.window;
        dst.temporal_window = None;
        dst.patch.window_auto = false;
    } else if src.temporal_window.is_some() {
        dst.temporal_window.clone_from(&src.temporal_window);
        dst.window = None;
        dst.patch.window_auto = false;
    }
    if src.patch.scale || src.scale != crate::coordinates::AxisScale::Linear {
        dst.scale = src.scale.clone();
        dst.patch.scale = true;
    }
    if src.patch.reversed || src.reversed {
        dst.reversed = src.reversed;
        dst.patch.reversed = true;
    }
    if src.patch.breaks || !src.breaks.is_empty() {
        dst.breaks.clone_from(&src.breaks);
        dst.patch.breaks = true;
    }
    if src.patch.exact_ticks_clear
        || src.exact_ticks.is_some()
        || src.temporal_exact_ticks.is_some()
        || src.inherited_ticks.is_some()
    {
        dst.inherited_ticks.clone_from(&src.inherited_ticks);
    }
    if src.patch.exact_ticks_clear {
        dst.exact_ticks = None;
        dst.temporal_exact_ticks = None;
        dst.patch.exact_ticks_clear = true;
    } else if src.exact_ticks.is_some() || src.inherited_ticks.is_some() {
        dst.exact_ticks.clone_from(&src.exact_ticks);
        dst.temporal_exact_ticks = None;
        dst.patch.exact_ticks_clear = false;
    } else if src.temporal_exact_ticks.is_some() {
        dst.temporal_exact_ticks
            .clone_from(&src.temporal_exact_ticks);
        dst.exact_ticks = None;
        dst.patch.exact_ticks_clear = false;
    }
    if src.patch.generation || !src.generation.is_automatic() {
        dst.generation = src.generation.clone();
        dst.patch.generation = true;
    }
    if src.patch.time_generation_clear {
        dst.time_generation = None;
        dst.patch.time_generation_clear = true;
    } else if src.time_generation.is_some() {
        dst.time_generation.clone_from(&src.time_generation);
        dst.patch.time_generation_clear = false;
    }
    if src.patch.format_clear {
        dst.format = None;
        dst.patch.format_clear = true;
    } else if src.format.is_some() {
        dst.format.clone_from(&src.format);
        dst.patch.format_clear = false;
    }
    if src.patch.minor_ticks || src.minor_ticks != crate::coordinates::MinorTicks::none() {
        let prev_fmt = dst.minor_ticks.format.clone();
        dst.minor_ticks = src.minor_ticks.clone();
        if dst.minor_ticks.format.is_none() && !src.patch.minor_format_clear {
            dst.minor_ticks.format = prev_fmt;
        }
        dst.patch.minor_ticks = true;
    }
    if src.patch.minor_format_clear {
        dst.minor_ticks.format = None;
        dst.patch.minor_format_clear = true;
    } else if let Some(mf) = &src.minor_ticks.format {
        dst.minor_ticks.format = Some(std::sync::Arc::clone(mf));
        dst.patch.minor_format_clear = false;
    }
    if src.patch.visible || !src.visible {
        dst.visible = src.visible;
        dst.patch.visible = true;
    }
    src.merge_unit_edit(dst);
}

impl PlotDescription {
    pub(crate) fn apply_plot_overlay(
        &mut self,
        other_desc: &PlotDescription,
        options: &crate::elements::Overlay,
    ) -> crate::Result<Vec<usize>> {
        let ordinal = self.added_layers_spec().len();
        let entries =
            crate::elements::overlay::build_overlay_entries(self, other_desc, options, ordinal)?;
        self.install_plot_overlay(other_desc, options, entries)
    }

    fn install_plot_overlay(
        &mut self,
        other_desc: &PlotDescription,
        options: &crate::elements::Overlay,
        entries: crate::elements::overlay::OverlayBatch,
    ) -> crate::Result<Vec<usize>> {
        let inherited_x = if matches!(
            options.x_axis,
            Some(crate::coordinates::AxisRef::Secondary { .. })
        ) {
            Some(other_desc.inherited_options(0)?)
        } else {
            None
        };
        let inherited_y = if matches!(
            options.y_axis,
            Some(crate::coordinates::AxisRef::Secondary { .. })
        ) {
            Some(other_desc.inherited_options(1)?)
        } else {
            None
        };
        self.apply_overlay_and_push_contents(
            entries,
            options,
            inherited_x.as_ref(),
            inherited_y.as_ref(),
        )
    }
}

/// Drop a set of contributed layers together with their ordering entries
/// and descendant edits, leaving the host's own declarations in place.
pub(crate) fn strip_layers(plot: &mut PlotDescription, owns: impl Fn(usize) -> bool) {
    let payload = plot.payload_mut();
    let mut removed = std::collections::HashSet::new();
    payload.added_layers.retain(|entry| {
        if !owns(entry.slot) {
            return true;
        }
        crate::elements::ops::collect_added_content_subtree_ids(&entry.content, &mut removed);
        false
    });
    payload
        .element_overrides
        .retain(|key, _| !removed.contains(&key.instance));
    payload
        .layer_draw_order
        .retain(|slot| !matches!(slot, crate::elements::LayerSlot::Added(i) if owns(*i)));
}
