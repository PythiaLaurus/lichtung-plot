//! Exact-family ownership and source-aware data binding.
use std::marker::PhantomData;
use std::rc::Rc;

use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{ArraySource, CategoryInput, DiscreteKeyInput, SourceRowsInput},
    formatting::Labels,
    kind,
    layout::{FacetPlotSource, FacetScales, FacetSpec},
    plots::PlotKind,
    AdapterError, CategoryValues, Plot,
};

mod alpha;
mod confusion;
mod constructors;
mod forwarding;
mod geometry;
pub use geometry::EvaluationGridInput;
mod grid;
pub use grid::{cell_values, CellAnnotations, CellMask};
#[cfg(test)]
mod metadata_tests;
mod panel;
#[cfg(test)]
mod projection_tests;
mod status;
mod table;
pub(crate) use self::table::column_from_view;
mod weights;
pub use weights::WeightInput;
mod wide;

#[doc(hidden)]
pub use panel::PanelIdInput;
pub use panel::{MatrixMark, PanelDraw};

pub(crate) type Context<'source> = Option<Rc<dyn ArraySource + 'source>>;
pub(crate) fn context<'source>(
    source: impl ArraySource + 'source,
) -> BindingResult<Context<'source>> {
    source.validate()?;
    Ok(Some(Rc::new(source)))
}

/// Source-free binding state paired with one native exact-family [`Plot`].
///
/// [`PlotAdapter::into_parts`] moves this state out without retaining the array
/// lookup context. It preserves alignment, generated origins and the adapter's
/// current native label/facet policies for later restoration.
///
/// Keep this metadata paired with the Plot configuration that produced it.
/// The family marker prevents cross-family pairing, not mismatched versions of
/// the same family. Metadata contains neither a Plot nor a lookup source.
#[derive(Clone)]
pub struct BindingMetadata<K: kind::Marker> {
    len: Option<usize>,
    source_ref: Option<crate::data::DataSourceRef>,
    alpha_slots: Option<usize>,
    labels: Labels,
    grid: Option<grid::Grid>,
    expansion: Option<wide::Expansion>,
    matrix_keys: Option<Vec<String>>,
    marker: PhantomData<K>,
}

impl<K: kind::Marker> BindingMetadata<K> {
    /// Restore source-free editing metadata from an actual native collection.
    #[doc(hidden)]
    pub fn restore_collection(plot: &Plot<K>) -> BindingResult<Option<Self>> {
        use crate::data::CapturedCollection;
        let Some(collection) = plot.captured_collection() else {
            return Ok(None);
        };
        let (len, grid, expansion, matrix_keys) = match collection {
            CapturedCollection::Wide(source) => {
                let expansion = wide::Expansion::restore(source)?;
                (
                    expansion.rows.checked_mul(expansion.keys.len()),
                    None,
                    Some(expansion),
                    None,
                )
            }
            CapturedCollection::Grid { source, x, y } => (
                Some(x.len()),
                Some(grid::Grid::restore(source, x, y)),
                None,
                None,
            ),
            CapturedCollection::Matrix(variables) => {
                let keys = variables
                    .variables()
                    .iter()
                    .map(|column| column.values.raw_name().to_owned())
                    .collect();
                (
                    variables.get_at(0).map(|column| column.values.len()),
                    None,
                    None,
                    Some(keys),
                )
            }
        };
        Ok(Some(Self {
            len,
            source_ref: None,
            alpha_slots: None,
            labels: plot.get_labels().clone(),
            grid,
            expansion,
            matrix_keys,
            marker: PhantomData,
        }))
    }

    /// Resolve an actual generated field's key variable for a binding bridge.
    #[doc(hidden)]
    pub fn column_alpha_key(
        &self,
        source: Option<&dyn ArraySource>,
        input: impl SourceRowsInput,
    ) -> BindingResult<crate::CategoryValues> {
        let expansion = self
            .expansion
            .as_ref()
            .ok_or_else(|| binding("column alpha", "no generated variable dimension"))?;
        expansion.column_key(&Capture::new(source), source, input)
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

    /// The actual generated field and its retained, ordered column identities.
    /// Binding bridges can resolve external keys without consulting a new source.
    #[doc(hidden)]
    pub fn named_generated_columns(&self) -> Option<(&str, &[String], &[crate::data::RawKey])> {
        self.expansion.as_ref()?.named_columns()
    }
}

/// A native exact-family plot and an optional safely borrowed array lookup context.
/// Direct views are snapshotted and released at each binding; `.into()` releases
/// the retained source and moves the owned native plot without rendering.
/// [`Self::into_parts`] also preserves the source-free binding metadata.
#[derive(Clone)]
pub struct PlotAdapter<'source, K: kind::Marker, M = <K as kind::Marker>::SeriesMode> {
    series_mode: PhantomData<fn() -> M>,
    plot: Plot<K>,
    pub(crate) source: Context<'source>,
    bindings: BindingMetadata<K>,
}

// Local coherence marker: keep the generic exact-family conversion and allow
// direct owned conversion to Plot<kind::Any> for every concrete adapter family.
trait AdapterExactFamily: kind::ExactFamily {}

macro_rules! families {
    ($($family:ident),+) => {$ (
        #[doc = concat!("ndarray frontend for native ", stringify!($family), ".")]
        pub type $family<'source> = PlotAdapter<'source, kind::$family>;
        impl AdapterExactFamily for kind::$family {}
    )+};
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
    Table
);
impl AdapterExactFamily for kind::Drawing {}

impl<'source, K: kind::Marker> PlotAdapter<'source, K> {
    pub(crate) fn bound(
        plot: Plot<K>,
        source: Context<'source>,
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
                marker: PhantomData,
            },
        }
    }
    /// End source lookup and move out the native Plot with its binding metadata.
    ///
    /// This does not render, prepare scientific data or retain the source borrow.
    /// Keep both returned values from the same configuration together.
    ///
    /// ```
    /// use lichtung_plot_ndarray::{Scatter, plots::PlotKind};
    /// use ndarray::array;
    ///
    /// let (plot, metadata) = {
    ///     let source = array![[0., 1.], [1., 0.]];
    ///     let adapted = Scatter::from_data(source.view(), 0, 1)?;
    ///     adapted.into_parts()
    /// };
    /// let restored = Scatter::from_parts(plot, metadata);
    /// assert_eq!(restored.kind(), PlotKind::Scatter);
    /// # Ok::<(), lichtung_plot_ndarray::AdapterError>(())
    /// ```
    pub fn into_parts(self) -> (Plot<K>, BindingMetadata<K>) {
        (self.plot, self.bindings)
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
                marker: PhantomData,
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
    ) -> BindingResult<CategoryValues> {
        let capture = self.capture();
        self.captured_category(&capture, values, role, self.row_copies(), true)
    }

    pub(crate) fn capture(&self) -> Capture<'_> {
        Capture::recapture(self.source.as_deref(), self.bindings.source_ref.as_ref())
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
    ) -> BindingResult<CategoryValues> {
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
    /// Inspect the native exact family without erasing it.
    pub fn kind(&self) -> PlotKind {
        self.plot.kind()
    }
    /// Replace the authored label policy, retaining captured variable identities.
    #[must_use]
    pub fn labels(mut self, labels: Labels) -> Self {
        self.plot = self.plot.labels(labels);
        self.bindings.labels = self.plot.get_labels().clone();
        self
    }
    /// Bind unique exact IDs, never repeating row IDs across expanded cells.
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
    /// Apply a complete native facet without reinterpreting its slots.
    #[must_use]
    pub fn facet(mut self, facet: FacetSpec) -> Self
    where
        K: kind::Facet,
    {
        self.plot = self.plot.facet(facet);
        self
    }
    /// Split panel rows by a row-scoped categorical variable.
    pub fn facet_row(self, values: impl CategoryInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let values = self.category_rows(values, "facet row")?;
        Ok(self.facet(FacetSpec::row(values)))
    }
    /// Split panel columns by a row-scoped categorical variable.
    pub fn facet_column(self, values: impl CategoryInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::Facet,
    {
        let values = self.category_rows(values, "facet column")?;
        Ok(self.facet(FacetSpec::column(values)))
    }
    /// Cross two row-scoped categorical variables, replacing the complete facet.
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
        Ok(self.facet(FacetSpec::grid(row, column)?))
    }
    /// Wrap a row-scoped categorical variable into a positive number of columns.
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
    /// Change scale sharing on an existing facet; each new facet resets this policy.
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
    /// Restore a native Plot and its metadata without a lookup source.
    ///
    /// No scientific validation or version check runs here. The caller must
    /// supply the matching Plot/metadata configuration; the family marker alone
    /// does not establish that they came from the same version.
    /// Direct variable bindings remain available; selectors need an explicit
    /// source through [`Self::from_parts_with_data`].
    ///
    /// Metadata from another family cannot be paired with this Plot:
    ///
    /// ```compile_fail
    /// use lichtung_plot_ndarray::{kind, Plot, Scatter, binding::BindingMetadata};
    ///
    /// fn wrong_family(plot: Plot<kind::Scatter>, metadata: BindingMetadata<kind::Line>) {
    ///     let _ = Scatter::from_parts(plot, metadata);
    /// }
    /// ```
    #[must_use]
    pub fn from_parts(plot: Plot<K>, metadata: BindingMetadata<K>) -> Self {
        Self {
            plot,
            source: None,
            series_mode: PhantomData,
            bindings: metadata,
        }
    }

    /// Restore a matching Plot/metadata pair with a new array lookup context.
    ///
    /// Validates the source's structural validity shape exactly as `from_data`
    /// does, without rebinding existing values, rendering or scientific preflight.
    /// The source height need not equal the old Plot's slots; subsequent bindings
    /// retain their existing domain-specific alignment checks.
    ///
    /// The caller must keep the Plot and metadata from the same configuration.
    pub fn from_parts_with_data<'source>(
        plot: Plot<K>,
        mut metadata: BindingMetadata<K>,
        source: impl ArraySource + 'source,
    ) -> std::result::Result<PlotAdapter<'source, K>, AdapterError> {
        metadata.source_ref = Some(crate::data::DataSourceRef::capture());
        Ok(PlotAdapter {
            plot,
            source: context(source)?,
            series_mode: PhantomData,
            bindings: metadata,
        })
    }
}
impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Bind row-scoped native hue from a column or discrete key vector.
    pub fn hue(mut self, values: impl DiscreteKeyInput) -> std::result::Result<Self, AdapterError>
    where
        K: kind::BindHue,
    {
        let values = self.discrete_key_rows(values, "hue")?;
        self.plot = K::bind_hue(self.plot, values)?;
        Ok(self)
    }
    /// Bind row-scoped native group from a column or discrete key vector.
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
    /// End source lookup and return the native erased plot.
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
fn pages_capture_without_retaining_array_views() -> crate::Result<()> {
    let pages = {
        let source = ndarray::array![[0., 1.], [1., 0.]];
        let plot = crate::Scatter::from_data(source.view(), 0, 1)
            .unwrap()
            .size(640, 400);
        crate::output::Pages::new(&[&plot])?
    };
    let rendered = pages.render()?;
    assert_eq!((rendered[0].width(), rendered[0].height()), (640., 400.));
    Ok(())
}
