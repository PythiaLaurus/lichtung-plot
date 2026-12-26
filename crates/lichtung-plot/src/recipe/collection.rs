//! Actual selected rectangles and their generated scientific dimensions.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    data::{
        BindingGeneration, BindingSelector, CapturedValue, ColumnKeyLookup, DataSourceInfo,
        GeneratedColumns, KeyValues, RawKey, SourceRows,
    },
    BooleanValues, CategoryValues, NumericValues, Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    bindings::{BindingObject, KeyProjection, Selection},
    codec::{field, invalid, table, Codec, Encode},
    declaration::{BindingRequirement, BindingValueType, Group},
    resolve::Resolver,
};

// Named members have keys but no column positions. On a table, check both:
// two fields with the same key at different positions are a conflict.
pub(super) type VariableCache = std::collections::HashMap<(Option<usize>, RawKey), NumericValues>;

// Initial adapter capture uses the same typed keys, column validity and
// rectangular source slots as a replacement binding. No Plot is involved.
pub(crate) fn panel_columns(
    origin: DataSourceInfo,
    columns: Vec<NumericValues>,
) -> Result<Vec<NumericValues>> {
    let mut projection = KeyProjection::default();
    let fields = columns
        .into_iter()
        .enumerate()
        .map(|(index, column)| {
            let key = origin
                .selected_keys()
                .and_then(|keys| keys.get(index))
                .cloned();
            let name = origin
                .selected_names()
                .map_or(column.name(), |names| &names[index])
                .to_owned();
            projection.reserve(&name);
            super::BindingField::new(key, name, true, BindingObject::numeric(column))
        })
        .collect();
    let table = BindingObject::table(origin.selected_shape()[0], fields);
    let selection = table.select(&BindingSelector::Whole)?;
    let rectangle = Rectangle::new(&selection, origin)?;
    Ok(rectangle
        .variables(&table, false, &mut projection, None, false)?
        .1)
}

#[derive(Clone)]
pub(super) struct Rectangle {
    origin: DataSourceInfo,
    measurements: Option<std::sync::Arc<super::measurements::Measurements>>,
    rows: usize,
    keys: Vec<RawKey>,
    names: Vec<String>,
    pub(super) cells: Option<std::sync::Arc<crate::data::PanelRows>>,
}

impl Rectangle {
    pub(super) fn new(selection: &Selection<'_>, mut origin: DataSourceInfo) -> Result<Self> {
        let (rows, fields) = selection.value.table_fields()?;
        if fields.is_empty() {
            return Err(invalid("a rectangular input requires at least one column"));
        }
        rows.checked_mul(fields.len())
            .ok_or_else(|| invalid("rectangular cell count exceeds usize"))?;
        // A projected whole collection already has its original rectangle.
        // Only a fresh whole-object selection needs a column directory.
        if origin.selector() == Some(&BindingSelector::Whole) && origin.selected_indices().is_none()
        {
            origin = DataSourceInfo::selected(
                origin.reference().clone(),
                BindingSelector::Whole,
                fields
                    .iter()
                    .map(|field| field.logical_key().cloned())
                    .collect(),
                (0..fields.len()).collect(),
                vec![rows, fields.len()],
                vec![rows, fields.len()],
            )
            .named(
                origin
                    .binding_name()
                    .expect("actual recipe binding name")
                    .to_owned(),
            );
        }
        let keys = fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                field.logical_key().cloned().unwrap_or_else(|| {
                    RawKey::from(
                        origin
                            .selected_indices()
                            .map_or(index, |indices| indices[index]),
                    )
                })
            })
            .collect();
        let names = fields
            .iter()
            .map(|field| field.name().to_owned())
            .collect::<Vec<_>>();
        if origin.selected_keys().is_some() {
            origin = origin.with_selected_names(names.clone())?;
        }
        Ok(Self {
            origin,
            rows,
            keys,
            names,
            cells: None,
            measurements: None,
        })
    }

    pub(super) fn with_measurements(
        mut self,
        measurements: Option<std::sync::Arc<super::measurements::Measurements>>,
    ) -> Self {
        self.measurements = measurements;
        self
    }

    fn check_units(&self, columns: &[NumericValues]) -> Result<()> {
        if let Some(policy) = &self.measurements {
            policy.check_columns(columns, &self.keys, self.origin.selected_indices())?;
        }
        Ok(())
    }

    pub(super) fn variables(
        self,
        object: &BindingObject<'_>,
        verbatim: bool,
        projection: &mut KeyProjection,
        mut shared: Option<&mut VariableCache>,
        panel_only: bool,
    ) -> Result<(DataSourceInfo, Vec<NumericValues>)> {
        let (rows, fields) = object.table_fields()?;
        let mut result = Vec::with_capacity(fields.len());
        for (index, (field, key)) in fields.iter().zip(self.keys.iter().cloned()).enumerate() {
            crate::operation::check()?;
            let slot = shared.as_deref_mut().map(|cache| {
                let position = self
                    .origin
                    .selected_indices()
                    .map(|positions| positions[index]);
                cache.entry((position, key.clone()))
            });
            if let Some(std::collections::hash_map::Entry::Occupied(entry)) = &slot {
                result.push(entry.get().clone());
                continue;
            }
            let column = field.object().column()?;
            if column.len() != rows {
                return Err(invalid(
                    "selected variable is not aligned with its logical row axis",
                ));
            }
            let token = if verbatim
                || !matches!(&key, RawKey::String(raw) if raw == field.name())
                    && field.logical_key().is_some()
            {
                projection.token(&key, field.name())?
            } else {
                field.name().to_owned()
            };
            let values = field
                .object()
                .numeric_values(&token, self.measurements.is_some())?;
            let values = if panel_only {
                // A panel table is a directory of projected vectors, not a
                // new dense cell domain. Each vector already owns its slots.
                values
            } else {
                values.with_source_slots(
                    self.origin.clone(),
                    (0..rows).map(|row| row * fields.len() + index).collect(),
                )?
            }
            .with_field_key(key, field.name());
            if let Some(std::collections::hash_map::Entry::Vacant(entry)) = slot {
                entry.insert(values.clone());
            }
            result.push(values);
        }
        self.check_units(&result)?;
        Ok((self.origin, result))
    }

    pub(super) fn with_generated_columns(
        mut self,
        mut policy: GeneratedColumns,
        projection: &mut KeyProjection,
    ) -> Result<Self> {
        policy.keys = if policy.local_positions {
            (0..self.keys.len()).map(RawKey::from).collect()
        } else {
            self.keys.clone()
        };
        for (key, name) in policy.keys.iter().zip(&self.names) {
            crate::operation::check()?;
            let token =
                if !policy.verbatim_labels && matches!(key,RawKey::String(value) if value==name) {
                    name.clone()
                } else {
                    projection.token(key, name)?
                };
            policy.tokens.push(token);
        }
        self.origin = self.origin.with_column_generation(policy);
        Ok(self)
    }

    pub(super) fn shape(&self) -> (usize, usize) {
        (self.rows, self.keys.len())
    }

    pub(super) fn ensure_shape(&self, other: &Self) -> Result<()> {
        if self.shape() != other.shape() {
            return Err(invalid(format!(
                "expected cell shape {:?}, got {:?}",
                self.shape(),
                other.shape()
            )));
        }
        Ok(())
    }

    pub(super) fn check_rows(&self, len: usize) -> Result<usize> {
        if len != self.rows {
            return Err(invalid(format!(
                "expected {} source rows, got {len}",
                self.rows
            )));
        }
        Ok(self.keys.len())
    }

    fn columns<'a, T: CapturedValue>(
        &self,
        object: &BindingObject<'a>,
        mut convert: impl FnMut(&BindingObject<'a>, &str) -> Result<T>,
    ) -> Result<Vec<T>> {
        let (_, fields) = object.table_fields()?;
        crate::data::source::collect_source(fields.iter().map(|field| {
            let values = convert(field.object(), field.name())?;
            self.check_rows(values.len())?;
            Ok(values)
        }))
    }

    fn flatten<T, U>(&self, columns: &[T], get: impl Fn(&T, usize) -> U) -> Result<Vec<U>> {
        let mut cells = Vec::new();
        crate::data::source::reserve_source(&mut cells, self.rows * self.keys.len())?;
        for row in 0..self.rows {
            crate::operation::check()?;
            for column in columns {
                cells.push(get(column, row));
            }
        }
        Ok(cells)
    }

    pub(super) fn numeric(
        &self,
        object: &BindingObject<'_>,
        name: &str,
        wide: bool,
    ) -> Result<NumericValues> {
        let columns = self.columns(object, |field, name| {
            field.numeric_values(name, self.measurements.is_some())
        })?;
        self.check_units(&columns)?;
        let values = self.flatten(&columns, |column, row| {
            column.get(row).expect("validated rectangular row")
        })?;
        if let Some(cells) = &self.cells {
            let slots = self.flatten(&columns, |v, row| v.vector_source().slot(row))?;
            let origin = if wide {
                self.origin.clone().generated(
                    BindingGeneration::WideExpansion,
                    self.origin.selected_shape().to_vec(),
                )
            } else {
                self.origin.clone().grid_rows(self.rows, false)
            };
            let mut value =
                NumericValues::nullable(name, values).with_source_slots(origin, slots)?;
            if wide || self.keys.len() == 1 {
                value.bind_panel(cells);
            }
            return self.measured(value, columns);
        }
        let origin = if wide {
            self.origin.clone().generated(
                BindingGeneration::WideExpansion,
                vec![self.rows, self.keys.len()],
            )
        } else {
            self.origin.clone()
        };
        self.measured(
            NumericValues::nullable(name, values).with_source(origin)?,
            columns,
        )
    }

    fn measured(
        &self,
        values: NumericValues,
        columns: Vec<NumericValues>,
    ) -> Result<NumericValues> {
        if columns.iter().all(|column| column.get_unit().is_none()) {
            return Ok(values);
        }
        if let Some(unit) = columns[0].get_unit() {
            if columns
                .iter()
                .all(|v| v.get_unit().is_some_and(|u| u.same_representation(unit)))
            {
                return values.unit(unit);
            }
        }
        let columns = if self.cells.is_some() {
            columns
        } else {
            panel_columns(values.get_source().clone(), columns)?
        };
        values.with_measurement_columns(columns)
    }

    pub(super) fn boolean(&self, object: &BindingObject<'_>, name: &str) -> Result<BooleanValues> {
        let columns = self.columns(object, |input, name| input.column()?.boolean_values(name))?;
        let values = self.flatten(&columns, |column, row| {
            column.get(row).expect("validated rectangular row")
        })?;
        BooleanValues::nullable(name, values).with_source(self.origin.clone())
    }

    pub(super) fn text_values(
        &self,
        object: &BindingObject<'_>,
        name: &str,
        convert: fn(&super::bindings::Column, &str) -> Result<crate::data::TextValues>,
    ) -> Result<crate::data::TextValues> {
        let columns = self.columns(object, |input, name| convert(input.column()?, name))?;
        let values = self.flatten(&columns, |column, row| {
            column.get(row).expect("validated rectangular row").cloned()
        })?;
        crate::data::TextValues::nullable(name, values)?.with_source(self.origin.clone())
    }

    pub(super) fn integer(
        &self,
        object: &BindingObject<'_>,
        name: &str,
    ) -> Result<crate::data::IntegerValues> {
        let columns = self.columns(object, |input, name| input.column()?.integer_values(name))?;
        let values = self.flatten(&columns, |column, row| {
            column.get(row).expect("validated rectangular row").cloned()
        })?;
        crate::data::IntegerValues::nullable(name, values)?.with_source(self.origin.clone())
    }

    pub(super) fn records(&self, object: &BindingObject<'_>) -> Result<SourceRows> {
        let columns = self.columns(object, |input, _| input.column()?.source_rows())?;
        let values = self.flatten(&columns, |column, row| {
            column.get(row).expect("validated rectangular row")
        })?;
        SourceRows::new(values)?.with_source(self.origin.clone())
    }

    pub(super) fn category(
        &self,
        object: &BindingObject<'_>,
        name: &str,
        projection: &mut KeyProjection,
        convert: impl Fn(&super::bindings::Column, &str, &mut KeyProjection) -> Result<CategoryValues>,
    ) -> Result<CategoryValues> {
        let columns = self.columns(object, |input, name| {
            convert(input.column()?, name, projection)
        })?;
        let keys = self.flatten(&columns, CategoryValues::key_at)?;
        let tokens = self.flatten(&columns, |column, row| {
            column.get(row).flatten().map(str::to_owned)
        })?;
        let plain = keys
            .iter()
            .zip(&tokens)
            .all(|(key, token)| match (key, token) {
                (None, None) => true,
                (Some(RawKey::String(key)), Some(token)) => key == token,
                _ => false,
            });
        let values = CategoryValues::nullable(name, tokens)?;
        let values = if plain {
            values
        } else {
            values.with_key_values(KeyValues::Raw(crate::data::RawKeyValues::nullable(
                name, keys,
            )?))?
        };
        values.with_source(self.origin.clone())
    }

    pub(super) fn discrete_keys(
        &self,
        object: &BindingObject<'_>,
        name: &str,
        projection: &mut KeyProjection,
    ) -> Result<CategoryValues> {
        let columns = self.columns(object, |input, name| {
            if input.has_declared_unit()? {
                return Err(invalid(
                    "measured numeric column with a physical unit cannot be used as a discrete key",
                ));
            }
            input.column()?.discrete_key_category(name, projection)
        })?;
        let keys = self.flatten(&columns, CategoryValues::key_at)?;
        let tokens = self.flatten(&columns, |column, row| {
            column.get(row).flatten().map(str::to_owned)
        })?;
        let plain = keys
            .iter()
            .zip(&tokens)
            .all(|(key, token)| match (key, token) {
                (None, None) => true,
                (Some(RawKey::String(key)), Some(token)) => key == token,
                _ => false,
            });
        let values = CategoryValues::nullable(name, tokens)?;
        let values = if plain {
            values
        } else {
            values.with_key_values(KeyValues::Raw(crate::data::RawKeyValues::nullable(
                name, keys,
            )?))?
        };
        values.with_source(self.origin.clone())
    }

    pub(super) fn grid_axes(
        &self,
        projection: &mut KeyProjection,
        fill: &NumericValues,
    ) -> Result<(CategoryValues, CategoryValues)> {
        let width = self.keys.len();
        let mut x = Vec::new();
        crate::data::source::reserve_source(&mut x, width)?;
        for (index, display) in self.names.iter().enumerate() {
            x.push(projection.position_token(1, index, display)?);
        }
        let mut y = Vec::new();
        crate::data::source::reserve_source(&mut y, self.rows)?;
        for index in 0..self.rows {
            y.push(projection.position_token(0, index, &format!("Row {}", index + 1))?);
        }
        let mut xs = CategoryValues::new("Column", (0..self.rows).flat_map(|_| x.iter().cloned()))?
            .with_key_values(KeyValues::repeated_keys(
                "Column",
                &(0..width).map(RawKey::from).collect::<Vec<_>>(),
                self.rows,
            )?)?
            .with_cycled_source(fill.get_source().clone().generated_grid_axis(1, width))?;
        let ys = CategoryValues::new(
            "Row",
            y.into_iter()
                .flat_map(|token| std::iter::repeat_n(token, width)),
        )?
        .with_key_values(KeyValues::Raw(crate::data::RawKeyValues::new(
            "Row",
            (0..self.rows).flat_map(|row| std::iter::repeat_n(RawKey::from(row), width)),
        )?))?;
        let mut ys = if fill.vector_source().is_identity() {
            ys.with_repeated_source(
                fill.get_source().clone().generated_grid_axis(0, self.rows),
                width,
            )?
        } else {
            let slots = crate::data::source::collect_source(
                (0..fill.len()).map(|i| Ok(fill.vector_source().slot(i) / width)),
            )?;
            ys.with_source_slots(
                fill.get_source()
                    .clone()
                    .generated_grid_axis(0, self.origin.member_shape()[0]),
                slots,
            )?
        };
        if let Some(rows) = fill.vector_source().panel() {
            xs.bind_panel(rows);
            ys.bind_panel(rows);
        }
        Ok((xs, ys))
    }

    pub(super) fn row_positions(&self, columns: &[NumericValues]) -> Result<NumericValues> {
        let width = self.keys.len();
        if let (Some(cells), Some(first)) = (&self.cells, columns.first()) {
            // An expanded parent may have several observation slots for
            // one source row. Coordinates follow the captured rectangle.
            let slots = crate::data::source::collect_source((0..self.rows).flat_map(|row| {
                let original = first.vector_source().slot(row) / width;
                std::iter::repeat_n(original, width).map(Ok)
            }))?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "row coordinates use binary64 positions"
            )]
            let values = slots.iter().map(|&row| row as f64);
            let source = self.origin.clone().generated(
                BindingGeneration::RowPosition,
                vec![self.origin.selected_shape()[0]],
            );
            let mut x = NumericValues::new("Row", values).with_source_slots(source, slots)?;
            x.bind_panel(cells);
            return Ok(x);
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "row coordinates use native binary64 positions"
        )]
        let values = (0..self.rows).flat_map(|row| std::iter::repeat_n(Some(row as f64), width));
        NumericValues::nullable("Row", values).with_repeated_source(
            self.origin
                .clone()
                .generated(BindingGeneration::RowPosition, vec![self.rows]),
            width,
        )
    }

    pub(super) fn generated_categories(&self) -> Result<CategoryValues> {
        if let Some(cells) = &self.cells {
            let mut values = self.origin.column_values_for_rows(self.rows)?;
            values.bind_panel(cells);
            return Ok(values);
        }
        self.origin.generated_column_values()
    }

    pub(super) fn supplied_column_keys(
        &self,
        field: &RawKey,
        lookup: ColumnKeyLookup,
        indices: Vec<usize>,
        origin: DataSourceInfo,
    ) -> Result<CategoryValues> {
        let policy = self
            .origin
            .column_generation()
            .ok_or_else(|| invalid("column selectors require a generated column dimension"))?;
        if field != &RawKey::from(&policy.field) {
            return Err(invalid(
                "column selector field differs from the actual generated dimension",
            ));
        }
        let keys = crate::data::source::collect_source(
            indices
                .iter()
                .map(|&index| lookup.resolve(&self.origin, index)),
        )?;
        let keys = KeyValues::repeated_keys(&policy.field, &keys, 1)?;
        let values = match keys {
            KeyValues::Strings(values) => values,
            KeyValues::Raw(values) => {
                KeyProjection::default().categories(&values, &policy.field)?
            }
        };
        values.with_source(origin.with_column_key_source(indices, lookup)?)
    }
}

impl GeneratedColumns {
    pub(crate) fn default_columns() -> Self {
        Self {
            field: "Variable".to_owned(),
            local_positions: false,
            verbatim_labels: false,
            tokens: Vec::new(),
            keys: Vec::new(),
        }
    }
}

const GENERATED_FIELDS: &[grammar::Field] = &[
    grammar::optional::<String>("value_name"),
    grammar::custom("identity", false, |_| {
        grammar::choices(&["field", "position"])
    }),
    grammar::optional::<bool>("verbatim_label"),
];

impl Encode for GeneratedColumns {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("value_name", self.field.encode());
        if self.local_positions {
            fields.insert("identity", "position".into());
        }
        if self.verbatim_labels {
            fields.insert("verbatim_label", true.into());
        }
        fields.into()
    }
}

impl Codec for GeneratedColumns {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, GENERATED_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, GENERATED_FIELDS)?;
        let name = field(fields, "value_name", Some("Variable".to_owned()))?;
        let local_positions =
            match field::<String>(fields, "identity", Some("field".to_owned()))?.as_str() {
                "field" => false,
                "position" => true,
                _ => return Err(invalid("generated identity must be field or position")),
            };
        Ok(Self {
            field: name,
            local_positions,
            verbatim_labels: field(fields, "verbatim_label", Some(false))?,
            tokens: Vec::new(),
            keys: Vec::new(),
        })
    }
}

pub(crate) enum CategoryRequest {
    Bound(Box<BindingRequirement>),
    Generated,
}

impl CategoryRequest {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("CategoryReference", |ctx| {
            grammar::any_of([
                crate::recipe::resolve::DataReference::schema(ctx),
                grammar::object([("generated", grammar::literal("columns"))], &["generated"]),
            ])
        })
    }

    pub(crate) fn optional(group: &mut Group<'_, '_>, key: &str) -> Result<Option<Self>> {
        let Some(item) = group.fields.get(key) else {
            return Ok(None);
        };
        if Self::is_generated(group, item)? {
            return Ok(Some(Self::Generated));
        }
        group
            .optional(key, BindingValueType::Category)
            .map(|value| value.map(Box::new).map(Self::Bound))
    }

    fn is_generated(group: &Group<'_, '_>, item: &Item) -> Result<bool> {
        if item.get("generated").is_some() {
            if !group.has_generated_columns() {
                return Err(invalid(
                    "generated column identity requires a collection input",
                ));
            }
            let fields = table(item, &["generated"])?;
            if field::<String>(fields, "generated", None)? != "columns" {
                return Err(invalid("unknown generated category request"));
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn panel(group: &mut Group<'_, '_>, key: &str) -> Result<Self> {
        if let Some(item) = group.fields.get(key) {
            if Self::is_generated(group, item)? {
                return Ok(Self::Generated);
            }
        }
        Ok(Self::Bound(Box::new(
            group.panel_field(key, BindingValueType::Key)?,
        )))
    }

    pub(crate) fn panel_values(&self, resolver: &mut Resolver<'_>) -> Result<CategoryValues> {
        match self {
            Self::Bound(binding) => binding.key_category(resolver),
            Self::Generated => resolver.generated_categories(),
        }
    }

    pub(crate) fn category(&self, resolver: &mut Resolver<'_>) -> Result<CategoryValues> {
        match self {
            Self::Bound(binding) => binding.category(resolver),
            Self::Generated => resolver.generated_categories(),
        }
    }

    pub(crate) fn discrete_keys(&self, resolver: &mut Resolver<'_>) -> Result<CategoryValues> {
        match self {
            Self::Bound(binding) => binding.discrete_keys(resolver),
            Self::Generated => resolver.generated_categories(),
        }
    }
}
