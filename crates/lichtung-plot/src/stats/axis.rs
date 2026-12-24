//! Physical axis values passed through a result table retain their native types.
use super::{StatField, StatFieldInfo};
use crate::{
    data::{AxisValues, DataPayload, DataValueType as Type, KeyValues, RawKey},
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

pub(super) fn position_key(x: &AxisValues, slot: usize) -> Option<RawKey> {
    match x {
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
pub(super) fn identity(x: &AxisValues, position: &RawKey) -> Result<RawKey> {
    Ok(match (x, position) {
        (AxisValues::Numeric(_), RawKey::Float(v)) if *v == 0. => RawKey::Float(0.),
        (AxisValues::Instant(_), RawKey::Instant(t)) => {
            RawKey::Instant(crate::data::Timestamp::from_unix_ns(t.unix_ns())?)
        }
        _ => position.clone(),
    })
}

pub(super) fn sort_positions<T>(
    x: &AxisValues,
    cells: &mut [T],
    key: impl Fn(&T) -> &RawKey,
) -> Result<()> {
    // Use exact time ticks, never floating-point display positions. Category
    // order follows the observed cells; no unobserved combinations are made.
    if !matches!(x, AxisValues::Category(_) | AxisValues::Keys(_)) {
        crate::data::source::sort_source_by(cells, |a, b| match (key(a), key(b)) {
            (RawKey::Float(a), RawKey::Float(b)) => a.total_cmp(b),
            (RawKey::Instant(a), RawKey::Instant(b)) => a.unix_ns().cmp(&b.unix_ns()),
            (RawKey::Duration(a), RawKey::Duration(b)) => a.nanoseconds().cmp(&b.nanoseconds()),
            (RawKey::Date(a), RawKey::Date(b)) => a.days_since_epoch().cmp(&b.days_since_epoch()),
            _ => unreachable!("one axis type"),
        })?;
    }
    Ok(())
}
