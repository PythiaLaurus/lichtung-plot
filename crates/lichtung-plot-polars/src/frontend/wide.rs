//! Explicit variable expansion and row/cell/generated-column scopes.

use polars_core::prelude::DataFrame;

use super::PlotAdapter;
use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::input::sealed::Sealed;
use crate::{
    binding::{AxisInput, CategoryInput, ColumnsInput, NumericSeriesInput, SourceRowsInput},
    data::{
        AxisValues, BindingGeneration, ColumnKeyLookup, DataSourceInfo, KeyValues, RawKey,
        RawKeyValues,
    },
    kind,
    layout::FacetSpec,
    plots::RaincloudInput,
    AdapterError, CategoryValues, NumericValues, Plot,
};

#[derive(Clone)]
pub(super) struct Expansion {
    pub(super) rows: usize,
    pub(super) keys: Vec<String>,
    pub(super) field: String,
    categories: CategoryValues,
    aliases: Vec<(String, String)>,
    local: bool,
}

impl Expansion {
    fn new(
        rows: usize,
        labels: Vec<String>,
        local: bool,
        source: Option<&DataFrame>,
        source_names: &[String],
        other: &str,
        origin: &DataSourceInfo,
    ) -> BindingResult<Self> {
        let mut field = "Variable".to_owned();
        while field == other
            || origin.selected_keys().is_some_and(|keys| {
                keys.iter()
                    .any(|key| matches!(key, RawKey::String(name) if name == &field))
            })
            || source_names.contains(&field)
            || source.is_some_and(|source| {
                source
                    .columns()
                    .iter()
                    .any(|column| column.name().as_str() == field)
            })
        {
            field.push('_');
        }
        let keys = if local {
            (0..labels.len())
                .map(|index| format!("__lichtung_variable_{index}"))
                .collect()
        } else {
            labels.clone()
        };
        let aliases = if local {
            keys.iter().cloned().zip(labels).collect()
        } else {
            Vec::new()
        };
        let original = if local {
            (0..keys.len())
                .map(|index| RawKey::Integer(index.into()))
                .collect()
        } else {
            origin.selected_keys().map_or_else(
                || keys.iter().map(|key| RawKey::from(key.as_str())).collect(),
                <[RawKey]>::to_vec,
            )
        };
        let verbatim = local
            || origin.selected_names().is_some_and(|names| {
                names.len() != original.len()
                    || !names
                        .iter()
                        .zip(&original)
                        .all(|(name, key)| matches!(key, RawKey::String(raw) if raw == name))
            });
        let categories = origin
            .clone()
            .generated_columns(&field, local, verbatim, keys.clone(), original.clone())
            .generated_column_values()?;
        Ok(Self {
            rows,
            keys,
            field,
            categories,
            aliases,
            local,
        })
    }

    pub(super) fn column_key(
        &self,
        capture: &Capture<'_>,
        input: impl crate::binding::ColumnInput,
    ) -> BindingResult<CategoryValues> {
        let mut positions = None;
        let mut values = capture.bind(input, 1, |input, source| {
            let column = input.bind_column(source, "column alpha selector")?;
            if self.local {
                let indices = crate::provenance::ids(&column)?;
                let values = CategoryValues::new(
                    &self.field,
                    indices
                        .iter()
                        .map(|index| format!("__lichtung_variable_{index}")),
                )?
                .with_key_values(KeyValues::Raw(RawKeyValues::new(
                    &self.field,
                    indices
                        .iter()
                        .copied()
                        .map(|index| RawKey::Integer(index.into())),
                )?))?;
                positions = Some(indices);
                Ok(values)
            } else {
                Ok(CategoryValues::nullable(
                    &self.field,
                    crate::category::values(&column)?,
                )?)
            }
        })?;
        if let Some(indices) = positions {
            let origin = values
                .get_source()
                .clone()
                .with_column_key_source(indices, ColumnKeyLookup::Selected)?;
            values = values.with_source(origin)?;
        }
        Ok(values.with_field_name(&self.field))
    }

    pub(super) fn named_columns(&self) -> Option<(&str, &[String], &[RawKey])> {
        if self.local {
            return None;
        }
        Some((
            &self.field,
            &self.keys,
            self.categories.get_source().selected_keys()?,
        ))
    }
}

pub(crate) fn numeric_names(source: &DataFrame) -> Vec<&str> {
    source
        .columns()
        .iter()
        .filter(|column| column.dtype().is_primitive_numeric())
        .map(|column| column.name().as_str())
        .collect()
}

macro_rules! paired_coordinates {
    ($kind:ident, $direct:ident, $bound:ident, $native:ident) => {
        impl<'source> PlotAdapter<'source, kind::$kind> {
            /// Pair numeric coordinates in logical row and column order.
            pub fn $direct(
                x: impl NumericSeriesInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::pair_input(None, x, y)
            }

            /// Pair selected coordinates, retaining this source for later channels.
            pub fn $bound(
                source: &'source DataFrame,
                x: impl NumericSeriesInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::pair_input(Some(source), x, y)
            }

            fn pair_input(
                source: Option<&'source DataFrame>,
                x: impl NumericSeriesInput,
                y: impl NumericSeriesInput,
            ) -> BindingResult<Self> {
                let x_names = Sealed::source_names_snapshot(&x);
                let y_names = Sealed::source_names_snapshot(&y);
                let capture = Capture::new(source);
                let (mut x, x_shape) = capture.series(x, "x")?;
                let (mut y, y_shape) = capture.series(y, "y")?;
                let primary_is_y = y_shape.is_some();
                let (rows, columns, local) = y_shape.or(x_shape).ok_or_else(|| {
                    binding("coordinates", "expected a rectangular coordinate input")
                })?;
                let (primary, other) = if primary_is_y {
                    (&mut y, x.name())
                } else {
                    (&mut x, y.name())
                };
                let expansion = Expansion::new(
                    rows,
                    columns,
                    local,
                    source,
                    if primary_is_y {
                        y_names.as_deref()
                    } else {
                        x_names.as_deref()
                    }
                    .unwrap_or_default(),
                    other,
                    primary.get_source(),
                )?;
                let origin = primary
                    .get_source()
                    .clone()
                    .with_column_generation_from(expansion.categories.get_source());
                *primary = primary.clone().with_source(origin)?;
                let len = primary.len();
                let plot = Plot::$native(x, y)?;
                let reference = capture.reference();
                let mut adapter = Self::bound(plot, source, Some(len), reference);
                adapter.install_expansion(Some(expansion));
                Ok(adapter)
            }
        }
    };
}
paired_coordinates!(LinePath, columns, columns_from_data, line_path_columns);
paired_coordinates!(Scatter, cells, cells_from_data, scatter_cells);

macro_rules! numeric_family {
    ($family:ident, $native:ident, $group:expr, $bound:ident, $vector:expr) => {
        impl<'source> PlotAdapter<'source, kind::$family> {
            /// Bind an actual numeric or temporal x coordinate and one or an explicitly ordered collection of y variables.
            pub fn new(
                x: impl AxisInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::wide_input(None, x, y)
            }
            /// Bind actual x/y roles and retain the source for later row-scoped setters.
            pub fn from_data(
                source: &'source DataFrame,
                x: impl AxisInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::wide_input(Some(source), x, y)
            }
            fn wide_input(
                source: Option<&'source DataFrame>,
                x: impl AxisInput,
                y: impl NumericSeriesInput,
            ) -> BindingResult<Self> {
                let source_names = Sealed::source_names_snapshot(&y);
                let capture = Capture::new(source);
                let (y, shape) = capture.series(y, "y")?;
                let copies = shape.as_ref().map_or(1, |(_, columns, _)| columns.len());
                let x = capture.bind_scoped(x, copies, shape.is_some(), |input, source| {
                    input.bind_axis_repeated(source, "x", copies)
                })?;
                length("y", y.name(), x.len(), y.len())?;
                let expansion = shape
                    .map(|(rows, labels, local)| {
                        Expansion::new(
                            rows,
                            labels,
                            local,
                            source,
                            source_names.as_deref().unwrap_or_default(),
                            x.name(),
                            y.get_source(),
                        )
                    })
                    .transpose()?;
                let y = if let Some(expansion) = &expansion {
                    let origin = y
                        .get_source()
                        .clone()
                        .with_column_generation_from(expansion.categories.get_source());
                    y.with_source(origin)?
                } else {
                    y
                };
                let len = y.len();
                let mut plot = Plot::$native(x, y);
                if let Some(expansion) = &expansion {
                    plot = plot.hue(expansion.categories.clone());
                    plot = ($group)(plot, expansion.categories.clone());
                }
                let reference = capture.reference();
                let mut adapter = Self::bound(plot, source, Some(len), reference);
                adapter.install_expansion(expansion);
                Ok(adapter)
            }
            /// Explicitly choose zero-based source row position as x.
            pub fn indexed(variables: impl $bound) -> std::result::Result<Self, AdapterError> {
                Self::indexed_input(None, variables)
            }
            /// Use row positions for selected responses; `..` means every field.
            pub fn indexed_from_data(
                source: &'source DataFrame,
                columns: impl $bound,
            ) -> std::result::Result<Self, AdapterError> {
                Self::indexed_input(Some(source), columns)
            }
            /// Discover supported numeric columns explicitly, then use row position as x.
            pub fn indexed_numeric_from_data(
                source: &'source DataFrame,
            ) -> std::result::Result<Self, AdapterError> {
                Self::indexed_input(Some(source), crate::input::NumericColumns)
            }
            fn indexed_input(
                source: Option<&'source DataFrame>,
                columns: impl $bound,
            ) -> BindingResult<Self> {
                let source_names = Sealed::source_names_snapshot(&columns);
                let capture = Capture::new(source);
                let (values, shape) = capture.series(columns, "y")?;
                let Some((rows, labels, local)) = shape else {
                    let len = values.len();
                    let plot: BindingResult<Plot<kind::$family>> = ($vector)(values);
                    let plot = plot?;
                    let reference = capture.reference();
                    return Ok(Self::bound(plot, source, Some(len), reference));
                };
                let origin = values.get_source();
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "row positions follow ordinary numeric f64 normalization"
                )]
                let x = NumericValues::new(
                    "Row",
                    (0..rows).flat_map(|row| std::iter::repeat_n(row as f64, labels.len())),
                );
                let x = x.with_repeated_source(
                    origin
                        .clone()
                        .generated(BindingGeneration::RowPosition, vec![rows]),
                    labels.len(),
                )?;
                let expansion = Expansion::new(
                    rows,
                    labels,
                    local,
                    source,
                    source_names.as_deref().unwrap_or_default(),
                    "Row",
                    origin,
                )?;
                let origin = values
                    .get_source()
                    .clone()
                    .with_column_generation_from(expansion.categories.get_source());
                let values = values.with_source(origin)?;
                let len = values.len();
                let plot = Plot::$native(x, values).hue(expansion.categories.clone());
                let plot = ($group)(plot, expansion.categories.clone());
                let reference = capture.reference();
                let mut adapter = Self::bound(plot, source, Some(len), reference);
                adapter.install_expansion(Some(expansion));
                Ok(adapter)
            }
        }
    };
}
impl<'source> PlotAdapter<'source, kind::Scatter> {
    /// Bind numeric, categorical, or temporal x and y coordinates, or an explicit many-y numeric collection.
    pub fn new(
        x: impl AxisInput,
        y: impl crate::binding::AxisSeriesInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::wide_input(None, x, y)
    }
    /// Bind actual x/y roles and retain the source for later row-scoped setters.
    pub fn from_data(
        source: &'source DataFrame,
        x: impl AxisInput,
        y: impl crate::binding::AxisSeriesInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::wide_input(Some(source), x, y)
    }
    fn wide_input(
        source: Option<&'source DataFrame>,
        x: impl AxisInput,
        y: impl crate::binding::AxisSeriesInput,
    ) -> BindingResult<Self> {
        let source_names = Sealed::source_names_snapshot(&y);
        let capture = Capture::new(source);
        let (y, shape) = capture.axis_series(y, "y")?;
        let copies = shape.as_ref().map_or(1, |(_, columns, _)| columns.len());
        let x = capture.bind_scoped(x, copies, shape.is_some(), |input, source| {
            input.bind_axis_repeated(source, "x", copies)
        })?;
        length("y", y.name(), x.len(), y.len())?;
        let (y, expansion, len) = if let Some((rows, labels, local)) = shape {
            let AxisValues::Numeric(y_num) = y else {
                return Err(binding("y", "wide expansion requires numeric y columns"));
            };
            let expansion = Expansion::new(
                rows,
                labels,
                local,
                source,
                source_names.as_deref().unwrap_or_default(),
                x.name(),
                y_num.get_source(),
            )?;
            let origin = y_num
                .get_source()
                .clone()
                .with_column_generation_from(expansion.categories.get_source());
            let y_num = y_num.with_source(origin)?;
            let len = y_num.len();
            (AxisValues::Numeric(y_num), Some(expansion), len)
        } else {
            let len = y.len();
            (y, None, len)
        };
        let mut plot = Plot::scatter(x, y);
        if let Some(expansion) = &expansion {
            plot = plot.hue(expansion.categories.clone());
        }
        let reference = capture.reference();
        let mut adapter = Self::bound(plot, source, Some(len), reference);
        adapter.install_expansion(expansion);
        Ok(adapter)
    }
    /// Explicitly choose zero-based source row position as x.
    pub fn indexed(variables: impl ColumnsInput) -> std::result::Result<Self, AdapterError> {
        Self::indexed_input(None, variables)
    }
    /// Use row positions for selected responses; `..` means every field.
    pub fn indexed_from_data(
        source: &'source DataFrame,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::indexed_input(Some(source), columns)
    }
    /// Discover supported numeric columns explicitly, then use row position as x.
    pub fn indexed_numeric_from_data(
        source: &'source DataFrame,
    ) -> std::result::Result<Self, AdapterError> {
        Self::indexed_input(Some(source), crate::input::NumericColumns)
    }
    fn indexed_input(
        source: Option<&'source DataFrame>,
        columns: impl ColumnsInput,
    ) -> BindingResult<Self> {
        let source_names = Sealed::source_names_snapshot(&columns);
        let capture = Capture::new(source);
        let (values, shape) = capture.series(columns, "y")?;
        let Some((rows, labels, local)) = shape else {
            return Err(binding("indexed", "expected selected columns"));
        };
        let origin = values.get_source();
        #[allow(
            clippy::cast_precision_loss,
            reason = "row positions follow ordinary numeric f64 normalization"
        )]
        let x = NumericValues::new(
            "Row",
            (0..rows).flat_map(|row| std::iter::repeat_n(row as f64, labels.len())),
        );
        let x = x.with_repeated_source(
            origin
                .clone()
                .generated(BindingGeneration::RowPosition, vec![rows]),
            labels.len(),
        )?;
        let expansion = Expansion::new(
            rows,
            labels,
            local,
            source,
            source_names.as_deref().unwrap_or_default(),
            "Row",
            origin,
        )?;
        let origin = values
            .get_source()
            .clone()
            .with_column_generation_from(expansion.categories.get_source());
        let values = values.with_source(origin)?;
        let len = values.len();
        let plot = Plot::scatter(x, values).hue(expansion.categories.clone());
        let reference = capture.reference();
        let mut adapter = Self::bound(plot, source, Some(len), reference);
        adapter.install_expansion(Some(expansion));
        Ok(adapter)
    }
}
numeric_family!(
    Line,
    line,
    |plot: Plot<kind::Line>, groups| plot.group(groups),
    NumericSeriesInput,
    |values| Ok(Plot::line_indexed(values))
);

macro_rules! distribution_family {
    ($family:ident, $native:expr) => {
        impl<'source> PlotAdapter<'source, kind::$family> {
            /// Bind categories and one or multiple sample variables; column identity owns positioned series.
            pub fn new(
                category: impl AxisInput,
                values: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::sample_input(None, category, values)
            }
            /// Bind category/sample roles with retained source lookup.
            pub fn from_data(
                source: &'source DataFrame,
                category: impl AxisInput,
                values: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::sample_input(Some(source), category, values)
            }
            fn sample_input(
                source: Option<&'source DataFrame>,
                category: impl AxisInput,
                values: impl NumericSeriesInput,
            ) -> BindingResult<Self> {
                let source_names = Sealed::source_names_snapshot(&values);
                let capture = Capture::new(source);
                let (values, shape) = capture.series(values, "value")?;
                let copies = shape.as_ref().map_or(1, |(_, columns, _)| columns.len());
                let category =
                    capture.bind_scoped(category, copies, shape.is_some(), |input, source| {
                        input.bind_axis_repeated(source, "category", copies)
                    })?;
                length("samples", values.name(), category.len(), values.len())?;
                let expansion = shape
                    .map(|(rows, labels, local)| {
                        Expansion::new(
                            rows,
                            labels,
                            local,
                            source,
                            source_names.as_deref().unwrap_or_default(),
                            category.name(),
                            values.get_source(),
                        )
                    })
                    .transpose()?;
                let values = if let Some(expansion) = &expansion {
                    let origin = values
                        .get_source()
                        .clone()
                        .with_column_generation_from(expansion.categories.get_source());
                    values.with_source(origin)?
                } else {
                    values
                };
                let len = values.len();
                let mut plot = ($native)(category, values);
                if let Some(expansion) = &expansion {
                    plot = plot.series(expansion.categories.clone());
                }
                let reference = capture.reference();
                let mut adapter = Self::bound(plot, source, Some(len), reference);
                adapter.install_expansion(expansion);
                Ok(adapter)
            }
            /// Use selected column identities as categories, with cells as observations.
            pub fn columns(
                variables: impl ColumnsInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::columns_input(None, variables)
            }
            /// Bind an ordered field selection as column-category distributions.
            pub fn columns_from_data(
                source: &'source DataFrame,
                columns: impl ColumnsInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::columns_input(Some(source), columns)
            }
            /// Explicitly discover numeric fields for column-category distributions.
            pub fn numeric_columns_from_data(
                source: &'source DataFrame,
            ) -> std::result::Result<Self, AdapterError> {
                Self::columns_input(Some(source), crate::input::NumericColumns)
            }
            fn columns_input(
                source: Option<&'source DataFrame>,
                columns: impl ColumnsInput,
            ) -> BindingResult<Self> {
                let source_names = Sealed::source_names_snapshot(&columns);
                let local = columns.local_identities();
                let capture = Capture::new(source);
                let (bound_columns, origin, units) = capture.columns(columns)?;
                let (values, shape) = crate::input::multiple(&bound_columns, local, "value")?;
                let (rows, labels, local) =
                    shape.ok_or_else(|| binding("columns", "expected selected columns"))?;
                let values = crate::unit_input::wide(
                    values.with_source(
                        origin
                            .clone()
                            .generated(BindingGeneration::WideExpansion, vec![rows, labels.len()]),
                    )?,
                    units,
                )?;
                let expansion = Expansion::new(
                    rows,
                    labels,
                    local,
                    source,
                    source_names.as_deref().unwrap_or_default(),
                    values.name(),
                    &origin,
                )?;
                let origin = values
                    .get_source()
                    .clone()
                    .with_column_generation_from(expansion.categories.get_source());
                let values = values.with_source(origin)?;
                let len = values.len();
                let plot = ($native)(expansion.categories.clone(), values);
                let reference = capture.reference();
                let mut adapter = Self::bound(plot, source, Some(len), reference);
                adapter.install_expansion(Some(expansion));
                Ok(adapter)
            }
        }
    };
}
distribution_family!(Boxplot, Plot::boxplot);
distribution_family!(Boxenplot, Plot::boxenplot);
distribution_family!(Violin, Plot::violin);
distribution_family!(Raincloud, |category, values| Plot::raincloud(
    RaincloudInput::samples(category, values)
));

impl<K: kind::Marker> PlotAdapter<'_, K> {
    fn install_expansion(&mut self, expansion: Option<Expansion>) {
        if let Some(expansion) = &expansion {
            if !expansion.aliases.is_empty() {
                let mut labels = self.bindings.labels.clone();
                for (index, (raw, display)) in expansion.aliases.iter().enumerate() {
                    labels = labels.capture_alias(
                        raw,
                        Some(
                            expansion
                                .categories
                                .get_source()
                                .column_generation()
                                .expect("actual expansion")
                                .keys[index]
                                .clone(),
                        ),
                        display,
                    );
                }
                self.bindings.labels = labels;
                self.plot = self.plot.clone().labels(self.bindings.labels.clone());
            }
        }
        self.bindings.expansion = expansion;
    }
    fn generated(&self) -> BindingResult<CategoryValues> {
        self.bindings
            .expansion
            .as_ref()
            .map(|expansion| expansion.categories.clone())
            .ok_or_else(|| {
                binding(
                    "column identity",
                    "this plot has no generated wide-column dimension",
                )
            })
    }
    /// Change selected/generated variable display labels, not source identities or indices.
    pub fn column_labels<I, S>(mut self, labels: I) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let keys = if let Some(expansion) = &self.bindings.expansion {
            expansion.keys.clone()
        } else if let Some(keys) = &self.bindings.matrix_keys {
            keys.clone()
        } else {
            return Err(binding(
                "column labels",
                "this plot has no generated column dimension",
            ));
        };
        let labels = labels.into_iter().map(Into::into).collect::<Vec<String>>();
        length(
            "column labels",
            "selected variables",
            keys.len(),
            labels.len(),
        )?;
        self.bindings.labels = self.bindings.labels.aliases(keys.into_iter().zip(labels));
        self.plot = self.plot.labels(self.bindings.labels.clone());
        Ok(self)
    }
    /// Bind unique already-expanded IDs, never repeating a source-row identity.
    pub fn source_rows_cells(
        mut self,
        values: impl SourceRowsInput,
    ) -> std::result::Result<Self, AdapterError>
    where
        K: kind::SourceRows,
    {
        self.cell_shape(&values, "source rows")?;
        let capture = self.capture();
        let values = capture.bind(values, 1, |input, source| {
            input.bind_source_rows(source, "source rows")
        })?;
        self.aligned("source rows", "source rows", values.len())?;
        self.plot = self.plot.source_rows(values);
        Ok(self)
    }
}

macro_rules! column_role {
    ($method:ident, $cells:ident, $native:ident, $cap:ident, $input:path, $capture_fn:ident) => {
        impl<K: kind::$cap> PlotAdapter<'_, K> {
            /// Use the generated variable dimension in this native role.
            pub fn $method(mut self) -> std::result::Result<Self, AdapterError> {
                let values = self.generated()?;
                self.plot = self.plot.$native(values);
                Ok(self)
            }
            /// Bind explicitly expanded discrete/categorical slots, without source-row repetition.
            pub fn $cells(
                mut self,
                values: impl $input,
            ) -> std::result::Result<Self, AdapterError> {
                let capture = self.capture();
                let values = self.$capture_fn(&capture, values, stringify!($native), 1, false)?;
                self.plot = self.plot.$native(values);
                Ok(self)
            }
        }
    };
}
column_role!(
    hue_columns,
    hue_cells,
    hue,
    Hue,
    crate::binding::DiscreteKeyInput,
    captured_discrete_key
);
column_role!(
    group_columns,
    group_cells,
    group,
    Group,
    crate::binding::DiscreteKeyInput,
    captured_discrete_key
);
column_role!(
    series_columns,
    series_cells,
    series,
    Series,
    CategoryInput,
    captured_category
);

impl<K: kind::Facet> PlotAdapter<'_, K> {
    /// Facet rows by generated wide-column identity.
    pub fn facet_columns_row(self) -> std::result::Result<Self, AdapterError> {
        let values = self.generated()?;
        Ok(self.facet(FacetSpec::row(values)))
    }
    /// Facet columns by generated wide-column identity.
    pub fn facet_columns_column(self) -> std::result::Result<Self, AdapterError> {
        let values = self.generated()?;
        Ok(self.facet(FacetSpec::column(values)))
    }
    /// Wrap generated wide-column identity.
    pub fn facet_columns_wrap(self, columns: usize) -> std::result::Result<Self, AdapterError> {
        let values = self.generated()?;
        Ok(self.facet(FacetSpec::wrap(values, columns)?))
    }
    /// Facet rows by explicitly expanded values.
    pub fn facet_row_cells(
        self,
        values: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let values = self.captured_category(&capture, values, "facet row", 1, false)?;
        Ok(self.facet(FacetSpec::row(values)))
    }
    /// Facet columns by explicitly expanded values.
    pub fn facet_column_cells(
        self,
        values: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let values = self.captured_category(&capture, values, "facet column", 1, false)?;
        Ok(self.facet(FacetSpec::column(values)))
    }
    /// Wrap explicitly expanded values.
    pub fn facet_wrap_cells(
        self,
        values: impl CategoryInput,
        columns: usize,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let values = self.captured_category(&capture, values, "facet wrap", 1, false)?;
        Ok(self.facet(FacetSpec::wrap(values, columns)?))
    }
}

macro_rules! grid_facet {
    ($name:ident, $row:expr, $column:expr) => {
        impl<K: kind::Facet> PlotAdapter<'_, K> {
            /// Cross explicit row/cell-scoped facet variables without length-based scope inference.
            pub fn $name(
                self,
                row: impl CategoryInput,
                column: impl CategoryInput,
            ) -> std::result::Result<Self, AdapterError> {
                let capture = self.capture();
                let row = self.captured_category(
                    &capture,
                    row,
                    "facet row",
                    if $row { self.row_copies() } else { 1 },
                    $row,
                )?;
                let column = self.captured_category(
                    &capture,
                    column,
                    "facet column",
                    if $column { self.row_copies() } else { 1 },
                    $column,
                )?;
                Ok(self.facet(FacetSpec::grid(row, column)?))
            }
        }
    };
}
grid_facet!(facet_grid_row_cells, false, true);
grid_facet!(facet_grid_column_cells, true, false);
grid_facet!(facet_grid_cells, false, false);

macro_rules! generated_grid {
    ($name:ident, $generated_row:expr, $cells:expr) => {
        impl<K: kind::Facet> PlotAdapter<'_, K> {
            /// Cross the generated column dimension with an explicitly scoped external facet.
            pub fn $name(
                self,
                other: impl CategoryInput,
            ) -> std::result::Result<Self, AdapterError> {
                let generated = self.generated()?;
                let capture = self.capture();
                let other = self.captured_category(
                    &capture,
                    other,
                    "facet",
                    if $cells { 1 } else { self.row_copies() },
                    !$cells,
                )?;
                let facet = if $generated_row {
                    FacetSpec::grid(generated, other)?
                } else {
                    FacetSpec::grid(other, generated)?
                };
                Ok(self.facet(facet))
            }
        }
    };
}
generated_grid!(facet_grid_columns_row, true, false);
generated_grid!(facet_grid_columns_column, false, false);
generated_grid!(facet_grid_columns_row_cells, true, true);
generated_grid!(facet_grid_columns_column_cells, false, true);

#[cfg(test)]
#[test]
fn captured_numeric_discovery_keeps_names_positions_and_later_batches() {
    use crate::{data::BindingSelector, Scatter};
    use polars_core::prelude::*;

    let frame = df!("B" => [0., 1.], "ignored" => ["a", "b"],
        "A" => [2., 3.], "quality" => [0.25, 0.75])
    .unwrap();
    let adapted = Scatter::indexed_numeric_from_data(&frame).unwrap();
    let generated = adapted.generated().unwrap();
    let keys = generated.key_values();
    let raw = keys.get_strings().unwrap();
    assert_eq!(
        raw.iter().collect::<Vec<_>>(),
        [
            Some("B"),
            Some("A"),
            Some("quality"),
            Some("B"),
            Some("A"),
            Some("quality")
        ]
    );
    assert_eq!(
        raw.get_source().selector(),
        Some(&BindingSelector::NumericOnly)
    );
    assert_eq!(raw.get_source().selected_indices(), Some(&[0, 2, 3][..]));
    assert_eq!(raw.get_source().source_shape(), &[2, 4]);
    assert_eq!(raw.get_source().selected_shape(), &[2, 3]);
    assert_eq!(
        raw.get_source().generation(),
        Some(BindingGeneration::ColumnNames)
    );
    let initial = raw.get_source().reference().clone();
    let adapted = adapted.point_alpha("quality").unwrap();
    let values = adapted
        .get_point_alpha()
        .get_observations()
        .unwrap()
        .get_numeric_source()
        .unwrap();
    assert!(initial.same_source(values.get_source().reference()));
    assert_ne!(&initial, values.get_source().reference());
    assert_eq!(values.field_key(), Some(&RawKey::from("quality")));
    assert_eq!(
        (0..6)
            .map(|slot| values.source_slot(slot))
            .collect::<Vec<_>>(),
        [Some(0), Some(0), Some(0), Some(1), Some(1), Some(1)]
    );
}
