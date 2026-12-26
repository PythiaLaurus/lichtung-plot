//! Plot eager Polars fields or borrowed Series/Column variables directly.
//!
//! Family constructors bind immutable native snapshots. `from_data` additionally
//! borrows a DataFrame for subsequent field-based setters; `new` releases direct
//! input borrows at each binding. All native lichtung-plot paths are re-exported
//! unchanged, including [`Plot`], [`Error`] and [`Result`]. An explicit `.into()`
//! moves a configured [`PlotAdapter`] into its exact-family native Plot and ends
//! source-bound chaining. Single-image output needs no explicit conversion.
//!
//! Use `output::Pages::new(&[&adapter])` or `frames.push(&adapter, duration)?` to capture
//! the native configuration without retaining the data source.
//! [`PlotAdapter::into_parts`] instead preserves source-free [`binding::BindingMetadata`]
//! for restoring the paired configuration with or without a fresh lookup source.
//! Live references from [`PlotAdapter::element_ref`] can be passed directly to
//! [`PlotAdapter::pathtext`] (or [`Element::pathtext`] via [`PlotAdapter::add`] /
//! [`PlotAdapter::add_with`]), and independent coordinate tables bind through
//! [`PlotAdapter::pathtext_from_data`], while retaining the exact family and DataFrame lookup.
//!
//! Null, present NaN, logical slot order, chunks and scalar-column lengths remain
//! distinct. There are no implicit joins, query execution or new estimators.
//! The standalone renderer never depends on Polars or this adapter.

mod alpha;
mod bar_labels;
/// External data and source-binding policies.
pub mod binding;
mod boolean;
mod capture;
mod category;
/// Native element declarations and local data-binding constructors.
pub mod elements;
mod error;
mod error_arms;
mod frontend;
mod input;
mod labels;
mod layers;
mod numeric;
mod projection;
mod recipe_input;
#[doc(hidden)]
pub use recipe_input::{recipe_column, PolarsBinding};
mod provenance;
mod significance;
mod snapshot;
mod unit_input;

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
