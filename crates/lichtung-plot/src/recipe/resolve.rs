//! Declaration-local binding graph and operation-local source selection.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use toml_edit::{InlineTable, Item, Value};

use crate::{
    data::{BindingSelector, CapturedValue, DataSourceInfo, DataSourceRef, RawKey, SourceRows},
    BooleanValues, CategoryValues, NumericValues, Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    bindings::{BindingObject, Bindings, Selection},
    codec::{field, invalid, Codec, Encode},
    collection::Rectangle,
    declaration::RowSelection,
    keys::{selector_pending, selector_record, selector_shape, SELECTOR_FIELDS},
    measurements::Measurements,
    readers,
    source::{item_value, BindingSource, Source},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueScope {
    Records,
    Rows,
    Cells,
    Wide,
}

super::codec::choice!(ValueScope {Records=>"records",Rows=>"rows",Cells=>"cells",Wide=>"wide"});

#[derive(Debug, Clone)]
pub(crate) struct DataReference {
    pub(crate) binding: String,
    pub(crate) selector: BindingSelector,
    pub(crate) value_name: Option<String>,
    pub(crate) verbatim_label: bool,
    pub(crate) scope: Option<ValueScope>,
    pub(super) measurements: Option<std::sync::Arc<Measurements>>,
}

const DATA_REFERENCE_FIELDS: &[grammar::Field] = &[
    grammar::optional::<String>("binding"),
    grammar::optional::<Option<String>>("value_name"),
    grammar::optional::<bool>("verbatim_label"),
    grammar::optional::<Option<ValueScope>>("scope"),
    grammar::custom("observed_unit", false, super::units::unit_schema),
    grammar::custom(
        "observed_column_units",
        false,
        super::measurements::column_schema,
    ),
];

impl DataReference {
    // A scalar selector may name a whole rectangle inside a structured
    // binding. Its key/index belongs to the container, not to any column.
    fn matrix_member(&self) -> Option<&BindingSelector> {
        match &self.selector {
            selector @ (BindingSelector::Key(_) | BindingSelector::Index(_)) => Some(selector),
            _ => None,
        }
    }

    pub(super) fn same_matrix_source(&self, other: &Self) -> bool {
        self.binding == other.binding && self.matrix_member() == other.matrix_member()
    }

    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("DataReference", |ctx| {
            grammar::any_of([
                ctx.reference::<String>(),
                Self::reference_shape(ctx, SELECTOR_FIELDS),
            ])
        })
    }
    fn reference_shape(ctx: &mut Schema, selectors: &[grammar::Field]) -> serde_json::Value {
        grammar::with(
            selector_shape(ctx, DATA_REFERENCE_FIELDS, selectors),
            grammar::at_most_one(&["observed_unit", "observed_column_units"]),
        )
    }
    pub(crate) fn vector_schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("VectorReference", |ctx| Self::unscoped_schema(ctx, false))
    }
    pub(crate) fn collection_schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("CollectionReference", |ctx| {
            Self::unscoped_schema(ctx, true)
        })
    }
    fn unscoped_schema(ctx: &mut Schema, collection: bool) -> serde_json::Value {
        let fields: Vec<_> = SELECTOR_FIELDS
            .iter()
            .copied()
            .filter(|field| collection || matches!(field.name, "key" | "index"))
            .collect();
        let mut record = Self::reference_shape(ctx, &fields);
        if !collection {
            grammar::declare_property(&mut record, "observed_column_units", false.into());
        }
        grammar::declare_property(&mut record, "scope", grammar::literal(false));
        grammar::any_of([ctx.reference::<String>(), record])
    }
    pub(crate) fn content_schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("ContentReference", |ctx| {
            let fields: Vec<_> = SELECTOR_FIELDS
                .iter()
                .filter(|field| matches!(field.name, "key" | "index"))
                .copied()
                .collect();
            let mut owner = DATA_REFERENCE_FIELDS[..1].to_vec();
            owner.extend([
                grammar::custom("value_name", false, |_| grammar::literal(false)),
                grammar::custom("verbatim_label", false, |_| grammar::literal(false)),
                grammar::custom("scope", false, |_| grammar::literal(false)),
            ]);
            grammar::any_of([
                ctx.reference::<String>(),
                selector_shape(ctx, &owner, &fields),
            ])
        })
    }

    pub(crate) fn read(item: &Item, fallback: Option<&str>) -> Result<Self> {
        if let Some(key) = item.as_str() {
            return Ok(Self {
                binding: fallback
                    .ok_or_else(|| invalid("data role requires an explicit binding"))?
                    .to_owned(),
                selector: BindingSelector::Key(key.into()),
                value_name: None,
                verbatim_label: false,
                scope: None,
                measurements: None,
            });
        }
        let mut allowed = SELECTOR_FIELDS.to_vec();
        allowed.extend_from_slice(DATA_REFERENCE_FIELDS);
        let fields = grammar::record_fields(item, &allowed)?;
        let binding = field(fields, "binding", fallback.map(str::to_owned))?;
        let value_name = field(fields, "value_name", Some(None))?;
        let mut selector = InlineTable::new();
        for (name, value) in fields.iter() {
            if SELECTOR_FIELDS.iter().any(|field| field.name == name) {
                selector.insert(name, item_value(value)?);
            }
        }
        Ok(Self {
            binding,
            selector: BindingSelector::decode(&Item::Value(selector.into()), None)?,
            value_name,
            verbatim_label: field(fields, "verbatim_label", Some(false))?,
            scope: field(fields, "scope", Some(None))?,
            measurements: Measurements::read(fields)?,
        })
    }

    pub(super) fn fields(&self) -> InlineTable {
        let mut fields = selector_record(&self.selector);
        fields.insert("binding", Value::from(self.binding.clone()));
        if let Some(name) = &self.value_name {
            fields.insert("value_name", Value::from(name.clone()));
        }
        if self.verbatim_label {
            fields.insert("verbatim_label", Value::from(true));
        }
        if let Some(scope) = self.scope {
            fields.insert("scope", scope.encode());
        }
        fields
    }

    pub(super) fn encode(&self) -> Result<Value> {
        let mut fields = self.fields();
        if let Some(units) = &self.measurements {
            units.encode(&mut fields)?;
        }
        Ok(fields.into())
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Registry {
    pub(super) entries: Vec<(String, Option<BindingSource>)>,
    pub(super) default: Option<String>,
}

impl Registry {
    pub(super) fn read(item: Option<&Item>) -> Result<Self> {
        let Some(item) = item else {
            return Ok(Self::default());
        };
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("bindings must be a table"))?;
        if fields.get("path").is_some_and(Item::is_str) {
            return Ok(Self {
                entries: vec![("data".to_owned(), Some(BindingSource::decode(item, None)?))],
                default: Some("data".to_owned()),
            });
        }
        let mut entries = Vec::new();
        for (name, value) in fields.iter() {
            let fields = value
                .as_table_like()
                .ok_or_else(|| invalid(format!("binding {name:?} must be a table")))?;
            let source = if fields.is_empty() {
                None
            } else {
                Some(
                    BindingSource::decode(value, None)
                        .map_err(|error| error.with_prefix(&format!("bindings.{name}")))?,
                )
            };
            entries.push((name.to_owned(), source));
        }
        let registry = Self {
            entries,
            default: None,
        };
        registry.validate()?;
        Ok(registry)
    }

    pub(super) fn get(&self, name: &str) -> Result<Option<&BindingSource>> {
        self.entries
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, source)| source.as_ref())
            .ok_or_else(|| invalid(format!("undeclared binding {name:?}")))
    }

    pub(super) fn validate(&self) -> Result<()> {
        let mut lookup = HashMap::new();
        for (name, source) in &self.entries {
            if name.is_empty() || lookup.insert(name.as_str(), source.as_ref()).is_some() {
                return Err(invalid(format!(
                    "invalid or duplicate binding name {name:?}"
                )));
            }
            if let Some(source) = source {
                source.validate()?;
            }
        }
        let mut checked = HashSet::new();
        for (name, _) in &self.entries {
            let mut chain = HashSet::new();
            let mut current = name.as_str();
            loop {
                crate::operation::check()?;
                if checked.contains(current) {
                    break;
                }
                if !chain.insert(current) {
                    return Err(invalid(format!(
                        "cyclic default binding dependency at {current:?}"
                    )));
                }
                let source = lookup
                    .get(current)
                    .ok_or_else(|| invalid(format!("undeclared binding {current:?}")))?;
                if let Some((target, _)) = source.and_then(BindingSource::reference) {
                    current = target;
                } else {
                    break;
                }
            }
            checked.extend(chain);
        }
        Ok(())
    }

    pub(super) fn encode(&self) -> toml_edit::Table {
        let mut fields = toml_edit::Table::new();
        for (name, source) in &self.entries {
            let value = source
                .as_ref()
                .map_or_else(|| InlineTable::new().into(), Encode::encode);
            let Value::InlineTable(value) = value else {
                unreachable!("binding declaration")
            };
            fields.insert(name, Item::Table(value.into_table()));
        }
        fields
    }

    pub(super) fn validate_in_memory(&self, bindings: &Bindings<'_>) -> Result<()> {
        for key in bindings.names() {
            let RawKey::String(name) = key else {
                return Err(invalid("top-level binding names must be strings"));
            };
            self.get(name)?;
        }
        Ok(())
    }
}

pub(crate) struct Resolver<'a> {
    definitions: &'a Registry,
    inputs: &'a Bindings<'a>,
    base: &'a Path,
    cache: HashMap<String, (BindingObject<'a>, DataSourceRef)>,
    outputs: HashMap<String, crate::Output>,
    projection: super::bindings::KeyProjection,
    rectangle: Option<Rectangle>,
    gather: Option<RowSelection>,
}

impl<'a> Resolver<'a> {
    pub(super) fn new(
        definitions: &'a Registry,
        inputs: &'a Bindings<'a>,
        base: &'a Path,
    ) -> Result<Self> {
        definitions.validate_in_memory(inputs)?;
        Ok(Self {
            definitions,
            inputs,
            base,
            cache: HashMap::new(),
            outputs: HashMap::new(),
            projection: super::bindings::KeyProjection::default(),
            rectangle: None,
            gather: None,
        })
    }

    pub(super) fn freeze(&mut self, name: String, output: crate::Output) {
        self.outputs.insert(name, output);
    }

    pub(crate) fn output(&self, source: &super::declaration::SourceLink) -> Result<&crate::Output> {
        crate::operation::checkpoint()?;
        self.outputs
            .get(&source.name)
            .ok_or_else(|| source.missing())
    }

    pub(crate) fn take_captured_labels(&mut self) -> crate::formatting::Labels {
        self.projection.take_labels()
    }

    fn fetch(
        &mut self,
        name: &str,
        content: Option<super::declaration::BindingValueType>,
    ) -> Result<(BindingObject<'a>, DataSourceRef)> {
        // The complete graph was checked before any evaluation. Follow only
        // adopted dependencies, using an explicit stack even for long chains.
        let mut chain = Vec::new();
        let mut current = name;
        let mut resolved = loop {
            crate::operation::checkpoint()?;
            if let Some(value) = self.cache.get(current) {
                break value.clone();
            }
            let definition = self.definitions.get(current)?;
            let object = if let Some(input) = self.inputs.get(&RawKey::from(current)) {
                input
            } else {
                let source = definition
                    .ok_or_else(|| invalid(format!("binding {current:?} requires an input")))?;
                match &source.source {
                    Source::File(_) if self.inputs.panel.is_some() => {
                        return Err(invalid(format!(
                            "panel draw requires an explicit binding for {current:?}"
                        )));
                    }
                    Source::File(file) => match content {
                        Some(super::declaration::BindingValueType::Asset) => {
                            if file.format.is_some()
                                || file.delimiter.is_some()
                                || file.encoding.is_some()
                                || file.has_header.is_some()
                                || !file.schema.is_empty()
                                || !file.column_units.is_empty()
                                || !file.key_map.is_empty()
                                || file.null_values != super::source::NullValues::None
                            {
                                return Err(invalid(
                                    "an image asset does not use tabular reading options",
                                ));
                            }
                            BindingObject::content(
                                self.asset_path(&file.path)
                                    .map_err(|error| {
                                        error.with_prefix(&format!("bindings.{current}"))
                                    })?
                                    .into(),
                            )
                        }
                        Some(super::declaration::BindingValueType::Rgba8) => {
                            self.fetch_rgba8_file(file, current)?
                        }
                        Some(super::BindingValueType::Path2D) => {
                            return Err(invalid("a Path2D binding requires an in-memory path"))
                        }
                        Some(super::BindingValueType::RaincloudGeometry) => {
                            return Err(invalid("a RaincloudGeometry binding requires an in-memory geometry"))
                        }
                        Some(super::BindingValueType::FormulaBox) => {
                            return Err(invalid(
                                "a FormulaBox binding requires an in-memory box; use asset and metrics for a file",
                            ))
                        }
                        Some(_) => {
                            return Err(invalid(
                                "native and frozen content require an actual in-memory snapshot",
                            ))
                        }
                        None => readers::read(file, self.base, current)
                            .map_err(|error| error.with_prefix(&format!("bindings.{current}")))?,
                    },
                    Source::Reference { name, selector } => {
                        chain.push((current, selector));
                        current = name;
                        continue;
                    }
                }
            };
            let resolved = (object, DataSourceRef::capture());
            self.cache.insert(current.to_owned(), resolved.clone());
            break resolved;
        };
        for (name, selector) in chain.into_iter().rev() {
            crate::operation::checkpoint()?;
            resolved = (resolved.0.select(selector)?.value, DataSourceRef::capture());
            self.cache.insert(name.to_owned(), resolved.clone());
        }
        Ok(resolved)
    }

    fn fetch_rgba8_file(
        &self,
        file: &super::source::FileSource,
        current: &str,
    ) -> Result<BindingObject<'a>> {
        let prefix = format!("bindings.{current}");
        let expanded = super::source::expand_path(&file.path, self.base)
            .map_err(|error| error.with_prefix(&prefix))?;
        let fmt = file
            .format
            .as_deref()
            .or_else(|| expanded.extension().and_then(|part| part.to_str()))
            .map(str::to_ascii_lowercase);
        if matches!(
            fmt.as_deref(),
            Some("png" | "jpg" | "jpeg" | "gif" | "webp")
        ) {
            if file.delimiter.is_some()
                || file.encoding.is_some()
                || file.has_header.is_some()
                || !file.schema.is_empty()
                || !file.column_units.is_empty()
                || !file.key_map.is_empty()
                || file.null_values != super::source::NullValues::None
            {
                return Err(invalid(
                    "a raster pixel image does not use tabular reading options",
                ));
            }
            let bytes =
                crate::operation::external(|| std::fs::read(&expanded)).map_err(|error| {
                    crate::Error::from(error)
                        .with_input_path(&expanded)
                        .with_prefix(&prefix)
                })?;
            crate::operation::checkpoint()?;
            let (width, height, pixels) =
                crate::composition::decode_raster_rgba8(fmt.as_deref().unwrap_or(""), &bytes)
                    .map_err(|error| error.with_input_path(&expanded).with_prefix(&prefix))?;
            BindingObject::rgba8(width, height, pixels)
                .map_err(|error| error.with_input_path(&expanded).with_prefix(&prefix))
        } else {
            readers::read(file, self.base, current).map_err(|error| error.with_prefix(&prefix))
        }
    }

    pub(crate) fn asset_path(&self, path: &Path) -> Result<crate::composition::ImageAsset> {
        if self.inputs.panel.is_some() {
            return Err(invalid("panel recipe cannot depend on a local asset file"));
        }
        let path = super::source::expand_path(path, self.base)?;
        crate::composition::ImageAsset::read_path(&path).map_err(|error| match error {
            crate::Error::InputIo { .. } => error,
            error => error.with_input_path(&path),
        })
    }

    pub(crate) fn path2d(&mut self, reference: &DataReference) -> Result<crate::elements::Path2D> {
        let (object, _) = self.fetch(&reference.binding, Some(super::BindingValueType::Path2D))?;
        object.select(&reference.selector)?.value.path_value()
    }

    pub(crate) fn raincloud_geometry(
        &mut self,
        reference: &DataReference,
    ) -> Result<crate::plots::RaincloudGeometry> {
        let (object, source) = self.fetch(
            &reference.binding,
            Some(super::BindingValueType::RaincloudGeometry),
        )?;
        let selection = object.select(&reference.selector)?;
        let mut value = selection.value.raincloud_value(&mut self.projection)?;
        value.origin = Some(selection.info(&source, &reference.binding, &reference.selector)?);
        Ok(value)
    }

    pub(crate) fn formula_box(&mut self, reference: &DataReference) -> Result<crate::FormulaBox> {
        let (object, source) = self.fetch(
            &reference.binding,
            Some(super::BindingValueType::FormulaBox),
        )?;
        let selection = object.select(&reference.selector)?;
        let mut value = selection.value.formula_value()?;
        value.origin = Some(selection.info(&source, &reference.binding, &reference.selector)?);
        Ok(value)
    }

    pub(crate) fn content(
        &mut self,
        reference: &DataReference,
        value_type: super::declaration::BindingValueType,
    ) -> Result<crate::composition::CompositionSource> {
        use super::declaration::BindingValueType;
        use crate::composition::{DeclaredContent, FixedSource};
        let (object, source) = self.fetch(&reference.binding, Some(value_type))?;
        let selection = object.select(&reference.selector)?;
        let mut value = selection.value.content_value()?;
        value.1 = Some(selection.info(&source, &reference.binding, &reference.selector)?);
        let actual = match &value.0 {
            DeclaredContent::Fixed(FixedSource::Image(_)) => BindingValueType::Asset,
            DeclaredContent::Fixed(FixedSource::Frozen { .. } | FixedSource::Empty)
            | DeclaredContent::Drawn(_) => BindingValueType::Frozen,
            _ => BindingValueType::Native,
        };
        if actual != value_type {
            return Err(invalid(format!(
                "expected {value_type:?} content, got {actual:?}"
            )));
        }
        value.validate_recipe_content()?;
        Ok(value)
    }

    pub(super) fn selected(
        &mut self,
        reference: &DataReference,
        rectangle: bool,
    ) -> Result<(Selection<'a>, DataSourceInfo)> {
        self.select_input(reference, rectangle, false)
    }

    fn select_input(
        &mut self,
        reference: &DataReference,
        rectangle: bool,
        paired_x: bool,
    ) -> Result<(Selection<'a>, DataSourceInfo)> {
        if selector_pending(&reference.selector) {
            return Err(invalid("original key is still required"));
        }
        if rectangle && reference.selector == BindingSelector::Whole {
            if let Some((table, source)) = self.inputs.selected_panel_columns(paired_x) {
                return Ok((table.select(&BindingSelector::Whole)?, source));
            }
        }
        let (data, source) = self.fetch(&reference.binding, None)?;
        let mut selection = data.select(&reference.selector)?;
        selection.adopt(rectangle)?;
        let info = selection.info(&source, &reference.binding, &reference.selector)?;
        Ok((selection, info))
    }

    pub(crate) fn reserve_tokens(
        &mut self,
        requirements: &[super::declaration::BindingRequirement],
    ) -> Result<()> {
        use super::declaration::BindingValueType;
        // Admit all selected declarations before opening any of their data.
        // An in-memory replacement bypasses that binding's default dependency.
        for requirement in requirements {
            let reference = &requirement.reference;
            let check = || {
                if selector_pending(&reference.selector) {
                    return Err(invalid("original key is still required"));
                }
                let mut name = reference.binding.as_str();
                while self.inputs.get(&RawKey::from(name)).is_none() {
                    crate::operation::check()?;
                    let Some((target, selector)) = self
                        .definitions
                        .get(name)?
                        .and_then(BindingSource::reference)
                    else {
                        break;
                    };
                    if selector_pending(selector) {
                        return Err(invalid(format!(
                            "binding {name:?}: original key is still required"
                        )));
                    }
                    name = target;
                }
                Ok(())
            };
            check().map_err(|error| requirement.context(error))?;
        }
        for requirement in requirements {
            crate::operation::check()?;
            let reference = &requirement.reference;
            if let Some(name) = &reference.value_name {
                self.projection.reserve(name);
            }
            if !matches!(
                requirement.value_type,
                BindingValueType::Numeric
                    | BindingValueType::Category
                    | BindingValueType::TextValues
                    | BindingValueType::Boolean
                    | BindingValueType::NumericVariables
            ) {
                continue;
            }
            let rectangle = requirement.value_type == BindingValueType::NumericVariables
                || matches!(reference.scope, Some(ValueScope::Cells | ValueScope::Wide));
            if let Some(columns) = self.inputs.regional_columns(requirement) {
                for column in columns.columns.iter() {
                    self.projection.reserve(column.name());
                }
                continue;
            }
            let (selection, _) = self
                .select_input(reference, rectangle, requirement.paired_x())
                .map_err(|error| requirement.context(error))?;
            if let Some(name) = selection.name() {
                self.projection.reserve(name);
            }
            if rectangle {
                let (_, fields) = selection
                    .value
                    .table_fields()
                    .map_err(|error| requirement.context(error))?;
                for field in fields {
                    self.projection.reserve(field.name());
                    if requirement.value_type == BindingValueType::Category {
                        self.projection.reserve_column(
                            field
                                .object()
                                .column()
                                .map_err(|error| requirement.context(error))?,
                        );
                    }
                }
            } else {
                self.projection.reserve_column(
                    selection
                        .value
                        .column()
                        .map_err(|error| requirement.context(error))?,
                );
            }
        }
        Ok(())
    }

    pub(crate) fn finish_gather(&mut self) {
        self.gather = None;
    }

    pub(crate) fn panel_regions(&self) -> &[(String, crate::data::PanelDraw)] {
        self.inputs.panel.map_or(&[], |p| &p.region_plots)
    }

    pub(crate) fn begin_plot(&mut self) {
        self.rectangle = None;
        self.gather = None;
    }

    pub(crate) fn gather_plot(
        &mut self,
        rows: std::sync::Arc<crate::data::PanelRows>,
    ) -> Result<()> {
        if self.inputs.panel.is_some() {
            return Err(invalid(
                "row_slots requires original columns, not a panel projection",
            ));
        }
        self.gather = Some(RowSelection::new(rows));
        Ok(())
    }

    fn gather_vector<T: crate::values::ProjectedValue>(&mut self, values: T) -> Result<T> {
        let Some(selection) = &mut self.gather else {
            return Ok(values);
        };
        selection.check_column(values.len())?;
        values.gather(&selection.rows)
    }

    /// Execute `f` for a nested plot (e.g. an attached scientific overlay layer) without
    /// clobbering the enclosing plot's active rectangle binding or captured label projection.
    pub(crate) fn with_nested_plot<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let saved_proj = std::mem::take(&mut self.projection);
        let out = self.with_nested_layer(f);
        self.projection = saved_proj;
        out
    }

    pub(crate) fn with_nested_layer<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let saved_rows = self.gather.take();
        let saved_rect = self.rectangle.take();
        let out = f(self);
        self.gather = saved_rows;
        self.rectangle = saved_rect;
        out
    }

    fn selected_rectangle(
        &mut self,
        reference: &DataReference,
        primary: bool,
    ) -> Result<(Rectangle, BindingObject<'a>)> {
        let (selection, info) = self.selected(reference, true)?;
        let rectangle =
            Rectangle::new(&selection, info)?.with_measurements(reference.measurements.clone());
        if !primary {
            self.rectangle
                .as_ref()
                .ok_or_else(|| invalid("cell scope requires the actual primary collection"))?
                .ensure_shape(&rectangle)?;
        }
        Ok((rectangle, selection.value))
    }

    pub(crate) fn pixel_rectangle(
        &mut self,
        reference: &DataReference,
    ) -> Result<(usize, usize, Vec<Option<f64>>, DataSourceInfo)> {
        let (rectangle, object) = self.selected_rectangle(reference, true)?;
        let (rows, cols) = rectangle.shape();
        let values = rectangle.numeric(&object, "Value", false)?;
        let info = values.get_source().clone();
        let flat: Vec<Option<f64>> = values.iter().collect();
        Ok((rows, cols, flat, info))
    }

    pub(crate) fn rgba8(
        &mut self,
        reference: &DataReference,
    ) -> Result<(usize, usize, Vec<u8>, DataSourceInfo)> {
        if selector_pending(&reference.selector) {
            return Err(invalid("original key is still required"));
        }
        let (object, source) = self.fetch(
            &reference.binding,
            Some(super::declaration::BindingValueType::Rgba8),
        )?;
        let selection = object.select(&reference.selector)?;
        let (width, height, pixels) = selection.value.rgba8_value()?;
        let info = selection.info(&source, &reference.binding, &reference.selector)?;
        Ok((width, height, pixels.to_vec(), info))
    }

    fn panel_columns(&self) -> &[NumericValues] {
        self.inputs
            .panel_data
            .map_or(&[], crate::data::PanelData::collection)
    }

    pub(crate) fn primary_rectangle(
        &mut self,
        reference: &DataReference,
        default_name: &str,
        generated: Option<crate::data::GeneratedColumns>,
        paired_x: bool,
    ) -> Result<NumericValues> {
        let (selection, info) = self.select_input(reference, true, paired_x)?;
        let mut rectangle =
            Rectangle::new(&selection, info)?.with_measurements(reference.measurements.clone());
        let object = selection.value;
        let wide = generated.is_some();
        if let Some(policy) = generated {
            rectangle = rectangle.with_generated_columns(policy, &mut self.projection)?;
        }
        let columns = if paired_x {
            self.inputs
                .panel_data
                .map_or(&[][..], crate::data::PanelData::paired_x)
        } else {
            self.panel_columns()
        };
        if let Some(column) = columns.first() {
            if let Some(rows) = column.vector_source().panel() {
                rectangle.cells = Some(if wide {
                    rows.cells(rectangle.shape().1)?
                } else {
                    rows.clone()
                });
            } else if wide {
                return Err(invalid("unprojected panel collection"));
            }
        }
        let mut values = rectangle.numeric(
            &object,
            reference.value_name.as_deref().unwrap_or(default_name),
            wide,
        )?;
        // Independent rectangles also have a column directory. Retain
        // per-field validity even for anonymous array columns.
        if !columns.is_empty() {
            values.retain_column_validity(columns)?;
        }
        self.rectangle = Some(rectangle);
        Ok(values)
    }

    pub(crate) fn grid_axes(
        &mut self,
        fill: &NumericValues,
    ) -> Result<(CategoryValues, CategoryValues)> {
        self.rectangle
            .as_ref()
            .ok_or_else(|| invalid("grid positions require a primary rectangle"))?
            .grid_axes(&mut self.projection, fill)
    }

    pub(crate) fn grid_row_labels(
        &mut self,
        reference: &DataReference,
    ) -> Result<(CategoryValues, Vec<String>)> {
        let (selection, info) = self.selected(reference, false)?;
        let mut projection = super::bindings::KeyProjection::default();
        let values = Self::convert_vector(
            reference,
            &selection,
            info,
            &mut projection,
            self.inputs.panel.is_some(),
            super::bindings::Column::category_values,
        )?;
        self.copies(values.len())?;
        let displays = values
            .iter()
            .map(|value| {
                value
                    .map(|token| projection.display(token))
                    .ok_or_else(|| invalid("grid row labels must be present"))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((values, displays))
    }

    pub(crate) fn row_positions(&self) -> Result<NumericValues> {
        self.rectangle
            .as_ref()
            .ok_or_else(|| invalid("row positions require a primary collection"))?
            .row_positions(self.panel_columns())
    }

    pub(crate) fn generated_categories(&mut self) -> Result<CategoryValues> {
        self.rectangle
            .as_ref()
            .ok_or_else(|| invalid("generated column identity requires a primary collection"))?
            .generated_categories()
    }

    fn copies(&self, len: usize) -> Result<usize> {
        self.rectangle
            .as_ref()
            .ok_or_else(|| invalid("row scope requires a primary collection"))?
            .check_rows(len)
    }

    fn project_rows<T: crate::data::CellProjection>(
        &self,
        reference: &DataReference,
        values: T,
    ) -> Result<T> {
        if reference.scope != Some(ValueScope::Rows) {
            return Ok(values);
        }
        let copies = self.copies(values.len())?;
        if let Some(cells) = self.rectangle.as_ref().and_then(|r| r.cells.as_ref()) {
            if copies == 1 {
                return Ok(values);
            }
            let indices = crate::data::source::collect_source(
                (0..cells.slots.len()).map(|i| Ok(i / copies)),
            )?;
            return values.project_cells(&indices, cells);
        }
        values.repeat_rows(copies)
    }

    pub(crate) fn numeric(&mut self, reference: &DataReference) -> Result<NumericValues> {
        if matches!(reference.scope, Some(ValueScope::Cells | ValueScope::Wide)) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.numeric(
                &object,
                reference.value_name.as_deref().unwrap_or("Value"),
                reference.scope == Some(ValueScope::Wide),
            );
        }
        let (selection, info) = self.selected(reference, false)?;
        let values = Self::convert_vector(
            reference,
            &selection,
            info,
            &mut self.projection,
            self.inputs.panel.is_some(),
            |_, name, _| {
                selection
                    .value
                    .numeric_values(name, reference.measurements.is_some())
            },
        )?;
        if let Some(policy) = &reference.measurements {
            policy.check(values.get_unit(), None)?;
        }
        let mut values = self.gather_vector(values)?;
        // Matrix variables without keys use their resolved logical position,
        // independently of the display name and the signed selector.
        if let (Some(_), Some(column)) = (&self.gather, values.get_source().anonymous_column()) {
            let name = values.name().to_owned();
            values = values.with_field_key(column.into(), name);
        }
        self.project_rows(reference, values)
    }

    pub(crate) fn integer_matrix_2d(
        &mut self,
        reference: &DataReference,
    ) -> Result<crate::data::NdArray<crate::data::ExactInteger, 2>> {
        let (selection, info) = self.selected(reference, true)?;
        let (_, fields) = selection.value.table_fields()?;
        for field in fields {
            crate::operation::check()?;
            if field.object().has_declared_unit()? {
                return Err(invalid("confusion counts require unitless integers"));
            }
        }
        let rectangle = Rectangle::new(&selection, info.clone())?;
        let (rows, cols) = rectangle.shape();
        let values = rectangle.integer(&selection.value, "counts")?;
        Ok(crate::data::NdArray::nullable(
            [rows, cols],
            crate::data::source::collect_source(values.iter().map(|v| Ok(v.cloned())))?,
        )?
        .with_source(info))
    }

    /// Resolve a two-dimensional `[rows, cols]` numeric matrix binding
    /// (rejecting 1D vectors, non-numeric columns, or ragged tables) while
    /// retaining its bound `DataSourceInfo`.
    pub(crate) fn numeric_matrix_2d(
        &mut self,
        reference: &DataReference,
    ) -> Result<(crate::data::NdArray<f64, 2>, Option<crate::units::Unit>)> {
        let (selection, info) = self.selected(reference, true)?;
        let (rows, fields) = selection.value.table_fields()?;
        let cols = fields.len();
        let mut columns = Vec::new();
        crate::data::source::reserve_source(&mut columns, cols)?;
        let mut unit: Option<crate::units::Unit> = None;
        for field in fields {
            crate::operation::check()?;
            let col = field.object().numeric_values(field.name(), false)?;
            if col.len() != rows {
                return Err(invalid(format!(
                    "matrix column {:?} has length {}, expected {rows}",
                    field.name(),
                    col.len()
                )));
            }
            if columns.is_empty() {
                unit = col.get_unit().cloned();
            } else {
                match (&unit, col.get_unit()) {
                    (Some(a), Some(b)) if a.same_representation(b) => {}
                    (None, None) => {}
                    _ => {
                        return Err(invalid(format!(
                            "interval matrix column {:?} has a conflicting unit",
                            field.name()
                        )))
                    }
                }
            }
            columns.push(col);
        }
        let total = rows
            .checked_mul(cols)
            .ok_or_else(|| invalid("matrix size overflow"))?;
        let mut flat = Vec::new();
        crate::data::source::reserve_source(&mut flat, total)?;
        for r in 0..rows {
            for col in &columns {
                crate::operation::check()?;
                flat.push(col.get(r).flatten());
            }
        }
        Ok((
            crate::data::NdArray::nullable([rows, cols], flat)?.with_source(info),
            unit,
        ))
    }

    pub(crate) fn category(&mut self, reference: &DataReference) -> Result<CategoryValues> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.category(
                &object,
                reference.value_name.as_deref().unwrap_or("Category"),
                &mut self.projection,
                super::bindings::Column::category_values,
            );
        }
        let values = self.vector(reference, super::bindings::Column::category_values)?;
        self.project_rows(reference, values)
    }

    pub(crate) fn discrete_keys(&mut self, reference: &DataReference) -> Result<CategoryValues> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.discrete_keys(
                &object,
                reference.value_name.as_deref().unwrap_or("Category"),
                &mut self.projection,
            );
        }
        let (selection, info) = self.selected(reference, false)?;
        if selection.value.has_declared_unit()? {
            return Err(invalid(
                "measured numeric column with a physical unit cannot be used as a discrete key",
            ));
        }
        let values = Self::convert_vector(
            reference,
            &selection,
            info,
            &mut self.projection,
            self.inputs.panel.is_some(),
            super::bindings::Column::discrete_key_category,
        )?;
        let values = self.gather_vector(values)?;
        self.project_rows(reference, values)
    }

    pub(crate) fn direct_status(
        &mut self,
        reference: &DataReference,
    ) -> Result<crate::data::EstimateStatusBinding> {
        let (selection, info) = self.selected(reference, false)?;
        if let super::bindings::Column::EstimateStatus(v) = selection.value.column()? {
            if v.binding_type() != super::BindingValueType::EstimateStatus {
                return Err(invalid("expected direct estimate statuses"));
            }
            let binding = if self.inputs.panel.is_some() {
                (**v).clone()
            } else {
                (**v).clone().retain(info, 1, selection.field())?
            };
            return self.project_rows(reference, binding);
        }
        // Textual sources use the two canonical names, never a category map.
        let names = Self::convert_vector(
            reference,
            &selection,
            info,
            &mut self.projection,
            self.inputs.panel.is_some(),
            super::bindings::Column::category_values,
        )?;
        self.project_rows(
            reference,
            crate::data::EstimateStatusBinding::from_status_names(&names)?,
        )
    }

    pub(crate) fn literal_text(
        &mut self,
        reference: &DataReference,
    ) -> Result<crate::data::TextValues> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.text_values(
                &object,
                reference
                    .value_name
                    .as_deref()
                    .unwrap_or("annotation_values"),
                super::bindings::Column::literal_text,
            );
        }
        let values = self.vector(reference, |column, name, _| column.literal_text(name))?;
        self.project_rows(reference, values)
    }

    pub(crate) fn text_values(
        &mut self,
        reference: &DataReference,
    ) -> Result<crate::data::TextValues> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.text_values(
                &object,
                reference.value_name.as_deref().unwrap_or("labels"),
                super::bindings::Column::text_values,
            );
        }
        let values = self.vector(reference, |column, name, _| column.text_values(name))?;
        self.project_rows(reference, values)
    }

    pub(crate) fn key_category(&mut self, reference: &DataReference) -> Result<CategoryValues> {
        self.keys_with_time_reference(reference)
            .map(|(keys, _)| keys)
    }

    pub(super) fn keys_with_time_reference(
        &mut self,
        reference: &DataReference,
    ) -> Result<(CategoryValues, Option<crate::data::CfTimeReference>)> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle
                .category(
                    &object,
                    reference.value_name.as_deref().unwrap_or("Category"),
                    &mut super::bindings::KeyProjection::default(),
                    super::bindings::Column::key_category,
                )
                .map(|keys| (keys, None));
        }
        // Result-address, temporal-axis, and opacity-selector keys never own display labels
        // in the plot. Their internal category projection is call-local.
        let (selection, info) = self.selected(reference, false)?;
        let values = Self::convert_vector(
            reference,
            &selection,
            info,
            &mut super::bindings::KeyProjection::default(),
            self.inputs.panel.is_some(),
            super::bindings::Column::key_category,
        )?;
        let cf = match selection.value.column()? {
            super::bindings::Column::Instant(values) => values.cf_reference().cloned(),
            _ => None,
        };
        let values = self.gather_vector(values)?;
        Ok((self.project_rows(reference, values)?, cf))
    }

    pub(crate) fn supplied_column_keys(
        &mut self,
        reference: &DataReference,
        field: &RawKey,
        lookup: crate::data::ColumnKeyLookup,
    ) -> Result<CategoryValues> {
        let (selection, info) = self.selected(reference, false)?;
        let indices = selection
            .value
            .column()?
            .exact_indices("column selectors")?;
        self.rectangle
            .as_ref()
            .ok_or_else(|| invalid("column selectors require an actual collection"))?
            .supplied_column_keys(field, lookup, indices, info)
    }

    pub(crate) fn significance_targets(
        &mut self,
        reference: &DataReference,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceTarget]>,
        DataSourceInfo,
    )> {
        let (selection, info) = self.selected(reference, false)?;
        Ok((
            selection
                .value
                .column()?
                .significance_targets(&mut super::bindings::KeyProjection::default())?,
            info,
        ))
    }

    pub(crate) fn significance_marks(
        &mut self,
        reference: &DataReference,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceMark]>,
        DataSourceInfo,
    )> {
        let (selection, info) = self.selected(reference, false)?;
        Ok((selection.value.column()?.significance_marks()?, info))
    }

    pub(crate) fn facet_cells(
        &mut self,
        reference: &DataReference,
    ) -> Result<(std::sync::Arc<[crate::layout::FacetCell]>, DataSourceInfo)> {
        let (selection, info) = self.selected(reference, false)?;
        Ok((
            selection
                .value
                .column()?
                .facet_cells(&mut super::bindings::KeyProjection::default())?,
            info,
        ))
    }

    pub(crate) fn boolean(&mut self, reference: &DataReference) -> Result<BooleanValues> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.boolean(
                &object,
                reference.value_name.as_deref().unwrap_or("Boolean"),
            );
        }
        let values = self.vector(reference, |column, name, _| column.boolean_values(name))?;
        self.project_rows(reference, values)
    }

    pub(crate) fn integer(
        &mut self,
        reference: &DataReference,
    ) -> Result<crate::data::IntegerValues> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.integer(&object, reference.value_name.as_deref().unwrap_or("ID"));
        }
        let values = self.vector(reference, |column, name, _| column.integer_values(name))?;
        self.project_rows(reference, values)
    }

    pub(crate) fn source_rows(&mut self, reference: &DataReference) -> Result<SourceRows> {
        if reference.scope == Some(ValueScope::Cells) {
            let (rectangle, object) = self.selected_rectangle(reference, false)?;
            return rectangle.records(&object);
        }
        self.vector(reference, |column, _, _| column.source_rows())
    }

    fn vector<T: crate::values::ProjectedValue>(
        &mut self,
        reference: &DataReference,
        convert: impl FnOnce(
            &super::bindings::Column,
            &str,
            &mut super::bindings::KeyProjection,
        ) -> Result<T>,
    ) -> Result<T> {
        let (selection, info) = self.selected(reference, false)?;
        let values = Self::convert_vector(
            reference,
            &selection,
            info,
            &mut self.projection,
            self.inputs.panel.is_some(),
            convert,
        )?;
        self.gather_vector(values)
    }

    fn convert_vector<T: crate::values::ProjectedValue>(
        reference: &DataReference,
        selection: &Selection<'a>,
        info: DataSourceInfo,
        projection: &mut super::bindings::KeyProjection,
        panel_only: bool,
        convert: impl FnOnce(
            &super::bindings::Column,
            &str,
            &mut super::bindings::KeyProjection,
        ) -> Result<T>,
    ) -> Result<T> {
        let column = selection.value.column()?;
        let name = reference
            .value_name
            .as_deref()
            .or_else(|| selection.name())
            .unwrap_or_else(|| column.name());
        let panel = panel_only.then(|| column.panel_source()).transpose()?;
        let field = selection
            .field()
            .or_else(|| {
                panel
                    .as_ref()
                    .map(|(_, key)| (key.clone(), column.name().to_owned()))
            })
            .map(|(key, display)| (key, reference.value_name.clone().unwrap_or(display)))
            .or_else(|| {
                reference
                    .verbatim_label
                    .then(|| (RawKey::from(name), name.to_owned()))
            });
        let token = match &field {
            Some((key, display))
                if reference.verbatim_label
                    || !matches!(key,RawKey::String(raw) if raw==display) =>
            {
                projection.token(key, display)?
            }
            _ => name.to_owned(),
        };
        let value = convert(column, &token, projection)?;
        if let Some((source, _)) = panel {
            value.projected(source, field.expect("projected field"))
        } else {
            value.retain(info, 1, field)
        }
    }

    // Inventory includes all defaults. Only keep the path actually adopted
    // by this build: an explicit replacement cuts off earlier references.
    fn collection_path(&self, role: &mut super::BindingRequirement) -> Result<()> {
        let mut name = role.reference.binding.as_str();
        while self.inputs.get(&RawKey::from(name)).is_none() {
            crate::operation::check()?;
            let Some((parent, selector)) = self
                .definitions
                .get(name)?
                .and_then(BindingSource::reference)
            else {
                break;
            };
            if !matches!(
                selector,
                BindingSelector::Whole
                    | BindingSelector::Keys(_)
                    | BindingSelector::Indices(_)
                    | BindingSelector::Slice(_)
            ) {
                return Err(invalid("expected an explicit collection binding"));
            }
            role.upstream.push((parent.to_owned(), selector.clone()));
            name = parent;
        }
        role.upstream.reverse();
        Ok(())
    }

    fn selected_variables(
        &mut self,
        role: &super::BindingRequirement,
    ) -> Result<(Selection<'a>, DataSourceInfo)> {
        let Some((root, _)) = role.upstream.first() else {
            return self.selected(&role.reference, true);
        };
        let (table, source) = self.fetch(root, None)?;
        let mut selection = table.select(&BindingSelector::Whole)?;
        let mut last = &BindingSelector::Whole;
        for selector in role.selectors() {
            crate::operation::check()?;
            if !matches!(selector, BindingSelector::Whole) {
                selection = selection.select_columns(selector)?;
                last = selector;
            }
        }
        selection.adopt(true)?;
        let info = selection.info(&source, root, last)?;
        Ok((selection, info))
    }

    pub(super) fn draw_collection(
        &mut self,
        mut role: super::BindingRequirement,
    ) -> Result<crate::data::PanelCollection> {
        // A nested draw already has the host's projected columns. Its
        // regional mount gathers the actual members a second time.
        if let Some(axis) = self.inputs.regional_columns(&role) {
            if let (Some(policy), Some(first)) =
                (&role.reference.measurements, axis.columns.first())
            {
                let keys = axis
                    .columns
                    .iter()
                    .map(|v| v.field_key().cloned().unwrap_or_else(|| v.name().into()))
                    .collect::<Vec<_>>();
                policy
                    .check_columns(&axis.columns, &keys, first.get_source().selected_indices())
                    .map_err(|e| role.context(e))?;
            }
            return Ok(axis.clone());
        }
        self.collection_path(&mut role)?;
        let columns = self.variables(&role, None)?.1;
        Ok(crate::data::PanelCollection::with_collection_path(
            columns,
            Some(&role),
        ))
    }

    pub(super) fn variables(
        &mut self,
        role: &super::BindingRequirement,
        shared: Option<&mut super::collection::VariableCache>,
    ) -> Result<(DataSourceInfo, Vec<NumericValues>)> {
        let reference = &role.reference;
        self.selected_variables(role)
            .and_then(|(selection, mut source)| {
                if let Some(member) = reference.matrix_member() {
                    source = DataSourceInfo::selected_optional(
                        source.reference().clone(),
                        member.clone(),
                        None,
                        None,
                        source.source_shape().to_vec(),
                        source.selected_shape().to_vec(),
                    )
                    .named(reference.binding.clone());
                }
                let rectangle = Rectangle::new(&selection, source)?
                    .with_measurements(reference.measurements.clone());
                rectangle.variables(
                    &selection.value,
                    reference.verbatim_label,
                    &mut self.projection,
                    shared,
                    self.inputs.panel.is_some(),
                )
            })
            .map_err(|error| role.context(error))
    }
}
