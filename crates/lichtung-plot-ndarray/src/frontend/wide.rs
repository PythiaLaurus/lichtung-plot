//! Explicit row, expanded-cell and generated-column origins.
use super::{context, Context, PlotAdapter};
use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{
        ArraySource, AxisInput, CategoryInput, ColumnsInput, NumericSeriesInput, SourceRowsInput,
    },
    data::{AxisValues, BindingGeneration, ColumnKeyLookup, DataSourceInfo, KeyValues, RawKey},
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
    indices: Vec<usize>,
    original: Vec<RawKey>,
    local: bool,
    aliases: Vec<(String, String)>,
}
impl Expansion {
    fn new(
        rows: usize,
        indices: Vec<usize>,
        local: bool,
        source: Option<&dyn ArraySource>,
        other: &str,
        origin: &DataSourceInfo,
    ) -> BindingResult<Self> {
        let identities = source.and_then(crate::input::sealed::Sealed::column_identities);
        let mut field = "Variable".to_owned();
        while field == other
            || origin.selected_keys().is_some_and(|keys| {
                keys.iter()
                    .any(|key| matches!(key, RawKey::String(name) if name == &field))
            })
            || identities
                .is_some_and(|identities| identities.iter().any(|(_, identity)| *identity == field))
        {
            field.push('_');
        }
        let keys = indices
            .iter()
            .map(|index| {
                if local {
                    Ok(format!("__lichtung_variable_{index}"))
                } else {
                    crate::source::identity(source, *index, "column identity")
                }
            })
            .collect::<BindingResult<Vec<_>>>()?;
        let aliases = if local {
            let displays = origin.selected_names().map_or_else(
                || indices.iter().copied().map(crate::source::name).collect(),
                <[String]>::to_vec,
            );
            keys.iter().cloned().zip(displays).collect()
        } else {
            Vec::new()
        };
        let original = origin.selected_keys().map_or_else(
            || {
                indices
                    .iter()
                    .map(|&index| RawKey::Integer(index.into()))
                    .collect()
            },
            <[RawKey]>::to_vec,
        );
        let categories = origin
            .clone()
            .generated_columns(
                &field,
                local && origin.selected_keys().is_none(),
                local || origin.selected_names().is_some(),
                keys.clone(),
                original.clone(),
            )
            .generated_column_values()?;
        Ok(Self {
            rows,
            keys,
            field,
            categories,
            indices,
            original,
            local,
            aliases,
        })
    }
    pub(super) fn restore(origin: &DataSourceInfo) -> BindingResult<Self> {
        let policy = origin
            .column_generation()
            .ok_or_else(|| binding("column identity", "missing generated-column declaration"))?;
        let [rows, width] = origin.selected_shape() else {
            return Err(binding("column identity", "expected a rectangular capture"));
        };
        let indices = if policy.local_positions {
            (0..*width).collect()
        } else {
            origin
                .selected_indices()
                .map_or_else(|| (0..*width).collect(), <[usize]>::to_vec)
        };
        Ok(Self {
            rows: *rows,
            keys: policy.tokens.clone(),
            field: policy.field.clone(),
            categories: origin.generated_column_values()?,
            indices,
            original: policy.keys.clone(),
            local: policy.local_positions,
            aliases: Vec::new(),
        })
    }
    pub(super) fn column_key(
        &self,
        capture: &Capture<'_>,
        namespace: Option<&dyn ArraySource>,
        input: impl SourceRowsInput,
    ) -> BindingResult<CategoryValues> {
        if input.cell_shape().is_some() || input.selected_columns().is_some() {
            return Err(binding(
                "column alpha selector",
                "expected one integer variable, not a cell grid",
            ));
        }
        let lookup = if !self.local && self.named_columns().is_some() {
            namespace.and_then(crate::input::sealed::Sealed::column_identities)
        } else {
            None
        };
        let lookup = if let Some(identities) = lookup {
            ColumnKeyLookup::Named(
                identities
                    .iter()
                    .map(|(index, _)| {
                        let (_, key) = self.resolve_column_key(namespace, *index)?;
                        Ok((*index, key))
                    })
                    .collect::<BindingResult<Vec<_>>>()?
                    .into(),
            )
        } else {
            ColumnKeyLookup::Selected
        };
        let mut indices = Vec::new();
        let values = capture.bind(input, 1, |input, source| {
            indices = input.raw_source_rows(source, "column alpha selector")?;
            let resolved = indices
                .iter()
                .map(|&index| self.resolve_column_key(namespace, index))
                .collect::<BindingResult<Vec<_>>>()?;
            let (keys, original): (Vec<_>, Vec<_>) = resolved.into_iter().unzip();
            Ok(CategoryValues::new(&self.field, keys)?
                .with_key_values(KeyValues::repeated_keys(&self.field, &original, 1)?)?)
        })?;
        let origin = values
            .get_source()
            .clone()
            .with_column_key_source(indices, lookup)?;
        Ok(values.with_source(origin)?.with_field_name(&self.field))
    }

    pub(super) fn named_columns(&self) -> Option<(&str, &[String], &[RawKey])> {
        if self
            .categories
            .get_source()
            .column_generation()?
            .local_positions
        {
            return None;
        }
        self.categories.get_source().selected_keys()?;
        Some((&self.field, &self.keys, &self.original))
    }

    fn resolve_column_key(
        &self,
        namespace: Option<&dyn ArraySource>,
        index: usize,
    ) -> BindingResult<(String, RawKey)> {
        if !self.local
            && self.named_columns().is_some()
            && namespace
                .and_then(crate::input::sealed::Sealed::column_identities)
                .is_some()
        {
            let key = crate::source::identity(namespace, index, "column alpha selector")?;
            let original = self
                .keys
                .iter()
                .position(|known| known == &key)
                .map_or_else(
                    || RawKey::from(&key),
                    |position| self.original[position].clone(),
                );
            return Ok((key, original));
        }
        // The supplier only contains selector values. It cannot rename the
        // plot's captured columns or supply a new column identity namespace.
        if let Some(position) = self.indices.iter().position(|&known| known == index) {
            return Ok((self.keys[position].clone(), self.original[position].clone()));
        }
        let key = if self.local {
            format!("__lichtung_variable_{index}")
        } else {
            crate::source::name(index)
        };
        Ok((key, RawKey::Integer(index.into())))
    }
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
                source: impl ArraySource + 'source,
                x: impl NumericSeriesInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::pair_input(context(source)?, x, y)
            }

            fn pair_input(
                source: Context<'source>,
                x: impl NumericSeriesInput,
                y: impl NumericSeriesInput,
            ) -> BindingResult<Self> {
                let capture = Capture::new(source.as_deref());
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
                    source.as_deref(),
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
    ($family:ident,$native:ident,$group:expr,$bound:ident,$vector:expr) => {
        impl<'source> PlotAdapter<'source, kind::$family> {
            /// Bind actual numeric, categorical, or temporal x coordinates and one numeric variable or an explicit many-y matrix/selection.
            pub fn new(
                x: impl AxisInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::wide_input(None, x, y)
            }
            /// Bind logical source columns/direct variables and retain later column lookup.
            pub fn from_data(
                source: impl ArraySource + 'source,
                x: impl AxisInput,
                y: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::wide_input(context(source)?, x, y)
            }
            fn wide_input(
                source: Context<'source>,
                x: impl AxisInput,
                y: impl NumericSeriesInput,
            ) -> BindingResult<Self> {
                let capture = Capture::new(source.as_deref());
                let (y, shape) = capture.series(y, "y")?;
                let copies = shape.as_ref().map_or(1, |(_, columns, _)| columns.len());
                let x = capture.bind_scoped(x, copies, shape.is_some(), |input, source| {
                    input.bind_axis_repeated(source, "x", copies)
                })?;
                length("y", y.name(), x.len(), y.len())?;
                let expansion = shape
                    .map(|(rows, indices, local)| {
                        Expansion::new(
                            rows,
                            indices,
                            local,
                            source.as_deref(),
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
            /// Explicitly choose zero-based logical row position as x.
            pub fn indexed(variables: impl $bound) -> std::result::Result<Self, AdapterError> {
                Self::indexed_input(None, variables)
            }
            /// Use row positions for selected responses; `..` means every logical column.
            pub fn indexed_from_data(
                source: impl ArraySource + 'source,
                columns: impl $bound,
            ) -> std::result::Result<Self, AdapterError> {
                Self::indexed_input(context(source)?, columns)
            }
            /// Explicit numeric discovery on a homogeneous source uses all columns.
            pub fn indexed_numeric_from_data(
                source: impl ArraySource + 'source,
            ) -> std::result::Result<Self, AdapterError> {
                Self::indexed_from_data(source, crate::input::NumericColumns)
            }
            fn indexed_input(
                source: Context<'source>,
                columns: impl $bound,
            ) -> BindingResult<Self> {
                let capture = Capture::new(source.as_deref());
                let (values, shape) = capture.series(columns, "y")?;
                let Some((rows, indices, local)) = shape else {
                    let len = values.len();
                    let plot: BindingResult<Plot<kind::$family>> = ($vector)(values);
                    let plot = plot?;
                    let reference = capture.reference();
                    return Ok(Self::bound(plot, source, Some(len), reference));
                };
                let origin = values.get_source();
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "row positions use ordinary f64 normalization"
                )]
                let x = NumericValues::new(
                    "Row",
                    (0..rows).flat_map(|row| std::iter::repeat_n(row as f64, indices.len())),
                );
                let x = x.with_repeated_source(
                    origin
                        .clone()
                        .generated(BindingGeneration::RowPosition, vec![rows]),
                    indices.len(),
                )?;
                let expansion =
                    Expansion::new(rows, indices, local, source.as_deref(), "Row", origin)?;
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
    /// Bind numeric, categorical, or temporal x and y coordinates, or an explicit many-y numeric matrix/selection.
    pub fn new(
        x: impl AxisInput,
        y: impl crate::binding::AxisSeriesInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::wide_input(None, x, y)
    }
    /// Bind logical source columns/direct variables and retain later column lookup.
    pub fn from_data(
        source: impl ArraySource + 'source,
        x: impl AxisInput,
        y: impl crate::binding::AxisSeriesInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::wide_input(context(source)?, x, y)
    }
    fn wide_input(
        source: Context<'source>,
        x: impl AxisInput,
        y: impl crate::binding::AxisSeriesInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let (y, shape) = capture.axis_series(y, "y")?;
        let copies = shape.as_ref().map_or(1, |(_, columns, _)| columns.len());
        let x = capture.bind_scoped(x, copies, shape.is_some(), |input, source| {
            input.bind_axis_repeated(source, "x", copies)
        })?;
        length("y", y.name(), x.len(), y.len())?;
        let (y, expansion, len) = if let Some((rows, indices, local)) = shape {
            let AxisValues::Numeric(y_num) = y else {
                return Err(binding("y", "wide expansion requires numeric y columns"));
            };
            let expansion = Expansion::new(
                rows,
                indices,
                local,
                source.as_deref(),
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
    /// Explicitly choose zero-based logical row position as x.
    pub fn indexed(variables: impl ColumnsInput) -> std::result::Result<Self, AdapterError> {
        Self::indexed_input(None, variables)
    }
    /// Use row positions for selected responses; `..` means every logical column.
    pub fn indexed_from_data(
        source: impl ArraySource + 'source,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::indexed_input(context(source)?, columns)
    }
    /// Explicit numeric discovery on a homogeneous source uses all columns.
    pub fn indexed_numeric_from_data(
        source: impl ArraySource + 'source,
    ) -> std::result::Result<Self, AdapterError> {
        Self::indexed_from_data(source, crate::input::NumericColumns)
    }
    fn indexed_input(source: Context<'source>, columns: impl ColumnsInput) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let (values, shape) = capture.series(columns, "y")?;
        let Some((rows, indices, local)) = shape else {
            return Err(binding("indexed", "expected selected columns"));
        };
        let origin = values.get_source();
        #[allow(
            clippy::cast_precision_loss,
            reason = "row positions use ordinary f64 normalization"
        )]
        let x = NumericValues::new(
            "Row",
            (0..rows).flat_map(|row| std::iter::repeat_n(row as f64, indices.len())),
        );
        let x = x.with_repeated_source(
            origin
                .clone()
                .generated(BindingGeneration::RowPosition, vec![rows]),
            indices.len(),
        )?;
        let expansion = Expansion::new(rows, indices, local, source.as_deref(), "Row", origin)?;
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
    ($family:ident,$native:expr) => {
        impl<'source> PlotAdapter<'source, kind::$family> {
            /// Bind categories and one or explicitly multiple sample variables.
            pub fn new(
                category: impl AxisInput,
                values: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::sample_input(None, category, values)
            }
            /// Bind source columns/direct samples; generated column identity supplies positioned series.
            pub fn from_data(
                source: impl ArraySource + 'source,
                category: impl AxisInput,
                values: impl NumericSeriesInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::sample_input(context(source)?, category, values)
            }
            fn sample_input(
                source: Context<'source>,
                category: impl AxisInput,
                values: impl NumericSeriesInput,
            ) -> BindingResult<Self> {
                let capture = Capture::new(source.as_deref());
                let (values, shape) = capture.series(values, "value")?;
                let copies = shape.as_ref().map_or(1, |(_, columns, _)| columns.len());
                let category =
                    capture.bind_scoped(category, copies, shape.is_some(), |input, source| {
                        input.bind_axis_repeated(source, "category", copies)
                    })?;
                length("samples", values.name(), category.len(), values.len())?;
                let expansion = shape
                    .map(|(rows, indices, local)| {
                        Expansion::new(
                            rows,
                            indices,
                            local,
                            source.as_deref(),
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
            /// Use logical column identities as categories, with cells as observations.
            pub fn columns(
                variables: impl ColumnsInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::columns_input(None, variables)
            }
            /// Select ordered logical source columns for column-category distributions.
            pub fn columns_from_data(
                source: impl ArraySource + 'source,
                columns: impl ColumnsInput,
            ) -> std::result::Result<Self, AdapterError> {
                Self::columns_input(context(source)?, columns)
            }
            /// Explicit numeric discovery on a homogeneous source uses all columns.
            pub fn numeric_columns_from_data(
                source: impl ArraySource + 'source,
            ) -> std::result::Result<Self, AdapterError> {
                Self::columns_from_data(source, crate::input::NumericColumns)
            }
            fn columns_input(
                source: Context<'source>,
                columns: impl ColumnsInput,
            ) -> BindingResult<Self> {
                let local = columns.local_identities();
                let capture = Capture::new(source.as_deref());
                let (bound_columns, origin, units) = capture.columns(columns)?;
                let (values, shape) = crate::input::multiple(bound_columns, local, "value")?;
                let (rows, indices, local) =
                    shape.ok_or_else(|| binding("columns", "expected selected columns"))?;
                let values = crate::unit_input::wide(
                    values.with_source(
                        origin
                            .clone()
                            .generated(BindingGeneration::WideExpansion, vec![rows, indices.len()]),
                    )?,
                    units,
                )?;
                let expansion = Expansion::new(
                    rows,
                    indices,
                    local,
                    source.as_deref(),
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
                for (position, (raw, display)) in expansion.aliases.iter().enumerate() {
                    labels = labels.capture_alias(
                        raw,
                        Some(expansion.original[position].clone()),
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
            .map(|wide| wide.categories.clone())
            .ok_or_else(|| {
                binding(
                    "column identity",
                    "this plot has no generated wide-column dimension",
                )
            })
    }
    /// Change selected/generated column labels without changing logical column identity.
    pub fn column_labels<I, S>(mut self, labels: I) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let keys = self
            .bindings
            .expansion
            .as_ref()
            .map(|wide| &wide.keys)
            .or(self.bindings.matrix_keys.as_ref())
            .ok_or_else(|| binding("column labels", "no generated column dimension"))?;
        let labels = labels.into_iter().map(Into::into).collect::<Vec<_>>();
        length(
            "column labels",
            "selected variables",
            keys.len(),
            labels.len(),
        )?;
        self.bindings.labels = self
            .bindings
            .labels
            .aliases(keys.iter().cloned().zip(labels));
        self.plot = self.plot.labels(self.bindings.labels.clone());
        Ok(self)
    }
    /// Bind already-expanded unique IDs without repeating any source row identity.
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
    ($method:ident,$cells:ident,$native:ident,$cap:ident,$input:path,$capture_fn:ident) => {
        impl<K: kind::$cap> PlotAdapter<'_, K> {
            /// Use the generated logical-column dimension in this native role.
            pub fn $method(mut self) -> std::result::Result<Self, AdapterError> {
                let values = self.generated()?;
                self.plot = self.plot.$native(values);
                Ok(self)
            }
            /// Bind explicitly expanded keys without source-row repetition.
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
    /// Facet rows by generated logical-column identity.
    pub fn facet_columns_row(self) -> std::result::Result<Self, AdapterError> {
        let values = self.generated()?;
        Ok(self.facet(FacetSpec::row(values)))
    }
    /// Facet columns by generated logical-column identity.
    pub fn facet_columns_column(self) -> std::result::Result<Self, AdapterError> {
        let values = self.generated()?;
        Ok(self.facet(FacetSpec::column(values)))
    }
    /// Wrap the generated logical-column dimension.
    pub fn facet_columns_wrap(self, columns: usize) -> std::result::Result<Self, AdapterError> {
        let values = self.generated()?;
        Ok(self.facet(FacetSpec::wrap(values, columns)?))
    }
    /// Facet rows by explicitly expanded categorical slots.
    pub fn facet_row_cells(
        self,
        values: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let values = self.captured_category(&capture, values, "facet row", 1, false)?;
        Ok(self.facet(FacetSpec::row(values)))
    }
    /// Facet columns by explicitly expanded categorical slots.
    pub fn facet_column_cells(
        self,
        values: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let values = self.captured_category(&capture, values, "facet column", 1, false)?;
        Ok(self.facet(FacetSpec::column(values)))
    }
    /// Wrap explicitly expanded categorical slots.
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
    ($name:ident,$row:expr,$column:expr) => {
        impl<K: kind::Facet> PlotAdapter<'_, K> {
            /// Cross explicitly row/cell-scoped facets, never inferring scope from length.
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
    ($name:ident,$generated_row:expr,$cells:expr) => {
        impl<K: kind::Facet> PlotAdapter<'_, K> {
            /// Cross generated column identity with an explicitly scoped external facet.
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
fn captures_wide_origins_and_recaptures_later_bindings() {
    use crate::{data::BindingSelector, Scatter};
    use ndarray::array;

    let table = array![[0., 1., 2., 0.25], [1., 3., 4., 0.75]];
    let adapted = Scatter::from_data(table.view(), 0usize, [2usize, 1]).unwrap();
    let generated = adapted.generated().unwrap();
    let keys = generated.key_values();
    let raw = keys.get_raw().unwrap();
    assert_eq!(
        raw.iter()
            .map(Option::<&RawKey>::cloned)
            .collect::<Vec<_>>(),
        [
            Some(RawKey::Integer(2.into())),
            Some(RawKey::Integer(1.into())),
            Some(RawKey::Integer(2.into())),
            Some(RawKey::Integer(1.into())),
        ]
    );
    assert_eq!(
        raw.get_source().selector(),
        Some(&BindingSelector::Indices(vec![2, 1]))
    );
    assert_eq!(raw.get_source().selected_shape(), &[2, 2]);
    assert_eq!(
        raw.get_source().generation(),
        Some(BindingGeneration::ColumnNames)
    );
    assert_eq!(
        (0..4).map(|slot| raw.source_slot(slot)).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(0), Some(1)]
    );
    let initial = raw.get_source().reference().clone();
    let adapted = adapted.point_alpha(3usize).unwrap();
    let alpha = adapted
        .get_point_alpha()
        .get_observations()
        .unwrap()
        .get_numeric_source()
        .unwrap();
    assert!(initial.same_source(alpha.get_source().reference()));
    assert_ne!(&initial, alpha.get_source().reference());
    assert_eq!(
        alpha.get_source().selector(),
        Some(&BindingSelector::Index(3))
    );
    assert_eq!(
        (0..4)
            .map(|slot| alpha.source_slot(slot))
            .collect::<Vec<_>>(),
        [Some(0), Some(0), Some(1), Some(1)]
    );
    let (native, metadata) = adapted.into_parts();
    let restored = Scatter::from_parts_with_data(native, metadata, table.view())
        .unwrap()
        .point_alpha(3usize)
        .unwrap();
    let next = restored
        .get_point_alpha()
        .get_observations()
        .unwrap()
        .get_numeric_source()
        .unwrap();
    assert!(!initial.same_source(next.get_source().reference()));
}
