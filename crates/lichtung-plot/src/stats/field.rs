//! Immutable declarations shared by a statistical producer and its consumers.

use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use crate::{
    data::{DataPayload, DataValueType, InstanceId},
    units::{IntoUnit, Unit},
    Error, Result,
};

use super::StatField;

/// An author-defined output. Only the declaring field can address this column.
#[derive(Debug, Clone)]
pub struct CustomField(Arc<Declaration>);

#[derive(Debug)]
struct Declaration {
    id: InstanceId,
    name: String,
    kind: DataValueType,
    unit: Option<Unit>,
}

impl PartialEq for CustomField {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for CustomField {}

impl Hash for CustomField {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.id.hash(state);
    }
}

impl CustomField {
    pub(super) fn name(&self) -> &str {
        &self.0.name
    }

    pub(super) fn kind(&self) -> DataValueType {
        self.0.kind
    }

    pub(super) fn unit(&self) -> Option<&Unit> {
        self.0.unit.as_ref()
    }

    pub(super) fn bind(&self, payload: DataPayload) -> Result<DataPayload> {
        if payload.value_type() != self.kind() {
            return Err(Error::Data(
                format!(
                    "statistical field {} expects {}, received {}",
                    self.name(),
                    self.kind().as_str(),
                    payload.value_type().as_str()
                )
                .into(),
            ));
        }
        if let DataPayload::Numeric(values) = payload {
            let values = match (self.unit(), values.get_unit()) {
                (Some(unit), Some(_)) => values.converted(unit)?,
                (Some(unit), None) => values.unit(unit)?,
                (None, Some(_)) => {
                    return Err(Error::Data(
                        format!(
                            "statistical field {} needs a declared output unit",
                            self.name()
                        )
                        .into(),
                    ))
                }
                (None, None) => values,
            };
            return Ok(DataPayload::Numeric(values));
        }
        Ok(payload)
    }
}

macro_rules! declare {
    ($($method:ident => $kind:ident),+ $(,)?) => {$(
        #[doc = concat!("Declare an independent `",stringify!($kind),"` output field.")]
        pub fn $method(name: impl Into<String>) -> Result<Self> {
            Self::declare(name.into(),DataValueType::$kind,None)
        }
    )+};
}

impl StatField {
    declare!(
        numeric => Numeric, integer => Integer, category => Category, boolean => Boolean,
        raw_keys => RawKeys, date => Date, instant => Instant, duration => Duration,
    );

    fn declare(name: String, kind: DataValueType, unit: Option<Unit>) -> Result<Self> {
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            return Err(Error::Data(
                "statistical output requires a nonempty name without control characters".into(),
            ));
        }
        Ok(Self::Custom(CustomField(crate::data::source::source_arc(
            Declaration {
                id: InstanceId::new(),
                name,
                kind,
                unit,
            },
        )?)))
    }

    /// Declare the physical unit of a numeric output, creating a new field identity.
    pub fn unit(self, unit: impl IntoUnit) -> Result<Self> {
        let declaration = self.custom()?;
        if declaration.kind() != DataValueType::Numeric {
            return Err(Error::Data(
                "only numeric statistical outputs accept units".into(),
            ));
        }
        Self::declare(
            crate::data::source::copy_source_string(declaration.name())?,
            declaration.kind(),
            Some(unit.into_unit()?),
        )
    }

    pub(super) fn custom(&self) -> Result<&CustomField> {
        match self {
            Self::Custom(field) => Ok(field),
            _ => Err(Error::Data(
                "custom outputs require author-defined fields".into(),
            )),
        }
    }
}

impl From<&StatField> for StatField {
    fn from(value: &StatField) -> Self {
        value.clone()
    }
}
