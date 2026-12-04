//! Canonical byte ordering of complete original keys, independent of renderer tokens.

use crate::data::{Date, IntervalClosed, RawKey, TimeZone};
use crate::Result;

fn append(bytes: &mut Vec<u8>, value: &[u8]) -> Result<()> {
    crate::data::source::reserve_source(bytes, value.len())?;
    bytes.extend_from_slice(value);
    Ok(())
}

fn append_field(bytes: &mut Vec<u8>, value: &[u8]) -> Result<()> {
    append(
        bytes,
        &u64::try_from(value.len())
            .expect("byte length")
            .to_le_bytes(),
    )?;
    append(bytes, value)
}

fn date_bytes(bytes: &mut Vec<u8>, date: Date) -> Result<()> {
    append(bytes, &date.year().to_le_bytes())?;
    append(bytes, &[date.month(), date.day()])
}

/// The leading tag distinguishes types; length-delimited children preserve
/// tuple boundaries and original endpoint identities. Strings sort in their
/// existing UTF-8 order, including when used as sampling units.
pub(crate) fn key_bytes(key: &RawKey) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    match key {
        RawKey::String(value) => {
            append(&mut bytes, &[0])?;
            append(&mut bytes, value.as_bytes())?;
        }
        RawKey::Integer(value) => {
            append(&mut bytes, &[1])?;
            append(&mut bytes, &[u8::from(value.is_negative())])?;
            append(&mut bytes, value.magnitude_be())?;
        }
        RawKey::Boolean(value) => {
            append(&mut bytes, &[2])?;
            append(&mut bytes, &[u8::from(*value)])?;
        }
        RawKey::Float(value) => {
            append(&mut bytes, &[3])?;
            append(&mut bytes, &value.to_bits().to_le_bytes())?;
        }
        RawKey::Tuple(values) => {
            append(&mut bytes, &[4])?;
            for value in values {
                append_field(&mut bytes, &key_bytes(value)?)?;
            }
        }
        RawKey::Date(value) => {
            append(&mut bytes, &[5])?;
            date_bytes(&mut bytes, *value)?;
        }
        RawKey::Instant(value) => {
            append(&mut bytes, &[6])?;
            append(&mut bytes, &value.unix_ns().to_le_bytes())?;
            match value.zone() {
                None => append(&mut bytes, &[0])?,
                Some(TimeZone::Iana(name)) => {
                    append(&mut bytes, &[1])?;
                    append_field(&mut bytes, name.as_bytes())?;
                }
                Some(TimeZone::FixedOffset(offset)) => {
                    append(&mut bytes, &[2])?;
                    append(&mut bytes, &offset.to_le_bytes())?;
                }
            }
            append(
                &mut bytes,
                &value.offset_seconds().unwrap_or(i32::MIN).to_le_bytes(),
            )?;
            append(&mut bytes, &[value.fold().unwrap_or(u8::MAX)])?;
        }
        RawKey::Duration(value) => {
            append(&mut bytes, &[7])?;
            append(&mut bytes, &value.nanoseconds().to_le_bytes())?;
        }
        RawKey::LocalTimestamp(value) => {
            append(&mut bytes, &[8])?;
            date_bytes(&mut bytes, value.date())?;
            append(&mut bytes, &[value.hour(), value.minute(), value.second()])?;
            append(&mut bytes, &value.nanos().to_le_bytes())?;
        }
        RawKey::Interval(value) => {
            append(&mut bytes, &[9])?;
            let closed = match value.closed() {
                IntervalClosed::Left => 0,
                IntervalClosed::Right => 1,
                IntervalClosed::Both => 2,
                IntervalClosed::Neither => 3,
            };
            append(&mut bytes, &[closed])?;
            append_field(&mut bytes, &key_bytes(value.left())?)?;
            append_field(&mut bytes, &key_bytes(value.right())?)?;
        }
        RawKey::Unavailable(value) => {
            append(&mut bytes, &[10])?;
            // This identity is stable only within its actual captured binding.
            append(&mut bytes, &value.identity().to_le_bytes())?;
        }
    }
    Ok(bytes)
}
