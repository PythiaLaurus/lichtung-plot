//! Plot logical ndarray vectors, selected table columns and rectangular grids.
//!
//! The complete native renderer API is re-exported unchanged. Additional family
//! constructors bind foreign inputs eagerly; only `from_data` retains a read-only
//! source context for later logical-column lookup. `.into()` hands off an owned
//! native plot and releases that context. Validity pairs use **true = present**.
//!
//! Use `output::Pages::new(&[&adapter])` or `frames.push(&adapter, duration)?` to capture
//! the native configuration without retaining the data source.
//! [`PlotAdapter::into_parts`] preserves source-free [`binding::BindingMetadata`] alongside
//! the native Plot; restore the matching pair with [`PlotAdapter::from_parts`] or
//! [`PlotAdapter::from_parts_with_data`] without reconstructing its configuration.
//! [`binding::ColumnProjection`] associates borrowed one-column sources with their original
//! logical coordinates; optional raw identities remain separate from display labels.
//! Live references from [`PlotAdapter::element_ref`] can be passed directly to
//! [`PlotAdapter::pathtext`] (or [`Element::pathtext`] via [`PlotAdapter::add`] /
//! [`PlotAdapter::add_with`]), and independent coordinate tracks bind through
//! [`PlotAdapter::pathtext_from_data`], while retaining the exact family and lookup context.
//!
//! Strided, transposed, reversed, Fortran and broadcast views follow logical index
//! order. Nulls and present NaNs stay distinct; numeric primitives round to f64.
//!
//! Native capability bounds also apply to adapter receivers:
//! ```compile_fail
//! use lichtung_plot_ndarray::{scales::AlphaEncoding, Scatter};
//! fn unsupported(plot: Scatter<'_>) {
//!     plot.line_alpha(AlphaEncoding::theme()); // Scatter has no line target.
//! }
//! ```

#![allow(
    clippy::needless_pass_by_value,
    reason = "ndarray views are lightweight borrowed descriptors conventionally accepted by value"
)]

mod alpha;
mod bar_labels;
/// External data and source-binding policies.
pub mod binding;
mod capture;
mod element;
/// Native element declarations and local data-binding constructors.
pub mod elements;
mod error;
mod error_arms;
mod frontend;
mod input;
mod labels;
mod layers;
mod projection;
mod recipe_input;
#[doc(hidden)]
pub use recipe_input::NdarrayBinding;
mod significance;
mod snapshot;
mod source;
mod unit_input;
#[cfg(feature = "uom")]
mod uom_input;

pub use error::AdapterError;
#[doc(hidden)]
pub use frontend::PanelIdInput;
pub use frontend::{
    Area, Bar, Beeswarm, Boxenplot, Boxplot, CalendarHeatmap, Coefficient, ConfusionMatrix,
    CovarianceEllipse, DataEllipse, Density, Dotplot, Dumbbell, Ecdf, Errorbar, Euler, Eventplot,
    FillBetween, Forest, Heatmap, Histogram, Horizon, HorizontalBar, Indicator, Interaction, Line,
    LinePath, MappedMarginal, MappedMatrix, Marginal, Matrix, MatrixMark, Ohlc, PanelDraw,
    PartialDependence, PlotAdapter, PointInterval, Qq, Raincloud, Regression, Ribbon, Ridgeline,
    Rugplot, Scatter, StackedBar, StackedHorizontalBar, Stackplot, StageFunnel, Stairs, Stem, Step,
    Strip, SummaryLine, Table, Timeline, Trajectory, Upset, Violin, Waffle, Waterfall,
};
pub use layers::LayerAdapter;
/// A two-axis native drawing with one supplied geometry layer.
pub type Geometry<'source> = PlotAdapter<'source, kind::Drawing>;
pub use lichtung_plot::{
    animation, composition, coordinates, data, errors, formatting, guides, kind, layout, operation,
    output, plots, recipe, scales, stats, style, text, theme, units, AlignmentBox, AlignmentEdges,
    AlignmentGroup, AlignmentOptions, AnnotationValues, BooleanValues, Canvas, CategoryValues,
    CellValueData, CellValues, Color, ConfusionAnnotation, ConfusionDenominator, ConfusionInput,
    ConfusionNormalization, ConfusionResult, Delta, Drawing, Element, Error, Faceted, FormulaBox,
    IndicatorDeltaStatus, IndicatorNumberValue, IndicatorReduction, IndicatorResult,
    IndicatorScalar, InsetOptions, Layer, MathBreaks, MathDirection, MathStyle, NumericFormat,
    NumericValues, Output, Plot, Result, Text, TextLineMetrics, TextMetrics, TextRun, TextRunKind,
    TextRunSize, TextRunStyle, TextSyntax, TextTarget, Theme,
};

#[cfg(test)]
mod tests;
