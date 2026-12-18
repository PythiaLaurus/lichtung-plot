//! Adapter-local draw declarations and explicit mapped facet binding.

use polars_core::prelude::{Column, DataFrame, IntoColumn};

use super::PlotAdapter;
use crate::{
    binding::{BooleanInput, CategoryInput, NumericInput, SourceRowsInput},
    capture::Capture,
    data::{
        BindingSelector, CapturedValue, DataSelector, FacetGridDraw, IntegerValues, IntoPanelDraw,
        PanelData, PanelDraw as CorePanelDraw, PanelInputs, RawKey, SourceRows,
    },
    error::{binding, BindingResult},
    kind,
    layout::{FacetDimension, FacetPlotSource, FacetSpec, FacetVars, MarginalRegion, PanelPath},
    plots::MatrixMark as CoreMatrixMark,
    AdapterError, BooleanValues, CategoryValues, Faceted, NumericValues, Plot,
};

enum Prepared<T> {
    SourceField(String),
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

/// A panel drawing declaration with explicitly bound Polars inputs.
///
/// A field name selects a DataFrame column; a borrowed Series or Column is a
/// direct variable. Category, Boolean, exact integer and source-row inputs use
/// their corresponding methods. Resolution and validation happen at
/// [`Faceted::map_grid`] before any factory runs; a function with no declared
/// inputs still draws the parent observation slots, and duplicate `source_rows`
/// declarations are rejected. Resolution and validation also precede
/// [`PlotAdapter::map_facets`] factory calls.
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

    /// Declare a numeric alias or positional role from a field or direct variable.
    #[must_use]
    pub fn numeric(mut self, key: impl Into<DataSelector>, input: impl NumericInput) -> Self {
        let key = key.into();
        let selector = input.binding_selector();
        let native = input.native_slots();
        let value = match source_field_name(selector, "panel numeric") {
            Err(error) => Err(error),
            Ok(Some(field)) => Ok(Prepared::SourceField(field)),
            Ok(None) => Capture::new(None)
                .bind(input, 1, |input, source| {
                    input.bind_numeric(source, "panel numeric")
                })
                .map(|value| {
                    if native {
                        Prepared::Native(value)
                    } else {
                        Prepared::Value(value)
                    }
                }),
        };
        self.entries.push(Entry::Numeric { key, value });
        self
    }

    /// Declare a categorical alias or grouping role from a field or direct variable.
    #[must_use]
    pub fn category(mut self, key: impl Into<DataSelector>, input: impl CategoryInput) -> Self {
        let key = key.into();
        let selector = input.binding_selector();
        let native = input.native_slots();
        let value = match source_field_name(selector, "panel category") {
            Err(error) => Err(error),
            Ok(Some(field)) => Ok(Prepared::SourceField(field)),
            Ok(None) => Capture::new(None)
                .bind(input, 1, |input, source| {
                    input.bind_category(source, "panel category")
                })
                .map(|value| {
                    if native {
                        Prepared::Native(value)
                    } else {
                        Prepared::Value(value)
                    }
                }),
        };
        self.entries.push(Entry::Category { key, value });
        self
    }

    /// Declare a nullable Boolean alias from a field or direct variable.
    #[must_use]
    pub fn boolean(mut self, alias: impl Into<String>, input: impl BooleanInput) -> Self {
        let alias = alias.into();
        let selector = input.binding_selector();
        let native = input.native_slots();
        let projected = input.projected_origin().is_some();
        let direct_fields = input.direct_fields().is_some();
        let value = match source_field_name(selector, "panel boolean") {
            Err(error) => Err(error),
            Ok(Some(field)) => Ok(Prepared::SourceField(field)),
            Ok(None) if projected || direct_fields => Err(binding(
                "panel boolean",
                "expected one field or direct variable, not a multi-column projection",
            )),
            Ok(None) => Capture::new(None)
                .bind(input, 1, |input, source| {
                    input.bind_boolean(source, "panel boolean")
                })
                .map(|value| {
                    if native {
                        Prepared::Native(value)
                    } else {
                        Prepared::Value(value)
                    }
                }),
        };
        self.entries.push(Entry::Boolean { alias, value });
        self
    }

    /// Declare exact integer data without passing it through floating point.
    #[must_use]
    pub fn id(mut self, alias: impl Into<String>, input: impl PanelIdInput) -> Self {
        let alias = alias.into();
        let native = input.native_slots();
        let value = match input.source_field() {
            Some(field) => Ok(Prepared::SourceField(field)),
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
        let selector = input.binding_selector();
        let projected = input.projected_origin().is_some();
        let direct_fields = input.direct_fields().is_some();
        let value = match source_field_name(selector, "panel source rows") {
            Err(error) => Err(error),
            Ok(Some(field)) => Ok(Prepared::SourceField(field)),
            Ok(None) if projected || direct_fields => Err(binding(
                "panel source rows",
                "expected one field or direct variable, not a multi-column projection",
            )),
            Ok(None) => Capture::new(None)
                .bind(input, 1, |input, source| {
                    input.bind_source_rows(source, "panel source rows")
                })
                .map(Prepared::Value),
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

fn source_field_name(
    selector: Option<BindingSelector>,
    role: &'static str,
) -> BindingResult<Option<String>> {
    match selector {
        Some(BindingSelector::Key(RawKey::String(name))) => Ok(Some(name)),
        Some(_) => Err(binding(
            role,
            "expected one field name or direct variable, not a multi-column selection",
        )),
        None => Ok(None),
    }
}

mod id_sealed {
    pub trait Sealed {}
}

/// Sealed exact-integer input for [`PanelDraw::id`].
#[doc(hidden)]
pub trait PanelIdInput: id_sealed::Sealed {
    #[doc(hidden)]
    fn source_field(&self) -> Option<String> {
        None
    }

    #[doc(hidden)]
    fn native_slots(&self) -> bool {
        false
    }

    #[doc(hidden)]
    fn direct_id(self, alias: &str) -> std::result::Result<IntegerValues, AdapterError>;
}

impl id_sealed::Sealed for &str {}
impl PanelIdInput for &str {
    fn source_field(&self) -> Option<String> {
        Some((*self).to_owned())
    }

    fn direct_id(self, _: &str) -> std::result::Result<IntegerValues, AdapterError> {
        Err(binding(
            "panel id",
            "field name requires a DataFrame source",
        ))
    }
}

impl id_sealed::Sealed for &String {}
impl PanelIdInput for &String {
    fn source_field(&self) -> Option<String> {
        Some((*self).clone())
    }

    fn direct_id(self, _: &str) -> std::result::Result<IntegerValues, AdapterError> {
        Err(binding(
            "panel id",
            "field name requires a DataFrame source",
        ))
    }
}

impl id_sealed::Sealed for &Column {}
impl PanelIdInput for &Column {
    fn direct_id(self, _: &str) -> std::result::Result<IntegerValues, AdapterError> {
        Capture::new(None).bind(self, 1, |input, _| {
            let values = crate::provenance::integers(input)?;
            IntegerValues::nullable(input.name().as_str(), values).map_err(AdapterError::from)
        })
    }
}

impl id_sealed::Sealed for &polars_core::prelude::Series {}
impl PanelIdInput for &polars_core::prelude::Series {
    fn direct_id(self, _: &str) -> std::result::Result<IntegerValues, AdapterError> {
        Capture::new(None).bind(self, 1, |input, _| {
            let column = input.clone().into_column();
            let values = crate::provenance::integers(&column)?;
            IntegerValues::nullable(column.name().as_str(), values).map_err(AdapterError::from)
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
        for input in self.fields().iter().cloned() {
            fields.push(input.bind_facet(capture, role)?);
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
        Prepared::SourceField(field) => capture.bind(field.as_str(), 1, |input, source| {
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
                    Prepared::SourceField(field) => bind_scoped_entry!(
                        capture,
                        field.as_str(),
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
                    Prepared::SourceField(field) => bind_scoped_entry!(
                        capture,
                        field.as_str(),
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
                    Prepared::SourceField(field) => bind_scoped_entry!(
                        capture,
                        field.as_str(),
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
                    Prepared::SourceField(field) => {
                        let values = capture.bind(field.as_str(), 1, |input, source| {
                            let column = crate::input::lookup(source, input, "panel id")?;
                            let values = crate::provenance::integers(column)?;
                            IntegerValues::nullable(column.name().as_str(), values)
                                .map_err(AdapterError::from)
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

impl<R, C> FacetGridDraw<&DataFrame, R, C> for PanelDraw
where
    R: PanelFacetSide,
    C: PanelFacetSide,
{
    type Error = AdapterError;

    fn map_grid(
        self,
        source: &DataFrame,
        row: R,
        column: C,
    ) -> std::result::Result<Faceted, Self::Error> {
        let parent_len = source.height();
        let capture = Capture::new(Some(source));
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
