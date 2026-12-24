//! Physical axis values passed through a result table retain their native types.
use super::{StatField, StatFieldInfo};
use crate::{
    data::{AxisValues, DataPayload, DataValueType as Type, KeyValues},
    NumericValues, Result,
};

pub(super) fn declaration(field: StatField, column: Option<&AxisValues>) -> StatFieldInfo<()> {
    let kind = match column {
        None => Type::Axis,
        Some(AxisValues::Numeric(_)) => Type::Numeric,
        Some(AxisValues::Category(v)) => match v.key_values() {
            KeyValues::Strings(_) => Type::Category,
            KeyValues::Raw(_) => Type::RawKeys,
        },
        Some(AxisValues::Keys(_)) => Type::RawKeys,
        Some(AxisValues::Date(_)) => Type::Date,
        Some(AxisValues::Instant(_)) => Type::Instant,
        Some(AxisValues::Duration(_)) => Type::Duration,
    };
    StatFieldInfo::builtin(
        field,
        kind,
        column
            .and_then(AxisValues::as_numeric)
            .and_then(NumericValues::get_unit),
    )
}

pub(super) fn select(column: &AxisValues, slots: &[usize]) -> Result<DataPayload> {
    Ok(match column {
        AxisValues::Numeric(v) => DataPayload::Numeric(v.select(slots)?),
        AxisValues::Category(v) => match v.key_values() {
            KeyValues::Strings(_) => DataPayload::Category(v.select(slots)?),
            KeyValues::Raw(keys) => DataPayload::RawKeys(keys.select(slots)?),
        },
        AxisValues::Keys(v) => DataPayload::RawKeys(v.select(slots)?),
        AxisValues::Date(v) => DataPayload::Date(v.select(slots)?),
        AxisValues::Instant(v) => DataPayload::Instant(v.select(slots)?),
        AxisValues::Duration(v) => DataPayload::Duration(v.select(slots)?),
    })
}
