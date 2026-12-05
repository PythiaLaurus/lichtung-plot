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

use super::{
    bindings::{BindingObject, Bindings, Selection},
    codec::{field, invalid, table, Codec},
    keys::{selector_pending, selector_record, SELECTOR_FIELDS},
    readers,
    source::{item_value, BindingSource, Source},
};

#[derive(Debug, Clone)]
pub(crate) struct DataReference {
    pub(crate) binding: String,
    pub(crate) selector: BindingSelector,
    pub(crate) value_name: Option<String>,
    pub(crate) verbatim_label: bool,
}

impl DataReference {
    pub(crate) fn read(item: &Item, fallback: Option<&str>) -> Result<Self> {
        if let Some(key) = item.as_str() {
            return Ok(Self {
                binding: fallback
                    .ok_or_else(|| invalid("data role requires an explicit binding"))?
                    .to_owned(),
                selector: BindingSelector::Key(key.into()),
                value_name: None,
                verbatim_label: false,
            });
        }
        let mut allowed = SELECTOR_FIELDS.to_vec();
        allowed.extend(["binding", "value_name", "verbatim_label"]);
        let fields = table(item, &allowed)?;
        let binding = field(fields, "binding", fallback.map(str::to_owned))?;
        let value_name = field(fields, "value_name", Some(None))?;
        let mut selector = InlineTable::new();
        for (name, value) in fields.iter() {
            if SELECTOR_FIELDS.contains(&name) {
                selector.insert(name, item_value(value)?);
            }
        }
        Ok(Self {
            binding,
            selector: BindingSelector::decode(&Item::Value(selector.into()), None)?,
            value_name,
            verbatim_label: field(fields, "verbatim_label", Some(false))?,
        })
    }

    pub(crate) fn encode(&self) -> Value {
        let mut fields = selector_record(&self.selector);
        fields.insert("binding", Value::from(self.binding.clone()));
        if let Some(name) = &self.value_name {
            fields.insert("value_name", Value::from(name.clone()));
        }
        if self.verbatim_label {
            fields.insert("verbatim_label", Value::from(true));
        }
        fields.into()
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
                .map_or_else(|| InlineTable::new().into(), Codec::encode);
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
    projection: super::bindings::KeyProjection,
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
            projection: super::bindings::KeyProjection::default(),
        })
    }

    pub(crate) fn take_captured_labels(&mut self) -> crate::formatting::Labels {
        std::mem::take(&mut self.projection).labels
    }

    fn fetch(&mut self, name: &str) -> Result<(BindingObject<'a>, DataSourceRef)> {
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
                    Source::File(file) => readers::read(file, self.base)?,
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

    fn selected(&mut self, reference: &DataReference) -> Result<(Selection<'a>, DataSourceInfo)> {
        if selector_pending(&reference.selector) {
            return Err(invalid("original key is still required"));
        }
        let (data, source) = self.fetch(&reference.binding)?;
        let selection = data.select(&reference.selector)?;
        let info = selection.info(&source, &reference.binding, &reference.selector)?;
        Ok((selection, info))
    }

    pub(crate) fn numeric(&mut self, reference: &DataReference) -> Result<NumericValues> {
        self.vector(reference, |column, name, _| column.numeric_values(name))
    }

    pub(crate) fn category(&mut self, reference: &DataReference) -> Result<CategoryValues> {
        self.vector(reference, super::bindings::Column::category_values)
    }

    pub(crate) fn key_category(&mut self, reference: &DataReference) -> Result<CategoryValues> {
        // Result-address and opacity-selector keys never own display labels
        // in the plot. Their internal category projection is call-local.
        let (selection, info) = self.selected(reference)?;
        Self::convert_vector(
            reference,
            &selection,
            info,
            &mut super::bindings::KeyProjection::default(),
            super::bindings::Column::key_category,
        )
    }

    pub(crate) fn significance_targets(
        &mut self,
        reference: &DataReference,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceTarget]>,
        DataSourceInfo,
    )> {
        let (selection, info) = self.selected(reference)?;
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
        let (selection, info) = self.selected(reference)?;
        Ok((selection.value.column()?.significance_marks()?, info))
    }

    pub(crate) fn facet_cells(
        &mut self,
        reference: &DataReference,
    ) -> Result<(std::sync::Arc<[crate::layout::FacetCell]>, DataSourceInfo)> {
        let (selection, info) = self.selected(reference)?;
        Ok((
            selection
                .value
                .column()?
                .facet_cells(&mut super::bindings::KeyProjection::default())?,
            info,
        ))
    }

    pub(crate) fn boolean(&mut self, reference: &DataReference) -> Result<BooleanValues> {
        self.vector(reference, |column, name, _| column.boolean_values(name))
    }

    pub(crate) fn source_rows(&mut self, reference: &DataReference) -> Result<SourceRows> {
        self.vector(reference, |column, _, _| column.source_rows())
    }

    fn vector<T: CapturedValue>(
        &mut self,
        reference: &DataReference,
        convert: impl FnOnce(
            &super::bindings::Column,
            &str,
            &mut super::bindings::KeyProjection,
        ) -> Result<T>,
    ) -> Result<T> {
        let (selection, info) = self.selected(reference)?;
        Self::convert_vector(reference, &selection, info, &mut self.projection, convert)
    }

    fn convert_vector<T: CapturedValue>(
        reference: &DataReference,
        selection: &Selection<'a>,
        info: DataSourceInfo,
        projection: &mut super::bindings::KeyProjection,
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
        let field = selection
            .field()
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
        convert(column, &token, projection)?.retain(info, 1, field)
    }

    pub(crate) fn variables(&mut self, reference: &DataReference) -> Result<Vec<NumericValues>> {
        let (selection, mut info) = self.selected(reference)?;
        let (rows, fields) = selection.value.table_fields()?;
        // A whole, explicitly supplied rectangle has a genuine column axis
        // too. Record its original field identities, including unnamed ones.
        if reference.selector == BindingSelector::Whole {
            let keys = fields
                .iter()
                .map(|field| field.logical_key().cloned())
                .collect();
            let positions = (0..fields.len()).collect();
            info = DataSourceInfo::selected(
                info.reference().clone(),
                BindingSelector::Whole,
                keys,
                positions,
                vec![rows, fields.len()],
                vec![rows, fields.len()],
            )
            .named(reference.binding.clone());
        }
        let mut result = Vec::new();
        for (index, field) in fields.iter().enumerate() {
            let key = field.logical_key().cloned().unwrap_or_else(|| {
                RawKey::Integer(
                    info.selected_indices()
                        .map_or(index, |indices| indices[index])
                        .into(),
                )
            });
            let column = field.object().column()?;
            if column.len() != rows {
                return Err(invalid(
                    "selected variable is not aligned with its logical row axis",
                ));
            }
            let values = column
                .numeric_values(&if reference.verbatim_label
                    || !matches!(&key,RawKey::String(raw) if raw==field.name())
                        && field.logical_key().is_some()
                {
                    self.projection.token(&key, field.name())?
                } else {
                    field.name().to_owned()
                })?
                .with_source_slots(
                    info.clone(),
                    (0..rows).map(|row| row * fields.len() + index).collect(),
                )?
                .with_field_key(key, field.name());
            result.push(values);
        }
        Ok(result)
    }
}
