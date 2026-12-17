//! Adapter-local draw declarations and explicit mapped facet binding.

use ndarray::ArrayView1;

use super::context;
use crate::{
    binding::{
        ArrayElement, ArraySource, BooleanInput, CategoryInput, NumericInput, SourceRowsInput,
    },
    capture::Capture,
    data::{
        DataSelector, FacetGridDraw, IntegerValues, PanelData, PanelDraw as CorePanelDraw,
        PanelInputs, SourceRows,
    },
    error::{binding, unsupported, BindingResult},
    layout::{FacetDimension, FacetPlotSource, FacetSpec, FacetVars},
    AdapterError, BooleanValues, CategoryValues, Faceted, NumericValues, Plot,
};

enum Prepared<T> {
    SourceIndex(usize),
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
/// validation happen at [`Faceted::map_grid`] before any factory runs.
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
                Ok(values) if native => Ok(Prepared::Value(values)),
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
                Ok(values) if native => Ok(Prepared::Value(values)),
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
                Ok(values) if native => Ok(Prepared::Value(values)),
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
        let value = match input.source_index() {
            Some(index) => Ok(Prepared::SourceIndex(index)),
            None => input.direct_id(&alias).map(Prepared::Value),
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

fn bind_entries(
    capture: &Capture<'_>,
    entries: Vec<Entry>,
    parent_len: usize,
) -> BindingResult<PanelInputs> {
    let mut inputs = PanelInputs::observations(parent_len);
    let mut rows_bound = false;
    for entry in entries {
        match entry {
            Entry::Numeric { key, value } => {
                let values = match value? {
                    Prepared::SourceIndex(index) => capture.bind(index, 1, |input, source| {
                        input.bind_numeric(source, "panel numeric")
                    })?,
                    Prepared::Value(values) => values,
                };
                inputs = inputs.numeric(key, values).map_err(AdapterError::from)?;
            }
            Entry::Category { key, value } => {
                let values = match value? {
                    Prepared::SourceIndex(index) => capture.bind(index, 1, |input, source| {
                        input.bind_category(source, "panel category")
                    })?,
                    Prepared::Value(values) => values,
                };
                inputs = inputs.category(key, values).map_err(AdapterError::from)?;
            }
            Entry::Boolean { alias, value } => {
                let values = match value? {
                    Prepared::SourceIndex(index) => capture.bind(index, 1, |input, source| {
                        input.bind_boolean(source, "panel boolean")
                    })?,
                    Prepared::Value(values) => values,
                };
                inputs = inputs.boolean(alias, values).map_err(AdapterError::from)?;
            }
            Entry::Id { alias, value } => {
                let values = match value? {
                    Prepared::SourceIndex(index) => capture.bind(index, 1, |input, source| {
                        let source = crate::source::lookup(source, input, "panel id")?;
                        let name = crate::source::identity(Some(source), input, "panel id")?;
                        let values = source.integer_column(input, "panel id")?;
                        IntegerValues::nullable(name, values).map_err(AdapterError::from)
                    })?,
                    Prepared::Value(values) => values,
                };
                inputs = inputs.id(alias, values).map_err(AdapterError::from)?;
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
                    Prepared::Value(values) => values,
                };
                inputs = inputs.source_rows(values).map_err(AdapterError::from)?;
            }
        }
    }
    Ok(inputs)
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
        let inputs = bind_entries(&capture, entries, parent_len)?;
        Plot::facet_map(spec, inputs, draw).map_err(AdapterError::from)
    }
}
