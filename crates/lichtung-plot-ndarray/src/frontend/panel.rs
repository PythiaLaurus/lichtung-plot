//! Adapter-local draw declarations and explicit mapped facet binding.

use ndarray::ArrayView1;

use super::{context, PlotAdapter};
use crate::{
    binding::{
        ArrayElement, ArraySource, BooleanInput, CategoryInput, NumericInput, SourceRowsInput,
    },
    capture::Capture,
    data::{
        CapturedValue, DataSelector, FacetGridDraw, IntegerValues, IntoPanelDraw, PanelData,
        PanelDraw as CorePanelDraw, PanelInputs, SourceRows,
    },
    error::{binding, unsupported, BindingResult},
    kind,
    layout::{FacetDimension, FacetPlotSource, FacetSpec, FacetVars, MarginalRegion, PanelPath},
    plots::MatrixMark as CoreMatrixMark,
    AdapterError, BooleanValues, CategoryValues, Faceted, NumericValues, Plot,
};

enum Prepared<T> {
    SourceIndex(usize),
    Native(T),
    Value(T),
}

enum Entry {
    Numeric {
        key: DataSelector,
        value: BindingResult<Prepared<NumericValues>>,
    },
    Category {
        key: DataSelector,
        value: BindingResult<Prepared<CategoryValues>>,
    },
    Boolean {
        alias: String,
        value: BindingResult<Prepared<BooleanValues>>,
    },
    Id {
        alias: String,
        value: BindingResult<Prepared<IntegerValues>>,
    },
    SourceRows {
        value: BindingResult<Prepared<SourceRows>>,
    },
}

/// A panel drawing declaration with explicitly bound ndarray inputs.
///
/// A logical column index selects a source column; a one-dimensional view or
/// validity pair is a direct variable. Category, Boolean, exact integer and
/// source-row declarations use their corresponding methods. Resolution and
/// validation happen at [`Faceted::map_grid`] or [`PlotAdapter::map_facets`]
/// before any factory runs.
pub struct PanelDraw {
    draw: CorePanelDraw,
    entries: Vec<Entry>,
}

impl PanelDraw {
    /// Capture a function receiving the immutable per-panel projection.
    pub fn function<S: FacetPlotSource>(
        f: impl Fn(&PanelData) -> lichtung_plot::Result<S> + Send + Sync + 'static,
    ) -> Self {
        Self {
            draw: CorePanelDraw::function(f),
            entries: Vec::new(),
        }
    }

    /// Bind an inner Full Plot using the same explicit selectors as function draws.
    /// The inner bindings never fall back to local files.
    #[must_use]
    pub fn recipe(recipe: &crate::recipe::Recipe) -> Self {
        Self {
            draw: CorePanelDraw::recipe(recipe),
            entries: Vec::new(),
        }
    }

    /// Substitute a projected role for a binding in the inner Plot.
    pub fn bind(
        mut self,
        name: impl Into<String>,
        role: crate::data::PanelRole,
    ) -> BindingResult<Self> {
        self.draw = self.draw.bind(name, role)?;
        Ok(self)
    }

    /// Declare a numeric alias or positional role from a source column or view.
    #[must_use]
    pub fn numeric(mut self, key: impl Into<DataSelector>, input: impl NumericInput) -> Self {
        let key = key.into();
        let source = input.selected_index();
        let native = input.native_slots();
        let value = if let Some(index) = source {
            Ok(Prepared::SourceIndex(index))
        } else {
            let bound = Capture::new(None).bind(input, 1, |input, source| {
                input.bind_numeric(source, "panel numeric")
            });
            match bound {
                Err(error) => Err(error),
                Ok(values) if native => Ok(Prepared::Native(values)),
                Ok(values) => match selector_name(&key) {
                    Some(name) => rename_numeric(values, name).map(Prepared::Value),
                    None => Ok(Prepared::Value(values)),
                },
            }
        };
        self.entries.push(Entry::Numeric { key, value });
        self
    }

    /// Declare a categorical alias or grouping role from a source column or view.
    #[must_use]
    pub fn category(mut self, key: impl Into<DataSelector>, input: impl CategoryInput) -> Self {
        let key = key.into();
        let source = input.selected_index();
        let native = input.native_slots();
        let value = if let Some(index) = source {
            Ok(Prepared::SourceIndex(index))
        } else {
            let bound = Capture::new(None).bind(input, 1, |input, source| {
                input.bind_category(source, "panel category")
            });
            match bound {
                Err(error) => Err(error),
                Ok(values) if native => Ok(Prepared::Native(values)),
                Ok(values) => Ok(Prepared::Value(match selector_name(&key) {
                    Some(name) => values.with_field_name(name),
                    None => values,
                })),
            }
        };
        self.entries.push(Entry::Category { key, value });
        self
    }

    /// Declare a nullable Boolean alias from a source column or view.
    #[must_use]
    pub fn boolean(mut self, alias: impl Into<String>, input: impl BooleanInput) -> Self {
        let alias = alias.into();
        let source = input.selected_index();
        let native = input.native_slots();
        let unsupported_shape = input.cell_shape().is_some() || input.selected_columns().is_some();
        let value = if let Some(index) = source {
            Ok(Prepared::SourceIndex(index))
        } else if unsupported_shape {
            Err(binding(
                "panel boolean",
                "expected one source column or direct variable, not a cell grid",
            ))
        } else {
            let bound = Capture::new(None).bind(input, 1, |input, source| {
                input.bind_boolean(source, "panel boolean")
            });
            match bound {
                Err(error) => Err(error),
                Ok(values) if native => Ok(Prepared::Native(values)),
                Ok(values) => rename_boolean(values, &alias).map(Prepared::Value),
            }
        };
        self.entries.push(Entry::Boolean { alias, value });
        self
    }

    /// Declare exact integer data without passing it through floating point.
    #[must_use]
    pub fn id(mut self, alias: impl Into<String>, input: impl PanelIdInput) -> Self {
        let alias = alias.into();
        let native = input.native_slots();
        let value = match input.source_index() {
            Some(index) => Ok(Prepared::SourceIndex(index)),
            None => input.direct_id(&alias).map(|value| {
                if native {
                    Prepared::Native(value)
                } else {
                    Prepared::Value(value)
                }
            }),
        };
        self.entries.push(Entry::Id { alias, value });
        self
    }

    /// Declare unique observation identities on the parent projection.
    #[must_use]
    pub fn source_rows(mut self, input: impl SourceRowsInput) -> Self {
        let source = input.selected_index();
        let unsupported_shape = input.cell_shape().is_some() || input.selected_columns().is_some();
        let value = if let Some(index) = source {
            Ok(Prepared::SourceIndex(index))
        } else if unsupported_shape {
            Err(binding(
                "panel source rows",
                "expected one source column or direct variable, not a cell grid",
            ))
        } else {
            Capture::new(None)
                .bind(input, 1, |input, source| {
                    input.bind_source_rows(source, "panel source rows")
                })
                .map(Prepared::Value)
        };
        self.entries.push(Entry::SourceRows { value });
        self
    }
}

impl<T: IntoPanelDraw> From<T> for PanelDraw {
    fn from(draw: T) -> Self {
        Self {
            draw: draw.into_panel_draw(),
            entries: Vec::new(),
        }
    }
}

/// Adapter-side Matrix regional mark or draw declaration.
///
/// `Blank` and `Pair` retain the native [`crate::plots::MatrixMark`] semantics. A
/// `Draw` keeps adapter selectors and attached fields until the receiving
/// Matrix binds them to its parent observation rows.
pub enum MatrixMark {
    Blank,
    Pair,
    Draw(PanelDraw),
}

impl From<PanelDraw> for MatrixMark {
    fn from(draw: PanelDraw) -> Self {
        Self::Draw(draw)
    }
}

impl From<CoreMatrixMark> for MatrixMark {
    fn from(mark: CoreMatrixMark) -> Self {
        match mark {
            CoreMatrixMark::Blank => Self::Blank,
            CoreMatrixMark::Pair => Self::Pair,
            CoreMatrixMark::Draw(draw) => Self::Draw(PanelDraw::from(draw)),
        }
    }
}

impl From<CorePanelDraw> for MatrixMark {
    fn from(draw: CorePanelDraw) -> Self {
        Self::Draw(PanelDraw::from(draw))
    }
}

impl<K: kind::Marker> From<Plot<K>> for MatrixMark {
    fn from(plot: Plot<K>) -> Self {
        Self::Draw(PanelDraw::from(plot))
    }
}

impl<K: kind::Marker> From<&Plot<K>> for MatrixMark {
    fn from(plot: &Plot<K>) -> Self {
        Self::Draw(PanelDraw::from(plot))
    }
}

impl<K: kind::Marker> From<PlotAdapter<'_, K>> for MatrixMark {
    fn from(adapter: PlotAdapter<'_, K>) -> Self {
        let plot: Plot<K> = adapter.into();
        Self::Draw(PanelDraw::from(plot))
    }
}

impl<K: kind::Marker> From<&PlotAdapter<'_, K>> for MatrixMark {
    fn from(adapter: &PlotAdapter<'_, K>) -> Self {
        Self::Draw(PanelDraw::from(adapter.plot.clone()))
    }
}

impl<F, S> From<F> for MatrixMark
where
    F: Fn(&PanelData) -> lichtung_plot::Result<S> + Send + Sync + 'static,
    S: FacetPlotSource,
{
    fn from(function: F) -> Self {
        Self::Draw(PanelDraw::function(function))
    }
}

fn selector_name(key: &DataSelector) -> Option<&str> {
    match key {
        DataSelector::Named(name) => Some(name.as_str()),
        DataSelector::Role(role) => Some(role.as_str()),
        DataSelector::Reference(_) => None,
    }
}

fn rename_numeric(value: NumericValues, name: &str) -> BindingResult<NumericValues> {
    let source = value.get_source().clone();
    let renamed = NumericValues::nullable(name, value.iter());
    renamed.with_source(source).map_err(AdapterError::from)
}

fn rename_boolean(value: BooleanValues, name: &str) -> BindingResult<BooleanValues> {
    let source = value.get_source().clone();
    let renamed = BooleanValues::nullable(name, value.iter());
    renamed.with_source(source).map_err(AdapterError::from)
}

mod id_sealed {
    pub trait Sealed {}
}

/// Sealed exact-integer input for [`PanelDraw::id`].
#[doc(hidden)]
pub trait PanelIdInput: id_sealed::Sealed {
    #[doc(hidden)]
    fn source_index(&self) -> Option<usize> {
        None
    }

    #[doc(hidden)]
    fn native_slots(&self) -> bool {
        false
    }

    #[doc(hidden)]
    fn direct_id(self, alias: &str) -> std::result::Result<IntegerValues, AdapterError>;
}

impl id_sealed::Sealed for usize {}
impl PanelIdInput for usize {
    fn source_index(&self) -> Option<usize> {
        Some(*self)
    }

    fn direct_id(self, _: &str) -> std::result::Result<IntegerValues, AdapterError> {
        Err(binding(
            "panel id",
            "logical column index requires an array source",
        ))
    }
}

impl<T> id_sealed::Sealed for ArrayView1<'_, T> {}
impl<T: ArrayElement> PanelIdInput for ArrayView1<'_, T> {
    fn direct_id(self, alias: &str) -> std::result::Result<IntegerValues, AdapterError> {
        let alias = alias.to_owned();
        Capture::new(None).bind(self, 1, move |input, _| {
            if !T::ID {
                return Err(unsupported::<T>("panel id"));
            }
            let values =
                crate::snapshot::values(input, None, ArrayElement::exact_integer, "panel id")?;
            IntegerValues::nullable(alias, values).map_err(AdapterError::from)
        })
    }
}

impl<T> id_sealed::Sealed for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {}
impl<T: ArrayElement> PanelIdInput for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn direct_id(self, alias: &str) -> std::result::Result<IntegerValues, AdapterError> {
        let alias = alias.to_owned();
        Capture::new(None).bind(self, 1, move |input, _| {
            if !T::ID {
                return Err(unsupported::<T>("panel id"));
            }
            let values = crate::snapshot::values(
                input.0,
                Some(input.1),
                ArrayElement::exact_integer,
                "panel id",
            )?;
            IntegerValues::nullable(alias, values).map_err(AdapterError::from)
        })
    }
}

impl id_sealed::Sealed for IntegerValues {}
impl PanelIdInput for IntegerValues {
    fn native_slots(&self) -> bool {
        true
    }

    fn direct_id(self, _: &str) -> std::result::Result<IntegerValues, AdapterError> {
        Ok(self)
    }
}

trait PanelFacetSide: Sized {
    type Bound: FacetDimension;

    fn bind_facet(self, capture: &Capture<'_>, role: &'static str) -> BindingResult<Self::Bound>;
}

impl<T: CategoryInput> PanelFacetSide for T {
    type Bound = CategoryValues;

    fn bind_facet(self, capture: &Capture<'_>, role: &'static str) -> BindingResult<Self::Bound> {
        capture.bind(self, 1, |input, source| input.bind_category(source, role))
    }
}

impl<T: CategoryInput + Clone> PanelFacetSide for FacetVars<T> {
    type Bound = FacetVars;

    fn bind_facet(self, capture: &Capture<'_>, role: &'static str) -> BindingResult<Self::Bound> {
        let mut fields = Vec::new();
        for (index, input) in self.fields().iter().cloned().enumerate() {
            let unnamed = input.selected_index().is_none() && !input.native_slots();
            let mut values = input.bind_facet(capture, role)?;
            if unnamed {
                values = values.with_field_name(&format!("{role} {}", index + 1));
            }
            fields.push(values);
        }
        FacetVars::nested(fields).map_err(AdapterError::from)
    }
}

#[derive(Clone, Copy)]
struct EntryScope {
    parent_len: usize,
    copies: usize,
    rows: bool,
    // Only a standalone grid declares its own roles and observation IDs.
    attached_to: Option<&'static str>,
}

impl EntryScope {
    fn check_key(self, role: &'static str, key: &DataSelector) -> BindingResult<()> {
        if let Some(context) = self.attached_to {
            if !matches!(key, DataSelector::Named(_)) {
                return Err(binding(role, format!("{context} requires a named draw field, got {key:?}; base role selectors are only available to map_grid")));
            }
        }
        Ok(())
    }
}

macro_rules! bind_scoped_entry {
    ($capture:expr, $input:expr, $scope:expr, $role:literal, $plain:ident, $repeated:ident) => {
        if $scope.copies == 1 && !$scope.rows {
            $capture.bind($input, 1, |input, source| input.$plain(source, $role))?
        } else {
            $capture.bind_scoped($input, $scope.copies, $scope.rows, |input, source| {
                input.$repeated(source, $role, $scope.copies)
            })?
        }
    };
}

fn scope_captured<T: CapturedValue>(value: T, scope: EntryScope) -> BindingResult<T> {
    if scope.rows || scope.copies != 1 {
        CapturedValue::repeat_rows(value, scope.copies).map_err(AdapterError::from)
    } else {
        Ok(value)
    }
}

fn bind_source_rows_entry(
    capture: &Capture<'_>,
    value: BindingResult<Prepared<SourceRows>>,
) -> BindingResult<SourceRows> {
    match value? {
        Prepared::SourceIndex(index) => capture.bind(index, 1, |input, source| {
            input.bind_source_rows(source, "panel source rows")
        }),
        Prepared::Native(value) | Prepared::Value(value) => Ok(value),
    }
}

fn bind_entries(
    capture: &Capture<'_>,
    entries: Vec<Entry>,
    scope: EntryScope,
) -> BindingResult<PanelInputs> {
    let mut inputs = PanelInputs::observations(scope.parent_len);
    let mut rows_bound = false;
    for entry in entries {
        match entry {
            Entry::Numeric { key, value } => {
                scope.check_key("panel numeric", &key)?;
                let values = match value? {
                    Prepared::SourceIndex(index) => bind_scoped_entry!(
                        capture,
                        index,
                        scope,
                        "panel numeric",
                        bind_numeric,
                        bind_numeric_repeated
                    ),
                    Prepared::Native(value) => value,
                    Prepared::Value(value) => scope_captured(value, scope)?,
                };
                inputs = inputs.numeric(key, values).map_err(AdapterError::from)?;
            }
            Entry::Category { key, value } => {
                scope.check_key("panel category", &key)?;
                let values = match value? {
                    Prepared::SourceIndex(index) => bind_scoped_entry!(
                        capture,
                        index,
                        scope,
                        "panel category",
                        bind_category,
                        bind_category_repeated
                    ),
                    Prepared::Native(value) => value,
                    Prepared::Value(value) => scope_captured(value, scope)?,
                };
                inputs = inputs.category(key, values).map_err(AdapterError::from)?;
            }
            Entry::Boolean { alias, value } => {
                let values = match value? {
                    Prepared::SourceIndex(index) => bind_scoped_entry!(
                        capture,
                        index,
                        scope,
                        "panel boolean",
                        bind_boolean,
                        bind_boolean_repeated
                    ),
                    Prepared::Native(value) => value,
                    Prepared::Value(value) => scope_captured(value, scope)?,
                };
                inputs = inputs.boolean(alias, values).map_err(AdapterError::from)?;
            }
            Entry::Id { alias, value } => {
                let values = match value? {
                    Prepared::SourceIndex(index) => {
                        let values = capture.bind(index, 1, |input, source| {
                            let source = crate::source::lookup(source, input, "panel id")?;
                            let name = crate::source::identity(Some(source), input, "panel id")?;
                            let values = source.integer_column(input, "panel id")?;
                            IntegerValues::nullable(name, values).map_err(AdapterError::from)
                        })?;
                        scope_captured(values, scope)?
                    }
                    Prepared::Native(value) => value,
                    Prepared::Value(value) => scope_captured(value, scope)?,
                };
                inputs = inputs.id(alias, values).map_err(AdapterError::from)?;
            }
            Entry::SourceRows { value } => {
                if let Some(context) = scope.attached_to {
                    return Err(binding("panel source rows", format!("source_rows is only available to map_grid; {context} retains the existing plot's parent source rows")));
                }
                if rows_bound {
                    return Err(binding(
                        "panel source rows",
                        "source_rows cannot be declared more than once",
                    ));
                }
                rows_bound = true;
                let values = bind_source_rows_entry(capture, value)?;
                inputs = inputs.source_rows(values).map_err(AdapterError::from)?;
            }
        }
    }
    Ok(inputs)
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Reuse this plot's row facets to draw each panel from its original
    /// observations, retaining their roles, source slots and identities.
    ///
    /// The draw is a direct function, a core declaration, or this adapter's
    /// [`PanelDraw`]. Attached adapter fields are bound in one capture batch;
    /// on an expanded wide table they follow ordinary row-scoped repetition.
    /// `source_rows` and explicit base-role selectors remain available only to
    /// [`Faceted::map_grid`].
    pub fn map_facets(
        &self,
        draw: impl Into<PanelDraw>,
    ) -> std::result::Result<Faceted, AdapterError> {
        let PanelDraw { draw, entries } = draw.into();
        let capture = self.capture();
        let parent_len = self
            .bindings
            .len
            .ok_or_else(|| binding("map_facets", "this plot has no aligned observation domain"))?;
        let scope = EntryScope {
            parent_len,
            copies: self.row_copies(),
            rows: self.bindings.cell_shape().is_some(),
            attached_to: Some("map_facets"),
        };
        let inputs = bind_entries(&capture, entries, scope)?;
        let draw = inputs.attach_to(draw).map_err(AdapterError::from)?;
        self.plot.map_facets(draw).map_err(AdapterError::from)
    }
}

impl<'source, K: kind::MarginalFamily> PlotAdapter<'source, K> {
    /// Replace the top marginal density with a bound scientific drawing.
    ///
    /// Accepts this adapter's [`PanelDraw`], a bare function, a core panel
    /// declaration, or an existing native [`Plot`] by value or reference.
    pub fn top(
        self,
        draw: impl Into<PanelDraw>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMarginal>, AdapterError> {
        let draw = self.bind_regional_draw(draw.into())?;
        self.with_plot_kind(|plot| plot.top(draw))
    }

    /// Replace the right marginal density with a bound scientific drawing.
    pub fn right(
        self,
        draw: impl Into<PanelDraw>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMarginal>, AdapterError> {
        let draw = self.bind_regional_draw(draw.into())?;
        self.with_plot_kind(|plot| plot.right(draw))
    }

    /// Replace the central marks using the paired x and y observations.
    pub fn joint(
        self,
        draw: impl Into<PanelDraw>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMarginal>, AdapterError> {
        let draw = self.bind_regional_draw(draw.into())?;
        self.with_plot_kind(|plot| plot.joint(draw))
    }
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    pub(super) fn bind_regional_draw(&self, draw: PanelDraw) -> BindingResult<CorePanelDraw> {
        let PanelDraw { draw, entries } = draw;
        if entries.is_empty() {
            return Ok(draw);
        }
        let parent_len = self.bindings.len.ok_or_else(|| {
            binding(
                "regional draw",
                "this plot has no aligned observation domain",
            )
        })?;
        let capture = self.capture();
        let inputs = bind_entries(
            &capture,
            entries,
            EntryScope {
                parent_len,
                copies: 1,
                rows: false,
                attached_to: Some("regional draw"),
            },
        )?;
        inputs.attach_to(draw).map_err(AdapterError::from)
    }
}

impl PlotAdapter<'_, kind::MappedMarginal> {
    /// Snapshot an independently owned scientific child without rerunning its draw.
    pub fn get_panel(&self, panel: &PanelPath) -> crate::Result<Plot> {
        self.plot.get_panel(panel)
    }

    /// Effective drawing for an explicitly mounted region.
    #[must_use]
    pub fn panel_draw(&self, region: MarginalRegion) -> Option<&crate::data::PanelDraw> {
        self.plot.panel_draw(region)
    }
}

impl<S, R, C> FacetGridDraw<S, R, C> for PanelDraw
where
    S: ArraySource,
    R: PanelFacetSide,
    C: PanelFacetSide,
{
    type Error = AdapterError;

    fn map_grid(self, source: S, row: R, column: C) -> std::result::Result<Faceted, Self::Error> {
        let parent_len = source.shape().0;
        let source = context(source)?;
        let capture = Capture::new(source.as_deref());
        let row = row.bind_facet(&capture, "facet row")?;
        let column = column.bind_facet(&capture, "facet column")?;
        for (role, fields) in [
            ("facet row", row.fields()),
            ("facet column", column.fields()),
        ] {
            for field in fields {
                if field.len() != parent_len {
                    crate::error::length(role, field.name(), parent_len, field.len())?;
                }
            }
        }
        let spec = FacetSpec::grid(row, column).map_err(AdapterError::from)?;
        let Self { draw, entries } = self;
        let scope = EntryScope {
            parent_len,
            copies: 1,
            rows: false,
            attached_to: None,
        };
        let inputs = bind_entries(&capture, entries, scope)?;
        Plot::facet_map(spec, inputs, draw).map_err(AdapterError::from)
    }
}
