//! Lossless table scalars and their unformatted presentation.

use crate::{
    data::{Date, Duration, ExactInteger, LocalTimestamp, RawKey, Timestamp},
    labels::format_raw_key_display,
    Error, Result,
};

/// A wall clock reading, without a date or timezone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeOfDay(u64);

impl TimeOfDay {
    /// Nanoseconds since midnight, strictly within one day.
    pub fn from_nanos(nanos: u64) -> Result<Self> {
        if nanos >= 86_400_000_000_000 {
            return Err(Error::Data(
                format!("time of day {nanos}ns outside a day").into(),
            ));
        }
        Ok(Self(nanos))
    }

    /// Original nanoseconds since midnight.
    pub const fn nanoseconds(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let seconds = self.0 / 1_000_000_000;
        let nanos = self.0 % 1_000_000_000;
        write!(
            f,
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )?;
        if nanos != 0 {
            write!(f, ".{nanos:09}")?;
        }
        Ok(())
    }
}

/// A table scalar. An absent cell is a topology hole, not `Missing`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum CellValue {
    /// Present cell with no valid value.
    Missing,
    /// Literal text, including an empty string.
    Text(String),
    /// A boolean, independent of the numbers zero and one.
    Boolean(bool),
    /// Signed or unsigned integer, without a binary64 conversion.
    Integer(ExactInteger),
    /// Binary floating point, including present NaN and infinities.
    Float(f64),
    /// A logical category with its original key, independent of label text.
    Category(RawKey),
    /// Calendar day.
    Date(Date),
    /// A local time without an implied calendar date.
    Time(TimeOfDay),
    /// Local date and time without an assumed timezone.
    LocalTimestamp(LocalTimestamp),
    /// Exact instant, retaining any timezone, offset and fold.
    Instant(Timestamp),
    /// Elapsed time in exact nanoseconds.
    Duration(Duration),
    /// Exact base-ten value: coefficient times ten to the negative scale.
    Decimal {
        /// Signed, unscaled integer.
        coefficient: ExactInteger,
        /// Original decimal scale, including trailing zeroes.
        scale: i32,
    },
}

impl CellValue {
    /// Construct an exact decimal without parsing or rounding a float.
    pub fn decimal(coefficient: impl Into<ExactInteger>, scale: i32) -> Self {
        Self::Decimal {
            coefficient: coefficient.into(),
            scale,
        }
    }

    pub(super) fn default_text(&self) -> String {
        match self {
            Self::Missing => String::new(),
            Self::Text(text) => text.clone(),
            Self::Boolean(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Integer(value) => integer_text(value),
            Self::Category(key) => format_raw_key_display(key),
            Self::Date(value) => value.to_string(),
            Self::Time(value) => value.to_string(),
            Self::LocalTimestamp(value) => value.to_string(),
            Self::Instant(value) => format_raw_key_display(&RawKey::Instant(value.clone())),
            Self::Duration(value) => format_raw_key_display(&RawKey::Duration(*value)),
            Self::Decimal { coefficient, scale } => decimal_text(coefficient, *scale),
        }
    }
}

fn integer_text(value: &ExactInteger) -> String {
    use num_bigint::{BigInt, Sign};
    let sign = if value.is_negative() {
        Sign::Minus
    } else {
        Sign::Plus
    };
    BigInt::from_bytes_be(sign, value.magnitude_be()).to_string()
}

fn decimal_text(coefficient: &ExactInteger, scale: i32) -> String {
    let mut digits = integer_text(coefficient);
    if scale == 0 {
        return digits;
    }
    let sign = usize::from(coefficient.is_negative());
    let precision = digits.len() - sign;
    // Use the conventional decimal adjusted-exponent rule. A large scale
    // must never require a string of zeros proportional to the exponent.
    let exponent = i128::try_from(precision).expect("decimal digit count") - 1 - i128::from(scale);
    if scale < 0 || exponent < -6 {
        if precision > 1 {
            digits.insert(sign + 1, '.');
        }
        return format!("{digits}E{exponent:+}");
    }
    let places = usize::try_from(scale).expect("positive decimal scale");
    if places < precision {
        digits.insert(digits.len() - places, '.');
    } else {
        digits.insert_str(sign, &format!("0.{}", "0".repeat(places - precision)));
    }
    digits
}

macro_rules! from_scalar {
    ($variant:ident: $($ty:ty),+) => {$(
        impl From<$ty> for CellValue {
            fn from(value: $ty) -> Self { Self::$variant(value.into()) }
        }
    )+};
}
from_scalar!(Integer: ExactInteger, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);
from_scalar!(Boolean: bool);
from_scalar!(Text: &str, String);
from_scalar!(Float: f32, f64);
from_scalar!(Category: RawKey);
from_scalar!(Date: Date);
from_scalar!(Time: TimeOfDay);
from_scalar!(LocalTimestamp: LocalTimestamp);
from_scalar!(Instant: Timestamp);
from_scalar!(Duration: Duration);

impl<T: Into<CellValue>> From<Option<T>> for CellValue {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Missing, Into::into)
    }
}
