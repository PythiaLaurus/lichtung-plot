//! Original estimate availability and the declaration that produced it.

use std::sync::Arc;

use super::{
    source::collect_source, DataSourceInfo, EstimateStatus, PanelRows, RawKey, VectorSource,
};
use crate::{BooleanValues, CategoryValues, Error, Result};

/// Explicit estimate availability, together with its original input and mapping.
#[derive(Debug, Clone)]
pub struct EstimateStatusBinding {
    statuses: Arc<[EstimateStatus]>,
    source: StatusSource,
}

#[derive(Debug, Clone)]
enum StatusSource {
    Direct {
        source: VectorSource,
        field: Option<Arc<RawKey>>,
    },
    Boolean(BooleanValues),
    Category {
        values: CategoryValues,
        mapping: Arc<[(String, EstimateStatus)]>,
    },
}

impl EstimateStatusBinding {
    pub(crate) fn from_status_names(values: &CategoryValues) -> Result<Self> {
        let statuses = super::source::collect_source(values.iter().enumerate().map(
            |(slot, value)| match value {
                Some("estimated") => Ok(EstimateStatus::Estimated),
                Some("not_estimable") => Ok(EstimateStatus::NotEstimable),
                _ => Err(Error::Data(
                    format!("invalid or missing estimate status at slot {slot}").into(),
                )),
            },
        ))?;
        Ok(Self {
            statuses: statuses.into(),
            source: StatusSource::Direct {
                source: values.vector_source().clone(),
                field: values.field_key().cloned().map(Arc::new),
            },
        })
    }
    /// Capture explicitly supplied typed statuses.
    pub fn new(statuses: impl IntoIterator<Item = EstimateStatus>) -> Self {
        let statuses: Arc<[_]> = statuses.into_iter().collect();
        let source = StatusSource::Direct {
            source: VectorSource::direct(statuses.len()),
            field: None,
        };
        Self { statuses, source }
    }

    /// Map true to Estimated and false to NotEstimable, preserving the original Boolean input.
    pub fn boolean(values: BooleanValues) -> Result<Self> {
        let statuses = super::source::collect_source(values.iter().enumerate().map(
            |(slot, value)| match value {
                Some(true) => Ok(EstimateStatus::Estimated),
                Some(false) => Ok(EstimateStatus::NotEstimable),
                None => Err(Error::Data(
                    format!("missing Boolean at slot {slot}").into(),
                )),
            },
        ))?;
        Ok(Self {
            statuses: statuses.into(),
            source: StatusSource::Boolean(values),
        })
    }

    /// Map the exact supplied categories with the original ordered declaration.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the owning category input retains its exact original projection"
    )]
    pub fn categorical<S: AsRef<str>>(
        values: CategoryValues,
        mapping: impl IntoIterator<Item = (S, EstimateStatus)>,
    ) -> Result<Self> {
        let values = match values.key_values() {
            super::KeyValues::Strings(values) => values,
            super::KeyValues::Raw(_) => {
                return Err(Error::Data(
                    "estimate status mapping requires string category keys".into(),
                ))
            }
        };
        let mapping =
            super::source::collect_source(mapping.into_iter().map(|(key, status)| {
                Ok((super::source::copy_source_string(key.as_ref())?, status))
            }))?;
        let statuses =
            super::source::collect_source(values.iter().enumerate().map(|(slot, value)| {
                let key = value.ok_or_else(|| {
                    Error::Data(format!("missing category at slot {slot}").into())
                })?;
                let mut matches = mapping.iter().filter(|(raw, _)| raw == key);
                let status = matches
                    .next()
                    .ok_or_else(|| {
                        Error::Data(format!("unmapped category {key:?} at slot {slot}").into())
                    })?
                    .1;
                if matches.next().is_some() {
                    return Err(Error::Data(format!("duplicate mapping for {key:?}").into()));
                }
                Ok(status)
            }))?;
        Ok(Self {
            statuses: statuses.into(),
            source: StatusSource::Category {
                values,
                mapping: mapping.into(),
            },
        })
    }

    /// Actual mapped or explicitly supplied statuses in original observation order.
    pub fn statuses(&self) -> &[EstimateStatus] {
        &self.statuses
    }

    /// The original Boolean input, when used.
    pub const fn get_boolean(&self) -> Option<&BooleanValues> {
        match &self.source {
            StatusSource::Boolean(values) => Some(values),
            _ => None,
        }
    }

    /// The original categorical input and complete ordered mapping, when used.
    pub fn get_categorical(&self) -> Option<(&CategoryValues, &[(String, EstimateStatus)])> {
        match &self.source {
            StatusSource::Category { values, mapping } => Some((values, mapping)),
            _ => None,
        }
    }

    pub(crate) fn shared_statuses(&self) -> Arc<[EstimateStatus]> {
        self.statuses.clone()
    }

    pub(crate) fn vector_source(&self) -> &VectorSource {
        match &self.source {
            StatusSource::Direct { source, .. } => source,
            StatusSource::Boolean(values) => values.vector_source(),
            StatusSource::Category { values, .. } => values.vector_source(),
        }
    }

    /// Actual captured source of this declaration.
    pub fn get_source(&self) -> &DataSourceInfo {
        self.vector_source().info()
    }

    /// Aligned observation slot before panel selection.
    pub fn row_slot(&self, index: usize) -> Option<usize> {
        self.vector_source().panel()?.slots.get(index).copied()
    }

    /// Original slot in the source of the availability declaration.
    #[doc(hidden)]
    pub fn source_slot(&self, index: usize) -> Option<usize> {
        (index < self.statuses.len()).then(|| self.vector_source().slot(index))
    }

    pub(crate) fn field(&self) -> (Option<&RawKey>, &str) {
        match &self.source {
            StatusSource::Direct { field, .. } => (field.as_deref(), "estimate_status"),
            StatusSource::Boolean(v) => (v.field_key(), v.name()),
            StatusSource::Category { values, .. } => (values.field_key(), values.original_name()),
        }
    }

    pub(crate) fn binding_type(&self) -> crate::recipe::BindingValueType {
        use crate::recipe::BindingValueType as Type;
        match self.source {
            StatusSource::Direct { .. } => Type::EstimateStatus,
            StatusSource::Boolean(_) => Type::Boolean,
            StatusSource::Category { .. } => Type::Category,
        }
    }

    pub(crate) fn with_field_key(mut self, key: RawKey) -> Self {
        match &mut self.source {
            StatusSource::Direct { field, .. } => *field = Some(Arc::new(key)),
            StatusSource::Boolean(v) => *v = v.clone().with_field_key(key, v.name()),
            StatusSource::Category { values, .. } => {
                *values = values.clone().with_field_key(key, values.original_name());
            }
        }
        self
    }

    pub(super) fn project(&self, indices: &[usize], rows: &Arc<PanelRows>) -> Result<Self> {
        let source = match &self.source {
            StatusSource::Direct { source, field } => {
                let mut source = source.select(indices)?;
                source.bind_panel(rows);
                StatusSource::Direct {
                    source,
                    field: field.clone(),
                }
            }
            StatusSource::Boolean(values) => {
                let mut v = values.select(indices)?;
                v.bind_panel(rows);
                StatusSource::Boolean(v)
            }
            StatusSource::Category { values, mapping } => {
                let mut values = values.select(indices)?;
                values.bind_panel(rows);
                StatusSource::Category {
                    values,
                    mapping: mapping.clone(),
                }
            }
        };
        let statuses = collect_source(indices.iter().map(|&i| Ok(self.statuses[i])))?;
        Ok(Self {
            statuses: statuses.into(),
            source,
        })
    }
}

impl super::CapturedValue for EstimateStatusBinding {
    fn len(&self) -> usize {
        self.statuses.len()
    }

    fn row_scoped(mut self) -> Self {
        self.source = match self.source {
            StatusSource::Direct { mut source, field } => {
                source.mark_rows();
                StatusSource::Direct { source, field }
            }
            StatusSource::Boolean(v) => StatusSource::Boolean(v.row_scoped()),
            StatusSource::Category { values, mapping } => StatusSource::Category {
                values: values.row_scoped(),
                mapping,
            },
        };
        self
    }

    fn retain(
        mut self,
        info: DataSourceInfo,
        copies: usize,
        field: Option<(RawKey, String)>,
    ) -> Result<Self> {
        self.source = match self.source {
            StatusSource::Direct { field: old, .. } => StatusSource::Direct {
                source: VectorSource::repeated(info, copies, self.statuses.len())?,
                field: field.map(|(key, _)| Arc::new(key)).or(old),
            },
            StatusSource::Boolean(v) => StatusSource::Boolean(v.retain(info, copies, field)?),
            StatusSource::Category { values, mapping } => StatusSource::Category {
                values: values.retain(info, copies, field)?,
                mapping,
            },
        };
        Ok(self)
    }

    fn repeat_rows(mut self, copies: usize) -> Result<Self> {
        if copies == 1 {
            return Ok(self.row_scoped());
        }
        self.statuses = super::binding::repeat_source_values(&self.statuses, copies)?;
        self.source = match self.source {
            StatusSource::Direct { source, field } => StatusSource::Direct {
                source: VectorSource::repeated(source.info().clone(), copies, self.statuses.len())?,
                field,
            },
            StatusSource::Boolean(v) => StatusSource::Boolean(v.repeat_rows(copies)?),
            StatusSource::Category { values, mapping } => StatusSource::Category {
                values: values.repeat_rows(copies)?,
                mapping,
            },
        };
        Ok(self)
    }
}
