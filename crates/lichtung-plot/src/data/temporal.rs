//! Exact calendar, instant and elapsed-duration values used by source keys and temporal axes.

use std::fmt;
use std::str::FromStr;

use chrono::{
    Datelike, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone as _,
    Timelike,
};

use crate::{Error, Result};

/// A proleptic Gregorian calendar day, without time or timezone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl Date {
    /// Validate and capture a Gregorian date.
    pub fn new(year: i32, month: u8, day: u8) -> Result<Self> {
        let leap =
            year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => 0,
        };
        if day == 0 || day > days {
            return Err(Error::Data("invalid Gregorian calendar date".into()));
        }
        Ok(Self { year, month, day })
    }
    /// Calendar year.
    pub const fn year(self) -> i32 {
        self.year
    }
    /// Month, 1 through 12.
    pub const fn month(self) -> u8 {
        self.month
    }
    /// Day of the month.
    pub const fn day(self) -> u8 {
        self.day
    }

    /// Exact proleptic Gregorian day count relative to `1970-01-01`.
    pub const fn days_since_epoch(self) -> i64 {
        // Howard Hinnant's exact civil-from-days / days-from-civil formula over all i32 years.
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.month as i64;
        let d = self.day as i64;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// Reconstruct a proleptic Gregorian calendar day from signed days since `1970-01-01`.
    pub fn from_days_since_epoch(days: i64) -> Result<Self> {
        let z = days
            .checked_add(719_468)
            .ok_or_else(|| Error::Data("calendar date exceeds exact day range".into()))?;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let year = y + i64::from(m <= 2);
        let year = i32::try_from(year)
            .map_err(|_| Error::Data("calendar date year exceeds signed 32-bit range".into()))?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Hinnant formula guarantees m in 1..=12 and d in 1..=31"
        )]
        Self::new(year, m as u8, d as u8)
    }

    pub(crate) fn to_naive_date(self) -> Result<NaiveDate> {
        NaiveDate::from_ymd_opt(self.year, u32::from(self.month), u32::from(self.day)).ok_or_else(
            || Error::Data(format!("calendar date {self} is outside chrono timezone range").into()),
        )
    }

    pub(crate) fn from_naive_date(date: NaiveDate) -> Result<Self> {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "NaiveDate month and day fit in u8"
        )]
        Self::new(date.year(), date.month() as u8, date.day() as u8)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.year < 0 {
            write!(
                formatter,
                "-{:04}-{:02}-{:02}",
                self.year.unsigned_abs(),
                self.month,
                self.day
            )
        } else {
            write!(
                formatter,
                "{:04}-{:02}-{:02}",
                self.year, self.month, self.day
            )
        }
    }
}

/// An exact signed elapsed duration, in nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Duration(i128);

impl Duration {
    /// Construct an exact nanosecond duration.
    pub const fn from_nanos(nanos: i128) -> Self {
        Self(nanos)
    }
    /// Construct from integral seconds.
    pub const fn from_secs(seconds: i64) -> Self {
        Self(seconds as i128 * 1_000_000_000)
    }
    /// The signed nanosecond count.
    pub const fn nanoseconds(self) -> i128 {
        self.0
    }
}

/// The declared identity of an instant's timezone, when present.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TimeZone {
    /// A named IANA zone.
    Iana(String),
    /// A fixed UTC offset in seconds.
    FixedOffset(i32),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ResolvedZone {
    Iana(chrono_tz::Tz),
    Fixed(FixedOffset),
}

impl TimeZone {
    /// Coordinated Universal Time (`+00:00`).
    #[must_use]
    pub const fn utc() -> Self {
        Self::FixedOffset(0)
    }

    /// Validate and construct a named IANA timezone from the bundled database.
    pub fn iana(name: impl Into<String>) -> Result<Self> {
        let name = name.into();
        if name.is_empty() {
            return Err(Error::Data("timezone name must not be empty".into()));
        }
        chrono_tz::Tz::from_str(&name)
            .map_err(|_| Error::Data(format!("unknown IANA timezone {name:?}").into()))?;
        Ok(Self::Iana(name))
    }

    /// Validate and construct a fixed UTC offset in seconds (`-86399..=86399`).
    pub fn fixed_offset(seconds: i32) -> Result<Self> {
        if !(-86_399..=86_399).contains(&seconds) {
            return Err(Error::Data(
                format!("fixed timezone offset {seconds}s must be within -86399..=86399").into(),
            ));
        }
        Ok(Self::FixedOffset(seconds))
    }

    pub(crate) fn resolve_zone(&self) -> Result<ResolvedZone> {
        match self {
            Self::Iana(name) => chrono_tz::Tz::from_str(name)
                .map(ResolvedZone::Iana)
                .map_err(|_| Error::Data(format!("unknown IANA timezone {name:?}").into())),
            Self::FixedOffset(seconds) => FixedOffset::east_opt(*seconds)
                .map(ResolvedZone::Fixed)
                .ok_or_else(|| {
                    Error::Data(
                        format!("fixed timezone offset {seconds}s must be within -86399..=86399")
                            .into(),
                    )
                }),
        }
    }

    /// Resolve a local wall-clock timestamp in this timezone to an exact UTC instant.
    ///
    /// Repeated DST fall-back times require `fold = Some(0)` (earlier) or `Some(1)`
    /// (later). Non-existent DST spring-forward gaps fail with an error.
    pub fn resolve_local(&self, local: LocalTimestamp, fold: Option<u8>) -> Result<Timestamp> {
        if fold.is_some_and(|value| value > 1) {
            return Err(Error::Data("timestamp fold must be 0 or 1".into()));
        }
        let date = local.date().to_naive_date()?;
        let time = NaiveTime::from_hms_nano_opt(
            u32::from(local.hour()),
            u32::from(local.minute()),
            u32::from(local.second()),
            local.nanos(),
        )
        .ok_or_else(|| Error::Data("invalid local wall-clock time".into()))?;
        let naive = NaiveDateTime::new(date, time);
        match self.resolve_zone()? {
            ResolvedZone::Fixed(offset) => {
                let Some(dt) = offset.from_local_datetime(&naive).single() else {
                    return Err(Error::Data(
                        format!("local timestamp {local} cannot be resolved in fixed offset {self}")
                            .into(),
                    ));
                };
                Timestamp::new(
                    dt.timestamp(),
                    local.nanos(),
                    Some(self.clone()),
                    Some(offset.local_minus_utc()),
                    fold,
                )
            }
            ResolvedZone::Iana(tz) => match tz.from_local_datetime(&naive) {
                LocalResult::Single(dt) => Timestamp::new(
                    dt.timestamp(),
                    local.nanos(),
                    Some(self.clone()),
                    Some(dt.offset().fix().local_minus_utc()),
                    fold,
                ),
                LocalResult::Ambiguous(earliest, latest) => match fold {
                    Some(0) => Timestamp::new(
                        earliest.timestamp(),
                        local.nanos(),
                        Some(self.clone()),
                        Some(earliest.offset().fix().local_minus_utc()),
                        Some(0),
                    ),
                    Some(1) => Timestamp::new(
                        latest.timestamp(),
                        local.nanos(),
                        Some(self.clone()),
                        Some(latest.offset().fix().local_minus_utc()),
                        Some(1),
                    ),
                    None => Err(Error::Data(
                        format!(
                            "ambiguous local timestamp {local} in timezone {tz} during DST fall-back; supply explicit fold (0 or 1)"
                        )
                        .into(),
                    )),
                    Some(_) => unreachable!("fold checked above"),
                },
                LocalResult::None => Err(Error::Data(
                    format!(
                        "non-existent local timestamp {local} in timezone {tz} during DST spring-forward gap"
                    )
                    .into(),
                )),
            },
        }
    }

    pub(crate) fn to_local(
        &self,
        instant: &Timestamp,
    ) -> Result<(LocalTimestamp, i32, Option<u8>)> {
        let utc = chrono::DateTime::from_timestamp(instant.seconds(), instant.nanos()).ok_or_else(
            || {
                Error::Data(
                    format!(
                        "timestamp {}s+{}ns exceeds chrono calendar conversion range",
                        instant.seconds(),
                        instant.nanos()
                    )
                    .into(),
                )
            },
        )?;
        let local_time = |offset| {
            utc.naive_utc().checked_add_offset(offset).ok_or_else(|| {
                Error::Data(
                    format!("local timestamp in {self} exceeds chrono calendar range").into(),
                )
            })
        };
        match self.resolve_zone()? {
            ResolvedZone::Fixed(offset) => {
                let local_dt = local_time(offset)?;
                let local = LocalTimestamp::from_naive(local_dt)?;
                Ok((local, offset.local_minus_utc(), None))
            }
            ResolvedZone::Iana(tz) => {
                let zoned = utc.with_timezone(&tz);
                let local_dt = local_time(zoned.offset().fix())?;
                let offset_secs = zoned.offset().fix().local_minus_utc();
                let fold = match tz.from_local_datetime(&local_dt) {
                    LocalResult::Ambiguous(_, latest) => {
                        Some(u8::from(latest.timestamp() == zoned.timestamp()))
                    }
                    _ => None,
                };
                Ok((LocalTimestamp::from_naive(local_dt)?, offset_secs, fold))
            }
        }
    }

    pub(crate) fn format_instant(&self, instant: &Timestamp, pattern: &str) -> Result<String> {
        let utc = chrono::DateTime::from_timestamp(instant.seconds(), instant.nanos()).ok_or_else(
            || {
                Error::Data(
                    format!(
                        "timestamp {}s+{}ns exceeds chrono formatting range",
                        instant.seconds(),
                        instant.nanos()
                    )
                    .into(),
                )
            },
        )?;
        let mut out = String::new();
        let write_result = match self.resolve_zone()? {
            ResolvedZone::Fixed(offset) => fmt::write(
                &mut out,
                format_args!("{}", utc.with_timezone(&offset).format(pattern)),
            ),
            ResolvedZone::Iana(tz) => fmt::write(
                &mut out,
                format_args!("{}", utc.with_timezone(&tz).format(pattern)),
            ),
        };
        write_result
            .map_err(|_| Error::Data(format!("invalid time format pattern {pattern:?}").into()))?;
        Ok(out)
    }
}

impl fmt::Display for TimeZone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Iana(name) => formatter.write_str(name),
            Self::FixedOffset(0) => formatter.write_str("UTC"),
            Self::FixedOffset(seconds) => {
                let sign = if *seconds < 0 { '-' } else { '+' };
                let abs = seconds.unsigned_abs();
                let hours = abs / 3600;
                let minutes = (abs % 3600) / 60;
                let secs = abs % 60;
                if secs == 0 {
                    write!(formatter, "{sign}{hours:02}:{minutes:02}")
                } else {
                    write!(formatter, "{sign}{hours:02}:{minutes:02}:{secs:02}")
                }
            }
        }
    }
}

/// An instant with exact time and retained timezone/disambiguation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Timestamp {
    seconds: i64,
    nanos: u32,
    zone: Option<TimeZone>,
    offset_seconds: Option<i32>,
    fold: Option<u8>,
}

impl Timestamp {
    /// Construct a Unix instant with a nonnegative subsecond remainder.
    /// Offset/fold describe the original binding, independently of UTC time.
    pub fn new(
        seconds: i64,
        nanos: u32,
        zone: Option<TimeZone>,
        offset_seconds: Option<i32>,
        fold: Option<u8>,
    ) -> Result<Self> {
        let valid_offset = |offset: i32| (-86_399..=86_399).contains(&offset);
        if nanos >= 1_000_000_000
            || fold.is_some_and(|value| value > 1)
            || offset_seconds.is_some_and(|offset| !valid_offset(offset))
        {
            return Err(Error::Data(
                "invalid timestamp nanoseconds, offset or fold".into(),
            ));
        }
        match &zone {
            Some(TimeZone::Iana(name)) if name.is_empty() => {
                return Err(Error::Data("timezone name must not be empty".into()));
            }
            Some(TimeZone::FixedOffset(offset))
                if !valid_offset(*offset)
                    || offset_seconds.is_some_and(|original| original != *offset) =>
            {
                return Err(Error::Data("inconsistent fixed timezone offset".into()));
            }
            _ => {}
        }
        Ok(Self {
            seconds,
            nanos,
            zone,
            offset_seconds,
            fold,
        })
    }
    /// Whole Unix seconds, rounded toward negative infinity.
    pub const fn seconds(&self) -> i64 {
        self.seconds
    }
    /// Nanosecond remainder in the second.
    pub const fn nanos(&self) -> u32 {
        self.nanos
    }
    /// The exact Unix nanosecond count; no f64 or microsecond conversion.
    pub const fn unix_ns(&self) -> i128 {
        self.seconds as i128 * 1_000_000_000 + self.nanos as i128
    }
    /// Original timezone identity, if supplied.
    pub const fn zone(&self) -> Option<&TimeZone> {
        self.zone.as_ref()
    }
    /// Original offset in seconds, if known.
    pub const fn offset_seconds(&self) -> Option<i32> {
        self.offset_seconds
    }
    /// Original local ambiguity choice, if supplied.
    pub const fn fold(&self) -> Option<u8> {
        self.fold
    }

    /// Construct a timezone-agnostic Unix instant from whole signed seconds and
    /// subsecond nanoseconds in `0..1_000_000_000`.
    pub fn from_unix(seconds: i64, nanos: u32) -> Result<Self> {
        Self::new(seconds, nanos, None, None, None)
    }

    /// Construct a Unix instant from exact signed total nanoseconds relative to
    /// `1970-01-01T00:00:00Z`.
    ///
    /// Negative totals round seconds toward negative infinity so `-1` becomes
    /// `(-1 s, 999_999_999 ns)`.
    pub fn from_unix_ns(total_nanos: i128) -> Result<Self> {
        let seconds = total_nanos.div_euclid(1_000_000_000);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "rem_euclid(1_000_000_000) is always in 0..1_000_000_000"
        )]
        let nanos = total_nanos.rem_euclid(1_000_000_000) as u32;
        let seconds = i64::try_from(seconds).map_err(|_| {
            Error::Data(
                format!("unix nanosecond timestamp {total_nanos} exceeds native second range")
                    .into(),
            )
        })?;
        Self::new(seconds, nanos, None, None, None)
    }

    /// Compare two instants strictly by their exact UTC timeline position.
    #[must_use]
    pub const fn compare_instant(&self, other: &Self) -> std::cmp::Ordering {
        let a = self.unix_ns();
        let b = other.unix_ns();
        if a < b {
            std::cmp::Ordering::Less
        } else if a > b {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    }

    /// Return this same UTC instant with validated display/source timezone metadata.
    pub fn with_zone(self, zone: Option<TimeZone>) -> Result<Self> {
        let (offset_seconds, fold) = match &zone {
            // A fixed offset needs no local calendar conversion or DST lookup.
            Some(TimeZone::FixedOffset(offset)) => (Some(*offset), Some(0)),
            Some(zone) => {
                let (_, offset, fold) = zone.to_local(&self)?;
                (Some(offset), Some(fold.unwrap_or(0)))
            }
            None => (None, None),
        };
        Self::new(self.seconds, self.nanos, zone, offset_seconds, fold)
    }
}

/// A timezone-free local timestamp key. It does not identify a UTC instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTimestamp {
    date: Date,
    hour: u8,
    minute: u8,
    second: u8,
    nanos: u32,
}

impl LocalTimestamp {
    /// Capture exact local calendar and wall-clock fields.
    pub fn new(date: Date, hour: u8, minute: u8, second: u8, nanos: u32) -> Result<Self> {
        if hour >= 24 || minute >= 60 || second >= 60 || nanos >= 1_000_000_000 {
            return Err(Error::Data("invalid local timestamp".into()));
        }
        Ok(Self {
            date,
            hour,
            minute,
            second,
            nanos,
        })
    }
    /// Local calendar date.
    pub const fn date(self) -> Date {
        self.date
    }
    /// Local hour.
    pub const fn hour(self) -> u8 {
        self.hour
    }
    /// Local minute.
    pub const fn minute(self) -> u8 {
        self.minute
    }
    /// Local second.
    pub const fn second(self) -> u8 {
        self.second
    }
    /// Nanosecond remainder in the second.
    pub const fn nanos(self) -> u32 {
        self.nanos
    }

    pub(crate) fn from_naive(naive: NaiveDateTime) -> Result<Self> {
        let date = Date::from_naive_date(naive.date())?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "NaiveTime hour/minute/second fit in u8"
        )]
        Self::new(
            date,
            naive.hour() as u8,
            naive.minute() as u8,
            naive.second() as u8,
            naive.nanosecond().min(999_999_999),
        )
    }
}

impl fmt::Display for LocalTimestamp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.nanos == 0 {
            write!(
                formatter,
                "{}T{:02}:{:02}:{:02}",
                self.date, self.hour, self.minute, self.second
            )
        } else {
            write!(
                formatter,
                "{}T{:02}:{:02}:{:02}.{:09}",
                self.date, self.hour, self.minute, self.second, self.nanos
            )
        }
    }
}

/// Explicit authored time unit for elapsed-duration values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DurationUnit {
    /// Nanoseconds.
    Nanosecond,
    /// Microseconds.
    Microsecond,
    /// Milliseconds.
    Millisecond,
    /// Seconds.
    Second,
    /// Minutes.
    Minute,
    /// Hours.
    Hour,
    /// Fixed elapsed days of 86,400 seconds.
    Day,
    /// Fixed elapsed weeks of seven days.
    Week,
}

impl DurationUnit {
    /// Exact multiplier to nanoseconds.
    pub const fn nanoseconds(self) -> i128 {
        match self {
            Self::Nanosecond => 1,
            Self::Microsecond => 1_000,
            Self::Millisecond => 1_000_000,
            Self::Second => 1_000_000_000,
            Self::Minute => 60 * 1_000_000_000,
            Self::Hour => 3_600 * 1_000_000_000,
            Self::Day => 86_400 * 1_000_000_000,
            Self::Week => 604_800 * 1_000_000_000,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Nanosecond => "ns",
            Self::Microsecond => "us",
            Self::Millisecond => "ms",
            Self::Second => "s",
            Self::Minute => "min",
            Self::Hour => "h",
            Self::Day => "d",
            Self::Week => "w",
        }
    }

    pub(crate) fn parse_str(value: &str) -> Result<Self> {
        match value {
            "ns" | "nanosecond" => Ok(Self::Nanosecond),
            "us" | "microsecond" => Ok(Self::Microsecond),
            "ms" | "millisecond" => Ok(Self::Millisecond),
            "s" | "second" => Ok(Self::Second),
            "min" | "minute" => Ok(Self::Minute),
            "h" | "hour" => Ok(Self::Hour),
            "d" | "day" => Ok(Self::Day),
            "w" | "week" => Ok(Self::Week),
            other => Err(Error::Data(
                format!("unknown duration unit {other:?}").into(),
            )),
        }
    }
}

impl Duration {
    /// Capture an integer measurement in its explicitly supplied elapsed unit.
    pub fn from_units(value: i128, unit: DurationUnit) -> Result<Self> {
        value
            .checked_mul(unit.nanoseconds())
            .map(Self)
            .ok_or_else(|| Error::Data("elapsed duration exceeds exact nanosecond range".into()))
    }
}

macro_rules! temporal_column {
    ($name:ident, $element:ty, $read:ty, $read_value:expr, $doc:literal $(, $extra:ident: $extra_type:ty)* $(; $metadata:ident: $metadata_type:ty)?) => {
        #[doc = $doc]
        #[derive(Debug, Clone)]
        pub struct $name {
            name: std::sync::Arc<str>,
            values: std::sync::Arc<[Option<$element>]>,
            source: super::binding::VectorSource,
            field: Option<std::sync::Arc<super::RawKey>>,
            $($extra: $extra_type,)*
            $(pub(super) $metadata: Option<$metadata_type>,)?
        }

        impl $name {
            /// Capture complete exact values in supplied order.
            pub fn new(
                name: impl Into<String>,
                $($extra: $extra_type,)*
                values: impl IntoIterator<Item = $element>,
            ) -> Result<Self> {
                Self::nullable(name, $($extra,)* values.into_iter().map(Some))
            }

            /// Capture nullable exact values, preserving the original slots.
            pub fn nullable(
                name: impl Into<String>,
                $($extra: $extra_type,)*
                values: impl IntoIterator<Item = Option<$element>>,
            ) -> Result<Self> {
                let values = super::source::collect_source(values.into_iter().map(Ok))?;
                Ok(Self::from_collected(name.into(), $($extra,)* values))
            }

            pub(super) fn from_collected(
                name: String,
                $($extra: $extra_type,)*
                values: Vec<Option<$element>>,
            ) -> Self {
                Self {
                    name: std::sync::Arc::from(name),
                    source: super::binding::VectorSource::direct_nullable(
                        values.len(), values.iter().any(Option::is_none),
                    ),
                    field: None,
                    values: values.into(),
                    $($extra,)*
                    $($metadata: None,)?
                }
            }

            /// Original captured source.
            #[doc(hidden)]
            pub fn get_source(&self) -> &super::DataSourceInfo { self.source.info() }

            /// Original column name.
            pub fn name(&self) -> &str { &self.name }

            /// Number of logical slots, including missing values.
            pub fn len(&self) -> usize { self.values.len() }

            /// Whether this column has no slots.
            pub fn is_empty(&self) -> bool { self.values.is_empty() }

            /// Read one original temporal slot.
            pub fn get(&self, index: usize) -> Option<Option<$read>> {
                self.values.get(index).map($read_value)
            }

            /// Iterate actual values and missing slots in original order.
            pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<$read>> + '_ {
                self.values.iter().map($read_value)
            }

            /// Actual validity of the original slot.
            pub fn is_valid(&self, index: usize) -> Option<bool> {
                self.values.get(index).map(Option::is_some)
            }

            /// Original aligned observation slot for a projected panel member.
            pub fn row_slot(&self, index: usize) -> Option<usize> {
                self.source.panel()?.slots.get(index).copied()
            }

            /// Original column slot before row expansion and panel selection.
            #[doc(hidden)]
            pub fn source_slot(&self, index: usize) -> Option<usize> {
                (index < self.len()).then(|| self.source.slot(index))
            }

            pub(super) fn project(&self, indices: &[usize], rows: &std::sync::Arc<super::PanelRows>) -> Result<Self> {
                let mut selected = self.select(indices)?;
                selected.source.bind_panel(rows);
                Ok(selected)
            }

            pub(crate) fn select(&self, indices: &[usize]) -> Result<Self> {
                let values = super::source::collect_source(indices.iter().map(|&i| {
                    self.values.get(i).cloned().ok_or_else(|| crate::Error::Data(
                        format!("temporal selection index {i} is out of bounds").into()
                    ))
                }))?;
                Ok(Self { values: values.into(), source: self.source.select(indices)?, ..self.clone() })
            }

            pub(crate) fn field_key(&self) -> Option<&super::RawKey> {
                self.field.as_deref()
            }

            pub(crate) fn with_field_key(mut self, key: super::RawKey) -> Self {
                self.field = Some(std::sync::Arc::new(key));
                self
            }

            pub(crate) fn with_key_source(mut self, keys: &crate::CategoryValues) -> Self {
                self.source = keys.vector_source().clone();
                self.field = keys.field_key().cloned().map(std::sync::Arc::new);
                self
            }

            pub(crate) fn into_direct_source(mut self) -> Self {
                self.source = super::binding::VectorSource::direct(self.values.len());
                self
            }

            pub(crate) const fn vector_source(&self) -> &super::binding::VectorSource {
                &self.source
            }

            pub(crate) fn has_nulls(&self) -> bool {
                self.values.iter().any(Option::is_none)
            }
        }

        impl super::CapturedValue for $name {
            fn len(&self) -> usize { self.len() }

            fn row_scoped(mut self) -> Self {
                self.source.mark_rows();
                self
            }

            fn retain(
                mut self, source: super::DataSourceInfo, copies: usize,
                field: Option<(super::RawKey, String)>,
            ) -> Result<Self> {
                self.source = super::VectorSource::repeated(source, copies, self.len())?
                    .with_original_validity(self.len(), self.has_nulls(), |slot| self.values[slot].is_some())?;
                if let Some((key, name)) = field {
                    self.field = Some(std::sync::Arc::new(key));
                    self.name = name.into();
                }
                Ok(self)
            }

            fn repeat_rows(mut self, copies: usize) -> Result<Self> {
                if copies == 1 { return Ok(self.row_scoped()); }
                let source = self.get_source().clone();
                self.values = super::binding::repeat_source_values(&self.values, copies)?;
                self.retain(source, copies, None)
            }
        }
        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                self.name == other.name && self.values == other.values $(&& self.$extra == other.$extra)* $(&& self.$metadata == other.$metadata)?
            }
        }
        impl Eq for $name {}
    };
}

temporal_column!(
    DateValues,
    Date,
    Date,
    |value: &Option<Date>| *value,
    "An immutable nullable column of exact Gregorian dates."
);
temporal_column!(
    TimeValues,
    Timestamp,
    &Timestamp,
    Option::as_ref,
    "An immutable nullable column of exact instants and timezone metadata."; cf_reference: super::CfTimeReference
);
temporal_column!(DurationValues, Duration, Duration, |value: &Option<Duration>| *value, "An immutable nullable column of exact elapsed durations.", unit: DurationUnit);

impl DateValues {
    /// Capture Gregorian `(year, month, day)` dates without timezone interpretation.
    pub fn ymd(
        name: impl Into<String>,
        dates: impl IntoIterator<Item = (i32, u8, u8)>,
    ) -> Result<Self> {
        let mut out = Vec::new();
        for (index, (year, month, day)) in dates.into_iter().enumerate() {
            let date = Date::new(year, month, day).map_err(|error| {
                Error::Data(format!("date row {index} ({year}-{month}-{day}): {error}").into())
            })?;
            out.push(Some(date));
        }
        Self::nullable(name, out)
    }
}

impl TimeValues {
    /// Capture Unix instants from aligned signed seconds and `[0, 1_000_000_000)` nanoseconds.
    pub fn unix(
        name: impl Into<String>,
        seconds: impl IntoIterator<Item = i64>,
        nanos: impl IntoIterator<Item = u32>,
    ) -> Result<Self> {
        let secs: Vec<i64> = seconds.into_iter().collect();
        let ns: Vec<u32> = nanos.into_iter().collect();
        if secs.len() != ns.len() {
            return Err(Error::Data(
                format!(
                    "TimeValues::unix seconds length ({}) must match nanos length ({})",
                    secs.len(),
                    ns.len()
                )
                .into(),
            ));
        }
        let mut out = Vec::new();
        super::source::reserve_source(&mut out, secs.len())?;
        for (index, (s, n)) in secs.into_iter().zip(ns).enumerate() {
            let instant = Timestamp::from_unix(s, n)
                .map_err(|error| Error::Data(format!("timestamp row {index}: {error}").into()))?;
            out.push(Some(instant));
        }
        Self::nullable(name, out)
    }

    /// Capture nullable Unix instants from exact signed total nanoseconds.
    pub fn unix_ns(
        name: impl Into<String>,
        nanos: impl IntoIterator<Item = Option<i128>>,
    ) -> Result<Self> {
        let mut out = Vec::new();
        for (index, value) in nanos.into_iter().enumerate() {
            let instant = value
                .map(|ns| {
                    Timestamp::from_unix_ns(ns).map_err(|error| {
                        Error::Data(format!("timestamp row {index}: {error}").into())
                    })
                })
                .transpose()?;
            out.push(instant);
        }
        Self::nullable(name, out)
    }

    /// Resolve unambiguous local wall-clock timestamps in an explicit timezone.
    ///
    /// Rejects non-existent DST spring-forward gaps and ambiguous DST fall-back
    /// times (use [`Self::local_with_folds`] when repeated times occur).
    pub fn local(
        name: impl Into<String>,
        times: impl IntoIterator<Item = Option<LocalTimestamp>>,
        zone: &TimeZone,
    ) -> Result<Self> {
        zone.resolve_zone()?;
        let mut out = Vec::new();
        for (index, value) in times.into_iter().enumerate() {
            let instant = value
                .map(|local| {
                    zone.resolve_local(local, None).map_err(|error| {
                        Error::Data(format!("local timestamp row {index}: {error}").into())
                    })
                })
                .transpose()?;
            out.push(instant);
        }
        Self::nullable(name, out)
    }

    /// Resolve local wall-clock timestamps with explicit DST fold disambiguation
    /// (`0` for the earlier occurrence, `1` for the later occurrence).
    pub fn local_with_folds(
        name: impl Into<String>,
        times: impl IntoIterator<Item = Option<LocalTimestamp>>,
        zone: &TimeZone,
        folds: impl IntoIterator<Item = Option<u8>>,
    ) -> Result<Self> {
        zone.resolve_zone()?;
        let times: Vec<Option<LocalTimestamp>> = times.into_iter().collect();
        let folds: Vec<Option<u8>> = folds.into_iter().collect();
        if times.len() != folds.len() {
            return Err(Error::Data(
                format!(
                    "TimeValues::local_with_folds times length ({}) must match folds length ({})",
                    times.len(),
                    folds.len()
                )
                .into(),
            ));
        }
        let mut out = Vec::new();
        super::source::reserve_source(&mut out, times.len())?;
        for (index, (value, fold)) in times.into_iter().zip(folds).enumerate() {
            let instant = value
                .map(|local| {
                    zone.resolve_local(local, fold).map_err(|error| {
                        Error::Data(format!("local timestamp row {index}: {error}").into())
                    })
                })
                .transpose()?;
            out.push(instant);
        }
        Self::nullable(name, out)
    }

    /// Derive the default display timezone for this instant column:
    /// a single unique explicit timezone across all valid slots is inherited
    /// (winter and summer offsets of the same named IANA zone count as one zone);
    /// pure Unix instants or mixed timezones default to UTC.
    #[must_use]
    pub fn default_display_zone(&self) -> TimeZone {
        let mut common: Option<&TimeZone> = None;
        for instant in self.values.iter().flatten() {
            match (common, instant.zone()) {
                (None, Some(zone)) => common = Some(zone),
                (Some(existing), Some(zone)) if existing == zone => {}
                (_, None) | (Some(_), Some(_)) => return TimeZone::utc(),
            }
        }
        common.cloned().unwrap_or_else(TimeZone::utc)
    }
}

impl DurationValues {
    /// Author's actual elapsed unit, independently of the exact nanosecond values.
    pub const fn unit(&self) -> DurationUnit {
        self.unit
    }

    /// Capture nullable integer counts in an explicit elapsed [`DurationUnit`].
    pub fn from_units(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<i128>>,
        unit: DurationUnit,
    ) -> Result<Self> {
        let mut out = Vec::new();
        for (index, value) in values.into_iter().enumerate() {
            let duration = value
                .map(|raw| {
                    Duration::from_units(raw, unit).map_err(|error| {
                        Error::Data(format!("duration row {index}: {error}").into())
                    })
                })
                .transpose()?;
            out.push(duration);
        }
        Self::nullable(name, unit, out)
    }
}

#[cfg(test)]
mod column_tests {
    use super::*;

    #[test]
    fn temporal_columns_keep_exact_original_values() {
        let date = Date::new(2000, 2, 29).unwrap();
        let dates = DateValues::nullable("date", [Some(date), None]).unwrap();
        assert_eq!(dates.get(0), Some(Some(date)));
        assert_eq!(dates.is_valid(1), Some(false));
        assert_eq!(dates.get(2), None);
        let instant = Timestamp::new(
            -1,
            999_999_999,
            Some(TimeZone::FixedOffset(0)),
            Some(0),
            None,
        )
        .unwrap();
        let times = TimeValues::nullable("time", [Some(instant), None]).unwrap();
        assert_eq!(times.get(0).flatten().unwrap().unix_ns(), -1);
        let duration = Duration::from_units(-17, DurationUnit::Microsecond).unwrap();
        let elapsed =
            DurationValues::nullable("elapsed", DurationUnit::Microsecond, [Some(duration), None])
                .unwrap();
        assert_eq!(elapsed.get(0).flatten().unwrap().nanoseconds(), -17_000);
        assert_eq!(elapsed.unit(), DurationUnit::Microsecond);
        assert!(Duration::from_units(i128::MAX, DurationUnit::Week).is_err());
    }
}
