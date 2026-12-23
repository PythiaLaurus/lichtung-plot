//! Original observation text, before any display syntax is imported.
use super::{source::collect_source, DataSourceInfo, VectorSource};
use crate::{CategoryValues, Result, Text};
use std::sync::Arc;

/// Immutable nullable native text declarations in source order.
#[derive(Debug, Clone)]
pub struct TextValues {
    name: Arc<str>,
    values: Arc<[Option<Text>]>,
    field: Option<Arc<super::RawKey>>,
    pub(crate) source: VectorSource,
}

impl TryFrom<&CategoryValues> for TextValues {
    type Error = crate::Error;

    /// Capture literal strings in their original slots and retain validity,
    /// selection and field identity. A categorical alias is not a text source.
    fn try_from(values: &CategoryValues) -> Result<Self> {
        if !matches!(values.key_values(), super::KeyValues::Strings(_)) {
            return Err(crate::Error::Data(
                "literal text requires string values".into(),
            ));
        }
        let mut result = Self::capture(
            values.original_name().into(),
            values.iter().map(|value| {
                value
                    .map(|s| super::source::copy_source_string(s).map(Text::new))
                    .transpose()
            }),
        )?;
        result.field = values.field_key().cloned().map(Arc::new);
        result.source = values.vector_source().clone();
        Ok(result)
    }
}

impl TextValues {
    pub(crate) fn expand_rows(mut self, copies: usize) -> Result<Self> {
        self.values = super::binding::repeat_source_values(&self.values, copies)?;
        Ok(self)
    }

    /// Capture an ordered sequence of native declarations.
    pub fn new(name: impl Into<String>, values: impl IntoIterator<Item = Text>) -> Result<Self> {
        Self::nullable(name, values.into_iter().map(Some))
    }

    /// Capture native declarations including missing slots.
    pub fn nullable(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<Text>>,
    ) -> Result<Self> {
        Self::capture(name.into(), values.into_iter().map(Ok))
    }

    pub(crate) fn capture(
        name: String,
        values: impl Iterator<Item = Result<Option<Text>>>,
    ) -> Result<Self> {
        let values = collect_source(values)?;
        Ok(Self {
            name: Arc::from(name),
            field: None,
            source: VectorSource::direct_nullable(values.len(), values.iter().any(Option::is_none)),
            values: values.into(),
        })
    }

    /// Name of the supplied field.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Original length including missing slots.
    pub fn len(&self) -> usize {
        self.values.len()
    }
    /// Whether the vector has zero slots.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    /// Original slot, distinguishing an absent declaration from an invalid index.
    pub fn get(&self, index: usize) -> Option<Option<&Text>> {
        self.values.get(index).map(Option::as_ref)
    }
    /// Iterate original slots in logical order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<&Text>> + DoubleEndedIterator {
        self.values.iter().map(Option::as_ref)
    }
    /// Original validity, including present empty text.
    pub fn is_valid(&self, index: usize) -> Option<bool> {
        self.values.get(index).map(Option::is_some)
    }

    /// Attach the original source selection at binding.
    #[doc(hidden)]
    pub fn with_source(self, source: DataSourceInfo) -> Result<Self> {
        self.with_repeated_source(source, 1)
    }

    /// Original field key, when captured from a keyed data source.
    #[doc(hidden)]
    pub fn field_key(&self) -> Option<&super::RawKey> {
        self.field.as_deref()
    }

    /// Original capture, including the logical selection.
    #[doc(hidden)]
    pub fn get_source(&self) -> &DataSourceInfo {
        self.source.info()
    }

    /// Original source slot of a selected text declaration.
    #[doc(hidden)]
    pub fn source_slot(&self, index: usize) -> Option<usize> {
        (index < self.len()).then(|| self.source.slot(index))
    }

    pub(crate) fn with_value_name(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    pub(crate) fn project(&self, indices: &[usize], rows: &Arc<super::PanelRows>) -> Result<Self> {
        let mut selected = self.select(indices)?;
        selected.bind_panel(rows);
        Ok(selected)
    }

    pub(crate) fn select(&self, indices: &[usize]) -> Result<Self> {
        let values = collect_source(
            indices
                .iter()
                .map(|&i| self.values[i].as_ref().map(Text::try_copy).transpose()),
        )?;
        Ok(Self {
            values: values.into(),
            source: self.source.select(indices)?,
            ..self.clone()
        })
    }

    pub(crate) fn with_field_key(mut self, field: super::RawKey, name: String) -> Self {
        self.field = Some(Arc::new(field));
        self.name = name.into();
        self
    }

    pub(super) fn with_row_scope(mut self) -> Self {
        self.source.mark_rows();
        self
    }

    pub(super) fn with_repeated_source(
        mut self,
        source: DataSourceInfo,
        copies: usize,
    ) -> Result<Self> {
        self.source = VectorSource::repeated(source, copies, self.len())?.with_original_validity(
            self.len(),
            self.values.iter().any(Option::is_none),
            |i| self.values[i].is_some(),
        )?;
        Ok(self)
    }
}

/// Reusable original input for per-observation display labels.
#[derive(Clone, Debug)]
pub enum LabelValues {
    /// String column, optionally imported under an explicit syntax.
    Strings(CategoryValues),
    /// Typed declarations whose syntax is already known.
    Text(TextValues),
}

/// A string or native text column, or an ordered iterator of (possibly
/// nullable) owned or borrowed strings or text declarations.
pub trait IntoLabelValues {
    /// Capture original slots without parsing any display syntax.
    fn into_label_values(self) -> Result<LabelValues>;
}
impl IntoLabelValues for LabelValues {
    fn into_label_values(self) -> Result<LabelValues> {
        Ok(self)
    }
}
impl IntoLabelValues for CategoryValues {
    fn into_label_values(self) -> Result<LabelValues> {
        Ok(LabelValues::Strings(self))
    }
}
impl IntoLabelValues for TextValues {
    fn into_label_values(self) -> Result<LabelValues> {
        Ok(LabelValues::Text(self))
    }
}
impl IntoLabelValues for &LabelValues {
    fn into_label_values(self) -> Result<LabelValues> {
        Ok(self.clone())
    }
}
impl IntoLabelValues for &CategoryValues {
    fn into_label_values(self) -> Result<LabelValues> {
        self.clone().into_label_values()
    }
}
impl IntoLabelValues for &TextValues {
    fn into_label_values(self) -> Result<LabelValues> {
        self.clone().into_label_values()
    }
}

trait Column: Sized {
    fn capture(values: impl Iterator<Item = Option<Self>>) -> Result<LabelValues>;
}
impl Column for Text {
    fn capture(values: impl Iterator<Item = Option<Self>>) -> Result<LabelValues> {
        TextValues::nullable("labels", values)?.into_label_values()
    }
}
impl Column for String {
    fn capture(values: impl Iterator<Item = Option<Self>>) -> Result<LabelValues> {
        CategoryValues::nullable("labels", values)?.into_label_values()
    }
}

trait Item {
    type Value: Column;
    fn value(self) -> Option<Self::Value>;
}
impl Item for Text {
    type Value = Text;
    fn value(self) -> Option<Text> {
        Some(self)
    }
}
impl Item for String {
    type Value = String;
    fn value(self) -> Option<String> {
        Some(self)
    }
}
impl Item for &str {
    type Value = String;
    fn value(self) -> Option<String> {
        Some(self.to_owned())
    }
}
impl<T: Item + Clone> Item for &T {
    type Value = T::Value;
    fn value(self) -> Option<Self::Value> {
        self.clone().value()
    }
}
impl<T: Item> Item for Option<T> {
    type Value = T::Value;
    fn value(self) -> Option<Self::Value> {
        self.and_then(Item::value)
    }
}

impl<I: IntoIterator> IntoLabelValues for I
where
    I::Item: Item,
{
    fn into_label_values(self) -> Result<LabelValues> {
        Column::capture(self.into_iter().map(Item::value))
    }
}
