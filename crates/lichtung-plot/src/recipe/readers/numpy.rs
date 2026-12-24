use std::{
    cell::RefCell,
    io::{BufReader, Read},
    path::Path,
    rc::Rc,
};

use npyz::{DType, NpyFile, Order, TimeUnits, TypeChar};

use crate::{
    data::{Date, RawKey, RawKeyValues},
    Result,
};

use super::{
    super::{bindings::BindingObject, codec::invalid},
    text::rectangle,
};

pub(super) fn npy<'a>(reader: impl Read) -> Result<BindingObject<'a>> {
    let npy = NpyFile::new(reader)?;
    let dtype = npy.dtype();
    let DType::Plain(kind) = dtype else {
        return Err(invalid(
            "structured NumPy dtype is not an admitted value array",
        ));
    };
    let shape = npy
        .shape()
        .iter()
        .map(|&extent| {
            usize::try_from(extent).map_err(|_| invalid("NumPy extent exceeds native shape range"))
        })
        .collect::<Result<Vec<_>>>()?;
    let count = shape
        .iter()
        .try_fold(1usize, |count, &axis| count.checked_mul(axis))
        .ok_or_else(|| invalid("NumPy shape exceeds native element count"))?;
    let fortran = npy.order() == Order::Fortran;
    if let [height, width, channels] = shape.as_slice() {
        let is_u8 = (kind.type_char(), kind.size_field()) == (TypeChar::Uint, 1);
        return npy_rgba8(npy, is_u8, *height, *width, *channels, count, fortran);
    }
    if !matches!(shape.as_slice(), [_] | [_, _]) {
        return Err(invalid(
            "NumPy input must have rank one, two, or [height, width, 4] uint8 rank three",
        ));
    }
    let numeric = matches!(
        kind.type_char(),
        TypeChar::Float | TypeChar::Int | TypeChar::Uint
    );
    macro_rules! read {
        ($type:ty, $convert:expr) => {
            read!($type, |v| Ok(Some(($convert)(v))), nullable)
        };
        ($type:ty, $convert:expr, nullable) => {{
            let reader = npy
                .data::<$type>()
                .map_err(|error| invalid(format!("NumPy dtype: {error}")))?;
            let mut values = Vec::new();
            crate::data::source::reserve_source(&mut values, count)?;
            for value in reader {
                crate::operation::check()?;
                let key: Result<Option<RawKey>> = ($convert)(value?);
                values.push(key?);
            }
            values
        }};
    }
    let values = match (kind.type_char(), kind.size_field()) {
        (TypeChar::DateTime, 8)
            if matches!(kind.time_units(), Some(TimeUnits::Day | TimeUnits::Week)) =>
        {
            let days = if kind.time_units() == Some(TimeUnits::Week) {
                7
            } else {
                1
            };
            read!(
                i64,
                |raw: i64| {
                    if raw == i64::MIN {
                        return Ok(None);
                    }
                    let days = raw
                        .checked_mul(days)
                        .ok_or_else(|| invalid("NumPy date overflow"))?;
                    Ok(Some(RawKey::Date(Date::from_days_since_epoch(days)?)))
                },
                nullable
            )
        }
        (TypeChar::Float, 2) => read!(half::f16, |value| RawKey::Float(f64::from(value))),
        (TypeChar::Float, 4) => read!(f32, |value| RawKey::Float(f64::from(value))),
        (TypeChar::Float, 8) => read!(f64, RawKey::Float),
        (TypeChar::Int, 1) => read!(i8, |value: i8| RawKey::Integer(value.into())),
        (TypeChar::Int, 2) => read!(i16, |value: i16| RawKey::Integer(value.into())),
        (TypeChar::Int, 4) => read!(i32, |value: i32| RawKey::Integer(value.into())),
        (TypeChar::Int, 8) => read!(i64, |value: i64| RawKey::Integer(value.into())),
        (TypeChar::Uint, 1) => read!(u8, |value: u8| RawKey::Integer(value.into())),
        (TypeChar::Uint, 2) => read!(u16, |value: u16| RawKey::Integer(value.into())),
        (TypeChar::Uint, 4) => read!(u32, |value: u32| RawKey::Integer(value.into())),
        (TypeChar::Uint, 8) => read!(u64, |value: u64| RawKey::Integer(value.into())),
        (TypeChar::Bool, 1) => read!(bool, RawKey::Boolean),
        (TypeChar::UnicodeStr, _) => read!(String, RawKey::String),
        _ => return Err(invalid(format!("unsupported NumPy value dtype {kind:?}"))),
    };
    match shape.as_slice() {
        [_] => RawKeyValues::nullable("value", values)
            .map(|values| BindingObject::keys(values, numeric)),
        [rows, columns] => rectangle(*rows, *columns, &values, fortran, Some(numeric), &[]),
        _ => unreachable!("validated NumPy rank"),
    }
}

fn npy_rgba8<'a, R: Read>(
    npy: NpyFile<R>,
    is_u8: bool,
    height: usize,
    width: usize,
    channels: usize,
    count: usize,
    fortran: bool,
) -> Result<BindingObject<'a>> {
    if !is_u8 {
        return Err(invalid(
            "rank-three NumPy input requires uint8 dtype ([height, width, 4] RGBA8)",
        ));
    }
    if channels != 4 {
        return Err(invalid(format!(
            "rank-three NumPy RGBA8 input must have 4 channels; got {channels}"
        )));
    }
    let reader = npy
        .data::<u8>()
        .map_err(|error| invalid(format!("NumPy dtype: {error}")))?;
    let mut raw = Vec::new();
    crate::data::source::reserve_source(&mut raw, count)?;
    for (idx, value) in reader.enumerate() {
        if idx.is_multiple_of(4096) {
            crate::operation::check()?;
        }
        raw.push(value?);
    }
    let pixels = if fortran {
        let mut reordered = Vec::new();
        crate::data::source::reserve_source(&mut reordered, count)?;
        for r in 0..height {
            crate::operation::check()?;
            for c in 0..width {
                for ch in 0..4 {
                    reordered.push(raw[r + height * (c + width * ch)]);
                }
            }
        }
        reordered
    } else {
        raw
    };
    BindingObject::rgba8(width, height, pixels)
}

pub(super) fn npz<'a>(path: &Path) -> Result<BindingObject<'a>> {
    let archive =
        zip::ZipArchive::new(BufReader::new(std::fs::File::open(path)?)).map_err(zip_error)?;
    let archive = Rc::new(RefCell::new(archive));
    let mut fields = Vec::new();
    let mut names = std::collections::HashSet::new();
    {
        let mut archive_ref = archive.borrow_mut();
        for index in 0..archive_ref.len() {
            crate::operation::check()?;
            let file = archive_ref.by_index_raw(index).map_err(zip_error)?;
            let Some(key) = file.name().strip_suffix(".npy") else {
                continue;
            };
            if file.is_dir() || key.is_empty() {
                continue;
            }
            if !names.insert(key.to_owned()) {
                return Err(invalid(format!("duplicate NumPy archive key {key:?}")));
            }
            let key = RawKey::from(key);
            let archive = Rc::clone(&archive);
            let value = BindingObject::deferred(move || {
                let mut archive = archive.borrow_mut();
                let file = archive.by_index(index).map_err(zip_error)?;
                // The reader consumes the actual selected member. Drain the
                // remainder to validate the member's stored checksum.
                let mut file = BufReader::new(file);
                let values = npy(&mut file)?;
                let mut extra = [0_u8; 1];
                if file.read(&mut extra)? != 0 {
                    return Err(invalid("trailing bytes in NumPy archive member"));
                }
                Ok(values)
            });
            fields.push((key, value));
        }
    }
    Ok(BindingObject::members(fields))
}

fn zip_error(error: zip::result::ZipError) -> crate::Error {
    match error {
        zip::result::ZipError::Io(error) => crate::Error::Io(error),
        error => invalid(format!("NPZ: {error}")),
    }
}
