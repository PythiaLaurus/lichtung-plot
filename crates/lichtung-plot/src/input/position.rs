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
    physical: OnceLock<Arc<CategoryValues>>,
}

impl Positions {
    pub(crate) fn new(values: impl Into<AxisValues>) -> Self {
        Self {
            values: values.into(),
            levels: OnceLock::new(),
            physical: OnceLock::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    pub(crate) fn select(&self, slots: &[usize]) -> Result<Self> {
        Ok(Self::new(self.values.select_positions(slots)?))
    }

    pub(crate) fn values(&self) -> &AxisValues {
        &self.values
    }

    /// Only publish a complete lookup. A cancelled preparation must remain
    /// retryable; concurrent readers see the same immutable grouping keys.
    pub(crate) fn groups(&self, native: bool) -> Result<&CategoryValues> {
        if let AxisValues::Category(values) = &self.values {
            return Ok(values);
        }
        let physical =
            native && matches!(self.values, AxisValues::Instant(_) | AxisValues::Numeric(_));
        let levels = if physical {
            &self.physical
        } else {
            &self.levels
        };
        if let Some(values) = levels.get() {
            return Ok(values);
        }
        let projected = self.project(physical)?;
        let _ = levels.set(source_arc(projected)?);
        Ok(levels.get().expect("position levels published"))
    }

    pub(crate) fn axis(&self, native: bool) -> Result<AxisValues> {
        if native {
            Ok(self.values.clone())
        } else {
            Ok(self.groups(false)?.clone().into())
        }
    }

    fn project(&self, physical: bool) -> Result<CategoryValues> {
        let (source, field) = match &self.values {
            AxisValues::Category(values) => return Ok(values.clone()),
            AxisValues::Keys(keys) => return keys.to_categories(),
            AxisValues::Numeric(values) => (values.vector_source(), values.field_key()),
            AxisValues::Date(values) => (values.vector_source(), values.field_key()),
            AxisValues::Instant(values) => (values.vector_source(), values.field_key()),
            AxisValues::Duration(values) => (values.vector_source(), values.field_key()),
        };
        let mut representatives = std::collections::HashMap::new();
        let keys = crate::data::source::collect_source((0..self.values.len()).map(|row| {
            let Some(key) = self.values.position_key(row) else {
                return Ok(None);
            };
            if !physical || !matches!(&key, RawKey::Instant(_) | RawKey::Float(0.0)) {
                return Ok(Some(key));
            }
            let id = self.values.position_identity(&key)?;
            representatives
                .try_reserve(1)
                .map_err(|e| crate::Error::Data(format!("position lookup: {e}").into()))?;
            Ok(Some(representatives.entry(id).or_insert(key).clone()))
        }))?;
        let raw = RawKeyValues::nullable(self.values.raw_name(), keys)?
            .with_vector_source(source.clone());
        let mut groups = raw.to_categories()?;
        if let Some(field) = field {
            groups = groups.with_field_key(field.clone(), self.values.name());
        }
        Ok(groups)
    }
}

/// Resolve a dependent position in its owner's original units. The
/// conversion is only for joining: both source columns remain unchanged.
pub(crate) struct PositionLookup<'a> {
    host: &'a AxisValues,
    column: &'a AxisValues,
    native: bool,
    conversion: Option<crate::units::Converter>,
}

impl<'a> PositionLookup<'a> {
    pub(crate) fn new(
        host: &'a AxisValues,
        column: &'a AxisValues,
        native: bool,
        unit: Option<&crate::units::Unit>,
    ) -> Result<Self> {
        let target = unit.or_else(|| host.as_numeric()?.get_unit());
        let source = column.as_numeric().and_then(crate::NumericValues::get_unit);
        let conversion = match (source, target) {
            (Some(from), Some(to)) if !from.same_representation(to) => Some(from.converter_to(to)?),
            (Some(_), None) => {
                return Err(crate::Error::Data(
                    "dependent position has a unit but its parent positions have none".into(),
                ))
            }
            _ => None,
        };
        Ok(Self {
            host,
            column,
            native,
            conversion,
        })
    }

    pub(crate) fn identity(&self, key: &RawKey) -> Result<RawKey> {
        if self.native {
            self.host.position_identity(key)
        } else {
            Ok(key.clone())
        }
    }

    pub(crate) fn get(&self, row: usize) -> Result<RawKey> {
        let mut key = self.column.position_key(row).ok_or_else(|| {
            crate::Error::Data(
                format!(
                    "position {:?} contains null at source row {row}",
                    self.column.name()
                )
                .into(),
            )
        })?;
        if let (Some(map), RawKey::Float(x)) = (&self.conversion, &mut key) {
            *x = map.convert(*x)?;
        }
        self.identity(&key)
    }
}

impl AxisValues {
    pub(crate) fn select_positions(&self, slots: &[usize]) -> Result<Self> {
        Ok(match self {
            Self::Numeric(v) => Self::Numeric(v.select(slots)?),
            Self::Category(v) => Self::Category(v.select(slots)?),
            Self::Keys(v) => Self::Keys(v.select(slots)?),
            Self::Date(v) => Self::Date(v.select(slots)?),
            Self::Instant(v) => Self::Instant(v.select(slots)?),
            Self::Duration(v) => Self::Duration(v.select(slots)?),
        })
    }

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
