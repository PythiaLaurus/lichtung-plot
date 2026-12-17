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
    layout::{FacetDimension, FacetPlotSource, FacetSpec, FacetVars},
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
    facets: bool,
}

fn named_field_error(role: &'static str, key: &DataSelector) -> AdapterError {
    binding(
        role,
        format!(
            "map_facets requires a named draw field, got {key:?}; base role selectors are only available to map_grid"
        ),
    )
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

macro_rules! scope_value {
    ($scope:expr, $value:expr) => {{
        let mut value = $value;
        if $scope.facets {
            if $scope.copies == 1 {
                if $scope.rows {
                    value = CapturedValue::row_scoped(value);
                }
            } else {
                let len = value.len();
                len.checked_mul($scope.copies)
                    .ok_or_else(|| binding("panel draw", "expanded slot count exceeds usize"))?;
                let indices = (0..len)
                    .flat_map(|row| std::iter::repeat_n(row, $scope.copies))
                    .collect::<Vec<_>>();
                value = value.select(&indices).map_err(AdapterError::from)?;
            }
        }
        value
    }};
}

fn scope_integer(value: IntegerValues, scope: EntryScope) -> BindingResult<IntegerValues> {
    if scope.facets && scope.copies != 1 {
        return Err(binding(
            "panel id",
            "row-scoped panel ID fields cannot be repeated across expanded observations; supply per-cell exact integers",
        ));
    }
    Ok(if scope.facets && scope.rows {
        CapturedValue::row_scoped(value)
    } else {
        value
    })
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
                if scope.facets && !matches!(key, DataSelector::Named(_)) {
                    return Err(named_field_error("panel numeric", &key));
                }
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
                    Prepared::Value(value) => scope_value!(scope, value),
                };
                inputs = inputs.numeric(key, values).map_err(AdapterError::from)?;
            }
            Entry::Category { key, value } => {
                if scope.facets && !matches!(key, DataSelector::Named(_)) {
                    return Err(named_field_error("panel category", &key));
                }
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
                    Prepared::Value(value) => scope_value!(scope, value),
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
                    Prepared::Value(value) => scope_value!(scope, value),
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
                        scope_integer(values, scope)?
                    }
                    Prepared::Native(value) => value,
                    Prepared::Value(value) => scope_integer(value, scope)?,
                };
                inputs = inputs.id(alias, values).map_err(AdapterError::from)?;
            }
            Entry::SourceRows { .. } if scope.facets => {
                return Err(binding(
                    "panel source rows",
                    "source_rows is only available to map_grid; map_facets retains the existing plot's parent source rows",
                ));
            }
            Entry::SourceRows { value } => {
                if rows_bound {
                    return Err(binding(
                        "panel source rows",
                        "source_rows cannot be declared more than once",
                    ));
                }
                rows_bound = true;
                let values = match value? {
                    Prepared::SourceIndex(index) => capture.bind(index, 1, |input, source| {
                        input.bind_source_rows(source, "panel source rows")
                    })?,
                    Prepared::Native(value) | Prepared::Value(value) => value,
                };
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
        let parent_len = self.bindings.len.unwrap_or(0);
        let scope = EntryScope {
            parent_len,
            copies: self.row_copies(),
            rows: self.bindings.cell_shape().is_some(),
            facets: true,
        };
        let inputs = bind_entries(&capture, entries, scope)?;
        let draw = inputs.attach_to(draw).map_err(AdapterError::from)?;
        self.plot.map_facets(draw).map_err(AdapterError::from)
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
            facets: false,
        };
        let inputs = bind_entries(&capture, entries, scope)?;
        Plot::facet_map(spec, inputs, draw).map_err(AdapterError::from)
    }
}
