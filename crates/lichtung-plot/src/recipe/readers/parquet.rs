use chrono::{Datelike, Timelike};
use std::path::Path;

use arrow_array::{
    types, Array, BooleanArray, Date32Array, Date64Array, DictionaryArray,
    DurationMicrosecondArray, DurationMillisecondArray, DurationNanosecondArray,
    DurationSecondArray, Float16Array, Float32Array, Float64Array, Int16Array, Int32Array,
    Int64Array, Int8Array, LargeStringArray, StringArray, StringViewArray,
    TimestampMicrosecondArray, TimestampMillisecondArray, TimestampNanosecondArray,
    TimestampSecondArray, UInt16Array, UInt32Array, UInt64Array, UInt8Array,
};
use arrow_schema::{DataType, TimeUnit};
use parquet::arrow::{
    arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReaderBuilder},
    ProjectionMask,
};

use crate::{
    data::{Date, Duration, RawKey, RawKeyValues, TimeZone, Timestamp},
    Result,
};

use super::super::{
    bindings::{BindingField, BindingObject},
    codec::invalid,
};

pub(super) fn read<'a>(path: &Path) -> Result<BindingObject<'a>> {
    // Each adopted file is sealed once. All selected projections are read
    // from the same bytes and reuse the metadata instead of reopening it.
    let data = bytes::Bytes::from(std::fs::read(path)?);
    let metadata = ArrowReaderMetadata::load(&data, ArrowReaderOptions::new())
        .map_err(|error| parquet_error(&error))?;
    let rows = usize::try_from(metadata.metadata().file_metadata().num_rows())
        .map_err(|_| invalid("Parquet row count exceeds native index range"))?;
    let mut fields = Vec::new();
    for (index, field) in metadata.schema().fields().iter().enumerate() {
        let name = field.name().clone();
        let numeric = matches!(
            field.data_type(),
            DataType::Int8
                | DataType::Int16
                | DataType::Int32
                | DataType::Int64
                | DataType::UInt8
                | DataType::UInt16
                | DataType::UInt32
                | DataType::UInt64
                | DataType::Float16
                | DataType::Float32
                | DataType::Float64
        );
        let dtype = match field.data_type() {
            _ if numeric => super::super::bindings::BindingColumnType::Numeric,
            DataType::Boolean => super::super::bindings::BindingColumnType::Boolean,
            DataType::Utf8
            | DataType::LargeUtf8
            | DataType::Utf8View
            | DataType::Dictionary(..) => super::super::bindings::BindingColumnType::Category,
            DataType::Null => super::super::bindings::BindingColumnType::Null,
            _ => super::super::bindings::BindingColumnType::Keys,
        };
        let column = BindingObject::deferred({
            let data = data.clone();
            let metadata = metadata.clone();
            let name = name.clone();
            move || {
                let builder = ParquetRecordBatchReaderBuilder::new_with_metadata(
                    data.clone(),
                    metadata.clone(),
                );
                let mask = ProjectionMask::roots(builder.parquet_schema(), [index]);
                let reader = builder
                    .with_projection(mask)
                    .build()
                    .map_err(|error| parquet_error(&error))?;
                let mut values = Vec::new();
                crate::data::source::reserve_source(&mut values, rows)?;
                for batch in reader {
                    crate::operation::checkpoint()?;
                    let batch = batch.map_err(|error| invalid(format!("Parquet: {error}")))?;
                    let column = batch.column(0);
                    for index in 0..column.len() {
                        crate::operation::check()?;
                        values.push(raw(column.as_ref(), index)?);
                    }
                }
                let values = RawKeyValues::nullable(&name, values)?;
                Ok(BindingObject::typed_keys(values, dtype))
            }
        });
        fields.push(BindingField::new(
            Some(RawKey::from(&name)),
            name,
            numeric,
            column,
        ));
    }
    Ok(BindingObject::table(rows, fields))
}

fn parquet_error(error: &parquet::errors::ParquetError) -> crate::Error {
    invalid(format!("Parquet: {error}"))
}

fn typed<T: 'static>(array: &dyn Array) -> Result<&T> {
    array
        .as_any()
        .downcast_ref()
        .ok_or_else(|| invalid("Parquet array does not match its actual logical type"))
}

fn raw(array: &dyn Array, index: usize) -> Result<Option<RawKey>> {
    if array.is_null(index) {
        return Ok(None);
    }
    macro_rules! value {
        ($type:ty) => {
            typed::<$type>(array)?.value(index)
        };
    }
    macro_rules! integer {
        ($type:ty) => {
            RawKey::Integer(value!($type).into())
        };
    }
    macro_rules! dictionary {
        ($type:ty) => {{
            let array = typed::<DictionaryArray<$type>>(array)?;
            let key = array
                .key(index)
                .ok_or_else(|| invalid("missing dictionary key"))?;
            return raw(array.values().as_ref(), key);
        }};
    }
    let key = match array.data_type() {
        DataType::Int8 => integer!(Int8Array),
        DataType::Int16 => integer!(Int16Array),
        DataType::Int32 => integer!(Int32Array),
        DataType::Int64 => integer!(Int64Array),
        DataType::UInt8 => integer!(UInt8Array),
        DataType::UInt16 => integer!(UInt16Array),
        DataType::UInt32 => integer!(UInt32Array),
        DataType::UInt64 => integer!(UInt64Array),
        DataType::Float16 => RawKey::Float(f64::from(value!(Float16Array))),
        DataType::Float32 => RawKey::Float(f64::from(value!(Float32Array))),
        DataType::Float64 => RawKey::Float(value!(Float64Array)),
        DataType::Boolean => RawKey::Boolean(value!(BooleanArray)),
        DataType::Utf8 => RawKey::String(value!(StringArray).to_owned()),
        DataType::LargeUtf8 => RawKey::String(value!(LargeStringArray).to_owned()),
        DataType::Utf8View => RawKey::String(value!(StringViewArray).to_owned()),
        DataType::Date32 => RawKey::Date(date(i64::from(value!(Date32Array)))?),
        DataType::Date64 => {
            let millis = value!(Date64Array);
            if millis % 86_400_000 != 0 {
                return Err(invalid("Date64 is not an exact calendar day"));
            }
            RawKey::Date(date(millis / 86_400_000)?)
        }
        DataType::Timestamp(unit, zone) => {
            let value = match unit {
                TimeUnit::Second => value!(TimestampSecondArray),
                TimeUnit::Millisecond => value!(TimestampMillisecondArray),
                TimeUnit::Microsecond => value!(TimestampMicrosecondArray),
                TimeUnit::Nanosecond => value!(TimestampNanosecondArray),
            };
            timestamp(value, multiplier(*unit), zone.as_deref())?
        }
        DataType::Duration(unit) => {
            let value = match unit {
                TimeUnit::Second => value!(DurationSecondArray),
                TimeUnit::Millisecond => value!(DurationMillisecondArray),
                TimeUnit::Microsecond => value!(DurationMicrosecondArray),
                TimeUnit::Nanosecond => value!(DurationNanosecondArray),
            };
            RawKey::Duration(Duration::from_nanos(i128::from(value) * multiplier(*unit)))
        }
        DataType::Dictionary(key, _) => match key.as_ref() {
            DataType::Int8 => dictionary!(types::Int8Type),
            DataType::Int16 => dictionary!(types::Int16Type),
            DataType::Int32 => dictionary!(types::Int32Type),
            DataType::Int64 => dictionary!(types::Int64Type),
            DataType::UInt8 => dictionary!(types::UInt8Type),
            DataType::UInt16 => dictionary!(types::UInt16Type),
            DataType::UInt32 => dictionary!(types::UInt32Type),
            DataType::UInt64 => dictionary!(types::UInt64Type),
            _ => return Err(invalid("unsupported Parquet dictionary index type")),
        },
        kind => {
            return Err(invalid(format!(
                "unsupported selected Parquet logical dtype {kind:?}"
            )))
        }
    };
    Ok(Some(key))
}

fn date(days: i64) -> Result<Date> {
    let epoch = chrono::NaiveDate::from_ymd_opt(1970, 1, 1).expect("epoch");
    let days =
        chrono::TimeDelta::try_days(days).ok_or_else(|| invalid("calendar day out of range"))?;
    let date = epoch
        .checked_add_signed(days)
        .ok_or_else(|| invalid("calendar day out of range"))?;
    Date::new(
        date.year(),
        u8::try_from(date.month()).expect("month"),
        u8::try_from(date.day()).expect("day"),
    )
}

fn multiplier(unit: TimeUnit) -> i128 {
    match unit {
        TimeUnit::Second => 1_000_000_000,
        TimeUnit::Millisecond => 1_000_000,
        TimeUnit::Microsecond => 1_000,
        TimeUnit::Nanosecond => 1,
    }
}

fn timestamp(value: i64, multiplier: i128, zone: Option<&str>) -> Result<RawKey> {
    let nanos = i128::from(value) * multiplier;
    let seconds = i64::try_from(nanos.div_euclid(1_000_000_000))
        .map_err(|_| invalid("timestamp exceeds native range"))?;
    let remainder = u32::try_from(nanos.rem_euclid(1_000_000_000)).expect("nanosecond");
    if let Some(zone) = zone {
        let zone = if let Ok(offset) = zone.parse::<chrono::FixedOffset>() {
            TimeZone::FixedOffset(offset.local_minus_utc())
        } else {
            TimeZone::Iana(zone.to_owned())
        };
        let offset = if let TimeZone::FixedOffset(offset) = zone {
            Some(offset)
        } else {
            None
        };
        return Timestamp::new(seconds, remainder, Some(zone), offset, None).map(RawKey::Instant);
    }
    // Arrow's timezone-free timestamp has no actual UTC interpretation.
    let time = chrono::DateTime::from_timestamp(seconds, remainder)
        .ok_or_else(|| invalid("local timestamp out of range"))?;
    crate::data::LocalTimestamp::new(
        Date::new(
            time.year(),
            u8::try_from(time.month()).expect("month"),
            u8::try_from(time.day()).expect("day"),
        )?,
        u8::try_from(time.hour()).expect("hour"),
        u8::try_from(time.minute()).expect("minute"),
        u8::try_from(time.second()).expect("second"),
        remainder,
    )
    .map(RawKey::LocalTimestamp)
}
