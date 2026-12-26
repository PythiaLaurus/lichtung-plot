//! Exact-family adapter ownership and data-bearing operations.

use std::marker::PhantomData;

use polars_core::prelude::DataFrame;

use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{CategoryInput, DiscreteKeyInput, SourceRowsInput},
    formatting::Labels,
    kind,
    layout::{FacetPlotSource, FacetScales, FacetSpec},
    plots::PlotKind,
    AdapterError, Plot,
};

mod alpha;
mod confusion;
mod constructors;
mod forwarding;
mod geometry;
pub use geometry::EvaluationGridInput;
mod grid;
pub use grid::{cell_values, CellAnnotations, CellMask};
mod panel;
mod status;
mod table;
pub(crate) use self::table::table_column;
#[cfg(test)]
mod tests;
mod weights;
pub use weights::WeightInput;
mod wide;

#[doc(hidden)]
pub use panel::PanelIdInput;
pub use panel::{MatrixMark, PanelDraw};
pub(crate) use wide::numeric_names;

/// Source-free binding state paired with one exact-family native [`Plot`].
///
/// This opaque value retains the adapter's alignment, display and expansion
/// metadata, not a DataFrame, schema or lookup borrow. Keep it paired with the
/// native configuration returned by [`PlotAdapter::into_parts`]. The family
/// marker prevents cross-family pairing, but cannot detect mismatched versions
/// of the same family; callers must commit each Plot/metadata candidate together.
///
/// ```compile_fail
/// use lichtung_plot_polars::{kind, Line, Plot, binding::BindingMetadata};
/// fn wrong_family(plot: Plot<kind::Line>, metadata: BindingMetadata<kind::Scatter>) {
///     let _ = Line::from_parts(plot, metadata);
/// }
/// ```
#[derive(Clone)]
pub struct BindingMetadata<K: kind::Marker> {
    len: Option<usize>,
    source_ref: Option<crate::data::DataSourceRef>,
    alpha_slots: Option<usize>,
    labels: Labels,
    grid: Option<grid::Grid>,
    expansion: Option<wide::Expansion>,
    matrix_keys: Option<Vec<String>>,
    _kind: PhantomData<K>,
}

impl<K: kind::Marker> BindingMetadata<K> {
    /// Actual generated field and its ordered original named column identities.
    #[doc(hidden)]
    pub fn named_generated_columns(&self) -> Option<(&str, &[String], &[crate::data::RawKey])> {
        self.expansion.as_ref()?.named_columns()
    }
    /// Resolve an actual generated field's key variable for a binding bridge.
    #[doc(hidden)]
    pub fn column_alpha_key(
        &self,
        source: Option<&DataFrame>,
        input: impl crate::binding::ColumnInput,
    ) -> BindingResult<crate::CategoryValues> {
        let expansion = self
            .expansion
            .as_ref()
            .ok_or_else(|| binding("column alpha", "no generated variable dimension"))?;
        expansion.column_key(&Capture::new(source), input)
    }

    /// Apply the existing alpha row/cell alignment to a captured host variable.
    #[doc(hidden)]
    pub fn expand_alpha(
        &self,
        values: crate::scales::AlphaValues,
        rows: bool,
    ) -> BindingResult<crate::scales::AlphaValues> {
        crate::alpha::expand(
            values,
            self.alpha_slots.or(self.len),
            if rows { self.row_copies() } else { 1 },
            rows && self.cell_shape().is_some(),
        )
    }

    /// Actual geometry of a wide record binding.
    #[doc(hidden)]
    pub fn wide_shape(&self) -> Option<(usize, usize)> {
        self.expansion
            .as_ref()
            .map(|wide| (wide.rows, wide.keys.len()))
    }

    /// Actual explicitly rectangular domain, if present.
    #[doc(hidden)]
    pub fn cell_shape(&self) -> Option<(usize, usize)> {
        self.grid
            .as_ref()
            .map(|grid| (grid.rows(), grid.columns()))
            .or_else(|| self.wide_shape())
    }

    /// Actual row-to-cell expansion count for binding bridges.
    #[doc(hidden)]
    pub fn row_copies(&self) -> usize {
        self.expansion.as_ref().map_or_else(
            || self.grid.as_ref().map_or(1, grid::Grid::columns),
            |wide| wide.keys.len(),
        )
    }
}

/// A configured native plot plus an optional borrowed Polars lookup context.
///
/// The family aliases provide `new` and `from_data` on this actual type.
/// Direct variables are snapshotted immediately; only `from_data` retains a
/// DataFrame borrow. Conversion to native [`Plot`] releases that lookup context.
/// Use [`Self::into_parts`] to retain source-free binding metadata as well.
#[derive(Clone)]
pub struct PlotAdapter<'source, K: kind::Marker, M = <K as kind::Marker>::SeriesMode> {
    series_mode: PhantomData<fn() -> M>,
    plot: Plot<K>,
    pub(crate) source: Option<&'source DataFrame>,
    bindings: BindingMetadata<K>,
}

// Local coherence marker: keep the generic exact-family conversion and allow
// direct owned conversion to Plot<kind::Any> for every concrete adapter family.
trait AdapterExactFamily: kind::ExactFamily {}

macro_rules! families {
    ($($family:ident),+ $(,)?) => {$ (
        #[doc = concat!("Polars plotting frontend for the native ", stringify!($family), " family.")]
        pub type $family<'source> = PlotAdapter<'source, kind::$family>;
        impl AdapterExactFamily for kind::$family {}
    )+
        #[cfg(test)]
        const _: fn() = || {
            fn owned<T: Clone + Send + Sync + 'static>() {}
            $(owned::<BindingMetadata<kind::$family>>();)+
        };
    };
}
families!(
    Scatter,
    Histogram,
    Density,
    Ecdf,
    Rugplot,
    Eventplot,
    Dotplot,
    Timeline,
    Ohlc,
    CalendarHeatmap,
    Stackplot,
    Horizon,
    Area,
    Ribbon,
    FillBetween,
    Qq,
    PointInterval,
    Errorbar,
    Line,
    Step,
    Stairs,
    PartialDependence,
    SummaryLine,
    Trajectory,
    LinePath,
    Stem,
    Strip,
    Interaction,
    Coefficient,
    Forest,
    Dumbbell,
    ConfusionMatrix,
    Heatmap,
    Bar,
    HorizontalBar,
    StackedBar,
    StackedHorizontalBar,
    Boxplot,
    Boxenplot,
    Violin,
    Ridgeline,
    Raincloud,
    CovarianceEllipse,
    DataEllipse,
    Regression,
    Marginal,
    MappedMarginal,
    Matrix,
    MappedMatrix,
    Beeswarm,
    Waffle,
    Waterfall,
    Upset,
    Euler,
    StageFunnel,
    Indicator,
    Table,
);
impl AdapterExactFamily for kind::Drawing {}

impl<'source, K: kind::Marker> PlotAdapter<'source, K> {
    pub(crate) fn bound(
        plot: Plot<K>,
        source: Option<&'source DataFrame>,
        len: Option<usize>,
        source_ref: Option<crate::data::DataSourceRef>,
    ) -> Self {
        Self {
            plot,
            source,
            series_mode: PhantomData,
            bindings: BindingMetadata {
                len,
                source_ref,
                alpha_slots: None,
                labels: Labels::default(),
                grid: None,
                expansion: None,
                matrix_keys: None,
                _kind: PhantomData,
            },
        }
    }

    pub(crate) fn with_plot_kind<L: kind::Marker>(
        self,
        map: impl FnOnce(Plot<K>) -> crate::Result<Plot<L>>,
    ) -> std::result::Result<PlotAdapter<'source, L>, AdapterError> {
        let Self {
            plot,
            source,
            bindings,
            ..
        } = self;
        let plot = map(plot).map_err(AdapterError::from)?;
        Ok(PlotAdapter {
            plot,
            source,
            series_mode: PhantomData,
            bindings: BindingMetadata {
                len: bindings.len,
                source_ref: bindings.source_ref,
                alpha_slots: bindings.alpha_slots,
                labels: bindings.labels,
                grid: bindings.grid,
                expansion: bindings.expansion,
                matrix_keys: bindings.matrix_keys,
                _kind: PhantomData,
            },
        })
    }

    fn aligned(&self, role: &'static str, name: &str, actual: usize) -> BindingResult<()> {
        if let Some(expected) = self.bindings.len {
            length(role, name, expected, actual)?;
        }
        Ok(())
    }

    fn row_copies(&self) -> usize {
        self.bindings.row_copies()
    }
    fn alpha_len(&self) -> Option<usize> {
        self.bindings.alpha_slots.or(self.bindings.len)
    }

    fn category_rows(
        &self,
        values: impl CategoryInput,
        role: &'static str,
    ) -> BindingResult<crate::CategoryValues> {
        let capture = self.capture();
        self.captured_category(&capture, values, role, self.row_copies(), true)
    }

    pub(crate) fn capture(&self) -> Capture<'_> {
        Capture::recapture(self.source, self.bindings.source_ref.as_ref())
    }

    fn captured_category(
        &self,
        capture: &Capture<'_>,
        values: impl CategoryInput,
        role: &'static str,
        copies: usize,
        rows: bool,
    ) -> BindingResult<crate::CategoryValues> {
        let values = capture.bind_scoped(
            values,
            copies,
            rows && self.bindings.cell_shape().is_some(),
            |input, source| input.bind_category_repeated(source, role, copies),
        )?;
        self.aligned(role, values.name(), values.len())?;
        Ok(values)
    }

    fn discrete_key_rows(
        &self,
        values: impl DiscreteKeyInput,
        role: &'static str,
    ) -> BindingResult<crate::CategoryValues> {
        let capture = self.capture();
        self.captured_discrete_key(&capture, values, role, self.row_copies(), true)
    }

    fn captured_discrete_key(
        &self,
        capture: &Capture<'_>,
        values: impl DiscreteKeyInput,
        role: &'static str,
        copies: usize,
        rows: bool,
    ) -> BindingResult<crate::CategoryValues> {
        let values = capture.bind_scoped(
            values,
            copies,
            rows && self.bindings.cell_shape().is_some(),
            |input, source| input.bind_discrete_key_repeated(source, role, copies),
        )?;
        self.aligned(role, values.name(), values.len())?;
        Ok(values)
    }

    /// Inspect the native plot family without erasure.
    pub fn kind(&self) -> PlotKind {
        self.plot.kind()
    }

    /// Move the native Plot and its metadata out, releasing source lookup.
    ///
    /// Both returned values are source-free and must remain paired at the same
    /// configuration version. No binding or scientific validation is performed.
    #[must_use]
    pub fn into_parts(self) -> (Plot<K>, BindingMetadata<K>) {
        (self.plot, self.bindings)
    }

    /// Replace the authored label policy, retaining captured variable identities.
    #[must_use]
    pub fn labels(mut self, labels: Labels) -> Self {
        self.plot = self.plot.labels(labels);
        self.bindings.labels = self.plot.get_labels().clone();
        self
    }

    /// Bind exact unique IDs, aligned with the original plot slots.
    pub fn source_rows(
        mut self,
        values: impl SourceRowsInput,
    ) -> std::result::Result<Self, AdapterError>
    where
        K: kind::BindSourceRows,
    {
        self.cell_shape(&values, "source rows")?;
        let capture = self.capture();
        let values = capture.bind(values, 1, |input, source| {
            input.bind_source_rows_repeated(source, "source rows", self.row_copies())
        })?;
        self.aligned("source rows", "source rows", values.len())?;
        self.plot = K::bind_source_rows(self.plot, values)?;
        Ok(self)
    }

    /// Apply one complete native facet specification without reinterpreting its slots.
    #[must_use]
    pub fn facet(mut self, facet: FacetSpec) -> Self
    where
        K: kind::Facet,
    {
        self.plot = self.plot.facet(facet);
        self
    }

    /// Split rows by an explicitly categorical field or variable.
    pub fn facet_row(self, values: impl CategoryInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let values = self.category_rows(values, "facet row")?;
        Ok(self.facet(FacetSpec::row(values)))
    }

    /// Split columns by an explicitly categorical field or variable.
    pub fn facet_column(self, values: impl CategoryInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let values = self.category_rows(values, "facet column")?;
        Ok(self.facet(FacetSpec::column(values)))
    }

    /// Cross two categorical dimensions; this replaces the previous complete facet.
    pub fn facet_grid(
        self,
        row: impl CategoryInput,
        column: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let capture = self.capture();
        let copies = self.row_copies();
        let row = self.captured_category(&capture, row, "facet row", copies, true)?;
        let column = self.captured_category(&capture, column, "facet column", copies, true)?;
        length("facet grid", column.name(), row.len(), column.len())?;
        Ok(self.facet(FacetSpec::grid(row, column)?))
    }

    /// Wrap a categorical dimension into a positive number of columns.
    pub fn facet_wrap(
        self,
        values: impl CategoryInput,
        columns: usize,
    ) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let values = self.category_rows(values, "facet wrap")?;
        Ok(self.facet(FacetSpec::wrap(values, columns)?))
    }

    /// Replace scale sharing on an existing facet; fails if no facet was selected.
    pub fn facet_scales(self, scales: FacetScales) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let facet = self
            .plot
            .get_facet()
            .cloned()
            .ok_or_else(|| binding("facet scales", "select a facet first"))?;
        Ok(self.facet(facet.scales(scales)))
    }
}

impl<K: kind::Marker> PlotAdapter<'static, K> {
    /// Restore a paired native configuration and metadata without source lookup.
    ///
    /// The caller is responsible for pairing the same configuration version.
    /// Restoration performs no binding or scientific validation.
    #[must_use]
    pub fn from_parts(plot: Plot<K>, metadata: BindingMetadata<K>) -> Self {
        Self {
            plot,
            source: None,
            series_mode: PhantomData,
            bindings: metadata,
        }
    }

    /// Restore a pair with a borrowed DataFrame for subsequent field lookups.
    ///
    /// This only installs the lookup context; it does not refresh bound values,
    /// validate the pair or compare source height with existing plot slots.
    /// Subsequent data-bearing setters retain their own alignment checks.
    #[must_use]
    pub fn from_parts_with_data(
        plot: Plot<K>,
        mut metadata: BindingMetadata<K>,
        source: &DataFrame,
    ) -> PlotAdapter<'_, K> {
        metadata.source_ref = Some(crate::data::DataSourceRef::capture());
        PlotAdapter {
            plot,
            source: Some(source),
            series_mode: PhantomData,
            bindings: metadata,
        }
    }
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Bind the native hue role from a field or discrete key variable.
    pub fn hue(mut self, values: impl DiscreteKeyInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::BindHue,
    {
        let values = self.discrete_key_rows(values, "hue")?;
        self.plot = K::bind_hue(self.plot, values)?;
        Ok(self)
    }
    /// Bind the native group role from a field or discrete key variable.
    pub fn group(mut self, values: impl DiscreteKeyInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::BindGroup,
    {
        let values = self.discrete_key_rows(values, "group")?;
        self.plot = K::bind_group(self.plot, values)?;
        Ok(self)
    }
}

impl<K: kind::Series<SeriesMode = ()>> PlotAdapter<'_, K, ()> {
    /// Bind the series role from a column or categorical vector.
    pub fn series(mut self, values: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let values = self.category_rows(values, "series")?;
        self.plot = self.plot.series(values);
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::StageFunnel, kind::StageFunnel> {
    /// Bind the stage-funnel series role from a column or discrete key vector.
    pub fn series(
        mut self,
        values: impl DiscreteKeyInput,
    ) -> std::result::Result<Self, AdapterError> {
        let values = self.discrete_key_rows(values, "series")?;
        self.plot = self.plot.series(values);
        Ok(self)
    }
}

impl<K: kind::ExactFamily> PlotAdapter<'_, K> {
    /// Consume the adapter and return the native erased plot, ending source lookup.
    pub fn erase(self) -> Plot<kind::Any> {
        self.plot.erase()
    }
}

impl<K: kind::Marker> crate::output::PageSource for PlotAdapter<'_, K> {
    fn snapshot_page(&self) -> crate::Result<crate::output::PageSnapshot> {
        self.plot.snapshot_page()
    }
}

impl<K: kind::Marker> FacetPlotSource for PlotAdapter<'_, K> {
    fn snapshot_plot(&self) -> crate::Result<Plot> {
        self.plot.snapshot_plot()
    }

    fn into_facet_plot(self) -> crate::Result<Plot> {
        self.plot.into_facet_plot()
    }
}

impl<K: kind::Marker> From<PlotAdapter<'_, K>> for Plot<K> {
    fn from(adapter: PlotAdapter<'_, K>) -> Self {
        adapter.plot
    }
}

impl<K: AdapterExactFamily> From<PlotAdapter<'_, K>> for Plot<kind::Any> {
    fn from(adapter: PlotAdapter<'_, K>) -> Self {
        adapter.plot.erase()
    }
}

impl<K: kind::ExactFamily> From<&PlotAdapter<'_, K>> for Plot<kind::Any> {
    fn from(adapter: &PlotAdapter<'_, K>) -> Self {
        (&adapter.plot).into()
    }
}

impl<K: kind::ExactFamily> From<PlotAdapter<'_, K>> for crate::layout::PanelContent {
    fn from(adapter: PlotAdapter<'_, K>) -> Self {
        adapter.plot.into()
    }
}

impl<K: kind::ExactFamily> From<&PlotAdapter<'_, K>> for crate::layout::PanelContent {
    fn from(adapter: &PlotAdapter<'_, K>) -> Self {
        (&adapter.plot).into()
    }
}

impl<K: kind::Marker> From<PlotAdapter<'_, K>> for crate::composition::CompositionSource {
    fn from(adapter: PlotAdapter<'_, K>) -> Self {
        adapter.plot.into()
    }
}
impl<K: kind::Marker> From<&PlotAdapter<'_, K>> for crate::composition::CompositionSource {
    fn from(adapter: &PlotAdapter<'_, K>) -> Self {
        (&adapter.plot).into()
    }
}

#[test]
fn pages_capture_without_retaining_dataframe_borrows() -> crate::Result<()> {
    let pages = {
        let source = polars_core::df!("x" => [0., 1.], "y" => [1., 0.]).unwrap();
        let plot = crate::Scatter::from_data(&source, "x", "y")
            .unwrap()
            .size(640, 400);
        crate::output::Pages::from_figures([plot])?
    };
    let rendered = pages.render()?;
    assert_eq!((rendered[0].width(), rendered[0].height()), (640., 400.));
    Ok(())
}
