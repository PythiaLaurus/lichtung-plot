//! A position used to group observations and to locate marks. The authored
//! axis is never replaced by labels, even on an evenly spaced category axis.
use super::AxisValues;
use crate::{
    data::{source::source_arc, RawKey, RawKeyValues},
    CategoryValues, Result,
};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
pub(crate) struct Positions {
    values: AxisValues,
    levels: OnceLock<Arc<CategoryValues>>,
}

impl Positions {
    pub(crate) fn new(values: impl Into<AxisValues>) -> Self {
        Self {
            values: values.into(),
            levels: OnceLock::new(),
        }
    }

    pub(crate) fn values(&self) -> &AxisValues {
        &self.values
    }

    /// Only publish a complete lookup. A cancelled preparation must remain
    /// retryable; concurrent readers see the same immutable grouping keys.
    pub(crate) fn groups(&self) -> Result<&CategoryValues> {
        if let AxisValues::Category(values) = &self.values {
            return Ok(values);
        }
        if let Some(values) = self.levels.get() {
            return Ok(values);
        }
        let projected = self.project()?;
        let _ = self.levels.set(source_arc(projected)?);
        Ok(self.levels.get().expect("position levels published"))
    }

    fn project(&self) -> Result<CategoryValues> {
        let (source, field) = match &self.values {
            AxisValues::Category(values) => return Ok(values.clone()),
            AxisValues::Keys(keys) => return keys.to_categories(),
            AxisValues::Numeric(values) => (values.vector_source(), values.field_key()),
            AxisValues::Date(values) => (values.vector_source(), values.field_key()),
            AxisValues::Instant(values) => (values.vector_source(), values.field_key()),
            AxisValues::Duration(values) => (values.vector_source(), values.field_key()),
        };
        let raw = RawKeyValues::nullable(
            self.values.raw_name(),
            (0..self.values.len()).map(|row| self.values.position_key(row)),
        )?
        .with_vector_source(source.clone());
        let mut groups = raw.to_categories()?;
        if let Some(field) = field {
            groups = groups.with_field_key(field.clone(), self.values.name());
        }
        Ok(groups)
    }
}

impl AxisValues {
    pub(crate) fn position_key(&self, slot: usize) -> Option<RawKey> {
        match self {
            AxisValues::Numeric(v) => v.get(slot).flatten().map(RawKey::Float),
            AxisValues::Date(v) => v.get(slot).flatten().map(RawKey::Date),
            AxisValues::Instant(v) => v.get(slot).flatten().cloned().map(RawKey::Instant),
            AxisValues::Duration(v) => v.get(slot).flatten().map(RawKey::Duration),
            AxisValues::Category(v) => v.key_at(slot),
            AxisValues::Keys(v) => v.get(slot).flatten().cloned(),
        }
    }

    // Position equality follows the physical coordinate, while the original
    // representative (signed zero and zone included) remains visible to users.
    pub(crate) fn position_identity(&self, position: &RawKey) -> Result<RawKey> {
        Ok(match (self, position) {
            (AxisValues::Numeric(_), RawKey::Float(v)) if *v == 0. => RawKey::Float(0.),
            (AxisValues::Instant(_), RawKey::Instant(t)) => {
                RawKey::Instant(crate::data::Timestamp::from_unix_ns(t.unix_ns())?)
            }
            _ => position.clone(),
        })
    }
}
